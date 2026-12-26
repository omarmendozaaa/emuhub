//! Sending guests only the game's sound.
//!
//! On Linux the game plays into a virtual output while a room is open.
//! Sunshine sends guests only that output, so they do not also hear the rest
//! of the host's desktop (a voice chat they are already in, for example). A
//! loopback lets the host keep hearing the game on their own speakers.
//! Elsewhere there is no simple way to give one program its own output, so
//! Sunshine shares the whole desktop's audio.

/// The virtual output's name.
pub(crate) const SINK: &str = "emuhub_juego";

#[cfg(not(target_os = "linux"))]
pub(crate) struct GameAudio;

#[cfg(not(target_os = "linux"))]
impl GameAudio {
    pub fn start() -> anyhow::Result<Self> {
        anyhow::bail!("no disponible en este sistema")
    }
    pub fn env(&self) -> Vec<(String, String)> {
        vec![]
    }
    pub fn claim(&self, _: u32) {}
    pub fn stop(&self) {}
}

#[cfg(target_os = "linux")]
pub(crate) use linux::GameAudio;

#[cfg(target_os = "linux")]
mod linux {
    use super::SINK;
    use anyhow::{Result, bail};
    use std::{io::{BufRead, BufReader}, process::{Child, Command, Stdio}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, thread, time::Duration};

    pub(crate) struct GameAudio(Arc<Inner>);

    struct Inner {
        modules: Mutex<Vec<String>>,
        speakers: String,
        /// Processes whose sound goes to the room's output.
        games: Mutex<Vec<u32>>,
        watcher: Mutex<Option<Child>>,
        stopped: AtomicBool,
    }

    impl GameAudio {
        /// Creates the room's output through PulseAudio or PipeWire's
        /// PulseAudio server.
        pub fn start() -> Result<Self> {
            if emuhub_core::paths::which("pactl").is_none() {
                bail!("pactl no está instalado");
            }
            // A room that ended badly may have left its modules behind.
            for l in pactl(&["list", "short", "modules"]).lines().filter(|l| l.contains(SINK)) {
                pactl(&["unload-module", l.split_whitespace().next().unwrap_or_default()]);
            }
            let speakers = default_sink();
            if speakers.is_empty() || speakers == SINK {
                bail!("no hay una salida de audio por defecto");
            }
            let name = format!("sink_name={SINK}");
            let sink = load(&["module-null-sink", &name, "sink_properties=device.description=EmuHub-juego", "rate=48000", "channels=2"])?;
            let g = Self(Arc::new(Inner {
                modules: Mutex::new(vec![sink]),
                speakers,
                games: Mutex::default(),
                watcher: Mutex::default(),
                stopped: AtomicBool::new(false),
            }));
            // The new output must not take over the desktop's audio:
            // everything else would then reach the guests too.
            g.0.restore_default();
            let (source, sink) = (format!("source={SINK}.monitor"), format!("sink={}", g.0.speakers));
            let echo = load(&["module-loopback", &source, &sink, "latency_msec=30", "source_dont_move=true"]);
            match echo {
                Ok(m) => g.0.modules.lock().unwrap().push(m),
                Err(e) => {
                    g.stop();
                    return Err(e);
                }
            }
            let inner = g.0.clone();
            thread::spawn(move || inner.watch());
            Ok(g)
        }

        /// Sends the game's sound to the room's output, for PulseAudio and
        /// native PipeWire programs alike.
        pub fn env(&self) -> Vec<(String, String)> {
            ["PULSE_SINK", "PIPEWIRE_NODE"].map(|k| (k.to_string(), SINK.to_string())).into()
        }

        /// Sends the sound of a process and its children to the room.
        pub fn claim(&self, pid: u32) {
            self.0.games.lock().unwrap().push(pid);
            self.0.sort();
        }

        /// Removes the output. A game still playing moves to the default one.
        pub fn stop(&self) {
            self.0.stopped.store(true, Ordering::SeqCst);
            if let Some(mut c) = self.0.watcher.lock().unwrap().take() {
                let _ = c.kill();
                let _ = c.wait();
            }
            for m in self.0.modules.lock().unwrap().drain(..).rev() {
                pactl(&["unload-module", &m]);
            }
        }
    }

    impl Inner {
        /// Follows the sound server while the room is open:
        ///
        /// - Sunshine makes the room's output the default one when a guest
        ///   starts streaming, which would move every program that follows
        ///   the default, voice chat included, into what guests hear. The
        ///   speakers are put back at once; Sunshine keeps capturing the
        ///   output by name.
        /// - Every time a stream appears or changes, the game's are put in
        ///   the room's output and everything else is taken out of it.
        ///   Emulators ask for the default output by name, the sound server
        ///   restores the one it remembers for them, and SDL reopens its
        ///   stream whenever the default changes, so moving the game's
        ///   stream once is not enough.
        fn watch(&self) {
            while !self.stopped.load(Ordering::SeqCst) {
                let child = Command::new("pactl").env("LC_ALL", "C").arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
                if let Ok(mut c) = child {
                    let out = c.stdout.take();
                    *self.watcher.lock().unwrap() = Some(c);
                    self.restore_default();
                    self.sort();
                    for l in out.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
                        if self.stopped.load(Ordering::SeqCst) {
                            break;
                        }
                        if l.contains("on server") {
                            self.restore_default();
                            self.sort();
                        } else if l.contains("'new' on sink-input") || l.contains("'change' on sink-input") {
                            self.sort();
                        }
                    }
                    if let Some(mut c) = self.watcher.lock().unwrap().take() {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                }
                thread::sleep(Duration::from_secs(1));
            }
        }

        fn restore_default(&self) {
            if default_sink() == SINK {
                pactl(&["set-default-sink", &self.speakers]);
            }
        }

        /// Puts the games' streams in the room's output and moves anything
        /// else that ended up there back to the speakers.
        fn sort(&self) {
            let Some(room) = sink_index(&pactl(&["list", "short", "sinks"]), SINK) else { return };
            let games = self.games.lock().unwrap().clone();
            for s in streams(&pactl(&["list", "sink-inputs"])) {
                let game = games.iter().any(|g| descends(s.pid, *g));
                if game != (s.sink == room) {
                    pactl(&["move-sink-input", &s.index, if game { SINK } else { &self.speakers }]);
                }
            }
        }
    }

    #[derive(Debug, Default, PartialEq)]
    struct Stream {
        index: String,
        sink: String,
        pid: u32,
    }

    /// Reads the streams out of `pactl list sink-inputs`.
    fn streams(out: &str) -> Vec<Stream> {
        let mut list: Vec<Stream> = Vec::new();
        for l in out.lines().map(str::trim) {
            if let Some(n) = l.strip_prefix("Sink Input #") {
                list.push(Stream { index: n.into(), ..Stream::default() });
            } else if let Some(s) = list.last_mut() {
                if let Some(v) = l.strip_prefix("Sink: ") {
                    s.sink = v.into();
                } else if let Some(v) = l.strip_prefix("application.process.id = ") {
                    s.pid = v.trim_matches('"').parse().unwrap_or(0);
                }
            }
        }
        list
    }

    /// Finds an output's index in `pactl list short sinks`.
    fn sink_index(out: &str, name: &str) -> Option<String> {
        out.lines().find_map(|l| {
            let mut f = l.split_whitespace();
            let index = f.next()?;
            (f.next()? == name).then(|| index.into())
        })
    }

    /// Whether a process is `root` or comes from it.
    fn descends(mut pid: u32, root: u32) -> bool {
        for _ in 0..64 {
            if pid <= 1 || pid == root {
                break;
            }
            pid = parent(pid);
        }
        pid > 1 && pid == root
    }

    fn parent(pid: u32) -> u32 {
        // The program's name, in parentheses, may itself contain spaces.
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        stat.rsplit(')').next().and_then(|s| s.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0)
    }

    fn default_sink() -> String {
        pactl(&["get-default-sink"]).trim().into()
    }

    fn load(args: &[&str]) -> Result<String> {
        let out = pactl(&[&["load-module"], args].concat());
        let id = out.trim();
        if id.parse::<u64>().is_err() {
            bail!("pactl no pudo cargar {}", args[0]);
        }
        Ok(id.into())
    }

    fn pactl(args: &[&str]) -> String {
        // In English whatever the user's language, to read its answers.
        let out = Command::new("pactl").env("LC_ALL", "C").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_pactl() {
            let out = "Sink Input #1681\n\tDriver: PipeWire\n\tSink: 60\n\tProperties:\n\t\tnode.name = \"output.loopback-1146-13\"\n\
                       Sink Input #2190\n\tSink: 60\n\tProperties:\n\t\tapplication.name = \"RMG\"\n\t\tapplication.process.id = \"163584\"\n";
            let s = |i: &str, pid| Stream { index: i.into(), sink: "60".into(), pid };
            assert_eq!(streams(out), [s("1681", 0), s("2190", 163584)]);
            let sinks = "60\talsa_output.usb\tPipeWire\ts16le\tRUNNING\n434\temuhub_juego\tPipeWire\tfloat32le\tIDLE\n";
            assert_eq!(sink_index(sinks, SINK).as_deref(), Some("434"));
            assert_eq!(sink_index(sinks, "otro"), None);
        }

        #[test]
        fn descendants() {
            let (me, up) = (std::process::id(), std::os::unix::process::parent_id());
            assert!(descends(me, me) && descends(me, up));
            assert!(!descends(up, me) && !descends(0, me));
        }
    }
}

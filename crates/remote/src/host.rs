//! Hosting a room: a Sunshine that pairs guests who present the session's
//! PIN.

use crate::{Cancel, audio::GameAudio, block_on, blocking, gamepads::gamepads_ready, invite::{Invite, Meeting, SECRET_LEN}, names::{guest_name, unique_name}, net, runtime, server, tools::{Tool, finish}, tunnel::{Net, TunnelHost}};
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use emuhub_core::paths;
use rand::Rng;
use serde_json::{Value, json};
use std::{io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::{Arc, Mutex}, time::Duration};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

/// The single entry Sunshine offers to guests: the host's screen, where
/// EmuHub runs the emulator.
pub(crate) const APP: &str = "EmuHub";
/// Stops accepting guests after this many wrong PINs, so the 4 digits cannot
/// be guessed by trying.
const MAX_FAILED: usize = 5;
const API_USER: &str = "emuhub";
/// The most guests a room takes. Some may only watch: games deal with four
/// gamepads at most.
pub(crate) const MAX_GUESTS: usize = 8;

/// What happens in a room.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// A guest paired: how many have so far, and the name they gave, if any.
    Guest(usize, String),
    /// The room stopped accepting guests after too many wrong PINs.
    Locked,
}

/// Configures a hosting session.
pub struct HostOptions {
    pub sunshine: Tool,
    /// Where the session keeps Sunshine's settings and logs.
    pub dir: PathBuf,
    /// The signaling server, with its key, through which guests on other
    /// networks reach the host. Empty keeps the room to the local network
    /// and VPNs.
    pub server: String,
    /// Guests play, and not only watch.
    pub gamepads: bool,
    pub on_event: Box<dyn Fn(HostEvent) + Send + Sync>,
}

/// An open room. Dropping it closes it.
pub struct Host {
    code: String,
    warnings: Vec<String>,
    audio: Option<Arc<GameAudio>>,
    tunnel: Option<TunnelHost>,
    door: Mutex<Door>,
    stop: CancellationToken,
    exited: CancellationToken,
}

/// Who comes and goes, as Sunshine's output tells: its API does not.
struct Door {
    log: PathBuf,
    read: u64,
    came: usize,
    left: usize,
}

impl Door {
    fn new(log: PathBuf) -> Self {
        Self { log, read: 0, came: 0, left: 0 }
    }

    /// How many are inside, once someone has come.
    fn inside(&mut self) -> Option<usize> {
        let mut new = vec![];
        let read = std::fs::File::open(&self.log).and_then(|mut f| {
            f.seek(SeekFrom::Start(self.read))?;
            f.read_to_end(&mut new)
        });
        if read.is_ok() {
            // The last line may be half written.
            new.truncate(new.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
            self.read += new.len() as u64;
            for l in String::from_utf8_lossy(&new).lines() {
                self.came += l.contains("CLIENT CONNECTED") as usize;
                self.left += l.contains("CLIENT DISCONNECTED") as usize;
            }
        }
        (self.came > 0).then(|| self.came.saturating_sub(self.left))
    }
}

/// Whether this system can host, and if not, why.
pub fn host_supported() -> Result<()> {
    if cfg!(target_os = "macos") {
        bail!("en macOS solo puedes unirte a salas: Sunshine no puede crear allí el mando del invitado");
    }
    Ok(())
}

impl Host {
    /// Starts Sunshine with a fresh identity and PIN and waits until it is
    /// ready to accept guests.
    pub fn start(opts: HostOptions, cancel: &Cancel) -> Result<Self> {
        host_supported()?;
        if opts.gamepads && !gamepads_ready() {
            bail!("este equipo aún no puede crear los mandos de tus invitados");
        }
        block_on(cancel, Self::open(opts))
    }

    async fn open(opts: HostOptions) -> Result<Self> {
        let port = net::free_port().await?;
        let pin = format!("{:04}", rand::rng().random_range(0..10000));
        let password = hex::encode(rand::random::<[u8; 16]>());
        let (audio, silent) = match blocking(GameAudio::start).await {
            Ok(a) => (Some(Arc::new(a)), None),
            Err(e) => (None, Some(e)),
        };
        let conf = write_config(&opts.dir, port, audio.is_some(), opts.gamepads)?;
        let conf = conf.to_str().context("ruta no válida")?;
        let sunshine = |args: &[&str]| {
            // On Linux, Sunshine keeps its files in this folder instead of
            // the user's own ~/.config/sunshine.
            opts.sunshine.command(args, &[("CONFIGURATION_DIRECTORY", &opts.dir)], Some(&opts.dir)).context("no se encuentra Sunshine")
        };

        // Sunshine stores a salted hash, so the API password is set with it.
        let creds = sunshine(&[conf, "--creds", API_USER, &password])?.kill_on_drop(true).output();
        let creds = tokio::time::timeout(Duration::from_secs(20), creds).await.context("Sunshine no responde")?;
        let creds = creds.context("no se pudo iniciar Sunshine")?;
        if !creds.status.success() {
            bail!("no se pudo preparar Sunshine:\n{}", tail(&[creds.stdout, creds.stderr].concat()));
        }

        let out = opts.dir.join("sunshine.out");
        let log = std::fs::File::create(&out)?;
        let mut child = sunshine(&[conf])?
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true)
            .spawn()
            .context("no se pudo iniciar Sunshine")?;
        let (stop, exited) = (CancellationToken::new(), CancellationToken::new());
        let (stopping, gone) = (stop.clone(), exited.clone().drop_guard());
        tokio::spawn(async move {
            let _gone = gone;
            if stopping.run_until_cancelled(child.wait()).await.is_none() {
                finish(&mut child).await;
            }
        });
        // From here on, dropping this closes everything.
        let door = Mutex::new(Door::new(out.clone()));
        let mut host = Self { code: String::new(), warnings: vec![], audio, tunnel: None, door, stop, exited };

        let api = Arc::new(Api::new(port, &password));
        host.wait_ready(&api, &out).await?;
        let mut invite = Invite { addrs: net::local_addrs(), port, pin: pin.clone(), tunnel: None };
        if invite.addrs.is_empty() {
            bail!("este equipo no está conectado a ninguna red");
        }
        if opts.server.trim().is_empty() {
            host.warnings.push("Solo entrarán amigos de tu red local o VPN. Para jugar por internet, configura un servidor de salas en Ajustes → Jugar con amigos.".into());
        } else {
            let secret: [u8; SECRET_LEN] = rand::random();
            match TunnelHost::start(&opts.server, &secret, port, Net::default()).await {
                Ok(t) => {
                    host.tunnel = Some(t);
                    invite.tunnel = Some(Meeting { secret, server: server::public(&opts.server) });
                }
                Err(e) => host.warnings.push(format!("Solo entrarán amigos de tu red local o VPN: {e:#}.")),
            }
        }
        host.code = invite.share()?;
        if let Some(e) = silent.filter(|_| cfg!(target_os = "linux")) {
            host.warnings.push(format!("Los invitados oirán todo el audio de tu equipo, no solo el del juego ({e})."));
        }
        if !opts.gamepads {
            host.warnings.push("En esta sala tus amigos ven y oyen el juego, pero no pueden jugar.".into());
        } else {
            host.warnings.extend(missing_driver(&api).await);
        }

        let done = host.exited.clone();
        let stop = host.stop.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = pair(&api, &pin, MAX_GUESTS, &opts.on_event) => {}
                _ = done.cancelled() => {}
                _ = stop.cancelled() => {}
            }
        });
        Ok(host)
    }

    /// Waits until Sunshine's API answers. On desktops that ask before
    /// sharing the screen this includes the time the user takes to accept.
    async fn wait_ready(&self, api: &Arc<Api>, out: &Path) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(90);
        while Instant::now() < deadline {
            sleep(Duration::from_millis(400)).await;
            if self.exited.is_cancelled() {
                bail!("Sunshine se cerró al arrancar:\n{}", tail(&std::fs::read(out).unwrap_or_default()));
            }
            if api.call("/api/config", None).await.is_ok() {
                return Ok(());
            }
        }
        bail!("Sunshine no respondió a tiempo. Si tu escritorio pidió permiso para compartir la pantalla, acéptalo y vuelve a intentarlo")
    }

    /// The link or code to share with guests.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Problems that do not prevent hosting.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// What the game's environment needs while this room is open: on Linux
    /// it sends the game's sound to the output guests hear, so they get only
    /// the game and not the rest of the host's desktop.
    pub fn game_env(&self) -> Vec<(String, String)> {
        self.audio.as_ref().map(|a| a.env()).unwrap_or_default()
    }

    /// Tells the room which process is the game, so its sound is the one
    /// guests hear.
    pub fn game_started(&self, pid: u32) {
        if let Some(a) = self.audio.clone() {
            std::thread::spawn(move || a.claim(pid));
        }
    }

    /// How many guests are in the room right now, once the first has come.
    pub fn inside(&self) -> Option<usize> {
        self.door.lock().unwrap().inside()
    }

    /// Whether Sunshine has stopped, asked to or not.
    pub fn ended(&self) -> bool {
        self.exited.is_cancelled()
    }

    /// Closes the room. Guests are disconnected and their pairing is
    /// forgotten: the next session starts from a clean state.
    pub fn close(self) {
        self.stop.cancel();
        runtime().block_on(async {
            if let Some(t) = &self.tunnel {
                t.close().await;
            }
            let _ = tokio::time::timeout(Duration::from_secs(6), self.exited.cancelled()).await;
        });
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(a) = self.audio.take() {
            a.stop();
        }
    }
}

/// Writes Sunshine's files for this session and returns the path of its
/// settings. Pairings from earlier sessions are discarded.
fn write_config(dir: &Path, port: u16, game_audio: bool, gamepads: bool) -> Result<PathBuf> {
    let dir = dir.join("sunshine");
    std::fs::create_dir_all(&dir)?;
    let file = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
    let state = dir.join("sunshine_state.json");
    if state.exists() {
        std::fs::remove_file(&state)?;
    }
    let apps = json!({ "env": {}, "apps": [{ "name": APP, "image-path": "desktop.png" }] });
    std::fs::write(dir.join("apps.json"), serde_json::to_vec_pretty(&apps)?)?;
    let mut lines = vec![
        format!("sunshine_name = {APP}"),
        format!("port = {port}"),
        // Guests from other networks come through the tunnel; no ports are
        // opened on the router.
        "upnp = disabled".into(),
        // The web UI and its API answer to this computer only.
        "origin_web_ui_allowed = pc".into(),
        // Guests bring a gamepad; they must not type or click on the host.
        "keyboard = disabled".into(),
        "mouse = disabled".into(),
        format!("controller = {}", if gamepads { "enabled" } else { "disabled" }),
        "system_tray = disabled".into(),
        format!("file_apps = {}", file("apps.json")),
        format!("file_state = {}", file("sunshine_state.json")),
        format!("credentials_file = {}", file("sunshine_state.json")),
        format!("log_path = {}", file("sunshine.log")),
    ];
    if game_audio {
        // Only the game's output, not everything the host's speakers play.
        lines.push(format!("audio_sink = {}", crate::audio::SINK));
    }
    if cfg!(target_os = "linux") {
        // An Xbox gamepad is the one every emulator understands.
        lines.push("gamepad = xone".into());
        let env = |k| std::env::var(k).unwrap_or_default();
        if captures_like_wlroots(&env("WAYLAND_DISPLAY"), &env("XDG_CURRENT_DESKTOP")) {
            lines.push("capture = wlr".into());
        }
    }
    let conf = dir.join("sunshine.conf");
    paths::write_atomic(&conf, (lines.join("\n") + "\n").as_bytes())?;
    Ok(conf)
}

/// These desktops can be captured without the screen-sharing prompt Sunshine
/// would otherwise open on every start.
fn captures_like_wlroots(wayland: &str, desktop: &str) -> bool {
    let desktop = desktop.to_lowercase();
    !wayland.is_empty() && ["hyprland", "sway", "river", "wayfire", "labwc", "niri"].iter().any(|d| desktop.contains(d))
}

/// Sunshine's local API.
struct Api {
    agent: ureq::Agent,
    base: String,
    auth: String,
}

impl Api {
    fn new(port: u16, password: &str) -> Self {
        // Its certificate is self-signed; it is only reached over loopback.
        let tls = ureq::tls::TlsConfig::builder().disable_verification(true).build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .proxy(None)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(5)));
        Self {
            agent: config.build().into(),
            base: format!("https://127.0.0.1:{}", port + 1),
            auth: format!("Basic {}", STANDARD.encode(format!("{API_USER}:{password}"))),
        }
    }

    /// Sends a GET request, or a POST when there is a body.
    async fn call(self: &Arc<Self>, path: &'static str, body: Option<Value>) -> Result<Value> {
        let api = self.clone();
        blocking(move || {
            let url = format!("{}{path}", api.base);
            let mut r = match body {
                Some(b) => {
                    let r = api.agent.post(url).header("Authorization", &api.auth).header("Content-Type", "application/json");
                    r.send(b.to_string())?
                }
                None => api.agent.get(url).header("Authorization", &api.auth).call()?,
            };
            let status = r.status().as_u16();
            let json = r.body_mut().read_to_string().ok().and_then(|b| serde_json::from_str(&b).ok());
            match (status, json) {
                // A rejected request (such as a wrong PIN) still carries an
                // answer.
                (200 | 400 | 409, Some(v)) => Ok(v),
                _ => Err(anyhow!("Sunshine respondió HTTP {status}")),
            }
        })
        .await
    }
}

/// Accepts every pairing request with the session's PIN. Sunshine and
/// Moonlight then check that the guest typed the same one; a guest who did
/// not fails there and counts toward the lock.
async fn pair(api: &Arc<Api>, pin: &str, max: usize, on_event: &(dyn Fn(HostEvent) + Send + Sync)) {
    let (mut guests, mut failed, mut names) = (0, 0, Vec::new());
    while guests < max && failed < MAX_FAILED {
        sleep(Duration::from_secs(1)).await;
        let (name, paired) = match api.call("/api/pin", None).await {
            Ok(v) if v["pairings"].is_array() => {
                let Some(p) = v["pairings"].as_array().and_then(|p| p.first()) else { continue };
                let name = unique_name(&guest_name(p["name"].as_str().unwrap_or_default()), &names);
                let req = json!({ "pairing_id": p["id"], "pin": pin, "name": shown(&name, guests) });
                let Ok(r) = api.call("/api/pin", Some(req)).await else { continue };
                (name, r["status"] == true)
            }
            // Sunshine 2025 and earlier do not list who is waiting, only
            // answer whether someone was.
            _ => {
                let before = clients(api).await;
                let req = json!({ "pin": pin, "name": shown("", guests) });
                let Ok(r) = api.call("/api/pin", Some(req)).await else { continue };
                if r["status"] != true {
                    continue;
                }
                // They also give up on a pairing asked about again too soon.
                sleep(Duration::from_secs(6)).await;
                (String::new(), clients(api).await > before)
            }
        };
        if paired {
            guests += 1;
            if !name.is_empty() {
                names.push(name.clone());
            }
            on_event(HostEvent::Guest(guests, name));
        } else {
            failed += 1;
        }
    }
    if failed >= MAX_FAILED {
        on_event(HostEvent::Locked);
    }
}

fn shown(name: &str, guests: usize) -> String {
    if name.is_empty() { format!("Invitado {}", guests + 1) } else { name.into() }
}

/// How many guests Sunshine has paired.
async fn clients(api: &Arc<Api>) -> usize {
    let v = api.call("/api/clients/list", None).await.unwrap_or_default();
    v["named_certs"].as_array().map_or(0, Vec::len)
}

/// Reports a missing gamepad driver on Windows, where Sunshine needs one to
/// create the guest's.
async fn missing_driver(api: &Arc<Api>) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let v = api.call("/api/virtual-input/status", None).await.ok()?;
    let hid = &v["virtualhid"];
    let usable = hid["installed"] == true || hid["requires_installed_driver"] == false;
    if v["vigembus"]["installed"] == true || usable {
        return None;
    }
    Some("Windows aún no puede crear los mandos de tus invitados. Cierra la sala, instala «Mandos de tus invitados» en Ajustes › Complementos y ábrela de nuevo.".into())
}

/// The end of a program's output.
pub(crate) fn tail(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let s = s.trim();
    match s.char_indices().rev().nth(600) {
        Some((i, _)) => format!("…{}", &s[i..]),
        None => s.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture() {
        assert!(captures_like_wlroots("wayland-1", "Hyprland") && captures_like_wlroots("wayland-0", "sway:wlroots"));
        assert!(!captures_like_wlroots("wayland-0", "GNOME") && !captures_like_wlroots("", "Hyprland"));
    }

    /// A Sunshine API that answers each request with `answer(path, body)`.
    async fn fake_api(answer: impl Fn(&str, &str) -> Option<Value> + Send + Sync + 'static) -> Arc<Api> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let mut b = Vec::new();
                let (head, body) = loop {
                    c.read_buf(&mut b).await.unwrap();
                    let s = String::from_utf8_lossy(&b).to_lowercase();
                    let Some((h, _)) = s.split_once("\r\n\r\n") else { continue };
                    let len = h.lines().find_map(|l| l.strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
                    if b.len() >= h.len() + 4 + len {
                        break (h.to_string(), String::from_utf8_lossy(&b[h.len() + 4..]).into_owned());
                    }
                };
                let path = head.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
                assert!(head.contains("authorization: basic zw11ahviong="), "{head}"); // emuhub:x, in lower case
                let (status, body) = answer(&path, &body).map_or((404, "no".into()), |v| (200, v.to_string()));
                let r = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                c.write_all(r.as_bytes()).await.unwrap();
            }
        });
        Arc::new(Api { base, ..Api::new(1, "x") })
    }

    async fn events(api: Arc<Api>, max: usize) -> Vec<HostEvent> {
        let seen = std::sync::Mutex::new(vec![]);
        let on = |e| seen.lock().unwrap().push(e);
        let run = pair(&api, "0420", max, &on);
        tokio::time::timeout(Duration::from_secs(30), run).await.unwrap();
        seen.into_inner().unwrap()
    }

    #[tokio::test]
    async fn pairs_guests() {
        let asked = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let log = asked.clone();
        // Two guests called the same, one with a wrong PIN and one unnamed.
        let queue = std::sync::Mutex::new(vec!["roth", "Ana", "Pepe", "Ana"]);
        let api = fake_api(move |r, body| {
            let mut q = queue.lock().unwrap();
            match r {
                "get /api/pin" => Some(json!({"pairings": q.last().map(|n| json!({"id": n, "name": n})).into_iter().collect::<Vec<_>>()})),
                "post /api/pin" => {
                    log.lock().unwrap().push(serde_json::from_str(body).unwrap());
                    Some(json!({"status": q.pop() != Some("Pepe")}))
                }
                _ => None,
            }
        });
        let guest = |n, name: &str| HostEvent::Guest(n, name.into());
        assert_eq!(events(api.await, 3).await, [guest(1, "Ana"), guest(2, "Ana (2)"), guest(3, "")]);
        let asked = asked.lock().unwrap();
        assert_eq!(asked[0], json!({"pairing_id": "Ana", "pin": "0420", "name": "Ana"}));
        assert_eq!(asked[3]["name"], "Invitado 3");
    }

    #[test]
    fn counts_who_is_inside() {
        use std::io::Write;
        let f = tempfile::NamedTempFile::new().unwrap();
        let mut d = Door::new(f.path().into());
        let write = |s: &str| f.as_file().write_all(s.as_bytes()).unwrap();
        write("[..]: Info: Configuration UI available\n");
        assert_eq!(d.inside(), None);
        write("[..]: Info: CLIENT CONNECTED\r\n[..]: Info: CLIENT CONNECTED\n[..]: Info: CLIENT DISC");
        assert_eq!(d.inside(), Some(2));
        write("ONNECTED\n");
        assert_eq!((d.inside(), d.inside()), (Some(1), Some(1)));
    }

    /// Sunshine 2025 has no list of who is waiting.
    #[tokio::test]
    async fn pairs_guests_of_older_versions() {
        let paired = std::sync::Mutex::new(0);
        let api = fake_api(move |r, _| match r {
            "post /api/pin" => {
                *paired.lock().unwrap() += 1;
                Some(json!({"status": *paired.lock().unwrap() > 1}))
            }
            "get /api/clients/list" => Some(json!({"named_certs": vec![json!({}); *paired.lock().unwrap() / 2]})),
            _ => None,
        });
        assert_eq!(events(api.await, 1).await, [HostEvent::Guest(1, String::new())]);
    }

    #[tokio::test]
    async fn locks_after_wrong_pins() {
        let api = fake_api(|r, _| match r {
            "get /api/pin" => Some(json!({"pairings": [{"id": "1", "name": "x"}]})),
            _ => Some(json!({"status": false})),
        });
        assert_eq!(events(api.await, 4).await, [HostEvent::Locked]);
    }

    #[test]
    fn configuration() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("sunshine")).unwrap();
        std::fs::write(d.path().join("sunshine/sunshine_state.json"), "old").unwrap();
        let conf = std::fs::read_to_string(write_config(d.path(), 48089, true, true).unwrap()).unwrap();
        for l in ["port = 48089", "keyboard = disabled", "controller = enabled", "audio_sink = emuhub_juego"] {
            assert!(conf.lines().any(|x| x == l), "{l}");
        }
        assert!(!d.path().join("sunshine/sunshine_state.json").exists());
        let conf = std::fs::read_to_string(write_config(d.path(), 1, false, false).unwrap()).unwrap();
        assert!(conf.contains("controller = disabled"));
    }
}

//! Starting a game and waiting for it to end.

use crate::{app::App, room::Room, sound::Sound, ui::{self, human}};
use emuhub_core::{Emulator, Game, emulator::Invocation, launch::{self, Refusal}, players::players, prepare, store};
use std::{io::Read, process::{Child, Stdio}, thread, time::{Duration, Instant}};

/// The game being played.
pub struct Running {
    pub id: String,
    pub emulator: String,
    pub since: Instant,
    pid: u32,
    /// The user already asked it to close once.
    pub asked: bool,
    /// How many places play, if they were handed out.
    pub seats: usize,
}

/// An emulator that fails this soon was not configured right.
const TOO_SOON: Duration = Duration::from_secs(5);
/// How much of an emulator's last words to keep.
const LAST_WORDS: usize = 4096;

impl App {
    pub fn refused(&mut self, r: Refusal) {
        self.fail(&r);
        // To where it is solved.
        if let Refusal::Setup { console, .. } = r && let Some(c) = emuhub_core::console(&console) {
            match self.store.console_emulator(&console) {
                None => self.open(ui::emulators::Add::new(Some(c.id))),
                Some(_) => self.open(ui::settings::ConsolePage::new(c)),
            }
        }
    }

    /// Plays a game, once everybody has a place if more than one may want to.
    pub fn play(&mut self, id: &str) {
        if self.running.is_some() || self.launching || matches!(self.room, Room::Guest(_)) {
            return;
        }
        let Some(game) = self.store.game(id).cloned() else { return };
        let e = self.store.emulator_for(&game);
        let limits = players(&game, e);
        let max = game.players.map_or(limits.usual, |n| (n as usize).clamp(1, limits.top));
        if !self.room.hosting() && (self.seats.own_pads() < 2 || max < 2) {
            return self.launch(game, None);
        }
        // Now, and not when everybody is waiting.
        match launch::can_play(&game, e) {
            Err(r) => self.refused(r),
            Ok(e) => {
                let decides = prepare::seats_players(e);
                self.open(ui::seats::SeatsPage::new(game, limits, max, (!decides).then(|| e.name.clone())));
            }
        }
    }

    /// Opens a game. `seats` is how many of the places play, if they were
    /// handed out.
    pub fn launch(&mut self, game: Game, seats: Option<usize>) {
        self.turn(Sound::Ok);
        self.launching = true;
        self.opening = Some(game.id.clone());
        let emulator = self.store.emulator_for(&game).cloned();
        let tasks = self.tasks.clone();
        self.spawn(move || {
            let ready = launch::prepare_game(&game, emulator.as_ref(), |name| {
                let text = format!("Instalando el firmware de PS3 en {name}. Sigue las instrucciones de su ventana.");
                tasks.send(|app| app.say(text));
            });
            move |app: &mut App| {
                (app.launching, app.opening) = (false, None);
                match (ready, emulator) {
                    (Err(r), _) => app.refused(r),
                    (Ok(run), Some(e)) => {
                        if let Err(err) = app.start(&game, run, e, seats) {
                            app.fail(format!("{err:#}"));
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    fn start(&mut self, game: &Game, mut run: Invocation, e: Emulator, seats: Option<usize>) -> anyhow::Result<()> {
        // Whose each gamepad is only holds for this game.
        let seated = seats.is_some() && prepare::seats_players(&e);
        if let Some(max) = seats.filter(|_| seated) {
            prepare::apply_seats(&e, &game.console, &self.seats.players(max), &mut run).map_err(|e| e.context("no se pudo dar a cada jugador su mando"))?;
        }
        let emulator = e.clone();
        let restore = move || {
            if seated && let Err(err) = prepare::restore_seats(&emulator) {
                log::warn!("no se pudo restaurar la configuración de {}: {err:#}", emulator.name);
            }
        };
        let mut command = run.to_command();
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let room = self.room.host();
        if let Some(h) = &room {
            command.envs(h.lock().unwrap().iter().flat_map(|h| h.game_env()));
        }
        let mut child = match command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(err) => {
                restore();
                anyhow::bail!("no se pudo iniciar {}: {err}", e.name);
            }
        };
        let pid = child.id();
        if let Some(h) = &room && let Some(h) = &*h.lock().unwrap() {
            h.game_started(pid);
        }
        self.running = Some(Running { id: game.id.clone(), emulator: e.name, since: Instant::now(), pid, asked: false, seats: seats.unwrap_or_default() });
        self.input.mute(true);
        let r = self.store.update_game(&game.id, |g| g.last_played = store::now());
        self.check(r);
        self.hide_window();

        let (id, tasks) = (game.id.clone(), self.tasks.clone());
        thread::spawn(move || {
            let start = Instant::now();
            let problem = wait(&mut child, start);
            restore();
            let played = start.elapsed().as_secs() as i64;
            tasks.send(move |app| app.finished(&id, played, problem));
        });
        Ok(())
    }

    fn finished(&mut self, id: &str, played: i64, problem: Option<String>) {
        // Closed by force is not a problem of the emulator's.
        let asked = self.running.take().is_some_and(|r| r.asked);
        let problem = problem.filter(|_| !asked);
        self.input.mute(false);
        let r = self.store.update_game(id, |g| g.play_seconds += played);
        self.check(r);
        self.library_changed();
        self.show_window();
        match problem {
            Some(p) => self.fail(format!("El emulador se cerró con un error: {p}")),
            None if played >= 60 => self.say(format!("Sesión de {}", human::playtime(played))),
            None => {}
        }
    }

    /// Asks the emulator to close; the second time, makes it.
    pub fn stop_game(&mut self) {
        let Some(r) = &mut self.running else { return };
        kill(r.pid, std::mem::replace(&mut r.asked, true));
    }
}

/// Waits for the emulator and returns what went wrong, if it failed at once.
fn wait(child: &mut Child, start: Instant) -> Option<String> {
    let mut words: Vec<u8> = vec![];
    if let Some(mut err) = child.stderr.take() {
        let mut buf = [0; 4096];
        while let Ok(n @ 1..) = err.read(&mut buf) {
            words.extend(&buf[..n]);
            words.drain(..words.len().saturating_sub(LAST_WORDS));
        }
    }
    let status = child.wait();
    if start.elapsed() >= TOO_SOON || status.as_ref().is_ok_and(|s| s.success()) {
        return None;
    }
    let words = String::from_utf8_lossy(&words);
    let last: Vec<&str> = words.trim().lines().rev().take(4).collect();
    Some(if last.is_empty() {
        status.map_or_else(|e| e.to_string(), |s| s.to_string())
    } else {
        last.into_iter().rev().collect::<Vec<_>>().join("\n")
    })
}

#[cfg(unix)]
fn kill(pid: u32, force: bool) {
    // To its whole group: it may have been opened by a script.
    // SAFETY: only sends a signal. `running` is cleared as soon as the child
    // is gone, long before its id could belong to another process.
    unsafe { libc::kill(-(pid as i32), if force { libc::SIGKILL } else { libc::SIGINT }) };
}

#[cfg(windows)]
fn kill(pid: u32, force: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = std::process::Command::new("taskkill");
    c.args(["/T", "/PID", &pid.to_string()]).creation_flags(CREATE_NO_WINDOW);
    if force {
        c.arg("/F");
    }
    if let Err(e) = c.spawn() {
        log::warn!("no se pudo cerrar el juego: {e}");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(script: &str) -> Option<String> {
        let mut c = Command::new("sh").args(["-c", script]).stderr(Stdio::piped()).spawn().unwrap();
        wait(&mut c, Instant::now())
    }

    #[test]
    fn closes_what_a_script_opened() {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("sh").args(["-c", "sleep 30; true"]).stderr(Stdio::piped()).process_group(0).spawn().unwrap();
        thread::sleep(Duration::from_millis(200));
        let start = Instant::now();
        kill(c.id(), true);
        wait(&mut c, start);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn last_words() {
        assert_eq!(run("echo uno >&2; echo 'falta la BIOS' >&2; exit 3").unwrap(), "uno\nfalta la BIOS");
        assert!(run("exit 3").unwrap().contains('3'));
        assert_eq!(run("echo aviso >&2"), None);
        let long = run("yes xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx | head -n 5000 >&2; exit 1").unwrap();
        assert!(long.len() < LAST_WORDS && long.lines().count() == 4);
    }
}

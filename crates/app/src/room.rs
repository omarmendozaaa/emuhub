//! Playing with friends: opening a room for a game or joining one.

use crate::{app::{App, Panel}, sound::Sound, ui};
use emuhub_core::{Game, launch::Refusal, paths, prepare};
use emuhub_remote::{self as remote, Cancel, Guest, GuestOptions, Host, HostEvent, HostOptions, MOONLIGHT, Player, SUNSHINE, Seat};
use std::{path::PathBuf, sync::{Arc, Mutex}, thread, time::Duration};

/// The open room, shared with the thread that waits for the game.
pub type HostSlot = Arc<Mutex<Option<Host>>>;

#[derive(Default)]
pub enum Room {
    #[default]
    None,
    Host(HostRoom),
    Guest(GuestRoom),
}

/// A room on this computer.
pub struct HostRoom {
    pub game: String,
    pub host_plays: bool,
    pub seats: Vec<Seat>,
    /// EmuHub assigns each seat's gamepad in the emulator. Without it the
    /// emulator numbers players as their gamepads show up.
    pub seat_control: bool,
    pub multitap: bool,
    /// What to send to the guests; empty while the room is opening.
    pub code: String,
    pub warnings: Vec<String>,
    /// The seat being moved.
    pub moving: Option<usize>,
    slot: HostSlot,
    cancel: Cancel,
    pads_at_open: usize,
    /// Gamepads of the host and of the guests.
    pub pads: (usize, usize),
}

/// A friend's room.
pub struct GuestRoom {
    /// What is happening, until the game shows up.
    pub status: String,
    pub playing: bool,
    cancel: Cancel,
}

/// What a room for a game can be like.
#[derive(Clone, Copy)]
pub struct Limits {
    pub most: usize,
    pub seat_control: bool,
    /// Above this many players the emulator's multitap is used; 0 for never.
    pub multitap_over: usize,
}

/// What the host chooses before opening a room.
pub struct Setup {
    pub game: String,
    pub limits: Limits,
    pub host_plays: bool,
    pub players: usize,
}

impl Setup {
    /// The fewest and the most players.
    pub fn range(&self) -> (usize, usize) {
        let clamp = |n| remote::clamp_players(n, self.host_plays, self.limits.most);
        (clamp(0), clamp(usize::MAX))
    }
}

/// Takes the room out of its slot, without holding on to it.
pub fn take(slot: &HostSlot) -> Option<Host> {
    slot.lock().unwrap().take()
}

/// How often an open room looks at who is ready and what is still running.
const TICK: Duration = Duration::from_millis(500);

impl Room {
    pub fn open(&self) -> bool {
        !matches!(self, Room::None)
    }

    /// The room of this computer, once open.
    pub fn host(&self) -> Option<HostSlot> {
        match self {
            Room::Host(h) => Some(h.slot.clone()),
            _ => None,
        }
    }

    /// Closes whatever is open and waits for it.
    pub fn shut(&mut self) {
        match std::mem::take(self) {
            Room::Host(h) => {
                h.cancel.cancel();
                if let Some(h) = take(&h.slot) {
                    h.close();
                }
            }
            Room::Guest(g) => {
                g.cancel.cancel();
                // Its thread closes Moonlight.
                thread::sleep(Duration::from_millis(600));
            }
            Room::None => {}
        }
    }
}

impl HostRoom {
    /// The players whose gamepad has not shown up yet.
    pub fn waiting(&self) -> Vec<&Player> {
        self.seats.iter().flatten().filter(|p| remote::ready(p, self.pads.0, self.pads.1).is_none()).collect()
    }

    pub fn all_ready(&self) -> bool {
        remote::all_ready(&self.seats, self.pads.0, self.pads.1)
    }
}

/// Where a session keeps its files.
fn session_dir() -> PathBuf {
    paths::data_dir().join("remote").join("host")
}

impl App {
    fn limits(&self, g: &Game) -> Limits {
        let e = self.store.emulator_for(g);
        let seats = e.map_or(0, prepare::max_seats);
        let most = if seats > 0 { seats } else { emuhub_core::console(&g.console).map_or(2, |c| c.max_players as usize) };
        Limits {
            most: most.min(remote::MAX_SEATS),
            seat_control: seats > 0,
            multitap_over: e.map_or(0, prepare::multitap_over),
        }
    }

    /// Why this computer cannot open rooms, if it cannot.
    pub fn cannot_host(&self) -> Option<String> {
        if let Err(e) = remote::host_supported() {
            return Some(format!("{e:#}"));
        }
        SUNSHINE.find(&self.store.settings().sunshine, &self.system).is_none().then(|| "Para crear salas necesitas Sunshine: instálalo o indica dónde está en Ajustes › Jugar con amigos".into())
    }

    pub fn cannot_join(&self) -> Option<String> {
        MOONLIGHT.find(&self.store.settings().moonlight, &self.system).is_none().then(|| "Para unirte a salas necesitas Moonlight: instálalo o indica dónde está en Ajustes › Jugar con amigos".into())
    }

    /// Asks who plays before opening a room for a game.
    pub fn invite(&mut self, id: &str) {
        if self.running.is_some() || self.launching || self.room.open() {
            return;
        }
        let Some(g) = self.store.game(id).cloned() else { return };
        if let Some(why) = self.cannot_host() {
            self.fail(why);
            return self.open_settings(ui::settings::Section::Friends);
        }
        self.sound(Sound::Ok);
        self.panel = Panel::Setup(Setup { limits: self.limits(&g), game: g.id, host_plays: true, players: 2 });
        ui::focus_first(&self.ctx);
    }

    /// Opens the room: this screen starts being shared. The game starts
    /// later, from the room, so the host can wait for the guests.
    pub fn open_room(&mut self, s: Setup) {
        self.panel = Panel::None;
        let Some(g) = self.store.game(&s.game).cloned() else { return };
        // Fail now, not with a guest waiting, if the game has no emulator.
        if let Some(message) = match self.store.emulator_for(&g) {
            None => Some(format!("Añade un emulador para jugar a {}", g.title)),
            Some(e) => e.problem(Some(&g.console)),
        } {
            return self.refused(Refusal::Setup { console: g.console, message });
        }
        let Some(sunshine) = SUNSHINE.find(&self.store.settings().sunshine, &self.system) else { return };
        let players = remote::clamp_players(s.players, s.host_plays, s.limits.most);
        let (cancel, slot) = (Cancel::new(), HostSlot::default());
        let pads = remote::gamepads();
        self.room = Room::Host(HostRoom {
            game: g.id.clone(),
            host_plays: s.host_plays,
            seats: remote::new_seats(players, s.host_plays),
            seat_control: s.limits.seat_control,
            multitap: s.limits.multitap_over > 0 && players > s.limits.multitap_over,
            code: String::new(),
            warnings: vec![],
            moving: None,
            slot: slot.clone(),
            cancel: cancel.clone(),
            pads_at_open: pads,
            pads: (pads, 0),
        });
        ui::focus_first(&self.ctx);
        self.sound(Sound::Ok);

        let settings = self.store.settings();
        let server = remote::with_key(&settings.remote_server, &settings.remote_key);
        let (tasks, events) = (self.tasks.clone(), self.tasks.clone());
        let mine = cancel.clone();
        thread::spawn(move || {
            let host = Host::start(
                HostOptions {
                    sunshine,
                    dir: session_dir(),
                    server,
                    guests: remote::guest_seats(players, s.host_plays),
                    on_event: Box::new(move |e| events.send(move |app| app.room_event(e))),
                },
                &cancel,
            );
            let host = match host {
                Ok(h) if cancel.is_cancelled() => return h.close(),
                Ok(h) => h,
                Err(e) => {
                    return tasks.send(move |app| {
                        if !mine.is_cancelled() {
                            app.room = Room::None;
                            app.fail(format!("No se pudo abrir la sala: {e:#}"));
                        }
                    });
                }
            };
            let (code, warnings) = (host.code().to_string(), host.warnings().to_vec());
            *slot.lock().unwrap() = Some(host);
            // Closed at the very last moment: nobody else will do it.
            if cancel.is_cancelled() && let Some(h) = take(&slot) {
                return h.close();
            }
            tasks.send(move |app| {
                if let Room::Host(r) = &mut app.room {
                    (r.code, r.warnings) = (code, warnings);
                    ui::focus_first(&app.ctx);
                }
            });
            loop {
                thread::sleep(TICK);
                let ended = slot.lock().unwrap().as_ref().map(|h| h.ended());
                match ended {
                    _ if cancel.is_cancelled() => return,
                    // The game ended and took the room with it.
                    None => return,
                    Some(true) => {
                        return tasks.send(|app| {
                            if matches!(app.room, Room::Host(_)) {
                                app.close_room();
                                app.fail("La sala se cerró inesperadamente: Sunshine dejó de funcionar");
                            }
                        });
                    }
                    Some(false) => tasks.send(|app| app.count_pads()),
                }
            }
        });
    }

    /// Looks at which gamepads have shown up. Until the game starts, the
    /// host's are counted again too: the emulator numbers the guests' after
    /// them.
    fn count_pads(&mut self) {
        let running = self.running.is_some();
        if let Room::Host(r) = &mut self.room {
            r.pads = remote::pad_counts(r.pads_at_open);
            if cfg!(target_os = "linux") && !running {
                r.pads_at_open = r.pads.0;
            }
        }
    }

    fn room_event(&mut self, e: HostEvent) {
        let Room::Host(r) = &mut self.room else { return };
        match e {
            HostEvent::Guest(n, name) => {
                remote::seat_guest(&mut r.seats, n, &name);
                let who = Player::Guest(n, name);
                let seat = r.seats.iter().position(|s| s.as_ref() == Some(&who));
                let late = self.running.is_some() && {
                    let g = self.store.game(&r.game);
                    g.and_then(|g| self.store.emulator_for(g)).and_then(|e| e.profile()).is_some_and(|p| p.pads_at_start)
                };
                match seat {
                    _ if late => self.fail(format!("{} se ha unido con el juego en marcha: el emulador no verá su mando hasta que reinicies el juego", who.label())),
                    Some(i) => self.say(format!("{} se ha unido: jugador {}", who.label(), i + 1)),
                    None => self.say("Un invitado se ha unido a la sala"),
                }
            }
            HostEvent::Locked => r.warnings.push("La sala dejó de aceptar invitados tras varios códigos incorrectos. Ciérrala y ábrela de nuevo para invitar a alguien más.".into()),
        }
    }

    /// Whether the game of the open room can start. An emulator that only
    /// sees the gamepads present at the start would leave out a guest whose
    /// gamepad has not shown up.
    pub fn room_ready(&mut self, game: &str) -> Result<(), String> {
        self.count_pads();
        let Room::Host(r) = &self.room else { return Ok(()) };
        if r.game != game || r.all_ready() {
            return Ok(());
        }
        let missing: Vec<String> = r.waiting().into_iter().map(|p| p.label()).collect();
        Err(if missing.is_empty() {
            "aún no hay nadie sentado para jugar".into()
        } else {
            format!("aún no están listos todos los jugadores: falta el mando de {} (que pulse un botón de su mando)", missing.join(", "))
        })
    }

    /// The gamepad of each seat, when EmuHub assigns them.
    pub fn room_seats(&self, game: &str) -> Option<Vec<Option<usize>>> {
        match &self.room {
            Room::Host(r) if r.game == game && r.seat_control => Some(remote::pad_indexes(&r.seats, r.pads_at_open)),
            _ => None,
        }
    }

    /// Closes the room of this computer. A running game keeps going.
    pub fn close_room(&mut self) {
        if let Room::Host(h) = std::mem::take(&mut self.room) {
            h.cancel.cancel();
            thread::spawn(move || {
                if let Some(h) = take(&h.slot) {
                    h.close();
                }
            });
        }
    }

    /// Goes into a friend's room.
    pub fn join(&mut self, code: &str) {
        let code = code.trim().to_string();
        if let Err(e) = remote::Invite::decode(&code) {
            return self.fail(format!("{e:#}"));
        }
        let s = self.store.settings();
        let Some(moonlight) = MOONLIGHT.find(&s.moonlight, &self.system) else {
            let why = self.cannot_join().unwrap_or_default();
            return self.fail(why);
        };
        let name = match remote::clean_name(&s.remote_name) {
            n if n.is_empty() => remote::default_name(),
            n => n,
        };
        let (hd, cancel, tasks) = (s.remote_hd, Cancel::new(), self.tasks.clone());
        self.panel = Panel::None;
        self.room = Room::Guest(GuestRoom { status: "Buscando la sala…".into(), playing: false, cancel: cancel.clone() });
        self.sound(Sound::Ok);
        thread::spawn(move || {
            let on_status = tasks.clone();
            let status = move |text: &str| {
                let text = text.to_string();
                on_status.send(move |app| {
                    if let Room::Guest(g) = &mut app.room {
                        g.status = text;
                    }
                });
            };
            let guest = Guest::join(&code, GuestOptions { moonlight, hd, name, status: Box::new(status) }, &cancel);
            let end = match guest {
                Err(_) if cancel.is_cancelled() => None,
                Err(e) => Some(format!("{e:#}")),
                Ok(guest) => {
                    tasks.send(|app| {
                        if let Room::Guest(g) = &mut app.room {
                            g.playing = true;
                            app.input.mute(true);
                            app.hide_window();
                        }
                    });
                    let end = loop {
                        if cancel.is_cancelled() {
                            break None;
                        }
                        // Moonlight reports connection problems in its own
                        // window.
                        if let Some(why) = guest.ended() {
                            break why;
                        }
                        thread::sleep(Duration::from_millis(300));
                    };
                    guest.close();
                    end
                }
            };
            tasks.send(move |app| {
                app.room = Room::None;
                app.input.mute(false);
                app.show_window();
                if let Some(e) = end {
                    app.fail(e);
                }
            });
        });
    }

    /// Leaves a friend's room, or stops trying to get in.
    pub fn leave(&mut self) {
        if let Room::Guest(g) = &mut self.room {
            g.cancel.cancel();
            g.status = "Saliendo…".into();
            g.playing = false;
        }
    }
}

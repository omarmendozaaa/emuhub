//! Playing with friends: opening a room or joining one. A room lasts for as
//! many games as they want.

use crate::{app::App, sound::Sound, ui};
use emuhub_core::paths;
use emuhub_remote::{self as remote, Cancel, Guest, GuestOptions, Host, HostEvent, HostOptions, MOONLIGHT, SUNSHINE, Tool};
use std::{path::PathBuf, sync::{Arc, Mutex}, thread, time::Duration};

/// The open room, shared with the thread that starts it.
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
    /// What to send to the guests; empty while the room is opening.
    pub code: String,
    pub warnings: Vec<String>,
    /// Guests play, and not only watch.
    pub gamepads: bool,
    slot: HostSlot,
    cancel: Cancel,
}

/// A friend's room.
pub struct GuestRoom {
    /// What is happening, until their screen shows up.
    pub status: String,
    pub playing: bool,
    cancel: Cancel,
}

/// How often an open room looks at who is in and what is still running.
const TICK: Duration = Duration::from_millis(500);

fn take(slot: &HostSlot) -> Option<Host> {
    slot.lock().unwrap().take()
}

impl Room {
    pub fn open(&self) -> bool {
        !matches!(self, Room::None)
    }

    /// Whether friends see this screen.
    pub fn hosting(&self) -> bool {
        matches!(self, Room::Host(_))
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

/// Where a session keeps its files.
fn session_dir() -> PathBuf {
    paths::data_dir().join("remote").join("host")
}

impl App {
    /// The program that shares this screen, if there is one.
    pub fn sunshine(&self) -> Option<Tool> {
        SUNSHINE.find(&self.store.settings().sunshine)
    }

    /// The program that shows a friend's screen, if there is one.
    pub fn moonlight(&self) -> Option<Tool> {
        MOONLIGHT.find(&self.store.settings().moonlight)
    }

    /// Goes to the room of this computer, opening it if there is none. It may
    /// be for a game already chosen.
    pub fn invite(&mut self, game: Option<String>) {
        if self.running.is_some() || self.launching || matches!(self.room, Room::Guest(_)) {
            return;
        }
        if !self.room.hosting() {
            if let Err(e) = remote::host_supported() {
                return self.fail(format!("{e:#}"));
            }
            if self.sunshine().is_none() || !remote::gamepads_ready() {
                return self.open(ui::rooms::FirstRoom::new(game));
            }
            self.open_room(true);
        }
        self.open(ui::rooms::RoomPage::new(game));
    }

    /// Opens the room: this screen starts being shared. Without gamepads,
    /// guests only watch.
    pub fn open_room(&mut self, gamepads: bool) {
        let Some(sunshine) = self.sunshine() else { return };
        let (cancel, slot) = (Cancel::new(), HostSlot::default());
        self.room = Room::Host(HostRoom { code: String::new(), warnings: vec![], gamepads, slot: slot.clone(), cancel: cancel.clone() });
        self.seats.open_room();

        let settings = self.store.settings();
        let server = remote::with_key(&settings.remote_server, &settings.remote_key);
        let (tasks, events) = (self.tasks.clone(), self.tasks.clone());
        let mine = cancel.clone();
        thread::spawn(move || {
            let host = Host::start(
                HostOptions { sunshine, dir: session_dir(), server, gamepads, on_event: Box::new(move |e| events.send(move |app| app.room_event(e))) },
                &cancel,
            );
            let host = match host {
                Ok(h) if cancel.is_cancelled() => return h.close(),
                Ok(h) => h,
                Err(e) => {
                    return tasks.send(move |app| {
                        if !mine.is_cancelled() {
                            app.close_room();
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
                }
            });
            let mut before = None;
            loop {
                thread::sleep(TICK);
                let Some((ended, inside)) = slot.lock().unwrap().as_ref().map(|h| (h.ended(), h.inside())) else { return };
                if cancel.is_cancelled() {
                    return;
                }
                if ended {
                    return tasks.send(|app| {
                        if app.room.hosting() {
                            app.close_room();
                            app.fail("La sala se cerró inesperadamente: Sunshine dejó de funcionar");
                        }
                    });
                }
                if inside != before {
                    before = inside;
                    tasks.send(move |app| {
                        if app.room.hosting() {
                            app.seats.inside = inside;
                        }
                    });
                }
            }
        });
    }

    fn room_event(&mut self, e: HostEvent) {
        let Room::Host(r) = &mut self.room else { return };
        match e {
            HostEvent::Guest(_, name) => {
                let name = self.seats.arrived(name);
                self.say(format!("{name} ha entrado en la sala"));
            }
            HostEvent::Locked => r.warnings.push("La sala dejó de aceptar invitados tras varios códigos incorrectos. Ciérrala y ábrela de nuevo para invitar a alguien más.".into()),
        }
    }

    /// Closes the room of this computer. A running game keeps going.
    pub fn close_room(&mut self) {
        if let Room::Host(h) = std::mem::take(&mut self.room) {
            self.seats.close_room();
            h.cancel.cancel();
            thread::spawn(move || {
                if let Some(h) = take(&h.slot) {
                    h.close();
                }
            });
        }
    }

    /// Goes into a friend's room.
    pub fn join(&mut self, code: &str) -> Result<(), String> {
        let code = code.trim().to_string();
        remote::Invite::decode(&code).map_err(|e| format!("{e:#}"))?;
        let s = self.store.settings();
        let Some(moonlight) = MOONLIGHT.find(&s.moonlight) else {
            return Err("falta Moonlight".into());
        };
        let name = match remote::clean_name(&s.remote_name) {
            n if n.is_empty() => remote::default_name(),
            n => n,
        };
        let (hd, cancel, tasks) = (s.remote_hd, Cancel::new(), self.tasks.clone());
        self.room = Room::Guest(GuestRoom { status: "Buscando la sala…".into(), playing: false, cancel: cancel.clone() });
        self.turn(Sound::Ok);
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
            // To try again from there.
            let out = guest.is_err() && !cancel.is_cancelled();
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
                if out {
                    app.ask_link(code);
                }
                if let Some(e) = end {
                    app.fail(e);
                }
            });
        });
        Ok(())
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

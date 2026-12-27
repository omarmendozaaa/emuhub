//! The application: what is open, what is running and what happens in the
//! background.

use crate::{game::Running, glyphs::Glyphs, images::Images, input::Input, installs::Installs, room::Room, seats::Seats, single::Instance, sound::{Player, Sound}, theme, ui::{self, Page, browse::{Browse, Want}}, updates::Updates};
use eframe::egui::{self, Context, RawInput, ViewportCommand};
use emuhub_core::{Game, Settings, Store, covers::Fetcher, links, requirements, scan, store::Theme};
use std::{fmt::Display, path::PathBuf, sync::mpsc, thread, time::{Duration, Instant}};

/// Something a background thread wants done with the application.
type Task = Box<dyn FnOnce(&mut App) + Send>;

/// Lets background threads reach the application.
#[derive(Clone)]
pub struct Tasks {
    tx: mpsc::Sender<Task>,
    ctx: Context,
}

impl Tasks {
    pub fn send(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
        self.ctx.request_repaint();
    }
}

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub from: Instant,
}

impl Toast {
    pub fn life(&self) -> Duration {
        Duration::from_secs_f32(if self.bad { 8.0 } else { 3.5 })
    }
}

pub struct App {
    pub ctx: Context,
    pub tasks: Tasks,
    rx: mpsc::Receiver<Task>,
    pub store: Store,
    /// The programs EmuHub puts in place.
    pub installs: Installs,
    pub input: Input,
    pub glyphs: Glyphs,
    pub images: Images,
    player: Player,
    pub home: ui::home::Home,
    pub shelf: ui::collection::Shelf,
    /// What is open over the first screen, the last one on top.
    pub pages: Vec<Box<dyn Page>>,
    /// When the screen last changed for another.
    pub turned: Instant,
    /// Goes up whenever the library changes.
    pub changes: u64,
    /// Where the player is while a game runs.
    pub busy: ui::list::List,
    /// Who plays and who watches.
    pub seats: Seats,
    pub toasts: Vec<Toast>,
    pub running: Option<Running>,
    /// A game is about to start.
    pub launching: bool,
    pub opening: Option<String>,
    pub room: Room,
    pub updates: Updates,
    pub scanning: bool,
    /// Discs that do not say of which console they are.
    pub unknown: Vec<PathBuf>,
    /// The user has just come back to this window.
    back: bool,
    /// Covers found and wanted, while they download.
    pub covers: Option<(usize, usize)>,
    /// What the desktop prefers, where the window system does not say.
    desktop_dark: bool,
    dark: Option<bool>,
    fullscreen: bool,
    /// The window was made to fit the screen.
    fitted: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store, instance: Instance, link: Option<String>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        // Zooming with the keyboard would fight the layout, which already
        // follows the window's size.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let (tx, rx) = mpsc::channel();
        let tasks = Tasks { tx, ctx: ctx.clone() };
        let mut app = Self {
            input: Input::start(&ctx),
            images: Images::new(&ctx),
            player: Player::start(),
            home: Default::default(),
            shelf: Default::default(),
            turned: Instant::now(),
            changes: 0,
            busy: Default::default(),
            seats: Seats::default(),
            fullscreen: store.settings().fullscreen,
            fitted: false,
            updates: Updates::default(),
            ctx,
            rx,
            store,
            installs: Installs::default(),
            glyphs: Glyphs::Keyboard,
            pages: vec![],
            toasts: vec![],
            running: None,
            launching: false,
            opening: None,
            room: Room::None,
            scanning: false,
            unknown: vec![],
            back: false,
            covers: None,
            desktop_dark: false,
            dark: None,
            tasks: tasks.clone(),
        };
        app.library_changed();
        if app.store.settings().theme == Theme::Auto {
            // Asked before the first picture: a flash of white is worse.
            app.desktop_dark = theme::desktop_is_dark();
        }
        app.apply_settings();
        instance.listen(move |link| tasks.send(move |app| app.open_link(link)));
        if let Err(e) = requirements::ensure_bios_dirs().map_err(Into::into).and_then(|_| app.store.guess_rom_dirs()) {
            app.fail(format!("{e:#}"));
        }
        thread::spawn(|| {
            if let Err(e) = links::register() {
                log::warn!("enlaces de sala: {e:#}");
            }
        });
        app.scan(false);
        app.watch_updates();
        if let Some(l) = link {
            app.open_link(l);
        }
        app
    }

    /// Runs something away from the interface; what it returns runs here.
    pub fn spawn<F: FnOnce(&mut App) + Send + 'static>(&self, f: impl FnOnce() -> F + Send + 'static) {
        let tasks = self.tasks.clone();
        thread::spawn(move || tasks.send(f()));
    }

    // ---- Notices ----

    fn toast(&mut self, text: String, bad: bool) {
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast { text, bad, from: Instant::now() });
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast(text.into(), false);
    }

    pub fn fail(&mut self, e: impl Display) {
        let text = e.to_string();
        log::warn!("{text}");
        self.toast(ui::capital(&text), true);
    }

    /// Tells the user when something could not be saved.
    pub fn check<T>(&mut self, r: anyhow::Result<T>) -> Option<T> {
        r.map_err(|e| self.fail(format!("{e:#}"))).ok()
    }

    pub fn sound(&self, s: Sound) {
        if self.store.settings().sounds {
            self.player.play(s);
        }
    }

    // ---- Settings ----

    pub fn change_settings(&mut self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.store.settings().clone();
        f(&mut s);
        if s != *self.store.settings() {
            let r = self.store.set_settings(s);
            self.check(r);
            self.apply_settings();
        }
    }

    fn apply_settings(&mut self) {
        let s = self.store.settings();
        let dark = match s.theme {
            Theme::Auto => self.ctx.system_theme().map_or(self.desktop_dark, |t| t == egui::Theme::Dark),
            t => t == Theme::Night,
        };
        if self.dark.replace(dark) != Some(dark) {
            theme::apply(&self.ctx, dark);
        }
        // The guests of a room see EmuHub, and not the desktop.
        let full = s.fullscreen || self.room.hosting();
        if std::mem::replace(&mut self.fullscreen, full) != full {
            self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(full));
        }
    }

    /// Notes the colours of the desktop, which may have changed.
    fn look_at_desktop(&self) {
        self.spawn(|| {
            let dark = theme::desktop_is_dark();
            move |app: &mut App| app.desktop_dark = dark
        });
    }

    // ---- Library ----

    /// Takes in changes to the library.
    pub fn library_changed(&mut self) {
        self.home.refresh(&self.store);
        self.shelf.refresh(&self.store);
        self.changes += 1;
    }

    /// Looks for games. `asked` says the user did, and wants to know.
    pub fn scan(&mut self, asked: bool) {
        if std::mem::replace(&mut self.scanning, true) {
            return;
        }
        let plan = self.store.scan_plan();
        self.spawn(move || {
            let found = scan::all(&plan);
            move |app: &mut App| {
                app.scanning = false;
                // Folders changed meanwhile: what was found is not all.
                if app.store.scan_plan() != plan {
                    return app.scan(asked);
                }
                let r = app.store.replace_all(found.games);
                app.check(r);
                app.unknown = found.unknown;
                app.library_changed();
                if asked {
                    match app.store.games().len() {
                        0 => app.say("No se encontraron juegos. Revisa las carpetas en Ajustes."),
                        1 => app.say("Biblioteca actualizada: 1 juego"),
                        n => app.say(format!("Biblioteca actualizada: {n} juegos")),
                    }
                }
                app.fetch_covers();
            }
        });
    }

    /// Downloads the boxes of the games without one.
    pub fn fetch_covers(&mut self) {
        if !self.store.settings().auto_covers || self.covers.is_some() {
            return;
        }
        let missing: Vec<Game> = self.store.games().into_iter().filter(|g| !g.cover.as_ref().is_some_and(|c| c.is_file())).collect();
        if missing.is_empty() {
            return;
        }
        let (dir, tasks, total) = (self.store.covers_dir(), self.tasks.clone(), missing.len());
        self.covers = Some((0, total));
        thread::spawn(move || {
            let mut fetcher = Fetcher::default();
            let (mut found, mut sent) = (Vec::<(String, PathBuf)>::new(), Instant::now());
            for (i, g) in missing.iter().enumerate() {
                let Some(c) = emuhub_core::console(&g.console) else { continue };
                match fetcher.fetch(c, g, &dir) {
                    Ok(p) => found.push((g.id.clone(), p)),
                    Err(e) => log::debug!("portada de {}: {e:#}", g.title),
                }
                // In groups: every one is a write to the library.
                if sent.elapsed() > Duration::from_secs(1) {
                    let batch = std::mem::take(&mut found);
                    sent = Instant::now();
                    tasks.send(move |app| {
                        app.covers = Some((i + 1, total));
                        app.add_covers(batch);
                    });
                }
            }
            tasks.send(move |app| {
                app.covers = None;
                app.add_covers(found);
            });
        });
    }

    fn add_covers(&mut self, found: Vec<(String, PathBuf)>) {
        if !found.is_empty() {
            let r = self.store.set_covers(found);
            self.check(r);
            self.library_changed();
        }
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        let r = self.store.update_game(id, |g| g.favorite = !g.favorite);
        if let Some(g) = self.check(r) {
            self.say(if g.favorite { format!("{} añadido a favoritos", g.title) } else { format!("{} quitado de favoritos", g.title) });
            self.library_changed();
        }
    }

    pub fn choose_cover(&mut self, id: String) {
        const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp"];
        self.open(Browse::new("Elige la portada", Want::Files(PICTURES), move |app, p| {
            let r = app.store.set_cover(&id, &p);
            app.check(r);
            app.library_changed();
        }));
    }

    // ---- Links and the window ----

    fn open_link(&mut self, link: String) {
        self.show_window();
        if link.is_empty() {
            return;
        }
        if self.running.is_some() || self.launching || self.room.open() {
            self.fail("Sal del juego o de la sala para abrir el enlace de sala");
            return;
        }
        self.ask_link(link);
    }

    pub fn show_window(&self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Gets out of a game's way. Wayland gives no way back from minimized,
    /// so there the game's window just goes on top. With a room open it stays
    /// behind, for the guests not to see the desktop.
    pub fn hide_window(&self) {
        let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        if self.store.settings().minimize_on_launch && !wayland && !self.room.hosting() {
            self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    // ---- Screens ----

    /// Opens a screen over the one there is.
    pub fn open(&mut self, page: impl Page + 'static) {
        self.pages.push(Box::new(page));
        self.turn(Sound::Ok);
    }

    /// The screen changes for another.
    pub fn turn(&mut self, s: Sound) {
        self.turned = Instant::now();
        self.sound(s);
    }

    pub fn open_settings(&mut self, section: ui::settings::Section) {
        self.look_at_desktop();
        self.open(ui::settings::Settings::new(section));
    }

    /// Whether the keyboard writes instead of moving around.
    fn writing(&self) -> bool {
        self.running.is_none() && !self.launching && !matches!(self.room, Room::Guest(_)) && self.pages.last().is_some_and(|p| p.writing())
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        self.back |= raw.events.contains(&egui::Event::WindowFocused(true));
        let writing = self.writing();
        self.input.collect(raw, writing, &mut self.seats);
        self.glyphs = self.input.glyphs(self.store.settings().buttons);
    }

    fn logic(&mut self, _: &Context, _: &mut eframe::Frame) {
        while let Ok(t) = self.rx.try_recv() {
            t(self);
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        self.images.update();
        self.toasts.retain(|t| t.from.elapsed() < t.life());
        if self.ctx.input(|i| i.key_pressed(egui::Key::F11)) && !self.room.hosting() {
            self.change_settings(|s| s.fullscreen = !s.fullscreen);
        }
        if !self.fitted && let Some(screen) = self.ctx.input(|i| i.viewport().monitor_size) {
            self.fitted = true;
            // With room for its title and the desktop's bars.
            if screen.x < crate::SIZE[0] || screen.y < crate::SIZE[1] + 100.0 {
                self.ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
        }
        // From putting the first games in their folder.
        if std::mem::take(&mut self.back) && self.home.empty() && self.running.is_none() {
            self.scan(false);
        }
        // The desktop may go dark meanwhile.
        self.apply_settings();
        ui::show(self, root);
    }

    /// Closes any room, so nothing keeps streaming once EmuHub is gone.
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.room.shut();
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

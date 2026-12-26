//! The application: what is open, what is running and what happens in the
//! background.

use crate::{game::Running, glyphs::Glyphs, images::Images, input::{Act, Input}, room::Room, single::Instance, sound::{Player, Sound}, theme, ui, updates::Updates};
use eframe::egui::{self, Context, RawInput, ViewportCommand};
use emuhub_core::{Game, Settings, Store, covers::Fetcher, detect::System, links, requirements, scan};
use std::{fmt::Display, path::PathBuf, sync::{Arc, mpsc}, thread, time::{Duration, Instant}};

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

/// What covers the library, if anything.
pub enum Panel {
    None,
    Settings(ui::settings::State),
    /// The actions of a game.
    Game(String),
    /// Who plays, before opening a room.
    Setup(crate::room::Setup),
    /// The code of a friend's room, and whether it came from a link.
    Join { code: String, invited: bool },
}

pub struct App {
    pub ctx: Context,
    pub tasks: Tasks,
    rx: mpsc::Receiver<Task>,
    pub store: Store,
    /// What is installed; empty until it has been looked at.
    pub system: Arc<System>,
    pub looking: bool,
    pub input: Input,
    pub glyphs: Glyphs,
    pub images: Images,
    player: Player,
    pub shelf: ui::library::Shelf,
    pub panel: Panel,
    pub toasts: Vec<Toast>,
    pub running: Option<Running>,
    /// A game is about to start.
    pub launching: bool,
    pub room: Room,
    pub updates: Updates,
    pub scanning: bool,
    /// Covers found and wanted, while they download.
    pub covers: Option<(usize, usize)>,
    applied: Option<Settings>,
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
            shelf: ui::library::Shelf::new(&store),
            updates: Updates::default(),
            ctx,
            rx,
            store,
            system: Arc::default(),
            looking: false,
            glyphs: Glyphs::Keyboard,
            panel: Panel::None,
            toasts: vec![],
            running: None,
            launching: false,
            room: Room::None,
            scanning: false,
            covers: None,
            applied: None,
            tasks: tasks.clone(),
        };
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
        app.look();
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
        let s = self.store.settings().clone();
        let old = self.applied.replace(s.clone());
        if old.as_ref().is_none_or(|o| o.theme != s.theme) {
            theme::apply(&self.ctx, s.theme);
        }
        if old.is_some_and(|o| o.fullscreen != s.fullscreen) {
            self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(s.fullscreen));
        }
    }

    /// Looks for installed emulators and programs.
    pub fn look(&mut self) {
        if std::mem::replace(&mut self.looking, true) {
            return;
        }
        self.spawn(|| {
            let s = Arc::new(System::read());
            move |app: &mut App| {
                app.system = s;
                app.looking = false;
            }
        });
    }

    // ---- Library ----

    /// Looks for games. `asked` says the user did, and wants to know.
    pub fn scan(&mut self, asked: bool) {
        if std::mem::replace(&mut self.scanning, true) {
            return;
        }
        let plan = self.store.scan_plan();
        self.spawn(move || {
            let found: Vec<_> = plan.into_iter().map(|(c, dirs)| (c.id, dirs.clone(), scan::scan(c, &dirs))).collect();
            move |app: &mut App| {
                app.scanning = false;
                for (id, dirs, games) in found {
                    // Folders changed meanwhile will be scanned again.
                    if app.store.console(id).rom_dirs == dirs {
                        let r = app.store.replace_games(id, games);
                        app.check(r);
                    } else {
                        app.scan(false);
                    }
                }
                app.shelf.refresh(&app.store);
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
            self.shelf.refresh(&self.store);
        }
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        let r = self.store.update_game(id, |g| g.favorite = !g.favorite);
        if let Some(g) = self.check(r) {
            self.say(if g.favorite { format!("{} añadido a favoritos", g.title) } else { format!("{} quitado de favoritos", g.title) });
            self.shelf.refresh(&self.store);
        }
    }

    /// Asks for a file or a folder, without stopping the interface.
    pub fn ask(&self, dialog: rfd::FileDialog, folder: bool, then: impl FnOnce(&mut App, PathBuf) + Send + 'static) {
        self.spawn(move || {
            let chosen = if folder { dialog.pick_folder() } else { dialog.pick_file() };
            move |app: &mut App| {
                if let Some(p) = chosen {
                    then(app, p);
                }
            }
        });
    }

    pub fn choose_cover(&mut self, id: String) {
        let dialog = rfd::FileDialog::new().set_title("Elige la portada").add_filter("Imágenes", &["png", "jpg", "jpeg", "webp"]);
        self.ask(dialog, false, move |app, p| {
            let r = app.store.set_cover(&id, &p);
            app.check(r);
            app.shelf.refresh(&app.store);
        });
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
        self.panel = Panel::Join { code: link, invited: true };
        ui::focus_first(&self.ctx);
    }

    pub fn show_window(&self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Gets out of a game's way. Wayland gives no way back from minimized,
    /// so there the game's window just goes on top.
    pub fn hide_window(&self) {
        let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        if self.store.settings().minimize_on_launch && !wayland {
            self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    /// Whether the interface moves by focus rather than through the shelf.
    fn by_focus(&self) -> bool {
        !matches!(self.panel, Panel::None) || self.room.open() || self.shelf.searching
    }

    pub fn close_panel(&mut self) {
        self.panel = Panel::None;
        self.sound(Sound::Back);
    }

    pub fn open_settings(&mut self, section: ui::settings::Section) {
        self.look();
        self.panel = Panel::Settings(ui::settings::State::new(section));
        ui::focus_first(&self.ctx);
        self.sound(Sound::Ok);
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        self.input.collect(raw, self.by_focus(), ui::was_editing(&self.ctx));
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
        if self.ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.change_settings(|s| s.fullscreen = !s.fullscreen);
        }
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

impl App {
    /// Whether the player pressed Back on a gamepad or a keyboard, where the
    /// interface moves by focus. Leaving a text field comes first.
    pub fn back(&mut self) -> bool {
        self.input.take(Act::Back) || (!ui::was_editing(&self.ctx) && self.ctx.input(|i| i.key_pressed(egui::Key::Escape)))
    }
}

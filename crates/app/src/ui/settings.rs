//! Settings: emulators, folders, rooms and how EmuHub looks.

use super::*;
use crate::updates::{VERSION, updater};
use emuhub_core::{consoles::CONSOLES, launch, migrate, paths, store::{self, Buttons, Theme}};
use emuhub_remote::{self as remote, MOONLIGHT, SUNSHINE, ToolInfo};
use rfd::FileDialog;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Emulators,
    Games,
    Friends,
    Look,
    About,
}

const SECTIONS: [(Section, &str); 5] = [
    (Section::Emulators, "Emuladores"),
    (Section::Games, "Juegos y BIOS"),
    (Section::Friends, "Jugar con amigos"),
    (Section::Look, "Aspecto y sonido"),
    (Section::About, "Acerca de"),
];

/// Where the user is in the settings and what they are writing.
pub struct State {
    pub section: Section,
    /// The console open in "Juegos y BIOS".
    pub console: Option<String>,
    pub(super) emulators: emulators::Page,
    /// The room settings being written: they are kept once they are right.
    friends: Option<[String; 5]>,
    friends_error: String,
}

impl State {
    pub fn new(section: Section) -> Self {
        Self { section, console: None, emulators: emulators::Page::List, friends: None, friends_error: String::new() }
    }

    fn go(&mut self, section: Section) {
        *self = Self::new(section);
    }

    /// Goes one level up. Returns whether there was one.
    fn up(&mut self) -> bool {
        match self.section {
            Section::Emulators if !matches!(self.emulators, emulators::Page::List) => {
                self.emulators = emulators::Page::List;
                true
            }
            Section::Games => self.console.take().is_some(),
            _ => false,
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    // Taken out while it is on screen, so that it can change the rest.
    let Panel::Settings(mut s) = std::mem::replace(&mut app.panel, Panel::None) else { return };
    let screen = ui.max_rect();
    let p = pal(ui.ctx());
    ui.painter().rect_filled(screen, 0.0, p.bg);
    library::backdrop(app, ui.painter(), screen, 0.35);

    let mut keep = true;
    if app.back() || app.input.take(Act::Settings) {
        app.sound(Sound::Back);
        keep = s.up();
        focus_first(ui.ctx());
    }
    for (a, d) in [(Act::Prev, SECTIONS.len() - 1), (Act::Next, 1)] {
        if app.input.take(a) {
            let i = SECTIONS.iter().position(|x| x.0 == s.section).unwrap_or(0);
            s.go(SECTIONS[(i + d) % SECTIONS.len()].0);
            focus_first(ui.ctx());
            moved(app);
        }
    }
    let arrows = ui.input(|i| [egui::Key::ArrowUp, egui::Key::ArrowDown, egui::Key::ArrowLeft, egui::Key::ArrowRight].iter().any(|k| i.key_pressed(*k)));
    if arrows && !was_editing(ui.ctx()) {
        moved(app);
    }

    let wide = screen.width() > 860.0;
    let side = if wide { 280.0 } else { 0.0 };
    let foot = pos2(screen.left() + if wide { 48.0 } else { 28.0 }, screen.bottom() - 32.0);
    if wide {
        let mut nav = area(ui, Rect::from_min_max(screen.min + vec2(36.0, 34.0), pos2(screen.left() + side, screen.bottom() - 70.0)));
        nav.spacing_mut().item_spacing.y = 4.0;
        nav.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(egui::RichText::new("Ajustes").font(theme::title(26.0)).color(p.text));
        });
        nav.add_space(14.0);
        for (section, name) in SECTIONS {
            if nav_item(&mut nav, name, section == s.section).clicked() {
                s.go(section);
            }
        }
    }
    let content = Rect::from_min_max(pos2(screen.left() + side, screen.top()), pos2(screen.right(), screen.bottom() - 64.0));
    let mut inner = area(ui, content);
    egui::ScrollArea::vertical().id_salt((s.section as u8, s.console.clone(), s.emulators.key())).auto_shrink(false).show(&mut inner, |ui| {
        let margin = if wide { 40.0 } else { 28.0 };
        Frame::new().inner_margin(Margin { left: margin as i8, right: margin as i8, top: 36, bottom: 40 }).show(ui, |ui| {
            let width = ui.available_width().min(780.0);
            ui.set_max_width(width);
            ui.set_width(width);
            if !wide {
                let mut section = s.section;
                if not_first(ui, |ui| choice(ui, &mut section, &SECTIONS)) {
                    s.go(section);
                }
                ui.add_space(14.0);
            }
            match s.section {
                Section::Emulators => emulators::show(app, ui, &mut s),
                Section::Games => games(app, ui, &mut s),
                Section::Friends => friends(app, ui, &mut s),
                Section::Look => look(app, ui),
                Section::About => about(app, ui),
            }
        });
    });
    hints(app, ui, foot, &[(Act::Ok, "Elegir"), (Act::Back, "Volver"), (Act::Prev, "Sección anterior"), (Act::Next, "Siguiente")][..if wide { 4 } else { 2 }]);
    // Whatever was done may have opened something else.
    if keep && matches!(app.panel, Panel::None) && !app.room.open() {
        app.panel = Panel::Settings(s);
    }
}

fn nav_item(ui: &mut Ui, name: &str, on: bool) -> Response {
    let p = pal(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 40.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
    let fill = if on { p.text } else if hot(ui, &r) { p.raised } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 7.0, fill);
    ui.painter().text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, theme::heading(15.0), if on { p.bg } else { p.text });
    // The section one arrives at has the focus, not its name.
    not_first(ui, |ui| control(ui, &r, 7.0));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A page's name and what it is for.
pub(super) fn page(ui: &mut Ui, title: &str, text: &str) {
    ui.label(egui::RichText::new(title).font(theme::title(32.0)).color(pal(ui.ctx()).text));
    if !text.is_empty() {
        muted(ui, text);
    }
    ui.add_space(12.0);
}

/// Goes back to the list this page came from.
pub(super) fn crumb(ui: &mut Ui, text: &str) -> bool {
    let c = not_first(ui, |ui| button(ui, &format!("← {text}"), Look::Quiet));
    ui.add_space(4.0);
    c
}

// ---- Games ----

fn games(app: &mut App, ui: &mut Ui, s: &mut State) {
    if let Some(c) = s.console.clone().and_then(|c| emuhub_core::console(&c)) {
        return console(app, ui, s, c);
    }
    page(ui, "Juegos y BIOS", "Dónde guardas los juegos de cada consola. EmuHub solo los lee: no los mueve ni los cambia.");
    ui.horizontal_wrapped(|ui| {
        if app.scanning {
            muted(ui, "Buscando juegos…");
        } else if button(ui, "Buscar juegos ahora", Look::Normal) {
            app.scan(true);
        }
    });
    let mut auto = app.store.settings().auto_covers;
    ui.add_space(4.0);
    if toggle(ui, &mut auto, "Descargar portadas", "Busca la caja de cada juego en la colección de libretro. Las que elijas tú no se cambian.") {
        app.change_settings(|s| s.auto_covers = auto);
        app.fetch_covers();
    }
    ui.add_space(10.0);
    let games = app.store.games();
    let p = pal(ui.ctx());
    let mut maker = "";
    for c in CONSOLES {
        if maker != c.maker {
            maker = c.maker;
            ui.add_space(10.0);
            heading(ui, maker, 16.0);
        }
        let n = games.iter().filter(|g| g.console == c.id).count();
        let dirs = app.store.console(c.id).rom_dirs.len();
        let detail = match (n, dirs) {
            (_, 0) => "Sin carpeta".into(),
            (0, _) => "No hay juegos en su carpeta".into(),
            (n, _) => human::count(n, "juego", "juegos"),
        };
        let badge = if dirs == 0 {
            None
        } else {
            let e = app.store.console_emulator(c.id);
            let missing = launch::requirements(c.id, e).iter().any(|r| !r.1.ok && r.1.blocks);
            Some(match e {
                None => (Mark::Warn, "Sin emulador".to_string()),
                Some(e) if e.problem(Some(c.id)).is_some() => (Mark::Bad, format!("{} no está listo", e.name)),
                Some(_) if missing => (Mark::Warn, "Falta la BIOS".into()),
                Some(e) => (Mark::Ok, e.name.clone()),
            })
        };
        let badge = badge.as_ref().map(|b| (b.0, b.1.as_str()));
        if entry(ui, c.name, &detail, badge, p.console(c.accent)).clicked() {
            s.console = Some(c.id.into());
            focus_first(ui.ctx());
        }
    }
}

fn console(app: &mut App, ui: &mut Ui, s: &mut State, c: &'static emuhub_core::Console) {
    if crumb(ui, "Juegos y BIOS") {
        s.console = None;
    }
    page(ui, c.name, "");
    let mut cfg = app.store.console(c.id);
    let before = cfg.clone();
    card(ui, |ui| {
        heading(ui, "Carpetas de juegos", 17.0);
        let ext = c.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join("  ");
        muted(ui, format!("Se busca también en sus subcarpetas: {}{ext}", if c.folder_games { "carpetas de juego y " } else { "" }));
        for (i, d) in cfg.rom_dirs.clone().iter().enumerate() {
            ui.horizontal(|ui| {
                let w = ui.available_width() - 110.0;
                let ink = pal(ui.ctx()).text;
                let g = lines(ui.painter(), &d.to_string_lossy(), theme::text(15.0), ink, w, 1);
                let (r, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
                ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, ink);
                if not_first(ui, |ui| button(ui, "Quitar", Look::Quiet)) {
                    cfg.rom_dirs.remove(i);
                }
            });
            if !d.is_dir() {
                status(ui, Mark::Bad, "Esta carpeta ya no existe o el disco no está conectado");
            }
        }
        ui.add_space(4.0);
        if button(ui, "Añadir carpeta…", if cfg.rom_dirs.is_empty() { Look::Primary } else { Look::Normal }) {
            let id = c.id;
            app.ask(FileDialog::new().set_title(format!("Carpeta de juegos de {}", c.short)), true, move |app, dir| {
                let mut cfg = app.store.console(id);
                if !cfg.rom_dirs.contains(&dir) {
                    cfg.rom_dirs.push(dir);
                    let r = app.store.set_console(id, cfg);
                    app.check(r);
                    app.scan(true);
                }
            });
        }
    });
    card(ui, |ui| {
        heading(ui, "Emulador", 17.0);
        let able: Vec<(Option<String>, String)> = app.store.emulators().iter().filter(|e| e.runs(c.id)).map(|e| (Some(e.id.clone()), e.name.clone())).collect();
        if able.is_empty() {
            status(ui, Mark::Warn, format!("Ninguno de tus emuladores ejecuta juegos de {}", c.short));
            if button(ui, "Añadir un emulador", Look::Primary) {
                s.go(Section::Emulators);
                s.emulators = emulators::Page::Add { query: c.short.into() };
                focus_first(ui.ctx());
            }
            return;
        }
        let mut current = app.store.console_emulator(c.id).map(|e| e.id.clone());
        let options: Vec<(Option<String>, &str)> = able.iter().map(|(a, b)| (a.clone(), b.as_str())).collect();
        if choice(ui, &mut current, &options) {
            cfg.emulator = current.clone();
        }
        muted(ui, "Con cuál se abren sus juegos. Puedes elegir otro para un juego concreto desde sus opciones.");
        let e = current.and_then(|id| app.store.emulator(&id)).cloned();
        if let Some(e) = e {
            if let Some(why) = e.problem(Some(c.id)) {
                status(ui, Mark::Bad, why);
            }
            if button(ui, &format!("Configurar {}", e.name), Look::Normal) {
                s.go(Section::Emulators);
                s.emulators = emulators::Page::edit(&e);
                focus_first(ui.ctx());
            }
        }
    });
    if cfg != before {
        let dirs = cfg.rom_dirs != before.rom_dirs;
        let r = app.store.set_console(c.id, cfg);
        app.check(r);
        if dirs {
            app.scan(false);
        }
    }
    let e = app.store.console_emulator(c.id).cloned();
    bios(app, ui, &[c.id.to_string()], e.as_ref());
}

/// The BIOS and firmware these consoles need.
pub(super) fn bios(app: &mut App, ui: &mut Ui, consoles: &[String], e: Option<&emuhub_core::Emulator>) {
    let all: Vec<_> = consoles.iter().flat_map(|c| launch::requirements(c, e)).collect();
    if all.is_empty() {
        return;
    }
    card(ui, |ui| {
        heading(ui, "BIOS", 17.0);
        muted(ui, "Los archivos de sistema de la consola. No se pueden distribuir: tienes que sacarlos de la tuya.");
        for (r, st) in all {
            ui.add_space(6.0);
            label(ui, r.label);
            let state = if st.ok { Mark::Ok } else if st.blocks { Mark::Bad } else { Mark::Warn };
            status(ui, state, st.detail);
            if !st.ok {
                muted(ui, r.hint);
                if !st.blocks && let Some(e) = e {
                    muted(ui, format!("EmuHub no sabe dónde la busca {}: si ya la tiene, no hace falta nada más.", e.name));
                }
            }
            if button(ui, "Abrir su carpeta", if st.ok { Look::Quiet } else { Look::Normal }) {
                let r = paths::open_folder(&r.dir());
                app.check(r);
            }
        }
    });
}

// ---- Friends ----

fn friends(app: &mut App, ui: &mut Ui, s: &mut State) {
    page(ui, "Jugar con amigos", "Invita a alguien a un juego de este equipo, o entra tú en el suyo. Quien se une no necesita tener el juego.");
    let set = app.store.settings().clone();
    let now = [set.remote_name, set.remote_server, set.remote_key, set.sunshine, set.moonlight];
    let mut v = s.friends.clone().unwrap_or(now.clone());
    let mut editing = false;
    let mut write = |ui: &mut Ui, name: &str, help: &str, i: usize, v: &mut [String; 5], hint: &str| {
        label(ui, name);
        let w = ui.available_width();
        editing |= field(ui, name, &mut v[i], hint, w).has_focus();
        if !help.is_empty() {
            muted(ui, help);
        }
        ui.add_space(6.0);
    };
    card(ui, |ui| {
        heading(ui, "Los programas que hacen falta", 17.0);
        for (t, i) in [(&SUNSHINE, 3), (&MOONLIGHT, 4)] {
            ui.add_space(8.0);
            tool(app, ui, t, i, &mut v);
        }
        ui.add_space(4.0);
        if app.looking {
            muted(ui, "Buscando…");
        } else if button(ui, "Buscar de nuevo", Look::Normal) {
            app.look();
        }
    });
    card(ui, |ui| {
        heading(ui, "Tú", 17.0);
        ui.add_space(4.0);
        write(ui, "Tu nombre", "Así te ve el anfitrión cuando entras en su sala.", 0, &mut v, &remote::default_name());
        let mut hd = set.remote_hd;
        if toggle(ui, &mut hd, "Recibir en 1080p", "Se ve mejor, pero necesita una conexión más rápida. Sin esto se recibe en 720p.") {
            app.change_settings(|s| s.remote_hd = hd);
        }
    });
    card(ui, |ui| {
        heading(ui, "Jugar por internet", 17.0);
        muted(ui, "En la misma red no hace falta nada. Para jugar con alguien de fuera, tu servidor pone en contacto los dos equipos; el juego va después directo de uno a otro.");
        ui.add_space(6.0);
        write(ui, "Servidor", "Solo lo necesita quien crea la sala: viaja dentro de la invitación.", 1, &mut v, "https://emuhub-signal.tu-cuenta.workers.dev");
        write(ui, "Clave del servidor", "La que elegiste al publicarlo. No sale de este equipo.", 2, &mut v, "");
        if !s.friends_error.is_empty() {
            status(ui, Mark::Bad, &s.friends_error);
        }
        if button(ui, "Cómo tener tu servidor gratis", Look::Normal) {
            let r = paths::open_external("https://github.com/omarmendozaaa/emuhub/tree/main/signal".as_ref());
            app.check(r);
        }
    });
    // Kept when the field is left, if what it says makes sense.
    s.friends_error.clear();
    if v != now && !editing {
        let (server, key) = migrate::split_server_key(v[1].trim(), v[2].trim());
        match if server.is_empty() { Ok(()) } else { remote::check_server(&server) } {
            Ok(()) => {
                let [name, _, _, sunshine, moonlight] = v.clone();
                app.change_settings(|s| {
                    (s.remote_name, s.remote_server, s.remote_key) = (name.trim().into(), server, key);
                    (s.sunshine, s.moonlight) = (sunshine.trim().into(), moonlight.trim().into());
                });
                s.friends = None;
                return;
            }
            Err(e) => s.friends_error = format!("El servidor no se ha guardado: {e:#}"),
        }
    }
    s.friends = (v != now).then_some(v);
}

fn tool(app: &mut App, ui: &mut Ui, t: &'static ToolInfo, i: usize, v: &mut [String; 5]) {
    label(ui, t.name);
    muted(ui, t.purpose);
    let found = t.find(&v[i], &app.system);
    let missing = i == 3 && remote::host_supported().is_err();
    match &found {
        Some(f) => status(ui, Mark::Ok, format!("Encontrado: {}", f.target)),
        None if app.looking => {}
        None if !v[i].trim().is_empty() => status(ui, Mark::Bad, format!("No se encuentra {}", v[i])),
        None => status(ui, Mark::Warn, "No está instalado"),
    }
    if missing && let Err(e) = remote::host_supported() {
        status(ui, Mark::Bad, format!("{e:#}"));
    }
    ui.horizontal_wrapped(|ui| {
        if found.is_none() && !app.looking && button(ui, &format!("Descargar {}", t.name), Look::Normal) {
            let r = paths::open_external(t.website.as_ref());
            app.check(r);
        }
        if button(ui, "Elegir programa…", Look::Quiet) {
            app.ask(FileDialog::new().set_title(format!("¿Dónde está {}?", t.name)), false, move |app, p| {
                app.change_settings(|s| *(if i == 3 { &mut s.sunshine } else { &mut s.moonlight }) = p.to_string_lossy().into());
            });
        }
        if !v[i].is_empty() && button(ui, "Usar el que se encuentre", Look::Quiet) {
            v[i].clear();
        }
    });
}

// ---- Look ----

fn look(app: &mut App, ui: &mut Ui) {
    page(ui, "Aspecto y sonido", "");
    let mut s = app.store.settings().clone();
    card(ui, |ui| {
        heading(ui, "Color", 17.0);
        choice(ui, &mut s.theme, &[(Theme::Night, "Noche"), (Theme::Day, "Día")]);
        ui.add_space(12.0);
        heading(ui, "Botones en pantalla", 17.0);
        choice(
            ui,
            &mut s.buttons,
            &[(Buttons::Auto, "Los del mando que uses"), (Buttons::Xbox, "Xbox"), (Buttons::PlayStation, "PlayStation"), (Buttons::Nintendo, "Nintendo"), (Buttons::Keyboard, "Teclado")],
        );
        ui.add_space(4.0);
        let glyphs = match s.buttons {
            Buttons::Auto => app.glyphs,
            b => app.input.glyphs(b),
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let ink = pal(ui.ctx()).text;
        let mut x = r.left() + 2.0;
        for a in [Act::Ok, Act::Back, Act::Favorite, Act::Friends, Act::Prev, Act::Next, Act::JumpBack, Act::JumpAhead, Act::Options, Act::Settings] {
            x += glyphs::draw(ui.painter(), pos2(x, r.center().y), glyphs, a, ink) + 14.0;
        }
        muted(
            ui,
            match app.input.pads() {
                0 => "No hay ningún mando conectado.".into(),
                n => human::count(n, "mando conectado.", "mandos conectados."),
            },
        );
    });
    card(ui, |ui| {
        toggle(ui, &mut s.sounds, "Sonidos", "Un toque al moverte, al elegir y al volver.");
        divider(ui);
        toggle(ui, &mut s.fullscreen, "Pantalla completa", "También con F11.");
        divider(ui);
        toggle(ui, &mut s.minimize_on_launch, "Apartarse al abrir un juego", "Minimiza EmuHub mientras juegas. En Wayland no hace falta: el juego se abre encima.");
    });
    app.change_settings(|x| *x = s);
}

// ---- About ----

fn about(app: &mut App, ui: &mut Ui) {
    page(ui, "Acerca de", "");
    card(ui, |ui| {
        heading(ui, format!("EmuHub {}", if VERSION == "dev" { "sin publicar" } else { VERSION.trim_start_matches('v') }), 20.0);
        ui.add_space(4.0);
        let u = &app.updates;
        if !updater().enabled() {
            muted(ui, "Esta copia no es una versión publicada, así que no se actualiza sola.");
        } else if let (Some(done), Some((v, f))) = (u.downloading, &u.found) {
            muted(ui, format!("Descargando {v}: {} de {}", human::megabytes(done), human::megabytes(f.size)));
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            let p = pal(ui.ctx());
            ui.painter().rect_filled(r, 4.0, p.line);
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * (done as f32 / f.size.max(1) as f32), 8.0)), 4.0, p.accent);
        } else if let Some((v, f)) = u.found.clone() {
            status(ui, Mark::Ok, format!("Hay una versión nueva: {v} ({})", human::megabytes(f.size)));
            if button(ui, "Actualizar y reiniciar", Look::Primary) {
                app.install_update();
            }
        } else {
            if !u.error.is_empty() {
                status(ui, Mark::Bad, format!("No se pudo buscar: {}", u.error));
            } else if u.checked > 0 {
                status(ui, Mark::Ok, format!("Tienes la última versión. Comprobado {}.", human::ago(u.checked, store::now())));
            }
            if u.checking {
                muted(ui, "Buscando una versión nueva…");
            } else if button(ui, "Buscar actualizaciones", Look::Normal) {
                app.check_updates();
            }
        }
        if button(ui, "Ver las novedades", Look::Quiet) {
            let r = paths::open_external(updater().page().as_ref());
            app.check(r);
        }
    });
    card(ui, |ui| {
        heading(ui, "Tus datos", 17.0);
        muted(ui, "La biblioteca, los ajustes y las portadas están en tu equipo, en esta carpeta:");
        paragraph(ui, paths::config_dir().to_string_lossy(), 14.0, pal(ui.ctx()).text);
        if button(ui, "Abrir la carpeta", Look::Normal) {
            let r = paths::open_folder(&paths::config_dir());
            app.check(r);
        }
    });
    card(ui, |ui| {
        muted(ui, "EmuHub es software libre (licencia MIT). No incluye emuladores, juegos ni BIOS. Portadas de libretro-thumbnails. Letras Archivo e Instrument Sans (SIL Open Font License).");
    });
    if button(ui, "Salir de EmuHub", Look::Danger) {
        app.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

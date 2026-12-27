//! Settings: emulators, folders, rooms and how EmuHub looks.

use super::{*, browse::{Browse, Want}, list::{Tone, noted}, write::Write};
use crate::updates::{VERSION, updater};
use emuhub_core::{Console, Emulator, consoles::CONSOLES, launch, migrate, paths, store::{self, Buttons, Theme}};
use emuhub_remote::{self as remote, MOONLIGHT, SUNSHINE, ToolInfo};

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

/// Where the user is in the settings.
pub struct Settings {
    at: usize,
    /// On the rows of the section rather than on its name.
    inside: bool,
    list: List,
}

#[derive(Clone)]
enum Key {
    None,
    AddEmulator,
    Emulator(String),
    Scan,
    Covers,
    Console(&'static Console),
    Name,
    Quality,
    Tool(&'static ToolInfo),
    Server,
    Password,
    ServerHelp,
    Theme,
    Buttons,
    Sounds,
    Fullscreen,
    Minimize,
    Update,
    News,
    Data,
    Quit,
}

const THEMES: [(Theme, &str); 3] = [(Theme::Auto, "Automático"), (Theme::Day, "Claro"), (Theme::Night, "Oscuro")];
const BUTTONS: [(Buttons, &str); 5] = [
    (Buttons::Auto, "Automático"),
    (Buttons::Xbox, "Xbox"),
    (Buttons::PlayStation, "PlayStation"),
    (Buttons::Nintendo, "Nintendo"),
    (Buttons::Keyboard, "Teclado"),
];

impl Settings {
    pub fn new(section: Section) -> Self {
        Self { at: SECTIONS.iter().position(|s| s.0 == section).unwrap_or(0), inside: true, list: List::default() }
    }

    fn go(&mut self, at: usize) {
        (self.at, self.list) = (at, List::default());
    }

    /// Changes the section or gets in and out of it.
    fn act(&mut self, app: &App, a: Act) -> bool {
        let n = SECTIONS.len();
        match a {
            Act::Prev => self.go((self.at + n - 1) % n),
            Act::Next => self.go((self.at + 1) % n),
            Act::Menu => return false,
            Act::Back if !self.inside => return false,
            Act::Back | Act::Left => self.inside = false,
            Act::Right | Act::Ok => self.inside = true,
            Act::Up if !self.inside => self.go(self.at.saturating_sub(1)),
            Act::Down if !self.inside => self.go((self.at + 1).min(n - 1)),
            _ => return true,
        }
        moved(app);
        true
    }
}

impl Page for Settings {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if !self.inside {
            for a in std::mem::take(&mut app.input.acts) {
                if !self.act(app, a) {
                    return false;
                }
            }
        }
        let m = spots(ui).middle;
        let c = pal(ui.ctx());
        let y = m.top() + m.height() * if m.height() < 460.0 { 0.0 } else { 0.05 };
        let y = title(ui, pos2(m.left(), y), m.width(), "Ajustes", "") + 24.0;
        let (side, gap) = if m.width() > 1000.0 { (312.0, 64.0) } else { (m.width() * 0.3, 20.0) };
        for (i, (_, name)) in SECTIONS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(m.left(), y + i as f32 * 68.0), vec2(side, 64.0_f32.min((m.bottom() - y) / 5.0 - 4.0)));
            let r = r.translate(vec2(0.0, i as f32 * (r.height() - 64.0)));
            let resp = press(ui, r, ("section", i), name);
            let on = i == self.at;
            if on && !self.inside {
                resp.request_focus();
                ui.painter().rect_filled(r, 20.0, c.panel);
                ui.painter().rect_stroke(r.expand(1.0), 21.0, Stroke::new(4.0, c.accent), StrokeKind::Middle);
            } else if on || resp.hovered() {
                ui.painter().rect_filled(r, 20.0, if on { c.soft } else { c.soft.gamma_multiply(0.6) });
            }
            let ink = if on { c.text } else { c.muted };
            let g = lines(ui.painter(), name, theme::strong(20.0), ink, side - 40.0, 1);
            ui.painter().galley(pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, ink);
            if resp.clicked() {
                self.go(i);
                self.inside = true;
                moved(app);
            }
        }
        let rows = match SECTIONS[self.at].0 {
            Section::Emulators => emulators(app),
            Section::Games => games(app),
            Section::Friends => friends(app),
            Section::Look => look(app),
            Section::About => about(app),
        };
        let x = m.left() + side + gap;
        let r = Rect::from_min_max(pos2(x, y), pos2(m.right().min(x + 820.0), m.bottom() - 6.0));
        let did = self.list.show(app, ui, r, &rows, self.inside);
        let (note, pick) = if self.inside { noted(&self.list, &rows) } else { Default::default() };
        let mut hints = vec![(Act::Ok, "Elegir")];
        if pick {
            hints.push((Act::Left, "Cambiar"));
        }
        hints.push((Act::Back, "Volver"));
        footer(app, ui, &hints, &note);
        match did {
            Did::Nothing => {}
            Did::Other(a) => return self.act(app, a),
            did => {
                self.inside = true;
                apply(app, did);
            }
        }
        true
    }
}

fn emulators(app: &App) -> Vec<Row<Key>> {
    let all = app.store.emulators();
    let mut rows = vec![Row::new(Key::AddEmulator, "Añadir emulador").note("EmuHub no trae ninguno: usa los que tengas instalados, cada uno con sus propios ajustes.")];
    rows.extend(all.iter().map(|e| {
        let consoles = emulators::shorts(&e.consoles);
        let r = Row::new(Key::Emulator(e.id.clone()), &e.name);
        match e.problem(None) {
            None => r.state(Tone::Ok, "Listo").note(consoles),
            Some(why) => r.state(Tone::Bad, "Necesita atención").note(why),
        }
    }));
    rows
}

fn games(app: &App) -> Vec<Row<Key>> {
    let games = app.store.games();
    let scan = Row::new(Key::Scan, if app.scanning { "Buscando juegos…" } else { "Buscar juegos ahora" });
    let mut rows = vec![
        scan.note("Mira otra vez en las carpetas de cada consola. EmuHub solo lee los juegos: no los mueve ni los cambia."),
        Row::new(Key::Covers, "Descargar portadas").switch(app.store.settings().auto_covers).note("Busca la caja de cada juego en la colección de libretro. Las que elijas tú no se cambian."),
    ];
    let mut maker = "";
    for c in CONSOLES {
        if maker != c.maker {
            maker = c.maker;
            rows.push(Row::head(Key::None, maker));
        }
        let n = games.iter().filter(|g| g.console == c.id).count();
        let e = app.store.console_emulator(c.id);
        let r = Row::new(Key::Console(c), c.name);
        rows.push(if app.store.console(c.id).rom_dirs.is_empty() {
            r.value("Sin carpeta").note("Elige dónde guardas sus juegos.")
        } else if let Some(why) = e.map_or(Some(format!("No hay ningún emulador de {}", c.short)), |e| e.problem(Some(c.id))) {
            r.state(Tone::Bad, "Necesita atención").note(why)
        } else if launch::requirements(c.id, e).iter().any(|r| !r.1.ok && r.1.blocks) {
            r.state(Tone::Warn, "Falta la BIOS").note("Los archivos de sistema de la consola, que tienes que sacar de la tuya.")
        } else {
            r.value(human::count(n, "juego", "juegos")).note(e.map_or(String::new(), |e| format!("Con {}", e.name)))
        });
    }
    rows
}

fn friends(app: &App) -> Vec<Row<Key>> {
    let s = app.store.settings();
    let name = Some(s.remote_name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(remote::default_name);
    let name = if name.is_empty() { "Sin poner".into() } else { name };
    let mut rows = vec![
        Row::new(Key::Name, "Tu nombre").value(name).note("Así te ve quien te invita cuando entras en su sala."),
        Row::new(Key::Quality, "Calidad al unirte").pick(["720p", "1080p"], s.remote_hd as usize).note("En 1080p se ve mejor, pero necesita una conexión más rápida."),
        Row::head(Key::None, "Los programas que hacen falta"),
    ];
    for t in [&SUNSHINE, &MOONLIGHT] {
        rows.push(tool_state(app, t, Row::new(Key::Tool(t), t.name)).note(t.purpose));
    }
    rows.extend([
        Row::head(Key::None, "Para jugar por internet"),
        Row::new(Key::Server, "Servidor").value(if s.remote_server.is_empty() { "Ninguno" } else { &s.remote_server }).note("Pone en contacto los dos equipos; el juego va directo de uno a otro. En la misma red no hace falta. Solo lo necesita quien crea la sala."),
        Row::new(Key::Password, "Clave del servidor").value(if s.remote_key.is_empty() { "Ninguna" } else { "Puesta" }).note("La que elegiste al ponerlo en marcha. No sale de este equipo."),
        Row::new(Key::ServerHelp, "Cómo tener tu servidor gratis").note("Abre la guía en el navegador."),
    ]);
    rows
}

fn tool_state<K>(app: &App, t: &ToolInfo, row: Row<K>) -> Row<K> {
    let own = own_tool(app, t);
    if t.name == SUNSHINE.name && remote::host_supported().is_err() {
        return row.state(Tone::Warn, "No disponible aquí");
    }
    match t.find(&own, &app.system) {
        Some(_) => row.state(Tone::Ok, "Encontrado"),
        None if app.looking => row.value("Buscando…"),
        None if own.is_empty() => row.state(Tone::Warn, "No está instalado"),
        None => row.state(Tone::Bad, "No se encuentra"),
    }
}

/// The program the user chose, if they did.
fn own_tool(app: &App, t: &ToolInfo) -> String {
    let s = app.store.settings();
    if t.name == SUNSHINE.name { s.sunshine.clone() } else { s.moonlight.clone() }
}

fn look(app: &App) -> Vec<Row<Key>> {
    let s = app.store.settings();
    let pads = match app.seats.own_pads() {
        0 => "No hay ningún mando conectado.".into(),
        n => format!("Ahora hay {}.", human::count(n, "mando conectado", "mandos conectados")),
    };
    let names = |i: usize| THEMES[i].1;
    vec![
        Row::new(Key::Theme, "Tema").pick((0..3).map(names), THEMES.iter().position(|t| t.0 == s.theme).unwrap_or(0)).note("Automático sigue al de tu escritorio."),
        Row::new(Key::Buttons, "Botones en pantalla")
            .pick(BUTTONS.iter().map(|b| b.1), BUTTONS.iter().position(|b| b.0 == s.buttons).unwrap_or(0))
            .note(format!("Automático muestra los del mando que uses. {pads}")),
        Row::new(Key::Sounds, "Sonidos").switch(s.sounds).note("Un toque al moverte, al elegir y al volver."),
        Row::new(Key::Fullscreen, "Pantalla completa").switch(s.fullscreen).note("También con F11."),
        Row::new(Key::Minimize, "Apartarse al abrir un juego").switch(s.minimize_on_launch).note("Minimiza EmuHub mientras juegas. En Wayland y con una sala abierta se queda detrás del juego."),
    ]
}

fn about(app: &App) -> Vec<Row<Key>> {
    let u = &app.updates;
    let version = if VERSION == "dev" { "Sin publicar" } else { VERSION.trim_start_matches('v') };
    let row = Row::new(Key::Update, "Versión").value(version);
    let update = if !updater().enabled() {
        row.note("Esta copia no es una versión publicada, así que no se actualiza sola.")
    } else if let (Some(done), Some((v, f))) = (u.downloading, &u.found) {
        Row::new(Key::None, format!("Descargando {}", v.trim_start_matches('v'))).value(format!("{} de {}", human::megabytes(done), human::megabytes(f.size)))
    } else if let Some((v, f)) = &u.found {
        Row::new(Key::Update, format!("Actualizar a {}", v.trim_start_matches('v'))).state(Tone::Ok, human::megabytes(f.size)).note("EmuHub se cierra, se actualiza y se vuelve a abrir.")
    } else if u.checking {
        Row::new(Key::None, "Buscando una versión nueva…").value(version)
    } else if !u.error.is_empty() {
        Row::new(Key::Update, "Buscar actualizaciones").state(Tone::Bad, "No se pudo buscar").note(&u.error)
    } else if u.checked > 0 {
        Row::new(Key::Update, "Buscar actualizaciones").state(Tone::Ok, version).note(format!("Tienes la última versión. Comprobado {}.", human::ago(u.checked, store::now())))
    } else {
        Row::new(Key::Update, "Buscar actualizaciones").value(version)
    };
    vec![
        update,
        Row::new(Key::News, "Novedades").note("Abre la página de versiones en el navegador."),
        Row::new(Key::Data, "Carpeta de datos").note(format!("La biblioteca, los ajustes y las portadas están en {}", paths::config_dir().display())),
        Row::new(Key::None, "Licencias").note("EmuHub es software libre (MIT). No incluye emuladores, juegos ni BIOS. Portadas de libretro-thumbnails. Letra Figtree (SIL Open Font License)."),
        Row::new(Key::Quit, "Salir de EmuHub").danger(),
    ]
}

/// Does what was chosen in any of the sections.
fn apply(app: &mut App, did: Did<Key>) {
    let open = |app: &mut App, what: &str| {
        let r = paths::open_external(what.as_ref());
        app.check(r);
    };
    match did {
        Did::Ok(Key::AddEmulator) => app.open(emulators::Add::new(None)),
        Did::Ok(Key::Emulator(id)) => app.open(emulators::Panel::new(id)),
        Did::Ok(Key::Scan) => app.scan(true),
        Did::Set(Key::Covers, on) => {
            app.change_settings(|s| s.auto_covers = on == 1);
            app.fetch_covers();
        }
        Did::Ok(Key::Console(c)) => app.open(ConsolePage::new(c)),
        Did::Ok(Key::Name) => {
            let now = app.store.settings().remote_name.clone();
            app.open(
                Write::new("Tu nombre", "Así te ve quien te invita cuando entras en su sala.", now, |app, t| {
                    app.change_settings(|s| s.remote_name = t.into());
                    Ok(())
                })
                .hint(remote::default_name()),
            );
        }
        Did::Set(Key::Quality, i) => app.change_settings(|s| s.remote_hd = i == 1),
        Did::Ok(Key::Tool(t)) => app.open(ToolPage { t, list: List::default() }),
        Did::Ok(Key::Server) => {
            let now = app.store.settings().remote_server.clone();
            let page = Write::new("Servidor para jugar por internet", "Viaja dentro de cada invitación: tus amigos no tienen que configurar nada.", now, |app, t| {
                let (server, key) = migrate::split_server_key(t, &app.store.settings().remote_key);
                if !server.is_empty() {
                    remote::check_server(&server).map_err(|e| format!("{e:#}"))?;
                }
                app.change_settings(|s| (s.remote_server, s.remote_key) = (server, key));
                Ok(())
            });
            app.open(page.hint("https://emuhub-signal.tu-cuenta.workers.dev"));
        }
        Did::Ok(Key::Password) => {
            let now = app.store.settings().remote_key.clone();
            app.open(Write::new("Clave del servidor", "La que elegiste al ponerlo en marcha. No sale de este equipo.", now, |app, t| {
                app.change_settings(|s| s.remote_key = t.into());
                Ok(())
            }));
        }
        Did::Ok(Key::ServerHelp) => open(app, "https://github.com/omarmendozaaa/emuhub/tree/main/signal"),
        Did::Set(Key::Theme, i) => app.change_settings(|s| s.theme = THEMES[i].0),
        Did::Set(Key::Buttons, i) => app.change_settings(|s| s.buttons = BUTTONS[i].0),
        Did::Set(Key::Sounds, on) => app.change_settings(|s| s.sounds = on == 1),
        Did::Set(Key::Fullscreen, on) => app.change_settings(|s| s.fullscreen = on == 1),
        Did::Set(Key::Minimize, on) => app.change_settings(|s| s.minimize_on_launch = on == 1),
        Did::Ok(Key::Update) if app.updates.found.is_some() => app.install_update(),
        Did::Ok(Key::Update) if updater().enabled() => app.check_updates(),
        Did::Ok(Key::News) => open(app, &updater().page()),
        Did::Ok(Key::Data) => {
            let r = paths::open_folder(&paths::config_dir());
            app.check(r);
        }
        Did::Ok(Key::Quit) => app.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        _ => {}
    }
}

/// Where a console's games are and what opens them.
pub struct ConsolePage {
    c: &'static Console,
    list: List,
}

#[derive(Clone)]
enum ConsoleKey {
    Add,
    Dir(usize),
    Emulator,
    Setup(String),
    AddEmulator,
    Bios(usize),
    None,
}

impl ConsolePage {
    pub fn new(c: &'static Console) -> Self {
        Self { c, list: List::default() }
    }
}

impl Page for ConsolePage {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use ConsoleKey as K;
        let c = self.c;
        let cfg = app.store.console(c.id);
        let ext = c.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
        let mut rows = vec![Row::new(K::Add, "Añadir carpeta de juegos").note(format!("Se busca también en sus subcarpetas: {}{ext}", if c.folder_games { "carpetas de juego y " } else { "" }))];
        for (i, d) in cfg.rom_dirs.iter().enumerate() {
            let name = d.file_name().map_or_else(|| d.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
            let r = Row::new(K::Dir(i), name);
            rows.push(if d.is_dir() { r.value("Quitar").note(d.to_string_lossy()) } else { r.state(Tone::Bad, "No se encuentra").note(format!("{} ya no existe o su disco no está conectado", d.display())) });
        }
        rows.push(Row::head(K::None, "Emulador"));
        let able: Vec<Emulator> = app.store.emulators().iter().filter(|e| e.runs(c.id)).cloned().collect();
        let used = app.store.console_emulator(c.id).cloned();
        if let Some(e) = &used {
            let at = able.iter().position(|a| a.id == e.id).unwrap_or(0);
            rows.push(Row::new(K::Emulator, "Abrir sus juegos con").pick(able.iter().map(|e| &e.name), at).note("Puedes elegir otro para un juego concreto desde sus opciones."));
            let r = Row::new(K::Setup(e.id.clone()), format!("Configurar {}", e.name));
            rows.push(match e.problem(Some(c.id)) {
                None => r.state(Tone::Ok, "Listo"),
                Some(why) => r.state(Tone::Bad, "Necesita atención").note(why),
            });
        } else {
            rows.push(Row::new(K::AddEmulator, format!("Añadir un emulador de {}", c.short)).note("Ninguno de los tuyos abre juegos de esta consola."));
        }
        let needs = launch::requirements(c.id, used.as_ref());
        if !needs.is_empty() {
            rows.push(Row::head(K::None, "BIOS"));
            rows.extend(needs.iter().enumerate().map(|(i, n)| bios_row(K::Bios(i), n, used.as_ref())));
        }
        let n = app.store.games().iter().filter(|g| g.console == c.id).count();
        let head = Head {
            title: c.name.into(),
            about: if app.scanning { "Buscando juegos…".into() } else { if n == 0 { "Aún sin juegos".into() } else { human::count(n, "juego", "juegos") } },
            tile: Tile::Name(theme::console(c.id), c.maker.into(), c.short.into()),
        };
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(K::Add) => app.open(Browse::new(format!("Carpeta de juegos de {}", c.name), Want::Folder, move |app, dir| {
                let mut cfg = app.store.console(c.id);
                if !cfg.rom_dirs.contains(&dir) {
                    cfg.rom_dirs.push(dir);
                    let r = app.store.set_console(c.id, cfg);
                    app.check(r);
                    app.scan(true);
                }
            })),
            Did::Ok(K::Dir(i)) => {
                let d = cfg.rom_dirs[i].clone();
                app.open(game::Ask::new("¿Quitar esta carpeta?", format!("{}. Sus juegos dejarán de aparecer; los archivos no se tocan.", d.display()), "Quitar", move |app| {
                    let mut cfg = app.store.console(c.id);
                    cfg.rom_dirs.retain(|x| *x != d);
                    let r = app.store.set_console(c.id, cfg);
                    app.check(r);
                    app.scan(false);
                }));
            }
            Did::Set(K::Emulator, i) => {
                let r = app.store.set_console(c.id, store::ConsoleConfig { emulator: Some(able[i].id.clone()), ..cfg });
                app.check(r);
            }
            Did::Ok(K::Setup(id)) => app.open(emulators::Panel::new(id)),
            Did::Ok(K::AddEmulator) => app.open(emulators::Add::new(Some(c.id))),
            Did::Ok(K::Bios(i)) => {
                let r = paths::open_folder(&needs[i].0.dir());
                app.check(r);
            }
            Did::Other(Act::Back) => return false,
            _ => {}
        }
        true
    }
}

/// A BIOS or firmware and how it is.
pub(super) fn bios_row<K>(key: K, (r, st): &(&'static emuhub_core::requirements::Requirement, launch::Status), e: Option<&Emulator>) -> Row<K> {
    let row = Row::new(key, r.label);
    if st.ok {
        return row.state(Tone::Ok, "Lista").note(&st.detail);
    }
    let own = e.filter(|_| !st.blocks).map_or(String::new(), |e| format!(" Si {} ya la tiene, no hace falta.", e.name));
    row.state(if st.blocks { Tone::Bad } else { Tone::Warn }, "Falta").note(format!("Ponla en la carpeta que se abre aquí. {}{own}", r.hint))
}

/// A program for playing with friends.
struct ToolPage {
    t: &'static ToolInfo,
    list: List,
}

#[derive(Clone)]
enum ToolKey {
    State,
    Get,
    Choose,
    Forget,
    Look,
}

impl Page for ToolPage {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        use ToolKey as K;
        let t = self.t;
        let own = own_tool(app, t);
        let found = t.find(&own, &app.system);
        let state = tool_state(app, t, Row::new(K::State, "Estado"));
        let why = if t.name == SUNSHINE.name { remote::host_supported().err().map(|e| format!("{e:#}")) } else { None };
        let mut rows = vec![state.note(why.or_else(|| found.as_ref().map(|f| f.target.to_string())).unwrap_or(own.clone()))];
        if found.is_none() {
            rows.push(Row::new(K::Get, format!("Descargar {}", t.name)).note(format!("Abre {}", t.website)));
        }
        rows.push(Row::new(K::Look, if app.looking { "Buscando…" } else { "Buscar de nuevo" }));
        rows.push(Row::new(K::Choose, "Elegir programa").note("Si lo tienes en una carpeta donde EmuHub no lo encuentra."));
        if !own.is_empty() {
            rows.push(Row::new(K::Forget, "Usar el que se encuentre").note(format!("Ahora se usa {own}")));
        }
        let head = Head { title: t.name.into(), about: t.purpose.into(), tile: Tile::Icon(Icon::Friends) };
        let set = move |app: &mut App, v: String| app.change_settings(|s| *(if t.name == SUNSHINE.name { &mut s.sunshine } else { &mut s.moonlight }) = v);
        match sheet(app, ui, head, &mut self.list, &rows) {
            Did::Ok(K::Get) => {
                let r = paths::open_external(t.website.as_ref());
                app.check(r);
            }
            Did::Ok(K::Look | K::State) => app.look(),
            Did::Ok(K::Choose) => app.open(Browse::new(format!("¿Dónde está {}?", t.name), Want::Program, move |app, p| set(app, p.to_string_lossy().into()))),
            Did::Ok(K::Forget) => set(app, String::new()),
            Did::Other(Act::Back) => return false,
            _ => {}
        }
        true
    }
}

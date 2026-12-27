//! The first screen: what was played last, and the way to everything else.

use super::{*, strip::Strip};
use emuhub_core::Store;

#[derive(Default)]
pub struct Home {
    games: Vec<Game>,
    /// How many there are in all.
    total: usize,
    strip: Strip,
    /// On the buttons below the games.
    docked: bool,
    dock: usize,
}

/// How many games the row has, before the one that shows them all.
const MOST: usize = 12;

const DOCK: [(Icon, &str); 5] =
    [(Icon::Grid, "Colección"), (Icon::Search, "Buscar"), (Icon::Friends, "Jugar con amigos"), (Icon::Settings, "Ajustes"), (Icon::Power, "Salir")];

impl Home {
    pub fn refresh(&mut self, store: &Store) {
        let mut games = store.games();
        self.total = games.len();
        let here = self.games.get(self.strip.at).map(|g| g.id.clone());
        // The ones never played come after, to have something at hand from
        // the first day.
        games.sort_by_cached_key(|g| (-g.last_played, plain(&g.title)));
        games.truncate(MOST);
        self.games = games;
        // Playing a game brings it to the front, and the player with it.
        if let Some(i) = here.and_then(|id| self.games.iter().position(|g| g.id == id)) {
            self.strip.at = i;
        }
    }

    /// Puts the player on the games.
    pub fn undock(&mut self) {
        self.docked = false;
    }

    /// Whether there is nothing to play yet.
    pub fn empty(&self) -> bool {
        self.total == 0
    }

    /// How many tiles there are to choose from.
    fn tiles(&self) -> usize {
        if self.empty() { WAYS } else { self.games.len() + 1 }
    }

    pub fn current(&self) -> Option<&Game> {
        self.games.get(self.strip.at)
    }
}

/// The ways to start, while there are no games.
const WAYS: usize = 3;

/// Something to start with: its icon, its name and what it means.
type Way = (Icon, &'static str, String);

/// What to say to someone without games, and what to offer them. It is not
/// the same once their consoles are ready.
fn ways(app: &App) -> (&'static str, String, [Way; WAYS]) {
    let friend = (Icon::Friends, "Entrar a la sala de un amigo", "Pega su enlace. El juego lo pone él: tú solo necesitas un mando.".to_string());
    if app.scanning && !app.store.folders().is_empty() {
        return ("Buscando juegos…", String::new(), cards(friend));
    }
    let folder = setup::games_dir();
    if app.store.emulators().is_empty() || !folder.is_dir() {
        return ("¿Qué quieres hacer?", "EmuHub prepara lo que haga falta. No necesitas tener nada instalado.".into(), cards(friend));
    }
    let about = format!("Cópialos en la carpeta de cada consola, dentro de {}. EmuHub los encuentra solo.", human::path(&folder));
    let open = (Icon::Folder, "Abrir la carpeta de juegos", "Hay una dentro para cada consola que preparaste.".into());
    ("Ya solo faltan tus juegos", about, [open, (Icon::Pad, "Elegir otra carpeta", "Si ya los tienes en otro sitio de este equipo.".into()), friend])
}

fn cards(friend: Way) -> [Way; WAYS] {
    [
        (Icon::Folder, "Jugar mis juegos", "Elige tu carpeta. EmuHub reconoce de qué consola es cada juego.".into()),
        friend,
        (Icon::Plus, "Todavía no tengo juegos", "Elige tus consolas y te mostramos dónde poner tus copias.".into()),
    ]
}

/// Does what one of them says.
fn start(app: &mut App, at: usize) {
    match ways(app).2[at].1 {
        "Jugar mis juegos" | "Elegir otra carpeta" => app.ask_folder(),
        "Todavía no tengo juegos" => app.open(setup::Consoles::default()),
        "Abrir la carpeta de juegos" => {
            let r = emuhub_core::paths::open_folder(&setup::games_dir());
            app.check(r);
        }
        _ => app.ask_code(),
    }
}

/// Draws the ways to start. Returns where they end and the one clicked.
fn draw_ways(ui: &Ui, ways: &[Way; WAYS], area: Rect, at: Option<usize>) -> (f32, Option<usize>) {
    let c = pal(ui.ctx());
    let gap = 22.0;
    let w = (area.width() - gap * 2.0) / WAYS as f32;
    let h = area.height().min(268.0);
    let small = h < 200.0 || w < 280.0;
    let (pad, side) = if small { (18.0, 40.0) } else { (28.0, 56.0) };
    let texts = ways.each_ref().map(|(_, name, about)| {
        let about = lines(ui.painter(), about, theme::text(if small { 15.0 } else { 17.0 }), c.muted, w - pad * 2.0, 3);
        (lines(ui.painter(), name, theme::strong(if small { 18.0 } else { 23.0 }), c.text, w - pad * 2.0, 2), about)
    });
    // The explanations only where there is room for all of them.
    let whole = texts.iter().all(|(n, a)| pad * 2.0 + side + 18.0 + n.size().y + a.size().y <= h);
    let mut clicked = None;
    for (i, ((what, name, _), (text, about))) in ways.iter().zip(texts).enumerate() {
        let r = Rect::from_min_size(pos2(area.left() + i as f32 * (w + gap), area.top()), vec2(w, h));
        let resp = press(ui, r, ("way", i), name);
        let p = ui.painter();
        p.rect_filled(r, 26.0, c.panel);
        if at == Some(i) {
            resp.request_focus();
            ring(p, r, 26.0);
        }
        let tile = Rect::from_min_size(r.min + Vec2::splat(pad), Vec2::splat(side));
        p.rect_filled(tile, side * 0.3, if i == 0 { c.accent } else { c.soft });
        icon(p, tile.center(), side * 0.52, *what, if i == 0 { Color32::WHITE } else { c.text }, 1.8);
        let low = if whole { about.size().y + 6.0 } else { 0.0 };
        p.galley(pos2(r.left() + pad, r.bottom() - pad - low - text.size().y), text, c.text);
        if whole {
            p.galley(pos2(r.left() + pad, r.bottom() - pad - about.size().y), about, c.muted);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    (area.top() + h, clicked)
}

pub fn show(app: &mut App, ui: &mut Ui) {
    act(app);
    let m = spots(ui).middle;
    let games = app.home.games.clone();
    let game = app.home.current().cloned();
    // Everything keeps its proportions down to small windows.
    let side = (m.height() - 236.0).clamp(96.0, 312.0);
    let spare = (m.height() - side - 68.0 - 24.0 - 76.0).max(0.0);
    let top = m.top() + spare * 0.3;
    let empty = app.home.empty().then(|| ways(app));
    let (name, detail) = match (&game, &empty) {
        (Some(g), _) => (g.title.clone(), about(g)),
        (_, Some(w)) => (w.0.into(), w.1.clone()),
        _ => ("Colección".into(), human::count(app.home.total, "juego", "juegos")),
    };
    let y = title(ui, pos2(m.left(), top), m.width(), &name, &detail) + 22.0;

    let mut strip = std::mem::take(&mut app.home.strip);
    let here = !app.home.docked;
    let mut end = y + side;
    let clicked = if let Some(w) = &empty {
        let (low, clicked) = draw_ways(ui, &w.2, Rect::from_min_size(pos2(m.left(), y), vec2(m.width(), side)), here.then_some(strip.at.min(WAYS - 1)));
        end = low;
        strip.at = clicked.unwrap_or(strip.at);
        clicked.map(|i| (i, false))
    } else {
        strip.show(ui, pos2(m.left(), y), side, games.len() + 1, here, |ui, i, r| match games.get(i) {
            Some(g) => {
                cover(app, ui.painter(), g, r);
                g.title.clone()
            }
            None => {
                blank(ui.painter(), r, Icon::Grid);
                let c = pal(ui.ctx());
                let text = if app.home.total > 1 { format!("Ver los {} juegos", app.home.total) } else { "Ver la colección".into() };
                ui.painter().text(pos2(r.center().x, r.bottom() - r.height() * 0.13), Align2::CENTER_CENTER, &text, theme::strong(side * 0.058), c.muted);
                text
            }
        })
    };
    app.home.strip = strip;
    if let Some((_, right)) = clicked {
        app.home.docked = false;
        app.input.later.push(if right { Act::Options } else { Act::Ok });
        ui.ctx().request_repaint();
    }

    let below = Rect::from_min_max(pos2(m.left(), end), m.max);
    let name = |i: Icon, n: &'static str| if i == Icon::Friends && app.room.hosting() { "Tu sala" } else { n };
    let items: Vec<Item> = DOCK.iter().map(|(i, n)| Item { apart: *i == Icon::Power, ..Item::icon(*i, name(*i, n)) }).collect();
    let center = pos2(m.center().x, below.top() + (below.height() * 0.46).clamp(54.0, (below.height() - 38.0).max(54.0)));
    if let Some(i) = bar(ui, center, &items, app.home.docked.then_some(app.home.dock)) {
        (app.home.docked, app.home.dock) = (true, i);
        app.input.later.push(Act::Ok);
        ui.ctx().request_repaint();
    }

    let list: &[(Act, &str)] = match &game {
        _ if app.home.docked => &[(Act::Ok, "Abrir")],
        Some(g) => &[(Act::Ok, "Jugar"), (Act::Options, "Opciones"), (Act::Favorite, if g.favorite { "Quitar favorito" } else { "Favorito" })],
        None => &[(Act::Ok, "Elegir")],
    };
    let news = news(app);
    footer(app, ui, list, &news);
}

/// What is going on in the background.
fn news(app: &App) -> String {
    if let Some((done, total)) = app.covers {
        return format!("Descargando portadas: {done} de {total}");
    }
    if let Some(n) = app.installs.news() {
        return n;
    }
    match &app.updates.found {
        _ if app.scanning => "Buscando juegos…".into(),
        None if app.home.empty() => "Nada se descarga hasta que tú lo digas.".into(),
        Some((v, _)) if app.updates.downloading.is_none() => format!("Hay una versión nueva, {}: está en Ajustes › Acerca de", v.trim_start_matches('v')),
        Some(_) => "Actualizando EmuHub…".into(),
        None => String::new(),
    }
}

fn act(app: &mut App) {
    for a in std::mem::take(&mut app.input.acts) {
        let h = &mut app.home;
        let before = (h.strip.at, h.docked, h.dock);
        match a {
            Act::Down => h.docked = true,
            Act::Up | Act::Back => h.docked = false,
            Act::Left if h.docked => h.dock = h.dock.saturating_sub(1),
            Act::Right if h.docked => h.dock = (h.dock + 1).min(DOCK.len() - 1),
            Act::Ok if h.docked => match DOCK[h.dock].0 {
                Icon::Grid => app.open(collection::Collection),
                Icon::Search => app.open(search::Search::default()),
                Icon::Friends if app.room.hosting() => app.invite(None),
                Icon::Friends => app.open(rooms::Friends::default()),
                Icon::Settings => app.open_settings(settings::Section::Addons),
                _ => app.open(game::Ask::new("¿Salir de EmuHub?", rooms::cut(app), "Salir", |app| app.ctx.send_viewport_cmd(egui::ViewportCommand::Close))),
            },
            Act::Menu => app.open_settings(settings::Section::Addons),
            Act::View | Act::Search => app.open(search::Search::default()),
            _ if h.strip.act(a, h.tiles()) => {}
            _ => match (a, h.current().map(|g| g.id.clone())) {
                (Act::Ok, Some(id)) => app.play(&id),
                (Act::Ok, None) if h.total > 0 => app.open(collection::Collection),
                (Act::Ok, None) => start(app, app.home.strip.at.min(WAYS - 1)),
                (Act::Options, Some(id)) => app.open(game::Options::new(id)),
                (Act::Favorite, Some(id)) => app.toggle_favorite(&id),
                _ => {}
            },
        }
        let h = &app.home;
        if before != (h.strip.at, h.docked, h.dock) {
            moved(app);
        }
    }
}

/// While a game opens: its cover alone.
pub fn launching(app: &mut App, ui: &mut Ui) {
    app.input.acts.clear();
    let Some(g) = app.opening.as_ref().and_then(|id| app.store.game(id)).cloned() else { return };
    let c = pal(ui.ctx());
    let s = ui.max_rect();
    let side = 280.0_f32.min(s.height() * 0.5);
    let r = Rect::from_center_size(s.center() - vec2(0.0, 40.0), Vec2::splat(side));
    cover(app, ui.painter(), &g, r);
    let y = r.bottom() + 28.0;
    let name = lines(ui.painter(), &g.title, theme::strong(26.0), c.text, s.width() - 80.0, 1);
    ui.painter().galley(pos2(s.center().x - name.size().x / 2.0, y), name, c.text);
    let with = app.store.emulator_for(&g).map_or("Abriendo…".into(), |e| format!("Abriendo con {}…", e.name));
    ui.painter().text(pos2(s.center().x, y + 40.0), Align2::CENTER_TOP, with, theme::text(17.0), c.muted);
}

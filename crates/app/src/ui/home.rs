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

    pub fn current(&self) -> Option<&Game> {
        self.games.get(self.strip.at)
    }
}

/// What is left to set up before there is something to play.
fn first_step(app: &App) -> (&'static str, &'static str, Icon) {
    if app.store.emulators().is_empty() {
        ("Añade tu primer emulador", "EmuHub abre tus juegos con los emuladores que ya tienes en este equipo.", Icon::Plus)
    } else if app.scanning {
        ("Buscando juegos…", "", Icon::Folder)
    } else {
        ("Elige dónde están tus juegos", "Indica la carpeta de cada consola. EmuHub solo los lee: no los mueve ni los cambia.", Icon::Folder)
    }
}

fn open_first_step(app: &mut App) {
    app.look();
    if app.store.emulators().is_empty() {
        app.open(emulators::Add::new(None));
    } else {
        app.open_settings(settings::Section::Games);
    }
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
    let (name, detail, icon) = match &game {
        Some(g) => (g.title.clone(), about(g), Icon::Grid),
        None if app.home.total > 0 => ("Colección".into(), human::count(app.home.total, "juego", "juegos"), Icon::Grid),
        None => {
            let s = first_step(app);
            (s.0.into(), s.1.into(), s.2)
        }
    };
    let y = title(ui, pos2(m.left(), top), m.width(), &name, &detail) + 22.0;

    let mut strip = std::mem::take(&mut app.home.strip);
    let here = !app.home.docked;
    let clicked = strip.show(ui, pos2(m.left(), y), side, games.len() + 1, here, |ui, i, r| match games.get(i) {
        Some(g) => {
            cover(app, ui.painter(), g, r);
            g.title.clone()
        }
        None => {
            blank(ui.painter(), r, icon);
            if app.home.total > 0 {
                let c = pal(ui.ctx());
                let text = if app.home.total > 1 { format!("Ver los {} juegos", app.home.total) } else { "Ver la colección".into() };
                ui.painter().text(pos2(r.center().x, r.bottom() - r.height() * 0.13), Align2::CENTER_CENTER, &text, theme::strong(side * 0.058), c.muted);
                return text;
            }
            name.clone()
        }
    });
    app.home.strip = strip;
    if let Some((_, right)) = clicked {
        app.home.docked = false;
        app.input.later.push(if right { Act::Options } else { Act::Ok });
        ui.ctx().request_repaint();
    }

    let below = Rect::from_min_max(pos2(m.left(), y + side), m.max);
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
        None => &[(Act::Ok, "Abrir")],
    };
    let news = news(app);
    footer(app, ui, list, &news);
}

/// What is going on in the background.
fn news(app: &App) -> String {
    if let Some((done, total)) = app.covers {
        return format!("Descargando portadas: {done} de {total}");
    }
    match &app.updates.found {
        _ if app.scanning => "Buscando juegos…".into(),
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
                Icon::Settings => app.open_settings(settings::Section::Emulators),
                _ => app.open(game::Ask::new("¿Salir de EmuHub?", rooms::cut(app), "Salir", |app| app.ctx.send_viewport_cmd(egui::ViewportCommand::Close))),
            },
            Act::Menu => app.open_settings(settings::Section::Emulators),
            Act::View | Act::Search => app.open(search::Search::default()),
            _ if h.strip.act(a, h.games.len() + 1) => {}
            _ => match (a, h.current().map(|g| g.id.clone())) {
                (Act::Ok, Some(id)) => app.play(&id),
                (Act::Ok, None) if h.total > 0 => app.open(collection::Collection),
                (Act::Ok, None) => open_first_step(app),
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

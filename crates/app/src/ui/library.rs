//! The shelf: the user's games, as the boxes they came in.

use super::*;
use crate::{images::cover_uv};
use emuhub_core::{Console, Game, Store, consoles::CONSOLES, store};
use eframe::egui::{Key, TextureHandle, epaint::Shadow};
use std::{collections::HashMap, time::Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Favorites,
    Recent,
    All,
    Console(&'static str),
}

/// What the shelf shows and where it stands.
pub struct Shelf {
    tabs: Vec<Tab>,
    tab: Tab,
    /// The games of this tab, in order.
    games: Vec<Game>,
    at: usize,
    /// Where each tab was left.
    left_at: HashMap<Tab, String>,
    /// `at`, catching up smoothly.
    pos: f32,
    scroll: f32,
    /// Games per row of the wall, for moving up and down.
    rows: Vec<(usize, usize)>,
    centers: Vec<f32>,
    pub searching: bool,
    query: String,
    backdrop: Backdrop,
    tabs_scroll: f32,
}

/// The picture behind, and the one it replaces.
#[derive(Default)]
struct Backdrop {
    now: Option<TextureHandle>,
    before: Option<TextureHandle>,
    since: Option<Instant>,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Favorites => "Favoritos",
            Tab::Recent => "Recientes",
            Tab::All => "Todos",
            Tab::Console(id) => emuhub_core::console(id).map_or(id, |c| c.short),
        }
    }
}

/// Without accents nor capitals, for searching and ordering.
pub fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'ū' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// What a title is filed under.
fn initial(g: &Game) -> char {
    plain(&g.title).chars().next().filter(|c| c.is_alphabetic()).unwrap_or('#')
}

impl Shelf {
    pub fn new(store: &Store) -> Self {
        let games = store.games();
        let tab = if games.iter().any(|g| g.favorite) {
            Tab::Favorites
        } else if games.iter().any(|g| g.last_played > 0) {
            Tab::Recent
        } else {
            Tab::All
        };
        let mut s = Self {
            tabs: vec![],
            tab,
            games: vec![],
            at: 0,
            left_at: HashMap::new(),
            pos: 0.0,
            scroll: 0.0,
            rows: vec![],
            centers: vec![],
            searching: false,
            query: String::new(),
            backdrop: Backdrop::default(),
            tabs_scroll: 0.0,
        };
        s.refresh(store);
        s
    }

    /// Takes in changes to the library, staying on the same game.
    pub fn refresh(&mut self, store: &Store) {
        let mut games = store.games();
        self.tabs = vec![Tab::Favorites, Tab::Recent, Tab::All];
        self.tabs.extend(CONSOLES.iter().filter(|c| games.iter().any(|g| g.console == c.id)).map(|c| Tab::Console(c.id)));
        if !self.tabs.contains(&self.tab) {
            self.tab = Tab::All;
        }
        if self.searching {
            let words: Vec<String> = plain(&self.query).split_whitespace().map(str::to_string).collect();
            games.retain(|g| {
                let t = plain(&g.title);
                words.iter().all(|w| t.contains(w.as_str()))
            });
        } else {
            match self.tab {
                Tab::Favorites => games.retain(|g| g.favorite),
                Tab::Recent => games.retain(|g| g.last_played > 0),
                Tab::Console(id) => games.retain(|g| g.console == id),
                Tab::All => {}
            }
        }
        if self.tab == Tab::Recent && !self.searching {
            games.sort_by_key(|g| -g.last_played);
        } else {
            games.sort_by_cached_key(|g| (initial(g) != '#', plain(&g.title)));
        }
        let id = self.current().map(|g| g.id.clone()).or_else(|| self.left_at.get(&self.tab).cloned());
        self.at = id.and_then(|id| games.iter().position(|g| g.id == id)).unwrap_or_else(|| self.at.min(games.len().saturating_sub(1)));
        self.games = games;
    }

    pub fn current(&self) -> Option<&Game> {
        self.games.get(self.at)
    }

    /// One row of large boxes when there are few games, or the ones kept at
    /// hand; a wall of them for the rest.
    fn is_wall(&self) -> bool {
        const FEW: usize = 8;
        self.searching || self.tab == Tab::All || (matches!(self.tab, Tab::Console(_)) && self.games.len() > FEW)
    }

    fn open_tab(&mut self, tab: Tab, store: &Store) {
        if let Some(g) = self.current() {
            self.left_at.insert(self.tab, g.id.clone());
        }
        (self.tab, self.at, self.games) = (tab, 0, vec![]);
        self.refresh(store);
        (self.pos, self.scroll) = (self.at as f32, f32::MAX);
    }

    fn search(&mut self, on: bool, store: &Store) {
        self.searching = on;
        self.query.clear();
        self.refresh(store);
        self.scroll = f32::MAX;
    }

    /// Moves by one, a row or a letter. Returns whether it did.
    fn go(&mut self, a: Act) -> bool {
        let last = self.games.len().saturating_sub(1);
        let by_letter = |ahead: bool| {
            let here = initial(&self.games[self.at]);
            if ahead {
                return self.games.iter().skip(self.at).position(|g| initial(g) != here).map_or(last, |n| self.at + n);
            }
            // To the start of this letter, or of the one before it.
            let start = |i: usize| (0..=i).rev().find(|j| *j == 0 || initial(&self.games[j - 1]) != initial(&self.games[i])).unwrap_or(0);
            match start(self.at) {
                s if s == self.at && s > 0 => start(s - 1),
                s => s,
            }
        };
        let vertical = |down: bool| {
            let row = self.rows.iter().position(|r| (r.0..r.1).contains(&self.at))?;
            let to = self.rows.get(if down { row + 1 } else { row.checked_sub(1)? })?;
            let x = self.centers.get(self.at)?;
            (to.0..to.1).min_by(|a, b| (self.centers[*a] - x).abs().total_cmp(&(self.centers[*b] - x).abs()))
        };
        let to = match a {
            _ if self.games.is_empty() => return false,
            Act::Left => self.at.saturating_sub(1),
            Act::Right => (self.at + 1).min(last),
            Act::Up | Act::Down if self.is_wall() => vertical(a == Act::Down).unwrap_or(self.at),
            // Recent games follow no alphabet: a few at a time.
            Act::JumpBack if self.tab == Tab::Recent => self.at.saturating_sub(5),
            Act::JumpAhead if self.tab == Tab::Recent => (self.at + 5).min(last),
            Act::JumpBack | Act::JumpAhead => by_letter(a == Act::JumpAhead),
            _ => return false,
        };
        std::mem::replace(&mut self.at, to) != to
    }

    /// Catches up with where the player is. Returns whether it is moving.
    fn animate(&mut self, dt: f32) -> bool {
        let to = self.at as f32;
        self.pos = self.pos.clamp(to - 6.0, to + 6.0);
        self.pos += (to - self.pos) * (1.0 - (-dt * 16.0).exp());
        if (to - self.pos).abs() < 0.004 {
            self.pos = to;
        }
        self.pos != to
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let screen = ui.max_rect();
    let p = pal(ui.ctx());
    if !app.room.open() && matches!(app.panel, Panel::None) {
        act(app);
    }
    ui.painter().rect_filled(screen, 0.0, p.bg);
    backdrop(app, ui.painter(), screen, 1.0);
    let margin = if screen.width() < 900.0 { 28.0 } else { 64.0 };
    let top = Rect::from_min_max(screen.min, pos2(screen.right(), screen.top() + 80.0));
    let bottom = Rect::from_min_max(pos2(screen.left(), screen.bottom() - 64.0), screen.max);
    let middle = Rect::from_min_max(top.left_bottom(), bottom.right_top());
    let dt = ui.input(|i| i.stable_dt).min(0.05);
    if app.shelf.animate(dt) {
        ui.ctx().request_repaint();
    }
    if app.shelf.games.is_empty() {
        empty(app, ui, middle.shrink2(vec2(margin, 0.0)));
    } else if app.shelf.is_wall() {
        wall(app, ui, middle, margin, dt);
    } else {
        row(app, ui, middle, margin);
    }
    top_bar(app, ui, top, margin);
    bottom_bar(app, ui, bottom, margin);
}

/// Does what the player asked for with the gamepad or the keyboard.
fn act(app: &mut App) {
    if app.shelf.searching {
        // Writing has the letters; moving is left to the arrows.
        let keys = app.ctx.input(|i| [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown, Key::Enter].map(|k| i.key_pressed(k)));
        for (on, a) in keys.into_iter().zip([Act::Up, Act::Down, Act::JumpBack, Act::JumpAhead, Act::Ok]) {
            if on {
                app.input.acts.push(a);
            }
        }
        if app.ctx.input(|i| i.key_pressed(Key::Escape)) {
            app.input.acts.push(Act::Back);
        }
    }
    for a in std::mem::take(&mut app.input.acts) {
        let game = app.shelf.current().map(|g| g.id.clone());
        match (a, game) {
            (Act::Prev | Act::Next, _) if !app.shelf.searching => {
                let n = app.shelf.tabs.len();
                let i = app.shelf.tabs.iter().position(|t| *t == app.shelf.tab).unwrap_or(0);
                let tab = app.shelf.tabs[(i + if a == Act::Next { 1 } else { n - 1 }) % n];
                app.shelf.open_tab(tab, &app.store);
                moved(app);
            }
            (Act::Ok, Some(g)) => app.play(&g),
            (Act::Ok, None) if !app.shelf.searching => app.open_settings(first_step(app)),
            (Act::Favorite, Some(g)) => {
                app.toggle_favorite(&g);
                app.sound(Sound::Ok);
            }
            (Act::Friends, Some(g)) => app.invite(&g),
            // With no game to invite to, there is a friend's to join.
            (Act::Friends, None) => app.ask_code(),
            (Act::Options, Some(g)) => {
                app.sound(Sound::Ok);
                app.panel = Panel::Game(g);
                focus_first(&app.ctx);
            }
            (Act::Settings, _) => app.open_settings(first_step(app)),
            (Act::Search, _) => app.shelf.search(true, &app.store),
            (Act::Back, _) if app.shelf.searching => {
                app.shelf.search(false, &app.store);
                app.sound(Sound::Back);
            }
            _ => {
                if app.shelf.go(a) {
                    moved(app);
                }
            }
        }
    }
}

/// What is left to set up.
fn first_step(app: &App) -> settings::Section {
    if !app.store.emulators().is_empty() && app.store.games().is_empty() { settings::Section::Games } else { settings::Section::Emulators }
}

/// The current game's art, out of focus, behind everything.
pub fn backdrop(app: &mut App, p: &Painter, screen: Rect, strength: f32) {
    let game = app.running.as_ref().and_then(|r| app.store.game(&r.id)).or(app.shelf.current()).cloned();
    let wanted = game.as_ref().and_then(|g| app.images.backdrop(g));
    let b = &mut app.shelf.backdrop;
    // While it loads, the previous one stays.
    let changed = match (&wanted, &b.now) {
        (Some(w), Some(n)) => w.id() != n.id(),
        (None, Some(_)) => game.is_none_or(|g| g.cover.is_none() && g.backdrop.is_none()),
        (w, None) => w.is_some(),
    };
    if changed {
        b.before = std::mem::replace(&mut b.now, wanted);
        b.since = Some(Instant::now());
    }
    let t = b.since.map_or(1.0, |s| (s.elapsed().as_secs_f32() / 0.45).min(1.0));
    let c = pal(p.ctx());
    let draw = |t: &TextureHandle, a: f32| {
        p.image(t.id(), screen, cover_uv(t.resolution_vec2(), screen.size()), Color32::WHITE.gamma_multiply(a));
    };
    let strength = strength * if c.dark { 0.62 } else { 0.5 };
    if t < 1.0 {
        if let Some(x) = &b.before {
            draw(x, strength * (1.0 - t));
        }
        p.ctx().request_repaint();
    } else {
        b.before = None;
    }
    if let Some(x) = &b.now {
        draw(x, strength * t);
    }
    // Text stands on the left and at the bottom.
    fade(p, Rect::from_min_max(screen.min, pos2(screen.left() + screen.width() * 0.75, screen.bottom())), shade(&c, 0.72), Color32::TRANSPARENT, false);
    fade(p, Rect::from_min_max(pos2(screen.left(), screen.bottom() - screen.height() * 0.5), screen.max), Color32::TRANSPARENT, shade(&c, 0.9), true);
}

/// Size of a box so that all of them take about the same space, whatever
/// their shape.
fn box_size(c: Option<&Console>, height: f32) -> Vec2 {
    let a = c.map_or(0.72, |c| c.box_aspect);
    let h = (height * (0.72 / a).sqrt()).min(height);
    vec2(h * a, h)
}

/// Draws a game's box standing on `base`, its bottom left corner.
fn game_box(app: &mut App, p: &Painter, g: &Game, slot: Rect, lifted: f32) -> Rect {
    let c = pal(p.ctx());
    let cover = app.images.cover(g);
    // The picture keeps its shape and stands on the shelf.
    let size = cover.as_ref().map_or(slot.size(), |t| {
        let t = t.resolution_vec2();
        t * (slot.width() / t.x).min(slot.height() / t.y)
    });
    let r = Rect::from_min_size(pos2(slot.center().x - size.x / 2.0, slot.bottom() - size.y), size);
    let shadow = Shadow { offset: [0, 4 + (8.0 * lifted) as i8], blur: 14 + (18.0 * lifted) as u8, spread: 0, color: Color32::from_black_alpha(if c.dark { 130 } else { 80 }) };
    p.add(shadow.as_shape(r, ROUND));
    match cover {
        Some(t) => egui::Image::new(&t).corner_radius(ROUND).paint_at(&egui_ui(p, r), r),
        None => blank_box(p, g, r),
    }
    p.rect_stroke(r, ROUND, Stroke::new(1.0, Color32::from_white_alpha(26)), StrokeKind::Inside);
    if g.favorite {
        let at = r.right_top() + vec2(-15.0, 15.0);
        p.circle_filled(at, 11.0, Color32::from_black_alpha(170));
        star(p, at, 6.5, Color32::from_rgb(0xff, 0xc9, 0x4a));
    }
    r
}

/// A throwaway [`Ui`] over a painter, which images insist on.
fn egui_ui(p: &Painter, r: Rect) -> Ui {
    let mut ui = Ui::new(p.ctx().clone(), Id::unique("boxes"), UiBuilder::new().max_rect(r).layer_id(p.layer_id()));
    ui.set_clip_rect(p.clip_rect());
    ui
}

/// The box of a game without a picture: a plain one in its console's colour,
/// with the title on it.
fn blank_box(p: &Painter, g: &Game, r: Rect) {
    let c = emuhub_core::console(&g.console);
    let color = c.map_or(Color32::GRAY, |c| Color32::from_rgb(c.accent[0], c.accent[1], c.accent[2]));
    let deep = theme::mix(color, Color32::BLACK, 0.42);
    let ink = theme::on(deep);
    let band = (r.height() * 0.13).max(14.0);
    p.rect_filled(r, ROUND, deep);
    p.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), band)), CornerRadius { sw: 0, se: 0, ..ROUND }, color);
    p.text(r.min + vec2(9.0, band / 2.0), Align2::LEFT_CENTER, c.map_or("", |c| c.short), theme::title(band * 0.58), theme::on(color));
    let size = (r.width() * 0.115).clamp(9.0, 24.0);
    let rows = ((r.height() - band - 16.0) / (size * 1.25)).max(1.0) as usize;
    let title = fitted(p, &g.title, &[size, size * 0.86, size * 0.74], ink, r.width() - 18.0, rows);
    p.galley(pos2(r.left() + 9.0, r.top() + band + 9.0), title, ink);
}

/// A shelf's board.
fn board(p: &Painter, screen: Rect, y: f32) {
    let c = pal(p.ctx());
    let r = Rect::from_min_max(pos2(screen.left(), y), pos2(screen.right(), y + 5.0));
    p.rect_filled(r, 0.0, theme::mix(c.raised, c.text, if c.dark { 0.10 } else { 0.0 }));
    p.hline(r.x_range(), y + 0.5, Stroke::new(1.0, Color32::from_white_alpha(if c.dark { 46 } else { 190 })));
    fade(p, Rect::from_min_max(r.left_bottom(), pos2(r.right(), r.bottom() + 20.0)), Color32::from_black_alpha(if c.dark { 120 } else { 45 }), Color32::TRANSPARENT, true);
}

/// Who marks the current box.
fn mark(p: &Painter, r: Rect) {
    p.rect_stroke(r.expand(5.0), 7.0, Stroke::new(3.0, pal(p.ctx()).text), StrokeKind::Middle);
}

/// Games under the pointer: one click chooses, the next one plays.
fn pointed(app: &mut App, ui: &Ui, i: usize, id: &str, r: Rect) {
    let clip = r.intersect(ui.clip_rect());
    let resp = ui.interact(clip, Id::unique(("game", id)), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        if app.shelf.at == i {
            app.input.acts.push(Act::Ok);
        } else {
            app.shelf.at = i;
            moved(app);
        }
        app.ctx.request_repaint();
    }
    if resp.secondary_clicked() {
        app.shelf.at = i;
        app.input.acts.push(Act::Options);
        app.ctx.request_repaint();
    }
}

fn row(app: &mut App, ui: &mut Ui, r: Rect, margin: f32) {
    let floor = r.bottom() - 26.0;
    let title_h = if r.height() < 420.0 { 110.0 } else { 190.0 };
    // The chosen box grows to this.
    let tall = (r.height() - title_h - 40.0).clamp(90.0, 430.0);
    const GROW: f32 = 0.32;
    let p = ui.painter().with_clip_rect(r.expand2(vec2(0.0, 40.0)));
    board(&p, r, floor);
    let pos = app.shelf.pos;
    let near = |i: usize| (1.0 - (i as f32 - pos).abs()).max(0.0);
    let size = |g: &Game, i: usize| {
        let c = emuhub_core::console(&g.console);
        box_size(c, tall / (1.0 + GROW)) * (1.0 + GROW * near(i))
    };
    const GAP: f32 = 24.0;
    let mut x = 0.0;
    let mut spots = vec![];
    let mut origin = 0.0;
    for (i, g) in app.shelf.games.iter().enumerate() {
        let s = size(g, i);
        if (i as f32) <= pos {
            origin = x + (s.x + GAP) * (pos - i as f32).min(1.0);
        }
        spots.push((i, Rect::from_min_size(pos2(x, floor - s.y), s)));
        x += s.x + GAP;
    }
    // Does not go past the last box.
    let origin = origin.min((x - GAP - (r.width() - margin * 2.0)).max(0.0));
    let shift = vec2(r.left() + margin - origin, 0.0);
    let visible: Vec<(usize, Rect, Game)> = spots
        .into_iter()
        .map(|(i, s)| (i, s.translate(shift)))
        .filter(|(_, s)| s.right() > r.left() - 60.0 && s.left() < r.right() + 60.0)
        .map(|(i, s)| (i, s, app.shelf.games[i].clone()))
        .collect();
    for (i, slot, g) in visible {
        let b = game_box(app, &p, &g, slot, near(i));
        if i == app.shelf.at {
            mark(&p, b);
        }
        pointed(app, ui, i, &g.id, b);
    }
    // Close to the box it names.
    let head = Rect::from_min_max(pos2(r.left() + margin, r.top()), pos2(r.right() - margin, floor - tall - 26.0));
    about(app, ui, head, true);
}

fn wall(app: &mut App, ui: &mut Ui, r: Rect, margin: f32, dt: f32) {
    let head_h = if r.height() < 420.0 { 78.0 } else { 118.0 };
    let head = Rect::from_min_size(r.min + vec2(margin, 4.0), vec2(r.width() - margin * 2.0, head_h));
    let view = Rect::from_min_max(pos2(r.left(), r.top() + head_h), r.max);
    let tall = (view.height() * 0.36).clamp(110.0, 250.0);
    const GAP: f32 = 22.0;
    let line = tall + 44.0;
    // Lay the boxes out in rows.
    let width = r.width() - margin * 2.0;
    let s = &mut app.shelf;
    (s.rows, s.centers) = (vec![], vec![]);
    let (mut x, mut first) = (0.0, 0);
    let mut spots = Vec::with_capacity(s.games.len());
    for (i, g) in s.games.iter().enumerate() {
        let size = box_size(emuhub_core::console(&g.console), tall);
        if x + size.x > width && x > 0.0 {
            s.rows.push((first, i));
            (x, first) = (0.0, i);
        }
        let floor = (s.rows.len() + 1) as f32 * line - 22.0;
        spots.push(Rect::from_min_size(pos2(x, floor - size.y), size));
        s.centers.push(x + size.x / 2.0);
        x += size.x + GAP;
    }
    s.rows.push((first, s.games.len()));
    let total = s.rows.len() as f32 * line + 10.0;
    let most = (total - view.height()).max(0.0);
    // The wheel moves the wall; choosing brings the box into view.
    let hovered = ui.rect_contains_pointer(view);
    let wheel = if hovered { ui.input(|i| i.smooth_scroll_delta().y) } else { 0.0 };
    let id = Id::unique("wall");
    let chosen: usize = s.at;
    let (mut target, last): (f32, usize) = ui.data(|d| d.get_temp(id)).unwrap_or((0.0, usize::MAX));
    if s.scroll == f32::MAX || last != chosen {
        let row = s.rows.iter().position(|r| (r.0..r.1).contains(&chosen)).unwrap_or(0) as f32;
        target = target.clamp((row + 1.0) * line - view.height() + 14.0, (row * line - 6.0).max(0.0));
    }
    target = (target - wheel).clamp(0.0, most);
    ui.data_mut(|d| d.insert_temp(id, (target, chosen)));
    if s.scroll == f32::MAX || wheel != 0.0 {
        s.scroll = target;
    }
    s.scroll += (target - s.scroll) * (1.0 - (-dt * 15.0).exp());
    if (target - s.scroll).abs() > 0.5 {
        ui.ctx().request_repaint();
    } else {
        s.scroll = target;
    }
    let shift = vec2(r.left() + margin, view.top() - s.scroll);
    let rows = s.rows.len();
    let clip = Rect::from_min_max(view.min - vec2(0.0, 6.0), view.max);
    let mut inner = area(ui, view);
    inner.set_clip_rect(clip);
    let p = inner.painter().clone();
    for n in 0..rows {
        let y = (n + 1) as f32 * line - 22.0 + shift.y;
        if y > view.top() && y < view.bottom() + 10.0 {
            board(&p, r, y);
        }
    }
    let visible: Vec<(usize, Rect, Game)> = spots
        .iter()
        .enumerate()
        .map(|(i, s)| (i, s.translate(shift)))
        .filter(|(_, s)| s.bottom() > view.top() - 20.0 && s.top() < view.bottom() + 20.0)
        .map(|(i, s)| (i, s, app.shelf.games[i].clone()))
        .collect();
    let mut current = None;
    for (i, slot, g) in visible {
        if i == chosen {
            // Drawn last, over its neighbours.
            current = Some((i, slot, g));
            continue;
        }
        let b = game_box(app, &p, &g, slot, 0.0);
        pointed(app, &inner, i, &g.id, b);
    }
    if let Some((i, slot, g)) = current {
        let grown = Rect::from_min_max(pos2(slot.left() - slot.width() * 0.03, slot.top() - slot.height() * 0.06), pos2(slot.right() + slot.width() * 0.03, slot.bottom()));
        let b = game_box(app, &p, &g, grown, 1.0);
        mark(&p, b);
        pointed(app, &inner, i, &g.id, b);
    }
    about(app, ui, head, false);
}

/// The chosen game's name and what is known about it.
fn about(app: &mut App, ui: &mut Ui, r: Rect, large: bool) {
    let Some(g) = app.shelf.current().cloned() else { return };
    let c = pal(ui.ctx());
    let console = emuhub_core::console(&g.console);
    let p = ui.painter();
    let label = console.map_or("", |c| c.name);
    let tint = console.map_or(c.muted, |x| c.console(x.accent));
    let kind = p.layout_no_wrap(label.into(), theme::heading(if large { 17.0 } else { 14.0 }), tint);
    let sizes: &[f32] = if !large { &[34.0, 28.0, 23.0] } else if r.height() < 170.0 { &[38.0, 32.0, 26.0] } else { &[68.0, 58.0, 48.0, 40.0] };
    let title = fitted(p, &g.title, sizes, c.text, if large { r.width().min(1080.0) } else { r.width() }, if large && r.height() > 170.0 { 2 } else { 1 });
    let mut facts = vec![];
    let mut warn = None;
    if g.last_played > 0 {
        facts.push(format!("Jugado {}", human::ago(g.last_played, store::now())));
        facts.push(format!("{} en total", human::playtime(g.play_seconds)));
    } else {
        facts.push("Sin estrenar".into());
    }
    match app.store.emulator_for(&g) {
        Some(e) => match e.problem(Some(&g.console)) {
            None => facts.push(format!("con {}", e.name)),
            Some(why) => warn = Some(why),
        },
        None => warn = Some(format!("Falta un emulador de {}", console.map_or("esta consola", |c| c.short))),
    }
    let detail = p.layout_no_wrap(facts.join("  ·  "), theme::text(if large { 17.0 } else { 15.0 }), theme::mix(c.muted, c.text, 0.35));
    let gap = if large { 8.0 } else { 3.0 };
    let total = kind.size().y + title.size().y + detail.size().y + gap * 2.0;
    let mut y = if large { r.bottom() - total } else { r.top() + 2.0 };
    p.galley(pos2(r.left(), y), kind.clone(), tint);
    y += kind.size().y + gap * 0.5;
    p.galley(pos2(r.left() - 2.0, y), title.clone(), c.text);
    y += title.size().y + gap;
    let x = r.left() + detail.size().x;
    p.galley(pos2(r.left(), y), detail, c.text);
    if let Some(w) = warn {
        state_mark(p, pos2(x + 26.0, y + 11.0), Mark::Warn, c.warn);
        p.text(pos2(x + 38.0, y), TOP, w, theme::strong(if large { 17.0 } else { 15.0 }), c.warn);
    }
}

fn top_bar(app: &mut App, ui: &mut Ui, r: Rect, margin: f32) {
    let p = pal(ui.ctx());
    let y = r.center().y;
    let mut right = r.right() - margin + 8.0;
    // The clock: a game hides the one of the desktop.
    let clock = clock();
    let g = ui.painter().layout_no_wrap(clock, theme::heading(17.0), p.text);
    right -= g.size().x + 8.0;
    ui.painter().galley(pos2(right, y - g.size().y / 2.0), g, p.text);
    ui.ctx().request_repaint_after(Duration::from_secs(20));
    right -= 30.0;
    if icon_button(ui, pos2(right, y), Icon::Settings, "Ajustes") {
        app.input.acts.push(Act::Settings);
    }
    right -= 42.0;
    if icon_button(ui, pos2(right, y), Icon::Search, "Buscar") {
        app.input.acts.push(Act::Search);
    }
    right -= 28.0;
    if r.width() > 1000.0 {
        let text = "Unirse a una sala";
        let g = ui.painter().layout_no_wrap(text.into(), theme::strong(15.0), p.text);
        let b = Rect::from_min_size(pos2(right - g.size().x - 28.0, y - 19.0), vec2(g.size().x + 28.0, 38.0));
        let resp = ui.interact(b, Id::unique("join"), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
        ui.painter().rect_filled(b, 8.0, p.text.gamma_multiply(if resp.hovered() { 0.2 } else { 0.1 }));
        ui.painter().galley(b.min + vec2(14.0, 19.0 - g.size().y / 2.0), g, p.text);
        if resp.clicked() {
            app.ask_code();
        }
        right = b.left() - 20.0;
    }
    let left = r.left() + margin;
    if app.shelf.searching {
        let mut inner = area(ui, Rect::from_min_max(pos2(left, y - 21.0), pos2((left + 520.0).min(right), y + 21.0)));
        let w = inner.available_width();
        let mut q = std::mem::take(&mut app.shelf.query);
        let resp = field(&mut inner, "search", &mut q, "Busca un juego", w);
        app.shelf.query = q;
        if !matches!(app.panel, Panel::None) || app.room.open() {
        } else if !resp.has_focus() {
            resp.request_focus();
        }
        if resp.changed() {
            app.shelf.games.clear();
            app.shelf.at = 0;
            app.shelf.refresh(&app.store);
        }
        return;
    }
    tabs(app, ui, Rect::from_min_max(pos2(left, r.top()), pos2(right, r.bottom())));
}

fn tabs(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = pal(ui.ctx());
    let y = r.center().y;
    let (gl, wl) = (app.glyphs, glyphs::width(ui.painter(), app.glyphs, Act::Prev));
    let ink = p.muted;
    glyphs::draw(ui.painter(), pos2(r.left(), y), gl, Act::Prev, ink);
    let wr = glyphs::width(ui.painter(), gl, Act::Next);
    let room = Rect::from_min_max(pos2(r.left() + wl + 10.0, r.top()), pos2(r.right() - wr - 10.0, r.bottom()));
    let items: Vec<(Tab, Arc<Galley>)> = app.shelf.tabs.iter().map(|t| (*t, ui.painter().layout_no_wrap(t.label().into(), theme::heading(16.0), p.text))).collect();
    // Too many consoles for the window: the tabs slide.
    let total: f32 = items.iter().map(|(_, g)| g.size().x + 28.0).sum();
    let mut x = 0.0;
    let mut here = (0.0, 0.0);
    for (t, g) in &items {
        if *t == app.shelf.tab {
            here = (x, x + g.size().x + 28.0);
        }
        x += g.size().x + 28.0;
    }
    let most = (total - room.width()).max(0.0);
    let s = &mut app.shelf.tabs_scroll;
    *s = s.clamp((here.1 - room.width() + 50.0).min(most), (here.0 - 50.0).max(0.0)).clamp(0.0, most);
    let mut x = room.left() - *s;
    let mut inner = area(ui, room);
    inner.set_clip_rect(room);
    let mut open = None;
    for (t, g) in items {
        let b = Rect::from_min_size(pos2(x, y - 19.0), vec2(g.size().x + 28.0, 38.0));
        x = b.right();
        let resp = inner.interact(b.intersect(room), Id::unique(("tab", t)), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
        let on = t == app.shelf.tab;
        let color = if on { p.bg } else if resp.hovered() { p.text } else { theme::mix(p.muted, p.text, 0.4) };
        if on {
            inner.painter().rect_filled(b, 7.0, p.text);
        }
        inner.painter().galley_with_override_text_color(b.center() - g.size() / 2.0, g, color);
        if resp.clicked() && !on {
            open = Some(t);
        }
    }
    glyphs::draw(ui.painter(), pos2(x.min(room.right()) + 10.0, y), gl, Act::Next, ink);
    if let Some(t) = open {
        app.shelf.open_tab(t, &app.store);
        moved(app);
    }
}

fn clock() -> String {
    let (h, m) = local_time();
    format!("{h}:{m:02}")
}

#[cfg(unix)]
fn local_time() -> (u16, u16) {
    let now = store::now() as libc::time_t;
    // SAFETY: `tm` is plain data that localtime_r fills in.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    (tm.tm_hour as u16, tm.tm_min as u16)
}

#[cfg(windows)]
fn local_time() -> (u16, u16) {
    // SAFETY: `t` is plain data that GetLocalTime fills in.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    };
    (t.wHour, t.wMinute)
}

fn bottom_bar(app: &mut App, ui: &mut Ui, r: Rect, margin: f32) {
    let p = pal(ui.ctx());
    let at = pos2(r.left() + margin, r.center().y);
    let favorite = app.shelf.current().map(|g| g.favorite);
    let narrow = r.width() < 900.0;
    let list: Vec<(Act, &str)> = match favorite {
        Some(f) if !app.shelf.searching => {
            let mut l = vec![(Act::Ok, "Jugar"), (Act::Favorite, if f { "Quitar favorito" } else { "Favorito" }), (Act::Options, "Opciones")];
            if !narrow {
                l.insert(2, (Act::Friends, "Invitar amigos"));
                if app.shelf.is_wall() {
                    l.push((Act::JumpAhead, "Siguiente letra"));
                }
            }
            l
        }
        Some(_) => vec![(Act::Ok, "Jugar"), (Act::Back, "Dejar de buscar")],
        None if app.shelf.searching => vec![(Act::Back, "Dejar de buscar")],
        None => vec![(Act::Settings, "Ajustes"), (Act::Friends, "Unirse a una sala")],
    };
    let used = hints(app, ui, at, &list);
    let right = r.right() - margin;
    if app.updates.found.is_some() && !narrow {
        let text = match app.updates.downloading {
            Some(_) => "Actualizando…".into(),
            None => format!("Instalar EmuHub {}", app.updates.found.as_ref().map_or("", |f| f.0.trim_start_matches('v'))),
        };
        let g = ui.painter().layout_no_wrap(text.clone(), theme::strong(14.0), p.on_accent);
        let b = Rect::from_min_size(pos2(right - g.size().x - 24.0, at.y - 16.0), vec2(g.size().x + 24.0, 32.0));
        let resp = ui.interact(b, Id::unique("update"), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(b, 7.0, p.accent);
        ui.painter().galley(b.center() - g.size() / 2.0, g, p.on_accent);
        if resp.clicked() && app.updates.downloading.is_none() {
            app.install_update();
        }
        return;
    }
    let n = app.shelf.games.len();
    let text = if app.launching {
        "Abriendo el juego…".into()
    } else if app.scanning {
        "Buscando juegos…".into()
    } else if let Some((done, total)) = app.covers.filter(|_| n > 0) {
        format!("Descargando portadas: {done} de {total}")
    } else if n > 0 {
        format!("{} de {n}", app.shelf.at + 1)
    } else {
        return;
    };
    let g = ui.painter().layout_no_wrap(text, theme::text(14.0), theme::mix(p.muted, p.text, 0.3));
    if right - g.size().x > used {
        ui.painter().galley(pos2(right - g.size().x, at.y - g.size().y / 2.0), g, p.muted);
    }
}

/// What to do when there is nothing to show.
fn empty(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = pal(ui.ctx());
    let mut ui = area(ui, Rect::from_min_max(pos2(r.left(), r.top() + r.height() * 0.24), r.max));
    let ui = &mut ui;
    ui.set_max_width(640.0);
    let (title, text, step) = match app.shelf.tab {
        _ if app.shelf.searching => ("Ningún juego se llama así", "Prueba con otra palabra del título.".to_string(), None),
        _ if app.store.emulators().is_empty() => (
            "Pon tus emuladores en la estantería",
            "EmuHub no trae emuladores: usa los que tú tengas instalados. Añade el primero y EmuHub se encarga de abrir cada juego con el que le toca.".into(),
            Some(("Añadir un emulador", settings::Section::Emulators)),
        ),
        _ if app.scanning => ("Buscando juegos…", String::new(), None),
        _ if app.store.games().is_empty() => ("¿Dónde guardas tus juegos?", "Elige la carpeta de cada consola. EmuHub solo lee los archivos: no los mueve ni los cambia.".into(), Some(("Elegir carpetas", settings::Section::Games))),
        Tab::Favorites => ("Aquí van tus favoritos", "Abre «Todos» y marca los juegos que quieras tener a mano.".into(), None),
        _ => ("Aún no has jugado a nada", "Lo último que juegues aparecerá aquí.".into(), None),
    };
    ui.add(egui::Label::new(egui::RichText::new(title).font(theme::title(44.0)).color(p.text)).wrap());
    ui.add_space(6.0);
    paragraph(ui, text, 17.0, theme::mix(p.muted, p.text, 0.4));
    ui.add_space(16.0);
    if let Some((text, section)) = step
        && not_first(ui, |ui| button_with(ui, text, Look::Primary, Some((app.glyphs, Act::Ok)))).clicked()
    {
        app.open_settings(section);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(titles: &[&str]) -> Shelf {
        let games = titles.iter().map(|t| Game { id: t.to_string(), title: t.to_string(), ..Default::default() }).collect();
        let mut s = Shelf {
            tabs: vec![], tab: Tab::All, games, at: 0, left_at: HashMap::new(), pos: 0.0, scroll: 0.0, rows: vec![(0, 3), (3, 5)],
            centers: vec![50.0, 150.0, 250.0, 60.0, 240.0], searching: false, query: String::new(), backdrop: Backdrop::default(), tabs_scroll: 0.0,
        };
        s.pos = 0.0;
        s
    }

    #[test]
    fn moves_by_letter() {
        let mut s = shelf(&["1942", "Ape", "Ázul", "Bomb", "Crash"]);
        let mut to = |a| {
            s.go(a);
            s.at
        };
        assert_eq!([to(Act::JumpAhead), to(Act::JumpAhead), to(Act::JumpAhead), to(Act::JumpAhead)], [1, 3, 4, 4]);
        assert_eq!([to(Act::JumpBack), to(Act::JumpBack), to(Act::JumpBack), to(Act::JumpBack)], [3, 1, 0, 0]);
    }

    #[test]
    fn moves_between_rows() {
        let mut s = shelf(&["a", "b", "c", "d", "e"]);
        s.at = 2;
        assert!(s.go(Act::Down) && s.at == 4);
        assert!(!s.go(Act::Down));
        assert!(s.go(Act::Up) && s.at == 2);
    }
}

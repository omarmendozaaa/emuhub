//! Every game there is, by console and in order.

use super::*;
use emuhub_core::{Store, consoles::CONSOLES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Favorites,
    Console(&'static str),
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::All => "Todos",
            Tab::Favorites => "Favoritos",
            Tab::Console(id) => emuhub_core::console(id).map_or(id, |c| c.short),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Name,
    Recent,
    Played,
}

impl Order {
    fn label(self) -> &'static str {
        match self {
            Order::Name => "Por nombre",
            Order::Recent => "Últimos jugados",
            Order::Played => "Más jugados",
        }
    }

    fn next(self) -> Self {
        match self {
            Order::Name => Order::Recent,
            Order::Recent => Order::Played,
            Order::Played => Order::Name,
        }
    }
}

/// What the collection shows and where the player is in it. It stays as it
/// was left.
pub struct Shelf {
    tabs: Vec<Tab>,
    tab: Tab,
    order: Order,
    games: Vec<Game>,
    at: usize,
    columns: usize,
    scroll: f32,
    to: f32,
    seen: Option<usize>,
    slide: f32,
}

/// What a title is filed under.
fn initial(g: &Game) -> char {
    plain(&g.title).chars().next().filter(|c| c.is_alphabetic()).unwrap_or('#')
}

impl Default for Shelf {
    fn default() -> Self {
        Self { tabs: vec![], tab: Tab::All, order: Order::Name, games: vec![], at: 0, columns: 6, scroll: 0.0, to: 0.0, seen: None, slide: 0.0 }
    }
}

impl Shelf {
    /// Takes in changes to the library, staying on the same game.
    pub fn refresh(&mut self, store: &Store) {
        let mut games = store.games();
        self.tabs = vec![Tab::All, Tab::Favorites];
        self.tabs.extend(CONSOLES.iter().filter(|c| games.iter().any(|g| g.console == c.id)).map(|c| Tab::Console(c.id)));
        if !self.tabs.contains(&self.tab) {
            self.tab = Tab::All;
        }
        match self.tab {
            Tab::All => {}
            Tab::Favorites => games.retain(|g| g.favorite),
            Tab::Console(id) => games.retain(|g| g.console == id),
        }
        games.sort_by_cached_key(|g| {
            let first = match self.order {
                Order::Name => 0,
                Order::Recent => -g.last_played,
                Order::Played => -g.play_seconds,
            };
            (first, initial(g) != '#', plain(&g.title))
        });
        let id = self.current().map(|g| g.id.clone());
        self.at = id.and_then(|id| games.iter().position(|g| g.id == id)).unwrap_or_else(|| self.at.min(games.len().saturating_sub(1)));
        self.games = games;
    }

    fn current(&self) -> Option<&Game> {
        self.games.get(self.at)
    }

    /// Starts over with another tab or order.
    fn change(&mut self, tab: Tab, order: Order, store: &Store) {
        (self.tab, self.order, self.at, self.games, self.seen) = (tab, order, 0, vec![], None);
        self.refresh(store);
    }

    /// Moves by one, a row or a letter. Returns whether it did.
    fn go(&mut self, a: Act) -> bool {
        let (at, n) = (self.at, self.games.len());
        if n == 0 {
            return false;
        }
        let last = n - 1;
        let letters = self.order == Order::Name;
        let to = match a {
            Act::Left => at.saturating_sub(1),
            Act::Right => (at + 1).min(last),
            Act::Up => at.checked_sub(self.columns).unwrap_or(at),
            // The last row may be short.
            Act::Down if at / self.columns < last / self.columns => (at + self.columns).min(last),
            Act::JumpAhead if letters => {
                let here = initial(&self.games[at]);
                (at..n).find(|i| initial(&self.games[*i]) != here).unwrap_or(last)
            }
            Act::JumpBack if letters => {
                // To the start of this letter, or of the one before it.
                let start = |i: usize| (0..=i).rev().find(|j| *j == 0 || initial(&self.games[j - 1]) != initial(&self.games[i])).unwrap_or(0);
                match start(at) {
                    s if s == at && s > 0 => start(s - 1),
                    s => s,
                }
            }
            Act::JumpAhead => (at + self.columns * 3).min(last),
            Act::JumpBack => at.saturating_sub(self.columns * 3),
            _ => return false,
        };
        std::mem::replace(&mut self.at, to) != to
    }
}

/// The collection as a screen; what it shows stays in the application.
pub struct Collection;

impl Page for Collection {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        for a in std::mem::take(&mut app.input.acts) {
            let s = &mut app.shelf;
            match (a, s.current().map(|g| g.id.clone())) {
                (Act::Back, _) => return false,
                (Act::Prev | Act::Next, _) => {
                    let n = s.tabs.len();
                    let i = s.tabs.iter().position(|t| *t == s.tab).unwrap_or(0);
                    s.change(s.tabs[(i + if a == Act::Next { 1 } else { n - 1 }) % n], s.order, &app.store);
                    moved(app);
                }
                (Act::View, _) => {
                    s.change(s.tab, s.order.next(), &app.store);
                    moved(app);
                }
                (Act::Search, _) => app.open(search::Search::default()),
                (Act::Ok, Some(id)) => app.play(&id),
                (Act::Options, Some(id)) => app.open(game::Options::new(id)),
                (Act::Favorite, Some(id)) => app.toggle_favorite(&id),
                _ => {
                    if s.go(a) {
                        moved(app);
                    }
                }
            }
        }
        let m = spots(ui).middle;
        let y = tabs(app, ui, pos2(m.left(), m.top()), m.width());
        if app.shelf.games.is_empty() {
            let (name, text) = match app.shelf.tab {
                Tab::Favorites => ("Aún no tienes favoritos", "Márcalos desde Inicio o desde aquí con el botón de favorito."),
                _ => ("Aún no hay juegos", "Elige sus carpetas en Ajustes › Juegos y BIOS."),
            };
            title(ui, pos2(m.left(), y + m.height() * 0.2), m.width(), name, text);
            footer(app, ui, &[(Act::Back, "Volver")], "");
            return true;
        }
        grid(app, ui, Rect::from_min_max(pos2(m.left(), y), m.max));
        let mut list = vec![(Act::Ok, "Jugar"), (Act::Options, "Opciones"), (Act::Favorite, "Favorito"), (Act::View, "Ordenar"), (Act::Back, "Volver")];
        if m.width() > 1000.0 && app.shelf.order == Order::Name {
            list.insert(4, (Act::JumpAhead, "Otra letra"));
        }
        let note = format!("{} de {}", app.shelf.at + 1, app.shelf.games.len());
        footer(app, ui, &list, &note);
        true
    }
}

/// The consoles, and how the games are ordered. Returns where they end.
fn tabs(app: &mut App, ui: &mut Ui, at: Pos2, width: f32) -> f32 {
    let c = pal(ui.ctx());
    let p = ui.painter().clone();
    let y = at.y + 26.0;
    let order = lines(&p, app.shelf.order.label(), theme::medium(17.0), c.muted, 200.0, 1);
    let ox = at.x + width - order.size().x;
    let spot = Rect::from_min_max(pos2(ox - 12.0, y - 22.0), pos2(at.x + width + 12.0, y + 22.0));
    let resp = press(ui, spot, "order", "Ordenar");
    if resp.hovered() {
        p.rect_filled(spot, 22.0, c.soft);
    }
    p.galley(pos2(ox, y - order.size().y / 2.0), order, c.muted);
    if resp.clicked() {
        app.input.later.push(Act::View);
        ui.ctx().request_repaint();
    }
    let g = app.glyphs;
    let (wl, wr) = (glyphs::width(&p, g, Act::Prev), glyphs::width(&p, g, Act::Next));
    glyphs::draw(&p, pos2(at.x, y), g, Act::Prev, c.muted);
    let left = at.x + wl + 8.0;
    let right = ox - 40.0 - wr - 8.0;
    let items: Vec<_> = app.shelf.tabs.iter().map(|t| (*t, p.layout_no_wrap(t.label().into(), theme::strong(18.0), c.text))).collect();
    // Too many consoles for the window: the tabs slide.
    let mut x = 0.0;
    let mut here = (0.0, 0.0);
    for (t, g) in &items {
        let w = g.size().x + 36.0;
        if *t == app.shelf.tab {
            here = (x, x + w);
        }
        x += w + 2.0;
    }
    let total = x;
    let most = (total - (right - left)).max(0.0);
    let to = app.shelf.slide.clamp((here.1 + 60.0 - (right - left)).min(most).max(0.0), (here.0 - 60.0).max(0.0).max((here.1 + 60.0 - (right - left)).min(most).max(0.0))).min(most);
    glide(ui.ctx(), &mut app.shelf.slide, to, 0.5);
    let room = Rect::from_min_max(pos2(left, y - 24.0), pos2(right, y + 24.0));
    let mut inner = ui.new_child(UiBuilder::new().max_rect(room));
    inner.set_clip_rect(room.intersect(ui.clip_rect()));
    let mut x = left - app.shelf.slide;
    let mut open = None;
    for (t, g) in items {
        let b = Rect::from_min_size(pos2(x, y - 23.0), vec2(g.size().x + 36.0, 46.0));
        x = b.right() + 2.0;
        if !room.intersects(b) {
            continue;
        }
        let resp = press(&inner, b, ("tab", t.label()), t.label());
        let on = t == app.shelf.tab;
        if on {
            inner.painter().rect_filled(b, 23.0, c.text);
        } else if resp.hovered() {
            inner.painter().rect_filled(b, 23.0, c.soft);
        }
        inner.painter().galley_with_override_text_color(b.center() - g.size() / 2.0, g, if on { c.bg } else { c.muted });
        if resp.clicked() && !on {
            open = Some(t);
        }
    }
    glyphs::draw(&p, pos2((x + 6.0).min(right + 8.0), y), g, Act::Next, c.muted);
    if let Some(t) = open {
        let s = &mut app.shelf;
        s.change(t, s.order, &app.store);
        moved(app);
    }
    y + 38.0
}

fn grid(app: &mut App, ui: &mut Ui, view: Rect) {
    let c = pal(ui.ctx());
    const GAP: f32 = 24.0;
    // Six in a row, or fewer in a small window.
    let n = (((view.width() + GAP) / (178.0 + GAP)) as usize).clamp(3, 6);
    let side = (view.width() - GAP * (n - 1) as f32) / n as f32;
    let line = side + 68.0;
    const TOP: f32 = 14.0;
    let s = &mut app.shelf;
    s.columns = n;
    let rows = s.games.len().div_ceil(n);
    let most = (rows as f32 * line + TOP - view.height()).max(0.0);
    if s.seen != Some(s.at) {
        let first = s.seen.is_none();
        s.seen = Some(s.at);
        let top = (s.at / n) as f32 * line;
        let low = (top + line + TOP - view.height()).max(0.0);
        s.to = if first { low } else { s.to.clamp(low, top.max(low)) };
        if first {
            s.scroll = s.to.min(most);
        }
    }
    if ui.rect_contains_pointer(view) {
        s.to -= ui.input(|i| i.smooth_scroll_delta().y);
    }
    s.to = s.to.clamp(0.0, most);
    glide(ui.ctx(), &mut s.scroll, s.to, 0.5);
    let (scroll, at) = (s.scroll, s.at);
    let mut inner = ui.new_child(UiBuilder::new().max_rect(view));
    inner.set_clip_rect(Rect::from_min_max(view.min - vec2(16.0, 0.0), view.max + vec2(16.0, 0.0)).intersect(ui.clip_rect()));
    let from = ((scroll / line) as usize) * n;
    let upto = (((scroll + view.height()) / line) as usize + 1) * n;
    let seen: Vec<(usize, Game)> = s.games.iter().cloned().enumerate().skip(from).take(upto.saturating_sub(from)).collect();
    for (i, g) in seen {
        let r = Rect::from_min_size(pos2(view.left() + (i % n) as f32 * (side + GAP), view.top() + TOP + (i / n) as f32 * line - scroll), Vec2::splat(side));
        let resp = press(&inner, r, ("game", i), &g.title);
        cover(app, inner.painter(), &g, r);
        if i == at {
            resp.request_focus();
            ring(inner.painter(), r, round(side));
        }
        let mut x = r.left();
        if g.favorite {
            star(inner.painter(), pos2(x + 7.0, r.bottom() + 25.0), 7.5, c.accent);
            x += 21.0;
        }
        let name = lines(inner.painter(), &g.title, theme::strong(17.0), c.text, r.right() - x, 1);
        inner.painter().galley(pos2(x, r.bottom() + 14.0), name, c.text);
        if resp.clicked() || resp.secondary_clicked() {
            if resp.secondary_clicked() || i == at {
                app.input.later.push(if resp.secondary_clicked() { Act::Options } else { Act::Ok });
            }
            (app.shelf.at, app.shelf.seen) = (i, Some(i));
            ui.ctx().request_repaint();
        }
    }
    let clear = c.bg.gamma_multiply(0.0);
    if scroll < most - 1.0 {
        fade(inner.painter(), Rect::from_min_max(pos2(view.left() - 16.0, view.bottom() - 34.0), view.max + vec2(16.0, 0.0)), clear, c.bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(titles: &[&str], columns: usize) -> Shelf {
        let games = titles.iter().map(|t| Game { id: t.to_string(), title: t.to_string(), ..Default::default() }).collect();
        Shelf { games, columns, ..Default::default() }
    }

    #[test]
    fn moves_by_letter() {
        let mut s = shelf(&["1942", "Ape", "Ázul", "Bomb", "Crash"], 6);
        let mut to = |a| {
            s.go(a);
            s.at
        };
        assert_eq!([to(Act::JumpAhead), to(Act::JumpAhead), to(Act::JumpAhead), to(Act::JumpAhead)], [1, 3, 4, 4]);
        assert_eq!([to(Act::JumpBack), to(Act::JumpBack), to(Act::JumpBack), to(Act::JumpBack)], [3, 1, 0, 0]);
    }

    #[test]
    fn moves_between_rows() {
        let mut s = shelf(&["a", "b", "c", "d", "e"], 3);
        s.at = 2;
        assert!(s.go(Act::Down) && s.at == 4);
        assert!(!s.go(Act::Down));
        assert!(s.go(Act::Up) && s.at == 1);
        assert!(!s.go(Act::Up));
    }
}

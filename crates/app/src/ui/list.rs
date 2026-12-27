//! The screens that are a list of things to choose or change: what they are
//! about on the left, and one column of large rows on the right.

use super::*;
use std::path::PathBuf;

/// A row of a list. `K` tells the screen which one it is.
pub struct Row<K> {
    key: K,
    name: String,
    kind: Kind,
    /// Said at the bottom while the player is on it.
    note: String,
    /// Something more about a switch.
    detail: String,
    danger: bool,
}

enum Kind {
    /// Separates what follows; it cannot be chosen.
    Head,
    /// Does or opens something. The value says how that is.
    Go(String, Tone),
    /// One of a few, changed with left and right.
    Pick(Vec<String>, usize),
    Switch(bool),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Ok,
    Warn,
    Bad,
}

impl<K> Row<K> {
    pub fn new(key: K, name: impl Into<String>) -> Self {
        Self { key, name: name.into(), kind: Kind::Go(String::new(), Tone::Plain), note: String::new(), detail: String::new(), danger: false }
    }

    /// The same row, as another screen tells which it is.
    pub fn map<T>(self, f: impl Fn(K) -> T) -> Row<T> {
        Row { key: f(self.key), name: self.name, kind: self.kind, note: self.note, detail: self.detail, danger: self.danger }
    }

    pub fn head(key: K, name: impl Into<String>) -> Self {
        Self { kind: Kind::Head, ..Self::new(key, name) }
    }

    pub fn value(self, v: impl Into<String>) -> Self {
        self.state(Tone::Plain, v)
    }

    pub fn state(self, t: Tone, v: impl Into<String>) -> Self {
        Self { kind: Kind::Go(v.into(), t), ..self }
    }

    pub fn pick(self, options: impl IntoIterator<Item = impl Into<String>>, at: usize) -> Self {
        Self { kind: Kind::Pick(options.into_iter().map(Into::into).collect(), at), ..self }
    }

    pub fn switch(self, on: bool) -> Self {
        Self { kind: Kind::Switch(on), ..self }
    }

    pub fn note(self, n: impl Into<String>) -> Self {
        Self { note: n.into(), ..self }
    }

    pub fn detail(self, d: impl Into<String>) -> Self {
        Self { detail: d.into(), ..self }
    }

    pub fn danger(self) -> Self {
        Self { danger: true, ..self }
    }
}

/// What the player did in a list.
#[derive(Debug, PartialEq)]
pub enum Did<K> {
    Nothing,
    Ok(K),
    /// Changed a row to its option of this number; a switch, to 0 or 1.
    Set(K, usize),
    Other(Act),
}

/// Where the player is in a list.
#[derive(Default)]
pub struct List {
    pub at: usize,
    /// There is nowhere to go back to.
    pub fixed: bool,
    scroll: f32,
    /// Where the scroll is going, and the row it went after.
    to: f32,
    seen: Option<usize>,
}

const ROW: f32 = 64.0;
const HEAD: f32 = 52.0;
const GAP: f32 = 4.0;

impl List {
    /// On a row other than the first.
    pub fn on(at: usize) -> Self {
        Self { at, ..Self::default() }
    }

    /// Moves to the nearest row that can be chosen, from `at` on.
    fn settle<K>(&mut self, rows: &[Row<K>]) {
        self.at = self.at.min(rows.len().saturating_sub(1));
        let good = |i: &usize| !matches!(rows[*i].kind, Kind::Head);
        self.at = (self.at..rows.len()).find(good).or_else(|| (0..self.at).rev().find(good)).unwrap_or(0);
    }

    /// Does one thing. Returns what the screen has to know.
    fn act<K: Clone>(&mut self, rows: &[Row<K>], a: Act) -> Did<K> {
        let good = |i: &usize| !matches!(rows[*i].kind, Kind::Head);
        let (at, n) = (self.at, rows.len());
        let mut go = |to: Option<usize>| {
            self.at = to.unwrap_or(at);
            Did::Nothing
        };
        let row = &rows[at];
        match (a, &row.kind) {
            (Act::Up, _) => go((0..at).rev().find(good)),
            (Act::Down, _) => go((at + 1..n).find(good)),
            (Act::JumpBack, _) => go((0..at).rev().filter(good).take(7).last()),
            (Act::JumpAhead, _) => go((at + 1..n).filter(good).take(7).last()),
            (Act::Left, Kind::Pick(o, i)) if !o.is_empty() => Did::Set(row.key.clone(), (i + o.len() - 1) % o.len()),
            (Act::Right | Act::Ok, Kind::Pick(o, i)) if !o.is_empty() => Did::Set(row.key.clone(), (i + 1) % o.len()),
            (Act::Ok, Kind::Switch(on)) => Did::Set(row.key.clone(), !on as usize),
            (Act::Ok, _) => Did::Ok(row.key.clone()),
            _ => Did::Other(a),
        }
    }

    /// Draws the rows and does what the player asks, if they are in it.
    pub fn show<K: Clone>(&mut self, app: &mut App, ui: &mut Ui, r: Rect, rows: &[Row<K>], here: bool) -> Did<K> {
        if rows.is_empty() {
            return app.input.acts.pop().filter(|_| here).map_or(Did::Nothing, Did::Other);
        }
        self.settle(rows);
        let mut did = Did::Nothing;
        if here {
            let before = self.at;
            for a in std::mem::take(&mut app.input.acts) {
                did = self.act(rows, a);
                if !matches!(did, Did::Nothing) {
                    break;
                }
            }
            if self.at != before || matches!(did, Did::Set(..)) {
                moved(app);
            }
        }
        let tops: Vec<f32> = rows
            .iter()
            .scan(0.0, |y, row| {
                let top = *y;
                *y += if matches!(row.kind, Kind::Head) { HEAD } else { ROW } + GAP;
                Some(top)
            })
            .collect();
        let total = tops[rows.len() - 1] + ROW;
        let most = (total - r.height()).max(0.0);
        if self.seen != Some(self.at) {
            // With something of what is around it.
            let first = self.seen.is_none();
            self.seen = Some(self.at);
            let top = tops[self.at];
            self.to = self.to.clamp((top + ROW * 1.8 - r.height()).max(0.0), (top - ROW * 0.8).max(0.0).max((top + ROW * 1.8 - r.height()).max(0.0)));
            if first {
                self.scroll = self.to;
            }
        }
        if ui.rect_contains_pointer(r) {
            self.to -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.to = self.to.clamp(0.0, most);
        glide(ui.ctx(), &mut self.scroll, self.to, 0.5);

        let mut inner = ui.new_child(UiBuilder::new().max_rect(r));
        // The ring of a row at either end needs a little more.
        let mut clip = r.expand2(vec2(6.0, 0.0));
        clip.min.y -= if self.scroll < 1.0 { 6.0 } else { 0.0 };
        clip.max.y += if self.scroll > most - 1.0 { 6.0 } else { 0.0 };
        inner.set_clip_rect(clip.intersect(ui.clip_rect()));
        for (i, row) in rows.iter().enumerate() {
            let h = if matches!(row.kind, Kind::Head) { HEAD } else { ROW };
            let b = Rect::from_min_size(pos2(r.left(), r.top() + tops[i] - self.scroll), vec2(r.width(), h));
            if b.bottom() < r.top() - 10.0 || b.top() > r.bottom() + 10.0 {
                continue;
            }
            if let Some(back) = draw(&inner, b, i, row, here && i == self.at) {
                self.at = i;
                self.seen = Some(i);
                did = self.act(rows, if back { Act::Left } else { Act::Ok });
            }
        }
        // There is more this way.
        let bg = pal(ui.ctx()).bg;
        let clear = bg.gamma_multiply(0.0);
        if self.scroll > 1.0 {
            fade(inner.painter(), Rect::from_min_max(r.min - vec2(6.0, 0.0), pos2(r.right() + 6.0, r.top() + 24.0)), bg, clear);
        }
        if self.scroll < most - 1.0 {
            fade(inner.painter(), Rect::from_min_max(pos2(r.left() - 6.0, r.bottom() - 56.0), r.max + vec2(6.0, 0.0)), clear, bg);
        }
        did
    }
}

/// Draws a row. When it is clicked, returns whether it was to go back to the
/// option before.
fn draw<K>(ui: &Ui, r: Rect, i: usize, row: &Row<K>, on: bool) -> Option<bool> {
    let c = pal(ui.ctx());
    let p = ui.painter();
    if let Kind::Head = row.kind {
        let g = lines(p, &row.name, theme::medium(16.0), c.muted, r.width() - 48.0, 1);
        p.galley(pos2(r.left() + 24.0, r.bottom() - g.size().y - 8.0), g, c.muted);
        return None;
    }
    let resp = press(ui, r, ("row", i), &row.name);
    if on {
        resp.request_focus();
        p.rect_filled(r, 20.0, c.panel);
        p.rect_stroke(r.expand(1.0), 21.0, Stroke::new(4.0, c.accent), StrokeKind::Middle);
    } else if resp.hovered() {
        p.rect_filled(r, 20.0, c.soft.gamma_multiply(0.6));
    }
    let (y, mut right) = (r.center().y, r.right() - 24.0);
    let mut back = false;
    match &row.kind {
        Kind::Head => {}
        Kind::Go(v, tone) => {
            let color = match tone {
                Tone::Plain => c.muted,
                Tone::Ok => c.ok,
                Tone::Warn => c.warn,
                Tone::Bad => c.bad,
            };
            let g = lines(p, v, theme::text(19.0), color, r.width() * 0.56, 1);
            right -= g.size().x;
            p.galley(pos2(right, y - g.size().y / 2.0), g, color);
        }
        Kind::Pick(options, at) => {
            let g = lines(p, options.get(*at).map_or("", |s| s), theme::medium(19.0), c.text, r.width() * 0.5, 1);
            let w = g.size().x.max(120.0);
            let shown = on || resp.hovered();
            if shown {
                glyphs::arrow(p, pos2(right - 6.0, y), vec2(1.3, 0.0), c.text);
                glyphs::arrow(p, pos2(right - w - 42.0, y), vec2(-1.3, 0.0), c.text);
            }
            let x = if shown { right - 24.0 - w / 2.0 - g.size().x / 2.0 } else { right - g.size().x };
            let color = if shown { c.text } else { c.muted };
            p.galley_with_override_text_color(pos2(x, y - g.size().y / 2.0), g, color);
            back = resp.interact_pointer_pos().is_some_and(|m| m.x < right - 24.0 - w / 2.0 && m.x > right - w - 80.0);
            right -= w + 48.0;
        }
        Kind::Switch(v) => {
            let t = ui.ctx().animate_bool_with_time(resp.id.with("switch"), *v, 0.12);
            let sw = Rect::from_min_size(pos2(right - 54.0, y - 16.0), vec2(54.0, 32.0));
            p.rect_filled(sw, 16.0, theme::mix(if c.dark { Color32::from_gray(0x6c) } else { Color32::from_gray(0x8c) }, c.accent, t));
            p.circle_filled(pos2(egui::lerp(sw.left() + 16.0..=sw.right() - 16.0, t), y), 13.0, Color32::WHITE);
            let g = lines(p, &row.detail, theme::text(18.0), c.muted, r.width() * 0.45, 1);
            right = sw.left() - 18.0 - g.size().x;
            p.galley(pos2(right, y - g.size().y / 2.0), g, c.muted);
        }
    }
    let ink = if row.danger { c.bad } else { c.text };
    let g = lines(p, &row.name, theme::strong(20.0), ink, right - r.left() - 44.0, 1);
    p.galley(pos2(r.left() + 24.0, y - g.size().y / 2.0), g, ink);
    resp.clicked().then_some(back)
}

/// What a list is about.
pub struct Head {
    pub title: String,
    pub about: String,
    pub tile: Tile,
}

pub enum Tile {
    Game(Game),
    /// A colour, something small and a name.
    Name(Color32, String, String),
    Icon(Icon),
    Picture(PathBuf),
}

/// A whole screen with a list.
pub fn sheet<K: Clone>(app: &mut App, ui: &mut Ui, head: Head, list: &mut List, rows: &[Row<K>]) -> Did<K> {
    let m = spots(ui).middle;
    let y = m.top() + m.height() * if m.height() < 460.0 { 0.0 } else { 0.11 };
    let y = title(ui, pos2(m.left(), y), m.width(), &head.title, &head.about) + 24.0;
    let mut x = m.left();
    let side = 312.0_f32.min(m.bottom() - y - 24.0);
    if m.width() > 900.0 && side > 120.0 {
        let r = Rect::from_min_size(pos2(x, y), Vec2::splat(side));
        match head.tile {
            Tile::Game(g) => cover(app, ui.painter(), &g, r),
            Tile::Name(color, small, name) => named(ui.painter(), r, color, &small, &name),
            Tile::Icon(i) => blank(ui.painter(), r, i),
            Tile::Picture(path) => match app.images.get(&path, 0) {
                Some(t) => picture(ui.painter(), &t, r),
                None => blank(ui.painter(), r, Icon::Folder),
            },
        }
        x += side + 64.0;
    }
    let r = Rect::from_min_max(pos2(x, y), pos2(m.right().min(x + 820.0), m.bottom() - 6.0));
    let did = list.show(app, ui, r, rows, true);
    let row = rows.get(list.at);
    let mut hints = vec![(Act::Ok, "Elegir")];
    hints.extend(row.filter(|r| matches!(r.kind, Kind::Pick(..))).map(|_| (Act::Left, "Cambiar")));
    if !list.fixed {
        hints.push((Act::Back, "Volver"));
    }
    footer(app, ui, &hints, row.map_or("", |r| &r.note));
    did
}

/// The note of the row the player is on, and whether left and right change it.
pub fn noted<K>(list: &List, rows: &[Row<K>]) -> (String, bool) {
    rows.get(list.at).map_or(Default::default(), |r| (r.note.clone(), matches!(r.kind, Kind::Pick(..))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_and_changes() {
        let rows = [
            Row::head(0, "a"),
            Row::new(1, "b"),
            Row::head(2, "c"),
            Row::new(3, "d").pick(["x", "y", "z"], 0),
            Row::new(4, "e").switch(true),
        ];
        let mut l = List::default();
        l.settle(&rows);
        assert_eq!(l.at, 1);
        assert_eq!(l.act(&rows, Act::Up), Did::Nothing);
        assert_eq!((l.at, l.act(&rows, Act::Ok), l.act(&rows, Act::Left)), (1, Did::Ok(1), Did::Other(Act::Left)));
        l.act(&rows, Act::Down);
        assert_eq!((l.at, l.act(&rows, Act::Left), l.act(&rows, Act::Ok)), (3, Did::Set(3, 2), Did::Set(3, 1)));
        l.act(&rows, Act::JumpAhead);
        assert_eq!((l.at, l.act(&rows, Act::Ok)), (4, Did::Set(4, 0)));
        // The rows changed under the player.
        l.settle(&rows[..3]);
        assert_eq!(l.at, 1);
    }
}

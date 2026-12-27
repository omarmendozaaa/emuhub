//! Choosing who plays and who watches: everybody takes a place from their
//! own gamepad.

use super::*;
use crate::seats::Sitter;
use emuhub_core::players::{MOST, Players};

/// What everybody has to know.
pub const HOW: &str = "Pulsad L y R a la vez para jugar, y B para dejar el sitio y solo mirar.";

/// The places for a game, before it starts.
pub struct SeatsPage {
    game: Game,
    limits: Players,
    max: usize,
    /// The emulator, if it numbers the gamepads as it likes.
    decides: Option<String>,
    /// Where the player is: on the places or, below, on the buttons.
    up: bool,
    at: usize,
    button: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Start,
    Most,
    Back,
}

impl SeatsPage {
    pub fn new(game: Game, limits: Players, max: usize, decides: Option<String>) -> Self {
        Self { game, limits, max, decides, up: false, at: 0, button: 0 }
    }

    /// One more, and from the most back to one. What the user says of a game
    /// is remembered.
    fn change_most(&mut self, app: &mut App) {
        self.max = self.max % self.limits.top + 1;
        self.at = self.at.min(self.max - 1);
        let said = (self.max != self.limits.usual).then_some(self.max as u8);
        let r = app.store.update_game(&self.game.id, |g| g.players = said);
        app.check(r);
        app.sound(Sound::Move);
    }

    fn start(&self, app: &mut App) -> bool {
        if app.seats.seated(self.max) == 0 {
            app.fail("Falta alguien que juegue: pulsa L y R a la vez, o la Q del teclado");
            return false;
        }
        app.launch(self.game.clone(), Some(self.max));
        true
    }
}

impl Page for SeatsPage {
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let n = app.seats.seated(self.max);
        let start = if n > 1 { format!("Empezar con {n}") } else { "Empezar".to_string() };
        let most = format!("Máximo: {}", self.max);
        let mut items = vec![(Do::Start, Item { main: true, off: n == 0, ..Item::text(&start) })];
        if self.limits.top > 1 {
            items.push((Do::Most, Item::text(&most)));
        }
        items.push((Do::Back, Item::text("Volver")));
        let (does, items): (Vec<Do>, Vec<Item>) = items.into_iter().unzip();

        let mut chosen = None;
        for a in listen(app, self.max) {
            let before = (self.up, self.at, self.button);
            match a {
                Act::Up => self.up = true,
                Act::Down => self.up = false,
                Act::Left if self.up => self.at = self.at.saturating_sub(1),
                Act::Right if self.up => self.at = (self.at + 1).min(self.max - 1),
                Act::Left => self.button = self.button.saturating_sub(1),
                Act::Right => self.button = (self.button + 1).min(items.len() - 1),
                Act::Ok if self.up => change(app, self.at, me(app)),
                Act::Ok => chosen = Some(does[self.button]),
                Act::Menu => chosen = Some(Do::Start),
                Act::Options if self.limits.top > 1 => chosen = Some(Do::Most),
                Act::Back => return false,
                _ => {}
            }
            if before != (self.up, self.at, self.button) {
                moved(app);
            }
        }

        let m = spots(ui).middle;
        let height = (m.height() - 270.0).clamp(104.0, 250.0);
        let top = m.top() + (m.height() - height - 270.0).max(0.0) * 0.3;
        let y = title(ui, pos2(m.left(), top), m.width(), &self.game.title, HOW) + 26.0;
        let (clicked, y) = row(app, ui, Rect::from_min_size(pos2(m.left(), y), vec2(m.width(), height)), self.max, self.up.then_some(self.at));
        if let Some(i) = clicked {
            (self.up, self.at) = (true, i);
            change(app, i, Sitter::Keyboard);
        }
        watchers(app, ui, pos2(m.left(), y + 16.0), m.width(), self.max);
        let low = y + 56.0;
        let center = pos2(m.center().x, low + ((m.bottom() - low) * 0.5).max(38.0));
        if let Some(i) = bar(ui, center, &items, (!self.up).then_some(self.button)) {
            (self.up, self.button) = (false, i);
            chosen = Some(does[i]);
        }

        let note = match &self.decides {
            _ if !self.up && does[self.button] == Do::Most => {
                let usual = human::count(self.limits.usual, "jugador", "jugadores");
                format!("Lo normal en este juego es {usual}. Si admite otra cantidad, cámbiala: EmuHub se acordará.")
            }
            Some(e) => format!("En {e}, el número de cada jugador lo decide el orden en que se conectaron los mandos, y el de quien solo mira también podría entrar."),
            None => String::new(),
        };
        let mut hints = vec![];
        if self.up {
            hints.push((Act::Ok, if app.seats.at(self.at).is_some() { "Liberar el sitio" } else { "Sentarme aquí" }));
            hints.push((Act::Down, "Empezar"));
        } else {
            hints.push((Act::Ok, "Elegir"));
            if app.seats.seated(self.max) > 0 {
                hints.push((Act::Menu, "Empezar"));
            }
        }
        hints.extend(own_hints(app));
        footer(app, ui, &hints, &note);

        match chosen {
            Some(Do::Start) => !self.start(app),
            Some(Do::Most) => {
                self.change_most(app);
                true
            }
            Some(Do::Back) => false,
            None => true,
        }
    }
}

/// What the player holds: a gamepad or the keyboard.
pub fn me(app: &App) -> Sitter {
    app.input.last_pad.map_or(Sitter::Keyboard, Sitter::Pad)
}

/// How whoever moves the screen sits down, stands up or goes back.
pub fn own_hints(app: &App) -> Vec<(Act, &'static str)> {
    match app.seats.place(me(app)) {
        Some(_) => vec![(Act::Back, "Solo mirar")],
        None if me(app) == Sitter::Keyboard => vec![(Act::Prev, "Sentarme"), (Act::Back, "Volver")],
        None => vec![(Act::Back, "Volver")],
    }
}

/// Takes in who sits down and who stands up, guests too. Returns the rest of
/// what was asked for.
pub fn listen(app: &mut App, max: usize) -> Vec<Act> {
    for id in std::mem::take(&mut app.input.sit) {
        sit(app, Sitter::Pad(id), max);
    }
    for (id, a) in std::mem::take(&mut app.input.guests) {
        app.seats.touch(id);
        if a == Act::Back {
            stand(app, Sitter::Pad(id));
        }
    }
    let mut rest = vec![];
    for (a, by) in std::mem::take(&mut app.input.acts).into_iter().zip(std::mem::take(&mut app.input.by)) {
        let who = by.map_or(Sitter::Keyboard, Sitter::Pad);
        if let Some(id) = by {
            app.seats.touch(id);
        }
        match (a, by) {
            (Act::Back, _) if stand(app, who) => {}
            // One of the two alone says nothing.
            (Act::Prev | Act::Next, Some(_)) => {}
            (Act::Prev | Act::Next, None) => sit(app, who, max),
            _ => rest.push(a),
        }
    }
    rest
}

fn sit(app: &mut App, who: Sitter, max: usize) {
    let before = app.seats.place(who);
    if !app.seats.sit(who, max) {
        app.fail("todos los sitios están ocupados: alguien tiene que dejar el suyo");
    } else if app.seats.place(who) != before {
        app.sound(Sound::Ok);
    }
    if let Sitter::Pad(id) = who {
        app.seats.touch(id);
    }
}

fn stand(app: &mut App, who: Sitter) -> bool {
    let had = app.seats.stand(who);
    if had {
        app.sound(Sound::Back);
    }
    had
}

/// Leaves a place free, whoever has it; a free one is for who asks.
pub fn change(app: &mut App, place: usize, who: Sitter) {
    if let Some(who) = app.seats.at(place) {
        stand(app, who);
    } else {
        app.seats.take(who, place);
        app.sound(Sound::Ok);
    }
}

/// The places side by side. Returns the one clicked and where they end.
pub fn row(app: &App, ui: &Ui, r: Rect, max: usize, at: Option<usize>) -> (Option<usize>, f32) {
    const GAP: f32 = 22.0;
    let c = pal(ui.ctx());
    let size = vec2(((r.width() - GAP * 3.0) / 4.0).min(r.height() * 1.5), r.height());
    let mut clicked = None;
    for i in 0..max {
        let q = Rect::from_min_size(pos2(r.left() + i as f32 * (size.x + GAP), r.top()), size);
        let who = app.seats.at(i);
        let name = who.map(|w| app.seats.name(w));
        let resp = press(ui, q, ("seat", i), &format!("Jugador {}: {}", i + 1, name.as_deref().unwrap_or("libre")));
        if resp.clicked() {
            clicked = Some(i);
        }
        let p = ui.painter();
        const ROUND: f32 = 22.0;
        if who.is_some() {
            p.rect_filled(q, ROUND, c.panel);
        } else {
            p.rect_stroke(q.shrink(0.75), ROUND, Stroke::new(1.5, c.line), StrokeKind::Middle);
        }
        // It nods when its buttons are pressed.
        const NOD: f32 = 0.22;
        let nod = app.seats.touched(i).map_or(0.0, |t| (1.0 - t.as_secs_f32() / NOD).max(0.0));
        if nod > 0.0 {
            ui.ctx().request_repaint();
        }
        let center = pos2(q.center().x, q.top() + size.y * 0.33 - nod * size.y * 0.03);
        let w = (size.x * 0.6).min(size.y * 0.66);
        match who {
            Some(Sitter::Keyboard) => keyboard(p, center, w, &c),
            _ => gamepad(p, center, w, &c, who.is_some()),
        }
        lights(p, pos2(q.center().x, q.top() + size.y * 0.635), if who.is_some() { i + 1 } else { 0 }, &c);
        let small = size.y < 160.0;
        match name {
            Some(n) => {
                let g = lines(p, &n, theme::strong((size.y * 0.08).clamp(14.0, 20.0)), c.text, size.x - 24.0, 1);
                let y = q.top() + size.y * if small { 0.82 } else { 0.76 };
                p.galley(pos2(q.center().x - g.size().x / 2.0, y - g.size().y / 2.0), g, c.text);
                if !small {
                    p.text(pos2(q.center().x, q.top() + size.y * 0.875), Align2::CENTER_CENTER, format!("Jugador {}", i + 1), theme::text(15.0), c.muted);
                }
            }
            None => ask_both(p, pos2(q.center().x, q.top() + size.y * 0.82), c.muted),
        }
        if at == Some(i) {
            resp.request_focus();
            ring(p, q, ROUND);
        }
    }
    (clicked, r.bottom())
}

/// The two buttons that take a place.
fn ask_both(p: &Painter, center: Pos2, color: Color32) {
    use glyphs::{Glyphs::Nintendo, draw, width};
    const PLUS: f32 = 24.0;
    let w = width(p, Nintendo, Act::Prev);
    let left = center.x - w - PLUS / 2.0;
    draw(p, pos2(left, center.y), Nintendo, Act::Prev, color);
    p.text(center, Align2::CENTER_CENTER, "+", theme::strong(17.0), color);
    draw(p, pos2(center.x + PLUS / 2.0, center.y), Nintendo, Act::Next, color);
}

/// As on the gamepads of a console: as many as the player's number.
fn lights(p: &Painter, center: Pos2, on: usize, c: &theme::Palette) {
    const SIZE: f32 = 9.0;
    const STEP: f32 = 16.0;
    for i in 0..MOST {
        let at = pos2(center.x + (i as f32 - (MOST - 1) as f32 / 2.0) * STEP, center.y);
        p.rect_filled(Rect::from_center_size(at, Vec2::splat(SIZE)), 2.5, if i < on { c.accent } else { c.soft });
    }
}

/// Who is there without a place.
pub fn watchers(app: &App, ui: &Ui, at: Pos2, width: f32, max: usize) {
    let c = pal(ui.ctx());
    let p = ui.painter();
    let all = app.seats.watching(max);
    if all.is_empty() {
        return;
    }
    const H: f32 = 34.0;
    let y = at.y + H / 2.0;
    let g = lines(p, "Mirando", theme::medium(15.0), c.muted, 100.0, 1);
    let mut x = at.x + g.size().x + 14.0;
    p.galley(pos2(at.x, y - g.size().y / 2.0), g, c.muted);
    for (i, name) in all.iter().enumerate() {
        let left = all.len() - i;
        let g = lines(p, name, theme::medium(15.0), c.text, 220.0, 1);
        let more = x + g.size().x + 32.0 > at.x + width - if left > 1 { 60.0 } else { 0.0 };
        let g = if more { lines(p, &format!("+{left}"), theme::medium(15.0), c.text, 80.0, 1) } else { g };
        let r = Rect::from_min_size(pos2(x, at.y), vec2(g.size().x + 28.0, H));
        p.rect_filled(r, H / 2.0, c.soft);
        p.galley(pos2(x + 14.0, y - g.size().y / 2.0), g, c.text);
        x = r.right() + 8.0;
        if more {
            break;
        }
    }
}

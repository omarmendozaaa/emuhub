//! Writing with a gamepad: a keyboard on the screen, and the screen to write
//! one thing. The real keyboard writes too.

use super::*;
use crate::input::Typed;

/// The keys, ten in a row, and the wide ones under them.
const LOWER: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjklñ", "zxcvbnm,.-"];
const SYMBOLS: [&str; 4] = ["!\"#$%&/()=", "@{}[]<>\\|~", "áéíóúü¿?¡'", ":;,._-+*^`"];
const LETTERS: usize = 40;
const WIDE: usize = 5;

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Press {
    Type(char),
    Erase,
    Done,
    /// Left the keyboard upwards.
    Up,
}

#[derive(Default)]
pub struct Keys {
    at: usize,
    upper: bool,
    symbols: bool,
}

/// How large the keyboard is.
pub const SIZE: Vec2 = vec2(842.0, 332.0);

impl Keys {
    fn letter(&self, i: usize) -> char {
        let c = (if self.symbols { SYMBOLS } else { LOWER })[i / 10].chars().nth(i % 10).unwrap_or(' ');
        if self.upper { c.to_uppercase().next().unwrap_or(c) } else { c }
    }

    fn go(&mut self, a: Act) -> Option<Press> {
        let at = self.at;
        let wide = at >= LETTERS;
        self.at = match a {
            Act::Left | Act::Right => {
                let (start, n) = if wide { (LETTERS, WIDE) } else { (at / 10 * 10, 10) };
                start + (at - start + if a == Act::Right { 1 } else { n - 1 }) % n
            }
            Act::Up if at < 10 => return Some(Press::Up),
            Act::Up if wide => 30 + (at - LETTERS) * 2,
            Act::Up => at - 10,
            Act::Down if wide => at,
            Act::Down if at >= 30 => LETTERS + (at - 30) / 2,
            _ => at + 10,
        };
        None
    }

    fn press(&mut self) -> Option<Press> {
        match self.at {
            i if i < LETTERS => {
                let c = self.letter(i);
                // One capital at a time.
                self.upper = false;
                Some(Press::Type(c))
            }
            40 => {
                (self.upper, self.symbols) = (!self.upper, false);
                None
            }
            41 => {
                (self.symbols, self.upper) = (!self.symbols, false);
                None
            }
            42 => Some(Press::Type(' ')),
            43 => Some(Press::Erase),
            _ => Some(Press::Done),
        }
    }

    /// What a button does on the keyboard, if it is for it.
    pub fn act(&mut self, a: Act) -> Option<Press> {
        match a {
            Act::Up | Act::Down | Act::Left | Act::Right => self.go(a),
            Act::Ok => self.press(),
            Act::Options => Some(Press::Erase),
            Act::Favorite => Some(Press::Type(' ')),
            Act::Menu => Some(Press::Done),
            _ => None,
        }
    }

    /// Draws it in the middle of an area, smaller if it does not fit.
    pub fn show(&mut self, ui: &mut Ui, area: Rect, here: bool) -> Option<Press> {
        let c = pal(ui.ctx());
        let k = (area.width() / SIZE.x).min(area.height() / SIZE.y).min(1.0);
        let panel = Rect::from_center_size(area.center(), SIZE * k);
        floating(ui.painter(), panel, 34.0 * k);
        let mut pressed = None;
        for i in 0..LETTERS + WIDE {
            let (row, x, w) = if i < LETTERS { (i / 10, (i % 10) as f32 * 82.0, 76.0) } else { (4, (i - LETTERS) as f32 * 164.0, 158.0) };
            let r = Rect::from_min_size(panel.min + vec2(14.0 + x, 14.0 + row as f32 * 62.0) * k, vec2(w, 56.0) * k);
            let text = match i {
                40 => "Mayús".to_string(),
                41 => if self.symbols { "Letras" } else { "Símbolos" }.into(),
                42 => "Espacio".into(),
                43 => "Borrar".into(),
                44 => "Listo".into(),
                _ => self.letter(i).to_string(),
            };
            let resp = press(ui, r, ("key", i), &text);
            let held = (i == 40 && self.upper) || (i == 41 && self.symbols);
            let (fill, ink) = match i {
                44 => (c.accent, Color32::WHITE),
                _ if held => (c.text, c.bg),
                _ if resp.hovered() => (c.soft, c.text),
                _ => (c.bg, c.text),
            };
            let p = ui.painter();
            p.rect_filled(r, 18.0 * k, fill);
            p.text(r.center(), Align2::CENTER_CENTER, text, theme::medium(if i < LETTERS { 22.0 } else { 17.0 } * k), ink);
            if here && i == self.at {
                p.rect_stroke(r, 18.0 * k, Stroke::new(4.0, if i == 44 { c.text } else { c.accent }), StrokeKind::Middle);
            }
            if resp.clicked() {
                self.at = i;
                pressed = self.press();
            }
        }
        pressed
    }
}

/// Text being written and where it goes on.
#[derive(Default)]
pub struct Text {
    pub text: String,
    /// In characters.
    caret: usize,
}

impl Text {
    pub fn new(text: String) -> Self {
        Self { caret: text.chars().count(), text }
    }

    fn byte(&self, n: usize) -> usize {
        self.text.char_indices().nth(n).map_or(self.text.len(), |c| c.0)
    }

    pub fn insert(&mut self, s: &str) {
        // One line: what is pasted often ends in another.
        let s: String = s.trim_matches(['\n', '\r']).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        self.text.insert_str(self.byte(self.caret), &s);
        self.caret += s.chars().count();
    }

    pub fn erase(&mut self) {
        if self.caret > 0 {
            self.caret -= 1;
            self.text.remove(self.byte(self.caret));
        }
    }

    /// Does what the keyboard says, but for the keys that leave the text.
    pub fn typed(&mut self, t: &Typed) {
        let n = self.text.chars().count();
        match t {
            Typed::Text(s) => self.insert(s),
            Typed::Erase => self.erase(),
            Typed::Delete if self.caret < n => drop(self.text.remove(self.byte(self.caret))),
            Typed::Left => self.caret = self.caret.saturating_sub(1),
            Typed::Right => self.caret = (self.caret + 1).min(n),
            Typed::Home => self.caret = 0,
            Typed::End => self.caret = n,
            _ => {}
        }
    }

    /// Draws the text with its caret, showing the part around it when it is
    /// too long.
    pub fn draw(&mut self, ui: &Ui, r: Rect, size: f32, hint: &str) {
        let c = pal(ui.ctx());
        let g = ui.painter().layout_no_wrap(self.text.clone(), theme::medium(size), c.text);
        let x = g.pos_from_cursor(egui::text::CCursor::new(self.caret)).left();
        let shift = (x - r.width() + 8.0).max(0.0);
        let p = ui.painter().with_clip_rect(r.expand2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
        let at = pos2(r.left() - shift, r.center().y - g.size().y / 2.0);
        if self.text.is_empty() {
            p.text(at + vec2(6.0, 0.0), Align2::LEFT_TOP, hint, theme::text(size), c.muted);
        }
        let resp = ui.interact(r, Id::unique("text"), Sense::click()).on_hover_cursor(CursorIcon::Text);
        if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
            self.caret = g.cursor_from_pos(m - at).index.into();
        }
        p.galley(at, g, c.text);
        let caret = Rect::from_center_size(pos2(at.x + x + 1.5, r.center().y), vec2(3.0, size * 1.1));
        p.rect_filled(caret, 1.5, c.accent);
        // Where the windows that help write other languages go.
        ui.ctx().output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: Default::default(), rect: r, cursor_rect: caret, should_interrupt_composition: false }));
    }
}

/// What to do with the text once written. An error leaves it on screen.
type Then = Box<dyn Fn(&mut App, &str) -> Result<(), String>>;

/// The screen to write one thing.
pub struct Write {
    title: String,
    about: String,
    hint: String,
    text: Text,
    keys: Keys,
    error: String,
    then: Then,
}

impl Write {
    pub fn new(title: impl Into<String>, about: impl Into<String>, text: impl Into<String>, then: impl Fn(&mut App, &str) -> Result<(), String> + 'static) -> Self {
        Self { title: title.into(), about: about.into(), hint: String::new(), text: Text::new(text.into()), keys: Keys::default(), error: String::new(), then: Box::new(then) }
    }

    pub fn hint(self, h: impl Into<String>) -> Self {
        Self { hint: h.into(), ..self }
    }
}

fn clipboard() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}

impl Page for Write {
    fn writing(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let mut done = false;
        for t in std::mem::take(&mut app.input.typed) {
            done |= t == Typed::Enter;
            self.text.typed(&t);
        }
        let mut pressed = vec![];
        for a in std::mem::take(&mut app.input.acts) {
            match a {
                Act::Back => return false,
                Act::Prev => self.text.typed(&Typed::Left),
                Act::Next => self.text.typed(&Typed::Right),
                Act::View | Act::Paste => match clipboard() {
                    Some(t) => self.text.insert(&t),
                    None => app.fail("No hay ningún texto copiado"),
                },
                // From the hints: the keyboard has its own.
                Act::Ok if app.input.by_keyboard() => done = true,
                _ => pressed.extend(self.keys.act(a)),
            }
            app.sound(Sound::Move);
        }
        let m = spots(ui).middle;
        let compact = m.height() < 460.0;
        let y = m.top() + m.height() * if compact { 0.0 } else { 0.05 };
        let y = title(ui, pos2(m.left(), y), m.width(), &self.title, &self.about) + 18.0;
        let c = pal(ui.ctx());
        let field = Rect::from_min_size(pos2(m.left(), y), vec2(m.width(), if compact { 52.0 } else { 72.0 }));
        ui.painter().rect_filled(field, 20.0, c.panel);
        self.text.draw(ui, field.shrink2(vec2(24.0, 0.0)), if compact { 20.0 } else { 24.0 }, &self.hint);
        let mut y = field.bottom();
        if !self.error.is_empty() {
            let g = lines(ui.painter(), &capital(&self.error), theme::medium(17.0), c.bad, m.width() - 48.0, 2);
            ui.painter().galley(pos2(m.left() + 24.0, y + 10.0), g.clone(), c.bad);
            y += 10.0 + g.size().y;
        }
        let here = !app.input.by_keyboard();
        pressed.extend(self.keys.show(ui, Rect::from_min_max(pos2(m.left(), y + 14.0), m.max - vec2(0.0, 14.0)), here));
        for p in pressed {
            match p {
                Press::Type(c) => self.text.insert(&c.to_string()),
                Press::Erase => self.text.erase(),
                Press::Done => done = true,
                Press::Up => {}
            }
            ui.ctx().request_repaint();
        }
        let list: &[(Act, &str)] = if here {
            &[(Act::Ok, "Escribir"), (Act::Options, "Borrar"), (Act::Paste, "Pegar"), (Act::Menu, "Listo"), (Act::Back, "Volver")]
        } else {
            &[(Act::Paste, "Pegar"), (Act::Ok, "Listo"), (Act::Back, "Volver")]
        };
        footer(app, ui, list, "");
        if done {
            match (self.then)(app, self.text.text.trim()) {
                Ok(()) => return false,
                Err(e) => self.error = e,
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_keyboard() {
        for row in LOWER.iter().chain(&SYMBOLS) {
            assert_eq!(row.chars().count(), 10);
        }
        let mut k = Keys::default();
        assert_eq!(k.act(Act::Up), Some(Press::Up));
        k.act(Act::Left);
        assert_eq!(k.act(Act::Ok), Some(Press::Type('0')));
        for _ in 0..5 {
            k.act(Act::Down);
        }
        // The last wide key is under the last two.
        assert_eq!((k.at, k.act(Act::Ok)), (44, Some(Press::Done)));
        k.act(Act::Right);
        assert_eq!((k.at, k.act(Act::Ok), k.upper), (40, None, true));
        k.act(Act::Up);
        assert_eq!((k.act(Act::Ok), k.act(Act::Ok)), (Some(Press::Type('Z')), Some(Press::Type('z'))));
    }

    #[test]
    fn writes_in_the_middle() {
        let mut t = Text::new("año".into());
        for x in [Typed::Left, Typed::Erase, Typed::Text("nn\n".into()), Typed::Delete, Typed::End, Typed::Text("a\nb".into()), Typed::Home, Typed::Erase] {
            t.typed(&x);
        }
        assert_eq!((t.text.as_str(), t.caret), ("anna b", 0));
    }
}

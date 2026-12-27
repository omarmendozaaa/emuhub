//! Finding a game by its name.

use super::{*, strip::Strip, write::{Keys, Press, SIZE, Text}};
use crate::input::Typed;

#[derive(Default)]
pub struct Search {
    text: Text,
    found: Vec<Game>,
    /// What `found` answers to: the words and the state of the library.
    asked: Option<(String, u64)>,
    strip: Strip,
    keys: Keys,
    /// On the games rather than on the keyboard.
    up: bool,
}

/// More would not help: another letter does.
const MOST: usize = 60;

/// Games whose titles have all the words; first, those that start with them.
fn find(games: Vec<Game>, query: &str) -> Vec<Game> {
    let words: Vec<String> = plain(query).split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut found: Vec<(bool, String, Game)> = games
        .into_iter()
        .map(|g| (plain(&g.title), g))
        .filter(|(t, _)| words.iter().all(|w| t.contains(w.as_str())))
        .map(|(t, g)| (!t.starts_with(&words[0]), t, g))
        .collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    found.into_iter().map(|f| f.2).collect()
}

impl Page for Search {
    fn writing(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let mut pressed = vec![];
        for t in std::mem::take(&mut app.input.typed) {
            match t {
                // The real keyboard writes, and its arrows are for the games.
                Typed::Left => drop(self.strip.act(Act::Left, self.found.len())),
                Typed::Right => drop(self.strip.act(Act::Right, self.found.len())),
                Typed::Enter => app.input.acts.push(Act::Ok),
                t => self.text.typed(&t),
            }
        }
        let keyboard = app.input.by_keyboard();
        for a in std::mem::take(&mut app.input.acts) {
            let game = self.found.get(self.strip.at).map(|g| g.id.clone());
            match (a, game) {
                (Act::Back, _) => return false,
                (Act::Ok, Some(g)) if self.up || keyboard => app.play(&g),
                (Act::Options, Some(g)) if self.up || keyboard => app.open(game::Options::new(g)),
                (Act::Favorite, Some(g)) if self.up => app.toggle_favorite(&g),
                (Act::Down, _) if self.up => self.up = false,
                _ if self.up => drop(self.strip.act(a, self.found.len())),
                _ => pressed.extend(self.keys.act(a)),
            }
            app.sound(Sound::Move);
        }
        let m = spots(ui).middle;
        let c = pal(ui.ctx());
        let compact = m.height() < 560.0;
        let keys = SIZE.y.min(m.height() * 0.46);
        let side = (m.height() - keys - 160.0).clamp(70.0, 220.0);
        let spare = (m.height() - keys - side - 128.0).max(0.0);
        let y = m.top() + if compact { 0.0 } else { spare * 0.3 };
        icon(ui.painter(), pos2(m.left() + 15.0, y + 21.0), 30.0, Icon::Search, c.text, 2.0);
        self.text.draw(ui, Rect::from_min_max(pos2(m.left() + 44.0, y), pos2(m.right(), y + 42.0)), 32.0, "Buscar un juego");
        let asked = (self.text.text.clone(), app.changes);
        if self.asked.as_ref() != Some(&asked) {
            if self.asked.as_ref().is_some_and(|a| a.0 != asked.0) {
                self.strip = Strip::default();
            }
            self.found = find(app.store.games(), &asked.0);
            self.asked = Some(asked);
        }
        self.up &= !self.found.is_empty();
        let total = self.found.len();
        let about = match total {
            _ if self.text.text.trim().is_empty() => "Escribe parte de su nombre".into(),
            0 => "Ningún juego se llama así".into(),
            n => human::count(n, "juego", "juegos"),
        };
        ui.painter().text(pos2(m.left(), y + 48.0), Align2::LEFT_TOP, about, theme::text(17.0), c.muted);
        let y = y + 48.0 + 20.0 + 24.0;
        let here = self.up || (keyboard && total > 0);
        let found = &self.found;
        let clicked = self.strip.show(ui, pos2(m.left(), y), side, total.min(MOST), here, |ui, i, r| {
            let g = &found[i];
            cover(app, ui.painter(), g, r);
            let name = lines(ui.painter(), &g.title, theme::strong(17.0), c.text, side, 1);
            ui.painter().galley(pos2(r.left(), r.bottom() + 14.0), name, c.text);
            g.title.clone()
        });
        if let Some((i, right)) = clicked {
            let id = self.found[i].id.clone();
            if right { app.open(game::Options::new(id)) } else { app.play(&id) }
        }
        let area = Rect::from_min_max(pos2(m.left(), y + side + 48.0), m.max - vec2(0.0, 10.0));
        pressed.extend(self.keys.show(ui, area, !here && !keyboard));
        for p in pressed {
            match p {
                Press::Type(c) => self.text.insert(&c.to_string()),
                Press::Erase => self.text.erase(),
                Press::Up | Press::Done => self.up = total > 0,
            }
            ui.ctx().request_repaint();
        }
        let list: &[(Act, &str)] = if here {
            &[(Act::Ok, "Jugar"), (Act::Options, "Opciones"), (Act::Back, "Volver")]
        } else if keyboard {
            &[(Act::Back, "Volver")]
        } else {
            &[(Act::Ok, "Escribir"), (Act::Options, "Borrar"), (Act::Favorite, "Espacio"), (Act::Up, "Resultados"), (Act::Back, "Volver")]
        };
        // While the keyboard writes, "M" is a letter.
        let list = if keyboard && here { &[list[0], list[2]][..] } else { list };
        footer(app, ui, list, "");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_words() {
        let games = ["Órbita Baja", "La Baja Órbita", "Bajamar", "Otro"].map(|t| Game { title: t.into(), ..Default::default() }).to_vec();
        let names = |q: &str| find(games.clone(), q).into_iter().map(|g| g.title).collect::<Vec<_>>();
        assert_eq!(names("baja"), ["Bajamar", "La Baja Órbita", "Órbita Baja"]);
        assert_eq!(names("orbita BAJA"), ["Órbita Baja", "La Baja Órbita"]);
        assert!(names(" ").is_empty() && names("zzz").is_empty());
    }
}

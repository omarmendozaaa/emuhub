//! The buttons shown in the hints. They are the ones of the gamepad in the
//! player's hands: letters, shapes or, for a gamepad nobody can name, its
//! position among the four. Without a gamepad they are keys.

use crate::{theme::{pal, strong}, input::Act};
use eframe::egui::{Align2, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

/// Which buttons to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Glyphs {
    #[default]
    Keyboard,
    Xbox,
    PlayStation,
    Nintendo,
    /// A gamepad of unknown brand: positions rather than names.
    Diamond,
}

const SIZE: f32 = 24.0;

/// What a glyph looks like.
enum Look {
    /// One of the four face buttons, by position: bottom, right, left, top.
    Face(usize),
    Shoulder(&'static str),
    Key(&'static str),
    /// The small buttons in the middle.
    Middle(&'static str),
}

fn look(g: Glyphs, a: Act) -> Look {
    use Act::*;
    if g == Glyphs::Keyboard {
        return Look::Key(match a {
            Ok => "Intro",
            Back => "Esc",
            Favorite => "F",
            Friends => "J",
            Prev => "Q",
            Next => "E",
            JumpBack => "RePág",
            JumpAhead => "AvPág",
            Settings => "F10",
            Options => "M",
            Search => "/",
            Up | Down => "↑ ↓",
            Left | Right => "← →",
        });
    }
    let nintendo = g == Glyphs::Nintendo;
    let ps = g == Glyphs::PlayStation;
    let name = |xbox, play, nin| if nintendo { nin } else if ps { play } else { xbox };
    match a {
        // On Nintendo's gamepads A is on the right.
        Ok => Look::Face(nintendo as usize),
        Back => Look::Face(!nintendo as usize),
        Favorite => Look::Face(2),
        Friends | Search => Look::Face(3),
        Prev => Look::Shoulder(name("LB", "L1", "L")),
        Next => Look::Shoulder(name("RB", "R1", "R")),
        JumpBack => Look::Shoulder(name("LT", "L2", "ZL")),
        JumpAhead => Look::Shoulder(name("RT", "R2", "ZR")),
        Settings => Look::Middle(name("≡", "≡", "+")),
        Options => Look::Middle(name("⧉", "/", "–")),
        Up | Down => Look::Key("↑ ↓"),
        Left | Right => Look::Key("← →"),
    }
}

/// How wide a glyph is.
pub fn width(p: &Painter, g: Glyphs, a: Act) -> f32 {
    match look(g, a) {
        Look::Face(_) | Look::Middle(_) => SIZE,
        Look::Shoulder(t) | Look::Key(t) => (p.layout_no_wrap(t.into(), strong(12.0), Color32::WHITE).size().x + 14.0).max(SIZE),
    }
}

/// Draws a glyph with its left edge centred at `at` and returns its width.
pub fn draw(p: &Painter, at: Pos2, g: Glyphs, a: Act, color: Color32) -> f32 {
    let w = width(p, g, a);
    let c = at + vec2(w / 2.0, 0.0);
    let r = Rect::from_center_size(c, vec2(w, SIZE - 2.0));
    let ink = pal(p.ctx()).bg;
    let line = Stroke::new(1.6, color);
    match look(g, a) {
        Look::Face(i) => match g {
            Glyphs::PlayStation => {
                p.circle_stroke(c, 10.5, line);
                shape(p, c, i, line);
            }
            Glyphs::Diamond => {
                for (j, d) in [vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, -1.0)].into_iter().enumerate() {
                    if i == j {
                        p.circle_filled(c + d * 6.8, 4.4, color);
                    } else {
                        p.circle_stroke(c + d * 6.8, 3.0, Stroke::new(1.3, color.gamma_multiply(0.55)));
                    }
                }
            }
            _ => {
                let letters = if g == Glyphs::Nintendo { ["B", "A", "Y", "X"] } else { ["A", "B", "X", "Y"] };
                p.circle_filled(c, 11.0, color);
                p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, letters[i], strong(14.0), ink);
            }
        },
        Look::Shoulder(t) => {
            p.rect_filled(r, CornerRadius { nw: 9, ne: 9, sw: 4, se: 4 }, color);
            p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, t, strong(12.0), ink);
        }
        Look::Key(t) => {
            p.rect_stroke(r, 5.0, Stroke::new(1.3, color.gamma_multiply(0.7)), StrokeKind::Inside);
            arrows(p, c, t, color);
        }
        Look::Middle(t) => {
            p.circle_stroke(c, 10.5, line);
            let s = Stroke::new(1.5, color);
            let h = |y: f32, x: f32| p.line_segment([c + vec2(-x, y), c + vec2(x, y)], s);
            match t {
                "≡" => {
                    for y in [-3.5, 0.0, 3.5] {
                        h(y, 4.5);
                    }
                }
                "+" => {
                    h(0.0, 5.0);
                    p.line_segment([c + vec2(0.0, -5.0), c + vec2(0.0, 5.0)], s);
                }
                "–" => {
                    h(0.0, 5.0);
                }
                "/" => {
                    for x in [-3.5, 0.0, 3.5] {
                        p.line_segment([c + vec2(x, 2.5), c + vec2(x, -3.5)], s);
                    }
                }
                _ => {
                    for d in [vec2(-1.8, -1.5), vec2(1.8, 1.5)] {
                        p.rect_stroke(Rect::from_center_size(c + d, vec2(7.0, 5.5)), 1.0, Stroke::new(1.3, color), StrokeKind::Middle);
                    }
                }
            }
        }
    }
    w
}

/// Text of a key, with drawn arrows: fonts disagree on theirs.
fn arrows(p: &Painter, c: Pos2, t: &str, color: Color32) {
    let s = Stroke::new(1.6, color);
    let one = |c: Pos2, d: Vec2| {
        let side = d.rot90() * 0.8;
        p.line_segment([c - d * 4.5, c + d * 4.0], s);
        p.line(vec![c + d * 4.5 - d * 3.5 + side * 4.0, c + d * 4.5, c + d * 4.5 - d * 3.5 - side * 4.0], s);
    };
    match t {
        "↑ ↓" => {
            one(c - vec2(6.0, 0.0), vec2(0.0, -1.0));
            one(c + vec2(6.0, 0.0), vec2(0.0, 1.0));
        }
        "← →" => {
            one(c - vec2(7.0, 0.0), vec2(-1.0, 0.0));
            one(c + vec2(7.0, 0.0), vec2(1.0, 0.0));
        }
        _ => drop(p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, t, strong(12.0), color)),
    }
}

/// Cross, circle, square and triangle.
fn shape(p: &Painter, c: Pos2, i: usize, s: Stroke) {
    let at = |x: f32, y: f32| pos2(c.x + x, c.y + y);
    match i {
        0 => {
            p.line_segment([at(-4.0, -4.0), at(4.0, 4.0)], s);
            p.line_segment([at(-4.0, 4.0), at(4.0, -4.0)], s);
        }
        1 => drop(p.circle_stroke(c, 4.8, s)),
        2 => drop(p.rect_stroke(Rect::from_center_size(c, vec2(8.2, 8.2)), 0.5, s, StrokeKind::Middle)),
        _ => {
            let t = vec![at(0.0, -5.4), at(4.9, 3.0), at(-4.9, 3.0)];
            p.add(eframe::egui::Shape::closed_line(t, s));
        }
    }
}

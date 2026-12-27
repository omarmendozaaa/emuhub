//! Tiles, rings, panels and icons.

use super::*;
use eframe::egui::{Mesh, Shape, epaint::{RectShape, Shadow}};

/// How round something of this size is.
pub fn round(size: f32) -> f32 {
    12.0 + size * 0.033
}

/// Where the player is.
pub fn ring(p: &Painter, r: Rect, radius: f32) {
    p.rect_stroke(r.expand(7.0), radius + 7.0, Stroke::new(4.0, pal(p.ctx()).accent), StrokeKind::Middle);
}

/// Something that floats over the background.
pub fn floating(p: &Painter, r: Rect, radius: f32) {
    let c = pal(p.ctx());
    p.add(Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(if c.dark { 70 } else { 20 }) }.as_shape(r, radius));
    p.rect_filled(r, radius, c.panel);
}

/// A game's cover, or its name on its console's colour.
pub fn cover(app: &mut App, p: &Painter, g: &Game, r: Rect) {
    match app.images.cover(g) {
        Some(t) => picture(p, &t, r),
        None => named(p, r, theme::console(&g.console), emuhub_core::console(&g.console).map_or("", |c| c.short), &g.title),
    }
}

pub fn picture(p: &Painter, t: &egui::TextureHandle, r: Rect) {
    p.add(RectShape::filled(r, round(r.width()), Color32::WHITE).with_texture(t.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
}

/// A plain tile with something small at the top and a name at the bottom.
pub fn named(p: &Painter, r: Rect, color: Color32, small: &str, name: &str) {
    p.rect_filled(r, round(r.width()), color);
    let pad = r.width() * 0.09;
    p.text(r.min + vec2(pad, pad), Align2::LEFT_TOP, small, theme::strong((r.width() * 0.062).max(11.0)), Color32::WHITE.gamma_multiply(0.8));
    let w = r.width() - pad * 2.0;
    // As large as its longest word allows.
    let mut size = r.width() * 0.128;
    let word = |s: f32| name.split_whitespace().map(|x| p.layout_no_wrap(x.into(), theme::strong(s), Color32::WHITE).size().x).fold(0.0, f32::max);
    while word(size) > w && size > r.width() * 0.07 {
        size *= 0.92;
    }
    let g = lines(p, name, theme::strong(size), Color32::WHITE, w, 4);
    p.galley(pos2(r.left() + pad, r.bottom() - pad - g.size().y), g, Color32::WHITE);
}

/// A tile with an icon, for what is not a game.
pub fn blank(p: &Painter, r: Rect, i: Icon) {
    let c = pal(p.ctx());
    p.rect_filled(r, round(r.width()), c.soft);
    icon(p, r.center(), r.width() * 0.26, i, c.muted, 1.4);
}

/// Fine or wrong, by its shape as well as its colour.
pub fn verdict(p: &Painter, c: Pos2, ok: bool, color: Color32) {
    let line = Stroke::new(2.4, color);
    if ok {
        p.line(vec![c + vec2(-5.5, 0.5), c + vec2(-1.5, 4.5), c + vec2(6.0, -4.5)], line);
    } else {
        p.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], line);
        p.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], line);
    }
}

/// Hides what goes on past an edge.
pub fn fade(p: &Painter, r: Rect, from: Color32, to: Color32) {
    let mut m = Mesh::default();
    for (pos, c) in [(r.left_top(), from), (r.right_top(), from), (r.left_bottom(), to), (r.right_bottom(), to)] {
        m.colored_vertex(pos, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(2, 1, 3);
    p.add(Shape::mesh(m));
}

pub fn star(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    for i in 0..10u32 {
        let a = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
        let r = if i % 2 == 0 { size } else { size * 0.45 };
        m.colored_vertex(c + vec2(a.cos(), a.sin()) * r, color);
        m.add_triangle(0, i + 1, (i + 1) % 10 + 1);
    }
    p.add(Shape::mesh(m));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Grid,
    Search,
    Friends,
    Settings,
    Power,
    Pad,
    Plus,
    Chip,
    Folder,
    Question,
}

/// Draws an icon as if on a square of 24 by 24.
pub fn icon(p: &Painter, c: Pos2, size: f32, i: Icon, color: Color32, width: f32) {
    let k = size / 24.0;
    let s = Stroke::new(width * k.max(0.9), color);
    let at = |x: f32, y: f32| c + vec2(x - 12.0, y - 12.0) * k;
    let line = |pts: &[(f32, f32)]| {
        p.line(pts.iter().map(|t| at(t.0, t.1)).collect(), s);
    };
    let circle = |x, y, r: f32| {
        p.circle_stroke(at(x, y), r * k, s);
    };
    let rect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(at(x, y), at(x + w, y + h)), r * k, s, StrokeKind::Middle);
    };
    // From one angle to another, in degrees from the right and downwards.
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let point = |n: i32| {
            let a = (from + (to - from) * n as f32 / 24.0).to_radians();
            at(x + r * a.cos(), y + r * a.sin())
        };
        p.line((0..=24).map(point).collect(), s);
    };
    match i {
        Icon::Grid => {
            for (x, y) in [(4.0, 4.0), (13.5, 4.0), (4.0, 13.5), (13.5, 13.5)] {
                rect(x, y, 6.5, 6.5, 1.8);
            }
        }
        Icon::Search => {
            circle(11.0, 11.0, 6.5);
            line(&[(16.0, 16.0), (20.5, 20.5)]);
        }
        Icon::Friends => {
            circle(9.0, 8.5, 3.5);
            arc(9.0, 20.2, 6.3, 187.0, 353.0);
            arc(15.5, 8.5, 3.4, -90.0, 90.0);
            arc(15.0, 20.6, 6.4, 300.0, 353.0);
        }
        Icon::Settings => {
            line(&[(4.0, 7.5), (13.2, 7.5)]);
            line(&[(18.8, 7.5), (20.0, 7.5)]);
            line(&[(4.0, 16.5), (5.2, 16.5)]);
            line(&[(10.8, 16.5), (20.0, 16.5)]);
            circle(16.0, 7.5, 2.7);
            circle(8.0, 16.5, 2.7);
        }
        Icon::Power => {
            line(&[(12.0, 3.5), (12.0, 11.5)]);
            arc(12.0, 12.5, 7.6, -50.0, 230.0);
        }
        Icon::Pad => {
            let body = [
                (7.5, 7.0), (16.5, 7.0), (18.9, 8.0), (20.4, 10.2), (21.1, 12.8), (21.2, 15.6), (20.5, 17.5), (19.1, 18.0),
                (17.7, 17.3), (16.4, 15.8), (15.1, 15.5), (8.9, 15.5), (7.6, 15.8), (6.3, 17.3), (4.9, 18.0), (3.5, 17.5),
                (2.8, 15.6), (2.9, 12.8), (3.6, 10.2), (5.1, 8.0),
            ];
            p.add(Shape::closed_line(body.map(|t| at(t.0, t.1)).to_vec(), s));
            line(&[(8.0, 9.9), (8.0, 12.9)]);
            line(&[(6.5, 11.4), (9.5, 11.4)]);
            for x in [15.3, 17.5] {
                p.circle_filled(at(x, 11.4), 1.1 * k, color);
            }
        }
        Icon::Plus => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Chip => {
            rect(7.0, 7.0, 10.0, 10.0, 2.0);
            for a in [10.0, 14.0] {
                for (from, to) in [(4.0, 7.0), (17.0, 20.0)] {
                    line(&[(a, from), (a, to)]);
                    line(&[(from, a), (to, a)]);
                }
            }
        }
        Icon::Folder => {
            let body = [(4.0, 6.4), (5.4, 5.0), (9.5, 5.0), (11.5, 7.5), (18.6, 7.5), (20.0, 8.9), (20.0, 17.6), (18.6, 19.0), (5.4, 19.0), (4.0, 17.6)];
            p.add(Shape::closed_line(body.map(|t| at(t.0, t.1)).to_vec(), s));
        }
        Icon::Question => {
            circle(12.0, 12.0, 8.5);
            arc(12.0, 10.0, 2.6, 180.0, 400.0);
            line(&[(13.9, 11.7), (12.0, 13.2), (12.0, 14.2)]);
            p.circle_filled(at(12.0, 16.6), 0.9 * k, color);
        }
    }
}

/// Goes softly through all the points and back to the first.
fn smooth(points: &[Pos2]) -> Vec<Pos2> {
    const STEPS: usize = 8;
    let n = points.len();
    let at = |i: usize| points[i % n].to_vec2();
    let mut out = Vec::with_capacity(n * STEPS);
    for i in 0..n {
        let (a, b, c, d) = (at(i + n - 1), at(i), at(i + 1), at(i + 2));
        for s in 0..STEPS {
            // A Catmull-Rom curve.
            let t = s as f32 / STEPS as f32;
            let p = b * 2.0 + (c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t * t + (b * 3.0 - a - c * 3.0 + d) * t * t * t;
            out.push((p * 0.5).to_pos2());
        }
    }
    out
}

/// A gamepad seen from the front; only its outline when nobody has it.
pub fn gamepad(p: &Painter, c: Pos2, width: f32, pal: &theme::Palette, taken: bool) {
    let k = width / 100.0;
    let at = |x: f32, y: f32| c + vec2(x, y - 45.0) * k;
    // Its right half, from the top to the bottom.
    const HALF: [(f32, f32); 9] = [(16.0, 16.0), (31.0, 16.5), (40.0, 23.0), (46.0, 42.0), (49.5, 64.0), (44.5, 76.0), (35.0, 71.0), (26.0, 60.0), (13.0, 58.0)];
    let outline: Vec<Pos2> = HALF.iter().map(|h| at(h.0, h.1)).chain(HALF.iter().rev().map(|h| at(-h.0, h.1))).collect();
    let outline = smooth(&outline);
    let ink = if taken { pal.text } else { pal.line };
    let line = Stroke::new((k * 1.9).max(1.2), ink);
    for side in [-1.0, 1.0] {
        p.line(vec![at(side * 19.0, 11.5), at(side * 30.0, 12.0), at(side * 37.0, 15.5)], line);
    }
    if taken {
        // Its shape is not convex, so it is filled from a point that sees all
        // of it.
        let mut m = Mesh::default();
        m.colored_vertex(at(0.0, 24.0), pal.soft);
        outline.iter().for_each(|o| m.colored_vertex(*o, pal.soft));
        let n = outline.len() as u32;
        (0..n).for_each(|i| m.add_triangle(0, i + 1, (i + 1) % n + 1));
        p.add(Shape::mesh(m));
    }
    p.add(Shape::closed_line(outline, line));
    p.circle_stroke(at(-25.0, 31.0), 7.0 * k, line);
    p.circle_stroke(at(13.5, 46.0), 7.0 * k, line);
    for d in [vec2(5.0, 0.0), vec2(0.0, 5.0)] {
        p.line_segment([at(-13.5, 46.0) - d * k, at(-13.5, 46.0) + d * k], Stroke::new(3.4 * k, ink));
    }
    for d in [vec2(6.0, 0.0), vec2(-6.0, 0.0), vec2(0.0, 6.0), vec2(0.0, -6.0)] {
        p.circle_filled(at(25.0, 31.0) + d * k, 2.5 * k, ink);
    }
    for x in [-7.0, 7.0] {
        p.circle_filled(at(x, 28.0), 1.7 * k, ink);
    }
}

/// A keyboard, for who plays with it.
pub fn keyboard(p: &Painter, c: Pos2, width: f32, pal: &theme::Palette) {
    let k = width / 100.0;
    let line = Stroke::new((k * 1.9).max(1.2), pal.text);
    let body = Rect::from_center_size(c, vec2(96.0, 46.0) * k);
    p.rect(body, 7.0 * k, pal.soft, line, StrokeKind::Middle);
    let key = |x: f32, y: f32, w: f32| p.rect_filled(Rect::from_center_size(c + vec2(x, y) * k, vec2(w, 6.0) * k), 1.5 * k, pal.text);
    for x in 0..7 {
        key((x as f32 - 3.0) * 12.0, -12.0, 7.0);
        key((x as f32 - 3.0) * 12.0, 0.0, 7.0);
    }
    key(-36.0, 12.0, 7.0);
    key(0.0, 12.0, 55.0);
    key(36.0, 12.0, 7.0);
}

/// Buttons side by side in a floating panel. Returns the one clicked.
pub fn bar(ui: &Ui, center: Pos2, items: &[Item<'_>], at: Option<usize>) -> Option<usize> {
    let c = pal(ui.ctx());
    let p = ui.painter();
    const H: f32 = 60.0;
    let texts: Vec<_> = items.iter().map(|i| if i.icon.is_some() { None } else { Some(p.layout_no_wrap(i.name.into(), theme::strong(18.0), c.text)) }).collect();
    let widths: Vec<f32> = texts.iter().map(|t| t.as_ref().map_or(H, |g| g.size().x + 56.0)).collect();
    let gap = |i: usize| if items[i].apart { 24.0 } else if i > 0 { 6.0 } else { 0.0 };
    let total: f32 = widths.iter().enumerate().map(|(i, w)| w + gap(i)).sum();
    let panel = Rect::from_center_size(center, vec2(total + 16.0, H + 16.0));
    floating(p, panel, 38.0);
    let mut x = panel.left() + 8.0;
    let mut clicked = None;
    for (i, item) in items.iter().enumerate() {
        if item.apart {
            p.vline(x + 12.0, egui::Rangef::new(center.y - 15.0, center.y + 15.0), Stroke::new(1.0, c.line));
        }
        x += gap(i);
        let r = Rect::from_min_size(pos2(x, center.y - H / 2.0), vec2(widths[i], H));
        x = r.right();
        let resp = press(ui, r, ("bar", item.name), item.name);
        let on = at == Some(i);
        let ink = if item.off { c.muted.gamma_multiply(0.6) } else if item.main { Color32::WHITE } else { c.text };
        if item.main && !item.off {
            p.rect_filled(r, H / 2.0, c.accent);
        } else if resp.hovered() || on {
            p.rect_filled(r, H / 2.0, c.soft);
        }
        if let Some(g) = &texts[i] {
            p.galley_with_override_text_color(r.center() - g.size() / 2.0, g.clone(), ink);
        } else if let Some(k) = item.icon {
            icon(p, r.center(), 26.0, k, ink, 1.8);
            if on || resp.hovered() {
                p.text(pos2(r.center().x, panel.bottom() + 12.0), Align2::CENTER_TOP, item.name, theme::medium(16.0), c.text);
            }
        }
        if on {
            resp.request_focus();
            let r = if item.main && !item.off { r.expand(2.0) } else { r.shrink(2.0) };
            p.rect_stroke(r, H / 2.0, Stroke::new(4.0, if item.main && !item.off { c.text } else { c.accent }), StrokeKind::Middle);
        }
        if resp.clicked() && !item.off {
            clicked = Some(i);
        }
    }
    clicked
}

/// A button of a [`bar`].
pub struct Item<'a> {
    pub name: &'a str,
    pub icon: Option<Icon>,
    /// The one most would press.
    pub main: bool,
    pub off: bool,
    /// Kept away from the ones before it.
    pub apart: bool,
}

impl<'a> Item<'a> {
    pub fn icon(i: Icon, name: &'a str) -> Self {
        Self { name, icon: Some(i), main: false, off: false, apart: false }
    }

    pub fn text(name: &'a str) -> Self {
        Self { name, icon: None, main: false, off: false, apart: false }
    }
}

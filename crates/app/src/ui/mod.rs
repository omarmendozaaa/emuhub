//! The interface. Every screen has the same bones: who is connected and the
//! time, a name in large, what can be chosen, and what each button does.
//! Everything moves by [`Act`]s, so a gamepad reaches all of it.

pub mod addons;
pub mod browse;
pub mod collection;
mod draw;
pub mod emulators;
pub mod game;
pub mod home;
pub mod human;
pub mod list;
pub mod rooms;
pub mod search;
pub mod seats;
pub mod settings;
pub mod setup;
pub mod steps;
mod strip;
pub mod write;

use crate::{app::App, glyphs, input::Act, room::Room, sound::Sound, theme::{self, pal}};
use draw::*;
use eframe::egui::{self, Align2, Color32, Context, CursorIcon, FontId, Galley, Id, LayerId, Order, Painter, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, text::{LayoutJob, TextWrapping}, vec2};
use emuhub_core::Game;
use list::{Did, Head, List, Row, Tile, sheet};
use std::{sync::Arc, time::Duration};

/// A screen over the first one.
pub trait Page {
    /// Draws it and does what the player asks. Returns whether it stays.
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool;

    /// Whether the keyboard writes in it.
    fn writing(&self) -> bool {
        false
    }
}

pub fn show(app: &mut App, root: &mut Ui) {
    fit(&app.ctx);
    let screen = root.max_rect();
    root.painter().rect_filled(screen, 0.0, pal(root.ctx()).bg);
    top_bar(app, root);
    // What is new comes in softly.
    let t = (app.turned.elapsed().as_secs_f32() / 0.16).min(1.0);
    if t < 1.0 {
        app.ctx.request_repaint();
    }
    let mut ui = root.new_child(UiBuilder::new().max_rect(screen));
    ui.set_opacity(t);
    let ui = &mut ui;
    if app.launching {
        home::launching(app, ui);
    } else if app.running.is_some() || matches!(app.room, Room::Guest(_)) {
        rooms::busy(app, ui);
    } else if let Some(mut page) = app.pages.pop() {
        // Out of the pile while it is on screen, so that it can change it.
        let depth = app.pages.len();
        if page.show(app, ui) {
            if app.pages.len() >= depth {
                app.pages.insert(depth, page);
            }
        } else if app.pages.len() == depth && !app.launching {
            app.turn(Sound::Back);
        }
    } else {
        home::show(app, ui);
    }
    toasts(app);
    if app.input.hidden {
        app.ctx.set_cursor_icon(CursorIcon::None);
    }
}

/// Grows with the window: a television is looked at from the sofa.
fn fit(ctx: &Context) {
    let zoom = ctx.zoom_factor();
    let size = ctx.viewport_rect().size() * zoom;
    let r = (size.x / 1440.0).min(size.y / 900.0);
    let want = if r > 1.0 { 1.0 + (r - 1.0) * 0.8 } else { r.max(0.8) };
    let want = (want * 20.0).round() / 20.0;
    if (want - zoom).abs() > 0.01 {
        ctx.set_zoom_factor(want);
    }
}

/// The parts of the window.
struct Spots {
    top: Rect,
    middle: Rect,
    bottom: Rect,
}

fn spots(ui: &Ui) -> Spots {
    let s = ui.max_rect();
    let side = if s.width() < 1000.0 { 32.0 } else { 64.0 };
    let (top, bottom) = if s.height() < 640.0 { (52.0, 50.0) } else { (92.0, 68.0) };
    let inner = s.shrink2(vec2(side, 0.0));
    Spots {
        top: Rect::from_min_max(inner.min, pos2(inner.right(), s.top() + top)),
        middle: Rect::from_min_max(pos2(inner.left(), s.top() + top), pos2(inner.right(), s.bottom() - bottom)),
        bottom: Rect::from_min_max(pos2(inner.left(), s.bottom() - bottom), inner.max),
    }
}

/// The gamepads there are, whether friends see this, and the time: a game
/// hides the desktop's.
fn top_bar(app: &mut App, ui: &mut Ui) {
    let p = pal(ui.ctx());
    let r = spots(ui).top;
    let y = r.center().y + if r.height() > 60.0 { 4.0 } else { 0.0 };
    let mut x = r.left();
    for place in app.seats.own_places().into_iter().take(4) {
        icon(ui.painter(), pos2(x + 13.0, y), 26.0, Icon::Pad, p.muted, 1.6);
        x += 34.0;
        if let Some(n) = place {
            let g = lines(ui.painter(), &format!("J{}", n + 1), theme::medium(15.0), p.muted, 60.0, 1);
            ui.painter().galley(pos2(x, y - g.size().y / 2.0), g.clone(), p.muted);
            x += g.size().x + 8.0;
        }
        x += 6.0;
    }
    if app.room.hosting() {
        let text = match app.seats.guests() {
            0 => "Sala abierta".into(),
            n => format!("Sala abierta · {}", human::count(n, "invitado", "invitados")),
        };
        let g = lines(ui.painter(), &text, theme::medium(15.0), p.text, 300.0, 1);
        let q = Rect::from_min_size(pos2(x, y - 18.0), vec2(g.size().x + 56.0, 36.0));
        ui.painter().rect_filled(q, 18.0, p.panel);
        icon(ui.painter(), pos2(q.left() + 24.0, y), 20.0, Icon::Friends, p.accent, 1.8);
        ui.painter().galley(pos2(q.left() + 40.0, y - g.size().y / 2.0), g, p.text);
        // From the first screen, which has nothing over it.
        if app.pages.is_empty() && app.running.is_none() && press(ui, q, "room", &text).clicked() {
            app.invite(None);
        }
    }
    let (h, m) = local_time();
    ui.painter().text(pos2(r.right(), y), Align2::RIGHT_CENTER, format!("{h}:{m:02}"), theme::strong(20.0), p.text);
    ui.ctx().request_repaint_after(Duration::from_secs(20));
}

#[cfg(unix)]
fn local_time() -> (u16, u16) {
    let now = emuhub_core::store::now() as libc::time_t;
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

/// What each button does, on the right, and something about what is chosen,
/// on the left. The hints can be clicked too.
fn footer(app: &mut App, ui: &mut Ui, list: &[(Act, &str)], note: &str) {
    let p = pal(ui.ctx());
    let r = spots(ui).bottom;
    ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, p.line));
    let y = r.center().y;
    let mut x = r.right();
    let glyphs = app.glyphs;
    for (act, text) in list.iter().rev() {
        let g = lines(ui.painter(), text, theme::medium(16.0), p.text, 300.0, 1);
        let w = glyphs::width(ui.painter(), glyphs, *act);
        x -= w + 10.0 + g.size().x;
        let spot = Rect::from_min_max(pos2(x - 8.0, y - 20.0), pos2(x + w + 18.0 + g.size().x, y + 20.0));
        let resp = press(ui, spot, ("hint", *text), text);
        if resp.hovered() {
            ui.painter().rect_filled(spot, 14.0, p.soft);
        }
        glyphs::draw(ui.painter(), pos2(x, y), glyphs, *act, p.text);
        ui.painter().galley(pos2(x + w + 10.0, y - g.size().y / 2.0), g, p.text);
        if resp.clicked() {
            app.input.later.push(*act);
            app.ctx.request_repaint();
        }
        x -= 34.0;
    }
    let room = x - r.left();
    if !note.is_empty() && room > 120.0 {
        let rows = if r.height() > 60.0 { 2 } else { 1 };
        let g = lines(ui.painter(), &capital(note), theme::text(15.0), p.muted, room.min(860.0), rows);
        ui.painter().galley(pos2(r.left(), y - g.size().y / 2.0), g, p.muted);
    }
}

/// A name in large with something about it below. Returns where it ends.
fn title(ui: &Ui, at: Pos2, width: f32, name: &str, about: &str) -> f32 {
    let p = pal(ui.ctx());
    let mut y = at.y;
    let g = lines(ui.painter(), name, theme::strong(34.0), p.text, width, 1);
    ui.painter().galley(pos2(at.x, y), g.clone(), p.text);
    y += g.size().y + 5.0;
    if !about.is_empty() {
        let g = lines(ui.painter(), &capital(about), theme::text(17.0), p.muted, width.min(900.0), 4);
        ui.painter().galley(pos2(at.x, y), g.clone(), p.muted);
        y += g.size().y;
    }
    y
}

/// Something that can be clicked, with its name for who does not see it.
fn press(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, name: &str) -> Response {
    let resp = ui.interact(r.intersect(ui.clip_rect()), Id::unique(id), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Lays text out in as many lines as given, ending in "…" when it is longer.
pub fn lines(p: &Painter, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.into(), font, color, width);
    job.wrap = TextWrapping { max_width: width, max_rows: rows, break_anywhere: rows == 1, ..Default::default() };
    p.layout_job(job)
}

/// With its first letter in capitals: errors come without.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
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

/// What a console is called.
fn console_name(id: &str) -> &str {
    emuhub_core::console(id).map_or(id, |c| c.name)
}

/// A game's console and when it was last played.
fn about(g: &Game) -> String {
    let when = match g.last_played {
        0 => "Sin estrenar".into(),
        t => format!("Jugado {}", human::ago(t, emuhub_core::store::now())),
    };
    format!("{} · {when}{}", console_name(&g.console), if g.favorite { " · Favorito" } else { "" })
}

/// Goes `by` the way to its place, whatever the speed of the screen. Returns
/// whether it is still moving.
fn glide(ctx: &Context, value: &mut f32, to: f32, close: f32) {
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    *value += (to - *value) * (1.0 - (-dt * 15.0).exp());
    if (to - *value).abs() < close {
        *value = to;
    } else {
        ctx.request_repaint();
    }
}

fn toasts(app: &mut App) {
    if app.toasts.is_empty() {
        return;
    }
    let ctx = app.ctx.clone();
    let p = pal(&ctx);
    let pnt = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("toasts")));
    let screen = ctx.content_rect();
    let mut y = screen.top() + 24.0;
    let mut closed = None;
    // The last two: more would cover the title.
    let old = app.toasts.len().saturating_sub(2);
    for (i, t) in app.toasts.iter().enumerate().skip(old) {
        let (age, life) = (t.from.elapsed().as_secs_f32(), t.life().as_secs_f32());
        let a = (age / 0.18).min((life - age) / 0.25).clamp(0.0, 1.0);
        let g = lines(&pnt, &t.text, theme::medium(16.0), p.text, 520.0_f32.min(screen.width() - 120.0), 8);
        let size = g.size() + vec2(66.0, 34.0);
        let r = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, y - (1.0 - a) * 16.0), size);
        let mut pnt = pnt.clone();
        pnt.set_opacity(a);
        floating(&pnt, r, 26.0);
        verdict(&pnt, pos2(r.left() + 28.0, r.top() + 27.0), !t.bad, if t.bad { p.bad } else { p.ok });
        pnt.galley(r.min + vec2(46.0, 17.0), g, p.text);
        if ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|x| r.contains(x))) {
            closed = Some(i);
        }
        y += size.y + 10.0;
    }
    if let Some(i) = closed {
        app.toasts.remove(i);
    }
    let moving = app.toasts.iter().any(|t| t.from.elapsed().as_secs_f32() < 0.2 || t.life().saturating_sub(t.from.elapsed()).as_secs_f32() < 0.3);
    ctx.request_repaint_after(Duration::from_millis(if moving { 0 } else { 200 }));
}

/// What plays when moving around.
fn moved(app: &App) {
    app.sound(Sound::Move);
}

//! The interface. This module has the controls every screen is made of.

pub mod library;
mod emulators;
pub mod human;
mod rooms;
pub mod settings;

use crate::{app::{App, Panel}, glyphs::{self, Glyphs}, input::Act, room::Room, sound::Sound, theme::{self, Palette, pal}};
use eframe::egui::{self, Align, Align2, Color32, Context, CornerRadius, CursorIcon, EventFilter, FontId, Frame, Galley, Id, LayerId, Layout, Margin, Mesh, Order, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, Role, pos2, text::{LayoutJob, TextWrapping}, vec2};
use std::{sync::Arc, time::Duration};

pub fn show(app: &mut App, ui: &mut Ui) {
    fit(&app.ctx);
    watch_focus(&app.ctx);
    if app.running.is_some() || matches!(app.room, Room::Guest(_)) {
        rooms::busy(app, ui);
    } else if matches!(app.panel, Panel::Settings(_)) {
        settings::show(app, ui);
    } else {
        library::show(app, ui);
        rooms::panels(app);
    }
    toasts(app);
    let editing = app.ctx.text_edit_focused();
    app.ctx.data_mut(|d| d.insert_temp(Id::unique("editing"), editing));
}

/// Whether a text field had the keyboard when this frame started.
pub fn was_editing(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(Id::unique("editing"))).unwrap_or(false)
}

/// Grows with the window: a television is looked at from the sofa.
fn fit(ctx: &Context) {
    let zoom = ctx.zoom_factor();
    let size = ctx.viewport_rect().size() * zoom;
    let r = (size.x / 1440.0).min(size.y / 860.0);
    let want = if r > 1.0 { 1.0 + (r - 1.0) * 0.7 } else { r.max(0.86) };
    let want = (want * 20.0).round() / 20.0;
    if (want - zoom).abs() > 0.01 {
        ctx.set_zoom_factor(want);
    }
}

// ---- Focus ----

/// Gives the focus to the first control drawn next, so a gamepad has where
/// to start.
pub fn focus_first(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("focus-first"), true));
}

/// Shows where the focus is only to who moves with it.
fn watch_focus(ctx: &Context) {
    let id = Id::unique("ring");
    let (keys, mouse) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })), i.pointer.any_pressed()));
    if keys || mouse {
        ctx.data_mut(|d| d.insert_temp(id, keys && !mouse));
    }
    // An arrow with the focus nowhere brings it back.
    let arrows = [egui::Key::ArrowUp, egui::Key::ArrowDown, egui::Key::ArrowLeft, egui::Key::ArrowRight];
    if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| arrows.iter().any(|k| i.key_pressed(*k))) {
        focus_first(ctx);
    }
}

/// Whether the player moves with a gamepad or the keyboard, not the mouse.
fn by_keys(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(Id::unique("ring"))).unwrap_or(true)
}

/// Whether a control stands out: it has the focus, or the mouse is on it.
fn hot(ui: &Ui, r: &Response) -> bool {
    if by_keys(ui.ctx()) { r.has_focus() } else { r.hovered() }
}

/// Draws something that is not where to start from.
fn not_first<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = Id::unique("focus-first");
    let first: Option<bool> = ui.data_mut(|d| d.remove_temp(id));
    let r = add(ui);
    if let Some(f) = first {
        ui.data_mut(|d| d.insert_temp(id, f));
    }
    r
}

/// What every control does: takes the first focus, stays in view and shows
/// that it has the focus.
fn control(ui: &Ui, r: &Response, radius: f32) {
    let first = ui.data_mut(|d| d.get_temp::<bool>(Id::unique("focus-first")) == Some(true) && ui.is_enabled() && {
        d.remove::<bool>(Id::unique("focus-first"));
        true
    });
    if first {
        r.request_focus();
    }
    if r.has_focus() && by_keys(ui.ctx()) {
        let p = ui.painter().with_clip_rect(ui.clip_rect().expand(6.0));
        p.rect_stroke(r.rect.expand(3.0), radius + 3.0, Stroke::new(2.5, pal(ui.ctx()).text), StrokeKind::Middle);
        let seen = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(Id::unique("seen"), r.id), r.id));
        if seen != r.id {
            ui.scroll_to_rect(r.rect.expand(70.0), None);
        }
    }
}

// ---- Text ----

/// Lays text out in as many lines as given, ending in "…" when it is longer.
pub fn lines(p: &Painter, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.into(), font, color, width);
    job.wrap = TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, ..Default::default() };
    p.layout_job(job)
}

/// The largest text of these sizes that fits.
fn fitted(p: &Painter, text: &str, sizes: &[f32], color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut best = None;
    for s in sizes {
        let g = lines(p, text, theme::title(*s), color, width, rows);
        let fits = !g.elided;
        best = Some(g);
        if fits {
            break;
        }
    }
    best.unwrap()
}

fn paragraph(ui: &mut Ui, text: impl Into<String>, size: f32, color: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(theme::text(size)).color(color)).wrap());
}

fn muted(ui: &mut Ui, text: impl Into<String>) {
    let c = pal(ui.ctx()).muted;
    paragraph(ui, text, 14.0, c);
}

fn heading(ui: &mut Ui, text: impl Into<String>, size: f32) {
    let c = pal(ui.ctx()).text;
    ui.add(egui::Label::new(egui::RichText::new(text).font(theme::heading(size)).color(c)).wrap());
}

/// With its first letter in capitals: errors come without.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Something that is fine, needs attention or is wrong, told by its shape as
/// well as its colour.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Ok,
    Warn,
    Bad,
    Idle,
}

fn state_color(p: &Palette, s: Mark) -> Color32 {
    match s {
        Mark::Ok => p.ok,
        Mark::Warn => p.warn,
        Mark::Bad => p.bad,
        Mark::Idle => p.muted,
    }
}

fn state_mark(p: &Painter, c: Pos2, s: Mark, color: Color32) {
    let line = Stroke::new(2.0, color);
    match s {
        Mark::Ok => drop(p.line(vec![c + vec2(-4.5, 0.5), c + vec2(-1.2, 3.8), c + vec2(5.0, -3.8)], line)),
        Mark::Warn => {
            p.line_segment([c + vec2(0.0, -5.0), c + vec2(0.0, 1.0)], line);
            p.circle_filled(c + vec2(0.0, 4.6), 1.4, color);
        }
        Mark::Bad => {
            p.line_segment([c + vec2(-3.8, -3.8), c + vec2(3.8, 3.8)], line);
            p.line_segment([c + vec2(-3.8, 3.8), c + vec2(3.8, -3.8)], line);
        }
        Mark::Idle => drop(p.circle_stroke(c, 3.5, line)),
    }
}

fn status(ui: &mut Ui, s: Mark, text: impl Into<String>) {
    let text = capital(&text.into());
    let color = state_color(&pal(ui.ctx()), s);
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 19.0), Sense::hover());
        state_mark(ui.painter(), r.center(), s, color);
        ui.spacing_mut().item_spacing.x = 4.0;
        paragraph(ui, text, 14.0, color);
    });
}

// ---- Controls ----

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Primary,
    Normal,
    /// Only text until pointed at.
    Quiet,
    Danger,
}

/// A button. `act` shows which button of the gamepad does the same.
fn button_with(ui: &mut Ui, text: &str, look: Look, act: Option<(Glyphs, Act)>) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(text.into(), theme::strong(15.0), p.text);
    let glyph = act.map_or(0.0, |(g, a)| glyphs::width(ui.painter(), g, a) + 9.0);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 32.0 + glyph, 38.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let t = ui.ctx().animate_bool_with_time(r.id.with("hover"), hot(ui, &r), 0.1);
    let (fill, ink) = match look {
        Look::Primary => (theme::mix(p.accent, p.text, t * 0.15), p.on_accent),
        Look::Normal => (theme::mix(p.raised, p.text, t * 0.12), p.text),
        Look::Quiet => (p.raised.gamma_multiply(t), p.text),
        Look::Danger => (theme::mix(p.raised, p.bad, t * 0.25), p.bad),
    };
    if ui.is_rect_visible(rect) {
        let push = if r.is_pointer_button_down_on() { vec2(0.0, 1.0) } else { Vec2::ZERO };
        ui.painter().rect_filled(rect.translate(push), 7.0, fill);
        let x = rect.left() + 16.0;
        if let Some((g, a)) = act {
            glyphs::draw(ui.painter(), pos2(x, rect.center().y) + push, g, a, ink);
        }
        ui.painter().galley_with_override_text_color(pos2(x + glyph, rect.center().y - galley.size().y / 2.0) + push, galley, ink);
    }
    control(ui, &r, 7.0);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn button(ui: &mut Ui, text: &str, look: Look) -> bool {
    button_with(ui, text, look, None).clicked()
}

/// Yes or no, with what it means. Returns whether it changed.
fn toggle(ui: &mut Ui, on: &mut bool, label: &str, help: &str) -> bool {
    let p = pal(ui.ctx());
    let w = ui.available_width();
    let title = lines(ui.painter(), label, theme::strong(15.0), p.text, w - 70.0, 3);
    let help = lines(ui.painter(), help, theme::text(14.0), p.muted, w - 70.0, 6);
    let help_h = if help.is_empty() { 0.0 } else { help.size().y + 2.0 };
    let (rect, mut r) = ui.allocate_exact_size(vec2(w, title.size().y + help_h + 12.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(r.id, *on, 0.12);
    let pnt = ui.painter();
    pnt.galley(rect.min + vec2(0.0, 6.0), title.clone(), p.text);
    pnt.galley(rect.min + vec2(0.0, 8.0 + title.size().y), help, p.muted);
    let sw = Rect::from_min_size(pos2(rect.right() - 48.0, rect.top() + 5.0), vec2(44.0, 24.0));
    pnt.rect_filled(sw, 12.0, theme::mix(p.line, p.accent, t));
    let knob = pos2(egui::lerp(sw.left() + 12.0..=sw.right() - 12.0, t), sw.center().y);
    pnt.circle_filled(knob, 8.5, theme::mix(p.text, p.on_accent, t));
    control(ui, &r, 5.0);
    r.on_hover_cursor(CursorIcon::PointingHand).changed()
}

/// One of a few options, side by side. Returns whether it changed.
fn choice<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (v, text) in options {
            let on = v == value;
            if chip(ui, text, on).clicked() && !on {
                *value = v.clone();
                changed = true;
            }
        }
    });
    changed
}

/// An option that is on or off.
fn chip(ui: &mut Ui, text: &str, on: bool) -> Response {
    let p = pal(ui.ctx());
    let galley = ui.painter().layout_no_wrap(text.into(), theme::strong(14.0), p.text);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 26.0, 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on, text));
    let t = ui.ctx().animate_bool_with_time(r.id.with("hover"), hot(ui, &r), 0.1);
    let (fill, ink) = if on { (p.text, p.bg) } else { (theme::mix(p.raised, p.text, t * 0.12), p.text) };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, ink);
    control(ui, &r, 6.0);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A line of text the user writes. Returns whether they finished changing it.
fn field(ui: &mut Ui, id: &str, value: &mut String, hint: &str, width: f32) -> Response {
    let p = pal(ui.ctx());
    let edit = TextEdit::singleline(value)
        .id_salt(id)
        .hint_text(egui::RichText::new(hint).color(p.muted))
        .font(theme::text(15.0))
        .desired_width(width)
        // Up and down leave the field, which a gamepad could not otherwise.
        .event_filter(EventFilter { horizontal_arrows: true, vertical_arrows: false, tab: false, escape: false })
        .frame(Frame::new().fill(p.bg).stroke(Stroke::new(1.0, p.line)).corner_radius(7).inner_margin(Margin::symmetric(12, 9)));
    // Not where to start: a gamepad has little to write with.
    let r = not_first(ui, |ui| {
        let r = ui.add(edit);
        control(ui, &r, 7.0);
        r
    });
    r
}

fn label(ui: &mut Ui, text: &str) {
    let c = pal(ui.ctx()).text;
    ui.label(egui::RichText::new(text).font(theme::strong(15.0)).color(c));
}

/// A group of related controls.
fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui.ctx());
    let r = Frame::new().fill(p.panel).corner_radius(10).inner_margin(Margin::same(20)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    ui.add_space(6.0);
    r.inner
}

fn divider(ui: &mut Ui) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.line.gamma_multiply(0.7)));
}

/// A row that opens something: a title, a detail and how it is doing.
fn entry(ui: &mut Ui, title: &str, detail: &str, badge: Option<(Mark, &str)>, tint: Color32) -> Response {
    let p = pal(ui.ctx());
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 62.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), format!("{title}. {detail}")));
    let t = ui.ctx().animate_bool_with_time(r.id, hot(ui, &r), 0.1);
    let pnt = ui.painter();
    pnt.rect_filled(rect, 9.0, theme::mix(p.panel, p.raised, t));
    pnt.rect_filled(Rect::from_min_size(rect.min + vec2(12.0, 14.0), vec2(4.0, 34.0)), 2.0, tint);
    let mut right = rect.right() - 18.0;
    pnt.line(vec![pos2(right - 5.0, rect.center().y - 5.0), pos2(right, rect.center().y), pos2(right - 5.0, rect.center().y + 5.0)], Stroke::new(1.8, p.muted));
    right -= 22.0;
    if let Some((s, text)) = badge {
        let color = state_color(&p, s);
        let g = lines(pnt, text, theme::text(14.0), color, w * 0.42, 1);
        right -= g.size().x;
        pnt.galley(pos2(right, rect.center().y - g.size().y / 2.0), g, color);
        right -= 14.0;
        state_mark(pnt, pos2(right, rect.center().y), s, color);
        right -= 14.0;
    }
    let (x, w) = (rect.left() + 28.0, right - rect.left() - 28.0);
    let (a, b) = (lines(pnt, title, theme::strong(16.0), p.text, w, 1), lines(pnt, detail, theme::text(13.5), p.muted, w, 1));
    let y = if b.is_empty() { rect.center().y - a.size().y / 2.0 } else { rect.top() + 11.0 };
    pnt.galley(pos2(x, y), a, p.text);
    pnt.galley(pos2(x, rect.top() + 33.0), b, p.muted);
    control(ui, &r, 9.0);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// The hints at the bottom. Each one can be clicked too.
fn hints(app: &mut App, ui: &mut Ui, at: Pos2, list: &[(Act, &str)]) -> f32 {
    let p = pal(ui.ctx());
    let mut x = at.x;
    for (act, text) in list {
        let g = ui.painter().layout_no_wrap(text.to_string(), theme::text(14.0), p.text);
        let w = glyphs::width(ui.painter(), app.glyphs, *act);
        let r = Rect::from_min_size(pos2(x, at.y - 15.0), vec2(w + 8.0 + g.size().x, 30.0));
        let resp = ui.interact(r, ui.scope_id().with(("hint", *text)), Sense::CLICK).on_hover_cursor(CursorIcon::PointingHand);
        let ink = if resp.hovered() { p.text } else { theme::mix(p.muted, p.text, 0.45) };
        glyphs::draw(ui.painter(), pos2(x, at.y), app.glyphs, *act, ink);
        ui.painter().galley_with_override_text_color(pos2(x + w + 8.0, at.y - g.size().y / 2.0), g, ink);
        if resp.clicked() {
            app.input.acts.push(*act);
            app.ctx.request_repaint();
        }
        x = r.right() + 24.0;
    }
    x
}

// ---- Drawings ----

/// A vertical or horizontal fade between two colours.
fn fade(p: &Painter, r: Rect, from: Color32, to: Color32, vertical: bool) {
    let mut m = Mesh::default();
    let (tr, bl) = if vertical { (from, to) } else { (to, from) };
    for (pos, c) in [(r.left_top(), from), (r.right_top(), tr), (r.left_bottom(), bl), (r.right_bottom(), to)] {
        m.colored_vertex(pos, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(2, 1, 3);
    p.add(Shape::mesh(m));
}

fn star(p: &Painter, c: Pos2, size: f32, color: Color32) {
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

#[derive(Clone, Copy)]
enum Icon {
    Search,
    Settings,
}

fn icon_button(ui: &mut Ui, at: Pos2, icon: Icon, name: &str) -> bool {
    let p = pal(ui.ctx());
    let rect = Rect::from_center_size(at, vec2(40.0, 40.0));
    let r = ui.interact(rect, ui.scope_id().with(name), Sense::CLICK);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if r.hovered() {
        ui.painter().rect_filled(rect, 8.0, p.text.gamma_multiply(0.14));
    }
    let line = Stroke::new(2.0, p.text);
    let pnt = ui.painter();
    match icon {
        Icon::Search => {
            pnt.circle_stroke(at + vec2(-1.5, -1.5), 6.5, line);
            pnt.line_segment([at + vec2(3.4, 3.4), at + vec2(8.5, 8.5)], Stroke::new(2.6, p.text));
        }
        Icon::Settings => {
            // Sliders: easier to tell apart than a gear at this size.
            for (y, x) in [(-6.0, 3.0), (0.0, -4.0), (6.0, 1.0)] {
                pnt.line_segment([at + vec2(-9.0, y), at + vec2(9.0, y)], Stroke::new(1.8, p.text));
                pnt.circle_filled(at + vec2(x, y), 3.2, p.text);
            }
        }
    }
    r.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// ---- Windows and notices ----

/// Something to answer before going on. Returns whether it was dismissed.
fn dialog(app: &mut App, id: &str, width: f32, add: impl FnOnce(&mut App, &mut Ui)) -> bool {
    let p = pal(&app.ctx);
    let screen = app.ctx.content_rect();
    let ctx = app.ctx.clone();
    let r = egui::Modal::new(Id::unique(id))
        .backdrop_color(if p.dark { Color32::from_black_alpha(170) } else { Color32::from_black_alpha(110) })
        .frame(Frame::new().fill(p.panel).corner_radius(14).inner_margin(Margin::same(28)))
        .show(&ctx, |ui| {
            ui.set_width(width.min(screen.width() - 90.0));
            egui::ScrollArea::vertical().max_height(screen.height() - 110.0).min_scrolled_height(screen.height() - 110.0).show(ui, |ui| add(app, ui));
        });
    app.back() || r.backdrop_response.clicked()
}

fn toasts(app: &mut App) {
    if app.toasts.is_empty() {
        return;
    }
    let ctx = app.ctx.clone();
    let p = pal(&ctx);
    let pnt = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("toasts")));
    let screen = ctx.content_rect();
    let mut y = screen.top() + 84.0;
    let mut closed = None;
    for (i, t) in app.toasts.iter().enumerate() {
        let (age, life) = (t.from.elapsed().as_secs_f32(), t.life().as_secs_f32());
        let a = (age / 0.18).min((life - age) / 0.25).clamp(0.0, 1.0);
        let g = lines(&pnt, &t.text, theme::text(15.0), p.text, 420.0_f32.min(screen.width() - 90.0), 8);
        let size = g.size() + vec2(54.0, 26.0);
        let r = Rect::from_min_size(pos2(screen.right() - 24.0 - size.x + (1.0 - a) * 20.0, y), size);
        let mut pnt = pnt.clone();
        pnt.set_opacity(a);
        pnt.add(egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(90) }.as_shape(r, 9.0));
        pnt.rect_filled(r, 9.0, p.raised);
        let s = if t.bad { Mark::Bad } else { Mark::Ok };
        state_mark(&pnt, pos2(r.left() + 21.0, r.top() + 22.0), s, state_color(&p, s));
        pnt.galley(r.min + vec2(38.0, 13.0), g, p.text);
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

/// A part of the window with its own layout.
fn area(ui: &mut Ui, r: Rect) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min)))
}

/// Black or white over a picture.
fn shade(p: &Palette, a: f32) -> Color32 {
    p.bg.gamma_multiply(a)
}

const TOP: Align2 = Align2::LEFT_TOP;
const ROUND: CornerRadius = CornerRadius::same(4);

/// What plays when moving around.
fn moved(app: &App) {
    app.sound(Sound::Move);
}

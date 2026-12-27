//! The screens that say what is going to be done, or how it goes: a list to
//! read and a few buttons.

use super::{*, list::Tone};
use crate::installs::{Job, State};
use emuhub_core::Console;

/// What a step is about.
pub enum Mark {
    Console(&'static Console),
    Icon(Icon),
}

/// One thing in the list.
pub struct Step {
    pub mark: Mark,
    pub name: String,
    pub about: String,
    pub state: (Tone, String),
    /// How much of it is done, while it is being done.
    pub part: Option<f32>,
}

impl Step {
    pub fn new(mark: Mark, name: impl Into<String>, about: impl Into<String>) -> Self {
        Self { mark, name: name.into(), about: about.into(), state: (Tone::Plain, String::new()), part: None }
    }

    pub fn state(self, t: Tone, s: impl Into<String>) -> Self {
        Self { state: (t, s.into()), ..self }
    }

    /// How a program being installed is.
    pub fn job(self, j: &Job, paused: bool) -> Self {
        let s = |t, s: &str| (t, s.to_string());
        let state = match &j.state {
            State::Done => s(Tone::Ok, "Listo"),
            State::Failed(_) => s(Tone::Bad, "No se pudo"),
            State::Denied => s(Tone::Warn, "Sin permiso"),
            State::Restart => s(Tone::Warn, "Falta reiniciar"),
            State::Waiting if paused => s(Tone::Plain, "En pausa"),
            State::Waiting => s(Tone::Plain, "En espera"),
            State::Downloading(n) => (Tone::Plain, format!("{} de {}", human::mb(*n), human::mb(j.bytes))),
            State::Unpacking => s(Tone::Plain, "Instalando…"),
            State::Asking => s(Tone::Plain, "Esperando tu permiso"),
        };
        let about = if let State::Failed(e) = &j.state { capital(e) } else { self.about };
        Self { state, about, part: matches!(j.state, State::Downloading(_)).then(|| j.part()), ..self }
    }
}

/// What the whole screen says.
pub struct Plan<'a> {
    pub title: &'a str,
    pub about: &'a str,
    pub steps: Vec<Step>,
    /// Something to know before going on, below the list.
    pub warn: &'a str,
    pub note: &'a str,
}

/// What the user did.
pub enum Chose<D> {
    Nothing,
    Back,
    This(D),
}

/// Draws it with its buttons, the first of them the one most would press.
pub fn steps<D: Clone>(app: &mut App, ui: &mut Ui, plan: Plan, buttons: &[(D, String)], at: &mut usize) -> Chose<D> {
    let items: Vec<Item> = buttons.iter().enumerate().map(|(i, b)| Item { main: i == 0, ..Item::text(&b.1) }).collect();
    let mut did = Chose::Nothing;
    *at = (*at).min(items.len().saturating_sub(1));
    for a in std::mem::take(&mut app.input.acts) {
        let before = *at;
        match a {
            Act::Left => *at = at.saturating_sub(1),
            Act::Right => *at = (*at + 1).min(items.len() - 1),
            Act::Ok => did = Chose::This(buttons[*at].0.clone()),
            Act::Back => did = Chose::Back,
            _ => {}
        }
        if *at != before {
            moved(app);
        }
    }
    let c = pal(ui.ctx());
    let m = spots(ui).middle;
    let small = m.height() < 460.0;
    let p = ui.painter().clone();
    let warn = (!plan.warn.is_empty()).then(|| lines(&p, plan.warn, theme::text(17.0), c.warn, m.width().min(980.0), 3));
    // The buttons are always on screen; the list has the rest.
    let below = warn.as_ref().map_or(0.0, |w| w.size().y + 18.0) + if small { 84.0 } else { 124.0 };
    let top = lines(&p, plan.title, theme::strong(34.0), c.text, m.width(), 1).size().y
        + if plan.about.is_empty() { 0.0 } else { lines(&p, &capital(plan.about), theme::text(17.0), c.muted, m.width().min(900.0), 4).size().y + 5.0 }
        + if small { 12.0 } else { 26.0 };
    let n = plan.steps.len();
    let room = (m.height() - top - below).max(48.0);
    let height = (room / n.max(1) as f32).clamp(48.0, 88.0);
    let shown = if n as f32 * height <= room + 1.0 { n } else { (room / height) as usize };
    let used = top + shown as f32 * height + below;
    let y = m.top() + (m.height() - used).max(0.0) * 0.4;
    let y = title(ui, pos2(m.left(), y), m.width(), plan.title, plan.about) + if small { 12.0 } else { 26.0 };
    let panel = Rect::from_min_size(pos2(m.left(), y), vec2(m.width(), shown as f32 * height));
    if shown > 0 {
        p.rect_filled(panel, 24.0, c.panel);
    }
    for (i, s) in plan.steps.iter().take(shown).enumerate() {
        let r = Rect::from_min_size(pos2(panel.left(), panel.top() + i as f32 * height), vec2(panel.width(), height));
        if i > 0 {
            p.hline(r.left() + 24.0..=r.right() - 24.0, r.top(), Stroke::new(1.0, c.line));
        }
        if i + 1 == shown && shown < n {
            let more = format!("Y {} más", n - shown + 1);
            p.text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, more, theme::medium(17.0), c.muted);
            continue;
        }
        step(&p, r, s);
    }
    let mut y = panel.bottom();
    if let Some(w) = warn {
        p.galley(pos2(m.left(), y + 18.0), w.clone(), c.warn);
        y += 18.0 + w.size().y;
    }
    let center = pos2(m.center().x, y + ((m.bottom() - y) * 0.5).clamp(40.0, 66.0));
    if let Some(i) = bar(ui, center, &items, Some(*at)) {
        *at = i;
        did = Chose::This(buttons[i].0.clone());
    }
    footer(app, ui, &[(Act::Ok, "Elegir"), (Act::Back, "Volver")], plan.note);
    did
}

fn step(p: &Painter, r: Rect, s: &Step) {
    let c = pal(p.ctx());
    let side = (r.height() - 20.0).clamp(32.0, 58.0);
    let tile = Rect::from_center_size(pos2(r.left() + 20.0 + side / 2.0, r.center().y), Vec2::splat(side));
    match &s.mark {
        Mark::Console(k) => {
            p.rect_filled(tile, side * 0.3, theme::console(k.id));
            p.text(tile.center(), Align2::CENTER_CENTER, k.short, theme::strong(side * 0.27), Color32::WHITE);
        }
        Mark::Icon(i) => {
            p.rect_filled(tile, side * 0.3, c.soft);
            icon(p, tile.center(), side * 0.5, *i, c.text, 1.8);
        }
    }
    let left = tile.right() + 18.0;
    let color = match s.state.0 {
        Tone::Plain => c.muted,
        Tone::Ok => c.ok,
        Tone::Warn => c.warn,
        Tone::Bad => c.bad,
    };
    let state = lines(p, &s.state.1, theme::medium(18.0), color, r.width() * 0.42, 1);
    let mut right = r.right() - 24.0 - state.size().x;
    p.galley(pos2(right, r.center().y - state.size().y / 2.0), state, color);
    if s.state.0 == Tone::Ok {
        right -= 22.0;
        verdict(p, pos2(right + 6.0, r.center().y), true, c.ok);
    }
    let w = (right - left - 24.0).max(40.0);
    let name = lines(p, &s.name, theme::strong(19.0), c.text, w, 1);
    // In a low row, only what matters most.
    let two = r.height() >= 60.0 && (!s.about.is_empty() || s.part.is_some());
    let about = lines(p, &s.about, theme::text(16.0), c.muted, w, 1);
    let y = r.center().y - (name.size().y + if two { about.size().y + 2.0 } else { 0.0 }) / 2.0;
    p.galley(pos2(left, y), name.clone(), c.text);
    if let Some(part) = s.part {
        let y = if two { y + name.size().y + 11.0 } else { r.bottom() - 8.0 };
        let line = Rect::from_min_size(pos2(left, y), vec2(w.min(460.0), 6.0));
        p.rect_filled(line, 3.0, c.soft);
        p.rect_filled(Rect::from_min_size(line.min, vec2((line.width() * part).max(6.0), 6.0)), 3.0, c.accent);
    } else if two {
        p.galley(pos2(left, y + name.size().y + 2.0), about, c.muted);
    }
}

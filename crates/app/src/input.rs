//! Gamepads and keyboard, turned into what the player wants to do.

use crate::glyphs::Glyphs;
use eframe::egui::{Context, Event, Key, Modifiers, RawInput};
use emuhub_core::store::Buttons;
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
use std::{collections::HashMap, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc}, thread, time::{Duration, Instant}};

/// Something the player asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Favorite,
    Friends,
    Search,
    /// The tab before or after this one.
    Prev,
    Next,
    /// A page, or a letter, at a time.
    JumpBack,
    JumpAhead,
    Settings,
    Options,
}

impl Act {
    /// The key that does this where the interface moves by focus.
    fn focus_key(self) -> Option<Key> {
        Some(match self {
            Act::Up => Key::ArrowUp,
            Act::Down => Key::ArrowDown,
            Act::Left => Key::ArrowLeft,
            Act::Right => Key::ArrowRight,
            Act::Ok => Key::Enter,
            Act::Back => Key::Escape,
            _ => return None,
        })
    }

    fn from_key(k: Key, m: Modifiers) -> Option<Self> {
        Some(match k {
            Key::ArrowUp => Act::Up,
            Key::ArrowDown => Act::Down,
            Key::ArrowLeft => Act::Left,
            Key::ArrowRight => Act::Right,
            Key::Enter | Key::Space => Act::Ok,
            Key::Escape | Key::Backspace => Act::Back,
            Key::Tab if m.shift => Act::Prev,
            Key::Tab | Key::E => Act::Next,
            Key::Q => Act::Prev,
            Key::F if m.command => Act::Search,
            Key::F => Act::Favorite,
            Key::J => Act::Friends,
            Key::Slash => Act::Search,
            Key::PageUp => Act::JumpBack,
            Key::PageDown => Act::JumpAhead,
            Key::F10 => Act::Settings,
            Key::M => Act::Options,
            _ => return None,
        })
    }
}

/// Reads the gamepads from a thread of its own, so nothing has to be drawn
/// just to look at them.
pub struct Input {
    rx: mpsc::Receiver<(Act, Glyphs)>,
    pads: Arc<AtomicUsize>,
    /// Ignores the gamepads: a game has them.
    muted: Arc<AtomicBool>,
    /// What the player used last.
    last: Glyphs,
    /// What to do this frame.
    pub acts: Vec<Act>,
}

impl Input {
    pub fn start(ctx: &Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (pads, muted) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (p, m, ctx) = (pads.clone(), muted.clone(), ctx.clone());
        thread::spawn(move || {
            let send = |a, g| {
                let _ = tx.send((a, g));
                ctx.request_repaint();
            };
            if let Err(e) = read(&p, &m, &|| ctx.request_repaint(), send) {
                log::warn!("mandos: {e}");
            }
        });
        Self { rx, pads, muted, last: Glyphs::Keyboard, acts: vec![] }
    }

    /// How many gamepads there are.
    pub fn pads(&self) -> usize {
        self.pads.load(Ordering::Relaxed)
    }

    pub fn mute(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
    }

    /// The buttons to show, given the user's choice.
    pub fn glyphs(&self, choice: Buttons) -> Glyphs {
        match choice {
            Buttons::Auto => self.last,
            Buttons::Xbox => Glyphs::Xbox,
            Buttons::PlayStation => Glyphs::PlayStation,
            Buttons::Nintendo => Glyphs::Nintendo,
            Buttons::Keyboard => Glyphs::Keyboard,
        }
    }

    /// Gathers what the player did. Where the interface moves by focus, the
    /// gamepad acts as the keyboard; elsewhere, both become [`Act`]s.
    /// `writing` leaves the letters to a text field.
    pub fn collect(&mut self, raw: &mut RawInput, by_focus: bool, writing: bool) {
        self.acts.clear();
        for (a, g) in self.rx.try_iter().collect::<Vec<_>>() {
            // Another window has the gamepads.
            if !raw.focused {
                continue;
            }
            self.last = g;
            match a.focus_key().filter(|_| by_focus) {
                Some(key) => {
                    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
                    raw.events.extend([event(true), event(false)]);
                }
                None => self.acts.push(a),
            }
        }
        for e in &raw.events {
            if let Event::Key { key, pressed: true, modifiers, .. } = e
                && let Some(a) = Act::from_key(*key, *modifiers)
            {
                self.last = Glyphs::Keyboard;
                // There, the focus takes the keys that move it, and Tab.
                if !by_focus || (!writing && a.focus_key().is_none() && *key != Key::Tab) {
                    self.acts.push(a);
                }
            }
        }
        if !by_focus {
            raw.events.retain(|e| !matches!(e, Event::Key { key, modifiers, .. } if Act::from_key(*key, *modifiers).is_some()));
        }
    }

    /// Whether the player did something, taking it off the list.
    pub fn take(&mut self, a: Act) -> bool {
        let n = self.acts.len();
        self.acts.retain(|x| *x != a);
        self.acts.len() != n
    }
}

/// Guesses a gamepad's brand.
fn brand(vendor: Option<u16>, name: &str) -> Glyphs {
    let name = name.to_lowercase();
    let is = |w: &[&str]| w.iter().any(|w| name.contains(w));
    match vendor {
        Some(0x054c) => Glyphs::PlayStation,
        Some(0x057e) => Glyphs::Nintendo,
        Some(0x045e | 0x28de) => Glyphs::Xbox,
        _ if is(&["xbox", "x-box", "xinput", "steam"]) => Glyphs::Xbox,
        _ if is(&["dualshock", "dualsense", "playstation", "sony"]) => Glyphs::PlayStation,
        _ if is(&["nintendo", "joy-con", "switch pro"]) => Glyphs::Nintendo,
        _ => Glyphs::Diamond,
    }
}

fn act(b: Button, g: Glyphs) -> Option<Act> {
    let nintendo = g == Glyphs::Nintendo;
    Some(match b {
        Button::South if nintendo => Act::Back,
        Button::East if nintendo => Act::Ok,
        Button::South => Act::Ok,
        Button::East => Act::Back,
        Button::West => Act::Favorite,
        Button::North => Act::Friends,
        Button::LeftTrigger => Act::Prev,
        Button::RightTrigger => Act::Next,
        Button::LeftTrigger2 => Act::JumpBack,
        Button::RightTrigger2 => Act::JumpAhead,
        Button::Start => Act::Settings,
        Button::Select => Act::Options,
        Button::DPadUp => Act::Up,
        Button::DPadDown => Act::Down,
        Button::DPadLeft => Act::Left,
        Button::DPadRight => Act::Right,
        _ => return None,
    })
}

/// Whether holding the button repeats it.
fn repeats(a: Act) -> bool {
    matches!(a, Act::Up | Act::Down | Act::Left | Act::Right | Act::JumpBack | Act::JumpAhead)
}

const FIRST_REPEAT: Duration = Duration::from_millis(380);
const REPEAT: Duration = Duration::from_millis(85);

fn read(pads: &AtomicUsize, muted: &AtomicBool, changed: &dyn Fn(), send: impl Fn(Act, Glyphs)) -> Result<(), String> {
    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(gilrs::Error::NotImplemented(g)) => g,
        Err(e) => return Err(e.to_string()),
    };
    // What is held down, by gamepad: when to repeat it.
    let mut held: HashMap<GamepadId, (Act, Instant)> = HashMap::new();
    let mut sticks: HashMap<GamepadId, (f32, f32)> = HashMap::new();
    loop {
        let n = gilrs.gamepads().count();
        if pads.swap(n, Ordering::Relaxed) != n {
            changed();
        }
        let wait = if held.is_empty() { Duration::from_millis(500) } else { Duration::from_millis(15) };
        let event = gilrs.next_event_blocking(Some(wait));
        if muted.load(Ordering::Relaxed) {
            held.clear();
            continue;
        }
        let glyphs = |id| gilrs.connected_gamepad(id).map_or(Glyphs::Diamond, |p| brand(p.vendor_id(), p.name()));
        if let Some(e) = event {
            let g = glyphs(e.id);
            let now = Instant::now();
            match e.event {
                EventType::ButtonPressed(b, _) => {
                    if let Some(a) = act(b, g) {
                        send(a, g);
                        if repeats(a) {
                            held.insert(e.id, (a, now + FIRST_REPEAT));
                        }
                    }
                }
                EventType::ButtonReleased(b, _) if held.get(&e.id).is_some_and(|h| act(b, g) == Some(h.0)) => drop(held.remove(&e.id)),
                EventType::AxisChanged(axis @ (Axis::LeftStickX | Axis::LeftStickY), v, _) => {
                    let s = sticks.entry(e.id).or_default();
                    let before = direction(*s);
                    *(if axis == Axis::LeftStickX { &mut s.0 } else { &mut s.1 }) = v;
                    let after = direction(*s);
                    if before != after {
                        held.remove(&e.id);
                        if let Some(a) = after {
                            send(a, g);
                            held.insert(e.id, (a, now + FIRST_REPEAT));
                        }
                    }
                }
                EventType::Disconnected => {
                    held.remove(&e.id);
                    sticks.remove(&e.id);
                }
                _ => {}
            }
        }
        let now = Instant::now();
        for (id, (a, at)) in &mut held {
            if now >= *at {
                *at = now + REPEAT;
                send(*a, glyphs(*id));
            }
        }
    }
}

fn direction((x, y): (f32, f32)) -> Option<Act> {
    const FAR: f32 = 0.55;
    if x.abs().max(y.abs()) < FAR {
        return None;
    }
    Some(match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
        (true, true, _) => Act::Right,
        (true, false, _) => Act::Left,
        (_, _, true) => Act::Up,
        _ => Act::Down,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brands() {
        assert_eq!(brand(Some(0x054c), "Wireless Controller"), Glyphs::PlayStation);
        assert_eq!(brand(Some(0x2dc8), "8BitDo Ultimate 2 Wireless Controller"), Glyphs::Diamond);
        assert_eq!(brand(None, "Xbox 360 Controller"), Glyphs::Xbox);
    }

    #[test]
    fn nintendo_confirms_on_the_right() {
        assert_eq!(act(Button::East, Glyphs::Nintendo), Some(Act::Ok));
        assert_eq!(act(Button::East, Glyphs::Diamond), Some(Act::Back));
    }

    #[test]
    fn stick() {
        assert_eq!((direction((0.2, 0.3)), direction((-0.9, 0.3)), direction((0.1, 0.8))), (None, Some(Act::Left), Some(Act::Up)));
    }
}

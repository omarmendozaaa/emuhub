//! Gamepads and keyboard, turned into what the player wants to do.

use crate::glyphs::Glyphs;
use eframe::egui::{Context, Event, ImeEvent, Key, Modifiers, PointerButton, RawInput};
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
    Options,
    Favorite,
    /// The tab before or after this one.
    Prev,
    Next,
    /// A letter, or a few games, at a time.
    JumpBack,
    JumpAhead,
    Menu,
    /// How things are shown; where there is only one way, searching.
    View,
    Search,
    Paste,
}

impl Act {
    fn from_key(k: Key, m: Modifiers) -> Option<Self> {
        if m.command || m.alt {
            return (m.command && k == Key::F).then_some(Act::Search);
        }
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
            Key::M => Act::Options,
            Key::F => Act::Favorite,
            Key::S => Act::View,
            Key::Slash => Act::Search,
            Key::PageUp => Act::JumpBack,
            Key::PageDown => Act::JumpAhead,
            Key::F10 => Act::Menu,
            _ => return None,
        })
    }
}

/// What a keyboard does while text is being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Text(String),
    Erase,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Enter,
}

impl Typed {
    fn from_key(k: Key) -> Option<Self> {
        Some(match k {
            Key::Backspace => Typed::Erase,
            Key::Delete => Typed::Delete,
            Key::ArrowUp => Typed::Up,
            Key::ArrowDown => Typed::Down,
            Key::ArrowLeft => Typed::Left,
            Key::ArrowRight => Typed::Right,
            Key::Home => Typed::Home,
            Key::End => Typed::End,
            Key::Enter => Typed::Enter,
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
    /// The mouse pointer is out of the way.
    pub hidden: bool,
    /// What was asked for with the mouse, for the next frame.
    pub later: Vec<Act>,
    /// What was written this frame, where text is.
    pub typed: Vec<Typed>,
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
            #[cfg(debug_assertions)]
            if let Some(path) = std::env::var_os("EMUHUB_FAKE_PAD") {
                p.store(1, Ordering::Relaxed);
                return pretend(path.as_ref(), send);
            }
            if let Err(e) = read(&p, &m, &|| ctx.request_repaint(), send) {
                log::warn!("mandos: {e}");
            }
        });
        Self { rx, pads, muted, last: Glyphs::Keyboard, acts: vec![], later: vec![], hidden: false, typed: vec![] }
    }

    /// How many gamepads there are.
    pub fn pads(&self) -> usize {
        self.pads.load(Ordering::Relaxed)
    }

    pub fn mute(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
    }

    /// Whether the player used the keyboard or the mouse last.
    pub fn by_keyboard(&self) -> bool {
        self.last == Glyphs::Keyboard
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

    /// Gathers what the player did, taking it from the interface: every
    /// screen moves by [`Act`]s. While `writing`, the keyboard writes.
    pub fn collect(&mut self, raw: &mut RawInput, writing: bool) {
        self.acts = std::mem::take(&mut self.later);
        self.typed.clear();
        for (a, g) in self.rx.try_iter() {
            // Another window has the gamepads.
            if raw.focused {
                self.last = g;
                self.acts.push(a);
            }
        }
        let mut away = !self.acts.is_empty();
        raw.events.retain(|e| {
            let act = match e {
                Event::Text(t) | Event::Paste(t) | Event::Ime(ImeEvent::Commit(t)) if writing => {
                    self.typed.push(Typed::Text(t.clone()));
                    None
                }
                Event::Key { key, pressed, .. } if writing && *key != Key::Escape => match Typed::from_key(*key) {
                    Some(t) if *pressed => {
                        self.typed.push(t);
                        None
                    }
                    Some(_) => return false,
                    // The interface would press what is chosen with it.
                    None => return *key != Key::Space && *key != Key::Tab,
                },
                Event::Key { key, pressed, modifiers, .. } => match Act::from_key(*key, *modifiers) {
                    Some(a) if *pressed => Some(a),
                    Some(_) => return false,
                    None => return true,
                },
                Event::PointerButton { button: PointerButton::Extra1, pressed: true, .. } => Some(Act::Back),
                _ => return true,
            };
            self.last = Glyphs::Keyboard;
            self.acts.extend(act);
            away = true;
            false
        });
        // A mouse left still would point at things while the player moves by
        // other means.
        if away && !raw.events.iter().any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. })) {
            raw.events.push(Event::PointerGone);
            self.hidden = true;
        } else if raw.events.iter().any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. })) {
            self.hidden = false;
        }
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
        Button::West => Act::Options,
        Button::North => Act::Favorite,
        Button::LeftTrigger => Act::Prev,
        Button::RightTrigger => Act::Next,
        Button::LeftTrigger2 => Act::JumpBack,
        Button::RightTrigger2 => Act::JumpAhead,
        Button::Start => Act::Menu,
        Button::Select => Act::View,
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

/// Presses buttons without a gamepad, for trying the interface: a pipe with
/// the names of what they do, one per line.
#[cfg(debug_assertions)]
fn pretend(path: &std::path::Path, send: impl Fn(Act, Glyphs)) {
    use Act::*;
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        for name in text.lines() {
            let all = [Up, Down, Left, Right, Ok, Back, Options, Favorite, Prev, Next, JumpBack, JumpAhead, Menu, View];
            if let Some(a) = all.into_iter().find(|a| format!("{a:?}") == name) {
                send(a, Glyphs::Xbox);
                thread::sleep(Duration::from_millis(60));
            }
        }
    }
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
    fn keys_write_or_act() {
        let (_tx, rx) = mpsc::channel();
        let mut i = Input { rx, pads: Arc::default(), muted: Arc::default(), last: Glyphs::Xbox, acts: vec![], later: vec![], hidden: false, typed: vec![] };
        let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let events = vec![key(Key::F), Event::Text("f".into()), key(Key::Backspace), key(Key::Escape), key(Key::F11)];
        let mut raw = RawInput { events: events.clone(), ..Default::default() };
        i.collect(&mut raw, false);
        assert_eq!((&i.acts[..], i.typed.len(), raw.events.len()), (&[Act::Favorite, Act::Back, Act::Back][..], 0, 3));
        assert!(i.by_keyboard());
        let mut raw = RawInput { events, ..Default::default() };
        i.collect(&mut raw, true);
        assert_eq!((&i.acts[..], &i.typed[..]), (&[Act::Back][..], &[Typed::Text("f".into()), Typed::Erase][..]));
        assert_eq!(raw.events, [key(Key::F), key(Key::F11), Event::PointerGone]);
    }

    #[test]
    fn stick() {
        assert_eq!((direction((0.2, 0.3)), direction((-0.9, 0.3)), direction((0.1, 0.8))), (None, Some(Act::Left), Some(Act::Up)));
    }
}

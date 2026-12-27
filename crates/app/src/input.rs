//! Gamepads and keyboard, turned into what the player wants to do.

use crate::{glyphs::Glyphs, seats::{NewPad, PadId, Seats, brand}};
use eframe::egui::{Context, Event, ImeEvent, Key, Modifiers, PointerButton, RawInput};
use emuhub_core::store::Buttons;
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
use std::{collections::HashMap, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc}, thread, time::{Duration, Instant}};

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

/// What the gamepads have to say.
#[derive(Debug)]
enum News {
    On(NewPad),
    Off(PadId),
    Act(PadId, Act, Glyphs),
    /// Both shoulder buttons at once: someone wants to play. With what
    /// Windows calls their gamepad, if it says so.
    Both(PadId, Option<usize>),
}

/// Reads the gamepads from a thread of its own, so nothing has to be drawn
/// just to look at them.
pub struct Input {
    rx: mpsc::Receiver<News>,
    /// Ignores the gamepads: a game has them.
    muted: Arc<AtomicBool>,
    /// What the player used last, and which gamepad if it was one.
    last: Glyphs,
    pub last_pad: Option<PadId>,
    /// What to do this frame.
    pub acts: Vec<Act>,
    /// The gamepad each of them comes from.
    pub by: Vec<Option<PadId>>,
    /// What the guests of the room pressed this frame.
    pub guests: Vec<(PadId, Act)>,
    /// The gamepads that asked for a place this frame.
    pub sit: Vec<PadId>,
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
        let muted = Arc::new(AtomicBool::new(false));
        let (m, ctx) = (muted.clone(), ctx.clone());
        thread::spawn(move || {
            let send = |n| {
                let _ = tx.send(n);
                ctx.request_repaint();
            };
            #[cfg(debug_assertions)]
            if let Some(path) = std::env::var_os("EMUHUB_FAKE_PAD") {
                return pretend(path.as_ref(), &m, send);
            }
            if let Err(e) = read(&m, send) {
                log::warn!("mandos: {e}");
            }
        });
        Self::new(rx, muted)
    }

    fn new(rx: mpsc::Receiver<News>, muted: Arc<AtomicBool>) -> Self {
        Self {
            rx, muted, last: Glyphs::Keyboard, last_pad: None, acts: vec![], by: vec![], guests: vec![], sit: vec![],
            later: vec![], hidden: false, typed: vec![],
        }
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
    pub fn collect(&mut self, raw: &mut RawInput, writing: bool, seats: &mut Seats) {
        self.acts = std::mem::take(&mut self.later);
        self.by = vec![None; self.acts.len()];
        self.typed.clear();
        self.guests.clear();
        self.sit.clear();
        for n in self.rx.try_iter() {
            match n {
                News::On(p) => seats.on(p),
                News::Off(id) => seats.off(id),
                News::Act(id, a, _) if seats.is_guests(id) => self.guests.push((id, a)),
                // Otherwise another window has the gamepads.
                News::Act(id, a, g) if raw.focused => {
                    (self.last, self.last_pad) = (g, Some(id));
                    self.acts.push(a);
                    self.by.push(Some(id));
                }
                News::Act(..) => {}
                News::Both(id, slot) => {
                    if let Some(slot) = slot {
                        seats.found(id, slot);
                    }
                    self.sit.push(id);
                }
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
            (self.last, self.last_pad) = (Glyphs::Keyboard, None);
            self.by.extend(act.map(|_| None));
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
/// the names of what they do, one per line. Another gamepad than the first
/// goes before: "2:On Sunshine", "2:Both", "2:Back" and "2:Off".
#[cfg(debug_assertions)]
fn pretend(path: &std::path::Path, muted: &AtomicBool, send: impl Fn(News)) {
    use Act::*;
    send(News::On(NewPad::default()));
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        for line in text.lines() {
            let (id, name) = line.split_once(':').and_then(|(id, n)| Some((id.parse().ok()?, n))).unwrap_or((0, line));
            let all = [Up, Down, Left, Right, Ok, Back, Options, Favorite, Prev, Next, JumpBack, JumpAhead, Menu, View];
            let act = all.into_iter().find(|a| format!("{a:?}") == name);
            match name.split_once(' ').unwrap_or((name, "")) {
                ("On", name) => send(News::On(NewPad { id, name: name.into(), order: id.to_string(), ..Default::default() })),
                ("Off", _) => send(News::Off(id)),
                _ if muted.load(Ordering::Relaxed) => {}
                ("Both", _) => send(News::Both(id, None)),
                _ => act.into_iter().for_each(|a| send(News::Act(id, a, Glyphs::Xbox))),
            }
            thread::sleep(Duration::from_millis(60));
        }
    }
}

const FIRST_REPEAT: Duration = Duration::from_millis(380);
const REPEAT: Duration = Duration::from_millis(85);

/// What there is to know of a gamepad.
fn describe(id: GamepadId, g: &gilrs::Gamepad<'_>) -> NewPad {
    #[cfg(target_os = "linux")]
    let order = {
        use gilrs::LinuxGamepadExt;
        // Programs find them by their path in here.
        let node = g.devpath().file_name().map(|n| std::path::Path::new("/sys/class/input").join(n));
        node.and_then(|n| n.canonicalize().ok()).map_or(String::new(), |p| p.to_string_lossy().into())
    };
    #[cfg(not(target_os = "linux"))]
    let order = String::new();
    NewPad { id: id.into(), name: g.os_name().into(), vendor: g.vendor_id(), product: g.product_id(), order }
}

fn read(muted: &AtomicBool, send: impl Fn(News)) -> Result<(), String> {
    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(gilrs::Error::NotImplemented(g)) => g,
        Err(e) => return Err(e.to_string()),
    };
    // What is held down, by gamepad: when to repeat it.
    let mut held: HashMap<GamepadId, (Act, Instant)> = HashMap::new();
    let mut sticks: HashMap<GamepadId, (f32, f32)> = HashMap::new();
    let mut known: HashMap<GamepadId, Glyphs> = HashMap::new();
    loop {
        for (id, g) in gilrs.gamepads() {
            // Sunshine's mouse passes for one.
            if !known.contains_key(&id) && !g.os_name().to_lowercase().contains("mouse") {
                known.insert(id, brand(g.vendor_id(), g.os_name()));
                send(News::On(describe(id, &g)));
            }
        }
        let wait = if held.is_empty() { Duration::from_millis(500) } else { Duration::from_millis(15) };
        let event = gilrs.next_event_blocking(Some(wait));
        if let Some(e) = &event && matches!(e.event, EventType::Connected | EventType::Disconnected) {
            held.remove(&e.id);
            sticks.remove(&e.id);
            if known.remove(&e.id).is_some() {
                send(News::Off(e.id.into()));
            }
            continue;
        }
        if muted.load(Ordering::Relaxed) {
            held.clear();
            continue;
        }
        let press = |id: GamepadId, a, g| send(News::Act(id.into(), a, g));
        if let Some(e) = event && let Some(&g) = known.get(&e.id) {
            let now = Instant::now();
            match e.event {
                EventType::ButtonPressed(b, _) => {
                    let other = match b {
                        Button::LeftTrigger => Some(Button::RightTrigger),
                        Button::RightTrigger => Some(Button::LeftTrigger),
                        _ => None,
                    };
                    if other.is_some_and(|b| gilrs.gamepad(e.id).is_pressed(b)) {
                        send(News::Both(e.id.into(), emuhub_remote::slot_with_shoulders()));
                    }
                    if let Some(a) = act(b, g) {
                        press(e.id, a, g);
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
                            press(e.id, a, g);
                            held.insert(e.id, (a, now + FIRST_REPEAT));
                        }
                    }
                }
                _ => {}
            }
        }
        let now = Instant::now();
        for (id, (a, at)) in &mut held {
            if now >= *at {
                *at = now + REPEAT;
                press(*id, *a, known.get(id).copied().unwrap_or_default());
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
    fn nintendo_confirms_on_the_right() {
        assert_eq!(act(Button::East, Glyphs::Nintendo), Some(Act::Ok));
        assert_eq!(act(Button::East, Glyphs::Diamond), Some(Act::Back));
    }

    #[test]
    fn keys_write_or_act() {
        let (_tx, rx) = mpsc::channel();
        let (mut i, mut seats) = (Input::new(rx, Arc::default()), Seats::default());
        let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let events = vec![key(Key::F), Event::Text("f".into()), key(Key::Backspace), key(Key::Escape), key(Key::F11)];
        let mut raw = RawInput { events: events.clone(), ..Default::default() };
        i.collect(&mut raw, false, &mut seats);
        assert_eq!((&i.acts[..], i.typed.len(), raw.events.len()), (&[Act::Favorite, Act::Back, Act::Back][..], 0, 3));
        assert!(i.by_keyboard());
        let mut raw = RawInput { events, ..Default::default() };
        i.collect(&mut raw, true, &mut seats);
        assert_eq!((&i.acts[..], &i.typed[..]), (&[Act::Back][..], &[Typed::Text("f".into()), Typed::Erase][..]));
        assert_eq!(raw.events, [key(Key::F), key(Key::F11), Event::PointerGone]);
    }

    #[test]
    fn guests_move_nothing() {
        let (tx, rx) = mpsc::channel();
        let (mut i, mut seats) = (Input::new(rx, Arc::default()), Seats::default());
        seats.open_room();
        let pad = |id, name: &str| News::On(NewPad { id, name: name.into(), ..Default::default() });
        for n in [pad(0, "8BitDo"), pad(1, "Sunshine X-Box One"), News::Act(1, Act::Ok, Glyphs::Xbox), News::Act(0, Act::Down, Glyphs::Diamond), News::Both(1, None)] {
            tx.send(n).unwrap();
        }
        let mut raw = RawInput { focused: true, ..Default::default() };
        i.collect(&mut raw, false, &mut seats);
        assert_eq!((&i.acts[..], &i.by[..]), (&[Act::Down][..], &[Some(0)][..]));
        assert_eq!((&i.guests[..], &i.sit[..], i.last), (&[(1, Act::Ok)][..], &[1][..], Glyphs::Diamond));
        i.collect(&mut raw, false, &mut seats);
        assert!(i.acts.is_empty() && i.by.is_empty() && i.guests.is_empty() && i.sit.is_empty());
    }

    #[test]
    fn stick() {
        assert_eq!((direction((0.2, 0.3)), direction((-0.9, 0.3)), direction((0.1, 0.8))), (None, Some(Act::Left), Some(Act::Up)));
    }
}

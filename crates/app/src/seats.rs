//! Who plays and who watches.
//!
//! Everybody sits down and stands up from their own gamepad, and stays there
//! from one game to the next. The first place is player 1's.

use crate::glyphs::Glyphs;
use emuhub_core::{players::MOST, prepare::Plays};
use std::time::{Duration, Instant};

/// A gamepad's number while it is connected.
pub type PadId = usize;

/// What someone sits down with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sitter {
    Keyboard,
    Pad(PadId),
}

/// A gamepad that has just been connected.
#[derive(Debug, Clone, Default)]
pub struct NewPad {
    pub id: PadId,
    pub name: String,
    pub vendor: Option<u16>,
    pub product: Option<u16>,
    /// Where the system lists it among the others.
    pub order: String,
}

struct Pad {
    it: NewPad,
    /// Its place among the ones Windows gives games, once known.
    slot: Option<usize>,
    /// Someone else's, through the room, and which guest's.
    guest: Option<Option<usize>>,
    touched: Option<Instant>,
}

impl Pad {
    /// The one Steam makes up next to each real one.
    fn made_up(&self) -> bool {
        (self.it.vendor, self.it.product) == (Some(0x28de), Some(0x11ff))
    }
}

#[derive(Default)]
pub struct Seats {
    places: [Option<Sitter>; MOST],
    pads: Vec<Pad>,
    /// A room is open.
    room: bool,
    /// The names of the ones that have come, in order.
    guests: Vec<String>,
    /// How many of them are still in, where it is known.
    pub inside: Option<usize>,
}

impl Seats {
    // ---- Gamepads ----

    pub fn on(&mut self, it: NewPad) {
        self.off(it.id);
        // Sunshine makes them look like Xbox or PlayStation gamepads. Linux
        // gives their name; on Windows, after someone has come, a new one is
        // taken for theirs.
        let looks = it.name.contains("Sunshine") || cfg!(windows) && !self.guests.is_empty() && matches!(it.vendor, None | Some(0x045e | 0x054c));
        let guest = (self.room && looks).then(|| self.without_pad().next());
        self.pads.push(Pad { it, slot: None, guest, touched: None });
    }

    pub fn off(&mut self, id: PadId) {
        self.stand(Sitter::Pad(id));
        self.pads.retain(|p| p.it.id != id);
    }

    /// Notes which one a gamepad is for Windows.
    pub fn found(&mut self, id: PadId, slot: usize) {
        for p in &mut self.pads {
            p.slot = if p.it.id == id { Some(slot) } else { p.slot.filter(|s| *s != slot) };
        }
    }

    fn pad(&self, id: PadId) -> Option<&Pad> {
        self.pads.iter().find(|p| p.it.id == id)
    }

    /// Whether a gamepad is a guest's: it must not move the host's screens.
    pub fn is_guests(&self, id: PadId) -> bool {
        self.pad(id).is_some_and(|p| p.guest.is_some())
    }

    /// The gamepads of this computer.
    fn mine(&self) -> impl Iterator<Item = &Pad> {
        self.pads.iter().filter(|p| p.guest.is_none() && !p.made_up())
    }

    /// How many gamepads this computer has, without the guests'.
    pub fn own_pads(&self) -> usize {
        self.mine().count()
    }

    /// The place of each gamepad of this computer, if it has one.
    pub fn own_places(&self) -> Vec<Option<usize>> {
        self.mine().map(|p| self.place(Sitter::Pad(p.it.id))).collect()
    }

    /// Someone pressed something, to tell whose each gamepad is.
    pub fn touch(&mut self, id: PadId) {
        if let Some(p) = self.pads.iter_mut().find(|p| p.it.id == id) {
            p.touched = Some(Instant::now());
        }
    }

    /// How long ago whoever sits somewhere pressed something.
    pub fn touched(&self, place: usize) -> Option<Duration> {
        match self.places[place]? {
            Sitter::Pad(id) => self.pad(id)?.touched.map(|t| t.elapsed()),
            Sitter::Keyboard => None,
        }
    }

    // ---- Guests ----

    pub fn open_room(&mut self) {
        self.room = true;
    }

    pub fn close_room(&mut self) {
        // The places were for whoever was in it.
        self.places = Default::default();
        self.pads.iter_mut().for_each(|p| p.guest = None);
        self.guests.clear();
        (self.room, self.inside) = (false, None);
    }

    /// Someone comes into the room. Returns what they are called.
    pub fn arrived(&mut self, name: String) -> String {
        self.guests.push(if name.is_empty() { format!("Invitado {}", self.guests.len() + 1) } else { name });
        let new = self.guests.len() - 1;
        if let Some(p) = self.pads.iter_mut().find(|p| p.guest == Some(None)) {
            p.guest = Some(Some(new));
        }
        self.guests[new].clone()
    }

    /// The guests whose gamepad has not been seen. Sunshine does not say
    /// whose each one is, so they go in order of arrival.
    fn without_pad(&self) -> impl DoubleEndedIterator<Item = usize> {
        (0..self.guests.len()).filter(|n| !self.pads.iter().any(|p| p.guest == Some(Some(*n))))
    }

    /// How many guests are in the room.
    pub fn guests(&self) -> usize {
        self.inside.unwrap_or(self.guests.len())
    }

    /// The names of the guests in the room. Of the ones without a gamepad
    /// nobody knows who has left; the last to come are the likeliest to be.
    pub fn guest_names(&self) -> Vec<&str> {
        let with = (0..self.guests.len()).filter(|n| !self.without_pad().any(|w| w == *n)).count();
        let mut out: Vec<usize> = self.without_pad().rev().skip(self.guests().saturating_sub(with)).collect();
        out.sort();
        (0..self.guests.len()).filter(|n| out.binary_search(n).is_err()).map(|n| self.guests[n].as_str()).collect()
    }

    // ---- Places ----

    pub fn place(&self, who: Sitter) -> Option<usize> {
        self.places.iter().position(|p| *p == Some(who))
    }

    pub fn at(&self, place: usize) -> Option<Sitter> {
        self.places[place]
    }

    pub fn seated(&self, max: usize) -> usize {
        self.places[..max].iter().flatten().count()
    }

    /// Takes the first free place, if there is one among the first `max`.
    /// Returns whether they sit there now.
    pub fn sit(&mut self, who: Sitter, max: usize) -> bool {
        let old = self.place(who);
        if old.is_some_and(|i| i < max) {
            return true;
        }
        let Some(i) = self.places[..max].iter().position(Option::is_none) else { return false };
        if let Some(old) = old {
            self.places[old] = None;
        }
        self.places[i] = Some(who);
        true
    }

    /// Takes a free place in particular, leaving the one they had.
    pub fn take(&mut self, who: Sitter, place: usize) {
        if self.places[place].is_none() {
            self.stand(who);
            self.places[place] = Some(who);
        }
    }

    /// Leaves their place to watch. Returns whether they had one.
    pub fn stand(&mut self, who: Sitter) -> bool {
        self.place(who).map(|i| self.places[i] = None).is_some()
    }

    /// What to call whoever plays with something.
    pub fn name(&self, who: Sitter) -> String {
        let Sitter::Pad(id) = who else { return "Teclado".into() };
        match self.pad(id) {
            Some(Pad { guest: Some(Some(n)), .. }) => self.guests[*n].clone(),
            Some(Pad { guest: Some(None), .. }) => "Invitado".into(),
            Some(p) if p.made_up() => "Mando de Steam".into(),
            _ if self.room && self.own_pads() == 1 => "Tú".into(),
            _ => format!("Mando {}", self.mine().position(|p| p.it.id == id).map_or(1, |i| i + 1)),
        }
    }

    /// Who is there and does not play a game of `max`.
    pub fn watching(&self, max: usize) -> Vec<String> {
        let up = |p: &&Pad| self.place(Sitter::Pad(p.it.id)).is_none_or(|i| i >= max);
        let mut all: Vec<String> = self.pads.iter().filter(|p| !p.made_up()).filter(up).map(|p| self.name(Sitter::Pad(p.it.id))).collect();
        let with: Vec<&str> = self.pads.iter().filter_map(|p| Some(self.guests[p.guest??].as_str())).collect();
        all.extend(self.guest_names().into_iter().filter(|n| !with.contains(n)).map(|n| format!("{n} (sin mando)")));
        all
    }

    /// What each player plays with, as emulators number the gamepads.
    pub fn players(&self, max: usize) -> Vec<Plays> {
        let mut all: Vec<&Pad> = self.pads.iter().collect();
        all.sort_by_key(|p| (&p.it.order, p.it.id));
        let mut left = (0..).filter(|n| !all.iter().any(|p| p.slot == Some(*n)));
        let numbers: Vec<(PadId, usize)> = all.iter().map(|p| (p.it.id, p.slot.unwrap_or_else(|| left.next().unwrap_or_default()))).collect();
        let plays = |s: &Option<Sitter>| match s {
            None => Plays::Nobody,
            Some(Sitter::Keyboard) => Plays::Keyboard,
            Some(Sitter::Pad(id)) => numbers.iter().find(|n| n.0 == *id).map_or(Plays::Nobody, |n| Plays::Pad(n.1)),
        };
        self.places[..max].iter().map(plays).collect()
    }
}

/// Guesses a gamepad's brand.
pub fn brand(vendor: Option<u16>, name: &str) -> Glyphs {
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

#[cfg(test)]
mod tests {
    use super::{Plays::{Keyboard, Nobody, Pad}, *};

    fn pad(id: PadId, name: &str, order: &str) -> NewPad {
        NewPad { id, name: name.into(), order: order.into(), ..Default::default() }
    }

    const THEIRS: &str = "Sunshine (libvirtualhid) X-Box One Controller";

    fn on(s: &mut Seats, id: PadId) -> bool {
        s.sit(Sitter::Pad(id), 4)
    }

    #[test]
    fn everybody_sits_and_stands() {
        let mut s = Seats::default();
        (0..3).for_each(|i| s.on(pad(i, "8BitDo", "")));
        assert!(on(&mut s, 2) && on(&mut s, 0) && on(&mut s, 2) && s.sit(Sitter::Keyboard, 4));
        assert_eq!(s.players(4), [Pad(2), Pad(0), Keyboard, Nobody]);
        assert_eq!((s.name(Sitter::Pad(2)), s.watching(4)), ("Mando 3".into(), vec!["Mando 2".to_string()]));
        // Whoever stands leaves room for the next.
        assert!(s.stand(Sitter::Pad(2)) && !s.stand(Sitter::Pad(2)));
        assert!(on(&mut s, 1));
        assert_eq!(s.players(4), [Pad(1), Pad(0), Keyboard, Nobody]);
        // A gamepad that goes leaves its place.
        s.off(0);
        assert_eq!((s.seated(4), s.at(1)), (2, None));
        s.take(Sitter::Pad(1), 1);
        s.take(Sitter::Pad(1), 2);
        assert_eq!(s.players(4), [Nobody, Pad(0), Keyboard, Nobody]);
    }

    #[test]
    fn a_game_for_fewer() {
        let mut s = Seats::default();
        (0..3).for_each(|i| s.on(pad(i, "", "")));
        (0..3).for_each(|i| assert!(on(&mut s, i)));
        assert_eq!((s.players(2), s.watching(2)), (vec![Pad(0), Pad(1)], vec!["Mando 3".to_string()]));
        assert!(!s.sit(Sitter::Pad(2), 2));
        // Their place is still theirs for the next game, unless they take
        // someone's.
        assert_eq!(s.place(Sitter::Pad(2)), Some(2));
        s.stand(Sitter::Pad(0));
        assert!(s.sit(Sitter::Pad(2), 2));
        assert_eq!((s.players(2), s.at(2)), (vec![Pad(2), Pad(1)], None));
    }

    #[test]
    fn guests() {
        let mut s = Seats::default();
        s.on(pad(0, "8BitDo", "/sys/devices/pci/1"));
        s.on(pad(1, THEIRS, "/sys/devices/virtual/0"));
        assert!(!s.is_guests(1), "a gamepad from before is the user's, whatever it is");
        s.off(1);
        s.open_room();
        assert_eq!((s.arrived("Ana".into()), s.arrived(String::new())), ("Ana".into(), "Invitado 2".into()));
        assert_eq!(s.watching(4), ["Tú", "Ana (sin mando)", "Invitado 2 (sin mando)"]);
        s.on(pad(5, THEIRS, "/sys/devices/virtual/1"));
        assert!(s.is_guests(5) && !s.is_guests(0));
        assert!(on(&mut s, 5) && on(&mut s, 0));
        assert_eq!((s.name(Sitter::Pad(5)), s.name(Sitter::Pad(0))), ("Ana".into(), "Tú".into()));
        // Emulators number them as the system lists them.
        assert_eq!(s.players(4), [Pad(1), Pad(0), Nobody, Nobody]);
        assert_eq!((s.own_pads(), s.own_places()), (1, vec![Some(1)]));

        // One of the two is gone: the one without a gamepad.
        s.inside = Some(1);
        assert_eq!((s.guests(), s.guest_names()), (1, vec!["Ana"]));
        s.close_room();
        assert_eq!((s.seated(4), s.guests()), (0, 0));
        assert!(!s.is_guests(5));
    }

    #[test]
    fn windows_numbers() {
        let mut s = Seats::default();
        (0..3).for_each(|i| s.on(pad(i, "", "")));
        (0..3).for_each(|i| assert!(on(&mut s, i)));
        s.found(0, 1);
        assert_eq!(s.players(3), [Pad(1), Pad(0), Pad(2)]);
        s.found(2, 1);
        assert_eq!(s.players(3), [Pad(0), Pad(2), Pad(1)]);
    }

    #[test]
    fn steams_do_not_count() {
        let mut s = Seats::default();
        s.on(pad(0, "8BitDo", ""));
        s.on(NewPad { vendor: Some(0x28de), product: Some(0x11ff), ..pad(1, "Microsoft X-Box 360 pad 0", "") });
        assert_eq!((s.own_pads(), s.watching(4).len()), (1, 1));
    }

    #[test]
    fn brands() {
        assert_eq!(brand(Some(0x054c), "Wireless Controller"), Glyphs::PlayStation);
        assert_eq!(brand(Some(0x2dc8), "8BitDo Ultimate 2 Wireless Controller"), Glyphs::Diamond);
        assert_eq!(brand(None, "Xbox 360 Controller"), Glyphs::Xbox);
    }
}

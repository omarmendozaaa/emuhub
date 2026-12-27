//! Who sits where in a room.

use serde::Serialize;

/// The most players a room deals with.
pub const MAX_SEATS: usize = 4;
/// Guests fill every seat when the host only hosts.
pub const MAX_GUESTS: usize = 4;

/// Someone who plays in a room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Player {
    Host,
    /// A guest: their number in order of arrival, from 1, and the name they
    /// chose, if any.
    Guest(usize, String),
}

/// A player slot, from player 1 in the order the emulator sees them. `None`
/// while nobody sits there.
pub type Seat = Option<Player>;

/// What someone plays with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Gamepad,
    Keyboard,
}

impl Player {
    /// How the room names this player.
    pub fn label(&self) -> String {
        match self {
            Player::Host => "Tú".into(),
            Player::Guest(n, name) if name.is_empty() => format!("Invitado {n}"),
            Player::Guest(_, name) => name.clone(),
        }
    }
}

/// How many guests play in a room of that many players.
pub fn guest_seats(players: usize, host_plays: bool) -> usize {
    players.saturating_sub(host_plays as usize).min(MAX_GUESTS)
}

/// Fits a player count to what the game's emulator and a room allow. A host
/// who plays needs at least one guest.
pub fn clamp_players(players: usize, host_plays: bool, most: usize) -> usize {
    players.min(most).min(MAX_SEATS).max(1 + host_plays as usize)
}

/// Lays out a room: the host, if playing, starts as player 1.
pub fn new_seats(players: usize, host_plays: bool) -> Vec<Seat> {
    let mut seats = vec![None; players];
    if let Some(s) = seats.first_mut().filter(|_| host_plays) {
        *s = Some(Player::Host);
    }
    seats
}

/// Gives a guest the first free seat, if there is one.
pub fn seat_guest(seats: &mut [Seat], guest: usize, name: &str) -> bool {
    let free = seats.iter_mut().find(|s| s.is_none());
    free.map(|s| *s = Some(Player::Guest(guest, name.into()))).is_some()
}

/// Swaps a seat with its neighbour, `delta` being -1 or 1, and returns the
/// seat's new position.
pub fn move_seat(seats: &mut [Seat], i: usize, delta: isize) -> usize {
    match i.checked_add_signed(delta).filter(|j| *j < seats.len() && i < seats.len()) {
        Some(j) => {
            seats.swap(i, j);
            j
        }
        None => i,
    }
}

/// Tells which gamepad plays in each seat, as the emulator numbers them: the
/// host's own come first, then one per guest in order of arrival. A free
/// seat is promised to the next guest to arrive, so someone who joins with
/// the game running can still play. A host without one uses the keyboard.
pub fn pad_indexes(seats: &[Seat], host_pads: usize) -> Vec<Option<usize>> {
    let arrived = seats.iter().flatten().map(|p| if let Player::Guest(n, _) = p { *n } else { 0 }).max().unwrap_or(0);
    let mut next = arrived;
    seats
        .iter()
        .map(|s| match s {
            Some(Player::Host) => (host_pads > 0).then_some(0),
            Some(Player::Guest(n, _)) => Some(host_pads + n - 1),
            None => {
                next += 1;
                Some(host_pads + next - 1)
            }
        })
        .collect()
}

/// What a player can already play with, or `None` if not ready. The host
/// uses their own gamepad or, without one, the keyboard. A guest is ready
/// once Sunshine has created their gamepad, which happens when they press a
/// button; Sunshine does not say whose each one is, so they count in order
/// of arrival, the same order [`pad_indexes`] gives the emulator.
pub fn ready(p: &Player, host_pads: usize, guest_pads: usize) -> Option<Input> {
    match p {
        Player::Host if host_pads > 0 => Some(Input::Gamepad),
        Player::Host => Some(Input::Keyboard),
        Player::Guest(n, _) => (*n <= guest_pads).then_some(Input::Gamepad),
    }
}

/// Whether there is someone to play and everyone seated is ready. Free seats
/// do not hold the game back.
pub fn all_ready(seats: &[Seat], host_pads: usize, guest_pads: usize) -> bool {
    let mut seated = seats.iter().flatten().peekable();
    seated.peek().is_some() && seated.all(|p| ready(p, host_pads, guest_pads).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guest(n: usize) -> Seat {
        Some(Player::Guest(n, String::new()))
    }

    #[test]
    fn seats() {
        assert_eq!((guest_seats(4, false), guest_seats(4, true)), (4, 3));
        assert_eq!((clamp_players(1, true, 4), clamp_players(9, false, 2)), (2, 2));
        let mut s = new_seats(3, true);
        assert!(seat_guest(&mut s, 1, "Ana") && seat_guest(&mut s, 2, "") && !seat_guest(&mut s, 3, ""));
        assert_eq!(s, [Some(Player::Host), Some(Player::Guest(1, "Ana".into())), guest(2)]);
        assert_eq!(s[1].as_ref().unwrap().label() + &s[2].as_ref().unwrap().label(), "AnaInvitado 2");
        assert_eq!(move_seat(&mut s, 2, -1), 1);
        assert_eq!(s[1], guest(2));
        assert_eq!((move_seat(&mut s, 0, -1), move_seat(&mut s, 2, 1)), (0, 2));
    }

    #[test]
    fn gamepads_per_seat() {
        let s = [guest(2), Some(Player::Host), guest(1)];
        assert_eq!(pad_indexes(&s, 1), [Some(2), Some(0), Some(1)]);
        assert_eq!(pad_indexes(&s, 0), [Some(1), None, Some(0)]);
        // The host only hosts but has a gamepad plugged in: guests skip it,
        // and free seats go to the guests still to come.
        assert_eq!(pad_indexes(&[guest(1), None, None], 1), [Some(1), Some(2), Some(3)]);
    }

    #[test]
    fn readiness() {
        let s = [Some(Player::Host), guest(1), guest(2), None];
        assert!(!all_ready(&s, 0, 1) && all_ready(&s, 1, 2) && !all_ready(&[None, None], 1, 1));
        assert_eq!(ready(&Player::Host, 0, 0), Some(Input::Keyboard));
    }
}

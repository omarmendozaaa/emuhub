//! EmuHub's logic without any interface: the game library, the emulators the
//! user added and how to launch a game with them.
//!
//! EmuHub ships no emulators. [`catalog`] describes the ones it knows how to
//! drive, [`emulator`] holds the ones the user added with their settings, and
//! [`launch`] turns a game plus an emulator into a command to run.

pub mod catalog;
pub mod command;
pub mod consoles;
pub mod covers;
pub mod detect;
pub mod download;
pub mod emulator;
pub mod ini;
pub mod launch;
pub mod links;
pub mod migrate;
pub mod paths;
pub mod players;
pub mod prepare;
pub mod requirements;
pub mod scan;
pub mod sfo;
pub mod store;
pub mod update;

pub use consoles::{Console, console};
pub use emulator::{Emulator, Target};
pub use store::{Game, Settings, Store};

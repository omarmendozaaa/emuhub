//! What EmuHub knows about each emulator: how to find it, how to launch it
//! and where it keeps its files. It is only knowledge: the emulators
//! themselves are installed by the user.
//!
//! The descriptions are in `data/catalog.json`. Their templates may use
//! `{rom}`, `{core}`, `{data}` (the emulator's own data folder), `{root}`
//! (the folder of its program), `{home}`, `{documents}`, `{xdgconfig}` and
//! `{xdgdata}`.

use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

/// The profile of an emulator EmuHub knows nothing about.
pub const CUSTOM: &str = "custom";

/// Text that may differ between systems.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum PerOs {
    All(String),
    Each { linux: Option<String>, windows: Option<String>, macos: Option<String> },
}

impl PerOs {
    /// This system's text, if it has one.
    pub fn here(&self) -> Option<&str> {
        match self {
            PerOs::All(s) => Some(s),
            PerOs::Each { linux, windows, macos } => {
                if cfg!(windows) { windows } else if cfg!(target_os = "macos") { macos } else { linux }.as_deref()
            }
        }
    }
}

/// How to recognise an emulator that is already on this computer.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Find {
    /// Programs to look up in `PATH`.
    pub bins: Vec<String>,
    /// Flatpak application id.
    pub flatpak: Option<String>,
    /// Lower-case start of an AppImage's file name.
    pub appimage: Option<String>,
    /// Programs under the usual install folders, or full paths.
    pub windows: Vec<String>,
    /// Programs under the Applications folders.
    pub macos: Vec<String>,
}

/// An emulator that installs a firmware package once rather than reading
/// files from a folder.
#[derive(Debug, Deserialize)]
pub struct Firmware {
    pub requirement: String,
    /// A path that exists once the firmware is installed.
    pub installed: String,
    /// Arguments that install it; `{file}` is the package.
    pub install: String,
}

/// Changes EmuHub makes in an emulator's own configuration so games start
/// straight away and gamepads work.
#[derive(Debug, Deserialize)]
pub struct Setup {
    /// The emulator's INI file.
    pub config: String,
    /// What this does, in words for the user.
    pub summary: String,
    /// Seed for a config that does not exist yet: one the emulator did not
    /// create would lack all of its defaults.
    pub template: Option<String>,
    /// `[section, key, value]` written on every launch.
    #[serde(default)]
    pub settings: Vec<[String; 3]>,
    /// Seed with gamepad bindings, added next to the keyboard ones.
    pub controls: Option<String>,
    /// Seed whose sections are added whole when missing.
    pub profiles: Option<String>,
    /// `[section, key]` turned off when the desktop has no screensaver
    /// service; the emulator warns on every game otherwise.
    pub screensaver: Option<[String; 2]>,
}

/// How to tell an emulator, for one game, which gamepad plays as which
/// player.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Seats {
    /// In its INI file, which is put back afterwards.
    Ini(IniSeats),
    /// In a second config that RetroArch reads after its own.
    RetroArch(RetroArchSeats),
}

/// An INI file with a section of bindings for each gamepad.
#[derive(Debug, Deserialize)]
pub struct IniSeats {
    pub config: String,
    /// Seed whose first section has the bindings of gamepad 0.
    pub controls: String,
    /// What the emulator calls the controller of someone who plays.
    #[serde(rename = "type")]
    pub kind: String,
    /// The config sections of players 1 and 2.
    pub sections: Vec<String>,
    pub multitap: Multitap,
}

#[derive(Debug, Deserialize)]
pub struct RetroArchSeats {
    /// The cores that take more than two players on consoles made for two,
    /// with the arguments they need for it.
    pub multitap: BTreeMap<String, Vec<String>>,
}

/// The setting that lets more than two players in, and the sections the
/// players use while it is on.
#[derive(Debug, Deserialize)]
pub struct Multitap {
    pub section: String,
    pub key: String,
    pub on: String,
    pub off: String,
    pub sections: Vec<String>,
}

/// An emulator EmuHub knows how to drive.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub consoles: Vec<String>,
    /// Where to download it.
    pub site: String,
    args: PerOs,
    pub find: Find,
    /// Its program inside the package EmuHub versions up to 0.2 downloaded.
    pub legacy: Option<PerOs>,
    pub data: Option<PerOs>,
    /// Where it reads each BIOS from; validated files are copied there.
    #[serde(default)]
    pub bios: BTreeMap<String, String>,
    pub firmware: Option<Firmware>,
    pub setup: Option<Setup>,
    pub seats: Option<Seats>,
    /// libretro cores per console, best first.
    #[serde(default)]
    pub cores: BTreeMap<String, Vec<String>>,
}

impl Profile {
    /// Launch arguments that suit most people.
    pub fn default_args(&self) -> &str {
        self.args.here().unwrap_or("{rom}")
    }

    /// The part of its arguments that asks for full screen, if any.
    pub fn fullscreen_arg(&self) -> Option<&'static str> {
        const KNOWN: &[&str] = &["--fullscreen", "-fullscreen", "-C Dolphin.Display.Fullscreen=True", "-config window:fullscreen=yes", "-f"];
        KNOWN.iter().copied().find(|k| has_arg(self.default_args(), k))
    }
}

/// Whether some arguments have this one, whole.
pub fn has_arg(args: &str, arg: &str) -> bool {
    format!(" {args} ").contains(&format!(" {arg} "))
}

static CATALOG: LazyLock<Vec<Profile>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../data/catalog.json")).expect("catalog.json is valid"));

/// Every emulator EmuHub knows.
pub fn all() -> &'static [Profile] {
    &CATALOG
}

/// Looks up an emulator by its id.
pub fn profile(id: &str) -> Option<&'static Profile> {
    CATALOG.iter().find(|p| p.id == id)
}

/// Contents of a file in `data/seeds`.
pub(crate) fn seed(name: &str) -> &'static str {
    match name {
        "duckstation.ini" => include_str!("../data/seeds/duckstation.ini"),
        "duckstation-controls.ini" => include_str!("../data/seeds/duckstation-controls.ini"),
        "rmg-controls.cfg" => include_str!("../data/seeds/rmg-controls.cfg"),
        _ => panic!("unknown seed {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{console, requirements::REQUIREMENTS};

    #[test]
    fn catalog_is_consistent() {
        let mut ids = std::collections::HashSet::new();
        for p in all() {
            assert!(ids.insert(&p.id) && p.id != CUSTOM, "{} repetido", p.id);
            assert!(!p.consoles.is_empty() && p.consoles.iter().all(|c| console(c).is_some()), "{}", p.id);
            assert!(p.default_args().contains("{rom}"), "{}", p.id);
            assert!(p.site.starts_with("https://"), "{}", p.id);
            assert_eq!(p.default_args().contains("{core}"), !p.cores.is_empty(), "{}", p.id);
            if !p.cores.is_empty() {
                assert!(p.consoles.iter().all(|c| p.cores.contains_key(c)), "{}", p.id);
            }
            let reqs = p.bios.keys().chain(p.firmware.iter().map(|f| &f.requirement));
            for r in reqs {
                assert!(REQUIREMENTS.iter().any(|x| x.id == r), "{}: {r}", p.id);
            }
            for s in p.setup.iter().flat_map(|s| [&s.template, &s.controls, &s.profiles]).flatten() {
                assert!(!seed(s).is_empty());
            }
            match &p.seats {
                Some(Seats::Ini(s)) => assert!(seed(&s.controls).contains("SDL-0/") && s.sections.len() == 2 && s.multitap.sections.len() == 4, "{}", p.id),
                Some(Seats::RetroArch(s)) => assert!(s.multitap.keys().all(|c| p.cores.values().flatten().any(|x| x == c)), "{}", p.id),
                None => {}
            }
        }
    }

    #[test]
    fn every_console_has_an_emulator() {
        for c in crate::consoles::CONSOLES {
            assert!(all().iter().any(|p| p.consoles.iter().any(|x| x == c.id)), "{}", c.id);
        }
    }
}

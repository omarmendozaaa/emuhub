//! What EmuHub knows about each emulator: how to recognise it, how to launch
//! it and where it keeps its files. It is only knowledge: the ones EmuHub can
//! install by itself are in [`crate::packages`].
//!
//! The descriptions are in `data/catalog.json`. Their templates may use
//! `{rom}`, `{core}`, `{data}` (the emulator's own data folder), `{root}`
//! (the folder of its program), `{home}`, `{documents}`, `{xdgconfig}` and
//! `{xdgdata}`.

use crate::Target;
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

#[cfg(test)]
impl PerOs {
    fn every(&self) -> Vec<&String> {
        match self {
            PerOs::All(s) => vec![s],
            PerOs::Each { linux, windows, macos } => [linux, windows, macos].into_iter().flatten().collect(),
        }
    }
}

/// How to recognise an emulator in a program the user points at.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Find {
    /// The names of its program, without `.exe`.
    pub bins: Vec<String>,
    /// Flatpak application id.
    pub flatpak: Option<String>,
    /// Lower-case start of an AppImage's file name.
    pub appimage: Option<String>,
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
    /// The emulator's configuration file.
    pub config: PerOs,
    /// What this does, in words for the user.
    pub summary: String,
    /// Seed for a config that does not exist yet: one the emulator did not
    /// create would lack all of its defaults.
    pub template: Option<PerOs>,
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
    /// In Snes9x's own file on Windows, where each player has one device,
    /// either the keyboard or a gamepad.
    Snes9x(Snes9xSeats),
}

#[derive(Debug, Deserialize)]
pub struct Snes9xSeats {
    pub config: PerOs,
    /// Seed whose first section has the buttons of the first gamepad.
    pub controls: String,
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
    /// What the user has to know before playing with it.
    pub tip: Option<String>,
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

    /// Whether a program is this emulator, by its name.
    pub fn recognises(&self, t: &Target) -> bool {
        match t {
            Target::Flatpak(id) => self.find.flatpak.as_ref() == Some(id),
            Target::Program(path) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                let stem = file.strip_suffix(".exe").or(file.strip_suffix(".app")).unwrap_or(&file);
                self.find.bins.iter().any(|b| b.to_lowercase() == stem)
                    || (file.ends_with(".appimage") && self.find.appimage.as_ref().is_some_and(|a| file.starts_with(a)))
            }
        }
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

/// The emulator a program is, if EmuHub knows it.
pub fn recognise(t: &Target) -> Option<&'static Profile> {
    CATALOG.iter().find(|p| p.recognises(t))
}

/// Contents of a file in `data/seeds`.
pub(crate) fn seed(name: &str) -> &'static str {
    match name {
        "duckstation.ini" => include_str!("../data/seeds/duckstation.ini"),
        "duckstation-controls.ini" => include_str!("../data/seeds/duckstation-controls.ini"),
        "mesen-linux.json" => include_str!("../data/seeds/mesen-linux.json"),
        "mesen-windows.json" => include_str!("../data/seeds/mesen-windows.json"),
        "pcsx2.ini" => include_str!("../data/seeds/pcsx2.ini"),
        "pcsx2-controls.ini" => include_str!("../data/seeds/pcsx2-controls.ini"),
        "rmg-controls.cfg" => include_str!("../data/seeds/rmg-controls.cfg"),
        "snes9x-windows.conf" => include_str!("../data/seeds/snes9x-windows.conf"),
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
            let seeds = p.setup.iter().flat_map(|s| [s.template.as_ref().map(PerOs::every), s.controls.as_ref().map(|s| vec![s]), s.profiles.as_ref().map(|s| vec![s])]);
            for s in seeds.flatten().flatten() {
                assert!(!seed(s).is_empty() && (!s.ends_with(".json") || serde_json::from_str::<serde_json::Value>(seed(s)).is_ok()), "{s}");
            }
            match &p.seats {
                Some(Seats::Ini(s)) => assert!(seed(&s.controls).contains("SDL-0/") && s.sections.len() == 2 && s.multitap.sections.len() == 4, "{}", p.id),
                Some(Seats::RetroArch(s)) => assert!(s.multitap.keys().all(|c| p.cores.values().flatten().any(|x| x == c)), "{}", p.id),
                Some(Seats::Snes9x(s)) => assert!(seed(&s.controls).contains("(J0)"), "{}", p.id),
                None => {}
            }
        }
    }

    #[test]
    fn recognises_programs() {
        let is = |t: Target| recognise(&t).map(|p| p.id.as_str());
        for (file, want) in [
            ("/x/pcsx2-qt.exe", Some("pcsx2")), ("/x/pcsx2-v2.8.2-linux-appimage-x64-Qt.AppImage", Some("pcsx2")), ("/x/PPSSPPWindows64.exe", Some("ppsspp")),
            ("/Applications/DuckStation.app", Some("duckstation")), ("/x/duckstation-qt-x64-ReleaseLTCG.exe", Some("duckstation")), ("dolphin-emu", Some("dolphin")),
            ("/x/snes9x-x64.exe", Some("snes9x")), ("/x/notepad.exe", None), ("", None),
        ] {
            assert_eq!(is(Target::Program(file.into())), want, "{file}");
        }
        assert_eq!(is(Target::Flatpak("org.ppsspp.PPSSPP".into())), Some("ppsspp"));
    }

    #[test]
    fn every_console_has_an_emulator() {
        for c in crate::consoles::CONSOLES {
            assert!(all().iter().any(|p| p.consoles.iter().any(|x| x == c.id)), "{}", c.id);
        }
    }
}

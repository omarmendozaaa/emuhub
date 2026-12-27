//! Changes to an emulator's own configuration before a game: skipping its
//! setup wizard, giving it gamepad bindings and choosing which gamepad plays
//! as which player. See [`crate::catalog::Setup`] and
//! [`crate::catalog::Seats`].

use crate::{catalog::{IniSeats, PerOs, RetroArchSeats, Seats, Setup, Snes9xSeats, seed}, emulator::{Emulator, Invocation}, ini, paths};
use anyhow::{Context, Result, bail};
use std::path::PathBuf;

/// Marks the copy of the config kept while a game has its own seats in
/// place. The name is the one of the first version, for whoever updates with
/// one pending.
const BACKUP: &str = ".antes-de-sala";

fn setup(e: &Emulator) -> Option<(&'static Setup, PathBuf)> {
    let s = e.profile()?.setup.as_ref()?;
    let config = s.config.here()?;
    e.setup.then(|| (s, PathBuf::from(e.expand(config))))
}

fn backup(config: &std::path::Path) -> PathBuf {
    let mut b = config.as_os_str().to_owned();
    b.push(BACKUP);
    b.into()
}

/// Applies the emulator's setup before a launch. An existing config keeps
/// everything else, including gamepad bindings the user already set.
pub fn prepare(e: &Emulator) -> Result<()> {
    let Some((s, path)) = setup(e) else { return Ok(()) };
    prepare_with(s, &path, screensaver_service())
        .with_context(|| format!("no se pudo preparar la configuración de {}", e.name))
}

fn prepare_with(s: &Setup, path: &std::path::Path, screensaver: Option<bool>) -> Result<()> {
    let exists = path.exists();
    if exists && s.settings.is_empty() && s.profiles.is_none() && s.controls.is_none() && s.screensaver.is_none() {
        return Ok(());
    }
    let current = if exists {
        String::from_utf8(std::fs::read(path)?).with_context(|| format!("{} no es texto UTF-8", path.display()))?
    } else {
        std::fs::create_dir_all(path.parent().context("ruta sin carpeta")?)?;
        s.template.as_ref().and_then(PerOs::here).map_or("", seed).to_string()
    };
    let mut new = current.clone();
    for [section, key, value] in &s.settings {
        new = ini::set(&new, section, key, value);
    }
    if let Some(p) = &s.profiles {
        new = ini::add_missing_sections(&new, seed(p));
    }
    if let Some(c) = &s.controls {
        new = ini::add_bindings(&new, seed(c));
    }
    if let (Some([section, key]), Some(available)) = (&s.screensaver, screensaver) {
        new = ini::set(&new, section, key, if available { "true" } else { "false" });
    }
    if !exists || new != current {
        std::fs::write(path, new)?;
    }
    Ok(())
}

/// Whether the desktop offers `org.freedesktop.ScreenSaver`, when that can
/// be told.
fn screensaver_service() -> Option<bool> {
    let busctl = cfg!(target_os = "linux").then(|| paths::which("busctl")).flatten()?;
    std::process::Command::new(busctl)
        .args(["--user", "--timeout=2", "status", "org.freedesktop.ScreenSaver"])
        .output()
        .ok()
        .map(|o| o.status.success())
}

/// What someone plays with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plays {
    /// Nobody sits there.
    Nobody,
    Keyboard,
    /// The gamepad with this number, counting from 0 as emulators do.
    Pad(usize),
}

/// The emulator's INI file and how players are written there, when EmuHub
/// may touch it.
fn ini_seats(e: &Emulator) -> Option<(&'static IniSeats, PathBuf)> {
    match e.profile()?.seats.as_ref()? {
        // One that the emulator did not write lacks everything else.
        Seats::Ini(s) if e.setup => Some((s, PathBuf::from(e.expand(&s.config)))).filter(|(_, p)| p.is_file()),
        _ => None,
    }
}

fn snes9x_seats(e: &Emulator) -> Option<(&'static Snes9xSeats, PathBuf)> {
    match e.profile()?.seats.as_ref()? {
        Seats::Snes9x(s) if e.setup => Some((s, PathBuf::from(e.expand(s.config.here()?)))).filter(|(_, p)| p.is_file()),
        _ => None,
    }
}

/// The emulator's own file that holds who each player is, if it has one.
fn seats_file(e: &Emulator) -> Option<PathBuf> {
    ini_seats(e).map(|s| s.1).or_else(|| snes9x_seats(e).map(|s| s.1))
}

fn retroarch_seats(e: &Emulator) -> Option<&'static RetroArchSeats> {
    match e.profile()?.seats.as_ref()? {
        // The user's own would take the place of EmuHub's.
        Seats::RetroArch(s) if !e.args.contains("--appendconfig") => Some(s),
        _ => None,
    }
}

/// Whether EmuHub decides who each player is. Otherwise the emulator numbers
/// the gamepads as they come.
pub fn seats_players(e: &Emulator) -> bool {
    seats_file(e).is_some() || retroarch_seats(e).is_some()
}

/// Whether more than two can play with it on a console made for two.
pub fn multitap(e: &Emulator, console: &str) -> bool {
    ini_seats(e).is_some() || core_multitap(e, console).is_some()
}

/// The arguments the core of a console needs for more than two players, if it
/// takes them.
fn core_multitap(e: &Emulator, console: &str) -> Option<&'static Vec<String>> {
    let core = e.cores.get(console)?.file_stem()?.to_str()?;
    retroarch_seats(e)?.multitap.get(core.trim_end_matches("_libretro"))
}

/// Gives each player their gamepad for one game: `players[i]` is what player
/// i+1 plays with. An INI file is kept aside until [`restore_seats`].
pub fn apply_seats(e: &Emulator, console: &str, players: &[Plays], run: &mut Invocation) -> Result<()> {
    let last = players.iter().rposition(|p| *p != Plays::Nobody).context("nadie va a jugar")?;
    let players = &players[..=last];
    if let Some(path) = seats_file(e) {
        restore_seats(e)?;
        let current = std::fs::read_to_string(&path)?;
        let new = match (ini_seats(e), snes9x_seats(e)) {
            (Some((s, _)), _) => in_ini(s, &current, players)?,
            (_, Some((s, _))) => for_snes9x(s, &current, players)?,
            _ => current.clone(),
        };
        std::fs::write(backup(&path), &current)?;
        std::fs::write(&path, new)?;
    } else if retroarch_seats(e).is_some() {
        let config = paths::data_dir().join("sitios-retroarch.cfg");
        std::fs::create_dir_all(paths::data_dir())?;
        std::fs::write(&config, for_retroarch(players))?;
        if players.len() > 2 {
            core_multitap(e, console).into_iter().flatten().for_each(|a| run.add_first(&e.target, a.clone()));
        }
        run.add_first(&e.target, format!("--appendconfig={}", config.display()));
    }
    Ok(())
}

/// Snes9x for Windows takes either the keyboard or a gamepad for a player,
/// not both: whoever plays alone gets the one there is. The buttons the user
/// changed stay while it is the same kind.
pub fn use_device(e: &Emulator, gamepad: bool) -> Result<()> {
    let Some((s, path)) = snes9x_seats(e) else { return Ok(()) };
    let current = std::fs::read_to_string(&path)?;
    let up = current.lines().map(str::trim).find(|l| l.starts_with("Joypad1:Up ") || l.starts_with("Joypad1:Up="));
    if up.is_some_and(|l| l.contains("(J")) != gamepad {
        std::fs::write(&path, for_snes9x(s, &current, &[if gamepad { Plays::Pad(0) } else { Plays::Keyboard }])?)?;
    }
    Ok(())
}

fn for_snes9x(s: &Snes9xSeats, ini: &str, players: &[Plays]) -> Result<String> {
    // More would need its multitap.
    const MOST: usize = 2;
    if players.len() > MOST {
        bail!("no caben {} jugadores", players.len());
    }
    let all = ini::sections(seed(&s.controls));
    let (head, lines) = &all[0];
    let section = head.trim_matches(['[', ']']);
    let mut new = ini.to_string();
    for n in 1..=MOST {
        let own = format!("Joypad{n}:");
        new = ini::drop_bindings(&new, section, &own);
        let entries = match players.get(n - 1) {
            Some(Plays::Pad(i)) => lines.iter().filter(|l| l.starts_with("Joypad1:")).map(|l| l.replace("Joypad1:", &own).replace("(J0)", &format!("(J{i})"))).collect(),
            // Without buttons, Snes9x gives it the ones it comes with.
            Some(Plays::Keyboard) => vec![format!("{own}Enabled = TRUE")],
            _ => vec![format!("{own}Enabled = FALSE")],
        };
        new = ini::insert(&new, section, &entries);
    }
    Ok(new)
}

fn in_ini(s: &IniSeats, ini: &str, players: &[Plays]) -> Result<String> {
    if players.len() > s.multitap.sections.len() {
        bail!("no caben {} jugadores", players.len());
    }
    let many = players.len() > s.sections.len();
    let m = &s.multitap;
    let mut new = ini::set(ini, &m.section, &m.key, if many { &m.on } else { &m.off });
    let used = if many { &m.sections } else { &s.sections };
    // The first section of the seed has the bindings of gamepad 0.
    let pad: Vec<&str> = ini::sections(seed(&s.controls))[0].1.iter().filter(|l| l.contains("SDL-0/")).copied().collect();
    // The keyboard goes with whoever plays with it.
    let first = format!("[{}]", s.sections[0]);
    let keyboard: Vec<String> = ini::sections(ini)
        .into_iter()
        .filter(|(h, _)| *h == first)
        .flat_map(|(_, l)| l)
        .filter(|l| l.contains(ini::KEYBOARD))
        .map(String::from)
        .collect();
    let moved = players.iter().position(|p| *p == Plays::Keyboard).filter(|i| *i > 0);

    let all: Vec<&String> = s.sections.iter().chain(&m.sections).collect();
    for section in all {
        new = ini::drop_bindings(&new, section, ini::SDL);
        if moved.is_some() {
            new = ini::drop_bindings(&new, section, ini::KEYBOARD);
        }
        new = ini::set(&new, section, "Type", "None");
    }
    for (section, plays) in used.iter().zip(players) {
        let bindings = match plays {
            Plays::Nobody => continue,
            Plays::Keyboard if moved.is_some() => keyboard.clone(),
            Plays::Keyboard => vec![],
            Plays::Pad(n) => pad.iter().map(|l| l.replace("SDL-0/", &format!("SDL-{n}/"))).collect(),
        };
        new = ini::insert(&ini::set(&new, section, "Type", &s.kind), section, &bindings);
    }
    Ok(new)
}

/// RetroArch's own keys for player 1, the only one that has them.
const KEYS: [(&str, &str); 12] = [
    ("b", "z"), ("y", "a"), ("select", "rshift"), ("start", "enter"), ("up", "up"), ("down", "down"),
    ("left", "left"), ("right", "right"), ("a", "x"), ("x", "s"), ("l", "q"), ("r", "w"),
];

fn for_retroarch(players: &[Plays]) -> String {
    let mut out = String::new();
    let mut set = |k: &str, v: &str| out.push_str(&format!("{k} = \"{v}\"\n"));
    // None of this is for RetroArch to keep.
    set("config_save_on_exit", "false");
    // Whoever only watches is left out.
    set("input_max_users", &players.len().to_string());
    for (n, plays) in (1..).zip(players) {
        // No gamepad has the last number.
        let pad = if let Plays::Pad(i) = plays { *i } else { 15 };
        set(&format!("input_player{n}_joypad_index"), &pad.to_string());
    }
    if let Some(n) = players.iter().position(|p| *p == Plays::Keyboard).filter(|i| *i > 0) {
        for (button, key) in KEYS {
            set(&format!("input_player1_{button}"), "nul");
            set(&format!("input_player{}_{button}", n + 1), key);
        }
    }
    out
}

/// Puts back the config that [`apply_seats`] set aside, if any. Safe to call
/// at any time, including after a crash left a game's seats in place.
pub fn restore_seats(e: &Emulator) -> Result<()> {
    if let Some(path) = seats_file(e) {
        let b = backup(&path);
        if b.exists() {
            std::fs::rename(b, path).with_context(|| format!("no se pudo restaurar la configuración de {}", e.name))?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Plays::*, *};
    use crate::{Target, catalog};

    fn emulator(profile: &str) -> (tempfile::TempDir, Emulator, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let mut e = Emulator::from_profile(catalog::profile(profile).unwrap(), Target::Program("sh".into()));
        e.data_dir = Some(d.path().join("conf"));
        let p = setup(&e).unwrap().1;
        (d, e, p)
    }

    fn section<'a>(ini: &'a str, name: &str) -> Vec<&'a str> {
        let h = format!("[{name}]");
        ini::sections(ini).into_iter().find(|(x, _)| *x == h).map(|(_, l)| l).unwrap_or_default()
    }

    #[test]
    fn duckstation_first_run() {
        let (_d, e, path) = emulator("duckstation");
        prepare(&e).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert!(section(&cfg, "Main").contains(&"SetupWizardIncomplete = false"));
        assert!(section(&cfg, "Pad1").contains(&"Cross = SDL-0/A"));
        assert!(section(&cfg, "Pad2").contains(&"Cross = SDL-1/A"));
        prepare(&e).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), cfg);

        // The user's own gamepad stays, and so does everything else.
        std::fs::write(&path, "[Main]\nTheme = x\n[Pad1]\nCross = SDL-3/B\n").unwrap();
        prepare(&e).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert_eq!(section(&cfg, "Pad1"), ["Cross = SDL-3/B"]);
        assert!(section(&cfg, "Main").contains(&"Theme = x"));
    }

    #[test]
    fn setup_can_be_turned_off() {
        let (_d, mut e, path) = emulator("duckstation");
        e.setup = false;
        prepare(&e).unwrap();
        assert!(!path.exists());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        assert!(!seats_players(&e) && !multitap(&e, "ps1"));
    }

    #[test]
    fn rmg_profiles() {
        let (_d, e, path) = emulator("rmg");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mine = "Rosalie's Mupen GUI - Input Plugin Profile 0";
        std::fs::write(&path, format!("[Core]\nVersion = 1.01\n\n[{mine}]\nPluggedIn = True\nA_Data = \"7\"\n\n[Rosalie's Mupen GUI]\nPauseEmulationOnFocusLoss = True\n")).unwrap();
        prepare(&e).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert_eq!(section(&cfg, mine), ["PluggedIn = True", "A_Data = \"7\""]);
        let other = section(&cfg, "Rosalie's Mupen GUI - Input Plugin Profile 3");
        assert!(other.contains(&"PluggedIn = True") && other.contains(&"DeviceType = 2"));
        assert!(section(&cfg, "Rosalie's Mupen GUI").contains(&"PauseEmulationOnFocusLoss = False"));
        assert!(cfg.starts_with("[Core]\nVersion = 1.01\n"));
        assert!(!seats_players(&e));
    }

    #[test]
    fn seats_in_an_ini() {
        let (_d, e, path) = emulator("duckstation");
        prepare(&e).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        assert!(seats_players(&e) && multitap(&e, "ps1"));
        let mut run = e.open().unwrap();
        let mut apply = |players: &[Plays]| {
            apply_seats(&e, "ps1", players, &mut run)?;
            anyhow::Ok(std::fs::read_to_string(&path).unwrap())
        };
        let keys = section(&before, "Pad1").iter().filter(|l| l.contains("Keyboard/")).count();
        assert!(keys > 10);

        // Two players, swapped; the second one on the keyboard.
        let cfg = apply(&[Pad(1), Keyboard, Nobody, Nobody]).unwrap();
        assert!(section(&cfg, "Pad1").contains(&"Cross = SDL-1/A"));
        assert!(!section(&cfg, "Pad1").iter().any(|l| l.contains("Keyboard/")));
        assert!(!section(&cfg, "Pad2").iter().any(|l| l.contains("SDL-")));
        assert_eq!(section(&cfg, "Pad2").iter().filter(|l| l.contains("Keyboard/")).count(), keys);
        assert!(section(&cfg, "Pad2").contains(&"Type = AnalogController"));
        assert!(section(&cfg, "ControllerPorts").contains(&"MultitapMode = Disabled"));

        // Applying again starts from the user's config, not from the last
        // game's. A seat may stay empty between two others.
        let cfg = apply(&[Pad(0), Nobody, Pad(2)]).unwrap();
        assert!(section(&cfg, "ControllerPorts").contains(&"MultitapMode = Port1Only"));
        assert!(section(&cfg, "Pad3").contains(&"Type = None") && section(&cfg, "Pad2").contains(&"Type = None"));
        assert!(section(&cfg, "Pad4").contains(&"Cross = SDL-2/A"));
        assert_eq!(section(&cfg, "Pad1").iter().filter(|l| l.contains("Keyboard/")).count(), keys);
        assert!(apply(&[Nobody; 4]).is_err() && apply(&[Keyboard; 5]).is_err());
        restore_seats(&e).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        restore_seats(&e).unwrap();
    }

    #[test]
    fn first_run_of_the_others() {
        let (_d, e, path) = emulator("pcsx2");
        prepare(&e).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert!(path.ends_with("inis/PCSX2.ini") && section(&cfg, "UI").contains(&"SetupWizardIncomplete = false"));
        for l in ["Type = DualShock2", "Cross = SDL-0/FaceSouth", "Cross = Keyboard/K"] {
            assert!(section(&cfg, "Pad1").contains(&l), "{l}");
        }
        assert!(section(&cfg, "Pad2").contains(&"Type = DualShock2") && seats_players(&e));

        // Mesen's is only written when there is none.
        let (_d, e, path) = emulator("mesen");
        prepare(&e).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("Mapping1"));
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        prepare(&e).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);
    }

    #[test]
    fn devices_in_snes9x() {
        let Some(Seats::Snes9x(s)) = &catalog::profile("snes9x").unwrap().seats else { panic!() };
        let mine = "[Controls\\Win]\nJoypad1:A = V\nJoypad1Turbo:A = Z\nJoypad2:Up = I\n[Otra]\nJoypad1:A = 1\n";
        let one = for_snes9x(s, mine, &[Pad(2)]).unwrap();
        let c = section(&one, "Controls\\Win");
        for l in ["Joypad1:Enabled = TRUE", "Joypad1:Up = (J2)POV Up", "Joypad1:B = (J2)Button 0", "Joypad1:Left+Up = (J2)POV Up Left", "Joypad1Turbo:A = Z", "Joypad2:Enabled = FALSE"] {
            assert!(c.contains(&l), "{l}\n{one}");
        }
        assert!(!c.contains(&"Joypad1:A = V") && !c.contains(&"Joypad2:Up = I") && section(&one, "Otra") == ["Joypad1:A = 1"]);
        let two = for_snes9x(s, &one, &[Keyboard, Pad(0)]).unwrap();
        let c = section(&two, "Controls\\Win");
        assert_eq!(c.iter().filter(|l| l.starts_with("Joypad1:")).collect::<Vec<_>>(), [&"Joypad1:Enabled = TRUE"]);
        assert!(c.contains(&"Joypad2:A = (J0)Button 1"));
        assert!(for_snes9x(s, "", &[Pad(0); 3]).is_err());
    }

    #[test]
    fn seats_in_pcsx2() {
        let d = tempfile::tempdir().unwrap();
        let mut e = Emulator::from_profile(catalog::profile("pcsx2").unwrap(), Target::Program("sh".into()));
        e.data_dir = Some(d.path().into());
        // PCSX2 has to write its config first.
        assert!(!seats_players(&e));
        let path = d.path().join("inis/PCSX2.ini");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[UI]\nSettingsVersion = 1\n[Pad]\nMultitapPort1 = false\n[Pad1]\nType = DualShock2\nCross = Keyboard/K\n").unwrap();
        apply_seats(&e, "ps2", &[Pad(0), Pad(1), Pad(3)], &mut e.open().unwrap()).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert!(section(&cfg, "Pad").contains(&"MultitapPort1 = true"));
        assert!(section(&cfg, "Pad4").contains(&"Type = DualShock2") && section(&cfg, "Pad4").contains(&"Cross = SDL-3/FaceSouth"));
        assert!(section(&cfg, "Pad1").contains(&"Cross = Keyboard/K"));
    }

    #[test]
    fn seats_in_retroarch() {
        let mut e = Emulator::from_profile(catalog::profile("retroarch").unwrap(), Target::Program("sh".into()));
        e.cores.insert("snes".into(), "/x/snes9x_libretro.so".into());
        assert!(seats_players(&e) && multitap(&e, "snes") && !multitap(&e, "ps1"));
        assert_eq!(core_multitap(&e, "snes").unwrap(), &["--device=2:257"]);
        let two = for_retroarch(&[Pad(2), Keyboard]);
        for l in ["input_max_users = \"2\"", "input_player1_joypad_index = \"2\"", "input_player2_joypad_index = \"15\"", "input_player1_a = \"nul\"", "input_player2_a = \"x\"", "config_save_on_exit = \"false\""] {
            assert!(two.contains(l), "{l}\n{two}");
        }
        e.args.push_str(" --appendconfig=/mine.cfg");
        assert!(!seats_players(&e));
    }
}

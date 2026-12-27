//! Changes to an emulator's own configuration before a game: skipping its
//! setup wizard, giving it gamepad bindings and, in a room, choosing which
//! gamepad plays as which player. See [`crate::catalog::Setup`].

use crate::{catalog::{Seats, Setup, seed}, emulator::Emulator, ini, paths};
use anyhow::{Context, Result, bail};
use std::path::PathBuf;

/// Marks the copy of the config kept while a room has its own gamepad
/// assignment in place.
const BACKUP: &str = ".antes-de-sala";

fn setup(e: &Emulator) -> Option<(&'static Setup, PathBuf)> {
    let s = e.profile()?.setup.as_ref()?;
    e.setup.then(|| (s, PathBuf::from(e.expand(&s.config))))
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
    let current = if exists {
        String::from_utf8(std::fs::read(path)?).with_context(|| format!("{} no es texto UTF-8", path.display()))?
    } else {
        std::fs::create_dir_all(path.parent().context("ruta sin carpeta")?)?;
        s.template.as_deref().map_or("", seed).to_string()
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

fn seats(e: &Emulator) -> Option<(&'static Setup, &'static Seats, PathBuf)> {
    let (s, path) = setup(e)?;
    s.controls.as_ref()?;
    Some((s, s.seats.as_ref()?, path))
}

/// How many players a room can arrange in this emulator, or 0 if EmuHub
/// cannot assign its gamepads.
pub fn max_seats(e: &Emulator) -> usize {
    seats(e).map_or(0, |(_, s, _)| s.sections.len().max(s.multitap.as_ref().map_or(0, |m| m.sections.len())))
}

/// The player count above which the emulator's multitap is used, or 0 when
/// it never is.
pub fn multitap_over(e: &Emulator) -> usize {
    match seats(e) {
        Some((_, s, _)) if s.multitap.as_ref().is_some_and(|m| m.sections.len() > s.sections.len()) => s.sections.len(),
        _ => 0,
    }
}

/// Rewrites the gamepad assignment for a room: `pads[i]` is the gamepad of
/// player i+1 as the emulator numbers them, or `None` for a player without
/// one. The previous config is kept aside until [`restore_seats`].
pub fn apply_seats(e: &Emulator, pads: &[Option<usize>]) -> Result<()> {
    if pads.is_empty() || pads.len() > max_seats(e) {
        bail!("{} no admite una sala de {} jugadores", e.name, pads.len());
    }
    let (setup, seats, path) = seats(e).context("sin mandos que asignar")?;
    restore_seats(e)?;
    let current = std::fs::read_to_string(&path)?;
    // The first section of the seed has the bindings of gamepad 0.
    let controls = ini::sections(seed(setup.controls.as_deref().unwrap_or_default()));
    let template: Vec<&str> = controls[0].1.iter().filter(|l| l.contains("SDL-0/")).copied().collect();

    let mut new = current.clone();
    let mut sections = &seats.sections;
    let mut managed: Vec<&String> = seats.sections.iter().collect();
    if let Some(m) = &seats.multitap {
        let on = pads.len() > seats.sections.len();
        if on {
            sections = &m.sections;
        }
        new = ini::set(&new, &m.section, &m.key, if on { &m.on } else { &m.off });
        managed.extend(m.sections.iter().filter(|s| !seats.sections.contains(s)));
    }
    for s in managed {
        new = ini::set(&ini::drop_bindings(&new, s), s, "Type", "None");
    }
    for (section, pad) in sections.iter().zip(pads) {
        new = ini::set(&new, section, "Type", "AnalogController");
        if let Some(n) = pad {
            let lines: Vec<String> = template.iter().map(|l| l.replace("SDL-0/", &format!("SDL-{n}/"))).collect();
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            new = ini::add_section_bindings(&new, &format!("[{section}]"), &lines);
        }
    }
    std::fs::write(backup(&path), current)?;
    Ok(std::fs::write(&path, new)?)
}

/// Puts back the config that [`apply_seats`] set aside, if any. Safe to call
/// at any time, including after a crash left a room's assignment in place.
pub fn restore_seats(e: &Emulator) -> Result<()> {
    if let Some((_, _, path)) = seats(e) {
        let b = backup(&path);
        if b.exists() {
            std::fs::rename(b, path).with_context(|| format!("no se pudo restaurar la configuración de {}", e.name))?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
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
        assert!(!path.exists() && max_seats(&e) == 0);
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
        assert_eq!(max_seats(&e), 0);
    }

    #[test]
    fn seats_for_a_room() {
        let (_d, e, path) = emulator("duckstation");
        prepare(&e).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        assert_eq!((max_seats(&e), multitap_over(&e)), (4, 2));

        // Two players, swapped; the second one on the keyboard.
        apply_seats(&e, &[Some(1), None]).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert!(section(&cfg, "Pad1").contains(&"Cross = SDL-1/A"));
        assert!(!section(&cfg, "Pad2").iter().any(|l| l.contains("SDL-")));
        assert!(section(&cfg, "Pad2").contains(&"Type = AnalogController"));
        assert!(section(&cfg, "ControllerPorts").contains(&"MultitapMode = Disabled"));

        // Applying again starts from the user's config, not from the room's.
        apply_seats(&e, &[Some(0), Some(1), Some(2)]).unwrap();
        let cfg = std::fs::read_to_string(&path).unwrap();
        assert!(section(&cfg, "ControllerPorts").contains(&"MultitapMode = Port1Only"));
        assert!(section(&cfg, "Pad4").contains(&"Cross = SDL-2/A"));
        assert!(section(&cfg, "Pad2").contains(&"Type = None"));
        restore_seats(&e).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        restore_seats(&e).unwrap();
        assert!(apply_seats(&e, &[None; 5]).is_err());
    }
}

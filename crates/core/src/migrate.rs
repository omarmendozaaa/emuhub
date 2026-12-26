//! Bringing the library of EmuHub 0.1 and 0.2 up to date.
//!
//! Those versions had one emulator per console: "bundled" for the one they
//! shipped, or a command the user typed. Both become emulators in the new
//! list. The package they downloaded stays on the disk and keeps working.

use crate::{catalog, command, detect, emulator::{Emulator, Target}, store::{ConsoleConfig, Data, Settings, VERSION, unique_id}};
use anyhow::Result;
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct OldConsole {
    emulator: String,
    command: String,
    rom_dirs: Option<Vec<PathBuf>>,
}

/// The emulator each console came with.
const BUNDLED: [(&str, &str); 5] = [("snes", "snes9x"), ("n64", "rmg"), ("ps1", "duckstation"), ("ps2", "pcsx2"), ("ps3", "rpcs3")];

pub(crate) fn from_v1(mut json: serde_json::Value, system: &detect::System) -> Result<Data> {
    let consoles: BTreeMap<String, OldConsole> = serde_json::from_value(json["consoles"].take()).unwrap_or_default();
    let mut settings: Settings = serde_json::from_value(json["settings"].take()).unwrap_or_default();
    (settings.remote_server, settings.remote_key) = split_server_key(&settings.remote_server, &settings.remote_key);
    let mut data = Data {
        version: VERSION,
        settings,
        games: serde_json::from_value::<Option<_>>(json["games"].take())?.unwrap_or_default(),
        ..Data::default()
    };
    for (id, old) in consoles {
        let emulator = if old.emulator == "bundled" { bundled(&id, system) } else { from_command(&id, &old.command) };
        let emulator = emulator.map(|e| add(&mut data.emulators, e, &id));
        data.consoles.insert(id, ConsoleConfig { emulator, rom_dirs: old.rom_dirs.unwrap_or_default() });
    }
    Ok(data)
}

/// Adds an emulator, or its console to one already there that starts the
/// same way.
fn add(list: &mut Vec<Emulator>, mut e: Emulator, console: &str) -> String {
    if let Some(same) = list.iter_mut().find(|x| x.target == e.target && x.args == e.args) {
        if !same.runs(console) {
            same.consoles.push(console.to_string());
        }
        same.cores.append(&mut e.cores);
        return same.id.clone();
    }
    e.id = unique_id(&e.profile, list);
    list.push(e);
    list[list.len() - 1].id.clone()
}

/// The emulator EmuHub had downloaded for a console, or another copy of it.
fn bundled(console: &str, system: &detect::System) -> Option<Emulator> {
    let p = catalog::profile(BUNDLED.iter().find(|(c, _)| *c == console)?.1)?;
    let found = system.find(p);
    let best = found.iter().find(|f| f.source == detect::Source::Legacy).or(found.first())?;
    Some(Emulator::from_profile(p, best.target.clone()))
}

/// Turns a typed command into an emulator, recognising the ones in the
/// catalogue.
fn from_command(console: &str, cmd: &str) -> Option<Emulator> {
    let mut args = command::split(cmd);
    if args.is_empty() {
        return None;
    }
    let first = args.remove(0);
    let is_flatpak = PathBuf::from(&first).file_stem().is_some_and(|s| s == "flatpak");
    let target = if is_flatpak && args.len() > 1 && args[0] == "run" && !args[1].starts_with('-') {
        args.remove(0);
        Target::Flatpak(args.remove(0))
    } else {
        Target::Program(first.into())
    };
    let mut cores = BTreeMap::new();
    if let Some(i) = args.iter().position(|a| a == "-L").filter(|i| i + 1 < args.len()) {
        cores.insert(console.to_string(), PathBuf::from(&args[i + 1]));
        args[i + 1] = "{core}".into();
    }
    let known = catalog::all().iter().find(|p| p.consoles.iter().any(|c| c == console) && recognises(p, &target));
    let mut e = match known {
        Some(p) => Emulator::from_profile(p, target),
        None => {
            let name = match &target {
                Target::Program(p) => p.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                Target::Flatpak(id) => id.rsplit('.').next().unwrap_or(id).to_string(),
            };
            Emulator { target, ..Emulator::custom(&name) }
        }
    };
    e.args = args.iter().map(|a| command::quote(a)).collect::<Vec<_>>().join(" ");
    e.consoles = vec![console.to_string()];
    e.cores = cores;
    // Older versions left the settings of the user's own emulators alone.
    e.setup = false;
    Some(e)
}

fn recognises(p: &catalog::Profile, t: &Target) -> bool {
    match t {
        Target::Flatpak(id) => p.find.flatpak.as_ref() == Some(id),
        Target::Program(path) => {
            let file = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let stem = file.strip_suffix(".exe").unwrap_or(&file);
            let windows = p.find.windows.iter().filter_map(|w| w.rsplit('/').next());
            p.find.bins.iter().any(|b| b.to_lowercase() == stem)
                || windows.into_iter().any(|w| w.to_lowercase() == file)
                || (file.ends_with(".appimage") && p.find.appimage.as_ref().is_some_and(|a| file.starts_with(a)))
        }
    }
}

/// Takes the key out of a server address that still carries it as `?key=…`,
/// as people may paste it, unless a key is already set.
pub fn split_server_key(server: &str, key: &str) -> (String, String) {
    let (server, mut key) = (server.trim(), key.trim().to_string());
    let Ok(mut u) = url::Url::parse(server) else { return (server.into(), key) };
    if u.query().is_none() {
        return (server.into(), key);
    }
    let pairs: Vec<(String, String)> = u.query_pairs().into_owned().collect();
    u.set_query(None);
    for (k, v) in pairs {
        if k != "key" {
            u.query_pairs_mut().append_pair(&k, &v);
        } else if key.is_empty() {
            key = v;
        }
    }
    (u.to_string(), key)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::Store;
    use serde_json::json;

    #[test]
    fn server_keys() {
        for (server, key, want) in [
            ("https://a.workers.dev/?key=old", "", ("https://a.workers.dev/", "old")),
            ("https://a.workers.dev/?key=old", "new", ("https://a.workers.dev/", "new")),
            (" https://a.workers.dev ", " k ", ("https://a.workers.dev", "k")),
            ("", "", ("", "")),
        ] {
            let (s, k) = split_server_key(server, key);
            assert_eq!((s.as_str(), k.as_str()), want);
        }
    }

    #[test]
    fn library_from_0_2() {
        let d = tempfile::tempdir().unwrap();
        let old = json!({
            "version": 1,
            "settings": {"minimizeOnLaunch": false, "autoCovers": true, "remoteHd": true, "remoteServer": "https://a.workers.dev/?key=s", "remoteKey": "", "remoteName": "Omar"},
            "consoles": {
                "snes": {"emulator": "", "command": "retroarch -L \"/c/snes9x libretro.so\" -f {rom}", "romDirs": ["/r/snes"]},
                "n64": {"emulator": "", "command": "retroarch -L /c/n64.so -f {rom}", "romDirs": []},
                "ps1": {"emulator": "bundled", "command": "", "romDirs": ["/r/ps1"]},
                "ps2": {"emulator": "", "command": "flatpak run net.pcsx2.PCSX2 -batch -nogui -fullscreen -- {rom}", "romDirs": null},
                "ps3": {"emulator": "", "command": "/opt/raro/emu --x {rom}", "romDirs": []}
            },
            "games": [{"id": "abc", "console": "snes", "title": "T", "fileName": "T", "path": "/r/snes/T.sfc", "hasCover": true, "hasBackdrop": false,
                       "coverRev": 1732000000000000000i64, "favorite": true, "addedAt": 1, "lastPlayed": 2, "playSeconds": 3, "cover": "/c/abc.png"}]
        });
        std::fs::write(d.path().join("library.json"), old.to_string()).unwrap();
        let s = Store::open_in(d.path(), &detect::System::default()).unwrap();
        let g = s.game("abc").unwrap();
        assert!(g.favorite && g.play_seconds == 3 && g.cover == Some("/c/abc.png".into()));
        assert!(!s.settings().minimize_on_launch && s.settings().remote_hd && s.settings().sounds);
        assert_eq!((s.settings().remote_server.as_str(), s.settings().remote_key.as_str()), ("https://a.workers.dev/", "s"));

        // One RetroArch for both consoles, each with its core.
        let ra = s.console_emulator("snes").unwrap();
        assert_eq!((ra.profile.as_str(), ra.args.as_str(), ra.setup), ("retroarch", "-L {core} -f {rom}", false));
        assert_eq!(ra.consoles, ["n64", "snes"]);
        assert_eq!(ra.cores["snes"], PathBuf::from("/c/snes9x libretro.so"));
        assert_eq!(s.console_emulator("n64").unwrap().id, ra.id);
        let ps2 = s.console_emulator("ps2").unwrap();
        assert_eq!((ps2.profile.as_str(), &ps2.target), ("pcsx2", &Target::Flatpak("net.pcsx2.PCSX2".into())));
        let ps3 = s.console_emulator("ps3").unwrap();
        assert_eq!((ps3.profile.as_str(), ps3.name.as_str(), ps3.args.as_str()), ("custom", "emu", "--x {rom}"));
        assert_eq!(s.console("ps1").rom_dirs, [PathBuf::from("/r/ps1")]);
        assert!(d.path().join("library.v1.json").is_file());

        // Opening it again changes nothing.
        let n = s.emulators().len();
        assert_eq!(Store::open_in(d.path(), &detect::System::default()).unwrap().emulators().len(), n);
    }

    #[test]
    fn a_library_without_games() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("library.json"), r#"{"version":1,"settings":{},"consoles":{},"games":null}"#).unwrap();
        assert!(Store::open_in(d.path(), &detect::System::default()).unwrap().games().is_empty());
    }
}

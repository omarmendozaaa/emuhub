//! The user's library: games, emulators, folders and settings, kept in one
//! JSON file.

use crate::{Target, catalog, consoles::CONSOLES, covers, emulator::Emulator, migrate, packages::Package, paths, requirements, scan::{self, Plan}};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

/// A game in the library.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Game {
    pub id: String,
    pub console: String,
    pub title: String,
    /// File name without extension, used to look up its box.
    pub file_name: String,
    pub path: PathBuf,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub serial: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<PathBuf>,
    /// Changes whenever the cover does, so the interface loads it again.
    pub cover_rev: i64,
    pub favorite: bool,
    pub added_at: i64,
    pub last_played: i64,
    pub play_seconds: i64,
    /// Emulator for this game only, instead of its console's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emulator: Option<String>,
    /// How many can play it, where the user knows better.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub players: Option<u8>,
}

/// What the user chose for a console.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsoleConfig {
    /// Id of the emulator that runs its games. Unset uses the first one
    /// added that can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emulator: Option<String>,
    pub rom_dirs: Vec<PathBuf>,
}

/// Which buttons the hints show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Buttons {
    /// Those of the gamepad in use, or the keyboard's.
    #[default]
    Auto,
    Xbox,
    PlayStation,
    Nintendo,
    Keyboard,
}

/// The interface's colours.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Whatever the system uses.
    #[default]
    Auto,
    Night,
    Day,
}

/// The user's preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub minimize_on_launch: bool,
    pub auto_covers: bool,
    pub theme: Theme,
    pub buttons: Buttons,
    pub sounds: bool,
    pub fullscreen: bool,
    /// Receives rooms at 1080p instead of 720p.
    pub remote_hd: bool,
    /// Server where this user's rooms meet players on other networks. It
    /// travels in the invitation. Empty keeps rooms to the local network.
    pub remote_server: String,
    /// The server's key, if it has one. It never leaves this computer.
    pub remote_key: String,
    /// How hosts see this player. Empty uses the user's name.
    pub remote_name: String,
    /// Programs for rooms, when the user prefers theirs to EmuHub's.
    pub sunshine: String,
    pub moonlight: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            minimize_on_launch: true,
            auto_covers: true,
            theme: Theme::default(),
            buttons: Buttons::default(),
            sounds: true,
            fullscreen: false,
            remote_hd: false,
            remote_server: String::new(),
            remote_key: String::new(),
            remote_name: String::new(),
            sunshine: String::new(),
            moonlight: String::new(),
        }
    }
}

/// The version of the file's format. Version 1 was written up to EmuHub 0.2.
pub(crate) const VERSION: u32 = 2;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Data {
    pub version: u32,
    pub settings: Settings,
    pub emulators: Vec<Emulator>,
    pub consoles: BTreeMap<String, ConsoleConfig>,
    /// Folders with games of any console.
    pub folders: Vec<PathBuf>,
    /// What the user said some files there are: a console, or
    /// [`scan::NOT_A_GAME`].
    pub said: BTreeMap<PathBuf, String>,
    pub games: Vec<Game>,
}

/// The library, saved after every change.
pub struct Store {
    dir: PathBuf,
    data: Data,
}

/// Seconds since 1970.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Store {
    /// Opens the user's library, bringing one from an older version up to
    /// date.
    pub fn open() -> Result<Self> {
        Self::open_with(&paths::config_dir(), &paths::data_dir().join("emulators"))
    }

    /// Opens the library kept in a folder.
    pub fn open_in(dir: &Path) -> Result<Self> {
        Self::open_with(dir, &dir.join("emulators"))
    }

    /// `packages` is where older versions left their emulators.
    fn open_with(dir: &Path, packages: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir.join("covers"))?;
        let file = dir.join("library.json");
        let mut store = Store { dir: dir.to_path_buf(), data: Data { version: VERSION, ..Data::default() } };
        if let Ok(text) = std::fs::read(&file) {
            let json: serde_json::Value =
                serde_json::from_slice(&text).with_context(|| format!("{} está dañado", file.display()))?;
            store.data = if json["version"].as_u64().unwrap_or(1) < VERSION as u64 {
                std::fs::write(dir.join("library.v1.json"), &text)?;
                migrate::from_v1(json, packages)?
            } else {
                serde_json::from_value(json).with_context(|| format!("{} no se entiende", file.display()))?
            };
            store.save()?;
        }
        Ok(store)
    }

    fn save(&mut self) -> Result<()> {
        self.data.games.sort_by(|a, b| a.id.cmp(&b.id));
        let json = serde_json::to_vec_pretty(&self.data)?;
        paths::write_atomic(&self.dir.join("library.json"), &json).context("no se pudo guardar la biblioteca")
    }

    /// Where covers are saved.
    pub fn covers_dir(&self) -> PathBuf {
        self.dir.join("covers")
    }

    // ---- Games ----

    /// Every game, by title.
    pub fn games(&self) -> Vec<Game> {
        let mut v = self.data.games.clone();
        v.sort_by_cached_key(|g| (g.title.to_lowercase(), g.id.clone()));
        v
    }

    pub fn game(&self, id: &str) -> Option<&Game> {
        self.data.games.iter().find(|g| g.id == id)
    }

    /// Changes a game and saves it.
    pub fn update_game(&mut self, id: &str, f: impl FnOnce(&mut Game)) -> Result<Game> {
        let g = self.data.games.iter_mut().find(|g| g.id == id).context("juego no encontrado")?;
        let before = g.cover.clone();
        f(g);
        if g.cover != before {
            g.cover_rev += 1;
        }
        let g = g.clone();
        self.save()?;
        Ok(g)
    }

    /// Notes covers found for several games at once.
    pub fn set_covers(&mut self, covers: Vec<(String, PathBuf)>) -> Result<()> {
        for (id, path) in covers {
            if let Some(g) = self.data.games.iter_mut().find(|g| g.id == id) {
                g.cover = Some(path);
                g.cover_rev += 1;
            }
        }
        self.save()
    }

    /// Uses an image the user chose as a game's cover.
    pub fn set_cover(&mut self, id: &str, image: &Path) -> Result<Game> {
        let g = self.game(id).context("juego no encontrado")?;
        let p = covers::copy_custom(image, &self.covers_dir(), g)?;
        self.update_game(id, |g| {
            g.cover = Some(p);
            g.cover_rev += 1;
        })
    }

    pub fn remove_game(&mut self, id: &str) -> Result<()> {
        self.data.games.retain(|g| g.id != id);
        self.save()
    }

    /// Swaps the games of each console given for a fresh scan, keeping what
    /// the user has for the ones still present.
    pub fn replace_all(&mut self, scanned: BTreeMap<&str, Vec<Game>>) -> Result<()> {
        for (console, games) in scanned {
            self.replace(console, games);
        }
        self.save()
    }

    fn replace(&mut self, console: &str, scanned: Vec<Game>) {
        let mut old: HashMap<String, Game> = HashMap::new();
        self.data.games.retain(|g| {
            let mine = g.console == console;
            if mine {
                old.insert(g.id.clone(), g.clone());
            }
            !mine
        });
        for mut g in scanned {
            g.added_at = now();
            if let Some(o) = old.remove(&g.id) {
                // Covers downloaded or chosen by the user are in the data
                // folder and win over what the scan found next to the game.
                let kept = o.cover.as_ref().is_some_and(|c| c.starts_with(&self.dir) && c.is_file());
                g = Game {
                    cover: if kept || g.cover.is_none() { o.cover.filter(|c| c.is_file()) } else { g.cover },
                    title: g.title,
                    file_name: g.file_name,
                    path: g.path,
                    serial: g.serial,
                    ..o
                };
            }
            self.data.games.push(g);
        }
    }

    // ---- Settings ----

    pub fn settings(&self) -> &Settings {
        &self.data.settings
    }

    pub fn set_settings(&mut self, s: Settings) -> Result<()> {
        self.data.settings = s;
        self.save()
    }

    // ---- Consoles ----

    pub fn console(&self, id: &str) -> ConsoleConfig {
        self.data.consoles.get(id).cloned().unwrap_or_default()
    }

    pub fn set_console(&mut self, id: &str, c: ConsoleConfig) -> Result<()> {
        self.data.consoles.insert(id.to_string(), c);
        self.save()
    }

    /// Fills in the conventional folders of consoles without any.
    pub fn guess_rom_dirs(&mut self) -> Result<()> {
        let home = paths::home();
        let mut changed = false;
        for c in CONSOLES {
            let cfg = self.data.consoles.entry(c.id.to_string()).or_default();
            if !cfg.rom_dirs.is_empty() {
                continue;
            }
            let mut guesses: Vec<PathBuf> = ["ROMs", "Roms", "roms", "Games", "Emulation/roms"]
                .iter()
                .flat_map(|b| [c.id.to_string(), c.id.to_uppercase()].map(|n| home.join(b).join(n)))
                .collect();
            if c.id == "ps3" {
                guesses.extend([".config/rpcs3/dev_hdd0/game", ".config/rpcs3/games", ".var/app/net.rpcs3.RPCS3/config/rpcs3/dev_hdd0/game"].map(|p| home.join(p)));
            }
            for g in guesses.into_iter().filter(|g| g.is_dir()) {
                // On systems that ignore case, "snes" and "SNES" are one.
                let same = |d: &PathBuf| d.canonicalize().ok() == g.canonicalize().ok();
                if !cfg.rom_dirs.iter().any(same) {
                    cfg.rom_dirs.push(g);
                    changed = true;
                }
            }
        }
        if changed { self.save() } else { Ok(()) }
    }

    /// Folders with games of any console.
    pub fn folders(&self) -> &[PathBuf] {
        &self.data.folders
    }

    /// Adds a folder with games of any console, unless one there already has
    /// it.
    pub fn add_folder(&mut self, dir: PathBuf) -> Result<()> {
        if self.data.folders.iter().any(|f| dir.starts_with(f)) {
            return Ok(());
        }
        self.data.folders.retain(|f| !f.starts_with(&dir));
        self.data.folders.push(dir);
        self.save()
    }

    pub fn remove_folder(&mut self, dir: &Path) -> Result<()> {
        self.data.folders.retain(|f| f != dir);
        self.data.said.retain(|f, _| !f.starts_with(dir));
        self.save()
    }

    /// Notes which console a file is of, or that it is not a game.
    pub fn say_console(&mut self, file: PathBuf, console: &str) -> Result<()> {
        self.data.said.insert(file, console.into());
        self.save()
    }

    /// Where to look for games.
    pub fn scan_plan(&self) -> Plan {
        Plan {
            consoles: CONSOLES.iter().map(|c| (c, self.console(c.id).rom_dirs)).collect(),
            folders: self.data.folders.clone(),
            said: self.data.said.clone(),
        }
    }

    /// Scans every folder and returns how many games there are. Meant for
    /// tests and tools: the interface scans without holding the store.
    pub fn scan_all(&mut self) -> Result<usize> {
        let _ = requirements::ensure_bios_dirs();
        let found = scan::all(&self.scan_plan());
        self.replace_all(found.games)?;
        Ok(self.data.games.len())
    }

    // ---- Emulators ----

    /// The emulators the user added, in the order they were.
    pub fn emulators(&self) -> &[Emulator] {
        &self.data.emulators
    }

    pub fn emulator(&self, id: &str) -> Option<&Emulator> {
        self.data.emulators.iter().find(|e| e.id == id)
    }

    /// The emulator that runs a game: its own, its console's, or the first
    /// one added that can.
    pub fn emulator_for(&self, g: &Game) -> Option<&Emulator> {
        g.emulator
            .as_deref()
            .and_then(|id| self.emulator(id))
            .filter(|e| e.runs(&g.console))
            .or_else(|| self.console_emulator(&g.console))
    }

    /// The emulator that runs a console's games by default.
    pub fn console_emulator(&self, console: &str) -> Option<&Emulator> {
        self.data
            .consoles
            .get(console)
            .and_then(|c| c.emulator.as_deref())
            .and_then(|id| self.emulator(id))
            .filter(|e| e.runs(console))
            .or_else(|| self.data.emulators.iter().find(|e| e.runs(console)))
    }

    /// The emulator that would open a console's games as things are now.
    pub fn ready(&self, console: &str) -> Option<&Emulator> {
        self.console_emulator(console).filter(|e| e.problem(Some(console)).is_none())
    }

    /// The consoles with games and nothing to open them with, and how many
    /// games each has.
    pub fn without_emulator(&self) -> Vec<(&'static crate::Console, usize)> {
        let games = |c: &str| self.data.games.iter().filter(|g| g.console == c).count();
        CONSOLES.iter().map(|c| (c, games(c.id))).filter(|(c, n)| *n > 0 && self.ready(c.id).is_none()).collect()
    }

    /// Takes in an emulator EmuHub has just installed in a folder of its own:
    /// it opens the games of its consoles that nothing else can.
    pub fn add_package(&mut self, p: &Package, folder: &Path, program: PathBuf) -> Result<()> {
        let (Some(profile), Some(build)) = (catalog::profile(&p.id), p.here()) else { return Ok(()) };
        let (target, ours) = (Target::Program(program), |e: &Emulator| matches!(&e.target, Target::Program(p) if p.starts_with(folder)));
        let open: Vec<&String> = build.consoles.iter().filter(|c| self.ready(c).is_none()).collect();
        let id = match self.data.emulators.iter_mut().find(|e| ours(e)) {
            // An update. The rest is as the user left it.
            Some(e) => {
                e.target = target;
                e.env.extend(build.env.clone());
                e.id.clone()
            }
            None => {
                let e = Emulator { consoles: build.consoles.clone(), env: build.env.clone(), ..Emulator::from_profile(profile, target) };
                let id = unique_id(&e.profile, &self.data.emulators);
                self.data.emulators.push(Emulator { id: id.clone(), ..e });
                id
            }
        };
        for c in open {
            self.data.consoles.entry(c.clone()).or_default().emulator = Some(id.clone());
        }
        self.save()
    }

    /// Adds an emulator and returns its id.
    pub fn add_emulator(&mut self, mut e: Emulator) -> Result<String> {
        e.id = unique_id(&e.profile, &self.data.emulators);
        let id = e.id.clone();
        self.data.emulators.push(e);
        self.save()?;
        Ok(id)
    }

    /// Saves changes to an emulator.
    pub fn set_emulator(&mut self, e: Emulator) -> Result<()> {
        let slot = self.data.emulators.iter_mut().find(|x| x.id == e.id).context("ese emulador ya no está")?;
        *slot = e;
        self.save()
    }

    /// Forgets an emulator. Nothing of it is deleted from the disk.
    pub fn remove_emulator(&mut self, id: &str) -> Result<()> {
        self.data.emulators.retain(|e| e.id != id);
        for c in self.data.consoles.values_mut().filter(|c| c.emulator.as_deref() == Some(id)) {
            c.emulator = None;
        }
        for g in self.data.games.iter_mut().filter(|g| g.emulator.as_deref() == Some(id)) {
            g.emulator = None;
        }
        self.save()
    }
}

pub(crate) fn unique_id(profile: &str, taken: &[Emulator]) -> String {
    let base = if profile.is_empty() { crate::catalog::CUSTOM } else { profile };
    let mut id = base.to_string();
    let mut n = 2;
    while taken.iter().any(|e| e.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{Target, catalog, launch::{self, Refusal}};

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open_in(d.path()).unwrap();
        (d, s)
    }

    fn emu(profile: &str) -> Emulator {
        Emulator::from_profile(catalog::profile(profile).unwrap(), Target::Program("true".into()))
    }

    #[test]
    fn chooses_the_emulator() {
        let (d, mut s) = store();
        let g = Game { id: "g".into(), console: "snes".into(), ..Game::default() };
        assert!(s.emulator_for(&g).is_none());
        let a = s.add_emulator(emu("snes9x")).unwrap();
        let b = s.add_emulator(emu("bsnes")).unwrap();
        let c = s.add_emulator(emu("bsnes")).unwrap();
        assert_eq!((a.as_str(), b.as_str(), c.as_str()), ("snes9x", "bsnes", "bsnes-2"));
        assert_eq!(s.emulator_for(&g).unwrap().id, a);
        s.set_console("snes", ConsoleConfig { emulator: Some(b.clone()), rom_dirs: vec![] }).unwrap();
        assert_eq!(s.emulator_for(&g).unwrap().id, b);
        let own = Game { emulator: Some(c.clone()), ..g.clone() };
        assert_eq!(s.emulator_for(&own).unwrap().id, c);
        // Removing one falls back to the rest, also after reopening.
        s.remove_emulator(&b).unwrap();
        let s = Store::open_in(d.path()).unwrap();
        assert_eq!(s.emulator_for(&g).unwrap().id, a);
        assert_eq!(s.emulators().len(), 2);
    }

    #[test]
    fn installed_packages_fill_the_gaps() {
        let (d, mut s) = store();
        let list = crate::packages::List::load();
        let (Some(mesen), Some(pcsx2)) = (list.get("mesen").filter(|p| p.here().is_some()), list.get("pcsx2")) else { return };
        let exe = |name: &str| {
            let p = d.path().join("p").join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "").unwrap();
            std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            p
        };
        let g = |c: &str| Game { id: c.into(), console: c.into(), ..Game::default() };
        s.replace_all([("nes", vec![g("nes")]), ("snes", vec![g("snes")]), ("gc", vec![g("gc")])].into()).unwrap();
        let mine = s.add_emulator(emu("bsnes")).unwrap();
        let without = |s: &Store| s.without_emulator().iter().map(|(c, n)| (c.id, *n)).collect::<Vec<_>>();
        assert_eq!(without(&s), [("nes", 1), ("gc", 1)]);
        s.add_package(mesen, &d.path().join("p/mesen"), exe("mesen/1/Mesen")).unwrap();
        // The one the user had stays.
        assert_eq!((s.console_emulator("nes").unwrap().profile.as_str(), s.console_emulator("snes").unwrap().id.as_str()), ("mesen", mine.as_str()));
        assert_eq!(without(&s), [("gc", 1)]);
        // Again is an update; one that stopped working is replaced.
        s.add_package(mesen, &d.path().join("p/mesen"), exe("mesen/2/Mesen")).unwrap();
        s.add_emulator(Emulator { target: Target::Program("/no/hay".into()), ..emu("pcsx2") }).unwrap();
        s.add_package(pcsx2, &d.path().join("p/pcsx2"), exe("pcsx2/run")).unwrap();
        assert_eq!((s.emulators().len(), s.ready("ps2").unwrap().id.as_str()), (4, "pcsx2-2"));
    }

    #[test]
    fn folders_do_not_overlap() {
        let (_d, mut s) = store();
        for f in ["/a/b", "/a/c", "/a", "/a/d", "/z"] {
            s.add_folder(f.into()).unwrap();
        }
        assert_eq!(s.folders(), [PathBuf::from("/a"), "/z".into()]);
        s.say_console("/a/x.iso".into(), "ps2").unwrap();
        s.remove_folder(Path::new("/a")).unwrap();
        assert!(s.folders().len() == 1 && s.scan_plan().said.is_empty());
    }

    #[test]
    fn rescans_keep_user_data() {
        let (d, mut s) = store();
        let g = |id: &str| Game { id: id.into(), console: "snes".into(), title: id.into(), ..Game::default() };
        s.replace_all([("snes", vec![g("a"), g("b")]), ("n64", vec![Game { console: "n64".into(), ..g("c") }])].into()).unwrap();
        let cover = d.path().join("covers/a.png");
        std::fs::write(&cover, "x").unwrap();
        s.update_game("a", |g| (g.favorite, g.play_seconds, g.cover) = (true, 60, Some(cover.clone()))).unwrap();
        s.replace_all([("snes", vec![Game { cover: Some("/other.png".into()), ..g("a") }])].into()).unwrap();
        let games = s.games();
        assert_eq!(games.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert!(games[0].favorite && games[0].play_seconds == 60 && games[0].cover.as_ref() == Some(&cover));
    }

    #[test]
    fn launching_explains_what_is_missing() {
        let (d, mut s) = store();
        let rom = d.path().join("a b.iso");
        std::fs::write(&rom, "").unwrap();
        let g = Game { id: "g".into(), console: "gc".into(), path: rom.clone(), ..Game::default() };
        let go = |s: &Store| launch::prepare_game(&g, s.emulator_for(&g), |_| {});
        assert!(matches!(go(&s), Err(Refusal::Setup { console, .. }) if console == "gc"));
        let id = s.add_emulator(emu("dolphin")).unwrap();
        let cmd = go(&s).unwrap();
        assert_eq!(cmd.args.last().unwrap(), &rom.to_string_lossy());
        let mut e = s.emulator(&id).unwrap().clone();
        e.target = Target::Program("/no/hay".into());
        s.set_emulator(e).unwrap();
        assert!(go(&s).unwrap_err().to_string().contains("/no/hay"));
    }

    #[test]
    fn bios_is_copied_or_asked_for() {
        let (d, mut s) = store();
        let rom = d.path().join("a.cue");
        std::fs::write(&rom, "").unwrap();
        let g = Game { console: "ps1".into(), path: rom, ..Game::default() };
        let mut e = emu("duckstation");
        e.data_dir = Some(d.path().join("duck"));
        let id = s.add_emulator(e).unwrap();
        let st = |s: &Store| launch::requirements("ps1", s.emulator(&id)).remove(0).1;
        // Its own copy counts, wherever it came from.
        if !st(&s).ok {
            assert!(st(&s).blocks);
            assert!(matches!(launch::prepare_game(&g, s.emulator(&id), |_| {}), Err(Refusal::Setup { .. })));
        }
        requirements::write_sized(&d.path().join("duck/bios/x.bin"), 512 << 10, &[(0, b"Sony Computer Entertainment Inc")]);
        assert!(st(&s).ok);
        assert!(launch::prepare_game(&g, s.emulator(&id), |_| {}).is_ok());
        // With an emulator EmuHub does not know, it only warns.
        assert!(!launch::requirements("ps1", Some(&Emulator::custom("x")))[0].1.blocks);
    }
}

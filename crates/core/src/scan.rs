//! Finding games in the user's folders.

use crate::{consoles::{CONSOLES, Console, console}, identify::{Is, identify}, requirements, sfo, store::Game};
use regex::Regex;
use sha1::{Digest, Sha1};
use std::{collections::{BTreeMap, HashSet}, path::{Path, PathBuf}, sync::LazyLock};
use walkdir::WalkDir;

const MAX_DEPTH: usize = 7;
const IMAGES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
/// Folder names that hold BIOS or firmware files, never games.
const SYSTEM_DIRS: [&str; 3] = ["bios", "firmware", "system"];

/// What the user says of a file that is not of any console.
pub const NOT_A_GAME: &str = "";
/// Where to give up: the user may have chosen a whole disk.
const MOST_FILES: usize = 200_000;

/// Where to look for games.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The folders of each console.
    pub consoles: Vec<(&'static Console, Vec<PathBuf>)>,
    /// Folders with games of any of them.
    pub folders: Vec<PathBuf>,
    /// What the user said some files there are.
    pub said: BTreeMap<PathBuf, String>,
}

/// What there was.
#[derive(Debug, Default)]
pub struct Found {
    pub games: BTreeMap<&'static str, Vec<Game>>,
    /// Discs there is no telling the console of.
    pub unknown: Vec<PathBuf>,
}

/// `(…)` and `[…]` tags of No-Intro and Redump names.
pub(crate) static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[][^)\]]*[)\]]").unwrap());

/// A game's id. It depends only on the console and the path, so favourites
/// and play time survive a rescan.
pub fn game_id(console: &str, path: &str) -> String {
    let h = Sha1::new().chain_update(console).chain_update([0]).chain_update(path).finalize();
    hex::encode(&h[..8])
}

/// Turns "Super Mario World (USA) [!]" into "Super Mario World".
pub fn clean_title(name: &str) -> String {
    let t = TAGS.replace_all(name, "").replace('_', " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { name.to_string() } else { t }
}

fn lower_ext(p: &Path) -> String {
    p.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// Looks in every folder.
pub fn all(plan: &Plan) -> Found {
    let mut found = Found::default();
    for (c, dirs) in &plan.consoles {
        found.games.insert(c.id, scan(c, dirs));
    }
    let own: Vec<&PathBuf> = plan.consoles.iter().flat_map(|c| &c.1).collect();
    for root in &plan.folders {
        let mut unknown = vec![];
        let whose = |path: &Path| {
            if own.iter().any(|d| path.starts_with(d)) {
                return None;
            }
            match plan.said.get(path) {
                Some(id) => console(id),
                None => match identify(root, path) {
                    Is::Game(id) => console(id),
                    Is::Unknown => {
                        unknown.push(path.to_path_buf());
                        None
                    }
                    Is::No => None,
                },
            }
        };
        // Only PlayStation 3 keeps its games as folders.
        let folders = CONSOLES.iter().find(|c| c.folder_games);
        walk(root, folders, whose, |c, g| {
            let games = found.games.entry(c.id).or_default();
            if !games.iter().any(|x| x.path == g.path) {
                games.push(g);
            }
        });
        found.unknown.append(&mut unknown);
    }
    found
}

/// Walks a console's folders and returns the games found.
pub fn scan(c: &'static Console, dirs: &[PathBuf]) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    let mut seen = HashSet::new();
    for root in dirs {
        let whose = |path: &Path| c.extensions.contains(&lower_ext(path).as_str()).then_some(c);
        walk(root, c.folder_games.then_some(c), whose, |_, g| {
            if seen.insert(g.path.clone()) {
                games.push(g);
            }
        });
    }
    games
}

/// Walks a folder and gives each game in it. `whose` tells the console of a
/// file, and `folders` is the one whose games may be folders.
fn walk(root: &Path, folders: Option<&'static Console>, mut whose: impl FnMut(&Path) -> Option<&'static Console>, mut add: impl FnMut(&'static Console, Game)) {
    let mut add = |c: &'static Console, g: Game| {
        let id = game_id(c.id, &g.path.to_string_lossy());
        add(c, Game { id, console: c.id.into(), ..g });
    };
    let root: PathBuf = root.components().collect();
    let mut skip: HashSet<PathBuf> = HashSet::new();
    let mut entries = WalkDir::new(&root).max_depth(MAX_DEPTH).sort_by_file_name().into_iter();
    for _ in 0..MOST_FILES {
        let Some(entry) = entries.next() else { break };
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        // Links to files count as games; links to folders are not followed.
        if entry.file_type().is_dir() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if entry.depth() > 0 && (name.starts_with('.') || SYSTEM_DIRS.contains(&name.as_str())) {
                entries.skip_current_dir();
            } else if let Some((c, g)) = folders.and_then(|c| Some((c, folder_game(path)?))) {
                add(c, g);
                entries.skip_current_dir();
            } else {
                mark_referenced(path, &mut skip);
            }
            continue;
        }
        if skip.contains(path) || path.is_dir() {
            continue;
        }
        let Some(c) = whose(path) else { continue };
        if lower_ext(path) == "bin" && requirements::is_bios(path) {
            continue;
        }
        let base = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        add(c, Game {
            title: clean_title(&base),
            cover: sibling_image(&root, path, &base),
            file_name: base,
            path: path.to_path_buf(),
            ..Game::default()
        });
    }
}

/// The file a line of a `.cue` or an `.m3u` names.
pub(crate) fn reference<'a>(line: &'a str, ext: &str) -> Option<&'a str> {
    let line = line.trim();
    if ext == "m3u" {
        (!line.is_empty() && !line.starts_with('#')).then_some(line)
    } else if line.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("FILE ")) {
        line.split_once('"').and_then(|(_, r)| r.rsplit_once('"')).map(|(name, _)| name)
    } else {
        None
    }
}

/// Records the tracks listed in the .cue/.gdi sheets and the discs listed in
/// the .m3u playlists of a folder so they are not added twice. A loose .bin
/// is skipped whenever its folder has any sheet.
fn mark_referenced(dir: &Path, skip: &mut HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    let mut sheets = false;
    for f in &files {
        let ext = lower_ext(f);
        sheets |= ext == "cue" || ext == "gdi";
        if ext != "cue" && ext != "m3u" {
            continue;
        }
        let Ok(text) = std::fs::read(f) else { continue };
        for r in String::from_utf8_lossy(&text).lines().filter_map(|l| reference(l, &ext)) {
            skip.insert(dir.join(r));
        }
    }
    if sheets {
        skip.extend(files.into_iter().filter(|f| lower_ext(f) == "bin"));
    }
}

fn sibling_image(root: &Path, rom: &Path, base: &str) -> Option<PathBuf> {
    let dir = rom.parent()?;
    [dir.to_path_buf(), dir.join("covers"), root.join("covers"), root.join("boxart")]
        .iter()
        .flat_map(|d| IMAGES.iter().map(move |e| d.join(format!("{base}.{e}"))))
        .find(|p| p.is_file())
}

/// Recognises an extracted PS3 disc (`GAME/PS3_GAME/…`) or an installed game
/// (`BLUS12345/USRDIR/EBOOT.BIN`). Updates and DLC are ignored.
fn folder_game(dir: &Path) -> Option<Game> {
    let disc = dir.join("PS3_GAME");
    let content = if disc.join("PARAM.SFO").is_file() { disc } else { dir.to_path_buf() };
    let eboot = content.join("USRDIR").join("EBOOT.BIN");
    if !eboot.is_file() {
        return None;
    }
    let sfo = sfo::read(&content.join("PARAM.SFO")).ok()?;
    let get = |k: &str| sfo.get(k).map_or("", String::as_str);
    if ["GD", "AT", "2D", "CB", "SD", "AP", "AM", "AV", "WT"].contains(&get("CATEGORY")) {
        return None;
    }
    let mut title = get("TITLE").split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        title = dir.file_name()?.to_string_lossy().into_owned();
    }
    let image = |name: &str| Some(content.join(name)).filter(|p| p.is_file());
    Some(Game {
        file_name: title.clone(),
        title,
        path: eboot,
        serial: get("TITLE_ID").to_string(),
        cover: image("ICON0.PNG"),
        ..Game::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{console, requirements::write_sized};

    fn touch(p: PathBuf, content: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    #[test]
    fn titles() {
        for (i, want) in [
            ("Super Mario World (USA) [!]", "Super Mario World"),
            ("Final Fantasy VII (USA) (Disc 1)", "Final Fantasy VII"),
            ("Legend_of_Zelda", "Legend of Zelda"),
            ("(Prototype)", "(Prototype)"),
        ] {
            assert_eq!(clean_title(i), want);
        }
    }

    /// The id older versions gave this path: `printf 'snes\0/r/a.sfc' | sha1sum`.
    #[test]
    fn ids_do_not_change() {
        assert_eq!(game_id("snes", "/r/a.sfc"), "b670051c292923d3");
    }

    #[test]
    fn ps1_skips_tracks() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        touch(r.join("FF7/FF VII (Disc 1).cue"), b"FILE \"FF VII (Disc 1).bin\" BINARY");
        touch(r.join("FF7/FF VII (Disc 1).bin"), b"");
        touch(r.join("Crash Bandicoot (USA).chd"), b"");
        touch(r.join("Crash Bandicoot (USA).png"), b"");
        touch(r.join("multi/MGS.m3u"), b"#x\nMGS (Disc 1).chd\nMGS (Disc 2).chd\n");
        touch(r.join("multi/MGS (Disc 1).chd"), b"");
        touch(r.join("multi/MGS (Disc 2).chd"), b"");
        touch(r.join("notes.txt"), b"");
        let mut games = scan(console("ps1").unwrap(), &[r.to_path_buf()]);
        games.sort_by(|a, b| a.title.cmp(&b.title));
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Crash Bandicoot", "FF VII", "MGS"]);
        assert!(games[0].cover.is_some());
    }

    #[test]
    fn ps3_folders() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        let sfo = |cat| sfo::build(&[("TITLE", "Demon's Souls"), ("TITLE_ID", "BLUS30443"), ("CATEGORY", cat)]);
        touch(r.join("Demon's Souls/PS3_GAME/PARAM.SFO"), &sfo("DG"));
        touch(r.join("Demon's Souls/PS3_GAME/USRDIR/EBOOT.BIN"), b"");
        touch(r.join("Demon's Souls/PS3_GAME/ICON0.PNG"), b"");
        touch(r.join("BLUS30443/PARAM.SFO"), &sfo("GD"));
        touch(r.join("BLUS30443/USRDIR/EBOOT.BIN"), b"");
        let games = scan(console("ps3").unwrap(), &[r.to_path_buf()]);
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].title.as_str(), games[0].serial.as_str()), ("Demon's Souls", "BLUS30443"));
        assert!(games[0].cover.is_some());
    }

    #[test]
    fn one_folder_with_everything() {
        use crate::identify::tests::iso;
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        touch(r.join("Mario.sfc"), b"");
        touch(r.join("discos/Final (USA).iso"), &iso("PLAYSTATION", "BOOT2 = x"));
        touch(r.join("discos/Crash.cue"), b"FILE \"Crash.bin\" BINARY");
        touch(r.join("discos/Crash.bin"), &iso("PLAYSTATION", "BOOT = x"));
        touch(r.join("discos/Raro.chd"), b"");
        touch(r.join("discos/Otro.chd"), b"");
        touch(r.join("discos/Nada.chd"), b"");
        touch(r.join("propia/Zelda.chd"), b"");
        touch(r.join("notas.zip"), b"");
        write_sized(&r.join("scph5501.bin"), 512 << 10, &[(0x108, b"Sony Computer Entertainment Inc.")]);
        let plan = Plan {
            consoles: vec![(console("dc").unwrap(), vec![r.join("propia")])],
            folders: vec![r.to_path_buf()],
            said: [(r.join("discos/Otro.chd"), "psp".to_string()), (r.join("discos/Nada.chd"), NOT_A_GAME.to_string())].into(),
        };
        let found = all(&plan);
        let titles: Vec<(&str, Vec<&str>)> = found.games.iter().map(|(c, g)| (*c, g.iter().map(|g| g.title.as_str()).collect())).collect();
        assert_eq!(titles, [("dc", vec!["Zelda"]), ("ps1", vec!["Crash"]), ("ps2", vec!["Final"]), ("psp", vec!["Otro"]), ("snes", vec!["Mario"])]);
        assert_eq!(found.unknown, [r.join("discos/Raro.chd")]);
        assert_eq!(found.games["snes"][0].id, game_id("snes", &r.join("Mario.sfc").to_string_lossy()));
    }

    #[test]
    fn skips_bios() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        let sony: &[(usize, &[u8])] = &[(0x108, b"Sony Computer Entertainment Inc.")];
        write_sized(&r.join("BIOS/SCPH1001.BIN"), 512 << 10, sony);
        write_sized(&r.join("firmware/bad.bin"), 1024, &[]);
        write_sized(&r.join("system/bad.bin"), 1024, &[]);
        write_sized(&r.join("scph5501.bin"), 512 << 10, sony);
        write_sized(&r.join("game/Game.bin"), 1024, &[]);
        let games = scan(console("ps1").unwrap(), &[r.to_path_buf()]);
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Game"]);
    }
}

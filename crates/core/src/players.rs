//! How many can play a game at once.
//!
//! No file says it for every game, so it is worked out from what there is: a
//! table for the older consoles, DuckStation's own list for PlayStation and,
//! for the rest, how many gamepads the console takes. The user has the last
//! word, game by game.

use crate::{consoles::console, emulator::Emulator, prepare, scan::TAGS, store::Game};
use std::{collections::HashMap, sync::LazyLock};

/// The most players EmuHub deals with: the gamepads Windows gives games.
pub const MOST: usize = 4;

/// How many may play a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Players {
    /// As far as it is known, unless the user said otherwise.
    pub usual: usize,
    /// As many as the user can ask for.
    pub top: usize,
}

/// How many may play a game with an emulator.
pub fn players(g: &Game, e: Option<&Emulator>) -> Players {
    // Without extra hardware, such as a multitap.
    let bare = console(&g.console).map_or(2, |c| c.max_players as usize);
    let top = if bare > 1 { MOST } else { 1 };
    let known = in_table(g).or_else(|| (g.console == "ps1").then(|| in_duckstation(g, e?)).flatten());
    let able = if e.is_some_and(|e| prepare::multitap(e, &g.console)) { top } else { bare };
    Players { usual: known.unwrap_or(bare).min(able).clamp(1, top), top }
}

/// By console and [`key`].
static TABLE: LazyLock<HashMap<(&str, &str), usize>> = LazyLock::new(|| {
    let (mut console, mut n) = ("", 0);
    let mut table = HashMap::new();
    for l in include_str!("../data/players.txt").lines().filter(|l| !l.starts_with('#')) {
        match l.strip_prefix('[').and_then(|l| l.strip_suffix(']')).and_then(|l| l.split_once(' ')) {
            Some((c, most)) => (console, n) = (c, most.parse().unwrap_or(1)),
            None => drop(table.insert((console, l), n)),
        }
    }
    table
});

fn in_table(g: &Game) -> Option<usize> {
    [&g.file_name, &g.title].into_iter().find_map(|t| TABLE.get(&(g.console.as_str(), key(t).as_str())).copied())
}

/// What a game is called, down to what everybody writes alike.
fn key(title: &str) -> String {
    let t = TAGS.replace_all(title, "").to_lowercase();
    let mut t = t.trim();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = t.strip_prefix(article) {
            t = rest;
            break;
        }
    }
    let mut out = t.to_string();
    for article in [", the", ", an", ", a"] {
        if let Some(i) = out.find(article).filter(|i| !out[i + article.len()..].starts_with(char::is_alphanumeric)) {
            out.replace_range(i..i + article.len(), "");
            break;
        }
    }
    out.chars().filter_map(letter).collect()
}

/// A letter or number without its accent.
fn letter(c: char) -> Option<char> {
    Some(match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ī' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ū' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        c if c.is_ascii_alphanumeric() => c,
        _ => return None,
    })
}

/// Looks a game up in the list DuckStation brings, where it can be read.
fn in_duckstation(g: &Game, e: &Emulator) -> Option<usize> {
    let root = e.root();
    let list = (e.profile == "duckstation" && !root.as_os_str().is_empty()).then(|| root.join("resources").join("gamedb.yaml"))?;
    in_list(&std::fs::read_to_string(list).ok()?, &[&g.file_name, &g.title])
}

/// `names` in order of preference. The list is large and regular: its games
/// start at the edge, with what is said of each one below.
fn in_list(list: &str, names: &[&str]) -> Option<usize> {
    let names: Vec<String> = names.iter().map(|n| key(n)).filter(|n| !n.is_empty()).collect();
    let mut found: Vec<Option<usize>> = vec![None; names.len()];
    let (mut at, mut most) = (None, None);
    for l in list.lines() {
        if !l.starts_with(' ') {
            (at, most) = (None, None);
            continue;
        }
        let Some((k, v)) = l.trim().split_once(": ") else { continue };
        match k {
            "name" | "saveName" if at.is_none() => {
                let k = key(v.trim_matches('"'));
                at = names.iter().position(|n| *n == k);
            }
            "maxPlayers" => most = v.parse::<usize>().ok(),
            // Without one, more than two take turns or link two consoles.
            "multitap" => {
                if let (Some(i), Some(n)) = (at, most) {
                    found[i].get_or_insert(if v == "true" { n } else { n.min(2) });
                }
            }
            _ => {}
        }
    }
    found.into_iter().flatten().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Target, catalog};

    fn game(console: &str, name: &str) -> Game {
        Game { console: console.into(), file_name: name.into(), title: crate::scan::clean_title(name), ..Default::default() }
    }

    fn usual(console: &str, name: &str) -> usize {
        players(&game(console, name), None).usual
    }

    #[test]
    fn keys() {
        assert_eq!(key("Legend of Zelda, The - A Link to the Past (USA)"), "legendofzeldaalinktothepast");
        assert_eq!(key("The Legend of Zelda: A Link to the Past"), "legendofzeldaalinktothepast");
        assert_eq!(key("Pokémon Stadium 2 (Europe) [!]"), "pokemonstadium2");
        assert_eq!(key("Another World"), "anotherworld");
        assert_eq!(key("Best, Theme Park"), "bestthemepark");
    }

    #[test]
    fn from_the_table() {
        assert!(TABLE.len() > 5000 && TABLE.values().all(|n| (1..=8).contains(n)));
        assert_eq!(usual("nes", "Super Mario Bros. (World)"), 2);
        assert_eq!(usual("snes", "Legend of Zelda, The - A Link to the Past (USA)"), 1);
        assert_eq!(usual("n64", "Mario Kart 64 (Europe)"), 4);
        assert_eq!(usual("n64", "Super Mario 64 (USA)"), 1);
    }

    #[test]
    fn as_many_as_console_and_emulator_take() {
        // Five with a multitap; without one, two.
        assert_eq!(usual("snes", "Super Bomberman 3 (Europe)"), 2);
        let mut e = Emulator::from_profile(catalog::profile("retroarch").unwrap(), Target::Program("sh".into()));
        e.cores.insert("snes".into(), "/x/snes9x_libretro.so".into());
        assert_eq!(players(&game("snes", "Super Bomberman 3 (Europe)"), Some(&e)), Players { usual: 4, top: 4 });
        e.cores.insert("snes".into(), "/x/bsnes_libretro.so".into());
        assert_eq!(players(&game("snes", "Super Bomberman 3 (Europe)"), Some(&e)).usual, 2);
        assert_eq!(players(&game("gba", "x"), None), Players { usual: 1, top: 1 });
        assert_eq!(players(&game("wii", "x"), None), Players { usual: 4, top: 4 });
        assert_eq!(players(&game("ps2", "x"), None), Players { usual: 2, top: 4 });
    }

    #[test]
    fn from_duckstations_list() {
        let list = "SCES-1:\n  name: \"Crash Bash (Europe)\"\n  metadata:\n    maxPlayers: 4\n    vibration: true\n    multitap: true\n\
                    SCES-2:\n  name: \"Bust A Groove (USA)\"\n  metadata:\n    maxPlayers: 4\n    multitap: false\nSCES-3:\n  name: \"Demo\"\n";
        assert_eq!(in_list(list, &["Crash Bash (USA)", "x"]), Some(4));
        assert_eq!(in_list(list, &["x", "Bust A Groove"]), Some(2));
        assert_eq!((in_list(list, &["Demo"]), in_list(list, &["Otro"])), (None, None));
    }
}

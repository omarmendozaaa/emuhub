//! Box art from the libretro thumbnail server.

use crate::{consoles::Console, download, scan::TAGS, store::Game};
use anyhow::{Context, Result, bail};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use regex::Regex;
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, LazyLock}};

const SERVER: &str = "https://thumbnails.libretro.com";
const MAX_IMAGE: u64 = 20 << 20;
const MAX_INDEX: u64 = 16 << 20;
const PATH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\[[^\]]*\]").unwrap());
static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="([^"?/]+)\.png""#).unwrap());
static NON_RETAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\((demo|beta|proto|prototype|sample|unl|pirate|aftermarket)[^)]*\)").unwrap());

/// Downloads box art. It remembers each console's list of boxes, so one
/// fetcher should serve a whole run.
pub struct Fetcher {
    base: String,
    indexes: HashMap<&'static str, Arc<Vec<String>>>,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new(SERVER)
    }
}

impl Fetcher {
    /// Uses another server, for tests.
    pub fn new(base: &str) -> Self {
        Self { base: base.trim_end_matches('/').to_string(), indexes: HashMap::new() }
    }

    fn url(&self, db: &str, name: &str) -> String {
        format!("{}/{}/Named_Boxarts/{}", self.base, utf8_percent_encode(db, PATH), utf8_percent_encode(name, PATH))
    }

    /// Finds the game's box and saves it under `dir`.
    pub fn fetch(&mut self, c: &Console, g: &Game, dir: &Path) -> Result<PathBuf> {
        let mut names = vec![g.file_name.clone()];
        names.push(BRACKETS.replace_all(&g.file_name, "").trim().to_string());
        names.push(g.title.clone());
        names.dedup();
        let dst = dir.join(c.id).join(format!("{}.png", g.id));
        for db in c.thumbnails {
            for n in &names {
                if self.save(db, &thumb_name(n), &dst).is_ok() {
                    return Ok(dst);
                }
            }
        }
        // Most ROMs are not named exactly like their box, which usually
        // carries a region: "Bloody Roar II" is "Bloody Roar II (USA)".
        for db in c.thumbnails {
            if let Some(name) = best(&self.index(db)?, &g.title) {
                self.save(db, name, &dst)?;
                return Ok(dst);
            }
        }
        bail!("no hay portada para {}", g.title)
    }

    fn save(&self, db: &str, name: &str, dst: &Path) -> Result<()> {
        let img = download::get(&self.url(db, &format!("{name}.png")), MAX_IMAGE)?;
        if !img.starts_with(b"\x89PNG") {
            bail!("la respuesta no es una imagen");
        }
        std::fs::create_dir_all(dst.parent().context("sin carpeta")?)?;
        Ok(crate::paths::write_atomic(dst, &img)?)
    }

    fn index(&mut self, db: &'static str) -> Result<Arc<Vec<String>>> {
        if let Some(i) = self.indexes.get(db) {
            return Ok(i.clone());
        }
        let body = download::get(&self.url(db, ""), MAX_INDEX).context("índice de portadas no disponible")?;
        let list = HREF
            .captures_iter(&String::from_utf8_lossy(&body))
            .map(|m| percent_decode_str(&m[1]).decode_utf8_lossy().replace("&amp;", "&"))
            .collect();
        Ok(self.indexes.entry(db).or_insert(Arc::new(list)).clone())
    }
}

/// The libretro-thumbnails file naming rules.
fn thumb_name(s: &str) -> String {
    s.replace(['&', '*', '/', ':', '`', '<', '>', '?', '\\', '|', '"'], "_")
}

/// Reduces a title to what must match: case, punctuation and tags such as
/// the region do not count, and neither does the article, which box names
/// move to the end ("Legend of Zelda, The").
fn title_key(s: &str) -> String {
    let s = TAGS.replace_all(s, "").to_lowercase();
    let s = s.strip_prefix("the ").unwrap_or(&s).replace(", the", "");
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Picks the retail box for a title, preferring the most common regions.
/// Only exact titles count: no cover is better than another game's.
fn best<'a>(index: &'a [String], title: &str) -> Option<&'a str> {
    let key = title_key(title);
    if key.is_empty() {
        return None;
    }
    let rank = |n: &str| ["USA", "World", "Europe", "Japan"].iter().position(|r| n.contains(r)).unwrap_or(4);
    index
        .iter()
        .filter(|n| title_key(n) == key && !NON_RETAIL.is_match(n))
        .min_by_key(|n| (rank(n), n.len(), n.as_str()))
        .map(String::as_str)
}

/// Copies an image the user chose into the data folder, so it survives the
/// original being moved.
pub fn copy_custom(src: &Path, dir: &Path, g: &Game) -> Result<PathBuf> {
    let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let dst = dir.join(&g.console).join(format!("{}-custom.{ext}", g.id));
    std::fs::create_dir_all(dst.parent().context("sin carpeta")?)?;
    std::fs::copy(src, &dst)?;
    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{console, download::tests::serve};

    #[test]
    fn best_box() {
        let index: Vec<String> = [
            "Bloody Roar (USA)", "Bloody Roar 2 - Bringer of the New Age (Europe)", "Bloody Roar II (Beta)",
            "Bloody Roar II (Japan)", "Bloody Roar II (USA) (Rev 1)", "Bloody Roar II (USA)",
            "Legend of Zelda, The - A Link to the Past (USA)", "Tomb Raider (Demo) (USA)",
        ].map(String::from).to_vec();
        for (title, want) in [
            ("Bloody Roar II", Some("Bloody Roar II (USA)")),
            ("bloody roar ii", Some("Bloody Roar II (USA)")),
            ("The Legend of Zelda - A Link to the Past", Some("Legend of Zelda, The - A Link to the Past (USA)")),
            ("Bloody Roar 3", None), ("Tomb Raider", None), ("Bloody", None), ("", None),
        ] {
            assert_eq!(best(&index, title), want, "{title}");
        }
    }

    #[test]
    fn finds_the_region_in_the_index() {
        let base = serve(|path, _| match path {
            "/Sony%20-%20PlayStation/Named_Boxarts/" => (200, br#"<a href="Tekken%203%20%28USA%29.png">"#.to_vec()),
            "/Sony%20-%20PlayStation/Named_Boxarts/Tekken%203%20%28USA%29.png" => (200, b"\x89PNGdata".to_vec()),
            _ => (404, vec![]),
        });
        let d = tempfile::tempdir().unwrap();
        let g = Game { id: "x".into(), console: "ps1".into(), title: "Tekken 3".into(), file_name: "Tekken 3".into(), ..Game::default() };
        let p = Fetcher::new(&base).fetch(console("ps1").unwrap(), &g, d.path()).unwrap();
        assert_eq!(std::fs::read(p).unwrap(), b"\x89PNGdata");
    }
}

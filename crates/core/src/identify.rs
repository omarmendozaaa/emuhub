//! Telling which console a file is of, when it is in a folder with games of
//! several.
//!
//! Most extensions belong to one console only. Discs do not: an `.iso` may
//! be of six. Those are told apart by what is written in them, then by the
//! name of a folder they are in.

use crate::{consoles::{CONSOLES, Console, console}, sfo};
use flate2::read::DeflateDecoder;
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};

/// What a file turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Is {
    /// A game of the console with this id.
    Game(&'static str),
    /// A disc, but there is no telling of what: only the user knows.
    Unknown,
    No,
}

/// Extensions so common outside of games that they mean nothing alone.
const COMMON: [&str; 12] = ["bin", "zip", "7z", "gz", "md", "elf", "img", "wad", "iso", "bs", "cue", "m3u"];

/// How a folder with a console's games may be called.
const FOLDERS: [(&str, &[&str]); 14] = [
    ("nes", &["nes", "famicom", "nintendoentertainmentsystem", "nintendones"]),
    ("snes", &["snes", "sfc", "supernintendo", "superfamicom", "supernes", "supernintendoentertainmentsystem"]),
    ("n64", &["n64", "nintendo64"]),
    ("gc", &["gc", "ngc", "gamecube", "nintendogamecube", "gcn"]),
    ("wii", &["wii", "nintendowii"]),
    ("gb", &["gb", "gbc", "gameboy", "gameboycolor", "nintendogameboy", "nintendogameboycolor"]),
    ("gba", &["gba", "gameboyadvance", "nintendogameboyadvance"]),
    ("nds", &["nds", "ds", "nintendods"]),
    ("ps1", &["ps1", "psx", "psone", "playstation", "playstation1", "sonyplaystation"]),
    ("ps2", &["ps2", "playstation2", "sonyplaystation2"]),
    ("ps3", &["ps3", "playstation3", "sonyplaystation3"]),
    ("psp", &["psp", "playstationportable", "sonyplaystationportable"]),
    ("md", &["md", "megadrive", "genesis", "segamegadrive", "segagenesis", "megadrivegenesis", "segamegadrivegenesis"]),
    ("dc", &["dc", "dreamcast", "segadreamcast"]),
];

/// The console a folder is named after.
fn named(folder: &str) -> Option<&'static Console> {
    let plain: String = folder.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    FOLDERS.iter().find(|(_, names)| names.contains(&plain.as_str())).and_then(|(id, _)| console(id))
}

fn takes(c: &Console, ext: &str) -> bool {
    c.extensions.contains(&ext)
}

/// The only console whose games end like this, unless other things do too.
fn only(ext: &str) -> Option<&'static str> {
    let mut all = CONSOLES.iter().filter(|c| takes(c, ext));
    let one = all.next()?;
    (all.next().is_none() && !COMMON.contains(&ext)).then_some(one.id)
}

/// Tells what a file under `root` is.
pub fn identify(root: &Path, path: &Path) -> Is {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if !CONSOLES.iter().any(|c| takes(c, &ext)) {
        return Is::No;
    }
    if let Some(id) = only(&ext) {
        return Is::Game(id);
    }
    let found = content(path, &ext, 0);
    if let Is::Game(id) = found && console(id).is_some_and(|c| takes(c, &ext)) {
        return found;
    }
    // The nearest folder with a console's name, the chosen one included.
    let folders = path.ancestors().skip(1).take_while(|a| a.starts_with(root));
    let hint = folders.filter_map(|a| named(&a.file_name()?.to_string_lossy())).next();
    match hint.filter(|c| takes(c, &ext)) {
        Some(c) => Is::Game(c.id),
        // Of a console that does not take this kind of file.
        None if matches!(found, Is::Game(_)) => Is::No,
        None => found,
    }
}

/// What a file is by what is in it.
fn content(path: &Path, ext: &str, depth: u8) -> Is {
    let read = match ext {
        "zip" => zipped(path),
        "7z" => seven(path),
        "cue" | "m3u" if depth < 3 => return sheet(path, ext, depth),
        "chd" => chd(path),
        "cso" | "ciso" => compressed(path),
        "rvz" | "wia" => at(path, 0x48, 4).map(|b| gc_or_wii(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) == 2)),
        "gcz" => at(path, 0, 8).map(|b| gc_or_wii(b[4] == 1)),
        "pbp" => pbp(path),
        "wad" => at(path, 4, 2).filter(|b| b == b"Is" || b == b"ib").map(|_| Is::Game("wii")),
        "md" => at(path, 0x100, 4).filter(|b| b == b"SEGA").map(|_| Is::Game("md")),
        "gz" => path.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().ends_with(".iso")).then_some(Is::Game("ps2")),
        "bin" | "img" | "iso" => disc(path),
        _ => None,
    };
    // A disc that says nothing may be of anything; the others are too common
    // to ask about.
    read.unwrap_or(if ["chd", "cso", "ciso", "rvz", "wia", "gcz", "pbp"].contains(&ext) { Is::Unknown } else { Is::No })
}

fn gc_or_wii(wii: bool) -> Is {
    Is::Game(if wii { "wii" } else { "gc" })
}

fn at(path: &Path, from: u64, n: usize) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    read_at(&mut f, from, n)
}

fn read_at(f: &mut File, from: u64, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; n];
    f.seek(SeekFrom::Start(from)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(b)
}

fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// The console of the one game that a list of names has.
fn inner(names: impl Iterator<Item = impl AsRef<str>>, container: &str) -> Option<Is> {
    let ids: Vec<&str> = names.filter_map(|n| only(&Path::new(n.as_ref()).extension()?.to_string_lossy().to_lowercase())).collect();
    let id = ids.into_iter().find(|id| console(id).is_some_and(|c| takes(c, container)))?;
    console(id).map(|c| Is::Game(c.id))
}

fn zipped(path: &Path) -> Option<Is> {
    let z = zip::ZipArchive::new(std::io::BufReader::new(File::open(path).ok()?)).ok()?;
    inner(z.file_names().flatten(), "zip")
}

fn seven(path: &Path) -> Option<Is> {
    let a = sevenz_rust2::Archive::open(path).ok()?;
    inner(a.files.iter().map(|f| f.name()), "7z")
}

/// The first file a `.cue` or `.m3u` names tells what it is.
fn sheet(path: &Path, ext: &str, depth: u8) -> Is {
    let Ok(text) = std::fs::read(path) else { return Is::No };
    let text = String::from_utf8_lossy(&text);
    let Some(first) = text.lines().find_map(|l| crate::scan::reference(l, ext)) else { return Is::No };
    let first = path.with_file_name(first);
    let inner = first.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    // Playlists of music are far more common.
    let Some(id) = only(&inner) else {
        return match content(&first, &inner, depth + 1) {
            Is::No if ext == "cue" && first.is_file() && inner == "bin" => Is::Unknown,
            is => is,
        };
    };
    Is::Game(id)
}

/// An image of a disc, whole or as raw sectors.
fn disc(path: &Path) -> Option<Is> {
    let mut f = File::open(path).ok()?;
    let head = read_at(&mut f, 0, 0x20)?;
    if head[0x1c..] == [0xc2, 0x33, 0x9f, 0x3d] {
        return Some(Is::Game("gc"));
    }
    if head[0x18..0x1c] == [0x5d, 0x1c, 0x9e, 0xa3] {
        return Some(Is::Game("wii"));
    }
    const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];
    // Raw sectors have a header before what they hold: the byte after the
    // address says which kind.
    let (sector, skip) = if head.starts_with(&SYNC) { (2352, if head[15] == 2 { 24 } else { 16 }) } else { (2048, 0) };
    let mut sector = |n: u64| read_at(&mut f, n * sector + skip, 2048);
    let first = sector(0)?;
    if has(&first[..64], b"SEGA SEGAKATANA") {
        return Some(Is::Game("dc"));
    }
    if first[0x100..0x104] == *b"SEGA" {
        return Some(Is::Game("md"));
    }
    if sector(1).is_some_and(|s| s.starts_with(b"PlayStation3")) {
        return Some(Is::Game("ps3"));
    }
    volume(&sector(16)?, &mut sector)
}

/// What the description of a volume (ISO 9660) says.
fn volume(pvd: &[u8], sector: &mut dyn FnMut(u64) -> Option<Vec<u8>>) -> Option<Is> {
    if pvd.get(1..6)? != b"CD001" {
        return None;
    }
    let system = pvd.get(8..40)?;
    if system.starts_with(b"PSP GAME") {
        return Some(Is::Game("psp"));
    }
    if !system.starts_with(b"PLAYSTATION") {
        return None;
    }
    // Both of the first two say PLAYSTATION; how they start is different.
    let boot = file_in_root(pvd, b"SYSTEM.CNF", sector);
    Some(Is::Game(if boot.is_some_and(|b| has(&b, b"BOOT2")) { "ps2" } else { "ps1" }))
}

/// The start of a file in the first folder of a volume.
fn file_in_root(pvd: &[u8], name: &[u8], sector: &mut dyn FnMut(u64) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let le = |b: &[u8], i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as u64);
    let (start, size) = (le(pvd, 156 + 2)?, le(pvd, 156 + 10)?);
    for n in 0..size.div_ceil(2048).min(16) {
        let (dir, mut i) = (sector(start + n)?, 0);
        while let Some(len) = dir.get(i).map(|l| *l as usize).filter(|l| *l > 33) {
            let entry = dir.get(i..i + len)?;
            let id = entry.get(33..33 + entry[32] as usize)?;
            if id.get(..name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name)) {
                return sector(le(entry, 2)?);
            }
            i += len;
        }
    }
    None
}

/// `CISO` is the mark of two formats: GameCube's, with the disc as it is
/// after a table, and that of PSP and PlayStation 2, with each sector
/// compressed.
fn compressed(path: &Path) -> Option<Is> {
    let mut f = File::open(path).ok()?;
    let h = read_at(&mut f, 0, 24).filter(|h| h.starts_with(b"CISO"))?;
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    if let Some(d) = read_at(&mut f, 0x8000, 0x20) {
        if d[0x1c..] == [0xc2, 0x33, 0x9f, 0x3d] {
            return Some(Is::Game("gc"));
        }
        if d[0x18..0x1c] == [0x5d, 0x1c, 0x9e, 0xa3] {
            return Some(Is::Game("wii"));
        }
    }
    let (block, align) = (u32_at(&h, 16) as u64, h[21]);
    if block == 0 || block > 1 << 20 || align > 16 {
        return None;
    }
    let mut sector = |n: u64| {
        let (i, inside) = (n * 2048 / block, (n * 2048 % block) as usize);
        let table = read_at(&mut f, 24 + i * 4, 8)?;
        let place = |x: u32| ((x & 0x7fff_ffff) as u64) << align;
        let (a, b) = (u32_at(&table, 0), u32_at(&table, 4));
        let raw = read_at(&mut f, place(a), place(b).checked_sub(place(a)).filter(|n| *n <= 2 * block)? as usize)?;
        let whole = if a >> 31 == 1 {
            raw
        } else {
            let mut out = vec![];
            DeflateDecoder::new(&raw[..]).take(block).read_to_end(&mut out).ok()?;
            out
        };
        whole.get(inside..inside + 2048).map(<[u8]>::to_vec)
    };
    volume(&sector(16)?, &mut sector)
}

/// MAME's compressed discs. What they hold cannot be read without unpacking
/// it, but their notes say what kind of disc they were.
fn chd(path: &Path) -> Option<Is> {
    let mut f = File::open(path).ok()?;
    let h = read_at(&mut f, 0, 64).filter(|h| h.starts_with(b"MComprHD") && h[15] == 5)?;
    let be = |b: &[u8], i: usize| u64::from_be_bytes(b[i..i + 8].try_into().unwrap());
    let (size, mut next) = (be(&h, 32), be(&h, 48));
    let mut cd = false;
    for _ in 0..200 {
        let Some(m) = read_at(&mut f, next, 16).filter(|_| next > 0) else { break };
        match &m[..4] {
            b"CHGD" | b"CHGT" => return Some(Is::Game("dc")),
            // The largest of PSP's discs is of 1.8 GB.
            b"DVD " if size > 1_900_000_000 => return Some(Is::Game("ps2")),
            b"DVD " => return Some(Is::Unknown),
            b"CHT2" | b"CHTR" => cd = true,
            _ => {}
        }
        next = be(&m, 8);
    }
    // A CD does not have more than 80 minutes: longer is a DVD put as one.
    const CD: u64 = 80 * 60 * 75 * 2448;
    cd.then_some(Is::Game(if size > CD { "ps2" } else { "ps1" }))
}

/// PSP's packages, which also hold PlayStation games for it.
fn pbp(path: &Path) -> Option<Is> {
    let mut f = File::open(path).ok()?;
    let h = read_at(&mut f, 0, 16).filter(|h| h.starts_with(b"\0PBP"))?;
    let n = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap()) as u64;
    let info = read_at(&mut f, n(8), n(12).checked_sub(n(8)).filter(|n| *n < 1 << 20)? as usize)?;
    let info = sfo::parse(&info).ok()?;
    Some(Is::Game(if info.get("CATEGORY").is_some_and(|c| c == "ME") { "ps1" } else { "psp" }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{io::Write, path::PathBuf};

    /// A disc with a volume of this system and, maybe, a SYSTEM.CNF.
    pub fn iso(system: &str, cnf: &str) -> Vec<u8> {
        let mut d = vec![0; 2048 * 20];
        let pvd = 2048 * 16;
        d[pvd] = 1;
        d[pvd + 1..pvd + 6].copy_from_slice(b"CD001");
        d[pvd + 8..pvd + 40].fill(b' ');
        d[pvd + 8..pvd + 8 + system.len()].copy_from_slice(system.as_bytes());
        d[pvd + 158..pvd + 162].copy_from_slice(&18u32.to_le_bytes());
        d[pvd + 166..pvd + 170].copy_from_slice(&2048u32.to_le_bytes());
        let mut i = 2048 * 18;
        for (name, at) in [("\0", 18u32), ("SYSTEM.CNF;1", 19)] {
            let len = 33 + name.len() + (name.len() + 1) % 2;
            d[i] = len as u8;
            d[i + 2..i + 6].copy_from_slice(&at.to_le_bytes());
            d[i + 32] = name.len() as u8;
            d[i + 33..i + 33 + name.len()].copy_from_slice(name.as_bytes());
            i += len;
        }
        d[2048 * 19..2048 * 19 + cnf.len()].copy_from_slice(cnf.as_bytes());
        d
    }

    /// The same as the raw sectors of a CD.
    fn raw(iso: &[u8]) -> Vec<u8> {
        iso.chunks(2048)
            .flat_map(|s| {
                let mut r = vec![0; 2352];
                r[1..11].fill(255);
                r[15] = 2;
                r[24..24 + s.len()].copy_from_slice(s);
                r
            })
            .collect()
    }

    fn cso(iso: &[u8]) -> Vec<u8> {
        let blocks: Vec<Vec<u8>> = iso
            .chunks(2048)
            .map(|b| {
                let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
                e.write_all(b).unwrap();
                e.finish().unwrap()
            })
            .collect();
        let mut out = b"CISO".to_vec();
        out.extend(24u32.to_le_bytes());
        out.extend((iso.len() as u64).to_le_bytes());
        out.extend(2048u32.to_le_bytes());
        out.extend([1, 0, 0, 0]);
        let mut place = 24 + 4 * (blocks.len() + 1);
        for b in &blocks {
            out.extend((place as u32).to_le_bytes());
            place += b.len();
        }
        out.extend((place as u32).to_le_bytes());
        out.extend(blocks.concat());
        out
    }

    fn chd(size: u64, tag: &[u8; 4]) -> Vec<u8> {
        let mut h = b"MComprHD".to_vec();
        h.extend([0, 0, 0, 124, 0, 0, 0, 5]);
        h.resize(32, 0);
        h.extend(size.to_be_bytes());
        h.extend([0; 8]);
        h.extend(124u64.to_be_bytes());
        h.resize(124, 0);
        h.extend(tag);
        h.extend([0; 32]);
        h
    }

    fn zip(name: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for n in ["leeme.txt", name] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn tells_consoles_apart() {
        let d = tempfile::tempdir().unwrap();
        let (ps1, ps2) = (iso("PLAYSTATION", "BOOT = cdrom:\\SLUS_000.01;1"), iso("PLAYSTATION", "BOOT2 = cdrom0:\\SLUS_200.01;1"));
        let with = |at: usize, what: &[u8]| {
            let mut b = vec![0; 0x9000];
            b[at..at + what.len()].copy_from_slice(what);
            b
        };
        let ciso = [with(0, b"CISO")[..0x8000].to_vec(), with(0x1c, &[0xc2, 0x33, 0x9f, 0x3d])].concat();
        let pbp = |category| {
            let s = sfo::build(&[("CATEGORY", category)]);
            [b"\0PBP\0\0\x01\0".to_vec(), 16u32.to_le_bytes().to_vec(), (16 + s.len() as u32).to_le_bytes().to_vec(), s].concat()
        };
        let game = Is::Game;
        for (name, content, want) in [
            ("a.sfc", vec![], game("snes")),
            ("b.gbc", vec![], game("gb")),
            ("c.txt", vec![], Is::No),
            ("d/ps1.iso", ps1.clone(), game("ps1")),
            // What is in it says more than its folder.
            ("psp/ps2.iso", ps2.clone(), game("ps2")),
            ("d/psp.iso", iso("PSP GAME", ""), game("psp")),
            ("d/ps3.iso", with(2048, b"PlayStation3\0"), game("ps3")),
            ("d/gc.iso", with(0x1c, &[0xc2, 0x33, 0x9f, 0x3d]), game("gc")),
            ("d/wii.iso", with(0x18, &[0x5d, 0x1c, 0x9e, 0xa3]), game("wii")),
            ("d/linux.iso", iso("LINUX", ""), Is::No),
            ("d/ps1.bin", raw(&ps1), game("ps1")),
            ("d/ps2.bin", raw(&ps2), game("ps2")),
            ("d/ps2.cue", b"FILE \"ps2.bin\" BINARY\n  TRACK 01 MODE2/2352\n".to_vec(), game("ps2")),
            ("d/dc.bin", with(0, b"SEGA SEGAKATANA "), Is::No),
            ("d/dc.cue", b"FILE \"dc.bin\" BINARY\n".to_vec(), game("dc")),
            ("d/raro.bin", vec![1; 5000], Is::No),
            ("d/raro.cue", b"FILE \"raro.bin\" BINARY\n".to_vec(), Is::Unknown),
            ("Sega - Mega Drive/x.bin", vec![1; 5000], game("md")),
            ("d/sonic.bin", with(0x100, b"SEGA MEGA DRIVE"), game("md")),
            ("d/README.md", b"# Hola".to_vec(), Is::No),
            ("d/sonic.md", with(0x100, b"SEGA GENESIS"), game("md")),
            ("d/psp.cso", cso(&iso("PSP GAME", "")), game("psp")),
            ("d/ps2.cso", cso(&ps2), game("ps2")),
            ("d/gc.ciso", ciso, game("gc")),
            ("d/gc.rvz", with(0x48, &[0, 0, 0, 1]), game("gc")),
            ("d/wii.rvz", with(0x48, &[0, 0, 0, 2]), game("wii")),
            ("d/ps1.chd", chd(600 << 20, b"CHT2"), game("ps1")),
            ("d/ps2.chd", chd(4 << 30, b"DVD "), game("ps2")),
            ("d/ps2-cd.chd", chd(3 << 30, b"CHT2"), game("ps2")),
            ("d/dc.chd", chd(1 << 30, b"CHGD"), game("dc")),
            ("d/raro.chd", chd(1 << 30, b"DVD "), Is::Unknown),
            ("PSP/raro.chd", chd(1 << 30, b"DVD "), game("psp")),
            ("d/roto.chd", vec![1; 100], Is::Unknown),
            ("d/ps1.pbp", pbp("ME"), game("ps1")),
            ("d/psp.pbp", pbp("MG"), game("psp")),
            ("d/varios.zip", zip("juegos/x.gba"), game("gba")),
            ("d/fotos.zip", zip("x.png"), Is::No),
            ("Super Nintendo (SNES)/sin-nombre.zip", zip("x.rom"), Is::No),
            ("snes/sin-nombre.zip", zip("x.rom"), game("snes")),
            ("d/discos.m3u", b"#EXTM3U\nps1.chd\n".to_vec(), game("ps1")),
            ("d/musica.m3u", b"cancion.mp3\n".to_vec(), Is::No),
            ("d/doom.wad", b"IWAD\0\0\0\0".to_vec(), Is::No),
            ("d/ps2.iso.gz", vec![], game("ps2")),
            ("d/copia.tar.gz", vec![], Is::No),
        ] {
            let p: PathBuf = d.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, content).unwrap();
            assert_eq!(identify(d.path(), &p), want, "{name}");
        }
        // The chosen folder may be the one with the name.
        std::fs::create_dir_all(d.path().join("PSX")).unwrap();
        let p = d.path().join("PSX/raro.cue");
        std::fs::write(&p, "").unwrap();
        assert_eq!(identify(&d.path().join("PSX"), &p), game("ps1"));
    }

    #[test]
    fn every_console_has_its_folder() {
        assert!(CONSOLES.iter().all(|c| named(c.id).is_some_and(|x| x.id == c.id)));
        assert_eq!(named("Nintendo - Game Boy Advance").unwrap().id, "gba");
        assert!(named("Descargas").is_none());
    }
}

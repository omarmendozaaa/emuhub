//! System files a console needs that EmuHub cannot ship: BIOS dumps and
//! firmware. The user drops them in the console's fixed folder and they are
//! validated before every launch.

use crate::paths;
use anyhow::{Result, bail};
use std::{io::Read, path::{Path, PathBuf}};

/// A BIOS or firmware file some console needs.
#[derive(Debug)]
pub struct Requirement {
    pub id: &'static str,
    pub console: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    valid: fn(&Path, u64) -> bool,
}

pub static REQUIREMENTS: &[Requirement] = &[
    Requirement {
        id: "ps1.bios", console: "ps1", label: "BIOS de PlayStation",
        hint: "Un volcado de BIOS de PS1 (p. ej. scph5501.bin, 512 KB) de tu propia consola.",
        valid: is_ps1_bios,
    },
    Requirement {
        id: "ps2.bios", console: "ps2", label: "BIOS de PlayStation 2",
        hint: "Un volcado de BIOS de PS2 (4 MB) de tu propia consola.",
        valid: is_ps2_bios,
    },
    Requirement {
        id: "ps3.firmware", console: "ps3", label: "Firmware de PlayStation 3",
        hint: "El archivo PS3UPDAT.PUP, que se descarga gratis de la web oficial de PlayStation.",
        valid: is_ps3_firmware,
    },
];

/// The fixed folder for a console's BIOS or firmware: `~/ROMs/bios/<console>`.
pub fn bios_dir(console: &str) -> PathBuf {
    paths::home().join("ROMs").join("bios").join(console)
}

/// Creates the folder of every console that needs system files, so the user
/// only has to drop them in.
pub fn ensure_bios_dirs() -> std::io::Result<()> {
    REQUIREMENTS.iter().try_for_each(|r| std::fs::create_dir_all(bios_dir(r.console)))
}

/// What a console needs, if anything.
pub fn for_console(console: &str) -> impl Iterator<Item = &'static Requirement> + use<'_> {
    REQUIREMENTS.iter().filter(move |r| r.console == console)
}

impl Requirement {
    /// The folder this requirement's files are expected in.
    pub fn dir(&self) -> PathBuf {
        bios_dir(self.console)
    }

    /// Validates a folder and returns the usable files found, in name order.
    pub fn check(&self, dir: &Path) -> Result<Vec<PathBuf>> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            bail!("no se encuentra la carpeta {}", dir.display());
        };
        let mut found: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.metadata().is_ok_and(|m| m.is_file() && (self.valid)(p, m.len())))
            .collect();
        if found.is_empty() {
            bail!("no hay ningún archivo válido en {}", dir.display());
        }
        found.sort();
        Ok(found)
    }
}

/// Copies the system files there are under a folder to where each console's
/// go, and returns what they were.
pub fn gather(dir: &Path) -> Result<Vec<&'static Requirement>> {
    gather_to(dir, &bios_dir)
}

fn gather_to(dir: &Path, place: &dyn Fn(&str) -> PathBuf) -> Result<Vec<&'static Requirement>> {
    let mut found: Vec<&'static Requirement> = vec![];
    for e in walkdir::WalkDir::new(dir).max_depth(6).into_iter().filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.')).take(100_000).flatten() {
        let Some(size) = e.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()) else { continue };
        let Some(r) = REQUIREMENTS.iter().find(|r| (r.valid)(e.path(), size)) else { continue };
        let to = place(r.console).join(e.file_name());
        if !to.exists() {
            std::fs::create_dir_all(place(r.console))?;
            std::fs::copy(e.path(), to)?;
        }
        if !found.iter().any(|f| f.id == r.id) {
            found.push(r);
        }
    }
    Ok(found)
}

/// Whether a file is a BIOS dump, wherever it is.
pub fn is_bios(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| is_ps1_bios(path, m.len()) || is_ps2_bios(path, m.len()))
}

/// 512 KiB images carrying Sony's copyright string, which every retail PS1
/// BIOS has near the start.
fn is_ps1_bios(path: &Path, size: u64) -> bool {
    size == 512 << 10 && head(path, 4096).is_some_and(|h| contains(&h, b"Sony Computer Entertainment Inc"))
}

/// 4 MiB images whose ROMDIR lists RESET and ROMVER.
fn is_ps2_bios(path: &Path, size: u64) -> bool {
    size == 4 << 20 && head(path, 64 << 10).is_some_and(|h| contains(&h, b"RESET\0") && contains(&h, b"ROMVER"))
}

/// `.PUP` files with the SCEUF header.
fn is_ps3_firmware(path: &Path, _: u64) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pup")) && head(path, 8).is_some_and(|h| h.starts_with(b"SCEUF"))
}

fn head(path: &Path, n: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    std::fs::File::open(path).ok()?.take(n).read_to_end(&mut out).ok()?;
    Some(out)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
pub(crate) fn write_sized(path: &Path, size: usize, marks: &[(usize, &[u8])]) {
    let mut b = vec![0; size];
    for (at, s) in marks {
        b[*at..at + s.len()].copy_from_slice(s);
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(id: &str) -> &'static Requirement {
        REQUIREMENTS.iter().find(|r| r.id == id).unwrap()
    }

    #[test]
    fn ps1() {
        let d = tempfile::tempdir().unwrap();
        let r = req("ps1.bios");
        assert!(r.check(d.path()).is_err());
        write_sized(&d.path().join("random.bin"), 512 << 10, &[]);
        write_sized(&d.path().join("small.bin"), 1024, &[(0x108, b"Sony Computer Entertainment Inc.")]);
        assert!(r.check(d.path()).is_err());
        write_sized(&d.path().join("scph5501.bin"), 512 << 10, &[(0x108, b"Sony Computer Entertainment Inc.")]);
        assert_eq!(r.check(d.path()).unwrap(), [d.path().join("scph5501.bin")]);
        assert!(r.check(&d.path().join("missing")).is_err());
    }

    #[test]
    fn ps2() {
        let d = tempfile::tempdir().unwrap();
        write_sized(&d.path().join("bad.bin"), 4 << 20, &[(0x2700, b"RESET\0")]);
        assert!(req("ps2.bios").check(d.path()).is_err());
        write_sized(&d.path().join("ok.bin"), 4 << 20, &[(0x2700, b"RESET\0"), (0x2750, b"ROMVER")]);
        assert_eq!(req("ps2.bios").check(d.path()).unwrap().len(), 1);
    }

    #[test]
    fn gathers_what_there_is() {
        let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write_sized(&from.path().join("a/b/scph5501.bin"), 512 << 10, &[(0x108, b"Sony Computer Entertainment Inc.")]);
        write_sized(&from.path().join("PS3UPDAT.PUP"), 64, &[(0, b"SCEUF")]);
        write_sized(&from.path().join("x.bin"), 64, &[]);
        let place = |c: &str| to.path().join(c);
        for _ in 0..2 {
            let mut found: Vec<&str> = gather_to(from.path(), &place).unwrap().iter().map(|r| r.id).collect();
            found.sort();
            assert_eq!(found, ["ps1.bios", "ps3.firmware"]);
        }
        assert!(to.path().join("ps1/scph5501.bin").is_file() && !to.path().join("ps2").exists());
    }

    #[test]
    fn ps3() {
        let d = tempfile::tempdir().unwrap();
        write_sized(&d.path().join("other.PUP"), 64, &[]);
        write_sized(&d.path().join("notes.txt"), 64, &[(0, b"SCEUF")]);
        assert!(req("ps3.firmware").check(d.path()).is_err());
        write_sized(&d.path().join("PS3UPDAT.PUP"), 64, &[(0, b"SCEUF")]);
        assert_eq!(req("ps3.firmware").check(d.path()).unwrap(), [d.path().join("PS3UPDAT.PUP")]);
    }
}

//! The programs EmuHub can put in place by itself: an emulator for each
//! console and what rooms need. None travels with EmuHub: each one is
//! downloaded from its authors' own releases when the user asks for it, and
//! kept in a folder of EmuHub's. A few need a part of Windows that not every
//! computer has; its own installer puts it there, with the user's permission.
//!
//! What there is to download is a list, in `data/packages.json`. Projects
//! take old files down, so the list can be renewed without a new EmuHub:
//! [`refresh`] reads the one in EmuHub's repository. A renewed list only says
//! which file is the current one: the programs, and where each may come
//! from, are the ones this EmuHub was built with.

use crate::{admin::{self, Answer}, catalog, download, paths, update};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, fs, io, path::{Component, Path, PathBuf}, sync::LazyLock};

/// Changes when a list stops being readable by older versions.
const FORMAT: u32 = 1;
const LIST: &str = "packages.json";
/// What is noted about each installed package, next to its folder.
const NOTE: &str = "json";

/// `packages.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub format: u32,
    /// The day it was written, as `2026-12-27`: the newest list wins.
    pub date: String,
    pub packages: Vec<Package>,
}

/// A program that can be downloaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Package {
    /// For an emulator, its profile in the [`catalog`].
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    /// What the address of all its files starts with.
    pub from: String,
    /// Its file for each platform, by [`update::platform`].
    pub builds: BTreeMap<String, Build>,
}

/// A package's file for one platform.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Build {
    pub url: String,
    /// Its size and SHA-256. Without them, the file changes in place with
    /// every version and GitHub is asked for the current ones.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    /// Roughly its size, when it changes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub about: u64,
    pub format: Format,
    /// What to run, inside the package.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub program: String,
    /// The consoles it is the one for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consoles: Vec<String>,
    /// Other packages it does not open without.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// What its environment needs to start on any computer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Zip,
    #[serde(rename = "7z")]
    SevenZip,
    /// Unpacked as well: running it whole needs FUSE, which not every system
    /// has.
    AppImage,
    /// Something of the system's, with its own installer, which is run and
    /// not kept.
    Installer,
}

impl Build {
    /// Bytes to download, for the user to know.
    pub fn bytes(&self) -> u64 {
        self.size.max(self.about)
    }
}

impl Package {
    /// Its file for this computer, if it has one.
    pub fn here(&self) -> Option<&Build> {
        self.builds.get(&update::platform())
    }
}

static BUILT_IN: LazyLock<List> = LazyLock::new(|| serde_json::from_str(include_str!("../data/packages.json")).expect("packages.json"));

impl List {
    /// The newest list there is on this computer.
    pub fn load() -> Self {
        let saved = fs::read(dir().join(LIST)).ok().and_then(|b| Self::read(&b).ok());
        saved.filter(|l| l.date > BUILT_IN.date).unwrap_or_else(|| BUILT_IN.clone())
    }

    /// Reads a renewed list, over what this EmuHub knows.
    fn read(json: &[u8]) -> Result<Self> {
        let new: List = serde_json::from_slice(json).context("la lista de complementos no es válida")?;
        if new.format != FORMAT {
            bail!("la lista de complementos es de otra versión de EmuHub");
        }
        let mut list = BUILT_IN.clone();
        for p in &mut list.packages {
            let Some(n) = new.packages.iter().find(|n| n.id == p.id) else { continue };
            let known = |b: &Build| b.url.starts_with(&p.from) && !b.url.contains("..") && inside(Path::new(&b.program));
            if n.builds.values().all(known) {
                (p.version, p.builds) = (n.version.clone(), n.builds.clone());
            }
        }
        list.date = new.date;
        Ok(list)
    }

    pub fn get(&self, id: &str) -> Option<&Package> {
        self.packages.iter().find(|p| p.id == id)
    }

    /// The packages these need and this computer does not have, and then
    /// these: the system may ask for permission, and the user is there now.
    pub fn with_needs<'a>(&'a self, ids: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        let ids: Vec<&str> = ids.into_iter().collect();
        let needs = ids.iter().filter_map(|id| self.get(id)?.here()).flat_map(|b| &b.needs).map(String::as_str);
        let mut all: Vec<&str> = vec![];
        for id in needs.filter(|id| !system_has(id)).chain(ids.iter().copied()) {
            if !all.contains(&id) {
                all.push(id);
            }
        }
        all
    }

    /// The emulator EmuHub would install here for a console.
    pub fn for_console(&self, console: &str) -> Option<&Package> {
        self.packages.iter().find(|p| p.here().is_some_and(|b| b.consoles.iter().any(|c| c == console)))
    }
}

/// The id of Microsoft's runtime, which many programs for Windows expect to
/// find there.
pub const RUNTIME: &str = "vcredist";

/// Whether the system already has one of the packages with an installer.
/// Those EmuHub does not know how to look for are taken as missing.
pub fn system_has(id: &str) -> bool {
    let Some(windows) = std::env::var_os("SystemRoot").filter(|_| cfg!(windows) && id == RUNTIME) else { return false };
    let dir = PathBuf::from(windows).join("System32");
    ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll", "msvcp140_atomic_wait.dll"].iter().all(|f| dir.join(f).is_file())
}

/// Installs Microsoft's runtime from its downloaded installer.
pub fn install_runtime(installer: &Path) -> Result<Answer> {
    admin::install(installer, "VC_redist.x64.exe", "/install /quiet /norestart", || system_has(RUNTIME))
}

/// Brings the list from EmuHub's repository (`https://github.com/x/y`) and
/// keeps it.
pub fn refresh(repo: &str) -> Result<List> {
    let raw = repo.replacen("https://github.com/", "https://raw.githubusercontent.com/", 1);
    let b = download::get(&format!("{raw}/main/crates/core/data/{LIST}"), 1 << 20).context("no se pudo renovar la lista de complementos")?;
    let list = List::read(&b)?;
    if list.date > BUILT_IN.date {
        fs::create_dir_all(dir())?;
        paths::write_atomic(&dir().join(LIST), &b)?;
    }
    Ok(List::load())
}

/// Where the packages are.
pub fn dir() -> PathBuf {
    paths::data_dir().join("packages")
}

/// What is noted when a package is installed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    program: PathBuf,
    /// What came in it. Anything else in its folder is the user's: portable
    /// emulators keep their saves there.
    files: BTreeSet<PathBuf>,
}

/// How an installation goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Bytes so far, and in all.
    Downloading(u64, u64),
    Unpacking,
}

/// The installation stopped because it was asked to.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("en pausa")
    }
}

impl std::error::Error for Stopped {}

/// A folder with installed packages. There is one, [`Shelf::ours`]; tests use
/// others.
#[derive(Debug, Clone)]
pub struct Shelf(PathBuf);

impl Shelf {
    pub fn ours() -> Self {
        Self(dir())
    }

    pub fn at(dir: &Path) -> Self {
        Self(dir.to_path_buf())
    }

    fn note(&self, id: &str) -> PathBuf {
        self.0.join(format!("{id}.{NOTE}"))
    }

    /// What is installed of a package, if it is still there.
    pub fn installed(&self, id: &str) -> Option<Installed> {
        let i: Installed = serde_json::from_slice(&fs::read(self.note(id)).ok()?).ok()?;
        paths::is_program(&self.0.join(id).join(&i.program)).then_some(i)
    }

    /// The program of an installed package.
    pub fn program(&self, id: &str) -> Option<PathBuf> {
        self.installed(id).map(|i| self.0.join(id).join(i.program))
    }

    /// The folder an installed package is in.
    pub fn folder(&self, id: &str) -> PathBuf {
        self.0.join(id)
    }

    /// Downloads a package's file and checks it. `go` hears how it goes and
    /// says whether to go on. What was already downloaded is kept.
    pub fn download(&self, p: &Package, go: &mut dyn FnMut(Step) -> bool) -> Result<PathBuf> {
        let b = p.here().with_context(|| format!("{} no tiene descarga para este equipo", p.name))?;
        let (size, sha) = if b.sha256.is_empty() { download::published(&b.url)? } else { (b.size, b.sha256.clone()) };
        fs::create_dir_all(&self.0)?;
        // Named after its content: half of one version is no use to another.
        let file = self.0.join(format!("{}-{}.descarga", p.id, sha.get(..8).unwrap_or_default()));
        if !file.is_file() {
            let mut stopped = false;
            let r = download::file_while(&b.url, &file, size, &sha, |n| {
                stopped = !go(Step::Downloading(n, size));
                !stopped
            });
            if stopped {
                return Err(Stopped.into());
            }
            r.with_context(|| format!("no se pudo descargar {}", p.name))?;
        }
        Ok(file)
    }

    /// Downloads a package and puts it in its folder, over the version there
    /// was. Returns its program.
    pub fn install(&self, p: &Package, go: &mut dyn FnMut(Step) -> bool) -> Result<PathBuf> {
        let b = p.here().with_context(|| format!("{} no tiene descarga para este equipo", p.name))?;
        let file = self.download(p, go)?;
        go(Step::Unpacking);
        let fresh = self.0.join(format!("{}.nuevo", p.id));
        let _ = fs::remove_dir_all(&fresh);
        fs::create_dir_all(&fresh)?;
        let done = unpack(&file, b.format, &fresh)
            .and_then(|()| self.place(p, b, &fresh))
            .with_context(|| format!("no se pudo instalar {}", p.name));
        let _ = fs::remove_dir_all(&fresh);
        let program = done?;
        self.sweep(&p.id);
        Ok(program)
    }

    /// Moves what was unpacked to the package's folder.
    fn place(&self, p: &Package, b: &Build, fresh: &Path) -> Result<PathBuf> {
        let program = PathBuf::from(&b.program);
        if !inside(&program) || !fresh.join(&program).is_file() {
            bail!("el paquete no trae {}", b.program);
        }
        executable(&fresh.join(&program))?;
        let (home, old) = (self.0.join(&p.id), self.installed(&p.id));
        // Nobody keeps anything inside an AppImage.
        let whole = b.format == Format::AppImage;
        if whole {
            let _ = fs::remove_dir_all(&home);
        }
        let files = if home.exists() {
            let files = list(fresh)?;
            for f in &files {
                let to = home.join(f);
                fs::create_dir_all(to.parent().unwrap_or(&home))?;
                fs::rename(fresh.join(f), &to).with_context(|| format!("{} está en uso: cierra {} y vuelve a intentarlo", f.display(), p.name))?;
            }
            for f in old.iter().flat_map(|o| o.files.difference(&files)) {
                let _ = fs::remove_file(home.join(f));
            }
            files
        } else {
            let files = if whole { BTreeSet::new() } else { list(fresh)? };
            fs::rename(fresh, &home)?;
            files
        };
        let note = Installed { version: p.version.clone(), program: program.clone(), files };
        paths::write_atomic(&self.note(&p.id), &serde_json::to_vec(&note)?)?;
        Ok(home.join(program))
    }

    /// Takes a package away. What an emulator saved in its own folder stays.
    pub fn remove(&self, id: &str) -> Result<()> {
        let Some(i) = self.installed(id) else { return Ok(()) };
        let home = self.0.join(id);
        if i.files.is_empty() {
            fs::remove_dir_all(&home)?;
        }
        for f in &i.files {
            fs::remove_file(home.join(f)).with_context(|| format!("{} está en uso", f.display()))?;
        }
        // Folders left with nothing in them, the deepest first.
        let folders: BTreeSet<&Path> = i.files.iter().flat_map(|f| f.ancestors().skip(1)).collect();
        for d in folders.into_iter().rev() {
            let _ = fs::remove_dir(home.join(d));
        }
        fs::remove_file(self.note(id))?;
        self.sweep(id);
        Ok(())
    }

    /// Deletes what was downloaded of a package.
    pub fn sweep(&self, id: &str) {
        for e in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{id}-")) && name.contains(".descarga") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

/// Whether a path stays in the folder it is joined to.
fn inside(p: &Path) -> bool {
    p.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Every file under a folder, relative to it.
fn list(dir: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut out = BTreeSet::new();
    for e in walkdir::WalkDir::new(dir) {
        let e = e?;
        if !e.file_type().is_dir() {
            out.insert(e.path().strip_prefix(dir)?.to_path_buf());
        }
    }
    Ok(out)
}

#[cfg(unix)]
fn executable(p: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Through the links an AppImage may have there.
    let mode = p.metadata()?.permissions().mode();
    fs::set_permissions(p, fs::Permissions::from_mode(mode | 0o755))
}

#[cfg(not(unix))]
fn executable(_: &Path) -> io::Result<()> {
    Ok(())
}

fn unpack(file: &Path, format: Format, to: &Path) -> Result<()> {
    match format {
        Format::Zip => unzip(file, to),
        Format::SevenZip => un7z(file, to),
        Format::AppImage => unappimage(file, to),
        Format::Installer => bail!("un instalador no se desempaqueta"),
    }
}

/// Writes one file of an archive.
fn write(to: &Path, name: &Path, folder: bool, from: &mut dyn io::Read) -> Result<()> {
    if !inside(name) {
        bail!("el paquete trae una ruta no válida: {}", name.display());
    }
    let path = to.join(name);
    if folder {
        fs::create_dir_all(path)?;
    } else {
        fs::create_dir_all(path.parent().unwrap_or(to))?;
        io::copy(from, &mut fs::File::create(path)?)?;
    }
    Ok(())
}

fn unzip(file: &Path, to: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(io::BufReader::new(fs::File::open(file)?)).context("el archivo no es un zip válido")?;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        let name = PathBuf::from(f.name()?.replace('\\', "/"));
        write(to, &name, f.is_dir(), &mut f)?;
    }
    Ok(())
}

fn un7z(file: &Path, to: &Path) -> Result<()> {
    let mut z = sevenz_rust2::ArchiveReader::open(file, sevenz_rust2::Password::empty()).context("el archivo no es un 7z válido")?;
    let mut problem = None;
    z.for_each_entries(|e, from| {
        problem = write(to, Path::new(&e.name().replace('\\', "/")), e.is_directory(), from).err();
        Ok(problem.is_none())
    })?;
    problem.map_or(Ok(()), Err)
}

/// Asks an AppImage to unpack itself, which all of them know how to do and
/// needs nothing from the system.
fn unappimage(file: &Path, to: &Path) -> Result<()> {
    executable(file)?;
    let out = std::process::Command::new(file)
        .arg("--appimage-extract")
        .current_dir(to)
        .stdin(std::process::Stdio::null())
        .output()
        .context("no se pudo desempaquetar")?;
    if !out.status.success() {
        bail!("no se pudo desempaquetar: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// The consoles EmuHub can set up by itself on this computer.
pub fn consoles(list: &List) -> Vec<&'static crate::Console> {
    crate::consoles::CONSOLES.iter().filter(|c| list.for_console(c.id).is_some_and(|p| catalog::profile(&p.id).is_some())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{consoles::console, download::tests::serve};
    use sha2::{Digest, Sha256};
    use std::io::Write;

    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(io::Cursor::new(vec![]));
        for (name, content) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(content).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn package(url: String, content: &[u8], version: &str) -> Package {
        let build = Build {
            url,
            size: content.len() as u64,
            sha256: hex::encode(Sha256::digest(content)),
            about: 0,
            format: Format::Zip,
            program: "app/emu".into(),
            consoles: vec!["snes".into()],
            needs: vec![],
            env: BTreeMap::new(),
        };
        let builds = BTreeMap::from([(update::platform(), build)]);
        Package { id: "emu".into(), name: "Emu".into(), version: version.into(), license: String::new(), from: String::new(), builds }
    }

    #[test]
    fn the_list_makes_sense() {
        let l = &*BUILT_IN;
        assert_eq!(l.format, FORMAT);
        for p in &l.packages {
            for (platform, b) in &p.builds {
                let what = format!("{} {platform}", p.id);
                let owners = ["https://github.com/", "https://download.visualstudio.microsoft.com/download/pr/"];
                assert!(b.url.starts_with(&p.from) && owners.iter().any(|o| p.from.starts_with(o)), "{what}");
                assert!(b.needs.iter().all(|n| l.get(n).is_some_and(|n| n.builds[platform].format == Format::Installer)), "{what}");
                assert!(b.bytes() > 0 && (b.sha256.len() == 64) == (b.size > 0), "{what}");
                assert!((b.format == Format::Installer) == b.program.is_empty() && inside(Path::new(&b.program)), "{what}");
                assert_eq!(b.format == Format::AppImage, platform.starts_with("linux") && b.url.to_lowercase().ends_with(".appimage"), "{what}");
                for c in &b.consoles {
                    let profile = catalog::profile(&p.id).unwrap_or_else(|| panic!("{what}: sin perfil"));
                    assert!(console(c).is_some() && profile.consoles.contains(c), "{what}: {c}");
                }
            }
        }
        // One, and only one, for each console and system.
        for platform in ["linux-amd64", "windows-amd64"] {
            let mut all: Vec<&String> = l.packages.iter().filter_map(|p| p.builds.get(platform)).flat_map(|b| &b.consoles).collect();
            all.sort();
            assert_eq!(all, ["dc", "gb", "gba", "n64", "nes", "ps1", "ps2", "ps3", "psp", "snes"], "{platform}");
        }
    }

    #[test]
    fn needs_go_first() {
        let l = &*BUILT_IN;
        let got = l.with_needs(["mgba", "pcsx2", "duckstation", "pcsx2"]);
        let runtime = got.first() == Some(&RUNTIME);
        assert_eq!(&got[runtime as usize..], ["mgba", "pcsx2", "duckstation"]);
        assert_eq!(runtime, cfg!(windows) && !system_has(RUNTIME));
    }

    /// Takes it away and puts it back: only for CI.
    #[cfg(windows)]
    #[test]
    #[ignore = "cambia el sistema"]
    fn real_runtime() {
        let d = tempfile::tempdir().unwrap();
        let file = Shelf::at(d.path()).download(BUILT_IN.get(RUNTIME).unwrap(), &mut |_| true).unwrap();
        println!("antes: {}", system_has(RUNTIME));
        let gone = admin::install(&file, "VC_redist.x64.exe", "/uninstall /quiet /norestart", || !system_has(RUNTIME));
        println!("al quitarlo: {gone:?}, queda: {}", system_has(RUNTIME));
        println!("al ponerlo: {:?}", install_runtime(&file).unwrap());
        assert!(system_has(RUNTIME));
    }

    #[test]
    fn a_renewed_list_only_moves_files() {
        let mut new = BUILT_IN.clone();
        new.date = "2099-01-01".into();
        let at = |l: &List, id: &str| l.packages.iter().position(|p| p.id == id).unwrap();
        let (good, bad) = (at(&new, "pcsx2"), at(&new, "sunshine"));
        new.packages[good].version = "9".into();
        new.packages[bad].version = "9".into();
        new.packages[bad].builds.get_mut("windows-amd64").unwrap().url = "https://github.com/otro/Sunshine/releases/download/x.zip".into();
        new.packages.push(Package { id: "nuevo".into(), ..new.packages[good].clone() });
        let l = List::read(&serde_json::to_vec(&new).unwrap()).unwrap();
        assert_eq!((l.get("pcsx2").unwrap().version.as_str(), l.date.as_str()), ("9", "2099-01-01"));
        assert_eq!(l.get("sunshine"), BUILT_IN.get("sunshine"));
        assert!(l.get("nuevo").is_none());
        new.format = 2;
        assert!(List::read(&serde_json::to_vec(&new).unwrap()).is_err());
    }

    #[test]
    fn installs_updates_and_removes() {
        let one = zipped(&[("app/emu", b"uno"), ("app/viejo.dll", b"x"), ("leeme.txt", b"x")]);
        let two = zipped(&[("app/emu", b"dos"), ("leeme.txt", b"y")]);
        let (a, b) = (one.clone(), two.clone());
        let base = serve(move |path, from| {
            let all = if path == "/1" { &a } else { &b };
            (if from.is_some() { 206 } else { 200 }, all[from.unwrap_or(0)..].to_vec())
        });
        let d = tempfile::tempdir().unwrap();
        let s = Shelf::at(d.path());
        assert!(s.installed("emu").is_none());

        let mut steps = vec![];
        let first = package(format!("{base}/1"), &one, "1");
        let exe = s.install(&first, &mut |st| { steps.push(st); true }).unwrap();
        assert_eq!((fs::read(&exe).unwrap(), s.program("emu"), steps.last()), (b"uno".to_vec(), Some(exe.clone()), Some(&Step::Unpacking)));
        // What the emulator saves there outlives updates and removals.
        fs::write(d.path().join("emu/app/partida.srm"), "mia").unwrap();
        let second = package(format!("{base}/2"), &two, "2");
        assert_eq!(s.install(&second, &mut |_| true).unwrap(), exe);
        assert_eq!((fs::read(&exe).unwrap(), s.installed("emu").unwrap().version), (b"dos".to_vec(), "2".to_string()));
        assert!(!d.path().join("emu/app/viejo.dll").exists() && d.path().join("emu/app/partida.srm").exists());
        s.remove("emu").unwrap();
        assert!(s.installed("emu").is_none() && !exe.exists() && d.path().join("emu/app/partida.srm").exists());
        assert!(!fs::read_dir(d.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("descarga")));
        s.install(&first, &mut |_| true).unwrap();
        assert!(d.path().join("emu/app/partida.srm").exists());
    }

    #[test]
    fn stops_and_goes_on() {
        let content = zipped(&[("app/emu", &vec![7; 600 << 10])]);
        let c = content.clone();
        let base = serve(move |_, from| (if from.is_some() { 206 } else { 200 }, c[from.unwrap_or(0)..].to_vec()));
        let d = tempfile::tempdir().unwrap();
        let (s, p) = (Shelf::at(d.path()), package(format!("{base}/x"), &content, "1"));
        let e = s.install(&p, &mut |_| false).unwrap_err();
        assert!(e.is::<Stopped>() && s.installed("emu").is_none());
        s.install(&p, &mut |_| true).unwrap();
        assert!(s.installed("emu").is_some());
    }

    #[test]
    fn refuses_what_is_not_right() {
        for (files, why) in [(vec![("../fuera", b"x" as &[u8])], "no válida"), (vec![("app/otro", b"x")], "no trae")] {
            let content = zipped(&files);
            let c = content.clone();
            let base = serve(move |_, _| (200, c.clone()));
            let d = tempfile::tempdir().unwrap();
            let e = Shelf::at(d.path()).install(&package(format!("{base}/x"), &content, "1"), &mut |_| true).unwrap_err();
            assert!(format!("{e:#}").contains(why), "{e:#}");
            assert!(!d.path().join("fuera").exists() && !d.path().join("emu").exists());
        }
    }

    /// The real thing, for each package of this system. Run by hand and in
    /// CI: `cargo test -p emuhub-core real_packages -- --ignored --nocapture`.
    #[test]
    #[ignore = "descarga cientos de megas"]
    fn real_packages() {
        let d = tempfile::tempdir().unwrap();
        let s = Shelf::at(d.path());
        let mut bad = vec![];
        for p in BUILT_IN.packages.iter().filter(|p| p.here().is_some()) {
            let r = if p.here().unwrap().format == Format::Installer { s.download(p, &mut |_| true) } else { s.install(p, &mut |_| true) };
            println!("{} {}: {r:?}", p.name, p.version);
            bad.extend(r.err().map(|e| format!("{}: {e:#}", p.name)));
            // Little room in CI.
            let _ = s.remove(&p.id);
            s.sweep(&p.id);
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}

//! Finding emulators already installed on this computer.

use crate::{catalog::{self, Find, Profile}, emulator::{Emulator, Target}, paths};
use std::{collections::HashSet, path::{Path, PathBuf}, process::Command};

/// An emulator found on this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub profile: String,
    pub target: Target,
    /// Where it comes from, for telling two copies apart.
    pub source: Source,
}

/// How an emulator was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    System,
    Flatpak,
    AppImage,
    /// Downloaded by EmuHub 0.2 or earlier, which bundled its emulators.
    Legacy,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::System => "instalado",
            Source::Flatpak => "Flatpak",
            Source::AppImage => "AppImage",
            Source::Legacy => "de EmuHub 0.2",
        }
    }
}

/// What is installed, gathered once so many profiles can be matched.
#[derive(Default)]
pub struct System {
    flatpaks: HashSet<String>,
    appimages: Vec<PathBuf>,
    legacy: Vec<PathBuf>,
}

impl System {
    /// Looks at this computer. It may take a moment: Flatpak is asked.
    pub fn read() -> Self {
        Self { flatpaks: flatpaks(), appimages: appimages(), legacy: legacy_dirs() }
    }

    /// Every copy of an emulator found, best first.
    pub fn find(&self, p: &Profile) -> Vec<Found> {
        self.locate(&p.find, p.legacy.as_ref().and_then(|l| l.here()))
            .into_iter()
            .map(|(target, source)| Found { profile: p.id.clone(), target, source })
            .collect()
    }

    /// Every copy of a program found, best first. `legacy` is its place in
    /// the package older EmuHub versions downloaded.
    pub fn locate(&self, find: &Find, legacy: Option<&str>) -> Vec<(Target, Source)> {
        let mut out = Vec::new();
        let mut add = |target, source| out.push((target, source));
        if cfg!(windows) {
            let dirs = program_dirs();
            if let Some(x) = find.windows.iter().flat_map(|w| dirs.iter().map(move |d| d.join(w))).find(|x| x.is_file()) {
                add(Target::Program(x), Source::System);
            }
        } else if cfg!(target_os = "macos") {
            let dirs = [PathBuf::from("/Applications"), paths::home().join("Applications")];
            if let Some(x) = find.macos.iter().flat_map(|m| dirs.iter().map(move |d| d.join(m))).find(|x| x.is_file()) {
                add(Target::Program(x), Source::System);
            }
        } else if let Some(x) = find.bins.iter().find_map(|b| paths::which(b)) {
            add(Target::Program(x), Source::System);
        }
        if let Some(id) = find.flatpak.as_ref().filter(|id| self.flatpaks.contains(*id)) {
            add(Target::Flatpak(id.clone()), Source::Flatpak);
        }
        if let Some(prefix) = &find.appimage {
            let name = |a: &Path| a.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if let Some(a) = self.appimages.iter().find(|a| name(a).starts_with(prefix)) {
                add(Target::Program(a.clone()), Source::AppImage);
            }
        }
        if let Some(l) = legacy.and_then(|l| self.legacy_program(l)) {
            add(Target::Program(l), Source::Legacy);
        }
        out
    }

    /// A program from the package older EmuHub versions downloaded.
    pub fn legacy_program(&self, rel: &str) -> Option<PathBuf> {
        self.legacy.iter().map(|d| d.join(rel)).find(|p| paths::is_program(p))
    }

    /// Every catalogue emulator found on this computer.
    pub fn find_all(&self) -> Vec<Found> {
        catalog::all().iter().flat_map(|p| self.find(p)).collect()
    }
}

fn flatpaks() -> HashSet<String> {
    let Some(flatpak) = cfg!(target_os = "linux").then(|| paths::which("flatpak")).flatten() else {
        return HashSet::new();
    };
    Command::new(flatpak)
        .args(["list", "--app", "--columns=application"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

fn list(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

fn appimages() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return vec![];
    }
    let home = paths::home();
    ["Applications", "AppImages", "Emulation/tools/launchers", "Emuladores", "Emulators", ".local/bin", "Downloads", "Descargas"]
        .iter()
        .flat_map(|d| list(&home.join(d)))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage")))
        .collect()
}

/// Complete packages in `<data>/emulators/<version>/`, newest first.
fn legacy_dirs() -> Vec<PathBuf> {
    let mut v = list(&paths::data_dir().join("emulators"));
    v.retain(|d| d.join(".complete").is_file());
    v.reverse();
    v
}

fn program_dirs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let home = paths::home();
    [
        env("ProgramFiles"), env("ProgramFiles(x86)"), env("LOCALAPPDATA").map(|d| d.join("Programs")), env("LOCALAPPDATA"),
        env("APPDATA"), Some(home.join("Emulators")), Some(home.join("Emuladores")), Some(home.join("Downloads")), Some(home.join("Desktop")),
        Some(home.join("scoop/apps")), Some("C:/Emulators".into()), Some("C:/Emuladores".into()),
    ].into_iter().flatten().collect()
}

/// The file name of a libretro core.
pub(crate) fn core_file(name: &str) -> String {
    let ext = if cfg!(windows) { "dll" } else if cfg!(target_os = "macos") { "dylib" } else { "so" };
    format!("{name}_libretro.{ext}")
}

/// Where an installed RetroArch looks for its cores.
pub(crate) fn core_dirs(e: &Emulator) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = e.data().map(|d| d.join("cores")).into_iter().collect();
    if cfg!(target_os = "linux") && matches!(e.target, Target::Program(_)) {
        dirs.extend(["/usr/lib/libretro", "/usr/lib64/libretro", "/usr/lib/x86_64-linux-gnu/libretro"].map(PathBuf::from));
    }
    dirs
}

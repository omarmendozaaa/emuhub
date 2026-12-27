//! An emulator the user added to EmuHub, with their settings for it.

use crate::{catalog::{self, Profile}, command, paths};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::{Path, PathBuf}, process::Command};

/// What starts an emulator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Target {
    /// A program: an executable, a script or an AppImage. A bare name is
    /// looked up in `PATH`.
    Program(PathBuf),
    /// An installed Flatpak application.
    Flatpak(String),
}

impl Default for Target {
    fn default() -> Self {
        Target::Program(PathBuf::new())
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Target::Program(p) => write!(f, "{}", p.display()),
            Target::Flatpak(id) => write!(f, "flatpak run {id}"),
        }
    }
}

impl Target {
    /// Reads what a person typed: a path, a name or `flatpak run <id>`.
    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        match s.strip_prefix("flatpak run ") {
            Some(id) => Target::Flatpak(id.trim().to_string()),
            None => Target::Program(PathBuf::from(s.trim_matches('"'))),
        }
    }

    /// The program a person chose. To macOS a program is a folder, with what
    /// runs inside.
    pub fn chosen(p: PathBuf) -> Self {
        if !p.is_dir() {
            return Target::Program(p);
        }
        let name = p.file_stem().unwrap_or_default().to_os_string();
        let mut all: Vec<PathBuf> = std::fs::read_dir(p.join("Contents/MacOS")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| paths::is_program(p)).collect();
        all.sort_by_key(|x| (x.file_name() != Some(&name), x.clone()));
        Target::Program(all.into_iter().next().unwrap_or(p))
    }

    /// The program to execute and the arguments that always come first.
    pub fn resolve(&self) -> Option<(PathBuf, Vec<String>)> {
        match self {
            Target::Program(p) if p.as_os_str().is_empty() => None,
            Target::Program(p) => Some((paths::which(&p.to_string_lossy())?, vec![])),
            Target::Flatpak(id) => {
                let flatpak = paths::which("flatpak")?;
                Some((flatpak, vec!["run".into(), id.clone()]))
            }
        }
    }
}

/// An emulator the user added.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Emulator {
    pub id: String,
    /// The catalogue profile it follows, or [`catalog::CUSTOM`].
    pub profile: String,
    pub name: String,
    pub target: Target,
    /// Argument template; see [`catalog`] for its placeholders.
    pub args: String,
    /// The consoles whose games it runs.
    pub consoles: Vec<String>,
    /// Environment variables for it, on top of EmuHub's own.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Where it runs; the game's folder when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<PathBuf>,
    /// Where it keeps its settings and BIOS, when not in the usual place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<PathBuf>,
    /// libretro core per console, for RetroArch.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub cores: BTreeMap<String, PathBuf>,
    /// Lets EmuHub adjust the emulator's own configuration before a game;
    /// see [`catalog::Setup`].
    pub setup: bool,
}

impl Emulator {
    /// A new entry for a catalogue profile with its default settings. The
    /// store gives it a unique id when it is added.
    pub fn from_profile(p: &Profile, target: Target) -> Self {
        let mut e = Emulator {
            profile: p.id.clone(),
            name: p.name.clone(),
            target,
            args: p.default_args().to_string(),
            consoles: p.consoles.clone(),
            setup: true,
            ..Default::default()
        };
        e.find_cores();
        e
    }

    /// A new entry for an emulator EmuHub does not know.
    pub fn custom(name: &str) -> Self {
        Emulator { profile: catalog::CUSTOM.into(), name: name.into(), args: "{rom}".into(), ..Default::default() }
    }

    /// A new entry for a program: what EmuHub knows of it, if it recognises
    /// it, or one to fill in.
    pub fn from_target(t: Target) -> Self {
        if let Some(p) = catalog::recognise(&t) {
            return Self::from_profile(p, t);
        }
        let name = match &t {
            Target::Program(p) => p.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            Target::Flatpak(id) => id.rsplit('.').next().unwrap_or(id).to_string(),
        };
        Self { target: t, ..Self::custom(&name) }
    }

    /// What EmuHub knows about it, if anything.
    pub fn profile(&self) -> Option<&'static Profile> {
        catalog::profile(&self.profile)
    }

    /// Whether it runs a console's games.
    pub fn runs(&self, console: &str) -> bool {
        self.consoles.iter().any(|c| c == console)
    }

    /// Why it cannot be used for a console as configured, if it cannot.
    pub fn problem(&self, console: Option<&str>) -> Option<String> {
        if self.target == Target::default() {
            return Some("Indica dónde está el emulador".into());
        }
        if self.target.resolve().is_none() {
            return Some(match &self.target {
                Target::Flatpak(_) => "Flatpak no está instalado".into(),
                Target::Program(p) if p.is_file() => format!("{} no se puede ejecutar: dale permiso de ejecución", p.display()),
                Target::Program(p) => format!("No se encuentra {}", p.display()),
            });
        }
        let core = |c: &str| self.cores.get(c).is_some_and(|p| p.is_file());
        if self.args.contains("{core}") {
            if let Some(c) = console.filter(|c| !core(c)) {
                let short = crate::console(c).map_or(c, |c| c.short);
                return Some(format!("Elige el núcleo de {} para {short}", self.name));
            }
            if console.is_none() && !self.consoles.iter().any(|c| core(c)) {
                return Some("No hay ningún núcleo elegido".into());
            }
        }
        None
    }

    /// Whether its games open in full screen, where EmuHub knows how.
    pub fn fullscreen(&self) -> Option<bool> {
        self.profile()?.fullscreen_arg().map(|f| catalog::has_arg(&self.args, f))
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        let Some((p, flag)) = self.profile().and_then(|p| Some((p, p.fullscreen_arg()?))) else { return };
        if catalog::has_arg(&self.args, flag) == on {
            return;
        }
        let without = |s: &str| format!(" {s} ").replacen(&format!(" {flag} "), " ", 1).trim().to_string();
        self.args = match on {
            false => without(&self.args),
            // Back where it was: some emulators care about the order.
            true if self.args == without(p.default_args()) => p.default_args().into(),
            true => format!("{flag} {}", self.args),
        };
    }

    /// The folder its program is in.
    pub fn root(&self) -> PathBuf {
        match self.target.resolve() {
            Some((p, _)) if matches!(self.target, Target::Program(_)) => p.parent().unwrap_or(Path::new("")).to_path_buf(),
            _ => PathBuf::new(),
        }
    }

    /// Where it keeps its settings, when known.
    pub fn data(&self) -> Option<PathBuf> {
        if let Some(d) = self.data_dir.clone().filter(|d| !d.as_os_str().is_empty()) {
            return Some(d);
        }
        self.default_data()
    }

    /// Where it keeps its settings unless the user says otherwise.
    pub fn default_data(&self) -> Option<PathBuf> {
        let template = self.profile()?.data.as_ref()?.here()?;
        // A marker next to the program makes DuckStation, PCSX2 and others
        // keep everything there.
        let root = self.root();
        if !root.as_os_str().is_empty() && ["portable.txt", "portable.ini"].iter().any(|m| root.join(m).is_file()) {
            return Some(root);
        }
        Some(PathBuf::from(self.expand(template)))
    }

    /// Fills in the path placeholders of a template.
    pub fn expand(&self, s: &str) -> String {
        let home = paths::home();
        let (config, data) = match &self.target {
            Target::Flatpak(id) => {
                let app = home.join(".var/app").join(id);
                (app.join("config"), app.join("data"))
            }
            Target::Program(_) => (paths::xdg_config(), paths::xdg_data()),
        };
        // DuckStation only honours XDG_CONFIG_HOME when it is set, as it is
        // inside a Flatpak; otherwise it uses ~/.local/share.
        let xdg_set = std::env::var_os("XDG_CONFIG_HOME").is_some_and(|v| !v.is_empty());
        let duckstation = if xdg_set || matches!(self.target, Target::Flatpak(_)) {
            config.join("duckstation")
        } else {
            home.join(".local/share/duckstation")
        };
        let mut out = s.to_string();
        if out.contains("{data}") {
            out = out.replace("{data}", &self.data().unwrap_or_default().to_string_lossy());
        }
        if out.contains("{root}") {
            out = out.replace("{root}", &self.root().to_string_lossy());
        }
        for (k, v) in [
            ("{duckstationdir}", duckstation), ("{xdgconfig}", config), ("{xdgdata}", data),
            ("{documents}", paths::documents()), ("{home}", home),
        ] {
            out = out.replace(k, &v.to_string_lossy());
        }
        out
    }

    /// The folder it reads a requirement's files from, when known.
    pub fn bios_dir(&self, requirement: &str) -> Option<PathBuf> {
        let t = self.profile()?.bios.get(requirement)?;
        Some(PathBuf::from(self.expand(t)))
    }

    /// Whether it already installed a requirement's firmware.
    pub fn firmware_installed(&self, requirement: &str) -> bool {
        self.profile()
            .and_then(|p| p.firmware.as_ref())
            .is_some_and(|f| f.requirement == requirement && Path::new(&self.expand(&f.installed)).exists())
    }

    /// Fills in a libretro core for each console that lacks one.
    pub fn find_cores(&mut self) {
        let Some(p) = self.profile() else { return };
        let dirs = core_dirs(self);
        for (console, names) in &p.cores {
            if self.cores.get(console).is_some_and(|c| c.is_file()) {
                continue;
            }
            let found = names.iter().flat_map(|n| dirs.iter().map(move |d| d.join(core_file(n)))).find(|p| p.is_file());
            if let Some(f) = found {
                self.cores.insert(console.clone(), f);
            }
        }
    }

    /// The command that runs a game, without any preparation.
    pub fn command(&self, console: &str, rom: &Path) -> Option<Invocation> {
        let core = self.cores.get(console).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = self.work_dir.clone().filter(|d| !d.as_os_str().is_empty()).or_else(|| rom.parent().map(Path::to_path_buf));
        let args = command::build(&self.args, &rom.to_string_lossy(), |a| self.expand(a).replace("{core}", &core));
        self.invocation(args, dir)
    }

    /// The command that opens the emulator on its own, to configure it.
    pub fn open(&self) -> Option<Invocation> {
        self.invocation(vec![], None)
    }

    pub(crate) fn invocation(&self, args: Vec<String>, dir: Option<PathBuf>) -> Option<Invocation> {
        let (program, mut all) = self.target.resolve()?;
        let mut env = self.env.clone();
        if let Target::Flatpak(_) = self.target {
            // The sandbox does not inherit variables given to `flatpak run`.
            let at = all.len() - 1;
            all.splice(at..at, std::mem::take(&mut env).into_iter().map(|(k, v)| format!("--env={k}={v}")));
        }
        all.extend(args);
        Some(Invocation { program, args: all, env, dir })
    }
}

/// The file name of a libretro core.
fn core_file(name: &str) -> String {
    let ext = if cfg!(windows) { "dll" } else if cfg!(target_os = "macos") { "dylib" } else { "so" };
    format!("{name}_libretro.{ext}")
}

/// Where RetroArch looks for its cores.
fn core_dirs(e: &Emulator) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = e.data().map(|d| d.join("cores")).into_iter().collect();
    if cfg!(target_os = "linux") && matches!(e.target, Target::Program(_)) {
        dirs.extend(["/usr/lib/libretro", "/usr/lib64/libretro", "/usr/lib/x86_64-linux-gnu/libretro"].map(PathBuf::from));
    }
    dirs
}

/// A command ready to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub dir: Option<PathBuf>,
}

impl Invocation {
    /// Puts an argument before the emulator's others.
    pub(crate) fn add_first(&mut self, target: &Target, arg: String) {
        let at = match target {
            Target::Program(_) => 0,
            // What comes before is Flatpak's.
            Target::Flatpak(id) => self.args.iter().position(|a| a == id).map_or(0, |i| i + 1),
        };
        self.args.insert(at, arg);
    }

    /// The process to start.
    pub fn to_command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args).envs(&self.env);
        if let Some(d) = self.dir.as_ref().filter(|d| d.is_dir()) {
            c.current_dir(d);
        }
        c
    }
}

impl std::fmt::Display for Invocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (k, v) in &self.env {
            write!(f, "{k}={} ", command::quote(v))?;
        }
        write!(f, "{}", command::quote(&self.program.to_string_lossy()))?;
        self.args.iter().try_for_each(|a| write!(f, " {}", command::quote(a)))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn builds_the_command() {
        let mut e = Emulator::from_profile(catalog::profile("pcsx2").unwrap(), Target::Program("sh".into()));
        e.env.insert("A".into(), "b c".into());
        let i = e.command("ps2", Path::new("/r/My Game.iso")).unwrap();
        assert!(i.to_string().starts_with("A=\"b c\" ") && i.to_string().ends_with("sh -batch -nogui -fullscreen -- \"/r/My Game.iso\""), "{i}");
        assert_eq!(i.dir.as_deref(), Some(Path::new("/r")));
    }

    #[test]
    fn retroarch_needs_a_core_per_console() {
        let d = tempfile::tempdir().unwrap();
        let core = d.path().join("snes9x_libretro.so");
        std::fs::write(&core, "").unwrap();
        let mut e = Emulator::from_profile(catalog::profile("retroarch").unwrap(), Target::Program("sh".into()));
        e.cores = BTreeMap::from([("snes".into(), core.clone())]);
        assert_eq!(e.problem(Some("snes")), None);
        assert!(e.problem(Some("gba")).unwrap().contains("GBA"));
        let i = e.command("snes", Path::new("/r/a.sfc")).unwrap();
        assert_eq!(i.args, ["-f", "-L", &core.to_string_lossy(), "/r/a.sfc"]);
    }

    #[test]
    fn full_screen_comes_and_goes() {
        for p in catalog::all().iter().filter(|p| p.fullscreen_arg().is_some()) {
            let mut e = Emulator::from_profile(p, Target::default());
            assert_eq!(e.fullscreen(), Some(true), "{}", p.id);
            e.set_fullscreen(false);
            assert!(e.fullscreen() == Some(false) && !e.args.contains("ull"), "{}: {}", p.id, e.args);
            e.set_fullscreen(true);
            assert_eq!(e.args, p.default_args());
        }
        let mut e = Emulator::from_profile(catalog::profile("mgba").unwrap(), Target::default());
        e.args = "-foo \"a  b\" {rom}".into();
        assert_eq!(e.fullscreen(), Some(false));
        e.set_fullscreen(true);
        assert_eq!(e.args, "-f -foo \"a  b\" {rom}");
        assert_eq!(Emulator::custom("x").fullscreen(), None);
    }

    #[test]
    fn missing_program_is_a_problem() {
        let e = Emulator::from_profile(catalog::profile("pcsx2").unwrap(), Target::parse("/no/hay"));
        assert!(e.problem(None).unwrap().contains("/no/hay"));
        assert!(Emulator::custom("x").problem(None).is_some());
    }

    #[test]
    fn flatpaks_keep_their_own_folders() {
        let e = Emulator::from_profile(catalog::profile("pcsx2").unwrap(), Target::parse("flatpak run net.pcsx2.PCSX2"));
        assert!(e.data().unwrap().ends_with(".var/app/net.pcsx2.PCSX2/config/PCSX2"));
        assert!(e.bios_dir("ps2.bios").unwrap().ends_with("PCSX2/bios"));
    }

    #[test]
    fn portable_installs() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("duckstation-qt");
        std::fs::write(&exe, "").unwrap();
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut e = Emulator::from_profile(catalog::profile("duckstation").unwrap(), Target::Program(exe));
        assert_ne!(e.data().unwrap(), d.path());
        std::fs::write(d.path().join("portable.txt"), "").unwrap();
        assert_eq!(e.data().unwrap(), d.path());
        e.data_dir = Some("/other".into());
        assert_eq!(e.bios_dir("ps1.bios").unwrap(), Path::new("/other/bios"));
    }
}

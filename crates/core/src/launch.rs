//! Everything between choosing a game and having a command to run.

use crate::{command, console, emulator::{Emulator, Invocation}, prepare, requirements::{self, Requirement}, store::Game};
use anyhow::{Context, Result, anyhow};
use std::path::{Path, PathBuf};

/// Why a game cannot start.
#[derive(Debug)]
pub enum Refusal {
    /// The user must configure something first; the interface takes them to
    /// this console's settings.
    Setup { console: String, message: String },
    Other(anyhow::Error),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Setup { message, .. } => f.write_str(message),
            Refusal::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl From<anyhow::Error> for Refusal {
    fn from(e: anyhow::Error) -> Self {
        Refusal::Other(e)
    }
}

/// How a console's BIOS or firmware stands with one emulator.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub requirement: &'static str,
    pub ok: bool,
    /// Whether a game can start without it: EmuHub does not know where this
    /// emulator keeps its own copy, so it can only warn.
    pub blocks: bool,
    pub detail: String,
}

/// Checks what a console needs against the emulator that would run it.
pub fn requirements(console: &str, e: Option<&Emulator>) -> Vec<(&'static Requirement, Status)> {
    requirements::for_console(console).map(|r| (r, status(r, e))).collect()
}

fn status(r: &'static Requirement, e: Option<&Emulator>) -> Status {
    let st = |ok, blocks, detail| Status { requirement: r.id, ok, blocks, detail };
    if let Some(e) = e {
        if e.firmware_installed(r.id) {
            return st(true, false, format!("Ya instalado en {}", e.name));
        }
        if let Some(n) = e.bios_dir(r.id).and_then(|d| r.check(&d).ok()).map(|f| f.len()) {
            return st(true, false, format!("{} ya tiene {}", e.name, files(n)));
        }
    }
    let known = e.is_some_and(|e| e.bios_dir(r.id).is_some() || e.profile().is_some_and(|p| p.firmware.is_some()));
    match r.check(&r.dir()) {
        Ok(f) => st(true, false, files(f.len())),
        Err(err) => st(false, known, err.to_string()),
    }
}

fn files(n: usize) -> String {
    if n == 1 { "1 archivo válido".into() } else { format!("{n} archivos válidos") }
}

/// Checks everything a game needs, without touching anything.
pub fn can_play<'a>(g: &Game, e: Option<&'a Emulator>) -> Result<&'a Emulator, Refusal> {
    let refuse = |message: String| Refusal::Setup { console: g.console.clone(), message };
    let short = console(&g.console).map_or(g.console.as_str(), |c| c.short);
    if !g.path.exists() {
        return Err(anyhow!("no se encuentra el juego: {}", g.path.display()).into());
    }
    let e = e.ok_or_else(|| refuse(format!("Añade un emulador para jugar a {short}")))?;
    if let Some(p) = e.problem(Some(&g.console)) {
        return Err(refuse(format!("{}: {p}", e.name)));
    }
    match requirements(&g.console, Some(e)).into_iter().find(|(_, st)| !st.ok && st.blocks) {
        Some((r, st)) => Err(refuse(format!("{}: {}", r.label, st.detail))),
        None => Ok(e),
    }
}

/// Checks a game and returns the command to run. It also copies BIOS files
/// where the emulator looks for them, installs firmware on first use and
/// prepares the emulator's configuration.
///
/// `installing` is called with the emulator's name before a firmware
/// installation, which takes a while and shows the emulator's own windows.
pub fn prepare_game(g: &Game, e: Option<&Emulator>, installing: impl Fn(&str)) -> Result<Invocation, Refusal> {
    let e = can_play(g, e)?;
    for (r, _) in requirements(&g.console, Some(e)) {
        provide(r, e, &installing)?;
    }
    // A room that ended badly may have left its gamepad assignment behind.
    prepare::restore_seats(e)?;
    prepare::prepare(e)?;
    let refuse = || Refusal::Setup { console: g.console.clone(), message: format!("No se puede abrir {}", e.name) };
    e.command(&g.console, &g.path).ok_or_else(refuse)
}

/// Gives the emulator the user's BIOS or firmware if it lacks it.
fn provide(r: &Requirement, e: &Emulator, installing: &impl Fn(&str)) -> Result<()> {
    let Ok(files) = r.check(&r.dir()) else { return Ok(()) };
    if let Some(dir) = e.bios_dir(r.id) {
        copy_missing(&files, &dir).with_context(|| format!("no se pudo copiar {}", r.label))?;
    }
    let Some(f) = e.profile().and_then(|p| p.firmware.as_ref()).filter(|f| f.requirement == r.id) else { return Ok(()) };
    if e.firmware_installed(r.id) {
        return Ok(());
    }
    installing(&e.name);
    let package = files[0].to_string_lossy();
    let args = command::split(&f.install).iter().map(|a| e.expand(a).replace("{file}", &package)).collect();
    let run = e.invocation(args, None).context("no se encuentra el emulador")?.to_command().status();
    if !e.firmware_installed(r.id) {
        let why = run.err().map(|x| format!(": {x}")).unwrap_or_default();
        return Err(anyhow!("{} no terminó de instalar el firmware{why}", e.name));
    }
    Ok(())
}

/// Copies files into a folder, skipping ones already there with the same
/// size.
fn copy_missing(files: &[PathBuf], dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for f in files {
        let dst = dir.join(f.file_name().unwrap_or_default());
        if dst.metadata().map(|m| m.len()).ok() != Some(f.metadata()?.len()) {
            std::fs::copy(f, dst)?;
        }
    }
    Ok(())
}

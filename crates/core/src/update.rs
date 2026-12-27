//! Keeping EmuHub up to date from its GitHub releases.
//!
//! Every release publishes `latest.json`, which names the program of each
//! platform with its size and SHA-256. GitHub serves the newest one at a
//! fixed address, so checking needs neither its API nor a server of ours.
//! The names and the format are the same since EmuHub 0.2, so those copies
//! update to this one too.

use crate::download;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::{Path, PathBuf}, time::{Duration, Instant}};

/// `latest.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub files: BTreeMap<String, File>,
}

/// One platform's program in a release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct File {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

/// Each platform's key in [`Release::files`] and the name of its program.
/// The names carry no version, so `releases/latest/download/<name>` always
/// links the newest.
pub const ASSETS: [(&str, &str); 4] = [
    ("linux-amd64", "EmuHub-linux-x86_64"),
    ("windows-amd64", "EmuHub-windows-x64.exe"),
    ("darwin-arm64", "EmuHub-macos-arm64.zip"),
    ("darwin-amd64", "EmuHub-macos-amd64.zip"),
];

/// This build's key in [`Release::files`].
pub fn platform() -> String {
    let os = if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        a => a,
    };
    format!("{os}-{arch}")
}

/// Reads a release version such as `v1.2.3`. Anything else, like a
/// development build, is not a release.
pub fn parse_version(v: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = v
        .strip_prefix('v')?
        .split('.')
        .map(|p| p.parse::<u32>().ok().filter(|n| n.to_string() == p))
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a > b)
}

/// Checks and installs the releases of one GitHub repository.
#[derive(Debug, Clone)]
pub struct Updater {
    /// `https://github.com/<owner>/<name>`, or another server for tests.
    pub base: String,
    /// The version running.
    pub current: String,
}

impl Updater {
    /// Whether this build can update itself: only releases know their
    /// version.
    pub fn enabled(&self) -> bool {
        parse_version(&self.current).is_some()
    }

    /// The newest release's web page.
    pub fn page(&self) -> String {
        format!("{}/releases/latest", self.base)
    }

    /// The newest release, when it is newer than this one and has a program
    /// for this platform.
    pub fn latest(&self) -> Result<Option<(String, File)>> {
        let url = format!("{}/releases/latest/download/latest.json", self.base);
        let b = download::get(&url, 1 << 20).context("no se pudo consultar si hay versiones nuevas")?;
        let mut r: Release = serde_json::from_slice(&b).context("la descripción de la última versión no es válida")?;
        if !newer(&r.version, &self.current) {
            return Ok(None);
        }
        // Another platform may be published first (macOS is built by hand).
        Ok(r.files.remove(&platform()).map(|f| (r.version, f)))
    }

    /// Downloads a release's program and puts it in place of the running
    /// one. Returns the program to start; see [`restart`].
    pub fn install(&self, version: &str, f: &File, progress: impl FnMut(u64)) -> Result<PathBuf> {
        if parse_version(version).is_none() || f.name.is_empty() || f.name.contains(['/', '\\']) {
            bail!("la versión publicada no es válida");
        }
        let exe = std::env::current_exe()?.canonicalize()?;
        // An AppImage is replaced whole, not the file inside its mount.
        let target = target(&exe);
        let dir = target.parent().context("ruta sin carpeta")?;
        let tmp = dir.join(format!(".emuhub-update-{}", f.name));
        let url = format!("{}/releases/download/{version}/{}", self.base, f.name);
        let done = download::file(&url, &tmp, f.size, &f.sha256, progress).and_then(|()| replace(&target, &tmp));
        if done.is_ok() || done.as_ref().is_err_and(|e| !resumable(e)) {
            let _ = std::fs::remove_file(&tmp);
        }
        done.map_err(|e| {
            let denied = e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
            if denied {
                e.context(format!("EmuHub no puede escribir en {}; descarga la versión nueva a mano o mueve EmuHub a una carpeta tuya", dir.display()))
            } else {
                e
            }
        })?;
        Ok(exe)
    }
}

fn resumable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>().is_none()
}

/// What an update replaces: the program, or on macOS the `EmuHub.app` that
/// contains it.
fn target(exe: &Path) -> PathBuf {
    let app = exe.ancestors().nth(3).filter(|a| cfg!(target_os = "macos") && a.extension().is_some_and(|e| e == "app"));
    app.unwrap_or(exe).to_path_buf()
}

fn beside(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

#[cfg(target_os = "macos")]
fn replace(target: &Path, new: &Path) -> Result<()> {
    if target.extension().is_none_or(|e| e != "app") {
        bail!("esta copia de EmuHub no está dentro de EmuHub.app; descarga la versión nueva a mano");
    }
    let stage = target.with_file_name(".emuhub-update-app");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    // ditto keeps the bundle's symlinks and signature.
    let ok = std::process::Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(new).arg(&stage).status()?.success();
    let app = stage.join("EmuHub.app");
    if !ok || !app.is_dir() {
        let _ = std::fs::remove_dir_all(&stage);
        bail!("la versión descargada no contiene EmuHub.app");
    }
    let old = beside(target, ".old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(target, &old)?;
    if let Err(e) = std::fs::rename(&app, target) {
        std::fs::rename(&old, target)?;
        return Err(e.into());
    }
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// The running program keeps its open copy of the old file.
#[cfg(all(unix, not(target_os = "macos")))]
fn replace(target: &Path, new: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(new, PermissionsExt::from_mode(0o755))?;
    Ok(std::fs::rename(new, target)?)
}

/// A running program cannot be overwritten or deleted, but it can be
/// renamed; [`cleanup`] deletes it on the next start.
#[cfg(windows)]
fn replace(target: &Path, new: &Path) -> Result<()> {
    let old = beside(target, ".old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(target, &old)?;
    if let Err(e) = std::fs::rename(new, target) {
        std::fs::rename(&old, target)?;
        return Err(e.into());
    }
    Ok(())
}

/// Removes what a previous update left behind.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe().and_then(|e| e.canonicalize()) {
        let old = beside(&target(&exe), ".old");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::remove_dir_all(&old);
    }
}

/// Tells a new EmuHub which process it replaces, so it waits for that one to
/// close: it would otherwise hand the start over to the closing one.
const WAIT: &str = "EMUHUB_UPDATED_FROM";

/// Starts the updated program with the same arguments. The caller then
/// quits.
pub fn restart(exe: &Path) -> Result<()> {
    std::process::Command::new(exe).args(std::env::args_os().skip(1)).env(WAIT, std::process::id().to_string()).spawn()?;
    Ok(())
}

/// Waits, for a while at most, until the EmuHub this one replaces has
/// closed.
pub fn wait_for_previous() {
    let Some(pid) = std::env::var(WAIT).ok().and_then(|p| p.parse::<u32>().ok()).filter(|p| *p > 0) else { return };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) && running(pid) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(unix)]
fn running(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    let r = unsafe { libc::kill(pid as i32, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
fn running(pid: u32) -> bool {
    use windows_sys::Win32::{Foundation::{CloseHandle, WAIT_TIMEOUT}, System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject}};
    // SAFETY: the handle is checked before use and closed once.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let r = WaitForSingleObject(h, 0);
        CloseHandle(h);
        r == WAIT_TIMEOUT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::tests::serve;

    #[test]
    fn versions() {
        for (a, b, want) in [
            ("v0.2.0", "v0.1.0", true), ("v0.10.0", "v0.9.9", true), ("v1.0.0", "v0.99.99", true),
            ("v0.1.0", "v0.1.0", false), ("v0.1.0", "v0.2.0", false), ("v0.2.0", "dev", false),
            ("v0.2.0-rc1", "v0.1.0", false), ("0.2.0", "v0.1.0", false), ("v0.02.0", "v0.1.0", false), ("v1.2", "v0.1.0", false),
        ] {
            assert_eq!(newer(a, b), want, "{a} {b}");
        }
    }

    #[test]
    fn latest_release() {
        let me = platform();
        let base = serve(move |p, _| match p {
            "/releases/latest/download/latest.json" => {
                (200, format!(r#"{{"version":"v0.3.0","files":{{"{me}":{{"name":"EmuHub-x","sha256":"00","size":10}}}}}}"#).into_bytes())
            }
            _ => (404, vec![]),
        });
        let u = |v: &str| Updater { base: base.clone(), current: v.into() };
        assert_eq!(u("v0.2.0").latest().unwrap().unwrap().1.name, "EmuHub-x");
        assert_eq!(u("v0.3.0").latest().unwrap(), None);
        assert!(!u("dev").enabled());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn replaces_the_program() {
        let d = tempfile::tempdir().unwrap();
        let (t, n) = (d.path().join("emuhub"), d.path().join("new"));
        std::fs::write(&t, "old").unwrap();
        std::fs::write(&n, "new").unwrap();
        replace(&t, &n).unwrap();
        assert_eq!(std::fs::read(&t).unwrap(), b"new");
        assert!(crate::paths::is_program(&t));
    }
}

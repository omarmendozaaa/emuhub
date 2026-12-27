//! The programs rooms need: Sunshine to host and Moonlight to join. EmuHub
//! downloads them when they are first needed; see
//! [`emuhub_core::packages`].

use emuhub_core::{Target, packages::Shelf, paths};
use std::{ffi::OsString, path::{Path, PathBuf}};

/// One of the programs.
#[derive(Debug, PartialEq)]
pub struct ToolInfo {
    /// Its id among EmuHub's packages.
    pub id: &'static str,
    pub name: &'static str,
    /// What it is for, in the settings.
    pub purpose: &'static str,
    pub website: &'static str,
}

pub static SUNSHINE: ToolInfo = ToolInfo {
    id: "sunshine",
    name: "Sunshine",
    purpose: "Para abrir salas: comparte tu pantalla con tus amigos.",
    website: "https://app.lizardbyte.dev/Sunshine/",
};

pub static MOONLIGHT: ToolInfo = ToolInfo {
    id: "moonlight",
    name: "Moonlight",
    purpose: "Para entrar en las salas de tus amigos: recibe su pantalla.",
    website: "https://moonlight-stream.org",
};

impl ToolInfo {
    /// The program: the one the user chose, or else EmuHub's.
    pub fn find(&self, chosen: &str) -> Option<Tool> {
        self.find_in(chosen, &Shelf::ours())
    }

    fn find_in(&self, chosen: &str, shelf: &Shelf) -> Option<Tool> {
        if !chosen.trim().is_empty() {
            let target = Target::parse(chosen);
            return target.resolve().map(|_| Tool { target, root: None });
        }
        // An unpacked AppImage looks for its files from the folder it was
        // unpacked in.
        let root = shelf.folder(self.id).join("squashfs-root");
        Some(Tool { target: Target::Program(shelf.program(self.id)?), root: Some(root).filter(|r| r.is_dir()) })
    }
}

/// An installed program and how to start it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub target: Target,
    /// Working directory, when it needs one.
    root: Option<PathBuf>,
}

impl Tool {
    /// A command with these arguments and environment. `dir` is a folder the
    /// program must reach, even from inside a Flatpak.
    pub(crate) fn command(&self, args: &[&str], env: &[(&str, &Path)], dir: Option<&Path>) -> Option<tokio::process::Command> {
        let (exe, base) = self.target.resolve()?;
        let mut cmd = tokio::process::Command::new(&exe);
        match &self.target {
            Target::Flatpak(id) => {
                cmd.args(["run", "--die-with-parent"]);
                let opt = |name: &str, value: &Path| -> OsString {
                    let mut o = OsString::from(name);
                    o.push(value);
                    o
                };
                cmd.args(env.iter().map(|(k, v)| opt(&format!("--env={k}="), v)));
                cmd.args(dir.map(|d| opt("--filesystem=", d)));
                cmd.arg(id);
            }
            Target::Program(_) => {
                cmd.args(base).envs(env.iter().copied());
                // A portable program keeps its files where it runs.
                if let Some(d) = self.root.as_deref().or(exe.parent().filter(|_| cfg!(windows))) {
                    cmd.current_dir(d);
                }
            }
        }
        cmd.args(args).stdin(std::process::Stdio::null());
        quiet(&mut cmd);
        Some(cmd)
    }

    /// Where this Moonlight saves the hosts it has met, if that is a file.
    pub(crate) fn moonlight_settings(&self) -> Option<PathBuf> {
        const FOLDER: &str = "Moonlight Game Streaming Project";
        match &self.target {
            Target::Flatpak(id) => Some(paths::home().join(".var/app").join(id).join("config").join(FOLDER).join("Moonlight.conf")),
            Target::Program(_) if cfg!(target_os = "linux") => Some(paths::xdg_config().join(FOLDER).join("Moonlight.conf")),
            // The portable build keeps them next to the program.
            Target::Program(p) if cfg!(windows) => {
                let dir = p.parent()?;
                dir.join("portable.dat").is_file().then(|| dir.join(FOLDER).join("Moonlight.ini"))
            }
            _ => None,
        }
    }
}

/// Makes sure the program does not outlive EmuHub: a Sunshine left behind
/// would keep sharing the screen.
#[cfg(target_os = "linux")]
fn quiet(cmd: &mut tokio::process::Command) {
    // SAFETY: prctl is async-signal-safe and touches no memory of ours.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
}

/// Keeps console programs from opening a terminal.
#[cfg(windows)]
fn quiet(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(any(windows, target_os = "linux")))]
fn quiet(_: &mut tokio::process::Command) {}

/// Asks a program to close, and makes it after a while.
pub(crate) async fn finish(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: the child has not been waited for, so the pid is its own.
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        if tokio::time::timeout(std::time::Duration::from_secs(4), child.wait()).await.is_ok() {
            return;
        }
    }
    let _ = child.kill().await;
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn builds_commands() {
        let args = |c: tokio::process::Command| {
            c.as_std().get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
        };
        let d = tempfile::tempdir().unwrap();
        let none = Shelf::at(d.path());
        assert_eq!(SUNSHINE.find_in("", &none), None);
        let sh = SUNSHINE.find_in("sh", &none).unwrap();
        let c = sh.command(&["a.conf"], &[("CONFIGURATION_DIRECTORY", Path::new("/d"))], Some(Path::new("/d"))).unwrap();
        assert_eq!(args(c), "a.conf");
        assert_eq!(SUNSHINE.find_in("/no/hay", &none), None);
        assert!(sh.moonlight_settings().unwrap().ends_with("Moonlight Game Streaming Project/Moonlight.conf"));
        let pak = Tool { target: Target::Flatpak("a.b.C".into()), root: None };
        assert!(pak.moonlight_settings().unwrap().ends_with(".var/app/a.b.C/config/Moonlight Game Streaming Project/Moonlight.conf"));
        if let Some(c) = pak.command(&["x"], &[("K", Path::new("/v"))], Some(Path::new("/d"))) {
            assert_eq!(args(c), "run --die-with-parent --env=K=/v --filesystem=/d a.b.C x");
        }
    }
}

//! The programs rooms need, which the user installs: Sunshine to host and
//! Moonlight to join.

use emuhub_core::{Target, catalog::Find, detect::{Source, System}, paths};
use std::{ffi::OsString, path::{Path, PathBuf}};

/// One of the programs, and where it is usually found.
pub struct ToolInfo {
    pub name: &'static str,
    /// What it is for, in the settings.
    pub purpose: &'static str,
    pub website: &'static str,
    bin: &'static str,
    flatpak: &'static str,
    windows: &'static [&'static str],
    macos: &'static [&'static str],
    /// In the package older EmuHub versions downloaded: Linux, Windows.
    legacy: [&'static str; 2],
}

pub static SUNSHINE: ToolInfo = ToolInfo {
    name: "Sunshine",
    purpose: "Para crear salas: comparte el juego desde este equipo.",
    website: "https://app.lizardbyte.dev/Sunshine/",
    bin: "sunshine",
    flatpak: "dev.lizardbyte.app.Sunshine",
    windows: &["Sunshine/sunshine.exe"],
    macos: &[],
    legacy: ["sunshine/usr/bin/sunshine", "sunshine/Sunshine/sunshine.exe"],
};

pub static MOONLIGHT: ToolInfo = ToolInfo {
    name: "Moonlight",
    purpose: "Para unirte a salas: recibe el juego de otro equipo.",
    website: "https://moonlight-stream.org",
    bin: "moonlight",
    flatpak: "com.moonlight_stream.Moonlight",
    windows: &["Moonlight Game Streaming/Moonlight.exe"],
    macos: &["Moonlight.app/Contents/MacOS/Moonlight"],
    legacy: ["moonlight/AppRun", "moonlight/Moonlight.exe"],
};

impl ToolInfo {
    /// Finds the program: the one the user chose, or else an installed one.
    pub fn find(&self, chosen: &str, system: &System) -> Option<Tool> {
        if !chosen.trim().is_empty() {
            let target = Target::parse(chosen);
            return target.resolve().map(|_| Tool { target, root: None });
        }
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        let find = Find {
            bins: vec![self.bin.into(), format!("{}-qt", self.bin)],
            flatpak: Some(self.flatpak.into()),
            appimage: Some(self.bin.into()),
            windows: own(self.windows),
            macos: own(self.macos),
        };
        let legacy = self.legacy[cfg!(windows) as usize];
        let (target, source) = system.locate(&find, Some(legacy)).into_iter().next()?;
        // The unpacked AppImages of older versions look for their files from
        // the folder they were unpacked in.
        let root = match &target {
            Target::Program(p) if source == Source::Legacy => p.ancestors().nth(Path::new(legacy).components().count() - 1),
            _ => None,
        };
        Some(Tool { root: root.map(Path::to_path_buf), target })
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
        let sh = SUNSHINE.find("sh", &System::default()).unwrap();
        let c = sh.command(&["a.conf"], &[("CONFIGURATION_DIRECTORY", Path::new("/d"))], Some(Path::new("/d"))).unwrap();
        assert_eq!(args(c), "a.conf");
        assert_eq!(SUNSHINE.find("/no/hay", &System::default()), None);
        assert!(sh.moonlight_settings().unwrap().ends_with("Moonlight Game Streaming Project/Moonlight.conf"));
        let pak = Tool { target: Target::Flatpak("a.b.C".into()), root: None };
        assert!(pak.moonlight_settings().unwrap().ends_with(".var/app/a.b.C/config/Moonlight Game Streaming Project/Moonlight.conf"));
        if let Some(c) = pak.command(&["x"], &[("K", Path::new("/v"))], Some(Path::new("/d"))) {
            assert_eq!(args(c), "run --die-with-parent --env=K=/v --filesystem=/d a.b.C x");
        }
    }
}

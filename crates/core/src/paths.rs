//! Where things live on each system.

use std::path::{Path, PathBuf};

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The user's home folder.
pub fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env_path(var).unwrap_or_else(|| PathBuf::from("."))
}

/// `$XDG_CONFIG_HOME` or `~/.config`.
pub fn xdg_config() -> PathBuf {
    env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

/// `$XDG_DATA_HOME` or `~/.local/share`.
pub fn xdg_data() -> PathBuf {
    env_path("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
}

/// Where the library and settings are kept. The same folder every EmuHub
/// version has used.
pub fn config_dir() -> PathBuf {
    let base = if cfg!(windows) {
        env_path("APPDATA").unwrap_or_else(|| home().join("AppData/Roaming"))
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        xdg_config()
    };
    base.join("emuhub")
}

/// Per-user data that does not follow the user to other machines, such as
/// the rooms' working files.
pub fn data_dir() -> PathBuf {
    let base = if cfg!(windows) {
        env_path("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData/Local"))
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        xdg_data()
    };
    base.join("emuhub")
}

/// The Documents folder, which on Windows may be redirected (to OneDrive,
/// for example); DuckStation and PCSX2 look it up the same way.
#[cfg(windows)]
pub fn documents() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath}};
    let mut p = std::ptr::null_mut();
    // SAFETY: on success `p` is a NUL-terminated string to release with
    // CoTaskMemFree, which accepts null too.
    unsafe {
        let ok = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut p) == 0;
        let out = (ok && !p.is_null()).then(|| {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len)))
        });
        CoTaskMemFree(p as _);
        out.unwrap_or_else(|| home().join("Documents"))
    }
}

/// The Documents folder.
#[cfg(not(windows))]
pub fn documents() -> PathBuf {
    home().join("Documents")
}

/// Finds a program in `PATH`, or checks one given by path.
pub fn which(name: &str) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.components().count() > 1 {
        return is_program(direct).then(|| direct.to_path_buf());
    }
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".bat", ".cmd"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| !d.as_os_str().is_empty())
        .flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}"))))
        .find(|p| is_program(p))
}

/// Whether a path is a file that can be run.
pub fn is_program(p: &Path) -> bool {
    let Ok(m) = p.metadata() else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        m.is_file()
    }
}

/// Shows a folder in the file manager, creating it first if needed.
pub fn open_folder(dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    open_external(dir.as_os_str())
}

/// Opens a folder or a web address with the system's default program.
pub fn open_external(what: &std::ffi::OsStr) -> anyhow::Result<()> {
    let opener = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = std::process::Command::new(opener)
        .arg(what)
        .spawn()
        .map_err(|e| anyhow::anyhow!("no se pudo abrir {}: {e}", what.to_string_lossy()))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Writes a file aside and renames it into place, so a crash never leaves it
/// half written.
pub fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

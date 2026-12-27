//! `emuhub://` links: the page a room link opens hands them to the system,
//! which starts EmuHub with them.

use anyhow::Result;
use std::path::{Path, PathBuf};

const SCHEME: &str = "emuhub://";

/// The first room link among a program's arguments.
pub fn from_args(args: impl IntoIterator<Item = String>) -> Option<String> {
    args.into_iter().find(|a| a.get(..SCHEME.len()).is_some_and(|p| p.eq_ignore_ascii_case(SCHEME)))
}

/// Makes this EmuHub the program that opens `emuhub://` links. It runs on
/// every start, so the registration follows the program when it moves.
pub fn register() -> Result<()> {
    // An AppImage runs from a temporary mount; the image is what stays.
    let exe = match std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        Some(image) => PathBuf::from(image),
        None => std::env::current_exe()?,
    };
    register_scheme(&exe)
}

#[cfg(target_os = "linux")]
fn register_scheme(exe: &Path) -> Result<()> {
    use std::process::Command;
    // A hidden entry whose only job is to open links, so it does not clash
    // with one the user or a package created.
    const FILE: &str = "emuhub-link.desktop";
    const MIME: &str = "x-scheme-handler/emuhub";
    let dir = crate::paths::xdg_data().join("applications");
    let path = dir.join(FILE);
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=EmuHub\nComment=Abre los enlaces de sala de EmuHub\nExec={} %u\nIcon=emuhub\nNoDisplay=true\nTerminal=false\nMimeType={MIME};\n",
        desktop_quote(&exe.to_string_lossy())
    );
    let default = Command::new("xdg-mime").args(["query", "default", MIME]).output();
    let is_default = default.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == FILE);
    if is_default && std::fs::read_to_string(&path).is_ok_and(|old| old == entry) {
        return Ok(());
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&path, entry)?;
    // Best effort: without them some desktops find the entry anyway.
    let _ = Command::new("update-desktop-database").arg(&dir).output();
    let _ = Command::new("xdg-mime").args(["default", FILE, MIME]).output();
    Ok(())
}

/// Quotes a path for an Exec line, as the desktop entry specification asks.
#[cfg(target_os = "linux")]
fn desktop_quote(s: &str) -> String {
    if !s.contains([' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`', '%']) {
        return s.to_string();
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                out.push_str(r"\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// Registers the scheme for this user only, which needs no administrator
/// rights.
#[cfg(windows)]
fn register_scheme(exe: &Path) -> Result<()> {
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (k, _) = user.create_subkey(r"Software\Classes\emuhub")?;
    k.set_value("", &"URL:EmuHub")?;
    k.set_value("URL Protocol", &"")?;
    let (cmd, _) = k.create_subkey(r"shell\open\command")?;
    Ok(cmd.set_value("", &format!("\"{}\" \"%1\"", exe.display()))?)
}

/// On macOS the scheme is declared in the app's Info.plist.
#[cfg(not(any(windows, target_os = "linux")))]
fn register_scheme(_: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_link() {
        let args = |v: &[&str]| from_args(v.iter().map(|s| s.to_string()));
        assert_eq!(args(&["-x", "EmuHub://join/abc"]).as_deref(), Some("EmuHub://join/abc"));
        assert_eq!(args(&["https://x", "ñ"]), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn quotes_paths() {
        assert_eq!(desktop_quote("/opt/emuhub"), "/opt/emuhub");
        assert_eq!(desktop_quote("/a b/100%"), "\"/a b/100%%\"");
        assert_eq!(desktop_quote("/a$b"), r#""/a\\$b""#);
    }
}

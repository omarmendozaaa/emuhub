//! The guests' gamepads, which this computer has to make up: on Windows with
//! the ViGEmBus driver, on Linux with a permission. Both are asked for once.

#[cfg(target_os = "linux")]
use anyhow::Context;
use anyhow::Result;
use emuhub_core::admin::Answer;
use std::path::Path;

/// The id of the driver among EmuHub's packages.
pub const DRIVER: &str = "vigembus";

/// Whether guests can have a gamepad here.
#[cfg(target_os = "linux")]
pub fn gamepads_ready() -> bool {
    std::fs::OpenOptions::new().write(true).open("/dev/uinput").is_ok()
}

#[cfg(windows)]
pub fn gamepads_ready() -> bool {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Services\ViGEmBus").is_ok()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn gamepads_ready() -> bool {
    false
}

/// The rules Sunshine's own packages install: whoever sits at the computer
/// may create input devices.
#[cfg(target_os = "linux")]
const RULES: &str = r#"# De EmuHub: deja crear los mandos de tus invitados a quien usa este equipo.
KERNEL=="uinput", SUBSYSTEM=="misc", OPTIONS+="static_node=uinput", GROUP="input", MODE="0660", TAG+="uaccess"
KERNEL=="uhid", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", IMPORT{parent}="HID_*"
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", ENV{HID_PHYS}=="libvirtualhid/uhid/*", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="input", KERNEL=="event*", ATTRS{phys}=="libvirtualhid/uhid/*", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", ENV{HID_NAME}=="Sunshine (libvirtualhid)*", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEMS=="input", ATTRS{name}=="Sunshine (libvirtualhid)*", GROUP="input", MODE="0660", TAG+="uaccess"
"#;

/// `$1` is where the system's settings are; the rules come as `$2`.
#[cfg(target_os = "linux")]
const SCRIPT: &str = r#"set -e
mkdir -p "$1/udev/rules.d" "$1/modules-load.d"
printf '%s' "$2" > "$1/udev/rules.d/60-emuhub.rules"
printf 'uinput\nuhid\n' > "$1/modules-load.d/emuhub.conf"
modprobe -a uinput uhid 2>/dev/null || true
udevadm control --reload-rules || true
udevadm trigger --property-match=DEVNAME=/dev/uinput --property-match=DEVNAME=/dev/uhid || true
"#;

/// Asks for what gamepads need. The system shows its own question, and this
/// waits for the answer.
#[cfg(target_os = "linux")]
pub fn allow_gamepads(_: Option<&Path>) -> Result<Answer> {
    use std::{process::{Command, Stdio}, time::Duration};
    let pkexec = emuhub_core::paths::which("pkexec").context("tu sistema no tiene pkexec para pedir permiso. Instala PolicyKit, o ejecuta «sudo usermod -aG input $USER» y vuelve a iniciar sesión")?;
    let out = Command::new(pkexec).args(["/bin/sh", "-c", SCRIPT, "emuhub", "/etc", RULES]).stdin(Stdio::null()).output()?;
    match out.status.code() {
        Some(0) => {}
        // Dismissed, or without anyone to ask.
        Some(126) => return Ok(Answer::Denied),
        Some(127) if out.stderr.is_empty() || String::from_utf8_lossy(&out.stderr).contains("uthoriz") => return Ok(Answer::Denied),
        _ => anyhow::bail!("no se pudo dar el permiso: {}", String::from_utf8_lossy(&out.stderr).trim()),
    }
    for _ in 0..15 {
        if gamepads_ready() {
            return Ok(Answer::Done);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(Answer::Restart)
}

#[cfg(windows)]
pub fn allow_gamepads(installer: Option<&Path>) -> Result<Answer> {
    let installer = anyhow::Context::context(installer, "falta el instalador de los mandos")?;
    emuhub_core::admin::install(installer, "EmuHub-ViGEmBus.exe", "/exenoui /qn /norestart", gamepads_ready)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn allow_gamepads(_: Option<&Path>) -> Result<Answer> {
    anyhow::bail!("este equipo no puede crear los mandos de tus invitados")
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn writes_the_rules() {
        let d = tempfile::tempdir().unwrap();
        // Without the tools that touch the system.
        let bin = d.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        for t in ["modprobe", "udevadm"] {
            std::fs::write(bin.join(t), "#!/bin/sh\nexit 1\n").unwrap();
            std::fs::set_permissions(bin.join(t), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        let etc = d.path().join("etc");
        let ok = std::process::Command::new("/bin/sh")
            .args(["-c", SCRIPT, "emuhub", etc.to_str().unwrap(), RULES])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .status()
            .unwrap();
        assert!(ok.success());
        assert_eq!(std::fs::read_to_string(etc.join("udev/rules.d/60-emuhub.rules")).unwrap(), RULES);
        assert_eq!(std::fs::read_to_string(etc.join("modules-load.d/emuhub.conf")).unwrap(), "uinput\nuhid\n");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use emuhub_core::packages::{List, Shelf};

    /// Changes the system: only for CI, where nobody has to accept anything.
    #[test]
    #[ignore = "instala un controlador"]
    fn real_driver() {
        let d = tempfile::tempdir().unwrap();
        let list = List::load();
        let file = Shelf::at(d.path()).download(list.get(DRIVER).unwrap(), &mut |_| true).unwrap();
        println!("antes: {}", gamepads_ready());
        assert_eq!(allow_gamepads(Some(&file)).unwrap(), Answer::Done);
        assert!(gamepads_ready());
    }
}

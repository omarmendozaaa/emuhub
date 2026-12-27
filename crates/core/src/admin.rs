//! Installers of parts of the system: the user has to allow them, once, in
//! a question that the system asks by itself.

use anyhow::Result;
use std::path::Path;

/// What the user or the system answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// The user said no, or closed the question.
    Denied,
    /// It will work after restarting the computer.
    Restart,
}

/// Runs an installer as administrator and waits for it. `name` is how it
/// appears in the question, and `ready` tells whether it did its part.
#[cfg(windows)]
pub fn install(installer: &Path, name: &str, args: &str, ready: impl Fn() -> bool) -> Result<Answer> {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    // Downloads are not kept as programs.
    let exe = std::env::temp_dir().join(name);
    std::fs::copy(installer, &exe)?;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file, args) = (wide("runas".as_ref()), wide(exe.as_os_str()), wide(args.as_ref()));
    // SAFETY: the structure is plain data, its strings outlive the call, and
    // the process it gives is checked and closed once.
    let code = unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        (info.lpVerb, info.lpFile, info.lpParameters, info.lpDirectory) = (verb.as_ptr(), file.as_ptr(), args.as_ptr(), null());
        if ShellExecuteExW(&mut info) == 0 {
            let e = GetLastError();
            let _ = std::fs::remove_file(&exe);
            if e == ERROR_CANCELLED {
                return Ok(Answer::Denied);
            }
            anyhow::bail!("Windows no pudo abrir el instalador (error {e})");
        }
        let mut code = 0;
        if !info.hProcess.is_null() {
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
        }
        code
    };
    let _ = std::fs::remove_file(&exe);
    match code {
        _ if ready() => Ok(Answer::Done),
        // What Windows Installer calls "restart needed" and "restarting".
        0 | 3010 | 1641 => Ok(Answer::Restart),
        1602 => Ok(Answer::Denied),
        c => anyhow::bail!("el instalador terminó con el error {c}"),
    }
}

#[cfg(not(windows))]
pub fn install(_: &Path, _: &str, _: &str, _: impl Fn() -> bool) -> Result<Answer> {
    anyhow::bail!("solo hace falta en Windows")
}

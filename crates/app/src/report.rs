//! What goes wrong, where the user can find it. On Windows there is no
//! console: without this, an EmuHub that fails to open just closes.

use emuhub_core::paths;
use std::{any::Any, backtrace::Backtrace, fs::{self, File, OpenOptions}, io::{self, Write}, path::PathBuf};

/// A log larger than this starts over.
const MAX: u64 = 512 << 10;

fn path() -> PathBuf {
    paths::config_dir().join("emuhub.log")
}

/// Writes to the console, if there is one, and to a file.
struct Both(Option<File>);

impl Write for Both {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(b);
        if let Some(f) = &mut self.0 {
            let _ = f.write_all(b);
        }
        Ok(b.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn open() -> io::Result<File> {
    let path = path();
    fs::create_dir_all(path.parent().unwrap_or(&path))?;
    let big = path.metadata().is_ok_and(|m| m.len() > MAX);
    // Another EmuHub may be writing in it.
    let f = OpenOptions::new().create(true).append(true).open(path)?;
    if big {
        f.set_len(0)?;
    }
    Ok(f)
}

/// Starts keeping the log, panics included.
pub fn start() {
    let filter = env_logger::Env::default().default_filter_or("warn,emuhub=info,emuhub_core=info,emuhub_remote=info");
    env_logger::Builder::from_env(filter).target(env_logger::Target::Pipe(Box::new(Both(open().ok())))).init();
    log::info!("EmuHub {} en {} {}", crate::updates::VERSION, std::env::consts::OS, std::env::consts::ARCH);
    std::panic::set_hook(Box::new(|p| log::error!("{p}\n{}", Backtrace::force_capture())));
}

/// What a panic said.
pub fn words(p: &(dyn Any + Send)) -> String {
    let s = p.downcast_ref::<String>().map(String::as_str).or_else(|| p.downcast_ref::<&str>().copied());
    s.unwrap_or("error desconocido").to_string()
}

/// Tells the user why EmuHub cannot go on.
pub fn fatal(e: &anyhow::Error) {
    log::error!("{e:#}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("EmuHub no se pudo abrir")
        .set_description(format!("{}\n\nLos detalles están en {}", crate::ui::capital(&format!("{e:#}")), path().display()))
        .show();
}

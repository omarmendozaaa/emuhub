//! Keeping EmuHub up to date.

use crate::app::App;
use eframe::egui::ViewportCommand;
use emuhub_core::{store, update::{self, File, Updater}};
use std::{thread, time::Duration};

/// This build's version; "dev" when it is not a release.
pub const VERSION: &str = match option_env!("EMUHUB_VERSION") {
    Some(v) => v,
    None => "dev",
};

const EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub struct Updates {
    /// The newer version found, if any.
    pub found: Option<(String, File)>,
    pub checking: bool,
    /// Bytes downloaded, while installing.
    pub downloading: Option<u64>,
    /// When it was last looked for, in Unix seconds.
    pub checked: i64,
    pub error: String,
}

pub fn updater() -> Updater {
    // Another server can be used to try an update before publishing it.
    let base = option_env!("EMUHUB_RELEASES").unwrap_or("https://github.com/omarmendozaaa/emuhub");
    Updater { base: base.into(), current: VERSION.into() }
}

impl App {
    /// Looks for a new version shortly after starting and every few hours.
    pub fn watch_updates(&self) {
        if !updater().enabled() {
            return;
        }
        let tasks = self.tasks.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(5));
            loop {
                tasks.send(|app| app.check_updates());
                thread::sleep(EVERY);
            }
        });
    }

    pub fn check_updates(&mut self) {
        let u = &mut self.updates;
        if u.checking || u.downloading.is_some() {
            return;
        }
        u.checking = true;
        u.error.clear();
        self.spawn(|| {
            let r = updater().latest();
            move |app: &mut App| {
                let u = &mut app.updates;
                u.checking = false;
                u.checked = store::now();
                match r {
                    Ok(found) => u.found = found,
                    Err(e) => {
                        log::warn!("actualizaciones: {e:#}");
                        u.error = format!("{e:#}");
                    }
                }
            }
        });
    }

    /// Downloads the version found, puts it in place of this one and starts
    /// it. Not while a game or a room is open: restarting would close them.
    pub fn install_update(&mut self) {
        if self.running.is_some() || self.launching || self.room.open() {
            return self.fail("Cierra el juego o la sala antes de actualizar");
        }
        let Some((version, file)) = self.updates.found.clone() else { return };
        if self.updates.downloading.is_some() {
            return;
        }
        self.updates.downloading = Some(0);
        self.updates.error.clear();
        let tasks = self.tasks.clone();
        self.spawn(move || {
            let mut last = 0;
            let done = updater().install(&version, &file, |n| {
                if (n - last) * 200 > file.size {
                    last = n;
                    tasks.send(move |app| app.updates.downloading = Some(n));
                }
            });
            move |app: &mut App| {
                app.updates.downloading = None;
                // A game may have started while it was downloading.
                if done.is_ok() && (app.running.is_some() || app.launching || app.room.open()) {
                    app.updates.found = None;
                    return app.say("EmuHub se ha actualizado: la versión nueva se abrirá la próxima vez");
                }
                match done.map(|exe| update::restart(&exe)) {
                    Ok(Ok(())) => app.ctx.send_viewport_cmd(ViewportCommand::Close),
                    Ok(Err(_)) => app.fail("EmuHub se actualizó, pero no se pudo volver a abrir: ábrelo tú"),
                    Err(e) => {
                        app.updates.error = format!("{e:#}");
                        app.fail(format!("No se pudo actualizar: {e:#}"));
                    }
                }
            }
        });
    }
}

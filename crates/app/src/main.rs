//! EmuHub's window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod game;
mod glyphs;
mod images;
mod input;
mod room;
mod single;
mod sound;
mod theme;
mod ui;
mod updates;

use eframe::egui;
use emuhub_core::{Store, links, update};

/// Identifies EmuHub to the desktop and to its other instances.
const APP_ID: &str = "io.github.omarmendozaaa.emuhub";

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,emuhub=info,emuhub_core=info,emuhub_remote=info")).init();
    let link = links::from_args(std::env::args().skip(1));
    // After an update, the new EmuHub starts while the old one is closing.
    update::wait_for_previous();
    let Some(instance) = single::Instance::claim(link.as_deref()) else {
        return Ok(());
    };
    update::cleanup();
    let store = match Store::open() {
        Ok(s) => s,
        Err(e) => {
            // Without its library there is no window to show this in.
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("EmuHub")
                .set_description(format!("No se pudo abrir la biblioteca: {e:#}"))
                .show();
            return Err(e);
        }
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png"))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("EmuHub")
            .with_app_id(APP_ID)
            .with_icon(icon)
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([640.0, 400.0])
            .with_fullscreen(store.settings().fullscreen),
        ..Default::default()
    };
    let run = eframe::run_native("EmuHub", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, store, instance, link)))));
    run.map_err(|e| anyhow::anyhow!("no se pudo abrir la ventana: {e}"))
}

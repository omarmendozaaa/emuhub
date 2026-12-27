//! EmuHub's window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod game;
mod glyphs;
mod images;
mod input;
mod installs;
mod report;
mod room;
mod seats;
mod single;
mod sound;
mod theme;
mod ui;
mod updates;

use anyhow::Context;
use eframe::egui;
use emuhub_core::{Store, links, update};
use std::{cell::Cell, panic::catch_unwind, process::ExitCode, rc::Rc};

/// Identifies EmuHub to the desktop and to its other instances.
const APP_ID: &str = "io.github.omarmendozaaa.emuhub";

/// The window's size, where it fits.
const SIZE: [f32; 2] = [1440.0, 900.0];

fn main() -> ExitCode {
    report::start();
    let r = catch_unwind(run).unwrap_or_else(|p| Err(anyhow::anyhow!("error interno: {}", report::words(&*p))));
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report::fatal(&e);
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let link = links::from_args(std::env::args().skip(1));
    // After an update, the new EmuHub starts while the old one is closing.
    update::wait_for_previous();
    let Some(instance) = single::Instance::claim(link.as_deref()) else {
        return Ok(());
    };
    update::cleanup();
    let store = Store::open().context("no se pudo abrir la biblioteca")?;
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png"))?;
    let viewport = egui::ViewportBuilder::default()
        .with_title("EmuHub")
        .with_app_id(APP_ID)
        .with_icon(icon)
        .with_inner_size(SIZE)
        .with_min_inner_size([640.0, 400.0])
        .with_fullscreen(store.settings().fullscreen);
    // Whatever draws the window, what EmuHub starts with is used once.
    let start = Rc::new(Cell::new(Some((store, instance, link))));
    let mut problems = vec![];
    for (name, options) in renderers() {
        let options = eframe::NativeOptions { viewport: viewport.clone(), ..options };
        let taken = start.clone();
        let app = eframe::run_native(
            "EmuHub",
            options,
            Box::new(move |cc| {
                log::info!("ventana con {name}");
                let (store, instance, link) = taken.take().ok_or("EmuHub ya estaba en marcha")?;
                Ok(Box::new(app::App::new(cc, store, instance, link)))
            }),
        );
        let Err(e) = app else { return Ok(()) };
        log::warn!("{name}: {e}");
        problems.push(format!("{name}: {e}"));
        let left = start.take();
        if left.is_none() {
            break;
        }
        start.set(left);
    }
    anyhow::bail!("no se pudo abrir la ventana. {}", problems.join(". "))
}

/// The ways to draw the window, the best first.
fn renderers() -> Vec<(&'static str, eframe::NativeOptions)> {
    let opengl = ("OpenGL", eframe::NativeOptions { renderer: eframe::Renderer::Glow, ..Default::default() });
    #[cfg(windows)]
    {
        let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
        // The games need the fast one more.
        setup.power_preference = wgpu::PowerPreference::LowPower;
        let mut direct3d = eframe::NativeOptions { renderer: eframe::Renderer::Wgpu, ..Default::default() };
        direct3d.wgpu_options.wgpu_setup = setup.into();
        vec![("Direct3D 12", direct3d), opengl]
    }
    #[cfg(not(windows))]
    vec![opengl]
}

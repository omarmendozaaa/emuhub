//! Box art: read and shrunk away from the interface's thread, and kept only
//! while it is in use.

use eframe::egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureOptions, Vec2};
use emuhub_core::Game;
use image::{DynamicImage, imageops::FilterType};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex}, thread};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Cover,
    /// The cover, or the game's own art, blurred to fill the window.
    Backdrop,
}

type Key = (PathBuf, i64, Kind);

enum Slot {
    Loading,
    Failed,
    Ready(TextureHandle),
}

/// Requests, newest last: what is on the screen now matters more than what
/// scrolled away.
#[derive(Default)]
struct Queue {
    wanted: Mutex<Vec<Key>>,
    done: Mutex<Vec<(Key, Option<ColorImage>)>>,
    wake: Condvar,
}

/// How many pictures stay ready.
const KEEP: usize = 240;

pub struct Images {
    ctx: Context,
    queue: Arc<Queue>,
    slots: HashMap<Key, (Slot, u64)>,
}

impl Images {
    pub fn new(ctx: &Context) -> Self {
        let queue = Arc::new(Queue::default());
        for _ in 0..3 {
            let (q, ctx) = (queue.clone(), ctx.clone());
            thread::spawn(move || {
                loop {
                    let mut wanted = q.wanted.lock().unwrap();
                    let key = loop {
                        match wanted.pop() {
                            Some(k) => break k,
                            None => wanted = q.wake.wait(wanted).unwrap(),
                        }
                    };
                    drop(wanted);
                    let image = load(&key.0, key.2).inspect_err(|e| log::info!("{}: {e}", key.0.display())).ok();
                    q.done.lock().unwrap().push((key, image));
                    ctx.request_repaint();
                }
            });
        }
        Self { ctx: ctx.clone(), queue, slots: HashMap::new() }
    }

    /// Takes in what finished loading and forgets what is no longer used.
    pub fn update(&mut self) {
        let now = self.ctx.cumulative_frame_nr();
        for (key, image) in std::mem::take(&mut *self.queue.done.lock().unwrap()) {
            let slot = match image {
                Some(i) => {
                    let options = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
                    Slot::Ready(self.ctx.load_texture(key.0.to_string_lossy(), i, options))
                }
                None => Slot::Failed,
            };
            self.slots.insert(key, (slot, now));
        }
        if self.slots.len() > KEEP {
            let mut used: Vec<u64> = self.slots.values().map(|s| s.1).collect();
            used.sort();
            let old = used[used.len() - KEEP];
            self.slots.retain(|_, s| s.1 >= old || s.1 + 2 > now);
        }
    }

    fn get(&mut self, path: &Path, rev: i64, kind: Kind) -> Option<TextureHandle> {
        let now = self.ctx.cumulative_frame_nr();
        let key = (path.to_path_buf(), rev, kind);
        let slot = self.slots.entry(key.clone()).or_insert_with(|| {
            self.queue.wanted.lock().unwrap().push(key);
            self.queue.wake.notify_one();
            (Slot::Loading, now)
        });
        slot.1 = now;
        match &slot.0 {
            Slot::Ready(t) => Some(t.clone()),
            _ => None,
        }
    }

    pub fn cover(&mut self, g: &Game) -> Option<TextureHandle> {
        self.get(g.cover.as_ref()?, g.cover_rev, Kind::Cover)
    }

    pub fn backdrop(&mut self, g: &Game) -> Option<TextureHandle> {
        self.get(g.backdrop.as_ref().or(g.cover.as_ref())?, g.cover_rev, Kind::Backdrop)
    }
}

fn load(path: &Path, kind: Kind) -> anyhow::Result<ColorImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let img = reader.decode()?;
    let img = match kind {
        Kind::Cover if img.height() > 640 || img.width() > 900 => img.resize(900, 640, FilterType::CatmullRom),
        Kind::Cover => img,
        Kind::Backdrop => blurred(&img),
    };
    let rgba = img.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, &rgba))
}

/// A small, very soft version of a picture; the screen stretches it.
fn blurred(img: &DynamicImage) -> DynamicImage {
    let small = img.resize_to_fill(128, 80, FilterType::Triangle).into_rgb8();
    DynamicImage::ImageRgb8(image::imageops::blur(&small, 9.0))
}

/// The part of a texture that fills an area without stretching.
pub fn cover_uv(texture: Vec2, area: Vec2) -> eframe::egui::Rect {
    use eframe::egui::{Rect, pos2, vec2};
    let (t, a) = (texture.x / texture.y, area.x / area.y);
    let size = if t > a { vec2(a / t, 1.0) } else { vec2(1.0, t / a) };
    Rect::from_center_size(pos2(0.5, 0.5), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_pictures() {
        let d = std::env::temp_dir().join(format!("emuhub-img-{}.png", std::process::id()));
        image::RgbImage::from_pixel(1400, 2000, image::Rgb([200, 10, 10])).save(&d).unwrap();
        assert_eq!(load(&d, Kind::Cover).unwrap().resolution(), [448, 640]);
        let b = load(&d, Kind::Backdrop).unwrap();
        assert_eq!((b.resolution(), b.pixels()[500].r()), ([128, 80], 200));
        std::fs::write(&d, "no").unwrap();
        assert!(load(&d, Kind::Cover).is_err());
        std::fs::remove_file(d).unwrap();
    }
}

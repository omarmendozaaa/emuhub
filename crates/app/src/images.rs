//! Box art: read and shrunk away from the interface's thread, and kept only
//! while it is in use.

use eframe::egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureOptions};
use emuhub_core::Game;
use image::{DynamicImage, imageops::FilterType};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex}, thread};

/// A picture and its revision: a new one may come under the same name.
type Key = (PathBuf, i64);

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

/// The largest a tile is drawn, in pixels, on most screens.
const SIDE: u32 = 640;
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
                    let image = load(&key.0).inspect_err(|e| log::info!("{}: {e}", key.0.display())).ok();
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

    pub fn get(&mut self, path: &Path, rev: i64) -> Option<TextureHandle> {
        let now = self.ctx.cumulative_frame_nr();
        let key = (path.to_path_buf(), rev);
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
        self.get(g.cover.as_ref()?, g.cover_rev)
    }
}

fn load(path: &Path) -> anyhow::Result<ColorImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let img = reader.decode()?;
    let (w, h) = (img.width(), img.height());
    // As small as its short side allows: tiles show that much of it.
    let small = (SIDE as f32 / w.min(h) as f32).min(2048.0 / w.max(h) as f32);
    let img = if small < 1.0 { img.resize((w as f32 * small).round() as u32, (h as f32 * small).round() as u32, FilterType::CatmullRom) } else { img };
    let rgba = squared(img).into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, &rgba))
}

/// A picture as the square its tile shows. Boxes have their title at the
/// top, so tall ones lose their bottom; wide ones, whose title goes from side
/// to side, are left whole on a blurred copy of themselves.
fn squared(img: DynamicImage) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    if w * 5 <= h * 6 {
        let side = w.min(h);
        return img.crop_imm((w - side) / 2, (h - side) / 10, side, side);
    }
    let soft = image::imageops::blur(&img.resize_to_fill(48, 48, FilterType::Triangle).into_rgb8(), 3.0);
    let mut out = DynamicImage::ImageRgb8(soft).resize_exact(h.min(SIDE), h.min(SIDE), FilterType::CatmullRom).brighten(-18).into_rgba8();
    let whole = img.resize(out.width(), out.height(), FilterType::CatmullRom);
    let y = (out.height() - whole.height()) as i64 / 2;
    image::imageops::overlay(&mut out, &whole, 0, y);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_pictures() {
        let d = std::env::temp_dir().join(format!("emuhub-img-{}.png", std::process::id()));
        image::RgbImage::from_pixel(1400, 2000, image::Rgb([200, 10, 10])).save(&d).unwrap();
        assert_eq!(load(&d).unwrap().resolution(), [640, 640]);
        std::fs::write(&d, "no").unwrap();
        assert!(load(&d).is_err());
        std::fs::remove_file(d).unwrap();
    }

    #[test]
    fn squares() {
        let size = |w, h| {
            let i = squared(DynamicImage::new_rgb8(w, h));
            (i.width(), i.height())
        };
        assert_eq!([size(300, 420), size(420, 300), size(300, 300)], [(300, 300); 3]);
    }
}

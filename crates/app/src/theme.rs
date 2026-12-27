//! Colours, fonts and the look of the controls.
//!
//! The covers bring the colour, so everything around them stays quiet: one
//! grey, white panels and a single blue for where the player is.

use eframe::egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Id, Style, Visuals};
use std::{path::Path, sync::Arc};

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// The colours of a theme.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    /// What floats over the background, and the row the player is on.
    pub panel: Color32,
    /// Tiles without a picture and what is chosen but not in use.
    pub soft: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bad: Color32,
}

const DAY: Palette = Palette {
    dark: false,
    bg: rgb(0xececee),
    panel: rgb(0xffffff),
    soft: rgb(0xdedee2),
    line: rgb(0xd3d3d8),
    text: rgb(0x1a1a1c),
    muted: rgb(0x5c5c64),
    accent: rgb(0x2f6bff),
    ok: rgb(0x1d7a3e),
    warn: rgb(0x8a5300),
    bad: rgb(0xc22a2a),
};

const NIGHT: Palette = Palette {
    dark: true,
    bg: rgb(0x1d1d1f),
    panel: rgb(0x2b2b2e),
    soft: rgb(0x3a3a3f),
    line: rgb(0x3b3b40),
    text: rgb(0xf4f4f5),
    muted: rgb(0xa6a6ae),
    accent: rgb(0x2f6bff),
    ok: rgb(0x6fd592),
    warn: rgb(0xf2c063),
    bad: rgb(0xff8078),
};

/// A console's own colour, deep enough for white text.
pub fn console(id: &str) -> Color32 {
    let c = emuhub_core::console(id).map_or(rgb(0x4a4a52), |c| Color32::from_rgb(c.accent[0], c.accent[1], c.accent[2]));
    let light = luminance(c);
    mix(c, Color32::BLACK, (0.22 + (light - 0.12).max(0.0) * 1.3).min(0.6))
}

fn luminance(c: Color32) -> f32 {
    let l = |v: u8| (v as f32 / 255.0).powf(2.2);
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// The palette in use.
pub fn pal(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp(Id::NULL)).unwrap_or(DAY)
}

/// Names: of games, of what can be chosen.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn install_fonts(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    let families: [(FontFamily, &str, &'static [u8]); 3] = [
        (FontFamily::Name("strong".into()), "strong", include_bytes!("../assets/fonts/Figtree-SemiBold.ttf")),
        (FontFamily::Name("medium".into()), "medium", include_bytes!("../assets/fonts/Figtree-Medium.ttf")),
        (FontFamily::Proportional, "text", include_bytes!("../assets/fonts/Figtree-Regular.ttf")),
    ];
    if let Some(data) = system_font() {
        f.font_data.insert("system".into(), Arc::new(data));
    }
    for (family, name, data) in families {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        // Whatever ours lack, such as Japanese titles, comes from the system.
        let mut list = vec![name.to_string(), "text".to_string()];
        list.dedup();
        list.extend(f.font_data.contains_key("system").then(|| "system".to_string()));
        f.families.insert(family, list);
    }
    let text = f.families[&FontFamily::Proportional].clone();
    f.families.insert(FontFamily::Monospace, text);
    ctx.set_fonts(f);
}

/// A font of the system with the characters of other languages, if any.
fn system_font() -> Option<FontData> {
    const FONTS: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        "/usr/share/fonts/adobe-source-han-sans/SourceHanSans-Regular.ttc",
        "C:/Windows/Fonts/YuGothR.ttc",
        "C:/Windows/Fonts/msgothic.ttc",
        "C:/Windows/Fonts/malgun.ttf",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    ];
    let file = FONTS.iter().map(Path::new).find(|p| p.is_file())?;
    std::fs::read(file).ok().map(FontData::from_owned)
}

/// Applies a theme to everything drawn from now on.
pub fn apply(ctx: &Context, dark: bool) {
    let p = if dark { NIGHT } else { DAY };
    ctx.data_mut(|d| d.insert_temp(Id::NULL, p));
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.override_text_color = Some(p.text);
    let s = Style { visuals: v, ..Style::default() };
    ctx.set_theme(if dark { eframe::egui::Theme::Dark } else { eframe::egui::Theme::Light });
    ctx.all_styles_mut(|x| *x = s.clone());
}

/// Whether the desktop asks for dark windows, where the window system does
/// not say: on Linux.
pub fn desktop_is_dark() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let ask = std::process::Command::new("gdbus")
        .args(["call", "--session", "--timeout", "2", "--dest", "org.freedesktop.portal.Desktop", "--object-path", "/org/freedesktop/portal/desktop"])
        .args(["--method", "org.freedesktop.portal.Settings.Read", "org.freedesktop.appearance", "color-scheme"])
        .output();
    ask.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("uint32 1"))
}

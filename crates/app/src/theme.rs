//! Colours, fonts and the look of the controls.
//!
//! EmuHub is a shelf of game boxes: the boxes bring the colour, so the
//! interface around them stays quiet. By night it is dark like the back of a
//! cabinet; by day it has the grey plastic of the consoles of the nineties.

use eframe::egui::{Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Margin, Stroke, Style, Visuals, vec2};
use emuhub_core::store::Theme;
use std::{path::Path, sync::Arc};

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// The colours of a theme.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    /// Cards and side panels.
    pub panel: Color32,
    /// Controls on top of them.
    pub raised: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bad: Color32,
}

const NIGHT: Palette = Palette {
    dark: true,
    bg: rgb(0x131416),
    panel: rgb(0x1c1e21),
    raised: rgb(0x2a2d31),
    line: rgb(0x3a3e43),
    text: rgb(0xf3f1ec),
    muted: rgb(0xa5a7a9),
    accent: rgb(0xffb52e),
    on_accent: rgb(0x1d1503),
    ok: rgb(0x6fd08c),
    warn: rgb(0xffc65c),
    bad: rgb(0xff7b6b),
};

const DAY: Palette = Palette {
    dark: false,
    bg: rgb(0xd8d6d0),
    panel: rgb(0xe9e7e2),
    raised: rgb(0xf7f6f3),
    line: rgb(0xb9b6ad),
    text: rgb(0x22211f),
    muted: rgb(0x5d5b55),
    accent: rgb(0xb3261e),
    on_accent: rgb(0xffffff),
    ok: rgb(0x1e7340),
    warn: rgb(0x8a5300),
    bad: rgb(0xb3261e),
};

impl Palette {
    /// A console's own colour, made readable on this theme's background.
    pub fn console(&self, c: [u8; 3]) -> Color32 {
        let c = Color32::from_rgb(c[0], c[1], c[2]);
        let (light, target) = (luminance(c), if self.dark { 0.42 } else { 0.13 });
        match self.dark {
            true if light < target => mix(c, Color32::WHITE, ((target - light) / (1.0 - light)).clamp(0.0, 0.7)),
            false if light > target => mix(c, Color32::BLACK, (1.0 - target / light).clamp(0.0, 0.7) * 0.75),
            _ => c,
        }
    }
}

fn luminance(c: Color32) -> f32 {
    let l = |v: u8| (v as f32 / 255.0).powf(2.2);
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
}

/// Black or white, whichever reads better on a colour.
pub fn on(c: Color32) -> Color32 {
    if luminance(c) > 0.22 { rgb(0x151310) } else { Color32::WHITE }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// The palette in use.
pub fn pal(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp(Id::NULL)).unwrap_or(NIGHT)
}

/// Titles: wide and heavy, like the names on console boxes.
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

/// Headings and tabs.
pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

/// Text that stands out: buttons and names.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn install_fonts(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    let families: [(FontFamily, &str, &'static [u8]); 4] = [
        (FontFamily::Name("title".into()), "title", include_bytes!("../assets/fonts/Archivo-Expanded-ExtraBold.ttf")),
        (FontFamily::Name("heading".into()), "heading", include_bytes!("../assets/fonts/Archivo-Expanded-SemiBold.ttf")),
        (FontFamily::Name("strong".into()), "strong", include_bytes!("../assets/fonts/InstrumentSans-SemiBold.ttf")),
        (FontFamily::Proportional, "text", include_bytes!("../assets/fonts/InstrumentSans-Regular.ttf")),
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
pub fn apply(ctx: &Context, theme: Theme) {
    let p = if theme == Theme::Day { DAY } else { NIGHT };
    ctx.data_mut(|d| d.insert_temp(Id::NULL, p));
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.muted);
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::NONE;
    v.extreme_bg_color = p.bg;
    v.text_edit_bg_color = Some(p.bg);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(2.0, p.accent);
    v.window_corner_radius = CornerRadius::same(10);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(6);
        w.bg_fill = p.raised;
        w.weak_bg_fill = p.raised;
        w.bg_stroke = Stroke::new(1.0, p.line);
        w.fg_stroke = Stroke::new(1.0, p.text);
        w.expansion = 0.0;
    }
    let mut s = Style { visuals: v, ..Style::default() };
    s.spacing.item_spacing = vec2(10.0, 8.0);
    s.spacing.window_margin = Margin::same(28);
    s.spacing.scroll.bar_width = 8.0;
    s.spacing.scroll.floating = true;
    s.interaction.selectable_labels = false;
    s.override_font_id = Some(text(15.0));
    ctx.set_theme(if p.dark { eframe::egui::Theme::Dark } else { eframe::egui::Theme::Light });
    ctx.all_styles_mut(|x| *x = s.clone());
}

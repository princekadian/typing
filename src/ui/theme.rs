//! Colors, fonts and egui style.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Margin,
    Stroke, Style, TextStyle, Theme as EguiTheme, Visuals, epaint::text::VariationCoords, vec2,
};

use crate::config::settings::{Appearance, Rgb, Theme};

pub const TYPING_FONT: &str = "typing";

pub fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Blends two colors; `t` = 0 gives `a`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// Resolved colors, copied into every page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub background: Color32,
    pub panel: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub correct: Color32,
    pub incorrect: Color32,
    pub corrected: Color32,
    pub untyped: Color32,
    pub cursor: Color32,
    pub line: Color32,
    /// First and second chart series. Checked for color vision deficiencies on both surfaces.
    pub series: [Color32; 2],
}

impl Palette {
    pub fn new(t: &Theme) -> Self {
        let (background, text) = (rgb(t.background), rgb(t.text));
        Self {
            dark: t.dark,
            background,
            panel: rgb(t.panel),
            text,
            muted: rgb(t.muted),
            accent: rgb(t.accent),
            correct: rgb(t.correct),
            incorrect: rgb(t.incorrect),
            corrected: rgb(t.corrected),
            untyped: rgb(t.untyped),
            cursor: rgb(t.cursor),
            line: mix(background, text, 0.14),
            series: if t.dark {
                [Color32::from_rgb(18, 165, 148), Color32::from_rgb(139, 124, 240)]
            } else {
                [Color32::from_rgb(0, 133, 115), Color32::from_rgb(122, 91, 208)]
            },
        }
    }

    /// One blue hue whose lightness grows away from the background, so it reads without color
    /// vision. `t` runs from 0 to 1.
    pub fn heat(&self, t: f32) -> Color32 {
        let stops: [Color32; 3] = if self.dark {
            [
                Color32::from_rgb(33, 48, 66),
                Color32::from_rgb(52, 116, 176),
                Color32::from_rgb(178, 220, 255),
            ]
        } else {
            [
                Color32::from_rgb(222, 234, 246),
                Color32::from_rgb(98, 156, 210),
                Color32::from_rgb(12, 58, 110),
            ]
        };
        let t = t.clamp(0.0, 1.0) * 2.0;
        if t < 1.0 { mix(stops[0], stops[1], t) } else { mix(stops[1], stops[2], t - 1.0) }
    }

    /// Black or white, whichever is easier to read on `fill`.
    pub fn on(fill: Color32) -> Color32 {
        let luma =
            0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
        if luma > 140.0 { Color32::from_rgb(16, 18, 20) } else { Color32::WHITE }
    }
}

pub fn apply(ctx: &egui::Context, p: &Palette, animations: bool, scale: f32) {
    let theme = if p.dark { EguiTheme::Dark } else { EguiTheme::Light };
    let mut style = Style {
        visuals: if p.dark { Visuals::dark() } else { Visuals::light() },
        ..Style::default()
    };
    for (name, size) in [
        (TextStyle::Small, 12.0),
        (TextStyle::Body, 14.0),
        (TextStyle::Button, 14.0),
        (TextStyle::Heading, 22.0),
    ] {
        style.text_styles.insert(name, FontId::new(size, FontFamily::Proportional));
    }
    style.text_styles.insert(TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace));
    style.spacing.item_spacing = vec2(10.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.slider_width = 170.0;
    style.spacing.combo_width = 150.0;
    style.spacing.window_margin = Margin::same(18);
    style.animation_time = if animations { 0.1 } else { 0.0 };
    style.interaction.selectable_labels = false;

    let v = &mut style.visuals;
    let hover = mix(p.panel, p.text, 0.08);
    let radius = CornerRadius::same(5);
    v.panel_fill = p.background;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.extreme_bg_color =
        mix(p.background, if p.dark { Color32::BLACK } else { Color32::WHITE }, 0.35);
    v.faint_bg_color = mix(p.background, p.text, 0.03);
    v.hyperlink_color = p.accent;
    v.weak_text_color = Some(p.muted);
    v.warn_fg_color = p.corrected;
    v.error_fg_color = p.incorrect;
    v.selection.bg_fill = mix(p.background, p.accent, 0.35);
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.slider_trailing_fill = true;
    for (w, fill, stroke, text) in [
        (&mut v.widgets.noninteractive, p.panel, p.line, p.text),
        (&mut v.widgets.inactive, mix(p.panel, p.text, 0.05), p.line, p.text),
        (&mut v.widgets.hovered, hover, mix(p.line, p.text, 0.25), p.text),
        // Also used for keyboard focus, so it must stand out.
        (&mut v.widgets.active, mix(p.panel, p.accent, 0.25), p.accent, p.text),
        (&mut v.widgets.open, hover, p.line, p.text),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.fg_stroke = Stroke::new(1.0, text);
        w.corner_radius = radius;
        w.expansion = 0.0;
    }
    v.widgets.active.bg_stroke.width = 2.0;
    ctx.set_style_of(theme, style);
    ctx.set_theme(theme);
    ctx.set_zoom_factor(scale);
}

struct SystemFont {
    name: &'static str,
    regular: &'static str,
    bold: Option<&'static str>,
}

const fn font(name: &'static str, regular: &'static str, bold: Option<&'static str>) -> SystemFont {
    SystemFont { name, regular, bold }
}

/// Well-known fonts. Only those present on the system are offered.
const SYSTEM_FONTS: &[SystemFont] = &[
    font("Cascadia Mono", "CascadiaMono.ttf", None),
    font("Cascadia Code", "CascadiaCode.ttf", None),
    font("Consolas", "consola.ttf", Some("consolab.ttf")),
    font("Courier New", "cour.ttf", Some("courbd.ttf")),
    font("Lucida Console", "lucon.ttf", None),
    font("Segoe UI", "segoeui.ttf", Some("segoeuib.ttf")),
    font("Calibri", "calibri.ttf", Some("calibrib.ttf")),
    font("Verdana", "verdana.ttf", Some("verdanab.ttf")),
    font("Georgia", "georgia.ttf", Some("georgiab.ttf")),
    font(
        "DejaVu Sans Mono",
        "truetype/dejavu/DejaVuSansMono.ttf",
        Some("truetype/dejavu/DejaVuSansMono-Bold.ttf"),
    ),
    font(
        "Liberation Mono",
        "truetype/liberation/LiberationMono-Regular.ttf",
        Some("truetype/liberation/LiberationMono-Bold.ttf"),
    ),
    font("Andale Mono", "Supplemental/Andale Mono.ttf", None),
];

fn font_dir() -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        Path::new(&root).join("Fonts")
    } else if cfg!(target_os = "macos") {
        "/System/Library/Fonts".into()
    } else {
        "/usr/share/fonts".into()
    }
}

pub fn available_fonts() -> Vec<&'static str> {
    let dir = font_dir();
    SYSTEM_FONTS.iter().filter(|f| dir.join(f.regular).is_file()).map(|f| f.name).collect()
}

/// Loads the chosen typing font and the interface font. Returns a warning when a file is unusable.
pub fn load_fonts(ctx: &egui::Context, a: &Appearance) -> Option<String> {
    let mut defs = FontDefinitions::default();
    let dir = font_dir();
    let mut warning = None;
    let family =
        |f: FontFamily, defs: &FontDefinitions| defs.families.get(&f).cloned().unwrap_or_default();

    let ui_font = dir.join("segoeui.ttf");
    if let Ok(bytes) = std::fs::read(&ui_font) {
        defs.font_data.insert("ui".into(), Arc::new(FontData::from_owned(bytes)));
        defs.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }

    let mut typing = family(FontFamily::Monospace, &defs);
    let bold = a.font_weight >= 600;
    let path = if a.font.is_empty() {
        Some(dir.join("CascadiaMono.ttf")).filter(|p| p.is_file())
    } else if let Some(f) = SYSTEM_FONTS.iter().find(|f| f.name == a.font) {
        Some(dir.join(f.bold.filter(|_| bold).unwrap_or(f.regular)))
    } else {
        Some(PathBuf::from(&a.font))
    };
    if let Some(path) = path {
        match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| check_font(&b).map(|()| b))
        {
            Ok(bytes) => {
                let tweak = FontTweak {
                    coords: VariationCoords::new([("wght", f32::from(a.font_weight))]),
                    ..Default::default()
                };
                let data = FontData::from_owned(bytes).tweak(tweak);
                defs.font_data.insert(TYPING_FONT.into(), Arc::new(data));
                typing.insert(0, TYPING_FONT.into());
            }
            Err(e) => warning = Some(format!("The font {} cannot be used: {e}", path.display())),
        }
    }
    typing.extend(family(FontFamily::Proportional, &defs));
    defs.families.insert(FontFamily::Name(TYPING_FONT.into()), typing);
    ctx.set_fonts(defs);
    warning
}

/// Accepts TrueType, OpenType and collections by their signature.
fn check_font(bytes: &[u8]) -> Result<(), String> {
    match bytes.get(..4) {
        Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf") => Ok(()),
        _ => Err("it is not a TrueType or OpenType font".into()),
    }
}

pub fn typing_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(TYPING_FONT.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (a, b) = (lum(a) + 0.05, lum(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn builtin_themes_are_readable() {
        for t in Theme::builtin() {
            let p = Palette::new(&t);
            for (name, c) in [
                ("text", p.text),
                ("muted", p.muted),
                ("accent", p.accent),
                ("correct", p.correct),
                ("incorrect", p.incorrect),
                ("corrected", p.corrected),
            ] {
                let r = contrast(c, p.background);
                assert!(r >= 4.5, "{} {name}: {r:.2}", t.name);
            }
            assert!(contrast(p.untyped, p.background) >= 3.0, "{}", t.name);
        }
    }

    #[test]
    fn heat_gets_steadily_further_from_the_background() {
        for t in Theme::builtin() {
            let p = Palette::new(&t);
            let steps: Vec<f32> =
                (0..=10).map(|i| contrast(p.heat(i as f32 / 10.0), p.background)).collect();
            assert!(steps.windows(2).all(|w| w[1] > w[0]), "{}: {steps:?}", t.name);
        }
    }

    #[test]
    fn junk_is_not_a_font() {
        assert!(check_font(b"hello").is_err() && check_font(&[]).is_err());
    }
}

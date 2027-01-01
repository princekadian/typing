//! Per-profile settings, stored as TOML.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::shortcuts::Shortcuts;
use crate::analytics::weakness::WeaknessParams;
use crate::content::Language;
use crate::core::engine::ExtraMode;
use crate::keyboard::{self, Geometry, Keyboard, LayoutDef};
use crate::training::generator::Mix;
use crate::training::planner::Goal;

pub type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub background: Rgb,
    pub panel: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub correct: Rgb,
    pub incorrect: Rgb,
    pub corrected: Rgb,
    pub untyped: Rgb,
    pub cursor: Rgb,
}

impl Theme {
    pub fn builtin() -> Vec<Self> {
        vec![
            Self {
                name: "Graphite".into(),
                dark: true,
                background: [23, 25, 28],
                panel: [30, 33, 37],
                text: [220, 223, 227],
                muted: [144, 151, 160],
                accent: [95, 179, 168],
                correct: [224, 227, 231],
                incorrect: [240, 113, 103],
                corrected: [217, 168, 78],
                untyped: [118, 125, 134],
                cursor: [95, 179, 168],
            },
            Self {
                name: "Paper".into(),
                dark: false,
                background: [248, 248, 246],
                panel: [239, 239, 236],
                text: [35, 38, 42],
                muted: [98, 104, 112],
                accent: [24, 112, 103],
                correct: [30, 33, 37],
                incorrect: [190, 42, 36],
                corrected: [140, 88, 0],
                untyped: [128, 133, 140],
                cursor: [24, 112, 103],
            },
            Self {
                name: "High contrast dark".into(),
                dark: true,
                background: [0, 0, 0],
                panel: [14, 14, 14],
                text: [255, 255, 255],
                muted: [205, 205, 205],
                accent: [90, 200, 255],
                correct: [255, 255, 255],
                incorrect: [255, 130, 120],
                corrected: [255, 215, 0],
                untyped: [165, 165, 165],
                cursor: [90, 200, 255],
            },
            Self {
                name: "High contrast light".into(),
                dark: false,
                background: [255, 255, 255],
                panel: [240, 240, 240],
                text: [0, 0, 0],
                muted: [60, 60, 60],
                accent: [0, 70, 160],
                correct: [0, 0, 0],
                incorrect: [165, 0, 0],
                corrected: [110, 65, 0],
                untyped: [95, 95, 95],
                cursor: [0, 70, 160],
            },
        ]
    }
}

macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $label:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $($(#[$vmeta])* $variant),+ }
        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];
            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
        }
    };
}

choice!(CursorStyle { #[default] Line => "Line", Block => "Block", Underline => "Underline" });
choice!(TextAlign { Left => "Left", #[default] Center => "Centered" });
choice!(FocusLoss { #[default] Pause => "Pause", Cancel => "End the test", Continue => "Keep running" });
choice!(ScrollMode { #[default] Line => "Line by line", Page => "Page by page" });
choice!(Intensity {
    #[default] Balanced => "Balanced", Intensive => "Intensive", General => "General improvement",
    Custom => "Custom"
});
choice!(
    /// Which theme follows the system setting is fixed: Graphite when dark, Paper when light.
    ThemeMode { #[default] System => "Follow system", Fixed => "Always use" }
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme_mode: ThemeMode,
    pub theme: String,
    pub custom_themes: Vec<Theme>,
    /// Empty means the default font.
    pub font: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub letter_spacing: f32,
    pub line_spacing: f32,
    /// Width of the text column in characters.
    pub text_width: u16,
    pub align: TextAlign,
    pub sidebar: bool,
    pub fullscreen: bool,
    /// Hide everything but the text while typing.
    pub focus_mode: bool,
    pub ui_scale: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            theme: "Graphite".into(),
            custom_themes: Vec::new(),
            font: String::new(),
            font_size: 26.0,
            font_weight: 400,
            letter_spacing: 0.0,
            line_spacing: 1.5,
            text_width: 62,
            align: TextAlign::Center,
            sidebar: true,
            fullscreen: false,
            focus_mode: true,
            ui_scale: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cursor {
    pub style: CursorStyle,
    pub smooth: bool,
    pub blink: bool,
    pub blink_ms: u32,
}

impl Default for Cursor {
    fn default() -> Self {
        Self { style: CursorStyle::Line, smooth: true, blink: false, blink_ms: 530 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Typing {
    pub show_wpm: bool,
    pub show_accuracy: bool,
    pub show_timer: bool,
    pub show_progress: bool,
    pub show_keyboard: bool,
    pub allow_backspace: bool,
    pub stop_on_error: bool,
    /// Practice only.
    pub allow_navigation: bool,
    /// Practice only.
    pub allow_paste: bool,
    pub extras: ExtraMode,
    pub space_skips_word: bool,
    pub wrap_words: bool,
    pub visible_lines: u8,
    pub scroll: ScrollMode,
    pub confirm_restart: bool,
    pub start_on_input: bool,
    pub countdown: u8,
    pub focus_loss: FocusLoss,
    pub ignore_repeat: bool,
    pub save_incomplete: bool,
    pub keep_keystrokes: bool,
}

impl Default for Typing {
    fn default() -> Self {
        Self {
            show_wpm: true,
            show_accuracy: false,
            show_timer: true,
            show_progress: true,
            show_keyboard: false,
            allow_backspace: true,
            stop_on_error: false,
            allow_navigation: false,
            allow_paste: false,
            extras: ExtraMode::Insert,
            space_skips_word: true,
            wrap_words: true,
            visible_lines: 4,
            scroll: ScrollMode::Line,
            confirm_restart: false,
            start_on_input: true,
            countdown: 0,
            focus_loss: FocusLoss::Pause,
            ignore_repeat: true,
            save_incomplete: true,
            keep_keystrokes: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub muted: bool,
    pub keys: bool,
    pub errors: bool,
    pub completion: bool,
    /// 0 to 100.
    pub key_volume: u8,
    pub error_volume: u8,
    pub completion_volume: u8,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            muted: true,
            keys: true,
            errors: true,
            completion: true,
            key_volume: 40,
            error_volume: 50,
            completion_volume: 50,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Training {
    pub target_wpm: u16,
    pub target_accuracy: u8,
    pub daily_minutes: u32,
    pub intensity: Intensity,
    pub auto_difficulty: bool,
    pub difficulty: u8,
    pub language: Language,
    pub layout: String,
    pub goals: Vec<Goal>,
    pub custom_mix: Mix,
    pub weakness: WeaknessParams,
}

impl Default for Training {
    fn default() -> Self {
        Self {
            target_wpm: 80,
            target_accuracy: 97,
            daily_minutes: 15,
            intensity: Intensity::Balanced,
            auto_difficulty: true,
            difficulty: 3,
            language: Language::English,
            layout: "QWERTY".into(),
            goals: vec![Goal::Accuracy],
            custom_mix: Mix::BALANCED,
            weakness: WeaknessParams::default(),
        }
    }
}

impl Training {
    pub fn mix(&self) -> Mix {
        match self.intensity {
            Intensity::Balanced => Mix::BALANCED,
            Intensity::Intensive => Mix::INTENSIVE,
            Intensity::General => Mix::GENERAL,
            Intensity::Custom => self.custom_mix,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardSettings {
    pub geometry: Geometry,
    /// Finger per key index. Empty means the default assignment.
    pub fingers: Vec<u8>,
    pub custom_layouts: Vec<LayoutDef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Performance {
    /// Frames per second for animations. Zero means the display rate.
    pub fps_limit: u16,
    pub vsync: bool,
    pub animations: bool,
    pub reduced_motion: bool,
    pub low_power: bool,
    /// Keep timers and animations running while the window is in the background.
    pub background_updates: bool,
}

impl Default for Performance {
    fn default() -> Self {
        Self {
            fps_limit: 0,
            vsync: true,
            animations: true,
            reduced_motion: false,
            low_power: false,
            background_updates: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    /// Delete sessions older than this many days. Zero keeps everything.
    pub retention_days: u32,
    pub achievements: bool,
    pub achievement_notices: bool,
}

impl Default for Data {
    fn default() -> Self {
        Self { retention_days: 0, achievements: true, achievement_notices: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub cursor: Cursor,
    pub typing: Typing,
    pub sound: Sound,
    pub training: Training,
    pub keyboard: KeyboardSettings,
    pub performance: Performance,
    pub data: Data,
    pub shortcuts: Shortcuts,
}

impl Settings {
    /// Brings hand-edited or imported values into their valid ranges.
    pub fn sanitize(&mut self) {
        fn range(v: &mut f32, lo: f32, hi: f32, default: f32) {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { default };
        }
        let a = &mut self.appearance;
        range(&mut a.font_size, 12.0, 72.0, 26.0);
        range(&mut a.letter_spacing, 0.0, 10.0, 0.0);
        range(&mut a.line_spacing, 1.0, 3.0, 1.5);
        range(&mut a.ui_scale, 0.6, 2.5, 1.0);
        a.font_weight = a.font_weight.clamp(300, 700);
        a.text_width = a.text_width.clamp(20, 140);
        a.custom_themes.retain(|t| !t.name.trim().is_empty());
        self.cursor.blink_ms = self.cursor.blink_ms.clamp(100, 2000);
        self.typing.visible_lines = self.typing.visible_lines.clamp(1, 20);
        self.typing.countdown = self.typing.countdown.min(10);
        for v in [
            &mut self.sound.key_volume,
            &mut self.sound.error_volume,
            &mut self.sound.completion_volume,
        ] {
            *v = (*v).min(100);
        }
        let t = &mut self.training;
        t.target_wpm = t.target_wpm.clamp(10, 300);
        t.target_accuracy = t.target_accuracy.clamp(80, 100);
        t.daily_minutes = t.daily_minutes.clamp(1, 240);
        t.difficulty = t.difficulty.clamp(1, 10);
        t.custom_mix.targeted = t.custom_mix.targeted.min(100);
        t.custom_mix.consolidation = t.custom_mix.consolidation.min(100 - t.custom_mix.targeted);
        t.goals.dedup();
        let w = &mut t.weakness;
        w.sensitivity = if w.sensitivity.is_finite() { w.sensitivity.clamp(0.5, 2.0) } else { 1.0 };
        w.history_weight =
            if w.history_weight.is_finite() { w.history_weight.clamp(0.0, 1.0) } else { 0.3 };
        w.min_samples = w.min_samples.clamp(5, 500);
        if self.performance.fps_limit != 0 {
            self.performance.fps_limit = self.performance.fps_limit.clamp(20, 500);
        }
        let builtin: Vec<String> = keyboard::builtin().into_iter().map(|l| l.name).collect();
        self.keyboard.custom_layouts.retain(|l| l.validate().is_ok() && !builtin.contains(&l.name));
        if !self.layouts().iter().any(|l| l.name == self.training.layout) {
            self.training.layout = "QWERTY".into();
        }
        self.shortcuts.repair();
    }

    pub fn layouts(&self) -> Vec<LayoutDef> {
        let mut all = keyboard::builtin();
        all.extend(self.keyboard.custom_layouts.iter().cloned());
        all
    }

    pub fn keyboard(&self) -> Keyboard {
        let all = self.layouts();
        let def = all.iter().find(|l| l.name == self.training.layout).unwrap_or(&all[0]);
        Keyboard::new(def, self.keyboard.geometry, &self.keyboard.fingers)
    }

    pub fn themes(&self) -> Vec<Theme> {
        let mut all = Theme::builtin();
        all.extend(self.appearance.custom_themes.iter().cloned());
        all
    }

    pub fn theme(&self, system_dark: bool) -> Theme {
        let all = self.themes();
        let name = match self.appearance.theme_mode {
            ThemeMode::System if system_dark => "Graphite",
            ThemeMode::System => "Paper",
            ThemeMode::Fixed => &self.appearance.theme,
        };
        all.iter().find(|t| t.name == name).unwrap_or(&all[0]).clone()
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        let mut s: Self = toml::from_str(text)?;
        s.sanitize();
        Ok(s)
    }

    /// Reads the file. A missing file gives defaults. A damaged file is kept under another name
    /// and reported, so a hand-editing mistake never destroys it.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let (mut s, warning) = load_or_default::<Self>(path);
        s.sanitize();
        (s, warning)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        save_toml(self, path)
    }
}

/// State shared by all profiles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub profile: i64,
    pub window: Option<[f32; 2]>,
}

impl Default for AppState {
    fn default() -> Self {
        Self { profile: 1, window: None }
    }
}

pub fn load_or_default<T: Default + DeserializeOwned>(path: &Path) -> (T, Option<String>) {
    let text = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (T::default(), None),
        Err(e) => return (T::default(), Some(format!("Could not read {}: {e}", path.display()))),
    };
    match toml::from_str(&text) {
        Ok(v) => (v, None),
        Err(e) => {
            let mut kept: PathBuf = path.to_owned();
            kept.set_extension("toml.bad");
            let note = match std::fs::rename(path, &kept) {
                Ok(()) => format!("The old file is now {}.", kept.display()),
                Err(e) => format!("The old file could not be kept: {e}."),
            };
            tracing::warn!("{} is damaged: {e}", path.display());
            (T::default(), Some(format!("Settings were damaged, so defaults are in use. {note}")))
        }
    }
}

/// Writes through a temporary file, so a crash cannot leave half a file behind.
pub fn save_toml<T: Serialize>(value: &T, path: &Path) -> Result<(), String> {
    let text = toml::to_string_pretty(value).map_err(|e| e.to_string())?;
    let temp = path.with_extension("toml.tmp");
    std::fs::write(&temp, text)
        .and_then(|()| std::fs::rename(&temp, path))
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_toml() {
        let mut s = Settings::default();
        s.appearance
            .custom_themes
            .push(Theme { name: "Mine".into(), ..Theme::builtin().remove(1) });
        s.appearance.theme = "Mine".into();
        s.appearance.theme_mode = ThemeMode::Fixed;
        s.training.goals = Goal::ALL.to_vec();
        s.keyboard.fingers = vec![1, 2, 3];
        s.keyboard
            .custom_layouts
            .push(LayoutDef { name: "Own".into(), ..keyboard::builtin().remove(1) });
        s.training.layout = "Own".into();
        let text = s.to_toml().unwrap();
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
        assert_eq!(s.theme(true).name, "Mine");
        assert_eq!(s.keyboard().name, "Own");
    }

    #[test]
    fn partial_and_unknown_fields_are_fine() {
        let s = Settings::from_toml("[appearance]\nfont_size = 40.0\nnew_option = 1\n").unwrap();
        assert_eq!(s.appearance.font_size, 40.0);
        assert_eq!(s.typing, Typing::default());
    }

    #[test]
    fn out_of_range_values_are_repaired() {
        let s = Settings::from_toml(
            "[appearance]\nfont_size = nan\nui_scale = 99.0\n[training]\nlayout = \"Nope\"\n\
             difficulty = 200\n[training.custom_mix]\ntargeted = 90\nconsolidation = 90\n",
        )
        .unwrap();
        assert_eq!(s.appearance.font_size, 26.0);
        assert_eq!(s.appearance.ui_scale, 2.5);
        assert_eq!(s.training.layout, "QWERTY");
        assert_eq!(s.training.difficulty, 10);
        assert_eq!(s.training.custom_mix.consolidation, 10);
    }

    #[test]
    fn damaged_files_are_kept_and_replaced_by_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings-1.toml");
        assert_eq!(Settings::load(&path), (Settings::default(), None));
        std::fs::write(&path, [0xff, 0x00, b'=', b'=']).unwrap();
        let (s, warning) = Settings::load(&path);
        assert_eq!(s, Settings::default());
        assert!(warning.is_some());
        assert!(dir.path().join("settings-1.toml.bad").exists());
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), (s, None));
    }
}

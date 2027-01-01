//! The settings page. Every change applies at once and is saved after a moment.

use eframe::egui::{self, Color32, DragValue, Event, Key, RichText, Slider, TextEdit, Ui};

use super::app::{App, Confirm, Msg, save_dialog};
use super::keyboard_view::{self, KeyPaint};
use super::theme::{available_fonts, mix};
use super::widgets::{choose, muted, row, section, title, toggle};
use crate::config::settings::{
    CursorStyle, FocusLoss, Intensity, Rgb, ScrollMode, Settings, TextAlign, Theme, ThemeMode,
};
use crate::config::shortcuts::{Action, Binding, Chord, Shortcuts};
use crate::content::Language;
use crate::core::engine::ExtraMode;
use crate::keyboard::{FINGER_NAMES, Geometry, LayoutDef};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Appearance,
    Typing,
    Sound,
    Training,
    Keyboard,
    Shortcuts,
    Performance,
    Data,
}

impl Tab {
    const ALL: [(Self, &'static str); 8] = [
        (Self::Appearance, "Appearance"),
        (Self::Typing, "Typing"),
        (Self::Sound, "Sound"),
        (Self::Training, "Training"),
        (Self::Keyboard, "Keyboard"),
        (Self::Shortcuts, "Shortcuts"),
        (Self::Performance, "Performance"),
        (Self::Data, "Profiles and data"),
    ];
}

#[derive(Default)]
pub struct State {
    tab: Tab,
    capture: Option<(Action, Option<Chord>)>,
    shortcut_error: Option<String>,
    layout: Option<LayoutDraft>,
    finger: u8,
    new_profile: String,
    rename: Option<String>,
}

impl State {
    /// The next key press becomes a shortcut, so it must not run one.
    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }
}

struct LayoutDraft {
    /// Name of the layout being replaced.
    original: Option<String>,
    name: String,
    base: [String; 4],
    shift: [String; 4],
    iso: String,
    error: Option<String>,
}

impl LayoutDraft {
    fn from(def: &LayoutDef, original: bool) -> Self {
        Self {
            original: original.then(|| def.name.clone()),
            name: if original { def.name.clone() } else { format!("My {}", def.name) },
            base: def.base.clone(),
            shift: def.shift.clone(),
            iso: def.iso.map_or(String::new(), |(a, b)| format!("{a}{b}")),
            error: None,
        }
    }

    fn build(&self, existing: &[LayoutDef]) -> Result<LayoutDef, String> {
        let iso: Vec<char> = self.iso.trim().chars().collect();
        let def = LayoutDef {
            name: self.name.trim().to_owned(),
            base: self.base.clone(),
            shift: self.shift.clone(),
            iso: match iso[..] {
                [] => None,
                [a, b] => Some((a, b)),
                _ => return Err("the extra key needs two characters, or none".into()),
            },
        };
        def.validate().map_err(|e| e.to_string())?;
        if existing.iter().any(|l| l.name == def.name && self.original.as_ref() != Some(&l.name)) {
            return Err("another layout has this name".into());
        }
        Ok(def)
    }
}

fn percent(ui: &mut Ui, v: &mut u8) {
    ui.add(Slider::new(v, 0..=100).suffix("%"));
}

/// Finds a free name by adding a number.
fn free_name(base: &str, taken: &[Theme]) -> String {
    let used = |n: &str| taken.iter().any(|t| t.name == n);
    let mut name = base.to_owned();
    let mut i = 2;
    while used(&name) {
        name = format!("{base} {i}");
        i += 1;
    }
    name
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        title(ui, "Settings");
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in Tab::ALL {
                ui.selectable_value(&mut self.settings_page.tab, tab, name);
            }
        });
        ui.add_space(4.0);
        if self.settings_page.tab != Tab::Shortcuts {
            self.settings_page.capture = None;
        }
        match self.settings_page.tab {
            Tab::Appearance => self.appearance_settings(ui),
            Tab::Typing => self.typing_settings(ui),
            Tab::Sound => {
                let s = &mut self.settings.sound;
                let mut on = !s.muted;
                toggle(ui, "Sounds", &mut on);
                s.muted = !on;
                ui.add_enabled_ui(on, |ui| {
                    for (name, enabled, volume) in [
                        ("Key presses", &mut s.keys, &mut s.key_volume),
                        ("Errors", &mut s.errors, &mut s.error_volume),
                        ("End of a test", &mut s.completion, &mut s.completion_volume),
                    ] {
                        toggle(ui, name, enabled);
                        row(ui, &format!("{name}: volume"), |ui| percent(ui, volume));
                    }
                });
            }
            Tab::Training => self.training_settings(ui),
            Tab::Keyboard => self.keyboard_settings(ui),
            Tab::Shortcuts => self.shortcut_settings(ui),
            Tab::Performance => {
                let s = &mut self.settings.performance;
                toggle(ui, "Animations", &mut s.animations);
                toggle(ui, "Reduced motion", &mut s.reduced_motion);
                toggle(ui, "Low power mode", &mut s.low_power);
                muted(
                    ui,
                    &p,
                    "Low power turns animations off and updates the live numbers once a second.",
                );
                row(ui, "Animation frame rate", |ui| {
                    choose(ui, "fps", &mut s.fps_limit, &[0, 30, 60, 90, 120, 144, 240], |f| {
                        if *f == 0 { "Display rate".into() } else { format!("{f} per second") }
                    })
                });
                toggle(ui, "Vertical sync", &mut s.vsync);
                muted(
                    ui,
                    &p,
                    "Vertical sync takes effect at the next start. Turning it off lowers the delay and may cause tearing.",
                );
                toggle(ui, "Update while in the background", &mut s.background_updates);
            }
            Tab::Data => self.data_settings(ui),
        }
    }

    fn appearance_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let themes = self.settings.themes();
        let active = self.settings.theme(p.dark);
        let a = &mut self.settings.appearance;
        section(ui, "Theme");
        row(ui, "Theme", |ui| {
            ui.horizontal(|ui| {
                choose(ui, "theme mode", &mut a.theme_mode, ThemeMode::ALL, |m| m.label().into());
                if a.theme_mode == ThemeMode::Fixed {
                    let names: Vec<String> = themes.iter().map(|t| t.name.clone()).collect();
                    choose(ui, "theme", &mut a.theme, &names, Clone::clone);
                }
            });
        });
        if ui.button("Copy this theme to edit it").clicked() {
            let name = free_name(&format!("My {}", active.name), &themes);
            a.custom_themes.push(Theme { name: name.clone(), ..active });
            (a.theme_mode, a.theme) = (ThemeMode::Fixed, name);
        }
        if a.theme_mode == ThemeMode::Fixed
            && let Some(i) = a.custom_themes.iter().position(|t| t.name == a.theme)
        {
            let mut delete = false;
            let t = &mut a.custom_themes[i];
            row(ui, "Name", |ui| {
                let mut name = t.name.clone();
                let edit = TextEdit::singleline(&mut name).char_limit(40).desired_width(200.0);
                let free = |n: &str| !themes.iter().any(|o| o.name == n);
                if ui.add(edit).changed() && !name.trim().is_empty() && free(&name) {
                    t.name.clone_from(&name);
                    a.theme = name;
                }
            });
            toggle(ui, "Dark theme", &mut t.dark);
            egui::Grid::new("theme colors").num_columns(4).spacing([24.0, 8.0]).show(ui, |ui| {
                let colors: [(&str, &mut Rgb); 10] = [
                    ("Background", &mut t.background),
                    ("Sidebar and dialogs", &mut t.panel),
                    ("Text", &mut t.text),
                    ("Secondary text", &mut t.muted),
                    ("Accent", &mut t.accent),
                    ("Cursor", &mut t.cursor),
                    ("Not typed yet", &mut t.untyped),
                    ("Correct", &mut t.correct),
                    ("Incorrect", &mut t.incorrect),
                    ("Corrected", &mut t.corrected),
                ];
                for (i, (name, c)) in colors.into_iter().enumerate() {
                    ui.label(name);
                    ui.color_edit_button_srgb(c);
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            delete |= ui.button("Delete this theme").clicked();
            if delete {
                a.custom_themes.remove(i);
                a.theme_mode = ThemeMode::System;
            }
        }

        section(ui, "Typing text");
        row(ui, "Font", |ui| {
            ui.horizontal(|ui| {
                let mut names = vec![String::new()];
                names.extend(available_fonts().into_iter().map(String::from));
                if !names.contains(&a.font) {
                    names.push(a.font.clone());
                }
                choose(ui, "font", &mut a.font, &names, |f| {
                    let file = std::path::Path::new(f);
                    match file.file_name() {
                        None => "Default".into(),
                        Some(n) => n.to_string_lossy().into_owned(),
                    }
                });
                if ui.button("Font file…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Fonts", &["ttf", "otf", "ttc"])
                        .pick_file()
                {
                    a.font = path.to_string_lossy().into_owned();
                }
            });
        });
        row(ui, "Size", |ui| ui.add(Slider::new(&mut a.font_size, 12.0..=72.0).step_by(1.0)));
        row(ui, "Weight", |ui| ui.add(Slider::new(&mut a.font_weight, 300..=700).step_by(100.0)));
        muted(
            ui,
            &p,
            "The weight needs a variable font such as Cascadia Mono, or a system font with a bold style from 600.",
        );
        row(ui, "Letter spacing", |ui| {
            ui.add(Slider::new(&mut a.letter_spacing, 0.0..=10.0).step_by(0.5))
        });
        row(ui, "Line spacing", |ui| {
            ui.add(Slider::new(&mut a.line_spacing, 1.0..=3.0).step_by(0.1))
        });
        row(ui, "Text width", |ui| {
            ui.add(Slider::new(&mut a.text_width, 20..=140).suffix(" characters"))
        });
        row(ui, "Position", |ui| {
            choose(ui, "align", &mut a.align, TextAlign::ALL, |t| t.label().into())
        });

        section(ui, "Cursor");
        let c = &mut self.settings.cursor;
        row(ui, "Style", |ui| {
            choose(ui, "cursor", &mut c.style, CursorStyle::ALL, |s| s.label().into())
        });
        toggle(ui, "Smooth movement", &mut c.smooth);
        toggle(ui, "Blink while waiting", &mut c.blink);
        if c.blink {
            row(ui, "Blink interval", |ui| {
                ui.add(Slider::new(&mut c.blink_ms, 100..=2000).suffix(" ms"))
            });
        }

        section(ui, "Window");
        let a = &mut self.settings.appearance;
        row(ui, "Interface scale", |ui| {
            // Applied on release, because the slider itself scales with it.
            let id = ui.make_persistent_id("scale");
            let mut v = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(a.ui_scale);
            let r = ui.add(Slider::new(&mut v, 0.6..=2.5).step_by(0.05));
            if r.dragged() || r.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, v));
            }
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                a.ui_scale = v;
            }
            if !r.dragged() {
                ui.data_mut(|d| d.remove::<f32>(id));
            }
        });
        toggle(ui, "Show sidebar", &mut a.sidebar);
        toggle(ui, "Hide sidebar while typing", &mut a.focus_mode);
        toggle(ui, "Fullscreen", &mut a.fullscreen);
    }

    fn typing_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let t = &mut self.settings.typing;
        section(ui, "While typing, show");
        toggle(ui, "WPM", &mut t.show_wpm);
        toggle(ui, "Accuracy", &mut t.show_accuracy);
        toggle(ui, "Timer", &mut t.show_timer);
        toggle(ui, "Progress", &mut t.show_progress);
        toggle(ui, "Keyboard with the next key", &mut t.show_keyboard);

        section(ui, "Input");
        toggle(ui, "Allow backspace", &mut t.allow_backspace);
        toggle(ui, "Stop on error", &mut t.stop_on_error);
        toggle(ui, "Space skips the rest of a word", &mut t.space_skips_word);
        row(ui, "Extra characters", |ui| {
            choose(ui, "extras", &mut t.extras, &[ExtraMode::Insert, ExtraMode::Substitute], |e| {
                match e {
                    ExtraMode::Insert => "Show beside the word".into(),
                    ExtraMode::Substitute => "Count as a wrong space".into(),
                }
            })
        });
        toggle(ui, "Ignore held keys", &mut t.ignore_repeat);

        section(ui, "Free practice only");
        toggle(ui, "Allow paste", &mut t.allow_paste);
        toggle(ui, "Allow cursor keys", &mut t.allow_navigation);
        muted(ui, &p, "Sessions that use them are not ranked.");

        section(ui, "Text");
        toggle(ui, "Keep words together", &mut t.wrap_words);
        row(ui, "Visible lines", |ui| ui.add(Slider::new(&mut t.visible_lines, 1..=20)));
        row(ui, "Scrolling", |ui| {
            choose(ui, "scroll", &mut t.scroll, ScrollMode::ALL, |s| s.label().into())
        });

        section(ui, "Start and end");
        toggle(ui, "Clock starts with the first key", &mut t.start_on_input);
        row(ui, "Countdown", |ui| {
            ui.add(
                Slider::new(&mut t.countdown, 0..=10).suffix(" s").custom_formatter(|v, _| {
                    if v == 0.0 { "Off".into() } else { format!("{v:.0}") }
                }),
            )
        });
        row(ui, "When the window loses focus", |ui| {
            choose(ui, "focus", &mut t.focus_loss, FocusLoss::ALL, |f| f.label().into())
        });
        toggle(ui, "Ask before restarting", &mut t.confirm_restart);
        toggle(ui, "Save unfinished sessions", &mut t.save_incomplete);
    }

    fn training_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let layouts: Vec<String> = self.settings.layouts().into_iter().map(|l| l.name).collect();
        let t = &mut self.settings.training;
        section(ui, "Goals");
        row(ui, "Target speed", |ui| {
            ui.add(Slider::new(&mut t.target_wpm, 10..=300).suffix(" WPM"))
        });
        row(ui, "Target accuracy", |ui| {
            ui.add(Slider::new(&mut t.target_accuracy, 80..=100).suffix("%"))
        });
        row(ui, "Daily goal", |ui| {
            ui.add(DragValue::new(&mut t.daily_minutes).range(1..=240).suffix(" min"))
        });
        section(ui, "Material");
        row(ui, "Language", |ui| {
            choose(ui, "train lang", &mut t.language, &Language::ALL, |l| l.label().into())
        });
        row(ui, "Keyboard layout", |ui| {
            choose(ui, "train layout", &mut t.layout, &layouts, Clone::clone)
        });
        row(ui, "Adaptive focus", |ui| {
            choose(ui, "train mix", &mut t.intensity, Intensity::ALL, |i| i.label().into())
        });
        toggle(ui, "Adjust difficulty automatically", &mut t.auto_difficulty);
        if !t.auto_difficulty {
            row(ui, "Difficulty", |ui| ui.add(Slider::new(&mut t.difficulty, 1..=10)));
        }
        section(ui, "Weakness detection");
        let w = &mut t.weakness;
        row(ui, "Sensitivity", |ui| {
            ui.add(Slider::new(&mut w.sensitivity, 0.5..=2.0).step_by(0.1))
                .on_hover_text("Higher values flag smaller problems")
        });
        row(ui, "Attempts needed", |ui| {
            ui.add(Slider::new(&mut w.min_samples, 5..=500).logarithmic(true))
        });
        row(ui, "Weight of old sessions", |ui| {
            ui.add(Slider::new(&mut w.history_weight, 0.0..=1.0).step_by(0.05))
        });
        if ui.button("Reset weakness detection").clicked() {
            *w = Default::default();
        }
        muted(ui, &p, "Changes apply to all existing statistics at once.");
    }

    fn keyboard_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let layouts = self.settings.layouts();
        let names: Vec<String> = layouts.iter().map(|l| l.name.clone()).collect();
        section(ui, "Layout");
        row(ui, "Keyboard layout", |ui| {
            choose(ui, "kb layout", &mut self.settings.training.layout, &names, Clone::clone)
        });
        muted(
            ui,
            &p,
            "This must match the layout set in the operating system. It does not change what your keys type.",
        );
        row(ui, "Shape", |ui| {
            let shapes = [Geometry::Staggered, Geometry::Ortholinear];
            choose(ui, "geometry", &mut self.settings.keyboard.geometry, &shapes, |g| match g {
                Geometry::Staggered => "Staggered rows".into(),
                Geometry::Ortholinear => "Straight columns".into(),
            })
        });
        let current = self.settings.training.layout.clone();
        let custom = self.settings.keyboard.custom_layouts.iter().any(|l| l.name == current);
        ui.horizontal(|ui| {
            let def = layouts.iter().find(|l| l.name == current);
            if let Some(def) = def {
                if ui.button("Copy this layout to edit it").clicked() {
                    self.settings_page.layout = Some(LayoutDraft::from(def, false));
                }
                if custom && ui.button("Edit").clicked() {
                    self.settings_page.layout = Some(LayoutDraft::from(def, true));
                }
            }
            if custom && ui.button("Delete layout").clicked() {
                self.settings.keyboard.custom_layouts.retain(|l| l.name != current);
                self.settings.training.layout = "QWERTY".into();
            }
        });
        if let Some(draft) = &mut self.settings_page.layout {
            section(ui, "Edit layout");
            row(ui, "Name", |ui| ui.add(TextEdit::singleline(&mut draft.name).char_limit(40)));
            for (i, name) in ["Number row", "Top row", "Home row", "Bottom row"].iter().enumerate()
            {
                row(ui, name, |ui| {
                    ui.horizontal(|ui| {
                        for s in [&mut draft.base[i], &mut draft.shift[i]] {
                            ui.add(
                                TextEdit::singleline(s)
                                    .code_editor()
                                    .desired_width(150.0)
                                    .char_limit(20),
                            );
                        }
                    });
                });
            }
            row(ui, "Extra ISO key", |ui| {
                ui.add(TextEdit::singleline(&mut draft.iso).desired_width(60.0).char_limit(4))
            });
            muted(
                ui,
                &p,
                "Left: without Shift. Right: with Shift. Rows have 13, 13, 11 and 10 keys.",
            );
            if let Some(e) = &draft.error {
                ui.label(RichText::new(format!("Not saved: {e}.")).color(p.incorrect));
            }
            let (mut save, mut cancel) = (false, false);
            ui.horizontal(|ui| {
                save = ui.button("Save layout").clicked();
                cancel = ui.button("Cancel").clicked();
            });
            if save {
                match draft.build(&layouts) {
                    Ok(def) => {
                        let list = &mut self.settings.keyboard.custom_layouts;
                        list.retain(|l| draft.original.as_ref() != Some(&l.name));
                        self.settings.training.layout.clone_from(&def.name);
                        list.push(def);
                        self.settings_page.layout = None;
                    }
                    Err(e) => draft.error = Some(e),
                }
            } else if cancel {
                self.settings_page.layout = None;
            }
        }

        section(ui, "Fingers");
        muted(
            ui,
            &p,
            "Choose a finger, then click the keys it types. The finger statistics follow this assignment.",
        );
        ui.horizontal_wrapped(|ui| {
            for (i, name) in FINGER_NAMES.iter().enumerate() {
                ui.selectable_value(&mut self.settings_page.finger, i as u8, *name);
            }
        });
        let finger = self.settings_page.finger;
        let keyboard = self.keyboard.clone();
        let clicked = keyboard_view::show(ui, &p, &keyboard, 760.0, true, |i| {
            let f = keyboard.keys[i].finger;
            let fill: Color32 = mix(p.background, p.accent, if f == finger { 0.6 } else { 0.08 });
            // Initials, so the assignment is readable without color.
            let name = FINGER_NAMES.get(usize::from(f)).unwrap_or(&"");
            let caption =
                name.split(' ').filter_map(|w| w.get(..1)).collect::<String>().to_uppercase();
            KeyPaint { fill: Some(fill), caption, outline: false }
        });
        if let Some(i) = clicked {
            let mut fingers: Vec<u8> = keyboard.keys.iter().map(|k| k.finger).collect();
            fingers[i] = finger;
            self.settings.keyboard.fingers = fingers;
        }
        if !self.settings.keyboard.fingers.is_empty() && ui.button("Reset fingers").clicked() {
            self.settings.keyboard.fingers.clear();
        }
    }

    fn shortcut_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        self.capture_shortcut(ui);
        if let Some(e) = &self.settings_page.shortcut_error {
            ui.label(RichText::new(format!("Not changed: {e}.")).color(p.incorrect));
        }
        ui.add_space(8.0);
        egui::Grid::new("shortcuts").num_columns(3).spacing([28.0, 8.0]).show(ui, |ui| {
            for action in Action::ALL {
                ui.label(action.label());
                match self.settings_page.capture {
                    Some((a, first)) if a == action => {
                        match first {
                            None => ui.label("Press the new shortcut"),
                            Some(c) => ui.label(format!("{c}, then press the second key")),
                        };
                        if ui.button("Cancel").clicked() {
                            self.settings_page.capture = None;
                        }
                    }
                    _ => {
                        ui.label(self.settings.shortcuts.text(action).replace(", ", " then "));
                        if ui.button("Change").clicked() {
                            self.settings_page.capture = Some((action, None));
                            self.settings_page.shortcut_error = None;
                        }
                    }
                }
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        muted(
            ui,
            &p,
            "Tab alone starts a two-key shortcut, such as Tab then Enter. Keys that type text need Ctrl or Alt.",
        );
        if ui.button("Reset shortcuts").clicked() {
            self.settings.shortcuts = Shortcuts::default();
            self.settings_page.shortcut_error = None;
        }
    }

    fn capture_shortcut(&mut self, ui: &mut Ui) {
        let Some((action, first)) = self.settings_page.capture else { return };
        // Keeps Tab, Enter and Space from reaching the buttons.
        let events = ui.ctx().input_mut(|i| {
            let (keys, rest): (Vec<Event>, Vec<Event>) = std::mem::take(&mut i.events)
                .into_iter()
                .partition(|e| matches!(e, Event::Key { .. } | Event::Text(_)));
            i.events = rest;
            keys
        });
        for e in events {
            let Event::Key { key, pressed: true, repeat: false, modifiers: m, .. } = e else {
                continue;
            };
            let chord = Chord { ctrl: m.command, shift: m.shift, alt: m.alt, key };
            if first.is_none() && key == Key::Tab && !m.any() {
                self.settings_page.capture = Some((action, Some(chord)));
                return;
            }
            let text = match first {
                Some(f) => Binding { first: f, then: Some(chord) }.to_string(),
                None => chord.to_string(),
            };
            let result = text.parse().and_then(|b| self.settings.shortcuts.set(action, b));
            self.settings_page.shortcut_error = result.err().map(|e| e.to_string());
            self.settings_page.capture = None;
            return;
        }
    }

    fn data_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        let current = self.profile();

        section(ui, "Profiles");
        muted(ui, &p, "Each profile has its own history, statistics, texts and settings.");
        for profile in &data.profiles {
            ui.horizontal(|ui| {
                let active = profile.id == current;
                match &mut self.settings_page.rename {
                    Some(name) if active => {
                        ui.add(TextEdit::singleline(name).char_limit(40).desired_width(180.0));
                        let ok = !name.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new("Save name")).clicked() {
                            let name = name.trim().to_owned();
                            self.settings_page.rename = None;
                            self.change(move |repo, id| repo.rename_profile(id, &name));
                        } else if ui.button("Cancel").clicked() {
                            self.settings_page.rename = None;
                        }
                    }
                    _ => {
                        ui.label(RichText::new(&profile.name).strong());
                        if active {
                            muted(ui, &p, "Active");
                            if ui.button("Rename").clicked() {
                                self.settings_page.rename = Some(profile.name.clone());
                            }
                        } else if ui.button("Switch to").clicked() {
                            self.out.send(Msg::Switch(profile.id, None));
                        }
                        if data.profiles.len() > 1 && ui.button("Delete…").clicked() {
                            self.confirm = Some(Confirm::DeleteProfile(profile.id));
                        }
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            let name = &mut self.settings_page.new_profile;
            ui.add(
                TextEdit::singleline(name).hint_text("Name").char_limit(40).desired_width(180.0),
            );
            if ui
                .add_enabled(!name.trim().is_empty(), egui::Button::new("Create profile"))
                .clicked()
            {
                let name = std::mem::take(name).trim().to_owned();
                self.job(move |repo, out| {
                    out.send(Msg::Switch(repo.create_profile(&name)?, None));
                    Ok(())
                });
            }
        });

        section(ui, "Backup and export");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Back up this profile…").clicked() {
                self.export_backup();
            }
            if ui.button("Import backup…").clicked() {
                self.import_backup();
            }
            if ui.button("History as CSV…").clicked() {
                self.export_sessions();
            }
            if ui.button("Key statistics as CSV…").clicked() {
                self.export_statistics();
            }
        });
        muted(
            ui,
            &p,
            "A backup holds history, texts and settings. It is imported as a new profile and never overwrites one.",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Export settings…").clicked()
                && let Some(path) = save_dialog("Settings", "toml", "keywright-settings.toml")
            {
                match self.settings.save(&path) {
                    Ok(()) => self.notify("Settings exported.", false),
                    Err(e) => self.notify(e, true),
                }
            }
            if ui.button("Import settings…").clicked()
                && let Some(path) =
                    rfd::FileDialog::new().add_filter("Settings", &["toml"]).pick_file()
            {
                let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
                match read.and_then(|t| Settings::from_toml(&t).map_err(|e| e.message().to_owned()))
                {
                    Ok(s) => {
                        self.settings = s;
                        self.notify("Settings imported.", false);
                    }
                    Err(e) => self.notify(format!("The settings file cannot be used: {e}"), true),
                }
            }
        });

        section(ui, "Privacy and storage");
        toggle(ui, "Store every keystroke", &mut self.settings.typing.keep_keystrokes);
        muted(
            ui,
            &p,
            "Off: a session keeps its results, speed curve and per-key statistics. On: it also keeps the text, each key press and its time, about 20 kB per minute. Text typed without saving is never stored. Nothing leaves this computer.",
        );
        row(ui, "Delete old sessions", |ui| {
            let days = self.settings.data.retention_days;
            let mut chosen = days;
            choose(ui, "retention", &mut chosen, &[0, 30, 90, 180, 365, 730], |d| match d {
                0 => "Never".into(),
                d => format!("After {d} days"),
            });
            if chosen == 0 {
                self.settings.data.retention_days = 0;
            } else if chosen != days {
                self.confirm = Some(Confirm::DeleteOldSessions(chosen));
            }
        });
        toggle(ui, "Achievements", &mut self.settings.data.achievements);
        if self.settings.data.achievements {
            toggle(
                ui,
                "Show a note for new achievements",
                &mut self.settings.data.achievement_notices,
            );
        }
        muted(
            ui,
            &p,
            format!(
                "Files are in {}",
                self.paths.database().parent().unwrap_or(&self.paths.database()).display()
            ),
        );

        section(ui, "Reset");
        ui.horizontal(|ui| {
            if ui.button("Reset settings…").clicked() {
                self.confirm = Some(Confirm::ResetSettings);
            }
            if ui.button("Delete all statistics…").clicked() {
                self.confirm = Some(Confirm::ResetStatistics);
            }
        });
        section(ui, "About");
        muted(
            ui,
            &p,
            format!(
                "Keywright {}. MIT license. No network access, no telemetry.",
                env!("CARGO_PKG_VERSION")
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_drafts_are_checked() {
        let all = crate::keyboard::builtin();
        let mut d = LayoutDraft::from(&all[0], false);
        assert_eq!(d.build(&all).unwrap().name, format!("My {}", all[0].name));
        d.iso = "<".into();
        assert!(d.build(&all).is_err());
        d.iso.clear();
        d.name = all[1].name.clone();
        assert!(d.build(&all).is_err());
        d.name = "X".into();
        d.base[0].pop();
        assert!(d.build(&all).is_err());
    }

    #[test]
    fn theme_names_stay_unique() {
        let themes = Theme::builtin();
        assert_eq!(free_name("Graphite", &themes), "Graphite 2");
        assert_eq!(free_name("New", &themes), "New");
    }
}

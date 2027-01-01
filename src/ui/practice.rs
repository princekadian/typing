//! Practice, typing tests, adaptive training and the editor for own texts.

use eframe::egui::{self, DragValue, ProgressBar, RichText, TextEdit, Ui};

use super::app::{App, Confirm};
use super::typing::Recipe;
use super::widgets::{choose, duration, muted, primary, row, section, show_token, title, toggle};
use crate::analytics::stats::TokenKind;
use crate::analytics::weakness::{self, Assessment};
use crate::config::settings::Intensity;
use crate::content::{CodeLang, Language, Whitespace, prepare};
use crate::db::repository::Exercise;
use crate::session::{Content, Limit, Mode, TestConfig};
use crate::training::generator::Targets;
use crate::training::planner::Goal;

/// Longest own text, in bytes. Anything a person can type in one sitting is far below.
const MAX_TEXT: usize = 200_000;
const TIMES: [u32; 5] = [15, 30, 60, 120, 300];
const WORDS: [u32; 5] = [10, 25, 50, 100, 200];
const PLAN_MINUTES: [u32; 5] = [5, 10, 15, 20, 30];

#[derive(Default)]
pub struct Editor {
    /// Zero for a new exercise.
    id: i64,
    name: String,
    collection: String,
    text: String,
    whitespace: Whitespace,
}

pub struct State {
    pub test: TestConfig,
    practice: TestConfig,
    drill: String,
    editor: Option<Editor>,
    /// Old and new name while a collection is renamed.
    renaming: Option<(String, String)>,
    last_text: Option<i64>,
    plan_minutes: Option<u32>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            test: TestConfig { difficulty: 3, ..Default::default() },
            practice: TestConfig { mode: Mode::Practice, difficulty: 3, ..Default::default() },
            drill: String::new(),
            editor: None,
            renaming: None,
            last_text: None,
            plan_minutes: None,
        }
    }
}

impl State {
    pub fn forget(&mut self, id: i64) {
        if self.editor.as_ref().is_some_and(|e| e.id == id) {
            self.editor = None;
        }
    }
}

/// Preset buttons plus a free value, for time and word limits.
fn limit_editor(ui: &mut Ui, limit: &mut Limit, allow_text: bool) {
    row(ui, "Time", |ui| {
        ui.horizontal_wrapped(|ui| {
            for s in TIMES {
                ui.selectable_value(limit, Limit::Seconds(s), Limit::Seconds(s).label());
            }
            let mut custom = if let Limit::Seconds(s) = *limit { s } else { 90 };
            let drag = DragValue::new(&mut custom).range(5..=7200).suffix(" s");
            if ui.add(drag).on_hover_text("Any time in seconds").changed() {
                *limit = Limit::Seconds(custom);
            }
        });
    });
    row(ui, "or words", |ui| {
        ui.horizontal_wrapped(|ui| {
            for n in WORDS {
                ui.selectable_value(limit, Limit::Words(n), n.to_string());
            }
            let mut custom = if let Limit::Words(n) = *limit { n } else { 75 };
            let drag = DragValue::new(&mut custom).range(1..=5000).suffix(" words");
            if ui.add(drag).on_hover_text("Any number of words").changed() {
                *limit = Limit::Words(custom);
            }
            if allow_text {
                ui.selectable_value(limit, Limit::Text, "One full text");
            }
        });
    });
}

fn options_editor(ui: &mut Ui, c: &mut TestConfig, level: bool) {
    if c.content.takes_modifiers() {
        row(ui, "Add to the words", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut c.capitals, "Capitals");
                ui.checkbox(&mut c.punctuation, "Punctuation");
                ui.checkbox(&mut c.numbers, "Numbers");
                ui.checkbox(&mut c.symbols, "Symbols");
            });
        });
        if c.content != Content::Weak {
            row(ui, "Weak keys", |ui| {
                ui.checkbox(&mut c.weak_focus, "Prefer words with my weak keys")
            });
        }
    }
    if level && matches!(c.content, Content::Weak | Content::Mixed) {
        row(ui, "Difficulty", |ui| ui.add(egui::Slider::new(&mut c.difficulty, 1..=10)));
    }
    row(ui, "Rules", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut c.no_backspace, "No backspace");
            ui.checkbox(&mut c.strict, "Stop on error")
                .on_hover_text("The cursor waits until the right key is pressed");
            ui.checkbox(&mut c.blind, "Blind").on_hover_text("Errors stay hidden until the end");
            ui.checkbox(&mut c.pace, "Pace marker")
                .on_hover_text("A marker moves through the text at your target speed");
        });
    });
}

fn language_editor(ui: &mut Ui, c: &mut TestConfig) {
    let words = matches!(
        c.content,
        Content::Common
            | Content::Random
            | Content::Invented
            | Content::Sentences
            | Content::Paragraphs
            | Content::Weak
            | Content::Mixed
    );
    if words {
        row(ui, "Language", |ui| {
            choose(ui, "language", &mut c.language, &Language::ALL, |l| l.label().into())
        });
    }
    if c.language != Language::English
        && matches!(c.content, Content::Sentences | Content::Paragraphs)
    {
        ui.label("Bundled sentences are English. Other languages get word sequences shaped like sentences.");
    }
}

fn reasons(a: &Assessment) -> String {
    a.reasons.iter().map(|r| r.label()).collect::<Vec<_>>().join(", ")
}

impl App {
    pub(super) fn tests_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        title(ui, "Typing tests");
        muted(
            ui,
            &p,
            "Results with the same settings are compared with each other and share a record.",
        );
        ui.add_space(8.0);
        let c = &mut self.practice.test;
        row(ui, "Text", |ui| {
            let simple: Vec<Content> =
                Content::SIMPLE.into_iter().filter(|c| *c != Content::Weak).collect();
            choose(ui, "test content", &mut c.content, &simple, Content::label)
        });
        limit_editor(
            ui,
            &mut c.limit,
            matches!(c.content, Content::Sentences | Content::Paragraphs),
        );
        language_editor(ui, c);
        options_editor(ui, c, true);
        ui.add_space(12.0);
        let config = c.clone();
        let key = config.key();
        if primary(ui, &p, "Start test").clicked() {
            return self.start(config);
        }
        ui.add_space(8.0);
        let record = self.data.records.iter().find(|r| r.config_key == key);
        match record {
            Some(r) => muted(
                ui,
                &p,
                format!("Your record: {:.1} WPM with {:.1}% accuracy", r.wpm, r.accuracy),
            ),
            None => muted(ui, &p, "No result with these settings yet."),
        };
    }

    pub(super) fn practice_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        if self.practice.editor.is_some() {
            return self.editor(ui);
        }
        title(ui, "Practice");
        let target = self.settings.training.target_accuracy;
        let c = &mut self.practice.practice;
        row(ui, "Kind", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (mode, hint) in [
                    (
                        Mode::Practice,
                        "Free practice. Paste and cursor keys can be allowed in the settings.",
                    ),
                    (Mode::Accuracy, "Reach your accuracy target. Speed does not matter."),
                    (Mode::Speed, "Short and fast, with the pace marker at your target speed."),
                    (Mode::Endurance, "Ten minutes at an even speed."),
                    (Mode::Burst, "Fifteen seconds at full speed."),
                ] {
                    let chosen =
                        ui.selectable_label(c.mode == mode, mode.label()).on_hover_text(hint);
                    if chosen.clicked() {
                        let keep = TestConfig {
                            mode,
                            min_accuracy: 0,
                            pace: false,
                            strict: false,
                            ..c.clone()
                        };
                        *c = match mode {
                            Mode::Accuracy => TestConfig { min_accuracy: target, ..keep },
                            Mode::Speed => {
                                TestConfig { limit: Limit::Seconds(30), pace: true, ..keep }
                            }
                            Mode::Endurance => TestConfig { limit: Limit::Seconds(600), ..keep },
                            Mode::Burst => TestConfig { limit: Limit::Seconds(15), ..keep },
                            _ => keep,
                        };
                    }
                }
            });
        });
        row(ui, "Text", |ui| {
            let mut all: Vec<Content> = Content::SIMPLE.to_vec();
            all.extend(CodeLang::ALL.map(Content::Code));
            let label = |c: &Content| match c {
                Content::Code(l) => format!("Code: {}", l.label()),
                c => c.label(),
            };
            choose(ui, "practice content", &mut c.content, &all, label)
        });
        let whole =
            matches!(c.content, Content::Sentences | Content::Paragraphs | Content::Code(_));
        limit_editor(ui, &mut c.limit, whole);
        language_editor(ui, c);
        options_editor(ui, c, true);
        if c.mode == Mode::Accuracy {
            row(ui, "Accuracy goal", |ui| {
                ui.add(egui::Slider::new(&mut c.min_accuracy, 80..=100).suffix("%"))
            });
        }
        ui.add_space(12.0);
        if primary(ui, &p, "Start practice").clicked() {
            let config = c.clone();
            return self.start(config);
        }

        section(ui, "Drill");
        muted(
            ui,
            &p,
            "Repeat single keys or combinations, separated by spaces, for example: th ;  qu",
        );
        let mut drill = false;
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut self.practice.drill)
                .hint_text("Keys or combinations")
                .char_limit(80)
                .desired_width(260.0);
            let enter = ui.add(edit).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            drill = ui.button("Start drill").clicked() || enter;
        });
        if drill {
            let tokens: Vec<String> =
                self.practice.drill.split_whitespace().take(12).map(str::to_owned).collect();
            if tokens.is_empty() {
                self.notify("Enter at least one key for the drill.", true);
            } else {
                let c = &self.practice.practice;
                let config = TestConfig {
                    mode: Mode::Practice,
                    content: Content::Drill(tokens),
                    limit: c.limit,
                    ..Default::default()
                };
                return self.start(config);
            }
        }
        self.exercise_list(ui);
    }

    fn exercise_list(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        section(ui, "Your texts");
        let mut random = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("New text").clicked() {
                self.practice.editor =
                    Some(Editor { collection: "My texts".into(), ..Default::default() });
            }
            if ui.button("Import text file…").clicked() {
                self.import_text();
            }
            if !data.exercises.is_empty() {
                random = ui.button("Random text").clicked();
                let last = self.practice.last_text;
                if let Some(e) = data.exercises.iter().find(|e| Some(e.id) == last)
                    && ui.button(format!("Repeat \"{}\"", e.name)).clicked()
                {
                    self.start_exercise(e.id);
                }
            }
        });
        if random {
            let others: Vec<i64> = data
                .exercises
                .iter()
                .map(|e| e.id)
                .filter(|id| data.exercises.len() == 1 || Some(*id) != self.practice.last_text)
                .collect();
            let pick =
                self.input_time.elapsed().subsec_nanos() as usize + crate::db::unix_now() as usize;
            return self.start_exercise(others[pick % others.len()]);
        }
        if data.exercises.is_empty() {
            muted(
                ui,
                &p,
                "Add a text to practise with your own material. It stays on this computer.",
            );
        }
        let mut collections: Vec<&str> =
            data.exercises.iter().map(|e| e.collection.as_str()).collect();
        collections.sort_unstable();
        collections.dedup();
        for name in collections {
            ui.add_space(6.0);
            ui.horizontal(|ui| match &mut self.practice.renaming {
                Some((old, new)) if old == name => {
                    ui.add(TextEdit::singleline(new).char_limit(60).desired_width(200.0));
                    let ok = !new.trim().is_empty();
                    if ui.add_enabled(ok, egui::Button::new("Rename")).clicked() {
                        let (old, new) = (old.clone(), new.trim().to_owned());
                        self.practice.renaming = None;
                        self.change(move |repo, profile| {
                            repo.rename_collection(profile, &old, &new)
                        });
                    } else if ui.button("Cancel").clicked() {
                        self.practice.renaming = None;
                    }
                }
                _ => {
                    ui.label(RichText::new(name).strong());
                    if ui.small_button("Rename").clicked() {
                        self.practice.renaming = Some((name.into(), name.into()));
                    }
                }
            });
            for e in data.exercises.iter().filter(|e| e.collection == name) {
                ui.horizontal(|ui| {
                    if ui.button("Type").clicked() {
                        self.start_exercise(e.id);
                    }
                    if ui.button("Edit").clicked() {
                        self.practice.editor = Some(Editor {
                            id: e.id,
                            name: e.name.clone(),
                            collection: e.collection.clone(),
                            text: e.text.clone(),
                            whitespace: Whitespace::Exact,
                        });
                    }
                    if ui.button("Delete…").clicked() {
                        self.confirm = Some(Confirm::DeleteExercise(e.id));
                    }
                    ui.label(&e.name);
                    muted(ui, &p, format!("{} words", e.text.split_whitespace().count()));
                });
            }
        }
    }

    fn start_exercise(&mut self, id: i64) {
        self.practice.last_text = Some(id);
        let c = TestConfig {
            content: Content::Custom(id),
            limit: Limit::Text,
            ..self.practice.practice.clone()
        };
        self.start(c);
    }

    fn import_text(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Text", &["txt", "md", "text"])
            .add_filter("All files", &["*"])
            .pick_file()
        else {
            return;
        };
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > MAX_TEXT as u64 {
            return self.notify(format!("The file is larger than {} kB.", MAX_TEXT / 1000), true);
        }
        match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| String::from_utf8(b).map_err(|_| "it is not UTF-8 text".to_owned()))
        {
            Ok(text) => {
                let name =
                    path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
                let text = text.trim_start_matches('\u{feff}').to_owned();
                self.practice.editor = Some(Editor {
                    name,
                    collection: "Imported".into(),
                    text,
                    ..Default::default()
                });
            }
            Err(e) => self.notify(format!("The file cannot be used: {e}."), true),
        }
    }

    fn editor(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let Some(e) = &mut self.practice.editor else { return };
        title(ui, if e.id == 0 { "New text" } else { "Edit text" });
        row(ui, "Name", |ui| {
            ui.add(TextEdit::singleline(&mut e.name).char_limit(80).desired_width(280.0))
        });
        row(ui, "Collection", |ui| {
            ui.add(TextEdit::singleline(&mut e.collection).char_limit(60).desired_width(280.0))
        });
        row(ui, "Line breaks and spaces", |ui| {
            choose(ui, "whitespace", &mut e.whitespace, &Whitespace::ALL, |w| w.label().into())
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("text editor").max_height(320.0).show(ui, |ui| {
            let edit = TextEdit::multiline(&mut e.text)
                .hint_text("Type or paste the text here")
                .char_limit(MAX_TEXT)
                .desired_rows(12)
                .desired_width(f32::INFINITY);
            ui.add(edit);
        });
        let text = prepare(&e.text, e.whitespace);
        let valid = !text.trim().is_empty();
        muted(
            ui,
            &p,
            format!(
                "{} words, {} characters to type",
                text.split_whitespace().count(),
                text.chars().count()
            ),
        );
        ui.add_space(8.0);
        let (mut save, mut once, mut close) = (false, false, false);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(valid, |ui| {
                save = primary(ui, &p, "Save").clicked();
                once = ui.button("Type without saving").clicked();
            });
            close = ui.button("Cancel").clicked();
        });
        muted(
            ui,
            &p,
            "\"Type without saving\" keeps the result but never writes the text to disk.",
        );
        if save {
            let or = |s: &str, default: &str| {
                if s.trim().is_empty() { default.to_owned() } else { s.trim().to_owned() }
            };
            let exercise = Exercise {
                id: e.id,
                collection: or(&e.collection, "My texts"),
                name: or(&e.name, "Untitled"),
                text,
            };
            self.change(move |repo, profile| repo.save_exercise(profile, &exercise).map(|_| ()));
            self.practice.editor = None;
        } else if once {
            let config = TestConfig {
                content: Content::Custom(0),
                limit: Limit::Text,
                ..self.practice.practice.clone()
            };
            self.start_recipe(Recipe {
                config,
                seed: 1,
                targets: Targets::default(),
                tokens: vec![],
                custom: Some(text),
                keep: true,
                plan_step: None,
            });
        } else if close {
            self.practice.editor = None;
        }
    }

    pub(super) fn adaptive_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        title(ui, "Adaptive training");
        let config = self.adaptive_config();
        let selection = self.preview_selection();
        ui.label(
            "Builds natural text around your weak keys and combinations, repeats what you recently improved, and mixes in general practice.",
        );
        ui.add_space(6.0);
        let text = if selection.evidence {
            let list: Vec<String> = selection.tokens.iter().map(|t| show_token(t)).collect();
            format!("Next session targets: {}", list.join("  "))
        } else {
            "There is not enough data yet, so the first sessions cover all letters evenly.".into()
        };
        ui.label(RichText::new(text).size(16.0));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if primary(ui, &p, "Start adaptive session").clicked() {
                self.start(config.clone());
            }
            if ui
                .button("One-minute assessment")
                .on_hover_text("Optional. Sets a fitting starting level.")
                .clicked()
            {
                let c = TestConfig {
                    mode: Mode::Assessment,
                    language: self.settings.training.language,
                    capitals: true,
                    punctuation: true,
                    ..Default::default()
                };
                self.start(c);
            }
        });
        muted(ui, &p, format!("Level {} of 10: {}", config.difficulty, config.label()));

        section(ui, "Setup");
        let t = &mut self.settings.training;
        row(ui, "Focus", |ui| {
            choose(ui, "intensity", &mut t.intensity, Intensity::ALL, |i| i.label().into())
        });
        if t.intensity == Intensity::Custom {
            let m = &mut t.custom_mix;
            row(ui, "Weak material", |ui| {
                ui.add(egui::Slider::new(&mut m.targeted, 0..=100).suffix("%"))
            });
            let rest = 100 - m.targeted;
            m.consolidation = m.consolidation.min(rest);
            row(ui, "Consolidation", |ui| {
                ui.add(egui::Slider::new(&mut m.consolidation, 0..=rest).suffix("%"))
            });
        }
        let m = t.mix();
        let general = 100 - m.targeted - m.consolidation;
        muted(
            ui,
            &p,
            format!(
                "{}% weak material, {}% consolidation, {general}% general text",
                m.targeted, m.consolidation
            ),
        );
        toggle(ui, "Adjust difficulty automatically", &mut t.auto_difficulty);
        if !t.auto_difficulty {
            row(ui, "Difficulty", |ui| ui.add(egui::Slider::new(&mut t.difficulty, 1..=10)));
        }
        row(ui, "Goals", |ui| {
            ui.horizontal_wrapped(|ui| {
                for g in Goal::ALL {
                    let mut on = t.goals.contains(&g);
                    if ui.checkbox(&mut on, g.label()).changed() {
                        t.goals.retain(|x| *x != g);
                        if on {
                            t.goals.push(g);
                        }
                    }
                }
            });
        });

        section(ui, "Plan for today");
        let mut start = None;
        if let Some(plan) = &data.plan {
            let total: u32 = plan.steps.iter().map(|s| s.seconds()).sum();
            let done: u32 = plan.steps.iter().filter(|s| s.done).map(|s| s.seconds()).sum();
            let text = format!("{} of {}", duration(f64::from(done)), duration(f64::from(total)));
            let bar = ProgressBar::new(done as f32 / total.max(1) as f32);
            ui.add(bar.desired_width(360.0).fill(p.accent).text(RichText::new(text).color(p.text)));
            let next = plan.steps.iter().position(|s| !s.done);
            egui::Grid::new("plan").num_columns(4).spacing([20.0, 8.0]).show(ui, |ui| {
                for (i, s) in plan.steps.iter().enumerate() {
                    let label = if s.done { "Repeat" } else { "Start" };
                    let clicked =
                        if next == Some(i) { primary(ui, &p, label) } else { ui.button(label) }
                            .clicked();
                    if clicked {
                        start = Some(i);
                    }
                    ui.label(&s.name);
                    ui.label(duration(f64::from(s.seconds())));
                    muted(ui, &p, if s.done { "Done" } else { "" });
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
        }
        let mut minutes =
            self.practice.plan_minutes.unwrap_or(self.settings.training.daily_minutes);
        ui.horizontal_wrapped(|ui| {
            for m in PLAN_MINUTES {
                ui.selectable_value(&mut minutes, m, format!("{m} min"));
            }
            ui.add(DragValue::new(&mut minutes).range(3..=180).suffix(" min"));
            let label = if data.plan.is_some() { "Replace plan" } else { "Create plan" };
            if ui.button(label).clicked() {
                self.create_plan(minutes);
            }
        });
        self.practice.plan_minutes = Some(minutes);
        if let Some(i) = start {
            return self.start_plan_step(i);
        }

        section(ui, "What is weak, and why");
        let weak: Vec<&Assessment> = data
            .ranking
            .weak_chars()
            .take(8)
            .chain(data.ranking.weak_combinations().take(8))
            .collect();
        if weak.is_empty() {
            muted(ui, &p, "Nothing is clearly weak at the moment.");
            return;
        }
        let mut practise = None;
        egui::Grid::new("weak").num_columns(6).spacing([22.0, 6.0]).show(ui, |ui| {
            for h in ["", "Accuracy", "Interval", "Attempts", "Reason", ""] {
                muted(ui, &p, h);
            }
            ui.end_row();
            for a in weak {
                ui.label(RichText::new(&a.token).monospace().size(17.0));
                ui.label(format!("{:.1}%", a.accuracy));
                ui.label(a.interval_ms.map_or("–".into(), |v| format!("{v:.0} ms")))
                    .on_hover_text(format!("Your average is {:.0} ms", a.baseline_ms));
                ui.label(a.samples.to_string());
                let mut why = reasons(a);
                let min = self.settings.training.weakness.min_samples;
                if a.token.chars().count() == 1
                    && let Some((pair, share)) =
                        weakness::isolated_to(&a.token, data.totals.map(TokenKind::Bigram), min)
                {
                    why.push_str(&format!(
                        "; {:.0}% of the errors are in \"{pair}\"",
                        share * 100.0
                    ));
                }
                ui.label(why);
                if ui.small_button("Practise").clicked() {
                    practise = Some(a.token.clone());
                }
                ui.end_row();
            }
        });
        if let Some(t) = practise {
            self.start_tokens(vec![t]);
        }
    }
}

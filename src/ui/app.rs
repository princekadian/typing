//! Application state, message handling, navigation and dialogs.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align, Color32, Event, Frame, Id, Key, Layout, Margin, Modifiers, RichText, Stroke, Ui,
    vec2,
};

use super::theme::{self, Palette};
use super::typing::{Live, Recipe};
use super::{analytics, history, practice, progress, results, settings, widgets};
use crate::analytics::stats::TokenKind;
use crate::audio::Audio;
use crate::config::paths::Paths;
use crate::config::settings::{self as conf, AppState, Settings};
use crate::config::shortcuts::{Action, Chord};
use crate::db::repository::{Detail, Repository, TrendPoint};
use crate::db::worker::Worker;
use crate::db::{self, backup, unix_now};
use crate::keyboard::Keyboard;
use crate::session::{Content, Mode, TestConfig};
use crate::snapshot::Snapshot;
use crate::training::adaptive::{self, Scope};
use crate::training::generator::{Focus, Targets};
use crate::training::planner::{self, Plan, StepKind};

const NOTICE_TIME: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Practice,
    Tests,
    Adaptive,
    Analytics,
    Progress,
    History,
    Achievements,
    Settings,
    Typing,
    Results,
}

const SIDEBAR: [(Page, &str); 9] = [
    (Page::Dashboard, "Dashboard"),
    (Page::Practice, "Practice"),
    (Page::Tests, "Typing tests"),
    (Page::Adaptive, "Adaptive training"),
    (Page::Analytics, "Keyboard analytics"),
    (Page::Progress, "Progress"),
    (Page::History, "History"),
    (Page::Achievements, "Achievements"),
    (Page::Settings, "Settings"),
];

/// Results of background work.
pub enum Msg {
    Loaded(Arc<Snapshot>, Vec<&'static str>),
    /// The finished session has this id now.
    Saved(i64),
    Detail(i64, Option<Box<Detail>>),
    Trend(TokenKind, String, Vec<TrendPoint>),
    /// Another profile should become active, optionally with imported settings.
    Switch(i64, Option<Box<Settings>>),
    Notice(String),
    Error(String),
}

/// Sends messages to the interface and wakes it up.
#[derive(Clone)]
pub struct Outbox {
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Outbox {
    pub fn send(&self, msg: Msg) {
        if self.tx.send(msg).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

/// Destructive actions that need a second click.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    DeleteSession(i64),
    DeleteProfile(i64),
    DeleteExercise(i64),
    DeleteOldSessions(u32),
    ResetStatistics,
    ResetSettings,
    RestartTest,
}

impl Confirm {
    fn text(&self) -> (&'static str, String, &'static str) {
        match self {
            Self::DeleteSession(_) => (
                "Delete this session?",
                "Its results are removed from all averages and key statistics. This cannot be undone.".into(),
                "Delete session",
            ),
            Self::DeleteProfile(_) => (
                "Delete this profile?",
                "All of its history, exercises and settings are deleted. This cannot be undone. Export a backup first if you may need them.".into(),
                "Delete profile",
            ),
            Self::DeleteExercise(_) => {
                ("Delete this exercise?", "Results typed with it are kept.".into(), "Delete exercise")
            }
            Self::DeleteOldSessions(days) => (
                "Delete old sessions automatically?",
                format!("Sessions older than {days} days are deleted now and at every start. This cannot be undone."),
                "Delete and keep doing so",
            ),
            Self::ResetStatistics => (
                "Delete all statistics?",
                "Every session, record, plan and achievement of this profile is deleted. Exercises and settings stay. This cannot be undone.".into(),
                "Delete statistics",
            ),
            Self::ResetSettings => (
                "Reset all settings?",
                "Settings of this profile return to their defaults, including custom themes, layouts and shortcuts.".into(),
                "Reset settings",
            ),
            Self::RestartTest => ("Restart the test?", "The current attempt is discarded.".into(), "Restart"),
        }
    }
}

struct Notice {
    text: String,
    error: bool,
    until: Instant,
}

pub struct App {
    pub paths: Paths,
    state: AppState,
    pub settings: Settings,
    saved: Settings,
    changed_at: Option<Instant>,
    applied: Option<Settings>,
    applied_dark: bool,
    pub db: Worker,
    pub out: Outbox,
    inbox: Receiver<Msg>,
    pub data: Arc<Snapshot>,
    pub loaded: bool,
    pub page: Page,
    /// Where to go back to after typing.
    pub origin: Page,
    pub palette: Palette,
    pub keyboard: Arc<Keyboard>,
    pub live: Option<Live>,
    pub outcome: Option<results::Outcome>,
    pub audio: Option<Audio>,
    notices: Vec<Notice>,
    pub confirm: Option<Confirm>,
    /// When the events of this frame arrived.
    pub input_time: Instant,
    pub previous_input: Instant,
    /// First half of a two-part shortcut.
    armed: Option<(Action, Chord)>,
    fullscreen: bool,
    window: Option<[f32; 2]>,
    /// Process start, until the first page with data is drawn.
    started: Option<Instant>,
    pub practice: practice::State,
    pub analytics: analytics::State,
    pub progress: progress::State,
    pub history: history::State,
    pub settings_page: settings::State,
}

impl App {
    pub fn new(ctx: &egui::Context, paths: Paths, state: AppState) -> std::io::Result<Self> {
        let (tx, inbox) = channel();
        let out = Outbox { tx, ctx: ctx.clone() };
        let warn = out.clone();
        let db = Worker::start(paths.database(), move |w| warn.send(Msg::Error(w)))?;
        let (settings, warning) = Settings::load(&paths.settings(state.profile));
        let dark = ctx.system_theme().is_none_or(|t| t == egui::Theme::Dark);
        let palette = Palette::new(&settings.theme(dark));
        let now = Instant::now();
        let mut app = Self {
            keyboard: Arc::new(settings.keyboard()),
            saved: settings.clone(),
            fullscreen: settings.appearance.fullscreen,
            settings,
            paths,
            state,
            changed_at: None,
            applied: None,
            applied_dark: dark,
            db,
            out,
            inbox,
            data: Arc::default(),
            loaded: false,
            page: Page::Dashboard,
            origin: Page::Dashboard,
            palette,
            live: None,
            outcome: None,
            audio: None,
            notices: Vec::new(),
            confirm: None,
            input_time: now,
            previous_input: now,
            armed: None,
            window: None,
            started: None,
            practice: Default::default(),
            analytics: Default::default(),
            progress: Default::default(),
            history: Default::default(),
            settings_page: Default::default(),
        };
        if let Some(w) = warning {
            app.notify(w, true);
        }
        app.apply_settings(ctx);
        app.prune();
        app.reload();
        Ok(app)
    }

    /// Logs how long it takes until the first page with data.
    pub fn timed(self, started: Instant) -> Self {
        Self { started: Some(started), ..self }
    }

    // Background work

    /// Runs a job on the database thread and reports its failure.
    pub fn job(&self, f: impl FnOnce(&mut Repository, &Outbox) -> db::Result<()> + Send + 'static) {
        let out = self.out.clone();
        self.db.run(move |repo| {
            if let Err(e) = f(repo, &out) {
                tracing::error!("{e}");
                out.send(Msg::Error(format!("That did not work: {e}")));
            }
        });
    }

    pub fn reload(&self) {
        let (profile, params) = (self.state.profile, self.settings.training.weakness);
        self.job(move |repo, out| {
            let (snapshot, new) = Snapshot::load(repo, profile, &params)?;
            out.send(Msg::Loaded(Arc::new(snapshot), new));
            Ok(())
        });
    }

    /// Runs a change for the active profile and then refreshes everything on screen.
    pub fn change(&self, f: impl FnOnce(&mut Repository, i64) -> db::Result<()> + Send + 'static) {
        let profile = self.state.profile;
        self.job(move |repo, _| f(repo, profile));
        self.reload();
    }

    fn prune(&self) {
        let days = self.settings.data.retention_days;
        if days > 0 {
            let before = unix_now() - i64::from(days) * 86_400;
            self.change(move |repo, profile| repo.prune(profile, before).map(|_| ()));
        }
    }

    pub fn notify(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.notices.retain(|n| n.text != text);
        self.notices.push(Notice { text, error, until: Instant::now() + NOTICE_TIME });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.inbox.try_recv() {
            match msg {
                Msg::Loaded(data, new) => {
                    // A reload queued before a profile switch is out of date.
                    let current = self.state.profile;
                    if data.profile != current && data.profiles.iter().any(|p| p.id == current) {
                        continue;
                    }
                    self.state.profile = data.profile;
                    self.data = data;
                    self.loaded = true;
                    let d = &self.settings.data;
                    if d.achievements && d.achievement_notices && !new.is_empty() {
                        self.notify(format!("Achievement earned: {}", new.join(", ")), false);
                    }
                }
                Msg::Saved(id) => {
                    if let Some(o) = self.outcome.as_mut().filter(|o| o.id.is_none()) {
                        o.id = Some(id);
                    }
                }
                Msg::Detail(id, detail) => self.history.receive(id, detail),
                Msg::Trend(kind, token, points) => self.analytics.receive(kind, token, points),
                Msg::Switch(id, settings) => {
                    if let Some(s) = settings {
                        let path = self.paths.settings(id);
                        if let Err(e) = s.save(&path) {
                            self.notify(e, true);
                        }
                    }
                    self.switch_profile(ctx, id);
                }
                Msg::Notice(t) => self.notify(t, false),
                Msg::Error(t) => self.notify(t, true),
            }
        }
    }

    // Settings and profiles

    pub fn profile(&self) -> i64 {
        self.state.profile
    }

    pub fn switch_profile(&mut self, ctx: &egui::Context, id: i64) {
        self.abandon();
        self.save_settings();
        self.state.profile = id;
        let (settings, warning) = Settings::load(&self.paths.settings(id));
        self.saved = settings.clone();
        self.settings = settings;
        if let Some(w) = warning {
            self.notify(w, true);
        }
        self.live = None;
        self.outcome = None;
        self.history = Default::default();
        self.analytics = Default::default();
        self.progress = Default::default();
        self.practice = Default::default();
        if matches!(self.page, Page::Typing | Page::Results) {
            self.page = Page::Dashboard;
        }
        self.loaded = false;
        self.apply_settings(ctx);
        self.prune();
        self.reload();
    }

    fn save_settings(&mut self) {
        self.changed_at = None;
        if self.settings != self.saved {
            self.saved = self.settings.clone();
            let (settings, path) = (self.settings.clone(), self.paths.settings(self.state.profile));
            self.job(move |_, _| settings.save(&path).map_err(db::DbError::Invalid));
        }
    }

    /// Brings fonts, colors, layout and audio in line with the settings.
    fn apply_settings(&mut self, ctx: &egui::Context) {
        let dark = ctx.system_theme().is_none_or(|t| t == egui::Theme::Dark);
        let s = &self.settings;
        let old = self.applied.as_ref();
        let appearance = old.map(|o| &o.appearance);
        let motion = |s: &Settings| {
            s.performance.animations && !s.performance.reduced_motion && !s.performance.low_power
        };
        let fonts = |a: &conf::Appearance| (a.font.clone(), a.font_weight);

        let font_warning = (appearance.map(fonts) != Some(fonts(&s.appearance)))
            .then(|| theme::load_fonts(ctx, &s.appearance))
            .flatten();
        if appearance != Some(&s.appearance)
            || old.map(motion) != Some(motion(s))
            || dark != self.applied_dark
        {
            self.palette = Palette::new(&s.theme(dark));
            theme::apply(ctx, &self.palette, motion(s), s.appearance.ui_scale);
        }
        if old.map(|o| (&o.keyboard, &o.training.layout)) != Some((&s.keyboard, &s.training.layout))
        {
            self.keyboard = Arc::new(s.keyboard());
        }
        if self.fullscreen != s.appearance.fullscreen || (old.is_none() && s.appearance.fullscreen)
        {
            self.fullscreen = s.appearance.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if s.sound.muted {
            self.audio = None;
        } else if self.audio.is_none() {
            let out = self.out.clone();
            self.audio = Audio::open(move |e| out.send(Msg::Error(e)));
        }
        let weakness_changed =
            old.is_some_and(|o| o.training.weakness != s.training.weakness) && self.loaded;
        self.applied = Some(self.settings.clone());
        self.applied_dark = dark;
        if weakness_changed {
            self.reload();
        }
        if let Some(w) = font_warning {
            self.notify(w, true);
        }
    }

    fn track_settings(&mut self, ctx: &egui::Context) {
        let dark = ctx.system_theme().is_none_or(|t| t == egui::Theme::Dark);
        if self.applied.as_ref() != Some(&self.settings) || dark != self.applied_dark {
            self.apply_settings(ctx);
            self.changed_at = Some(Instant::now());
        }
        // Wait until a slider rests before writing the file.
        if let Some(at) = self.changed_at {
            let wait = Duration::from_millis(600);
            if at.elapsed() >= wait {
                self.save_settings();
            } else {
                ctx.request_repaint_after(wait);
            }
        }
    }

    // Starting exercises

    pub fn level(&self) -> u8 {
        let t = &self.settings.training;
        if !t.auto_difficulty {
            return t.difficulty;
        }
        let start = adaptive::recent_wpm(&self.data.sessions, 10)
            .map_or(t.difficulty, adaptive::starting_level);
        adaptive::next_level(&self.data.sessions, f64::from(t.target_accuracy), start)
    }

    pub(super) fn preview_selection(&self) -> adaptive::Selection {
        self.select(Scope::All)
    }

    fn select(&self, scope: Scope) -> adaptive::Selection {
        adaptive::select(
            &self.data.ranking,
            &self.data.sessions,
            &self.keyboard,
            self.settings.training.mix(),
            scope,
            unix_now(),
        )
    }

    pub fn adaptive_config(&self) -> TestConfig {
        let t = &self.settings.training;
        adaptive::config_for(self.level(), t.language, f64::from(t.target_accuracy))
    }

    pub fn recommendation(&self) -> planner::Recommendation {
        let t = &self.settings.training;
        planner::recommend(
            &self.data.sessions,
            &self.data.ranking,
            self.level(),
            t.target_accuracy,
            t.language,
        )
    }

    pub fn start(&mut self, config: TestConfig) {
        self.start_with(config, Scope::All, None);
    }

    pub fn start_with(&mut self, config: TestConfig, scope: Scope, plan_step: Option<usize>) {
        let (mut targets, mut tokens) = (Targets::default(), Vec::new());
        if config.content == Content::Weak || config.weak_focus {
            let s = self.select(scope);
            (targets, tokens) = (s.targets, s.tokens);
        }
        if let Content::Drill(list) = &config.content {
            tokens = list.clone();
        }
        let custom = match &config.content {
            Content::Custom(id) => match self.data.exercises.iter().find(|e| e.id == *id) {
                Some(e) => Some(e.text.clone()),
                None => return self.notify("This exercise no longer exists.", true),
            },
            _ => None,
        };
        self.start_recipe(Recipe {
            config,
            seed: seed(),
            targets,
            tokens,
            custom,
            keep: false,
            plan_step,
        });
    }

    /// Practises the given keys and combinations inside natural words.
    pub fn start_tokens(&mut self, tokens: Vec<String>) {
        let config =
            TestConfig { mode: Mode::Practice, content: Content::Weak, ..self.adaptive_config() };
        let weak = tokens.iter().map(|t| Focus { token: t.clone(), weight: 1.0 }).collect();
        let targets = Targets { weak, consolidate: vec![], mix: self.settings.training.mix() };
        self.start_recipe(Recipe {
            config,
            seed: seed(),
            targets,
            tokens,
            custom: None,
            keep: true,
            plan_step: None,
        });
    }

    pub fn start_recipe(&mut self, recipe: Recipe) {
        let live = Live::new(recipe, &self.settings);
        if live.engine.target.is_empty() {
            return self.notify("There is no text to type.", true);
        }
        self.live = Some(live);
        self.outcome = None;
        self.armed = None;
        if !matches!(self.page, Page::Typing | Page::Results) {
            self.origin = self.page;
        }
        self.page = Page::Typing;
    }

    pub fn start_plan_step(&mut self, index: usize) {
        let Some(step) = self.data.plan.as_ref().and_then(|p| p.steps.get(index)).cloned() else {
            return;
        };
        match step.kind {
            StepKind::Plain => self.start_with(step.config, Scope::All, Some(index)),
            StepKind::WeakKeys => self.start_with(step.config, Scope::Keys, Some(index)),
            StepKind::WeakCombinations => {
                self.start_with(step.config, Scope::Combinations, Some(index));
            }
            StepKind::LayoutDrill => {
                // Home row first, then the other rows as the accuracy allows.
                let rows: &[usize] = match self.level() {
                    0..=2 => &[2],
                    3..=4 => &[2, 1],
                    _ => &[2, 1, 3],
                };
                let letters = rows.iter().flat_map(|r| {
                    self.keyboard.row_letters(*r).chars().map(String::from).collect::<Vec<_>>()
                });
                let content = Content::Drill(letters.collect());
                self.start_with(TestConfig { content, ..step.config }, Scope::All, Some(index));
            }
        }
    }

    pub fn create_plan(&self, minutes: u32) {
        let t = &self.settings.training;
        let plan = planner::plan(
            &self.data.today,
            minutes,
            &planner::Situation {
                wpm: adaptive::recent_wpm(&self.data.sessions, 10),
                level: self.level(),
                weak_keys: self.data.ranking.weak_chars().next().is_some(),
                weak_combinations: self.data.ranking.weak_combinations().next().is_some(),
                goals: t.goals.clone(),
                language: t.language,
                target_accuracy: t.target_accuracy,
            },
        );
        self.save_plan(plan);
    }

    pub fn save_plan(&self, plan: Plan) {
        self.change(move |repo, profile| repo.save_plan(profile, &plan));
    }

    // Files

    pub fn export_backup(&self) {
        let name = format!("keywright-{}.json", self.data.today);
        if let Some(path) = save_dialog("Backup", "json", &name) {
            let (profile, settings) = (self.state.profile, self.settings.clone());
            self.job(move |repo, out| {
                backup::export(repo, profile, settings, &path)?;
                out.send(Msg::Notice(format!("Backup saved to {}", path.display())));
                Ok(())
            });
        }
    }

    pub fn import_backup(&self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Backup", &["json"]).pick_file() else {
            return;
        };
        self.job(move |repo, out| {
            let (id, settings) = backup::import(repo, backup::read(&path)?)?;
            out.send(Msg::Notice("Backup imported as a new profile.".into()));
            out.send(Msg::Switch(id, Some(Box::new(settings))));
            Ok(())
        });
    }

    pub fn export_sessions(&self) {
        if let Some(path) = save_dialog("CSV", "csv", "keywright-sessions.csv") {
            let data = self.data.clone();
            self.job(move |_, out| {
                backup::sessions_csv(&data.sessions, &path)?;
                out.send(Msg::Notice(format!("History saved to {}", path.display())));
                Ok(())
            });
        }
    }

    pub fn export_statistics(&self) {
        if let Some(path) = save_dialog("CSV", "csv", "keywright-statistics.csv") {
            let data = self.data.clone();
            self.job(move |_, out| {
                backup::statistics_csv(&data.totals, &path)?;
                out.send(Msg::Notice(format!("Statistics saved to {}", path.display())));
                Ok(())
            });
        }
    }

    // Shortcuts

    /// Finds the action for a key press and remembers the first half of a sequence.
    fn shortcut(&mut self, key: Key, m: Modifiers) -> Option<Action> {
        if let Some((action, then)) = self.armed.take()
            && then.matches(key, m)
        {
            return Some(action);
        }
        let can_restart = matches!(self.page, Page::Typing | Page::Results);
        for action in Action::ALL {
            // Elsewhere, Tab and Enter move between buttons and press them.
            if action == Action::Restart && !can_restart {
                continue;
            }
            if let Some(b) = self.settings.shortcuts.get(action)
                && b.first.matches(key, m)
            {
                match b.then {
                    None => return Some(action),
                    Some(then) => self.armed = Some((action, then)),
                }
            }
        }
        None
    }

    /// Takes shortcut keys out of the event queue before any widget sees them.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() || self.settings_page.capturing() {
            return;
        }
        let typing = self.page == Page::Typing;
        let text_field = !typing && ctx.egui_wants_keyboard_input();
        let mut events = ctx.input_mut(|i| std::mem::take(&mut i.events));
        let mut actions = Vec::new();
        events.retain(|e| {
            let Event::Key { key, pressed: true, repeat: false, modifiers, .. } = e else {
                return true;
            };
            // Tab can be part of the text when typing code.
            if typing && *key == Key::Tab && self.live.as_ref().is_some_and(Live::expects_tab) {
                self.armed = None;
                return true;
            }
            if text_field && *key == Key::Escape {
                return true;
            }
            match self.shortcut(*key, *modifiers) {
                Some(action) => {
                    actions.push(action);
                    false
                }
                None => true,
            }
        });
        ctx.input_mut(|i| i.events = events);
        for action in actions {
            self.run(ctx, action);
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: Action) {
        let running = self.page == Page::Typing && self.live.as_ref().is_some_and(Live::is_running);
        let go = |page| if running { None } else { Some(page) };
        let target = match action {
            Action::Restart => {
                match self.page {
                    Page::Typing if running && self.settings.typing.confirm_restart => {
                        self.pause_live();
                        self.confirm = Some(Confirm::RestartTest);
                    }
                    Page::Typing | Page::Results => self.restart(),
                    _ => {}
                }
                None
            }
            Action::Cancel => {
                match self.page {
                    Page::Typing => self.leave_test(),
                    Page::Results => self.page = Page::Dashboard,
                    _ => {}
                }
                None
            }
            Action::NewTest => {
                if !running {
                    self.new_test();
                }
                None
            }
            Action::Fullscreen => {
                self.settings.appearance.fullscreen ^= true;
                None
            }
            Action::Sidebar => {
                self.settings.appearance.sidebar ^= true;
                None
            }
            Action::Settings => go(Page::Settings),
            Action::Dashboard => go(Page::Dashboard),
            Action::Practice => go(Page::Practice),
            Action::Adaptive => go(Page::Adaptive),
            Action::Analytics => go(Page::Analytics),
            Action::History => go(Page::History),
        };
        if let Some(page) = target {
            self.abandon();
            self.page = page;
        }
        ctx.request_repaint();
    }

    /// Repeats the same text.
    pub fn restart(&mut self) {
        let recipe = match (&self.live, &self.outcome) {
            (Some(l), _) => l.recipe.clone(),
            (None, Some(o)) => o.recipe.clone(),
            _ => return,
        };
        self.start_recipe(recipe);
    }

    /// Same kind of test with new text.
    pub fn new_test(&mut self) {
        let recipe = match (&self.live, &self.outcome) {
            (Some(l), _) => &l.recipe,
            (None, Some(o)) => &o.recipe,
            _ => return self.start(self.practice.test.clone()),
        };
        if recipe.keep {
            self.start_recipe(Recipe { seed: seed(), ..recipe.clone() });
        } else {
            self.start(recipe.config.clone());
        }
    }

    // Drawing

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = self.palette;
        ui.add_space(6.0);
        ui.label(RichText::new("Keywright").size(17.0).strong());
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for (page, name) in SIDEBAR {
            if page == Page::Achievements && !self.settings.data.achievements {
                continue;
            }
            let selected = self.page == page;
            let color = if selected { p.text } else { p.muted };
            let button = egui::Button::new(RichText::new(name).color(color))
                .selected(selected)
                .stroke(Stroke::NONE)
                .fill(if selected {
                    theme::mix(p.panel, p.accent, 0.22)
                } else {
                    Color32::TRANSPARENT
                })
                .right_text("")
                .min_size(vec2(ui.available_width(), 32.0));
            if ui.add(button).clicked() && !selected {
                self.abandon();
                self.page = page;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let profiles = self.data.profiles.clone();
            let current = self.state.profile;
            let name = profiles.iter().find(|x| x.id == current).map_or("", |x| x.name.as_str());
            let mut chosen = current;
            let width = ui.available_width() - 8.0;
            egui::ComboBox::from_id_salt("profile").width(width).selected_text(name).show_ui(
                ui,
                |ui| {
                    for x in &profiles {
                        ui.selectable_value(&mut chosen, x.id, &x.name);
                    }
                },
            );
            widgets::muted(ui, &p, "Profile");
            if chosen != current {
                let ctx = ui.ctx().clone();
                self.switch_profile(&ctx, chosen);
            }
        });
    }

    fn notices(&mut self, ui: &mut Ui) {
        let now = Instant::now();
        self.notices.retain(|n| n.until > now);
        let Some(next) = self.notices.iter().map(|n| n.until).min() else { return };
        ui.ctx().request_repaint_after(next - now);
        let p = self.palette;
        let mut closed = None;
        egui::Area::new(Id::unique("notices"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-18.0, -18.0))
            .show(ui.ctx(), |ui| {
                for (i, n) in self.notices.iter().enumerate() {
                    let edge = if n.error { p.incorrect } else { p.accent };
                    Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, edge))
                        .corner_radius(5.0)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(if n.error {
                                    format!("Problem: {}", n.text)
                                } else {
                                    n.text.clone()
                                });
                                if ui.small_button("Close").clicked() {
                                    closed = Some(i);
                                }
                            });
                        });
                }
            });
        if let Some(i) = closed {
            self.notices.remove(i);
        }
    }

    fn confirm_dialog(&mut self, ui: &mut Ui) {
        let Some(confirm) = self.confirm.clone() else { return };
        let (title, text, button) = confirm.text();
        let p = self.palette;
        let response = egui::Modal::new(Id::unique("confirm")).show(ui.ctx(), |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(title).size(18.0).strong());
            ui.add_space(6.0);
            ui.label(text);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                // Enter must not trigger the destructive choice by accident.
                if ui.ctx().memory(|m| m.focused()).is_none() {
                    cancel.request_focus();
                }
                let label = RichText::new(button).color(Palette::on(p.incorrect));
                let go = ui.add(egui::Button::new(label).fill(p.incorrect)).clicked();
                (go, cancel.clicked())
            })
            .inner
        });
        let (go, cancel) = response.inner;
        if go {
            self.confirm = None;
            self.confirmed(confirm);
        } else if cancel || response.should_close() {
            self.confirm = None;
        }
    }

    fn confirmed(&mut self, c: Confirm) {
        match c {
            Confirm::DeleteSession(id) => {
                self.history.close();
                if self.outcome.as_ref().is_some_and(|o| o.id == Some(id)) {
                    self.outcome = None;
                    self.page = Page::History;
                }
                self.change(move |repo, profile| repo.delete_sessions(profile, &[id]));
            }
            Confirm::DeleteProfile(id) => {
                let path = self.paths.settings(id);
                let next = self.data.profiles.iter().find(|p| p.id != id).map(|p| p.id);
                let Some(next) = next else {
                    return self.notify("The last profile cannot be deleted.", true);
                };
                self.changed_at = None;
                self.settings = self.saved.clone();
                self.job(move |repo, out| {
                    repo.delete_profile(id)?;
                    if let Err(e) = std::fs::remove_file(&path)
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!("could not delete {}: {e}", path.display());
                    }
                    out.send(Msg::Switch(next, None));
                    Ok(())
                });
            }
            Confirm::DeleteExercise(id) => {
                self.practice.forget(id);
                self.change(move |repo, profile| repo.delete_exercise(profile, id));
            }
            Confirm::DeleteOldSessions(days) => {
                self.settings.data.retention_days = days;
                self.prune();
            }
            Confirm::ResetStatistics => {
                self.outcome = None;
                self.change(|repo, profile| repo.reset_statistics(profile));
            }
            Confirm::ResetSettings => {
                self.settings = Settings::default();
                self.settings_page = Default::default();
            }
            Confirm::RestartTest => self.restart(),
        }
    }

    pub(super) fn page(&mut self, ui: &mut Ui) {
        if self.page == Page::Typing {
            return self.typing_page(ui);
        }
        let margin = Margin { left: 30, right: 18, top: 20, bottom: 12 };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(self.palette.background).inner_margin(margin))
            .show(ui, |ui| {
                let salt = self.page as usize;
                egui::ScrollArea::vertical().id_salt(salt).auto_shrink(false).show(ui, |ui| {
                    ui.set_max_width((ui.available_width() - 14.0).clamp(0.0, 1060.0));
                    if !self.loaded {
                        widgets::muted(ui, &self.palette, "Loading your history…");
                        return;
                    }
                    match self.page {
                        Page::Dashboard => self.dashboard_page(ui),
                        Page::Practice => self.practice_page(ui),
                        Page::Tests => self.tests_page(ui),
                        Page::Adaptive => self.adaptive_page(ui),
                        Page::Analytics => self.analytics_page(ui),
                        Page::Progress => self.progress_page(ui),
                        Page::History => self.history_page(ui),
                        Page::Achievements => self.achievements_page(ui),
                        Page::Settings => self.settings_page(ui),
                        Page::Results => self.results_page(ui),
                        Page::Typing => {}
                    }
                    ui.add_space(30.0);
                });
            });
    }

    /// Draws one frame. Separate from `eframe` so that tests and benchmarks can call it.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        self.track_settings(&ctx);
        self.handle_shortcuts(&ctx);
        let typing = self.page == Page::Typing;
        let focus = typing && self.settings.appearance.focus_mode;
        if self.settings.appearance.sidebar && !focus {
            let frame =
                Frame::new().fill(self.palette.panel).inner_margin(Margin::symmetric(12, 12));
            egui::Panel::left("sidebar")
                .exact_size(200.0)
                .resizable(false)
                .frame(frame)
                .show(ui, |ui| self.sidebar(ui));
        }
        self.page(ui);
        self.notices(ui);
        self.confirm_dialog(ui);
    }
}

fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

pub fn save_dialog(filter: &str, extension: &str, name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter(filter, &[extension]).set_file_name(name).save_file()
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, _input: &mut egui::RawInput) {
        self.previous_input = self.input_time;
        self.input_time = Instant::now();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let size = ui.ctx().input(|i| {
            let v = i.viewport();
            let normal = v.fullscreen != Some(true)
                && v.maximized != Some(true)
                && v.minimized != Some(true);
            v.inner_rect.filter(|_| normal).map(|r| [r.width(), r.height()])
        });
        // Stored in unscaled points, the unit used when the window is created.
        self.window =
            size.map(|s| s.map(|v| v * self.settings.appearance.ui_scale)).or(self.window);
        self.frame(ui);
        if self.loaded
            && let Some(t) = self.started.take()
        {
            tracing::info!("ready after {} ms", t.elapsed().as_millis());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette.background.to_normalized_gamma_f32()
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.abandon();
        self.save_settings();
        self.state.window = self.window;
        if let Err(e) = conf::save_toml(&self.state, &self.paths.app_state()) {
            tracing::warn!("{e}");
        }
    }
}

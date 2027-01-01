//! Drives the real interface without a window: every page, typing, shortcuts and dialogs.

mod common;

use std::time::{Duration, Instant};

use eframe::egui::{
    Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
};
use keywright::config::paths::Paths;
use keywright::config::settings::AppState;
use keywright::core::engine::Phase;
use keywright::db::repository::Repository;
use keywright::db::unix_now;
use keywright::session::{Content, Limit, TestConfig};
use keywright::ui::app::{App, Confirm, Page};
use proptest::prelude::*;

struct Window {
    app: App,
    ctx: Context,
    size: [f32; 2],
    focused: bool,
    _dir: tempfile::TempDir,
}

impl Window {
    fn new(sessions: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths { root: dir.path().into() };
        if sessions > 0 {
            common::fill(
                &mut Repository::open(&paths.database()).unwrap(),
                1,
                sessions,
                3,
                unix_now(),
            );
        }
        let ctx = Context::default();
        let app = App::new(&ctx, paths, AppState::default()).unwrap();
        let mut w = Self { app, ctx, size: [1100.0, 750.0], focused: true, _dir: dir };
        w.wait(|a| a.loaded);
        w
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.draw(events);
    }

    /// Draws a frame and returns the center of every text on it.
    fn draw(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.size[0], self.size[1]))),
            events,
            focused: self.focused,
            ..Default::default()
        };
        self.app.previous_input = self.app.input_time;
        self.app.input_time = Instant::now();
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
        output.textures_delta.clear();
        let texts = output.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect().center())),
            _ => None,
        });
        texts.collect()
    }

    fn click(&mut self, label: &str) {
        let texts = self.draw(vec![]);
        let found = texts.iter().find(|(t, _)| t == label);
        let pos = found.unwrap_or_else(|| panic!("no {label:?} in {texts:?}")).1;
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
    }

    fn wait(&mut self, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !done(&self.app) {
            assert!(start.elapsed() < Duration::from_secs(20), "timed out");
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let mut up = press(key, modifiers);
        if let Event::Key { pressed, .. } = &mut up {
            *pressed = false;
        }
        self.frame(vec![press(key, modifiers), up]);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.frame(vec![Event::Text(c.to_string())]);
        }
    }

    fn phase(&self) -> Option<Phase> {
        self.app.live.as_ref().map(|l| l.engine.phase())
    }

    fn start(&mut self, limit: Limit) -> String {
        self.app.start(TestConfig { limit, ..Default::default() });
        self.frame(vec![]);
        self.app.live.as_ref().unwrap().engine.target.text().to_owned()
    }
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
}

const PAGES: [Page; 9] = [
    Page::Dashboard,
    Page::Practice,
    Page::Tests,
    Page::Adaptive,
    Page::Analytics,
    Page::Progress,
    Page::History,
    Page::Achievements,
    Page::Settings,
];

#[test]
fn every_page_draws_with_and_without_history() {
    for sessions in [0, 20] {
        let mut w = Window::new(sessions);
        for size in [[1100.0, 750.0], [480.0, 400.0], [2560.0, 1440.0]] {
            w.size = size;
            for page in PAGES {
                w.app.page = page;
                w.frame(vec![]);
                w.frame(vec![]);
                assert_eq!(w.app.page, page);
            }
        }
    }
}

#[test]
fn a_typed_test_ends_in_a_stored_result() {
    let mut w = Window::new(0);
    let text = w.start(Limit::Words(5));
    assert_eq!(w.app.page, Page::Typing);
    w.type_text(&text);
    assert_eq!(w.app.page, Page::Results);
    let o = w.app.outcome.as_ref().unwrap();
    assert_eq!(o.summary.accuracy, 100.0);
    assert!(!o.summary.ranked, "shorter than ten seconds");
    w.wait(|a| a.data.sessions.len() == 1 && a.outcome.as_ref().unwrap().id.is_some());

    // Tab then Enter repeats the same text.
    w.key(Key::Tab, Modifiers::NONE);
    w.key(Key::Enter, Modifiers::NONE);
    assert_eq!(w.app.live.as_ref().unwrap().engine.target.text(), text);
    // Ctrl+Enter brings new text.
    w.key(Key::Enter, Modifiers::COMMAND | Modifiers::CTRL);
    assert_ne!(w.app.live.as_ref().unwrap().engine.target.text(), text);
}

#[test]
fn shortcuts_do_not_type_and_typing_is_no_shortcut() {
    let mut w = Window::new(0);
    w.start(Limit::Words(10));
    w.frame(vec![press(Key::Tab, Modifiers::NONE)]);
    assert_eq!(w.phase(), Some(Phase::Ready));
    w.type_text("x");
    assert_eq!(w.phase(), Some(Phase::Running));
    // Navigation is off while the clock runs.
    w.key(Key::Num1, Modifiers::COMMAND | Modifiers::CTRL);
    assert_eq!(w.app.page, Page::Typing);
    w.key(Key::Escape, Modifiers::NONE);
    assert_eq!(w.app.page, Page::Dashboard);
    assert!(w.app.live.is_none());
    w.key(Key::Num5, Modifiers::COMMAND | Modifiers::CTRL);
    assert_eq!(w.app.page, Page::History);
}

#[test]
fn a_test_is_set_up_with_the_mouse() {
    let mut w = Window::new(20);
    w.click("Typing tests");
    assert_eq!(w.app.page, Page::Tests);
    w.click("10");
    w.click("Start test");
    let live = w.app.live.as_ref().expect("the test starts");
    assert_eq!(live.recipe.config.limit, Limit::Words(10));
    let text = live.engine.target.text().to_owned();
    w.type_text(&text);
    assert_eq!(w.app.page, Page::Results);
}

#[test]
fn pages_can_be_used_with_the_keyboard() {
    let mut w = Window::new(0);
    w.frame(vec![]);
    for _ in 0..2 {
        w.key(Key::Tab, Modifiers::NONE);
        w.frame(vec![]);
    }
    w.key(Key::Enter, Modifiers::NONE);
    w.frame(vec![]);
    assert_eq!(w.app.page, Page::Practice);
}

#[test]
fn losing_the_focus_pauses() {
    let mut w = Window::new(0);
    w.start(Limit::Seconds(60));
    w.type_text("ab");
    w.focused = false;
    w.frame(vec![]);
    assert_eq!(w.phase(), Some(Phase::Paused));
    w.focused = true;
    w.type_text("c");
    assert_eq!(w.app.live.as_ref().unwrap().engine.counters().attempts, 2);
    w.frame(vec![press(Key::Space, Modifiers::NONE), Event::Text(" ".into())]);
    assert_eq!(w.phase(), Some(Phase::Running));
    assert_eq!(w.app.live.as_ref().unwrap().engine.counters().attempts, 2);
}

#[test]
fn held_keys_and_paste_are_refused() {
    let mut w = Window::new(0);
    let text = w.start(Limit::Words(10));
    w.frame(vec![Event::Paste(text.clone())]);
    assert_eq!(w.phase(), Some(Phase::Ready));
    // egui marks a second press without a release as a repeat.
    let (a, b) = (press(Key::A, Modifiers::NONE), Event::Text("a".into()));
    w.frame(vec![a.clone(), b.clone()]);
    w.frame(vec![a, b]);
    assert_eq!(w.app.live.as_ref().unwrap().engine.counters().attempts, 1);
}

#[test]
fn unfinished_sessions_are_kept_but_never_ranked() {
    let mut w = Window::new(0);
    let text = w.start(Limit::Words(50));
    w.type_text(&text[..30]);
    w.key(Key::Escape, Modifiers::NONE);
    w.wait(|a| a.data.sessions.len() == 1);
    let s = &w.app.data.sessions[0];
    assert!(!s.completed && !s.ranked);
}

#[test]
fn unsaved_text_never_reaches_the_disk() {
    let dir;
    {
        let mut w = Window::new(0);
        w.app.settings.typing.keep_keystrokes = true;
        let secret = "zebra quilt secret";
        w.app.start_recipe(keywright::ui::typing::Recipe {
            config: TestConfig {
                content: Content::Custom(0),
                limit: Limit::Text,
                ..Default::default()
            },
            seed: 1,
            targets: Default::default(),
            tokens: vec![],
            custom: Some(secret.into()),
            keep: true,
            plan_step: None,
        });
        w.frame(vec![]);
        w.type_text(secret);
        w.wait(|a| a.data.sessions.len() == 1);
        drop(w.app);
        dir = w._dir;
    }
    for f in std::fs::read_dir(dir.path()).unwrap().flatten() {
        let bytes = std::fs::read(f.path()).unwrap();
        assert!(!bytes.windows(12).any(|b| b == b"quilt secret"), "{:?}", f.path());
    }
}

#[test]
fn destructive_actions_wait_for_an_answer() {
    let mut w = Window::new(3);
    w.app.confirm = Some(Confirm::ResetStatistics);
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(w.app.confirm.is_some());
    // Enter lands on the focused Cancel button.
    w.key(Key::Enter, Modifiers::NONE);
    w.frame(vec![]);
    assert!(w.app.confirm.is_none());
    assert_eq!(w.app.data.sessions.len(), 3);
}

#[test]
fn settings_survive_a_restart() {
    let mut w = Window::new(0);
    w.app.settings.training.target_wpm = 111;
    w.app.settings.appearance.font_size = 40.0;
    w.frame(vec![]);
    std::thread::sleep(Duration::from_millis(700));
    w.frame(vec![]);
    let Window { app, _dir: dir, .. } = w;
    drop(app);
    let app = App::new(&Context::default(), Paths { root: dir.path().into() }, AppState::default())
        .unwrap();
    assert_eq!(app.settings.training.target_wpm, 111);
    assert_eq!(app.settings.appearance.font_size, 40.0);
}

#[test]
fn profiles_switch_with_their_settings() {
    let mut w = Window::new(4);
    w.app.settings.training.target_wpm = 99;
    w.frame(vec![]);
    w.app.job(|repo, out| {
        out.send(keywright::ui::app::Msg::Switch(repo.create_profile("Two")?, None));
        Ok(())
    });
    w.wait(|a| a.loaded && a.profile() != 1);
    assert!(w.app.data.sessions.is_empty());
    assert_eq!(w.app.settings.training.target_wpm, 80);
    let ctx = w.ctx.clone();
    w.app.switch_profile(&ctx, 1);
    // The settings file is written by the database thread before the switch reads it back.
    w.wait(|a| a.loaded && a.profile() == 1);
    assert_eq!(w.app.data.sessions.len(), 4);
    assert_eq!(w.app.settings.training.target_wpm, 99);
}

#[test]
fn a_plan_can_be_worked_through() {
    let mut w = Window::new(10);
    w.app.create_plan(5);
    w.wait(|a| a.data.plan.is_some());
    let steps = w.app.data.plan.as_ref().unwrap().steps.len();
    for i in 0..steps {
        w.app.start_plan_step(i);
        w.frame(vec![]);
        assert_eq!(w.app.page, Page::Typing, "step {i}");
        assert!(w.app.live.as_ref().unwrap().engine.target.len() > 20);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Random input on random pages must never panic or corrupt the session.
    #[test]
    fn random_input_is_survived(steps in proptest::collection::vec((0u8..10, any::<u16>()), 1..80)) {
        let mut w = Window::new(0);
        for (kind, n) in steps {
            let at = Pos2::new(f32::from(n % 1100), f32::from(n / 60));
            match kind {
                0 => w.app.page = PAGES[usize::from(n) % PAGES.len()],
                1 => { w.start(Limit::Words(u32::from(n % 9) + 1)); }
                2 => w.key(Key::Backspace, if n % 2 == 0 { Modifiers::NONE } else { Modifiers::COMMAND }),
                3 => w.key([Key::Tab, Key::Enter, Key::Escape, Key::F11][usize::from(n % 4)], Modifiers::NONE),
                4 => w.focused = n % 3 != 0,
                5 => w.frame(vec![Event::Paste("ab\u{301} \u{1F600}\n".into())]),
                6 => w.size = [f32::from(n % 2000) + 50.0, f32::from(n % 900) + 50.0],
                7 => w.frame(vec![Event::PointerMoved(at)]),
                _ => w.type_text(["a", " ", "é", "\u{1F469}\u{200D}\u{1F680}", "the "][usize::from(n % 5)]),
            }
            w.frame(vec![]);
            if let Some(l) = &w.app.live {
                prop_assert!(l.engine.cursor() <= l.engine.target.len());
            }
        }
    }
}

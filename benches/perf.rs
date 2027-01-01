//! Timings of everything that runs while typing or at startup. Prints a Markdown table.
//! `cargo bench` takes about a minute, most of it for storing 10,000 sessions.

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;
use std::time::{Duration, Instant};

use eframe::egui::{Context, Event, Pos2, RawInput, Rect, vec2};
use keywright::analytics::{stats, weakness::WeaknessParams};
use keywright::config::{paths::Paths, settings::AppState, settings::Settings};
use keywright::core::engine::{Engine, EngineOptions};
use keywright::core::metrics;
use keywright::db::{repository::Repository, unix_now};
use keywright::session::{Limit, TestConfig};
use keywright::snapshot::Snapshot;
use keywright::training::adaptive::{Scope, select};
use keywright::training::generator::{Generator, Mix};
use keywright::ui::app::{App, Page};

const SESSIONS: usize = 10_000;

fn text(words: u32) -> String {
    let c = TestConfig { limit: Limit::Words(words), ..Default::default() };
    Generator::new(c, 1, Default::default(), None).initial()
}

fn report(name: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3;
    println!("| {name} | {} | {:.4} | {:.4} | {:.4} |", times.len(), at(0.5), at(0.99), at(1.0));
}

fn measure(name: &str, n: usize, mut f: impl FnMut()) {
    let times = (0..n).map(|_| {
        let t = Instant::now();
        f();
        t.elapsed()
    });
    report(name, times.collect());
}

fn typed(text: &str) -> Engine {
    let mut e = Engine::new(text, EngineOptions::default());
    for (i, c) in text.chars().enumerate() {
        e.input(c.encode_utf8(&mut [0; 4]), None, Duration::from_millis(150 * i as u64 + 1));
    }
    e
}

/// Types into the real interface and measures whole frames, including tessellation.
fn frames(ctx: &Context, app: &mut App, name: &str, n: usize, event: impl Fn(&App) -> Vec<Event>) {
    let mut times = Vec::new();
    for i in 0..n + 20 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
            events: event(app),
            ..Default::default()
        };
        app.input_time = Instant::now();
        let t = Instant::now();
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
        // The first frames build the font atlas.
        if i >= 20 {
            times.push(t.elapsed());
        }
    }
    report(name, times);
}

fn main() {
    println!("| Operation | Runs | Median ms | 99% ms | Max ms |");
    println!("|---|---:|---:|---:|---:|");

    let long = text(2000);
    let mut e = Engine::new(&long, EngineOptions::default());
    let mut at = Duration::ZERO;
    let times = long
        .chars()
        .map(|c| {
            at += Duration::from_millis(120);
            let t = Instant::now();
            e.input(c.encode_utf8(&mut [0; 4]), None, at);
            t.elapsed()
        })
        .collect();
    report("Engine: one key press", times);

    let done = typed(&text(300));
    let keyboard = Settings::default().keyboard();
    measure("Metrics of a 300-word session", 200, || {
        black_box((metrics::compute(&done), metrics::series(&done)));
    });
    measure("Key statistics of a 300-word session", 200, || {
        black_box(stats::collect(&done, &keyboard));
    });
    measure("Generate 50 words", 200, || {
        black_box(text(50));
    });

    let dir = tempfile::tempdir().expect("temporary folder");
    let paths = Paths { root: dir.path().into() };
    let now = unix_now();
    let mut repo = Repository::open(&paths.database()).expect("database opens");
    let history = common::history(SESSIONS, 12, now);
    let times = history
        .iter()
        .map(|(s, d)| {
            let t = Instant::now();
            repo.save_session(1, s, d).expect("session is stored");
            t.elapsed()
        })
        .collect();
    report("Store a session, 0 to 10,000 in the database", times);
    drop(history);
    let params = WeaknessParams::default();
    measure("Load a profile with 10,000 sessions", 20, || {
        black_box(Snapshot::load(&repo, 1, &params).expect("profile loads"));
    });
    let data = Snapshot::load(&repo, 1, &params).expect("profile loads").0;
    measure("Choose adaptive targets", 200, || {
        black_box(select(&data.ranking, &data.sessions, &keyboard, Mix::BALANCED, Scope::All, now));
    });
    let id = data.sessions[0].id;
    measure("Open one session", 100, || {
        black_box(repo.detail(id).expect("session loads"));
    });
    measure("Delete a session and rebuild all statistics", 1, || {
        repo.delete_sessions(1, &[id]).expect("session is deleted");
    });
    drop(repo);

    let ctx = Context::default();
    let mut app = App::new(&ctx, paths.clone(), AppState::default()).expect("starts");
    let t = Instant::now();
    while !app.loaded {
        std::thread::sleep(Duration::from_millis(10));
        ctx.run_ui(RawInput::default(), |ui| app.frame(ui)).textures_delta.clear();
        assert!(t.elapsed() < Duration::from_secs(60), "loading takes too long");
    }
    for (page, name) in [
        (Page::Dashboard, "Frame: dashboard, 10,000 sessions"),
        (Page::Analytics, "Frame: keyboard analytics"),
        (Page::Progress, "Frame: progress, 10,000 sessions"),
        (Page::History, "Frame: history, 10,000 sessions"),
    ] {
        app.page = page;
        frames(&ctx, &mut app, name, 100, |_| vec![]);
    }
    app.start(TestConfig { limit: Limit::Words(2000), ..Default::default() });
    frames(&ctx, &mut app, "Frame: typing, one key per frame", 1500, |a| {
        let live = a.live.as_ref().expect("still typing");
        vec![Event::Text(live.engine.target.get(live.engine.cursor()).to_owned())]
    });

    let size = std::fs::metadata(paths.database()).map_or(0, |m| m.len());
    println!("\nDatabase with {SESSIONS} sessions: {:.1} MB", size as f64 / 1e6);
}

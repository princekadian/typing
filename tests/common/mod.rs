//! Simulated typists, shared by the integration tests, the benchmarks and the demo data.
#![allow(dead_code)]

use std::time::Duration;

use keywright::analytics::stats;
use keywright::config::settings::Settings;
use keywright::core::engine::{Engine, EngineOptions, Phase};
use keywright::core::metrics;
use keywright::db::repository::{Detail, MIN_RANKED_ACCURACY, MIN_RANKED_SECONDS, Repository};
use keywright::session::{Content, Limit, Mode, Summary, TestConfig};
use keywright::training::generator::{Generator, Targets};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

pub struct Typist {
    pub wpm: f64,
    /// Chance of a wrong key, 0 to 1.
    pub errors: f64,
    /// Typed wrongly five times as often, and slower.
    pub weak: &'static str,
}

impl Default for Typist {
    fn default() -> Self {
        Self { wpm: 70.0, errors: 0.03, weak: "" }
    }
}

/// Types a whole session on a simulated clock.
pub fn simulate(config: &TestConfig, seed: u64, at: i64, who: &Typist) -> (Summary, Detail) {
    let keyboard = Settings::default().keyboard();
    let mut rng = StdRng::seed_from_u64(seed);
    let mut generator = Generator::new(config.clone(), seed, Targets::default(), None);
    let time_limit = match config.limit {
        Limit::Seconds(s) => Some(Duration::from_secs(u64::from(s))),
        _ => None,
    };
    let options = EngineOptions { time_limit, ..Default::default() };
    let mut engine = Engine::new(&generator.initial(), options);
    let mut now = Duration::from_secs(5);
    let base = 12_000.0 / who.wpm;
    while !engine.is_over() {
        if time_limit.is_some() && engine.target.len() < engine.cursor() + 200 {
            engine.extend(&generator.more());
        }
        let expected = engine.target.get(engine.cursor()).to_owned();
        let weak = who.weak.contains(&expected);
        let factor = rng.random_range(0.6..1.4) * if weak { 1.7 } else { 1.0 };
        now += Duration::from_secs_f64(base * factor / 1000.0);
        let rate = who.errors * if weak { 5.0 } else { 1.0 };
        let letter = expected.chars().next().filter(|c| c.is_alphabetic());
        if let Some(c) = letter.filter(|_| rng.random_bool(rate.min(1.0))) {
            let near = keyboard.keys.iter().map(|k| k.base);
            let near: Vec<char> = near.filter(|k| keyboard.adjacent(c, *k)).collect();
            let wrong = near.get(rng.random_range(0..near.len().max(1))).copied().unwrap_or('x');
            engine.input(&wrong.to_string(), None, now);
            if rng.random_bool(0.7) {
                now += Duration::from_secs_f64(base * 1.5 / 1000.0);
                engine.backspace(false, now);
            }
        } else {
            engine.input(&expected, None, now);
        }
    }
    let m = metrics::compute(&engine);
    let completed = engine.phase() == Phase::Finished;
    let summary = Summary {
        id: 0,
        started_at: at,
        config: config.clone(),
        layout: keyboard.name.clone(),
        targets: vec![],
        completed,
        ranked: completed
            && m.duration_s >= MIN_RANKED_SECONDS
            && m.accuracy >= MIN_RANKED_ACCURACY,
        wpm: m.wpm,
        raw_wpm: m.raw_wpm,
        accuracy: m.accuracy,
        consistency: m.consistency,
        duration_s: m.duration_s,
        attempts: m.attempts,
        errors: m.incorrect_attempts,
        backspaces: m.backspaces,
    };
    let detail = Detail {
        stats: stats::collect(&engine, &keyboard),
        series: metrics::series(&engine),
        histogram: metrics::interval_histogram(engine.events()),
        text: None,
        keystrokes: None,
        metrics: m,
    };
    (summary, detail)
}

/// A history of `n` sessions that ends at `now`: slowly improving, weak at p and q.
pub fn history(n: usize, per_day: usize, now: i64) -> Vec<(Summary, Detail)> {
    let step = 86_400 / per_day.max(1) as i64;
    let configs = [
        TestConfig { difficulty: 3, ..Default::default() },
        TestConfig {
            difficulty: 3,
            limit: Limit::Words(50),
            punctuation: true,
            capitals: true,
            ..Default::default()
        },
        TestConfig {
            difficulty: 3,
            content: Content::Sentences,
            limit: Limit::Seconds(30),
            ..Default::default()
        },
        TestConfig {
            difficulty: 3,
            mode: Mode::Practice,
            content: Content::Numbers,
            limit: Limit::Seconds(30),
            ..Default::default()
        },
    ];
    // Simulating is slow compared with storing, so long histories repeat a set of sessions.
    let distinct = n.min(160);
    let made: Vec<(Summary, Detail)> = (0..distinct)
        .map(|i| {
            let part = i as f64 / distinct as f64;
            let who = Typist { wpm: 52.0 + 24.0 * part, errors: 0.045 - 0.025 * part, weak: "pq" };
            simulate(&configs[i % configs.len()], i as u64, 0, &who)
        })
        .collect();
    (0..n)
        .map(|i| {
            let (mut s, d) = made[i * distinct / n].clone();
            s.started_at = now - (n - i) as i64 * step;
            (s, d)
        })
        .collect()
}

pub fn fill(repo: &mut Repository, profile: i64, n: usize, per_day: usize, now: i64) {
    for (s, d) in history(n, per_day, now) {
        repo.save_session(profile, &s, &d).expect("session is stored");
    }
}

//! The result of a session. The report is shared with the history page.

use eframe::egui::{Color32, RichText, Ui};

use super::app::{App, Confirm, Page, save_dialog};
use super::charts::{LineChart, Series, bars};
use super::theme::Palette;
use super::typing::Recipe;
use super::widgets::{
    date_time, duration, muted, optional, primary, section, show_token, stats, title,
};
use crate::analytics::errors::Pattern;
use crate::analytics::stats::{Delta, DeltaMap};
use crate::core::engine::is_space;
use crate::core::metrics::sample_interval;
use crate::db::repository::Detail;
use crate::progress::average;
use crate::session::{Mode, Summary};
use crate::snapshot::Snapshot;

pub struct Outcome {
    pub recipe: Recipe,
    pub summary: Summary,
    pub detail: Detail,
    /// Record for this configuration before the session.
    pub previous: Option<f64>,
    /// Known once the session is stored.
    pub id: Option<i64>,
}

impl Outcome {
    fn is_record(&self) -> bool {
        self.summary.ranked && self.previous.is_none_or(|p| self.summary.wpm > p)
    }
}

/// The tokens that went worst in one session: errors first, then slowness.
pub fn weakest(map: &DeltaMap, n: usize) -> Vec<(&str, &Delta)> {
    let mut v: Vec<(&str, &Delta)> = map
        .iter()
        .filter(|(t, d)| d.attempts > d.correct && !is_space(t))
        .map(|(t, d)| (t.as_str(), d))
        .collect();
    let errors = |d: &Delta| d.attempts - d.correct;
    v.sort_by(|a, b| errors(b.1).cmp(&errors(a.1)).then(a.1.accuracy().total_cmp(&b.1.accuracy())));
    v.truncate(n);
    v
}

/// The slowest tokens with at least two timed occurrences.
pub fn slowest(map: &DeltaMap, n: usize) -> Vec<(&str, f64)> {
    let mut v: Vec<(&str, f64)> = map
        .iter()
        .filter(|(t, d)| d.intervals.len() >= 2 && !is_space(t))
        .filter_map(|(t, d)| Some((t.as_str(), d.mean_interval()?)))
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(n);
    v
}

fn seconds(x: f64) -> String {
    format!("{x:.0} s")
}

fn columns(ui: &mut Ui, add: [&mut dyn FnMut(&mut Ui); 2]) {
    if ui.available_width() > 620.0 {
        ui.columns(2, |c| {
            for (ui, f) in c.iter_mut().zip(add) {
                f(ui);
            }
        });
    } else {
        for f in add {
            f(ui);
        }
    }
}

/// Everything that is known about one session.
pub fn report(ui: &mut Ui, p: &Palette, s: &Summary, d: &Detail, data: &Snapshot) {
    let m = &d.metrics;
    let pct = |v: f64| format!("{v:.1}%");
    stats(
        ui,
        p,
        &[
            (format!("{:.1}", m.wpm), "WPM"),
            (pct(m.accuracy), "accuracy"),
            (format!("{:.1}", m.raw_wpm), "raw WPM"),
            (optional(m.consistency, "%"), "consistency"),
            (duration(m.duration_s), "duration"),
            (m.longest_streak.to_string(), "longest streak, characters"),
            (optional(m.burst_wpm, ""), "best 5 s, raw WPM"),
        ],
    );
    ui.add_space(6.0);
    ui.collapsing("All measurements", |ui| {
        stats(
            ui,
            p,
            &[
                (format!("{:.0}", m.cpm), "characters per minute"),
                (format!("{:.0}", m.correct_cpm), "correct per minute"),
                (pct(m.final_accuracy), "final text accuracy"),
                (pct(m.first_attempt_accuracy), "first-attempt accuracy"),
                (pct(m.correction_rate), "errors corrected"),
                (pct(m.uncorrected_rate), "text left wrong"),
                (format!("{:.1}", m.error_frequency), "errors per 100 keys"),
                (m.attempts.to_string(), "characters typed"),
                (m.incorrect_attempts.to_string(), "incorrect"),
                (m.substitutions.to_string(), "substitutions"),
                (m.omissions.to_string(), "omissions"),
                (m.extras.to_string(), "extra characters"),
                (m.space_errors.to_string(), "space errors"),
                (m.backspaces.to_string(), "backspaces"),
                (optional(m.reaction_ms, " ms"), "mean word start"),
                (optional(m.mean_interval_ms, " ms"), "mean interval"),
                (optional(m.median_interval_ms, " ms"), "median interval"),
                (optional(m.speed_variation, "%"), "interval variation"),
                (
                    m.fatigue_speed.map_or("–".into(), |v| format!("{v:+.1}%")),
                    "speed change, late vs early",
                ),
                (
                    m.fatigue_accuracy.map_or("–".into(), |v| format!("{v:+.1}")),
                    "accuracy change, points",
                ),
            ],
        );
    });

    if d.series.len() > 1 {
        let line = |f: fn(&crate::core::metrics::Sample) -> f32| {
            d.series.iter().map(|x| [f64::from(x.t), f64::from(f(x))]).collect::<Vec<_>>()
        };
        let events = || {
            d.series
                .iter()
                .filter(|x| x.errors > 0)
                .map(|x| (f64::from(x.t), u32::from(x.errors)))
                .collect()
        };
        let every = sample_interval(m.duration_s);
        section(ui, "Speed");
        LineChart {
            title: "Words per minute",
            unit: &format!("sampled every {every:.1} s; raw is a 3 s average"),
            series: vec![
                Series { name: "Effective", points: line(|x| x.wpm), color: p.series[0] },
                Series { name: "Raw", points: line(|x| x.raw), color: p.series[1] },
            ],
            events: events(),
            x_label: &seconds,
            height: 190.0,
            y_range: None,
        }
        .show(ui, p);
        columns(
            ui,
            [
                &mut |ui| {
                    LineChart {
                        title: "Accuracy so far",
                        unit: "percent",
                        series: vec![Series {
                            name: "Accuracy",
                            points: line(|x| x.acc),
                            color: p.series[0],
                        }],
                        events: vec![],
                        x_label: &seconds,
                        height: 140.0,
                        y_range: None,
                    }
                    .show(ui, p);
                },
                &mut |ui| {
                    let values: Vec<(String, f64)> = d
                        .histogram
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (format!("{} ms", i * 25), f64::from(*n)))
                        .collect();
                    bars(
                        ui,
                        p,
                        "Time between keys",
                        "keystrokes per 25 ms step",
                        &values,
                        5,
                        140.0,
                    );
                },
            ],
        );
    }

    columns(
        ui,
        [
            &mut |ui| {
                section(ui, "Most errors");
                let list = weakest(&d.stats.chars, 5);
                if list.is_empty() {
                    muted(ui, p, "No errors in this session.");
                }
                for (t, d) in list {
                    let wrong = d.attempts - d.correct;
                    ui.label(format!("{}   {wrong} of {} wrong", show_token(t), d.attempts));
                }
                section(ui, "Common mistakes");
                let mut found: Vec<(Pattern, u32)> = d
                    .stats
                    .patterns
                    .iter()
                    .filter_map(|(id, n)| Some((Pattern::from_id(id)?, *n)))
                    .collect();
                found.sort_by_key(|f| std::cmp::Reverse(f.1));
                if found.is_empty() {
                    muted(ui, p, "None.");
                }
                for (pattern, n) in found.into_iter().take(4) {
                    ui.label(format!("{}   {n}×", pattern.label())).on_hover_text(pattern.advice());
                }
            },
            &mut |ui| {
                section(ui, "Slowest combinations");
                let list = slowest(&d.stats.bigrams, 6);
                if list.is_empty() {
                    muted(ui, p, "Not enough repeated combinations to compare.");
                }
                for (t, ms) in list {
                    ui.label(format!("{t}   {ms:.0} ms"));
                }
                section(ui, "Compared with your average");
                let key = s.config.key();
                let others = data.sessions.iter().filter(|o| {
                    o.config.key() == key && o.started_at < s.started_at && o.layout == s.layout
                });
                match average(others.take(10)) {
                    Some(a) => {
                        ui.label(format!("{:+.1} WPM", s.wpm - a.wpm));
                        ui.label(format!("{:+.1} points of accuracy", s.accuracy - a.accuracy));
                        muted(
                            ui,
                            p,
                            format!("Last {} comparable sessions before this one", a.sessions),
                        );
                    }
                    None => {
                        muted(ui, p, "No earlier session with the same settings.");
                    }
                }
            },
        ],
    );
}

pub fn export_session(app: &App, s: &Summary, d: &Detail) {
    let Some(path) = save_dialog(
        "Session",
        "json",
        &format!("session-{}.json", crate::db::local_day(s.started_at)),
    ) else {
        return;
    };
    let value = serde_json::json!({ "summary": s, "detail": d });
    app.job(move |_, out| {
        std::fs::write(&path, format!("{value:#}"))
            .map_err(|e| crate::db::DbError::Invalid(e.to_string()))?;
        out.send(super::app::Msg::Notice(format!("Session saved to {}", path.display())));
        Ok(())
    });
}

/// Keys and combinations of a session worth practising next.
pub fn to_practise(d: &Detail) -> Vec<String> {
    let mut tokens: Vec<String> =
        weakest(&d.stats.chars, 4).iter().map(|t| t.0.to_owned()).collect();
    tokens.extend(weakest(&d.stats.bigrams, 2).iter().map(|t| t.0.to_owned()));
    if tokens.is_empty() {
        tokens.extend(slowest(&d.stats.bigrams, 4).iter().map(|t| t.0.to_owned()));
    }
    tokens
}

impl App {
    pub(super) fn results_page(&mut self, ui: &mut Ui) {
        let Some(outcome) = self.outcome.take() else {
            self.page = Page::Dashboard;
            return;
        };
        let p = self.palette;
        let data = self.data.clone();
        let (s, d) = (&outcome.summary, &outcome.detail);
        let c = &s.config;

        title(ui, "Result");
        muted(ui, &p, format!("{}: {}. {}", c.mode.label(), c.label(), date_time(s.started_at)));
        let note = |ui: &mut Ui, text: String, color: Color32| {
            ui.label(RichText::new(text).strong().color(color));
        };
        if outcome.is_record() {
            let text = match outcome.previous {
                Some(old) => format!("New personal best, {:+.1} WPM", s.wpm - old),
                None => "First result with these settings. This is your record to beat.".into(),
            };
            note(ui, text, p.accent);
        } else if let Some(old) = outcome.previous.filter(|_| s.ranked) {
            muted(ui, &p, format!("Personal best with these settings: {old:.1} WPM"));
        }
        if !s.ranked {
            muted(
                ui,
                &p,
                "Not counted for records and averages. Those need 10 seconds, 80% accuracy, no pause, no pasted text, and saved or built-in text.",
            );
        }
        if c.min_accuracy > 0 {
            let ok = s.accuracy >= f64::from(c.min_accuracy);
            let (text, color) = if ok {
                ("Accuracy goal reached", p.accent)
            } else {
                ("Accuracy goal missed", p.incorrect)
            };
            note(ui, format!("{text} ({}%)", c.min_accuracy), color);
        }
        ui.add_space(8.0);

        enum Next {
            Retry,
            New,
            Weak,
            Export,
            Delete(i64),
            Dashboard,
            Recommended,
            Plan(usize),
        }
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            let plan = data.plan.as_ref().filter(|_| outcome.recipe.plan_step.is_some());
            let step = plan.and_then(|pl| pl.steps.iter().position(|s| !s.done));
            if let Some(i) = step {
                if primary(ui, &p, "Next plan step").clicked() {
                    next = Some(Next::Plan(i));
                }
            } else if primary(ui, &p, "New test").clicked() {
                next = Some(Next::New);
            }
            if step.is_some() && ui.button("New test").clicked() {
                next = Some(Next::New);
            }
            for (label, action) in [
                ("Repeat same text", Next::Retry),
                ("Practise weaknesses", Next::Weak),
                ("Save to file…", Next::Export),
                ("Dashboard", Next::Dashboard),
            ] {
                if ui.button(label).clicked() {
                    next = Some(action);
                }
            }
            if let Some(id) = outcome.id
                && ui.button("Delete…").clicked()
            {
                next = Some(Next::Delete(id));
            }
        });
        ui.add_space(10.0);
        report(ui, &p, s, d, &data);

        section(ui, "Next");
        let r = self.recommendation();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Start").clicked() {
                next = Some(Next::Recommended);
            }
            ui.label(format!("{}: {}", r.config.mode.label(), r.config.label()));
        });
        muted(ui, &p, &r.reason);
        if c.mode == Mode::Assessment {
            muted(ui, &p, format!("Your starting level is {} of 10.", self.level()));
        }

        let tokens = to_practise(d);
        match next {
            Some(Next::Export) => export_session(self, s, d),
            Some(Next::Delete(id)) => self.confirm = Some(Confirm::DeleteSession(id)),
            Some(Next::Dashboard) => self.page = Page::Dashboard,
            _ => {}
        }
        self.outcome = Some(outcome);
        match next {
            Some(Next::Retry) => self.restart(),
            Some(Next::New) => self.new_test(),
            Some(Next::Weak) if tokens.is_empty() => self.start(self.adaptive_config()),
            Some(Next::Weak) => self.start_tokens(tokens),
            Some(Next::Recommended) => self.start(r.config),
            Some(Next::Plan(i)) => self.start_plan_step(i),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worst_tokens_come_first() {
        let d = |attempts, correct, ms: &[u16]| Delta {
            attempts,
            correct,
            intervals: ms.to_vec(),
            ..Default::default()
        };
        let map: DeltaMap = [
            ("a".to_owned(), d(10, 10, &[90, 90])),
            ("b".to_owned(), d(10, 8, &[200, 220])),
            ("c".to_owned(), d(4, 2, &[300])),
            (" ".to_owned(), d(9, 1, &[500, 500])),
        ]
        .into();
        assert_eq!(weakest(&map, 5).iter().map(|t| t.0).collect::<Vec<_>>(), ["c", "b"]);
        assert_eq!(slowest(&map, 5).iter().map(|t| t.0).collect::<Vec<_>>(), ["b", "a"]);
    }
}

//! Long-term progress with filters.

use eframe::egui::{self, RichText, Ui};

use super::app::App;
use super::charts::{LineChart, Series, bars};
use super::widgets::{choose_optional, date, duration, muted, optional, section, stats, title};
use crate::analytics::stats::{Aggregate, TokenKind};
use crate::content::Language;
use crate::db::unix_now;
use crate::progress::{Filter, Range, average, by_day};
use crate::session::{Content, Mode, Summary};

#[derive(Default)]
pub struct State {
    filter: Filter,
}

fn distinct(sessions: &[Summary], f: impl Fn(&Summary) -> String) -> Vec<String> {
    let set: std::collections::BTreeSet<String> = sessions.iter().map(f).collect();
    set.into_iter().collect()
}

/// The filter row shared by the progress and history pages. Returns true on a change.
pub fn filter_bar(ui: &mut Ui, f: &mut Filter, sessions: &[Summary]) -> bool {
    let before = f.clone();
    ui.horizontal_wrapped(|ui| {
        for r in Range::ALL {
            ui.selectable_value(&mut f.range, r, r.label());
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().combo_width = 120.0;
        choose_optional(ui, "f mode", "Any kind", &mut f.mode, &Mode::ALL, |m| m.label().into());
        let content = distinct(sessions, |s| s.config.content.family());
        choose_optional(ui, "f content", "Any text", &mut f.content, &content, Clone::clone);
        let limits = distinct(sessions, |s| s.config.limit.label());
        choose_optional(ui, "f limit", "Any length", &mut f.limit, &limits, Clone::clone);
        let mut levels: Vec<u8> = sessions.iter().map(|s| s.config.difficulty).collect();
        levels.sort_unstable();
        levels.dedup();
        choose_optional(ui, "f level", "Any level", &mut f.difficulty, &levels, |d| {
            format!("Level {d}")
        });
        let layouts = distinct(sessions, |s| s.layout.clone());
        choose_optional(ui, "f layout", "Any layout", &mut f.layout, &layouts, Clone::clone);
        choose_optional(ui, "f language", "Any language", &mut f.language, &Language::ALL, |l| {
            l.label().into()
        });
        if *f != (Filter { range: f.range, ..Default::default() }) && ui.button("Clear").clicked() {
            *f = Filter { range: f.range, ..Default::default() };
        }
    });
    if let Some(key) = &f.key {
        ui.label(format!("Only: {}", key.replace('|', ", ")));
    }
    *f != before
}

/// A key or combination whose recent figures differ from its lifetime figures.
fn changes(map: &crate::analytics::stats::AggregateMap, min: f64) -> Vec<(&str, &Aggregate, f64)> {
    let mut v: Vec<(&str, &Aggregate, f64)> = map
        .iter()
        // The recent figures need older ones to be compared with.
        .filter(|(t, a)| a.attempts >= min.max(300.0) && !t.trim().is_empty())
        .map(|(t, a)| (t.as_str(), a, a.recent_accuracy() - a.accuracy()))
        .collect();
    v.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()).then(a.0.cmp(b.0)));
    v.truncate(8);
    v
}

impl App {
    pub(super) fn progress_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        title(ui, "Progress");
        if data.sessions.is_empty() {
            muted(ui, &p, "Your progress appears here after the first session.");
            return;
        }
        filter_bar(ui, &mut self.progress.filter, &data.sessions);
        let all = self.progress.filter.apply(&data.sessions, unix_now());
        let ranked: Vec<&Summary> = all.iter().copied().filter(|s| s.ranked).collect();

        section(ui, "Selection");
        let avg = average(ranked.iter().copied());
        let time: f64 = all.iter().map(|s| s.duration_s).sum();
        stats(
            ui,
            &p,
            &[
                (all.len().to_string(), "sessions"),
                (duration(time), "time"),
                (avg.map_or("–".into(), |a| format!("{:.1}", a.wpm)), "average WPM"),
                (avg.map_or("–".into(), |a| format!("{:.1}%", a.accuracy)), "average accuracy"),
                (optional(avg.and_then(|a| a.consistency), "%"), "average consistency"),
            ],
        );
        let mut kinds: Vec<String> = ranked.iter().map(|s| s.config.key()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        if kinds.len() > 1 {
            muted(
                ui,
                &p,
                format!(
                    "This mixes {} different test settings. Pick a record below to see one of them alone.",
                    kinds.len()
                ),
            );
        }

        let days = by_day(&ranked);
        let label = |x: f64| date(x as i64);
        section(ui, "Over time");
        if days.len() < 2 {
            muted(ui, &p, "Charts need ranked sessions on at least two days in this selection.");
        } else {
            let mut chart =
                |name: &str,
                 unit: &str,
                 height,
                 f: &dyn Fn(&crate::progress::Bucket) -> Option<f64>| {
                    let points = days.iter().filter_map(|b| Some([b.at as f64, f(b)?])).collect();
                    LineChart {
                        title: name,
                        unit,
                        series: vec![Series { name, points, color: p.series[0] }],
                        events: vec![],
                        x_label: &label,
                        height,
                        y_range: None,
                    }
                    .show(ui, &p);
                };
            chart("Words per minute", "daily average", 170.0, &|b| Some(b.wpm));
            chart("Accuracy", "percent, daily average", 130.0, &|b| Some(b.accuracy));
            chart("Errors", "per 100 characters, daily", 130.0, &|b| Some(b.error_rate));
            chart("Consistency", "percent, daily average", 130.0, &|b| b.consistency);
        }
        let practice = by_day(&all);
        let minutes: Vec<(String, f64)> =
            practice.iter().map(|b| (date(b.at), b.minutes)).collect();
        bars(
            ui,
            &p,
            "Practice time",
            "minutes per active day",
            &minutes,
            minutes.len().div_ceil(6),
            130.0,
        );

        section(ui, "Records");
        muted(ui, &p, "One record per combination of settings. Needs 10 seconds and 80% accuracy.");
        let mut filter = None;
        egui::Grid::new("records").num_columns(4).spacing([24.0, 5.0]).show(ui, |ui| {
            for h in ["WPM", "Accuracy", "Date", "Settings"] {
                muted(ui, &p, h);
            }
            ui.end_row();
            for r in data.records.iter().take(30) {
                ui.label(RichText::new(format!("{:.1}", r.wpm)).strong());
                ui.label(format!("{:.1}%", r.accuracy));
                ui.label(date(r.achieved_at));
                let config = data.sessions.iter().find(|s| s.id == r.session_id);
                let name = match config.map(|s| &s.config) {
                    Some(c) if matches!(c.content, Content::Custom(_)) => {
                        let id = if let Content::Custom(id) = c.content { id } else { 0 };
                        let text = data.exercises.iter().find(|e| e.id == id);
                        text.map_or_else(|| c.label(), |e| format!("\"{}\"", e.name))
                    }
                    Some(c) => format!("{} ({})", c.label(), c.language.label()),
                    None => r.config_key.replace('|', ", "),
                };
                if ui.link(name).on_hover_text("Show only these settings").clicked() {
                    filter = Some(r.config_key.clone());
                }
                ui.end_row();
            }
        });
        if let Some(key) = filter {
            self.progress.filter =
                Filter { key: Some(key), range: Range::All, ..Default::default() };
        }

        section(ui, "Keys and combinations that changed");
        muted(
            ui,
            &p,
            "Recent typing against the whole history of this profile. Filters do not apply here.",
        );
        let min = f64::from(self.settings.training.weakness.min_samples);
        let mut rows = changes(data.totals.map(TokenKind::Char), min);
        rows.extend(changes(data.totals.map(TokenKind::Bigram), min));
        if rows.is_empty() {
            muted(ui, &p, "This needs at least 300 attempts on a key.");
            return;
        }
        egui::Grid::new("changes").num_columns(5).spacing([24.0, 5.0]).show(ui, |ui| {
            for h in [
                "",
                "Accuracy, all time",
                "Accuracy, recent",
                "Interval, all time",
                "Interval, recent",
            ] {
                muted(ui, &p, h);
            }
            ui.end_row();
            for (t, a, _) in rows {
                ui.label(RichText::new(t).monospace().size(15.0));
                ui.label(format!("{:.1}%", a.accuracy()));
                ui.label(format!("{:.1}%", a.recent_accuracy()));
                ui.label(optional(a.mean_interval(), " ms"));
                ui.label(optional(a.recent_interval(), " ms"));
                ui.end_row();
            }
        });
    }
}

//! Dashboard and achievements.

use eframe::egui::{self, ProgressBar, RichText, Ui};

use super::app::{App, Page};
use super::charts::{LineChart, Series};
use super::widgets::{date, date_time, duration, muted, optional, primary, section, stats, title};
use crate::achievements;

impl App {
    pub(super) fn dashboard_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        title(ui, "Dashboard");

        let r = self.recommendation();
        ui.label(
            RichText::new(format!("{}: {}", r.config.mode.label(), r.config.label())).size(17.0),
        );
        muted(ui, &p, &r.reason);
        ui.add_space(4.0);
        let mut start = None;
        ui.horizontal(|ui| {
            if primary(ui, &p, "Start recommended").clicked() {
                start = Some(r.config);
            }
            if ui.button("Start last used test").clicked() {
                start = Some(self.practice.test.clone());
            }
        });
        if let Some(config) = start {
            return self.start(config);
        }

        section(ui, "Today");
        let goal = f64::from(self.settings.training.daily_minutes) * 60.0;
        let share = (data.today_seconds / goal.max(1.0)) as f32;
        let text = format!("{} of {}", duration(data.today_seconds), duration(goal));
        ui.add(
            ProgressBar::new(share.min(1.0))
                .desired_width(360.0)
                .fill(p.accent)
                .text(RichText::new(text).color(p.text)),
        );

        if data.sessions.is_empty() {
            section(ui, "Nothing here yet");
            muted(ui, &p, "Your speed, accuracy and weak keys appear after the first session.");
            return;
        }

        section(ui, "Overview");
        let recent = data.windows.first().and_then(|w| w.1);
        let best = data.records.iter().map(|r| r.wpm).fold(0.0, f64::max);
        let trend = data.improvement.map_or("–".into(), |(w, _)| format!("{w:+.1}"));
        stats(
            ui,
            &p,
            &[
                (optional(recent.map(|a| a.wpm), ""), "WPM, last 5"),
                (recent.map_or("–".into(), |a| format!("{:.1}%", a.accuracy)), "accuracy, last 5"),
                (optional(recent.and_then(|a| a.consistency), "%"), "consistency, last 5"),
                (if best > 0.0 { format!("{best:.0}") } else { "–".into() }, "best WPM, any test"),
                (trend, "WPM change, recent"),
                (duration(data.total_seconds), "total practice"),
                (data.streak.to_string(), "day streak"),
            ],
        );

        let ranked: Vec<_> = data.sessions.iter().filter(|s| s.ranked).take(50).collect();
        if ranked.len() > 1 {
            section(ui, "Trend");
            let n = ranked.len();
            let points =
                ranked.iter().rev().enumerate().map(|(i, s)| [i as f64 + 1.0, s.wpm]).collect();
            LineChart {
                title: "Words per minute",
                unit: &format!("last {n} ranked sessions of any kind"),
                series: vec![Series { name: "WPM", points, color: p.series[0] }],
                events: vec![],
                x_label: &|x| format!("Session {x:.0}"),
                height: 170.0,
                y_range: None,
            }
            .show(ui, &p);
        }

        section(ui, "Weak keys and combinations");
        let weak: Vec<String> = data
            .ranking
            .weak_chars()
            .take(6)
            .chain(data.ranking.weak_combinations().take(6))
            .map(|a| a.token.clone())
            .collect();
        if weak.is_empty() {
            muted(ui, &p, "Nothing stands out. This needs at least a few sessions.");
        } else {
            let mut practise = None;
            ui.horizontal_wrapped(|ui| {
                for t in &weak {
                    let button = egui::Button::new(RichText::new(t).monospace().size(16.0));
                    if ui.add(button).on_hover_text("Practise this").clicked() {
                        practise = Some(vec![t.clone()]);
                    }
                }
            });
            if let Some(tokens) = practise {
                return self.start_tokens(tokens);
            }
        }

        section(ui, "Averages");
        egui::Grid::new("averages").num_columns(5).spacing([28.0, 6.0]).show(ui, |ui| {
            for h in ["", "WPM", "Accuracy", "Consistency", "Sessions"] {
                muted(ui, &p, h);
            }
            ui.end_row();
            for (name, a) in &data.windows {
                ui.label(*name);
                ui.label(a.map_or("–".into(), |a| format!("{:.1}", a.wpm)));
                ui.label(a.map_or("–".into(), |a| format!("{:.1}%", a.accuracy)));
                ui.label(optional(a.and_then(|a| a.consistency), "%"));
                ui.label(a.map_or("0".into(), |a| a.sessions.to_string()));
                ui.end_row();
            }
        });

        section(ui, "Recent sessions");
        let mut open = None;
        egui::Grid::new("recent").num_columns(5).spacing([24.0, 4.0]).show(ui, |ui| {
            for s in data.sessions.iter().take(6) {
                if ui.link(date_time(s.started_at)).clicked() {
                    open = Some(s.id);
                }
                ui.label(format!("{:.0} WPM", s.wpm));
                ui.label(format!("{:.1}%", s.accuracy));
                ui.label(s.config.label());
                muted(ui, &p, if s.completed { "" } else { "not finished" });
                ui.end_row();
            }
        });
        if let Some(id) = open {
            self.open_session(id);
            self.page = Page::History;
        }
    }

    pub(super) fn achievements_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        title(ui, "Achievements");
        let n = data.achievements.len();
        muted(
            ui,
            &p,
            format!(
                "{n} of {} earned. They can be turned off in the settings.",
                achievements::ALL.len()
            ),
        );
        ui.add_space(10.0);
        egui::Grid::new("achievements").num_columns(3).spacing([28.0, 12.0]).show(ui, |ui| {
            for a in &achievements::ALL {
                let earned = data.achievements.iter().find(|(id, _)| id == a.id);
                let name = RichText::new(a.title).strong();
                ui.label(if earned.is_some() { name.color(p.accent) } else { name.color(p.muted) });
                ui.label(a.requirement);
                muted(
                    ui,
                    &p,
                    earned.map_or("Not yet".into(), |(_, at)| format!("Earned {}", date(*at))),
                );
                ui.end_row();
            }
        });
        if data.streak > 0 {
            section(ui, "Streak");
            let today = data.today_seconds >= 60.0;
            let hint = if today { "" } else { " Practise a minute today to keep it." };
            ui.label(format!("{} days in a row.{hint}", data.streak));
        }
    }
}

//! Session list and the view of one stored session.

use eframe::egui::{self, Ui};

use super::app::{App, Confirm, Msg};
use super::progress::filter_bar;
use super::results::{export_session, report, to_practise};
use super::widgets::{date_time, duration, muted, title};
use crate::db::repository::Detail;
use crate::db::unix_now;
use crate::progress::{Filter, Range};
use crate::session::Content;

const PER_PAGE: usize = 50;

pub struct State {
    filter: Filter,
    page: usize,
    open: Option<i64>,
    detail: Option<(i64, Option<Box<Detail>>)>,
}

impl Default for State {
    fn default() -> Self {
        let filter = Filter { range: Range::All, ..Default::default() };
        Self { filter, page: 0, open: None, detail: None }
    }
}

impl State {
    pub fn receive(&mut self, id: i64, detail: Option<Box<Detail>>) {
        self.detail = Some((id, detail));
    }

    pub fn close(&mut self) {
        self.open = None;
        self.detail = None;
    }
}

impl App {
    pub(super) fn open_session(&mut self, id: i64) {
        self.history.open = Some(id);
        self.history.detail = None;
        self.job(move |repo, out| {
            out.send(Msg::Detail(id, repo.detail(id)?.map(Box::new)));
            Ok(())
        });
    }

    pub(super) fn history_page(&mut self, ui: &mut Ui) {
        if let Some(id) = self.history.open {
            return self.stored_session(ui, id);
        }
        let p = self.palette;
        let data = self.data.clone();
        title(ui, "History");
        if data.sessions.is_empty() {
            muted(ui, &p, "Finished sessions are listed here.");
            return;
        }
        if filter_bar(ui, &mut self.history.filter, &data.sessions) {
            self.history.page = 0;
        }
        let found = self.history.filter.apply(&data.sessions, unix_now());
        let pages = found.len().div_ceil(PER_PAGE).max(1);
        self.history.page = self.history.page.min(pages - 1);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let page = &mut self.history.page;
            muted(ui, &p, format!("{} sessions", found.len()));
            if pages > 1 {
                if ui.add_enabled(*page > 0, egui::Button::new("Newer")).clicked() {
                    *page -= 1;
                }
                ui.label(format!("Page {} of {pages}", *page + 1));
                if ui.add_enabled(*page + 1 < pages, egui::Button::new("Older")).clicked() {
                    *page += 1;
                }
            }
        });
        if ui.button("Export all as CSV…").clicked() {
            self.export_sessions();
        }
        ui.add_space(6.0);
        let mut open = None;
        egui::Grid::new("history").num_columns(8).striped(true).spacing([20.0, 5.0]).show(
            ui,
            |ui| {
                for h in ["Date", "WPM", "Accuracy", "Consistency", "Time", "Kind", "Settings", ""]
                {
                    muted(ui, &p, h);
                }
                ui.end_row();
                for s in found.iter().skip(self.history.page * PER_PAGE).take(PER_PAGE) {
                    if ui.link(date_time(s.started_at)).clicked() {
                        open = Some(s.id);
                    }
                    ui.label(format!("{:.1}", s.wpm));
                    ui.label(format!("{:.1}%", s.accuracy));
                    ui.label(super::widgets::optional(s.consistency, "%"));
                    ui.label(duration(s.duration_s));
                    ui.label(s.config.mode.label());
                    ui.label(s.config.label());
                    let note = match (s.completed, s.ranked) {
                        (false, _) => "not finished",
                        (true, false) => "not ranked",
                        _ => "",
                    };
                    muted(ui, &p, note);
                    ui.end_row();
                }
            },
        );
        if let Some(id) = open {
            self.open_session(id);
        }
    }

    fn stored_session(&mut self, ui: &mut Ui, id: i64) {
        let p = self.palette;
        let data = self.data.clone();
        title(ui, "Session");
        if ui.button("Back to the list").clicked() {
            return self.history.close();
        }
        let Some(s) = data.sessions.iter().find(|s| s.id == id) else {
            muted(ui, &p, "This session no longer exists.");
            return;
        };
        ui.add_space(6.0);
        ui.label(format!(
            "{}: {}. {}",
            s.config.mode.label(),
            s.config.label(),
            date_time(s.started_at)
        ));
        muted(ui, &p, format!("Layout {}, language {}", s.layout, s.config.language.label()));
        if !s.targets.is_empty() {
            muted(ui, &p, format!("Targets: {}", s.targets.join("  ")));
        }
        let detail = match self.history.detail.take() {
            Some((of, d)) if of == id => d,
            _ => {
                muted(ui, &p, "Loading…");
                return;
            }
        };
        let Some(d) = detail else {
            muted(ui, &p, "The details of this session are missing.");
            self.history.detail = Some((id, None));
            return;
        };
        let (mut again, mut weak) = (false, false);
        ui.horizontal_wrapped(|ui| {
            // Text that was never saved cannot be typed again.
            let possible = s.config.content != Content::Custom(0);
            again = ui.add_enabled(possible, egui::Button::new("Same settings again")).clicked();
            weak = ui.button("Practise weaknesses").clicked();
            if ui.button("Save to file…").clicked() {
                export_session(self, s, &d);
            }
            if ui.button("Delete…").clicked() {
                self.confirm = Some(Confirm::DeleteSession(id));
            }
        });
        ui.add_space(8.0);
        report(ui, &p, s, &d, &data);
        if let Some(text) = &d.text {
            ui.collapsing("Typed text", |ui| ui.label(text));
        }
        let tokens = to_practise(&d);
        self.history.detail = Some((id, Some(d)));
        if again {
            self.start(s.config.clone());
        } else if weak {
            if tokens.is_empty() {
                self.start(self.adaptive_config());
            } else {
                self.start_tokens(tokens);
            }
        }
    }
}

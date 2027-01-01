//! Keyboard analytics: heatmap, key details, combinations, fingers, confusions and patterns.

use std::collections::BTreeMap;

use eframe::egui::{self, Color32, RichText, Sense, Stroke, StrokeKind, Ui, vec2};

use super::app::{App, Msg};
use super::charts::{LineChart, Series};
use super::keyboard_view::{self, KeyPaint};
use super::theme::Palette;
use super::widgets::{choose, date, muted, section, show_token, title};
use crate::analytics::errors::Pattern;
use crate::analytics::stats::{Aggregate, AggregateMap, TokenKind, Totals};
use crate::analytics::weakness::{Assessment, Class};
use crate::db::repository::TrendPoint;
use crate::keyboard::{FINGER_NAMES, Keyboard, SPACE, Transition, physical_index};

/// Sessions read for a trend.
const TREND_SESSIONS: u32 = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heat {
    #[default]
    Accuracy,
    Errors,
    Speed,
    Corrections,
    Usage,
    Weakness,
    Familiarity,
}

impl Heat {
    const ALL: [Self; 7] = [
        Self::Accuracy,
        Self::Errors,
        Self::Speed,
        Self::Corrections,
        Self::Usage,
        Self::Weakness,
        Self::Familiarity,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Accuracy => "Accuracy",
            Self::Errors => "Error frequency",
            Self::Speed => "Speed",
            Self::Corrections => "Corrections",
            Self::Usage => "Usage",
            Self::Weakness => "Weakness",
            Self::Familiarity => "Familiarity",
        }
    }

    fn explain(self) -> &'static str {
        match self {
            Self::Accuracy => "Share of correct attempts. Strong color means accurate.",
            Self::Errors => {
                "Share of all your errors that happened on this key. Strong color means many."
            }
            Self::Speed => "Average time to reach the key. Strong color means slow.",
            Self::Corrections => {
                "How often a mistake on the key was fixed. Strong color means often."
            }
            Self::Usage => "How often the key was due. Strong color means often.",
            Self::Weakness => "The score the adaptive training uses. Strong color means weak.",
            Self::Familiarity => {
                "How certain the statistics are, from the number of attempts. Strong color means certain."
            }
        }
    }
}

#[derive(Default)]
pub struct State {
    heat: Heat,
    selected: Option<(TokenKind, String)>,
    trend: Option<(TokenKind, String, Vec<TrendPoint>)>,
    triples: bool,
    order: Order,
}

impl State {
    pub fn receive(&mut self, kind: TokenKind, token: String, points: Vec<TrendPoint>) {
        self.trend = Some((kind, token, points));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Order {
    #[default]
    Weakest,
    Slowest,
    LeastAccurate,
    MostUsed,
}

impl Order {
    const ALL: [Self; 4] = [Self::Weakest, Self::Slowest, Self::LeastAccurate, Self::MostUsed];

    fn label(self) -> &'static str {
        match self {
            Self::Weakest => "Weakest first",
            Self::Slowest => "Slowest first",
            Self::LeastAccurate => "Least accurate first",
            Self::MostUsed => "Most used first",
        }
    }
}

/// Counts of several aggregates together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    pub attempts: f64,
    pub errors: f64,
    pub corrections: f64,
    timed: f64,
    ms: f64,
}

impl Sum {
    pub fn add(&mut self, a: &Aggregate) {
        self.attempts += a.attempts;
        self.errors += a.errors();
        self.corrections += a.corrections;
        self.timed += a.timed;
        self.ms += a.sum_ms;
    }

    pub fn accuracy(&self) -> Option<f64> {
        (self.attempts > 0.0).then_some((1.0 - self.errors / self.attempts) * 100.0)
    }

    pub fn interval(&self) -> Option<f64> {
        (self.timed > 0.0).then_some(self.ms / self.timed)
    }
}

/// Statistics of the characters on each key, by key index.
pub fn per_key(chars: &AggregateMap, keyboard: &Keyboard) -> Vec<Sum> {
    let mut keys = vec![Sum::default(); keyboard.keys.len()];
    for (token, a) in chars {
        let mut it = token.chars();
        if let (Some(c), None) = (it.next(), it.next())
            && let Some((i, _)) = keyboard.find(c)
        {
            keys[i].add(a);
        }
    }
    keys
}

pub fn per_finger(keys: &[Sum], keyboard: &Keyboard) -> Vec<Sum> {
    let mut fingers = vec![Sum::default(); FINGER_NAMES.len()];
    for (key, sum) in keyboard.keys.iter().zip(keys) {
        if let Some(f) = fingers.get_mut(usize::from(key.finger)) {
            f.attempts += sum.attempts;
            f.errors += sum.errors;
            f.corrections += sum.corrections;
            f.timed += sum.timed;
            f.ms += sum.ms;
        }
    }
    fingers
}

/// Groups combinations by how they are typed. Capital letters, digits and symbols form their own
/// groups, because they are slow for other reasons than the finger movement.
pub fn per_transition(bigrams: &AggregateMap, keyboard: &Keyboard) -> Vec<(&'static str, Sum)> {
    const GROUPS: [&str; 3] = ["Into a capital", "Into a number", "Into a symbol"];
    let mut map: BTreeMap<usize, Sum> = BTreeMap::new();
    for (token, a) in bigrams {
        let mut it = token.chars();
        let (Some(x), Some(y), None) = (it.next(), it.next(), it.next()) else { continue };
        let group = if y.is_uppercase() {
            4
        } else if y.is_numeric() {
            5
        } else if !y.is_alphabetic() {
            6
        } else {
            match keyboard.transition(x, y) {
                Some(t) => Transition::ALL.iter().position(|o| *o == t).unwrap_or(0),
                None => continue,
            }
        };
        map.entry(group).or_default().add(a);
    }
    map.into_iter()
        .map(|(g, s)| (Transition::ALL.get(g).map_or_else(|| GROUPS[g - 4], |t| t.label()), s))
        .collect()
}

/// Combined movement distance and speed: average interval for near and far combinations.
fn per_distance(bigrams: &AggregateMap, keyboard: &Keyboard) -> [Sum; 3] {
    let mut out = [Sum::default(); 3];
    for (token, a) in bigrams {
        let mut it = token.chars();
        let (Some(x), Some(y), None) = (it.next(), it.next(), it.next()) else { continue };
        let (Some((i, false)), Some((j, false))) = (keyboard.find(x), keyboard.find(y)) else {
            continue;
        };
        let d = keyboard.distance(i, j);
        out[if d < 2.0 {
            0
        } else if d < 5.0 {
            1
        } else {
            2
        }]
        .add(a);
    }
    out
}

fn legend(ui: &mut Ui, p: &Palette, low: &str, high: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(low).size(12.5));
        let (rect, _) = ui.allocate_exact_size(vec2(160.0, 12.0), Sense::hover());
        for i in 0..40 {
            let w = rect.width() / 40.0;
            let cell =
                egui::Rect::from_min_size(rect.min + vec2(i as f32 * w, 0.0), vec2(w + 0.5, 12.0));
            ui.painter().rect_filled(cell, 0.0, p.heat(i as f32 / 39.0));
        }
        ui.label(RichText::new(high).size(12.5));
        ui.add_space(14.0);
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
        ui.label(RichText::new("– not enough data").size(12.5).color(p.muted));
    });
}

impl App {
    pub(super) fn analytics_page(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        let keyboard = self.keyboard.clone();
        title(ui, "Keyboard analytics");
        if data.totals.chars.is_empty() {
            muted(ui, &p, "Type a session first. Every key you press fills in this page.");
            return;
        }

        ui.horizontal_wrapped(|ui| {
            for h in Heat::ALL {
                ui.selectable_value(&mut self.analytics.heat, h, h.label());
            }
        });
        let heat = self.analytics.heat;
        muted(ui, &p, format!("{} Layout: {}.", heat.explain(), keyboard.name));
        ui.add_space(6.0);

        let keys = per_key(&data.totals.chars, &keyboard);
        let min = f64::from(self.settings.training.weakness.min_samples);
        let (values, range) = heat_values(heat, &keys, &keyboard, &data.ranking.chars, min);
        let unit = |v: f64| match heat {
            Heat::Accuracy | Heat::Errors | Heat::Corrections | Heat::Familiarity => {
                format!("{v:.0}%")
            }
            Heat::Speed => format!("{v:.0} ms"),
            Heat::Usage | Heat::Weakness => format!("{v:.0}"),
        };
        let clicked = keyboard_view::show(ui, &p, &keyboard, 860.0, true, |i| {
            let value = values[i];
            KeyPaint {
                fill: value.map(|v| p.heat(((v - range.0) / (range.1 - range.0).max(1e-9)) as f32)),
                caption: value.map_or("–".into(), unit),
                outline: self.analytics.selected.as_ref().is_some_and(|(kind, t)| {
                    *kind == TokenKind::Char
                        && t.chars().next().and_then(|c| keyboard.find(c)).is_some_and(|k| k.0 == i)
                }),
            }
        });
        ui.add_space(6.0);
        legend(ui, &p, &unit(range.0), &unit(range.1));
        if let Some(i) = clicked {
            self.select_token(TokenKind::Char, keyboard.keys[i].base.to_string());
        }

        if self.analytics.selected.is_some() {
            self.token_detail(ui);
        } else {
            muted(ui, &p, "Select a key for its details.");
        }
        self.combinations(ui);

        section(ui, "Movements");
        muted(
            ui,
            &p,
            "Combinations grouped by how they are typed. Based on the finger assignment in the settings.",
        );
        let mut rows: Vec<(String, Sum)> = per_transition(&data.totals.bigrams, &keyboard)
            .into_iter()
            .map(|(n, s)| (n.to_owned(), s))
            .collect();
        for (name, s) in ["Short distance", "Medium distance", "Long distance"]
            .iter()
            .zip(per_distance(&data.totals.bigrams, &keyboard))
        {
            rows.push(((*name).into(), s));
        }
        table(ui, &p, "movements", &rows, min);

        section(ui, "Fingers");
        muted(
            ui,
            &p,
            "An estimate. The application cannot see which finger you use, so this follows the assignment in the settings.",
        );
        let fingers: Vec<(String, Sum)> = FINGER_NAMES
            .iter()
            .map(|n| (*n).to_owned())
            .zip(per_finger(&keys, &keyboard))
            .collect();
        table(ui, &p, "fingers", &fingers, min);

        confusion_matrix(ui, &p, &data.totals);

        section(ui, "Error patterns");
        let mut patterns: Vec<(Pattern, u32)> = data
            .totals
            .patterns
            .iter()
            .filter_map(|(id, n)| Some((Pattern::from_id(id)?, *n)))
            .collect();
        patterns.sort_by_key(|x| std::cmp::Reverse(x.1));
        let total: u32 = patterns.iter().map(|x| x.1).sum();
        if patterns.is_empty() {
            muted(ui, &p, "No errors recorded.");
        }
        egui::Grid::new("patterns").num_columns(3).spacing([24.0, 6.0]).show(ui, |ui| {
            for (pattern, n) in patterns {
                ui.label(pattern.label());
                ui.label(format!("{n}  ({:.0}%)", f64::from(n) / f64::from(total.max(1)) * 100.0));
                muted(ui, &p, pattern.advice());
                ui.end_row();
            }
        });
    }

    fn select_token(&mut self, kind: TokenKind, token: String) {
        self.analytics.selected = Some((kind, token.clone()));
        self.analytics.trend = None;
        let profile = self.profile();
        self.job(move |repo, out| {
            let points = repo.trend(profile, kind, &token, TREND_SESSIONS)?;
            out.send(Msg::Trend(kind, token, points));
            Ok(())
        });
    }

    fn token_detail(&mut self, ui: &mut Ui) {
        let Some((kind, token)) = self.analytics.selected.clone() else { return };
        let p = self.palette;
        let data = self.data.clone();
        let keyboard = self.keyboard.clone();
        section(ui, &format!("Details for {}", show_token(&token)));

        // The Shift character of the same key is one click away.
        let mut choice = None;
        if kind == TokenKind::Char
            && let Some((i, _)) = token.chars().next().and_then(|c| keyboard.find(c))
            && i != SPACE
        {
            let k = &keyboard.keys[i];
            ui.horizontal(|ui| {
                for c in [k.base, k.shift] {
                    if ui.selectable_label(token.starts_with(c), c.to_string()).clicked() {
                        choice = Some(c.to_string());
                    }
                }
                let presses: f64 = data
                    .totals
                    .keys
                    .iter()
                    .filter(|(name, _)| physical_index(name) == Some(i))
                    .map(|(_, a)| a.attempts)
                    .sum();
                if presses > 0.0 {
                    muted(ui, &p, format!("Key pressed {presses:.0} times"));
                }
            });
        }
        if let Some(t) = choice {
            self.select_token(kind, t);
            return;
        }

        let list = match kind {
            TokenKind::Trigram => &data.ranking.trigrams,
            TokenKind::Bigram => &data.ranking.bigrams,
            _ => &data.ranking.chars,
        };
        let found = list.iter().find(|a| a.token == token);
        match data.totals.map(kind).get(&token) {
            None => {
                muted(ui, &p, "Not typed yet.");
            }
            Some(a) => {
                egui::Grid::new("token").num_columns(3).spacing([28.0, 5.0]).show(ui, |ui| {
                    for h in ["", "Recent", "All time"] {
                        muted(ui, &p, h);
                    }
                    ui.end_row();
                    ui.label("Accuracy");
                    ui.label(format!("{:.1}%", a.recent_accuracy()));
                    ui.label(format!("{:.1}%", a.accuracy()));
                    ui.end_row();
                    let ms = |v: Option<f64>| v.map_or("–".into(), |v| format!("{v:.0} ms"));
                    ui.label("Mean interval");
                    ui.label(ms(a.recent_interval()));
                    ui.label(ms(a.mean_interval()));
                    ui.end_row();
                    ui.label("Median interval");
                    ui.label("");
                    ui.label(ms(a.median_interval()));
                    ui.end_row();
                    ui.label("First-attempt accuracy");
                    ui.label("");
                    ui.label(format!("{:.1}%", a.first_attempt_accuracy()));
                    ui.end_row();
                    ui.label("Attempts");
                    ui.label("");
                    ui.label(format!("{:.0}, last on {}", a.attempts, date(a.last_seen)));
                    ui.end_row();
                });
            }
        }
        if let Some(a) = found {
            let why: Vec<&str> = a.reasons.iter().map(|r| r.label()).collect();
            let text = match a.class {
                Class::InsufficientData => {
                    format!("Not enough attempts for a judgement ({}).", a.samples)
                }
                _ if why.is_empty() => format!("{}. Score {:.0} of 100.", a.class.label(), a.score),
                _ => {
                    format!("{}: {}. Score {:.0} of 100.", a.class.label(), why.join(", "), a.score)
                }
            };
            ui.label(text);
        }
        let confused = data.totals.confused_with(&token);
        if !confused.is_empty() {
            let list: Vec<String> =
                confused.iter().take(5).map(|(t, n)| format!("{} ({n}×)", show_token(t))).collect();
            ui.label(format!("Typed instead: {}", list.join(", ")));
        }
        if token.trim() == token && ui.button("Practise this").clicked() {
            return self.start_tokens(vec![token]);
        }
        match &self.analytics.trend {
            Some((k, t, points)) if *k == kind && *t == token => {
                if points.len() < 2 {
                    muted(ui, &p, "A trend needs at least two sessions with this key.");
                    return;
                }
                let series = |f: &dyn Fn(&TrendPoint) -> Option<f64>| {
                    points
                        .iter()
                        .enumerate()
                        .filter_map(|(i, x)| Some([i as f64 + 1.0, f(x)?]))
                        .collect()
                };
                let label = |x: f64| {
                    let i = (x.round() as usize).clamp(1, points.len()) - 1;
                    date(points[i].at)
                };
                for (name, unit, points) in [
                    ("Accuracy", "percent per session", series(&|x| Some(x.accuracy))),
                    ("Interval", "mean milliseconds per session", series(&|x| x.interval_ms)),
                ] {
                    LineChart {
                        title: name,
                        unit,
                        series: vec![Series { name, points, color: p.series[0] }],
                        events: vec![],
                        x_label: &label,
                        height: 120.0,
                        y_range: None,
                    }
                    .show(ui, &p);
                }
            }
            _ => {
                muted(ui, &p, "Loading the trend…");
            }
        }
    }

    fn combinations(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let data = self.data.clone();
        section(ui, "Combinations");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.analytics.triples, false, "Two keys");
            ui.selectable_value(&mut self.analytics.triples, true, "Three keys");
            choose(ui, "order", &mut self.analytics.order, &Order::ALL, |o| o.label().into());
        });
        let triples = self.analytics.triples;
        let all = if triples { &data.ranking.trigrams } else { &data.ranking.bigrams };
        let mut list: Vec<&Assessment> =
            all.iter().filter(|a| a.class != Class::InsufficientData).collect();
        match self.analytics.order {
            Order::Weakest => {}
            Order::Slowest => list.sort_by(|a, b| {
                b.interval_ms.unwrap_or(0.0).total_cmp(&a.interval_ms.unwrap_or(0.0))
            }),
            Order::LeastAccurate => list.sort_by(|a, b| a.accuracy.total_cmp(&b.accuracy)),
            Order::MostUsed => list.sort_by_key(|a| std::cmp::Reverse(a.samples)),
        }
        if list.is_empty() {
            let n = self.settings.training.weakness.min_samples;
            muted(ui, &p, format!("No combination has been typed {n} times yet."));
            return;
        }
        let mut open = None;
        egui::Grid::new("combinations").num_columns(6).spacing([24.0, 5.0]).show(ui, |ui| {
            for h in ["", "Accuracy", "Interval", "Attempts", "State", "Movement"] {
                muted(ui, &p, h);
            }
            ui.end_row();
            for a in list.into_iter().take(15) {
                if ui.link(RichText::new(&a.token).monospace().size(15.0)).clicked() {
                    open = Some(a.token.clone());
                }
                ui.label(format!("{:.1}%", a.accuracy));
                ui.label(a.interval_ms.map_or("–".into(), |v| format!("{v:.0} ms")));
                ui.label(a.samples.to_string());
                ui.label(a.class.label());
                let mut c = a.token.chars();
                let movement = match (c.next(), c.next()) {
                    (Some(x), Some(y)) if !triples => {
                        self.keyboard.transition(x, y).map_or("", |t| t.label())
                    }
                    _ => "",
                };
                muted(ui, &p, movement);
                ui.end_row();
            }
        });
        if let Some(t) = open {
            self.select_token(if triples { TokenKind::Trigram } else { TokenKind::Bigram }, t);
        }
    }
}

/// Values per key and the ends of the color scale. `None` means there is too little data.
fn heat_values(
    heat: Heat,
    keys: &[Sum],
    keyboard: &Keyboard,
    ranked: &[Assessment],
    min: f64,
) -> (Vec<Option<f64>>, (f64, f64)) {
    let errors: f64 = keys.iter().map(|k| k.errors).sum();
    let mut scores = vec![0.0_f64; keys.len()];
    for a in ranked {
        if let Some((i, _)) = a.token.chars().next().and_then(|c| keyboard.find(c)) {
            scores[i] = scores[i].max(a.score);
        }
    }
    let values: Vec<Option<f64>> = keys
        .iter()
        .zip(scores)
        .map(|(k, score)| {
            // Usage and familiarity describe the amount of data, so any amount will do.
            let needed = if matches!(heat, Heat::Usage | Heat::Familiarity) { 1.0 } else { min };
            if k.attempts < needed {
                return None;
            }
            match heat {
                Heat::Accuracy => k.accuracy(),
                Heat::Errors => Some(if errors > 0.0 { k.errors / errors * 100.0 } else { 0.0 }),
                Heat::Speed => k.interval(),
                Heat::Corrections => Some(k.corrections / k.attempts * 100.0),
                Heat::Usage => Some(k.attempts),
                Heat::Weakness => Some(score),
                Heat::Familiarity => Some(k.attempts / (k.attempts + 50.0) * 100.0),
            }
        })
        .collect();
    let known = || values.iter().flatten().copied();
    let max = known().fold(0.0, f64::max);
    let low = known().fold(f64::INFINITY, f64::min);
    let range = match heat {
        Heat::Accuracy => (low.min(95.0).floor(), 100.0),
        Heat::Speed if low.is_finite() => (low, max.max(low + 1.0)),
        Heat::Weakness | Heat::Familiarity => (0.0, 100.0),
        _ => (0.0, max.max(1.0)),
    };
    (values, range)
}

fn table(ui: &mut Ui, p: &Palette, id: &str, rows: &[(String, Sum)], min: f64) {
    egui::Grid::new(id).num_columns(5).spacing([28.0, 5.0]).show(ui, |ui| {
        for h in ["", "Accuracy", "Interval", "Attempts"] {
            muted(ui, p, h);
        }
        ui.end_row();
        for (name, s) in rows {
            let enough = s.attempts >= min;
            ui.label(name);
            ui.label(s.accuracy().filter(|_| enough).map_or("–".into(), |v| format!("{v:.1}%")));
            ui.label(s.interval().filter(|_| enough).map_or("–".into(), |v| format!("{v:.0} ms")));
            ui.label(format!("{:.0}", s.attempts));
            ui.end_row();
        }
    });
}

/// Rows are the characters that were due, columns what was typed instead.
fn confusion_matrix(ui: &mut Ui, p: &Palette, totals: &Totals) {
    section(ui, "Confused keys");
    let mut expected: BTreeMap<&str, u32> = BTreeMap::new();
    for ((e, _), n) in &totals.confusions {
        *expected.entry(e).or_default() += n;
    }
    let mut rows: Vec<(&str, u32)> = expected.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    rows.truncate(10);
    let mut columns: BTreeMap<&str, u32> = BTreeMap::new();
    for ((e, t), n) in &totals.confusions {
        if rows.iter().any(|r| r.0 == e) {
            *columns.entry(t).or_default() += n;
        }
    }
    let mut columns: Vec<(&str, u32)> = columns.into_iter().collect();
    columns.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    columns.truncate(12);
    if rows.is_empty() {
        muted(ui, p, "No substitutions recorded.");
        return;
    }
    muted(
        ui,
        p,
        "Rows: the character that was due. Columns: what was typed instead. Only the most frequent are shown.",
    );
    let count = |e: &str, t: &str| {
        totals.confusions.get(&(e.to_owned(), t.to_owned())).copied().unwrap_or(0)
    };
    let max =
        rows.iter().flat_map(|r| columns.iter().map(|c| count(r.0, c.0))).max().unwrap_or(1).max(1);
    egui::Grid::new("confusions").spacing([3.0, 3.0]).min_col_width(34.0).show(ui, |ui| {
        ui.label("");
        for (t, _) in &columns {
            ui.centered_and_justified(|ui| ui.label(show_token(t)));
        }
        ui.end_row();
        for (e, _) in &rows {
            ui.label(show_token(e));
            for (t, _) in &columns {
                let n = count(e, t);
                let (rect, r) = ui.allocate_exact_size(vec2(34.0, 26.0), Sense::hover());
                if n > 0 {
                    let fill: Color32 = p.heat(n as f32 / max as f32);
                    ui.painter().rect_filled(rect, 3.0, fill);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        n,
                        egui::FontId::proportional(13.0),
                        Palette::on(fill),
                    );
                    r.on_hover_text(format!(
                        "{} instead of {}: {n}×",
                        show_token(t),
                        show_token(e)
                    ));
                }
            }
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::stats::Delta;
    use crate::config::settings::Settings;

    fn map(items: &[(&str, u32, u32, u16)]) -> AggregateMap {
        items
            .iter()
            .map(|(t, attempts, correct, ms)| {
                let mut a = Aggregate::default();
                let d = Delta {
                    opportunities: *attempts,
                    attempts: *attempts,
                    correct: *correct,
                    intervals: vec![*ms; *correct as usize],
                    ..Default::default()
                };
                a.apply(&d, 1);
                ((*t).to_owned(), a)
            })
            .collect()
    }

    #[test]
    fn keys_join_both_shift_levels() {
        let kb = Settings::default().keyboard();
        let keys = per_key(&map(&[("a", 30, 27, 100), ("A", 10, 9, 300), ("é", 5, 5, 100)]), &kb);
        let a = keys[kb.find('a').unwrap().0];
        assert_eq!((a.attempts, a.errors), (40.0, 4.0));
        assert!((a.accuracy().unwrap() - 90.0).abs() < 1e-9);
        assert!((a.interval().unwrap() - 150.0).abs() < 1e-9);
        let fingers = per_finger(&keys, &kb);
        assert_eq!(fingers[0].attempts, 40.0);
        assert_eq!(keys.iter().map(|k| k.attempts).sum::<f64>(), 40.0);
    }

    #[test]
    fn movements_are_grouped() {
        let kb = Settings::default().keyboard();
        let groups = per_transition(
            &map(&[
                ("ed", 10, 10, 200),
                ("th", 10, 10, 100),
                ("eT", 4, 4, 300),
                ("a1", 3, 3, 300),
                ("n,", 2, 2, 1),
            ]),
            &kb,
        );
        let n = |name: &str| groups.iter().find(|g| g.0 == name).map(|g| g.1.attempts);
        assert_eq!(n(Transition::SameFinger.label()), Some(10.0));
        assert_eq!(n(Transition::AlternatingHands.label()), Some(10.0));
        assert_eq!(n("Into a capital"), Some(4.0));
        assert_eq!(n("Into a number"), Some(3.0));
        assert_eq!(n("Into a symbol"), Some(2.0));
    }

    #[test]
    fn little_data_is_not_called_poor() {
        let kb = Settings::default().keyboard();
        let keys = per_key(&map(&[("a", 40, 20, 100), ("s", 3, 0, 1)]), &kb);
        let (values, range) = heat_values(Heat::Accuracy, &keys, &kb, &[], 20.0);
        assert_eq!(values[kb.find('a').unwrap().0], Some(50.0));
        assert_eq!(values[kb.find('s').unwrap().0], None);
        assert_eq!(range, (50.0, 100.0));
        for heat in Heat::ALL {
            let (_, (lo, hi)) =
                heat_values(heat, &vec![Sum::default(); keys.len()], &kb, &[], 20.0);
            assert!(lo.is_finite() && hi > lo, "{heat:?}");
        }
    }
}

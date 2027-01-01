//! Averages, streaks, filters and day buckets over the session history.

use std::collections::BTreeMap;

use crate::content::Language;
use crate::core::metrics::mean;
use crate::db::local_day;
use crate::db::repository::Activity;
use crate::session::{Mode, Summary};

pub const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Averages {
    pub sessions: usize,
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency: Option<f64>,
}

/// Mean of ranked sessions. `None` when there are none.
pub fn average<'a>(sessions: impl Iterator<Item = &'a Summary>) -> Option<Averages> {
    let v: Vec<&Summary> = sessions.filter(|s| s.ranked).collect();
    let of = |f: fn(&Summary) -> f64| mean(&v.iter().map(|s| f(s)).collect::<Vec<_>>());
    Some(Averages {
        sessions: v.len(),
        wpm: of(|s| s.wpm)?,
        accuracy: of(|s| s.accuracy)?,
        consistency: mean(&v.iter().filter_map(|s| s.consistency).collect::<Vec<_>>()),
    })
}

/// The five standard windows. `sessions` is newest first.
pub fn windows(sessions: &[Summary], now: i64) -> [(&'static str, Option<Averages>); 5] {
    let ranked = || sessions.iter().filter(|s| s.ranked);
    let since = move |days: i64| ranked().take_while(move |s| s.started_at >= now - days * DAY);
    [
        ("Last 5 sessions", average(ranked().take(5))),
        ("Last 10 sessions", average(ranked().take(10))),
        ("Last 7 days", average(since(7))),
        ("Last 30 days", average(since(30))),
        ("All time", average(ranked())),
    ]
}

/// Change of the latest ten ranked sessions against the ten before: WPM and accuracy points.
pub fn improvement(sessions: &[Summary]) -> Option<(f64, f64)> {
    let ranked: Vec<&Summary> = sessions.iter().filter(|s| s.ranked).take(20).collect();
    if ranked.len() < 10 {
        return None;
    }
    let (new, old) = ranked.split_at(ranked.len() / 2);
    let (new, old) = (average(new.iter().copied())?, average(old.iter().copied())?);
    Some((new.wpm - old.wpm, new.accuracy - old.accuracy))
}

fn previous_day(day: &str) -> Option<String> {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some(d.pred_opt()?.format("%Y-%m-%d").to_string())
}

/// Consecutive days with at least a minute of practice. Today may still be missing.
pub fn streak(activity: &[Activity], today: &str) -> u32 {
    let active: std::collections::HashSet<&str> =
        activity.iter().filter(|a| a.seconds >= 60.0).map(|a| a.day.as_str()).collect();
    let mut day = today.to_owned();
    if !active.contains(today) {
        match previous_day(today) {
            Some(d) => day = d,
            None => return 0,
        }
    }
    let mut n = 0;
    while active.contains(day.as_str()) {
        n += 1;
        match previous_day(&day) {
            Some(d) => day = d,
            None => break,
        }
    }
    n
}

pub fn longest_streak(activity: &[Activity]) -> u32 {
    let (mut best, mut run) = (0, 0);
    let mut last: Option<&str> = None;
    for a in activity.iter().filter(|a| a.seconds >= 60.0) {
        let follows = last.is_some() && previous_day(&a.day).as_deref() == last;
        run = if follows { run + 1 } else { 1 };
        best = best.max(run);
        last = Some(&a.day);
    }
    best
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Range {
    Day,
    Week,
    #[default]
    Month,
    Year,
    All,
}

impl Range {
    pub const ALL: [Self; 5] = [Self::Day, Self::Week, Self::Month, Self::Year, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Today",
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::Year => "Year",
            Self::All => "All time",
        }
    }

    pub fn start(self, now: i64) -> i64 {
        match self {
            Self::Day => {
                let today = local_day(now);
                (0..=24)
                    .map(|h| now - h * 3600)
                    .take_while(|t| local_day(*t) == today)
                    .last()
                    .unwrap_or(now)
                    / 3600
                    * 3600
            }
            Self::Week => now - 7 * DAY,
            Self::Month => now - 30 * DAY,
            Self::Year => now - 365 * DAY,
            Self::All => 0,
        }
    }
}

/// Filters shared by the history and progress pages. `None` accepts everything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub range: Range,
    pub mode: Option<Mode>,
    /// `Content::family`, which covers word lists and custom exercises.
    pub content: Option<String>,
    /// `Limit::label`.
    pub limit: Option<String>,
    pub difficulty: Option<u8>,
    pub layout: Option<String>,
    pub language: Option<Language>,
    /// Exactly one comparable configuration.
    pub key: Option<String>,
}

impl Filter {
    pub fn matches(&self, s: &Summary, now: i64) -> bool {
        let c = &s.config;
        s.started_at >= self.range.start(now)
            && self.mode.is_none_or(|m| m == c.mode)
            && self.content.as_ref().is_none_or(|f| *f == c.content.family())
            && self.limit.as_ref().is_none_or(|l| *l == c.limit.label())
            && self.difficulty.is_none_or(|d| d == c.difficulty)
            && self.layout.as_ref().is_none_or(|l| *l == s.layout)
            && self.language.is_none_or(|l| l == c.language)
            && self.key.as_ref().is_none_or(|k| *k == c.key())
    }

    pub fn apply<'a>(&self, sessions: &'a [Summary], now: i64) -> Vec<&'a Summary> {
        // Computing the start of the range once keeps large histories fast.
        let start = self.range.start(now);
        let rest = Self { range: Range::All, ..self.clone() };
        sessions.iter().filter(|s| s.started_at >= start && rest.matches(s, now)).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    /// Middle of the day, Unix seconds.
    pub at: i64,
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency: Option<f64>,
    pub error_rate: f64,
    pub minutes: f64,
    pub sessions: usize,
}

/// One bucket per local day, oldest first. Each value averages the sessions of the day.
pub fn by_day(sessions: &[&Summary]) -> Vec<Bucket> {
    let mut days: BTreeMap<String, Vec<&Summary>> = BTreeMap::new();
    for s in sessions {
        days.entry(local_day(s.started_at)).or_default().push(s);
    }
    days.into_values()
        .map(|v| {
            let of = |f: fn(&Summary) -> f64| {
                mean(&v.iter().map(|s| f(s)).collect::<Vec<_>>()).unwrap_or(0.0)
            };
            let attempts: f64 = v.iter().map(|s| f64::from(s.attempts)).sum();
            let errors: f64 = v.iter().map(|s| f64::from(s.errors)).sum();
            Bucket {
                at: v.iter().map(|s| s.started_at).sum::<i64>() / v.len() as i64,
                wpm: of(|s| s.wpm),
                accuracy: of(|s| s.accuracy),
                consistency: mean(&v.iter().filter_map(|s| s.consistency).collect::<Vec<_>>()),
                error_rate: if attempts > 0.0 { errors / attempts * 100.0 } else { 0.0 },
                minutes: v.iter().map(|s| s.duration_s).sum::<f64>() / 60.0,
                sessions: v.len(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::training::adaptive::tests::summary;

    fn act(day: &str, seconds: f64) -> Activity {
        Activity { day: day.into(), seconds, sessions: 1 }
    }

    #[test]
    fn streaks_cross_months_and_forgive_today() {
        let a = [act("2026-02-27", 90.0), act("2026-02-28", 90.0), act("2026-03-01", 90.0)];
        assert_eq!(streak(&a, "2026-03-01"), 3);
        assert_eq!(streak(&a, "2026-03-02"), 3);
        assert_eq!(streak(&a, "2026-03-03"), 0);
        assert_eq!(longest_streak(&a), 3);
        assert_eq!(streak(&[act("2026-03-01", 20.0)], "2026-03-01"), 0);
        assert_eq!(streak(&[], "garbage"), 0);
    }

    #[test]
    fn unranked_sessions_do_not_count() {
        let mut a = summary(Mode::Test, 95.0, 1);
        let b = summary(Mode::Test, 99.0, 1);
        a.ranked = false;
        let v = [a, b];
        let avg = average(v.iter()).unwrap();
        assert_eq!((avg.sessions, avg.accuracy), (1, 99.0));
        assert_eq!(average([].iter()), None);
        assert_eq!(improvement(&v), None);
    }

    #[test]
    fn windows_respect_time() {
        let now = 100 * DAY;
        let at = |days: i64, wpm: f64| {
            let mut s = summary(Mode::Test, 97.0, 1);
            s.started_at = now - days * DAY;
            s.wpm = wpm;
            s
        };
        let v = [at(1, 90.0), at(20, 60.0), at(60, 30.0)];
        let w = windows(&v, now);
        assert_eq!(w[2].1.unwrap().wpm, 90.0);
        assert_eq!(w[3].1.unwrap().wpm, 75.0);
        assert_eq!(w[4].1.unwrap().wpm, 60.0);
    }

    #[test]
    fn filters_and_buckets() {
        let mut a = summary(Mode::Test, 97.0, 1);
        let b = summary(Mode::Adaptive, 97.0, 5);
        a.started_at = 50 * DAY;
        let all = [a, b];
        let f = Filter { range: Range::All, mode: Some(Mode::Adaptive), ..Default::default() };
        assert_eq!(f.apply(&all, 60 * DAY).len(), 1);
        let f = Filter { range: Range::Month, ..Default::default() };
        assert_eq!(f.apply(&all, 60 * DAY).len(), 1);
        let refs: Vec<&Summary> = all.iter().collect();
        assert_eq!(by_day(&refs).len(), 2);
    }
}

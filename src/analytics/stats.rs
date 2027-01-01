//! Per-session deltas and the aggregates they are folded into.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::errors;
use crate::core::engine::{CellState, Engine, EventKind};
use crate::core::metrics::{interval_ms, percent};
use crate::keyboard::Keyboard;

/// Observations after which an old one counts half as much in the "recent" figures.
pub const HALF_LIFE: f64 = 150.0;
const BIN_MS: f64 = 20.0;
const BINS: usize = 50;

type DeltaTuple = (u32, u32, u32, u32, u32, u32, Vec<u16>);

/// What one session says about one key or combination. Stored as a compact JSON array.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "DeltaTuple", into = "DeltaTuple")]
pub struct Delta {
    /// Positions where it was due.
    pub opportunities: u32,
    pub attempts: u32,
    pub correct: u32,
    pub first_attempts: u32,
    pub first_correct: u32,
    /// Positions that were wrong once and right in the end.
    pub corrections: u32,
    /// Valid intervals in milliseconds.
    pub intervals: Vec<u16>,
}

impl From<DeltaTuple> for Delta {
    fn from(t: DeltaTuple) -> Self {
        Self {
            opportunities: t.0,
            attempts: t.1,
            correct: t.2,
            first_attempts: t.3,
            first_correct: t.4,
            corrections: t.5,
            intervals: t.6,
        }
    }
}

impl From<Delta> for DeltaTuple {
    fn from(d: Delta) -> Self {
        (
            d.opportunities,
            d.attempts,
            d.correct,
            d.first_attempts,
            d.first_correct,
            d.corrections,
            d.intervals,
        )
    }
}

impl Delta {
    fn attempt(&mut self, correct: bool, first: bool) {
        self.attempts += 1;
        self.correct += u32::from(correct);
        if first {
            self.opportunities += 1;
            self.first_attempts += 1;
            self.first_correct += u32::from(correct);
        }
    }

    pub fn accuracy(&self) -> f64 {
        percent(f64::from(self.correct), f64::from(self.attempts))
    }

    pub fn mean_interval(&self) -> Option<f64> {
        let n = self.intervals.len();
        (n > 0).then(|| self.intervals.iter().map(|v| f64::from(*v)).sum::<f64>() / n as f64)
    }
}

pub type DeltaMap = BTreeMap<String, Delta>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionStats {
    pub chars: DeltaMap,
    pub keys: DeltaMap,
    pub bigrams: DeltaMap,
    pub trigrams: DeltaMap,
    /// Expected character, typed character, count.
    pub confusions: Vec<(String, String, u32)>,
    pub patterns: BTreeMap<String, u32>,
}

/// Collects statistics from a finished engine.
pub fn collect(engine: &Engine, keyboard: &Keyboard) -> SessionStats {
    let mut s = SessionStats::default();
    let events = engine.events();
    let target = &engine.target;

    for (i, e) in events.iter().enumerate() {
        if !e.kind.is_attempt() {
            continue;
        }
        let ok = e.kind == EventKind::Correct;
        let prev = i.checked_sub(1).and_then(|j| events.get(j));
        // A transition is timed only when the previous character was typed correctly right before.
        let follows = |back: usize| {
            ok && e.first
                && (1..=back).all(|k| {
                    i.checked_sub(k).and_then(|j| events.get(j)).is_some_and(|p| {
                        p.kind == EventKind::Correct && p.first && p.pos + k == e.pos
                    })
                })
        };
        let gap = if follows(1) { prev.and_then(|p| interval_ms(p, e)) } else { None };
        let gap = gap.map(|ms| ms.round().max(1.0) as u16);

        let c = s.chars.entry(target.get(e.pos).to_owned()).or_default();
        c.attempt(ok, e.first);
        c.intervals.extend(gap);

        if let Some(key) = e.key {
            let k = s.keys.entry(key.to_owned()).or_default();
            k.attempt(ok, e.first);
            k.intervals.extend(gap);
        }

        for (n, map) in [(2, &mut s.bigrams), (3, &mut s.trigrams)] {
            let Some(from) = (e.pos + 1).checked_sub(n) else { continue };
            if (from..=e.pos).any(|p| target.is_space(p)) {
                continue;
            }
            let d = map.entry(target.slice(from, e.pos + 1).to_owned()).or_default();
            d.attempt(ok, e.first);
            if follows(n - 1) {
                let ms = interval_ms(&events[i + 1 - n], e).map(|ms| ms / (n - 1) as f64);
                d.intervals.extend(ms.map(|ms| ms.round().max(1.0) as u16));
            }
        }
    }

    for (i, cell) in engine.cells().iter().enumerate().take(engine.cursor()) {
        if cell.state == CellState::Corrected {
            s.chars.entry(target.get(i).to_owned()).or_default().corrections += 1;
            for (n, map) in [(2, &mut s.bigrams), (3, &mut s.trigrams)] {
                if let Some(from) = (i + 1).checked_sub(n)
                    && let Some(d) = map.get_mut(target.slice(from, i + 1))
                {
                    d.corrections += 1;
                }
            }
        }
        // Skipped characters were due but never attempted.
        if cell.omitted && !cell.attempted {
            s.chars.entry(target.get(i).to_owned()).or_default().opportunities += 1;
        }
    }

    let found = errors::classify(engine, keyboard);
    s.patterns = found.patterns.iter().map(|(k, v)| (k.id().to_owned(), *v)).collect();
    s.confusions = found.confusions.into_iter().map(|((e, t), n)| (e, t, n)).collect();
    s
}

/// Long-term statistics for one token: lifetime totals plus exponentially decayed recent ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Aggregate {
    pub opportunities: f64,
    pub attempts: f64,
    pub correct: f64,
    pub first_attempts: f64,
    pub first_correct: f64,
    pub corrections: f64,
    pub timed: f64,
    pub sum_ms: f64,
    pub sum_sq_ms: f64,
    pub recent_attempts: f64,
    pub recent_errors: f64,
    pub recent_corrections: f64,
    pub recent_timed: f64,
    pub recent_sum_ms: f64,
    pub recent_sum_sq_ms: f64,
    /// Interval counts in 20 ms bins.
    pub histogram: Vec<u32>,
    /// Unix seconds.
    pub last_seen: i64,
}

impl Aggregate {
    /// Folds in one session. Sessions must be applied in chronological order.
    pub fn apply(&mut self, d: &Delta, at: i64) {
        let n = f64::from(d.attempts);
        let sum: f64 = d.intervals.iter().map(|v| f64::from(*v)).sum();
        let sum_sq: f64 = d.intervals.iter().map(|v| f64::from(*v).powi(2)).sum();
        let timed = d.intervals.len() as f64;

        self.opportunities += f64::from(d.opportunities);
        self.attempts += n;
        self.correct += f64::from(d.correct);
        self.first_attempts += f64::from(d.first_attempts);
        self.first_correct += f64::from(d.first_correct);
        self.corrections += f64::from(d.corrections);
        self.timed += timed;
        self.sum_ms += sum;
        self.sum_sq_ms += sum_sq;

        let keep = 0.5f64.powf(n / HALF_LIFE);
        let fold = |old: &mut f64, new: f64| *old = *old * keep + new;
        fold(&mut self.recent_attempts, n);
        fold(&mut self.recent_errors, n - f64::from(d.correct));
        fold(&mut self.recent_corrections, f64::from(d.corrections));
        fold(&mut self.recent_timed, timed);
        fold(&mut self.recent_sum_ms, sum);
        fold(&mut self.recent_sum_sq_ms, sum_sq);

        self.histogram.resize(BINS, 0);
        for ms in &d.intervals {
            self.histogram[((f64::from(*ms) / BIN_MS) as usize).min(BINS - 1)] += 1;
        }
        self.last_seen = self.last_seen.max(at);
    }

    pub fn accuracy(&self) -> f64 {
        percent(self.correct, self.attempts)
    }
    pub fn recent_accuracy(&self) -> f64 {
        percent(self.recent_attempts - self.recent_errors, self.recent_attempts)
    }
    pub fn first_attempt_accuracy(&self) -> f64 {
        percent(self.first_correct, self.first_attempts)
    }
    pub fn errors(&self) -> f64 {
        self.attempts - self.correct
    }
    pub fn mean_interval(&self) -> Option<f64> {
        (self.timed > 0.0).then_some(self.sum_ms / self.timed)
    }
    pub fn recent_interval(&self) -> Option<f64> {
        (self.recent_timed > 0.5).then_some(self.recent_sum_ms / self.recent_timed)
    }

    /// Interpolated from the histogram, so accurate to about a bin width.
    pub fn median_interval(&self) -> Option<f64> {
        let half = self.timed / 2.0;
        let mut seen = 0.0;
        for (i, count) in self.histogram.iter().enumerate() {
            let count = f64::from(*count);
            if count > 0.0 && seen + count >= half {
                return Some((i as f64 + (half - seen) / count) * BIN_MS);
            }
            seen += count;
        }
        None
    }

    /// Coefficient of variation of recent intervals.
    pub fn recent_variation(&self) -> Option<f64> {
        let mean = self.recent_interval()?;
        if self.recent_timed < 5.0 || mean <= 0.0 {
            return None;
        }
        let var = (self.recent_sum_sq_ms / self.recent_timed - mean * mean).max(0.0);
        Some(var.sqrt() / mean)
    }
}

pub type AggregateMap = HashMap<String, Aggregate>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TokenKind {
    Char,
    Key,
    Bigram,
    Trigram,
}

impl TokenKind {
    pub const ALL: [Self; 4] = [Self::Char, Self::Key, Self::Bigram, Self::Trigram];
}

/// All aggregates of a profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub chars: AggregateMap,
    pub keys: AggregateMap,
    pub bigrams: AggregateMap,
    pub trigrams: AggregateMap,
    pub confusions: HashMap<(String, String), u32>,
    pub patterns: BTreeMap<String, u32>,
}

impl Totals {
    pub fn map(&self, kind: TokenKind) -> &AggregateMap {
        match kind {
            TokenKind::Char => &self.chars,
            TokenKind::Key => &self.keys,
            TokenKind::Bigram => &self.bigrams,
            TokenKind::Trigram => &self.trigrams,
        }
    }

    pub fn map_mut(&mut self, kind: TokenKind) -> &mut AggregateMap {
        match kind {
            TokenKind::Char => &mut self.chars,
            TokenKind::Key => &mut self.keys,
            TokenKind::Bigram => &mut self.bigrams,
            TokenKind::Trigram => &mut self.trigrams,
        }
    }

    pub fn apply(&mut self, s: &SessionStats, at: i64) {
        for kind in TokenKind::ALL {
            let map = self.map_mut(kind);
            for (token, d) in s.map(kind) {
                map.entry(token.clone()).or_default().apply(d, at);
            }
        }
        for (e, t, n) in &s.confusions {
            *self.confusions.entry((e.clone(), t.clone())).or_default() += n;
        }
        for (k, n) in &s.patterns {
            *self.patterns.entry(k.clone()).or_default() += n;
        }
    }

    /// Most frequent wrong inputs for a character.
    pub fn confused_with(&self, expected: &str) -> Vec<(&str, u32)> {
        let mut v: Vec<_> = self
            .confusions
            .iter()
            .filter(|((e, _), _)| e == expected)
            .map(|((_, t), n)| (t.as_str(), *n))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v
    }
}

impl SessionStats {
    pub fn map(&self, kind: TokenKind) -> &DeltaMap {
        match kind {
            TokenKind::Char => &self.chars,
            TokenKind::Key => &self.keys,
            TokenKind::Bigram => &self.bigrams,
            TokenKind::Trigram => &self.trigrams,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::engine::EngineOptions;
    use crate::keyboard::{Geometry, builtin};
    use std::time::Duration;

    pub(crate) fn qwerty() -> Keyboard {
        Keyboard::new(&builtin()[0], Geometry::Staggered, &[])
    }

    pub(crate) fn typed(text: &str, keys: &str, options: EngineOptions) -> Engine {
        let mut e = Engine::new(text, options);
        for (i, c) in keys.chars().enumerate() {
            let now = Duration::from_millis(i as u64 * 100);
            if c == '<' { e.backspace(false, now) } else { e.input(&c.to_string(), None, now) }
        }
        e.finish(Duration::from_millis(keys.len() as u64 * 100));
        e
    }

    fn stats(text: &str, keys: &str) -> SessionStats {
        collect(&typed(text, keys, EngineOptions::default()), &qwerty())
    }

    #[test]
    fn ngrams_ignore_spaces_and_time_only_aligned_input() {
        let s = stats("the he", "the he");
        assert_eq!(s.bigrams["he"].opportunities, 2);
        assert_eq!(s.bigrams["he"].intervals, [100, 100]);
        assert_eq!(s.trigrams["the"].intervals, [100]);
        assert!(s.bigrams.keys().all(|k| !k.contains(' ')));
    }

    #[test]
    fn errors_are_charged_to_the_expected_character() {
        let s = stats("the", "tx<he");
        let h = &s.chars["h"];
        assert_eq!((h.opportunities, h.attempts, h.correct, h.first_correct), (1, 2, 1, 0));
        assert_eq!(h.corrections, 1);
        assert!(h.intervals.is_empty(), "no timing across a correction");
        assert!(s.bigrams["he"].intervals.is_empty());
        assert_eq!(s.bigrams["th"].corrections, 1);
    }

    #[test]
    fn repeated_letters_are_bigrams() {
        assert_eq!(stats("all", "all").bigrams["ll"].correct, 1);
    }

    #[test]
    fn deltas_are_compact_json() {
        let d = Delta { opportunities: 2, attempts: 3, intervals: vec![120], ..Default::default() };
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(json, "[2,3,0,0,0,0,[120]]");
        assert_eq!(serde_json::from_str::<Delta>(&json).unwrap(), d);
    }

    #[test]
    fn recent_figures_follow_recent_sessions() {
        let bad =
            Delta { attempts: 100, correct: 50, intervals: vec![300; 50], ..Default::default() };
        let good =
            Delta { attempts: 100, correct: 99, intervals: vec![100; 99], ..Default::default() };
        let mut a = Aggregate::default();
        for i in 0..5 {
            a.apply(&bad, i);
        }
        for i in 5..10 {
            a.apply(&good, i);
        }
        assert!((a.accuracy() - 74.5).abs() < 1e-9);
        assert!(a.recent_accuracy() > 90.0);
        assert!(a.recent_interval().unwrap() < a.mean_interval().unwrap());
        assert!((a.median_interval().unwrap() - 110.0).abs() < 25.0);
        assert_eq!(a.last_seen, 9);
    }

    #[test]
    fn empty_aggregates_have_no_timing() {
        let a = Aggregate::default();
        assert_eq!(
            (a.mean_interval(), a.median_interval(), a.recent_variation()),
            (None, None, None)
        );
    }
}

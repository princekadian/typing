//! Scoring. Every formula is documented in `docs/ALGORITHMS.md`.

use serde::{Deserialize, Serialize};

use super::engine::{CellState, Engine, Event, EventKind};

/// Intervals above this are thinking pauses, not typing rhythm.
pub const MAX_INTERVAL_MS: f64 = 2000.0;
const BURST_SECONDS: f64 = 5.0;
const CONSISTENCY_WINDOW: f64 = 2.0;
const MIN_CONSISTENCY_WINDOWS: usize = 5;
const MIN_FATIGUE_SECONDS: f64 = 60.0;
const MAX_SAMPLES: f64 = 300.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Metrics {
    pub duration_s: f64,
    /// Matched characters / 5 / minutes.
    pub wpm: f64,
    /// Printable attempts / 5 / minutes.
    pub raw_wpm: f64,
    pub cpm: f64,
    pub correct_cpm: f64,
    /// Correct attempts / all attempts, in percent. Corrections never raise it.
    pub accuracy: f64,
    /// Matched characters / reached characters including extras, in percent.
    pub final_accuracy: f64,
    pub first_attempt_accuracy: f64,
    /// Share of positions with an error that were fixed, in percent.
    pub correction_rate: f64,
    /// Share of the final text that is wrong, missing or extra, in percent.
    pub uncorrected_rate: f64,
    pub attempts: u32,
    pub correct_attempts: u32,
    pub incorrect_attempts: u32,
    pub matched: u32,
    pub corrected_errors: u32,
    pub uncorrected_errors: u32,
    pub substitutions: u32,
    pub omissions: u32,
    pub extras: u32,
    pub space_errors: u32,
    pub backspaces: u32,
    /// Incorrect attempts per 100 attempts.
    pub error_frequency: f64,
    /// Mean time to the first character of a word.
    pub reaction_ms: Option<f64>,
    pub mean_interval_ms: Option<f64>,
    pub median_interval_ms: Option<f64>,
    /// Best raw speed over any five seconds.
    pub burst_wpm: Option<f64>,
    pub longest_streak: u32,
    /// 0 to 100. Needs at least ten seconds.
    pub consistency: Option<f64>,
    /// Coefficient of variation of the intervals, in percent.
    pub speed_variation: Option<f64>,
    /// Speed of the last third relative to the first third, in percent. Needs a minute.
    pub fatigue_speed: Option<f64>,
    /// Accuracy of the last third minus the first third, in percentage points.
    pub fatigue_accuracy: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// Seconds since the start, at the end of this sampling interval.
    pub t: f32,
    /// Cumulative effective WPM.
    pub wpm: f32,
    /// Raw WPM, averaged over about three seconds.
    pub raw: f32,
    /// Cumulative accuracy in percent.
    pub acc: f32,
    /// Incorrect attempts in this interval.
    pub errors: u16,
}

/// Words per minute with the five-character convention. Zero when there is no usable duration.
pub fn wpm(characters: f64, seconds: f64) -> f64 {
    if seconds > 0.0 && seconds.is_finite() { characters / 5.0 / (seconds / 60.0) } else { 0.0 }
}

pub fn percent(part: f64, whole: f64) -> f64 {
    if whole > 0.0 { part / whole * 100.0 } else { 0.0 }
}

pub fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

pub fn median(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    Some(if v.len() % 2 == 1 { v[mid] } else { (v[mid - 1] + v[mid]) / 2.0 })
}

/// Standard deviation divided by the mean. Needs two values and a positive mean.
pub fn variation(v: &[f64]) -> Option<f64> {
    let m = mean(v)?;
    if v.len() < 2 || m <= 0.0 {
        return None;
    }
    let var = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64;
    Some(var.sqrt() / m)
}

/// Time between two events when it is a plausible typing interval.
pub fn interval_ms(a: &Event, b: &Event) -> Option<f64> {
    let d = b.t_us.checked_sub(a.t_us)? as f64 / 1000.0;
    (d > 0.0 && d <= MAX_INTERVAL_MS).then_some(d)
}

pub fn intervals(events: &[Event]) -> Vec<f64> {
    events
        .windows(2)
        .filter(|w| w[0].kind.is_attempt() && w[1].kind.is_attempt())
        .filter_map(|w| interval_ms(&w[0], &w[1]))
        .collect()
}

/// Scores an engine that has finished or was cancelled.
pub fn compute(engine: &Engine) -> Metrics {
    let seconds = engine.elapsed(std::time::Duration::MAX).as_secs_f64();
    let events = engine.events();
    let counters = engine.counters();
    let attempts = counters.attempts as f64;

    let (mut error_cells, mut corrected, mut wrong_cells) = (0u32, 0u32, 0u32);
    let (mut omissions, mut extras, mut reached) = (0u32, 0u32, 0u32);
    for (i, cell) in engine.cells().iter().enumerate().take(engine.cursor() + 1) {
        extras += cell.extras.len() as u32;
        if cell.had_error {
            error_cells += 1;
        }
        if i >= engine.cursor() {
            continue;
        }
        reached += 1;
        match cell.state {
            CellState::Corrected if cell.extras.is_empty() => corrected += 1,
            CellState::Incorrect if cell.omitted => omissions += 1,
            CellState::Incorrect => wrong_cells += 1,
            _ => {}
        }
    }
    let uncorrected = omissions + extras + wrong_cells;

    let (mut firsts, mut first_ok, mut space_errors) = (0u32, 0u32, 0u32);
    for e in events.iter().filter(|e| e.kind.is_attempt()) {
        if e.first {
            firsts += 1;
            first_ok += u32::from(e.kind == EventKind::Correct);
        }
        // A space where a letter belongs, or anything else where the space belongs.
        let typed_space = e.typed.as_deref() == Some(" ");
        space_errors += u32::from(
            e.kind != EventKind::Correct && (typed_space || engine.target.is_space(e.pos)),
        );
    }

    let gaps = intervals(events);
    let word_starts: Vec<f64> = events
        .windows(2)
        .filter(|w| {
            w[1].first
                && w[0].kind == EventKind::Correct
                && engine.target.is_space(w[0].pos)
                && !engine.target.is_space(w[1].pos)
        })
        .filter_map(|w| interval_ms(&w[0], &w[1]))
        .collect();
    let (fatigue_speed, fatigue_accuracy) = fatigue(events, seconds);

    Metrics {
        duration_s: seconds,
        wpm: wpm(counters.matched as f64, seconds),
        raw_wpm: wpm(attempts, seconds),
        cpm: wpm(attempts, seconds) * 5.0,
        correct_cpm: wpm(counters.matched as f64, seconds) * 5.0,
        accuracy: percent(counters.correct_attempts as f64, attempts),
        final_accuracy: percent(counters.matched as f64, f64::from(reached + extras)),
        first_attempt_accuracy: percent(f64::from(first_ok), f64::from(firsts)),
        correction_rate: percent(f64::from(corrected), f64::from(error_cells)),
        uncorrected_rate: percent(f64::from(uncorrected), f64::from(reached + extras)),
        attempts: counters.attempts as u32,
        correct_attempts: counters.correct_attempts as u32,
        incorrect_attempts: (counters.attempts - counters.correct_attempts) as u32,
        matched: counters.matched as u32,
        corrected_errors: corrected,
        uncorrected_errors: uncorrected,
        substitutions: wrong_cells,
        omissions,
        extras,
        space_errors,
        backspaces: counters.backspaces as u32,
        error_frequency: percent(attempts - counters.correct_attempts as f64, attempts),
        reaction_ms: mean(&word_starts),
        mean_interval_ms: mean(&gaps),
        median_interval_ms: median(&gaps),
        burst_wpm: burst(events, seconds),
        longest_streak: counters.best_streak as u32,
        consistency: consistency(events, seconds),
        speed_variation: if gaps.len() >= 20 { variation(&gaps).map(|v| v * 100.0) } else { None },
        fatigue_speed,
        fatigue_accuracy,
    }
}

fn attempt_times(events: &[Event]) -> Vec<f64> {
    events.iter().filter(|e| e.kind.is_attempt()).map(|e| e.t_us as f64 / 1e6).collect()
}

fn burst(events: &[Event], seconds: f64) -> Option<f64> {
    if seconds < BURST_SECONDS {
        return None;
    }
    // Whole microseconds, because rounding would move events across the edge of the window.
    let times: Vec<u64> = events.iter().filter(|e| e.kind.is_attempt()).map(|e| e.t_us).collect();
    let window = (BURST_SECONDS * 1e6) as u64;
    let (mut start, mut best) = (0, 0);
    for (end, t) in times.iter().enumerate() {
        while t - times[start] >= window {
            start += 1;
        }
        best = best.max(end + 1 - start);
    }
    Some(wpm(best as f64, BURST_SECONDS))
}

/// `100 * (1 - CV)` of the raw speed in consecutive two-second windows, clamped to 0..=100.
fn consistency(events: &[Event], seconds: f64) -> Option<f64> {
    let windows = (seconds / CONSISTENCY_WINDOW) as usize;
    if windows < MIN_CONSISTENCY_WINDOWS {
        return None;
    }
    let mut counts = vec![0.0; windows];
    for t in attempt_times(events) {
        if let Some(c) = counts.get_mut((t / CONSISTENCY_WINDOW) as usize) {
            *c += 1.0;
        }
    }
    variation(&counts).map(|cv| (100.0 * (1.0 - cv)).clamp(0.0, 100.0))
}

fn fatigue(events: &[Event], seconds: f64) -> (Option<f64>, Option<f64>) {
    if seconds < MIN_FATIGUE_SECONDS {
        return (None, None);
    }
    let third = seconds / 3.0;
    let part = |from: f64, to: f64| {
        let (mut n, mut ok) = (0.0, 0.0);
        for e in events.iter().filter(|e| e.kind.is_attempt()) {
            let t = e.t_us as f64 / 1e6;
            if t >= from && t < to {
                n += 1.0;
                ok += f64::from(u8::from(e.kind == EventKind::Correct));
            }
        }
        (n, ok)
    };
    let (n1, ok1) = part(0.0, third);
    let (n3, ok3) = part(seconds - third, seconds + 1.0);
    if n1 < 30.0 || n3 < 30.0 {
        return (None, None);
    }
    (Some((n3 / n1 - 1.0) * 100.0), Some(percent(ok3, n3) - percent(ok1, n1)))
}

/// Sampling interval for the result charts: one second, longer for very long sessions.
pub fn sample_interval(seconds: f64) -> f64 {
    (seconds / MAX_SAMPLES).ceil().max(1.0)
}

/// Speed and accuracy over time. Replays the events, so matched characters respect corrections.
pub fn series(engine: &Engine) -> Vec<Sample> {
    let seconds = engine.elapsed(std::time::Duration::MAX).as_secs_f64();
    let step = sample_interval(seconds);
    let count = (seconds / step).ceil() as usize;
    let events = engine.events();
    let mut out = Vec::with_capacity(count);
    let mut matched = vec![false; engine.target.len()];
    let (mut matched_n, mut next, mut attempts, mut ok) = (0usize, 0usize, 0usize, 0usize);
    let mut per_step: Vec<usize> = Vec::with_capacity(count);

    for i in 0..count {
        let end = ((i + 1) as f64 * step).min(seconds);
        let last = i + 1 == count;
        let (mut n, mut errors) = (0usize, 0u16);
        while let Some(e) = events.get(next).filter(|e| last || (e.t_us as f64) < end * 1e6) {
            match e.kind {
                EventKind::Backspace => {
                    // The cursor moved back to where the next event (or the session) continues.
                    let to = events.get(next + 1).map_or(engine.cursor(), |x| x.pos);
                    for m in matched.iter_mut().take(e.pos).skip(to) {
                        matched_n -= usize::from(std::mem::take(m));
                    }
                }
                EventKind::Correct => {
                    ok += 1;
                    if let Some(m) = matched.get_mut(e.pos) {
                        matched_n += usize::from(!std::mem::replace(m, true));
                    }
                }
                _ => errors = errors.saturating_add(1),
            }
            n += usize::from(e.kind.is_attempt());
            next += 1;
        }
        attempts += n;
        per_step.push(n);
        let span = (3.0 / step).ceil() as usize;
        let from = per_step.len().saturating_sub(span);
        let window_s = end - from as f64 * step;
        out.push(Sample {
            t: end as f32,
            wpm: wpm(matched_n as f64, end) as f32,
            raw: wpm(per_step[from..].iter().sum::<usize>() as f64, window_s) as f32,
            acc: percent(ok as f64, attempts as f64) as f32,
            errors,
        });
    }
    out
}

/// Counts intervals in 25 ms bins; the last bin collects everything slower.
pub fn interval_histogram(events: &[Event]) -> Vec<u32> {
    let mut bins = vec![0u32; 20];
    let last = bins.len() - 1;
    for ms in intervals(events) {
        bins[((ms / 25.0) as usize).min(last)] += 1;
    }
    bins
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::engine::{Engine, EngineOptions};
    use std::time::Duration;

    fn run(text: &str, keys: &str, step_ms: u64, limit_s: Option<u64>) -> Engine {
        let options =
            EngineOptions { time_limit: limit_s.map(Duration::from_secs), ..Default::default() };
        let mut e = Engine::new(text, options);
        let mut t = 0;
        for c in keys.chars() {
            let now = Duration::from_millis(t);
            if c == '<' {
                e.backspace(false, now)
            } else {
                e.input(&c.to_string(), None, now)
            }
            t += step_ms;
        }
        match limit_s {
            Some(s) => {
                e.tick(Duration::from_secs(s));
            }
            None => e.finish(Duration::from_millis(t)),
        }
        e
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    #[test]
    fn wpm_uses_five_characters_and_handles_zero_time() {
        close(wpm(500.0, 60.0), 100.0);
        close(wpm(500.0, 0.0), 0.0);
        close(wpm(500.0, -1.0), 0.0);
        close(wpm(500.0, f64::NAN), 0.0);
    }

    #[test]
    fn perfect_minute() {
        // 300 characters in 60 seconds is 60 WPM.
        let text = "abcd ".repeat(100);
        let m = compute(&run(&text, &text[..300], 200, Some(60)));
        close(m.wpm, 60.0);
        close(m.raw_wpm, 60.0);
        close(m.accuracy, 100.0);
        close(m.consistency.unwrap(), 100.0);
        close(m.mean_interval_ms.unwrap(), 200.0);
        close(m.burst_wpm.unwrap(), 60.0);
        close(m.fatigue_speed.unwrap(), 0.0);
    }

    #[test]
    fn errors_split_raw_and_effective_speed() {
        let m = compute(&run("abcdefghij", "abXdeXghi", 1000, Some(60)));
        assert_eq!((m.attempts, m.correct_attempts, m.matched), (9, 7, 7));
        close(m.raw_wpm, 9.0 / 5.0);
        close(m.wpm, 7.0 / 5.0);
        close(m.accuracy, 7.0 / 9.0 * 100.0);
        assert_eq!(m.uncorrected_errors, 2);
    }

    #[test]
    fn corrected_mistakes_still_cost_accuracy() {
        let m = compute(&run("abc", "aX<bc", 100, None));
        close(m.final_accuracy, 100.0);
        close(m.accuracy, 75.0);
        close(m.first_attempt_accuracy, 2.0 / 3.0 * 100.0);
        close(m.correction_rate, 100.0);
        close(m.uncorrected_rate, 0.0);
        assert_eq!((m.corrected_errors, m.backspaces), (1, 1));
    }

    #[test]
    fn omissions_extras_and_space_errors_are_separate() {
        let m = compute(&run("hello yes no", "he yesx no", 100, None));
        assert_eq!((m.omissions, m.extras), (3, 1));
        assert_eq!(m.space_errors, 2);
    }

    #[test]
    fn nothing_typed_gives_finite_zeroes() {
        let m = compute(&run("abc", "", 100, None));
        assert_eq!((m.wpm, m.accuracy, m.duration_s), (0.0, 0.0, 0.0));
        assert_eq!(m.consistency, None);
        assert!(series(&run("abc", "", 100, None)).is_empty());
    }

    #[test]
    fn zero_elapsed_time_gives_zero_speed() {
        let mut e = Engine::new("ab", EngineOptions::default());
        e.input("ab", None, Duration::from_secs(5));
        let m = compute(&e);
        close(m.wpm, 0.0);
        close(m.accuracy, 100.0);
    }

    #[test]
    fn all_wrong_is_zero_accuracy() {
        let m = compute(&run("aaaa", "bbbb", 100, None));
        close(m.accuracy, 0.0);
        close(m.wpm, 0.0);
        assert!(m.raw_wpm > 0.0);
    }

    #[test]
    fn idle_time_is_not_an_interval_but_lowers_speed() {
        let mut e = Engine::new("abc", EngineOptions::default());
        e.input("a", None, Duration::ZERO);
        e.input("b", None, Duration::from_millis(100));
        e.input("c", None, Duration::from_secs(60));
        let m = compute(&e);
        close(m.mean_interval_ms.unwrap(), 100.0);
        close(m.wpm, 0.6);
    }

    #[test]
    fn series_ends_at_the_final_score() {
        let text = "abcd ".repeat(20);
        for keys in ["abcX<d abXd abc", "ab abcd ab<<<cd abcd", "aXXXX<<<<bcd abcd"] {
            let e = run(&text, keys, 250, Some(7));
            let m = compute(&e);
            let last = *series(&e).last().unwrap();
            assert!((f64::from(last.wpm) - m.wpm).abs() < 0.01, "{keys}: {last:?} {}", m.wpm);
            assert!((f64::from(last.acc) - m.accuracy).abs() < 0.01);
        }
    }

    #[test]
    fn median_and_variation() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(variation(&[5.0]), None);
        assert_eq!(variation(&[5.0, 5.0]), Some(0.0));
    }
}

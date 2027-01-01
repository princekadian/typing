//! Confidence-aware weakness scoring. The formula is explained in `docs/ALGORITHMS.md`.

use serde::{Deserialize, Serialize};

use super::stats::{Aggregate, AggregateMap};

/// Weight of the typist's own average when a token has few observations.
const PRIOR: f64 = 12.0;
/// One-sided 90 % confidence.
const Z: f64 = 1.2816;
/// Score from which a token is called weak at sensitivity 1.
pub const WEAK_SCORE: f64 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeaknessParams {
    /// 0.5 flags only severe problems, 2.0 flags small ones.
    pub sensitivity: f64,
    /// Attempts needed before a token can be called weak.
    pub min_samples: u32,
    /// 0 judges recent typing only, 1 judges the whole history.
    pub history_weight: f64,
}

impl Default for WeaknessParams {
    fn default() -> Self {
        Self { sensitivity: 1.0, min_samples: 20, history_weight: 0.3 }
    }
}

/// The typist's averages over all tokens of one kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Baseline {
    pub error_rate: f64,
    pub correction_rate: f64,
    pub interval_ms: f64,
    pub variation: f64,
}

impl Baseline {
    pub fn of(map: &AggregateMap) -> Self {
        let (mut n, mut err, mut cor, mut timed, mut ms) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut var, mut var_n) = (0.0, 0.0);
        for a in map.values() {
            n += a.recent_attempts;
            err += a.recent_errors;
            cor += a.recent_corrections;
            timed += a.recent_timed;
            ms += a.recent_sum_ms;
            if let Some(v) = a.recent_variation() {
                var += v * a.recent_timed;
                var_n += a.recent_timed;
            }
        }
        let ratio = |a: f64, b: f64| if b > 0.0 { a / b } else { 0.0 };
        Self {
            error_rate: ratio(err, n),
            correction_rate: ratio(cor, n),
            interval_ms: ratio(ms, timed),
            variation: ratio(var, var_n),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Mistyped,
    Slow,
    OftenCorrected,
    Inconsistent,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mistyped => "often mistyped",
            Self::Slow => "slow",
            Self::OftenCorrected => "often corrected",
            Self::Inconsistent => "uneven timing",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    InsufficientData,
    Solid,
    Weak,
    /// Was weak over its lifetime and is solid now.
    Mastered,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Self::InsufficientData => "Not enough data",
            Self::Solid => "Solid",
            Self::Weak => "Needs improvement",
            Self::Mastered => "Mastered",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Assessment {
    pub token: String,
    /// 0 to 100, already scaled by confidence.
    pub score: f64,
    /// 0 to 1.
    pub confidence: f64,
    pub class: Class,
    pub reasons: Vec<Reason>,
    /// Blended recent and lifetime accuracy in percent, without the prior.
    pub accuracy: f64,
    pub interval_ms: Option<f64>,
    pub baseline_ms: f64,
    pub samples: u32,
    pub last_seen: i64,
}

/// Lower end of the Wilson interval for an observed rate.
pub fn wilson_lower(errors: f64, n: f64) -> f64 {
    if n <= 0.0 {
        return 0.0;
    }
    let p = (errors / n).clamp(0.0, 1.0);
    let z2 = Z * Z;
    let center = p + z2 / (2.0 * n);
    let margin = Z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    ((center - margin) / (1.0 + z2 / n)).max(0.0)
}

pub fn assess(token: &str, a: &Aggregate, base: &Baseline, p: &WeaknessParams) -> Assessment {
    let history = p.history_weight.clamp(0.0, 1.0);
    let blend = |recent: f64, life: f64| (1.0 - history) * recent + history * life;
    // Shrinking towards the personal average keeps one slip on a rare key from standing out.
    let rate = |bad: f64, n: f64, prior: f64| (bad + PRIOR * prior) / (n + PRIOR);

    let error = blend(
        rate(a.recent_errors, a.recent_attempts, base.error_rate),
        rate(a.errors(), a.attempts, base.error_rate),
    );
    let correction = blend(
        rate(a.recent_corrections, a.recent_attempts, base.correction_rate),
        rate(a.corrections, a.attempts, base.correction_rate),
    );
    let interval = match (a.recent_interval(), a.mean_interval()) {
        (Some(r), Some(l)) => Some(blend(r, l)),
        (r, l) => r.or(l),
    };
    let slowdown = match interval {
        Some(ms) if base.interval_ms > 0.0 => ms / base.interval_ms - 1.0,
        _ => 0.0,
    };
    let variation = a.recent_variation().unwrap_or(base.variation);
    let worsening = a.recent_errors / a.recent_attempts.max(1.0) - a.errors() / a.attempts.max(1.0);

    let min = f64::from(p.min_samples.max(1));
    let confidence = a.attempts / (a.attempts + min);
    let timing_confidence = a.timed / (a.timed + min);
    let unit = |v: f64| v.clamp(0.0, 1.0);
    let raw = 0.45 * unit(error / 0.15)
        + 0.25 * unit(slowdown / 0.8) * timing_confidence
        + 0.12 * unit(correction / 0.12)
        + 0.08 * unit((variation - base.variation) / 0.5) * timing_confidence
        + 0.10 * unit(worsening / 0.05);
    let score = (100.0 * raw * confidence * p.sensitivity).clamp(0.0, 100.0);

    let mut reasons = Vec::new();
    let sure_error = wilson_lower(a.recent_errors, a.recent_attempts);
    let enough = a.attempts >= min;
    if enough && sure_error > (base.error_rate / p.sensitivity).max(0.02) {
        reasons.push(Reason::Mistyped);
    }
    if slowdown > 0.25 / p.sensitivity && a.timed >= min / 2.0 {
        reasons.push(Reason::Slow);
    }
    let sure_correction = wilson_lower(a.recent_corrections, a.recent_attempts);
    if enough && sure_correction > (base.correction_rate * 1.5).max(0.04) {
        reasons.push(Reason::OftenCorrected);
    }
    if variation > base.variation * 1.4 + 0.05 && a.timed >= min {
        reasons.push(Reason::Inconsistent);
    }

    let life_error = a.errors() / a.attempts.max(1.0);
    let recent_error = a.recent_errors / a.recent_attempts.max(1.0);
    let class = if !enough {
        Class::InsufficientData
    } else if score >= WEAK_SCORE && !reasons.is_empty() {
        Class::Weak
    } else if life_error > 0.05 && recent_error < life_error * 0.5 {
        Class::Mastered
    } else {
        Class::Solid
    };

    Assessment {
        token: token.to_owned(),
        score,
        confidence,
        class,
        reasons,
        accuracy: blend(a.recent_accuracy(), a.accuracy()),
        interval_ms: interval,
        baseline_ms: base.interval_ms,
        samples: a.attempts as u32,
        last_seen: a.last_seen,
    }
}

/// Assesses every token, highest score first. Whitespace is left out.
pub fn rank(map: &AggregateMap, p: &WeaknessParams) -> Vec<Assessment> {
    let base = Baseline::of(map);
    let mut v: Vec<_> = map
        .iter()
        .filter(|(token, _)| !token.trim().is_empty())
        .map(|(token, a)| assess(token, a, &base, p))
        .collect();
    v.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.token.cmp(&b.token)));
    v
}

/// When the errors of a weak character sit mostly in one combination, returns that combination
/// and its share of the errors.
pub fn isolated_to(token: &str, bigrams: &AggregateMap, min_samples: u32) -> Option<(String, f64)> {
    let ending: Vec<_> =
        bigrams.iter().filter(|(b, _)| b.ends_with(token) && b.len() > token.len()).collect();
    let errors: f64 = ending.iter().map(|(_, a)| a.errors()).sum();
    let attempts: f64 = ending.iter().map(|(_, a)| a.attempts).sum();
    let (name, worst) = ending
        .iter()
        .max_by(|a, b| a.1.errors().total_cmp(&b.1.errors()).then_with(|| b.0.cmp(a.0)))?;
    if errors < 5.0 || worst.attempts < f64::from(min_samples) / 2.0 || ending.len() < 2 {
        return None;
    }
    let share = worst.errors() / errors;
    let other_rate = (errors - worst.errors()) / (attempts - worst.attempts).max(1.0);
    let rate = worst.errors() / worst.attempts;
    (share >= 0.5 && rate > 2.0 * other_rate).then(|| ((*name).clone(), share))
}

#[cfg(test)]
mod tests {
    use super::super::stats::Delta;
    use super::*;

    fn agg(attempts: u32, errors: u32, ms: u16) -> Aggregate {
        let mut a = Aggregate::default();
        a.apply(
            &Delta {
                opportunities: attempts,
                attempts,
                correct: attempts - errors,
                corrections: errors / 2,
                intervals: vec![ms; (attempts - errors) as usize],
                ..Default::default()
            },
            1,
        );
        a
    }

    fn map(entries: &[(&str, Aggregate)]) -> AggregateMap {
        let mut m: AggregateMap =
            "abcdefgh".chars().map(|c| (c.to_string(), agg(300, 6, 120))).collect();
        m.extend(entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
        m
    }

    fn get(m: &AggregateMap, token: &str) -> Assessment {
        rank(m, &WeaknessParams::default()).into_iter().find(|a| a.token == token).unwrap()
    }

    #[test]
    fn a_frequently_mistyped_key_is_weak() {
        let m = map(&[("p", agg(200, 24, 130))]);
        let p = get(&m, "p");
        assert_eq!(p.class, Class::Weak);
        assert!(p.reasons.contains(&Reason::Mistyped));
        assert_eq!(rank(&m, &WeaknessParams::default())[0].token, "p");
    }

    #[test]
    fn a_slow_but_accurate_key_is_reported_as_slow_only() {
        let p = get(&map(&[("p", agg(200, 1, 260))]), "p");
        assert_eq!(p.reasons, [Reason::Slow]);
        assert_eq!(p.class, Class::Weak);
    }

    #[test]
    fn one_slip_on_a_rare_key_is_not_a_weakness() {
        for n in [1, 2, 5] {
            let z = get(&map(&[("z", agg(n, 1, 200))]), "z");
            assert_eq!(z.class, Class::InsufficientData);
            assert!(z.reasons.is_empty(), "{n}: {:?}", z.reasons);
            assert!(z.score < WEAK_SCORE);
        }
    }

    #[test]
    fn confidence_grows_with_samples() {
        let few = get(&map(&[("p", agg(25, 5, 130))]), "p");
        let many = get(&map(&[("p", agg(250, 50, 130))]), "p");
        assert!(many.confidence > few.confidence && many.score > few.score);
    }

    #[test]
    fn sensitivity_changes_the_threshold() {
        let m = map(&[("p", agg(200, 9, 150))]);
        let score = |s| {
            let params = WeaknessParams { sensitivity: s, ..Default::default() };
            rank(&m, &params).into_iter().find(|a| a.token == "p").unwrap().score
        };
        assert!(score(2.0) > score(1.0) && score(1.0) > score(0.5));
    }

    #[test]
    fn improvement_turns_weak_into_mastered() {
        let mut a = agg(300, 60, 150);
        for i in 2..12 {
            a.apply(
                &Delta {
                    attempts: 100,
                    correct: 99,
                    intervals: vec![120; 99],
                    ..Default::default()
                },
                i,
            );
        }
        assert_eq!(get(&map(&[("p", a)]), "p").class, Class::Mastered);
    }

    #[test]
    fn scores_are_finite_for_empty_data() {
        let a =
            assess("x", &Aggregate::default(), &Baseline::default(), &WeaknessParams::default());
        assert!(a.score.is_finite() && a.class == Class::InsufficientData);
        assert!(rank(&AggregateMap::new(), &WeaknessParams::default()).is_empty());
    }

    #[test]
    fn errors_can_be_isolated_to_one_combination() {
        let m: AggregateMap =
            [("io", agg(100, 20, 120)), ("to", agg(200, 2, 120)), ("no", agg(200, 2, 120))]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect();
        let (name, share) = isolated_to("o", &m, 20).unwrap();
        assert_eq!(name, "io");
        assert!(share > 0.8);
        assert_eq!(isolated_to("x", &m, 20), None);
    }

    #[test]
    fn wilson_bound_is_below_the_rate() {
        assert!(wilson_lower(1.0, 2.0) < 0.5);
        assert!(wilson_lower(50.0, 1000.0) > 0.03);
        assert_eq!(wilson_lower(0.0, 0.0), 0.0);
    }
}

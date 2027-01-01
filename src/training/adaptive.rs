//! Chooses what to practise and how hard it should be, from recorded history only.

use crate::analytics::stats::{TokenKind, Totals};
use crate::analytics::weakness::{self, Assessment, Class, WeaknessParams};
use crate::keyboard::Keyboard;
use crate::session::{Content, Limit, Mode, Summary, TestConfig};
use crate::training::generator::{Focus, Mix, Targets};

/// Each of this many recent adaptive sessions that used a token lowers its priority.
const COOLDOWN_SESSIONS: usize = 3;
const COOLDOWN: f64 = 0.65;
/// Mastered material returns after this many days.
const REVIEW_DAYS: i64 = 4;
const SESSIONS_TO_ADVANCE: usize = 4;
const SESSIONS_TO_EASE: usize = 2;

/// The assessed tokens of a profile, strongest weakness first.
#[derive(Clone, Debug, Default)]
pub struct Ranking {
    pub chars: Vec<Assessment>,
    pub bigrams: Vec<Assessment>,
    pub trigrams: Vec<Assessment>,
}

impl Ranking {
    pub fn new(totals: &Totals, p: &WeaknessParams) -> Self {
        Self {
            chars: weakness::rank(totals.map(TokenKind::Char), p),
            bigrams: weakness::rank(totals.map(TokenKind::Bigram), p),
            trigrams: weakness::rank(totals.map(TokenKind::Trigram), p),
        }
    }

    pub fn weak_chars(&self) -> impl Iterator<Item = &Assessment> {
        self.chars.iter().filter(|a| a.class == Class::Weak)
    }

    pub fn weak_combinations(&self) -> impl Iterator<Item = &Assessment> {
        self.bigrams.iter().chain(&self.trigrams).filter(|a| a.class == Class::Weak)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub targets: Targets,
    /// Tokens of `targets.weak`, stored with the session.
    pub tokens: Vec<String>,
    /// False when there is not enough data and the selection only explores.
    pub evidence: bool,
}

/// Which kinds of token a selection may contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Keys,
    Combinations,
}

pub fn select(
    ranking: &Ranking,
    recent: &[Summary],
    keyboard: &Keyboard,
    mix: Mix,
    scope: Scope,
    now: i64,
) -> Selection {
    let recent: Vec<&Summary> =
        recent.iter().filter(|s| s.config.mode == Mode::Adaptive).take(COOLDOWN_SESSIONS).collect();
    let priority = |a: &Assessment| {
        let used = recent.iter().filter(|s| s.targets.contains(&a.token)).count();
        a.score * COOLDOWN.powi(used as i32)
    };

    let mut weak: Vec<Focus> = Vec::new();
    for (list, limit, allowed) in [
        (&ranking.chars, 4, scope != Scope::Combinations),
        (&ranking.bigrams, 4, scope != Scope::Keys),
        (&ranking.trigrams, 2, scope != Scope::Keys),
    ] {
        if !allowed {
            continue;
        }
        let mut found: Vec<Focus> = list
            .iter()
            .filter(|a| a.class == Class::Weak)
            .map(|a| Focus { token: a.token.clone(), weight: priority(a) })
            .collect();
        found.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        found.truncate(limit);
        weak.extend(found);
    }

    let evidence = !weak.is_empty();
    if !evidence {
        // Nothing is clearly weak. Practise letters that lack observations, rarest first.
        let seen = |c: char| {
            ranking.chars.iter().find(|a| a.token == c.to_string()).map_or(0, |a| a.samples)
        };
        let mut letters: Vec<(u32, char)> = keyboard
            .keys
            .iter()
            .filter(|k| k.base.is_ascii_lowercase())
            .map(|k| (seen(k.base), k.base))
            .collect();
        letters.sort_unstable();
        weak = letters
            .into_iter()
            .take(4)
            .map(|(_, c)| Focus { token: c.to_string(), weight: 1.0 })
            .collect();
    }

    // Mastered tokens that are due for review, then ordinary ones that were not seen lately.
    let tokens: Vec<String> = weak.iter().map(|f| f.token.clone()).collect();
    let mut review: Vec<&Assessment> = ranking
        .chars
        .iter()
        .chain(&ranking.bigrams)
        .filter(|a| matches!(a.class, Class::Mastered | Class::Solid) && !tokens.contains(&a.token))
        .collect();
    let due =
        |a: &Assessment| a.class == Class::Mastered && now - a.last_seen > REVIEW_DAYS * 86_400;
    review.sort_by(|a, b| {
        due(b).cmp(&due(a)).then(b.score.total_cmp(&a.score)).then_with(|| a.token.cmp(&b.token))
    });
    let consolidate = review
        .into_iter()
        .take(10)
        .map(|a| Focus { token: a.token.clone(), weight: if due(a) { 2.0 } else { 1.0 } })
        .collect();

    Selection { targets: Targets { weak, consolidate, mix }, tokens, evidence }
}

/// Accuracy an adaptive session should reach before the level rises.
pub fn required_accuracy(target: f64, level: u8) -> f64 {
    (target + (f64::from(level) - 5.0) * 0.2).clamp(85.0, 99.5)
}

/// Next difficulty level. Moves one step at a time, and only on sustained results, so a single
/// fast or sloppy session changes nothing. `sessions` is newest first.
pub fn next_level(sessions: &[Summary], target_accuracy: f64, starting: u8) -> u8 {
    let graded: Vec<&Summary> = sessions
        .iter()
        .filter(|s| s.config.mode == Mode::Adaptive && s.completed && s.duration_s >= 20.0)
        .take(SESSIONS_TO_ADVANCE)
        .collect();
    let Some(latest) = graded.first() else { return starting.clamp(1, 10) };
    let level = latest.config.difficulty.clamp(1, 10);
    let same: Vec<f64> = graded
        .iter()
        .take_while(|s| s.config.difficulty == latest.config.difficulty)
        .map(|s| s.accuracy)
        .collect();
    let required = required_accuracy(target_accuracy, level);
    if same.len() >= SESSIONS_TO_ADVANCE && same.iter().all(|a| *a >= required) {
        return (level + 1).min(10);
    }
    if same.len() >= SESSIONS_TO_EASE
        && same.iter().take(SESSIONS_TO_EASE).all(|a| *a < required - 4.0)
    {
        return level.saturating_sub(1).max(1);
    }
    level
}

/// A first level that fits the typist's speed, so experts do not start with elementary words.
pub fn starting_level(wpm: f64) -> u8 {
    match wpm {
        w if w >= 120.0 => 7,
        w if w >= 90.0 => 6,
        w if w >= 65.0 => 4,
        w if w >= 40.0 => 3,
        _ => 1,
    }
}

/// The session for a level: harder levels add capitals, punctuation, numbers, symbols and time.
pub fn config_for(
    level: u8,
    language: crate::content::Language,
    target_accuracy: f64,
) -> TestConfig {
    TestConfig {
        mode: Mode::Adaptive,
        content: Content::Weak,
        limit: Limit::Seconds(if level >= 6 { 90 } else { 60 }),
        capitals: level >= 4,
        punctuation: level >= 5,
        numbers: level >= 7,
        symbols: level >= 9,
        language,
        difficulty: level,
        min_accuracy: required_accuracy(target_accuracy, level) as u8,
        ..Default::default()
    }
}

/// Words per minute over recent ranked sessions, newest first.
pub fn recent_wpm(sessions: &[Summary], n: usize) -> Option<f64> {
    let v: Vec<f64> = sessions.iter().filter(|s| s.ranked).take(n).map(|s| s.wpm).collect();
    crate::core::metrics::mean(&v)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::analytics::stats::tests::qwerty;
    use crate::analytics::stats::{Delta, SessionStats};
    use crate::content::Language;

    pub(crate) fn summary(mode: Mode, accuracy: f64, difficulty: u8) -> Summary {
        Summary {
            id: 1,
            started_at: 0,
            config: TestConfig { mode, difficulty, ..Default::default() },
            layout: "QWERTY".into(),
            targets: vec![],
            completed: true,
            ranked: true,
            wpm: 70.0,
            raw_wpm: 72.0,
            accuracy,
            consistency: Some(80.0),
            duration_s: 60.0,
            attempts: 350,
            errors: 5,
            backspaces: 3,
        }
    }

    fn delta(attempts: u32, errors: u32, ms: u16) -> Delta {
        Delta {
            opportunities: attempts,
            attempts,
            correct: attempts - errors,
            intervals: vec![ms; (attempts - errors) as usize],
            ..Default::default()
        }
    }

    fn ranking(extra: &[(&str, Delta)], at: i64) -> Ranking {
        let mut s = SessionStats::default();
        for c in 'a'..='z' {
            s.chars.insert(c.into(), delta(200, 2, 120));
        }
        for b in ["th", "he", "in", "er"] {
            s.bigrams.insert(b.into(), delta(200, 2, 120));
        }
        for (k, d) in extra {
            let map = if k.len() == 1 { &mut s.chars } else { &mut s.bigrams };
            map.insert((*k).into(), d.clone());
        }
        let mut t = Totals::default();
        t.apply(&s, at);
        Ranking::new(&t, &WeaknessParams::default())
    }

    #[test]
    fn weak_tokens_are_targeted() {
        let r = ranking(&[("p", delta(200, 40, 150)), ("io", delta(200, 50, 200))], 0);
        let s = select(&r, &[], &qwerty(), Mix::BALANCED, Scope::All, 0);
        assert!(s.evidence);
        assert_eq!(s.tokens, ["p", "io"]);
        let s = select(&r, &[], &qwerty(), Mix::BALANCED, Scope::Keys, 0);
        assert_eq!(s.tokens, ["p"]);
        assert!(s.targets.consolidate.iter().all(|f| f.token != "p"));
    }

    #[test]
    fn recently_drilled_tokens_step_back() {
        let r = ranking(&[("p", delta(200, 40, 150)), ("x", delta(200, 34, 150))], 0);
        let mut last = summary(Mode::Adaptive, 97.0, 3);
        last.targets = vec!["p".into()];
        let s = select(&r, &[last], &qwerty(), Mix::BALANCED, Scope::Keys, 0);
        assert_eq!(s.tokens, ["x", "p"]);
    }

    #[test]
    fn without_data_the_selection_explores() {
        let r = Ranking::default();
        let s = select(&r, &[], &qwerty(), Mix::BALANCED, Scope::All, 0);
        assert!(!s.evidence);
        assert_eq!(s.tokens.len(), 4);
    }

    #[test]
    fn mastered_tokens_come_back() {
        let mut t = Totals::default();
        let session = |d: Delta| {
            let mut s = SessionStats::default();
            for c in 'a'..='n' {
                s.chars.insert(c.into(), delta(200, 2, 120));
            }
            s.chars.insert("p".into(), d);
            s
        };
        t.apply(&session(delta(300, 80, 150)), 0);
        for i in 1..8 {
            t.apply(&session(delta(150, 1, 120)), i);
        }
        let r = Ranking::new(&t, &WeaknessParams::default());
        assert_eq!(r.chars.iter().find(|a| a.token == "p").unwrap().class, Class::Mastered);
        let s = select(&r, &[], &qwerty(), Mix::BALANCED, Scope::All, 10 * 86_400);
        assert_eq!(s.targets.consolidate[0].token, "p");
    }

    #[test]
    fn level_needs_sustained_accuracy() {
        let good = summary(Mode::Adaptive, 99.0, 3);
        let bad = summary(Mode::Adaptive, 88.0, 3);
        assert_eq!(next_level(&[], 97.0, 4), 4);
        assert_eq!(next_level(&vec![good.clone(); 3], 97.0, 1), 3);
        assert_eq!(next_level(&vec![good.clone(); 4], 97.0, 1), 4);
        assert_eq!(
            next_level(&[good.clone(), bad.clone(), good.clone(), good.clone()], 97.0, 1),
            3
        );
        assert_eq!(next_level(&[bad.clone(), good], 97.0, 1), 3);
        assert_eq!(next_level(&[bad.clone(), bad], 97.0, 1), 2);
    }

    #[test]
    fn levels_add_difficulty() {
        let easy = config_for(1, Language::English, 97.0);
        let hard = config_for(10, Language::English, 97.0);
        assert!(!easy.punctuation && hard.punctuation && hard.symbols && hard.numbers);
        assert!(hard.min_accuracy > easy.min_accuracy);
        assert!(starting_level(130.0) > starting_level(45.0));
    }
}

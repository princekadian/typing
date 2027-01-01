//! Classifies mistakes by aligning what was typed with what was due.
//!
//! The same wrong text can have several explanations. The alignment picks the cheapest one, and
//! the interface presents the result as a likely pattern, not as the typist's intent.

use std::collections::BTreeMap;

use crate::core::engine::{Engine, EventKind};
use crate::keyboard::Keyboard;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pattern {
    AdjacentKey,
    Transposition,
    MissingCharacter,
    ExtraCharacter,
    RepeatedCharacter,
    Capitalization,
    ShiftError,
    Punctuation,
    NumberRow,
    PrematureSpace,
    MissingSpace,
    OtherSubstitution,
}

impl Pattern {
    pub const ALL: [Self; 12] = [
        Self::AdjacentKey,
        Self::Transposition,
        Self::MissingCharacter,
        Self::ExtraCharacter,
        Self::RepeatedCharacter,
        Self::Capitalization,
        Self::ShiftError,
        Self::Punctuation,
        Self::NumberRow,
        Self::PrematureSpace,
        Self::MissingSpace,
        Self::OtherSubstitution,
    ];

    /// Stable name used in the database.
    pub fn id(self) -> &'static str {
        match self {
            Self::AdjacentKey => "adjacent",
            Self::Transposition => "transposition",
            Self::MissingCharacter => "missing",
            Self::ExtraCharacter => "extra",
            Self::RepeatedCharacter => "repeated",
            Self::Capitalization => "capitalization",
            Self::ShiftError => "shift",
            Self::Punctuation => "punctuation",
            Self::NumberRow => "number_row",
            Self::PrematureSpace => "premature_space",
            Self::MissingSpace => "missing_space",
            Self::OtherSubstitution => "other",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AdjacentKey => "Neighbouring key",
            Self::Transposition => "Swapped letters",
            Self::MissingCharacter => "Missing character",
            Self::ExtraCharacter => "Extra character",
            Self::RepeatedCharacter => "Repeated character",
            Self::Capitalization => "Wrong capitalization",
            Self::ShiftError => "Shift on a symbol",
            Self::Punctuation => "Punctuation",
            Self::NumberRow => "Number row",
            Self::PrematureSpace => "Space too early",
            Self::MissingSpace => "Space missed",
            Self::OtherSubstitution => "Other substitution",
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Self::AdjacentKey => "Slow down slightly and return to the home row between reaches.",
            Self::Transposition => {
                "Practise the affected pairs at a steady pace; the hands are out of step."
            }
            Self::MissingCharacter => "Press each key fully. A controlled pace session helps.",
            Self::ExtraCharacter => {
                "Lift cleanly between keys. Strict mode gives immediate feedback."
            }
            Self::RepeatedCharacter => {
                "Shorten each key press, or raise the key repeat delay in your system."
            }
            Self::Capitalization => "Use the Shift key on the hand opposite the letter.",
            Self::ShiftError => "Practise symbols with the opposite Shift key.",
            Self::Punctuation => "Add a session with punctuation enabled.",
            Self::NumberRow => "Practise the number row without looking down.",
            Self::PrematureSpace => {
                "Finish the word before the thumb moves. Try accuracy training."
            }
            Self::MissingSpace => "Keep the thumb resting near the space bar.",
            Self::OtherSubstitution => "Practise the characters listed in the confusion table.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Match {
        target: usize,
        typed: usize,
    },
    Substitute {
        target: usize,
        typed: usize,
    },
    /// A due character that was not typed.
    Missing {
        target: usize,
    },
    /// A typed character that was not due.
    Extra {
        typed: usize,
    },
    /// Two neighbours typed in reverse order. Holds the index of the first.
    Swap {
        target: usize,
        typed: usize,
    },
}

/// Optimal string alignment of `typed` against a prefix of `target`.
///
/// The end of the target is free, because a typist usually notices a mistake mid-word. Among
/// equally cheap prefixes, the one closest in length to `typed` wins.
pub fn align<T: PartialEq>(target: &[T], typed: &[T]) -> Vec<Edit> {
    let (n, m) = (target.len(), typed.len());
    let w = m + 1;
    let mut cost = vec![0u32; (n + 1) * w];
    for i in 0..=n {
        for j in 0..=m {
            cost[i * w + j] = match (i, j) {
                (0, j) => j as u32,
                (i, 0) => i as u32,
                _ => {
                    let same = u32::from(target[i - 1] != typed[j - 1]);
                    let mut best = (cost[(i - 1) * w + j - 1] + same)
                        .min(cost[(i - 1) * w + j] + 1)
                        .min(cost[i * w + j - 1] + 1);
                    if swapped(target, typed, i, j) {
                        best = best.min(cost[(i - 2) * w + j - 2] + 1);
                    }
                    best
                }
            };
        }
    }

    let mut i = (0..=n).min_by_key(|&i| (cost[i * w + m], i.abs_diff(m))).unwrap_or(0);
    let mut j = m;
    let mut edits = Vec::with_capacity(n.max(m));
    while i > 0 || j > 0 {
        let here = cost[i * w + j];
        if i > 0 && j > 0 && target[i - 1] == typed[j - 1] && here == cost[(i - 1) * w + j - 1] {
            (i, j) = (i - 1, j - 1);
            edits.push(Edit::Match { target: i, typed: j });
        } else if swapped(target, typed, i, j) && here == cost[(i - 2) * w + j - 2] + 1 {
            (i, j) = (i - 2, j - 2);
            edits.push(Edit::Swap { target: i, typed: j });
        } else if i > 0 && j > 0 && here == cost[(i - 1) * w + j - 1] + 1 {
            (i, j) = (i - 1, j - 1);
            edits.push(Edit::Substitute { target: i, typed: j });
        } else if i > 0 && here == cost[(i - 1) * w + j] + 1 {
            i -= 1;
            edits.push(Edit::Missing { target: i });
        } else {
            j -= 1;
            edits.push(Edit::Extra { typed: j });
        }
    }
    edits.reverse();
    edits
}

fn swapped<T: PartialEq>(target: &[T], typed: &[T], i: usize, j: usize) -> bool {
    i > 1
        && j > 1
        && target[i - 1] != target[i - 2]
        && target[i - 1] == typed[j - 2]
        && target[i - 2] == typed[j - 1]
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Classified {
    pub patterns: BTreeMap<Pattern, u32>,
    /// (expected, typed) for aligned substitutions only.
    pub confusions: BTreeMap<(String, String), u32>,
}

impl Classified {
    fn add(&mut self, p: Pattern) {
        *self.patterns.entry(p).or_default() += 1;
    }
}

/// An uninterrupted stretch of typing inside one word.
#[derive(Default)]
struct Run<'a> {
    start: usize,
    typed: Vec<&'a str>,
    wrong: bool,
    /// Position of the space that extra characters were typed in front of.
    end: Option<usize>,
}

/// Splits the session into uninterrupted runs inside one word and aligns each run that has an
/// error. Backspaces, word boundaries and repeated attempts at one position end a run.
pub fn classify(engine: &Engine, keyboard: &Keyboard) -> Classified {
    let mut out = Classified::default();
    let target = &engine.target;
    let mut run = Run::default();
    let mut last: Option<(usize, EventKind)> = None;

    for e in engine.events() {
        let contiguous =
            last.is_some_and(|(pos, kind)| e.pos == pos + usize::from(kind != EventKind::Extra));
        if !contiguous {
            flush(&mut out, engine, keyboard, &mut run);
        }
        last = None;
        match e.kind {
            EventKind::Backspace => continue,
            EventKind::Skip => {
                let word_end = (e.pos..target.len()).find(|&i| target.is_space(i));
                // After a dropped letter the space arrives one position early. That is one
                // mistake, not two.
                let reached = flush(&mut out, engine, keyboard, &mut run);
                if reached.is_none() || reached != Some(word_end.unwrap_or(target.len())) {
                    out.add(Pattern::PrematureSpace);
                }
                continue;
            }
            EventKind::Correct if target.is_space(e.pos) => {
                flush(&mut out, engine, keyboard, &mut run);
                continue;
            }
            EventKind::Extra => run.end = Some(e.pos),
            _ => {}
        }
        if run.typed.is_empty() {
            run.start = e.pos;
        }
        run.typed.push(e.typed.as_deref().unwrap_or_else(|| target.get(e.pos)));
        run.wrong |= e.kind != EventKind::Correct;
        if e.kind == EventKind::Wrong && target.is_space(e.pos) {
            flush(&mut out, engine, keyboard, &mut run);
        } else {
            last = Some((e.pos, e.kind));
        }
    }
    flush(&mut out, engine, keyboard, &mut run);
    out
}

/// Classifies and clears a run. Returns the target position the alignment reached.
fn flush(
    out: &mut Classified,
    engine: &Engine,
    keyboard: &Keyboard,
    run: &mut Run<'_>,
) -> Option<usize> {
    let Run { start, typed, wrong, end } = std::mem::take(run);
    if !wrong {
        return None;
    }
    // Look a little past the run, but not into the next word.
    let mut due: Vec<&str> = Vec::new();
    for i in start..end.unwrap_or(engine.target.len()).min(start + typed.len() + 2) {
        due.push(engine.target.get(i));
        if engine.target.is_space(i) {
            break;
        }
    }

    let mut reached = start;
    for edit in align(&due, &typed) {
        match edit {
            Edit::Match { target, .. } => reached = start + target + 1,
            Edit::Swap { target, .. } => {
                reached = start + target + 2;
                out.add(Pattern::Transposition);
            }
            Edit::Missing { target } => {
                reached = start + target + 1;
                out.add(if due[target].trim().is_empty() {
                    Pattern::MissingSpace
                } else {
                    Pattern::MissingCharacter
                });
            }
            Edit::Extra { typed: j } => out.add(if typed[j].trim().is_empty() {
                Pattern::PrematureSpace
            } else if typed.get(j + 1) == Some(&typed[j]) || (j > 0 && typed[j - 1] == typed[j]) {
                Pattern::RepeatedCharacter
            } else {
                Pattern::ExtraCharacter
            }),
            Edit::Substitute { target, typed: j } => {
                reached = start + target + 1;
                out.add(substitution(due[target], typed[j], keyboard));
                *out.confusions.entry((due[target].into(), typed[j].into())).or_default() += 1;
            }
        }
    }
    Some(reached)
}

fn single(s: &str) -> Option<char> {
    let mut chars = s.chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn substitution(expected: &str, typed: &str, keyboard: &Keyboard) -> Pattern {
    if typed.trim().is_empty() {
        return Pattern::PrematureSpace;
    }
    if expected.trim().is_empty() {
        return Pattern::MissingSpace;
    }
    if expected != typed && expected.to_lowercase() == typed.to_lowercase() {
        return Pattern::Capitalization;
    }
    let (Some(e), Some(t)) = (single(expected), single(typed)) else {
        return Pattern::OtherSubstitution;
    };
    let same_key = matches!((keyboard.find(e), keyboard.find(t)), (Some(a), Some(b)) if a.0 == b.0);
    if same_key {
        Pattern::ShiftError
    } else if e.is_ascii_digit() {
        Pattern::NumberRow
    } else if !e.is_alphanumeric() {
        Pattern::Punctuation
    } else if keyboard.adjacent(e, t) {
        Pattern::AdjacentKey
    } else {
        Pattern::OtherSubstitution
    }
}

#[cfg(test)]
mod tests {
    use super::super::stats::tests::{qwerty, typed};
    use super::*;
    use crate::core::engine::{EngineOptions, ExtraMode};

    fn patterns(text: &str, keys: &str) -> Vec<(Pattern, u32)> {
        classify(&typed(text, keys, EngineOptions::default()), &qwerty())
            .patterns
            .into_iter()
            .collect()
    }

    #[test]
    fn alignment_finds_each_edit() {
        let a = |t: &str, s: &str| {
            let (t, s): (Vec<char>, Vec<char>) = (t.chars().collect(), s.chars().collect());
            align(&t, &s)
                .into_iter()
                .filter(|e| !matches!(e, Edit::Match { .. }))
                .collect::<Vec<_>>()
        };
        assert_eq!(a("hello", "hello"), []);
        assert_eq!(a("hello", "ehllo"), [Edit::Swap { target: 0, typed: 0 }]);
        assert_eq!(a("letter", "leter").len(), 1);
        assert!(matches!(a("letter", "leter")[0], Edit::Missing { .. }));
        assert!(matches!(a("cat ", "caat")[0], Edit::Extra { .. }));
        assert_eq!(a("", "ab").len(), 2);
        assert_eq!(a("ab", ""), []);
    }

    #[test]
    fn common_mistakes() {
        assert_eq!(patterns("open it", "ipen it"), [(Pattern::AdjacentKey, 1)]);
        assert_eq!(patterns("their", "thier"), [(Pattern::Transposition, 1)]);
        assert_eq!(patterns("The", "the"), [(Pattern::Capitalization, 1)]);
        assert_eq!(patterns("a!", "a1"), [(Pattern::ShiftError, 1)]);
        assert_eq!(patterns("x 15", "x 16"), [(Pattern::NumberRow, 1)]);
        assert_eq!(patterns("hello you", "hel you"), [(Pattern::PrematureSpace, 1)]);
        assert_eq!(patterns("so it", "soo it"), [(Pattern::RepeatedCharacter, 1)]);
    }

    #[test]
    fn a_missing_letter_is_one_error_not_a_cascade() {
        let e = typed("wonderful day", "woderful day", EngineOptions::default());
        let c = classify(&e, &qwerty());
        assert_eq!(c.patterns.get(&Pattern::MissingCharacter), Some(&1));
        assert_eq!(c.patterns.len(), 1, "{:?}", c.patterns);
        assert!(c.confusions.is_empty(), "{:?}", c.confusions);
    }

    #[test]
    fn corrected_errors_are_seen() {
        let e = typed("ports", "pirt<<<orts", EngineOptions::default());
        let c = classify(&e, &qwerty());
        assert_eq!(c.confusions.get(&("o".into(), "i".into())), Some(&1));
    }

    #[test]
    fn strict_mode_counts_each_attempt() {
        let options = EngineOptions { stop_on_error: true, ..Default::default() };
        let c = classify(&typed("ab", "sadb", options), &qwerty());
        assert_eq!(c.confusions.get(&("a".into(), "s".into())), Some(&1));
        assert_eq!(c.confusions.get(&("b".into(), "d".into())), Some(&1));
    }

    #[test]
    fn missed_space() {
        let options = EngineOptions { extras: ExtraMode::Substitute, ..Default::default() };
        let c = classify(&typed("a bc", "abbc", options), &qwerty());
        assert!(c.patterns.contains_key(&Pattern::MissingSpace), "{:?}", c.patterns);
    }

    #[test]
    fn ids_round_trip() {
        for p in Pattern::ALL {
            assert_eq!(Pattern::from_id(p.id()), Some(p));
        }
    }
}

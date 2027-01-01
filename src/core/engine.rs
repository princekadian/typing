//! The typing state machine.
//!
//! Callers pass the current monotonic time into every method, so tests can drive the engine with
//! a fake clock. Positions count grapheme clusters, never bytes or `char`s.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Extra characters stored per word gap. Further ones are ignored so a stuck key cannot grow memory.
const MAX_EXTRAS: usize = 12;

/// Text to type, split into grapheme clusters and normalized to NFC.
#[derive(Clone, Debug)]
pub struct Target {
    text: String,
    /// Byte offset of each grapheme, plus the total length at the end.
    starts: Vec<usize>,
}

impl Target {
    pub fn new(text: &str) -> Self {
        let mut target = Self { text: String::new(), starts: vec![0] };
        target.push_str(text);
        target
    }

    pub fn push_str(&mut self, text: &str) {
        let base = self.text.len();
        self.text.extend(text.nfc());
        let ends: Vec<usize> =
            self.text[base..].grapheme_indices(true).map(|(i, g)| base + i + g.len()).collect();
        self.starts.extend(ends);
    }

    pub fn len(&self) -> usize {
        self.starts.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The grapheme at `i`, or an empty string past the end.
    pub fn get(&self, i: usize) -> &str {
        match (self.starts.get(i), self.starts.get(i + 1)) {
            (Some(&a), Some(&b)) => &self.text[a..b],
            _ => "",
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text of graphemes `from..to`, clamped to the target.
    pub fn slice(&self, from: usize, to: usize) -> &str {
        let to = to.min(self.len());
        let from = from.min(to);
        &self.text[self.starts[from]..self.starts[to]]
    }

    pub fn is_space(&self, i: usize) -> bool {
        is_space(self.get(i))
    }
}

pub fn is_space(g: &str) -> bool {
    !g.is_empty() && g.chars().all(char::is_whitespace)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellState {
    #[default]
    Untyped,
    Correct,
    Incorrect,
    /// Correct now, but at least one attempt at this position was wrong.
    Corrected,
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub state: CellState,
    pub attempted: bool,
    pub had_error: bool,
    /// Skipped by pressing space in the middle of a word.
    pub omitted: bool,
    /// Characters typed before this cell that the target does not contain.
    pub extras: Vec<Box<str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Correct,
    Wrong,
    /// A character typed where the target has whitespace.
    Extra,
    /// Space pressed inside a word; the rest of the word was skipped.
    Skip,
    Backspace,
}

impl EventKind {
    /// Printable attempts count towards raw speed and accuracy. Backspace does not.
    pub fn is_attempt(self) -> bool {
        self != Self::Backspace
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    /// Active time (pauses removed) since the first input, in microseconds.
    pub t_us: u64,
    pub pos: usize,
    pub kind: EventKind,
    /// What was typed. `None` when it equals the target or for a backspace.
    pub typed: Option<Box<str>>,
    /// Physical key name, when the platform reports it.
    pub key: Option<&'static str>,
    /// First attempt at this position.
    pub first: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraMode {
    /// Keep extra characters beside the word, so the next word stays aligned.
    #[default]
    Insert,
    /// Count them as a wrong space and move on.
    Substitute,
}

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub allow_backspace: bool,
    pub allow_navigation: bool,
    pub stop_on_error: bool,
    pub extras: ExtraMode,
    pub space_skips_word: bool,
    pub time_limit: Option<Duration>,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            allow_backspace: true,
            allow_navigation: false,
            stop_on_error: false,
            extras: ExtraMode::Insert,
            space_skips_word: true,
            time_limit: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Running,
    Paused,
    Finished,
    Cancelled,
}

#[derive(Clone, Debug)]
enum Action {
    Typed { at: usize, state: CellState },
    Extra { at: usize, text: Box<str> },
    Skip { from: usize, to: usize },
}

/// Running totals, kept up to date so the live display never rescans the session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub attempts: usize,
    pub correct_attempts: usize,
    /// Cells currently matching the target.
    pub matched: usize,
    pub backspaces: usize,
    pub streak: usize,
    pub best_streak: usize,
}

#[derive(Clone, Debug)]
pub struct Engine {
    pub target: Target,
    pub options: EngineOptions,
    cells: Vec<Cell>,
    cursor: usize,
    history: Vec<Action>,
    redo: Vec<Action>,
    events: Vec<Event>,
    counters: Counters,
    phase: Phase,
    started: Duration,
    paused_at: Duration,
    paused_total: Duration,
    duration: Duration,
    /// Code points of a cluster that is not complete yet, e.g. a base letter awaiting its mark.
    pending: String,
    pauses: usize,
    assisted: bool,
}

impl Engine {
    pub fn new(text: &str, options: EngineOptions) -> Self {
        let target = Target::new(text);
        Self {
            cells: vec![Cell::default(); target.len()],
            target,
            options,
            cursor: 0,
            history: Vec::new(),
            redo: Vec::new(),
            events: Vec::new(),
            counters: Counters::default(),
            phase: Phase::Ready,
            started: Duration::ZERO,
            paused_at: Duration::ZERO,
            paused_total: Duration::ZERO,
            duration: Duration::ZERO,
            pending: String::new(),
            pauses: 0,
            assisted: false,
        }
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn counters(&self) -> Counters {
        self.counters
    }
    pub fn pauses(&self) -> usize {
        self.pauses
    }
    /// True when text was pasted or the cursor was moved. Such sessions are never ranked.
    pub fn assisted(&self) -> bool {
        self.assisted
    }
    pub fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Finished | Phase::Cancelled)
    }

    /// Adds text at the end, used by timed tests so they never run out.
    pub fn extend(&mut self, text: &str) {
        self.target.push_str(text);
        self.cells.resize(self.target.len(), Cell::default());
    }

    /// Starts the clock before any input. Without this, the first input starts it.
    pub fn start(&mut self, now: Duration) {
        if self.phase == Phase::Ready && !self.target.is_empty() {
            self.phase = Phase::Running;
            self.started = now;
        }
    }

    /// Active time, excluding pauses.
    pub fn elapsed(&self, now: Duration) -> Duration {
        let end = match self.phase {
            Phase::Ready => return Duration::ZERO,
            Phase::Finished | Phase::Cancelled => return self.duration,
            Phase::Paused => self.paused_at,
            Phase::Running => now,
        };
        end.saturating_sub(self.started).saturating_sub(self.paused_total)
    }

    /// Ends the session when its time is up. Returns true when the session is over.
    pub fn tick(&mut self, now: Duration) -> bool {
        if self.phase == Phase::Running
            && let Some(limit) = self.options.time_limit
            && self.elapsed(now) >= limit
        {
            self.end(limit, Phase::Finished);
        }
        self.is_over()
    }

    pub fn finish(&mut self, now: Duration) {
        if matches!(self.phase, Phase::Running | Phase::Paused) {
            self.end(self.elapsed(now), Phase::Finished);
        }
    }

    pub fn cancel(&mut self, now: Duration) {
        if !self.is_over() {
            self.end(self.elapsed(now), Phase::Cancelled);
        }
    }

    fn end(&mut self, duration: Duration, phase: Phase) {
        self.duration = duration;
        self.phase = phase;
        self.pending.clear();
    }

    pub fn pause(&mut self, now: Duration) {
        if self.phase == Phase::Running && !self.tick(now) {
            self.paused_at = now;
            self.phase = Phase::Paused;
            self.pauses += 1;
        }
    }

    pub fn resume(&mut self, now: Duration) {
        if self.phase == Phase::Paused {
            self.paused_total += now.saturating_sub(self.paused_at);
            self.phase = Phase::Running;
        }
    }

    fn accepts_input(&mut self, now: Duration) -> bool {
        self.start(now);
        !self.tick(now) && self.phase == Phase::Running
    }

    /// Handles committed text. `key` names the physical key when it is known.
    pub fn input(&mut self, text: &str, key: Option<&'static str>, now: Duration) {
        if text.is_empty() || !self.accepts_input(now) {
            return;
        }
        let text: String = text.nfc().collect();
        for g in text.graphemes(true) {
            self.type_grapheme(g, key, now);
            if self.is_over() {
                break;
            }
        }
    }

    /// Fills in pasted text. It never counts as typing and marks the session as assisted.
    pub fn paste(&mut self, text: &str, now: Duration) {
        if text.is_empty() || !self.accepts_input(now) {
            return;
        }
        self.assisted = true;
        let text: String = text.nfc().collect();
        for g in text.graphemes(true) {
            if self.cursor >= self.target.len() {
                break;
            }
            let state = if g == self.target.get(self.cursor) {
                CellState::Correct
            } else {
                CellState::Incorrect
            };
            self.apply(Action::Typed { at: self.cursor, state });
        }
        self.redo.clear();
        self.finish_at_end(now);
    }

    fn type_grapheme(&mut self, g: &str, key: Option<&'static str>, now: Duration) {
        let at = self.cursor;
        if at >= self.target.len() {
            return;
        }
        let expected: Box<str> = self.target.get(at).into();

        // Some input methods send one cluster as several code points. Wait while the input is
        // still a prefix of the expected cluster.
        self.pending.push_str(g);
        let typed: Box<str> = self.pending.nfc().collect::<String>().into();
        if *typed != *expected && expected.starts_with(&*typed) {
            return;
        }
        self.pending.clear();

        let first = !std::mem::replace(&mut self.cells[at].attempted, true);
        let (kind, action) = if typed == expected {
            let state =
                if self.cells[at].had_error { CellState::Corrected } else { CellState::Correct };
            (EventKind::Correct, Some(Action::Typed { at, state }))
        } else if self.options.stop_on_error {
            (EventKind::Wrong, None)
        } else if &*typed == " " && self.options.space_skips_word && self.inside_word(at) {
            let end = (at..self.target.len()).find(|&i| self.target.is_space(i));
            let to = end.map_or(self.target.len(), |i| i + 1);
            (EventKind::Skip, Some(Action::Skip { from: at, to }))
        } else if is_space(&expected)
            && !is_space(&typed)
            && self.options.extras == ExtraMode::Insert
        {
            if self.cells[at].extras.len() >= MAX_EXTRAS {
                return;
            }
            (EventKind::Extra, Some(Action::Extra { at, text: typed.clone() }))
        } else {
            (EventKind::Wrong, Some(Action::Typed { at, state: CellState::Incorrect }))
        };

        let correct = kind == EventKind::Correct;
        self.counters.attempts += 1;
        if correct {
            self.counters.correct_attempts += 1;
            self.counters.streak += 1;
            self.counters.best_streak = self.counters.best_streak.max(self.counters.streak);
        } else {
            self.counters.streak = 0;
            self.cells[at].had_error = true;
        }
        self.record(now, at, kind, (!correct).then_some(typed), key, first);

        if let Some(action) = action {
            // After moving back, retyping one cell keeps the text that follows it.
            let replaces = matches!(
                (&action, self.redo.last()),
                (Action::Typed { at: a, .. }, Some(Action::Typed { at: b, .. })) if a == b
            );
            self.apply(action);
            if replaces {
                self.redo.pop();
            } else {
                self.redo.clear();
            }
        }
        self.finish_at_end(now);
    }

    /// The cursor is past the first letter of a word.
    fn inside_word(&self, at: usize) -> bool {
        at > 0 && !self.target.is_space(at) && !self.target.is_space(at - 1)
    }

    fn finish_at_end(&mut self, now: Duration) {
        if self.cursor >= self.target.len() {
            self.finish(now);
        }
    }

    fn record(
        &mut self,
        now: Duration,
        pos: usize,
        kind: EventKind,
        typed: Option<Box<str>>,
        key: Option<&'static str>,
        first: bool,
    ) {
        let t = u64::try_from(self.elapsed(now).as_micros()).unwrap_or(u64::MAX);
        // A caller with a broken clock must not produce negative intervals.
        let t_us = t.max(self.events.last().map_or(0, |e| e.t_us));
        self.events.push(Event { t_us, pos, kind, typed, key, first });
    }

    fn apply(&mut self, action: Action) {
        match &action {
            Action::Typed { at, state } => {
                self.cells[*at].state = *state;
                if *state != CellState::Incorrect {
                    self.counters.matched += 1;
                }
                self.cursor = at + 1;
            }
            Action::Extra { at, text } => self.cells[*at].extras.push(text.clone()),
            Action::Skip { from, to } => {
                for (i, cell) in self.cells[*from..*to].iter_mut().enumerate() {
                    cell.state = CellState::Incorrect;
                    cell.had_error = true;
                    cell.omitted = !self.target.is_space(from + i);
                }
                self.cursor = *to;
            }
        }
        self.history.push(action);
    }

    fn undo(&mut self) -> Option<Action> {
        let action = self.history.pop()?;
        match &action {
            Action::Typed { at, state } => {
                if *state != CellState::Incorrect {
                    self.counters.matched -= 1;
                }
                self.cells[*at].state = CellState::Untyped;
                self.cursor = *at;
            }
            Action::Extra { at, .. } => {
                self.cells[*at].extras.pop();
            }
            Action::Skip { from, to } => {
                for cell in &mut self.cells[*from..*to] {
                    cell.state = CellState::Untyped;
                    cell.omitted = false;
                }
                self.cursor = *from;
            }
        }
        Some(action)
    }

    /// Deletes one character, or back to the start of the word.
    pub fn backspace(&mut self, word: bool, now: Duration) {
        if !self.options.allow_backspace || self.phase != Phase::Running || self.tick(now) {
            return;
        }
        if !self.pending.is_empty() {
            self.pending.clear();
            return;
        }
        if self.history.is_empty() {
            return;
        }
        let pos = self.cursor;
        self.undo();
        while word && !self.at_word_start() && self.undo().is_some() {}
        self.redo.clear();
        self.counters.backspaces += 1;
        self.record(now, pos, EventKind::Backspace, None, Some("Backspace"), false);
    }

    fn at_word_start(&self) -> bool {
        self.cursor == 0
            || (self.target.is_space(self.cursor - 1) && !self.target.is_space(self.cursor))
    }

    /// Moves back over typed text without deleting it.
    pub fn move_left(&mut self, word: bool, now: Duration) {
        if !self.options.allow_navigation || self.phase != Phase::Running || self.tick(now) {
            return;
        }
        while let Some(action) = self.undo() {
            self.redo.push(action);
            self.assisted = true;
            if !word || self.at_word_start() {
                break;
            }
        }
    }

    /// Moves forward over text that was typed before moving back.
    pub fn move_right(&mut self, word: bool, now: Duration) {
        if !self.options.allow_navigation || self.phase != Phase::Running || self.tick(now) {
            return;
        }
        while let Some(action) = self.redo.pop() {
            self.apply(action);
            if !word || self.at_word_start() {
                break;
            }
        }
        self.finish_at_end(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    fn engine(text: &str) -> Engine {
        Engine::new(text, EngineOptions::default())
    }

    /// Types each character 100 ms apart; `<` is a backspace.
    fn type_keys(e: &mut Engine, keys: &str) {
        let mut t = e.events.last().map_or(0, |x| x.t_us / 1000 + 100);
        for g in keys.graphemes(true) {
            if g == "<" {
                e.backspace(false, ms(t))
            } else {
                e.input(g, None, ms(t))
            }
            t += 100;
        }
    }

    fn states(e: &Engine) -> Vec<CellState> {
        e.cells.iter().map(|c| c.state).collect()
    }

    #[test]
    fn correct_text_finishes() {
        let mut e = engine("ab c");
        type_keys(&mut e, "ab c");
        assert_eq!(e.phase(), Phase::Finished);
        assert_eq!(e.elapsed(ms(99_999)), ms(300));
        assert_eq!(e.counters().matched, 4);
        assert_eq!(e.counters().best_streak, 4);
    }

    #[test]
    fn correction_keeps_the_original_error() {
        let mut e = engine("abcd");
        type_keys(&mut e, "ax<b");
        assert_eq!(e.cells[1].state, CellState::Corrected);
        let c = e.counters();
        assert_eq!((c.attempts, c.correct_attempts, c.matched, c.backspaces), (3, 2, 2, 1));
    }

    #[test]
    fn extra_characters_do_not_shift_the_next_word() {
        let mut e = engine("ab cd");
        type_keys(&mut e, "abxy cd");
        assert_eq!(e.cells[2].extras.len(), 2);
        assert_eq!(e.counters().matched, 5);
        assert_eq!(e.phase(), Phase::Finished);
    }

    #[test]
    fn extras_are_bounded() {
        let mut e = engine("a b");
        type_keys(&mut e, &format!("a{}", "x".repeat(500)));
        assert_eq!(e.cells[1].extras.len(), MAX_EXTRAS);
    }

    #[test]
    fn substitute_mode_overwrites_the_space() {
        let options = EngineOptions { extras: ExtraMode::Substitute, ..Default::default() };
        let mut e = Engine::new("a bc", options);
        type_keys(&mut e, "ax");
        assert_eq!(e.cursor(), 2);
        assert_eq!(e.cells[1].state, CellState::Incorrect);
    }

    #[test]
    fn early_space_skips_the_word_and_backspace_restores_it() {
        let mut e = engine("hello you");
        type_keys(&mut e, "he ");
        assert_eq!(e.cursor(), 6);
        assert_eq!(e.cells.iter().filter(|c| c.omitted).count(), 3);
        type_keys(&mut e, "<");
        assert_eq!(e.cursor(), 2);
        assert!(e.cells.iter().all(|c| !c.omitted));
    }

    #[test]
    fn leading_space_does_not_skip() {
        let mut e = engine("hi you");
        type_keys(&mut e, " ");
        assert_eq!(e.cursor(), 1);
    }

    #[test]
    fn stop_on_error_holds_the_cursor() {
        let mut e = Engine::new("ab", EngineOptions { stop_on_error: true, ..Default::default() });
        type_keys(&mut e, "axxb");
        assert_eq!(states(&e), [CellState::Correct, CellState::Corrected]);
        assert_eq!(e.counters().attempts, 4);
    }

    #[test]
    fn backspace_can_be_disabled() {
        let mut e =
            Engine::new("abc", EngineOptions { allow_backspace: false, ..Default::default() });
        type_keys(&mut e, "ax<");
        assert_eq!(e.cursor(), 2);
        assert_eq!(e.counters().backspaces, 0);
    }

    #[test]
    fn word_backspace_goes_to_the_word_start() {
        let mut e = engine("one two x");
        type_keys(&mut e, "one tw");
        e.backspace(true, ms(5000));
        assert_eq!(e.cursor(), 4);
        e.backspace(true, ms(5100));
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn rapid_backspace_at_the_start_is_harmless() {
        let mut e = engine("abc");
        type_keys(&mut e, "a<<<<<<");
        assert_eq!(e.cursor(), 0);
        assert_eq!(e.counters().backspaces, 1);
    }

    #[test]
    fn time_limit_ends_exactly_and_rejects_late_input() {
        let mut e = Engine::new(
            "aaaaaa",
            EngineOptions { time_limit: Some(ms(250)), ..Default::default() },
        );
        type_keys(&mut e, "aaaaa");
        assert_eq!(e.phase(), Phase::Finished);
        assert_eq!(e.counters().attempts, 3);
        assert_eq!(e.elapsed(ms(9000)), ms(250));
    }

    #[test]
    fn pauses_are_not_active_time() {
        let mut e = engine("abcd");
        e.input("a", None, ms(1000));
        e.pause(ms(1500));
        e.input("b", None, ms(3000));
        assert_eq!(e.cursor(), 1, "input is ignored while paused");
        e.resume(ms(10_000));
        e.input("b", None, ms(10_250));
        assert_eq!(e.events()[1].t_us, 750_000);
        assert_eq!(e.pauses(), 1);
    }

    #[test]
    fn a_clock_running_backwards_is_tolerated() {
        let mut e = engine("abc");
        e.input("a", None, ms(1000));
        e.input("b", None, ms(1100));
        e.input("c", None, ms(500));
        assert!(e.events().windows(2).all(|w| w[0].t_us <= w[1].t_us));
    }

    #[test]
    fn unicode_clusters_are_single_cells() {
        let mut e = engine("e\u{301}a");
        assert_eq!(e.target.len(), 2);
        e.input("é", None, ms(0));
        assert_eq!(e.cells[0].state, CellState::Correct);

        // Devanagari "की" arrives as two code points.
        let mut e = engine("कीa");
        assert_eq!(e.target.len(), 2);
        e.input("क", None, ms(0));
        assert_eq!(e.cursor(), 0);
        e.input("ी", None, ms(50));
        assert_eq!(e.cursor(), 1);
        assert_eq!(e.counters().attempts, 1);

        let mut e = engine("👨‍👩‍👧 x");
        assert_eq!(e.target.len(), 3);
        e.input("👨‍👩‍👧", None, ms(0));
        assert_eq!(e.counters().matched, 1);
    }

    #[test]
    fn paste_is_marked_and_never_counted_as_typing() {
        let mut e = engine("hello");
        e.paste("hel", ms(0));
        assert!(e.assisted());
        assert_eq!((e.cursor(), e.counters().attempts), (3, 0));
    }

    #[test]
    fn navigation_keeps_following_text() {
        let mut e =
            Engine::new("abcde", EngineOptions { allow_navigation: true, ..Default::default() });
        type_keys(&mut e, "axc");
        e.move_left(false, ms(900));
        e.move_left(false, ms(901));
        assert_eq!(e.cursor(), 1);
        e.input("b", None, ms(1000));
        e.move_right(false, ms(1001));
        assert_eq!(e.cursor(), 3);
        assert_eq!(e.counters().matched, 3);
    }

    #[test]
    fn empty_text_never_starts() {
        let mut e = engine("");
        e.input("a", None, ms(0));
        assert_eq!(e.phase(), Phase::Ready);
        assert!(e.events().is_empty());
    }

    #[test]
    fn extending_keeps_progress() {
        let mut e = engine("ab");
        e.input("a", None, ms(0));
        e.extend(" cd");
        type_keys(&mut e, "b cd");
        assert_eq!(e.phase(), Phase::Finished);
        assert_eq!(e.counters().matched, 5);
    }

    proptest! {
        #[test]
        fn counters_always_match_the_cells(
            text in "[a-c ]{1,30}",
            keys in "[a-d <]{0,80}",
            strict: bool,
            skips: bool,
        ) {
            let options = EngineOptions { stop_on_error: strict, space_skips_word: skips, ..Default::default() };
            let mut e = Engine::new(&text, options);
            type_keys(&mut e, &keys);
            let c = e.counters();
            let matched = e.cells.iter()
                .filter(|x| matches!(x.state, CellState::Correct | CellState::Corrected)).count();
            prop_assert_eq!(c.matched, matched);
            prop_assert!(c.correct_attempts <= c.attempts);
            prop_assert!(c.matched <= c.correct_attempts);
            prop_assert_eq!(c.attempts, e.events.iter().filter(|x| x.kind.is_attempt()).count());
            prop_assert!(e.cursor <= e.target.len());
            for (i, cell) in e.cells.iter().enumerate() {
                prop_assert_eq!(cell.state == CellState::Untyped, i >= e.cursor);
            }
        }

        #[test]
        fn arbitrary_unicode_never_panics(text in "\\PC{0,20}", keys in proptest::collection::vec("\\PC{0,3}", 0..40)) {
            let mut e = engine(&text);
            for (i, k) in keys.iter().enumerate() {
                e.input(k, None, ms(i as u64 * 10));
                if i % 5 == 0 { e.backspace(i % 2 == 0, ms(i as u64 * 10)); }
            }
        }
    }
}

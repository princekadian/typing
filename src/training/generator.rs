//! Builds exercise text from a configuration, a seed and the typist's weak spots.

use std::collections::{HashMap, VecDeque};

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::content::{self, Language};
use crate::session::{Content, Limit, TestConfig};

const CHUNK_WORDS: usize = 40;
/// A word is not repeated within this many words.
const NO_REPEAT: usize = 12;
const SYMBOLS: &[char] = &[
    '!', '@', '#', '$', '%', '^', '&', '*', '(', ')', '-', '_', '=', '+', '[', ']', '{', '}', ';',
    ':', '\'', '"', ',', '.', '<', '>', '/', '?', '\\', '|', '`', '~',
];

/// A key or combination to practise, with its relative weight.
#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub token: String,
    pub weight: f64,
}

/// How adaptive text is split, in percent. The rest is general practice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mix {
    pub targeted: u8,
    pub consolidation: u8,
}

impl Mix {
    pub const BALANCED: Self = Self { targeted: 50, consolidation: 30 };
    pub const INTENSIVE: Self = Self { targeted: 70, consolidation: 20 };
    pub const GENERAL: Self = Self { targeted: 30, consolidation: 30 };
}

impl Default for Mix {
    fn default() -> Self {
        Self::BALANCED
    }
}

/// What the adaptive engine wants practised.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Targets {
    pub weak: Vec<Focus>,
    pub consolidate: Vec<Focus>,
    pub mix: Mix,
}

pub struct Generator {
    rng: StdRng,
    config: TestConfig,
    targets: Targets,
    /// Text of a saved exercise.
    custom: Option<String>,
    pool: Vec<&'static str>,
    advanced: Vec<&'static str>,
    advanced_share: f64,
    matches: HashMap<String, Vec<&'static str>>,
    recent: VecDeque<String>,
    /// Shuffled order of sentences, paragraphs or snippets still to come.
    deck: Vec<usize>,
    sentence_start: bool,
}

impl Generator {
    pub fn new(config: TestConfig, seed: u64, targets: Targets, custom: Option<String>) -> Self {
        let common = config.language.common_words();
        let english = config.language == Language::English;
        let graded = matches!(config.content, Content::Weak | Content::Mixed);
        let level = usize::from(config.difficulty.clamp(1, 10));
        let (pool, advanced, advanced_share): (Vec<_>, Vec<_>, f64) = if graded {
            let pool: Vec<_> = common
                .iter()
                .take(200 + level * 100)
                .filter(|w| w.chars().count() <= 4 + level)
                .copied()
                .collect();
            let share = if english { (level as f64 - 3.0).max(0.0) * 0.08 } else { 0.0 };
            (pool, content::advanced_words().to_vec(), share)
        } else {
            match config.content {
                Content::Advanced if english => (content::advanced_words().to_vec(), vec![], 0.0),
                Content::Random if english => {
                    (common.iter().chain(content::advanced_words()).copied().collect(), vec![], 0.0)
                }
                Content::Random => (common.to_vec(), vec![], 0.0),
                // Keep "common" to words an intermediate typist sees all the time.
                _ => (common.iter().take(500).copied().collect(), vec![], 0.0),
            }
        };
        Self {
            rng: StdRng::seed_from_u64(seed),
            config,
            targets,
            custom,
            pool,
            advanced,
            advanced_share,
            matches: HashMap::new(),
            recent: VecDeque::new(),
            deck: Vec::new(),
            sentence_start: true,
        }
    }

    /// The text a session starts with. Timed sessions get more from [`Self::more`].
    pub fn initial(&mut self) -> String {
        match self.config.limit {
            Limit::Words(n) => self.words(n.clamp(1, 10_000) as usize),
            Limit::Seconds(_) => {
                let mut text = String::new();
                while text.len() < 600 {
                    let part = self.more();
                    if part.trim().is_empty() {
                        break;
                    }
                    text.push_str(&part);
                }
                // `more` starts with the separator.
                text.trim_start().to_owned()
            }
            Limit::Text => self.unit(),
        }
    }

    /// The next part of an endless text, starting with its separator.
    pub fn more(&mut self) -> String {
        let separator = if self.is_multiline() { "\n" } else { " " };
        let text = match self.config.content {
            Content::Sentences | Content::Paragraphs | Content::Code(_) | Content::Custom(_) => {
                self.unit()
            }
            _ => self.words(CHUNK_WORDS),
        };
        format!("{separator}{text}")
    }

    fn is_multiline(&self) -> bool {
        match self.config.content {
            Content::Code(_) => true,
            Content::Custom(_) => self.custom.as_ref().is_some_and(|t| t.contains('\n')),
            _ => false,
        }
    }

    /// One sentence, paragraph, snippet or text.
    fn unit(&mut self) -> String {
        let english = self.config.language == Language::English;
        match &self.config.content {
            Content::Sentences if english => self.deal(content::sentences()),
            Content::Paragraphs if english => self.deal(content::paragraphs()),
            Content::Code(lang) => {
                let snippets = lang.snippets();
                self.deal(&snippets)
            }
            Content::Custom(_) => self.custom.clone().unwrap_or_default(),
            _ => self.words(25),
        }
    }

    /// Goes through all items in random order before repeating one.
    fn deal(&mut self, items: &[&str]) -> String {
        if self.deck.is_empty() {
            self.deck = (0..items.len()).collect();
            for i in (1..self.deck.len()).rev() {
                let j = self.rng.random_range(0..=i);
                self.deck.swap(i, j);
            }
        }
        self.deck.pop().and_then(|i| items.get(i)).map_or_else(String::new, |s| (*s).to_owned())
    }

    fn words(&mut self, n: usize) -> String {
        let english = self.config.language == Language::English;
        let natural = matches!(self.config.content, Content::Sentences | Content::Paragraphs);
        if matches!(self.config.content, Content::Code(_) | Content::Custom(_))
            || (natural && english)
        {
            return self.take_words(n);
        }
        let mut out: Vec<String> = Vec::with_capacity(n);
        for _ in 0..n {
            let word = self.token();
            out.push(self.decorate(word));
        }
        if let Some(last) = out.last_mut()
            && (self.config.punctuation || natural)
            && last.ends_with(char::is_alphanumeric)
        {
            last.push('.');
            self.sentence_start = true;
        }
        out.join(" ")
    }

    /// The first `n` words of a run of units, with the original whitespace between them.
    fn take_words(&mut self, n: usize) -> String {
        let separator = if self.is_multiline() { "\n" } else { " " };
        let mut text = self.unit();
        if text.trim().is_empty() {
            return String::new();
        }
        loop {
            let mut in_word = false;
            let mut count = 0;
            for (i, c) in text.char_indices() {
                if c.is_whitespace() {
                    if in_word && count == n {
                        text.truncate(i);
                        return text;
                    }
                    in_word = false;
                } else if !in_word {
                    in_word = true;
                    count += 1;
                }
            }
            if count >= n {
                return text;
            }
            let next = self.unit();
            text.push_str(separator);
            text.push_str(&next);
        }
    }

    fn token(&mut self) -> String {
        match &self.config.content {
            Content::Numbers => self.number(),
            Content::Symbols => self.symbol_group(),
            Content::Alphanumeric => self.alphanumeric(),
            Content::Invented => self.invented(),
            Content::Drill(tokens) => {
                let tokens = tokens.clone();
                self.drill(&tokens)
            }
            Content::Weak => self.adaptive_word(),
            Content::Mixed => match self.rng.random_range(0..10) {
                0 => self.number(),
                1 => self.symbol_word(),
                2 => self.alphanumeric(),
                _ => self.general_word(),
            },
            _ => {
                if self.config.weak_focus && self.chance(0.6) {
                    self.focused_word(true)
                } else {
                    self.general_word()
                }
            }
        }
    }

    fn adaptive_word(&mut self) -> String {
        let roll = self.rng.random_range(0..100u8);
        let mix = self.targets.mix;
        if roll < mix.targeted {
            self.focused_word(true)
        } else if roll < mix.targeted.saturating_add(mix.consolidation) {
            self.focused_word(false)
        } else if self.chance(0.08) {
            // A little unfamiliar material keeps reading ahead honest.
            self.invented()
        } else {
            self.general_word()
        }
    }

    fn chance(&mut self, p: f64) -> bool {
        self.rng.random_range(0.0..1.0) < p
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() { None } else { items.get(self.rng.random_range(0..items.len())) }
    }

    /// Picks a word that was not used recently.
    fn fresh(&mut self, words: &[&'static str]) -> Option<String> {
        let mut choice = (*self.pick(words)?).to_owned();
        for _ in 0..8 {
            if !self.recent.contains(&choice) {
                break;
            }
            choice = (*self.pick(words)?).to_owned();
        }
        self.recent.push_back(choice.clone());
        if self.recent.len() > NO_REPEAT {
            self.recent.pop_front();
        }
        Some(choice)
    }

    fn general_word(&mut self) -> String {
        let advanced = !self.advanced.is_empty() && self.chance(self.advanced_share);
        let words = std::mem::take(if advanced { &mut self.advanced } else { &mut self.pool });
        let word = self.fresh(&words);
        *(if advanced { &mut self.advanced } else { &mut self.pool }) = words;
        word.unwrap_or_else(|| self.invented())
    }

    fn focused_word(&mut self, weak: bool) -> String {
        let list = if weak { &self.targets.weak } else { &self.targets.consolidate };
        let total: f64 = list.iter().map(|f| f.weight.max(0.0)).sum();
        if total <= 0.0 {
            return self.general_word();
        }
        let list = list.clone();
        let mut roll = self.rng.random_range(0.0..total);
        for f in &list {
            roll -= f.weight.max(0.0);
            if roll < 0.0 {
                return self.word_with(&f.token);
            }
        }
        self.general_word()
    }

    /// A natural word containing the token, or the closest readable thing to one.
    pub fn word_with(&mut self, token: &str) -> String {
        if token.chars().any(|c| c.is_ascii_digit()) {
            let number = self.number();
            let at = self.rng.random_range(0..=number.len());
            return format!("{}{token}{}", &number[..at], &number[at..]);
        }
        if !token.chars().all(char::is_alphabetic) {
            return self.with_symbol(token);
        }
        let lower = token.to_lowercase();
        if !self.matches.contains_key(&lower) {
            let mut found: Vec<&'static str> =
                self.pool.iter().filter(|w| w.contains(&lower)).copied().collect();
            // Rare combinations need the larger dictionary even at a low level.
            if found.len() < 6 {
                let all = self.config.language.common_words().iter();
                let more: Vec<&'static str> = if self.config.language == Language::English {
                    all.chain(content::advanced_words()).copied().collect()
                } else {
                    all.copied().collect()
                };
                found = more.into_iter().filter(|w| w.contains(&lower)).collect();
            }
            self.matches.insert(lower.clone(), found);
        }
        let upper_first = token.chars().next().is_some_and(char::is_uppercase);
        let mut words = self.matches.get(&lower).cloned().unwrap_or_default();
        if upper_first {
            let starting: Vec<_> =
                words.iter().filter(|w| w.starts_with(&lower)).copied().collect();
            if !starting.is_empty() {
                words = starting;
            }
        }
        match self.fresh(&words) {
            Some(w) if upper_first => capitalize(&w),
            Some(w) => w,
            None => {
                let (a, b) = (self.syllable(), self.syllable());
                format!("{a}{token}{b}")
            }
        }
    }

    fn with_symbol(&mut self, token: &str) -> String {
        let word = self.general_word();
        let mut chars = token.chars();
        let (first, more) = (chars.next(), chars.next().is_some());
        if more {
            // A combination such as "s," or "n't" keeps its own order.
            return if token.starts_with(char::is_alphabetic) {
                let stem: String = word.chars().take(4).collect();
                format!("{stem}{token}")
            } else {
                format!("{token}{word}")
            };
        }
        match first {
            Some('(' | ')') => format!("({word})"),
            Some('[' | ']') => format!("[{word}]"),
            Some('{' | '}') => format!("{{{word}}}"),
            Some('<' | '>') => format!("<{word}>"),
            Some(c @ ('"' | '\'' | '`' | '*')) => format!("{c}{word}{c}"),
            Some(c @ ('#' | '$' | '@' | '~' | '\\')) => format!("{c}{word}"),
            Some(c @ ('-' | '_' | '/' | '+' | '=' | '&' | '|')) => {
                let other = self.general_word();
                format!("{word}{c}{other}")
            }
            Some(c) => format!("{word}{c}"),
            None => word,
        }
    }

    fn drill(&mut self, tokens: &[String]) -> String {
        let Some(token) = self.pick(tokens).cloned() else { return self.general_word() };
        if self.chance(0.55) {
            return self.word_with(&token);
        }
        // Short alternations such as "po op pop".
        let other = self.pick(tokens).cloned().unwrap_or_else(|| token.clone());
        match self.rng.random_range(0..3) {
            0 => format!("{token}{other}"),
            1 => format!("{token}{other}{token}"),
            _ => format!("{other}{token}{other}{token}"),
        }
    }

    fn number(&mut self) -> String {
        let digits = self.rng.random_range(1..=5);
        let mut s = String::new();
        for i in 0..digits {
            s.push(char::from(self.rng.random_range(if i == 0 { b'1' } else { b'0' }..=b'9')));
        }
        if digits > 2 && self.chance(0.15) {
            s.insert(s.len() - 2, '.');
        }
        s
    }

    fn symbol_group(&mut self) -> String {
        let n = self.rng.random_range(1..=3);
        (0..n).filter_map(|_| self.pick(SYMBOLS).copied()).collect()
    }

    fn symbol_word(&mut self) -> String {
        match self.pick(SYMBOLS).copied() {
            Some(c) => self.with_symbol(&c.to_string()),
            None => self.general_word(),
        }
    }

    fn alphanumeric(&mut self) -> String {
        const SET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let n = self.rng.random_range(4..=8);
        (0..n).filter_map(|_| self.pick(SET).map(|b| char::from(*b))).collect()
    }

    fn syllable(&mut self) -> String {
        const ONSETS: &[&str] = &[
            "b", "br", "c", "ch", "d", "dr", "f", "fl", "g", "gr", "h", "j", "k", "l", "m", "n",
            "p", "pl", "qu", "r", "s", "sh", "st", "t", "tr", "v", "w", "y", "z",
        ];
        const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "ai", "ea", "ou", "oo"];
        let onset = self.pick(ONSETS).copied().unwrap_or("t");
        let vowel = self.pick(VOWELS).copied().unwrap_or("a");
        format!("{onset}{vowel}")
    }

    fn invented(&mut self) -> String {
        const CODAS: &[&str] = &["", "n", "r", "s", "t", "l", "nd", "sk", "m", "ck", "x"];
        let n = self.rng.random_range(1..=3);
        let mut word: String = (0..n).map(|_| self.syllable()).collect();
        word.push_str(self.pick(CODAS).copied().unwrap_or(""));
        word
    }

    /// Applies capitals, punctuation, numbers and symbols.
    fn decorate(&mut self, word: String) -> String {
        let natural = matches!(self.config.content, Content::Sentences | Content::Paragraphs);
        if !(self.config.content.takes_modifiers() || natural) {
            return word;
        }
        if self.config.numbers && self.chance(0.14) {
            return self.number();
        }
        if self.config.symbols && self.chance(0.16) {
            return self.symbol_word();
        }
        let plain = word.chars().all(char::is_alphabetic);
        let mut word = word;
        let starts = std::mem::take(&mut self.sentence_start);
        let punctuation = self.config.punctuation || natural;
        if plain && (self.config.capitals || natural) {
            let first = starts && punctuation;
            if first || (!natural && self.chance(0.2)) {
                word = capitalize(&word);
            }
        }
        if punctuation && plain {
            match self.rng.random_range(0..100u32) {
                0..=8 => word.push(','),
                9..=16 => {
                    word.push('.');
                    self.sentence_start = true;
                }
                17..=19 => {
                    word.push('?');
                    self.sentence_start = true;
                }
                20..=21 => {
                    word.push('!');
                    self.sentence_start = true;
                }
                22 => word.push(';'),
                23 => word.push(':'),
                24..=25 => word = format!("\"{word}\""),
                26..=27 => word = format!("({word})"),
                28..=29 => word.push_str("'s"),
                30..=31 => {
                    let other = self.general_word();
                    word = format!("{word}-{other}");
                }
                _ => {}
            }
        }
        word
    }
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::CodeLang;

    fn text(config: TestConfig, seed: u64, targets: Targets) -> String {
        Generator::new(config, seed, targets, None).initial()
    }

    fn config(content: Content, limit: Limit) -> TestConfig {
        TestConfig { content, limit, difficulty: 3, ..Default::default() }
    }

    fn focus(tokens: &[&str]) -> Vec<Focus> {
        tokens.iter().map(|t| Focus { token: (*t).into(), weight: 1.0 }).collect()
    }

    #[test]
    fn the_same_seed_gives_the_same_text() {
        let c = config(Content::Common, Limit::Words(50));
        let a = text(c.clone(), 7, Targets::default());
        assert_eq!(a, text(c.clone(), 7, Targets::default()));
        assert_ne!(a, text(c, 8, Targets::default()));
    }

    #[test]
    fn word_limits_are_exact_for_every_content() {
        let mut all: Vec<Content> = Content::SIMPLE.to_vec();
        all.extend(CodeLang::ALL.map(Content::Code));
        all.push(Content::Drill(vec!["p".into(), "o".into()]));
        for content in all {
            for language in Language::ALL {
                for n in [1, 10, 73] {
                    let c = TestConfig { language, ..config(content.clone(), Limit::Words(n)) };
                    let t = text(c, 1, Targets::default());
                    assert_eq!(t.split_whitespace().count(), n as usize, "{content:?}: {t}");
                    assert_eq!(t.trim(), t);
                }
            }
        }
    }

    #[test]
    fn timed_text_can_grow_forever() {
        for content in [Content::Common, Content::Sentences, Content::Code(CodeLang::Python)] {
            let mut g =
                Generator::new(config(content, Limit::Seconds(60)), 3, Targets::default(), None);
            assert!(g.initial().len() >= 590);
            for _ in 0..20 {
                let more = g.more();
                assert!(more.starts_with([' ', '\n']) && more.len() > 10);
            }
        }
    }

    #[test]
    fn weak_text_contains_more_of_the_target() {
        let share = |targets: Targets| {
            let t = text(config(Content::Weak, Limit::Words(400)), 5, targets);
            t.split(' ').filter(|w| w.contains('p')).count()
        };
        let base = share(Targets::default());
        let targeted =
            share(Targets { weak: focus(&["p"]), consolidate: vec![], mix: Mix::INTENSIVE });
        assert!(targeted > base * 2 && targeted > 250, "{targeted} vs {base}");
    }

    #[test]
    fn any_token_can_be_practised() {
        let mut g =
            Generator::new(config(Content::Weak, Limit::Words(1)), 1, Targets::default(), None);
        for token in ["q", "tion", "7", "42", "(", "-", "?", "Th", "xq", "é", "s,", ".\"", "\\"] {
            for _ in 0..20 {
                let w = g.word_with(token);
                assert!(w.contains(token), "{token}: {w}");
                assert!(!w.contains(' '));
            }
        }
    }

    #[test]
    fn targeted_words_are_not_repeated_back_to_back() {
        let t = text(
            config(Content::Weak, Limit::Words(300)),
            2,
            Targets {
                weak: focus(&["th"]),
                consolidate: vec![],
                mix: Mix { targeted: 100, consolidation: 0 },
            },
        );
        let words: Vec<_> = t.split(' ').collect();
        assert!(words.windows(2).filter(|w| w[0] == w[1]).count() < 3);
    }

    #[test]
    fn modifiers_change_the_text() {
        let base = config(Content::Common, Limit::Words(200));
        let t = text(base.clone(), 1, Targets::default());
        assert!(t.chars().all(|c| c.is_ascii_lowercase() || c == ' '), "{t}");
        let t = text(TestConfig { numbers: true, ..base.clone() }, 1, Targets::default());
        assert!(t.contains(|c: char| c.is_ascii_digit()));
        let t = text(TestConfig { capitals: true, ..base.clone() }, 1, Targets::default());
        assert!(t.contains(|c: char| c.is_uppercase()));
        let t = text(TestConfig { punctuation: true, ..base }, 1, Targets::default());
        assert!(t.contains(',') && t.contains('.'));
    }

    #[test]
    fn difficulty_lengthens_words() {
        let average = |difficulty| {
            let c = TestConfig { difficulty, ..config(Content::Weak, Limit::Words(500)) };
            let t = text(c, 9, Targets::default());
            t.len() as f64 / 500.0
        };
        assert!(average(9) > average(1) + 1.0);
    }

    #[test]
    fn custom_text() {
        let c = config(Content::Custom(1), Limit::Text);
        let mut g = Generator::new(c.clone(), 1, Targets::default(), Some("one two\nthree".into()));
        assert_eq!(g.initial(), "one two\nthree");
        let c = TestConfig { limit: Limit::Words(5), ..c };
        let mut g = Generator::new(c.clone(), 1, Targets::default(), Some("one two\nthree".into()));
        assert_eq!(g.initial(), "one two\nthree\none two");
        let empty = TestConfig { limit: Limit::Seconds(30), ..c };
        assert_eq!(Generator::new(empty, 1, Targets::default(), None).initial(), "");
    }
}

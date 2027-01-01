//! What a session was configured to be, and the summary kept for every stored session.

use serde::{Deserialize, Serialize};

use crate::content::{CodeLang, Language};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Test,
    Practice,
    Accuracy,
    Speed,
    Endurance,
    Burst,
    Adaptive,
    Assessment,
}

impl Mode {
    pub const ALL: [Self; 8] = [
        Self::Test,
        Self::Practice,
        Self::Accuracy,
        Self::Speed,
        Self::Endurance,
        Self::Burst,
        Self::Adaptive,
        Self::Assessment,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Test => "Test",
            Self::Practice => "Practice",
            Self::Accuracy => "Accuracy",
            Self::Speed => "Speed",
            Self::Endurance => "Endurance",
            Self::Burst => "Burst",
            Self::Adaptive => "Adaptive",
            Self::Assessment => "Assessment",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Content {
    #[default]
    Common,
    Advanced,
    /// Any word from the full dictionary.
    Random,
    /// Pronounceable words that do not exist.
    Invented,
    Sentences,
    Paragraphs,
    Numbers,
    Symbols,
    Alphanumeric,
    Mixed,
    /// Real words chosen for the typist's weak keys and combinations.
    Weak,
    /// Repetition of the given keys or combinations.
    Drill(Vec<String>),
    Code(CodeLang),
    /// A saved exercise.
    Custom(i64),
}

impl Content {
    pub const SIMPLE: [Self; 11] = [
        Self::Common,
        Self::Advanced,
        Self::Random,
        Self::Invented,
        Self::Sentences,
        Self::Paragraphs,
        Self::Numbers,
        Self::Symbols,
        Self::Alphanumeric,
        Self::Mixed,
        Self::Weak,
    ];

    pub fn label(&self) -> String {
        match self {
            Self::Common => "Common words".into(),
            Self::Advanced => "Advanced vocabulary".into(),
            Self::Random => "Random words".into(),
            Self::Invented => "Invented words".into(),
            Self::Sentences => "Sentences".into(),
            Self::Paragraphs => "Paragraphs".into(),
            Self::Numbers => "Numbers".into(),
            Self::Symbols => "Symbols".into(),
            Self::Alphanumeric => "Alphanumeric strings".into(),
            Self::Mixed => "Mixed".into(),
            Self::Weak => "Weak keys".into(),
            Self::Drill(tokens) => format!("Drill {}", tokens.join(" ")),
            Self::Code(lang) => lang.label().into(),
            Self::Custom(_) => "Custom text".into(),
        }
    }

    /// Word-based content that the punctuation, capital, number and symbol options apply to.
    pub fn takes_modifiers(&self) -> bool {
        matches!(
            self,
            Self::Common | Self::Advanced | Self::Random | Self::Invented | Self::Weak
        )
    }

    /// Category used by the history and progress filters.
    pub fn family(&self) -> String {
        match self {
            Self::Drill(_) => "Drills".into(),
            Self::Code(_) => "Code".into(),
            other => other.label(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Limit {
    Seconds(u32),
    Words(u32),
    /// Until the end of the text.
    Text,
}

impl Default for Limit {
    fn default() -> Self {
        Self::Seconds(60)
    }
}

impl Limit {
    pub fn label(self) -> String {
        match self {
            Self::Seconds(s) if s >= 120 && s % 60 == 0 => format!("{} min", s / 60),
            Self::Seconds(s) => format!("{s} s"),
            Self::Words(n) => format!("{n} words"),
            Self::Text => "Full text".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct TestConfig {
    pub mode: Mode,
    pub content: Content,
    pub limit: Limit,
    pub punctuation: bool,
    pub capitals: bool,
    pub numbers: bool,
    pub symbols: bool,
    pub no_backspace: bool,
    /// The cursor waits for the right character.
    pub strict: bool,
    /// Hide correctness while typing.
    pub blind: bool,
    /// Show a marker that moves at the target speed.
    pub pace: bool,
    /// Prefer words with weak keys.
    pub weak_focus: bool,
    pub language: Language,
    /// 1 to 10. Used by weak-key, mixed and adaptive content.
    pub difficulty: u8,
    /// Accuracy in percent needed to pass. Zero means none.
    pub min_accuracy: u8,
}

impl TestConfig {
    /// Sessions with the same key are comparable and share a personal record.
    pub fn key(&self) -> String {
        let content = match &self.content {
            Content::Custom(id) => format!("custom:{id}"),
            c => c.label().to_lowercase(),
        };
        let mut key = format!("{content}|{}|{}", self.limit.label(), self.language.label());
        let modifiers = self.content.takes_modifiers();
        for (on, name) in [
            (self.punctuation && modifiers, "punctuation"),
            (self.capitals && modifiers, "capitals"),
            (self.numbers && modifiers, "numbers"),
            (self.symbols && modifiers, "symbols"),
            (self.weak_focus, "weak"),
            (self.no_backspace, "no backspace"),
            (self.strict, "strict"),
            (self.blind, "blind"),
        ] {
            if on {
                key.push('|');
                key.push_str(name);
            }
        }
        if matches!(self.content, Content::Weak | Content::Mixed) {
            key.push_str(&format!("|level {}", self.difficulty));
        }
        key
    }

    pub fn label(&self) -> String {
        let mut extras: Vec<&str> = Vec::new();
        if self.content.takes_modifiers() {
            for (on, name) in [
                (self.punctuation, "punctuation"),
                (self.capitals, "capitals"),
                (self.numbers, "numbers"),
                (self.symbols, "symbols"),
            ] {
                if on {
                    extras.push(name);
                }
            }
        }
        for (on, name) in [
            (self.weak_focus, "weak keys"),
            (self.no_backspace, "no backspace"),
            (self.strict, "strict"),
            (self.blind, "blind"),
        ] {
            if on {
                extras.push(name);
            }
        }
        let mut label = format!("{}, {}", self.content.label(), self.limit.label());
        if !extras.is_empty() {
            label.push_str(" with ");
            label.push_str(&extras.join(", "));
        }
        label
    }
}

/// One row of the history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub id: i64,
    /// Unix seconds.
    pub started_at: i64,
    pub config: TestConfig,
    pub layout: String,
    /// Keys and combinations an adaptive session was built around.
    pub targets: Vec<String>,
    pub completed: bool,
    /// Eligible for records, averages and achievements.
    pub ranked: bool,
    pub wpm: f64,
    pub raw_wpm: f64,
    pub accuracy: f64,
    pub consistency: Option<f64>,
    pub duration_s: f64,
    pub attempts: u32,
    pub errors: u32,
    pub backspaces: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_separate_incomparable_tests() {
        let base = TestConfig::default();
        let mut keys = vec![base.key()];
        for c in [
            TestConfig { punctuation: true, ..base.clone() },
            TestConfig { limit: Limit::Words(60), ..base.clone() },
            TestConfig { content: Content::Custom(3), ..base.clone() },
            TestConfig { no_backspace: true, ..base.clone() },
            TestConfig { language: Language::German, ..base.clone() },
        ] {
            keys.push(c.key());
        }
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }

    #[test]
    fn irrelevant_options_do_not_split_records() {
        let a = TestConfig { content: Content::Numbers, ..Default::default() };
        let b = TestConfig { punctuation: true, ..a.clone() };
        assert_eq!(a.key(), b.key());
    }

    #[test]
    fn config_survives_json() {
        let c = TestConfig {
            content: Content::Code(CodeLang::Cpp),
            limit: Limit::Text,
            strict: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<TestConfig>(&json).unwrap(), c);
        assert_eq!(serde_json::from_str::<TestConfig>("{}").unwrap(), TestConfig::default());
    }
}

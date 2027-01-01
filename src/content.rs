//! Bundled practice material. All of it was written for this project or is a plain word list.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Spanish,
    French,
    German,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::English, Self::Spanish, Self::French, Self::German];

    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Spanish",
            Self::French => "French",
            Self::German => "German",
        }
    }

    /// Words, roughly most frequent first.
    pub fn common_words(self) -> &'static [&'static str] {
        static LISTS: LazyLock<[Vec<&'static str>; 4]> = LazyLock::new(|| {
            [
                lines(include_str!("../assets/words/en-common.txt")),
                lines(include_str!("../assets/words/es.txt")),
                lines(include_str!("../assets/words/fr.txt")),
                lines(include_str!("../assets/words/de.txt")),
            ]
        });
        &LISTS[self as usize]
    }
}

pub fn advanced_words() -> &'static [&'static str] {
    static LIST: LazyLock<Vec<&'static str>> =
        LazyLock::new(|| lines(include_str!("../assets/words/en-advanced.txt")));
    &LIST
}

pub fn sentences() -> &'static [&'static str] {
    static LIST: LazyLock<Vec<&'static str>> =
        LazyLock::new(|| lines(include_str!("../assets/text/sentences.txt")));
    &LIST
}

pub fn paragraphs() -> &'static [&'static str] {
    static LIST: LazyLock<Vec<&'static str>> =
        LazyLock::new(|| lines(include_str!("../assets/text/paragraphs.txt")));
    &LIST
}

fn lines(text: &'static str) -> Vec<&'static str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeLang {
    #[default]
    Rust,
    C,
    Cpp,
    Python,
    Java,
    JavaScript,
    TypeScript,
    Html,
    Css,
    Sql,
    Json,
    Shell,
}

impl CodeLang {
    pub const ALL: [Self; 12] = [
        Self::Rust,
        Self::C,
        Self::Cpp,
        Self::Python,
        Self::Java,
        Self::JavaScript,
        Self::TypeScript,
        Self::Html,
        Self::Css,
        Self::Sql,
        Self::Json,
        Self::Shell,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Python => "Python",
            Self::Java => "Java",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Sql => "SQL",
            Self::Json => "JSON",
            Self::Shell => "Shell",
        }
    }

    pub fn snippets(self) -> Vec<&'static str> {
        let source = match self {
            Self::Rust => include_str!("../assets/code/rust.txt"),
            Self::C => include_str!("../assets/code/c.txt"),
            Self::Cpp => include_str!("../assets/code/cpp.txt"),
            Self::Python => include_str!("../assets/code/python.txt"),
            Self::Java => include_str!("../assets/code/java.txt"),
            Self::JavaScript => include_str!("../assets/code/javascript.txt"),
            Self::TypeScript => include_str!("../assets/code/typescript.txt"),
            Self::Html => include_str!("../assets/code/html.txt"),
            Self::Css => include_str!("../assets/code/css.txt"),
            Self::Sql => include_str!("../assets/code/sql.txt"),
            Self::Json => include_str!("../assets/code/json.txt"),
            Self::Shell => include_str!("../assets/code/shell.txt"),
        };
        source.split("\n%%\n").map(|s| s.trim_matches('\n')).collect()
    }
}

/// How line breaks and repeated spaces in custom text are treated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Whitespace {
    /// Everything becomes a single space.
    #[default]
    Collapse,
    /// Line breaks stay; spaces inside a line collapse.
    KeepLines,
    /// Keep all whitespace, including indentation and tabs.
    Exact,
}

impl Whitespace {
    pub const ALL: [Self; 3] = [Self::Collapse, Self::KeepLines, Self::Exact];

    pub fn label(self) -> &'static str {
        match self {
            Self::Collapse => "Single spaces",
            Self::KeepLines => "Keep line breaks",
            Self::Exact => "Keep everything",
        }
    }
}

/// Makes user text typeable: applies the whitespace rule, and replaces typographic characters
/// that ordinary keyboards cannot produce. Control characters are dropped.
pub fn prepare(text: &str, whitespace: Whitespace) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\u{201c}' | '\u{201d}' | '\u{201e}' => plain.push('"'),
            '\u{2018}' | '\u{2019}' => plain.push('\''),
            '\u{2013}' | '\u{2014}' => plain.push('-'),
            '\u{2026}' => plain.push_str("..."),
            '\u{a0}' | '\u{202f}' => plain.push(' '),
            '\r' => plain.push('\n'),
            '\u{feff}' => {}
            '\n' | '\t' => plain.push(c),
            c if c.is_control() => {}
            c => plain.push(c),
        }
    }
    let collapse = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    match whitespace {
        Whitespace::Collapse => collapse(&plain),
        Whitespace::KeepLines => {
            plain.lines().map(collapse).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
        }
        Whitespace::Exact => plain
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim_matches('\n')
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_material_is_present_and_typeable() {
        for l in Language::ALL {
            assert!(l.common_words().len() > 150, "{}", l.label());
        }
        assert!(advanced_words().len() > 250);
        assert!(sentences().len() >= 50 && paragraphs().len() >= 10);
        assert!(sentences().iter().chain(paragraphs()).all(|s| s.is_ascii()));
        for lang in CodeLang::ALL {
            let s = lang.snippets();
            assert_eq!(s.len(), 3, "{}", lang.label());
            assert!(s.iter().all(|s| s.is_ascii() && !s.contains('\r')));
        }
    }

    #[test]
    fn whitespace_rules() {
        let text = "a  b\r\n\tc \n\n";
        assert_eq!(prepare(text, Whitespace::Collapse), "a b c");
        assert_eq!(prepare(text, Whitespace::KeepLines), "a b\nc");
        assert_eq!(prepare(text, Whitespace::Exact), "a  b\n\tc");
        assert_eq!(prepare("“it’s”…\u{7}", Whitespace::Collapse), "\"it's\"...");
        assert_eq!(prepare(" \n ", Whitespace::Collapse), "");
    }
}

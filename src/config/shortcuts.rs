//! Configurable shortcuts such as `Ctrl+Comma` or the sequence `Tab, Enter`.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use eframe::egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Restart,
    Cancel,
    NewTest,
    Settings,
    Dashboard,
    Practice,
    Adaptive,
    Analytics,
    History,
    Fullscreen,
    Sidebar,
}

impl Action {
    pub const ALL: [Self; 11] = [
        Self::Restart,
        Self::Cancel,
        Self::NewTest,
        Self::Settings,
        Self::Dashboard,
        Self::Practice,
        Self::Adaptive,
        Self::Analytics,
        Self::History,
        Self::Fullscreen,
        Self::Sidebar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Restart => "Restart test",
            Self::Cancel => "Leave the current test",
            Self::NewTest => "Start a new test",
            Self::Settings => "Open settings",
            Self::Dashboard => "Dashboard",
            Self::Practice => "Practice",
            Self::Adaptive => "Adaptive training",
            Self::Analytics => "Keyboard analytics",
            Self::History => "History",
            Self::Fullscreen => "Toggle fullscreen",
            Self::Sidebar => "Toggle sidebar",
        }
    }

    fn default_binding(self) -> &'static str {
        match self {
            Self::Restart => "Tab, Enter",
            Self::Cancel => "Escape",
            Self::NewTest => "Ctrl+Enter",
            Self::Settings => "Ctrl+Comma",
            Self::Dashboard => "Ctrl+1",
            Self::Practice => "Ctrl+2",
            Self::Adaptive => "Ctrl+3",
            Self::Analytics => "Ctrl+4",
            Self::History => "Ctrl+5",
            Self::Fullscreen => "F11",
            Self::Sidebar => "Ctrl+B",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Chord {
    pub fn matches(&self, key: Key, m: Modifiers) -> bool {
        self.key == key && self.ctrl == m.command && self.shift == m.shift && self.alt == m.alt
    }

    /// Would type or edit text.
    fn is_typing(&self) -> bool {
        if self.ctrl || self.alt {
            return false;
        }
        let name = self.key.name();
        let function = name.len() > 1 && name.starts_with('F') && name[1..].parse::<u8>().is_ok();
        !function && !matches!(self.key, Key::Escape | Key::Tab)
    }
}

impl FromStr for Chord {
    type Err = BindingError;

    fn from_str(s: &str) -> Result<Self, BindingError> {
        let mut chord = Self { ctrl: false, shift: false, alt: false, key: Key::Escape };
        let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let name = parts.pop().unwrap_or_default();
        chord.key = Key::from_name(name).ok_or_else(|| BindingError::UnknownKey(name.into()))?;
        for part in parts {
            match part.to_lowercase().as_str() {
                "ctrl" | "cmd" => chord.ctrl = true,
                "shift" => chord.shift = true,
                "alt" => chord.alt = true,
                _ => return Err(BindingError::UnknownKey(part.into())),
            }
        }
        Ok(chord)
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(self.key.name())
    }
}

/// One chord, or two pressed in sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Binding {
    pub first: Chord,
    pub then: Option<Chord>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BindingError {
    #[error("\"{0}\" is not a known key")]
    UnknownKey(String),
    #[error("{0} would interfere with typing; add Ctrl or Alt, or use a function key")]
    Typing(String),
    #[error("{0} is already used for \"{1}\"")]
    Conflict(String, &'static str),
}

impl FromStr for Binding {
    type Err = BindingError;

    fn from_str(s: &str) -> Result<Self, BindingError> {
        let (first, then) = match s.split_once(", ") {
            Some((a, b)) => (a.parse()?, Some(b.parse()?)),
            None => (s.parse()?, None),
        };
        let binding = Self { first, then };
        if binding.first.is_typing() {
            return Err(BindingError::Typing(binding.to_string()));
        }
        Ok(binding)
    }
}

impl TryFrom<String> for Binding {
    type Error = BindingError;
    fn try_from(s: String) -> Result<Self, BindingError> {
        s.parse()
    }
}

impl From<Binding> for String {
    fn from(b: Binding) -> Self {
        b.to_string()
    }
}

impl fmt::Display for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.first)?;
        match self.then {
            Some(then) => write!(f, ", {then}"),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Shortcuts(BTreeMap<Action, Binding>);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(
            Action::ALL
                .into_iter()
                .filter_map(|a| Some((a, a.default_binding().parse().ok()?)))
                .collect(),
        )
    }
}

impl Shortcuts {
    pub fn get(&self, action: Action) -> Option<Binding> {
        self.0.get(&action).copied()
    }

    pub fn text(&self, action: Action) -> String {
        self.get(action).map_or_else(String::new, |b| b.to_string())
    }

    /// Changes a binding unless another action already uses it.
    pub fn set(&mut self, action: Action, binding: Binding) -> Result<(), BindingError> {
        for (other, used) in &self.0 {
            let overlaps = used.first == binding.first
                && (used.then.is_none() || binding.then.is_none() || used.then == binding.then);
            if *other != action && overlaps {
                return Err(BindingError::Conflict(binding.to_string(), other.label()));
            }
        }
        self.0.insert(action, binding);
        Ok(())
    }

    /// Adds defaults for missing actions and drops conflicting entries.
    pub fn repair(&mut self) {
        let old = std::mem::take(&mut self.0);
        for (action, binding) in old {
            let _ = self.set(action, binding);
        }
        for action in Action::ALL {
            if !self.0.contains_key(&action)
                && let Ok(binding) = action.default_binding().parse()
            {
                let _ = self.set(action, binding);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_complete_and_free_of_conflicts() {
        let d = Shortcuts::default();
        assert_eq!(d.0.len(), Action::ALL.len());
        let mut repaired = d.clone();
        repaired.repair();
        assert_eq!(d, repaired);
        assert_eq!(d.text(Action::Restart), "Tab, Enter");
    }

    #[test]
    fn typing_keys_are_refused() {
        assert!(matches!("A".parse::<Binding>(), Err(BindingError::Typing(_))));
        assert!(matches!("Shift+A".parse::<Binding>(), Err(BindingError::Typing(_))));
        assert!("F5".parse::<Binding>().is_ok() && "Ctrl+A".parse::<Binding>().is_ok());
        assert!(matches!("Ctrl+Nope".parse::<Binding>(), Err(BindingError::UnknownKey(_))));
    }

    #[test]
    fn conflicts_are_refused() {
        let mut s = Shortcuts::default();
        let e = s.set(Action::Practice, "Ctrl+1".parse().unwrap()).unwrap_err();
        assert!(matches!(e, BindingError::Conflict(_, "Dashboard")));
        assert!(s.set(Action::Practice, "Tab".parse().unwrap()).is_err());
        assert!(s.set(Action::Practice, "Ctrl+P".parse().unwrap()).is_ok());
    }

    #[test]
    fn bindings_round_trip() {
        for a in Action::ALL {
            let b = Shortcuts::default().get(a).unwrap();
            assert_eq!(b.to_string().parse::<Binding>().unwrap(), b);
        }
    }
}

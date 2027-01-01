//! Keyboard layouts, geometry and finger assignments.
//!
//! Finger data is an estimate: it follows the configured mapping, not observed fingers.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const ROW_LENGTHS: [usize; 4] = [13, 13, 11, 10];
/// Printable keys on an ANSI board, without space.
pub const KEY_COUNT: usize = 47;
/// Index of the space bar in per-key tables. The ISO key follows it.
pub const SPACE: usize = KEY_COUNT;
pub const ISO_KEY: usize = KEY_COUNT + 1;

pub const FINGER_NAMES: [&str; 9] = [
    "Left little",
    "Left ring",
    "Left middle",
    "Left index",
    "Right index",
    "Right middle",
    "Right ring",
    "Right little",
    "Thumb",
];
const DEFAULT_FINGERS: [&[u8]; 4] = [
    &[0, 0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7],
];

/// Key names reported by the window system, in the order of the key table.
const PHYSICAL: [&str; KEY_COUNT + 2] = [
    "Backtick",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "0",
    "Minus",
    "Equals", //
    "Q",
    "W",
    "E",
    "R",
    "T",
    "Y",
    "U",
    "I",
    "O",
    "P",
    "OpenBracket",
    "CloseBracket",
    "Backslash", //
    "A",
    "S",
    "D",
    "F",
    "G",
    "H",
    "J",
    "K",
    "L",
    "Semicolon",
    "Quote", //
    "Z",
    "X",
    "C",
    "V",
    "B",
    "N",
    "M",
    "Comma",
    "Period",
    "Slash", //
    "Space",
    "IntlBackslash",
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LayoutError {
    #[error("the layout needs a name")]
    Unnamed,
    #[error("row {row} needs {expected} keys, found {found}")]
    RowLength { row: usize, expected: usize, found: usize },
    #[error("'{0}' appears on two keys")]
    Duplicate(char),
    #[error("row {0} contains a space or control character")]
    Blank(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutDef {
    pub name: String,
    /// Characters without Shift, one string per row: number, top, home and bottom.
    pub base: [String; 4],
    /// The same keys with Shift.
    pub shift: [String; 4],
    /// The extra ISO key beside left Shift: without and with Shift.
    #[serde(default)]
    pub iso: Option<(char, char)>,
}

impl LayoutDef {
    fn of(name: &str, base: [&str; 4], shift: [&str; 4], iso: Option<(char, char)>) -> Self {
        Self { name: name.into(), base: base.map(Into::into), shift: shift.map(Into::into), iso }
    }

    pub fn validate(&self) -> Result<(), LayoutError> {
        if self.name.trim().is_empty() {
            return Err(LayoutError::Unnamed);
        }
        let mut seen = std::collections::HashSet::new();
        for rows in [&self.base, &self.shift] {
            for (row, (keys, expected)) in rows.iter().zip(ROW_LENGTHS).enumerate() {
                let found = keys.chars().count();
                if found != expected {
                    return Err(LayoutError::RowLength { row: row + 1, expected, found });
                }
                for c in keys.chars() {
                    if c.is_whitespace() || c.is_control() {
                        return Err(LayoutError::Blank(row + 1));
                    }
                    if !seen.insert(c) {
                        return Err(LayoutError::Duplicate(c));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The layouts that ship with the application.
pub fn builtin() -> Vec<LayoutDef> {
    const NUM: &str = "`1234567890-=";
    const NUM_SHIFT: &str = "~!@#$%^&*()_+";
    vec![
        LayoutDef::of(
            "QWERTY",
            [NUM, "qwertyuiop[]\\", "asdfghjkl;'", "zxcvbnm,./"],
            [NUM_SHIFT, "QWERTYUIOP{}|", "ASDFGHJKL:\"", "ZXCVBNM<>?"],
            None,
        ),
        LayoutDef::of(
            "AZERTY",
            ["²&é\"'(-è_çà)=", "azertyuiop^$*", "qsdfghjklmù", "wxcvbn,;:!"],
            ["~1234567890°+", "AZERTYUIOP¨£µ", "QSDFGHJKLM%", "WXCVBN?./§"],
            Some(('<', '>')),
        ),
        LayoutDef::of(
            "Dvorak",
            ["`1234567890[]", "',.pyfgcrl/=\\", "aoeuidhtns-", ";qjkxbmwvz"],
            ["~!@#$%^&*(){}", "\"<>PYFGCRL?+|", "AOEUIDHTNS_", ":QJKXBMWVZ"],
            None,
        ),
        LayoutDef::of(
            "Colemak",
            [NUM, "qwfpgjluy;[]\\", "arstdhneio'", "zxcvbkm,./"],
            [NUM_SHIFT, "QWFPGJLUY:{}|", "ARSTDHNEIO\"", "ZXCVBKM<>?"],
            None,
        ),
        LayoutDef::of(
            "Colemak-DH",
            [NUM, "qwfpbjluy;[]\\", "arstgmneio'", "zxcdvkh,./"],
            [NUM_SHIFT, "QWFPBJLUY:{}|", "ARSTGMNEIO\"", "ZXCDVKH<>?"],
            None,
        ),
    ]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Geometry {
    #[default]
    Staggered,
    Ortholinear,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub base: char,
    pub shift: char,
    pub finger: u8,
    /// Left edge, top edge and width in key units.
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

impl Key {
    pub fn is_left(&self) -> bool {
        self.finger < 4
    }
}

/// A layout with resolved positions and fingers.
#[derive(Clone, Debug)]
pub struct Keyboard {
    pub name: String,
    /// The printable keys, then space, then the ISO key when the layout has one.
    pub keys: Vec<Key>,
}

/// How two consecutive characters are typed under the configured finger mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Transition {
    Repeat,
    SameFinger,
    SameHand,
    AlternatingHands,
}

impl Transition {
    pub const ALL: [Self; 4] =
        [Self::Repeat, Self::SameFinger, Self::SameHand, Self::AlternatingHands];

    pub fn label(self) -> &'static str {
        match self {
            Self::Repeat => "Repeated key",
            Self::SameFinger => "Same finger",
            Self::SameHand => "Same hand",
            Self::AlternatingHands => "Alternating hands",
        }
    }
}

impl Keyboard {
    /// `fingers` overrides the default assignment per key index; missing entries use the default.
    pub fn new(def: &LayoutDef, geometry: Geometry, fingers: &[u8]) -> Self {
        let offsets = match geometry {
            Geometry::Staggered => [0.0, 1.5, 1.75, 2.25],
            Geometry::Ortholinear => [0.0, 1.0, 1.0, 1.0],
        };
        let mut keys = Vec::with_capacity(ISO_KEY + 1);
        for row in 0..4 {
            let pairs = def.base[row].chars().zip(def.shift[row].chars());
            for (col, (base, shift)) in pairs.enumerate() {
                let wide = geometry == Geometry::Staggered && row == 1 && col == 12;
                keys.push(Key {
                    base,
                    shift,
                    finger: DEFAULT_FINGERS[row].get(col).copied().unwrap_or(7),
                    x: offsets[row] + col as f32,
                    y: row as f32,
                    w: if wide { 1.5 } else { 1.0 },
                });
            }
        }
        keys.push(Key { base: ' ', shift: ' ', finger: 8, x: 4.0, y: 4.0, w: 6.0 });
        if let Some((base, shift)) = def.iso {
            keys.push(Key { base, shift, finger: 0, x: offsets[3] - 1.0, y: 3.0, w: 1.0 });
        }
        for (key, finger) in keys.iter_mut().zip(fingers) {
            key.finger = (*finger).min(8);
        }
        Self { name: def.name.clone(), keys }
    }

    /// Key index for a character, and whether it needs Shift.
    pub fn find(&self, c: char) -> Option<(usize, bool)> {
        self.keys.iter().enumerate().find_map(|(i, k)| {
            if k.base == c {
                Some((i, false))
            } else if k.shift == c {
                Some((i, true))
            } else {
                None
            }
        })
    }

    fn center(&self, i: usize) -> (f32, f32) {
        let k = &self.keys[i];
        (k.x + k.w / 2.0, k.y)
    }

    /// Distance between key centres, in key widths.
    pub fn distance(&self, a: usize, b: usize) -> f32 {
        let ((ax, ay), (bx, by)) = (self.center(a), self.center(b));
        (ax - bx).hypot(ay - by)
    }

    pub fn adjacent(&self, a: char, b: char) -> bool {
        match (self.find(a), self.find(b)) {
            (Some((a, _)), Some((b, _))) => {
                a != b && a != SPACE && b != SPACE && self.distance(a, b) < 1.3
            }
            _ => false,
        }
    }

    pub fn transition(&self, a: char, b: char) -> Option<Transition> {
        let ((i, _), (j, _)) = (self.find(a)?, self.find(b)?);
        let (ka, kb) = (&self.keys[i], &self.keys[j]);
        Some(if i == j {
            Transition::Repeat
        } else if ka.finger == kb.finger {
            Transition::SameFinger
        } else if ka.is_left() == kb.is_left() {
            Transition::SameHand
        } else {
            Transition::AlternatingHands
        })
    }

    /// Characters on the home row, for learning a new layout.
    pub fn row_letters(&self, row: usize) -> String {
        self.keys
            .iter()
            .filter(|k| k.y as usize == row && k.base.is_alphabetic())
            .map(|k| k.base)
            .collect()
    }
}

/// Key index for a physical key name.
pub fn physical_index(name: &str) -> Option<usize> {
    PHYSICAL.iter().position(|p| *p == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboard(name: &str) -> Keyboard {
        let def = builtin().into_iter().find(|l| l.name == name).unwrap();
        Keyboard::new(&def, Geometry::Staggered, &[])
    }

    #[test]
    fn builtin_layouts_are_valid() {
        for layout in builtin() {
            assert_eq!(layout.validate(), Ok(()), "{}", layout.name);
            let k = Keyboard::new(&layout, Geometry::Staggered, &[]);
            assert_eq!(k.keys.len(), KEY_COUNT + 1 + usize::from(layout.iso.is_some()));
            for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
                assert!(k.find(c).is_some(), "{} lacks {c}", layout.name);
            }
        }
    }

    #[test]
    fn invalid_layouts_are_rejected() {
        let mut l = builtin().remove(0);
        l.base[1] = "qwe".into();
        assert!(matches!(l.validate(), Err(LayoutError::RowLength { row: 2, .. })));
        let mut l = builtin().remove(0);
        l.base[3] = "zxcvbnm,.z".into();
        assert_eq!(l.validate(), Err(LayoutError::Duplicate('z')));
    }

    #[test]
    fn adjacency_follows_the_layout() {
        assert!(keyboard("QWERTY").adjacent('o', 'p'));
        assert!(!keyboard("QWERTY").adjacent('a', 'p'));
        assert!(!keyboard("Dvorak").adjacent('o', 'p'));
    }

    #[test]
    fn transitions() {
        let k = keyboard("QWERTY");
        assert_eq!(k.transition('e', 'd'), Some(Transition::SameFinger));
        assert_eq!(k.transition('t', 'h'), Some(Transition::AlternatingHands));
        assert_eq!(k.transition('l', 'l'), Some(Transition::Repeat));
        assert_eq!(k.transition('a', 's'), Some(Transition::SameHand));
        assert_eq!(k.transition('a', '✓'), None);
    }

    #[test]
    fn finger_overrides_apply() {
        let def = &builtin()[0];
        let k = Keyboard::new(def, Geometry::Ortholinear, &[5]);
        assert_eq!((k.keys[0].finger, k.keys[1].finger), (5, 0));
        assert_eq!(physical_index("Q"), Some(13));
        assert_eq!(k.row_letters(2), "asdfghjkl");
    }
}

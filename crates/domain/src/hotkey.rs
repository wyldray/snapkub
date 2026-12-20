//! The capture key, as people read it: `PrtScn`, `Ctrl + Shift + S`.

use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    PrintScreen,
    Pause,
    ScrollLock,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1 to F24.
    Function(u8),
    /// An upper-case letter or a digit.
    Character(char),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Modifiers {
    const CTRL: Self = Self {
        ctrl: true,
        alt: false,
        shift: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    modifiers: Modifiers,
    key: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    #[error("this key cannot be a capture key")]
    UnknownKey,
    #[error("a key that people type with needs Ctrl or Alt, or typing would set off a capture")]
    NeedsModifier,
    #[error("every other program uses this combination")]
    UsedEverywhere,
}

/// With Ctrl alone these copy, paste, save, undo and so on. A capture key is taken away from every
/// program, so none of them would work anywhere.
const EVERYDAY: &str = "ACFNOPSTVWXYZ";

const NAMED: [(Key, &str); 8] = [
    (Key::PrintScreen, "PrtScn"),
    (Key::Pause, "Pause"),
    (Key::ScrollLock, "ScrLk"),
    (Key::Insert, "Insert"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::PageUp, "PgUp"),
    (Key::PageDown, "PgDn"),
];

impl Hotkey {
    pub const PRINT_SCREEN: Self = Self {
        modifiers: Modifiers {
            ctrl: false,
            alt: false,
            shift: false,
        },
        key: Key::PrintScreen,
    };

    pub fn new(modifiers: Modifiers, key: Key) -> Result<Self, HotkeyError> {
        match key {
            Key::Function(n) if !(1..=24).contains(&n) => Err(HotkeyError::UnknownKey),
            Key::Character(c) if !(c.is_ascii_uppercase() || c.is_ascii_digit()) => {
                Err(HotkeyError::UnknownKey)
            }
            // Taken away from every program, these would be missed while typing.
            Key::Character(_)
            | Key::Insert
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
                if !(modifiers.ctrl || modifiers.alt) =>
            {
                Err(HotkeyError::NeedsModifier)
            }
            Key::Character(c) if modifiers == Modifiers::CTRL && EVERYDAY.contains(c) => {
                Err(HotkeyError::UsedEverywhere)
            }
            // Closes windows.
            Key::Function(4) if modifiers.alt => Err(HotkeyError::UsedEverywhere),
            _ => Ok(Self { modifiers, key }),
        }
    }

    pub fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    pub fn key(self) -> Key {
        self.key
    }
}

impl Default for Hotkey {
    fn default() -> Self {
        Self::PRINT_SCREEN
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Function(n) => write!(f, "F{n}"),
            Self::Character(c) => write!(f, "{c}"),
            named => f.write_str(
                NAMED
                    .iter()
                    .find(|(k, _)| k == named)
                    .map_or("", |(_, name)| name),
            ),
        }
    }
}

impl FromStr for Key {
    type Err = HotkeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Some((key, _)) = NAMED.iter().find(|(_, n)| n.eq_ignore_ascii_case(s)) {
            return Ok(*key);
        }
        let mut chars = s.chars();
        match (chars.next(), chars.as_str()) {
            (Some(c), "") if c.is_ascii_alphanumeric() => {
                Ok(Self::Character(c.to_ascii_uppercase()))
            }
            (Some('F' | 'f'), n) => n
                .parse()
                .map(Self::Function)
                .map_err(|_| HotkeyError::UnknownKey),
            _ => Err(HotkeyError::UnknownKey),
        }
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.modifiers;
        for (on, name) in [(m.ctrl, "Ctrl"), (m.alt, "Alt"), (m.shift, "Shift")] {
            if on {
                write!(f, "{name} + ")?;
            }
        }
        self.key.fmt(f)
    }
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut modifiers = Modifiers::default();
        let mut parts = s.split('+').map(str::trim).peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return Self::new(modifiers, part.parse()?);
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" => modifiers.ctrl = true,
                "alt" => modifiers.alt = true,
                "shift" => modifiers.shift = true,
                _ => return Err(HotkeyError::UnknownKey),
            }
        }
        Err(HotkeyError::UnknownKey)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_reads_back_as_it_was_written() {
        for text in [
            "PrtScn",
            "Ctrl + Shift + S",
            "Alt + 4",
            "F12",
            "Ctrl + PgUp",
        ] {
            assert_eq!(text.parse::<Hotkey>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn a_plain_letter_is_refused() {
        assert_eq!("S".parse::<Hotkey>(), Err(HotkeyError::NeedsModifier));
        assert_eq!(
            "Shift + S".parse::<Hotkey>(),
            Err(HotkeyError::NeedsModifier)
        );
        assert!("Ctrl + Shift + S".parse::<Hotkey>().is_ok());
    }

    #[test]
    fn combinations_every_program_needs_are_refused() {
        for text in ["Ctrl + C", "Ctrl + V", "Alt + F4"] {
            assert_eq!(
                text.parse::<Hotkey>(),
                Err(HotkeyError::UsedEverywhere),
                "{text}"
            );
        }
        for text in ["Ctrl + Alt + C", "Ctrl + F4", "Ctrl + 1"] {
            assert!(text.parse::<Hotkey>().is_ok(), "{text}");
        }
    }

    #[test]
    fn rubbish_is_refused() {
        for text in [
            "",
            "+",
            "Ctrl +",
            "Hyper + S",
            "F0",
            "F25",
            "F999",
            "ก",
            "Ctrl + ก",
        ] {
            assert!(text.parse::<Hotkey>().is_err(), "{text}");
        }
    }
}

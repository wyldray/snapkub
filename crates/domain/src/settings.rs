//! What a person can change, and the little the app remembers about them.

use std::time::Duration;

use crate::{document::Choices, hotkey::Hotkey};

/// How long the app waits before the screen freezes, so that people can open a menu first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delay {
    Three,
    #[default]
    Five,
    Ten,
}

impl Delay {
    pub const ALL: [Self; 3] = [Self::Three, Self::Five, Self::Ten];

    pub const fn seconds(self) -> u8 {
        match self {
            Self::Three => 3,
            Self::Five => 5,
            Self::Ten => 10,
        }
    }

    pub fn from_seconds(seconds: u64) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|d| u64::from(d.seconds()) == seconds)
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(self.seconds().into())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub hotkey: Hotkey,
    /// Whether the first-run page has been seen.
    pub welcomed: bool,
    /// The app switched Snipping Tool off Print Screen, and gives the key back when it no longer
    /// uses it.
    pub took_print_screen: bool,
    /// The wait that people chose last.
    pub delay: Delay,
    /// The editor takes all of the screen.
    pub editor_fills_screen: bool,
    /// How marks looked last.
    pub choices: Choices,
}

//! What a person can change, and the little the app remembers about them.

use crate::{document::Choices, hotkey::Hotkey};

/// The overlay explains itself this many times, then only when the pointer rests.
pub const TIPS_AT_FIRST: u8 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub hotkey: Hotkey,
    /// How many more captures show the hint strip from the start.
    pub tips_left: u8,
    /// Whether the first-run page has been seen.
    pub welcomed: bool,
    /// How marks looked last.
    pub choices: Choices,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: Hotkey::default(),
            tips_left: TIPS_AT_FIRST,
            welcomed: false,
            choices: Choices::default(),
        }
    }
}

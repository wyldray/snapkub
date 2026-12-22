//! What a person can change, and the little the app remembers about them.

use crate::{document::Choices, hotkey::Hotkey};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub hotkey: Hotkey,
    /// Whether the first-run page has been seen.
    pub welcomed: bool,
    /// The app switched Snipping Tool off Print Screen, and gives the key back when it no longer
    /// uses it.
    pub took_print_screen: bool,
    /// The editor takes all of the screen.
    pub editor_fills_screen: bool,
    /// How marks looked last.
    pub choices: Choices,
}

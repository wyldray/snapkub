//! What the windows of a capture cannot do themselves.

use domain::document::Choices;

/// Why something did not work and what to do about it, in words for people.
pub type Notice = &'static str;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Capture,
    /// Begin with these the next time, also after a restart.
    Keep(Choices),
    /// The next editors take all of the screen, or not, also after a restart.
    FillScreen(bool),
    /// Say this next to the clock.
    Tell(String),
    /// Nothing unsaved is left in the way of ending the app.
    Quit,
}

pub fn tell(asks: &mut Vec<Ask>, words: Notice) {
    asks.push(Ask::Tell(words.to_owned()));
}

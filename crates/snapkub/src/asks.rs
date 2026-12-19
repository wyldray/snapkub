//! What the windows of a capture cannot do themselves.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Capture,
    /// Say this next to the clock.
    Tell(String),
}

//! What people chose last for marks that can look one way or another. The next mark begins with it, on
//! the next picture too.

use super::{
    badge::Badge,
    course::Bend,
    figure::Figure,
    head::Head,
    icon::Icon,
    line::Line,
    mark::{Lettering, Swatch},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub colour: Swatch,
    /// The highlighter has its own colour: one that is good for an arrow hides the words below.
    pub highlight: Swatch,
    pub letters: Lettering,
    /// For every mark that is drawn with a line.
    pub line: Line,
    pub head: Head,
    pub bend: Bend,
    pub badge: Badge,
    pub figure: Figure,
    /// Whether figures are full of colour, or only a line.
    pub is_filled: bool,
    /// `None` until people choose one for the first time.
    pub icon: Option<Icon>,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            colour: Swatch::default(),
            highlight: Swatch::Yellow,
            letters: Lettering::default(),
            line: Line::default(),
            head: Head::default(),
            bend: Bend::default(),
            badge: Badge::default(),
            figure: Figure::default(),
            is_filled: false,
            icon: None,
        }
    }
}

//! What people chose last for marks that can look one way or another. The next mark begins with it, on
//! the next picture too.

use super::{
    badge::Badge, course::Bend, figure::Figure, head::Head, icon::Icon, line::Line, mark::FontName,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// `None` is the app's own font.
    pub font: Option<FontName>,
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

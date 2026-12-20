//! What people chose last for marks that can look one way or another. The next mark begins with it, on
//! the next picture too.

use super::{badge::Badge, mark::FontName};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// `None` is the app's own font.
    pub font: Option<FontName>,
    pub badge: Badge,
}

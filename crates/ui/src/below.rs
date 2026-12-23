//! The line under a row of buttons: what went wrong, and what people can do about it.

use domain::geometry::DipRect;

use crate::{
    icons,
    painter::{Align, Painter, Type},
    theme::Theme,
};

/// How much taller a panel gets with it.
pub const HEIGHT: f32 = 40.0;
pub const STYLE: Type = Type::regular(14.0);
/// The row above has room left at its lower end.
const UP: f32 = 6.0;
const ICON: f32 = 22.0;

/// Where it is on a panel.
#[derive(Clone, Copy, Debug)]
pub struct Below {
    /// Where the row above ends.
    pub row: f32,
    /// Where the icon begins.
    pub icon: f32,
    /// Where the words begin, and where they have to end.
    pub words: f32,
    pub right: f32,
}

impl Below {
    /// Where the words are.
    pub const fn place(&self) -> DipRect {
        let (x, y) = (self.words, self.row - UP);
        DipRect::new(x, y, self.right - x, HEIGHT)
    }

    pub fn paint(&self, icon: &str, words: &str, p: &Painter, theme: &Theme) {
        let place = self.place();
        let y = place.centre().y - ICON / 2.0;
        let square = DipRect::new(self.icon, y, ICON, ICON);
        let ink = theme.snap_text;
        p.icon(icon, icons::VIEW, square, icons::STROKE, ink);
        p.text(words, place, STYLE, Align::Left, theme.ink);
    }
}

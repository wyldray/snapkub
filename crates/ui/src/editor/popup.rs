//! What opens above the bar: the list of fonts or the icons.

use std::time::Instant;

use domain::geometry::DipPoint;

use super::{
    EditorCommand,
    font_list::{self, FontList},
    icon_grid::{self, IconGrid},
    plan::{Plan, Tray},
};
use crate::{inbox::KeyPress, painter::Painter, panel::Control, theme::Theme};

/// Windows' numbers for the keys that work here.
pub mod keys {
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESC: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
}

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Nothing,
    /// This was chosen.
    Take(EditorCommand),
    Close,
    /// It has no use for this key.
    NotMine,
}

pub enum Popup {
    Fonts(FontList),
    Icons(IconGrid),
}

impl Popup {
    /// The window has changed under it.
    pub fn lay(&mut self, plan: &Plan) {
        match self {
            Self::Fonts(list) => list.lay(plan.popup(Tray::Font, font_list::SIZE)),
            Self::Icons(grid) => grid.lay(plan.popup(Tray::Icon, icon_grid::SIZE)),
        }
    }

    pub fn contains(&self, at: DipPoint) -> bool {
        match self {
            Self::Fonts(list) => list.contains(at),
            Self::Icons(grid) => grid.contains(at),
        }
    }

    pub fn key(&mut self, key: KeyPress) -> Answer {
        match self {
            Self::Fonts(list) => list.key(key),
            Self::Icons(grid) => grid.key(key),
        }
    }

    pub fn turn_wheel(&mut self, notches: f32) {
        if let Self::Fonts(list) = self {
            list.turn_wheel(notches);
        }
    }

    /// Answers whether something moved, and whether it goes on.
    pub fn step(&mut self, now: Instant, calm: bool) -> (bool, bool) {
        match self {
            Self::Fonts(list) => list.step(now, calm),
            Self::Icons(_) => (false, false),
        }
    }

    pub fn controls(&self) -> Vec<Control<EditorCommand>> {
        match self {
            Self::Fonts(list) => list.controls().collect(),
            Self::Icons(grid) => grid.controls().collect(),
        }
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        match self {
            Self::Fonts(list) => list.paint(p, theme),
            Self::Icons(grid) => grid.paint(p, theme),
        }
    }

    /// What Enter would take.
    pub fn news(&self) -> Option<&str> {
        match self {
            Self::Fonts(list) => list.news(),
            Self::Icons(grid) => grid.news(),
        }
    }
}

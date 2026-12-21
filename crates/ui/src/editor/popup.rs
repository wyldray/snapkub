//! What opens above the bar: the list of fonts, the icons or the lines.

use std::time::Instant;

use domain::geometry::DipPoint;

use super::{
    EditorCommand,
    font_list::{self, FontList},
    icon_grid::{self, IconGrid},
    line_menu::{self, LineMenu},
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
    /// Belongs to the window, whatever is open in it.
    pub const F11: u16 = 0x7A;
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
    Lines(LineMenu),
}

impl Popup {
    /// The window has changed under it, and shows this `tray`.
    pub fn lay(&mut self, plan: &Plan, tray: Tray) {
        match self {
            Self::Fonts(list) => list.lay(plan.popup(plan.tray(tray), font_list::SIZE)),
            Self::Icons(grid) => grid.lay(plan.popup(plan.icons_button(), icon_grid::SIZE)),
            Self::Lines(menu) => {
                let size = line_menu::size(menu.offer());
                menu.lay(plan.popup(plan.line_button(tray), size));
            }
        }
    }

    pub fn contains(&self, at: DipPoint) -> bool {
        match self {
            Self::Fonts(list) => list.contains(at),
            Self::Icons(grid) => grid.contains(at),
            Self::Lines(menu) => menu.contains(at),
        }
    }

    pub fn key(&mut self, key: KeyPress) -> Answer {
        match self {
            Self::Fonts(list) => list.key(key),
            Self::Icons(grid) => grid.key(key),
            Self::Lines(menu) => menu.key(key),
        }
    }

    /// Answers with what the wheel chose, if it chooses something here.
    pub fn turn_wheel(&mut self, notches: f32) -> Option<EditorCommand> {
        match self {
            Self::Fonts(list) => {
                list.turn_wheel(notches);
                None
            }
            Self::Icons(_) => None,
            Self::Lines(menu) => menu.turn_wheel(notches),
        }
    }

    /// Answers whether something moved, and whether it goes on.
    pub fn step(&mut self, now: Instant, calm: bool) -> (bool, bool) {
        match self {
            Self::Fonts(list) => list.step(now, calm),
            Self::Icons(_) | Self::Lines(_) => (false, false),
        }
    }

    pub fn controls(&self) -> Vec<Control<EditorCommand>> {
        match self {
            Self::Fonts(list) => list.controls().collect(),
            Self::Icons(grid) => grid.controls().collect(),
            Self::Lines(menu) => menu.controls().collect(),
        }
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        match self {
            Self::Fonts(list) => list.paint(p, theme),
            Self::Icons(grid) => grid.paint(p, theme),
            Self::Lines(menu) => menu.paint(p, theme),
        }
    }

    /// What Enter would take.
    pub fn news(&self) -> Option<String> {
        match self {
            Self::Fonts(list) => list.news().map(str::to_owned),
            Self::Icons(grid) => grid.news().map(str::to_owned),
            Self::Lines(menu) => Some(menu.news()),
        }
    }
}

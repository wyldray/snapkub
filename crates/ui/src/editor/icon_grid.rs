//! The icons that open above the bar, all of them in sight at once.

use domain::{
    document::Icon,
    geometry::{DipPoint, DipRect, DipSize},
};

use super::{
    EditorCommand, look,
    popup::{Answer, keys},
};
use crate::{
    inbox::KeyPress,
    painter::Painter,
    panel::Control,
    strings::editor as words,
    theme::{SNAP, Theme, corner},
};

const COLUMNS: usize = 7;
const CELL: f32 = 44.0;
const PAD: f32 = 10.0;
pub const SIZE: DipSize = DipSize {
    w: COLUMNS as f32 * CELL + 2.0 * PAD,
    h: Icon::COUNT.div_ceil(COLUMNS) as f32 * CELL + 2.0 * PAD,
};

pub struct IconGrid {
    place: DipRect,
    now: Option<Icon>,
    /// The icon that Enter takes.
    at: usize,
}

impl IconGrid {
    /// Opens in `place` with the icon that is in use.
    pub fn new(now: Option<Icon>, place: DipRect) -> Self {
        let at = Icon::all().position(|icon| Some(icon) == now);
        Self {
            place,
            now,
            at: at.unwrap_or(0),
        }
    }

    /// The window has changed under it.
    pub fn lay(&mut self, place: DipRect) {
        self.place = place;
    }

    pub fn contains(&self, at: DipPoint) -> bool {
        self.place.contains(at)
    }

    pub fn key(&mut self, key: KeyPress) -> Answer {
        let last = Icon::COUNT - 1;
        let back = |by: usize| self.at.checked_sub(by).unwrap_or(self.at);
        let on = |by: usize| {
            Some(self.at + by)
                .filter(|to| *to <= last)
                .unwrap_or(self.at)
        };
        self.at = match key.code {
            keys::ESC => return Answer::Close,
            keys::ENTER | keys::SPACE => {
                let icon = Icon::all().nth(self.at).unwrap_or_default();
                return Answer::Take(EditorCommand::Icon(icon));
            }
            keys::LEFT => back(1),
            keys::RIGHT => on(1),
            keys::TAB if key.shift => back(1),
            keys::TAB => on(1),
            keys::UP => back(COLUMNS),
            keys::DOWN => on(COLUMNS),
            keys::HOME => 0,
            keys::END => last,
            _ => return Answer::NotMine,
        };
        Answer::Nothing
    }

    fn cell(&self, index: usize) -> DipRect {
        let (column, row) = (index % COLUMNS, index / COLUMNS);
        DipRect::new(
            self.place.x + PAD + column as f32 * CELL,
            self.place.y + PAD + row as f32 * CELL,
            CELL,
            CELL,
        )
    }

    pub fn controls(&self) -> impl Iterator<Item = Control<EditorCommand>> {
        let names = Icon::all().zip(words::ICONS).enumerate();
        names.map(|(i, (icon, name))| Control {
            within: Some(self.place),
            ..Control::plain(EditorCommand::Icon(icon), self.cell(i)).tip(name)
        })
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        look::paint_popup(p, self.place, theme);
        p.clipped(self.place, || {
            let now = Icon::all().position(|icon| Some(icon) == self.now);
            if let Some(now) = now {
                p.fill(self.cell(now), corner::BUTTON, SNAP);
            }
            if now != Some(self.at) {
                p.fill(self.cell(self.at), corner::BUTTON, SNAP.alpha(0.16));
            }
        });
    }

    /// The icon that Enter would take.
    pub fn news(&self) -> Option<&'static str> {
        words::ICONS.get(self.at).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(grid: &mut IconGrid, code: u16) -> Answer {
        grid.key(KeyPress {
            code,
            ..KeyPress::default()
        })
    }

    #[test]
    fn the_arrows_go_through_all_icons_and_never_leave_them() {
        let mut grid = IconGrid::new(Some(Icon::Cross), DipRect::default());
        assert_eq!(press(&mut grid, keys::LEFT), Answer::Nothing);
        press(&mut grid, keys::LEFT);
        press(&mut grid, keys::UP);
        let tick = Answer::Take(EditorCommand::Icon(Icon::Tick));
        assert_eq!(press(&mut grid, keys::ENTER), tick);
        press(&mut grid, keys::DOWN);
        let below = Answer::Take(EditorCommand::Icon(Icon::Cursor));
        assert_eq!(press(&mut grid, keys::ENTER), below);
        press(&mut grid, keys::END);
        press(&mut grid, keys::RIGHT);
        press(&mut grid, keys::DOWN);
        let last = Answer::Take(EditorCommand::Icon(Icon::Cart));
        assert_eq!(press(&mut grid, keys::ENTER), last);
        assert_eq!(grid.news(), words::ICONS.last().copied());
        assert_eq!(press(&mut grid, keys::ESC), Answer::Close);
        // The letters of the tools still belong to the tools.
        assert_eq!(press(&mut grid, 0x41), Answer::NotMine);
    }
}

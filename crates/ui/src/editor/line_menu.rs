//! What opens above the bar for lines: how thick they are and whether they have gaps. It stays open,
//! because people often change both.

use domain::{
    document::{Dash, Line, LineWidth, PEN_WIDTH},
    geometry::{DipPoint, DipRect, DipSize},
};

use super::{
    EditorCommand, choice, look,
    popup::{Answer, keys},
};
use crate::{
    inbox::KeyPress,
    painter::{Nib, Painter},
    panel::Control,
    strings::editor as words,
    theme::{Colour, SNAP, Theme, corner},
};

const CELL: DipSize = DipSize { w: 66.0, h: 44.0 };
const GAP: f32 = 4.0;
const PAD: f32 = 10.0;
/// How far a sample stays away from the sides of its button.
const INSET: f32 = 15.0;

pub struct LineMenu {
    place: DipRect,
    now: Line,
    has_dashes: bool,
    /// What Enter takes.
    at: usize,
}

/// As large as it has to be. Icons have no gaps in their lines.
pub fn size(has_dashes: bool) -> DipSize {
    let rows = if has_dashes { 2.0 } else { 1.0 };
    let columns = LineWidth::ALL.len() as f32;
    DipSize {
        w: columns * CELL.w + (columns - 1.0) * GAP + 2.0 * PAD,
        h: rows * CELL.h + (rows - 1.0) * GAP + 2.0 * PAD,
    }
}

impl LineMenu {
    /// Opens in `place` with the line that is in use.
    pub fn new(now: Line, has_dashes: bool, place: DipRect) -> Self {
        let at = LineWidth::ALL.iter().position(|width| *width == now.width);
        Self {
            place,
            now,
            has_dashes,
            at: at.unwrap_or(0),
        }
    }

    /// The window has changed under it.
    pub fn lay(&mut self, place: DipRect) {
        self.place = place;
    }

    pub fn has_dashes(&self) -> bool {
        self.has_dashes
    }

    /// People chose another line.
    pub fn show(&mut self, now: Line) {
        self.now = now;
    }

    pub fn contains(&self, at: DipPoint) -> bool {
        self.place.contains(at)
    }

    /// Everything to choose from, with its name and whether it is in use: widths first.
    fn choices(&self) -> impl Iterator<Item = (EditorCommand, &'static str, bool)> {
        let Line { width, dash } = self.now;
        let widths = LineWidth::ALL.into_iter().zip(words::WIDTHS);
        let widths = widths.map(move |(w, name)| (EditorCommand::Width(w), name, w == width));
        let dashes = Dash::ALL.into_iter().zip(words::DASHES);
        let dashes = dashes.map(move |(d, name)| (EditorCommand::Dash(d), name, d == dash));
        let count = if self.has_dashes { Dash::ALL.len() } else { 0 };
        widths.chain(dashes.take(count))
    }

    pub fn key(&mut self, key: KeyPress) -> Answer {
        const ROW: usize = LineWidth::ALL.len();
        let last = self.choices().count() - 1;
        let back = |by: usize| self.at.checked_sub(by).unwrap_or(self.at);
        let on = |by: usize| (self.at + by).min(last);
        self.at = match key.code {
            keys::ESC => return Answer::Close,
            keys::ENTER | keys::SPACE => {
                let chosen = self.choices().nth(self.at);
                return chosen.map_or(Answer::Nothing, |(command, ..)| Answer::Take(command));
            }
            keys::LEFT => back(1),
            keys::RIGHT => on(1),
            keys::TAB if key.shift => back(1),
            keys::TAB => on(1),
            keys::UP => back(ROW),
            keys::DOWN if self.at < ROW => on(ROW),
            keys::DOWN => self.at,
            keys::HOME => 0,
            keys::END => last,
            _ => return Answer::NotMine,
        };
        Answer::Nothing
    }

    fn cell(&self, index: usize) -> DipRect {
        let columns = LineWidth::ALL.len();
        let (column, row) = (index % columns, index / columns);
        DipRect::new(
            self.place.x + PAD + column as f32 * (CELL.w + GAP),
            self.place.y + PAD + row as f32 * (CELL.h + GAP),
            CELL.w,
            CELL.h,
        )
    }

    pub fn controls(&self) -> impl Iterator<Item = Control<EditorCommand>> {
        let all = self.choices().enumerate();
        all.map(|(i, (command, name, is_on))| Control {
            within: Some(self.place),
            ..choice(is_on, command, self.cell(i)).tip(name)
        })
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        look::paint_popup(p, self.place, theme);
        for (i, (.., is_on)) in self.choices().enumerate() {
            if is_on {
                p.fill(self.cell(i), corner::BUTTON, SNAP);
            } else if i == self.at {
                p.fill(self.cell(i), corner::BUTTON, SNAP.alpha(0.16));
            }
        }
    }

    /// What Enter would take.
    pub fn news(&self) -> Option<&'static str> {
        self.choices().nth(self.at).map(|(_, name, _)| name)
    }
}

/// Across the middle of `r`, the line as it will be on a picture that is shown `times` as large as it is.
pub fn paint_sample(p: &Painter, r: DipRect, line: Line, times: f32, ink: Colour) {
    let nib = Nib {
        width: PEN_WIDTH * line.width.times() * times,
        dash: line.dash,
    };
    let y = r.centre().y;
    let inset = INSET.min(r.w / 4.0);
    let ends = [r.x + inset, r.right() - inset].map(|x| DipPoint { x, y });
    p.line(&ends, nib, ink);
}

/// The sample on one of the buttons.
pub fn paint_choice(c: &Control<EditorCommand>, p: &Painter, ink: Colour) {
    let usual = Line::default();
    let line = match c.command {
        EditorCommand::Width(width) => Line { width, ..usual },
        EditorCommand::Dash(dash) => Line { dash, ..usual },
        _ => return,
    };
    paint_sample(p, c.place, line, 1.0, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(menu: &mut LineMenu, code: u16) -> Answer {
        menu.key(KeyPress {
            code,
            ..KeyPress::default()
        })
    }

    #[test]
    fn the_arrows_reach_every_line_and_never_leave_them() {
        let mut menu = LineMenu::new(Line::default(), true, DipRect::default());
        assert_eq!(menu.news(), Some(words::WIDTHS[1]));
        press(&mut menu, keys::LEFT);
        press(&mut menu, keys::LEFT);
        press(&mut menu, keys::UP);
        let thin = Answer::Take(EditorCommand::Width(LineWidth::Thin));
        assert_eq!(press(&mut menu, keys::ENTER), thin);
        press(&mut menu, keys::DOWN);
        press(&mut menu, keys::DOWN);
        let solid = Answer::Take(EditorCommand::Dash(Dash::Solid));
        assert_eq!(press(&mut menu, keys::ENTER), solid);
        press(&mut menu, keys::END);
        press(&mut menu, keys::RIGHT);
        let dotted = Answer::Take(EditorCommand::Dash(Dash::Dotted));
        assert_eq!(press(&mut menu, keys::ENTER), dotted);
        assert_eq!(press(&mut menu, keys::ESC), Answer::Close);
        // The letters of the tools still belong to the tools.
        assert_eq!(press(&mut menu, 0x41), Answer::NotMine);
    }

    #[test]
    fn icons_have_widths_only() {
        let mut menu = LineMenu::new(Line::default(), false, DipRect::default());
        assert_eq!(menu.controls().count(), LineWidth::ALL.len());
        press(&mut menu, keys::END);
        let heavy = Answer::Take(EditorCommand::Width(LineWidth::Heavy));
        assert_eq!(press(&mut menu, keys::ENTER), heavy);
        assert!(size(false).h < size(true).h);
    }
}

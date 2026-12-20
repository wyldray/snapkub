//! What opens above the bar for lines: how thick they are, what runs along them, and for arrows which way
//! they take and what is at their ends. It stays open, because people often change more than one of them.

use domain::{
    document::{Bend, Choices, Head, Line, LineStyle, LineWidth, PicPoint, PicRect},
    geometry::{DipPoint, DipRect, DipSize},
};

use super::{
    EditorCommand, centred, choice, look,
    popup::{Answer, keys},
};
use crate::{
    icons,
    inbox::KeyPress,
    painter::{Align, Painter, Type},
    panel::{Control, Kind},
    sheet,
    strings::editor as words,
    strokes,
    theme::{Colour, SNAP, Theme, WHITE, corner},
};

const COLUMNS: usize = 4;
const CELL: DipSize = DipSize { w: 66.0, h: 38.0 };
const GAP: f32 = 4.0;
/// Between two groups. The line that parts them is in the middle of it.
const SPLIT: f32 = 11.0;
const PAD: f32 = 10.0;
/// What is above each row of cells: two rows of styles, one of bends, two of heads.
const ABOVE: [f32; 5] = [SPLIT, GAP, SPLIT, SPLIT, GAP];

/// The row for the width.
const SLIDER: f32 = 38.0;
const STEP_BUTTON: f32 = 36.0;
const NUMBER: f32 = 34.0;
const KNOB: f32 = 9.0;
/// The track shows what it does: it is this high at its thin end and at its thick one.
const TRACK: [f32; 2] = [2.0, 14.0];
/// Widths that the keys for pages go at once.
const PAGE: f32 = 5.0;

/// Samples of thicker lines would hide what else there is to see.
const THICKEST_SAMPLE: f32 = 10.0;
/// How far a sample stays away from the sides of its place.
const INSET: f32 = 11.0;
/// How large a design unit is in a sample.
const UNIT: f32 = 0.56;

/// What there is to choose for a tool. Each one has all that the ones before it have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Offer {
    Widths,
    Styles,
    /// Bends and heads too.
    Arrows,
}

impl Offer {
    /// Rows of cells below the one for the width.
    fn rows(self) -> usize {
        match self {
            Self::Widths => 0,
            Self::Styles => 2,
            Self::Arrows => ABOVE.len(),
        }
    }
}

pub struct LineMenu {
    place: DipRect,
    now: Choices,
    offer: Offer,
    /// What the keys go to: first the width, then the cells.
    at: usize,
    /// Nobody has to see where the keys are before one was pressed.
    has_keys: bool,
    /// The pointer holds the knob.
    is_sliding: bool,
    /// How far the wheel has turned since the last change, in notches.
    turned: f32,
}

/// As large as it has to be.
pub fn size(offer: Offer) -> DipSize {
    DipSize {
        w: COLUMNS as f32 * (CELL.w + GAP) - GAP + 2.0 * PAD,
        h: top(offer.rows()) + PAD,
    }
}

/// How far below the top of the menu this many rows of cells end.
fn top(rows: usize) -> f32 {
    let gaps: f32 = ABOVE.iter().take(rows).sum();
    PAD + SLIDER + gaps + rows as f32 * CELL.h
}

impl LineMenu {
    /// Opens in `place` with what is in use.
    pub fn new(now: Choices, offer: Offer, place: DipRect) -> Self {
        Self {
            place,
            now,
            offer,
            at: 0,
            has_keys: false,
            is_sliding: false,
            turned: 0.0,
        }
    }

    /// The window has changed under it.
    pub fn lay(&mut self, place: DipRect) {
        self.place = place;
    }

    pub fn offer(&self) -> Offer {
        self.offer
    }

    /// People chose something else.
    pub fn show(&mut self, now: Choices) {
        self.now = now;
    }

    pub fn contains(&self, at: DipPoint) -> bool {
        self.place.contains(at)
    }

    // The width

    fn slider(&self) -> DipRect {
        let r = self.place;
        DipRect::new(r.x + PAD, r.y + PAD, r.w - 2.0 * PAD, SLIDER)
    }

    fn thinner(&self) -> DipRect {
        let r = self.slider();
        DipRect::new(r.x, r.y + 1.0, STEP_BUTTON, STEP_BUTTON)
    }

    fn thicker(&self) -> DipRect {
        let r = self.slider();
        let x = r.right() - NUMBER - STEP_BUTTON;
        DipRect::new(x, r.y + 1.0, STEP_BUTTON, STEP_BUTTON)
    }

    /// Where the number is.
    pub fn number(&self) -> DipRect {
        let r = self.slider();
        DipRect::new(r.right() - NUMBER, r.y, NUMBER, r.h)
    }

    /// Where the middle of the knob can be.
    fn track(&self) -> DipRect {
        let (left, right) = (self.thinner().right(), self.thicker().x);
        let side = KNOB + 5.0;
        let r = self.slider();
        DipRect::new(left + side, r.y, right - left - 2.0 * side, r.h)
    }

    /// Thin lines are more common and differ more, so they have more of the track.
    fn width_at(&self, x: f32) -> LineWidth {
        let track = self.track();
        let t = ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        let (least, most) = (LineWidth::THINNEST.units(), LineWidth::THICKEST.units());
        LineWidth::nearest(least + (most - least) * t * t)
    }

    fn knob(&self) -> DipPoint {
        let track = self.track();
        let (least, most) = (LineWidth::THINNEST.units(), LineWidth::THICKEST.units());
        let t = ((self.now.line.width.units() - least) / (most - least)).sqrt();
        DipPoint {
            x: track.x + track.w * t,
            y: track.centre().y,
        }
    }

    /// The button of the mouse went down on the menu. Answers with the width that is there, if any.
    pub fn press(&mut self, at: DipPoint) -> Option<LineWidth> {
        let track = self.track();
        let side = KNOB + 4.0;
        let room = DipRect::new(track.x - side, track.y, track.w + 2.0 * side, track.h);
        self.is_sliding = room.contains(at);
        self.slide(at)
    }

    pub fn slide(&self, at: DipPoint) -> Option<LineWidth> {
        self.is_sliding.then(|| self.width_at(at.x))
    }

    pub fn let_go(&mut self) {
        self.is_sliding = false;
    }

    /// As thick as so many turns of the wheel or presses of a key make it.
    fn changed(&self, steps: f32) -> EditorCommand {
        EditorCommand::Width(self.now.line.width.changed(steps))
    }

    /// Touchpads and fine wheels turn by less than a notch at a time. Only whole ones count.
    pub fn turn_wheel(&mut self, notches: f32) -> Option<EditorCommand> {
        if self.turned * notches < 0.0 {
            self.turned = 0.0;
        }
        self.turned += notches;
        // Tenths do not add up to exactly one.
        let whole = (self.turned + 0.01_f32.copysign(self.turned)).trunc();
        self.turned -= whole;
        (whole != 0.0).then(|| self.changed(whole))
    }

    // The cells

    /// Everything else to choose from, with its name and whether it is in use.
    fn choices(&self) -> impl Iterator<Item = (EditorCommand, &'static str, bool)> {
        let Choices {
            line, bend, head, ..
        } = self.now;
        let styles = LineStyle::ALL.into_iter().zip(words::STYLES);
        let styles = styles.map(move |(s, name)| (EditorCommand::Style(s), name, s == line.style));
        let bends = Bend::ALL.into_iter().zip(words::BENDS);
        let bends = bends.map(move |(b, name)| (EditorCommand::Bend(b), name, b == bend));
        let heads = Head::ALL.into_iter().zip(words::HEADS);
        let heads = heads.map(move |(h, name)| (EditorCommand::Head(h), name, h == head));
        let count = self.offer.rows() * COLUMNS;
        styles.chain(bends).chain(heads).take(count)
    }

    fn cell(&self, index: usize) -> DipRect {
        let (column, row) = (index % COLUMNS, index / COLUMNS);
        DipRect::new(
            self.place.x + PAD + column as f32 * (CELL.w + GAP),
            self.place.y + top(row + 1) - CELL.h,
            CELL.w,
            CELL.h,
        )
    }

    pub fn key(&mut self, key: KeyPress) -> Answer {
        if key.code == keys::ESC {
            return Answer::Close;
        }
        let answer = match self.at.checked_sub(1) {
            None => self.key_for_width(key),
            Some(cell) => self.key_for_cell(key, cell),
        };
        self.has_keys |= !matches!(answer, Answer::NotMine);
        answer
    }

    fn key_for_width(&mut self, key: KeyPress) -> Answer {
        let has_cells = self.offer > Offer::Widths;
        Answer::Take(match key.code {
            keys::LEFT => self.changed(-1.0),
            keys::RIGHT => self.changed(1.0),
            keys::PAGE_DOWN => self.changed(-PAGE),
            keys::PAGE_UP => self.changed(PAGE),
            keys::HOME => EditorCommand::Width(LineWidth::THINNEST),
            keys::END => EditorCommand::Width(LineWidth::THICKEST),
            // It is chosen already.
            keys::ENTER | keys::SPACE => return Answer::Close,
            keys::DOWN | keys::TAB => {
                self.at = usize::from(has_cells && !key.shift);
                return Answer::Nothing;
            }
            keys::UP => return Answer::Nothing,
            _ => return Answer::NotMine,
        })
    }

    fn key_for_cell(&mut self, key: KeyPress, cell: usize) -> Answer {
        let last = self.choices().count();
        let on = |by: usize| {
            let there = self.at + by;
            if there > last { self.at } else { there }
        };
        self.at = match key.code {
            keys::ENTER | keys::SPACE => {
                let chosen = self.choices().nth(cell);
                return chosen.map_or(Answer::Nothing, |(command, ..)| Answer::Take(command));
            }
            keys::LEFT => self.at - 1,
            keys::TAB if key.shift => self.at - 1,
            keys::RIGHT | keys::TAB => on(1),
            keys::UP => (self.at).saturating_sub(COLUMNS),
            keys::DOWN => on(COLUMNS),
            keys::HOME | keys::PAGE_UP => 0,
            keys::END | keys::PAGE_DOWN => last,
            _ => return Answer::NotMine,
        };
        Answer::Nothing
    }

    // What people see and hear

    pub fn controls(&self) -> impl Iterator<Item = Control<EditorCommand>> {
        let width = self.now.line.width;
        let step = |command, place, name, is_end| Control {
            kind: if is_end { Kind::Off } else { Kind::Plain },
            within: Some(self.place),
            ..Control::plain(command, place).tip(name)
        };
        let is_thinnest = width == LineWidth::THINNEST;
        let is_thickest = width == LineWidth::THICKEST;
        let [thinner, thicker] = words::WIDTH_STEPS;
        let steps = [
            step(EditorCommand::Thinner, self.thinner(), thinner, is_thinnest),
            step(EditorCommand::Thicker, self.thicker(), thicker, is_thickest),
        ];
        let cells = self.choices().enumerate();
        let cells = cells.map(|(i, (command, name, is_on))| Control {
            within: Some(self.place),
            ..choice(is_on, command, self.cell(i)).tip(name)
        });
        steps.into_iter().chain(cells)
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        look::paint_popup(p, self.place, theme);
        let keys_are_at = self.has_keys.then_some(self.at);
        let faint = SNAP.alpha(0.16);
        if keys_are_at == Some(0) {
            p.fill(self.slider(), corner::BUTTON, faint);
        }
        self.paint_slider(p, theme);
        for (i, (.., is_on)) in self.choices().enumerate() {
            if is_on {
                p.fill(self.cell(i), corner::BUTTON, SNAP);
            } else if keys_are_at == Some(i + 1) {
                p.fill(self.cell(i), corner::BUTTON, faint);
            }
            // One line above each group.
            let row = i / COLUMNS;
            if i % COLUMNS == 0 && ABOVE.get(row) == Some(&SPLIT) {
                let r = self.cell(i);
                let y = r.y - SPLIT / 2.0 - 0.5;
                let w = self.place.w - 2.0 * PAD;
                p.fill(DipRect::new(r.x, y, w, 1.0), 0.0, theme.line);
            }
        }
        // Where the keys are can be in use already, and has to be seen all the same.
        let on = self.choices().enumerate().filter(|(_, (.., is_on))| *is_on);
        for (i, _) in on.filter(|(i, _)| keys_are_at == Some(i + 1)) {
            p.outline(self.cell(i).inset(3.0), corner::BUTTON - 3.0, 2.0, WHITE);
        }
    }

    fn paint_slider(&self, p: &Painter, theme: &Theme) {
        let (track, knob) = (self.track(), self.knob());
        // Thin on the left and thick on the right, up to `x` in another colour.
        let wedge = |x: f32, colour| {
            let [thin, thick] = TRACK.map(|side| side / 2.0);
            let there = thin + (thick - thin) * (x - track.x) / track.w.max(1.0);
            let y = track.centre().y;
            let corners = [
                (track.x, y - thin),
                (x, y - there),
                (x, y + there),
                (track.x, y + thin),
            ];
            let corners = corners.map(|(x, y)| DipPoint { x, y });
            p.polygon(&corners, None, colour);
        };
        wedge(track.right(), theme.ink.alpha(0.2));
        wedge(knob.x, SNAP);
        p.dot(knob, KNOB, SNAP);
        p.dot(knob, KNOB - 3.0, WHITE);
        let number = self.now.line.width.number().to_string();
        let style = Type::medium(16.0);
        p.text(&number, self.number(), style, Align::Centre, theme.ink);
    }

    /// The place of the keys, or the width when that has changed.
    pub fn news(&self) -> String {
        let cell = self.at.checked_sub(1);
        let name = cell.and_then(|i| self.choices().nth(i));
        name.map_or_else(|| self.width_in_words(), |(_, name, _)| name.to_owned())
    }

    pub fn width_in_words(&self) -> String {
        words::width(self.now.line.width.number())
    }
}

/// In the middle of `r`, a line as people chose it.
pub fn paint_sample(p: &Painter, r: DipRect, now: &Choices, offer: Offer, ink: Colour) {
    let usual = Line::default();
    let width = now.line.width.units().min(THICKEST_SAMPLE);
    let line = Line {
        width: LineWidth::nearest(width),
        style: if offer == Offer::Widths {
            usual.style
        } else {
            now.line.style
        },
    };
    let place = PicRect::new(r.x + INSET, r.y, r.right() - INSET, r.bottom());
    let y = r.centre().y;
    let is_arrow = offer == Offer::Arrows;
    // What bends needs some height to do so.
    let (down, up) = match now.bend {
        Bend::Curve if is_arrow => (3.0, -3.0),
        Bend::Corner | Bend::Step if is_arrow => (8.0, 8.0),
        _ => (0.0, 0.0),
    };
    let from = PicPoint::new(place.left, y + down);
    let to = PicPoint::new(place.right, y - up);
    if is_arrow {
        let way = now.bend.course(from, to, place).points(from, to);
        sheet::paint_arrow(p, &way, (line, now.head), UNIT, ink);
    } else {
        let ends = [from, to].map(|at| DipPoint { x: at.x, y: at.y });
        strokes::between(p, &ends, sheet::look(line, UNIT), ink);
    }
}

/// What is on one of the buttons.
pub fn paint_choice(c: &Control<EditorCommand>, p: &Painter, ink: Colour) {
    let usual = Choices {
        head: Head::Nothing,
        ..Choices::default()
    };
    let (now, offer) = match c.command {
        EditorCommand::Thinner | EditorCommand::Thicker => {
            let is_more = c.command == EditorCommand::Thicker;
            let path = if is_more { icons::PLUS } else { icons::MINUS };
            let r = centred(c.place, 20.0);
            return p.icon(path, icons::VIEW, r, icons::STROKE, ink);
        }
        EditorCommand::Style(style) => {
            let line = Line {
                style,
                ..usual.line
            };
            (Choices { line, ..usual }, Offer::Styles)
        }
        EditorCommand::Bend(bend) => (Choices { bend, ..usual }, Offer::Arrows),
        EditorCommand::Head(head) => (Choices { head, ..usual }, Offer::Arrows),
        _ => return,
    };
    paint_sample(p, c.place, &now, offer, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: DipRect = DipRect {
        x: 100.0,
        y: 50.0,
        w: 296.0,
        h: 320.0,
    };

    fn menu(offer: Offer) -> LineMenu {
        LineMenu::new(Choices::default(), offer, PLACE)
    }

    fn press(menu: &mut LineMenu, code: u16) -> Answer {
        menu.key(KeyPress {
            code,
            ..KeyPress::default()
        })
    }

    fn width(units: f32) -> Answer {
        Answer::Take(EditorCommand::Width(LineWidth::nearest(units)))
    }

    #[test]
    fn the_keys_change_the_width_and_go_on_to_everything_else() {
        let mut menu = menu(Offer::Arrows);
        assert_eq!(menu.news(), words::width(4));
        assert_eq!(press(&mut menu, keys::LEFT), width(3.0));
        assert_eq!(press(&mut menu, keys::RIGHT), width(5.0));
        assert_eq!(press(&mut menu, keys::PAGE_UP), width(9.0));
        assert_eq!(press(&mut menu, keys::END), width(99.0));
        press(&mut menu, keys::UP);
        press(&mut menu, keys::DOWN);
        assert_eq!(menu.news(), words::STYLES[0]);
        for _ in 0..9 {
            press(&mut menu, keys::DOWN);
        }
        let last_row = Answer::Take(EditorCommand::Head(Head::Dot));
        assert_eq!(press(&mut menu, keys::ENTER), last_row);
        press(&mut menu, keys::END);
        press(&mut menu, keys::RIGHT);
        let last = Answer::Take(EditorCommand::Head(Head::Nothing));
        assert_eq!(press(&mut menu, keys::SPACE), last);
        // Up again, past the bends, to the width.
        for _ in 0..3 {
            press(&mut menu, keys::UP);
        }
        assert_eq!(menu.news(), words::STYLES[7]);
        press(&mut menu, keys::UP);
        press(&mut menu, keys::UP);
        assert_eq!(menu.news(), words::width(4));
        assert_eq!(press(&mut menu, keys::ENTER), Answer::Close);
        assert_eq!(press(&mut menu, keys::ESC), Answer::Close);
        // The letters of the tools still belong to the tools.
        assert_eq!(press(&mut menu, 0x41), Answer::NotMine);
    }

    #[test]
    fn every_tool_has_what_it_can_use() {
        let count = |offer| menu(offer).controls().count();
        assert_eq!(count(Offer::Widths), 2);
        assert_eq!(count(Offer::Styles), 2 + 8);
        assert_eq!(count(Offer::Arrows), 2 + 8 + 4 + 8);
        let mut icons = menu(Offer::Widths);
        press(&mut icons, keys::DOWN);
        assert_eq!(press(&mut icons, keys::RIGHT), width(5.0));
        for offer in [Offer::Widths, Offer::Styles, Offer::Arrows] {
            let size = size(offer);
            let menu = LineMenu::new(
                Choices::default(),
                offer,
                DipRect::new(0.0, 0.0, size.w, size.h),
            );
            let mut places: Vec<DipRect> = menu.controls().map(|c| c.place).collect();
            places.extend([menu.track(), menu.number()]);
            for (i, a) in places.iter().enumerate() {
                assert!(a.x >= PAD && a.right() <= size.w - PAD + 0.01, "{a:?}");
                assert!(a.y >= PAD && a.bottom() <= size.h - PAD + 0.01, "{a:?}");
                let apart = |b: &DipRect| {
                    a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y
                };
                assert!(places[i + 1..].iter().all(apart), "{a:?}");
            }
        }
    }

    #[test]
    fn the_knob_follows_the_pointer_to_every_width() {
        let mut menu = menu(Offer::Widths);
        let track = menu.track();
        let at = |x: f32| DipPoint {
            x,
            y: track.centre().y,
        };
        assert_eq!(menu.slide(at(track.x)), None);
        let mut wanted = LineWidth::THINNEST;
        loop {
            menu.show(Choices {
                line: Line {
                    width: wanted,
                    ..Line::default()
                },
                ..Choices::default()
            });
            // The knob is where a press chooses the same width again.
            let knob = menu.knob();
            assert_eq!(menu.press(knob), Some(wanted));
            menu.let_go();
            if wanted == LineWidth::THICKEST {
                break;
            }
            wanted = wanted.changed(1.0);
        }
        menu.press(at(track.x + 30.0));
        assert_eq!(menu.slide(at(-500.0)), Some(LineWidth::THINNEST));
        assert_eq!(menu.slide(at(5000.0)), Some(LineWidth::THICKEST));
        menu.let_go();
        // Beside the track there is nothing to hold.
        assert_eq!(menu.press(DipPoint { x: 110.0, y: 200.0 }), None);
        let thinner = EditorCommand::Width(LineWidth::THICKEST.changed(-1.0));
        // A touchpad turns by small parts, and back again at once.
        assert_eq!(menu.turn_wheel(0.8), None);
        let all: Vec<_> = (0..10).map(|_| menu.turn_wheel(-0.2)).collect();
        let changes: Vec<_> = all.iter().flatten().collect();
        assert_eq!(changes, [&thinner; 2]);
        assert_eq!(all[4], Some(thinner));
        assert_eq!(menu.turn_wheel(-1.0), Some(thinner));
    }
}

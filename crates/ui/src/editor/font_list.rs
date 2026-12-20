//! The list of fonts that opens above the bar. Every name is written in its own font. Fonts with Thai
//! letters come first: Thai words look the same in all the others, as if nothing had been chosen.

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use domain::{
    document::FontName,
    geometry::{DipPoint, DipRect, DipSize},
};

use super::{EditorCommand, centred, look};
use crate::{
    fonts::Installed,
    icons,
    inbox::KeyPress,
    painter::{Align, OWN_FONT, Painter, Type},
    panel::Control,
    scroll::Scroll,
    strings::editor as words,
    theme::{SNAP, Theme, corner},
    voice::{Role, Spoken},
};

const ROW: f32 = 36.0;
const PAD: f32 = 8.0;
/// What the scroll bar takes at the right.
const BAR: f32 = 10.0;
pub const SIZE: DipSize = DipSize {
    w: 320.0,
    h: 10.0 * ROW + 2.0 * PAD,
};
const LETTERS: f32 = 17.0;
const TICK: f32 = 18.0;
/// Rows for each notch of the wheel.
const WHEEL: f32 = 3.0;
/// Letters that come faster than this after each other belong to the same name.
const SAME_NAME: Duration = Duration::from_millis(1_000);

mod keys {
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESC: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const UP: u16 = 0x26;
    pub const DOWN: u16 = 0x28;
}

enum Row {
    Heading(&'static str),
    /// The app's own font.
    Own,
    Font(Installed),
}

/// What a key did to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Nothing,
    /// This row was chosen.
    Take(usize),
    Close,
}

pub struct FontList {
    rows: Vec<Row>,
    place: DipRect,
    scroll: Scroll,
    /// The row that Enter takes.
    at: usize,
    /// What people typed to get to a font, and when.
    typed: (String, Instant),
}

impl FontList {
    /// Opens in `place` with the font in sight that is in use.
    pub fn new(fonts: Vec<Installed>, now: Option<&FontName>, place: DipRect) -> Self {
        // Ours comes with the app, wherever else it is installed.
        let others = fonts.into_iter().filter(|f| f.name.as_str() != OWN_FONT);
        let (thai, foreign): (Vec<_>, Vec<_>) = others.partition(|font| font.has_thai);
        let mut rows = vec![Row::Heading(words::WITH_THAI), Row::Own];
        rows.extend(thai.into_iter().map(Row::Font));
        if !foreign.is_empty() {
            rows.push(Row::Heading(words::WITHOUT_THAI));
            rows.extend(foreign.into_iter().map(Row::Font));
        }
        let mut list = Self {
            at: rows.iter().position(|row| row.is(now)).unwrap_or(1),
            rows,
            place,
            scroll: Scroll::default(),
            typed: (String::new(), Instant::now()),
        };
        let middle = list.at as f32 * ROW - (list.lines().h - ROW) / 2.0;
        list.scroll.jump(middle.clamp(0.0, list.scroll_most()));
        list
    }

    /// The window has changed under it.
    pub fn lay(&mut self, place: DipRect) {
        self.place = place;
        self.scroll.jump(self.scroll.to().min(self.scroll_most()));
    }

    pub fn contains(&self, at: DipPoint) -> bool {
        self.place.contains(at)
    }

    /// The font of a row. The app's own is `None`, and a heading has none to give.
    pub fn font(&self, row: usize) -> Option<Option<FontName>> {
        match self.rows.get(row)? {
            Row::Heading(_) => None,
            Row::Own => Some(None),
            Row::Font(font) => Some(Some(font.name.clone())),
        }
    }

    // Moving through it

    pub fn key(&mut self, key: KeyPress) -> Answer {
        let page = (self.lines().h / ROW) as usize;
        match key.code {
            keys::ESC => return Answer::Close,
            keys::ENTER | keys::TAB => return Answer::Take(self.at),
            keys::UP => self.go_to(self.at.saturating_sub(1), false),
            keys::DOWN => self.go_to(self.at + 1, true),
            keys::PAGE_UP => self.go_to(self.at.saturating_sub(page), false),
            keys::PAGE_DOWN => self.go_to(self.at + page, true),
            keys::HOME => self.go_to(0, true),
            keys::END => self.go_to(self.rows.len(), false),
            // These are places on the keyboard, so they work while it is set to Thai.
            0x30..=0x39 | 0x41..=0x5A | keys::SPACE if !key.ctrl && !key.alt => {
                let [letter, _] = key.code.to_le_bytes();
                self.jump(char::from(letter), Instant::now());
            }
            _ => {}
        }
        Answer::Nothing
    }

    /// Goes to this row, or past a heading to the next one `down` or up.
    fn go_to(&mut self, row: usize, down: bool) {
        let row = row.min(self.rows.len() - 1);
        let is_font = |row: &usize| !matches!(self.rows.get(*row), Some(Row::Heading(_)) | None);
        let after = (row..self.rows.len()).find(is_font);
        let before = (0..=row).rev().find(is_font);
        let found = if down {
            after.or(before)
        } else {
            before.or(after)
        };
        if let Some(found) = found {
            self.at = found;
            self.reveal(found);
        }
    }

    /// Goes to the next font whose name begins with what people typed.
    fn jump(&mut self, letter: char, now: Instant) {
        let (typed, when) = &mut self.typed;
        if now.saturating_duration_since(*when) > SAME_NAME {
            typed.clear();
        }
        *when = now;
        typed.extend(letter.to_lowercase());
        // The same letter again and again goes through all that begin with it.
        let is_one = typed.chars().all(|c| typed.starts_with(c));
        let (wanted, first) = match typed.get(..1) {
            Some(one) if is_one => (one, self.at + 1),
            _ => (typed.as_str(), self.at),
        };
        let first = first.min(self.rows.len());
        let found = (first..self.rows.len()).chain(0..first).find(|row| {
            let name = self.rows.get(*row).and_then(Row::name);
            name.is_some_and(|name| name.to_lowercase().starts_with(wanted))
        });
        if let Some(found) = found {
            self.at = found;
            self.reveal(found);
        }
    }

    pub fn turn_wheel(&mut self, notches: f32) {
        let to = self.scroll.to() - notches * WHEEL * ROW;
        self.scroll.send(to.clamp(0.0, self.scroll_most()));
    }

    fn reveal(&mut self, row: usize) {
        let top = row as f32 * ROW;
        // The heading above the first font comes into sight with it.
        let highest = if row == 1 { 0.0 } else { top };
        let lowest = (top + ROW - self.lines().h).min(highest);
        let to = self.scroll.to().clamp(lowest, highest);
        self.scroll.send(to.clamp(0.0, self.scroll_most()));
    }

    /// Answers whether the list moved, and whether it goes on.
    pub fn step(&mut self, now: Instant, calm: bool) -> (bool, bool) {
        (self.scroll.step(now, calm), self.scroll.is_moving())
    }

    // Where everything is

    fn lines(&self) -> DipRect {
        let r = self.place.inset(PAD);
        DipRect::new(r.x, r.y, r.w - BAR, r.h)
    }

    fn height(&self) -> f32 {
        self.rows.len() as f32 * ROW
    }

    fn scroll_most(&self) -> f32 {
        (self.height() - self.lines().h).max(0.0)
    }

    fn row_place(&self, row: usize) -> DipRect {
        let lines = self.lines();
        let y = lines.y + row as f32 * ROW - self.scroll.at();
        DipRect::new(lines.x, y, lines.w, ROW)
    }

    fn in_sight(&self) -> Range<usize> {
        let (at, h) = (self.scroll.at(), self.lines().h);
        let end = ((at + h) / ROW).ceil() as usize;
        (at / ROW) as usize..end.min(self.rows.len())
    }

    // What people see and hear

    pub fn controls(&self) -> impl Iterator<Item = Control<EditorCommand>> {
        let fonts = self.in_sight().filter(|row| self.font(*row).is_some());
        fonts.map(|row| Control {
            within: Some(self.lines()),
            ..Control::plain(EditorCommand::Font(row), self.row_place(row))
        })
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        look::paint_popup(p, self.place, theme);
        p.clipped(self.lines(), || {
            for row in self.in_sight() {
                let r = self.row_place(row);
                if let Some(Row::Heading(words)) = self.rows.get(row) {
                    let r = DipRect::new(r.x + PAD, r.y + 4.0, r.w - PAD, r.h - 4.0);
                    p.text(words, r, Type::medium(13.0), Align::Left, theme.muted);
                } else if row == self.at {
                    p.fill(r, corner::BUTTON, SNAP.alpha(0.16));
                }
            }
        });
        self.scroll.paint_bar(self.lines(), self.height(), p, theme);
    }

    pub fn paint_row(&self, row: usize, now: Option<&FontName>, p: &Painter, theme: &Theme) {
        let (Some(this), r) = (self.rows.get(row), self.row_place(row)) else {
            return;
        };
        let Some(name) = this.name() else {
            return;
        };
        let plain = Type::regular(LETTERS);
        let (own, has_thai, writes_its_name) = match this {
            Row::Font(font) => {
                let face = p.face(Some(&font.name));
                let size = face.grown(LETTERS);
                let own = Type {
                    size,
                    face,
                    ..plain
                };
                (own, font.has_thai, font.writes_its_name)
            }
            _ => (plain, true, true),
        };
        // A font made of signs would write its name in signs.
        let of_name = if writes_its_name { own } else { plain };
        if this.is(now) {
            let tick = DipRect::new(r.x + PAD, r.y, TICK, r.h);
            p.icon(
                icons::TICK,
                icons::VIEW,
                centred(tick, TICK),
                2.6,
                theme.snap_text,
            );
        }
        let x = r.x + PAD + TICK + PAD;
        let room = r.right() - PAD - x;
        let wide = if has_thai {
            p.measure(words::SAMPLE, own).ceil() + 1.0
        } else {
            0.0
        };
        // A font can be so wide that its sample would push the name out.
        let sample = if wide < room * 0.4 { wide } else { 0.0 };
        let w = room - sample - PAD;
        let shown = p.fitted(name, of_name, w);
        p.clipped(r, || {
            let place = DipRect::new(x, r.y, w, r.h);
            p.text(&shown, place, of_name, Align::Left, theme.ink);
            if sample > 0.0 {
                let place = DipRect::new(r.right() - PAD - sample, r.y, sample, r.h);
                p.text(words::SAMPLE, place, own, Align::Right, theme.muted);
            }
        });
    }

    pub fn spoken(&self, row: usize, now: Option<&FontName>) -> Spoken {
        let Some(row) = self.rows.get(row) else {
            return Spoken::named("");
        };
        let has_thai = !matches!(row, Row::Font(font) if !font.has_thai);
        let hint = if has_thai {
            words::WITH_THAI
        } else {
            words::WITHOUT_THAI
        };
        Spoken::named(row.name().unwrap_or_default())
            .hint(hint)
            .role(Role::Choice(row.is(now)))
    }

    /// The font that Enter would take.
    pub fn news(&self) -> Option<&str> {
        self.rows.get(self.at)?.name()
    }
}

impl Row {
    fn name(&self) -> Option<&str> {
        match self {
            Self::Heading(_) => None,
            Self::Own => Some(OWN_FONT),
            Self::Font(font) => Some(font.name.as_str()),
        }
    }

    /// Whether it is the font that is in use.
    fn is(&self, now: Option<&FontName>) -> bool {
        match self {
            Self::Heading(_) => false,
            Self::Own => now.is_none(),
            Self::Font(font) => now == Some(&font.name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: DipRect = DipRect::new(500.0, 100.0, SIZE.w, SIZE.h);

    fn font(name: &str, has_thai: bool) -> Installed {
        Installed {
            name: FontName::new(name).unwrap(),
            has_thai,
            writes_its_name: true,
        }
    }

    fn list(now: Option<&str>) -> FontList {
        let foreign = (0..40).map(|i| font(&format!("Foreign {i:02}"), false));
        let mut fonts = vec![font("Angsana New", true), font("Arial", false)];
        fonts.extend(foreign);
        fonts.extend([font("Prompt", true), font("Sarabun", true)]);
        let now = now.map(|name| FontName::new(name).unwrap());
        FontList::new(fonts, now.as_ref(), PLACE)
    }

    fn press(list: &mut FontList, code: u16) -> Answer {
        list.key(KeyPress {
            code,
            ..KeyPress::default()
        })
    }

    #[test]
    fn fonts_with_thai_letters_come_first_and_ours_before_all() {
        let list = list(None);
        let names: Vec<_> = list.rows.iter().filter_map(Row::name).collect();
        assert_eq!(names[..4], ["Prompt", "Angsana New", "Sarabun", "Arial"]);
        assert_eq!(list.news(), Some("Prompt"));
        assert_eq!(list.font(1), Some(None));
        // Headings cannot be chosen.
        assert_eq!(list.font(0), None);
        assert!(list.controls().all(|c| c.command != EditorCommand::Font(0)));
    }

    #[test]
    fn the_keys_go_over_headings_and_stay_in_the_list() {
        let mut list = list(None);
        press(&mut list, keys::UP);
        assert_eq!(list.news(), Some("Prompt"));
        for _ in 0..3 {
            press(&mut list, keys::DOWN);
        }
        assert_eq!(list.news(), Some("Arial"));
        press(&mut list, keys::UP);
        assert_eq!(list.news(), Some("Sarabun"));
        press(&mut list, keys::END);
        assert_eq!(list.news(), Some("Foreign 39"));
        press(&mut list, keys::DOWN);
        assert_eq!(list.news(), Some("Foreign 39"));
        assert_eq!(press(&mut list, keys::ENTER), Answer::Take(list.at));
        press(&mut list, keys::HOME);
        assert_eq!(list.news(), Some("Prompt"));
        assert_eq!(press(&mut list, keys::ESC), Answer::Close);
    }

    #[test]
    fn letters_go_to_names_that_begin_with_them() {
        let mut list = list(None);
        let a = u16::from(b'A');
        press(&mut list, a);
        assert_eq!(list.news(), Some("Angsana New"));
        press(&mut list, a);
        assert_eq!(list.news(), Some("Arial"));
        let later = Instant::now() + 2 * SAME_NAME;
        for (i, letter) in (0..).zip("SAR".chars()) {
            list.jump(letter, later + Duration::from_millis(i));
        }
        assert_eq!(list.news(), Some("Sarabun"));
    }

    #[test]
    fn the_font_in_use_and_the_one_that_enter_takes_are_in_sight() {
        let mut list = list(Some("Foreign 20"));
        assert!(list.in_sight().contains(&list.at));
        assert!(list.scroll.at() > 0.0);
        press(&mut list, keys::HOME);
        list.step(Instant::now(), true);
        assert_eq!(list.in_sight().start, 0);
        list.turn_wheel(-1_000.0);
        list.step(Instant::now(), true);
        assert_eq!(list.in_sight().end, list.rows.len());
        // Only what people see is drawn.
        assert!(list.controls().count() <= 11);
    }

    #[test]
    fn a_font_that_is_gone_leaves_the_list_at_ours() {
        assert_eq!(list(Some("Gone")).news(), Some("Prompt"));
    }
}

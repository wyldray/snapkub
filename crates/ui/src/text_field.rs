//! One line that people type in: the caret, the selection, and text that is longer than the field.
//! What the keys do to the words is in `domain::typing`.

use std::time::Instant;

use application::ports::PortError;
use domain::{
    geometry::{DipPoint, DipRect},
    motion,
    typing::Line,
};

use crate::{
    inbox::KeyPress,
    letters::Letters,
    painter::{Align, Painter, Studio, Type},
    theme::{Colour, SNAP, corner},
};

/// Between the edge of the field and the text.
pub const PAD: f32 = 12.0;
const CARET_WIDTH: f32 = 2.0;
const BORDER: f32 = 2.0;
/// Every key here works the same with any keyboard layout.
mod keys {
    pub const BACKSPACE: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESC: u16 = 0x1B;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const RIGHT: u16 = 0x27;
    pub const INSERT: u16 = 0x2D;
    pub const DELETE: u16 = 0x2E;
    pub const A: u16 = 0x41;
    pub const C: u16 = 0x43;
    pub const V: u16 = 0x56;
    pub const X: u16 = 0x58;
}

/// What a key asks for that the field cannot do alone.
#[derive(Clone, PartialEq, Eq)]
pub enum Wish {
    Nothing,
    /// People are done.
    Finish,
    /// Forget what was typed.
    GiveUp,
    /// Put these words on the clipboard. With `cut` they go from the field once they are there, and
    /// an `insert` of nothing does that.
    Copy {
        words: String,
        cut: bool,
    },
    /// Insert what is on the clipboard.
    Paste,
}

impl std::fmt::Debug for Wish {
    /// Never prints the words: they may come from a picture that shows private things.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Nothing => f.write_str("Nothing"),
            Self::Finish => f.write_str("Finish"),
            Self::GiveUp => f.write_str("GiveUp"),
            Self::Copy { words, cut } => {
                let count = words.chars().count();
                write!(f, "Copy({count} characters, cut: {cut})")
            }
            Self::Paste => f.write_str("Paste"),
        }
    }
}

/// How a field looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub ground: Colour,
    pub ink: Colour,
    /// The line around it.
    pub edge: Colour,
    /// Lies behind what is selected.
    pub selected: Colour,
}

impl Look {
    /// While people type in it.
    pub const fn typing(ground: Colour, ink: Colour) -> Self {
        Self {
            ground,
            ink,
            edge: SNAP,
            selected: SNAP.alpha(0.3),
        }
    }
}

pub struct TextField {
    line: Line,
    /// Shown while nothing is typed.
    hint: &'static str,
    style: Type,
    letters: Letters,
    /// How much of the start is out of sight.
    scroll: f32,
    /// The caret blinks from here on, so that it shows right after every key.
    touched: Instant,
    selecting: bool,
}

impl TextField {
    pub fn new(
        studio: &Studio,
        words: &str,
        hint: &'static str,
        most: usize,
        style: Type,
    ) -> Result<Self, PortError> {
        let line = Line::new(words, most);
        Ok(Self {
            letters: studio.letters(line.text(), style)?,
            line,
            hint,
            style,
            scroll: 0.0,
            touched: Instant::now(),
            selecting: false,
        })
    }

    pub fn text(&self) -> &str {
        self.line.text()
    }

    /// How wide the field should be to show all there is, its edges included.
    pub fn wanted_width(&self, studio: &Studio) -> f32 {
        let inner = if self.text().is_empty() {
            studio.measure(self.hint, self.style)
        } else {
            self.letters.width()
        };
        inner + CARET_WIDTH + 2.0 * PAD
    }

    /// Another size of letters, because the picture is shown larger or smaller now.
    pub fn set_style(&mut self, studio: &Studio, style: Type) {
        if style != self.style {
            self.style = style;
            self.lay_out(studio);
        }
    }

    fn lay_out(&mut self, studio: &Studio) {
        // Without a layout the old one stays, and the next key tries again.
        if let Ok(letters) = studio.letters(self.line.text(), self.style) {
            self.letters = letters;
        }
    }

    pub fn insert(&mut self, studio: &Studio, words: &str) {
        self.line.insert(words);
        self.after_change(studio);
    }

    fn after_change(&mut self, studio: &Studio) {
        self.lay_out(studio);
        self.touched = Instant::now();
    }

    pub fn key(&mut self, studio: &Studio, key: KeyPress) -> Wish {
        self.touched = Instant::now();
        if key.alt {
            return Wish::Nothing;
        }
        match key.code {
            keys::ENTER | keys::TAB if !key.repeat => return Wish::Finish,
            keys::ESC => return Wish::GiveUp,
            keys::LEFT | keys::RIGHT => {
                let forward = key.code == keys::RIGHT;
                if key.ctrl {
                    let stops = self.letters.word_stops();
                    self.line.step_to(&stops, forward, key.shift);
                } else {
                    self.line.step(forward, key.shift);
                }
            }
            keys::HOME => self.line.go_to_start(key.shift),
            keys::END => self.line.go_to_end(key.shift),
            keys::BACKSPACE => {
                if key.ctrl && self.line.selection().is_empty() {
                    let stops = self.letters.word_stops();
                    self.line.step_to(&stops, false, true);
                }
                self.line.erase_before();
                self.after_change(studio);
            }
            keys::DELETE if key.shift => return self.copy(true),
            keys::DELETE => {
                if key.ctrl && self.line.selection().is_empty() {
                    let stops = self.letters.word_stops();
                    self.line.step_to(&stops, true, true);
                }
                self.line.erase_after();
                self.after_change(studio);
            }
            keys::INSERT if key.shift => return Wish::Paste,
            keys::INSERT | keys::C if key.ctrl => return self.copy(false),
            keys::A if key.ctrl => self.line.select_all(),
            keys::X if key.ctrl => return self.copy(true),
            keys::V if key.ctrl => return Wish::Paste,
            _ => {}
        }
        Wish::Nothing
    }

    fn copy(&self, cut: bool) -> Wish {
        match self.line.selected() {
            "" => Wish::Nothing,
            words => Wish::Copy {
                words: words.to_owned(),
                cut,
            },
        }
    }

    pub fn has_selected(&self) -> bool {
        !self.line.selected().is_empty()
    }

    /// Selects everything, so that the next letter takes its place, and shows how it begins.
    pub fn select_all(&mut self) {
        self.line.select_all();
        self.scroll = 0.0;
        self.touched = Instant::now();
    }

    // The mouse

    /// `x` is measured from the left edge of the field.
    pub fn press(&mut self, x: f32, select: bool) {
        self.line.go_to(self.place_at(x), select);
        self.touched = Instant::now();
        self.selecting = true;
    }

    pub fn drag(&mut self, x: f32) {
        if self.selecting {
            self.line.go_to(self.place_at(x), true);
            self.touched = Instant::now();
        }
    }

    pub fn let_go(&mut self) {
        self.selecting = false;
    }

    fn place_at(&self, x: f32) -> usize {
        self.letters.place_at(x - PAD + self.scroll)
    }

    /// How far the caret is from the left edge of the field.
    pub fn caret_x(&self) -> f32 {
        PAD + self.letters.x_of(self.line.caret()) - self.scroll
    }

    /// Scrolls so that the caret is inside a field of this width.
    pub fn fit_in(&mut self, width: f32) {
        let room = (width - 2.0 * PAD - CARET_WIDTH).max(1.0);
        let caret = self.letters.x_of(self.line.caret());
        let most = (self.letters.width() - room).max(0.0);
        self.scroll = self
            .scroll
            .clamp(caret - room, caret.max(0.0))
            .clamp(0.0, most);
    }

    // Drawing

    /// Whether the caret shows now, and when that changes.
    pub fn blink(&self, now: Instant) -> (bool, std::time::Duration) {
        let beat = motion::CARET.as_millis().max(1);
        let gone = now.saturating_duration_since(self.touched).as_millis();
        let left = beat - gone % beat;
        let left = std::time::Duration::from_millis(u64::try_from(left).unwrap_or(1));
        ((gone / beat).is_multiple_of(2), left)
    }

    /// Where what is selected begins and how long it is, if anything is.
    fn highlight(&self) -> Option<(f32, f32)> {
        let selected = self.line.selection();
        if selected.is_empty() {
            return None;
        }
        let [a, b] = [selected.start, selected.end].map(|place| self.letters.x_of(place));
        // In Hebrew and Arabic the end is on the left.
        Some((a.min(b), (b - a).abs()))
    }

    /// `baseline` is where the letters stand.
    pub fn paint(&self, p: &Painter, r: DipRect, baseline: f32, look: &Look) {
        self.paint_with(p, r, baseline, look, self.blink(Instant::now()).0);
    }

    /// As `paint`, for somebody who knows whether the caret shows. In a window without the keyboard
    /// it does not.
    pub fn paint_with(&self, p: &Painter, r: DipRect, baseline: f32, look: &Look, caret: bool) {
        p.fill(r, corner::BUTTON, look.ground);
        p.outline(
            r.inset(BORDER / 2.0),
            corner::BUTTON - BORDER / 2.0,
            BORDER,
            look.edge,
        );
        let from = r.x + PAD - self.scroll;
        // The caret is as high as the letters, with their marks above and below.
        let (top, tall) = (baseline - self.style.size, self.style.size * 1.3);
        p.clipped(
            DipRect::new(r.x + BORDER, r.y, r.w - 2.0 * BORDER, r.h),
            || {
                if let Some((start, length)) = self.highlight() {
                    let back = DipRect::new(from + start, top, length, tall);
                    p.fill(back, 0.0, look.selected);
                }
                let at = DipPoint {
                    x: from,
                    y: baseline,
                };
                if self.line.text().is_empty() {
                    p.words(self.hint, at, self.style, Align::Left, look.ink.alpha(0.6));
                } else {
                    p.words(self.line.text(), at, self.style, Align::Left, look.ink);
                }
                if caret {
                    let x = from + self.letters.x_of(self.line.caret());
                    p.fill(DipRect::new(x, top, CARET_WIDTH, tall), 0.0, look.ink);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Type = Type::medium(18.0);

    fn key(code: u16) -> KeyPress {
        KeyPress {
            code,
            ctrl: false,
            alt: false,
            shift: false,
            repeat: false,
        }
    }

    fn ctrl(code: u16) -> KeyPress {
        KeyPress {
            ctrl: true,
            ..key(code)
        }
    }

    fn copied(words: &str) -> Wish {
        Wish::Copy {
            words: words.to_owned(),
            cut: false,
        }
    }

    #[test]
    fn keys_do_what_people_expect_in_thai_too() {
        let studio = Studio::new().unwrap();
        let mut f = TextField::new(&studio, "กดปุ่มบันทึก", "", 80, STYLE).unwrap();
        assert_eq!(f.key(&studio, ctrl(keys::LEFT)), Wish::Nothing);
        f.insert(&studio, "นี้ ");
        assert_eq!(f.text(), "กดปุ่มนี้ บันทึก");
        f.key(&studio, key(keys::END));
        f.key(&studio, ctrl(keys::BACKSPACE));
        assert_eq!(f.text(), "กดปุ่มนี้ ");
        f.key(&studio, ctrl(keys::A));
        assert_eq!(
            f.key(&studio, ctrl(keys::X)),
            Wish::Copy {
                words: "กดปุ่มนี้ ".to_owned(),
                cut: true
            }
        );
        // They go once they are on the clipboard.
        assert_eq!(f.text(), "กดปุ่มนี้ ");
        f.insert(&studio, "");
        assert_eq!(f.text(), "");
        // Nothing is selected, so nothing replaces what people copied before.
        assert_eq!(f.key(&studio, ctrl(keys::C)), Wish::Nothing);
        assert_eq!(f.key(&studio, ctrl(keys::V)), Wish::Paste);
        assert_eq!(f.key(&studio, key(keys::ENTER)), Wish::Finish);
        assert_eq!(f.key(&studio, key(keys::ESC)), Wish::GiveUp);
    }

    #[test]
    fn what_looks_selected_is_what_gets_copied() {
        let studio = Studio::new().unwrap();
        // Drawn as one piece, and each half is a letter to the caret.
        let mut f = TextField::new(&studio, "ทำ", "", 80, STYLE).unwrap();
        assert_eq!(f.highlight(), None);
        let select_left = KeyPress {
            shift: true,
            ..key(keys::LEFT)
        };
        f.key(&studio, select_left);
        let (start, length) = f.highlight().unwrap();
        let half = f.letters.width() / 2.0;
        assert!((start - half).abs() < 0.01 && (length - half).abs() < 0.01);
        assert_eq!(f.key(&studio, ctrl(keys::C)), copied("ำ"));
        f.press(PAD + half + 1.0, false);
        f.drag(PAD);
        assert_eq!(f.key(&studio, ctrl(keys::C)), copied("ท"));
    }

    #[test]
    fn a_selection_has_a_length_when_letters_run_to_the_left() {
        let studio = Studio::new().unwrap();
        let mut f = TextField::new(&studio, "אבג", "", 80, STYLE).unwrap();
        f.key(&studio, ctrl(keys::A));
        let (start, length) = f.highlight().unwrap();
        assert!(start.abs() < 0.01 && (length - f.letters.width()).abs() < 0.01);
    }

    #[test]
    fn the_mouse_puts_the_caret_down_and_selects() {
        let studio = Studio::new().unwrap();
        let mut f = TextField::new(&studio, "one two", "", 80, STYLE).unwrap();
        f.press(PAD, false);
        f.drag(PAD + f.letters.x_of(3) + 0.5);
        f.let_go();
        f.drag(900.0);
        assert_eq!(f.key(&studio, ctrl(keys::C)), copied("one"));
    }

    #[test]
    fn the_caret_stays_in_sight_in_a_field_that_is_too_short() {
        let studio = Studio::new().unwrap();
        let mut f = TextField::new(&studio, &"ยาว ".repeat(20), "", 80, STYLE).unwrap();
        f.fit_in(200.0);
        let caret = |f: &TextField| f.letters.x_of(f.line.caret()) - f.scroll;
        assert!(f.scroll > 0.0);
        assert!((0.0..=200.0 - 2.0 * PAD).contains(&caret(&f)));
        f.key(&studio, key(keys::HOME));
        f.fit_in(200.0);
        assert_eq!((f.scroll, caret(&f)), (0.0, 0.0));
    }

    #[test]
    fn the_caret_blinks_but_not_while_people_type() {
        let studio = Studio::new().unwrap();
        let f = TextField::new(&studio, "", "", 80, STYLE).unwrap();
        assert!(f.blink(f.touched).0);
        assert!(!f.blink(f.touched + motion::CARET).0);
        let (shows, left) = f.blink(f.touched + motion::CARET * 2);
        assert!(shows && left <= motion::CARET);
    }
}

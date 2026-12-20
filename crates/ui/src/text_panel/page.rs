//! The lines of text that were found in a picture: people look through them and correct them.
//!
//! There can be thousands, and nobody knows what is in them. So only the line with the caret is a
//! text field, and only the lines in sight are drawn.

use std::{
    borrow::Cow,
    cell::Cell,
    ops::Range,
    time::{Duration, Instant},
};

use application::ports::{TextLine, TextReading};
use domain::{
    geometry::{DipPoint, DipRect, PxRect},
    motion::{self, mix},
    typing::{self, Line},
};
use platform::event_loop::Next;

use super::{TextCommand, Want};
use crate::{
    inbox::KeyPress,
    painter::{Align, Painter, Studio, Type},
    panel::Hand,
    text_field::{Look, PAD, TextField, Wish},
    theme::{SNAP, Theme, corner},
    voice::Note,
};

/// Most characters in one line. What is longer goes on in the next one.
pub const MOST_TYPED: usize = 2_000;
/// What a screen reader is told of the lines at one time. All of them would cost more than they
/// are worth, and nobody listens to thousands of lines in a row.
const MOST_SPOKEN_LINES: usize = 256;
const MOST_SPOKEN_BYTES: usize = 96 * 1024;

/// How tall a line is.
pub const ROW: f32 = 38.0;
/// From the top of a line down to where its letters stand.
const BASELINE: f32 = 24.5;
const STYLE: Type = Type::regular(16.0);
/// No line shows more characters than this at once, so nobody has to measure the rest of it.
const MOST_SHOWN: usize = 300;
/// Lines for each notch of the wheel.
const WHEEL: f32 = 3.0;

mod keys {
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESC: u16 = 0x1B;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const UP: u16 = 0x26;
    pub const DOWN: u16 = 0x28;
    pub const INSERT: u16 = 0x2D;
    pub const C: u16 = 0x43;
}

pub struct Page {
    rows: Vec<Row>,
    /// Text is missing, and people should know.
    pub is_partial: bool,
    /// All of it is on the clipboard as it is here.
    pub is_copied: bool,
    /// Where people see the lines on the panel.
    list: DipRect,
    scroll: Scroll,
    pointer: Option<DipPoint>,
    caret: Option<Caret>,
    /// The line that had the caret last.
    last: usize,
    /// When the lines began to come in, and how long ago that was when they were drawn last.
    arrival: Option<(Instant, Duration)>,
}

struct Row {
    line: TextLine,
    /// How much of the text fits into the list, once somebody has looked.
    fits: Cell<Option<usize>>,
}

struct Caret {
    row: usize,
    field: TextField,
    /// Whether it shows at this moment.
    shows: bool,
    /// Where it was before it went up or down, so that a short line on the way does not move it.
    aim: Option<f32>,
}

/// How far down the list is scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Scroll {
    from: f32,
    to: f32,
    at: f32,
    since: Option<Instant>,
}

impl Scroll {
    fn send(&mut self, to: f32) {
        if to != self.to {
            *self = Self {
                from: self.at,
                to,
                at: self.at,
                since: Some(Instant::now()),
            };
        }
    }

    /// Answers whether it moved. It has arrived when there is no `since` any more.
    fn step(&mut self, now: Instant, calm: bool) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        let t = motion::TILE_SLIDE.progress(elapsed, calm);
        self.at = mix(self.from, self.to, t);
        if motion::TILE_SLIDE.is_over(elapsed, calm) {
            (self.at, self.since) = (self.to, None);
        }
        true
    }
}

impl Page {
    /// Nothing if there is no text.
    pub fn new(reading: &TextReading) -> Option<Self> {
        let (rows, left_out) = rows_of(&reading.lines);
        (!rows.is_empty()).then(|| Self {
            rows,
            is_partial: reading.is_partial || left_out,
            is_copied: false,
            list: DipRect::default(),
            scroll: Scroll::default(),
            pointer: None,
            caret: None,
            last: 0,
            arrival: Some((Instant::now(), Duration::ZERO)),
        })
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Where the lines were found, in pixels of the picture.
    pub fn places(&self) -> impl ExactSizeIterator<Item = PxRect> {
        self.rows.iter().map(|row| row.line.place)
    }

    pub fn place(&self, row: usize) -> Option<PxRect> {
        self.rows.get(row).map(|row| row.line.place)
    }

    /// Something is left to copy.
    pub fn has_text(&self) -> bool {
        self.rows.iter().any(Row::has_text)
    }

    pub fn all_text(&self) -> String {
        let texts = self.rows.iter().filter(|row| row.has_text());
        let texts: Vec<&str> = texts.map(|row| row.line.text.as_str()).collect();
        texts.join("\r\n")
    }

    // Places

    pub fn list(&self) -> DipRect {
        self.list
    }

    pub fn set_list(&mut self, list: DipRect) {
        self.list = list;
        // What the list was scrolled to may lie behind the end of a taller one.
        self.scroll_to(self.scroll.to);
    }

    fn height(&self) -> f32 {
        self.rows.len() as f32 * ROW
    }

    fn scroll_most(&self) -> f32 {
        (self.height() - self.list.h).max(0.0)
    }

    fn scroll_to(&mut self, y: f32) {
        self.scroll.send(y.clamp(0.0, self.scroll_most()));
    }

    pub fn turn_wheel(&mut self, notches: f32) {
        self.scroll_to(self.scroll.to - notches * WHEEL * ROW);
    }

    /// Scrolls just far enough to show all of this line.
    fn reveal(&mut self, row: usize) {
        let top = row as f32 * ROW;
        let lowest = top + ROW - self.list.h;
        self.scroll_to(self.scroll.to.clamp(lowest.min(top), top));
    }

    fn row_place(&self, row: usize) -> DipRect {
        let y = self.list.y + row as f32 * ROW - self.scroll.at;
        DipRect::new(self.list.x, y, self.list.w, ROW)
    }

    /// The lines of which people see at least a part.
    fn in_sight(&self) -> Range<usize> {
        let end = ((self.scroll.at + self.list.h) / ROW).ceil() as usize;
        (self.scroll.at / ROW) as usize..end.min(self.rows.len())
    }

    fn row_at(&self, at: DipPoint) -> Option<usize> {
        let row = ((at.y - self.list.y + self.scroll.at) / ROW) as usize;
        (self.list.contains(at) && row < self.rows.len()).then_some(row)
    }

    /// The lines that people are at: the one under the pointer and the one with the caret.
    pub fn touched(&self) -> [Option<usize>; 2] {
        let caret = self.caret.as_ref().map(|caret| caret.row);
        [self.hovered().filter(|row| Some(*row) != caret), caret]
    }

    fn hovered(&self) -> Option<usize> {
        self.pointer.and_then(|at| self.row_at(at))
    }

    // The caret

    pub fn has_caret(&self) -> bool {
        self.caret.is_some()
    }

    // For people who hear the lines

    /// The lines around the one with the caret, or around the first one in sight, for as many as
    /// may be told at once. The cost does not grow with the number of lines.
    pub fn notes(&self) -> Vec<Note> {
        let all = self.rows.len();
        let Some(last) = all.checked_sub(1) else {
            return Vec::new();
        };
        let caret = self.caret.as_ref().map(|caret| caret.row);
        let middle = caret.unwrap_or(self.in_sight().start).min(last);
        let told = self.told_around(middle);
        told.filter_map(|i| {
            let row = self.rows.get(i)?;
            let place = self.row_place(i);
            let line = Note::line(i, all, &row.line.text, place, self.list);
            Some(line.caret(caret == Some(i)))
        })
        .collect()
    }

    /// The lines that are told: `middle` and as many around it as fit, one line after it and one
    /// before it in turn. `middle` is always one of them.
    fn told_around(&self, middle: usize) -> Range<usize> {
        let size = |i: usize| self.rows.get(i).map(|row| row.line.text.len());
        let (mut from, mut to) = (middle, middle + 1);
        let mut bytes = size(middle).unwrap_or(0);
        let mut after_next = true;
        while to - from < MOST_SPOKEN_LINES {
            let fits = |len: Option<usize>| len.filter(|len| bytes + len <= MOST_SPOKEN_BYTES);
            let after = fits(size(to));
            let before = fits(from.checked_sub(1).and_then(size));
            let (len, goes_after) = match (after, before) {
                (None, None) => break,
                (Some(len), None) => (len, true),
                (None, Some(len)) => (len, false),
                (Some(len), Some(_)) if after_next => (len, true),
                (Some(_), Some(len)) => (len, false),
            };
            bytes += len;
            if goes_after {
                to += 1;
            } else {
                from -= 1;
            }
            after_next = !after_next;
        }
        from..to
    }

    /// Puts the caret behind the last letter of a line. A line that cannot be laid out stays as it
    /// is, and can still be copied.
    fn go_to(&mut self, row: usize, studio: &Studio) -> Option<&mut Caret> {
        let text = &self.rows.get(row)?.line.text;
        let field = TextField::new(studio, text, "", MOST_TYPED, STYLE).ok();
        self.last = row;
        self.caret = field.map(|field| Caret {
            row,
            field,
            shows: true,
            aim: None,
        });
        self.caret.as_mut()
    }

    /// The keyboard comes to the lines: back to where it was, if people still see that.
    pub fn enter(&mut self, studio: &Studio) {
        let seen = self.in_sight();
        let row = self.last.max(seen.start).min(seen.end.saturating_sub(1));
        self.enter_at(row, studio);
    }

    /// The keyboard comes to this line, if there is one with this number.
    pub fn enter_at(&mut self, row: usize, studio: &Studio) {
        self.go_to(row, studio);
        self.settle();
    }

    /// After something was done in the field: its words are the line's, and the caret is in sight.
    fn settle(&mut self) {
        let Some(caret) = &mut self.caret else {
            return;
        };
        caret.field.fit_in(self.list.w);
        if let Some(row) = self.rows.get_mut(caret.row)
            && row.line.text != caret.field.text()
        {
            caret.field.text().clone_into(&mut row.line.text);
            row.fits.take();
            self.is_copied = false;
        }
        let row = caret.row;
        self.reveal(row);
    }

    pub fn key(&mut self, key: KeyPress, studio: &Studio) -> Option<Want> {
        if key.alt {
            return None;
        }
        let has_selected = self
            .caret
            .as_ref()
            .is_some_and(|caret| caret.field.has_selected());
        if key.ctrl && matches!(key.code, keys::C | keys::INSERT) && !has_selected {
            return (!key.repeat && self.has_text()).then_some(Want::CopyAll);
        }
        if let Some(by) = self.leap(key) {
            self.go_by(by, studio);
            // To the very start or end of the text, and not only to its first or last line.
            if !key.ctrl {
                return None;
            }
        }
        match (key.code, &mut self.caret) {
            (keys::ESC, None) => Some(Want::Close),
            (_, None) => None,
            // People step out of the line first, so that one key never loses what they corrected.
            (keys::ESC, _) => {
                self.caret = None;
                None
            }
            (keys::TAB, _) => {
                self.caret = None;
                Some(Want::Focus(if key.shift {
                    TextCommand::Close
                } else {
                    TextCommand::CopyAll
                }))
            }
            (_, Some(caret)) => {
                caret.aim = None;
                let wish = caret.field.key(studio, key);
                self.settle();
                match wish {
                    Wish::Copy { words, cut } => {
                        // All of it will not be what people paste any more.
                        self.is_copied = false;
                        Some(Want::CopyWords { words, cut })
                    }
                    Wish::Paste => Some(Want::PasteWords),
                    Wish::Nothing | Wish::Finish | Wish::GiveUp => None,
                }
            }
        }
    }

    /// How many lines down a key goes.
    fn leap(&self, key: KeyPress) -> Option<isize> {
        let page = ((self.list.h / ROW) as isize).max(1);
        let all = self.rows.len() as isize;
        match key.code {
            keys::DOWN | keys::ENTER => Some(1),
            keys::UP => Some(-1),
            keys::PAGE_DOWN => Some(page),
            keys::PAGE_UP => Some(-page),
            // With Shift people select up to the end of the line they are in.
            keys::END if key.ctrl && !key.shift => Some(all),
            keys::HOME if key.ctrl && !key.shift => Some(-all),
            _ => None,
        }
    }

    /// Takes the caret that many lines down, or only the list while there is no caret.
    fn go_by(&mut self, by: isize, studio: &Studio) {
        let Some(caret) = &self.caret else {
            return self.scroll_to(self.scroll.to + by as f32 * ROW);
        };
        let last = self.rows.len().saturating_sub(1);
        let to = caret.row.saturating_add_signed(by).min(last);
        if to != caret.row {
            let aim = caret.aim.unwrap_or_else(|| caret.field.caret_x());
            if let Some(caret) = self.go_to(to, studio) {
                caret.field.press(aim, false);
                caret.field.let_go();
                caret.aim = Some(aim);
            }
        }
        self.settle();
    }

    /// Letters from the keyboard, or words from the clipboard.
    pub fn type_words(&mut self, words: &str, studio: &Studio) {
        if let Some(caret) = &mut self.caret {
            caret.aim = None;
            caret.field.insert(studio, words);
        }
        self.settle();
    }

    // The pointer

    pub fn hand(&mut self, what: Hand, at: DipPoint, select: bool, studio: &Studio) {
        self.pointer = match what {
            Hand::Away | Hand::Lost => None,
            _ => Some(at),
        };
        match what {
            Hand::Over | Hand::Away => {}
            Hand::Down => self.press(at, select, studio),
            Hand::Drag => {
                if let Some(caret) = &mut self.caret {
                    caret.field.drag(at.x - self.list.x);
                }
                self.settle();
            }
            Hand::Up | Hand::Lost => {
                if let Some(caret) = &mut self.caret {
                    caret.field.let_go();
                }
            }
        }
    }

    fn press(&mut self, at: DipPoint, select: bool, studio: &Studio) {
        let Some(row) = self.row_at(at) else {
            return;
        };
        let is_here = self.caret.as_ref().is_some_and(|caret| caret.row == row);
        if !is_here {
            self.go_to(row, studio);
        }
        if let Some(caret) = &mut self.caret {
            caret.aim = None;
            caret.field.press(at.x - self.list.x, select && is_here);
        }
        self.settle();
    }

    // Motion and drawing

    /// Moves the animations on. Answers whether anything looks different, and when to come back.
    pub fn step(&mut self, now: Instant, calm: bool, is_active: bool) -> (bool, Next) {
        let mut next = Next::Wait;
        let mut changed = self.scroll.step(now, calm);
        if self.scroll.since.is_some() {
            next = Next::Frame;
        }
        if let Some((since, _)) = self.arrival {
            let gone = now.saturating_duration_since(since);
            let goes_on = !calm && gone < motion::LINES_ARRIVE;
            self.arrival = goes_on.then_some((since, gone));
            changed = true;
            if goes_on {
                next = Next::Frame;
            }
        }
        if let Some(caret) = &mut self.caret {
            let (shows, left) = caret.field.blink(now);
            let shows = shows && is_active;
            changed |= shows != caret.shows;
            caret.shows = shows;
            if is_active {
                next = next.sooner(Next::WaitFor(left));
            }
        }
        (changed, next)
    }

    /// How far a line has come in, 0 to 1. The ones further down come later.
    fn arrived(&self, row: usize) -> f32 {
        let Some((_, gone)) = self.arrival else {
            return 1.0;
        };
        let above = row.saturating_sub(self.in_sight().start);
        let wait = motion::LINES_APART.saturating_mul(u32::try_from(above).unwrap_or(u32::MAX));
        let latest = motion::LINES_ARRIVE.saturating_sub(motion::LINE_ARRIVES.duration());
        let gone = gone.saturating_sub(wait.min(latest));
        motion::LINE_ARRIVES.progress(gone, false)
    }

    pub fn paint(&self, p: &Painter, theme: &Theme) {
        p.clipped(self.list, || {
            for i in self.in_sight() {
                if let Some(row) = self.rows.get(i) {
                    self.paint_row(i, row, p, theme);
                }
            }
        });
        self.paint_scroll(p, theme);
    }

    fn paint_row(&self, i: usize, row: &Row, p: &Painter, theme: &Theme) {
        let r = self.row_place(i);
        if let Some(caret) = self.caret.as_ref().filter(|caret| caret.row == i) {
            let look = Look {
                ground: theme.surface,
                ink: theme.ink,
            };
            let (field, baseline) = (&caret.field, r.y + BASELINE);
            return field.paint_with(p, r, baseline, &look, caret.shows);
        }
        if self.hovered() == Some(i) {
            p.fill(r, corner::BUTTON, SNAP.alpha(0.14));
        }
        let t = self.arrived(i);
        let at = DipPoint {
            x: r.x + PAD,
            y: r.y + BASELINE + motion::LINE_RISES * (1.0 - t),
        };
        let text = row.shown(p, r.w - 2.0 * PAD);
        // Marks can be piled up as high as people like, but not over the next line.
        p.clipped(r, || {
            p.words(&text, at, STYLE, Align::Left, theme.ink.alpha(t));
        });
    }

    /// How far down the list is scrolled, right next to it.
    fn paint_scroll(&self, p: &Painter, theme: &Theme) {
        let (list, all) = (self.list, self.height());
        if all <= list.h {
            return;
        }
        let h = (list.h * list.h / all).max(24.0);
        let y = list.y + (list.h - h) * self.scroll.at / self.scroll_most();
        let bar = DipRect::new(list.right() + 6.0, y, 4.0, h);
        p.fill(bar, 2.0, theme.ink.alpha(0.3));
    }
}

impl Row {
    fn has_text(&self) -> bool {
        !self.line.text.trim().is_empty()
    }

    /// The text, or as much of it as is `width` wide.
    fn shown(&self, p: &Painter, width: f32) -> Cow<'_, str> {
        let text = self.line.text.as_str();
        let fits = self.fits.get().unwrap_or_else(|| {
            let fits = fitting(p, text, width);
            self.fits.set(Some(fits));
            fits
        });
        match text.get(..fits) {
            Some(start) if fits < text.len() => Cow::Owned(cut_short(start)),
            _ => Cow::Borrowed(text),
        }
    }
}

fn cut_short(start: &str) -> String {
    format!("{}…", start.trim_end())
}

/// How many bytes of `text` can be shown in `width`, always whole letters. Less than all of them
/// means that "…" comes behind them.
fn fitting(p: &Painter, text: &str, width: f32) -> usize {
    let start = match text.char_indices().nth(MOST_SHOWN) {
        Some((end, _)) => text.get(..end).unwrap_or_default(),
        None if p.measure(text, STYLE) <= width => return text.len(),
        None => text,
    };
    let places: Vec<usize> = typing::places(start).collect();
    let fits = places.partition_point(|place| {
        let start = start.get(..*place).unwrap_or_default();
        p.measure(&cut_short(start), STYLE) <= width
    });
    places.get(fits.saturating_sub(1)).copied().unwrap_or(0)
}

/// The lines as if people had typed them: without signs that could fool them, and none longer than
/// the caret can handle. Also answers whether there was too much.
fn rows_of(lines: &[TextLine]) -> (Vec<Row>, bool) {
    let mut room = TextReading::MOST_CHARACTERS;
    let mut rows = Vec::new();
    for line in lines.iter().take(TextReading::MOST_LINES) {
        let clean = Line::new(&line.text, room);
        room -= clean.text().chars().count();
        if clean.text().trim().is_empty() {
            continue;
        }
        rows.extend(pieces(clean.text()).map(|text| Row {
            line: TextLine {
                place: line.place,
                text: text.to_owned(),
            },
            fits: Cell::default(),
        }));
    }
    let count: usize = lines.iter().map(|line| line.text.chars().count()).sum();
    (
        rows,
        lines.len() > TextReading::MOST_LINES || count > TextReading::MOST_CHARACTERS,
    )
}

/// Cuts between two letters wherever `text` is longer than a line may be.
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let end = match rest.char_indices().nth(MOST_TYPED) {
            // A letter with thousands of marks has to be cut somewhere, too.
            Some((end, _)) => typing::places(rest)
                .take_while(|place| *place <= end)
                .last()
                .filter(|place| *place > 0)
                .unwrap_or(end),
            None => rest.len(),
        };
        let (piece, after) = rest.split_at_checked(end)?;
        rest = after;
        (!piece.is_empty()).then_some(piece)
    })
}

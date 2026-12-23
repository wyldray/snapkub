//! The text in a picture: it comes up while the text is read, people check the lines against the
//! picture and correct them, and one button copies everything.
//!
//! The picture and what it says are private. Nothing here prints them, and only a small copy of the
//! picture is kept.

mod page;
#[cfg(test)]
mod tests;

use std::{
    borrow::Cow,
    cell::Cell,
    time::{Duration, Instant},
};

use application::ports::TextReading;
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, PxSize, Scale},
    motion,
    picture::Picture,
    scaling,
};
use platform::event_loop::Next;

pub use self::page::MOST_TYPED;
use self::page::{Page, ROW};
pub use crate::editor::Change;
use crate::{
    card::mat,
    face::Drop,
    icons,
    inbox::{Cursor, KeyPress},
    painter::{Align, Painter, Studio, Type},
    panel::{Control, Hand, Kind, Stage, View},
    strings::{keys, text as words},
    text_field::PAD,
    theme::{Colour, SHADOW, SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextCommand {
    /// All lines together. The Tab key gets to them as to a button, and the pointer takes hold of
    /// each line.
    Lines,
    CopyAll,
    TryAgain,
    Close,
}

/// What the panel needs its window for.
#[derive(Clone, PartialEq, Eq)]
pub enum Want {
    /// Put `all_text` on the clipboard, and then tell `set_copied`.
    CopyAll,
    /// Put these words on the clipboard. With `cut` the line loses them once they are there, and
    /// typing nothing does that.
    CopyWords {
        words: String,
        cut: bool,
    },
    /// Type the words that are on the clipboard.
    PasteWords,
    /// Read the picture again.
    TryAgain,
    /// The keyboard goes on to this button.
    Focus(TextCommand),
    Close,
}

impl std::fmt::Debug for Want {
    /// Never prints the words: they are what the person captured.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CopyAll => f.write_str("CopyAll"),
            Self::CopyWords { words, cut } => {
                let count = words.chars().count();
                write!(f, "CopyWords({count} characters, cut: {cut})")
            }
            Self::PasteWords => f.write_str("PasteWords"),
            Self::TryAgain => f.write_str("TryAgain"),
            Self::Focus(command) => write!(f, "Focus({command:?})"),
            Self::Close => f.write_str("Close"),
        }
    }
}

pub struct TextPanel {
    /// Just large enough for the preview. Nothing if it could not be made. The text is fine then.
    small: Option<Picture>,
    /// How large the picture itself is. The places of the lines are in its pixels.
    size: PxSize,
    scale: Scale,
    /// The most height the screen leaves for the whole panel.
    room: f32,
    state: State,
    /// `dress` has drawn the preview as it is now.
    is_dressed: Cell<bool>,
}

enum State {
    /// The text is being read. `scan` is how far down the picture the line is, if one moves at all.
    Reading {
        since: Instant,
        scan: Option<f32>,
    },
    Read(Box<Page>),
    Nothing,
    Failed,
}

const WIDTH: f32 = 420.0;
const SIDE: f32 = 16.0;
const INNER: f32 = WIDTH - 2.0 * SIDE;
const INDENT: f32 = 10.0;
const TOP: f32 = 14.0;
const HEADER: f32 = 44.0;
const BUTTON: f32 = 44.0;
/// What the picture lies on.
const MAT: DipRect = DipRect::new(SIDE, TOP + HEADER + 8.0, INNER, 136.0);
/// The most room the picture takes there.
const PREVIEW: DipSize = DipSize::new(368.0, 122.0);
const LIST_TOP: f32 = MAT.y + MAT.h + 10.0;
const MOST_ROWS: usize = 6;
const MAIN_GAP: f32 = 12.0;
const MAIN: f32 = 52.0;
const BELOW_LIST: f32 = MAIN_GAP + MAIN + SIDE;
/// While it waits for the text, and as tall as it ever gets.
pub const SIZE: DipSize = DipSize::new(WIDTH, LIST_TOP + MOST_ROWS as f32 * ROW + BELOW_LIST);
/// Where the words are when there are no lines to show.
const SAYING: DipRect = DipRect::new(SIDE + INDENT, MAT.y + MAT.h + 18.0, INNER - INDENT, 51.0);
const SHEET_SHADOW: Drop = Drop {
    down: 4.0,
    blur: 14.0,
    colour: SHADOW.alpha(0.2),
};
/// The box around a line on the preview.
const BOX_LINE: f32 = 1.5;
const BOX_CORNER: f32 = 3.0;
const BOX_FILL: f32 = 0.12;
const BOX_FILL_TOUCHED: f32 = 0.45;
/// Words that are lower than this on the preview get no line around them, because it would hide them.
const LOW: f32 = 3.0;
/// With more boxes than this none has a line. They are low then anyway, and lines cost the most time.
const MOST_OUTLINED: usize = 500;
/// How many times over the boxes may cover the picture. Real ones hardly overlap.
const MOST_COVERED: f32 = 8.0;
/// The line that passes over the picture, and how far it shines.
const SCAN_LINE: f32 = 3.0;
const SCAN_GLOW: f32 = 16.0;
/// Where lines will come, as shares of the list's width.
const BLANKS: [f32; MOST_ROWS] = [0.46, 0.72, 0.58, 0.8, 0.5, 0.66];
const BLANK_HEIGHT: f32 = 14.0;
/// For things that are not there yet, or not now.
const FAINT: f32 = 0.07;
/// Numbers of the notes. A number is never used for another note.
const NOTE_READING: u32 = 1;
const NOTE_PARTIAL: u32 = 2;
const NOTE_SAYING: u32 = 3;
const NOTE_SAYING_HINT: u32 = 4;

impl TextPanel {
    /// Comes up while the text is read. `scale` is that of the screen it will stand on.
    pub fn new(picture: &Picture, scale: Scale) -> Self {
        let size = sheet_size(picture.size(), scale);
        Self {
            small: scaling::scaled(picture, size).ok(),
            size: picture.size(),
            scale,
            room: f32::INFINITY,
            state: reading(),
            is_dressed: Cell::new(false),
        }
    }

    /// The text is read.
    pub fn show(&mut self, reading: &TextReading) {
        let page = Page::new(reading);
        self.turn_to(match page {
            Some(page) => State::Read(Box::new(page)),
            // Nobody can say that there is no text when a part could not be read.
            None if reading.is_partial => State::Failed,
            None => State::Nothing,
        });
        self.lay_list();
    }

    /// The text could not be read.
    pub fn fail(&mut self) {
        self.turn_to(State::Failed);
    }

    /// The text is being read once more.
    pub fn read_again(&mut self) {
        self.turn_to(reading());
    }

    fn turn_to(&mut self, state: State) {
        self.state = state;
        self.is_dressed.set(false);
    }

    /// The lines as they are now, without the ones that people emptied.
    pub fn all_text(&self) -> String {
        self.page().map(Page::all_text).unwrap_or_default()
    }

    /// Whether all of the text is on the clipboard.
    pub fn set_copied(&mut self, is_copied: bool) {
        if let State::Read(page) = &mut self.state {
            page.is_copied = is_copied;
        }
    }

    pub fn is_copied(&self) -> bool {
        self.page().is_some_and(|page| page.is_copied)
    }

    /// The line passes over the picture.
    pub fn is_scanning(&self) -> bool {
        matches!(self.state, State::Reading { scan: Some(_), .. })
    }

    /// Something changed that `dress` draws.
    pub fn needs_dress(&self) -> bool {
        !self.is_dressed.get()
    }

    /// Says how much height the screen leaves for the panel, in design units. The list gives way to
    /// it, so that the button at the bottom stays on the screen.
    pub fn set_room(&mut self, room: f32) {
        if !room.is_nan() {
            self.room = room;
            self.lay_list();
        }
    }

    pub fn room(&self) -> f32 {
        self.room
    }

    fn page(&self) -> Option<&Page> {
        match &self.state {
            State::Read(page) => Some(page),
            _ => None,
        }
    }

    // Buttons, keys and the pointer

    pub fn choose(&mut self, command: TextCommand, studio: &Studio) -> Option<Want> {
        match command {
            TextCommand::Lines => {
                if let State::Read(page) = &mut self.state {
                    page.enter(studio);
                }
                None
            }
            TextCommand::CopyAll => {
                let has_text = self.page().is_some_and(Page::has_text);
                has_text.then_some(Want::CopyAll)
            }
            TextCommand::TryAgain => Some(Want::TryAgain),
            TextCommand::Close => Some(Want::Close),
        }
    }

    /// The keyboard comes to this line.
    pub fn enter_line(&mut self, line: usize, studio: &Studio) {
        if let State::Read(page) = &mut self.state {
            page.enter_at(line, studio);
        }
    }

    /// A key that no button took.
    pub fn key(&mut self, key: KeyPress, studio: &Studio) -> Option<Want> {
        match &mut self.state {
            State::Read(page) => page.key(key, studio),
            _ => None,
        }
    }

    /// Letters from the keyboard, or words from the clipboard.
    pub fn type_words(&mut self, words: &str, studio: &Studio) {
        if let State::Read(page) = &mut self.state {
            page.type_words(words, studio);
        }
    }

    /// What the pointer does on the lines, in pixels of the panel. Answers what looks different.
    pub fn hand(&mut self, what: Hand, at: PxPoint, select: bool, studio: &Studio) -> Change {
        let State::Read(page) = &mut self.state else {
            return Change::Nothing;
        };
        let before = page.touched();
        page.hand(what, self.scale.point_dip(at), select, studio);
        let is_new = page.touched() != before;
        // The pointer passes over the lines all the time, so this has to cost nothing.
        if is_new || !matches!(what, Hand::Over | Hand::Away) {
            self.lines_and_preview()
        } else {
            Change::Nothing
        }
    }

    pub fn turn_wheel(&mut self, notches: f32) {
        if let State::Read(page) = &mut self.state {
            page.turn_wheel(notches);
        }
    }

    /// What a press would do, as the pointer tells it.
    pub fn cursor(&self, at: PxPoint) -> Cursor {
        let at = self.scale.point_dip(at);
        if self.page().is_some_and(|page| page.list().contains(at)) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }

    // Motion

    /// Moves the animations on. Answers what looks different, and when to come back. Without the
    /// keyboard, as `is_active` tells, there is no caret and nothing to wake up for.
    pub fn step(&mut self, now: Instant, calm: bool, is_active: bool) -> (Change, Next) {
        match &mut self.state {
            State::Reading { since, scan } => {
                let place = scan_at(now.saturating_duration_since(*since));
                let before = std::mem::replace(scan, (!calm).then_some(place));
                let change = if *scan == before {
                    Change::Nothing
                } else {
                    Change::Parts(vec![self.scale.rect_px(MAT)])
                };
                (change, if calm { Next::Wait } else { Next::Frame })
            }
            State::Read(page) => {
                let before = page.touched();
                let (has_changed, next) = page.step(now, calm, is_active);
                // Another line can come under the pointer when the list scrolls.
                let change = match (page.touched() != before, has_changed) {
                    (true, _) => self.lines_and_preview(),
                    (false, true) => Change::Parts(vec![self.lines_part()]),
                    (false, false) => Change::Nothing,
                };
                (change, next)
            }
            State::Nothing | State::Failed => (Change::Nothing, Next::Wait),
        }
    }

    fn lines_and_preview(&self) -> Change {
        Change::Parts(vec![self.lines_part(), self.scale.rect_px(MAT)])
    }

    /// The list and the bar next to it.
    fn lines_part(&self) -> PxRect {
        let list = self.list();
        self.scale
            .rect_px(DipRect::new(list.x, list.y, list.w + SIDE, list.h))
    }

    // Places

    /// Where the lines are, or will be.
    fn list(&self) -> DipRect {
        match self.page() {
            Some(page) => page.list(),
            None => self.list_for(MOST_ROWS, false),
        }
    }

    /// A list for so many lines. The words about missing text take the place of one, so that the
    /// panel is never taller than while it waits for the lines.
    fn list_for(&self, lines: usize, is_partial: bool) -> DipRect {
        let note = if is_partial { ROW } else { 0.0 };
        let fit = ((self.room - LIST_TOP - BELOW_LIST) / ROW).floor();
        let most = fit.clamp(1.0, MOST_ROWS as f32) * ROW - note;
        let h = (lines as f32 * ROW).min(most.max(ROW));
        DipRect::new(SIDE, LIST_TOP + note, INNER, h)
    }

    fn lay_list(&mut self) {
        let list = self
            .page()
            .map(|page| self.list_for(page.len(), page.is_partial));
        if let (State::Read(page), Some(list)) = (&mut self.state, list) {
            page.set_list(list);
        }
    }

    /// The button at the bottom, or the words that say why there is none yet.
    fn main_place(&self) -> DipRect {
        let y = match self.state {
            State::Reading { .. } | State::Read(_) => self.list().bottom() + MAIN_GAP,
            State::Nothing | State::Failed => SAYING.bottom() + MAIN_GAP,
        };
        DipRect::new(SIDE, y, INNER, MAIN)
    }

    /// Where the picture lies on its mat.
    fn sheet(&self) -> PxRect {
        let (c, size) = (MAT.centre(), sheet_size(self.size, self.scale));
        PxRect::new(
            self.scale.px(c.x) - size.w / 2,
            self.scale.px(c.y) - size.h / 2,
            size.w,
            size.h,
        )
    }

    /// Where a part of the picture is on the preview, if any of it is there at all.
    fn on_preview(&self, place: PxRect) -> Option<DipRect> {
        let sheet = self.scale.rect_dip(self.sheet());
        // Nobody knows what a reader says, so a place can be anywhere, or turned around.
        let shares = |from: i32, length: i32, side: i32| {
            let ends = [i64::from(from), i64::from(from) + i64::from(length)];
            let [a, b] = ends.map(|v| v.clamp(0, i64::from(side)) as f32 / side.max(1) as f32);
            (a.min(b), a.max(b))
        };
        let (left, right) = shares(place.x, place.w, self.size.w);
        let (top, bottom) = shares(place.y, place.h, self.size.h);
        (left < right && top < bottom).then(|| {
            DipRect::new(
                sheet.x + left * sheet.w,
                sheet.y + top * sheet.h,
                (right - left) * sheet.w,
                (bottom - top) * sheet.h,
            )
        })
    }

    // Drawing

    fn paint_boxes(&self, page: &Page, p: &Painter) {
        let has_lines = page.len() <= MOST_OUTLINED;
        let sheet = self.scale.rect_dip(self.sheet());
        let mut room = MOST_COVERED * sheet.w * sheet.h;
        let mut before = None;
        for place in page.places() {
            // The parts of a very long line share one place.
            if before.replace(place) == Some(place) {
                continue;
            }
            let Some(r) = self.on_preview(place) else {
                continue;
            };
            room -= r.w * r.h;
            if room < 0.0 {
                break;
            }
            let share = ((r.h - LOW) / LOW).clamp(0.0, 1.0);
            let line = if has_lines { BOX_LINE * share } else { 0.0 };
            paint_box(p, r, BOX_FILL, line);
        }
    }

    /// The boxes of the lines that people are at, over the ones that are there already.
    fn paint_touched(&self, page: &Page, p: &Painter) {
        let more = 1.0 - (1.0 - BOX_FILL_TOUCHED) / (1.0 - BOX_FILL);
        let places = page.touched().into_iter().flatten();
        let places = places.filter_map(|row| page.place(row));
        for r in places.filter_map(|place| self.on_preview(place)) {
            // However low the words are, people have to find them.
            paint_box(p, r, more, BOX_LINE.min((r.h + 2.0) / 6.0));
        }
    }

    fn paint_scan(&self, share: f32, p: &Painter) {
        const STEPS: u8 = 8;
        let sheet = self.scale.rect_dip(self.sheet());
        let line = DipRect::new(
            sheet.x,
            sheet.y + share * (sheet.h - SCAN_LINE),
            sheet.w,
            SCAN_LINE,
        );
        p.clipped(sheet, || {
            for step in 1..=STEPS {
                let reach = SCAN_GLOW * f32::from(step) / f32::from(STEPS);
                let y = line.y - reach;
                let glow = DipRect::new(line.x, y, line.w, line.h + 2.0 * reach);
                p.fill(glow, 0.0, SNAP.alpha(0.06));
            }
            p.fill(line, 0.0, SNAP);
        });
    }

    /// The panel as it will be, so that little changes when the lines come.
    fn paint_waiting(&self, p: &Painter, theme: &Theme) {
        let list = self.list();
        let rows = (list.h / ROW) as usize;
        for (i, share) in BLANKS.iter().take(rows).enumerate() {
            let y = list.y + (i as f32 + 0.5) * ROW - BLANK_HEIGHT / 2.0;
            let r = DipRect::new(list.x + PAD, y, list.w * share, BLANK_HEIGHT);
            p.fill(r, corner::SMALL, theme.ink.alpha(FAINT));
        }
        let place = self.main_place();
        p.fill(place, corner::BUTTON, theme.ink.alpha(FAINT));
        let style = Type::medium(18.0);
        p.text(words::READING, place, style, Align::Centre, theme.ink);
    }
}

fn reading() -> State {
    State::Reading {
        since: Instant::now(),
        scan: None,
    }
}

/// How large a picture is shown, in pixels of the screen. Never larger than it is.
fn sheet_size(picture: PxSize, scale: Scale) -> PxSize {
    scaling::fit(picture, scale.size_px(PREVIEW))
}

/// How far down the line is after this time, 0 to 1. It goes back and forth.
pub(crate) fn scan_at(elapsed: Duration) -> f32 {
    let way = motion::SCAN.duration().as_nanos().max(1);
    let ways = elapsed.as_nanos() / way;
    let part = (elapsed.as_nanos() % way) as f32 / way as f32;
    let t = motion::SCAN.easing.at(part);
    if ways.is_multiple_of(2) { t } else { 1.0 - t }
}

/// A box around words at `r`. Its line lies mostly beside them.
fn paint_box(p: &Painter, r: DipRect, fill: f32, line: f32) {
    let share = line / BOX_LINE;
    let r = r.inset(-share);
    let round = (BOX_CORNER * share).min(r.h / 3.0);
    p.fill(r, round, SNAP.alpha(fill));
    if line > 0.0 {
        let round = (round - line / 2.0).max(0.0);
        p.outline(r.inset(line / 2.0), round, line, SNAP);
    }
}

/// Where what happened and what people can do about it are.
fn saying_lines() -> (DipRect, DipRect) {
    let line = |y, h| DipRect::new(SAYING.x, SAYING.y + y, SAYING.w, h);
    (line(0.0, 27.0), line(27.0, 24.0))
}

/// What happened, and what people can do about it.
fn paint_saying(title: &str, hint: &str, p: &Painter, theme: &Theme) {
    let (first, second) = saying_lines();
    let style = Type::medium(18.0);
    p.text(title, first, style, Align::Left, theme.ink);
    let style = Type::regular(16.0);
    p.text(hint, second, style, Align::Left, theme.muted);
}

/// Where the words about missing text are.
fn partial_place() -> DipRect {
    DipRect::new(SIDE + PAD, LIST_TOP, INNER - PAD, ROW)
}

/// An icon and words, together in the middle of a button.
fn paint_main(p: &Painter, r: DipRect, icon: &str, label: &str, ink: Colour) {
    const ICON: f32 = 22.0;
    const BETWEEN: f32 = 10.0;
    let style = Type::medium(18.0);
    let w = ICON + BETWEEN + p.measure(label, style);
    let x = r.centre().x - w / 2.0;
    let square = DipRect::new(x, r.centre().y - ICON / 2.0, ICON, ICON);
    p.icon(icon, icons::VIEW, square, icons::STROKE, ink);
    let text = DipRect::new(square.right() + BETWEEN, r.y, w, r.h);
    p.text(label, text, style, Align::Left, ink);
}

impl View for TextPanel {
    type Command = TextCommand;

    fn size(&self) -> DipSize {
        let h = match self.state {
            State::Nothing => SAYING.bottom() + 25.0,
            _ => self.main_place().bottom() + SIDE,
        };
        DipSize::new(WIDTH, h)
    }

    fn controls(&self) -> Vec<Control<TextCommand>> {
        use TextCommand as C;
        let mut all = Vec::new();
        match &self.state {
            State::Read(page) => {
                all.push(Control {
                    kind: Kind::Bare,
                    // Only the keyboard finds it here. The pointer goes to the lines themselves.
                    within: Some(DipRect::default()),
                    ..Control::plain(C::Lines, page.list())
                });
                let main = Control::main(C::CopyAll, self.main_place());
                all.push(if page.has_text() {
                    main.tip(words::COPY_TIP)
                } else {
                    Control {
                        kind: Kind::Off,
                        ..main
                    }
                });
            }
            State::Failed => all.push(Control::main(C::TryAgain, self.main_place())),
            State::Reading { .. } | State::Nothing => {}
        }
        let close = DipRect::new(WIDTH - SIDE - BUTTON, TOP, BUTTON, BUTTON);
        all.push(Control::plain(C::Close, close).tip(words::CLOSE));
        all
    }

    fn can_drag(&self, at: DipPoint) -> bool {
        self.page().is_none_or(|page| !page.list().contains(at))
    }

    fn canvas(&self) -> Option<PxRect> {
        self.page().map(|page| self.scale.rect_px(page.list()))
    }

    fn is_typing(&self) -> bool {
        self.page().is_some_and(Page::has_caret)
    }

    fn rescale(&mut self, scale: Scale) {
        self.scale = scale;
        self.is_dressed.set(false);
    }

    fn dress(&self, stage: &mut Stage) {
        let theme = stage.theme();
        // Without the preview the text can still be read and copied.
        let _ = stage.paint(|p| mat(p, MAT, &theme));
        let sheet = self.sheet();
        if let Some(small) = &self.small
            && let Ok(small) = scaling::scaled(small, sheet.size())
        {
            stage.shadow(sheet, SHEET_SHADOW, MAT);
            stage.picture(&small, sheet.origin(), MAT);
        }
        if let Some(page) = self.page() {
            let _ = stage.paint(|p| self.paint_boxes(page, p));
        }
        self.is_dressed.set(true);
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let title = DipRect::new(SIDE + INDENT, TOP, INNER - BUTTON - INDENT, HEADER);
        let style = Type::medium(20.0);
        p.text(words::TITLE, title, style, Align::Left, theme.ink);
        match &self.state {
            State::Reading { scan, .. } => {
                if let Some(share) = scan {
                    self.paint_scan(*share, p);
                }
                self.paint_waiting(p, theme);
            }
            State::Read(page) => {
                self.paint_touched(page, p);
                if page.is_partial {
                    let style = Type::regular(15.0);
                    p.text(
                        words::PARTIAL,
                        partial_place(),
                        style,
                        Align::Left,
                        theme.muted,
                    );
                }
                page.paint(p, theme);
            }
            State::Nothing => paint_saying(words::NOTHING, words::NOTHING_HINT, p, theme),
            State::Failed => paint_saying(words::FAILED, words::FAILED_HINT, p, theme),
        }
    }

    fn paint_control(&self, c: &Control<TextCommand>, _: bool, p: &Painter, theme: &Theme) {
        let ink = if c.kind == Kind::Off {
            p.fill(c.place, c.radius, theme.ink.alpha(FAINT));
            theme.ink.alpha(0.4)
        } else {
            WHITE
        };
        match c.command {
            // Drawn together with the rest.
            TextCommand::Lines => {}
            TextCommand::CopyAll => {
                let (icon, label) = if self.is_copied() {
                    (icons::TICK, words::COPIED)
                } else {
                    (icons::COPY, words::COPY_ALL)
                };
                paint_main(p, c.place, icon, label, ink);
            }
            TextCommand::TryAgain => {
                paint_main(p, c.place, icons::AGAIN, words::TRY_AGAIN, ink);
            }
            TextCommand::Close => {
                let square = c.place.inset(11.0);
                p.icon(icons::CLOSE, icons::VIEW, square, icons::STROKE, theme.ink);
            }
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<TextCommand>) -> Spoken {
        match c.command {
            TextCommand::Lines => Spoken::new(words::LINES).role(Role::Lines),
            TextCommand::CopyAll if self.page().is_some_and(|page| page.is_copied) => {
                Spoken::new(words::COPIED).key(keys::COPY)
            }
            TextCommand::CopyAll => Spoken::new(words::COPY_TIP),
            TextCommand::TryAgain => Spoken::new(words::TRY_AGAIN),
            TextCommand::Close => Spoken::new(words::CLOSE),
        }
    }

    /// What the panel says besides its buttons, and the lines, as many as can be told at once.
    fn notes(&self) -> Vec<Note> {
        let saying = |title, hint| {
            let (first, second) = saying_lines();
            vec![
                Note::new(NOTE_SAYING, title, first),
                Note::new(NOTE_SAYING_HINT, hint, second),
            ]
        };
        match &self.state {
            State::Reading { .. } => {
                vec![Note::new(NOTE_READING, words::READING, self.main_place())]
            }
            State::Read(page) => {
                let mut notes = Vec::new();
                if page.is_partial {
                    notes.push(Note::new(NOTE_PARTIAL, words::PARTIAL, partial_place()));
                }
                notes.extend(page.notes());
                notes
            }
            State::Nothing => saying(words::NOTHING, words::NOTHING_HINT),
            State::Failed => saying(words::FAILED, words::FAILED_HINT),
        }
    }

    /// How the reading ended: with text, with no text, or not at all. And whether it was copied.
    fn news(&self) -> Vec<String> {
        match &self.state {
            State::Reading { .. } => Vec::new(),
            State::Read(page) => {
                let mut news = vec![words::ready(page.len())];
                if page.is_partial {
                    news.push(words::PARTIAL.to_owned());
                }
                if page.is_copied {
                    news.push(words::COPIED.to_owned());
                }
                news
            }
            State::Nothing => vec![words::NOTHING.to_owned()],
            State::Failed => vec![words::FAILED.to_owned()],
        }
    }
}

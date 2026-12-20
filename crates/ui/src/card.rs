//! The card that comes up after a capture: what was taken, that it is ready to paste, and what
//! else can be done with it.

use std::borrow::Cow;

pub use application::pictures::Copied;
use application::ports::PortError;
use domain::{
    geometry::{DipRect, DipSize, PxPoint, PxRect, PxSize, Scale},
    picture::Picture,
    scaling,
};

use crate::{
    face::{Drop, Stage},
    icons,
    painter::{Align, Painter, Studio, Type},
    panel::{Control, Kind, View},
    strings::card as words,
    theme::{Colour, SHADOW, SNAP, Theme, WHITE, corner},
    voice::{Note, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardCommand {
    Edit,
    /// A click on the picture, which does the same.
    Picture,
    Pin,
    Save,
    Read,
    More,
    /// Leaves this picture out of the set.
    Alone,
    CopyAgain,
}

/// What goes on the card.
#[derive(Clone, Copy)]
pub struct Contents<'a> {
    pub picture: &'a Picture,
    /// How many screens of what people scrolled through it shows.
    pub screens: i32,
    /// Which picture of the set it is, if it belongs to one.
    pub step: Option<usize>,
    pub copied: Copied,
}

pub struct Card {
    /// Already at the size it is shown, so nothing large stays in memory.
    thumb: Picture,
    /// The small picture is only the top of one that would be a thin strip as a whole.
    is_top: bool,
    screens: i32,
    /// What went wrong, with a line break where it has to wrap.
    warning: Option<String>,
    /// Which picture of the set this is.
    number: Option<usize>,
    /// How wide its step number is.
    number_width: f32,
    /// How wide the words are that tell how long it is.
    long_width: f32,
    alone_width: f32,
    pub copied: Copied,
    /// How much of the card's time is left, 1 to 0.
    pub left: f32,
    /// Saved, and how large the tick is drawn.
    pub saved: Option<f32>,
}

pub const SIZE: DipSize = DipSize { w: 320.0, h: 236.0 };
const PAD: f32 = 10.0;
/// What the picture lies on.
const MAT: DipRect = DipRect {
    x: PAD,
    y: PAD,
    w: SIZE.w - 2.0 * PAD,
    h: 118.0,
};
const STATUS: DipRect = DipRect {
    y: MAT.y + MAT.h,
    h: 36.0,
    ..MAT
};
const BUTTONS: DipRect = DipRect {
    y: STATUS.y + STATUS.h,
    h: 60.0,
    ..MAT
};
const GRID: f32 = 20.0;
const ALONE: DipSize = DipSize { w: 256.0, h: 112.0 };
const IN_SET: DipSize = DipSize { w: 236.0, h: 96.0 };
/// A picture in a set lies a little lower, to make room for the sheets behind it.
const SET_DROP: f32 = 5.0;
/// Numbers of the notes. A number is never used for another note.
const NOTE_NUMBER: u32 = 1;
const NOTE_STATUS: u32 = 2;
const NOTE_LONG: u32 = 3;
const NOTE_WARNING: u32 = 4;
/// The top of a long picture is shown this wide, and only if all of it would be narrower.
const TOP_WIDTH: f32 = 168.0;
const WARNING_STYLE: Type = Type::regular(14.0);
const WARNING_LINE: f32 = 20.0;
const WARNING_LEFT: f32 = 42.0;
const CHIP_HEIGHT: f32 = 28.0;
const CHIP_PAD: f32 = 10.0;
const CHIP_GAP: f32 = 8.0;
const CHIP_STYLE: Type = Type::regular(14.0);
const NUMBER_STYLE: Type = Type::medium(14.0);
const STATUS_STYLE: Type = Type::regular(15.0);
const SHEET_SHADOW: Drop = Drop {
    down: 4.0,
    blur: 14.0,
    colour: SHADOW.alpha(0.2),
};
pub const CHIP_SHADOW: Drop = Drop {
    down: 1.0,
    blur: 4.0,
    colour: SHADOW.alpha(0.22),
};

impl Card {
    pub fn new(what: Contents, scale: Scale, studio: &Studio) -> Result<Self, PortError> {
        let (number, copied) = (what.step, what.copied);
        let (thumb, is_top) = Self::shrunk(what.picture, number.is_some(), scale)?;
        Ok(Self {
            thumb,
            is_top,
            screens: what.screens,
            warning: None,
            number,
            long_width: studio.measure(&words::long(what.screens), NUMBER_STYLE),
            number_width: number.map_or(0.0, |n| studio.measure(&words::number(n), NUMBER_STYLE)),
            alone_width: studio.measure(words::ALONE, CHIP_STYLE) + 2.0 * (CHIP_PAD + CHIP_GAP),
            copied,
            left: 1.0,
            saved: None,
        })
    }

    /// The picture no longer belongs to a set. The card shows it as it shows a picture that stands
    /// alone: no step number, no sheets behind it, and no button to leave the set. It stays as
    /// large as it was, so nothing around it moves.
    pub fn leave_set(&mut self, picture: &Picture, scale: Scale) -> Result<(), PortError> {
        (self.thumb, self.is_top) = Self::shrunk(picture, false, scale)?;
        self.number = None;
        Ok(())
    }

    /// The small picture, and whether it is only the top of a long one.
    fn shrunk(picture: &Picture, in_set: bool, scale: Scale) -> Result<(Picture, bool), PortError> {
        let room = if in_set { IN_SET } else { ALONE };
        let whole = picture.size();
        let size = scaling::fit(whole, scale.size_px(room));
        let wide = scale.px(TOP_WIDTH).min(whole.w);
        if size.w >= wide || whole.h <= whole.w {
            return Ok((scaling::scaled(picture, size)?, false));
        }
        let high = i64::from(whole.h) * i64::from(wide) / i64::from(whole.w);
        let size = PxSize::new(wide, i32::try_from(high).unwrap_or(i32::MAX).max(1));
        let seen = scale.px(MAT.h - Self::top_of(in_set)).min(size.h);
        let all = PxRect::new(0, 0, whole.w, whole.h);
        let top = scaling::scaled_rows(picture, all, size, 0..seen)?;
        Ok((top, true))
    }

    /// Where the top of a long picture begins on the mat, which it leaves at the bottom.
    fn top_of(in_set: bool) -> f32 {
        if in_set { 20.0 } else { 10.0 }
    }

    /// Says what did not work.
    pub fn warn(&mut self, words: &str, studio: &Studio) {
        let room = MAT.w - WARNING_LEFT - 12.0;
        // Words that cannot be wrapped are still better than none.
        let wrapped = studio.wrapped(words, WARNING_STYLE, room);
        self.warning = Some(wrapped.unwrap_or_else(|_| words.to_owned()));
    }

    /// Answers whether there was one.
    pub fn forget_warning(&mut self) -> bool {
        self.warning.take().is_some()
    }

    /// Over the status, and as high as the words need.
    fn warning_place(words: &str) -> DipRect {
        let h = words.lines().count() as f32 * WARNING_LINE + 16.0;
        let h = h.max(STATUS.h);
        DipRect {
            y: STATUS.bottom() - h,
            h,
            ..STATUS
        }
    }

    fn paint_warning(words: &str, p: &Painter, theme: &Theme) {
        let place = Self::warning_place(words);
        p.fill(place, corner::BUTTON, theme.surface);
        p.outline(place, corner::BUTTON, 1.0, theme.line);
        let sign = icons::leading(place, 12.0, 20.0);
        p.icon(
            icons::WARNING,
            icons::VIEW,
            sign,
            icons::STROKE,
            theme.snap_text,
        );
        let lines = words.lines().count() as f32;
        let mut y = place.centre().y - lines * WARNING_LINE / 2.0;
        for line in words.lines() {
            let x = place.x + WARNING_LEFT;
            let row = DipRect::new(x, y, place.right() - x, WARNING_LINE);
            p.text(line, row, WARNING_STYLE, Align::Left, theme.ink);
            y += WARNING_LINE;
        }
    }

    /// Where the small picture lies on the card, in pixels.
    pub fn thumb_place(&self, scale: Scale) -> PxRect {
        let drop = if self.number.is_some() { SET_DROP } else { 0.0 };
        let c = MAT.centre();
        let size = self.thumb.size();
        if self.is_top {
            let y = scale.px(MAT.y + Self::top_of(self.number.is_some()));
            return PxRect::new(scale.px(c.x) - size.w / 2, y, size.w, size.h);
        }
        PxRect::new(
            scale.px(c.x) - size.w / 2,
            scale.px(c.y + drop) - size.h / 2,
            size.w,
            size.h,
        )
    }

    fn alone(&self) -> DipRect {
        let w = self.alone_width;
        DipRect::new(MAT.right() - w, MAT.y, w, CHIP_HEIGHT + 2.0 * CHIP_GAP)
    }

    fn number_chip(&self, p: &Painter, n: usize) -> DipRect {
        number_chip(p.measure(&words::number(n), NUMBER_STYLE))
    }

    /// How long the picture is, where the mat ends.
    fn long_chip(width: f32) -> DipRect {
        let chip = number_chip(width);
        DipRect {
            x: MAT.right() - CHIP_GAP - chip.w,
            y: MAT.bottom() - CHIP_GAP - chip.h,
            ..chip
        }
    }

    /// How long the picture is, if it is longer than people see at once. A warning needs the room.
    fn length(&self) -> Option<String> {
        (self.screens > 1 && self.warning.is_none()).then(|| words::long(self.screens))
    }

    /// What the status line says, if it says anything.
    fn status(&self) -> Option<String> {
        match self.copied {
            Copied::Set(n) if n > 1 => Some(words::set_copied(n)),
            Copied::Picture | Copied::Set(_) => Some(words::COPIED.to_owned()),
            Copied::No => None,
        }
    }

    /// Whether the line is there that says how long the card stays.
    pub fn shows_time(&self) -> bool {
        self.warning.is_none() && self.copied != Copied::No
    }

    fn paint_status(&self, p: &Painter, theme: &Theme) {
        let Some(text) = self.status() else {
            return;
        };
        let tick = icons::leading(STATUS, 8.0, 20.0);
        p.icon(
            icons::TICK,
            icons::VIEW,
            tick,
            icons::STROKE,
            theme.snap_text,
        );
        let from = tick.right() + 8.0;
        let r = DipRect::new(from, STATUS.y, STATUS.right() - 8.0 - from, STATUS.h);
        p.text(&text, r, STATUS_STYLE, Align::Left, theme.ink);
        let bar = from + p.measure(&text, STATUS_STYLE) + 12.0;
        let bar = DipRect::new(bar, STATUS.centre().y - 2.0, r.right() - bar, 4.0);
        if bar.w > 0.0 {
            p.fill(bar, 2.0, theme.line);
            let left = DipRect {
                w: bar.w * self.left.clamp(0.0, 1.0),
                ..bar
            };
            p.fill(left, 2.0, SNAP);
        }
    }

    fn paint_button(&self, c: &Control<CardCommand>, p: &Painter, theme: &Theme) {
        let (icon, label) = match c.command {
            CardCommand::Edit => (icons::EDIT, words::EDIT),
            CardCommand::Pin => (icons::PIN, words::PIN),
            CardCommand::Save if self.saved.is_some() => (icons::TICK, words::SAVED),
            CardCommand::Save => (icons::SAVE, words::SAVE),
            CardCommand::Read => (icons::READ, words::READ),
            CardCommand::More => (icons::MORE, words::MORE),
            CardCommand::Picture | CardCommand::Alone | CardCommand::CopyAgain => return,
        };
        let ink = if c.kind == Kind::Off {
            theme.ink.alpha(0.4)
        } else {
            theme.ink
        };
        let tick = self.saved.filter(|_| c.command == CardCommand::Save);
        let r = c.place;
        let square = DipRect::new(r.centre().x - 12.0, r.y + 6.0, 24.0, 24.0);
        p.turned(square.centre(), tick.unwrap_or(1.0), 0.0, || {
            let colour = if tick.is_some() { theme.snap_text } else { ink };
            p.icon(icon, icons::VIEW, square, icons::STROKE, colour);
        });
        let text = DipRect::new(r.x, square.bottom() + 3.0, r.w, 21.0);
        p.text(label, text, Type::regular(14.0), Align::Centre, ink);
    }
}

impl View for Card {
    type Command = CardCommand;

    fn size(&self) -> DipSize {
        SIZE
    }

    fn controls(&self) -> Vec<Control<CardCommand>> {
        const COLUMNS: [(CardCommand, f32); 5] = [
            (CardCommand::Edit, 1.0),
            (CardCommand::Pin, 1.0),
            (CardCommand::Save, 1.0),
            (CardCommand::Read, 1.42),
            (CardCommand::More, 1.1),
        ];
        let unit = BUTTONS.w / COLUMNS.iter().map(|(_, share)| share).sum::<f32>();
        let mut x = BUTTONS.x;
        let mut all: Vec<_> = COLUMNS
            .iter()
            .map(|(command, share)| {
                let place = DipRect::new(x, BUTTONS.y, share * unit, BUTTONS.h);
                x = place.right();
                let button = Control::plain(*command, place);
                match command {
                    CardCommand::More => button.tip(words::MORE_TIP),
                    _ => button,
                }
            })
            .collect();
        all.push(Control {
            kind: Kind::Bare,
            mouse_only: true,
            ..Control::plain(CardCommand::Picture, MAT).tip(words::PICTURE)
        });
        if self.number.is_some() {
            all.push(Control {
                kind: Kind::Bare,
                radius: corner::SMALL,
                ..Control::plain(CardCommand::Alone, self.alone()).tip(words::ALONE_TIP)
            });
        }
        if self.copied == Copied::No && self.warning.is_none() {
            all.push(Control::plain(CardCommand::CopyAgain, STATUS));
        }
        all
    }

    fn dress(&self, stage: &mut Stage) {
        let theme = stage.theme();
        let scale = stage.scale();
        let thumb = self.thumb_place(scale);
        let sheet = scale.rect_dip(thumb);
        // Without its mat the picture still shows, so a failed drawing is no reason to stop.
        let _ = stage.paint(|p| mat(p, MAT, &theme));
        stage.shadow(thumb, SHEET_SHADOW, MAT);
        if self.number.is_some() {
            let _ = stage.paint(|p| {
                p.inside(MAT, corner::BUTTON, || pile(p, sheet, 6.0, &theme));
            });
        }
        stage.picture(&self.thumb, PxPoint::new(thumb.x, thumb.y), MAT);
        if let Some(length) = self.length() {
            let chip = Self::long_chip(stage.measure(&length, NUMBER_STYLE));
            stage.shadow(stage.px(chip), CHIP_SHADOW, MAT);
        }
        if let Some(n) = self.number {
            let width = stage.measure(&words::number(n), NUMBER_STYLE);
            for chip in [number_chip(width), chip_in(self.alone())] {
                let place = stage.px(chip);
                stage.shadow(place, CHIP_SHADOW, MAT);
            }
        }
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        if let Some(length) = self.length() {
            let chip = Self::long_chip(p.measure(&length, NUMBER_STYLE));
            p.fill(chip, corner::SMALL, theme.surface);
            p.text(&length, chip, NUMBER_STYLE, Align::Centre, theme.ink);
        }
        if let Some(n) = self.number {
            let chip = self.number_chip(p, n);
            p.fill(chip, corner::SMALL, theme.surface);
            p.text(
                &words::number(n),
                chip,
                NUMBER_STYLE,
                Align::Centre,
                theme.ink,
            );
        }
        match &self.warning {
            Some(words) => Self::paint_warning(words, p, theme),
            None => self.paint_status(p, theme),
        }
    }

    fn paint_control(&self, c: &Control<CardCommand>, hover: bool, p: &Painter, theme: &Theme) {
        match c.command {
            CardCommand::Picture if hover => {
                p.outline(MAT.inset(1.0), corner::BUTTON, 2.0, SNAP);
            }
            CardCommand::Picture => {}
            CardCommand::Alone => paint_chip(p, chip_in(c.place), words::ALONE, hover, theme),
            CardCommand::CopyAgain => {
                let text = c.place.inset(8.0);
                p.text(
                    words::COPY_AGAIN,
                    text,
                    STATUS_STYLE,
                    Align::Left,
                    theme.snap_text,
                );
            }
            _ => self.paint_button(c, p, theme),
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<CardCommand>) -> Spoken {
        match c.command {
            CardCommand::Edit => Spoken::new(words::EDIT),
            CardCommand::Picture => Spoken::new(words::PICTURE),
            CardCommand::Pin => Spoken::new(words::PIN),
            CardCommand::Save if self.saved.is_some() => Spoken::new(words::SAVED),
            CardCommand::Save => Spoken::new(words::SAVE),
            CardCommand::Read => Spoken::new(words::READ),
            CardCommand::More => Spoken::new(words::MORE).hint(words::MORE_TIP),
            CardCommand::Alone => Spoken::new(words::ALONE).hint(words::ALONE_TIP),
            CardCommand::CopyAgain => Spoken::new(words::COPY_AGAIN),
        }
    }

    /// The step number and the status line. Without a copy, the status line is a button.
    fn notes(&self) -> Vec<Note> {
        let mut notes = Vec::new();
        if let Some(n) = self.number {
            let place = number_chip(self.number_width);
            notes.push(Note::new(NOTE_NUMBER, words::number(n), place));
        }
        if let Some(length) = self.length() {
            let place = Self::long_chip(self.long_width);
            notes.push(Note::new(NOTE_LONG, length, place));
        }
        if let Some(warning) = &self.warning {
            let place = Self::warning_place(warning);
            notes.push(Note::new(NOTE_WARNING, warning.replace('\n', ""), place));
        } else if let Some(status) = self.status() {
            notes.push(Note::new(NOTE_STATUS, status, STATUS));
        }
        notes
    }

    fn news(&self) -> Vec<String> {
        let status = self.status();
        let status = status.unwrap_or_else(|| words::COPY_AGAIN.to_owned());
        let warning = self.warning.as_ref().map(|w| w.replace('\n', ""));
        std::iter::once(status).chain(warning).collect()
    }
}

fn number_chip(text_width: f32) -> DipRect {
    let w = text_width + 2.0 * CHIP_PAD;
    DipRect::new(MAT.x + CHIP_GAP, MAT.y + CHIP_GAP, w, CHIP_HEIGHT)
}

/// The visible part of a chip button, whose whole area is easier to hit.
pub fn chip_in(r: DipRect) -> DipRect {
    let y = r.centre().y - CHIP_HEIGHT / 2.0;
    DipRect::new(r.x + CHIP_GAP, y, r.w - 2.0 * CHIP_GAP, CHIP_HEIGHT)
}

/// A small button with words on it, for use on top of pictures.
pub fn paint_chip(p: &Painter, chip: DipRect, words: &str, hover: bool, theme: &Theme) {
    let (ground, ink): (Colour, Colour) = if hover {
        (SNAP, WHITE)
    } else {
        (theme.surface, theme.ink)
    };
    p.fill(chip, corner::SMALL, ground);
    p.text(words, chip, CHIP_STYLE, Align::Centre, ink);
}

/// Paper with a grid, for pictures to lie on.
pub fn mat(p: &Painter, r: DipRect, theme: &Theme) {
    p.fill(r, corner::BUTTON, theme.mat);
    p.inside(r, corner::BUTTON, || {
        let lines = |length: f32| {
            (0..)
                .map(|i| i as f32 * GRID)
                .take_while(move |v| *v < length)
        };
        for x in lines(r.w) {
            p.fill(DipRect::new(r.x + x, r.y, 1.0, r.h), 0.0, theme.grid);
        }
        for y in lines(r.h) {
            p.fill(DipRect::new(r.x, r.y + y, r.w, 1.0), 0.0, theme.grid);
        }
    });
}

/// Two sheets behind the picture and a line around it: there are more where this came from.
pub fn pile(p: &Painter, sheet: DipRect, step: f32, theme: &Theme) {
    for away in [2.0 * step, step] {
        let r = sheet.offset(away, -away);
        p.fill(r, 0.0, theme.sheet_edge);
        p.fill(r.inset(1.0), 0.0, theme.surface);
    }
    p.fill(sheet.inset(-1.0), 0.0, theme.sheet_edge);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heard::{assert_named, names},
        strings::notice,
    };

    fn picture(w: i32, h: i32) -> Picture {
        let size = PxSize::new(w, h);
        Picture::new(size, vec![0xff20_4060; (w * h) as usize]).unwrap()
    }

    fn card(picture: &Picture, step: Option<usize>, copied: Copied, studio: &Studio) -> Card {
        let what = Contents {
            picture,
            screens: 1,
            step,
            copied,
        };
        Card::new(what, Scale::ONE, studio).unwrap()
    }

    fn commands(card: &Card) -> Vec<CardCommand> {
        card.controls().iter().map(|c| c.command).collect()
    }

    #[test]
    fn a_picture_that_left_its_set_gets_the_card_of_a_picture_alone() {
        let studio = Studio::new().unwrap();
        let (scale, big) = (Scale::ONE, picture(800, 600));
        let mut card = card(&big, Some(3), Copied::Set(3), &studio);
        let alone = super::tests::card(&big, None, Copied::Picture, &studio);
        assert!(commands(&card).contains(&CardCommand::Alone));
        let size = card.size();

        card.leave_set(&big, scale).unwrap();
        card.copied = Copied::Picture;

        assert_eq!(commands(&card), commands(&alone));
        assert_eq!(card.thumb_place(scale), alone.thumb_place(scale));
        assert_eq!(card.number, None);
        // The card keeps its size, so that it stays where it is.
        assert_eq!(card.size(), size);
    }

    #[test]
    fn a_long_picture_shows_its_top_instead_of_a_thin_strip() {
        let studio = Studio::new().unwrap();
        let mut argb = vec![0xffff_ffff; 400 * 8000];
        argb[..400 * 200].fill(0xff20_4060);
        let long = Picture::new(PxSize::new(400, 8000), argb).unwrap();
        for step in [None, Some(2)] {
            let what = Contents {
                picture: &long,
                screens: 8,
                step,
                copied: Copied::Picture,
            };
            let card = Card::new(what, Scale::ONE, &studio).unwrap();
            let place = card.thumb_place(Scale::ONE);
            assert_eq!(place.w, TOP_WIDTH as i32);
            // It goes on below the mat.
            assert_eq!(place.bottom(), MAT.bottom() as i32);
            let first = card.thumb.pixel(PxPoint::new(80, 40));
            assert_eq!(first, Some(0xff20_4060));
            let scene = assert_named(&card, "long");
            assert!(names(&scene).contains(&"ยาว 8 หน้าจอ"));
        }
        // What is wide enough as a whole is shown as a whole.
        let what = Contents {
            picture: &picture(1600, 900),
            screens: 3,
            step: None,
            copied: Copied::Picture,
        };
        let card = Card::new(what, Scale::ONE, &studio).unwrap();
        assert_eq!(card.thumb.size(), PxSize::new(199, 112));
    }

    #[test]
    fn every_warning_fits_on_the_card() {
        let studio = Studio::new().unwrap();
        let mut card = card(&picture(800, 600), Some(2), Copied::No, &studio);
        for words in [
            notice::SET_FULL,
            notice::NOT_KEPT,
            notice::SAVE_OPEN,
            notice::SAVE_FAILED,
            notice::TOO_MANY_PINS,
            notice::PIN_FAILED,
            notice::READ_FAILED,
            notice::EDIT_FAILED,
            notice::LONG_FULL,
        ] {
            card.warn(words, &studio);
            let place = Card::warning_place(card.warning.as_deref().unwrap());
            assert!(place.y >= MAT.y + 40.0, "{words}");
            assert!(names(&assert_named(&card, words)).contains(&words));
            assert!(card.news().iter().any(|n| n == words));
        }
        assert!(card.forget_warning() && !card.forget_warning());
        assert!(commands(&card).contains(&CardCommand::CopyAgain));
    }

    #[test]
    fn every_state_of_the_card_has_names_for_all_it_shows() {
        let studio = Studio::new().unwrap();
        let big = picture(800, 600);
        for number in [None, Some(2)] {
            for copied in [Copied::Picture, Copied::Set(1), Copied::Set(3), Copied::No] {
                for saved in [None, Some(1.0)] {
                    let mut card = card(&big, number, copied, &studio);
                    card.saved = saved;
                    let state = format!("{number:?} {copied:?} {saved:?}");
                    let scene = assert_named(&card, &state);
                    assert_eq!(scene.title, words::TITLE);
                    let said = names(&scene);
                    for name in ["แก้ไข", "ปัก", "ดึงข้อความ", "แคปต่อ"]
                    {
                        assert!(said.contains(&name), "{state}: no {name}");
                    }
                    let save = if saved.is_some() {
                        "เซฟแล้ว"
                    } else {
                        "เซฟ"
                    };
                    assert!(said.contains(&save), "{state}: no {save}");
                    // The words on the card that are on no button, and what is news.
                    let step = said.contains(&"ภาพที่ 2");
                    assert_eq!(step, number.is_some(), "{state}");
                    assert_eq!(said.contains(&words::ALONE), number.is_some(), "{state}");
                    let again = said.contains(&words::COPY_AGAIN);
                    assert_eq!(again, copied == Copied::No, "{state}");
                    let status = match copied {
                        Copied::Set(3) => words::set_copied(3),
                        Copied::No => words::COPY_AGAIN.to_owned(),
                        _ => words::COPIED.to_owned(),
                    };
                    assert_eq!(card.news(), [status], "{state}");
                }
            }
        }
    }
}

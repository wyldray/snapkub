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
    Pin,
    Save,
    Read,
    More,
    /// Leaves this picture out of the set.
    Alone,
    CopyAgain,
}

pub struct Card {
    /// Already at the size it is shown, so nothing large stays in memory.
    thumb: Picture,
    /// Which picture of the set this is.
    number: Option<usize>,
    /// How wide its step number is.
    number_width: f32,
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
    /// `number` says which picture of the set this is, if it belongs to one.
    pub fn new(
        picture: &Picture,
        number: Option<usize>,
        copied: Copied,
        scale: Scale,
        studio: &Studio,
    ) -> Result<Self, PortError> {
        let size = Self::thumb_size(picture.size(), number.is_some(), scale);
        Ok(Self {
            thumb: scaling::scaled(picture, size)?,
            number,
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
        let size = Self::thumb_size(picture.size(), false, scale);
        self.thumb = scaling::scaled(picture, size)?;
        self.number = None;
        Ok(())
    }

    fn thumb_size(picture: PxSize, in_set: bool, scale: Scale) -> PxSize {
        let room = if in_set { IN_SET } else { ALONE };
        scaling::fit(picture, scale.size_px(room))
    }

    /// Where the small picture lies on the card, in pixels.
    pub fn thumb_place(&self, scale: Scale) -> PxRect {
        let drop = if self.number.is_some() { SET_DROP } else { 0.0 };
        let c = MAT.centre();
        let size = self.thumb.size();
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

    /// What the status line says, if it says anything.
    fn status(&self) -> Option<String> {
        match self.copied {
            Copied::Set(n) if n > 1 => Some(words::set_copied(n)),
            Copied::Picture | Copied::Set(_) => Some(words::COPIED.to_owned()),
            Copied::No => None,
        }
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
            CardCommand::Alone | CardCommand::CopyAgain => return,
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
                Control::plain(*command, place)
            })
            .collect();
        if self.number.is_some() {
            all.push(Control {
                kind: Kind::Bare,
                radius: corner::SMALL,
                ..Control::plain(CardCommand::Alone, self.alone()).tip(words::ALONE_TIP)
            });
        }
        if self.copied == Copied::No {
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
        if let Some(n) = self.number {
            let width = stage.measure(&words::number(n), NUMBER_STYLE);
            for chip in [number_chip(width), chip_in(self.alone())] {
                let place = stage.px(chip);
                stage.shadow(place, CHIP_SHADOW, MAT);
            }
        }
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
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
        self.paint_status(p, theme);
    }

    fn paint_control(&self, c: &Control<CardCommand>, hover: bool, p: &Painter, theme: &Theme) {
        match c.command {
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
            CardCommand::Pin => Spoken::new(words::PIN),
            CardCommand::Save if self.saved.is_some() => Spoken::new(words::SAVED),
            CardCommand::Save => Spoken::new(words::SAVE),
            CardCommand::Read => Spoken::new(words::READ),
            CardCommand::More => Spoken::new(words::MORE),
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
        if let Some(status) = self.status() {
            notes.push(Note::new(NOTE_STATUS, status, STATUS));
        }
        notes
    }

    fn news(&self) -> Vec<String> {
        vec![
            self.status()
                .unwrap_or_else(|| words::COPY_AGAIN.to_owned()),
        ]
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
    use crate::heard::{assert_named, names};

    fn picture(w: i32, h: i32) -> Picture {
        let size = PxSize::new(w, h);
        Picture::new(size, vec![0xff20_4060; (w * h) as usize]).unwrap()
    }

    fn commands(card: &Card) -> Vec<CardCommand> {
        card.controls().iter().map(|c| c.command).collect()
    }

    #[test]
    fn a_picture_that_left_its_set_gets_the_card_of_a_picture_alone() {
        let studio = Studio::new().unwrap();
        let (scale, big) = (Scale::ONE, picture(800, 600));
        let mut card = Card::new(&big, Some(3), Copied::Set(3), scale, &studio).unwrap();
        let alone = Card::new(&big, None, Copied::Picture, scale, &studio).unwrap();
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
    fn every_state_of_the_card_has_names_for_all_it_shows() {
        let studio = Studio::new().unwrap();
        let big = picture(800, 600);
        for number in [None, Some(2)] {
            for copied in [Copied::Picture, Copied::Set(1), Copied::Set(3), Copied::No] {
                for saved in [None, Some(1.0)] {
                    let mut card = Card::new(&big, number, copied, Scale::ONE, &studio).unwrap();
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

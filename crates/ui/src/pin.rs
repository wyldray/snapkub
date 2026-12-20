//! A picture that stays on the screen, held in a frame of clear glass, and the strip of buttons that
//! comes up when people point at it.

use std::{borrow::Cow, cell::RefCell, rc::Rc};

use application::{ports::PortError, shelf::Shelf};
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, PxSize, Scale},
    picture::Picture,
    scaling,
};

use crate::{
    face::Stage,
    glass::Glass,
    icons,
    painter::{Align, Painter, Type},
    panel::{Control, Kind, View},
    strings::{keys, pin as words},
    theme::{KEY_SKIN, Skin, Theme, corner},
    voice::{Note, Spoken},
};

/// The glass around the picture.
pub const FRAME: f32 = 10.0;

/// The picture itself. Its size is counted in pixels, so at full size it is as sharp as it was.
pub struct Pinned {
    shelf: Rc<Shelf>,
    size: PxSize,
    scale: Scale,
    /// The picture at that size, while somebody looks at it.
    shown: RefCell<Option<Picture>>,
}

impl Pinned {
    pub fn new(shelf: Rc<Shelf>, size: PxSize, scale: Scale) -> Self {
        Self {
            shelf,
            size,
            scale,
            shown: RefCell::new(None),
        }
    }

    pub fn resize(&mut self, size: PxSize) {
        if size != self.size {
            self.size = size;
            self.shown.take();
        }
    }

    /// Frees everything that can be made again from what is on the shelf.
    pub fn rest(&self) {
        self.shown.take();
        // A picture that cannot be packed simply stays as it is.
        if !self.shelf.is_packed() {
            let _ = self.shelf.pack();
        }
    }

    fn shown(&self) -> Result<Picture, PortError> {
        if let Some(shown) = &*self.shown.borrow() {
            return Ok(shown.clone());
        }
        let shown = scaling::scaled(&self.shelf.picture()?, self.size)?;
        self.shown.replace(Some(shown.clone()));
        Ok(shown)
    }
}

impl View for Pinned {
    /// Every button is on the strip.
    type Command = ();

    fn size(&self) -> DipSize {
        DipSize::new(
            self.scale.dip(self.size.w) + 2.0 * FRAME,
            self.scale.dip(self.size.h) + 2.0 * FRAME,
        )
    }

    fn controls(&self) -> Vec<Control<()>> {
        Vec::new()
    }

    fn paint(&self, _: &Painter, _: &Theme) {}

    fn paint_control(&self, _: &Control<()>, _: bool, _: &Painter, _: &Theme) {}

    fn dress(&self, stage: &mut Stage) {
        // Without its picture the pin is a piece of glass that can still be closed.
        if let Ok(picture) = self.shown() {
            let size = self.size();
            let all = DipRect::new(0.0, 0.0, size.w, size.h);
            let corner = stage.scale().px(FRAME);
            stage.round_picture(&picture, PxPoint::new(corner, corner), all, corner::SMALL);
        }
    }

    fn covered(&self, scale: Scale) -> PxRect {
        if self.shown().is_err() {
            return PxRect::default();
        }
        let corner = scale.px(FRAME);
        let rounding = scale.px(corner::SMALL);
        PxRect::new(
            corner,
            corner + rounding,
            self.size.w,
            self.size.h - 2 * rounding,
        )
    }

    fn is_finished(&self) -> bool {
        true
    }

    fn rescale(&mut self, scale: Scale) {
        self.scale = scale;
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    fn glass(&self) -> Glass {
        Glass::PANEL
    }

    fn skin(&self, theme: &Theme) -> Skin {
        if theme.solid { theme.panel } else { KEY_SKIN }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinCommand {
    Shrink,
    Grow,
    Edit,
    Copy,
    Unpin,
}

pub struct Strip {
    pub percent: i32,
    pub can_shrink: bool,
    pub can_grow: bool,
    /// The picture was just copied.
    pub copied: bool,
}

pub const STRIP: DipSize = DipSize { w: 314.0, h: 54.0 };
const PAD: f32 = 5.0;
const KEY: f32 = 44.0;
const PERCENT_WIDTH: f32 = 52.0;
/// The number of the only note. A number is never used for another note.
const NOTE_PERCENT: u32 = 1;
const LINE_ROOM: f32 = 15.0;
const ICON: f32 = 22.0;
/// How far above the pin's lower edge the strip floats.
const ABOVE_EDGE: f32 = 24.0;
/// Between a pin and a strip that does not fit on it.
const BESIDE: f32 = 6.0;
/// On anything smaller the strip would cover the picture people want to see.
const ROOMY: DipSize = DipSize { w: 330.0, h: 150.0 };

impl Strip {
    fn percent_place() -> DipRect {
        DipRect::new(PAD + KEY, 0.0, PERCENT_WIDTH, STRIP.h)
    }

    fn percent_words(&self) -> String {
        format!("{}%", self.percent)
    }

    /// Where the strip goes for a pin at `pin`: on it, or next to it if the pin is small. `free` is
    /// the part of the screen it has to stay in.
    pub fn place(pin: PxRect, scale: Scale, free: PxRect) -> PxRect {
        let size = scale.size_px(STRIP);
        let roomy = scale.size_px(ROOMY);
        let below = pin.bottom() + scale.px(BESIDE);
        let y = if pin.w >= roomy.w && pin.h >= roomy.h {
            pin.bottom() - scale.px(ABOVE_EDGE) - size.h
        } else if below + size.h <= free.bottom() {
            below
        } else {
            pin.y - scale.px(BESIDE) - size.h
        };
        PxRect::new(pin.middle().x - size.w / 2, y, size.w, size.h).kept_in(free)
    }
}

impl View for Strip {
    type Command = PinCommand;

    fn size(&self) -> DipSize {
        STRIP
    }

    fn controls(&self) -> Vec<Control<PinCommand>> {
        let key =
            |command, x, words| Control::plain(command, DipRect::new(x, PAD, KEY, KEY)).tip(words);
        let off = |able: bool, c: Control<PinCommand>| Control {
            kind: if able { Kind::Plain } else { Kind::Off },
            ..c
        };
        let grow = PAD + KEY + PERCENT_WIDTH;
        let after_line = grow + KEY + 2.0 * LINE_ROOM + 1.0;
        vec![
            off(self.can_shrink, key(PinCommand::Shrink, PAD, words::SHRINK)),
            off(self.can_grow, key(PinCommand::Grow, grow, words::GROW)),
            key(PinCommand::Edit, after_line, words::EDIT),
            key(
                PinCommand::Copy,
                after_line + KEY,
                if self.copied {
                    words::COPIED
                } else {
                    words::COPY
                },
            ),
            key(PinCommand::Unpin, after_line + 2.0 * KEY, words::UNPIN),
        ]
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        p.text(
            &self.percent_words(),
            Self::percent_place(),
            Type::medium(16.0),
            Align::Centre,
            theme.ink,
        );
        let line = DipRect::new(
            Self::percent_place().right() + KEY + LINE_ROOM,
            (STRIP.h - 24.0) / 2.0,
            1.0,
            24.0,
        );
        p.fill(line, 0.0, theme.line);
    }

    fn paint_control(&self, c: &Control<PinCommand>, _: bool, p: &Painter, theme: &Theme) {
        let icon = match c.command {
            PinCommand::Shrink => icons::MINUS,
            PinCommand::Grow => icons::PLUS,
            PinCommand::Edit => icons::EDIT,
            PinCommand::Copy if self.copied => icons::TICK,
            PinCommand::Copy => icons::COPY,
            PinCommand::Unpin => icons::CLOSE,
        };
        let colour = match c.command {
            PinCommand::Copy if self.copied => theme.snap_text,
            _ if c.kind == Kind::Off => theme.ink.alpha(0.4),
            _ => theme.ink,
        };
        let square = c.place.inset((KEY - ICON) / 2.0);
        p.icon(icon, icons::VIEW, square, icons::STROKE, colour);
    }

    fn title(&self) -> Cow<'_, str> {
        words::STRIP_TITLE.into()
    }

    /// The keys are those of the pin itself, which has the keyboard when people have any.
    fn spoken(&self, c: &Control<PinCommand>) -> Spoken {
        match c.command {
            PinCommand::Shrink => Spoken::new(words::SHRINK).key(keys::MINUS),
            PinCommand::Grow => Spoken::new(words::GROW).key(keys::PLUS),
            PinCommand::Edit => Spoken::new(words::EDIT).key(keys::ENTER),
            PinCommand::Copy if self.copied => Spoken::new(words::COPIED).key(keys::COPY),
            PinCommand::Copy => Spoken::new(words::COPY).key(keys::COPY),
            PinCommand::Unpin => Spoken::new(words::UNPIN).key(keys::ESC),
        }
    }

    fn notes(&self) -> Vec<Note> {
        let place = Self::percent_place();
        vec![Note::new(NOTE_PERCENT, self.percent_words(), place)]
    }

    fn news(&self) -> Vec<String> {
        if self.copied {
            vec![words::COPIED.to_owned()]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use platform::codec::PngCodec;

    use super::*;
    use crate::heard::{assert_named, named, names, scene_of};

    const FREE: PxRect = PxRect::new(0, 0, 2560, 1392);
    const SCALE: f32 = 1.5;

    fn place(pin: PxRect) -> PxRect {
        Strip::place(pin, Scale::from_dpi(144), FREE)
    }

    #[test]
    fn on_a_roomy_pin_the_strip_floats_above_its_edge() {
        let pin = PxRect::new(300, 300, 900, 600);
        let strip = place(pin);
        assert_eq!(strip.bottom(), pin.bottom() - (24.0 * SCALE) as i32);
        assert!((strip.middle().x - pin.middle().x).abs() <= 1);
    }

    #[test]
    fn a_small_pin_stays_uncovered() {
        let pin = PxRect::new(700, 300, 120, 90);
        assert!(place(pin).y >= pin.bottom());
        let low = PxRect::new(700, 1290, 120, 90);
        assert!(place(low).bottom() <= low.y);
    }

    #[test]
    fn the_strip_never_leaves_the_screen() {
        for pin in [
            PxRect::new(-80, -60, 120, 90),
            PxRect::new(2500, 1300, 900, 600),
            PxRect::new(-800, 900, 900, 600),
        ] {
            let strip = place(pin);
            assert_eq!(strip.intersect(FREE), Some(strip));
        }
    }
    #[test]
    fn a_pin_is_called_what_it_is_and_has_no_buttons_of_its_own() {
        let size = PxSize::new(40, 30);
        let picture = Picture::new(size, vec![0xFF20_4060; 1200]).unwrap();
        let shelf = Shelf::new(Rc::new(PngCodec), picture);
        let pin = Pinned::new(shelf, size, Scale::ONE);
        let scene = scene_of(&pin);
        assert_eq!(scene.title, words::TITLE);
        assert!(scene.things.is_empty());
    }

    #[test]
    fn every_state_of_the_strip_names_its_buttons_and_the_size() {
        for (percent, can_shrink, can_grow) in
            [(100, true, true), (25, false, true), (400, true, false)]
        {
            for copied in [false, true] {
                let strip = Strip {
                    percent,
                    can_shrink,
                    can_grow,
                    copied,
                };
                let state = format!("{percent}%, copied: {copied}");
                let scene = assert_named(&strip, &state);
                assert_eq!(scene.title, words::STRIP_TITLE);
                let copy = if copied { words::COPIED } else { words::COPY };
                let all = [words::SHRINK, words::GROW, words::EDIT, copy, words::UNPIN];
                let said = names(&scene);
                // The size is read first, as it is drawn. A button that does nothing now says so.
                assert_eq!(said[0], format!("{percent}%"), "{state}");
                assert_eq!(said[1..], all, "{state}");
                assert_eq!(named(&scene, words::SHRINK).works, can_shrink, "{state}");
                assert_eq!(named(&scene, words::GROW).works, can_grow, "{state}");
                assert_eq!(named(&scene, copy).shortcut, "Ctrl+C", "{state}");
                assert_eq!(strip.news().len(), usize::from(copied), "{state}");
            }
        }
    }
}

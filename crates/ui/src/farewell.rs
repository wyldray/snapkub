//! The question before the app ends and takes the pinned pictures with it.

use std::borrow::Cow;

use domain::geometry::{DipRect, DipSize};

use crate::{
    painter::{Align, Painter, Type},
    panel::{Control, View},
    strings::{farewell as words, keys},
    theme::{Theme, WHITE},
    voice::{Note, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarewellCommand {
    Quit,
    Stay,
}

/// Asks about this many pinned pictures.
pub struct Farewell {
    pub pins: usize,
}

const SIZE: DipSize = DipSize { w: 400.0, h: 138.0 };
const PAD: f32 = 20.0;
const QUESTION: DipRect = DipRect::new(PAD, 18.0, SIZE.w - 2.0 * PAD, 32.0);
const BUTTON: DipSize = DipSize { w: 124.0, h: 48.0 };
const GAP: f32 = 8.0;
const QUESTION_STYLE: Type = Type::medium(18.0);
const NOTE_QUESTION: u32 = 1;

fn label(command: FarewellCommand) -> &'static str {
    match command {
        FarewellCommand::Quit => words::QUIT,
        FarewellCommand::Stay => words::STAY,
    }
}

impl View for Farewell {
    type Command = FarewellCommand;

    fn size(&self) -> DipSize {
        SIZE
    }

    /// As everywhere, the button that loses nothing is the orange one.
    fn controls(&self) -> Vec<Control<FarewellCommand>> {
        let top = SIZE.h - PAD - BUTTON.h;
        let stay = DipRect::new(SIZE.w - PAD - BUTTON.w, top, BUTTON.w, BUTTON.h);
        let quit = stay.offset(-GAP - BUTTON.w, 0.0);
        vec![
            Control::main(FarewellCommand::Stay, stay),
            Control::plain(FarewellCommand::Quit, quit),
        ]
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let question = words::question(self.pins);
        p.text(&question, QUESTION, QUESTION_STYLE, Align::Left, theme.ink);
    }

    fn paint_control(&self, c: &Control<FarewellCommand>, _: bool, p: &Painter, theme: &Theme) {
        let (style, ink) = match c.command {
            FarewellCommand::Stay => (Type::medium(17.0), WHITE),
            FarewellCommand::Quit => (Type::regular(17.0), theme.ink),
        };
        p.text(label(c.command), c.place, style, Align::Centre, ink);
    }

    /// Enter presses the orange button.
    fn takes_free_keys(&self) -> bool {
        true
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<FarewellCommand>) -> Spoken {
        let said = Spoken::new(label(c.command));
        match c.command {
            FarewellCommand::Stay => said.key(keys::ESC),
            FarewellCommand::Quit => said,
        }
    }

    fn notes(&self) -> Vec<Note> {
        let question = words::question(self.pins);
        vec![Note::new(NOTE_QUESTION, question, QUESTION)]
    }

    fn news(&self) -> Vec<String> {
        vec![words::question(self.pins)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{heard::assert_named, painter::Studio};

    #[test]
    fn the_question_fits_and_everything_has_a_name() {
        let studio = Studio::new().unwrap();
        for pins in [1, 20] {
            let farewell = Farewell { pins };
            assert_named(&farewell, &pins.to_string());
            let wide = studio.measure(&words::question(pins), QUESTION_STYLE);
            assert!(wide <= QUESTION.w, "{pins}: {wide}");
        }
    }
}

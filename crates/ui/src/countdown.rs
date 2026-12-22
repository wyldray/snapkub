//! How long it takes until the screen freezes, small and out of the way of what people get ready.

use std::borrow::Cow;

use domain::geometry::{DipPoint, DipRect, DipSize};

use crate::{
    painter::{Align, Painter, Type},
    panel::{Control, View},
    strings::countdown as words,
    theme::{SNAP, Theme, WHITE, corner},
    voice::Spoken,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountdownCommand {
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountdownPanel {
    /// How many seconds it takes in all.
    pub all: u8,
    pub left: u8,
    /// The capture key, as people read it. None while another program has it.
    pub hotkey: Option<String>,
}

const HEIGHT: f32 = 76.0;
const PAD: f32 = 16.0;
const CHIP: f32 = 44.0;
const TEXT_LEFT: f32 = PAD + CHIP + 14.0;
const BUTTON: DipSize = DipSize { w: 80.0, h: 44.0 };
/// Keys with up to so many characters, such as the usual one, need little room.
const SHORT_KEY: usize = 10;
const NUMBER: Type = Type::medium(24.0);
const TITLE: Type = Type::medium(18.0);
const DETAIL: Type = Type::regular(14.0);

impl View for CountdownPanel {
    type Command = CountdownCommand;

    fn size(&self) -> DipSize {
        let key = self.hotkey.as_deref().unwrap_or_default();
        let is_short = key.chars().count() <= SHORT_KEY;
        DipSize {
            w: if is_short { 330.0 } else { 440.0 },
            h: HEIGHT,
        }
    }

    fn controls(&self) -> Vec<Control<CountdownCommand>> {
        vec![Control::plain(CountdownCommand::Cancel, self.button())]
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let chip = DipRect::new(PAD, (HEIGHT - CHIP) / 2.0, CHIP, CHIP);
        p.fill(chip, corner::BUTTON, SNAP);
        p.text(&self.left.to_string(), chip, NUMBER, Align::Centre, WHITE);
        let line = |y, h| DipRect::new(TEXT_LEFT, y, self.button().x - TEXT_LEFT, h);
        p.text(
            words::TITLE,
            line(16.4, 24.3),
            TITLE,
            Align::Left,
            theme.ink,
        );
        p.text(
            &self.detail(),
            line(40.7, 18.9),
            DETAIL,
            Align::Left,
            theme.muted,
        );
    }

    fn paint_control(&self, c: &Control<CountdownCommand>, _: bool, p: &Painter, theme: &Theme) {
        p.text(
            words::CANCEL,
            c.place,
            Type::regular(17.0),
            Align::Centre,
            theme.ink,
        );
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, _: &Control<CountdownCommand>) -> Spoken {
        Spoken::new(words::CANCEL)
    }

    /// Only once. A voice that counts along would talk over what people are doing.
    fn news(&self) -> Vec<String> {
        vec![words::waiting(self.all)]
    }
}

impl CountdownPanel {
    fn detail(&self) -> Cow<'static, str> {
        match &self.hotkey {
            Some(key) => words::at_once(key).into(),
            None => words::THEN.into(),
        }
    }

    fn button(&self) -> DipRect {
        let DipSize { w, h } = BUTTON;
        DipRect::new(self.size().w - 12.0 - w, (HEIGHT - h) / 2.0, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{heard::assert_named, painter::Studio};

    #[test]
    fn it_has_names_and_its_words_end_before_the_button() {
        let studio = Studio::new().unwrap();
        let keys = ["PrtScn", "Ctrl + F12", "Ctrl + Alt + Shift + ScrLk"].map(Some);
        for hotkey in keys.into_iter().chain([None]) {
            let panel = CountdownPanel {
                all: 10,
                left: 10,
                hotkey: hotkey.map(Into::into),
            };
            assert_named(&panel, &format!("{panel:?}"));
            let detail = studio.measure(&panel.detail(), DETAIL);
            let title = studio.measure(words::TITLE, TITLE);
            assert!(
                TEXT_LEFT + detail.max(title) + 8.0 <= panel.button().x,
                "{hotkey:?}: {detail}"
            );
            assert!(studio.measure("10", NUMBER) + 8.0 <= CHIP);
        }
    }
}

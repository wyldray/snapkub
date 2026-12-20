//! What stands next to a part of the screen while it is scrolled and taken as one long picture: how far
//! it is, and the way to end it.

use std::borrow::Cow;

use application::scroll_capture::Mode;
use domain::geometry::{DipPoint, DipRect, DipSize};

use crate::{
    icons,
    painter::{Align, Painter, Type},
    panel::{Control, View},
    strings::{keys, long as words},
    theme::{SNAP, Theme, WHITE, corner},
    voice::Spoken,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LongCommand {
    Done,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongPanel {
    pub mode: Mode,
    /// How high the picture is by now.
    pub height: i32,
}

pub const SIZE: DipSize = DipSize { w: 420.0, h: 76.0 };
const PAD: f32 = 16.0;
const CHIP: f32 = 44.0;
const BUTTON: f32 = 44.0;
const DONE: f32 = 76.0;
const GAP: f32 = 6.0;
const TEXT_LEFT: f32 = PAD + CHIP + 14.0;

impl LongPanel {
    fn state(&self) -> &'static str {
        match self.mode {
            Mode::Rolling => words::ROLLING,
            Mode::Paused => words::PAUSED,
            Mode::ByHand => words::BY_HAND,
            Mode::Behind => words::BEHIND,
        }
    }

    /// What people can do now, or else how far it is.
    fn detail(&self) -> Cow<'static, str> {
        match self.mode {
            Mode::Rolling => words::height(self.height).into(),
            Mode::ByHand => {
                let height = words::height(self.height);
                format!("{height} {}", words::END_BY_HAND).into()
            }
            Mode::Paused => words::COME_BACK.into(),
            Mode::Behind => words::GO_BACK.into(),
        }
    }
}

impl View for LongPanel {
    type Command = LongCommand;

    fn size(&self) -> DipSize {
        SIZE
    }

    fn controls(&self) -> Vec<Control<LongCommand>> {
        let top = (SIZE.h - BUTTON) / 2.0;
        let cancel = DipRect::new(SIZE.w - 12.0 - BUTTON, top, BUTTON, BUTTON);
        let done = DipRect::new(cancel.x - GAP - DONE, top, DONE, BUTTON);
        vec![
            Control::main(LongCommand::Done, done).tip(words::DONE_TIP),
            Control::plain(LongCommand::Cancel, cancel).tip(words::CANCEL_TIP),
        ]
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let chip = DipRect::new(PAD, (SIZE.h - CHIP) / 2.0, CHIP, CHIP);
        let is_going = matches!(self.mode, Mode::Rolling | Mode::ByHand);
        let (ground, ink) = if is_going {
            (SNAP, WHITE)
        } else {
            (theme.line, theme.ink)
        };
        p.fill(chip, corner::BUTTON, ground);
        let icon = chip.inset(10.0);
        p.icon(icons::LONG, icons::VIEW, icon, icons::STROKE, ink);
        let line = |y, h| DipRect::new(TEXT_LEFT, y, SIZE.w - TEXT_LEFT, h);
        let style = Type::medium(18.0);
        p.text(
            self.state(),
            line(16.4, 24.3),
            style,
            Align::Left,
            theme.ink,
        );
        let (style, ink) = (Type::regular(14.0), theme.muted);
        p.text(&self.detail(), line(40.7, 18.9), style, Align::Left, ink);
    }

    fn paint_control(&self, c: &Control<LongCommand>, _: bool, p: &Painter, theme: &Theme) {
        match c.command {
            LongCommand::Done => {
                let style = Type::medium(17.0);
                p.text(words::DONE, c.place, style, Align::Centre, WHITE);
            }
            LongCommand::Cancel => {
                let icon = c.place.inset(11.0);
                p.icon(icons::CLOSE, icons::VIEW, icon, icons::STROKE, theme.ink);
            }
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<LongCommand>) -> Spoken {
        match c.command {
            LongCommand::Done => Spoken::new(words::DONE).key(keys::ENTER),
            LongCommand::Cancel => Spoken::new(words::CANCEL).key(keys::ESC),
        }
    }

    /// The height changes many times a second, so only what people have to do is read out.
    fn news(&self) -> Vec<String> {
        let say = match self.mode {
            Mode::Rolling => self.state().to_owned(),
            Mode::ByHand => format!("{} {}", self.state(), words::END_BY_HAND),
            Mode::Paused | Mode::Behind => format!("{} {}", self.state(), self.detail()),
        };
        vec![say]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{heard::assert_named, painter::Studio};

    const MODES: [Mode; 4] = [Mode::Rolling, Mode::Paused, Mode::ByHand, Mode::Behind];

    #[test]
    fn every_state_has_names_and_says_what_to_do() {
        for mode in MODES {
            let panel = LongPanel { mode, height: 3240 };
            let scene = assert_named(&panel, &format!("{mode:?}"));
            assert_eq!(scene.title, words::TITLE);
            assert!(panel.news().iter().all(|n| n.contains(panel.state())));
        }
    }

    #[test]
    fn the_words_end_before_the_buttons() {
        let studio = Studio::new().unwrap();
        for mode in MODES {
            let panel = LongPanel {
                mode,
                height: 30_000,
            };
            let state = studio.measure(panel.state(), Type::medium(18.0));
            let detail = studio.measure(&panel.detail(), Type::regular(14.0));
            let room = panel.controls()[0].place.x - 8.0 - TEXT_LEFT;
            assert!(state.max(detail) <= room, "{mode:?}: {state} {detail}");
        }
    }
}

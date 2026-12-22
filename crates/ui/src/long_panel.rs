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
    /// Whether the app is to scroll by itself.
    Roll(bool),
    Done,
    Cancel,
    /// The answer to the question whether what has been taken may go.
    Discard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongPanel {
    pub mode: Mode,
    /// How many times as high as that part of the screen the picture is by now.
    pub screens: i32,
    /// People wanted to end it without keeping anything.
    pub is_asking: bool,
}

pub const SIZE: DipSize = DipSize { w: 606.0, h: 76.0 };
const PAD: f32 = 16.0;
const CHIP: f32 = 44.0;
const BUTTON: f32 = 44.0;
const WIDE: f32 = 76.0;
const WIDEST: f32 = 132.0;
const GAP: f32 = 6.0;
const TEXT_LEFT: f32 = PAD + CHIP + 14.0;

/// How many times `view` a picture is high, in whole numbers.
pub fn screens(height: i32, view: i32) -> i32 {
    let view = view.max(1);
    (height.saturating_add(view / 2) / view).max(1)
}

impl LongPanel {
    fn state(&self) -> &'static str {
        if self.is_asking {
            return words::ASK;
        }
        match self.mode {
            Mode::Rolling => words::ROLLING,
            Mode::Paused => words::PAUSED,
            Mode::ByHand => words::BY_HAND,
            Mode::Behind => words::BEHIND,
            Mode::Stuck => words::STUCK,
        }
    }

    fn label(&self, command: LongCommand) -> &'static str {
        match command {
            LongCommand::Roll(true) => words::ROLL,
            LongCommand::Roll(false) => words::TAKE_OVER,
            LongCommand::Done if self.is_asking => words::KEEP,
            LongCommand::Done => words::DONE,
            LongCommand::Cancel => words::CANCEL,
            LongCommand::Discard => words::DISCARD,
        }
    }

    fn style(command: LongCommand) -> Type {
        match command {
            LongCommand::Roll(_) => Type::medium(15.0),
            LongCommand::Done => Type::medium(17.0),
            LongCommand::Cancel | LongCommand::Discard => Type::regular(17.0),
        }
    }

    /// What people can do now, or else how far it is.
    fn detail(&self) -> Cow<'static, str> {
        let so_far = words::so_far(self.screens);
        if self.is_asking {
            return so_far.into();
        }
        match self.mode {
            Mode::Rolling => so_far.into(),
            Mode::ByHand if self.screens <= 1 => words::FOLLOWS.into(),
            Mode::ByHand => format!("{so_far} {}", words::END_BY_HAND).into(),
            Mode::Stuck => words::GO_ON.into(),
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
        let last = DipRect::new(SIZE.w - 12.0 - WIDE, top, WIDE, BUTTON);
        let first = last.offset(-GAP - WIDE, 0.0);
        if self.is_asking {
            return vec![
                Control::plain(LongCommand::Discard, first),
                Control::main(LongCommand::Done, last),
            ];
        }
        let (done, cancel) = (first, last);
        let mut all = vec![
            Control::main(LongCommand::Done, done).tip(words::DONE_TIP),
            Control::plain(LongCommand::Cancel, cancel).tip(words::CANCEL_TIP),
        ];
        // Only people know the way back to where the picture ends.
        if self.mode != Mode::Behind {
            let on = !self.mode.is_by_itself();
            let place = DipRect::new(done.x - GAP - WIDEST, top, WIDEST, BUTTON);
            let tip = if on {
                words::ROLL_TIP
            } else {
                words::TAKE_OVER_TIP
            };
            // It comes last, so that the others keep their numbers while a click is on its way.
            all.push(Control::plain(LongCommand::Roll(on), place).tip(tip));
        }
        all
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
        let is_main = c.command == LongCommand::Done;
        let ink = if is_main { WHITE } else { theme.ink };
        if matches!(c.command, LongCommand::Roll(_)) {
            p.outline(c.place.inset(0.75), c.radius - 0.75, 1.5, ink);
        }
        let style = Self::style(c.command);
        p.text(self.label(c.command), c.place, style, Align::Centre, ink);
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<LongCommand>) -> Spoken {
        let said = Spoken::new(self.label(c.command));
        match c.command {
            LongCommand::Done => said.key(keys::ENTER),
            LongCommand::Cancel => said.key(keys::ESC),
            LongCommand::Roll(true) => said.hint(words::ROLL_TIP),
            LongCommand::Roll(false) => said.hint(words::TAKE_OVER_TIP),
            LongCommand::Discard => said,
        }
    }

    /// How far it is changes all the time, so only what people have to do is read out.
    fn news(&self) -> Vec<String> {
        let say = match self.mode {
            _ if self.is_asking => self.state().to_owned(),
            Mode::Rolling => self.state().to_owned(),
            Mode::ByHand => format!("{} {}", self.state(), words::END_BY_HAND),
            Mode::Paused | Mode::Behind | Mode::Stuck => {
                format!("{} {}", self.state(), self.detail())
            }
        };
        vec![say]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{heard::assert_named, painter::Studio};

    const MODES: [Mode; 5] = [
        Mode::ByHand,
        Mode::Behind,
        Mode::Rolling,
        Mode::Paused,
        Mode::Stuck,
    ];

    fn all(screens: i32) -> Vec<LongPanel> {
        let with = |is_asking| {
            move |mode| LongPanel {
                mode,
                screens,
                is_asking,
            }
        };
        MODES
            .map(with(false))
            .into_iter()
            .chain(MODES.map(with(true)))
            .collect()
    }

    #[test]
    fn every_state_has_names_and_says_what_to_do() {
        for panel in all(4) {
            let scene = assert_named(&panel, &format!("{panel:?}"));
            assert_eq!(scene.title, words::TITLE);
            assert!(panel.news().iter().all(|n| n.contains(panel.state())));
        }
    }

    #[test]
    fn the_words_end_before_the_buttons() {
        let studio = Studio::new().unwrap();
        for panel in all(150).into_iter().chain(all(1)) {
            let state = studio.measure(panel.state(), Type::medium(18.0));
            let detail = studio.measure(&panel.detail(), Type::regular(14.0));
            let controls = panel.controls();
            let first = controls.iter().map(|c| c.place.x).fold(SIZE.w, f32::min);
            let room = first - 8.0 - TEXT_LEFT;
            assert!(state.max(detail) <= room, "{panel:?}: {state} {detail}");
            for c in panel.controls() {
                let label = studio.measure(panel.label(c.command), LongPanel::style(c.command));
                assert!(label + 12.0 <= c.place.w, "{:?}: {label}", c.command);
            }
        }
    }

    #[test]
    fn people_can_always_choose_who_scrolls_where_that_makes_sense() {
        let offer = |mode| {
            let panel = LongPanel {
                mode,
                screens: 2,
                is_asking: false,
            };
            panel.controls().iter().find_map(|c| match c.command {
                LongCommand::Roll(on) => Some(on),
                _ => None,
            })
        };
        let offers = [Some(true), None, Some(false), Some(false), Some(true)];
        assert_eq!(MODES.map(offer), offers);
    }

    #[test]
    fn half_a_screen_more_counts_as_one() {
        assert_eq!(
            [0, 500, 749, 750, 3000].map(|h| screens(h, 500)),
            [1, 1, 1, 2, 6]
        );
        assert_eq!(screens(i32::MAX, 0), i32::MAX);
    }
}

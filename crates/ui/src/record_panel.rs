//! What stands next to a part of the screen while it is recorded as a video: the sound before it
//! begins, the time and the way to stop it, and what to do with the video afterwards.

use std::borrow::Cow;

use domain::geometry::{DipPoint, DipRect, DipSize};

use crate::{
    icons,
    painter::{Align, Painter, Type},
    panel::{Control, View},
    strings::{keys, record as words},
    switch::Switch,
    theme::{RECORDING, SNAP, Theme, WHITE, corner},
    voice::{Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordCommand {
    /// Whether what the computer plays goes into the video.
    ComputerSound,
    Microphone,
    Begin,
    Cancel,
    Stop,
    Play,
    ShowFolder,
    Delete,
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nothing is recorded yet. If the last try did not work, this says what people can do about it.
    Ready(Option<&'static str>),
    /// So many seconds are left.
    Counting(u8),
    Starting,
    /// It has gone on for so many seconds.
    Rolling(u64),
    Saving,
    GivingUp,
    Done {
        seconds: u64,
        /// What people have to know about it before anything else.
        note: Option<&'static str>,
        is_copied: bool,
    },
    Deleted,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordPanel {
    pub stage: Stage,
    pub computer_sound: Switch,
    pub microphone: Switch,
    /// The capture key, as people read it. None while another program has it.
    pub hotkey: Option<String>,
}

const ROW: f32 = 76.0;
/// The line below for what went wrong.
const TROUBLE: f32 = 40.0;
const WIDE: f32 = 712.0;
const NARROW: f32 = 340.0;
/// For keys with more characters than the usual ones have.
const NARROW_LONG_KEY: f32 = 440.0;
const SHORT_KEY: usize = 10;
const PAD: f32 = 16.0;
const EDGE: f32 = 12.0;
const CHIP: f32 = 44.0;
const BUTTON: f32 = 44.0;
const GAP: f32 = 6.0;
const TEXT_LEFT: f32 = PAD + CHIP + 14.0;
const TRACK: DipSize = DipSize { w: 48.0, h: 26.0 };
const TITLE: Type = Type::medium(18.0);
const TIME: Type = Type::medium(22.0);
const DETAIL: Type = Type::regular(14.0);
const LABEL: Type = Type::regular(16.0);
const MAIN_LABEL: Type = Type::medium(17.0);

/// How people read a length of time.
pub fn time(seconds: u64) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes}:{rest:02}")
    }
}

impl RecordPanel {
    fn heading(&self) -> Cow<'static, str> {
        match self.stage {
            Stage::Ready(_) => words::TITLE.into(),
            Stage::Counting(_) => words::COUNTING.into(),
            Stage::Starting => words::STARTING.into(),
            Stage::Rolling(seconds) => time(seconds).into(),
            Stage::Saving => words::SAVING.into(),
            Stage::GivingUp => words::GIVING_UP.into(),
            Stage::Done { seconds, .. } => words::done(&time(seconds)).into(),
            Stage::Deleted => words::DELETED.into(),
        }
    }

    fn detail(&self) -> Cow<'static, str> {
        match &self.stage {
            Stage::Ready(_) => match (self.computer_sound.is_on(), self.microphone.is_on()) {
                (false, false) => words::SILENT.into(),
                (true, false) => words::WITH_COMPUTER.into(),
                (false, true) => words::WITH_MICROPHONE.into(),
                (true, true) => words::WITH_BOTH.into(),
            },
            Stage::Counting(_) => words::GET_READY.into(),
            Stage::Starting | Stage::Saving | Stage::GivingUp => words::WAIT.into(),
            Stage::Rolling(_) => match &self.hotkey {
                Some(key) => words::stop_with(key).into(),
                None => words::ROLLING.into(),
            },
            Stage::Done {
                note: Some(note), ..
            } => (*note).into(),
            Stage::Done {
                is_copied: true, ..
            } => words::KEPT_AND_COPIED.into(),
            Stage::Done { .. } => words::KEPT.into(),
            Stage::Deleted => words::FROM_THE_BIN.into(),
        }
    }

    fn label(command: RecordCommand) -> &'static str {
        match command {
            RecordCommand::ComputerSound => words::COMPUTER_SOUND,
            RecordCommand::Microphone => words::MICROPHONE,
            RecordCommand::Begin => words::BEGIN,
            RecordCommand::Cancel => words::CANCEL,
            RecordCommand::Stop => words::STOP,
            RecordCommand::Play => words::PLAY,
            RecordCommand::ShowFolder => words::SHOW_FOLDER,
            RecordCommand::Delete => words::DELETE,
            RecordCommand::Close => words::CLOSE,
        }
    }

    fn switch(&self, command: RecordCommand) -> Option<&Switch> {
        match command {
            RecordCommand::ComputerSound => Some(&self.computer_sound),
            RecordCommand::Microphone => Some(&self.microphone),
            _ => None,
        }
    }

    /// From left to right, with their widths.
    fn buttons(&self) -> &'static [(RecordCommand, f32)] {
        match self.stage {
            Stage::Ready(_) => &[
                (RecordCommand::ComputerSound, 164.0),
                (RecordCommand::Microphone, 114.0),
                (RecordCommand::Begin, 100.0),
                (RecordCommand::Cancel, 76.0),
            ],
            Stage::Counting(_) | Stage::Starting => &[(RecordCommand::Cancel, 80.0)],
            Stage::Rolling(_) => &[(RecordCommand::Stop, 100.0)],
            Stage::Done { .. } => &[
                (RecordCommand::Play, 84.0),
                (RecordCommand::ShowFolder, 122.0),
                (RecordCommand::Delete, 56.0),
                (RecordCommand::Close, BUTTON),
            ],
            Stage::Saving | Stage::GivingUp | Stage::Deleted => &[],
        }
    }

    fn trouble(&self) -> Option<&'static str> {
        match self.stage {
            Stage::Ready(trouble) => trouble,
            _ => None,
        }
    }

    /// Where the words end.
    fn text_right(&self) -> f32 {
        let buttons = self.buttons();
        let widths: f32 = buttons.iter().map(|(_, w)| w + GAP).sum();
        self.size().w - EDGE - widths
    }

    fn paint_chip(&self, p: &Painter, theme: &Theme) {
        let chip = DipRect::new(PAD, (ROW - CHIP) / 2.0, CHIP, CHIP);
        let icon = chip.inset(10.0);
        let (ground, ink) = match self.stage {
            Stage::Starting | Stage::Saving | Stage::GivingUp | Stage::Deleted => {
                (theme.line, theme.ink)
            }
            Stage::Rolling(_) => (theme.line, RECORDING),
            _ => (SNAP, WHITE),
        };
        p.fill(chip, corner::BUTTON, ground);
        let drawn = match self.stage {
            Stage::Counting(left) => {
                return p.text(
                    &left.to_string(),
                    chip,
                    Type::medium(24.0),
                    Align::Centre,
                    ink,
                );
            }
            Stage::Rolling(_) => {
                let dot = chip.inset(13.0);
                return p.fill(dot, dot.h / 2.0, ink);
            }
            Stage::Done { .. } => icons::TICK,
            Stage::Deleted => icons::BIN,
            _ => icons::VIDEO,
        };
        p.icon(drawn, icons::VIEW, icon, icons::STROKE, ink);
    }
}

impl View for RecordPanel {
    type Command = RecordCommand;

    fn size(&self) -> DipSize {
        let key = self.hotkey.as_deref().unwrap_or_default();
        let w = match self.stage {
            Stage::Ready(_) | Stage::Done { .. } => WIDE,
            _ if key.chars().count() > SHORT_KEY => NARROW_LONG_KEY,
            _ => NARROW,
        };
        let below = if self.trouble().is_some() {
            TROUBLE
        } else {
            0.0
        };
        DipSize { w, h: ROW + below }
    }

    fn controls(&self) -> Vec<Control<RecordCommand>> {
        let mut x = self.text_right() + GAP;
        let place = |(command, w): &(RecordCommand, f32)| {
            let r = DipRect::new(x, (ROW - BUTTON) / 2.0, *w, BUTTON);
            x = r.right() + GAP;
            match command {
                RecordCommand::Begin => Control::main(*command, r).tip(words::BEGIN_TIP),
                RecordCommand::Stop | RecordCommand::Play => Control::main(*command, r),
                RecordCommand::ComputerSound => {
                    Control::plain(*command, r).tip(words::COMPUTER_SOUND_TIP)
                }
                RecordCommand::Microphone => Control::plain(*command, r).tip(words::MICROPHONE_TIP),
                RecordCommand::Delete => Control::plain(*command, r).tip(words::DELETE_TIP),
                RecordCommand::Close => Control::plain(*command, r).tip(words::CLOSE_TIP),
                _ => Control::plain(*command, r),
            }
        };
        self.buttons().iter().map(place).collect()
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        self.paint_chip(p, theme);
        let line = |y, h| DipRect::new(TEXT_LEFT, y, self.text_right() - TEXT_LEFT, h);
        let style = if matches!(self.stage, Stage::Rolling(_)) {
            TIME
        } else {
            TITLE
        };
        let heading = self.heading();
        p.text(&heading, line(16.4, 24.3), style, Align::Left, theme.ink);
        let below = line(40.7, 18.9);
        p.text(&self.detail(), below, DETAIL, Align::Left, theme.muted);
        if let Some(trouble) = self.trouble() {
            let row = DipRect::new(0.0, ROW - 6.0, WIDE, TROUBLE);
            let icon = icons::leading(row, PAD + 11.0, 22.0);
            p.icon(
                icons::WARNING,
                icons::VIEW,
                icon,
                icons::STROKE,
                theme.snap_text,
            );
            let place = DipRect::new(TEXT_LEFT, row.y, WIDE - TEXT_LEFT - PAD, row.h);
            p.text(trouble, place, DETAIL, Align::Left, theme.ink);
        }
    }

    fn paint_control(&self, c: &Control<RecordCommand>, _: bool, p: &Painter, theme: &Theme) {
        let label = Self::label(c.command);
        if let Some(switch) = self.switch(c.command) {
            let inside = c.place.inset(10.0);
            let track = DipRect::new(
                inside.right() - TRACK.w,
                c.place.centre().y - TRACK.h / 2.0,
                TRACK.w,
                TRACK.h,
            );
            switch.paint(track, p, theme);
            let words = DipRect::new(inside.x, c.place.y, track.x - inside.x, c.place.h);
            return p.text(label, words, LABEL, Align::Left, theme.ink);
        }
        if c.command == RecordCommand::Close {
            let icon = c.place.inset(11.0);
            return p.icon(icons::CLOSE, icons::VIEW, icon, icons::STROKE, theme.ink);
        }
        let (style, ink) = match c.command {
            RecordCommand::Begin | RecordCommand::Stop | RecordCommand::Play => (MAIN_LABEL, WHITE),
            _ => (LABEL, theme.ink),
        };
        p.text(label, c.place, style, Align::Centre, ink);
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<RecordCommand>) -> Spoken {
        let said = Spoken::new(Self::label(c.command));
        match c.command {
            RecordCommand::ComputerSound => said
                .role(Role::Switch(self.computer_sound.is_on()))
                .hint(words::COMPUTER_SOUND_TIP),
            RecordCommand::Microphone => said
                .role(Role::Switch(self.microphone.is_on()))
                .hint(words::MICROPHONE_TIP),
            RecordCommand::Begin => said.key(keys::ENTER),
            RecordCommand::Cancel if matches!(self.stage, Stage::Ready(_)) => said.key(keys::ESC),
            RecordCommand::Stop => match &self.hotkey {
                Some(key) => said.key(key),
                None => said,
            },
            RecordCommand::Delete => said.hint(words::DELETE_TIP),
            _ => said,
        }
    }

    /// The time goes on, and a voice that reads it out would be in the video.
    fn news(&self) -> Vec<String> {
        let say = match self.stage {
            Stage::Ready(None) => return Vec::new(),
            Stage::Ready(Some(trouble)) => trouble.to_owned(),
            Stage::Counting(_) => words::COUNTING.to_owned(),
            Stage::Rolling(_) => words::ROLLING.to_owned(),
            Stage::Done { .. } => format!("{} {}", self.heading(), self.detail()),
            _ => self.heading().into_owned(),
        };
        vec![say]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{heard::assert_named, painter::Studio};

    fn panel(stage: Stage, sound: [bool; 2], hotkey: Option<&str>) -> RecordPanel {
        RecordPanel {
            stage,
            computer_sound: Switch::new(sound[0]),
            microphone: Switch::new(sound[1]),
            hotkey: hotkey.map(Into::into),
        }
    }

    fn all() -> Vec<RecordPanel> {
        let done = |note, is_copied| Stage::Done {
            seconds: 3600,
            note,
            is_copied,
        };
        let notes = words::NOTES.map(|note| done(Some(note), true));
        let troubles = words::TROUBLES.map(|trouble| Stage::Ready(Some(trouble)));
        let stages = [
            Stage::Ready(None),
            Stage::Counting(3),
            Stage::Starting,
            Stage::Rolling(3599),
            Stage::Saving,
            Stage::GivingUp,
            done(None, true),
            done(None, false),
            Stage::Deleted,
        ];
        let stages = stages.into_iter().chain(notes).chain(troubles);
        let keys = [Some("PrtScn"), Some("Ctrl + Alt + Shift + ScrLk"), None];
        let sounds = [[false, false], [true, false], [false, true], [true, true]];
        stages
            .flat_map(|stage| keys.map(|key| (stage.clone(), key)))
            .flat_map(|(stage, key)| sounds.map(|sound| panel(stage.clone(), sound, key)))
            .collect()
    }

    #[test]
    fn every_stage_has_names_and_its_words_end_before_the_buttons() {
        let studio = Studio::new().unwrap();
        for panel in all() {
            assert_named(&panel, &format!("{panel:?}"));
            let style = if matches!(panel.stage, Stage::Rolling(_)) {
                TIME
            } else {
                TITLE
            };
            let heading = studio.measure(&panel.heading(), style);
            let detail = studio.measure(&panel.detail(), DETAIL);
            let room = panel.text_right() - TEXT_LEFT;
            assert!(heading.max(detail) <= room, "{panel:?}: {heading} {detail}");
            if let Some(trouble) = panel.trouble() {
                let wide = studio.measure(trouble, DETAIL);
                assert!(TEXT_LEFT + wide + PAD <= WIDE, "{trouble}: {wide}");
            }
            for c in panel.controls() {
                let label = studio.measure(RecordPanel::label(c.command), MAIN_LABEL);
                let switch = panel.switch(c.command).map_or(0.0, |_| TRACK.w + 14.0);
                assert!(c.place.right() <= panel.size().w - EDGE + 0.1);
                let is_picture = c.command == RecordCommand::Close;
                assert!(
                    is_picture || label + switch + 12.0 <= c.place.w,
                    "{:?}: {label}",
                    c.command
                );
            }
        }
    }

    #[test]
    fn time_reads_like_a_clock() {
        assert_eq!(
            [0, 9, 75, 3600].map(time),
            ["0:00", "0:09", "1:15", "1:00:00"]
        );
    }
}

//! The settings window, which is also the welcome the first time the app runs.

use std::borrow::Cow;

use domain::{
    geometry::{DipPoint, DipRect, DipSize},
    hotkey::{Hotkey, HotkeyError, Modifiers},
};
use platform::hotkey::key_from_code;

use crate::{
    glass::Glass,
    icons,
    inbox::KeyPress,
    painter::{Align, Painter, Type},
    panel::{Control, Stage, View},
    strings::settings as words,
    switch::Switch,
    theme::{DARK_INK, KEY_SKIN, SNAP, Theme, WHITE, corner},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCommand {
    Close,
    ChangeKey,
    OpenWindowsSettings,
    ToggleAutostart,
    TryNow,
}

/// What the line next to the key says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    Resting,
    Listening,
    /// Listening again, because the last try could not work.
    Refused(HotkeyError),
    /// Another program holds this key.
    Taken(Hotkey),
}

pub struct SettingsPage {
    pub hotkey: Hotkey,
    pub key_state: KeyState,
    /// Windows gives the key to Snipping Tool.
    pub snipping_tool: bool,
    pub autostart: Switch,
    pub welcome: bool,
}

const WIDTH: f32 = 460.0;
const SIDE: f32 = 18.0;
const TOP: f32 = 16.0;
const HEADER: f32 = 44.0;
const STAGE: DipRect = DipRect::new(SIDE, TOP + HEADER + 10.0, WIDTH - 2.0 * SIDE, 172.0);
const ROW: f32 = 62.0;
const INDENT: f32 = 10.0;
const KEY_SIZE: DipSize = DipSize { w: 260.0, h: 96.0 };
const FIRST_ROW: f32 = STAGE.y + STAGE.h;
const WAVES: [&str; 3] = [
    "M-20 150C70 60 150 190 240 110S380 20 450 70",
    "M-20 90C70 0 150 130 240 50S380 -40 450 10",
    "M-20 210C70 120 150 250 240 170S380 80 450 130",
];

impl SettingsPage {
    pub fn is_listening(&self) -> bool {
        matches!(self.key_state, KeyState::Listening | KeyState::Refused(_))
    }

    /// Takes a key press while listening. Keys that only modify others are waited out.
    pub fn hear(&mut self, key: KeyPress) -> Option<Hotkey> {
        const ONLY_MODIFIERS: [u16; 5] = [0x10, 0x11, 0x12, 0x5B, 0x5C];
        if key.repeat || ONLY_MODIFIERS.contains(&key.code) {
            return None;
        }
        let modifiers = Modifiers {
            ctrl: key.ctrl,
            alt: key.alt,
            shift: key.shift,
        };
        let tried = key_from_code(key.code)
            .ok_or(HotkeyError::UnknownKey)
            .and_then(|k| Hotkey::new(modifiers, k));
        match tried {
            Ok(hotkey) => Some(hotkey),
            Err(e) => {
                self.key_state = KeyState::Refused(e);
                None
            }
        }
    }

    fn key_place() -> DipRect {
        let c = STAGE.centre();
        DipRect::new(
            c.x - KEY_SIZE.w / 2.0,
            c.y - KEY_SIZE.h / 2.0,
            KEY_SIZE.w,
            KEY_SIZE.h,
        )
    }

    fn row(i: usize) -> DipRect {
        DipRect::new(
            SIDE + INDENT,
            FIRST_ROW + i as f32 * ROW,
            WIDTH - 2.0 * SIDE - INDENT,
            ROW,
        )
    }

    fn autostart_row(&self) -> DipRect {
        Self::row(1 + usize::from(self.snipping_tool))
    }

    fn hint(&self) -> (Cow<'static, str>, bool) {
        let (words, loud) = match self.key_state {
            KeyState::Taken(key) => return (words::key_taken(&key.to_string()).into(), true),
            KeyState::Resting => (words::KEY_HINT, false),
            KeyState::Listening | KeyState::Refused(HotkeyError::UnknownKey) => {
                (words::KEY_CANCEL, false)
            }
            KeyState::Refused(HotkeyError::NeedsModifier) => (words::KEY_NEEDS_MORE, true),
            KeyState::Refused(HotkeyError::UsedEverywhere) => (words::KEY_TAKEN, true),
        };
        (words.into(), loud)
    }
}

impl View for SettingsPage {
    type Command = SettingsCommand;

    fn size(&self) -> DipSize {
        let welcome = if self.welcome { 96.0 } else { 0.0 };
        DipSize {
            w: WIDTH,
            h: self.autostart_row().bottom() + SIDE + welcome,
        }
    }

    fn controls(&self) -> Vec<Control<SettingsCommand>> {
        use SettingsCommand as C;
        let mut all = vec![Control::plain(C::ChangeKey, Self::key_place())];
        if self.snipping_tool {
            let r = Self::row(1);
            all.push(Control::plain(
                C::OpenWindowsSettings,
                DipRect::new(r.right() - 178.0, r.centre().y - 22.0, 178.0, 44.0),
            ));
        }
        let r = self.autostart_row();
        all.push(Control {
            radius: 22.0,
            ..Control::plain(
                C::ToggleAutostart,
                DipRect::new(r.right() - 76.0, r.centre().y - 22.0, 76.0, 44.0),
            )
        });
        if self.welcome {
            all.push(Control::main(
                C::TryNow,
                DipRect::new(SIDE, r.bottom() + 10.0, WIDTH - 2.0 * SIDE, 52.0),
            ));
        }
        all.push(Control::plain(
            C::Close,
            DipRect::new(WIDTH - SIDE - 44.0, TOP, 44.0, HEADER),
        ));
        all
    }

    fn can_drag(&self, at: DipPoint) -> bool {
        at.y < STAGE.y
    }

    fn dress(&self, stage: &mut Stage) {
        // A stage that fails to draw leaves plain glass, which still works.
        let _ = stage.paint(|p| {
            p.fill(STAGE, corner::BUTTON, SNAP);
            p.inside(STAGE, corner::BUTTON, || {
                let square = DipRect::new(STAGE.x, STAGE.y, STAGE.w, STAGE.w);
                for wave in WAVES {
                    p.icon(wave, STAGE.w, square, 22.0, WHITE.alpha(0.3));
                }
            });
        });
        stage.glass(Self::key_place(), Glass::KEY, KEY_SKIN, STAGE);
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let title = if self.welcome {
            words::FIRST_TITLE
        } else {
            words::TITLE
        };
        let header = DipRect::new(SIDE + INDENT, TOP, 340.0, HEADER);
        p.text(title, header, Type::medium(22.0), Align::Left, theme.ink);

        let key = Self::row(0);
        let right = DipRect::new(key.x, key.y, key.w - INDENT, key.h);
        p.text(words::KEY, key, Type::medium(17.0), Align::Left, theme.ink);
        let (hint, loud) = self.hint();
        let colour = if loud { theme.snap_text } else { theme.muted };
        p.text(&hint, right, Type::regular(15.0), Align::Right, colour);

        let line = |r: DipRect| {
            p.fill(
                DipRect::new(SIDE, r.y, WIDTH - 2.0 * SIDE, 1.0),
                0.0,
                theme.line,
            );
        };
        if self.snipping_tool {
            let r = Self::row(1);
            line(r);
            let style = Type::regular(15.0);
            p.text(words::SNIPPING_TOOL, r, style, Align::Left, theme.ink);
        }
        let r = self.autostart_row();
        line(r);
        let style = Type::medium(17.0);
        p.text(words::AUTOSTART, r, style, Align::Left, theme.ink);
        if self.welcome {
            let r = DipRect::new(SIDE, r.bottom() + 62.0, WIDTH - 2.0 * SIDE, 46.0);
            let style = Type::regular(14.0);
            p.text(words::WHERE, r, style, Align::Centre, theme.muted);
        }
    }

    fn paint_control(&self, c: &Control<SettingsCommand>, _: bool, p: &Painter, theme: &Theme) {
        match c.command {
            SettingsCommand::Close => {
                let icon = DipRect::new(c.place.x + 11.0, c.place.y + 11.0, 22.0, 22.0);
                p.icon(icons::CLOSE, icons::VIEW, icon, icons::STROKE, theme.ink);
            }
            SettingsCommand::ChangeKey => self.paint_key(c.place, p),
            SettingsCommand::OpenWindowsSettings => {
                p.outline(c.place.inset(0.75), c.radius - 0.75, 1.5, theme.ink);
                let style = Type::regular(15.0);
                p.text(
                    words::OPEN_WINDOWS,
                    c.place,
                    style,
                    Align::Centre,
                    theme.ink,
                );
            }
            SettingsCommand::ToggleAutostart => {
                let track = DipRect::new(c.place.x + 6.0, c.place.y + 6.0, 64.0, 32.0);
                self.autostart.paint(track, p, theme);
            }
            SettingsCommand::TryNow => {
                p.text(
                    words::TRY,
                    c.place,
                    Type::medium(18.0),
                    Align::Centre,
                    WHITE,
                );
            }
        }
    }
}

impl SettingsPage {
    fn paint_key(&self, r: DipRect, p: &Painter) {
        let label = if self.is_listening() {
            words::KEY_LISTEN.to_owned()
        } else {
            self.hotkey.to_string()
        };
        let size = match label.chars().count() {
            0..=9 => 34.0,
            10..=15 => 26.0,
            _ => 24.0,
        };
        p.text(&label, r, Type::medium(size), Align::Centre, DARK_INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> SettingsPage {
        SettingsPage {
            hotkey: Hotkey::PRINT_SCREEN,
            key_state: KeyState::Listening,
            snipping_tool: true,
            autostart: Switch::new(false),
            welcome: false,
        }
    }

    fn key(code: u16, ctrl: bool) -> KeyPress {
        KeyPress {
            code,
            ctrl,
            alt: false,
            shift: false,
            repeat: false,
        }
    }

    #[test]
    fn heights_match_the_design() {
        let mut p = page();
        assert_eq!(p.size().h, 446.0);
        p.snipping_tool = false;
        assert_eq!(p.size().h, 384.0);
        p.welcome = true;
        assert_eq!(p.size().h, 480.0);
    }

    #[test]
    fn listening_waits_out_modifiers_and_explains_a_plain_letter() {
        let mut p = page();
        assert_eq!(p.hear(key(0x11, true)), None);
        assert_eq!(p.key_state, KeyState::Listening);
        assert_eq!(p.hear(key(0x53, false)), None);
        assert_eq!(p.hint().0, words::KEY_NEEDS_MORE);
        assert!(p.is_listening());
        assert_eq!(p.hear(key(0x43, true)), None);
        assert_eq!(p.hint().0, words::KEY_TAKEN);
        assert_eq!(
            p.hear(key(0x44, true)).map(|h| h.to_string()).as_deref(),
            Some("Ctrl + D")
        );
    }
}

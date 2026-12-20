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
    panel::{Control, Kind, Stage, View},
    strings::settings as words,
    switch::Switch,
    theme::{DARK_INK, KEY_SKIN, SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCommand {
    Close,
    ChangeKey,
    /// The key of Snipping Tool starts a capture here from now on.
    TakeKey,
    ToggleAutostart,
    Capture,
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
    /// Windows is letting go of Print Screen.
    Coming,
    /// Windows has let go, and Print Screen works here.
    Came,
    /// Windows has let go, and Print Screen did not come all the same.
    StillHeld,
}

pub struct SettingsPage {
    pub hotkey: Hotkey,
    pub key_state: KeyState,
    /// Snipping Tool has the key that people want, or had it a moment ago. The row stays after it
    /// was used, so that nothing else moves under the pointer.
    pub snipping_tool: bool,
    pub autostart: Switch,
    pub welcome: bool,
    /// How high the page may be on its screen.
    pub room: f32,
}

const WIDTH: f32 = 460.0;
const SIDE: f32 = 18.0;
const TOP: f32 = 16.0;
const HEADER: f32 = 44.0;
/// Around the capture key. It gives way on low screens, where every row still has to be in sight.
const STAGE: DipRect = DipRect::new(SIDE, TOP + HEADER + 10.0, WIDTH - 2.0 * SIDE, 172.0);
const LOW_STAGE: f32 = 76.0;
const ROW: f32 = 62.0;
/// A row with a second line that says more.
const TALL_ROW: f32 = 80.0;
/// One that has a button next to its name.
const HIGH_ROW: f32 = TALL_ROW + 10.0;
const HINT_STYLE: Type = Type::regular(14.0);
const INDENT: f32 = 10.0;
const KEY_SIZE: DipSize = DipSize { w: 260.0, h: 96.0 };
const AROUND_KEY: f32 = 8.0;
/// Numbers of the notes. A number is never used for another note.
const NOTE_KEY: u32 = 1;
const NOTE_SNIPPING_TOOL: u32 = 2;
const NOTE_WHERE: u32 = 3;
const NOTE_WELCOME: u32 = 4;
const NOTE_SNIPPING_TOOL_HINT: u32 = 5;
const NOTE_AUTOSTART: u32 = 6;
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

    fn stage(&self) -> DipRect {
        let others = STAGE.y + self.below_stage();
        DipRect {
            h: (self.room - others).clamp(LOW_STAGE, STAGE.h),
            ..STAGE
        }
    }

    /// Everything from the first row to the lower edge of the page.
    fn below_stage(&self) -> f32 {
        let snipping_tool = if self.snipping_tool { HIGH_ROW } else { 0.0 };
        // The button to capture, and on the welcome the way back to this page.
        let more = if self.welcome { 96.0 } else { 62.0 };
        ROW + snipping_tool + TALL_ROW + SIDE + more
    }

    fn key_place(&self) -> DipRect {
        let stage = self.stage();
        let c = stage.centre();
        let h = KEY_SIZE.h.min(stage.h - 2.0 * AROUND_KEY);
        DipRect::new(c.x - KEY_SIZE.w / 2.0, c.y - h / 2.0, KEY_SIZE.w, h)
    }

    fn key_row(&self) -> DipRect {
        let top = self.stage().bottom();
        DipRect::new(SIDE + INDENT, top, WIDTH - 2.0 * SIDE - INDENT, ROW)
    }

    fn snipping_tool_row(&self) -> DipRect {
        DipRect {
            h: HIGH_ROW,
            ..self.key_row().offset(0.0, ROW)
        }
    }

    fn autostart_row(&self) -> DipRect {
        let above = if self.snipping_tool {
            self.snipping_tool_row()
        } else {
            self.key_row()
        };
        DipRect {
            h: TALL_ROW,
            ..above.offset(0.0, above.h)
        }
    }

    /// The two lines of a tall row, one for what it is about and one that says more.
    fn lines_of(row: DipRect) -> [DipRect; 2] {
        // A row with a button next to its name is higher, so that the button keeps off the line.
        let top = row.y + 4.0 + 0.6 * (row.h - TALL_ROW);
        let name = DipRect::new(row.x, top, row.w, 44.0);
        let more = DipRect::new(row.x, row.bottom() - 34.0, row.w, 22.0);
        [name, more]
    }

    /// Where the words about the way back are, on the welcome.
    fn where_place(&self) -> DipRect {
        let r = self.autostart_row();
        DipRect::new(SIDE, r.bottom() + 62.0, WIDTH - 2.0 * SIDE, 46.0)
    }

    fn capture_words(&self) -> &'static str {
        if self.welcome {
            words::TRY
        } else {
            words::CAPTURE
        }
    }

    /// What the row about Snipping Tool is called.
    fn snipping_tool_name(&self) -> &'static str {
        if self.key_state == KeyState::Came {
            words::SNIPPING_TOOL_GONE
        } else {
            words::SNIPPING_TOOL
        }
    }

    fn take_words(&self) -> &'static str {
        if self.key_state == KeyState::Coming {
            words::KEY_COMES
        } else {
            words::TAKE_KEY
        }
    }

    fn hint(&self) -> (Cow<'static, str>, bool) {
        let (words, loud) = match self.key_state {
            KeyState::Taken(key) if self.snipping_tool => {
                return (words::key_not_yet(&key.to_string()).into(), true);
            }
            KeyState::Taken(key) => return (words::key_taken(&key.to_string()).into(), true),
            KeyState::StillHeld if self.hotkey != Hotkey::PRINT_SCREEN => {
                let key = Hotkey::PRINT_SCREEN.to_string();
                return (words::key_taken(&key).into(), true);
            }
            KeyState::StillHeld => (words::KEY_STILL_HELD, true),
            KeyState::Coming => {
                let key = Hotkey::PRINT_SCREEN.to_string();
                return (words::key_not_yet(&key).into(), false);
            }
            KeyState::Came => (words::KEY_CAME, false),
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
        DipSize {
            w: WIDTH,
            h: self.stage().bottom() + self.below_stage(),
        }
    }

    fn controls(&self) -> Vec<Control<SettingsCommand>> {
        use SettingsCommand as C;
        let mut all = vec![Control::plain(C::ChangeKey, self.key_place())];
        if self.snipping_tool && self.key_state != KeyState::Came {
            let [r, _] = Self::lines_of(self.snipping_tool_row());
            let place = DipRect::new(r.right() - 178.0, r.centre().y - 22.0, 178.0, 44.0);
            let mut take = Control::plain(C::TakeKey, place);
            if self.key_state == KeyState::Coming {
                take.kind = Kind::Off;
            }
            all.push(take);
        }
        let r = self.autostart_row();
        all.push(Control {
            radius: 22.0,
            ..Control::plain(
                C::ToggleAutostart,
                DipRect::new(r.right() - 76.0, r.centre().y - 22.0, 76.0, 44.0),
            )
        });
        all.push(Control::main(
            C::Capture,
            DipRect::new(SIDE, r.bottom() + 10.0, WIDTH - 2.0 * SIDE, 52.0),
        ));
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
        let snap = self.stage();
        // A stage that fails to draw leaves plain glass, which still works.
        let _ = stage.paint(|p| {
            p.fill(snap, corner::BUTTON, SNAP);
            p.inside(snap, corner::BUTTON, || {
                let square = DipRect::new(snap.x, snap.y, snap.w, snap.w);
                for wave in WAVES {
                    p.icon(wave, snap.w, square, 22.0, WHITE.alpha(0.3));
                }
            });
        });
        stage.glass(self.key_place(), Glass::STRIP, KEY_SKIN, snap);
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let title = if self.welcome {
            words::FIRST_TITLE
        } else {
            words::TITLE
        };
        let header = DipRect::new(SIDE + INDENT, TOP, 340.0, HEADER);
        p.text(title, header, Type::medium(22.0), Align::Left, theme.ink);

        let key = self.key_row();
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
            let r = self.snipping_tool_row();
            line(r);
            let [name, more] = Self::lines_of(r);
            let style = Type::regular(15.0);
            let about = self.snipping_tool_name();
            p.text(about, name, style, Align::Left, theme.ink);
            let hint = words::SNIPPING_TOOL_HINT;
            p.text(hint, more, HINT_STYLE, Align::Left, theme.muted);
        }
        let r = self.autostart_row();
        line(r);
        let [name, more] = Self::lines_of(r);
        let style = Type::medium(17.0);
        p.text(words::AUTOSTART, name, style, Align::Left, theme.ink);
        let hint = words::AUTOSTART_HINT;
        p.text(hint, more, HINT_STYLE, Align::Left, theme.muted);
        if self.welcome {
            p.text(
                words::WHERE,
                self.where_place(),
                HINT_STYLE,
                Align::Centre,
                theme.muted,
            );
        }
    }

    fn paint_control(&self, c: &Control<SettingsCommand>, _: bool, p: &Painter, theme: &Theme) {
        match c.command {
            SettingsCommand::Close => {
                let icon = DipRect::new(c.place.x + 11.0, c.place.y + 11.0, 22.0, 22.0);
                p.icon(icons::CLOSE, icons::VIEW, icon, icons::STROKE, theme.ink);
            }
            SettingsCommand::ChangeKey => self.paint_key(c.place, p),
            SettingsCommand::TakeKey => {
                let is_off = c.kind == Kind::Off;
                let ink = if is_off { theme.muted } else { theme.ink };
                if !is_off {
                    p.outline(c.place.inset(0.75), c.radius - 0.75, 1.5, ink);
                }
                let style = Type::medium(15.0);
                p.text(self.take_words(), c.place, style, Align::Centre, ink);
            }
            SettingsCommand::ToggleAutostart => {
                let track = DipRect::new(c.place.x + 6.0, c.place.y + 6.0, 64.0, 32.0);
                self.autostart.paint(track, p, theme);
            }
            SettingsCommand::Capture => {
                let style = Type::medium(18.0);
                p.text(self.capture_words(), c.place, style, Align::Centre, WHITE);
            }
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<SettingsCommand>) -> Spoken {
        match c.command {
            SettingsCommand::Close => Spoken::new(words::CLOSE),
            SettingsCommand::ChangeKey if self.is_listening() => Spoken::new(words::KEY_LISTEN),
            SettingsCommand::ChangeKey => Spoken::new(&words::change_key(&self.hotkey.to_string())),
            SettingsCommand::TakeKey => Spoken::new(self.take_words()),
            SettingsCommand::ToggleAutostart => {
                Spoken::new(words::AUTOSTART).role(Role::Switch(self.autostart.is_on()))
            }
            SettingsCommand::Capture => Spoken::new(self.capture_words()),
        }
    }

    /// The line next to the key says why a key was refused. The first time, the page also greets.
    fn notes(&self) -> Vec<Note> {
        let mut notes = Vec::new();
        if self.welcome {
            let header = DipRect::new(SIDE + INDENT, TOP, 340.0, HEADER);
            notes.push(Note::new(NOTE_WELCOME, words::FIRST_TITLE, header));
        }
        let key = self.key_row();
        let right = DipRect::new(key.x, key.y, key.w - INDENT, key.h);
        notes.push(Note::new(NOTE_KEY, self.hint().0, right));
        if self.snipping_tool {
            let [name, more] = Self::lines_of(self.snipping_tool_row());
            let about = self.snipping_tool_name();
            notes.push(Note::new(NOTE_SNIPPING_TOOL, about, name));
            let hint = words::SNIPPING_TOOL_HINT;
            notes.push(Note::new(NOTE_SNIPPING_TOOL_HINT, hint, more));
        }
        let [_, more] = Self::lines_of(self.autostart_row());
        notes.push(Note::new(NOTE_AUTOSTART, words::AUTOSTART_HINT, more));
        if self.welcome {
            notes.push(Note::new(NOTE_WHERE, words::WHERE, self.where_place()));
        }
        notes
    }

    /// People who pressed a key that cannot be used have to hear that, and also when a key they
    /// waited for has come.
    fn news(&self) -> Vec<String> {
        let (words, is_problem) = self.hint();
        let is_news = is_problem || self.key_state == KeyState::Came;
        is_news.then(|| words.into_owned()).into_iter().collect()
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
    use crate::{
        heard::{assert_named, named, names},
        painter::Studio,
    };

    fn page() -> SettingsPage {
        SettingsPage {
            hotkey: Hotkey::PRINT_SCREEN,
            key_state: KeyState::Listening,
            snipping_tool: true,
            autostart: Switch::new(false),
            welcome: false,
            room: f32::INFINITY,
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
        assert_eq!(p.size().h, 554.0);
        p.snipping_tool = false;
        assert_eq!(p.size().h, 464.0);
        p.welcome = true;
        assert_eq!(p.size().h, 498.0);
    }

    #[test]
    fn a_low_screen_still_shows_every_row() {
        let mut p = page();
        p.welcome = true;
        assert_eq!(p.size().h, 588.0);
        p.room = 530.0;
        assert_eq!(p.size().h, 530.0);
        // A screen of 1080 rows at 200 %, less its taskbar.
        p.room = 480.0;
        assert_eq!(p.size().h, 492.0);
        let key = p.key_place();
        assert!(key.h >= 60.0 && key.bottom() < p.key_row().y);
    }

    #[test]
    fn what_the_rows_say_has_room_next_to_the_buttons() {
        let studio = Studio::new().unwrap();
        let page = page();
        let wide = |words, style| studio.measure(words, style);
        let left = |command| {
            let controls = page.controls();
            let button = controls.iter().find(|c| c.command == command);
            button.unwrap().place.x - SIDE - INDENT - 8.0
        };
        let row = WIDTH - 2.0 * SIDE;
        assert!(wide(words::SNIPPING_TOOL_HINT, HINT_STYLE) <= row - INDENT);
        assert!(wide(words::WHERE, HINT_STYLE) <= row);
        let switch = left(SettingsCommand::ToggleAutostart);
        assert!(wide(words::AUTOSTART_HINT, HINT_STYLE) <= switch);
        let button = left(SettingsCommand::TakeKey);
        for about in [words::SNIPPING_TOOL, words::SNIPPING_TOOL_GONE] {
            assert!(wide(about, Type::regular(15.0)) <= button, "{about}");
        }
        for take in [words::TAKE_KEY, words::KEY_COMES] {
            assert!(wide(take, Type::medium(15.0)) <= 178.0 - 20.0, "{take}");
        }
        let name = wide(words::KEY, Type::medium(17.0));
        let longest = words::key_taken("Ctrl + Alt + Shift + PrtScn");
        for hint in [&longest, words::KEY_STILL_HELD] {
            let both = name + 12.0 + wide(hint, Type::regular(15.0));
            assert!(both <= row - 2.0 * INDENT, "{hint}");
        }
    }

    #[test]
    fn nothing_moves_under_the_pointer_when_the_key_is_taken_over() {
        let mut p = page();
        p.key_state = KeyState::Taken(Hotkey::PRINT_SCREEN);
        let place_of = |p: &SettingsPage, command| {
            let controls = p.controls();
            controls
                .iter()
                .find(|c| c.command == command)
                .map(|c| (c.place, c.kind))
        };
        let before = place_of(&p, SettingsCommand::ToggleAutostart);
        let (button, _) = place_of(&p, SettingsCommand::TakeKey).unwrap();
        p.key_state = KeyState::Coming;
        let coming = place_of(&p, SettingsCommand::TakeKey);
        assert_eq!(coming, Some((button, Kind::Off)));
        assert_eq!(place_of(&p, SettingsCommand::ToggleAutostart), before);
        p.key_state = KeyState::Came;
        assert_eq!(place_of(&p, SettingsCommand::TakeKey), None);
        assert_eq!(place_of(&p, SettingsCommand::ToggleAutostart), before);
        let at = button.centre();
        assert!(!p.controls().iter().any(|c| c.place.contains(at)));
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

    #[test]
    fn every_state_of_the_page_names_the_key_button_and_says_why_a_key_was_refused() {
        let states = [
            KeyState::Resting,
            KeyState::Listening,
            KeyState::Refused(HotkeyError::UnknownKey),
            KeyState::Refused(HotkeyError::NeedsModifier),
            KeyState::Refused(HotkeyError::UsedEverywhere),
            KeyState::Taken(Hotkey::PRINT_SCREEN),
            KeyState::Coming,
            KeyState::Came,
            KeyState::StillHeld,
        ];
        for key_state in states {
            for (welcome, snipping_tool, is_on) in [
                (true, true, false),
                (true, false, true),
                (false, true, true),
                (false, false, false),
            ] {
                let page = SettingsPage {
                    hotkey: Hotkey::PRINT_SCREEN,
                    key_state,
                    snipping_tool,
                    autostart: Switch::new(is_on),
                    welcome,
                    room: 480.0,
                };
                let state = format!("{key_state:?} {welcome} {snipping_tool} {is_on}");
                let scene = assert_named(&page, &state);
                assert_eq!(scene.title, words::TITLE);
                let said = names(&scene);
                // While it listens the button asks for a key, and otherwise it names the one in use.
                let key = if page.is_listening() {
                    words::KEY_LISTEN.to_owned()
                } else {
                    words::change_key(&Hotkey::PRINT_SCREEN.to_string())
                };
                assert!(said.contains(&key.as_str()), "{state}");
                let (hint, is_problem) = page.hint();
                assert!(said.contains(&&*hint), "{state}");
                // A key that cannot be used is told at once, and so is one that came at last.
                assert_eq!(
                    page.news().contains(&hint.into_owned()),
                    is_problem || key_state == KeyState::Came,
                    "{state}"
                );
                assert_eq!(said.contains(&words::FIRST_TITLE), welcome, "{state}");
                assert_eq!(said.contains(&words::TRY), welcome, "{state}");
                assert_eq!(said.contains(&words::CAPTURE), !welcome, "{state}");
                let offers = snipping_tool && key_state != KeyState::Came;
                assert_eq!(said.contains(&page.take_words()), offers, "{state}");
                let about = page.snipping_tool_name();
                assert_eq!(said.contains(&about), snipping_tool, "{state}");
                let autostart = named(&scene, words::AUTOSTART);
                assert_eq!(autostart.role, Role::Switch(is_on), "{state}");
            }
        }
    }
}

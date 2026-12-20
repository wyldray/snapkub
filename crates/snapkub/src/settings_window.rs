//! The settings window at work: it listens for a new key, moves its switch, and says what people
//! want. Carrying that out is the app's job.

use std::time::{Duration, Instant};

use application::ports::{PortError, SnippingToolSwitch};
use domain::hotkey::Hotkey;
use platform::{event_loop::Next, preferences::Preferences, snipping_tool::PrintScreenSwitch};
use ui::{
    panel::{Kit, Panel, PanelEvent, Stand, View},
    settings_page::{KeyState, SettingsCommand, SettingsPage},
    switch::Switch,
};

use crate::placing;

/// How often to look whether Snipping Tool still wants the key. Windows does not tell.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    UseKey(Hotkey),
    StartWithWindows(bool),
    /// Print Screen instead of Snipping Tool.
    TakePrintScreen,
    CaptureNow,
}

pub struct SettingsWindow {
    panel: Panel<SettingsPage>,
    calm: bool,
    /// `false` while another program holds the key that is set.
    key_works: bool,
    snipping_tool: PrintScreenSwitch,
    looked: Instant,
    /// People moved the switch of Windows themselves, and want Print Screen now.
    was_let_go: bool,
}

/// What the window starts with.
pub struct Opening {
    pub hotkey: Hotkey,
    /// `false` when another program holds the key.
    pub key_works: bool,
    pub autostart: bool,
    pub welcome: bool,
}

impl SettingsWindow {
    pub fn open(kit: Kit, with: Opening) -> Result<Self, PortError> {
        let calm = kit.preferences.calm;
        let snipping_tool = PrintScreenSwitch::of_windows();
        let key_state = state_of(with.hotkey, with.key_works);
        let page = SettingsPage {
            hotkey: with.hotkey,
            key_state,
            snipping_tool: is_in_the_way(&snipping_tool, key_state),
            autostart: Switch::new(with.autostart),
            welcome: with.welcome,
            room: placing::height_room(None).unwrap_or(f32::INFINITY),
        };
        let stand = Stand {
            listed: true,
            ..placing::in_the_middle(page.size()).ok_or(PortError::BadPicture)?
        };
        Ok(Self {
            panel: Panel::open(page, kit, stand)?,
            calm,
            key_works: with.key_works,
            snipping_tool,
            looked: Instant::now(),
            was_let_go: false,
        })
    }

    pub fn close(&mut self) {
        self.panel.close();
    }

    pub fn raise(&self) {
        self.panel.raise();
    }

    pub fn is_closed(&self) -> bool {
        self.panel.is_closed()
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.calm = preferences.calm;
        self.panel.set_preferences(preferences)
    }

    /// The capture key itself was pressed. While listening this means "keep this one".
    pub fn takes_capture_key(&mut self) -> bool {
        let listening = self.panel.view.is_listening();
        if listening {
            self.rest();
        }
        listening
    }

    pub fn show_key(&mut self, hotkey: Hotkey, works: bool) {
        self.key_works = works;
        self.panel.view.hotkey = hotkey;
        self.rest();
    }

    /// People tried `key`, and another program has it. The one that is set stays.
    pub fn show_taken(&mut self, key: Hotkey) {
        self.show_state(KeyState::Taken(key));
    }

    /// Windows has been told to let go of the key.
    pub fn show_coming(&mut self) {
        self.show_state(KeyState::Coming);
    }

    /// The wait for Print Screen is over. People who are choosing another key by now go on.
    pub fn end_waiting(&mut self, hotkey: Hotkey, works: bool, came: bool) {
        self.key_works = works;
        self.panel.view.hotkey = hotkey;
        if !self.panel.view.is_listening() {
            self.show_state(if came {
                KeyState::Came
            } else {
                KeyState::StillHeld
            });
        }
    }

    /// The other program let go of the key that is set.
    pub fn key_works(&mut self) {
        self.key_works = true;
        if !self.panel.view.is_listening() {
            self.rest();
        }
    }

    pub fn show_autostart(&mut self, on: bool) {
        self.panel.view.autostart.turn(on);
    }

    pub fn events(&mut self) -> Vec<Wish> {
        let events = self.panel.events();
        let mut wishes: Vec<Wish> = events.into_iter().filter_map(|e| self.react(e)).collect();
        if std::mem::take(&mut self.was_let_go) {
            wishes.push(Wish::TakePrintScreen);
        }
        wishes
    }

    fn react(&mut self, event: PanelEvent<SettingsCommand>) -> Option<Wish> {
        let page = &mut self.panel.view;
        match event {
            PanelEvent::Key(key) if page.is_listening() => {
                let heard = page.hear(key).map(Wish::UseKey);
                self.redraw();
                return heard;
            }
            PanelEvent::Dismissed | PanelEvent::Closed if page.is_listening() => self.rest(),
            PanelEvent::Dismissed
            | PanelEvent::Closed
            | PanelEvent::Chosen(SettingsCommand::Close) => self.close(),
            PanelEvent::Chosen(SettingsCommand::ChangeKey) => {
                page.key_state = KeyState::Listening;
                self.redraw();
            }
            PanelEvent::Chosen(SettingsCommand::TakeKey) => return Some(Wish::TakePrintScreen),
            PanelEvent::Chosen(SettingsCommand::ToggleAutostart) => {
                return Some(Wish::StartWithWindows(!page.autostart.is_on()));
            }
            PanelEvent::Chosen(SettingsCommand::Capture) => return Some(Wish::CaptureNow),
            PanelEvent::Left if page.is_listening() => self.rest(),
            _ => {}
        }
        None
    }

    /// No longer listens.
    fn rest(&mut self) {
        self.show_state(state_of(self.panel.view.hotkey, self.key_works));
    }

    fn show_state(&mut self, state: KeyState) {
        self.panel.view.key_state = state;
        self.redraw();
        self.look_at_snipping_tool();
    }

    /// A failed redraw leaves the last picture standing, and the panel tries again by itself.
    fn redraw(&mut self) {
        let _ = self.panel.refresh();
    }

    pub fn tick(&mut self, now: Instant) -> Next {
        if now.saturating_duration_since(self.looked) >= LOOK_AGAIN {
            self.looked = now;
            self.look_at_snipping_tool();
        }
        let mut next = Next::WaitFor(LOOK_AGAIN);
        if self.panel.view.autostart.step(now, self.calm) {
            next = Next::Frame;
            self.redraw();
        }
        next.sooner(self.panel.tick(now))
    }

    fn look_at_snipping_tool(&mut self) {
        // While listening the page stays as it is, so that nothing moves under the pointer.
        if self.panel.view.is_listening() {
            return;
        }
        let page = &mut self.panel.view;
        let wanted = KeyState::Taken(Hotkey::PRINT_SCREEN);
        let mut has = is_in_the_way(&self.snipping_tool, page.key_state);
        if page.snipping_tool && page.key_state == wanted && !has {
            page.key_state = KeyState::Coming;
            self.was_let_go = true;
            has = true;
            self.redraw();
        }
        if has != self.panel.view.snipping_tool {
            self.panel.view.snipping_tool = has;
            self.redraw();
            // The page is higher or lower now.
            placing::bring_in(&mut self.panel);
        }
    }
}

fn state_of(hotkey: Hotkey, works: bool) -> KeyState {
    if works {
        KeyState::Resting
    } else {
        KeyState::Taken(hotkey)
    }
}

/// Snipping Tool has the key that people want here, or just had it. Its switch alone does not say
/// so: a key that was free once stays with us.
fn is_in_the_way(switch: &dyn SnippingToolSwitch, state: KeyState) -> bool {
    match state {
        KeyState::Coming | KeyState::Came => true,
        KeyState::Taken(Hotkey::PRINT_SCREEN) => switch.is_on(),
        _ => false,
    }
}

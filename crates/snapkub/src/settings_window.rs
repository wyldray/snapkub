//! The settings window at work: it listens for a new key, moves its switch, and says what people
//! want. Carrying that out is the app's job.

use std::time::{Duration, Instant};

use application::ports::PortError;
use domain::hotkey::Hotkey;
use platform::{
    event_loop::Next,
    preferences::{Preferences, print_screen_opens_snipping_tool},
};
use ui::{
    panel::{Kit, Panel, PanelEvent, View},
    settings_page::{KeyState, SettingsCommand, SettingsPage, knob_at},
};

use crate::placing;

/// How often to look whether Snipping Tool has let go of the key. Windows does not tell.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    UseKey(Hotkey),
    StartWithWindows(bool),
    OpenWindowsSettings,
    CaptureNow,
}

pub struct SettingsWindow {
    panel: Panel<SettingsPage>,
    calm: bool,
    /// The switch on its way: since when.
    switched: Option<Instant>,
    looked: Instant,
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
        let page = SettingsPage {
            hotkey: with.hotkey,
            key_state: if with.key_works {
                KeyState::Resting
            } else {
                KeyState::Taken
            },
            snipping_tool: snipping_tool_has(with.hotkey),
            autostart: with.autostart,
            knob: if with.autostart { 1.0 } else { 0.0 },
            welcome: with.welcome,
        };
        let stand = placing::in_the_middle(page.size()).ok_or(PortError::BadPicture)?;
        Ok(Self {
            panel: Panel::open(page, kit, stand)?,
            calm,
            switched: None,
            looked: Instant::now(),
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
        let page = &mut self.panel.view;
        page.hotkey = hotkey;
        page.key_state = if works {
            KeyState::Resting
        } else {
            KeyState::Taken
        };
        page.snipping_tool = snipping_tool_has(hotkey);
        self.redraw();
    }

    pub fn show_autostart(&mut self, on: bool) {
        self.panel.view.autostart = on;
        self.switched = Some(Instant::now());
    }

    pub fn events(&mut self) -> Vec<Wish> {
        let events = self.panel.events();
        events.into_iter().filter_map(|e| self.react(e)).collect()
    }

    fn react(&mut self, event: PanelEvent<SettingsCommand>) -> Option<Wish> {
        let page = &mut self.panel.view;
        match event {
            PanelEvent::Key(key) if page.is_listening() => {
                let heard = page.hear(key).map(Wish::UseKey);
                self.redraw();
                return heard;
            }
            PanelEvent::Dismissed if page.is_listening() => self.rest(),
            PanelEvent::Dismissed | PanelEvent::Chosen(SettingsCommand::Close) => self.close(),
            PanelEvent::Chosen(SettingsCommand::ChangeKey) => {
                page.key_state = KeyState::Listening;
                self.redraw();
            }
            PanelEvent::Chosen(SettingsCommand::OpenWindowsSettings) => {
                return Some(Wish::OpenWindowsSettings);
            }
            PanelEvent::Chosen(SettingsCommand::ToggleAutostart) => {
                return Some(Wish::StartWithWindows(!page.autostart));
            }
            PanelEvent::Chosen(SettingsCommand::TryNow) => return Some(Wish::CaptureNow),
            PanelEvent::Left if page.is_listening() => self.rest(),
            PanelEvent::Key(_) | PanelEvent::Left => {}
        }
        None
    }

    fn rest(&mut self) {
        self.panel.view.key_state = KeyState::Resting;
        self.redraw();
    }

    /// A failed redraw leaves the last picture standing; the next change tries again.
    fn redraw(&mut self) {
        let _ = self.panel.refresh();
    }

    pub fn tick(&mut self, now: Instant) -> Result<Next, PortError> {
        self.look_at_snipping_tool(now);
        let mut next = Next::WaitFor(LOOK_AGAIN);
        if let Some(since) = self.switched {
            let page = &mut self.panel.view;
            let (knob, there) = knob_at(
                now.saturating_duration_since(since),
                page.autostart,
                self.calm,
            );
            page.knob = knob;
            if there {
                self.switched = None;
            } else {
                next = Next::Frame;
            }
            self.redraw();
        }
        Ok(next.sooner(self.panel.tick(now)?))
    }

    fn look_at_snipping_tool(&mut self, now: Instant) {
        if now.saturating_duration_since(self.looked) < LOOK_AGAIN {
            return;
        }
        self.looked = now;
        let has = snipping_tool_has(self.panel.view.hotkey);
        if has != self.panel.view.snipping_tool {
            self.panel.view.snipping_tool = has;
            self.redraw();
        }
    }
}

fn snipping_tool_has(hotkey: Hotkey) -> bool {
    hotkey == Hotkey::PRINT_SCREEN && print_screen_opens_snipping_tool()
}

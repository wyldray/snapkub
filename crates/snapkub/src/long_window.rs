//! A part of the screen while all of it is scrolled through: the frame around it, the small panel next
//! to it, and what has been taken so far.

use std::time::Instant;

use application::{
    ports::{PortError, ScreenSource, Wheel},
    scroll_capture::{End, Mode, ScrollCapture},
};
use domain::{
    geometry::{PxRect, Scale},
    picture::Picture,
};
use platform::{
    event_loop::Next,
    preferences::{Preferences, double_click_time},
    windows_finder,
};
use ui::{
    area_ring::AreaRing,
    long_panel::{self, LongCommand, LongPanel},
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand},
};

use crate::placing;

/// Between the part of the screen and the panel.
const GAP: f32 = 14.0;
/// Up to this many screens people have it again in a moment, so nothing asks before they go.
const QUICKLY_TAKEN: i32 = 2;

/// What people chose, and the screens that it lies on.
#[derive(Clone, Copy)]
pub struct Part {
    pub area: PxRect,
    pub screen: PxRect,
    pub scale: Scale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    /// It cannot get any longer.
    Full,
    Cancelled,
}

pub struct LongWindow {
    panel: Panel<LongPanel>,
    _ring: AreaRing,
    capture: ScrollCapture,
    look_at: Instant,
    /// The app is to scroll as soon as no second click can come any more.
    is_starting: bool,
    deaf_until: Instant,
    part: Part,
}

impl LongWindow {
    /// Nothing of ours may cover that part any more.
    pub fn open(kit: Kit, part: Part) -> Result<Self, PortError> {
        let now = Instant::now();
        let capture = ScrollCapture::new(part.area, now);
        let gap = part.scale.px(GAP);
        let stand =
            placing::beside(part.area, gap, long_panel::SIZE).ok_or(PortError::BadPicture)?;
        let view = view(&capture, part.area);
        windows_finder::bring_forward(part.area.middle());
        let ring = AreaRing::around(part.area, part.screen, part.scale)?;
        let stand = Stand {
            keyboard: Keyboard::EnterAndEsc,
            ..stand
        };
        Ok(Self {
            panel: Panel::open(view, kit, stand)?,
            _ring: ring,
            look_at: now + capture.pause(),
            is_starting: false,
            deaf_until: now,
            capture,
            part,
        })
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        // One that cannot be drawn now keeps its old look.
        let _ = self.panel.set_preferences(preferences);
    }

    /// Other windows of ours have their own use for Enter and Esc while people work in them.
    pub fn leave_keys_to_others(&mut self, on: bool) {
        self.panel.borrow_keys(!on);
    }

    /// Says when it is over, and else when it wants to run again.
    pub fn turn(
        &mut self,
        now: Instant,
        source: &dyn ScreenSource,
        wheel: &dyn Wheel,
    ) -> (Option<Ended>, Next) {
        for event in self.panel.events() {
            let is_asking = self.panel.view.is_asking;
            let ended = match event {
                PanelEvent::Chosen(LongCommand::Done) => Ended::Done,
                PanelEvent::Chosen(LongCommand::Discard) => Ended::Cancelled,
                PanelEvent::Chosen(LongCommand::Cancel)
                | PanelEvent::Dismissed
                | PanelEvent::Closed => {
                    if !is_asking && self.panel.view.screens <= QUICKLY_TAKEN {
                        return (Some(Ended::Cancelled), Next::Frame);
                    }
                    self.ask(!is_asking);
                    continue;
                }
                PanelEvent::Chosen(LongCommand::Roll(on)) => {
                    self.switch(on, now, wheel);
                    continue;
                }
                _ => continue,
            };
            return (Some(ended), Next::Frame);
        }
        if self.panel.view.is_asking {
            return (None, self.panel.tick(now));
        }
        // The wheel does nothing while they carry the panel.
        if self.is_starting && now >= self.deaf_until && !self.panel.is_carried() {
            self.is_starting = false;
            self.capture.roll(true, now, wheel);
        }
        if now >= self.look_at {
            let was_by_itself = self.capture.mode().is_by_itself();
            match self.capture.look(now, source, wheel) {
                Ok(None) => {}
                Ok(Some(End::Full)) => return (Some(Ended::Full), Next::Frame),
                // What is there already is worth keeping, even if the screen cannot be seen any more.
                Ok(Some(End::Bottom)) | Err(_) => return (Some(Ended::Done), Next::Frame),
            }
            if was_by_itself && !self.capture.mode().is_by_itself() {
                // The button says something else now, and a click on what it said may be on its way.
                self.deaf_until = now + double_click_time();
            }
            self.look_at = now + self.capture.pause();
            self.show();
        }
        let wait = self.look_at.saturating_duration_since(Instant::now());
        (None, Next::WaitFor(wait).sooner(self.panel.tick(now)))
    }

    /// Some people click every button twice. The second click must not take the first one back. Nor may
    /// it reach the page, and the pointer goes there as soon as the app scrolls.
    fn switch(&mut self, on: bool, now: Instant, wheel: &dyn Wheel) {
        if now < self.deaf_until {
            return;
        }
        self.deaf_until = now + double_click_time();
        self.is_starting = on;
        if !on {
            self.capture.roll(false, now, wheel);
        }
        self.show();
    }

    /// Nothing scrolls while the question stands.
    fn ask(&mut self, on: bool) {
        self.panel.view.is_asking = on;
        // A failed redraw leaves the old words, and the panel tries again by itself.
        let _ = self.panel.refresh();
    }

    fn show(&mut self) {
        let mut view = view(&self.capture, self.part.area);
        if self.is_starting {
            view.mode = Mode::Rolling;
        }
        if self.panel.view != view {
            self.panel.view = view;
            // A failed redraw leaves the old words, and the panel tries again by itself.
            let _ = self.panel.refresh();
        }
    }

    /// Takes the windows away and gives what has been taken.
    pub fn finish(self, source: &dyn ScreenSource) -> (Result<Picture, PortError>, Part) {
        let Self { capture, part, .. } = self;
        let taken = capture.finish();
        (taken.unwrap_or_else(|| source.grab(part.area)), part)
    }
}

fn view(capture: &ScrollCapture, area: PxRect) -> LongPanel {
    LongPanel {
        mode: capture.mode(),
        screens: long_panel::screens(capture.height(), area.h),
        is_asking: false,
    }
}

#[cfg(test)]
mod tests;

//! A part of the screen while all of it is scrolled through: the frame around it, the small panel next
//! to it, and what has been taken so far.

use std::time::Instant;

use application::{
    ports::{PortError, ScreenSource, Wheel},
    scroll_capture::{End, ScrollCapture},
};
use domain::{
    geometry::{PxRect, Scale},
    picture::Picture,
};
use platform::{event_loop::Next, preferences::Preferences, windows_finder};
use ui::{
    area_ring::AreaRing,
    long_panel::{self, LongCommand, LongPanel},
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand},
};

use crate::placing;

/// Between the part of the screen and the panel.
const GAP: f32 = 14.0;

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
        let view = LongPanel {
            mode: capture.mode(),
            height: capture.height(),
        };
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
            capture,
            part,
        })
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        // One that cannot be drawn now keeps its old look.
        let _ = self.panel.set_preferences(preferences);
    }

    /// Says when it is over, and else when it wants to run again.
    pub fn turn(
        &mut self,
        now: Instant,
        source: &dyn ScreenSource,
        wheel: &dyn Wheel,
    ) -> (Option<Ended>, Next) {
        for event in self.panel.events() {
            let ended = match event {
                PanelEvent::Chosen(LongCommand::Done) => Ended::Done,
                PanelEvent::Chosen(LongCommand::Cancel)
                | PanelEvent::Dismissed
                | PanelEvent::Closed => Ended::Cancelled,
                _ => continue,
            };
            return (Some(ended), Next::Frame);
        }
        if now >= self.look_at {
            match self.capture.look(now, source, wheel) {
                Ok(None) => {}
                Ok(Some(End::Full)) => return (Some(Ended::Full), Next::Frame),
                // What is there already is worth keeping, even if the screen cannot be seen any more.
                Ok(Some(End::Bottom)) | Err(_) => return (Some(Ended::Done), Next::Frame),
            }
            self.look_at = now + self.capture.pause();
            self.show();
        }
        let wait = self.look_at.saturating_duration_since(Instant::now());
        (None, Next::WaitFor(wait).sooner(self.panel.tick(now)))
    }

    fn show(&mut self) {
        let view = LongPanel {
            mode: self.capture.mode(),
            height: self.capture.height(),
        };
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

#[cfg(test)]
mod tests;

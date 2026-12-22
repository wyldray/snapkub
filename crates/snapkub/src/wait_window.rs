//! The small panel that counts down while people get something ready, and the capture that comes then.

use std::time::Instant;

use application::{
    countdown::{Count, Countdown},
    ports::PortError,
};
use domain::settings::Delay;
use platform::{event_loop::Next, preferences::Preferences};
use ui::{
    countdown::CountdownPanel,
    overlay::Take,
    panel::{Kit, Panel, PanelEvent, View},
};

use crate::placing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited {
    Over,
    Cancelled,
}

pub struct WaitWindow {
    panel: Panel<CountdownPanel>,
    countdown: Countdown,
    /// How the picture is to be taken.
    pub take: Take,
}

impl WaitWindow {
    /// It never takes the keyboard, because an open menu would close.
    pub fn open(
        kit: Kit,
        delay: Delay,
        take: Take,
        hotkey: Option<String>,
    ) -> Result<Self, PortError> {
        let view = CountdownPanel {
            all: delay.seconds(),
            left: delay.seconds(),
            hotkey,
        };
        let stand = placing::at_the_top(view.size()).ok_or(PortError::BadPicture)?;
        Ok(Self {
            panel: Panel::open(view, kit, stand)?,
            // Not before people can see it.
            countdown: Countdown::new(delay, Instant::now()),
            take,
        })
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        // One that cannot be drawn now keeps its old look.
        let _ = self.panel.set_preferences(preferences);
    }

    /// Says when it is over, and else when it wants to run again.
    pub fn turn(&mut self, now: Instant) -> (Option<Waited>, Next) {
        let is_over = self.panel.events().iter().any(|event| {
            matches!(
                event,
                PanelEvent::Chosen(_) | PanelEvent::Dismissed | PanelEvent::Closed
            )
        });
        if is_over {
            return (Some(Waited::Cancelled), Next::Frame);
        }
        match self.countdown.at(now) {
            Count::Over => (Some(Waited::Over), Next::Frame),
            Count::Missed => (Some(Waited::Cancelled), Next::Frame),
            Count::Left(left, wait) => {
                if self.panel.view.left != left {
                    self.panel.view.left = left;
                    // A failed redraw leaves the old number, and the panel tries again by itself.
                    let _ = self.panel.refresh();
                }
                (None, Next::WaitFor(wait).sooner(self.panel.tick(now)))
            }
        }
    }
}

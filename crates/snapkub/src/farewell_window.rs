//! Asks before the app ends while pictures are still pinned. They are kept nowhere else.

use std::time::Instant;

use application::ports::PortError;
use platform::{event_loop::Next, preferences::Preferences};
use ui::{
    farewell::{Farewell, FarewellCommand},
    panel::{Kit, Panel, PanelEvent, Stand, View},
};

use crate::placing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Quit,
    Stay,
}

pub struct FarewellWindow {
    panel: Panel<Farewell>,
}

impl FarewellWindow {
    pub fn open(kit: Kit, pins: usize) -> Result<Self, PortError> {
        let view = Farewell { pins };
        let stand = Stand {
            on_top: true,
            ..placing::in_the_middle(view.size()).ok_or(PortError::BadPicture)?
        };
        let mut panel = Panel::open(view, kit, stand)?;
        // Enter keeps the pictures.
        panel.focus_on(FarewellCommand::Stay);
        Ok(Self { panel })
    }

    pub fn raise(&self) {
        self.panel.raise();
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.panel.set_preferences(preferences)
    }

    /// The answer comes once the window is gone, so that nothing disappears while people look. They may
    /// take pins down meanwhile. Without any the question is over, and the app stays.
    pub fn turn(&mut self, now: Instant, pins: usize) -> (Option<Answer>, Next) {
        if pins == 0 {
            self.panel.close();
        } else if pins != self.panel.view.pins {
            self.panel.view.pins = pins;
            // A failed redraw leaves the old words, and the panel tries again by itself.
            let _ = self.panel.refresh();
        }
        for event in self.panel.events() {
            match event {
                PanelEvent::Chosen(FarewellCommand::Quit) => {
                    return (Some(Answer::Quit), Next::Frame);
                }
                PanelEvent::Chosen(FarewellCommand::Stay)
                | PanelEvent::Dismissed
                | PanelEvent::Closed => self.panel.close(),
                _ => {}
            }
        }
        let next = self.panel.tick(now);
        (self.panel.is_closed().then_some(Answer::Stay), next)
    }
}

#[cfg(test)]
mod tests {
    use std::{rc::Rc, sync::Arc, time::Duration};

    use application::ports::{Screen, ScreenSource};
    use domain::{geometry::PxRect, picture::Picture};
    use platform::{event_loop, host::Host, screens::Desk, stage::Stage};
    use ui::painter::Workshop;

    use super::*;

    const ENTER: u16 = 0x0D;
    const LEFT: u16 = 0x25;
    const ESC: u16 = 0x1B;

    struct Plain;

    impl ScreenSource for Plain {
        fn screens(&self) -> Result<Vec<Screen>, PortError> {
            Desk.screens()
        }

        fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
            let count = (place.w * place.h) as usize;
            Ok(Picture::new(place.size(), vec![0xffe0_e0e0; count])?)
        }
    }

    /// What comes of pressing these keys while so many pins are left, or nothing if people are still
    /// being asked after a while.
    fn after(keys: &[u16], pins: usize) -> Option<Answer> {
        let stage = Stage::enter().unwrap();
        let _host = Host::new().unwrap();
        let kit = Kit {
            workshop: Rc::new(Workshop::default()),
            source: Arc::new(Plain),
            preferences: Preferences {
                calm: true,
                ..Preferences::read()
            },
        };
        let mut window = FarewellWindow::open(kit, 2).unwrap();
        let actor = stage.standing_at(window.panel.place()).unwrap();
        for key in keys {
            actor.key(*key);
        }
        let end = Instant::now() + Duration::from_secs(1);
        let mut answer = None;
        event_loop::run(|| {
            let now = Instant::now();
            let (given, next) = window.turn(now, pins);
            answer = given;
            if given.is_some() || now >= end {
                return Next::Quit;
            }
            next.sooner(Next::WaitFor(end - now))
        });
        answer
    }

    #[test]
    fn whoever_does_not_read_the_question_keeps_the_pictures() {
        assert_eq!(after(&[ESC], 2), Some(Answer::Stay));
        assert_eq!(after(&[ENTER], 2), Some(Answer::Stay));
        assert_eq!(after(&[], 1), None);
        assert_eq!(after(&[LEFT, ENTER], 2), Some(Answer::Quit));
    }

    #[test]
    fn nobody_is_asked_about_pins_that_are_gone() {
        assert_eq!(after(&[], 0), Some(Answer::Stay));
    }
}

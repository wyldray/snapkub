//! One capture from start to end: freezes the screens and runs the overlay on them.

use std::{
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Instant,
};

use application::{
    capture::Capture,
    ports::{PortError, WindowFinder},
};
use domain::{geometry::PxPoint, picture::Picture};
use platform::{event_loop::Next, host::Waker, screens};

use super::{Overlay, OverlayEvent, Take};
use crate::panel::Kit;

type Frozen = (usize, Result<Picture, PortError>);

pub struct Session {
    pub overlay: Overlay,
    frozen: Receiver<Frozen>,
    /// Screens that other threads are still freezing.
    waiting: usize,
}

impl Session {
    /// The screen under the pointer freezes first, so what people look at stops at once. The others
    /// follow a moment later from their own threads.
    pub fn start(
        kit: Kit,
        finder: &dyn WindowFinder,
        waker: Waker,
        eager_hints: bool,
        take: Take,
    ) -> Result<Self, PortError> {
        let pointer = screens::pointer();
        let capture = Capture::start(&*kit.source, finder, pointer)?;
        let home = home_of(&capture, pointer);
        let places: Vec<_> = capture.screens().iter().map(|s| s.place).collect();
        let first = match places.get(home) {
            Some(place) => kit.source.grab(*place)?,
            None => return Err(PortError::BadPicture),
        };
        let (send, frozen) = channel();
        let others: Vec<_> = places
            .into_iter()
            .enumerate()
            .filter(|(i, _)| *i != home)
            .collect();
        let waiting = others.len();
        for (index, place) in others {
            let (source, send): (_, Sender<Frozen>) = (kit.source.clone(), send.clone());
            let freeze = move || {
                // Nobody listens any more if the capture was cancelled in the meantime.
                let _ = send.send((index, source.grab(place)));
                waker.wake();
            };
            // Without a thread it takes longer, and that is all.
            if thread::Builder::new().spawn(freeze.clone()).is_err() {
                freeze();
            }
        }
        let mut overlay = Overlay::new(kit, capture, eager_hints, take);
        overlay.add(home, first)?;
        if waiting == 0 {
            overlay.take_focus();
        }
        Ok(Self {
            overlay,
            frozen,
            waiting,
        })
    }

    /// Takes in what happened and moves everything on.
    pub fn turn(&mut self, now: Instant) -> Result<(Option<OverlayEvent>, Next), PortError> {
        self.take_frozen();
        if let Some(event) = self.overlay.events() {
            return Ok((Some(event), Next::Frame));
        }
        Ok((None, self.overlay.tick(now)?))
    }

    fn take_frozen(&mut self) {
        while let Ok((index, picture)) = self.frozen.try_recv() {
            self.waiting = self.waiting.saturating_sub(1);
            // A screen that would not freeze stays as it is. If the choice reaches it, it is
            // taken then.
            if let Ok(picture) = picture
                && self.overlay.is_choosing()
            {
                let _ = self.overlay.add(index, picture);
            }
            if self.waiting == 0 && self.overlay.is_choosing() {
                self.overlay.take_focus();
            }
        }
    }
}

fn home_of(capture: &Capture, pointer: PxPoint) -> usize {
    capture
        .screens()
        .iter()
        .position(|s| s.place.contains(pointer))
        .unwrap_or(0)
}

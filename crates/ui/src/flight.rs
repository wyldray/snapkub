//! The cut piece on its way to the card, so people see where it went.

use std::{rc::Rc, time::Instant};

use application::ports::PortError;
use domain::{
    geometry::{PxRect, PxSize},
    motion,
    picture::Picture,
    scaling,
};
use platform::event_loop::Next;

use crate::layer::{Deaf, Layer, Nature};

/// Larger pieces fly at this size, stretched. They shrink so fast that nobody can tell, and every
/// step of the way is cheaper.
const LARGEST: PxSize = PxSize::new(960, 540);

pub struct Flight {
    layer: Layer,
    piece: Picture,
    from: PxRect,
    to: PxRect,
    since: Instant,
}

impl Flight {
    pub fn start(picture: &Picture, from: PxRect, to: PxRect) -> Result<Self, PortError> {
        let nature = Nature {
            on_top: true,
            quiet: true,
            ghost: true,
            ..Nature::default()
        };
        let flight = Self {
            layer: Layer::new(from, nature, None, Rc::new(Deaf))?,
            piece: scaling::scaled(picture, scaling::fit(picture.size(), LARGEST))?,
            from,
            to,
            since: Instant::now(),
        };
        flight.show(0.0)?;
        flight.layer.reveal();
        Ok(flight)
    }

    /// `None` once the piece has landed.
    pub fn tick(&self, now: Instant) -> Option<Next> {
        let elapsed = now.saturating_duration_since(self.since);
        if motion::FLIGHT.is_over(elapsed, false) {
            return None;
        }
        self.show(motion::FLIGHT.progress(elapsed, false)).ok()?;
        Some(Next::Frame)
    }

    fn show(&self, share: f32) -> Result<(), PortError> {
        let place = self.from.toward(self.to, share);
        self.layer
            .show_pixels(self.piece.argb(), self.piece.size(), place, 1.0)
    }
}

//! The on/off switch, and how its knob slides.

use std::time::Instant;

use domain::{
    geometry::DipRect,
    motion::{self, mix},
};

use crate::{
    painter::Painter,
    theme::{Colour, DARK_INK, SNAP, Theme, WHITE},
};

/// Free space between the knob and the edge of its track.
const RIM: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Switch {
    is_on: bool,
    /// Since when the knob is on its way.
    turned: Option<Instant>,
    /// Where the knob is, 0 to 1.
    knob: f32,
}

impl Switch {
    pub fn new(is_on: bool) -> Self {
        Self {
            is_on,
            turned: None,
            knob: if is_on { 1.0 } else { 0.0 },
        }
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    pub fn turn(&mut self, on: bool) {
        if on != self.is_on {
            self.is_on = on;
            self.turned = Some(Instant::now());
        }
    }

    /// Moves the knob on. Answers whether it moved.
    pub fn step(&mut self, now: Instant, calm: bool) -> bool {
        let Some(since) = self.turned else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        let t = motion::SWITCH.progress(elapsed, calm);
        self.knob = if self.is_on { t } else { 1.0 - t };
        if motion::SWITCH.is_over(elapsed, calm) {
            self.turned = None;
        }
        true
    }

    pub fn paint(&self, track: DipRect, p: &Painter, theme: &Theme) {
        let off = theme.ink.alpha(0.3);
        let blend = |a: f32, b: f32| mix(a, b, self.knob.clamp(0.0, 1.0));
        let colour = Colour {
            r: blend(off.r, SNAP.r),
            g: blend(off.g, SNAP.g),
            b: blend(off.b, SNAP.b),
            a: blend(off.a, 1.0),
        };
        p.fill(track, track.h / 2.0, colour);
        let (w, h) = (track.w - track.h + 4.0, track.h - 2.0 * RIM);
        let way = track.w - 2.0 * RIM - w;
        let knob = DipRect::new(track.x + RIM + way * self.knob, track.y + RIM, w, h);
        let shadow = DARK_INK.alpha(0.12);
        p.fill(knob.offset(0.0, 1.5).inset(-0.5), h / 2.0 + 0.5, shadow);
        p.fill(knob, h / 2.0, WHITE);
    }
}

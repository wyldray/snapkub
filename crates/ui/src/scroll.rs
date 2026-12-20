//! How far down a list is scrolled, and the bar next to it that shows this.

use std::time::Instant;

use domain::{
    geometry::DipRect,
    motion::{self, mix},
};

use crate::{painter::Painter, theme::Theme};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    from: f32,
    to: f32,
    at: f32,
    since: Option<Instant>,
}

impl Scroll {
    /// Where the list is right now.
    pub fn at(&self) -> f32 {
        self.at
    }

    /// Where it is going.
    pub fn to(&self) -> f32 {
        self.to
    }

    pub fn is_moving(&self) -> bool {
        self.since.is_some()
    }

    pub fn send(&mut self, to: f32) {
        if to != self.to {
            *self = Self {
                from: self.at,
                to,
                at: self.at,
                since: Some(Instant::now()),
            };
        }
    }

    /// Goes there at once.
    pub fn jump(&mut self, to: f32) {
        *self = Self {
            from: to,
            to,
            at: to,
            since: None,
        };
    }

    /// Answers whether it moved.
    pub fn step(&mut self, now: Instant, calm: bool) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        let t = motion::TILE_SLIDE.progress(elapsed, calm);
        self.at = mix(self.from, self.to, t);
        if motion::TILE_SLIDE.is_over(elapsed, calm) {
            (self.at, self.since) = (self.to, None);
        }
        true
    }

    /// How far down a list that is `all` high is scrolled. The bar is right next to `list`, the part of
    /// it that people see.
    pub fn paint_bar(&self, list: DipRect, all: f32, p: &Painter, theme: &Theme) {
        if all <= list.h {
            return;
        }
        let h = (list.h * list.h / all).max(24.0);
        let y = list.y + (list.h - h) * self.at / (all - list.h);
        let bar = DipRect::new(list.right() + 6.0, y, 4.0, h);
        p.fill(bar, 2.0, theme.ink.alpha(0.3));
    }
}

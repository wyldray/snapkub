//! How far down a list is scrolled, and the bar next to it that shows this and can be dragged.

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
        if let Some(bar) = self.bar(list, all) {
            p.fill(bar, 2.0, theme.ink.alpha(0.3));
        }
    }

    /// Where the bar is. Nothing, if all of the list is in sight.
    pub fn bar(&self, list: DipRect, all: f32) -> Option<DipRect> {
        let most = all - list.h;
        (most > 0.0).then(|| {
            let h = bar_height(list, all);
            let y = list.y + (list.h - h) * self.at / most;
            DipRect::new(list.right() + BAR_AWAY, y, BAR, h)
        })
    }
}

/// Between a list and its bar.
pub const BAR_AWAY: f32 = 6.0;
/// How wide the bar is.
pub const BAR: f32 = 4.0;
/// However long the list is, there is something to take hold of.
const LEAST_BAR: f32 = 24.0;

fn bar_height(list: DipRect, all: f32) -> f32 {
    (list.h * list.h / all).max(LEAST_BAR)
}

/// How far down the list is when its bar begins at `y`.
pub fn at_bar(list: DipRect, all: f32, y: f32) -> f32 {
    let way = (list.h - bar_height(list, all)).max(1.0);
    ((y - list.y) / way).clamp(0.0, 1.0) * (all - list.h).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_tells_where_the_list_is_and_the_list_goes_where_the_bar_is_put() {
        let list = DipRect::new(10.0, 50.0, 200.0, 400.0);
        for all in [500.0, 1600.0, 90_000.0] {
            let most = all - list.h;
            for share in [0.0, 0.3, 1.0] {
                let mut scroll = Scroll::default();
                scroll.jump(share * most);
                let bar = scroll.bar(list, all).unwrap();
                assert!(bar.x > list.right() && bar.h >= LEAST_BAR);
                assert!(bar.y >= list.y && bar.bottom() <= list.bottom() + 0.01);
                assert!((at_bar(list, all, bar.y) - scroll.at()).abs() < 0.1);
            }
            assert_eq!(at_bar(list, all, -900.0), 0.0);
            assert_eq!(at_bar(list, all, 900.0), most);
        }
        assert_eq!(Scroll::default().bar(list, list.h), None);
    }
}

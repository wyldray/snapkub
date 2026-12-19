//! Every animation in the app: how long, and along which curve. The design's motion table, as code.

use std::time::Duration;

/// A CSS-style cubic bezier from (0,0) to (1,1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Easing {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub ms: u64,
    pub easing: Easing,
}

impl Easing {
    pub const LINEAR: Self = Self::new(0.0, 0.0, 1.0, 1.0);
    /// Quick start, soft end. For things that arrive.
    pub const OUT: Self = Self::new(0.2, 0.8, 0.2, 1.0);
    /// Slow start, quick end. For things that leave.
    pub const IN: Self = Self::new(0.4, 0.0, 1.0, 1.0);
    /// Strong start, soft landing. For the picture on its way to the card.
    pub const FLY: Self = Self::new(0.3, 0.0, 0.1, 1.0);
    /// Goes a touch too far and settles. For a cut.
    pub const SNUG: Self = Self::new(0.3, 1.5, 0.5, 1.0);

    const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    /// Progress of the value at a share of the time, both 0 to 1.
    pub fn at(self, time: f32) -> f32 {
        if time <= 0.0 {
            return 0.0;
        }
        if time >= 1.0 {
            return 1.0;
        }
        // The curve's x never turns back, so halving always finds the spot.
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..18 {
            let mid = (low + high) / 2.0;
            if Self::axis(mid, self.x1, self.x2) < time {
                low = mid;
            } else {
                high = mid;
            }
        }
        Self::axis((low + high) / 2.0, self.y1, self.y2)
    }

    fn axis(t: f32, a: f32, b: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    }
}

impl Motion {
    const fn new(ms: u64, easing: Easing) -> Self {
        Self { ms, easing }
    }

    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.ms)
    }

    /// Progress after `elapsed`. With `calm` everything is already where it belongs.
    pub fn progress(self, elapsed: Duration, calm: bool) -> f32 {
        if calm {
            return 1.0;
        }
        self.easing
            .at(elapsed.as_secs_f32() / self.duration().as_secs_f32())
    }

    pub fn is_over(self, elapsed: Duration, calm: bool) -> bool {
        calm || elapsed >= self.duration()
    }
}

pub fn mix(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

pub const OVERLAY_OPEN: Motion = Motion::new(120, Easing::OUT);
pub const FRAME_HOP: Motion = Motion::new(140, Easing::OUT);
pub const DASH_LOOP: Motion = Motion::new(900, Easing::LINEAR);
pub const DASH_FRAME: Duration = Duration::from_millis(33);
pub const SNIP: Motion = Motion::new(160, Easing::SNUG);
pub const SNIP_FROM_SCALE: f32 = 1.035;
pub const GLASS_IN: Motion = Motion::new(260, Easing::SNUG);
pub const GLASS_IN_FADE: Motion = Motion::new(120, Easing::OUT);
pub const GLASS_IN_FROM_SCALE: f32 = 0.92;
pub const GLASS_OUT: Motion = Motion::new(140, Easing::IN);
pub const GLASS_OUT_TO_SCALE: f32 = 0.96;
pub const PRESS: Motion = Motion::new(120, Easing::OUT);
pub const PRESS_SCALE: f32 = 0.94;
pub const SWITCH: Motion = Motion::new(220, Easing::SNUG);
pub const TIP_FADE: Motion = Motion::new(120, Easing::OUT);

#[cfg(test)]
mod tests {
    use super::*;

    /// Progress at 10%, 25%, 50% and 75% of the time, as Chromium computes it for the same curves.
    #[test]
    fn curves_match_the_browser() {
        let expected = [
            (Easing::OUT, [0.3967, 0.7673, 0.9461, 0.9911]),
            (Easing::IN, [0.0184, 0.0986, 0.3248, 0.6301]),
            (Easing::FLY, [0.0521, 0.4336, 0.8385, 0.969]),
            (Easing::SNUG, [0.4414, 0.8702, 1.0794, 1.0357]),
        ];
        for (easing, values) in expected {
            for (time, value) in [0.1, 0.25, 0.5, 0.75].into_iter().zip(values) {
                let got = easing.at(time);
                assert!((got - value).abs() < 0.001, "{easing:?} at {time}: {got}");
            }
        }
    }

    #[test]
    fn every_curve_starts_and_ends_exactly() {
        for e in [Easing::OUT, Easing::IN, Easing::FLY, Easing::SNUG] {
            assert_eq!((e.at(0.0), e.at(1.0)), (0.0, 1.0));
            assert_eq!((e.at(-1.0), e.at(2.0)), (0.0, 1.0));
        }
    }

    #[test]
    fn snug_goes_past_the_target_once() {
        let peak = (1..100)
            .map(|i| Easing::SNUG.at(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.12, "{peak}");
    }

    #[test]
    fn calm_skips_to_the_end() {
        assert_eq!(GLASS_IN.progress(Duration::ZERO, true), 1.0);
        assert!(GLASS_IN.is_over(Duration::ZERO, true));
        assert!(!GLASS_IN.is_over(Duration::from_millis(259), false));
    }
}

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
    /// Soft at both ends. For things that go back and forth.
    pub const IN_OUT: Self = Self::new(0.42, 0.0, 0.58, 1.0);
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

/// How a window comes up: it waits, then grows to its size while it fades in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub wait: Duration,
    pub size: Motion,
    pub from_scale: f32,
    pub fade: Motion,
}

/// How a window goes: it shrinks, sinks and fades at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Farewell {
    pub motion: Motion,
    pub to_scale: f32,
    /// In design units.
    pub sink: f32,
}

impl Arrival {
    /// Scale and opacity after `elapsed`, or `None` once the window is there.
    pub fn at(self, elapsed: Duration, calm: bool) -> Option<(f32, f32)> {
        if calm {
            return None;
        }
        let Some(elapsed) = elapsed.checked_sub(self.wait) else {
            return Some((self.from_scale, 0.0));
        };
        let over = self.size.is_over(elapsed, false) && self.fade.is_over(elapsed, false);
        (!over).then(|| {
            let size = self.size.progress(elapsed, false);
            let fade = self.fade.progress(elapsed, false);
            (mix(self.from_scale, 1.0, size), fade)
        })
    }
}

impl Farewell {
    /// Scale, opacity and how far down after `elapsed`, or `None` once the window is gone.
    pub fn at(self, elapsed: Duration, calm: bool) -> Option<(f32, f32, f32)> {
        if self.motion.is_over(elapsed, calm) {
            return None;
        }
        let p = self.motion.progress(elapsed, calm);
        Some((mix(1.0, self.to_scale, p), 1.0 - p, self.sink * p))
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
/// The frozen screen gives way to the real one, after the cut.
pub const OVERLAY_CLOSE: Motion = Motion::new(200, Easing::OUT);
/// The cut piece on its way to the card.
pub const FLIGHT: Motion = Motion::new(320, Easing::FLY);
pub const GLASS_ARRIVES: Arrival = Arrival {
    wait: Duration::ZERO,
    size: Motion::new(260, Easing::SNUG),
    from_scale: 0.92,
    fade: Motion::new(120, Easing::OUT),
};
pub const GLASS_LEAVES: Farewell = Farewell {
    motion: Motion::new(140, Easing::IN),
    to_scale: 0.96,
    sink: 0.0,
};
/// The card is there just before the piece lands on it.
pub const CARD_ARRIVES: Arrival = Arrival {
    wait: Duration::from_millis(210),
    ..GLASS_ARRIVES
};
pub const CARD_LEAVES: Farewell = Farewell {
    motion: Motion::new(160, Easing::IN),
    sink: 12.0,
    ..GLASS_LEAVES
};
pub const PIN_ARRIVES: Arrival = Arrival {
    size: Motion::new(220, Easing::SNUG),
    from_scale: 1.06,
    ..GLASS_ARRIVES
};
pub const PIN_LEAVES: Farewell = Farewell {
    motion: Motion::new(120, Easing::IN),
    ..GLASS_LEAVES
};
/// The buttons on a pin only fade.
pub const STRIP_ARRIVES: Arrival = Arrival {
    from_scale: 1.0,
    size: Motion::new(140, Easing::OUT),
    fade: Motion::new(140, Easing::OUT),
    ..GLASS_ARRIVES
};
pub const STRIP_LEAVES: Farewell = Farewell {
    motion: Motion::new(140, Easing::OUT),
    to_scale: 1.0,
    sink: 0.0,
};
/// The editor grows out of what people clicked. Its size at the start depends on that.
pub const EDITOR_ARRIVES: Arrival = Arrival {
    size: Motion::new(260, Easing::FLY),
    ..GLASS_ARRIVES
};
/// The picture after it was cropped.
pub const CROPPED: Motion = Motion::new(160, Easing::SNUG);
pub const CROPPED_FROM_SCALE: f32 = 1.035;
/// The picture when it gets a backdrop or loses it.
pub const BACKDROP: Motion = Motion::new(180, Easing::SNUG);
pub const BACKDROP_FROM_SCALE: f32 = 0.97;
/// The marks after a step back or forward.
pub const STEP_BACK: Motion = Motion::new(90, Easing::OUT);
pub const STEP_BACK_FROM: f32 = 0.5;
/// How long a button says that it worked.
pub const DONE_STAYS: Duration = Duration::from_millis(1400);
/// The caret is there this long, and gone as long.
pub const CARET: Duration = Duration::from_millis(530);
/// The tick after saving.
pub const TICK: Motion = Motion::new(160, Easing::SNUG);
pub const TICK_FROM_SCALE: f32 = 0.5;
/// How long the card stays when nobody touches it.
pub const CARD_STAYS: Duration = Duration::from_secs(6);
/// How long it stays after saving, so people see that it worked.
pub const CARD_STAYS_SAVED: Duration = Duration::from_secs(1);
pub const PRESS: Motion = Motion::new(120, Easing::OUT);
pub const PRESS_SCALE: f32 = 0.94;
pub const SWITCH: Motion = Motion::new(220, Easing::SNUG);
/// A picture of the set on its way to another place, and the board scrolling.
pub const TILE_SLIDE: Motion = Motion::new(140, Easing::OUT);
/// How much larger a picture is while people carry it.
pub const TILE_LIFT: f32 = 1.04;
/// How long a picture that was taken out can come back.
pub const UNDO_STAYS: Duration = Duration::from_secs(6);
pub const TIP_FADE: Motion = Motion::new(120, Easing::OUT);
/// The line that passes over a picture while its text is read: one way. It goes back and forth.
pub const SCAN: Motion = Motion::new(700, Easing::IN_OUT);
/// A line of text that was found, from a little below its place.
pub const LINE_ARRIVES: Motion = Motion::new(120, Easing::OUT);
/// In design units.
pub const LINE_RISES: f32 = 6.0;
/// How long each line waits after the one above it.
pub const LINES_APART: Duration = Duration::from_millis(25);
/// All lines are there after this, however many there are.
pub const LINES_ARRIVE: Duration = Duration::from_millis(300);

#[cfg(test)]
mod tests {
    use super::*;

    /// Progress at 10%, 25%, 50% and 75% of the time, as Chromium computes it for the same curves.
    #[test]
    fn curves_match_the_browser() {
        let expected = [
            (Easing::OUT, [0.3967, 0.7673, 0.9461, 0.9911]),
            (Easing::IN, [0.0184, 0.0986, 0.3248, 0.6301]),
            (Easing::IN_OUT, [0.0197, 0.1292, 0.5, 0.8708]),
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
        for e in [
            Easing::OUT,
            Easing::IN,
            Easing::IN_OUT,
            Easing::FLY,
            Easing::SNUG,
        ] {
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
        assert_eq!(FLIGHT.progress(Duration::ZERO, true), 1.0);
        assert!(FLIGHT.is_over(Duration::ZERO, true));
        assert!(!FLIGHT.is_over(Duration::from_millis(319), false));
        assert_eq!(CARD_ARRIVES.at(Duration::ZERO, true), None);
        assert_eq!(CARD_LEAVES.at(Duration::ZERO, true), None);
    }

    #[test]
    fn a_card_waits_out_of_sight_and_sinks_away() {
        let ms = Duration::from_millis;
        assert_eq!(CARD_ARRIVES.at(ms(209), false), Some((0.92, 0.0)));
        let (size, seen) = CARD_ARRIVES.at(ms(340), false).unwrap();
        assert!(size > 1.0 && seen == 1.0);
        assert_eq!(CARD_ARRIVES.at(ms(470), false), None);
        assert_eq!(CARD_LEAVES.at(ms(0), false), Some((1.0, 1.0, 0.0)));
        let (size, seen, down) = CARD_LEAVES.at(ms(159), false).unwrap();
        assert!(size < 0.961 && seen < 0.02 && down > 11.7);
        assert_eq!(CARD_LEAVES.at(ms(160), false), None);
    }
}

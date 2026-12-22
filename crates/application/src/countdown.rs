//! The wait before a capture that people asked to start a little later.

use std::time::{Duration, Instant};

use domain::settings::Delay;

/// A computer that slept through the end comes back to something else. Nobody waits for the picture then.
const TOO_LATE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Countdown {
    until: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// So many seconds are left, and this long until that changes.
    Left(u8, Duration),
    Over,
    /// It should have ended long ago.
    Missed,
}

impl Countdown {
    pub fn new(delay: Delay, now: Instant) -> Self {
        Self {
            until: now + delay.duration(),
        }
    }

    pub fn at(self, now: Instant) -> Count {
        let left = self.until.saturating_duration_since(now);
        if left.is_zero() {
            let late = now.saturating_duration_since(self.until);
            return if late > TOO_LATE {
                Count::Missed
            } else {
                Count::Over
            };
        }
        // Three stands there for a whole second, and so does one.
        let shown = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        let until_next = left - Duration::from_secs(shown - 1);
        Count::Left(u8::try_from(shown).unwrap_or(u8::MAX), until_next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_stands_there_for_a_second() {
        let start = Instant::now();
        let countdown = Countdown::new(Delay::Three, start);
        let mut now = start;
        for number in [3, 2, 1] {
            let whole = Count::Left(number, Duration::from_secs(1));
            assert_eq!(countdown.at(now), whole);
            now += Duration::from_millis(400);
            let same = Count::Left(number, Duration::from_millis(600));
            assert_eq!(countdown.at(now), same);
            now += Duration::from_millis(600);
        }
        assert_eq!(countdown.at(now), Count::Over);
        assert_eq!(countdown.at(now + Duration::from_secs(1)), Count::Over);
    }

    #[test]
    fn a_sliver_of_a_second_is_still_one() {
        let start = Instant::now();
        let countdown = Countdown::new(Delay::Ten, start);
        let now = start + Duration::from_micros(9_999_500);
        assert_eq!(
            countdown.at(now),
            Count::Left(1, Duration::from_micros(500))
        );
    }

    #[test]
    fn a_computer_that_slept_through_it_takes_nothing() {
        let start = Instant::now();
        let countdown = Countdown::new(Delay::Five, start);
        assert_eq!(countdown.at(start + Duration::from_secs(60)), Count::Missed);
    }
}

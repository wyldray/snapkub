//! Puts the sound of the computer and of the microphone onto one line of time.
//!
//! Every device counts with a clock of its own, and the computer's sound stops coming when nothing
//! plays. So the place of each piece is worked out from the time it was heard at, by the same clock
//! that the pictures go by, and whatever is missing is silence. Sound and picture cannot drift apart.

use std::collections::VecDeque;

use super::writer::SECOND;

pub(super) const SAMPLES_PER_SECOND: u32 = 48_000;
pub(super) const CHANNELS: usize = 2;

const RATE: i64 = SAMPLES_PER_SECOND as i64;
/// A piece that is further off than this is put where it belongs, even if that can be heard. In
/// moments: a moment is one sample of every channel.
const FAR: i64 = RATE / 25;
/// Up to here nothing needs to be done.
const NEAR: f32 = 48.0;
/// To catch up, one moment in this many is added or left out. That is far too little to be heard.
const ONE_IN: usize = 480;
/// How much each new piece counts in the average of how far a device is off. The times that devices
/// report jump around a little.
const WEIGHT: f32 = 0.02;
/// More than this never waits. It takes 750 KB for each device.
const MOST_WAITING: i64 = 2 * RATE;

type Moment = [f32; CHANNELS];

/// A piece of sound from one device.
pub(super) struct Piece<'a> {
    /// When its first moment was heard. `None` when the device does not know.
    pub(super) at: Option<i64>,
    pub(super) sound: Heard<'a>,
    /// Something between the last piece and this one got lost.
    pub(super) follows_gap: bool,
}

pub(super) enum Heard<'a> {
    /// This many moments of silence.
    Nothing(usize),
    /// Left and right in turn, from -1 to 1.
    Sound(&'a [f32]),
}

pub(super) struct Mixer {
    start: i64,
    /// How many moments have been given out.
    done: i64,
    lines: Vec<Line>,
}

/// What one device has to say from `done` on.
#[derive(Default)]
struct Line {
    waiting: VecDeque<Moment>,
    /// The next piece follows the last one without a break.
    is_running: bool,
    /// By how many moments the pieces come too late, on average.
    late: f32,
}

/// The number of whole moments in this much time.
fn moments(time: i64) -> i64 {
    // An hour is 36 thousand million steps, so this stays far from the largest number.
    time.saturating_mul(RATE / 1000).div_euclid(SECOND / 1000)
}

impl Mixer {
    pub(super) fn new(start: i64, devices: usize) -> Self {
        Self {
            start,
            done: 0,
            lines: (0..devices).map(|_| Line::default()).collect(),
        }
    }

    pub(super) fn add(&mut self, device: usize, piece: &Piece) {
        let at = piece.at.map(|at| moments(at.saturating_sub(self.start)));
        if let Some(line) = self.lines.get_mut(device) {
            line.add(at.map(|at| at.saturating_sub(self.done)), piece);
        }
    }

    /// Everything up to `until`, as far as it has not been given out yet: the time it begins at, and the
    /// sound in `out`.
    pub(super) fn give(&mut self, until: i64, most: usize, out: &mut Vec<i16>) -> i64 {
        let at = self.done * (SECOND / 1000) / (RATE / 1000);
        let end = moments(until.saturating_sub(self.start));
        let count = usize::try_from(end - self.done).unwrap_or(0).min(most);
        out.clear();
        out.resize(count * CHANNELS, 0);
        for moment in out.chunks_exact_mut(CHANNELS) {
            let mut sum = Moment::default();
            for line in &mut self.lines {
                match line.waiting.pop_front() {
                    Some(heard) => sum.iter_mut().zip(heard).for_each(|(sum, v)| *sum += v),
                    None => line.is_running = false,
                }
            }
            for (out, sum) in moment.iter_mut().zip(sum) {
                *out = sample(sum);
            }
        }
        self.done += count as i64;
        at
    }
}

/// Louder than the loudest stays the loudest. What is no number at all is silence.
fn sample(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}

impl Line {
    /// `at` counts from the first moment that has not been given out.
    fn add(&mut self, at: Option<i64>, piece: &Piece) {
        let count = match piece.sound {
            Heard::Nothing(count) => count,
            Heard::Sound(sound) => sound.len() / CHANNELS,
        };
        let next = self.waiting.len() as i64;
        let late = at.map_or(0, |at| at - next);
        let mut skipped = 0;
        let mut length = count;
        if !self.is_running || piece.follows_gap || late.abs() > FAR {
            self.late = 0.0;
            if late > MOST_WAITING {
                // Such a time cannot be right.
                return;
            }
            if late >= 0 {
                let silence = late.min(MOST_WAITING - next).max(0) as usize;
                self.waiting.extend((0..silence).map(|_| Moment::default()));
            } else {
                // This part has been given out already.
                skipped = usize::try_from(-late).unwrap_or(usize::MAX);
            }
        } else {
            self.late += (late as f32 - self.late) * WEIGHT;
            let step = count.div_ceil(ONE_IN);
            if self.late > NEAR {
                length += step;
                self.late -= step as f32;
            } else if self.late < -NEAR && count > step {
                length -= step;
                self.late += step as f32;
            }
        }
        if skipped >= count {
            return;
        }
        self.is_running = true;
        let room = usize::try_from(MOST_WAITING - self.waiting.len() as i64).unwrap_or(0);
        let places = (skipped..length).take(room);
        match piece.sound {
            Heard::Nothing(_) => self.waiting.extend(places.map(|_| Moment::default())),
            Heard::Sound(sound) if length == count => {
                let sound = sound.chunks_exact(CHANNELS).skip(skipped).take(room);
                self.waiting.extend(sound.map(|m| moment(Some(m))));
            }
            Heard::Sound(sound) => self
                .waiting
                .extend(places.map(|i| stretched(sound, count, i, length))),
        }
    }
}

fn moment(sound: Option<&[f32]>) -> Moment {
    match sound {
        Some(&[left, right]) => [left, right],
        _ => Moment::default(),
    }
}

/// Moment `i` when `count` of them are spread over `length`.
fn stretched(sound: &[f32], count: usize, i: usize, length: usize) -> Moment {
    let place = i as f32 * count.saturating_sub(1) as f32 / length.saturating_sub(1).max(1) as f32;
    let (before, share) = (place as usize, place.fract());
    let at = |i: usize| moment(sound.get(i * CHANNELS..(i + 1) * CHANNELS));
    let (a, b) = (at(before), at((before + 1).min(count.saturating_sub(1))));
    let [left, right] = [(a[0], b[0]), (a[1], b[1])].map(|(a, b)| a + (b - a) * share);
    [left, right]
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 77 * SECOND;

    fn heard(at: i64, sound: &[f32]) -> Piece<'_> {
        Piece {
            at: Some(at),
            sound: Heard::Sound(sound),
            follows_gap: false,
        }
    }

    fn time(moments: i64) -> i64 {
        START + moments * SECOND / RATE
    }

    /// The left side of everything up to this moment.
    fn given(mixer: &mut Mixer, until: i64) -> Vec<i16> {
        let mut out = Vec::new();
        mixer.give(time(until) + 1, usize::MAX, &mut out);
        out.chunks(2).map(|m| m[0]).collect()
    }

    #[test]
    fn what_nobody_said_is_silence() {
        let mut mixer = Mixer::new(START, 2);
        assert_eq!(given(&mut mixer, 480), [0; 480]);
        let mut out = Vec::new();
        assert_eq!(mixer.give(time(960) + 1, 100, &mut out), SECOND / 100);
        assert_eq!(out.len(), 200);
        // Time does not go back.
        mixer.give(time(10), usize::MAX, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn a_piece_lands_where_it_was_heard() {
        let mut mixer = Mixer::new(START, 1);
        mixer.add(0, &heard(time(100) + 1, &[1.0; 20]));
        let out = given(&mut mixer, 200);
        assert_eq!(out[..100], [0; 100]);
        assert_eq!(out[100..110], [i16::MAX; 10]);
        assert_eq!(out[110..], [0; 90]);
        // Half of this one comes too late.
        mixer.add(0, &heard(time(195) + 1, &[1.0; 20]));
        assert_eq!(given(&mut mixer, 210), [[i16::MAX; 5], [0; 5]].concat());
        // And all of this one.
        mixer.add(0, &heard(time(100), &[1.0; 20]));
        assert_eq!(given(&mut mixer, 220), [0; 10]);
    }

    #[test]
    fn loud_sounds_together_do_not_turn_over() {
        let mut mixer = Mixer::new(START, 2);
        let both = [0.9, -0.9, 0.25, f32::NAN, f32::INFINITY, -1e30];
        mixer.add(0, &heard(START, &both));
        mixer.add(1, &heard(START, &both));
        let mut out = Vec::new();
        mixer.give(time(3) + 1, usize::MAX, &mut out);
        let most = i16::MAX;
        assert_eq!(out, [most, -most, most / 2, 0, most, -most]);
    }

    #[test]
    fn a_device_that_counts_slowly_or_fast_stays_in_step() {
        // Crystals are off by at most a few hundred in a million.
        for off in [-300, 0, 300] {
            let mut mixer = Mixer::new(START, 1);
            let true_rate = 48_000.0 * (1.0 + f64::from(off) / 1e6);
            let mut worst = 0;
            let mut out = Vec::new();
            // Five minutes in pieces of ten milliseconds, with a mark in every hundredth. Without help it
            // would be off by 90 milliseconds at the end.
            for i in 0..30_000_i64 {
                let at = START + (i as f64 * 480.0 / true_rate * SECOND as f64) as i64;
                let jitter = (i * 7919 % 13 - 6) * 1000;
                let mut sound = [0.1; 960];
                if i % 100 == 50 {
                    sound[480] = 1.0;
                    sound[482] = 1.0;
                }
                mixer.add(0, &heard(at + jitter, &sound));
                let from = mixer.give(at - SECOND / 5, usize::MAX, &mut out);
                let mark = out.chunks(2).position(|m| m[0] > 20_000);
                if let Some(mark) = mark {
                    let heard_at = from + mark as i64 * SECOND / RATE;
                    let piece = (heard_at as f64 / SECOND as f64 * true_rate / 480.0) as i64;
                    let piece = piece / 100 * 100 + 50;
                    let right = (piece as f64 * 480.0 + 240.0) / true_rate * SECOND as f64;
                    worst = worst.max((heard_at - right as i64).abs());
                }
                // Nothing is ever missing in between.
                assert!(i < 100 || out.iter().all(|v| *v != 0), "piece {i}");
            }
            assert!(worst < SECOND / 200, "{off}: off by {worst}");
            assert!(worst > 0);
        }
    }

    #[test]
    fn times_that_cannot_be_right_do_no_harm() {
        let mut mixer = Mixer::new(START, 1);
        for at in [i64::MIN, i64::MAX, 0, time(48_000 * 3600)] {
            mixer.add(0, &heard(at, &[1.0; 20]));
        }
        assert_eq!(given(&mut mixer, 100), [0; 100]);
        let unknown = Piece {
            at: None,
            sound: Heard::Sound(&[1.0; 4]),
            follows_gap: false,
        };
        mixer.add(0, &unknown);
        mixer.add(5, &unknown);
        assert_eq!(given(&mut mixer, 103), [i16::MAX, i16::MAX, 0]);
        // Whoever says too much at once is cut off.
        let silence = Piece {
            at: None,
            sound: Heard::Nothing(usize::MAX),
            follows_gap: true,
        };
        mixer.add(0, &silence);
        assert_eq!(mixer.lines[0].waiting.len() as i64, MOST_WAITING);
        mixer.add(0, &heard(i64::MAX, &[]));
        mixer.add(0, &heard(i64::MAX, &[1.0]));
    }
}

//! The recording itself: takes a picture thirty times a second, puts the sound beside it, and knows when
//! to end. Where pictures, sound and time come from, and where they go, is up to others.

use std::time::Duration;

use domain::film::{FRAMES_PER_SECOND, trace_of};

use super::{
    Trouble, Why,
    mix::{CHANNELS, Mixer, SAMPLES_PER_SECOND},
    screen::{Look, Pictures},
    sound::Sound,
    writer::SECOND,
};

pub(super) const LONGEST: Duration = Duration::from_secs(60 * 60);
/// Some drives and players take no file beyond 4 GB. What comes at the very end has to fit as well.
pub(super) const LARGEST: u64 = 4_000_000_000 - 64 * 1024 * 1024;
/// Nothing begins with less room than this on the disk.
pub(super) const ROOM_TO_BEGIN: u64 = 1_000_000_000;
/// The rest belongs to Windows and to the person's own work.
pub(super) const ROOM_TO_LEAVE: u64 = 500_000_000;

const FRAMES: i64 = FRAMES_PER_SECOND as i64;
/// A picture that stays the same goes into the video this often, so that players can jump to it.
const STILL: i64 = FRAMES / 2;
/// Sound this old has arrived from every device.
const SOUND_WAITS: i64 = SECOND / 5;
/// At the end nobody waits for longer than this for the last of the sound.
const LAST_SOUND: i64 = SECOND / 20;
/// So long may Windows cover the screen with a question of its own.
const BLIND: i64 = 30 * SECOND;
/// And so long at the start, when there is nothing to keep yet.
const BLIND_AT_FIRST: i64 = 3 * SECOND;
/// The computer slept, or something held up the whole process. The clock went on.
const ASLEEP: i64 = 10 * SECOND;
/// The last turn may begin just before the hour is over.
pub(super) const LONGEST_LENGTH: Duration = Duration::from_secs(60 * 60 + 11);
/// The encoder or a device failed this many times in a row, for about a second.
const TIRED: u32 = FRAMES_PER_SECOND;
/// How many moments of sound go to the encoder at once.
const MOST_SOUND: usize = SAMPLES_PER_SECOND as usize / 4;

/// What the person wants by now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Order {
    GoOn,
    End(Why),
    GiveUp,
}

pub(super) trait Clock {
    /// In steps of 100 nanoseconds from any start, never back.
    fn now(&self) -> i64;
    fn wait_until(&self, time: i64);
}

/// Something went wrong with one picture or one piece of sound.
pub(super) struct Failed;

/// Where pictures and sound go.
pub(super) trait Film {
    /// Answers whether there was room for the picture.
    fn picture(&mut self, argb: &[u32], at: i64) -> Result<bool, Failed>;
    fn sound(&mut self, samples: &[i16], at: i64) -> Result<(), Failed>;
    fn bytes(&self) -> u64;
    /// The file can not be written any more.
    fn is_broken(&self) -> bool;
}

pub(super) struct Studio<'a> {
    pub(super) clock: &'a dyn Clock,
    pub(super) pictures: &'a mut dyn Pictures,
    /// They are closed the moment the recording is over, before the file is finished.
    pub(super) sounds: Vec<Box<dyn Sound>>,
    pub(super) film: &'a mut dyn Film,
    /// How many bytes still fit on the disk.
    pub(super) room: &'a dyn Fn() -> Option<u64>,
    pub(super) order: &'a dyn Fn() -> Order,
}

/// A recording that is over, and only has to be finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Taken {
    pub(super) length: Duration,
    pub(super) why: Why,
    pub(super) lost_sound: bool,
}

/// The time of a picture. They are numbered from the first one, which is at zero.
fn time_of(picture: i64) -> i64 {
    // Rounded up, so that `number_at` leads back to the same picture.
    (picture * SECOND + FRAMES - 1) / FRAMES
}

fn number_at(time: i64) -> i64 {
    time * FRAMES / SECOND
}

/// What is in the video so far.
#[derive(Default)]
struct Shown {
    last: Option<Frame>,
    failures: u32,
}

#[derive(Clone, Copy)]
struct Frame {
    number: i64,
    trace: u64,
}

impl Shown {
    fn show(&mut self, film: &mut dyn Film, argb: &[u32], number: i64) {
        let trace = trace_of(argb);
        if let Some(last) = self.last {
            let is_still = last.trace == trace && number < last.number + STILL;
            if is_still || number <= last.number {
                return;
            }
        }
        match film.picture(argb, time_of(number)) {
            Ok(true) => {
                self.failures = 0;
                self.last = Some(Frame { number, trace });
            }
            // Too much to do. The next picture shows the same or something newer.
            Ok(false) => {}
            Err(Failed) => self.failures += 1,
        }
    }
}

/// A device and how many times in a row it has not answered. One that is gone for good is closed.
struct Ear {
    device: Option<Box<dyn Sound>>,
    failures: u32,
}

struct Ears {
    list: Vec<Ear>,
    mixer: Mixer,
    ready: Vec<i16>,
}

impl Ears {
    fn listen(&mut self) {
        for (i, ear) in self.list.iter_mut().enumerate() {
            let Some(device) = &mut ear.device else {
                continue;
            };
            let mixer = &mut self.mixer;
            match device.listen(&mut |piece| mixer.add(i, piece)) {
                Ok(()) => ear.failures = 0,
                Err(_) => ear.failures += 1,
            }
            if ear.failures >= TIRED {
                ear.device = None;
            }
        }
    }

    /// Passes on all sound up to `until`. A piece that cannot be written leaves a gap and no more.
    fn pass_on(&mut self, film: &mut dyn Film, until: i64) {
        if self.list.is_empty() {
            return;
        }
        loop {
            let at = self.mixer.give(until, MOST_SOUND, &mut self.ready);
            if self.ready.is_empty() {
                return;
            }
            let _ = film.sound(&self.ready, at);
            if self.ready.len() < MOST_SOUND * CHANNELS {
                return;
            }
        }
    }

    fn lost_one(&self) -> bool {
        self.list.iter().any(|ear| ear.device.is_none())
    }
}

/// Records until something ends it. `Ok(None)` when the person does not want it any more. `has_begun` is
/// called as soon as there is a first picture.
pub(super) fn record(
    studio: Studio,
    has_begun: &mut dyn FnMut(),
) -> Result<Option<Taken>, Trouble> {
    let Studio {
        clock,
        pictures,
        sounds,
        film,
        room,
        order,
    } = studio;
    let start = clock.now();
    let ear = |sound| Ear {
        device: Some(sound),
        failures: 0,
    };
    let mut ears = Ears {
        mixer: Mixer::new(start, sounds.len()),
        list: sounds.into_iter().map(ear).collect(),
        ready: Vec::new(),
    };
    let mut shown = Shown::default();
    let mut has_told = false;
    let (mut seen_at, mut turn_at, mut room_at) = (0, 0, 0);
    let (end, why) = loop {
        let now = clock.now() - start;
        match order() {
            Order::GoOn => {}
            Order::GiveUp => return Ok(None),
            Order::End(why) if has_told => break (now, why),
            // Nobody has heard that it began, so nobody waits for it. The app or the screen is gone.
            Order::End(_) => return Ok(None),
        }
        if now - turn_at > ASLEEP {
            break (turn_at, Why::ScreenChanged);
        }
        turn_at = now;
        if now >= LONGEST.as_nanos() as i64 / 100 {
            break (now, Why::TooLong);
        }
        if film.bytes() >= LARGEST {
            break (now, Why::TooLarge);
        }
        if film.is_broken() {
            return Err(Trouble::CannotWrite);
        }
        if now >= room_at {
            room_at = now + SECOND;
            if room().is_some_and(|room| room < ROOM_TO_LEAVE) {
                break (now, Why::DiskFull);
            }
        }
        let number = number_at(now);
        match pictures.look() {
            Look::Seen => {
                seen_at = now;
                shown.show(film, pictures.argb(), number);
            }
            Look::Missed if now - seen_at > if has_told { BLIND } else { BLIND_AT_FIRST } => {
                break (now, Why::ScreenChanged);
            }
            Look::Missed => {}
            Look::Gone => break (now, Why::ScreenChanged),
        }
        if shown.failures >= TIRED {
            break (now, Why::Faltered);
        }
        if shown.last.is_some() && !has_told {
            has_told = true;
            has_begun();
        }
        ears.listen();
        ears.pass_on(film, now - SOUND_WAITS + start);
        // A turn that took too long leaves out the pictures that it missed.
        let after = number_at(clock.now() - start).max(number);
        clock.wait_until(start + time_of(after + 1));
    };
    if shown.last.is_none() {
        // Nothing was ever seen, so there is nothing to keep.
        return Err(match why {
            Why::ScreenChanged => Trouble::ScreenGone,
            Why::Faltered => Trouble::NoEncoder,
            _ => Trouble::Other,
        });
    }
    // The last picture stays until the end, and a player knows that only from one that is there.
    let last = number_at(end);
    let until = clock.now() + 2 * SECOND;
    while shown.last.is_some_and(|shown| shown.number < last) && clock.now() < until {
        match film.picture(pictures.argb(), time_of(last)) {
            Ok(false) => clock.wait_until(clock.now() + SECOND / 100),
            _ => break,
        }
    }
    let length = time_of(last + 1);
    if !ears.list.is_empty() {
        clock.wait_until(start + end + LAST_SOUND);
        ears.listen();
    }
    let lost_sound = ears.lost_one();
    ears.list.iter_mut().for_each(|ear| ear.device = None);
    ears.pass_on(film, start + length);
    Ok(Some(Taken {
        length: Duration::from_nanos(length.unsigned_abs() * 100),
        why,
        lost_sound,
    }))
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::*;
    use crate::recording::{
        mix::{Heard, Piece},
        sound::Deaf,
    };

    /// Time passes only when somebody waits.
    #[derive(Default)]
    struct Quick(Cell<i64>);

    impl Clock for Quick {
        fn now(&self) -> i64 {
            self.0.get()
        }

        fn wait_until(&self, time: i64) {
            self.0.set(self.0.get().max(time));
        }
    }

    struct Fake<'a> {
        clock: &'a Quick,
        look: Box<dyn Fn(i64) -> Look + 'a>,
        /// How often the picture changes.
        every: i64,
        argb: [u32; 4],
    }

    impl Pictures for Fake<'_> {
        fn look(&mut self) -> Look {
            let look = (self.look)(self.clock.now());
            if look == Look::Seen {
                self.argb = [(self.clock.now() / self.every) as u32; 4];
            }
            look
        }

        fn argb(&self) -> &[u32] {
            &self.argb
        }
    }

    #[derive(Default)]
    struct Paper {
        pictures: Vec<(i64, u32)>,
        sound: Vec<i16>,
        /// How many bytes each picture takes.
        weight: u64,
        /// Whether there is room, by how many pictures there are.
        fails: Option<fn(usize) -> Result<bool, Failed>>,
        tries: usize,
        is_broken: bool,
    }

    impl Film for Paper {
        fn picture(&mut self, argb: &[u32], at: i64) -> Result<bool, Failed> {
            self.tries += 1;
            if let Some(fails) = self.fails
                && !fails(self.tries)?
            {
                return Ok(false);
            }
            self.pictures.push((at, argb[0]));
            Ok(true)
        }

        fn sound(&mut self, samples: &[i16], at: i64) -> Result<(), Failed> {
            assert_eq!(at, self.sound.len() as i64 / 2 * SECOND / 48_000);
            self.sound.extend(samples);
            Ok(())
        }

        fn bytes(&self) -> u64 {
            self.pictures.len() as u64 * self.weight
        }

        fn is_broken(&self) -> bool {
            self.is_broken
        }
    }

    /// Hums until it leaves.
    struct Hum {
        clock: Rc<Quick>,
        given: i64,
        leaves: i64,
    }

    impl Sound for Hum {
        fn listen(&mut self, take: &mut dyn FnMut(&Piece)) -> Result<(), Deaf> {
            while self.given + SECOND / 100 <= self.clock.now() {
                if self.given >= self.leaves {
                    return Err(Deaf);
                }
                take(&Piece {
                    at: Some(self.given),
                    sound: Heard::Sound(&[0.5; 960]),
                    follows_gap: false,
                });
                self.given += SECOND / 100;
            }
            Ok(())
        }
    }

    struct Scene<'a> {
        clock: &'a Quick,
        look: Box<dyn Fn(i64) -> Look + 'a>,
        every: i64,
        room: Box<dyn Fn() -> Option<u64> + 'a>,
        /// When the person stops it.
        stops: i64,
        order: Order,
    }

    impl<'a> Scene<'a> {
        fn new(clock: &'a Quick) -> Self {
            Self {
                clock,
                look: Box::new(|_| Look::Seen),
                every: 1,
                room: Box::new(|| None),
                stops: i64::MAX,
                order: Order::End(Why::Stopped),
            }
        }

        fn shoot(self, film: &mut Paper, begun: &mut usize) -> Result<Option<Taken>, Trouble> {
            let clock = self.clock;
            let mut pictures = Fake {
                clock,
                look: self.look,
                every: self.every,
                argb: [0; 4],
            };
            let studio = Studio {
                clock,
                pictures: &mut pictures,
                sounds: Vec::new(),
                film,
                room: &*self.room,
                order: &|| {
                    if clock.now() < self.stops {
                        Order::GoOn
                    } else {
                        self.order
                    }
                },
            };
            record(studio, &mut || *begun += 1)
        }
    }

    fn seconds(count: i64) -> Duration {
        Duration::from_secs(count as u64)
    }

    #[test]
    fn a_picture_belongs_to_its_time_and_back() {
        for picture in 0..FRAMES * 3600 {
            assert_eq!(number_at(time_of(picture)), picture);
            assert_eq!(number_at(time_of(picture + 1) - 1), picture);
        }
    }

    #[test]
    fn thirty_pictures_a_second_until_somebody_stops() {
        let clock = Quick::default();
        let (mut film, mut begun) = (Paper::default(), 0);
        let mut scene = Scene::new(&clock);
        scene.stops = 2 * SECOND;
        let taken = scene.shoot(&mut film, &mut begun).unwrap().unwrap();
        assert_eq!((taken.why, begun), (Why::Stopped, 1));
        let times: Vec<i64> = film.pictures.iter().map(|(at, _)| *at).collect();
        assert_eq!(times, (0..=60).map(time_of).collect::<Vec<_>>());
        assert_eq!(taken.length.as_millis(), 2033);
    }

    #[test]
    fn a_picture_that_stays_the_same_is_kept_twice_a_second_and_at_the_end() {
        let clock = Quick::default();
        let mut film = Paper::default();
        let mut scene = Scene::new(&clock);
        scene.every = i64::MAX;
        scene.stops = 2 * SECOND + SECOND / 3;
        let taken = scene.shoot(&mut film, &mut 0).unwrap().unwrap();
        let numbers: Vec<i64> = film.pictures.iter().map(|(at, _)| number_at(*at)).collect();
        assert_eq!(numbers, [0, 15, 30, 45, 60, 70]);
        assert_eq!(taken.length.as_millis(), 2366);
    }

    #[test]
    fn a_picture_without_room_is_left_out_and_the_rest_keeps_its_time() {
        let clock = Quick::default();
        let mut film = Paper {
            fails: Some(|tries| Ok(!(11..=20).contains(&tries))),
            ..Paper::default()
        };
        let mut scene = Scene::new(&clock);
        scene.stops = SECOND;
        scene.shoot(&mut film, &mut 0).unwrap().unwrap();
        let numbers: Vec<i64> = film.pictures.iter().map(|(at, _)| number_at(*at)).collect();
        assert_eq!(numbers, (0..10).chain(20..=30).collect::<Vec<_>>());
        // The last one is there once more, for the end.
        let (_, others) = film.pictures.split_last().unwrap();
        assert!(others.iter().all(|(at, seen)| *at as u32 == *seen));
    }

    #[test]
    fn every_limit_ends_it_with_a_whole_file() {
        let clock = Quick::default();
        let mut film = Paper::default();
        let taken = Scene::new(&clock)
            .shoot(&mut film, &mut 0)
            .unwrap()
            .unwrap();
        assert_eq!(taken.why, Why::TooLong);
        assert!(taken.length >= LONGEST && taken.length < LONGEST + seconds(1));

        let mut film = Paper {
            weight: LARGEST / 100,
            ..Paper::default()
        };
        let clock = Quick::default();
        let taken = Scene::new(&clock)
            .shoot(&mut film, &mut 0)
            .unwrap()
            .unwrap();
        assert_eq!(taken.why, Why::TooLarge);
        assert!(film.bytes() < LARGEST + 3 * film.weight);

        let clock = Quick::default();
        let mut scene = Scene::new(&clock);
        let room = |now: i64| (ROOM_TO_LEAVE + 5).saturating_sub(now as u64 / SECOND as u64);
        scene.room = Box::new(|| Some(room(clock.now())));
        let taken = scene.shoot(&mut Paper::default(), &mut 0).unwrap().unwrap();
        assert_eq!(taken.why, Why::DiskFull);
        assert!(taken.length > seconds(5) && taken.length < seconds(8));
    }

    #[test]
    fn a_screen_that_goes_ends_it_and_a_question_of_windows_does_not() {
        let end = |look: fn(i64) -> Look| {
            let clock = Quick::default();
            let mut scene = Scene::new(&clock);
            scene.look = Box::new(look);
            scene.stops = 100 * SECOND;
            scene.shoot(&mut Paper::default(), &mut 0)
        };
        let taken = |result: Result<Option<Taken>, Trouble>| result.unwrap().unwrap();
        let gone = taken(end(|now| {
            if now < 2 * SECOND {
                Look::Seen
            } else {
                Look::Gone
            }
        }));
        assert_eq!(gone.why, Why::ScreenChanged);
        assert!(gone.length < seconds(3));
        let asked = taken(end(|now| {
            let covered = (2 * SECOND..20 * SECOND).contains(&now);
            if covered { Look::Missed } else { Look::Seen }
        }));
        assert_eq!(asked.why, Why::Stopped);
        let covered = taken(end(|now| {
            if now < 2 * SECOND {
                Look::Seen
            } else {
                Look::Missed
            }
        }));
        assert_eq!(covered.why, Why::ScreenChanged);
        assert!(covered.length < seconds(34));
        assert_eq!(end(|_| Look::Gone), Err(Trouble::ScreenGone));
        assert_eq!(end(|_| Look::Missed), Err(Trouble::ScreenGone));
    }

    #[test]
    fn a_computer_that_slept_does_not_make_the_video_longer() {
        let clock = Quick::default();
        let mut scene = Scene::new(&clock);
        scene.look = Box::new(|now| {
            if now >= 3 * SECOND {
                clock.wait_until(3600 * 5 * SECOND);
            }
            Look::Seen
        });
        let taken = scene.shoot(&mut Paper::default(), &mut 0).unwrap().unwrap();
        assert_eq!(taken.why, Why::ScreenChanged);
        assert!(taken.length <= seconds(4), "{:?}", taken.length);
    }

    #[test]
    fn a_failure_now_and_then_is_no_reason_to_end() {
        let clock = Quick::default();
        let mut film = Paper {
            fails: Some(|tries| {
                if tries % 3 == 0 {
                    Err(Failed)
                } else {
                    Ok(true)
                }
            }),
            ..Paper::default()
        };
        let mut scene = Scene::new(&clock);
        scene.stops = 10 * SECOND;
        let taken = scene.shoot(&mut film, &mut 0).unwrap().unwrap();
        assert_eq!(taken.why, Why::Stopped);

        let end = |fails, is_broken| {
            let clock = Quick::default();
            let mut film = Paper {
                fails: Some(fails),
                is_broken,
                ..Paper::default()
            };
            Scene::new(&clock).shoot(&mut film, &mut 0)
        };
        let faltered = end(
            |tries| if tries > 9 { Err(Failed) } else { Ok(true) },
            false,
        );
        assert_eq!(faltered.unwrap().unwrap().why, Why::Faltered);
        assert_eq!(end(|_| Err(Failed), false), Err(Trouble::NoEncoder));
        assert_eq!(end(|_| Ok(true), true), Err(Trouble::CannotWrite));
    }

    #[test]
    fn nothing_is_kept_when_people_give_up_or_when_it_ends_before_it_begins() {
        for (stops, order) in [(SECOND, Order::GiveUp), (0, Order::End(Why::Stopped))] {
            let clock = Quick::default();
            let mut scene = Scene::new(&clock);
            (scene.stops, scene.order) = (stops, order);
            assert_eq!(scene.shoot(&mut Paper::default(), &mut 0), Ok(None));
        }
    }

    #[test]
    fn sound_lasts_as_long_as_the_picture_and_a_lost_device_is_told() {
        let clock = Rc::new(Quick::default());
        let hum = |leaves| -> Box<dyn Sound> {
            Box::new(Hum {
                clock: clock.clone(),
                given: 0,
                leaves,
            })
        };
        let mut pictures = Fake {
            clock: &clock,
            look: Box::new(|_| Look::Seen),
            every: 1,
            argb: [0; 4],
        };
        let mut film = Paper::default();
        let mut told = 0;
        let studio = Studio {
            clock: &*clock,
            pictures: &mut pictures,
            sounds: vec![hum(i64::MAX), hum(2 * SECOND)],
            film: &mut film,
            room: &|| None,
            order: &|| {
                if clock.now() < 5 * SECOND {
                    Order::GoOn
                } else {
                    Order::End(Why::Stopped)
                }
            },
        };
        let taken = record(studio, &mut || told += 1).unwrap().unwrap();
        assert!(taken.lost_sound);
        assert_eq!(told, 1);
        let length = film.sound.len() as f64 / 96_000.0;
        assert!(
            (length - taken.length.as_secs_f64()).abs() < 0.001,
            "{length}"
        );
        // Both at first, then one alone.
        let at = |second: f64| film.sound[(second * 48_000.0) as usize * 2];
        assert_eq!((at(1.0), at(1.99)), (i16::MAX, i16::MAX));
        assert_eq!((at(2.1), at(4.9)), (i16::MAX / 2, i16::MAX / 2));
        assert!(!film.sound[..480_000].contains(&0));
    }
}

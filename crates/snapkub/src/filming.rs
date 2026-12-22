//! One video from the first click to the last, without the windows that show it.

use std::time::{Duration, Instant};

use application::{
    countdown::{Count, Countdown},
    ports::PortError,
};
use domain::{geometry::PxRect, settings::Delay};
use platform::{
    event_loop::Next,
    recording::{Ask, News, Recorded, Recording, Trouble},
};

/// People get ready for so long, and the panel gets out of their way.
const COUNT: Delay = Delay::Three;

/// Somebody records.
pub trait Film {
    /// What has happened since the last time.
    fn news(&mut self) -> Option<News>;
    /// Ends the video and keeps it.
    fn stop(&mut self);
    /// Ends the video and keeps nothing.
    fn give_up(&mut self);
}

impl Film for Recording {
    fn news(&mut self) -> Option<News> {
        self.news()
    }

    fn stop(&mut self) {
        self.stop();
    }

    fn give_up(&mut self) {
        self.give_up();
    }
}

/// Begins to record.
pub type Camera = Box<dyn Fn(Ask) -> Result<Box<dyn Film>, PortError>>;

pub enum State {
    /// Nothing is recorded yet, and this is why the last try did not work.
    Ready(Option<Trouble>),
    /// So many seconds are left.
    Counting(Countdown, u8),
    Starting(Box<dyn Film>),
    Rolling(Box<dyn Film>, Instant),
    Saving(Box<dyn Film>),
    GivingUp(Box<dyn Film>),
    Done(Recorded),
    /// People do not want a video.
    Over,
}

pub struct Filming {
    camera: Camera,
    /// What to record, and with which sound.
    pub ask: Ask,
    state: State,
}

impl Filming {
    pub fn new(camera: Camera, ask: Ask) -> Self {
        Self {
            camera,
            ask,
            state: State::Ready(None),
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    /// People have begun, and the video is not there yet.
    pub fn is_busy(&self) -> bool {
        !matches!(self.state, State::Ready(_) | State::Done(_) | State::Over)
    }

    pub fn begin(&mut self, now: Instant) {
        if self.is_ready() {
            let countdown = Countdown::new(COUNT, now);
            self.state = State::Counting(countdown, COUNT.seconds());
        }
    }

    /// Goes one step back: whoever only forgot a switch does not have to choose the place again.
    pub fn cancel(&mut self) {
        self.state = match self.take_state() {
            State::Ready(_) => State::Over,
            State::Counting(..) => State::Ready(None),
            State::Starting(mut film) => {
                film.give_up();
                State::GivingUp(film)
            }
            same => same,
        };
    }

    /// Ends the video, or whatever comes before it.
    pub fn stop(&mut self) {
        self.state = match self.take_state() {
            State::Rolling(mut film, _) => {
                film.stop();
                State::Saving(film)
            }
            same => {
                self.state = same;
                if !self.is_ready() {
                    self.cancel();
                }
                return;
            }
        };
    }

    /// Goes on as far as it can. Says when that has to happen again, unless there is news before.
    pub fn turn(&mut self, now: Instant) -> Next {
        if let State::Counting(countdown, _) = self.state {
            match countdown.at(now) {
                Count::Left(left, wait) => {
                    self.state = State::Counting(countdown, left);
                    return Next::WaitFor(wait);
                }
                Count::Missed => self.state = State::Ready(None),
                Count::Over => self.start(),
            }
        }
        while let Some(news) = self.news() {
            self.hear(news, now);
        }
        match &self.state {
            State::Rolling(_, since) => {
                let part = now.saturating_duration_since(*since).subsec_nanos();
                Next::WaitFor(Duration::from_secs(1) - Duration::from_nanos(part.into()))
            }
            _ => Next::Wait,
        }
    }

    fn start(&mut self) {
        self.state = match (self.camera)(self.ask) {
            Ok(film) => State::Starting(film),
            Err(_) => State::Ready(Some(Trouble::Other)),
        };
    }

    fn news(&mut self) -> Option<News> {
        match &mut self.state {
            State::Starting(film)
            | State::Rolling(film, _)
            | State::Saving(film)
            | State::GivingUp(film) => film.news(),
            _ => None,
        }
    }

    fn hear(&mut self, news: News, now: Instant) {
        self.state = match (news, self.take_state()) {
            (News::Started, State::Starting(film)) => State::Rolling(film, now),
            (News::Started, same) => same,
            (News::Ended(Ok(recorded)), _) => State::Done(recorded),
            (News::Ended(Err(trouble)), _) => {
                // The next try works without it, and people see that it is off.
                self.ask.microphone &= trouble != Trouble::NoMicrophone;
                State::Ready(Some(trouble))
            }
            (News::GivenUp, _) => State::Ready(None),
        };
    }

    fn take_state(&mut self) -> State {
        std::mem::replace(&mut self.state, State::Over)
    }
}

/// The part of this area that can be recorded: it lies on one screen, and is large enough.
pub fn area_on(screen: PxRect, area: PxRect, least: i32) -> PxRect {
    let area = area.intersect(screen).unwrap_or(screen);
    let (w, h) = (area.w.max(least), area.h.max(least));
    let middle = area.middle();
    let x = if w == area.w {
        area.x
    } else {
        middle.x - w / 2
    };
    let y = if h == area.h {
        area.y
    } else {
        middle.y - h / 2
    };
    PxRect::new(x, y, w, h).kept_in(screen)
}

/// A film set where nothing is recorded.
#[cfg(test)]
pub mod set {
    use std::{cell::RefCell, collections::VecDeque, path::PathBuf, rc::Rc};

    use platform::recording::Why;

    use super::*;

    #[derive(Default)]
    pub struct Set {
        /// What comes next.
        pub news: VecDeque<News>,
        pub heard: Vec<&'static str>,
        pub asked: Vec<Ask>,
    }

    struct Fake(Rc<RefCell<Set>>);

    impl Film for Fake {
        fn news(&mut self) -> Option<News> {
            self.0.borrow_mut().news.pop_front()
        }

        fn stop(&mut self) {
            self.0.borrow_mut().heard.push("stop");
        }

        fn give_up(&mut self) {
            self.0.borrow_mut().heard.push("give up");
        }
    }

    pub fn camera() -> (Camera, Rc<RefCell<Set>>) {
        let set = Rc::new(RefCell::new(Set::default()));
        let on = set.clone();
        let camera = Box::new(move |ask| {
            on.borrow_mut().asked.push(ask);
            Ok(Box::new(Fake(on.clone())) as Box<dyn Film>)
        });
        (camera, set)
    }

    pub fn recorded(file: PathBuf) -> Recorded {
        Recorded {
            file,
            length: Duration::from_secs(5),
            why: Why::Stopped,
            lost_sound: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::{set::Set, *};

    const ASK: Ask = Ask {
        area: PxRect::new(0, 0, 640, 360),
        computer_sound: true,
        microphone: true,
    };

    fn filming() -> (Filming, Rc<RefCell<Set>>) {
        let (camera, set) = set::camera();
        (Filming::new(camera, ASK), set)
    }

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    fn recorded() -> Recorded {
        set::recorded("film.mp4".into())
    }

    #[test]
    fn a_video_goes_from_the_count_to_the_file() {
        let (mut film, set) = filming();
        let start = Instant::now();
        film.begin(start);
        assert_eq!(
            film.turn(after(start, 100)),
            Next::WaitFor(Duration::from_millis(900))
        );
        assert!(matches!(film.state(), State::Counting(_, 3)));
        film.turn(after(start, 2_100));
        assert!(matches!(film.state(), State::Counting(_, 1)));
        assert!(set.borrow().asked.is_empty());
        film.turn(after(start, 3_000));
        assert!(matches!(film.state(), State::Starting(_)) && film.is_busy());
        assert_eq!(set.borrow().asked, [ASK]);
        set.borrow_mut().news.push_back(News::Started);
        // The time runs from the first picture on.
        let next = film.turn(after(start, 3_400));
        assert_eq!(next, Next::WaitFor(Duration::from_secs(1)));
        let next = film.turn(after(start, 5_650));
        assert_eq!(next, Next::WaitFor(Duration::from_millis(750)));
        film.stop();
        film.stop();
        assert_eq!(set.borrow().heard, ["stop"]);
        assert!(matches!(film.state(), State::Saving(_)));
        set.borrow_mut().news.push_back(News::Ended(Ok(recorded())));
        assert_eq!(film.turn(after(start, 6_000)), Next::Wait);
        assert!(matches!(film.state(), State::Done(done) if *done == recorded()));
        assert!(!film.is_busy());
    }

    #[test]
    fn it_can_end_before_people_stop_it() {
        let (mut film, set) = filming();
        let start = Instant::now();
        film.begin(start);
        film.turn(after(start, 3_000));
        let news = [News::Started, News::Ended(Ok(recorded()))];
        set.borrow_mut().news.extend(news);
        film.turn(after(start, 3_100));
        assert!(matches!(film.state(), State::Done(_)));
    }

    #[test]
    fn cancelling_goes_one_step_back() {
        let (mut film, set) = filming();
        let start = Instant::now();
        film.begin(start);
        film.cancel();
        assert!(film.is_ready());
        film.begin(start);
        // Nobody waits for a computer that slept meanwhile.
        film.turn(after(start, 60_000));
        assert!(film.is_ready() && set.borrow().asked.is_empty());
        film.begin(start);
        film.turn(after(start, 3_000));
        // The capture key does the same as the button.
        film.stop();
        assert_eq!(set.borrow().heard, ["give up"]);
        assert!(matches!(film.state(), State::GivingUp(_)) && film.is_busy());
        film.cancel();
        assert_eq!(set.borrow().heard.len(), 1);
        set.borrow_mut().news.push_back(News::GivenUp);
        film.turn(after(start, 3_100));
        assert!(matches!(film.state(), State::Ready(None)));
        film.stop();
        assert!(film.is_ready());
        film.cancel();
        assert!(matches!(film.state(), State::Over));
    }

    #[test]
    fn what_went_wrong_can_be_tried_again_at_once() {
        let (mut film, set) = filming();
        let start = Instant::now();
        for (trouble, microphone) in [(Trouble::NoRoom, true), (Trouble::NoMicrophone, false)] {
            film.begin(start);
            film.turn(after(start, 3_000));
            set.borrow_mut().news.push_back(News::Ended(Err(trouble)));
            film.turn(after(start, 3_100));
            assert!(matches!(film.state(), State::Ready(Some(t)) if *t == trouble));
            assert_eq!(film.ask.microphone, microphone);
            assert!(film.ask.computer_sound);
        }
        let camera: Camera = Box::new(|_| Err(PortError::BadPicture));
        let mut broken = Filming::new(camera, ASK);
        broken.begin(start);
        broken.turn(after(start, 3_000));
        assert!(matches!(broken.state(), State::Ready(Some(Trouble::Other))));
    }

    #[test]
    fn the_area_lies_on_one_screen_and_is_large_enough() {
        let screen = PxRect::new(-1920, 0, 1920, 1080);
        let on = |area| area_on(screen, area, 48);
        let same = PxRect::new(-1000, 100, 640, 360);
        assert_eq!(on(same), same);
        let both = PxRect::new(-200, 100, 400, 300);
        assert_eq!(on(both), PxRect::new(-200, 100, 200, 300));
        assert_eq!(
            on(PxRect::new(-10, 0, 9, 200)),
            PxRect::new(-48, 0, 48, 200)
        );
        assert_eq!(
            on(PxRect::new(-1000, 500, 10, 10)).size(),
            PxRect::new(0, 0, 48, 48).size()
        );
        assert_eq!(on(PxRect::new(500, 500, 10, 10)), screen);
    }
}

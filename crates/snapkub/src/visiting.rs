//! One look at a web page from the first address to the last picture, without the windows that show it.

use application::ports::PortError;
use domain::{
    geometry::PxRect,
    web::{Address, Device, Lack, Trouble, View, is_unsafe},
};
use platform::web::{Browser, News, Shot, Visit};

/// Steers one web window.
pub trait Guide {
    /// What has happened since the last time.
    fn news(&mut self) -> Option<News>;
    fn show(&self, device: Device, view: View);
    fn go(&self, address: Address);
    fn reload(&self);
    fn capture(&self, devices: &[Device]);
    fn cancel(&self);
    fn close(&self);
}

impl Guide for Visit {
    fn news(&mut self) -> Option<News> {
        self.news()
    }

    fn show(&self, device: Device, view: View) {
        self.show(device, view);
    }

    fn go(&self, address: Address) {
        self.go(address);
    }

    fn reload(&self) {
        self.reload();
    }

    fn capture(&self, devices: &[Device]) {
        self.capture(devices);
    }

    fn cancel(&self) {
        self.cancel();
    }

    fn close(&self) {
        self.close();
    }
}

/// Opens web windows, about at the given place in units of the main screen.
pub type Door = Box<dyn Fn(PxRect) -> Result<Box<dyn Guide>, PortError>>;

pub fn door(browser: std::rc::Rc<Browser>) -> Door {
    Box::new(move |place| Ok(Box::new(browser.open(place)?)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// People say where to go, and this is why the last try did not work.
    Asking(Option<Trouble>),
    /// The window or the page is on its way.
    Opening,
    Looking(Note),
    Capturing {
        device: Device,
        /// Counted from 1.
        number: usize,
        of: usize,
    },
    Over,
}

/// What people should know while they look at a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Nothing,
    Failed(Trouble),
    /// There are pictures, but not all of what people wanted.
    Captured(Lack),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    /// The window of this process is there, and has to get its place before it shows anything.
    Came(u32),
    Captured(Vec<Shot>),
}

pub struct Visiting {
    door: Door,
    guide: Option<Box<dyn Guide>>,
    /// Windows that nobody wants any more. They are kept until they are gone, because letting go of one
    /// before that makes the app wait.
    leaving: Vec<Box<dyn Guide>>,
    state: State,
    /// Where to go when the window has its place.
    to: Option<Address>,
    has_place: bool,
    is_unsafe: bool,
    /// The devices of the last capture.
    wanted: Vec<Device>,
    /// Those that people wanted and have no picture for yet.
    missing: Vec<Device>,
}

impl Visiting {
    pub fn new(door: Door) -> Self {
        Self {
            door,
            guide: None,
            leaving: Vec::new(),
            state: State::Asking(None),
            to: None,
            has_place: false,
            is_unsafe: false,
            wanted: Vec::new(),
            missing: Vec::new(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Others can listen to what goes to the page and back.
    pub fn is_unsafe(&self) -> bool {
        self.is_unsafe
    }

    /// The same, and it already counts when it can be seen from the address that people go to.
    pub fn may_be_unsafe(&self) -> bool {
        let to = self.to.as_ref();
        self.is_unsafe || to.is_some_and(|to| is_unsafe(to.as_str(), false))
    }

    /// There is a window, or one is on its way.
    pub fn has_window(&self) -> bool {
        self.guide.is_some()
    }

    /// Nothing is left of any window.
    pub fn is_gone(&self) -> bool {
        self.state == State::Over && self.leaving.is_empty()
    }

    /// Goes to this address, in a new window at about this place if there is none.
    pub fn open(&mut self, address: Address, place: PxRect) {
        if !matches!(self.state, State::Asking(_)) {
            return;
        }
        self.state = State::Opening;
        if let Some(guide) = self.guide.as_ref().filter(|_| self.has_place) {
            guide.go(address);
            return;
        }
        self.to = Some(address);
        match (self.door)(place) {
            Ok(guide) => self.guide = Some(guide),
            Err(_) => self.state = State::Asking(Some(Trouble::Other)),
        }
    }

    /// Shows the page as this device does. The window has its place now.
    pub fn show(&mut self, device: Device, view: View) {
        let Some(guide) = &self.guide else {
            return;
        };
        self.has_place = true;
        guide.show(device, view);
        if let Some(address) = self.to.take() {
            guide.go(address);
        }
    }

    pub fn reload(&mut self) {
        if let (State::Looking(_), Some(guide)) = (self.state, &self.guide) {
            guide.reload();
            self.missing.clear();
            self.show_missing();
        }
    }

    /// People go on, and have read everything else. What is still missing they get by choosing another size, so
    /// it stays.
    pub fn show_missing(&mut self) {
        let note = self.note(false);
        if let State::Looking(shown) = &mut self.state {
            *shown = note;
        }
    }

    fn note(&self, is_cut: bool) -> Note {
        let lack = Lack::new(self.missing.iter().copied(), is_cut);
        if lack == Lack::default() {
            Note::Nothing
        } else {
            Note::Captured(lack)
        }
    }

    pub fn capture(&mut self, devices: &[Device]) {
        if let (State::Looking(_), Some(guide), Some(first)) =
            (self.state, &self.guide, devices.first())
        {
            guide.capture(devices);
            self.wanted = devices.to_vec();
            self.state = State::Capturing {
                device: *first,
                number: 1,
                of: devices.len(),
            };
        }
    }

    /// Goes back to what was before the page or the capture.
    pub fn cancel(&mut self) {
        match (self.state, &self.guide) {
            // The window would come up with nothing to show.
            (State::Opening, _) if !self.has_place => {
                self.leave();
                self.state = State::Asking(None);
            }
            // The answer may be that it was too late.
            (State::Opening | State::Capturing { .. }, Some(guide)) => guide.cancel(),
            _ => {}
        }
    }

    /// Closes the window without an end to it all, because what it keeps cannot be deleted while it is
    /// open.
    pub fn leave(&mut self) {
        if let Some(guide) = self.guide.take() {
            guide.close();
            self.leaving.push(guide);
        }
        self.to = None;
        self.has_place = false;
        self.is_unsafe = false;
        self.missing.clear();
    }

    /// The window never came up, so people have to try again.
    pub fn give_up(&mut self) {
        if self.state == State::Opening {
            self.leave();
            self.state = State::Asking(Some(Trouble::Other));
        }
    }

    /// People have closed the window themselves. The browser takes its time to end, and nobody has to wait for
    /// that.
    pub fn lose_window(&mut self) {
        match self.state {
            // It has said why already.
            _ if self.guide.is_none() => {}
            // The window was empty. They may still want to go somewhere.
            State::Opening | State::Asking(_) => {
                self.leave();
                self.state = State::Asking(None);
            }
            _ => self.close(),
        }
    }

    pub fn close(&mut self) {
        self.leave();
        self.state = State::Over;
    }

    /// Takes in one piece of news. Answers whether there was any, and what the window has to do about it.
    pub fn turn(&mut self) -> Option<Option<Told>> {
        self.leaving.retain_mut(|guide| {
            let mut news = std::iter::from_fn(|| guide.news());
            !news.any(|news| matches!(news, News::Closed(_)))
        });
        let news = self.guide.as_mut()?.news()?;
        Some(self.hear(news))
    }

    fn hear(&mut self, news: News) -> Option<Told> {
        self.state = match (news, self.state) {
            (News::Ready { process }, _) => return Some(Told::Came(process)),
            (News::Connected { is_unsafe }, _) => {
                self.is_unsafe = is_unsafe;
                return None;
            }
            (News::Opened, State::Opening) => State::Looking(Note::Nothing),
            (News::Failed(trouble), State::Opening) => State::Asking(Some(trouble)),
            (News::Failed(trouble), State::Looking(_)) => State::Looking(Note::Failed(trouble)),
            (News::Cancelled, State::Opening) => State::Asking(None),
            (News::Capturing { device, number, of }, State::Capturing { .. }) => {
                State::Capturing { device, number, of }
            }
            (News::Captured(shots), State::Capturing { .. }) => {
                let is_there = |device| shots.iter().any(|shot| shot.device == device);
                let has = |devices: &[Device], device| devices.contains(&device);
                let missing = Device::ALL.into_iter().filter(|&device| {
                    let is_wanted = has(&self.wanted, device) || has(&self.missing, device);
                    is_wanted && !is_there(device)
                });
                self.missing = missing.collect();
                self.state = State::Looking(self.note(shots.iter().any(|shot| shot.is_cut)));
                return Some(Told::Captured(shots));
            }
            (News::NoCapture(trouble), State::Capturing { .. }) => {
                State::Looking(Note::Failed(trouble))
            }
            (News::Cancelled, State::Capturing { .. }) => State::Looking(self.note(false)),
            (News::Closed(trouble), state) => {
                self.guide = None;
                self.leave();
                match state {
                    State::Opening | State::Asking(_) => State::Asking(trouble),
                    _ => State::Over,
                }
            }
            (_, same) => same,
        };
        None
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    use domain::{
        geometry::{DipSize, PxSize},
        web::view,
    };

    use super::*;

    #[derive(Default)]
    struct Script {
        news: VecDeque<News>,
        said: Vec<String>,
        opened: usize,
        fails: bool,
    }

    /// A browser that does what a test says.
    struct Fake(Rc<RefCell<Script>>);

    impl Fake {
        fn note(&self, what: impl Into<String>) {
            self.0.borrow_mut().said.push(what.into());
        }
    }

    impl Guide for Fake {
        fn news(&mut self) -> Option<News> {
            self.0.borrow_mut().news.pop_front()
        }
        fn show(&self, device: Device, _: View) {
            self.note(format!("show {device:?}"));
        }
        fn go(&self, address: Address) {
            self.note(format!("go {}", address.as_str()));
        }
        fn reload(&self) {
            self.note("reload");
        }
        fn capture(&self, devices: &[Device]) {
            self.note(format!("capture {}", devices.len()));
        }
        fn cancel(&self) {
            self.note("cancel");
        }
        fn close(&self) {
            self.note("close");
        }
    }

    struct Rig {
        visiting: Visiting,
        script: Rc<RefCell<Script>>,
    }

    fn rig() -> Rig {
        let script = Rc::<RefCell<Script>>::default();
        let shared = script.clone();
        let door: Door = Box::new(move |_| {
            shared.borrow_mut().opened += 1;
            if shared.borrow().fails {
                return Err(PortError::BadPicture);
            }
            Ok(Box::new(Fake(shared.clone())))
        });
        Rig {
            visiting: Visiting::new(door),
            script,
        }
    }

    const PHONE: Device = Device::Phone;

    impl Rig {
        fn open(&mut self, words: &str) {
            let address = Address::parse(words).unwrap();
            self.visiting.open(address, PxRect::default());
        }

        fn hear(&mut self, news: News) -> Vec<Told> {
            self.script.borrow_mut().news.push_back(news);
            let mut told = Vec::new();
            while let Some(more) = self.visiting.turn() {
                told.extend(more);
            }
            told
        }

        fn show(&mut self, device: Device) {
            let room = DipSize::new(1000.0, 800.0);
            self.visiting.show(device, view(device, room, 300.0));
        }

        /// People push the button for it.
        fn choose(&mut self, device: Device) {
            self.show(device);
            self.visiting.show_missing();
        }

        fn said(&self) -> Vec<String> {
            std::mem::take(&mut self.script.borrow_mut().said)
        }

        /// People look at a page.
        fn looking() -> Self {
            let mut r = rig();
            r.open("a.com");
            r.hear(News::Ready { process: 7 });
            r.show(PHONE);
            r.hear(News::Opened);
            assert_eq!(r.visiting.state(), State::Looking(Note::Nothing));
            r.said();
            r
        }
    }

    fn shot(device: Device, is_cut: bool) -> Shot {
        Shot {
            device,
            png: Vec::new(),
            size: PxSize::new(1, 1),
            dpi: 192,
            is_cut,
        }
    }

    #[test]
    fn people_hear_when_a_device_is_missing() {
        let mut r = Rig::looking();
        r.visiting.capture(&Device::ALL);
        let shots = || vec![shot(PHONE, true)];
        assert_eq!(r.hear(News::Captured(shots())), [Told::Captured(shots())]);
        let lacks = |devices: &[Device], is_cut| {
            State::Looking(Note::Captured(Lack::new(devices.iter().copied(), is_cut)))
        };
        let both = [Device::Tablet, Device::Desktop];
        assert_eq!(r.visiting.state(), lacks(&both, true));
        // The window may still make room for the panel, which does not mean that they have read it.
        r.show(PHONE);
        assert_eq!(r.visiting.state(), lacks(&both, true));
        // They follow what it says, one size after the other.
        r.choose(Device::Tablet);
        assert_eq!(r.visiting.state(), lacks(&both, false));
        r.visiting.capture(&[Device::Tablet]);
        r.hear(News::Cancelled);
        assert_eq!(r.visiting.state(), lacks(&both, false));
        r.visiting.capture(&[Device::Tablet]);
        r.hear(News::Captured(vec![shot(Device::Tablet, false)]));
        assert_eq!(r.visiting.state(), lacks(&both[1..], false));
        r.choose(Device::Desktop);
        r.visiting.capture(&[Device::Desktop]);
        r.hear(News::Captured(vec![shot(Device::Desktop, false)]));
        assert_eq!(r.visiting.state(), State::Looking(Note::Nothing));
        // Or they go on with another page.
        r.visiting.capture(&Device::ALL);
        r.hear(News::Captured(shots()));
        r.visiting.reload();
        assert_eq!(r.visiting.state(), State::Looking(Note::Nothing));
    }

    #[test]
    fn nobody_waits_for_a_browser_whose_window_they_have_closed() {
        let mut r = Rig::looking();
        r.visiting.lose_window();
        assert_eq!(r.visiting.state(), State::Over);
        assert!(!r.visiting.is_gone());
        r.hear(News::Closed(None));
        assert!(r.visiting.is_gone());

        // An empty window does not end it, and the next address gets one of its own.
        let mut r = rig();
        r.open("a.com");
        r.hear(News::Ready { process: 7 });
        r.show(PHONE);
        r.hear(News::Failed(Trouble::NoAnswer));
        r.visiting.lose_window();
        assert_eq!(r.visiting.state(), State::Asking(None));
        r.open("b.com");
        assert_eq!(r.script.borrow().opened, 2);
        assert_eq!(r.visiting.state(), State::Opening);

        // What the browser said before it went stays.
        let mut r = rig();
        r.open("a.com");
        r.hear(News::Closed(Some(Trouble::Other)));
        r.visiting.lose_window();
        let state = State::Asking(Some(Trouble::Other));
        assert_eq!(r.visiting.state(), state);
    }

    #[test]
    fn the_page_waits_until_the_window_has_its_place() {
        let mut r = rig();
        r.open("a.com");
        assert_eq!(r.visiting.state(), State::Opening);
        assert_eq!(r.hear(News::Ready { process: 7 }), [Told::Came(7)]);
        assert!(r.said().is_empty());
        r.show(PHONE);
        assert_eq!(r.said(), ["show Phone", "go https://a.com"]);
        r.hear(News::Opened);
        assert_eq!(r.visiting.state(), State::Looking(Note::Nothing));
        // Another size does not go there again.
        r.show(Device::Tablet);
        assert_eq!(r.said(), ["show Tablet"]);
    }

    #[test]
    fn after_trouble_with_the_page_the_same_window_goes_to_the_next_one() {
        let mut r = rig();
        r.open("a.com");
        r.hear(News::Ready { process: 7 });
        r.show(PHONE);
        r.hear(News::Failed(Trouble::NoSuchName));
        let state = State::Asking(Some(Trouble::NoSuchName));
        assert_eq!(r.visiting.state(), state);
        r.said();
        r.open("b.com");
        assert_eq!(r.said(), ["go https://b.com"]);
        assert_eq!(r.script.borrow().opened, 1);
    }

    #[test]
    fn a_browser_that_never_comes_says_why_and_can_be_tried_again() {
        let mut r = rig();
        r.open("a.com");
        r.hear(News::Closed(Some(Trouble::NoBrowser)));
        let state = State::Asking(Some(Trouble::NoBrowser));
        assert_eq!(r.visiting.state(), state);
        r.open("a.com");
        assert_eq!(r.script.borrow().opened, 2);

        let mut r = rig();
        r.script.borrow_mut().fails = true;
        r.open("a.com");
        let state = State::Asking(Some(Trouble::Other));
        assert_eq!(r.visiting.state(), state);
    }

    #[test]
    fn people_who_change_their_mind_do_not_get_an_empty_window() {
        let mut r = rig();
        r.open("a.com");
        r.visiting.cancel();
        assert_eq!(r.visiting.state(), State::Asking(None));
        assert!(!r.visiting.has_window());
        assert_eq!(r.said(), ["close"]);
        // So do those whose window never comes up.
        r.open("a.com");
        r.visiting.give_up();
        let state = State::Asking(Some(Trouble::Other));
        assert_eq!(r.visiting.state(), state);
        assert_eq!(r.said(), ["close"]);
        // The next one gets a window of its own, and news of the old ones is not mixed up with it.
        r.hear(News::Closed(None));
        r.hear(News::Closed(None));
        r.open("b.com");
        assert_eq!(r.script.borrow().opened, 3);
        assert_eq!(r.visiting.state(), State::Opening);

        // Later the window stays for the next address, once the browser has let go of the page.
        r.hear(News::Ready { process: 7 });
        r.show(PHONE);
        r.said();
        r.visiting.cancel();
        assert_eq!(r.said(), ["cancel"]);
        assert_eq!(r.visiting.state(), State::Opening);
        r.hear(News::Cancelled);
        assert_eq!(r.visiting.state(), State::Asking(None));
    }

    #[test]
    fn a_capture_says_how_far_it_is_and_hands_over_the_pictures() {
        let mut r = Rig::looking();
        r.visiting.capture(&Device::ALL);
        // Not twice at the same time, and nothing else meanwhile.
        r.visiting.capture(&[PHONE]);
        r.visiting.reload();
        assert_eq!(r.said(), ["capture 3"]);
        let second = State::Capturing {
            device: Device::Tablet,
            number: 2,
            of: 3,
        };
        r.hear(News::Capturing {
            device: Device::Tablet,
            number: 2,
            of: 3,
        });
        assert_eq!(r.visiting.state(), second);
        let shots = Device::ALL.map(|device| shot(device, device == Device::Tablet));
        let shots = Vec::from(shots);
        let told = r.hear(News::Captured(shots.clone()));
        assert_eq!(told, [Told::Captured(shots)]);
        assert_eq!(
            r.visiting.state(),
            State::Looking(Note::Captured(Lack::new([], true)))
        );
        // Whatever people do next, they have read it.
        r.visiting.reload();
        assert_eq!(r.visiting.state(), State::Looking(Note::Nothing));
    }

    #[test]
    fn a_capture_that_fails_or_is_stopped_leaves_the_page_open() {
        let mut r = Rig::looking();
        r.visiting.capture(&[PHONE]);
        r.hear(News::NoCapture(Trouble::NoPicture));
        let failed = State::Looking(Note::Failed(Trouble::NoPicture));
        assert_eq!(r.visiting.state(), failed);
        r.visiting.capture(&[PHONE]);
        r.visiting.cancel();
        r.hear(News::Cancelled);
        assert_eq!(r.visiting.state(), State::Looking(Note::Nothing));
    }

    #[test]
    fn closing_the_window_of_a_page_ends_it_and_closing_an_empty_one_does_not() {
        let mut r = Rig::looking();
        r.hear(News::Closed(None));
        assert!(r.visiting.is_gone());

        let mut r = rig();
        r.open("a.com");
        r.hear(News::Ready { process: 7 });
        r.show(PHONE);
        r.hear(News::Failed(Trouble::NoAnswer));
        r.hear(News::Closed(None));
        assert_eq!(r.visiting.state(), State::Asking(None));
    }

    #[test]
    fn it_is_over_when_the_window_is_really_gone() {
        let mut r = Rig::looking();
        r.visiting.close();
        assert_eq!(r.visiting.state(), State::Over);
        assert!(!r.visiting.is_gone());
        r.hear(News::Opened);
        assert_eq!(r.visiting.state(), State::Over);
        r.hear(News::Closed(None));
        assert!(r.visiting.is_gone());
        // Without a window it is over at once.
        let mut r = rig();
        r.visiting.close();
        assert!(r.visiting.is_gone());
    }

    #[test]
    fn whether_others_can_listen_follows_the_page_and_ends_with_the_window() {
        let mut r = Rig::looking();
        r.hear(News::Connected { is_unsafe: true });
        assert!(r.visiting.is_unsafe());
        r.hear(News::Closed(None));
        assert!(!r.visiting.is_unsafe());
    }
}

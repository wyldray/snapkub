//! One look at a web page from the first address to the last picture, without the windows that show it.

use application::ports::PortError;
use domain::{
    geometry::PxRect,
    web::{Address, Device, Trouble, View},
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
    /// The last picture does not show all of the page.
    CutShort,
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
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Others can listen to what goes to the page and back.
    pub fn is_unsafe(&self) -> bool {
        self.is_unsafe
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
        self.forget_note();
    }

    pub fn reload(&mut self) {
        if let (State::Looking(_), Some(guide)) = (self.state, &self.guide) {
            guide.reload();
            self.forget_note();
        }
    }

    fn forget_note(&mut self) {
        if let State::Looking(note) = &mut self.state {
            *note = Note::Nothing;
        }
    }

    pub fn capture(&mut self, devices: &[Device]) {
        if let (State::Looking(_), Some(guide), Some(first)) =
            (self.state, &self.guide, devices.first())
        {
            guide.capture(devices);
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
    }

    /// The window never came up, so people have to try again.
    pub fn give_up(&mut self) {
        if self.state == State::Opening {
            self.leave();
            self.state = State::Asking(Some(Trouble::Other));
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
                let is_cut = shots.iter().any(|shot| shot.is_cut);
                let note = if is_cut {
                    Note::CutShort
                } else {
                    Note::Nothing
                };
                self.state = State::Looking(note);
                return Some(Told::Captured(shots));
            }
            (News::NoCapture(trouble), State::Capturing { .. }) => {
                State::Looking(Note::Failed(trouble))
            }
            (News::Cancelled, State::Capturing { .. }) => State::Looking(Note::Nothing),
            (News::Closed(trouble), state) => {
                self.guide = None;
                self.leave();
                match state {
                    // People closed an empty window. They may still want to go somewhere.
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

    fn shot(is_cut: bool) -> Shot {
        Shot {
            device: PHONE,
            png: Vec::new(),
            size: PxSize::new(1, 1),
            dpi: 192,
            is_cut,
        }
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
        let shots = vec![shot(false), shot(true)];
        let told = r.hear(News::Captured(shots.clone()));
        assert_eq!(told, [Told::Captured(shots)]);
        assert_eq!(r.visiting.state(), State::Looking(Note::CutShort));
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

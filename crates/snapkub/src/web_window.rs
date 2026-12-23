//! Trying a web page in several sizes: the panel for its address, the panel for its sizes, and the window of
//! the browser that they belong to.

use std::{
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use application::{
    pictures::{Copies, Page},
    ports::PortError,
};
use domain::{
    geometry::{DipSize, PxPoint, PxRect, PxSize, Scale},
    web::{Address, Device, Frame, LONGEST_ADDRESS, Look, Trouble, view},
};
use platform::{
    event_loop::Next,
    preferences::{Preferences, double_click_time},
    screens::{pointer, work_area},
    web::{Browser, Pane, Shot},
};
use ui::{
    address_panel::{AddressCommand, AddressPanel, AddressStage, AddressWish, Change},
    painter::Studio,
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand, View},
    sizes_panel::{SizesCommand, SizesPanel, SizesStage},
};

use crate::{
    placing,
    visiting::{Note, State, Told as Heard, Visiting, door},
};

/// Free space around the window of the browser, in design units.
const AROUND: f32 = 12.0;
/// The browser makes no window narrower than this.
const NARROWEST: f32 = 300.0;
/// People still drag the edge of the window. The page follows when they stop.
const SETTLED: Duration = Duration::from_millis(150);
/// How often to look for a new window and for the page in it.
const LOOK_AGAIN: Duration = Duration::from_millis(15);
/// How long to look for them. The first start of the browser can take a while.
const WINDOW_WITHIN: Duration = Duration::from_secs(10);
const PAGE_WITHIN: Duration = Duration::from_secs(1);
/// Out of the lower edge, where both panels stand.
const ANCHOR: (f32, f32) = (0.5, 1.0);

/// What the pictures of the page come to.
#[derive(Clone, Copy, Default)]
pub struct Desk {
    /// How many more the set can hold.
    pub room: usize,
    /// What people have copied so far.
    pub copies: Copies,
}

pub enum Told {
    /// Web pages to take in, one for each device.
    Captured {
        pages: Vec<Page>,
        /// What people had copied when they asked for them.
        since: Copies,
        /// People still look at the page, and have not gone on with something else.
        is_awaited: bool,
    },
    /// The open set has no room for all the pictures that people want.
    NoRoom,
    /// Nothing is left of it.
    Over,
}

/// Fields are dropped from top to bottom: the panels lie above the window.
pub struct WebWindow {
    address: Option<Panel<AddressPanel>>,
    sizes: Option<Panel<SizesPanel>>,
    /// When clicks count that were not meant for what was there before.
    deaf_until: Instant,
    window: Option<Window>,
    /// The process whose window is not there yet, and since when we look for it.
    coming: Option<(u32, Instant)>,
    visiting: Visiting,
    /// What the panels show of it.
    shown: (State, bool),
    browser: Rc<Browser>,
    /// The browser's things are being deleted.
    forgetting: Option<Receiver<bool>>,
    kit: Kit,
    /// The screen where all of it is: what the taskbar leaves of it.
    home: (PxRect, Scale),
    device: Device,
    /// What people had copied when they asked for the last capture.
    copied: Copies,
    /// What people typed last.
    words: String,
}

/// The window of the browser.
struct Window {
    pane: Pane,
    came: Instant,
    /// What it has around the page. Not known before the page is there.
    frame: Option<Frame>,
    /// How large the part for the page was when the page was laid out for it.
    room: PxSize,
    /// When it moved or took another size, until that is dealt with.
    moved: Option<Instant>,
    /// Where we have put it, as long as people leave it there.
    put: Option<PxRect>,
    /// The screens changed while people did not see it.
    owes_layout: bool,
    /// The panel has become higher than what the window leaves for it.
    owes_room: bool,
}

impl WebWindow {
    /// `last` is what people looked at before, and comes up again unless they have copied something newer.
    pub fn open(kit: Kit, browser: Rc<Browser>, last: &str) -> Result<Self, PortError> {
        let home = work_area(pointer()).ok_or(PortError::BadPicture)?;
        let mut view = AddressPanel::new(last, &*kit.studio()?, home.1);
        view.set_can_forget(browser.keeps_something());
        let stand = Stand {
            on_top: true,
            keyboard: Keyboard::AtOnce,
            ..stand(view.size(), home)
        };
        let mut panel = Panel::open(view, kit.clone(), stand)?;
        let copied = panel.copied_words(LONGEST_ADDRESS + 1);
        if let Some(words) = copied.filter(|words| Address::is_obvious(words)) {
            let studio = kit.studio()?;
            panel.view.type_words(words.trim(), &studio);
            panel.view.choose(AddressCommand::Words, &studio);
            panel.refresh()?;
        }
        Ok(Self {
            words: panel.view.words(),
            address: Some(panel),
            sizes: None,
            deaf_until: Instant::now(),
            window: None,
            coming: None,
            visiting: Visiting::new(door(browser.clone())),
            shown: (State::Asking(None), false),
            browser,
            forgetting: None,
            kit,
            home,
            device: Device::Phone,
            copied: Copies::default(),
        })
    }

    /// What people typed last, for the next time.
    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn is_closing(&self) -> bool {
        self.visiting.state() == State::Over
    }

    /// People are saying where to go, or wait for the page.
    pub fn is_typed_in(&self) -> bool {
        self.address.is_some()
    }

    /// Nothing moves, and nobody touches it.
    pub fn is_still(&self) -> bool {
        // A light moves on the panel.
        let is_capturing = matches!(self.visiting.state(), State::Capturing { .. });
        self.address.is_none() && !is_capturing && self.sizes.as_ref().is_none_or(Panel::is_still)
    }

    /// Frees what is only needed to draw.
    pub fn rest(&mut self) {
        if let Some(sizes) = &mut self.sizes {
            sizes.rest();
        }
    }

    /// Goes out of the way of the frozen screens, unless people look at a page.
    pub fn make_way(&mut self) {
        if self.window.is_none() {
            self.close();
        }
    }

    /// Comes to the front, wherever it is.
    pub fn raise(&mut self) {
        if let Some(window) = &self.window {
            window.pane.come_forward();
        }
        if let Some(address) = &mut self.address {
            address.set_hidden(false);
            address.raise();
        }
    }

    pub fn close(&mut self) {
        self.visiting.close();
        self.show_state();
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        // One that cannot be drawn now keeps its old look.
        if let Some(address) = &mut self.address {
            let _ = address.set_preferences(preferences);
        }
        if let Some(sizes) = &mut self.sizes {
            let _ = sizes.set_preferences(preferences);
        }
    }

    pub fn screens_changed(&mut self) {
        // Nobody wants a minimised window back because of that, and it says nothing about where it was.
        let window = self.window.as_mut();
        if let Some(window) = window.filter(|w| w.pane.is_there() && !w.pane.is_shown()) {
            window.owes_layout = true;
            return;
        }
        let place = self.window.as_ref().and_then(|w| w.pane.place());
        self.move_home(place.map_or_else(pointer, PxRect::middle));
        self.lay_out();
    }

    /// Says what happened, and when it wants to run again.
    pub fn turn(&mut self, now: Instant, desk: Desk) -> (Option<Told>, Next) {
        let mut told = None;
        while let Some(heard) = self.visiting.turn() {
            match heard {
                Some(Heard::Came(process)) => self.coming = Some((process, now)),
                Some(Heard::Captured(shots)) => {
                    told = Some(Told::Captured {
                        pages: shots.into_iter().map(page).collect(),
                        since: self.copied,
                        is_awaited: self.is_in_use(),
                    });
                }
                None => {}
            }
        }
        // Before the panel is asked: what people press now may be meant for what was there until now.
        self.show_news(now);
        self.hear_address();
        told = self.hear_sizes(now, desk).or(told);
        self.hear_forgetting();
        let coming = self.look_for_window(now);
        self.show_news(now);
        let next = self
            .follow_window(now)
            .sooner(coming)
            .sooner(self.run_address(now))
            .sooner(self.run_sizes(now));
        if self.visiting.is_gone() && self.address.is_none() && self.sizes.is_none() {
            return (Some(Told::Over), Next::Frame);
        }
        let next = if told.is_some() { Next::Frame } else { next };
        (told, next)
    }

    /// Brings the panels up to date, whatever it was that changed something.
    fn show_news(&mut self, now: Instant) {
        let (before, was_unsafe) = self.shown;
        if self.look() == self.shown {
            return;
        }
        let is_capturing = |state| matches!(state, State::Capturing { .. });
        if is_capturing(before) != is_capturing(self.visiting.state()) {
            // The buttons are others now, and the second half of a double click may be on its way.
            self.deaf_until = now + double_click_time();
        }
        self.show_state();
        if self.visiting.is_unsafe() != was_unsafe
            && let Some(window) = &mut self.window
        {
            window.owes_room = !was_unsafe;
        }
    }

    fn look(&self) -> (State, bool) {
        (self.visiting.state(), self.visiting.is_unsafe())
    }

    /// The panel has one more line for as long as people are on this page, and that must not hide the end of
    /// it. Where people have put the window themselves it stays. This waits until people see the window, and
    /// until nothing is captured.
    fn make_room(&mut self) {
        let is_busy = matches!(self.visiting.state(), State::Capturing { .. });
        let window = self.window.as_mut().filter(|w| w.owes_room && !is_busy);
        let Some(window) = window.filter(|w| w.pane.is_shown()) else {
            return;
        };
        window.owes_room = false;
        if window.put.is_some() && window.pane.place() == window.put {
            self.lay_out();
        }
    }

    // The window of the browser

    /// It comes up somewhere, and does not show anything yet.
    fn look_for_window(&mut self, now: Instant) -> Next {
        let Some((process, since)) = self.coming else {
            return Next::Wait;
        };
        // People may have thought better of it.
        if self.visiting.state() != State::Opening {
            self.coming = None;
            return Next::Wait;
        }
        let Some(pane) = Pane::of(process) else {
            if now.saturating_duration_since(since) < WINDOW_WITHIN {
                return Next::WaitFor(LOOK_AGAIN);
            }
            self.coming = None;
            self.visiting.give_up();
            return Next::Frame;
        };
        self.coming = None;
        self.window = Some(Window {
            pane,
            came: now,
            frame: None,
            room: PxSize::default(),
            moved: None,
            put: None,
            owes_layout: false,
            owes_room: false,
        });
        let is_in_use = self.is_in_use();
        if let Some(address) = &self.address {
            // The browser takes the keyboard, and people may still want to stop it with Esc.
            if is_in_use {
                address.raise();
            }
            // The window comes right behind it, and must not lie above other programs.
            address.leave_the_top();
        }
        Next::Frame
    }

    /// People work in one of our windows, or in that of the browser.
    fn is_in_use(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.pane.is_active())
            || self.address.as_ref().is_some_and(Panel::is_active)
            || self.sizes.as_ref().is_some_and(Panel::is_active)
    }

    /// Keeps the panels with the window, and the page with its size.
    fn follow_window(&mut self, now: Instant) -> Next {
        if self.is_closing() {
            self.window = None;
        }
        let Some(window) = &mut self.window else {
            return Next::Wait;
        };
        if !window.pane.is_there() {
            self.visiting.lose_window();
            self.forget_window();
            return Next::Frame;
        }
        if window.frame.is_none() {
            window.frame = window.measure(now);
            if window.frame.is_none() {
                return Next::WaitFor(LOOK_AGAIN);
            }
            self.lay_out();
            return Next::Frame;
        }
        if window.pane.has_news() {
            window.moved = Some(now);
        }
        let is_hidden = !window.pane.is_shown();
        if let Some(panel) = &mut self.address {
            stay_with(panel, &window.pane, is_hidden);
        }
        if let Some(panel) = &mut self.sizes {
            stay_with(panel, &window.pane, is_hidden);
        }
        if !is_hidden && std::mem::take(&mut window.owes_layout) {
            self.screens_changed();
            return Next::Frame;
        }
        self.make_room();
        let Some(window) = &mut self.window else {
            return Next::Wait;
        };
        let Some(moved) = window.moved.filter(|_| !is_hidden) else {
            return Next::Wait;
        };
        let left = SETTLED.saturating_sub(now.saturating_duration_since(moved));
        if !left.is_zero() {
            return Next::WaitFor(left);
        }
        window.moved = None;
        self.settle();
        Next::Frame
    }

    /// Nothing is left of the window, or nobody wants it any more. The panel for the address stands alone again,
    /// where people see it.
    fn forget_window(&mut self) {
        let owes_layout = self.window.take().is_some_and(|w| w.owes_layout);
        self.coming = None;
        if owes_layout {
            self.move_home(pointer());
        }
        let is_closing = self.is_closing();
        if let Some(address) = self.address.as_mut().filter(|_| !is_closing) {
            address.set_hidden(false);
            address.come_forward();
        }
    }

    /// People have put the window somewhere else, or made it larger or smaller.
    fn settle(&mut self) {
        let Some(place) = self.window.as_ref().and_then(|w| w.pane.place()) else {
            return;
        };
        if work_area(place.middle()).is_some_and(|home| home != self.home) {
            self.move_home(place.middle());
        }
        let scale = self.home.1;
        let Some(window) = &mut self.window else {
            return;
        };
        let Some(frame) = window.frame else {
            return;
        };
        let room = frame.inside(place, scale).size();
        let differs = |a: i32, b: i32| (a - b).abs() > 1;
        if differs(room.w, window.room.w) || differs(room.h, window.room.h) {
            window.room = room;
            let room = DipSize::new(scale.dip(room.w), scale.dip(room.h));
            let view = view(self.device, room, NARROWEST);
            self.visiting.show(self.device, view);
            self.show_view(view.zoom);
        }
    }

    /// Gives the window the size of the device, and lays the page out in it.
    fn lay_out(&mut self) {
        let (free, scale) = self.home;
        let Some(window) = &mut self.window else {
            return;
        };
        let Some(frame) = window.frame else {
            return;
        };
        let gap = scale.px(AROUND);
        let panel = SizesPanel::height(self.visiting.may_be_unsafe());
        let below = scale.px(panel) + scale.px(placing::MARGIN) + gap;
        let around = scale.size_px(frame.size());
        let room = PxRect::new(
            free.x + gap,
            free.y + gap,
            (free.w - 2 * gap).max(1),
            (free.h - gap - below - around.h).max(1),
        );
        let most = DipSize::new(scale.dip(room.w - around.w), scale.dip(room.h));
        let view = view(self.device, most, NARROWEST);
        window.room = scale.size_px(view.room);
        let place = frame.around(view.room, room, scale);
        window.put = Some(place);
        window.pane.move_to(place);
        self.visiting.show(self.device, view);
        self.show_view(view.zoom);
    }

    fn show_view(&mut self, zoom: f32) {
        let device = self.device;
        if let Some(sizes) = &mut self.sizes {
            change(sizes, |view| view.set_view(device, zoom));
        }
    }

    /// All of it is on the screen with this spot from now on.
    fn move_home(&mut self, spot: PxPoint) {
        let Some(home) = work_area(spot) else {
            return;
        };
        self.home = home;
        if let Some(address) = &mut self.address {
            bring_home(address, home);
        }
        if let Some(sizes) = &mut self.sizes {
            bring_home(sizes, home);
        }
    }

    // The panels

    /// Shows how it stands now.
    fn show_state(&mut self) {
        self.shown = self.look();
        match self.visiting.state() {
            State::Asking(trouble) => {
                let is_in_use = self.is_in_use();
                let can_forget = self.forgetting.is_none() && self.browser.keeps_something();
                let stage = trouble.map_or(AddressStage::Typing, AddressStage::Failed);
                if let Some(address) = &mut self.address {
                    change(address, |view| {
                        view.set_stage(stage);
                        view.set_can_forget(can_forget);
                    });
                    // People correct the address at once.
                    if is_in_use {
                        address.raise();
                    }
                }
            }
            State::Opening => {
                if let Some(address) = &mut self.address {
                    change(address, |view| view.set_stage(AddressStage::Opening));
                }
            }
            State::Looking(note) => {
                self.show_sizes();
                self.show_stage(match note {
                    Note::Failed(trouble) => SizesStage::Failed(trouble),
                    Note::Captured(lack) => SizesStage::Captured(lack),
                    Note::Nothing => SizesStage::Looking,
                });
            }
            State::Capturing { device, number, of } => {
                self.show_stage(SizesStage::Capturing { device, number, of });
            }
            State::Over => {
                if let Some(address) = &mut self.address {
                    address.close();
                }
                if let Some(sizes) = &mut self.sizes {
                    sizes.close();
                }
            }
        }
    }

    fn show_stage(&mut self, stage: SizesStage) {
        let is_unsafe = self.visiting.is_unsafe();
        if let Some(sizes) = &mut self.sizes {
            change(sizes, |view| {
                view.set_stage(stage);
                view.set_unsafe(is_unsafe);
            });
        }
    }

    /// The panel for the sizes takes the place of the one for the address.
    fn show_sizes(&mut self) {
        if self.sizes.is_some() {
            return;
        }
        let view = SizesPanel::new(self.device, self.home.1);
        let stand = Stand {
            keyboard: Keyboard::WhenClicked,
            ..stand(view.size(), self.home)
        };
        match Panel::open(view, self.kit.clone(), stand) {
            Ok(sizes) => self.sizes = Some(sizes),
            // Nobody could do anything with the page.
            Err(_) => return self.close(),
        }
        self.deaf_until = Instant::now() + double_click_time();
        if let Some(address) = &mut self.address {
            // People go on in the page, and not where they were before all this.
            address.hand_on(true);
            if let Some(window) = self.window.as_ref().filter(|_| address.is_active()) {
                window.pane.come_forward();
            }
            address.close();
        }
        self.show_place();
    }

    /// The zoom that the page has in its window at this moment.
    fn show_place(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let scale = self.home.1;
        let room = DipSize::new(scale.dip(window.room.w), scale.dip(window.room.h));
        self.show_view(view(self.device, room, NARROWEST).zoom);
    }

    fn hear_address(&mut self) {
        // Asking for the tools makes them, and then they stay for a while.
        if self.address.is_none() {
            return;
        }
        let Ok(studio) = self.kit.studio() else {
            return;
        };
        let Some(address) = &mut self.address else {
            return;
        };
        let mut seen = Change::Nothing;
        let mut wishes = Vec::new();
        while let Some(event) = address.next_event() {
            let (more, wish) = follow(address, event, &studio);
            seen = seen.and(more);
            // At once, so that what people type next comes after what they paste.
            wishes.extend(wish.and_then(|wish| help(address, wish, &studio)));
        }
        look_at(address, seen);
        for wish in wishes {
            self.grant(wish);
        }
    }

    fn grant(&mut self, wish: AddressWish) {
        match wish {
            AddressWish::Open => self.go(),
            AddressWish::Cancel if self.visiting.state() == State::Opening => {
                self.visiting.cancel();
                self.let_go();
            }
            AddressWish::Cancel => self.visiting.close(),
            AddressWish::Forget => {
                // Nothing can be deleted while the browser uses it.
                self.visiting.leave();
                self.let_go();
                self.forgetting = Some(self.browser.forget());
                if let Some(address) = &mut self.address {
                    change(address, |view| view.set_can_forget(false));
                }
            }
            // `help` did these, or they cannot be done now.
            AddressWish::Focus(_) | AddressWish::CopyWords { .. } | AddressWish::PasteWords => {}
        }
    }

    /// Forgets a window that nobody wants any more, so that the next one is not taken for it.
    fn let_go(&mut self) {
        if !self.visiting.has_window() {
            self.forget_window();
        }
    }

    fn go(&mut self) {
        let Some(address) = &mut self.address else {
            return;
        };
        self.words = address.view.words();
        match Address::parse(&self.words) {
            Err(why) => change(address, |view| view.set_stage(AddressStage::Refused(why))),
            Ok(to) => self.visiting.open(to, first_place(self.home)),
        }
    }

    fn hear_forgetting(&mut self) {
        let Some(answer) = &self.forgetting else {
            return;
        };
        let is_done = match answer.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => false,
            Ok(is_done) => is_done,
        };
        self.forgetting = None;
        let is_asking = matches!(self.visiting.state(), State::Asking(_));
        let Some(address) = self.address.as_mut().filter(|_| is_asking) else {
            return;
        };
        change(address, |view| {
            view.set_can_forget(!is_done);
            view.set_stage(if is_done {
                AddressStage::Forgotten
            } else {
                AddressStage::Failed(Trouble::Other)
            });
        });
    }

    fn run_address(&mut self, now: Instant) -> Next {
        let Some(address) = &mut self.address else {
            return Next::Wait;
        };
        let (calm, is_active) = (self.kit.preferences.calm, address.is_active());
        let (seen, next) = address.view.step(now, calm, is_active);
        look_at(address, seen);
        let next = next.sooner(address.tick(now));
        if address.is_closed() {
            self.address = None;
            return Next::Frame;
        }
        next
    }

    fn hear_sizes(&mut self, now: Instant, desk: Desk) -> Option<Told> {
        let events = self.sizes.as_mut().map(Panel::events)?;
        let mut told = None;
        for event in events {
            match event {
                PanelEvent::Chosen(command) if now >= self.deaf_until => {
                    told = self.follow_sizes(command, desk).or(told);
                }
                PanelEvent::Dismissed | PanelEvent::Closed
                    if matches!(self.visiting.state(), State::Capturing { .. }) =>
                {
                    self.visiting.cancel();
                }
                // Esc was meant for the capture that has just ended, and not for the page.
                PanelEvent::Dismissed if now < self.deaf_until => {}
                PanelEvent::Dismissed | PanelEvent::Closed => self.visiting.close(),
                _ => {}
            }
        }
        told
    }

    fn follow_sizes(&mut self, command: SizesCommand, desk: Desk) -> Option<Told> {
        match command {
            SizesCommand::Show(device) => {
                self.device = device;
                self.lay_out();
                self.visiting.show_missing();
            }
            SizesCommand::Reload => self.visiting.reload(),
            SizesCommand::CaptureOne => self.capture(&[self.device], desk),
            SizesCommand::CaptureAll if desk.room < Device::ALL.len() => return Some(Told::NoRoom),
            SizesCommand::CaptureAll => self.capture(&Device::ALL, desk),
            SizesCommand::Cancel => self.visiting.cancel(),
            SizesCommand::Close => self.visiting.close(),
        }
        None
    }

    fn capture(&mut self, devices: &[Device], desk: Desk) {
        self.copied = desk.copies;
        self.visiting.capture(devices);
    }

    fn run_sizes(&mut self, now: Instant) -> Next {
        let Some(sizes) = &mut self.sizes else {
            return Next::Wait;
        };
        let (seen, next) = sizes.view.step(now, self.kit.preferences.calm);
        look_at(sizes, seen);
        let next = next.sooner(sizes.tick(now));
        if sizes.is_closed() {
            self.sizes = None;
            return Next::Frame;
        }
        next
    }
}

impl Window {
    /// What the window has around the page, as soon as that can be seen.
    fn measure(&self, now: Instant) -> Option<Frame> {
        let place = self.pane.place()?;
        let scale = work_area(place.middle()).map_or(Scale::ONE, |(_, scale)| scale);
        if let Some(page) = self.pane.page() {
            return Some(Frame::between(place, page, scale));
        }
        // About what every such window has.
        let usual = || {
            let page = PxRect::new(8, 39, 100, 100);
            Frame::between(PxRect::new(0, 0, 116, 147), page, Scale::ONE)
        };
        (now.saturating_duration_since(self.came) > PAGE_WITHIN).then(usual)
    }
}

fn page(shot: Shot) -> Page {
    Page {
        png: shot.png.into(),
        size: shot.size,
        look: Look {
            device: shot.device,
            dpi: shot.dpi,
        },
    }
}

fn stand(size: DipSize, home: (PxRect, Scale)) -> Stand {
    Stand {
        anchor: ANCHOR,
        ..Stand::new(placing::at_the_bottom(size, home), home.1)
    }
}

/// About where the window will be. The browser wants to know that in units of the main screen.
fn first_place((free, scale): (PxRect, Scale)) -> PxRect {
    let phone = Device::Phone.size();
    let main = work_area(PxPoint::new(0, 0)).map_or(scale, |(_, scale)| scale);
    let unit = |px: i32| main.dip(px).round() as i32;
    PxRect::new(
        unit(free.middle().x) - phone.w / 2,
        unit(free.y),
        phone.w + 16,
        phone.h.min(unit(free.h)),
    )
}

/// Keeps a panel right above the window, and out of sight while the window is.
fn stay_with<V: View>(panel: &mut Panel<V>, pane: &Pane, is_hidden: bool) {
    panel.set_hidden(is_hidden);
    if is_hidden || panel.is_closing() {
        return;
    }
    if panel.is_active() {
        pane.lie_behind(panel.lowest());
    } else {
        panel.lie_on(pane.window());
    }
}

/// Draws a panel again after a change. If it takes another size, its lower edge and its middle stay.
fn change<V: View>(panel: &mut Panel<V>, change: impl FnOnce(&mut V)) {
    let before = panel.place();
    change(&mut panel.view);
    let after = panel.place();
    // A failed redraw leaves the old look, and the panel tries again by itself.
    let _ = if after.size() == before.size() {
        panel.refresh()
    } else {
        let free = work_area(before.middle()).map_or(before, |(free, _)| free);
        let x = before.middle().x - after.w / 2;
        let place = PxRect::new(x, before.bottom() - after.h, after.w, after.h);
        panel.reshape(place.kept_in(free).origin())
    };
}

fn look_at<V: View>(panel: &mut Panel<V>, seen: Change) {
    match seen {
        Change::Nothing => {}
        Change::Parts(parts) => panel.refresh_parts(&parts),
        Change::Anything => change(panel, |_| ()),
    }
}

/// Puts a panel where it stands on another screen.
fn bring_home<V: View>(panel: &mut Panel<V>, home: (PxRect, Scale)) {
    panel.move_to(home.0.middle());
    // Only there does it learn how large everything is.
    panel.settle();
    panel.move_to(placing::at_the_bottom(panel.view.size(), home));
}

/// Answers what looks different, and what is left to do.
fn follow(
    panel: &mut Panel<AddressPanel>,
    event: PanelEvent<AddressCommand>,
    studio: &Studio,
) -> (Change, Option<AddressWish>) {
    let view = &mut panel.view;
    match event {
        PanelEvent::Chosen(command) => (Change::Anything, view.choose(command, studio)),
        // With the Tab key people come to the field as to a button, and can type at once.
        PanelEvent::Focused(AddressCommand::Words) | PanelEvent::FocusedLine(_) => {
            (Change::Anything, view.choose(AddressCommand::Words, studio))
        }
        PanelEvent::Key(key) => (Change::Anything, view.key(key, studio)),
        PanelEvent::Typed(letter) => {
            view.type_words(letter.encode_utf8(&mut [0; 4]), studio);
            (Change::Anything, None)
        }
        PanelEvent::Hand { what, at, shift } => {
            let seen = view.hand(what, at, shift, studio);
            let cursor = view.cursor(at);
            panel.set_cursor(cursor);
            (seen, None)
        }
        PanelEvent::Dismissed | PanelEvent::Closed => (Change::Nothing, Some(AddressWish::Cancel)),
        _ => (Change::Nothing, None),
    }
}

/// Does what only needs the panel and the clipboard's words. Answers what is left to do.
fn help(
    panel: &mut Panel<AddressPanel>,
    wish: AddressWish,
    studio: &Studio,
) -> Option<AddressWish> {
    match wish {
        AddressWish::CopyWords { words, cut } => {
            // What did not get to the clipboard must not be gone.
            if panel.copy_words(&words).is_ok() && cut {
                panel.view.type_words("", studio);
            }
            None
        }
        AddressWish::PasteWords => {
            if let Some(words) = panel.copied_words(LONGEST_ADDRESS + 1) {
                panel.view.type_words(&words, studio);
            }
            None
        }
        AddressWish::Focus(command) => {
            panel.focus_on(command);
            None
        }
        other => Some(other),
    }
}

#[cfg(test)]
mod tests;

//! Tells people who use a screen reader, such as Narrator or NVDA, what is on a panel, and lets them
//! press its buttons.
//!
//! Everything is drawn by hand, so Windows knows nothing about the buttons. UI Automation is how a
//! program tells it. The panel writes down what is on it, as a `Scene`, and objects that Windows can
//! call at any time answer from that. What a screen reader asks for goes into the window's queue
//! like a press of the mouse. Nothing of this happens before somebody listens.

mod library;
mod provider;
mod scene;

use std::{
    cell::{Cell, OnceCell, RefCell},
    sync::Arc,
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Accessibility::{
                IRawElementProviderSimple, UIA_AutomationFocusChangedEventId, UIA_NamePropertyId,
                UIA_SelectionItem_ElementSelectedEventId, UIA_ToggleToggleStatePropertyId,
                UiaRootObjectId,
            },
            WindowsAndMessaging::WM_APP,
        },
    },
    core::BSTR,
};

use self::{
    library::Library,
    provider::{Shared, provider, toggled},
};
pub use self::{
    library::expect_screen_reader,
    scene::{Ground, Key, Note, Numbers, Role, Scene, Spoken, Thing},
};

/// The message that carries a `Request` to the window, from whatever thread it was made on.
pub const REQUEST: u32 = WM_APP + 0x51;

/// So that Windows knows which news belong together.
const NEWS: &str = "SnapKub.News";

/// What a screen reader asks for, with the number of the button that it means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Press(u32),
    /// Move the keyboard there.
    Focus(u32),
}

impl Request {
    fn pack(self) -> (WPARAM, LPARAM) {
        let (number, sort) = match self {
            Self::Press(number) => (number, 0),
            Self::Focus(number) => (number, 1),
        };
        (WPARAM(number as usize), LPARAM(sort))
    }

    /// Any program can send the message, so it can say anything.
    pub fn unpack(w: WPARAM, l: LPARAM) -> Option<Self> {
        let number = u32::try_from(w.0).ok()?;
        match l.0 {
            0 => Some(Self::Press(number)),
            1 => Some(Self::Focus(number)),
            _ => None,
        }
    }
}

/// The part of a window that answers screen readers.
#[derive(Default)]
pub struct Voice {
    speaks: OnceCell<Speaker>,
    /// The window is gone.
    is_over: Cell<bool>,
}

struct Speaker {
    shared: Arc<Shared>,
    /// The object that Windows gets for the window. It is always the same one, so that it can be
    /// taken back.
    root: IRawElementProviderSimple,
    /// What people were told last has the keyboard.
    focus: Cell<Option<Key>>,
    /// What they have heard, as long as it is true.
    news: RefCell<Vec<String>>,
}

impl Voice {
    /// Answers `WM_GETOBJECT`. `None` leaves the message to Windows.
    pub fn answer(&self, window: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if l.0 as i32 != UiaRootObjectId || self.is_over.get() {
            return None;
        }
        let library = library::load()?;
        Some(library.answer(window, w, l, &self.speaker(window).root))
    }

    /// Somebody may look at the panel or wait to hear from it, so it has to write down what it shows.
    pub fn is_wanted(&self) -> bool {
        !self.is_over.get()
            && (self.speaks.get().is_some() || library::loaded().is_some_and(Library::is_heard))
    }

    fn speaker(&self, window: HWND) -> &Speaker {
        self.speaks.get_or_init(|| {
            let shared = Shared::new(window);
            Speaker {
                root: provider(&shared, None),
                shared,
                focus: Cell::default(),
                news: RefCell::default(),
            }
        })
    }

    /// The panel looks like this now. `news` is what people should hear of without asking, as long
    /// as it is true. They hear each of them once.
    pub fn show(&self, window: HWND, scene: Scene, news: Vec<String>) {
        let speaker = self.speaker(window);
        let scene = Arc::new(scene);
        let before = speaker.shared.show(scene.clone()).unwrap_or_default();
        if let Some(library) = library::loaded().filter(|l| l.is_heard()) {
            speaker.tell(library, &before, &scene, news);
        }
    }

    /// The window is going. Whoever still holds one of its objects only gets errors from now on.
    pub fn end(&self, window: HWND) {
        self.is_over.set(true);
        if let Some(speaker) = self.speaks.get() {
            speaker.shared.end();
            if let Some(library) = library::loaded() {
                // There is nothing left to do when this fails. The objects answer with errors anyway.
                let _ = library.forget(window, &speaker.root);
            }
        }
    }
}

impl Speaker {
    /// Says what changed for people. Nothing that only moves is told: a place can change with every
    /// frame. Windows may come back with questions meanwhile, so nothing is held or borrowed here.
    fn tell(&self, library: &Library, before: &Scene, now: &Scene, news: Vec<String>) {
        for new in now.things.iter().filter(|t| t.role != Role::Words) {
            if let Some(old) = before.find(new.key) {
                self.tell_change(library, old, new, now.focus == Some(new.key));
            }
        }
        if self.focus.replace(now.focus) != now.focus && now.is_active {
            let provider = provider(&self.shared, now.focus);
            library.tell(&provider, UIA_AutomationFocusChangedEventId);
        }
        let heard = self.news.replace(news.clone());
        let fresh: Vec<String> = news.into_iter().filter(|n| !heard.contains(n)).collect();
        if !fresh.is_empty() {
            library.tell_news(&self.root, &fresh.join(" "), NEWS);
        }
    }

    fn tell_change(&self, library: &Library, old: &Thing, new: &Thing, has_keyboard: bool) {
        let provider = || provider(&self.shared, Some(new.key));
        match (old.role, new.role) {
            (Role::Switch(was), Role::Switch(is)) if was != is => {
                let states = [was, is].map(|on| toggled(on).0.into());
                library.tell_change(&provider(), UIA_ToggleToggleStatePropertyId, states);
            }
            (Role::Choice(false), Role::Choice(true)) => {
                library.tell(&provider(), UIA_SelectionItem_ElementSelectedEventId);
            }
            _ => {}
        }
        // Only where people are, or a picture that moves up would rename all that are behind it.
        if has_keyboard && old.name != new.name {
            let names = [&old.name, &new.name].map(|name| BSTR::from(name).into());
            library.tell_change(&provider(), UIA_NamePropertyId, names);
        }
    }
}

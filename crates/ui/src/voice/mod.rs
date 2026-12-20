//! Tells people who use a screen reader, such as Narrator or NVDA, what is on a panel, and lets them
//! press its buttons.
//!
//! Everything is drawn by hand, so Windows knows nothing about the buttons. UI Automation is how a
//! program tells it. The panel writes down what is on it, as a `Scene`, and objects that Windows can
//! call at any time answer from that. What a screen reader asks for goes into the window's queue
//! like a press of the mouse. Nothing of this happens before somebody listens.

mod herald;
mod library;
mod provider;
mod request;
mod scene;
#[cfg(test)]
mod tests;

use std::{
    cell::{Cell, OnceCell, RefCell},
    sync::Arc,
};

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::Accessibility::{IRawElementProviderSimple, UiaRootObjectId},
};

use self::{
    herald::{Event, What},
    library::Library,
    provider::{Shared, provider},
};
pub use self::{
    library::expect_screen_reader,
    request::Request,
    scene::{Ground, Key, Note, Numbers, Role, Scene, Spoken, Thing},
};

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

    /// What a screen reader asks for with this message, if it is one of those.
    pub fn request(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<Request> {
        self.speaks.get()?.shared.post.open(message, w, l)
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
        if library::loaded().is_some_and(Library::is_heard) {
            herald::tell(speaker.changes(&before, &scene, news));
        }
    }

    /// What is still true is news once more, for somebody who came too late for it.
    pub fn repeat_news(&self) {
        if let Some(speaker) = self.speaks.get() {
            speaker.news.take();
        }
    }

    /// The window is going. Whoever still holds one of its objects only gets errors from now on.
    pub fn end(&self, window: HWND) {
        self.is_over.set(true);
        let Some(speaker) = self.speaks.get() else {
            return;
        };
        if let Some(library) = library::loaded() {
            library.forget(window);
            // The library asks an object who it is before it lets go of it, so they answer until
            // this is done. Otherwise it would keep all that a client still holds.
            for part in speaker.shared.farewell() {
                library.disconnect(&part);
            }
            library.disconnect(&speaker.root);
        }
        speaker.shared.end();
    }
}

impl Speaker {
    /// What people should hear of. Nothing that only moves is told: a place can change with every
    /// frame.
    fn changes(&self, before: &Scene, now: &Scene, news: Vec<String>) -> Vec<Event> {
        let event = |to, what| Event {
            shared: self.shared.clone(),
            to,
            what,
        };
        let heard = self.news.replace(news.clone());
        let fresh: Vec<String> = news.into_iter().filter(|n| !heard.contains(n)).collect();
        let mut all = Vec::new();
        for new in now.things.iter().filter(|t| t.role != Role::Words) {
            if let Some(old) = before.find(new.key) {
                // Where the keyboard comes to only now, people hear the name anyway.
                let had_keyboard = [before, now].iter().all(|s| s.focus == Some(new.key));
                let is_heard = !had_keyboard || fresh.contains(&new.name);
                let changes = changes_of(old, new, is_heard).into_iter().flatten();
                all.extend(changes.map(|what| event(Some(new.key), what)));
            }
        }
        if self.focus.replace(now.focus) != now.focus && now.is_active {
            all.push(event(now.focus, What::GotKeyboard));
        }
        if !fresh.is_empty() {
            all.push(event(None, What::News(fresh.join(" "))));
        }
        all
    }
}

/// `is_heard` says that nobody has to be told of another name: people are somewhere else, or they hear
/// the name in another way. A picture that moves up would rename all that are behind it.
fn changes_of(old: &Thing, new: &Thing, is_heard: bool) -> [Option<What>; 2] {
    let state = match (old.role, new.role) {
        (Role::Switch(was), Role::Switch(on)) if was != on => Some(What::Switched { on }),
        (Role::Choice(false), Role::Choice(true)) => Some(What::Picked),
        _ => None,
    };
    let is_renamed = !is_heard && old.name != new.name;
    let name = is_renamed.then(|| What::Renamed {
        from: old.name.clone(),
        to: new.name.clone(),
    });
    [state, name]
}

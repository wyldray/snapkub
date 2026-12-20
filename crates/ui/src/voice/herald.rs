//! Tells clients what has changed, from a thread of its own. Windows waits up to two seconds for a
//! client that hangs, again with every event, and a panel must never wait with it.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
};

use windows::{
    Win32::UI::Accessibility::{
        UIA_AutomationFocusChangedEventId, UIA_NamePropertyId,
        UIA_SelectionItem_ElementSelectedEventId, UIA_ToggleToggleStatePropertyId,
    },
    core::BSTR,
};

use super::{
    library::{self, Library},
    provider::{Shared, provider, toggled},
    scene::Key,
};

/// So that Windows knows which news belong together.
const NEWS: &str = "SnapKub.News";

/// How much may wait to be told. This only fills up while a client hangs, and then people hear nothing
/// of what is oldest: how things are now matters more.
const MOST_WAITING: usize = 16;

/// The calls into Windows need no more than this.
const STACK: usize = 256 * 1024;

/// Something that happened, and to what. The words may be private, so nothing prints them.
pub struct Event {
    pub shared: Arc<Shared>,
    /// `None` is the panel itself.
    pub to: Option<Key>,
    pub what: What,
}

pub enum What {
    GotKeyboard,
    Picked,
    Switched { on: bool },
    Renamed { from: String, to: String },
    News(String),
}

static WAITING: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static CAME: Condvar = Condvar::new();

/// Comes back at once. What happened at the same time is told one after the other.
pub fn tell(events: Vec<Event>) {
    static HAS_STARTED: OnceLock<bool> = OnceLock::new();
    if events.is_empty() || !HAS_STARTED.get_or_init(start) {
        return;
    }
    let mut waiting = waiting();
    for event in events {
        add(&mut waiting, event);
    }
    drop(waiting);
    CAME.notify_one();
}

fn waiting() -> MutexGuard<'static, VecDeque<Event>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn add(waiting: &mut VecDeque<Event>, event: Event) {
    let moves_keyboard = |event: &Event| matches!(event.what, What::GotKeyboard);
    if moves_keyboard(&event) {
        // There is one keyboard, so where it was before does not matter any more.
        waiting.retain(|before| !moves_keyboard(before));
    }
    if waiting.len() == MOST_WAITING {
        waiting.pop_front();
    }
    waiting.push_back(event);
}

/// The thread lives as long as the program. It sleeps while there is nothing to tell.
fn start() -> bool {
    let herald = thread::Builder::new().name("herald".to_owned());
    herald.stack_size(STACK).spawn(work).is_ok()
}

fn work() {
    loop {
        let event = next();
        if let Some(library) = library::loaded() {
            event.tell(library);
        }
    }
}

/// Waits for something to tell. Nobody else has to wait while it is told.
fn next() -> Event {
    let mut waiting = waiting();
    loop {
        if let Some(event) = waiting.pop_front() {
            return event;
        }
        waiting = CAME.wait(waiting).unwrap_or_else(PoisonError::into_inner);
    }
}

impl Event {
    /// The object answers with an error if its window has gone, and nothing is told then.
    fn tell(self, library: &Library) {
        let at = provider(&self.shared, self.to);
        match self.what {
            What::GotKeyboard => library.tell(&at, UIA_AutomationFocusChangedEventId),
            What::Picked => library.tell(&at, UIA_SelectionItem_ElementSelectedEventId),
            What::Switched { on } => {
                let states = [!on, on].map(|on| toggled(on).0.into());
                library.tell_change(&at, UIA_ToggleToggleStatePropertyId, states);
            }
            What::Renamed { from, to } => {
                let names = [from, to].map(|name| BSTR::from(&name).into());
                library.tell_change(&at, UIA_NamePropertyId, names);
            }
            What::News(words) => library.tell_news(&at, &words, NEWS),
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::HWND;

    use super::*;

    fn event(to: u32, what: What) -> Event {
        Event {
            shared: Shared::new(HWND::default()),
            to: Some(Key::Button(to)),
            what,
        }
    }

    fn added(events: impl IntoIterator<Item = Event>) -> Vec<Option<Key>> {
        let mut waiting = VecDeque::new();
        for event in events {
            add(&mut waiting, event);
        }
        waiting.into_iter().map(|event| event.to).collect()
    }

    #[test]
    fn people_hear_where_the_keyboard_is_and_not_where_it_was() {
        let heard = added([
            event(1, What::GotKeyboard),
            event(2, What::Picked),
            event(3, What::GotKeyboard),
        ]);
        assert_eq!(heard, [2, 3].map(|n| Some(Key::Button(n))));
    }

    #[test]
    fn what_is_oldest_gives_way_when_too_much_waits() {
        let most = u32::try_from(MOST_WAITING).unwrap();
        let heard = added((0..most + 3).map(|n| event(n, What::Picked)));
        let expected: Vec<_> = (3..most + 3).map(|n| Some(Key::Button(n))).collect();
        assert_eq!(heard, expected);
    }
}

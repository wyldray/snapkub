//! Tells clients what has changed, from a thread of its own. Windows waits up to two seconds for a
//! client that hangs, again with every event, and a panel must never wait with it.

use std::{
    sync::{
        Arc, OnceLock,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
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

/// How much may wait to be told. People hear nothing of the rest, but then they hear nothing at all:
/// this only fills up while a client hangs.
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

/// Comes back at once. What happened at the same time is told one after the other.
pub fn tell(events: Vec<Event>) {
    static HERALD: OnceLock<Option<SyncSender<Vec<Event>>>> = OnceLock::new();
    if events.is_empty() {
        return;
    }
    if let Some(herald) = HERALD.get_or_init(start) {
        let _ = herald.try_send(events);
    }
}

/// The thread lives as long as the program. It sleeps while there is nothing to tell.
fn start() -> Option<SyncSender<Vec<Event>>> {
    let (send, events) = sync_channel(MOST_WAITING);
    let herald = thread::Builder::new().name("herald".to_owned());
    let started = herald.stack_size(STACK).spawn(move || work(&events));
    started.ok().map(|_| send)
}

fn work(events: &Receiver<Vec<Event>>) {
    for event in events.iter().flatten() {
        if let Some(library) = library::loaded() {
            event.tell(library);
        }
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

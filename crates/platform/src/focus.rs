//! Who has the keyboard, and where people were typing before a window of ours took it.

use std::cell::Cell;

use windows::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow,
    },
};

/// How many places to remember. The latest ones may be gone when the keyboard goes back, such as a
/// menu or a file dialog.
const PLACES: usize = 4;

thread_local! {
    /// Where people were typing, the latest place first. One trail for all windows, so that each
    /// finds its way back no matter in which order they come and go. They share a thread.
    static TRAIL: Cell<[Option<HWND>; PLACES]> = const { Cell::new([None; PLACES]) };
}

/// The place where people type at this moment is one to come back to. Has to be called before a
/// window of ours takes the keyboard, and after it has lost it to another program.
pub fn remember() {
    let here = active();
    if here.is_invalid() {
        return;
    }
    let older = TRAIL.get().into_iter().flatten().filter(|w| *w != here);
    let mut trail = [None; PLACES];
    for (place, window) in trail.iter_mut().zip(std::iter::once(here).chain(older)) {
        *place = Some(window);
    }
    TRAIL.set(trail);
}

/// Gives the keyboard back to where people were typing before. Does nothing if they have already
/// moved on to another program themselves.
pub fn go_back() {
    let here = active();
    if !is_ours(here) {
        return;
    }
    let mut trail = TRAIL.get().into_iter().flatten();
    if let Some(window) = trail.find(|w| *w != here && is_seen(*w)) {
        activate(window);
    }
}

/// Gives `window` the keyboard. `false` when Windows keeps it where it is.
pub fn take(window: HWND) -> bool {
    activate(window);
    is_on(window)
}

/// Whether people are working in `window` right now.
pub fn is_on(window: HWND) -> bool {
    active() == window
}

fn active() -> HWND {
    #[cfg(feature = "stage")]
    if let Some(window) = pretence::active() {
        return window;
    }
    // SAFETY: takes no arguments.
    unsafe { GetForegroundWindow() }
}

fn activate(window: HWND) {
    #[cfg(feature = "stage")]
    if pretence::activate(window) {
        return;
    }
    // SAFETY: a window that is gone by now only reports an error.
    unsafe {
        let _ = SetForegroundWindow(window);
    }
}

fn is_seen(window: HWND) -> bool {
    #[cfg(feature = "stage")]
    if pretence::active().is_some() {
        return pretence::is_there(window);
    }
    // SAFETY: a window that is gone by now only gives `false`.
    unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
}

pub(crate) fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: `process` outlives the call and stays 0 for a window that is gone.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

/// Windows gives no window on the stage the keyboard, so tests say who has it.
#[cfg(feature = "stage")]
pub(crate) mod pretence {
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;

    use super::{Cell, HWND};

    thread_local! {
        static ACTIVE: Cell<Option<HWND>> = const { Cell::new(None) };
    }

    /// `None` ends the pretence.
    pub fn set(window: Option<HWND>) {
        ACTIVE.set(window);
    }

    pub fn active() -> Option<HWND> {
        ACTIVE.get()
    }

    /// `false` without a pretence.
    pub fn activate(window: HWND) -> bool {
        let pretends = active().is_some();
        if pretends {
            set(Some(window));
        }
        pretends
    }

    pub fn is_there(window: HWND) -> bool {
        // SAFETY: a window that is gone only gives `false`.
        unsafe { IsWindow(Some(window)) }.as_bool()
    }
}

//! Remembers where people were typing, so the keyboard can go back there.

use windows::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow,
    },
};

#[derive(Clone, Copy, Debug)]
pub struct Focus(HWND);

impl Focus {
    /// `None` when no window that people can see has the keyboard.
    pub fn now() -> Option<Self> {
        Some(Self(active())).filter(|focus| focus.is_seen())
    }

    fn is_seen(&self) -> bool {
        // SAFETY: a window that is gone by now only gives `false`.
        unsafe { IsWindowVisible(self.0) }.as_bool()
    }

    /// Does nothing if people have already moved on to another program themselves.
    pub fn give_back(self) {
        if is_ours(active()) {
            // SAFETY: a window that is gone by now only reports an error.
            unsafe {
                let _ = SetForegroundWindow(self.0);
            }
        }
    }
}

/// The way back to where people were typing, for a window of ours that they can also leave and come
/// back to.
#[derive(Clone, Copy, Debug, Default)]
pub struct WayBack {
    first: Option<Focus>,
    latest: Option<Focus>,
}

impl WayBack {
    /// Has to be called before the window takes the keyboard.
    pub fn here() -> Self {
        Self {
            first: Focus::now(),
            latest: None,
        }
    }

    /// People went on to another window, and may come back from there.
    pub fn left(&mut self) {
        self.first = self.end();
        self.latest = Focus::now();
    }

    /// Gives the keyboard back.
    pub fn go(self) {
        if let Some(end) = self.end() {
            end.give_back();
        }
    }

    /// What is gone by now, such as a file dialog, leads nowhere.
    fn end(self) -> Option<Focus> {
        let places = [self.latest, self.first];
        places.into_iter().flatten().find(Focus::is_seen)
    }
}

/// Gives `window` the keyboard. `false` when Windows keeps it where it is.
pub fn take(window: HWND) -> bool {
    // SAFETY: a window that is gone by now only reports an error.
    unsafe {
        let _ = SetForegroundWindow(window);
    }
    is_on(window)
}

/// Whether people are working in `window` right now.
pub fn is_on(window: HWND) -> bool {
    active() == window
}

fn active() -> HWND {
    // SAFETY: takes no arguments.
    unsafe { GetForegroundWindow() }
}

fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: `process` outlives the call and stays 0 for a window that is gone.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

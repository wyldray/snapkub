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
        let window = active();
        // SAFETY: a window that is gone by now only gives `false`.
        let is_seen = unsafe { IsWindowVisible(window) }.as_bool();
        is_seen.then_some(Self(window))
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

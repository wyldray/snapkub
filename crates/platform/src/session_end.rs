//! Keeps Windows from signing people out while they would lose something.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy},
        UI::WindowsAndMessaging::ENDSESSION_CRITICAL,
    },
    core::HSTRING,
};

/// As long as it lives Windows shows people why `window` does not let it end. The window has to
/// answer `WM_QUERYENDSESSION` with no as well.
pub struct Objection(HWND);

impl Objection {
    pub fn new(window: HWND, why: &str) -> Self {
        // SAFETY: the words outlive the call. Without them people only see the app's name.
        unsafe {
            let _ = ShutdownBlockReasonCreate(window, &HSTRING::from(why));
        }
        Self(window)
    }
}

impl Drop for Objection {
    fn drop(&mut self) {
        // SAFETY: a window that is gone by now only reports an error.
        unsafe {
            let _ = ShutdownBlockReasonDestroy(self.0);
        }
    }
}

/// Windows ends in any case, so saying no would only take time. `l` comes with
/// `WM_QUERYENDSESSION`.
pub fn is_certain(l: LPARAM) -> bool {
    l.0 as u32 & ENDSESSION_CRITICAL != 0
}

//! Which window lies above which.

use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, IsWindowVisible, WS_EX_TOPMOST,
    },
};

/// More windows than there ever are. The order can change while we go through it.
const MOST: usize = 10_000;

/// The next window above this one that is there for people to see. Windows and programs have many more that
/// nobody sees, such as the ones for typing, which go along with the window that they belong to.
pub fn above(window: HWND) -> Option<HWND> {
    // SAFETY: plain questions. A window that is gone gives an error.
    let next = |at: HWND| unsafe { GetWindow(at, GW_HWNDPREV) }.ok();
    // SAFETY: as above.
    let is_seen = |at: &HWND| unsafe { IsWindowVisible(*at) }.as_bool();
    std::iter::successors(next(window), |at| next(*at))
        .take(MOST)
        .find(is_seen)
}

/// Whether it lies above all ordinary windows.
pub fn is_on_top(window: HWND) -> bool {
    // SAFETY: a plain question. A window that is gone gives 0.
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    style as u32 & WS_EX_TOPMOST.0 != 0
}

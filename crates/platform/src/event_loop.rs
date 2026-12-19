//! The one loop everything runs on. It sleeps until something happens.

use std::time::Duration;

use windows::Win32::{
    Graphics::Dwm::DwmFlush,
    System::Threading::INFINITE,
    UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
        PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_QUIT,
    },
};

/// What to do once all waiting messages are handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Sleep until a message comes.
    Wait,
    /// Sleep until a message comes or this much time passes.
    WaitFor(Duration),
    /// Something is moving: go on with the next screen refresh.
    Frame,
    Quit,
}

impl Next {
    /// Whichever comes first.
    pub fn sooner(self, other: Self) -> Self {
        match (self, other) {
            (Self::Quit, _) | (_, Self::Quit) => Self::Quit,
            (Self::Frame, _) | (_, Self::Frame) => Self::Frame,
            (Self::WaitFor(a), Self::WaitFor(b)) => Self::WaitFor(a.min(b)),
            (Self::Wait, x) | (x, Self::Wait) => x,
        }
    }
}

pub fn run(mut turn: impl FnMut() -> Next) {
    loop {
        if !empty_queue() {
            return;
        }
        let wait = match turn() {
            Next::Quit => return,
            Next::Frame => {
                // SAFETY: takes no arguments. It returns after the next refresh.
                if unsafe { DwmFlush() }.is_ok() {
                    continue;
                }
                16
            }
            Next::Wait => INFINITE,
            Next::WaitFor(d) => u32::try_from(d.as_millis()).unwrap_or(INFINITE).max(1),
        };
        // SAFETY: waits on messages only, with no handles.
        unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}

/// `false` when Windows asks this thread to end.
fn empty_queue() -> bool {
    let mut m = MSG::default();
    // SAFETY: `m` is filled before it is used.
    unsafe {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            if m.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_urgent_wish_wins() {
        let ms = |n| Next::WaitFor(Duration::from_millis(n));
        assert_eq!(Next::Wait.sooner(ms(9)), ms(9));
        assert_eq!(ms(9).sooner(ms(4)), ms(4));
        assert_eq!(ms(4).sooner(Next::Frame), Next::Frame);
        assert_eq!(Next::Frame.sooner(Next::Quit), Next::Quit);
    }
}

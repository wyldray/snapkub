//! How a wish of a screen reader gets to the window, from whatever thread it is made on.
//!
//! It is a message in the window's queue. Until it gets there the window can close, and Windows can
//! give its handle to another window, even to one of another program. So the message has a number
//! that means nothing else to anybody, and it says which window it is for.

use std::{collections::hash_map::RandomState, hash::BuildHasher, sync::OnceLock};

use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::{PostMessageW, RegisterWindowMessageW},
    },
    core::{Result, w},
};

/// What a screen reader asks for, with the number of the button that it means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Press(u32),
    /// Move the keyboard there.
    Focus(u32),
    /// Move the keyboard to the line with this number, counted from 0.
    Line(u32),
    /// Somebody new listens, and has not heard yet what is news.
    Again,
    Close,
}

/// How far the number is moved to make room for what is asked.
const ROOM: u32 = 3;

impl Request {
    fn pack(self) -> Option<LPARAM> {
        let (number, sort) = match self {
            Self::Press(number) => (number, 0),
            Self::Focus(number) => (number, 1),
            Self::Line(number) => (number, 2),
            Self::Again => (0, 3),
            Self::Close => (0, 4),
        };
        isize::try_from(i64::from(number) << ROOM | sort)
            .ok()
            .map(LPARAM)
    }

    fn unpack(l: LPARAM) -> Option<Self> {
        let number = u32::try_from(l.0 >> ROOM).ok()?;
        let request = match l.0 & ((1 << ROOM) - 1) {
            0 => Self::Press(number),
            1 => Self::Focus(number),
            2 => Self::Line(number),
            3 => Self::Again,
            4 => Self::Close,
            _ => return None,
        };
        Some(request)
    }
}

/// The way to one window.
pub struct Post {
    /// A number, because a handle may not go to another thread.
    window: usize,
    message: u32,
    /// No other window has the same, and neither does one that gets the handle later.
    token: usize,
}

impl Post {
    pub fn new(window: HWND) -> Self {
        Self {
            window: window.0 as usize,
            message: message(),
            token: RandomState::new().hash_one(window.0 as usize) as usize,
        }
    }

    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// Puts a request into the window's queue, and does not wait for what comes of it.
    pub fn send(&self, request: Request) -> Result<()> {
        let l = request.pack().filter(|_| self.message != 0).ok_or(E_FAIL)?;
        // SAFETY: the message carries two numbers. A window that is gone only makes the call fail.
        unsafe { PostMessageW(Some(self.window()), self.message, WPARAM(self.token), l) }
    }

    /// The request in a message, if it is one and meant for this window. Any program can send
    /// messages, so they can say anything.
    pub fn open(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<Request> {
        let is_ours = message != 0 && message == self.message && w.0 == self.token;
        is_ours.then(|| Request::unpack(l)).flatten()
    }
}

/// The same number everywhere until the computer restarts, and 0 if Windows has none left.
fn message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name is a constant.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SnapKub.Asked")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: Request = Request::Focus(0);

    fn post() -> Post {
        Post::new(HWND::default())
    }

    #[test]
    fn every_request_arrives_as_it_was_sent() {
        let post = post();
        for number in [0, 1, 7, u32::MAX] {
            for request in [
                Request::Press(number),
                Request::Focus(number),
                Request::Line(number),
                Request::Again,
                Request::Close,
            ] {
                let l = request.pack().unwrap();
                let arrived = post.open(post.message, WPARAM(post.token), l);
                assert_eq!(arrived, Some(request));
            }
        }
    }

    #[test]
    fn a_window_only_opens_what_is_meant_for_it() {
        let (post, later) = (post(), post());
        let l = OTHER.pack().unwrap();
        assert_eq!(later.open(post.message, WPARAM(post.token), l), None);
        assert_eq!(post.open(post.message, WPARAM(0), l), None);
        assert_eq!(post.open(post.message + 1, WPARAM(post.token), l), None);
        assert_eq!(post.open(0, WPARAM(post.token), l), None);
    }

    #[test]
    fn a_message_can_say_anything() {
        let post = post();
        for l in [
            isize::MIN,
            isize::MIN + 1,
            -2,
            -1,
            5,
            7,
            1 << 35,
            isize::MAX - 1,
            isize::MAX,
        ] {
            assert_eq!(post.open(post.message, WPARAM(post.token), LPARAM(l)), None);
        }
    }
}

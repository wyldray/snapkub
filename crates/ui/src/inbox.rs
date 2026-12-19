//! Turns window messages into a queue of plain inputs. The main loop empties it between messages,
//! so nothing ever runs in the middle of something else.

use std::{cell::RefCell, collections::VecDeque};

use domain::geometry::PxPoint;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{
                GetKeyState, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_MENU,
                VK_SHIFT, VK_SNAPSHOT,
            },
            WindowsAndMessaging::{
                HTCLIENT, LoadCursorW, MA_NOACTIVATE, SetCursor, WA_INACTIVE, WM_ACTIVATE,
                WM_CAPTURECHANGED, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
                WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
                WM_SYSKEYDOWN,
            },
        },
    },
    core::PCWSTR,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    /// Windows' number for the key.
    pub code: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// Points are pixels from the window's own top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Move(PxPoint),
    Leave,
    Press(PxPoint),
    Release(PxPoint),
    RightClick,
    Key(KeyPress),
    /// Another window took the mouse away in the middle of a press.
    Interrupted,
    /// Another window became the active one.
    Deactivated,
    Close,
    Uncovered,
}

pub struct Inbox {
    queue: RefCell<VecDeque<Input>>,
    cursor: PCWSTR,
    /// Clicking the window does not make it the active one.
    quiet: bool,
}

impl Inbox {
    pub fn new(cursor: PCWSTR, quiet: bool) -> Self {
        Self {
            queue: RefCell::default(),
            cursor,
            quiet,
        }
    }

    pub fn next(&self) -> Option<Input> {
        self.queue.borrow_mut().pop_front()
    }

    fn put(&self, input: Input) {
        let mut queue = self.queue.borrow_mut();
        // Only the newest position matters.
        if let (Input::Move(_), Some(last @ Input::Move(_))) = (input, queue.back_mut()) {
            *last = input;
        } else {
            queue.push_back(input);
        }
    }
}

impl platform::window::Handler for Inbox {
    fn handle(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let input = match message {
            WM_MOUSEMOVE => {
                tell_when_left(window);
                Input::Move(point(l))
            }
            WM_MOUSELEAVE => Input::Leave,
            WM_LBUTTONDOWN => Input::Press(point(l)),
            WM_LBUTTONUP => Input::Release(point(l)),
            WM_RBUTTONUP => Input::RightClick,
            WM_KEYDOWN => Input::Key(pressed(w)),
            WM_SYSKEYDOWN => {
                self.put(Input::Key(pressed(w)));
                // Windows still has to see these, or Alt+F4 would stop working.
                return None;
            }
            // Print Screen never reports being pressed, only being let go.
            WM_KEYUP if w.0 == usize::from(VK_SNAPSHOT.0) => Input::Key(pressed(w)),
            WM_CAPTURECHANGED => Input::Interrupted,
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => Input::Deactivated,
            WM_CLOSE => Input::Close,
            WM_PAINT => {
                self.put(Input::Uncovered);
                return None;
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_MOUSEACTIVATE if self.quiet => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_SETCURSOR if l.0 as u32 & 0xffff == HTCLIENT => {
                // SAFETY: the cursor is one of Windows' own, named by a constant.
                unsafe { SetCursor(LoadCursorW(None, self.cursor).ok()) };
                return Some(LRESULT(1));
            }
            _ => return None,
        };
        self.put(input);
        Some(LRESULT(0))
    }
}

/// Positions are signed: the pointer can be above or left of a window that holds the mouse.
fn point(l: LPARAM) -> PxPoint {
    let half = |v: isize| i32::from(v as u16 as i16);
    PxPoint::new(half(l.0), half(l.0 >> 16))
}

fn pressed(w: WPARAM) -> KeyPress {
    // SAFETY: only reads the keyboard state that belongs to the current message.
    let held = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    KeyPress {
        code: w.0 as u16,
        ctrl: held(VK_CONTROL.0),
        alt: held(VK_MENU.0),
        shift: held(VK_SHIFT.0),
    }
}

fn tell_when_left(window: HWND) {
    let mut wish = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    // SAFETY: the structure is complete and outlives the call.
    unsafe {
        let _ = TrackMouseEvent(&mut wish);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::IDC_ARROW;

    #[test]
    fn positions_left_of_the_window_are_negative() {
        let l = LPARAM(((-5i16 as u16 as isize) << 16) | (-300i16 as u16 as isize));
        assert_eq!(point(l), PxPoint::new(-300, -5));
    }

    #[test]
    fn a_burst_of_moves_becomes_one_but_never_passes_a_press() {
        let inbox = Inbox::new(IDC_ARROW, false);
        let at = |x| PxPoint::new(x, 0);
        for i in [
            Input::Move(at(1)),
            Input::Move(at(2)),
            Input::Press(at(2)),
            Input::Move(at(3)),
        ] {
            inbox.put(i);
        }
        let all: Vec<Input> = std::iter::from_fn(|| inbox.next()).collect();
        assert_eq!(
            all,
            [Input::Move(at(2)), Input::Press(at(2)), Input::Move(at(3))]
        );
    }
}

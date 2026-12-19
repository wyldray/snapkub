//! Turns window messages into a queue of plain inputs. The main loop empties it between messages,
//! so nothing ever runs in the middle of something else.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use domain::geometry::PxPoint;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{
                GetKeyState, MOD_ALT, MOD_CONTROL, MOD_SHIFT, ReleaseCapture, SetCapture,
                TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_MENU, VK_SHIFT,
                VK_SNAPSHOT,
            },
            WindowsAndMessaging::{
                HTCLIENT, LoadCursorW, MA_NOACTIVATE, SetCursor, WA_INACTIVE, WHEEL_DELTA,
                WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN,
                WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
                WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN,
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
    /// The key was already down and Windows is repeating it.
    pub repeat: bool,
}

/// Points are pixels from the inbox's origin: the window's own top left corner, unless the windows
/// share a queue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Move(PxPoint),
    Leave,
    Press(PxPoint),
    Release(PxPoint),
    RightClick,
    /// How many notches the wheel turned, away from people being more.
    Wheel(f32),
    Key(KeyPress),
    /// Another window took the mouse away in the middle of a press.
    Interrupted,
    /// Another window became the active one.
    Deactivated,
    Close,
}

/// What happened, oldest first. Windows that share one keep the order of events between them.
#[derive(Default)]
pub struct Queue(RefCell<VecDeque<Input>>);

pub struct Inbox {
    queue: Rc<Queue>,
    /// Added to every point.
    origin: PxPoint,
    cursor: PCWSTR,
    /// Clicking the window does not make it the active one.
    quiet: bool,
    /// The window asked for the mouse and did not let go of it yet.
    holding: Cell<bool>,
    uncovered: Cell<bool>,
}

impl Queue {
    pub fn next(&self) -> Option<Input> {
        self.0.borrow_mut().pop_front()
    }

    fn put(&self, input: Input) {
        let mut queue = self.0.borrow_mut();
        // Only the newest position matters.
        if let (Input::Move(_), Some(last @ Input::Move(_))) = (input, queue.back_mut()) {
            *last = input;
        } else {
            queue.push_back(input);
        }
    }
}

impl Inbox {
    pub fn new(cursor: PCWSTR, quiet: bool) -> Self {
        Self::sharing(Rc::default(), PxPoint::default(), cursor, quiet)
    }

    /// For one of several windows that act as one. `origin` is where the window stands.
    pub fn sharing(queue: Rc<Queue>, origin: PxPoint, cursor: PCWSTR, quiet: bool) -> Self {
        Self {
            queue,
            origin,
            cursor,
            quiet,
            holding: Cell::new(false),
            uncovered: Cell::new(false),
        }
    }

    pub fn next(&self) -> Option<Input> {
        self.queue.next()
    }

    /// The mouse stays with `window` until `let_mouse_go`, wherever it moves.
    pub fn hold_mouse(&self, window: HWND) {
        self.holding.set(true);
        // SAFETY: a window that is gone only makes the call fail.
        unsafe { SetCapture(window) };
    }

    /// Letting go is not an interruption, so the window hears nothing about it.
    pub fn let_mouse_go(&self) {
        if self.holding.replace(false) {
            // SAFETY: not having the mouse any more is fine.
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    /// Windows lost a part of the window's picture since the last call.
    pub fn take_uncovered(&self) -> bool {
        self.uncovered.take()
    }

    fn point(&self, l: LPARAM) -> PxPoint {
        let p = point(l);
        PxPoint::new(p.x + self.origin.x, p.y + self.origin.y)
    }
}

impl platform::window::Handler for Inbox {
    fn handle(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let input = match message {
            WM_MOUSEMOVE => {
                tell_when_left(window);
                Input::Move(self.point(l))
            }
            WM_MOUSELEAVE => Input::Leave,
            WM_LBUTTONDOWN => Input::Press(self.point(l)),
            WM_LBUTTONUP => Input::Release(self.point(l)),
            WM_RBUTTONUP => Input::RightClick,
            WM_MOUSEWHEEL => {
                Input::Wheel(f32::from((w.0 >> 16) as u16 as i16) / WHEEL_DELTA as f32)
            }
            WM_KEYDOWN => Input::Key(pressed(w, l)),
            WM_SYSKEYDOWN => {
                self.queue.put(Input::Key(pressed(w, l)));
                // Windows still has to see these, or Alt+F4 would stop working.
                return None;
            }
            // Print Screen never reports being pressed, only being let go.
            WM_KEYUP if w.0 == usize::from(VK_SNAPSHOT.0) => Input::Key(KeyPress {
                repeat: false,
                ..pressed(w, l)
            }),
            WM_HOTKEY => Input::Key(borrowed(l)),
            WM_CAPTURECHANGED if self.holding.replace(false) => Input::Interrupted,
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => Input::Deactivated,
            WM_CLOSE => Input::Close,
            WM_PAINT => {
                self.uncovered.set(true);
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
        self.queue.put(input);
        Some(LRESULT(0))
    }
}

/// Positions are signed: the pointer can be above or left of a window that holds the mouse.
fn point(l: LPARAM) -> PxPoint {
    let half = |v: isize| i32::from(v as u16 as i16);
    PxPoint::new(half(l.0), half(l.0 >> 16))
}

fn pressed(w: WPARAM, l: LPARAM) -> KeyPress {
    const WAS_DOWN: isize = 1 << 30;
    // SAFETY: only reads the keyboard state that belongs to the current message.
    let held = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    KeyPress {
        code: w.0 as u16,
        ctrl: held(VK_CONTROL.0),
        alt: held(VK_MENU.0),
        shift: held(VK_SHIFT.0),
        repeat: l.0 & WAS_DOWN != 0,
    }
}

/// A key that reached us although another program has the keyboard.
fn borrowed(l: LPARAM) -> KeyPress {
    let held = |modifier: u32| l.0 as u32 & modifier != 0;
    KeyPress {
        code: (l.0 >> 16) as u16,
        ctrl: held(MOD_CONTROL.0),
        alt: held(MOD_ALT.0),
        shift: held(MOD_SHIFT.0),
        repeat: false,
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
            inbox.queue.put(i);
        }
        let all: Vec<Input> = std::iter::from_fn(|| inbox.next()).collect();
        assert_eq!(
            all,
            [Input::Move(at(2)), Input::Press(at(2)), Input::Move(at(3))]
        );
    }

    #[test]
    fn windows_that_share_a_queue_keep_the_order_and_use_one_desk() {
        let queue = Rc::new(Queue::default());
        let on = |x| Inbox::sharing(queue.clone(), PxPoint::new(x, 0), IDC_ARROW, true);
        let (left, right) = (on(-2560), on(0));
        let at = |x: i16| LPARAM(x as u16 as isize);
        left.queue.put(Input::Press(left.point(at(2500))));
        right.queue.put(Input::Release(right.point(at(40))));
        left.queue.put(Input::Leave);
        let all: Vec<Input> = std::iter::from_fn(|| queue.next()).collect();
        let desk = |x| PxPoint::new(x, 0);
        assert_eq!(
            all,
            [
                Input::Press(desk(-60)),
                Input::Release(desk(40)),
                Input::Leave
            ]
        );
    }

    #[test]
    fn a_key_held_down_is_told_apart_from_a_new_press() {
        let w = WPARAM(0x0D);
        assert!(!pressed(w, LPARAM(0x001C_0001)).repeat);
        assert!(pressed(w, LPARAM(0x401C_0001)).repeat);
    }
}

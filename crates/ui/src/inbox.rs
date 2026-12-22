//! Turns window messages into a queue of plain inputs. The main loop empties it between messages,
//! so nothing ever runs in the middle of something else.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use domain::geometry::PxPoint;
use platform::{focus, session_end};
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
                GetMessageTime, HTCLIENT, IDC_ARROW, IDC_CROSS, IDC_IBEAM, IDC_SIZEALL,
                IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LoadCursorW, MA_NOACTIVATE,
                SIZE_MINIMIZED, SetCursor, WA_INACTIVE, WHEEL_DELTA, WM_ACTIVATE,
                WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_GETOBJECT,
                WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_QUERYENDSESSION, WM_RBUTTONUP,
                WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN,
            },
        },
    },
    core::PCWSTR,
};

use crate::voice::{self, Voice};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    /// A letter was typed, whatever keys it took.
    Char(char),
    /// Another window took the mouse away in the middle of a press.
    Interrupted,
    /// The keyboard is ours now.
    Activated,
    /// Another window became the active one.
    Deactivated,
    /// The window went down to the taskbar, or came back from there.
    Minimised(bool),
    Close,
    /// A screen reader wants something.
    Asked(voice::Request),
    /// People want to sign out, and the window has an objection.
    SessionEnds,
}

/// What the pointer looks like, so that people know what a press would do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Cross,
    Text,
    Move,
    /// Up and down.
    Tall,
    Wide,
    /// From top left to bottom right.
    Falling,
    Rising,
}

impl Cursor {
    fn name(self) -> PCWSTR {
        match self {
            Self::Arrow => IDC_ARROW,
            Self::Cross => IDC_CROSS,
            Self::Text => IDC_IBEAM,
            Self::Move => IDC_SIZEALL,
            Self::Tall => IDC_SIZENS,
            Self::Wide => IDC_SIZEWE,
            Self::Falling => IDC_SIZENWSE,
            Self::Rising => IDC_SIZENESW,
        }
    }

    fn show(self) {
        // SAFETY: the cursor is one of Windows' own, named by a constant.
        unsafe { SetCursor(LoadCursorW(None, self.name()).ok()) };
    }
}

#[derive(Default)]
pub struct Queue(RefCell<VecDeque<Input>>);

pub struct Inbox {
    queue: Rc<Queue>,
    /// Added to every point.
    origin: PxPoint,
    cursor: Cell<Cursor>,
    /// Clicking the window does not make it the active one.
    quiet: bool,
    /// The window asked for the mouse and did not let go of it yet.
    holding: Cell<bool>,
    uncovered: Cell<bool>,
    /// Windows may not end now.
    objects: Cell<bool>,
    /// The first half of a letter that Windows sends in two.
    half: Cell<u16>,
    /// The window is down in the taskbar.
    minimised: Cell<bool>,
    /// When the mouse button went down last, in Windows' milliseconds.
    pressed_at: Cell<u32>,
    /// For windows with buttons.
    voice: Option<Voice>,
}

impl Queue {
    pub fn next(&self) -> Option<Input> {
        self.0.borrow_mut().pop_front()
    }

    pub(crate) fn put(&self, input: Input) {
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
    pub fn new(cursor: Cursor, quiet: bool) -> Self {
        Self {
            voice: Some(Voice::default()),
            ..Self::sharing(Rc::default(), PxPoint::default(), cursor, quiet)
        }
    }

    /// For one of several windows that act as one. `origin` is where the window stands.
    pub fn sharing(queue: Rc<Queue>, origin: PxPoint, cursor: Cursor, quiet: bool) -> Self {
        Self {
            queue,
            origin,
            cursor: Cell::new(cursor),
            quiet,
            holding: Cell::new(false),
            uncovered: Cell::new(false),
            objects: Cell::new(false),
            half: Cell::new(0),
            minimised: Cell::new(false),
            pressed_at: Cell::new(0),
            voice: None,
        }
    }

    pub fn next(&self) -> Option<Input> {
        self.queue.next()
    }

    pub fn voice(&self) -> Option<&Voice> {
        self.voice.as_ref()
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

    /// Changes the pointer at once, not only when it moves again. It has to be on the window.
    pub fn set_cursor(&self, cursor: Cursor) {
        if self.cursor.replace(cursor) != cursor {
            cursor.show();
        }
    }

    /// Puts the two halves of a letter together. Keys such as Enter are no letters.
    fn letter(&self, unit: u16) -> Option<char> {
        let first = self.half.replace(0);
        let letter = match unit {
            0xD800..=0xDBFF => {
                self.half.set(unit);
                return None;
            }
            0xDC00..=0xDFFF => char::decode_utf16([first, unit]).next()?.ok()?,
            _ => char::from_u32(unit.into())?,
        };
        (!letter.is_control()).then_some(letter)
    }

    /// When the mouse button went down last, in milliseconds that only count from one press to the
    /// next. It is the time of the press itself, however late the window gets to it.
    pub fn press_time(&self) -> u32 {
        self.pressed_at.get()
    }

    /// Whether the window says no when people sign out. They hear why from an `Objection`.
    pub fn object(&self, objects: bool) {
        self.objects.set(objects);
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
            WM_LBUTTONDOWN => {
                // SAFETY: only reads the time of the message being handled.
                self.pressed_at.set(unsafe { GetMessageTime() } as u32);
                Input::Press(self.point(l))
            }
            WM_LBUTTONUP => Input::Release(self.point(l)),
            WM_RBUTTONUP => Input::RightClick,
            WM_MOUSEWHEEL => {
                Input::Wheel(f32::from((w.0 >> 16) as u16 as i16) / WHEEL_DELTA as f32)
            }
            WM_KEYDOWN => Input::Key(pressed(w, l)),
            WM_CHAR => match self.letter(w.0 as u16) {
                Some(c) => Input::Char(c),
                None => return Some(LRESULT(0)),
            },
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
            WM_ACTIVATE => {
                self.queue.put(Input::Activated);
                // Windows itself gives the window the keyboard.
                return None;
            }
            WM_SIZE if w.0 == SIZE_MINIMIZED as usize => {
                self.minimised.set(true);
                Input::Minimised(true)
            }
            // It also comes for every other change of the size.
            WM_SIZE if self.minimised.replace(false) => Input::Minimised(false),
            WM_CLOSE => Input::Close,
            // Answered from what the panel wrote down last.
            WM_GETOBJECT => return self.voice.as_ref()?.answer(window, w, l),
            WM_DESTROY => {
                if let Some(voice) = &self.voice {
                    voice.end(window);
                }
                return None;
            }
            WM_QUERYENDSESSION if self.objects.get() && !session_end::is_certain(l) => {
                Input::SessionEnds
            }
            WM_PAINT => {
                self.uncovered.set(true);
                return None;
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_MOUSEACTIVATE if self.quiet => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEACTIVATE => {
                focus::remember();
                return None;
            }
            WM_SETCURSOR if l.0 as u32 & 0xffff == HTCLIENT => {
                self.cursor.get().show();
                return Some(LRESULT(1));
            }
            _ => Input::Asked(self.voice.as_ref()?.request(message, w, l)?),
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

pub fn is_shift_down() -> bool {
    // SAFETY: only reads the keyboard state that belongs to the last message.
    unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 }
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

    #[test]
    fn positions_left_of_the_window_are_negative() {
        let l = LPARAM(((-5i16 as u16 as isize) << 16) | (-300i16 as u16 as isize));
        assert_eq!(point(l), PxPoint::new(-300, -5));
    }

    #[test]
    fn a_burst_of_moves_becomes_one_but_never_passes_a_press() {
        let inbox = Inbox::new(Cursor::Arrow, false);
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
        let on = |x| Inbox::sharing(queue.clone(), PxPoint::new(x, 0), Cursor::Arrow, true);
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
    fn letters_in_two_halves_arrive_whole_and_keys_are_no_letters() {
        let inbox = Inbox::new(Cursor::Text, false);
        let typed =
            |s: &str| -> String { s.encode_utf16().filter_map(|u| inbox.letter(u)).collect() };
        assert_eq!(typed("ที่ ok👍!"), "ที่ ok👍!");
        assert_eq!(typed("\r\u{8}\u{1b}\u{1}a"), "a");
        // A half without its other one is dropped, and the next letter is not harmed.
        assert_eq!(inbox.letter(0xD83D), None);
        assert_eq!(typed("xy"), "xy");
        assert_eq!(inbox.letter(0xDC4D), None);
        assert_eq!(typed("z"), "z");
    }

    #[test]
    fn a_key_held_down_is_told_apart_from_a_new_press() {
        let w = WPARAM(0x0D);
        assert!(!pressed(w, LPARAM(0x001C_0001)).repeat);
        assert!(pressed(w, LPARAM(0x401C_0001)).repeat);
    }
}

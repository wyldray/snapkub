//! Turns the wheel for people, in whatever lies under the pointer.

use std::mem::size_of;

use application::ports::Wheel;
use domain::geometry::PxPoint;
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
            SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{GA_ROOT, GetAncestor, SetCursorPos, WindowFromPoint},
    },
};

use crate::{focus, screens};

pub struct Mouse;

/// With one of these held the wheel zooms, goes sideways or drags.
const IN_THE_WAY: [VIRTUAL_KEY; 6] = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON];

impl Wheel for Mouse {
    fn pointer(&self) -> PxPoint {
        screens::pointer()
    }

    fn put_pointer(&self, at: PxPoint) {
        // SAFETY: takes plain numbers. If Windows refuses, the pointer stays where it is.
        unsafe {
            let _ = SetCursorPos(at.x, at.y);
        }
    }

    fn window_under(&self) -> usize {
        let part = window_at(self.pointer());
        // SAFETY: Windows checks the handle, and answers with none for a window that is gone.
        let whole = unsafe { GetAncestor(part, GA_ROOT) };
        whole.0.addr()
    }

    fn turn(&self, by: i32) -> bool {
        let under = window_at(self.pointer());
        if under.is_invalid() || focus::is_ours(under) || is_something_held() {
            return false;
        }
        let turn = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    // Windows wants the bits of a signed number here.
                    mouseData: by as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    ..Default::default()
                },
            },
        };
        // SAFETY: the size passed is the size of one entry, and their number travels with the slice.
        unsafe { SendInput(&[turn], size_of::<INPUT>() as i32) == 1 }
    }
}

fn window_at(at: PxPoint) -> HWND {
    // SAFETY: takes plain numbers.
    unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) }
}

fn is_something_held() -> bool {
    IN_THE_WAY.iter().any(|key| {
        // SAFETY: takes a number. The highest bit, the sign, says that the key is down now.
        unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
    })
}

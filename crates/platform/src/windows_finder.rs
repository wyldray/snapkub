//! Where other programs' windows are, as people see them.

use std::mem::size_of;

use application::ports::WindowFinder;
use domain::geometry::{PxPoint, PxRect};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::Dwm::{
            DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
        },
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{
            EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW, GetWindowThreadProcessId,
            IsIconic, IsWindowVisible, WS_EX_TRANSPARENT,
        },
    },
    core::BOOL,
};

use crate::{focus, screens::rect};

pub struct Desktop;

/// A desk never has more windows worth picking than this.
const MOST_WINDOWS: usize = 500;
/// The wallpaper and its icons. Pointing at them means the whole screen.
const BACKGROUND: [&str; 2] = ["Progman", "WorkerW"];

impl WindowFinder for Desktop {
    fn windows(&self) -> Vec<PxRect> {
        all().into_iter().map(|(_, place)| place).collect()
    }
}

type Found = Vec<(HWND, PxRect)>;

/// The one in front comes first.
fn all() -> Found {
    extern "system" fn each(w: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive and not otherwise used during the call.
        let list = unsafe { &mut *(list.0 as *mut Found) };
        list.extend(visible_bounds(w).map(|place| (w, place)));
        BOOL::from(list.len() < MOST_WINDOWS)
    }
    let mut list = Found::new();
    // SAFETY: the callback only runs inside this call. Stopping early reports an error we expect.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

/// Brings the window at this spot to the front, so that nothing covers it and the wheel reaches it
/// whatever people have set for windows that they do not work in. Windows of ours do not count, because
/// nobody sees them in a picture.
pub fn bring_forward(at: PxPoint) {
    if let Some((window, _)) = all().into_iter().find(|(_, place)| place.contains(at)) {
        focus::take(window);
    }
}

fn visible_bounds(w: HWND) -> Option<PxRect> {
    let mut owner = 0;
    // SAFETY: plain questions about a window; a window that is gone answers with zeros.
    let (shown, style) = unsafe {
        GetWindowThreadProcessId(w, Some(&mut owner));
        (
            IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool(),
            GetWindowLongPtrW(w, GWL_EXSTYLE) as u32,
        )
    };
    // SAFETY: takes no arguments.
    let own = owner == unsafe { GetCurrentProcessId() };
    if !shown || own || style & WS_EX_TRANSPARENT.0 != 0 {
        return None;
    }
    // Windows keeps hidden apps "visible" but cloaked.
    if attribute::<u32>(w, DWMWA_CLOAKED).unwrap_or(0) != 0 || is_background(w) {
        return None;
    }
    let bounds = rect(attribute::<RECT>(w, DWMWA_EXTENDED_FRAME_BOUNDS)?);
    (!bounds.is_empty()).then_some(bounds)
}

fn attribute<T: Default + Copy>(w: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: the size passed is the size of `value`, and both callers ask for plain data.
    unsafe { DwmGetWindowAttribute(w, which, (&raw mut value).cast(), size_of::<T>() as u32) }
        .ok()
        .map(|()| value)
}

fn is_background(w: HWND) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: the buffer's length travels with the slice.
    let n = unsafe { GetClassNameW(w, &mut name) };
    let name = String::from_utf16_lossy(name.get(..n.max(0) as usize).unwrap_or(&[]));
    BACKGROUND.contains(&name.as_str())
}

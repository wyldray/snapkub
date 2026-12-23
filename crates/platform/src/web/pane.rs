//! The window of the browser as we see it from outside: where it is, how much of it the page takes, and when
//! that changes.

use std::cell::Cell;

use domain::geometry::PxRect;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                CHILDID_SELF, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EnumChildWindows, EnumWindows,
                GWL_STYLE, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
                GetWindowThreadProcessId, IsIconic, IsWindow, IsZoomed, OBJID_WINDOW, SW_RESTORE,
                SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                SetWindowPos, ShowWindowAsync, WINEVENT_OUTOFCONTEXT, WS_VISIBLE,
            },
        },
    },
    core::BOOL,
};

use crate::{focus, order, screens::rect};

/// A window with a title bar of the browser.
const WINDOW: &str = "Chrome_WidgetWin_1";
/// The part of it where the page is.
const PAGE: &str = "Chrome_RenderWidgetHostHWND";

thread_local! {
    /// Something about the window that we look at has changed.
    static NEWS: Cell<bool> = const { Cell::new(false) };
    static WATCHED: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// The browser's window. There is one at a time.
pub struct Pane {
    window: HWND,
    hooks: Vec<HWINEVENTHOOK>,
}

impl Pane {
    /// The window of this process that people see.
    pub fn of(process: u32) -> Option<Self> {
        let window = first(None, |window| {
            is_out(window) && class_of(window) == WINDOW && process_of(window).0 == process
        })?;
        WATCHED.set(Some(window));
        NEWS.set(true);
        let (_, thread) = process_of(window);
        let watch = |from, to| {
            // SAFETY: the function below is there for as long as the program runs. It is called on this
            // thread, between messages.
            let hook = unsafe {
                SetWinEventHook(
                    from,
                    to,
                    None,
                    Some(changed),
                    process,
                    thread,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            (!hook.is_invalid()).then_some(hook)
        };
        let hooks = [
            watch(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
            watch(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            watch(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
        ];
        Some(Self {
            window,
            hooks: hooks.into_iter().flatten().collect(),
        })
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    /// Whether it has moved, come forward, gone or come back since the last time.
    pub fn has_news(&self) -> bool {
        NEWS.replace(false)
    }

    /// Whether people can see it, unless something lies over it.
    pub fn is_shown(&self) -> bool {
        // SAFETY: a plain question.
        is_out(self.window) && !unsafe { IsIconic(self.window).as_bool() }
    }

    pub fn is_there(&self) -> bool {
        // SAFETY: as above.
        unsafe { IsWindow(Some(self.window)).as_bool() }
    }

    /// All of the window, with the invisible edges that Windows gives it.
    pub fn place(&self) -> Option<PxRect> {
        place_of(self.window)
    }

    /// Where the page is.
    pub fn page(&self) -> Option<PxRect> {
        let window = first(Some(self.window), |child| class_of(child) == PAGE)?;
        place_of(window).filter(|place| !place.is_empty())
    }

    /// Moves the window and makes it as large as this. The browser may take another size than it is told.
    pub fn move_to(&self, place: PxRect) {
        // SAFETY: plain values. It does not wait for the browser, which may be busy.
        unsafe {
            if IsIconic(self.window).as_bool() || IsZoomed(self.window).as_bool() {
                let _ = ShowWindowAsync(self.window, SW_RESTORE);
            }
            let _ = SetWindowPos(
                self.window,
                None,
                place.x,
                place.y,
                place.w,
                place.h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    /// Lies right behind `front`, a window of ours that people work in. Behind one that is above everything
    /// it would come above everything too, and stay there, so then it does not move.
    pub fn lie_behind(&self, front: HWND) {
        if order::above(self.window) == Some(front) || order::is_on_top(front) {
            return;
        }
        // SAFETY: plain values. It does not wait for the browser.
        unsafe {
            let _ = SetWindowPos(
                self.window,
                Some(front),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    /// Whether people are working in this window.
    pub fn is_active(&self) -> bool {
        focus::is_on(self.window)
    }

    /// People go on in this window, even if they have minimised it.
    pub fn come_forward(&self) {
        // SAFETY: a plain question, and a request that does not wait for the browser.
        unsafe {
            if IsIconic(self.window).as_bool() {
                let _ = ShowWindowAsync(self.window, SW_RESTORE);
            }
        }
        focus::take(self.window);
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // The next one may be there already.
        if WATCHED.get() == Some(self.window) {
            WATCHED.set(None);
        }
        for hook in &self.hooks {
            // SAFETY: each hook was made on this thread, and is given back once.
            unsafe {
                let _ = UnhookWinEvent(*hook);
            }
        }
    }
}

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    let is_window = object == OBJID_WINDOW.0 && child == CHILDID_SELF as i32;
    if is_window && WATCHED.get() == Some(window) {
        NEWS.set(true);
    }
}

/// The browser has not hidden it. The usual question also says no where nobody could look at any window, as on
/// the desktops that tests use.
fn is_out(window: HWND) -> bool {
    // SAFETY: a plain question. A window that is gone gives 0.
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) };
    style as u32 & WS_VISIBLE.0 != 0
}

fn place_of(window: HWND) -> Option<PxRect> {
    let mut place = RECT::default();
    // SAFETY: `place` outlives the call.
    unsafe { GetWindowRect(window, &mut place) }.ok()?;
    Some(rect(place))
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: the buffer's length travels with the slice.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(name.get(..length.max(0) as usize).unwrap_or_default())
}

/// The process and the thread that a window belongs to.
fn process_of(window: HWND) -> (u32, u32) {
    let mut process = 0;
    // SAFETY: `process` outlives the call and stays 0 for a window that is gone.
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    (process, thread)
}

/// The first window that is wanted, of all windows or of those inside of one.
fn first(inside: Option<HWND>, mut is_wanted: impl FnMut(HWND) -> bool) -> Option<HWND> {
    struct Search<'a> {
        is_wanted: &'a mut dyn FnMut(HWND) -> bool,
        found: Option<HWND>,
    }
    extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the value below, alive and not otherwise used during the call.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        if (search.is_wanted)(window) {
            search.found = Some(window);
        }
        BOOL::from(search.found.is_none())
    }
    let mut search = Search {
        is_wanted: &mut is_wanted,
        found: None,
    };
    let given = LPARAM(&raw mut search as isize);
    // SAFETY: the callback only runs inside this call. Stopping early reports an error we expect.
    unsafe {
        match inside {
            Some(window) => {
                let _ = EnumChildWindows(Some(window), Some(each), given);
            }
            None => {
                let _ = EnumWindows(Some(each), given);
            }
        }
    }
    search.found
}

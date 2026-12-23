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
                CHILDID_SELF, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
                EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EnumChildWindows, EnumWindows,
                GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
                IsWindowVisible, OBJID_WINDOW, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
                SWP_NOZORDER, SetWindowPos, ShowWindowAsync, WINEVENT_OUTOFCONTEXT,
            },
        },
    },
    core::BOOL,
};

use crate::{focus, screens::rect};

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
            // SAFETY: a plain question about a window.
            let is_visible = unsafe { IsWindowVisible(window).as_bool() };
            is_visible && class_of(window) == WINDOW && process_of(window).0 == process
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
            watch(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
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
        // SAFETY: plain questions. A window that is gone gives `false`.
        unsafe { IsWindowVisible(self.window).as_bool() && !IsIconic(self.window).as_bool() }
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
            if IsIconic(self.window).as_bool() {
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

    /// People go on in this window.
    pub fn come_forward(&self) {
        focus::take(self.window);
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        WATCHED.set(None);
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

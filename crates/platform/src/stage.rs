//! For tests only: a window station of our own. Windows that open there are never seen, and it has
//! a clipboard and a keyboard of its own, so a test touches nothing of the person at the computer.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use application::ports::PortError;
use domain::geometry::{PxPoint, PxRect};
use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, HWND, LPARAM, RECT, WPARAM},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, IsClipboardFormatAvailable, OpenClipboard,
            },
            Ole::CF_DIB,
            Registry::{HKEY_CURRENT_USER, RegDeleteTreeW},
            StationsAndDesktops::{
                CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, HDESK,
                SetProcessWindowStation, SetThreadDesktop,
            },
            Threading::GetCurrentThreadId,
        },
        UI::{
            Input::KeyboardAndMouse::{SetKeyboardState, VK_CONTROL},
            WindowsAndMessaging::{
                CreateWindowExW, EnumThreadWindows, GWL_EXSTYLE, GWL_STYLE, GetWindowLongW,
                GetWindowRect, IsIconic, PostMessageW, SW_MINIMIZE, SendMessageW, ShowWindow,
                WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_CHAR, WM_CLOSE,
                WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUERYENDSESSION,
                WS_EX_APPWINDOW, WS_VISIBLE,
            },
        },
    },
    core::{BOOL, HSTRING, w},
};

use crate::{error::Step, focus::pretence};

/// The clipboard is one for all threads, so one test at a time is on the stage.
static TAKEN: Mutex<()> = Mutex::new(());
/// The handle of the desktop. It stays open as long as the process runs.
static DESKTOP: OnceLock<Option<usize>> = OnceLock::new();

const NO_STAGE: PortError = PortError::System {
    what: "build the stage",
    code: 0,
};

/// Where tests keep what they write into the registry.
pub const TEST_KEYS: &str = r"Software\SnapKub-Test-";

/// Takes away a key that a test made, with everything in it. Does nothing to any other key.
pub fn forget_registry_key(key: &str) {
    let is_of_a_test = key
        .strip_prefix(TEST_KEYS)
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('\\'));
    if is_of_a_test {
        // SAFETY: the text outlives the call.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
        }
    }
}

/// Everything this thread opens meanwhile opens on the stage.
pub struct Stage(#[expect(dead_code, reason = "held, not read")] MutexGuard<'static, ()>);

impl Stage {
    /// Has to come before anything that opens a window on this thread.
    pub fn enter() -> Result<Self, PortError> {
        let taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
        join(desktop()?)?;
        Ok(Self(taken))
    }

    /// For another thread that has to find what stands on the stage. Has to come before anything
    /// that opens a window on it.
    pub fn visit() -> Result<(), PortError> {
        join(desktop()?)
    }

    /// The window of this thread that the taskbar shows.
    pub fn listed(&self) -> Option<Actor> {
        self.shown().into_iter().find(|actor| actor.is_listed())
    }

    /// The window of this thread that takes exactly this place.
    pub fn standing_at(&self, place: PxRect) -> Option<Actor> {
        self.shown()
            .into_iter()
            .find(|actor| actor.place() == place)
    }

    /// A window of another program, as far as the app can tell.
    pub fn other_program(&self) -> Result<Actor, PortError> {
        let (style, size) = (WINDOW_STYLE::default(), 100);
        // SAFETY: the names are constants. The window goes with its thread.
        let window = unsafe {
            let class = w!("STATIC");
            let nature = WINDOW_EX_STYLE::default();
            CreateWindowExW(
                nature, class, None, style, 0, 0, size, size, None, None, None, None,
            )
        };
        window.step("open another program").map(Actor)
    }

    /// People go on with `actor`. Windows itself gives no window here the keyboard.
    pub fn type_in(&self, actor: Actor) {
        let before = pretence::active();
        if before == Some(actor.0) {
            return;
        }
        pretence::set(Some(actor.0));
        if let Some(before) = before {
            Actor(before).send(WM_ACTIVATE, WA_INACTIVE as usize, 0);
        }
    }

    pub fn is_typing_in(&self, actor: Actor) -> bool {
        pretence::active() == Some(actor.0)
    }

    /// Every window of this thread that is not hidden, shadows too. One in the taskbar counts.
    pub fn shown(&self) -> Vec<Actor> {
        let mut found: Vec<Actor> = Vec::new();
        // SAFETY: `keep_shown` only runs during the call, while `found` lives and nothing else
        // uses it.
        unsafe {
            let found = LPARAM(&raw mut found as isize);
            let _ = EnumThreadWindows(GetCurrentThreadId(), Some(keep_shown), found);
        }
        found
    }

    /// Another program takes the clipboard for something of its own.
    pub fn copy_elsewhere() -> Result<(), PortError> {
        let desktop = desktop()?;
        let copy = move || {
            join(desktop)?;
            // SAFETY: the clipboard is closed by the thread that opened it, whatever becomes of
            // emptying it.
            unsafe {
                OpenClipboard(None).step("open the clipboard")?;
                let done = EmptyClipboard().step("empty the clipboard");
                let _ = CloseClipboard();
                done
            }
        };
        std::thread::scope(|scope| scope.spawn(copy).join()).unwrap_or(Err(NO_STAGE))
    }

    pub fn has_picture_to_paste(&self) -> bool {
        // SAFETY: takes a plain value.
        unsafe { IsClipboardFormatAvailable(CF_DIB.0.into()) }.is_ok()
    }

    /// What happens while another program holds the clipboard.
    pub fn while_clipboard_is_held<T>(act: impl FnOnce() -> T) -> Result<T, PortError> {
        let desktop = desktop()?;
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let (tell, is_held) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                // SAFETY: the clipboard is closed by the thread that opened it.
                let held = join(desktop)
                    .and_then(|()| unsafe { OpenClipboard(None) }.step("hold the clipboard"));
                let was_held = held.is_ok();
                let _ = tell.send(held);
                let _ = wait.recv();
                if was_held {
                    // SAFETY: as above.
                    let _ = unsafe { CloseClipboard() };
                }
            });
            is_held.recv().unwrap_or(Err(NO_STAGE))?;
            let answer = act();
            drop(done);
            Ok(answer)
        })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        pretence::set(None);
    }
}

fn desktop() -> Result<usize, PortError> {
    DESKTOP.get_or_init(|| open_desktop().ok()).ok_or(NO_STAGE)
}

fn open_desktop() -> windows::core::Result<usize> {
    // SAFETY: both handles stay open until the process ends.
    unsafe {
        let station = CreateWindowStationW(None, 0, GENERIC_ALL.0, None)?;
        SetProcessWindowStation(station)?;
        let flags = DESKTOP_CONTROL_FLAGS(0);
        let desktop = CreateDesktopW(w!("default"), None, None, flags, GENERIC_ALL.0, None)?;
        Ok(desktop.0 as usize)
    }
}

fn join(desktop: usize) -> Result<(), PortError> {
    // SAFETY: the handle is that of a desktop, which stays open.
    unsafe { SetThreadDesktop(HDESK(desktop as *mut _)) }.step("enter the stage")
}

unsafe extern "system" fn keep_shown(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: the window is there during the call, and `found` is the list `shown` gave.
    unsafe {
        // `IsWindowVisible` always says no here, because the desktop itself is not seen.
        if GetWindowLongW(window, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 {
            (*(found.0 as *mut Vec<Actor>)).push(Actor(window));
        }
    }
    BOOL::from(true)
}

/// A window that people do something with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor(HWND);

impl Actor {
    fn is_listed(self) -> bool {
        // SAFETY: a window that is gone by now only gives 0.
        let style = unsafe { GetWindowLongW(self.0, GWL_EXSTYLE) };
        style as u32 & WS_EX_APPWINDOW.0 != 0
    }

    /// Places are in pixels of the window.
    pub fn drag(self, from: PxPoint, to: PxPoint) {
        self.send(WM_MOUSEMOVE, 0, place(from));
        self.send(WM_LBUTTONDOWN, 1, place(from));
        self.send(WM_MOUSEMOVE, 1, place(to));
        self.send(WM_LBUTTONUP, 0, place(to));
    }

    pub fn click(self, at: PxPoint) {
        self.drag(at, at);
    }

    /// As `click`, but the way the mouse clicks: the window finds it in its queue when it gets to it,
    /// with the time it happened.
    pub fn click_in_turn(self, at: PxPoint) {
        for (message, buttons) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
            // SAFETY: none of these messages carries a pointer. A window that is gone only makes
            // the call fail.
            let _ =
                unsafe { PostMessageW(Some(self.0), message, WPARAM(buttons), LPARAM(place(at))) };
        }
    }

    pub fn key(self, code: u16) {
        self.send(WM_KEYDOWN, usize::from(code), 1);
    }

    pub fn ctrl(self, code: u16) {
        hold_ctrl(true);
        self.key(code);
        hold_ctrl(false);
    }

    pub fn letters(self, words: &str) {
        for unit in words.encode_utf16() {
            self.send(WM_CHAR, usize::from(unit), 1);
        }
    }

    /// As Alt+F4 does.
    pub fn close(self) {
        self.send(WM_CLOSE, 0, 0);
    }

    /// People sign out. Answers whether the window has no objection.
    pub fn may_end_session(self) -> bool {
        self.send(WM_QUERYENDSESSION, 0, 0) != 0
    }

    /// As a click on the window's button in the taskbar does.
    pub fn minimise(self) {
        // SAFETY: a window that is gone by now only gives `false`.
        let _ = unsafe { ShowWindow(self.0, SW_MINIMIZE) };
    }

    /// Down in the taskbar.
    pub fn is_minimised(self) -> bool {
        // SAFETY: a window that is gone by now only gives `false`.
        unsafe { IsIconic(self.0) }.as_bool()
    }

    /// The handle as a number, so that it can go to another thread or program.
    pub fn number(self) -> usize {
        self.0.0 as usize
    }

    /// Where it is on the desk. Far outside while it is minimised.
    pub fn place(self) -> PxRect {
        let mut place = RECT::default();
        // SAFETY: `place` outlives the call and stays empty for a window that is gone.
        let _ = unsafe { GetWindowRect(self.0, &mut place) };
        let (w, h) = (place.right - place.left, place.bottom - place.top);
        PxRect::new(place.left, place.top, w, h)
    }

    fn send(self, message: u32, w: usize, l: isize) -> isize {
        // SAFETY: none of these messages carries a pointer. A window that is gone is an error.
        unsafe { SendMessageW(self.0, message, Some(WPARAM(w)), Some(LPARAM(l))) }.0
    }
}

fn place(at: PxPoint) -> isize {
    let half = |v: i32| (v & 0xffff) as isize;
    half(at.y) << 16 | half(at.x)
}

fn hold_ctrl(down: bool) {
    let mut keys = [0; 256];
    keys[usize::from(VK_CONTROL.0)] = if down { 0x80 } else { 0 };
    // SAFETY: the state belongs to this thread alone.
    let _ = unsafe { SetKeyboardState(&keys) };
}

//! The invisible window that lives as long as the app: it hears the capture key, the tray icon and
//! the clipboard.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use application::ports::PortError;
use domain::geometry::PxRect;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::NIN_SELECT,
            WindowsAndMessaging::{
                AllowSetForegroundWindow, ENDSESSION_CLOSEAPP, FindWindowW,
                GetWindowThreadProcessId, PostMessageW, RegisterWindowMessageW, WINDOW_STYLE,
                WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROYCLIPBOARD, WM_DISPLAYCHANGE,
                WM_DPICHANGED, WM_ENDSESSION, WM_HOTKEY, WM_RENDERALLFORMATS, WM_RENDERFORMAT,
                WM_SETTINGCHANGE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::{
    clipboard::Clipboard,
    window::{CLASS, Handler, Window},
};

/// What the tray icon sends.
pub const TRAY_MESSAGE: u32 = WM_APP + 1;
/// `NIN_KEYSELECT`, which the bindings leave out.
const CHOSEN_BY_KEYBOARD: u32 = NIN_SELECT | 1;
/// What another thread sends when it has finished work for us.
const WAKE_MESSAGE: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostEvent {
    HotkeyPressed,
    TrayClicked,
    /// Explorer restarted and forgot the icon.
    TrayLost,
    /// Monitors were added, removed or rescaled.
    ScreensChanged,
    PreferencesChanged,
    /// A second copy was started.
    OpenedAgain,
    /// Another program asks the app to end.
    AskedToClose,
    /// People sign out, or an installer needs our files. Nothing can be asked any more.
    SessionEnds,
    /// Another program copied something over what we offered. It does not come when we replace
    /// our own offer with a new one.
    ClipboardTaken,
    /// A program asked for what we offered. Building it may have taken memory and drawing tools.
    Pasted {
        worked: bool,
    },
}

/// Tells this window from the ones people see.
const TITLE: PCWSTR = w!("SnapKub.Host");

pub struct Host {
    window: Window,
    inner: Rc<Inner>,
}

struct Inner {
    events: RefCell<VecDeque<HostEvent>>,
    clipboard: OnceCell<Rc<Clipboard>>,
    /// People sign out or turn the computer off, and the clipboard goes with everything else.
    session_ends: Cell<bool>,
    taskbar_created: u32,
    opened_again: u32,
}

/// Lets another thread wake the main loop.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Host {
    pub fn new() -> Result<Self, PortError> {
        // SAFETY: both names are constant strings.
        let (taskbar_created, opened_again) = unsafe {
            (
                RegisterWindowMessageW(w!("TaskbarCreated")),
                opened_again_message(),
            )
        };
        let inner = Rc::new(Inner {
            events: RefCell::default(),
            clipboard: OnceCell::new(),
            session_ends: Cell::new(false),
            taskbar_created,
            opened_again,
        });
        let window = Window::new(
            TITLE,
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WINDOW_STYLE(WS_POPUP.0),
            PxRect::default(),
            None,
            inner.clone(),
        )?;
        let clipboard = Rc::new(Clipboard::new(window.handle()));
        let _ = inner.clipboard.set(clipboard);
        Ok(Self { window, inner })
    }

    pub fn handle(&self) -> HWND {
        self.window.handle()
    }

    pub fn clipboard(&self) -> Option<Rc<Clipboard>> {
        self.inner.clipboard.get().cloned()
    }

    pub fn next_event(&self) -> Option<HostEvent> {
        self.inner.events.borrow_mut().pop_front()
    }

    pub fn waker(&self) -> Waker {
        Waker(self.handle().0 as isize)
    }
}

impl Waker {
    pub fn wake(self) {
        // SAFETY: posting to a window that is gone only reports an error.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.0 as *mut _)),
                WAKE_MESSAGE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Tells the copy that already runs that someone tried to start the app again.
pub fn greet_running_copy() {
    // SAFETY: the names are constants; a missing window or message is fine.
    unsafe {
        if let Ok(window) = FindWindowW(CLASS, TITLE) {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            // People started this copy, so only it may pass on the right to come to the front.
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(window), opened_again_message(), WPARAM(0), LPARAM(0));
        }
    }
}

fn opened_again_message() -> u32 {
    // SAFETY: the name is a constant string.
    unsafe { RegisterWindowMessageW(w!("SnapKub.OpenedAgain")) }
}

impl Handler for Inner {
    fn handle(&self, _: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let event = match message {
            WM_HOTKEY => HostEvent::HotkeyPressed,
            TRAY_MESSAGE => match l.0 as u32 & 0xffff {
                NIN_SELECT | CHOSEN_BY_KEYBOARD | WM_CONTEXTMENU => HostEvent::TrayClicked,
                _ => return Some(LRESULT(0)),
            },
            WM_DISPLAYCHANGE | WM_DPICHANGED => HostEvent::ScreensChanged,
            WM_SETTINGCHANGE => HostEvent::PreferencesChanged,
            WM_ENDSESSION if w.0 != 0 => {
                // An installer that needs our files ends only the app, and the session goes on.
                let only_us = l.0 as u32 & ENDSESSION_CLOSEAPP != 0;
                self.session_ends.set(!only_us);
                HostEvent::SessionEnds
            }
            WM_CLOSE => HostEvent::AskedToClose,
            m if m == self.taskbar_created => HostEvent::TrayLost,
            m if m == self.opened_again => HostEvent::OpenedAgain,
            // These three want their answer now, while another program waits.
            WM_RENDERFORMAT | WM_RENDERALLFORMATS | WM_DESTROYCLIPBOARD => {
                let clipboard = self.clipboard.get()?;
                match message {
                    WM_RENDERFORMAT => {
                        let worked = clipboard.render(w.0 as u32).is_ok();
                        let event = HostEvent::Pasted { worked };
                        self.events.borrow_mut().push_back(event);
                    }
                    // Nobody is left to paste, and Windows does not wait long for us to end.
                    WM_RENDERALLFORMATS if self.session_ends.get() => {}
                    WM_RENDERALLFORMATS => drop(clipboard.render_all()),
                    _ if clipboard.was_taken() => {
                        self.events
                            .borrow_mut()
                            .push_back(HostEvent::ClipboardTaken);
                    }
                    _ => {}
                }
                return Some(LRESULT(0));
            }
            _ => return None,
        };
        self.events.borrow_mut().push_back(event);
        Some(LRESULT(0))
    }
}

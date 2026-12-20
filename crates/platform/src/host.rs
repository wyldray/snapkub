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
                AllowSetForegroundWindow, ChangeWindowMessageFilterEx, ENDSESSION_CLOSEAPP,
                FindWindowW, GetWindowThreadProcessId, MSGFLT_ALLOW, PostMessageW,
                RegisterWindowMessageW, SetWindowTextW, WINDOW_STYLE, WM_APP, WM_CLOSE,
                WM_CONTEXTMENU, WM_DESTROYCLIPBOARD, WM_DISPLAYCHANGE, WM_DPICHANGED,
                WM_ENDSESSION, WM_HOTKEY, WM_RENDERALLFORMATS, WM_RENDERFORMAT, WM_SETTINGCHANGE,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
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
    /// Windows may end the process right after it has told us, so this cannot wait for the app.
    last_act: OnceCell<Box<dyn Fn()>>,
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
            last_act: OnceCell::new(),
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
        // SAFETY: the window is ours. People who run one copy as administrator can still start
        // another one, and the message does no more than open the settings.
        unsafe {
            let window = window.handle();
            let _ = ChangeWindowMessageFilterEx(window, opened_again, MSGFLT_ALLOW, None);
        }
        Ok(Self { window, inner })
    }

    /// From now on a copy that is started finds nobody here, and waits for our place instead.
    pub fn stop_answering(&self) {
        // SAFETY: the window is ours and the text is a constant.
        unsafe {
            let _ = SetWindowTextW(self.window.handle(), w!(""));
        }
    }

    /// What to do at once when people sign out. Only the first one counts.
    pub fn when_session_ends(&self, act: impl Fn() + 'static) {
        let _ = self.inner.last_act.set(Box::new(act));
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

/// Tells the copy that already runs that someone tried to start the app again. Answers whether
/// there is one.
pub fn greet_running_copy() -> bool {
    // SAFETY: the names are constants; a missing window or message is fine.
    unsafe {
        let Ok(window) = FindWindowW(CLASS, TITLE) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        // People started this copy, so only it may pass on the right to come to the front.
        let _ = AllowSetForegroundWindow(process);
        PostMessageW(Some(window), opened_again_message(), WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Asks the copy that runs to end, as Windows does with a window. It asks people first if work would be
/// lost. Answers whether there is one.
pub fn ask_running_copy_to_end() -> bool {
    // SAFETY: as in `greet_running_copy`. People's press on our button is what it answers to, so it may
    // come to the front with its question.
    unsafe {
        let Ok(window) = FindWindowW(CLASS, TITLE) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        true
    }
}

pub fn is_there_a_running_copy() -> bool {
    // SAFETY: both names are constant strings.
    unsafe { FindWindowW(CLASS, TITLE).is_ok() }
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
                if let Some(act) = self.last_act.get().filter(|_| !only_us) {
                    act();
                }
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

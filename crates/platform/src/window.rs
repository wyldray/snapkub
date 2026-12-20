//! A window whose messages arrive as ordinary method calls.

use std::{cell::Cell, ptr::null_mut, rc::Rc};

use application::ports::PortError;
use domain::geometry::PxRect;
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
            HICON, LoadIconW, RegisterClassExW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE,
            WM_NCCREATE, WM_NCDESTROY, WNDCLASSEXW,
        },
    },
    core::{PCWSTR, w},
};

use crate::error::Step;

/// Answers messages. It takes `&self` because Windows calls back while an earlier call still runs.
pub trait Handler {
    /// `None` leaves the message to Windows.
    fn handle(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT>;
}

pub struct Window {
    handle: HWND,
    /// Boxed twice: the window keeps a thin pointer to this.
    handler: *mut Rc<dyn Handler>,
}

pub(crate) const CLASS: PCWSTR = w!("SnapKub");

impl Window {
    pub fn new(
        title: PCWSTR,
        extended: WINDOW_EX_STYLE,
        style: WINDOW_STYLE,
        place: PxRect,
        // The window stays above its owner and goes when the owner goes.
        owner: Option<HWND>,
        handler: Rc<dyn Handler>,
    ) -> Result<Self, PortError> {
        let instance = register()?;
        let handler = Box::into_raw(Box::new(handler));
        NEW_HANDLER.set(handler);
        // SAFETY: the class is registered, and `handler` stays valid until `drop`, after the
        // window is gone.
        let made = unsafe {
            CreateWindowExW(
                extended,
                CLASS,
                title,
                style,
                place.x,
                place.y,
                place.w,
                place.h,
                owner,
                None,
                Some(instance),
                None,
            )
        };
        NEW_HANDLER.set(null_mut());
        match made.step("create window") {
            Ok(handle) => Ok(Self { handle, handler }),
            Err(e) => {
                // SAFETY: no window was made, so nothing else holds the pointer.
                drop(unsafe { Box::from_raw(handler) });
                Err(e)
            }
        }
    }

    pub fn handle(&self) -> HWND {
        self.handle
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the window is ours. `DestroyWindow` returns after its last message, and that
        // message cleared the pointer, so the handler can go.
        unsafe {
            let _ = DestroyWindow(self.handle);
            drop(Box::from_raw(self.handler));
        }
    }
}

fn register() -> Result<HINSTANCE, PortError> {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    // SAFETY: asks for the handle of this program itself.
    let instance = unsafe { GetModuleHandleW(None) }.step("find module")?;
    if !DONE.replace(true) {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(receive),
            hInstance: instance.into(),
            hIcon: own_icon(instance.into()),
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: the class is complete and its name is a constant.
        unsafe { RegisterClassExW(&class) };
    }
    Ok(instance.into())
}

/// The icon of the program file, for the taskbar and Alt+Tab. Tests and examples have none, and
/// Windows shows its own then.
fn own_icon(program: HINSTANCE) -> HICON {
    const FIRST: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
    // SAFETY: the small number is the name of a resource and is never read as a pointer. Windows
    // keeps the icon for as long as the program runs.
    unsafe { LoadIconW(Some(program), FIRST) }.unwrap_or_default()
}

thread_local! {
    /// The handler of the window that is being made right now. Its first messages come before
    /// `CreateWindowExW` returns.
    static NEW_HANDLER: Cell<*mut Rc<dyn Handler>> = const { Cell::new(null_mut()) };
}

extern "system" fn receive(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the slot holds zero or the pointer that `Window::new` laid out for this window, and
    // the handler outlives the window. What other programs send never gets into the slot.
    unsafe {
        if message == WM_NCCREATE {
            // Windows says this once for each window. Any other time it is somebody else.
            if GetWindowLongPtrW(window, GWLP_USERDATA) != 0 {
                return LRESULT(0);
            }
            SetWindowLongPtrW(
                window,
                GWLP_USERDATA,
                NEW_HANDLER.replace(null_mut()) as isize,
            );
        }
        let handler = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Rc<dyn Handler>;
        if message == WM_NCDESTROY {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        }
        handler
            .as_ref()
            .cloned()
            .and_then(|h| h.handle(window, message, w, l))
            .unwrap_or_else(|| DefWindowProcW(window, message, w, l))
    }
}

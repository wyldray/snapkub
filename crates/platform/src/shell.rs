//! Asking Windows itself to show something.

use windows::{
    Win32::UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{MB_ICONWARNING, MessageBoxW, SW_SHOWNORMAL},
    },
    core::{HSTRING, w},
};

/// The page with the switch that gives Print Screen to Snipping Tool.
pub fn open_keyboard_settings() {
    // SAFETY: every text is a constant.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:easeofaccess-keyboard"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// For the one case where the app cannot show a window of its own: it could not start.
pub fn alert(title: &str, text: &str) {
    // SAFETY: both texts outlive the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_ICONWARNING,
        );
    }
}

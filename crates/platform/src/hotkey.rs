//! The system-wide capture key.

use application::ports::{HotkeyRegistrar, PortError};
use domain::hotkey::{Hotkey, Key, Modifiers};
use windows::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
        UnregisterHotKey, VIRTUAL_KEY, VK_END, VK_F1, VK_HOME, VK_INSERT, VK_NEXT, VK_PAUSE,
        VK_PRIOR, VK_SCROLL, VK_SNAPSHOT,
    },
};

use crate::error::Step;

/// Arrives in `WM_HOTKEY`.
pub const HOTKEY_ID: i32 = 1;

pub struct HotkeySlot {
    window: HWND,
}

const NAMED: [(Key, VIRTUAL_KEY); 8] = [
    (Key::PrintScreen, VK_SNAPSHOT),
    (Key::Pause, VK_PAUSE),
    (Key::ScrollLock, VK_SCROLL),
    (Key::Insert, VK_INSERT),
    (Key::Home, VK_HOME),
    (Key::End, VK_END),
    (Key::PageUp, VK_PRIOR),
    (Key::PageDown, VK_NEXT),
];

impl HotkeySlot {
    /// `window` receives `WM_HOTKEY`.
    pub fn new(window: HWND) -> Self {
        Self { window }
    }

    fn clear(&self) {
        // SAFETY: asks only about our own window and id; not being registered is fine.
        unsafe {
            let _ = UnregisterHotKey(Some(self.window), HOTKEY_ID);
        }
    }
}

impl HotkeyRegistrar for HotkeySlot {
    fn register(&self, hotkey: Hotkey) -> Result<(), PortError> {
        self.clear();
        let code = u32::from(virtual_key(hotkey.key()).0);
        // SAFETY: the window is ours and lives as long as the app.
        unsafe {
            RegisterHotKey(
                Some(self.window),
                HOTKEY_ID,
                flags(hotkey.modifiers()),
                code,
            )
        }
        .step("register capture key")
    }
}

impl Drop for HotkeySlot {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Keys such as Enter and Esc, taken from every program for a short while. They arrive at the window
/// as `WM_HOTKEY`.
pub struct BorrowedKeys {
    window: HWND,
    count: i32,
}

impl BorrowedKeys {
    /// A key that another program holds is left out; the mouse still works.
    pub fn new(window: HWND, keys: &[VIRTUAL_KEY]) -> Self {
        let mut count = 0;
        for (id, key) in (HOTKEY_ID + 1..).zip(keys) {
            count += 1;
            // SAFETY: the window belongs to this thread and outlives the keys.
            unsafe {
                let _ = RegisterHotKey(Some(window), id, MOD_NOREPEAT, u32::from(key.0));
            }
        }
        Self { window, count }
    }
}

impl Drop for BorrowedKeys {
    fn drop(&mut self) {
        for id in (HOTKEY_ID + 1..).take(self.count as usize) {
            // SAFETY: asks only about our own window and ids; not being registered is fine.
            unsafe {
                let _ = UnregisterHotKey(Some(self.window), id);
            }
        }
    }
}

fn flags(m: Modifiers) -> HOT_KEY_MODIFIERS {
    [
        (m.ctrl, MOD_CONTROL),
        (m.alt, MOD_ALT),
        (m.shift, MOD_SHIFT),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(MOD_NOREPEAT, |all, (_, one)| all | one)
}

fn virtual_key(key: Key) -> VIRTUAL_KEY {
    match key {
        Key::Function(n) => VIRTUAL_KEY(VK_F1.0 + u16::from(n.saturating_sub(1))),
        Key::Character(c) => VIRTUAL_KEY(c as u16),
        named => NAMED
            .iter()
            .find(|(k, _)| *k == named)
            .map_or(VK_SNAPSHOT, |(_, code)| *code),
    }
}

/// The key a person just pressed, if it can be a capture key.
pub fn key_from_code(code: u16) -> Option<Key> {
    if let Some((key, _)) = NAMED.iter().find(|(_, c)| c.0 == code) {
        return Some(*key);
    }
    let f1 = VK_F1.0;
    if (f1..f1 + 24).contains(&code) {
        return Some(Key::Function((code - f1 + 1) as u8));
    }
    char::from_u32(u32::from(code))
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .map(Key::Character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_to_windows_and_back() {
        for text in ["PrtScn", "F1", "F24", "Ctrl + D", "Alt + 9", "Ctrl + PgDn"] {
            let key = text.parse::<Hotkey>().unwrap().key();
            assert_eq!(key_from_code(virtual_key(key).0), Some(key), "{text}");
        }
        assert_eq!(key_from_code(0x11), None);
    }
}

//! The system-wide capture key.

use application::ports::{HotkeyRegistrar, PortError};
use domain::hotkey::{Hotkey, Key, Modifiers};
use windows::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, HWND, NO_ERROR, SetLastError},
    UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
        UnregisterHotKey, VIRTUAL_KEY, VK_END, VK_F1, VK_HOME, VK_INSERT, VK_NEXT, VK_PAUSE,
        VK_PRIOR, VK_SCROLL, VK_SNAPSHOT,
    },
};

use crate::error::Step;

/// Arrives in `WM_HOTKEY`.
pub const HOTKEY_ID: i32 = 1;
/// For asking a second time. Far from the numbers of the keys that are borrowed.
const SECOND_ASK: i32 = 0xB000;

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

    /// Whether Windows keeps the key for itself, although it has just said yes to us.
    ///
    /// Since build 26300 Windows 11 says yes to everyone who asks for Print Screen. It still gives
    /// the key to Snipping Tool, except while the program that asked is in front. Worse, when
    /// Windows stops using the key, the programs that stand in line never hear it: they have to let
    /// go and ask again. Asking twice tells where we stand. A key that is ours is refused because
    /// it is taken, and in the line Windows gives no reason.
    fn only_stands_in_line(&self, flags: HOT_KEY_MODIFIERS, code: u32) -> bool {
        // SAFETY: the window is ours, and a second number that was given is taken back at once.
        // The error is cleared first, because Windows leaves an old one in place.
        unsafe {
            SetLastError(NO_ERROR);
            match RegisterHotKey(Some(self.window), SECOND_ASK, flags, code) {
                Ok(()) => {
                    let _ = UnregisterHotKey(Some(self.window), SECOND_ASK);
                    true
                }
                Err(e) => e.code() != ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult(),
            }
        }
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
        let flags = flags(hotkey.modifiers());
        // SAFETY: the window is ours and lives as long as the app.
        unsafe { RegisterHotKey(Some(self.window), HOTKEY_ID, flags, code) }
            .step("register capture key")?;
        if self.only_stands_in_line(flags, code) {
            self.clear();
            return Err(PortError::System {
                what: "get the capture key from Windows",
                code: ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult().0,
            });
        }
        Ok(())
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
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
    };
    use windows::core::w;

    use super::*;

    /// The holder lets others stand in line, as Windows does for Print Screen.
    const LETS_OTHERS_IN_LINE: HOT_KEY_MODIFIERS = HOT_KEY_MODIFIERS(0x200);
    /// Nobody has this key on the keyboard.
    const RARE: &str = "Ctrl + Alt + Shift + F24";

    struct Hidden(HWND);

    impl Hidden {
        fn new() -> Self {
            // SAFETY: a plain window of a class that Windows has, never shown.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("Static"),
                    None,
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    None,
                    None,
                )
            };
            Self(window.unwrap())
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: the window is ours, and the thread that made it is still the one that runs.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn a_key_counts_as_ours_only_when_presses_really_come_here() {
        let hotkey: Hotkey = RARE.parse().unwrap();
        let mut holder = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "hotkey::tests::child_that_holds_a_key_as_windows_does",
                "--nocapture",
            ])
            .env("SNAPKUB_TEST_HOLD", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = BufReader::new(holder.stdout.take().unwrap()).lines();
        let holds = said
            .by_ref()
            .map_while(Result::ok)
            .find_map(|line| line.split_once("holds: ").map(|(_, yes)| yes == "true"));

        let window = Hidden::new();
        let slot = HotkeySlot::new(window.0);
        // An older Windows does not know this kind of holder.
        if holds == Some(true) {
            assert!(slot.register(hotkey).is_err());
        }
        // It lets go of the key when it ends.
        drop(holder.stdin.take());
        assert!(holder.wait().unwrap().success());
        let late = Instant::now() + Duration::from_secs(5);
        while slot.register(hotkey).is_err() {
            assert!(Instant::now() < late);
            thread::sleep(Duration::from_millis(20));
        }

        let second = Hidden::new();
        assert!(HotkeySlot::new(second.0).register(hotkey).is_err());
        drop(slot);
        assert!(HotkeySlot::new(second.0).register(hotkey).is_ok());
    }

    #[test]
    fn child_that_holds_a_key_as_windows_does() {
        if std::env::var_os("SNAPKUB_TEST_HOLD").is_none() {
            return;
        }
        let hotkey: Hotkey = RARE.parse().unwrap();
        let window = Hidden::new();
        let flags = flags(hotkey.modifiers()) | LETS_OTHERS_IN_LINE;
        let code = u32::from(virtual_key(hotkey.key()).0);
        // SAFETY: the window is ours and stays until the end.
        let holds = unsafe { RegisterHotKey(Some(window.0), HOTKEY_ID, flags, code) };
        println!("holds: {}", holds.is_ok());
        // Until the test lets go of the other end.
        let _ = std::io::stdin().read_line(&mut String::new());
    }

    #[test]
    fn keys_go_to_windows_and_back() {
        for text in ["PrtScn", "F1", "F24", "Ctrl + D", "Alt + 9", "Ctrl + PgDn"] {
            let key = text.parse::<Hotkey>().unwrap().key();
            assert_eq!(key_from_code(virtual_key(key).0), Some(key), "{text}");
        }
        assert_eq!(key_from_code(0x11), None);
    }
}

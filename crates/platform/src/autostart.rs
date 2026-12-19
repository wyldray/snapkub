//! Starting with Windows. The registry is the only place this is kept, so it can never disagree
//! with a copy of ours.

use std::os::windows::ffi::OsStrExt;

use application::ports::{Autostart, PortError};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
            RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
        },
    },
    core::{PCWSTR, w},
};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("SnapKub");
/// Where Windows keeps what people switched off in Task Manager or in its own settings.
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// The longest path Windows knows, with its quotes and closing zero.
const LONGEST: usize = 32_770;

pub struct RunKey;

impl RunKey {
    /// People switched it off outside the app. Windows marks that with an odd first byte.
    fn is_held_back() -> bool {
        read(APPROVED, RRF_RT_REG_BINARY, 64)
            .and_then(|v| v.first().copied())
            .is_some_and(|state| state & 1 == 1)
    }

    /// What Windows will start is this very file, not one from an older place.
    fn starts_us() -> bool {
        let stored = read(RUN, RRF_RT_REG_SZ, LONGEST).map(|v| String::from_utf16_lossy(&v));
        let ours = command().ok().map(|v| String::from_utf16_lossy(&v));
        match (stored, ours) {
            (Some(stored), Some(ours)) => stored.eq_ignore_ascii_case(&ours),
            _ => false,
        }
    }
}

impl Autostart for RunKey {
    fn is_on(&self) -> bool {
        Self::starts_us() && !Self::is_held_back()
    }

    fn set(&self, on: bool) -> Result<(), PortError> {
        let done = if on {
            let command = command()?;
            let bytes = (command.len() * 2) as u32;
            if Self::is_held_back() {
                // People now ask for it here, so the older "no" is out of date.
                // SAFETY: removes only our own value.
                unsafe {
                    let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
                }
            }
            // SAFETY: the buffer is UTF-16 with its closing zero, and `bytes` is its full length.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    NAME,
                    REG_SZ.0,
                    Some(command.as_ptr().cast()),
                    bytes,
                )
            }
        } else {
            // SAFETY: removes only our own value.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
        };
        match done {
            ERROR_SUCCESS => Ok(()),
            ERROR_FILE_NOT_FOUND if !on => Ok(()),
            WIN32_ERROR(code) => Err(PortError::System {
                what: "change start with Windows",
                code: code as i32,
            }),
        }
    }
}

/// Our own value under `key`, at most `longest` units of two bytes.
fn read(key: PCWSTR, kind: REG_ROUTINE_FLAGS, longest: usize) -> Option<Vec<u16>> {
    let mut value = vec![0u16; longest];
    let mut bytes = (longest * 2) as u32;
    // SAFETY: the buffer holds `bytes` bytes, and Windows writes no more than that.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            NAME,
            kind,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    }
    .is_ok()
    .then(|| {
        value.truncate((bytes as usize).div_ceil(2));
        value
    })
}

/// The path in quotes, so a folder name with spaces cannot start another program.
fn command() -> Result<Vec<u16>, PortError> {
    let path = std::env::current_exe().map_err(|e| PortError::System {
        what: "find our own file",
        code: e.raw_os_error().unwrap_or(-1),
    })?;
    let quote = u16::from(b'"');
    Ok(std::iter::once(quote)
        .chain(path.as_os_str().encode_wide())
        .chain([quote, 0])
        .collect())
}

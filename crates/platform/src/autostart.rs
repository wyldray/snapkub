//! Starting with Windows. The registry is the only place this is kept, so it can never disagree
//! with a copy of ours.

use std::os::windows::ffi::OsStrExt;

use application::ports::{Autostart, PortError};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
    },
    core::{PCWSTR, w},
};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("SnapKub");

pub struct RunKey;

impl Autostart for RunKey {
    fn is_on(&self) -> bool {
        // SAFETY: only asks whether a text value exists; nothing is written.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                RRF_RT_REG_SZ,
                None,
                None,
                None,
            )
        }
        .is_ok()
    }

    fn set(&self, on: bool) -> Result<(), PortError> {
        let done = if on {
            let command = command()?;
            let bytes = (command.len() * 2) as u32;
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

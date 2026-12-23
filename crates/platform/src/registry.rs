//! The few registry calls that "start with Windows", the installer and the web window have in common.
//! Everything that is written is below `HKEY_CURRENT_USER`, nothing is read without a bound, and a value
//! that is of another kind or too big is the same as no value.

use std::{os::windows::ffi::OsStrExt, path::Path};

use application::ports::PortError;
use windows::{
    Win32::{
        Foundation::{
            ERROR_BAD_PATHNAME, ERROR_FILE_NOT_FOUND, ERROR_FILENAME_EXCED_RANGE,
            ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR,
        },
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_ROUTINE_FLAGS,
            REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_ANY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegCloseKey, RegDeleteKeyValueW, RegDeleteKeyW, RegGetValueW, RegOpenKeyExW,
            RegSetKeyValueW,
        },
    },
    core::PCWSTR,
};

/// The longest command Windows will start, with its quotes and closing zero, in units of two bytes.
pub(crate) const LONGEST_COMMAND: usize = 32_770;

/// What one value held, whatever its kind, to be put back as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub kind: REG_VALUE_TYPE,
    pub data: Vec<u8>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn failed(what: &'static str, code: WIN32_ERROR) -> PortError {
    PortError::System {
        what,
        code: code.0 as i32,
    }
}

/// Where a value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Root {
    /// People can change what is here, and so can everything that they run.
    Person,
    /// Only administrators can.
    Machine,
}

/// `value` of `subkey`, at most `longest` bytes. Only the kinds in `kinds` are looked at.
pub(crate) fn read(
    root: Root,
    subkey: &str,
    value: &str,
    kinds: REG_ROUTINE_FLAGS,
    longest: usize,
) -> Option<Stored> {
    let (subkey, value) = (wide(subkey), wide(value));
    let mut data = vec![0u8; longest];
    let mut size = u32::try_from(longest).ok()?;
    let mut kind = REG_VALUE_TYPE::default();
    let root = match root {
        Root::Person => HKEY_CURRENT_USER,
        Root::Machine => HKEY_LOCAL_MACHINE,
    };
    // SAFETY: the texts end in zero, and the buffer holds `size` bytes, so Windows writes no more.
    let found = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            kinds,
            Some(&mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    found.is_ok().then(|| {
        data.truncate(size as usize);
        Stored { kind, data }
    })
}

/// Any kind of value, as it is, for putting it back later.
pub(crate) fn read_any(subkey: &str, value: &str, longest: usize) -> Option<Stored> {
    read(
        Root::Person,
        subkey,
        value,
        RRF_RT_ANY | RRF_NOEXPAND,
        longest,
    )
}

/// A whole number of four bytes.
pub(crate) fn read_number(root: Root, subkey: &str, value: &str) -> Option<u32> {
    let stored = read(root, subkey, value, RRF_RT_REG_DWORD, size_of::<u32>())?;
    Some(u32::from_le_bytes(stored.data.try_into().ok()?))
}

/// A text of at most `longest` units. Anything else, such as bad UTF-16, is no text.
pub(crate) fn read_text(subkey: &str, value: &str, longest: usize) -> Option<String> {
    read_text_in(Root::Person, subkey, value, longest)
}

pub(crate) fn read_text_in(
    root: Root,
    subkey: &str,
    value: &str,
    longest: usize,
) -> Option<String> {
    let stored = read(root, subkey, value, RRF_RT_REG_SZ, longest * 2)?;
    let units: Vec<u16> = stored
        .data
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16(&units).ok()
}

pub(crate) fn write(
    subkey: &str,
    value: &str,
    kind: REG_VALUE_TYPE,
    data: &[u8],
) -> Result<(), PortError> {
    let (subkey, value) = (wide(subkey), wide(value));
    let size =
        u32::try_from(data.len()).map_err(|_| failed("write a value", ERROR_BAD_PATHNAME))?;
    // SAFETY: the texts end in zero, and `size` is the full length of the data.
    let done = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            kind.0,
            Some(data.as_ptr().cast()),
            size,
        )
    };
    match done {
        ERROR_SUCCESS => Ok(()),
        code => Err(failed("write a value", code)),
    }
}

/// `text` is UTF-16 with its closing zero.
pub(crate) fn write_text(subkey: &str, value: &str, text: &[u16]) -> Result<(), PortError> {
    let bytes: Vec<u8> = text.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    write(subkey, value, REG_SZ, &bytes)
}

pub(crate) fn write_number(subkey: &str, value: &str, number: u32) -> Result<(), PortError> {
    write(subkey, value, REG_DWORD, &number.to_le_bytes())
}

/// Only the one value. It is no error that it is not there.
pub(crate) fn remove_value(subkey: &str, value: &str) -> Result<(), PortError> {
    let (subkey, value) = (wide(subkey), wide(value));
    // SAFETY: the texts end in zero and outlive the call.
    let done = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
        )
    };
    match done {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        code => Err(failed("remove a value", code)),
    }
}

/// The key with its values, but never with keys below it. It is no error that it is not there.
pub(crate) fn remove_key(subkey: &str) -> Result<(), PortError> {
    let subkey = wide(subkey);
    // SAFETY: the text ends in zero and outlives the call.
    let done = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr())) };
    match done {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        code => Err(failed("remove a key", code)),
    }
}

pub(crate) fn key_exists(subkey: &str) -> bool {
    let subkey = wide(subkey);
    let mut key = HKEY::default();
    // SAFETY: the text ends in zero, and the key that is opened is closed again at once.
    unsafe {
        let opened = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        );
        if opened == ERROR_SUCCESS {
            let _ = RegCloseKey(key);
        }
        opened == ERROR_SUCCESS
    }
}

/// The path in quotes, so a folder name with spaces cannot start another program, then `argument`.
/// In UTF-16 with its closing zero. A path that Windows would not start is refused.
pub(crate) fn command_line(program: &Path, argument: Option<&str>) -> Result<Vec<u16>, PortError> {
    let quote = u16::from(b'"');
    let path: Vec<u16> = program.as_os_str().encode_wide().collect();
    if path.contains(&quote) || path.contains(&0) {
        return Err(failed("make a command", ERROR_BAD_PATHNAME));
    }
    let mut line = vec![quote];
    line.extend(path);
    line.push(quote);
    if let Some(argument) = argument {
        line.push(u16::from(b' '));
        line.extend(argument.encode_utf16());
    }
    line.push(0);
    if line.len() > LONGEST_COMMAND {
        return Err(failed("make a command", ERROR_FILENAME_EXCED_RANGE));
    }
    Ok(line)
}

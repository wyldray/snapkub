//! Plain text on the clipboard, for what people type into a picture.

use application::ports::{CopyCount, PortError};
use windows::Win32::{
    Foundation::{HGLOBAL, HWND},
    System::{
        DataExchange::{EmptyClipboard, GetClipboardData},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
};

use super::{Open, put_bytes};
use crate::error::Step;

const FORMAT: u32 = CF_UNICODETEXT.0 as u32;

/// Puts `words` on the clipboard in place of what is there. `owner` is a window of ours. The answer tells
/// later whether they are still there.
pub fn put(owner: HWND, words: &str) -> Result<CopyCount, PortError> {
    let bytes: Vec<u8> = words
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let open = Open::new(owner)?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.step("empty clipboard")?;
    put_bytes(FORMAT, &bytes, false)?;
    // Closing is the last change.
    drop(open);
    Ok(super::count())
}

/// The text on the clipboard, or the first `most` characters of it. Another program wrote it,
/// so neither its length nor its content can be trusted.
pub fn get(owner: HWND, most: usize) -> Option<String> {
    let _open = Open::new(owner).ok()?;
    // SAFETY: the clipboard is open. The block stays Windows' own.
    let block = HGLOBAL(unsafe { GetClipboardData(FORMAT) }.ok()?.0);
    // SAFETY: the block lives while the clipboard is open, and no more of it is read than it has.
    let units = unsafe {
        let start = GlobalLock(block).cast::<u8>();
        if start.is_null() {
            return None;
        }
        // A character is one or two units of two bytes each.
        let len = GlobalSize(block).min(most.saturating_mul(4));
        let bytes = std::slice::from_raw_parts(start, len);
        let units: Vec<u16> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|unit| *unit != 0)
            .collect();
        let _ = GlobalUnlock(block);
        units
    };
    let letters = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER));
    Some(letters.take(most).collect())
}

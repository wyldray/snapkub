//! A video on the clipboard. It is a file that people keep, so unlike the pictures of a set it is put
//! there for good and stays when the app goes.

use std::path::Path;

use application::ports::{ClipboardWriter, CopyCount, PortError};

use super::{Clipboard, DROPEFFECT_COPY, Open, put_bytes, put_files};
use crate::error::Step;
use windows::Win32::System::{DataExchange::EmptyClipboard, Ole::CF_HDROP};

impl Clipboard {
    /// Puts `file` on the clipboard in place of what is there. The answer tells later whether it is
    /// still there.
    pub fn put_film(&self, file: &Path) -> Result<CopyCount, PortError> {
        let open = Open::new(self.owner)?;
        self.empty()?;
        self.offer.replace(None);
        self.put_flags()?;
        put_bytes(
            self.formats.drop_effect,
            &DROPEFFECT_COPY.to_le_bytes(),
            false,
        )?;
        put_files(u32::from(CF_HDROP.0), &[file.to_owned()])?;
        // Closing is the last change.
        drop(open);
        Ok(self.count())
    }

    /// Takes the video away again, unless something else has been copied since.
    pub fn take_film_off(&self, put: CopyCount) {
        if self.count() != put {
            return;
        }
        if let Ok(_open) = Open::new(self.owner) {
            // SAFETY: the clipboard is open. If it fails, a paste finds no file.
            let _ = unsafe { EmptyClipboard() }.step("empty clipboard");
        }
    }
}

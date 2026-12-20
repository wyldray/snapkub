//! What the dialogs for saving and for opening have in common.

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

use application::ports::PortError;
use windows::Win32::{
    Foundation::ERROR_CANCELLED,
    System::Com::CoTaskMemFree,
    UI::Shell::{
        FOLDERID_Pictures, IFileDialog, IShellItem, KF_FLAG_DEFAULT, SHGetKnownFolderItem,
        SIGDN_FILESYSPATH,
    },
};

use crate::error::Step;

/// Only until people have chosen a file somewhere: after that Windows remembers where.
pub(crate) fn begin_in_pictures(dialog: &IFileDialog) {
    // SAFETY: the dialog is alive, and whoever made it runs COM on this thread.
    unsafe {
        let pictures: Result<IShellItem, _> =
            SHGetKnownFolderItem(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None);
        if let Ok(pictures) = pictures {
            let _ = dialog.SetDefaultFolder(&pictures);
        }
    }
}

/// The chosen file, or `None` when people changed their mind.
pub(crate) fn ask(dialog: &IFileDialog) -> Result<Option<PathBuf>, PortError> {
    // SAFETY: the dialog is alive. Windows allocates the path, and it is freed once after it has been
    // copied.
    unsafe {
        match dialog.Show(None) {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown.step("show the file dialog")?,
        }
        let path = dialog
            .GetResult()
            .and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH))
            .step("read the chosen file")?;
        let chosen = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(chosen))
    }
}

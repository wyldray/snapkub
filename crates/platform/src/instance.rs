//! Only one SnapKub runs at a time.

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::{
            LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories},
            Threading::CreateMutexW,
        },
    },
    core::HSTRING,
};

/// Loads libraries from the Windows folder only, never from the folder the app lies in.
pub fn trust_only_windows_libraries() {
    // SAFETY: changes only where this process looks for libraries.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

pub struct OnlyOne(HANDLE);

impl OnlyOne {
    /// `None` when another copy already runs for this person under this name.
    pub fn claim(name: &str) -> Option<Self> {
        let name = HSTRING::from(format!(r"Local\{name}"));
        // SAFETY: the name outlives the call.
        let handle = unsafe { CreateMutexW(None, false, &name) }.ok()?;
        // SAFETY: read straight after the call it belongs to.
        let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let claim = Self(handle);
        (!taken).then_some(claim)
    }
}

impl Drop for OnlyOne {
    fn drop(&mut self) {
        // SAFETY: the handle is ours.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

//! What holds for the process as a whole: only one SnapKub runs at a time, it trusts only Windows'
//! own libraries, and it leaves nothing behind when it crashes.

use std::panic;

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::{
            Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode},
            ErrorReporting::{WER_FAULT_REPORTING_FLAG_NOHEAP, WerSetFlags},
            LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories},
            Threading::{CreateMutexW, GetCurrentProcess, TerminateProcess},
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

/// Pictures of people's screens and the text in them must not leave the app, and the reports that
/// Windows makes of a crash hold parts of what was in memory.
pub fn make_no_crash_reports() {
    // SAFETY: changes only what Windows does when this process, or one it starts, crashes.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        let _ = WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP);
    }
    // The usual end after a panic asks for a report, whatever the mode is. The words of the panic
    // could hold something of people's, and where it happened does not.
    panic::set_hook(Box::new(|about| {
        if let Some(place) = about.location() {
            eprintln!("stopped at {place}");
        }
        // SAFETY: ends this process at once. Nothing runs after it.
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), CRASHED);
        }
    }));
}

/// What the process answers when it ends because of a mistake in the program.
pub const CRASHED: u32 = 3;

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

//! How much memory the app really uses: the same number as Task Manager's Memory column.

use std::mem::size_of;

use windows::Win32::System::{
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
    Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
};

/// Private working set in bytes.
pub fn in_use() -> usize {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure is the documented longer form of the one the call expects, and `cb`
    // tells Windows so.
    unsafe {
        let _ = K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast(), m.cb);
    }
    m.PrivateWorkingSetSize
}

/// Gives pages we are done with back to Windows. For the moment the last window closes.
pub fn give_back() {
    // SAFETY: this exact pair of values is how Windows takes the request.
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

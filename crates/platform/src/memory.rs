//! How much memory the app really uses: the same number as Task Manager's Memory column.

use std::mem::size_of;

use windows::Win32::System::{
    Memory::{HeapOptimizeResources, HeapSetInformation},
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
    SystemServices::{
        HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
    },
    Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
};

/// Private working set in bytes.
pub fn in_use() -> usize {
    counters().PrivateWorkingSetSize
}

/// Everything the app has asked for, whether it sits in memory right now or not. A leak shows here.
pub fn promised() -> usize {
    counters().PrivateUsage
}

fn counters() -> PROCESS_MEMORY_COUNTERS_EX2 {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure is the documented longer form of the one the call expects, and `cb`
    // tells Windows so.
    unsafe {
        let _ = K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast(), m.cb);
    }
    m
}

/// Gives memory we are done with back to Windows. For the moment the last window closes.
pub fn give_back() {
    let wish = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: no heap means every heap of this process, and the size belongs to `wish`. The pair of
    // values after that is how Windows takes the request to empty the working set.
    unsafe {
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some((&raw const wish).cast()),
            size_of::<HEAP_OPTIMIZE_RESOURCES_INFORMATION>(),
        );
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

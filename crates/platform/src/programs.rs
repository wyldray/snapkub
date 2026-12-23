//! Starting other programs, one at a time.
//!
//! A handle that one new program should inherit goes to every other one that starts at the same moment as well,
//! unless that one is told exactly which handles it gets. So all of the app's programs start through here.

use std::{
    io,
    process::{Child, Command},
    sync::{Mutex, MutexGuard, PoisonError},
};

static STARTING: Mutex<()> = Mutex::new(());

/// Nothing else starts as long as the answer is kept.
pub(crate) fn alone() -> MutexGuard<'static, ()> {
    // It guards no value that a panic could leave half done.
    STARTING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn spawn(command: &mut Command) -> io::Result<Child> {
    let _alone = alone();
    command.spawn()
}

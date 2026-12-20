//! What a mistake in the program leaves behind. The test starts itself a second time to crash.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{env, process::Command};

use platform::instance::{CRASHED, make_no_crash_reports};

#[test]
fn a_crash_ends_the_process_at_once_and_does_not_repeat_its_words() {
    let end = Command::new(env::current_exe().unwrap())
        .args(["crashes", "--exact", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&end.stderr);
    assert_eq!(end.status.code(), Some(CRASHED as i32), "{told}");
    assert!(
        told.contains("stopped at") && !told.contains("something private"),
        "{told}"
    );
}

#[test]
#[ignore = "the other test starts this one"]
fn crashes() {
    make_no_crash_reports();
    panic!("something private");
}

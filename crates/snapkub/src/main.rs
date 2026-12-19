#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]

use std::{process::ExitCode, sync::Arc};

use platform::screens::Desk;

fn main() -> ExitCode {
    snapkub::run(Arc::new(Desk), "SnapKub.Running")
}

//! SnapKub: press a key, choose a part of the screen, paste the picture.
#![forbid(unsafe_code)]

mod app;
mod asks;
mod bench;
mod board_window;
mod card_window;
mod easel;
mod editor_window;
mod pin_window;
mod pins;
mod placing;
mod set_corner;
mod settings_window;
mod texts;

use std::{process::ExitCode, sync::Arc};

use application::ports::ScreenSource;
use ocr::OpenThaiReader;
use platform::{
    event_loop,
    host::greet_running_copy,
    instance::{OnlyOne, make_no_crash_reports, trust_only_windows_libraries},
    reading, save, shell,
};
use ui::strings;

use crate::app::App;

/// The whole life of the app. `source` is where pictures of the screens come from. Only one copy
/// runs under each `name`.
pub fn run(source: Arc<dyn ScreenSource>, name: &str) -> ExitCode {
    trust_only_windows_libraries();
    make_no_crash_reports();
    let flag = std::env::args_os().nth(1).unwrap_or_default();
    if flag == save::FLAG {
        return save::run_dialog(save::Words {
            title: strings::APP,
            cannot_write: strings::notice::PLACE_FAILED,
        });
    }
    if flag == reading::FLAG {
        return reading::run(&OpenThaiReader::default());
    }
    let Some(_only) = OnlyOne::claim(name) else {
        greet_running_copy();
        return ExitCode::SUCCESS;
    };
    match App::start(source) {
        Ok(mut app) => event_loop::run(|| app.turn()),
        Err(_) => shell::alert(strings::APP, strings::notice::CANNOT_START),
    }
    ExitCode::SUCCESS
}

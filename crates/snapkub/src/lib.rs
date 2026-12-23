//! SnapKub: press a key, choose a part of the screen, paste the picture.
#![forbid(unsafe_code)]

mod app;
mod asks;
mod bench;
mod board_window;
mod card_window;
mod easel;
mod editor_window;
mod farewell_window;
mod filming;
mod long_window;
mod pin_window;
mod pins;
mod placing;
mod record_window;
mod set_corner;
mod settings_window;
mod setup;
mod texts;
mod visiting;
mod wait_window;
mod web_window;

use std::{
    process::ExitCode,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

use application::ports::ScreenSource;
use ocr::OpenThaiReader;
use platform::{
    event_loop,
    host::greet_running_copy,
    install::Places,
    instance::{OnlyOne, make_no_crash_reports, trust_only_windows_libraries},
    open, reading, recording, save, shell,
};
use ui::strings;

use crate::app::App;

/// How long a copy that is ending may take.
const PATIENCE: Duration = Duration::from_secs(5);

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
    if flag == open::FLAG {
        return open::run_dialog(open::Words {
            app: strings::APP,
            title: strings::editor::BROWSE_TITLE,
            pictures: strings::editor::BROWSE_KINDS,
            cannot_read: strings::notice::PICTURE_UNREADABLE,
            too_large: strings::notice::PICTURE_TOO_LARGE,
        });
    }
    if flag == reading::FLAG {
        return reading::run(&OpenThaiReader::default());
    }
    if flag == recording::FLAG {
        return recording::run();
    }
    if flag == shell::BIN_FLAG {
        return shell::run_bin(&std::env::args_os().nth(2).unwrap_or_default());
    }
    if flag == reading::PRIVATE_FLAG {
        return reading::run_find_private(&OpenThaiReader::default());
    }
    let program = std::env::current_exe().unwrap_or_default();
    let after_flag = std::env::args_os().nth(2).unwrap_or_default();
    if let Some(errand) = setup::errand(&program, &flag, &after_flag) {
        return match Places::of_this_person() {
            Ok(places) => setup::run(errand, places, source),
            Err(_) => {
                shell::alert(strings::APP, strings::setup::CANNOT_SHOW);
                ExitCode::FAILURE
            }
        };
    }
    let Some(_only) = claim(name) else {
        return ExitCode::SUCCESS;
    };
    match App::start(source) {
        Ok(mut app) => event_loop::run(|| app.turn()),
        Err(_) => shell::alert(strings::APP, strings::notice::CANNOT_START),
    }
    ExitCode::SUCCESS
}

/// `None` when another copy runs. It has been told, and shows itself. One that is just ending has no
/// window any more, and its place is free a moment later.
fn claim(name: &str) -> Option<OnlyOne> {
    let until = Instant::now() + PATIENCE;
    loop {
        if let Some(only) = OnlyOne::claim(name) {
            return Some(only);
        }
        if greet_running_copy() {
            return None;
        }
        if Instant::now() > until {
            shell::alert(strings::APP, strings::notice::CANNOT_START);
            return None;
        }
        sleep(Duration::from_millis(100));
    }
}

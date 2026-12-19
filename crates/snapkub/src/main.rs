//! SnapKub: press a key, choose a part of the screen, paste the picture.
#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]

mod app;
mod placing;
mod settings_window;

use platform::{
    event_loop,
    host::greet_running_copy,
    instance::{OnlyOne, trust_only_windows_libraries},
    shell,
};
use ui::strings;

use crate::app::App;

fn main() {
    trust_only_windows_libraries();
    let Some(_only) = OnlyOne::claim() else {
        greet_running_copy();
        return;
    };
    match App::start() {
        Ok(mut app) => event_loop::run(|| app.turn()),
        Err(_) => shell::alert(strings::APP, strings::notice::CANNOT_START),
    }
}

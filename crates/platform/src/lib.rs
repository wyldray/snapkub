//! Windows, behind the ports that `application` defines. All `unsafe` here is wrapped in small
//! safe functions, and every Windows resource is returned by `Drop`.

pub mod autostart;
pub mod clipboard;
pub mod codec;
mod com;
pub mod dib;
mod error;
pub mod event_loop;
mod file_dialog;
pub mod focus;
pub mod host;
pub mod hotkey;
pub mod install;
pub mod instance;
mod job;
pub mod memory;
pub mod open;
pub mod order;
mod photo;
mod pipe;
pub mod preferences;
mod programs;
pub mod reading;
pub mod recording;
mod registry;
pub mod save;
pub mod screens;
pub mod session_end;
pub mod set_store;
pub mod settings_store;
pub mod shell;
pub mod snipping_tool;
#[cfg(feature = "stage")]
pub mod stage;
pub mod tray;
pub mod web;
pub mod wheel;
pub mod window;
pub mod windows_finder;

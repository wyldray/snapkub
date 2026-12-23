//! Asking Windows itself to show something, or to put a file into the bin.

use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::mpsc::{Receiver, channel},
    thread,
};

use application::ports::PortError;
use windows::{
    Win32::{
        Foundation::MAX_PATH,
        System::SystemInformation::GetSystemWindowsDirectoryW,
        UI::{
            Shell::{
                FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
                FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW, ShellExecuteW,
            },
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, MB_ICONWARNING, MessageBoxW, SW_SHOWNORMAL,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::{com::Com, error::told, host::Waker, programs};

/// The page with the switch that gives Print Screen to Snipping Tool.
pub fn open_keyboard_settings() {
    // SAFETY: every text is a constant.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:easeofaccess-keyboard"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// Opens a file with the program that people have for it.
pub fn open_file(file: &Path) -> Result<(), PortError> {
    let mut quoted = OsString::from("\"");
    quoted.push(file);
    quoted.push("\"");
    ask_explorer(&quoted)
}

/// Shows the folder that a file is in, with the file picked.
pub fn show_in_folder(file: &Path) -> Result<(), PortError> {
    let mut pick = OsString::from("/select,\"");
    pick.push(file);
    pick.push("\"");
    ask_explorer(&pick)
}

/// Explorer does it in a process of its own, so nothing that other programs add to it gets into the app.
/// The name of a file never holds a quotation mark.
fn ask_explorer(what: &OsStr) -> Result<(), PortError> {
    let mut folder = [0u16; MAX_PATH as usize];
    // SAFETY: plain calls. The buffer is ours, and what is written into it is not longer.
    let len = unsafe {
        // What opens may come to the front, because people have just asked for it.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        GetSystemWindowsDirectoryW(Some(&mut folder))
    };
    let folder = folder.get(..len as usize).filter(|f| !f.is_empty());
    let folder = folder.ok_or(PortError::NotOffered)?;
    let explorer = PathBuf::from(OsString::from_wide(folder)).join("explorer.exe");
    told(
        "ask Explorer",
        programs::spawn(Command::new(explorer).raw_arg(what)).map(drop),
    )
}

/// Says that this process is there to put the video named after it into the bin.
pub const BIN_FLAG: &str = "--bin";

/// Puts a video into the bin. Whether it went there comes a little later, and `waker` is told. Where there
/// is no bin for it, Windows asks people first. A process of its own does it, because Windows loads a lot
/// for that and never lets go of it.
pub fn put_into_bin(file: &Path, waker: Waker) -> Receiver<bool> {
    let (tell, gone) = channel();
    let file = file.to_owned();
    // When there is no thread for it, the other end hears that nobody will answer.
    let _ = thread::Builder::new()
        .name("bin".to_owned())
        .spawn(move || {
            let _ = tell.send(ask_for_bin(&file).unwrap_or(false));
            waker.wake();
        });
    gone
}

fn ask_for_bin(file: &Path) -> io::Result<bool> {
    if !is_video(file) {
        return Ok(false);
    }
    let mut command = Command::new(std::env::current_exe()?);
    let mut child = programs::spawn(command.arg(BIN_FLAG).arg(file))?;
    // SAFETY: passes on the right to come to the front, which people's click gave us.
    unsafe {
        let _ = AllowSetForegroundWindow(child.id());
    }
    Ok(child.wait()?.success())
}

/// What the process is for that `BIN_FLAG` starts.
pub fn run_bin(file: &OsStr) -> ExitCode {
    let file = Path::new(file);
    if !is_video(file) {
        return ExitCode::FAILURE;
    }
    let mut name: Vec<u16> = file.as_os_str().encode_wide().collect();
    // This is a list, and its end is one more zero.
    name.extend([0, 0]);
    match Com::start() {
        Ok(_com) if bin(&name) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

/// One file with its whole name. It is there, so the name cannot be a pattern for several.
fn is_video(file: &Path) -> bool {
    let kind = file.extension();
    kind.is_some_and(|kind| kind.eq_ignore_ascii_case("mp4"))
        && file.is_absolute()
        && file.is_file()
}

fn bin(name: &[u16]) -> bool {
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING;
    let mut what = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(name.as_ptr()),
        fFlags: flags.0 as u16,
        ..Default::default()
    };
    // SAFETY: the list of names ends with two zeros and lives through the call, and so does the struct.
    let failed = unsafe { SHFileOperationW(&mut what) };
    failed == 0 && !what.fAnyOperationsAborted.as_bool()
}

/// For the one case where the app cannot show a window of its own: it could not start.
pub fn alert(title: &str, text: &str) {
    // SAFETY: both texts outlive the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_ICONWARNING,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_one_video_with_its_whole_name_can_go_into_the_bin() {
        let folder = std::env::temp_dir().join(format!("snapkub-bin-{}", std::process::id()));
        fs::create_dir_all(folder.join("folder.mp4")).unwrap();
        for name in ["film.mp4", "film.MP4.txt", "none"] {
            fs::write(folder.join(name), b"").unwrap();
        }
        assert!(is_video(&folder.join("film.mp4")));
        for name in ["film.MP4.txt", "none", "folder.mp4", "*.mp4", "gone.mp4"] {
            assert!(!is_video(&folder.join(name)), "{name}");
        }
        assert!(!is_video(Path::new("film.mp4")) && !is_video(Path::new("")));
        fs::remove_dir_all(folder).unwrap();
    }
}

//! Asking Windows itself to show something, or to put a file into the bin.

use std::{
    ffi::{OsStr, OsString},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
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

use crate::{com::Com, error::told, host::Waker};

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
        Command::new(explorer).raw_arg(what).spawn().map(drop),
    )
}

/// Puts a file into the bin. Whether it went there comes a little later, and `waker` is told. Where there
/// is no bin for it, Windows asks people first.
pub fn put_into_bin(file: &Path, waker: Waker) -> Receiver<bool> {
    let (tell, gone) = channel();
    let mut name: Vec<u16> = file.as_os_str().encode_wide().collect();
    // This is a list, and its end is one more zero.
    name.extend([0, 0]);
    // When there is no thread for it, the other end hears that nobody will answer.
    let _ = thread::Builder::new()
        .name("bin".to_owned())
        .spawn(move || {
            let _ = tell.send(Com::start().is_ok_and(|_com| bin(&name)));
            waker.wake();
        });
    gone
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

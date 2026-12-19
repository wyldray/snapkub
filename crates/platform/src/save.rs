//! Saves a picture where people want it.
//!
//! The file dialog runs in a process of its own, which is this same program started with `FLAG`.
//! Windows loads a great deal for that dialog, add-ons of other programs included. None of it
//! should stay behind in an app that waits all day, or be able to bring that app down.

use std::{
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
};

use application::ports::PortError;
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, SYSTEMTIME},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            SystemInformation::GetLocalTime,
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOLDERID_Pictures, FOS_FORCEFILESYSTEM,
                FOS_OVERWRITEPROMPT, FileSaveDialog, IFileSaveDialog, IShellItem, KF_FLAG_DEFAULT,
                SHGetKnownFolderItem, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::AllowSetForegroundWindow,
        },
    },
    core::{HSTRING, w},
};

use crate::{error::Step, host::Waker, shell};

/// Starts the program as the file dialog. The picture comes in through the standard input.
pub const FLAG: &str = "--save";

/// No picture the app can make is this large. More than this did not come from us.
const LARGEST_PNG: u64 = 512 * 1024 * 1024;

const SAVED: u8 = 0;
const CANCELLED: u8 = 1;
const FAILED: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Saved,
    Cancelled,
    /// The dialog could not be shown.
    Failed,
}

/// Asks people where to save, one picture at a time, without holding anything up.
pub struct Saver {
    waker: Waker,
    asking: Option<Receiver<Answer>>,
}

impl Saver {
    /// `waker` is told when there is an answer.
    pub fn new(waker: Waker) -> Self {
        Self {
            waker,
            asking: None,
        }
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    pub fn ask(&mut self, png: Arc<[u8]>) -> Result<(), PortError> {
        let start = || {
            let mut child = Command::new(std::env::current_exe()?)
                .arg(FLAG)
                .stdin(Stdio::piped())
                .spawn()?;
            // SAFETY: passes on the right to come to the front, which people's click gave us.
            unsafe {
                let _ = AllowSetForegroundWindow(child.id());
            }
            let (send, answer) = channel();
            let waker = self.waker;
            thread::Builder::new()
                .name("save".to_owned())
                .spawn(move || {
                    let _ = send.send(wait_for(&mut child, &png));
                    waker.wake();
                })?;
            Ok(answer)
        };
        self.asking = Some(told("start the file dialog", start())?);
        Ok(())
    }

    /// What people decided, once.
    pub fn answer(&mut self) -> Option<Answer> {
        let answer = match self.asking.as_ref()?.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Answer::Failed,
        };
        self.asking = None;
        Some(answer)
    }
}

fn wait_for(child: &mut Child, png: &[u8]) -> Answer {
    // Closing the pipe tells the other side that the picture is complete. Should the writing fail,
    // the other side notices that too.
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(png);
    }
    match child.wait().ok().and_then(|status| status.code()) {
        Some(code) if code == i32::from(SAVED) => Answer::Saved,
        Some(code) if code == i32::from(CANCELLED) => Answer::Cancelled,
        _ => Answer::Failed,
    }
}

/// What to say when the chosen place cannot be written to. The dialog comes back after it.
#[derive(Clone, Copy)]
pub struct Words {
    pub title: &'static str,
    pub cannot_write: &'static str,
}

/// The whole life of the process that `FLAG` starts.
pub fn run_dialog(words: Words) -> ExitCode {
    ExitCode::from(match dialog(words) {
        Ok(true) => SAVED,
        Ok(false) => CANCELLED,
        Err(_) => FAILED,
    })
}

fn dialog(words: Words) -> Result<bool, PortError> {
    let png = told("receive the picture", receive(io::stdin().lock()))?;
    let _com = Com::start()?;
    let dialog = Dialog::new()?;
    loop {
        let Some(path) = dialog.ask()? else {
            return Ok(false);
        };
        if write(&path, &png).is_ok() {
            return Ok(true);
        }
        shell::alert(words.title, words.cannot_write);
    }
}

fn receive(from: impl Read) -> io::Result<Vec<u8>> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut png = Vec::new();
    from.take(LARGEST_PNG + 1).read_to_end(&mut png)?;
    if png.len() as u64 > LARGEST_PNG || !png.starts_with(&SIGNATURE) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(png)
}

/// Written beside and then renamed, so a full disk never leaves half a picture or ruins the one
/// that is being replaced.
fn write(path: &Path, png: &[u8]) -> io::Result<()> {
    let beside = path.with_extension(format!("{}.part", std::process::id()));
    let written = fs::File::create_new(&beside)
        .and_then(|mut file| file.write_all(png).and_then(|()| file.sync_all()))
        .and_then(|()| fs::rename(&beside, path));
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    written
}

/// COM on this thread, until this is dropped.
struct Com;

impl Com {
    fn start() -> Result<Self, PortError> {
        // SAFETY: the matching end is in `Drop`, after everything that uses COM is gone.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .step("start COM")?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: matches the successful start on the same thread.
        unsafe { CoUninitialize() };
    }
}

struct Dialog(IFileSaveDialog);

impl Dialog {
    fn new() -> Result<Self, PortError> {
        let kinds = [COMDLG_FILTERSPEC {
            pszName: w!("PNG"),
            pszSpec: w!("*.png"),
        }];
        // SAFETY: COM is running on this thread, and all texts outlive the calls.
        let dialog = unsafe {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                    .step("make the file dialog")?;
            let options = dialog.GetOptions().unwrap_or_default();
            let _ = dialog.SetOptions(options | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM);
            let _ = dialog.SetFileTypes(&kinds);
            let _ = dialog.SetDefaultExtension(w!("png"));
            let _ = dialog.SetFileName(&HSTRING::from(file_name(&GetLocalTime())));
            // Only until people have saved somewhere: after that Windows remembers where.
            let pictures: Result<IShellItem, _> =
                SHGetKnownFolderItem(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None);
            if let Ok(pictures) = pictures {
                let _ = dialog.SetDefaultFolder(&pictures);
            }
            dialog
        };
        Ok(Self(dialog))
    }

    /// The chosen file, or `None` when people changed their mind.
    fn ask(&self) -> Result<Option<PathBuf>, PortError> {
        // SAFETY: the dialog is alive. Windows allocates the path, and it is freed once after it
        // has been copied.
        unsafe {
            match self.0.Show(None) {
                Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
                shown => shown.step("show the file dialog")?,
            }
            let path = self
                .0
                .GetResult()
                .and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH))
                .step("read the chosen file")?;
            let chosen = PathBuf::from(OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.0.cast()));
            Ok(Some(chosen))
        }
    }
}

/// Always counts years the same way, whatever calendar Windows is set to, so files sort by date.
fn file_name(t: &SYSTEMTIME) -> String {
    format!(
        "SnapKub {:04}-{:02}-{:02} {:02}.{:02}.{:02}.png",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

fn told<T>(what: &'static str, result: io::Result<T>) -> Result<T, PortError> {
    // The error's own text may name a file, so only its number goes on.
    result.map_err(|e| PortError::System {
        what,
        code: e.raw_os_error().unwrap_or(-1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suggested_name_sorts_by_time() {
        let t = SYSTEMTIME {
            wYear: 2026,
            wMonth: 1,
            wDay: 9,
            wHour: 8,
            wMinute: 5,
            wSecond: 3,
            ..Default::default()
        };
        assert_eq!(file_name(&t), "SnapKub 2026-01-09 08.05.03.png");
    }

    #[test]
    fn only_a_png_is_received() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2];
        assert_eq!(receive(&png[..]).unwrap(), png);
        assert!(receive(&b"MZ"[..]).is_err());
        assert!(receive(&b""[..]).is_err());
    }

    #[test]
    fn a_saved_file_replaces_the_old_one_whole_and_leaves_nothing_beside_it() {
        let folder = std::env::temp_dir().join(format!("snapkub-save-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let file = folder.join("a.b.png");
        fs::write(&file, b"older and longer").unwrap();
        write(&file, b"new").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(write(&folder.join("gone").join("a.png"), b"new").is_err());
        // A folder in the way: the picture is not written and nothing is left behind.
        let taken = folder.join("taken.png");
        fs::create_dir(&taken).unwrap();
        assert!(write(&taken, b"new").is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        fs::remove_dir_all(&folder).unwrap();
    }
}

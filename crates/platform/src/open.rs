//! Lets people choose a picture from their files.
//!
//! The file dialog runs in a process of its own, as in `save`. That process reads the file too: whatever
//! a damaged or hostile picture does to the decoder ends with that process, and so does the memory that
//! decoding takes.

use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Write},
    os::windows::io::AsHandle,
    path::PathBuf,
    process::{Child, Command, ExitCode, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::Duration,
};

use application::ports::{PictureCodec, PortError};
use domain::{geometry::PxSize, picture::Picture};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Console::{STD_OUTPUT_HANDLE, SetStdHandle},
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
                FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog,
            },
            WindowsAndMessaging::AllowSetForegroundWindow,
        },
    },
    core::HSTRING,
};

use crate::{
    codec::PngCodec,
    com::Com,
    error::{Step, told},
    file_dialog,
    host::Waker,
    photo::{self, Refused},
    pipe::{receive_png, send_png},
    programs, shell,
};

/// Starts the program as the file dialog. After it comes how wide and how high the picture may be. The
/// picture comes out through the standard output.
pub const FLAG: &str = "--open";

const CHOSEN: u8 = 0;
const CANCELLED: u8 = 1;
const FAILED: u8 = 2;

/// Any picture that people took is read in a second or two. A file can also be made so that reading it
/// takes hours.
const LONGEST_READ: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Chosen(Picture),
    Cancelled,
    /// The dialog could not be shown.
    Failed,
}

/// Asks people for a picture, one at a time, without holding anything up.
pub struct Opener {
    waker: Waker,
    /// This program, unless a test wants another one.
    program: Option<PathBuf>,
    asking: Option<Asking>,
}

struct Asking {
    answer: Receiver<Answer>,
    dialog: Arc<Mutex<Child>>,
}

impl Drop for Asking {
    /// Nobody waits for the answer any more, so the dialog goes too.
    fn drop(&mut self) {
        if let Ok(mut dialog) = self.dialog.lock() {
            let _ = dialog.kill();
        }
    }
}

impl Opener {
    /// `waker` is told when there is an answer.
    pub fn new(waker: Waker) -> Self {
        Self {
            waker,
            program: None,
            asking: None,
        }
    }

    pub fn with_program(self, program: PathBuf) -> Self {
        Self {
            program: Some(program),
            ..self
        }
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The picture that comes back is no larger than `room`.
    pub fn ask(&mut self, room: PxSize) -> Result<(), PortError> {
        let program = match &self.program {
            Some(program) => program.clone(),
            None => told("find the program", std::env::current_exe())?,
        };
        let mut command = Command::new(program);
        command
            .arg(FLAG)
            .args([room.w.to_string(), room.h.to_string()]);
        let asking = start(command, room, self.waker);
        self.asking = Some(told("start the file dialog", asking)?);
        Ok(())
    }

    /// Closes the dialog, if it is open.
    pub fn call_off(&mut self) {
        self.asking = None;
    }

    /// What people decided, once.
    pub fn answer(&mut self) -> Option<Answer> {
        let answer = match self.asking.as_ref()?.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Answer::Failed,
        };
        self.asking = None;
        Some(answer)
    }
}

fn start(mut command: Command, room: PxSize, waker: Waker) -> io::Result<Asking> {
    let mut child = programs::spawn(command.stdout(Stdio::piped()))?;
    // SAFETY: passes on the right to come to the front, which people's click gave us.
    unsafe {
        let _ = AllowSetForegroundWindow(child.id());
    }
    let pipe = child.stdout.take();
    let dialog = Arc::new(Mutex::new(child));
    let (send, answer) = channel();
    let waited = dialog.clone();
    let asking = Asking { answer, dialog };
    thread::Builder::new()
        .name("open".to_owned())
        .spawn(move || {
            // The pipe closes when the dialog is over, and only then is it locked for longer.
            let answer = match pipe.map(receive_png) {
                // What it says does not come from us, and it may still be open.
                Some(Err(e)) if e.kind() == io::ErrorKind::InvalidData => {
                    if let Ok(mut dialog) = waited.lock() {
                        let _ = dialog.kill();
                    }
                    Answer::Failed
                }
                png => answer_of(&waited, png.and_then(Result::ok), room),
            };
            let _ = send.send(answer);
            waker.wake();
        })?;
    Ok(asking)
}

fn answer_of(dialog: &Mutex<Child>, png: Option<Vec<u8>>, room: PxSize) -> Answer {
    let ended = dialog.lock().ok().and_then(|mut dialog| dialog.wait().ok());
    match (ended.and_then(|status| status.code()), png) {
        (Some(code), Some(png)) if code == i32::from(CHOSEN) => {
            let picture = PngCodec.decode(&png).ok();
            picture
                .filter(|picture| {
                    let size = picture.size();
                    size.w <= room.w && size.h <= room.h
                })
                .map_or(Answer::Failed, Answer::Chosen)
        }
        (Some(code), _) if code == i32::from(CANCELLED) => Answer::Cancelled,
        _ => Answer::Failed,
    }
}

/// What the dialog says.
#[derive(Clone, Copy)]
pub struct Words {
    pub app: &'static str,
    pub title: &'static str,
    /// What the files are called that can be chosen.
    pub pictures: &'static str,
    /// The dialog comes back after these.
    pub cannot_read: &'static str,
    pub too_large: &'static str,
}

/// The whole life of the process that `FLAG` starts.
pub fn run_dialog(words: Words) -> ExitCode {
    let room = room_in(std::env::args_os().skip(2));
    let done = room.ok_or(PortError::BadPicture);
    ExitCode::from(match done.and_then(|room| dialog(words, room)) {
        Ok(true) => CHOSEN,
        Ok(false) => CANCELLED,
        Err(_) => FAILED,
    })
}

fn room_in(mut given: impl Iterator<Item = impl AsRef<OsStr>>) -> Option<PxSize> {
    let mut side = || {
        let side: i32 = given.next()?.as_ref().to_str()?.parse().ok()?;
        (side > 0).then_some(side)
    };
    Some(PxSize::new(side()?, side()?))
}

fn dialog(words: Words, room: PxSize) -> Result<bool, PortError> {
    let mut out = own_output()?;
    let _com = Com::start()?;
    let dialog = made(words)?;
    let picture = loop {
        let Some(path) = file_dialog::ask(&dialog)? else {
            return Ok(false);
        };
        match read_in_time(path, room) {
            Some(Ok(picture)) => break picture,
            Some(Err(Refused::TooLarge)) => shell::alert(words.app, words.too_large),
            Some(Err(Refused::Unreadable)) => shell::alert(words.app, words.cannot_read),
            None => {
                // Nothing can stop the decoder but the end of this process.
                shell::alert(words.app, words.cannot_read);
                return Ok(false);
            }
        }
    };
    let png = PngCodec.encode(&picture)?;
    drop(picture);
    let sent = send_png(&mut out, &png).and_then(|()| out.flush());
    told("hand over the picture", sent)?;
    Ok(true)
}

/// The way to the app. What other programs add to the file dialog cannot find it, or something that they
/// print would end up in the picture.
fn own_output() -> Result<File, PortError> {
    let out = told(
        "find the way to the app",
        io::stdout().as_handle().try_clone_to_owned(),
    )?;
    // SAFETY: only says that there is no standard output any more. Nothing is closed.
    unsafe { SetStdHandle(STD_OUTPUT_HANDLE, HANDLE::default()) }
        .step("keep the way to the app for us")?;
    Ok(out.into())
}

/// Nothing if it takes too long.
fn read_in_time(path: PathBuf, room: PxSize) -> Option<Result<Picture, Refused>> {
    let (send, picture) = channel();
    thread::Builder::new()
        .name("photo".to_owned())
        .spawn(move || {
            let read = || {
                let _com = Com::start().map_err(|_| Refused::Unreadable)?;
                photo::read(&path, room)
            };
            let _ = send.send(read());
        })
        .ok()?;
    picture.recv_timeout(LONGEST_READ).ok()
}

fn made(words: Words) -> Result<IFileOpenDialog, PortError> {
    let (pictures, all) = (HSTRING::from(words.pictures), HSTRING::from(photo::KINDS));
    let kinds = [COMDLG_FILTERSPEC {
        pszName: windows::core::PCWSTR(pictures.as_ptr()),
        pszSpec: windows::core::PCWSTR(all.as_ptr()),
    }];
    // SAFETY: COM is running on this thread, and all texts outlive the calls.
    let dialog = unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .step("make the file dialog")?;
        let options = dialog.GetOptions().unwrap_or_default();
        let wanted = FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST;
        let _ = dialog.SetOptions(options | wanted);
        let _ = dialog.SetFileTypes(&kinds);
        let _ = dialog.SetTitle(&HSTRING::from(words.title));
        dialog
    };
    file_dialog::begin_in_pictures(&dialog);
    Ok(dialog)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{Duration, Instant},
    };

    use super::*;
    use crate::host::Host;

    const ROOM: PxSize = PxSize::new(3, 2);

    /// A program of Windows in place of the dialog.
    fn opener_that(does: &[&str]) -> (Opener, Host) {
        let host = Host::new().unwrap();
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/c"]).args(does);
        let mut opener = Opener::new(host.waker());
        opener.asking = Some(start(command, ROOM, host.waker()).unwrap());
        (opener, host)
    }

    fn answer_that_comes(opener: &mut Opener) -> Answer {
        let since = Instant::now();
        loop {
            if let Some(answer) = opener.answer() {
                return answer;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "no answer");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_picture_comes_only_from_a_dialog_that_ended_well() {
        let size = PxSize::new(3, 2);
        let picture = Picture::new(size, vec![0x8012_3456; 6]).unwrap();
        let mut sent = Vec::new();
        send_png(&mut sent, &PngCodec.encode(&picture).unwrap()).unwrap();
        let name = format!("snapkub-open-{}.bin", std::process::id());
        let file = std::env::temp_dir().join(name);
        fs::write(&file, &sent).unwrap();
        let path = file.to_str().unwrap();

        let (mut opener, _host) = opener_that(&["type", path]);
        let chosen = match answer_that_comes(&mut opener) {
            Answer::Chosen(chosen) => Some((chosen.size(), chosen.argb().to_vec())),
            Answer::Cancelled | Answer::Failed => None,
        };
        assert_eq!(chosen, Some((size, picture.argb().to_vec())));
        assert!(!opener.is_asking() && opener.answer().is_none());

        fs::write(&file, &sent[..sent.len() - 1]).unwrap();
        for (does, wanted) in [
            (&["type", path][..], Answer::Failed),
            (&["exit", "1"], Answer::Cancelled),
            (&["exit", "0"], Answer::Failed),
            (&["exit", "7"], Answer::Failed),
            (&["echo", "hello"], Answer::Failed),
        ] {
            let (mut opener, _host) = opener_that(does);
            assert_eq!(answer_that_comes(&mut opener), wanted, "{does:?}");
        }

        // Larger than there was room for.
        let wide = Picture::new(PxSize::new(4, 1), vec![0xFF12_3456; 4]).unwrap();
        let mut sent = Vec::new();
        send_png(&mut sent, &PngCodec.encode(&wide).unwrap()).unwrap();
        fs::write(&file, &sent).unwrap();
        let (mut opener, _host) = opener_that(&["type", path]);
        assert_eq!(answer_that_comes(&mut opener), Answer::Failed);
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_dialog_that_says_something_else_is_not_waited_for() {
        let (mut opener, _host) =
            opener_that(&["echo something else & for /l %i in (0,0,1) do @rem"]);
        assert_eq!(answer_that_comes(&mut opener), Answer::Failed);
    }

    #[test]
    fn calling_it_off_ends_the_dialog_at_once() {
        // On and on, and nothing is said that could end it.
        let (mut opener, _host) = opener_that(&["for /l %i in (0,0,1) do @rem"]);
        let dialog = opener.asking.as_ref().unwrap().dialog.clone();
        assert!(opener.is_asking() && opener.answer().is_none());
        opener.call_off();
        assert!(!opener.is_asking() && opener.answer().is_none());
        let since = Instant::now();
        dialog.lock().unwrap().wait().unwrap();
        assert!(since.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_room_has_to_be_two_sides_that_can_be() {
        let room = |given: &[&str]| room_in(given.iter());
        assert_eq!(room(&["1920", "1080"]), Some(PxSize::new(1920, 1080)));
        for bad in [
            &["1920"][..],
            &["0", "5"],
            &["-3", "5"],
            &["5", "99999999999"],
            &["a", "5"],
            &[],
        ] {
            assert_eq!(room(bad), None, "{bad:?}");
        }
    }
}

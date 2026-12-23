//! Finds the browser that comes with Windows and starts it, with a pipe to steer it through.
//!
//! A pipe has two ends and nothing else can open it, unlike a port, which any program and any page on this
//! computer could try. Nothing about the page is on the command line, because every program can read that.

use std::{
    ffi::c_void,
    io::{PipeReader, PipeWriter, pipe},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    time::Duration,
};

use application::ports::PortError;
use domain::geometry::PxRect;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_BAD_PATHNAME, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS,
            SetHandleInformation, WAIT_OBJECT_0,
        },
        System::Threading::{
            CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION,
            STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
        },
        UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86},
    },
    core::{PCWSTR, PWSTR},
};

use crate::{
    error::{Step, told},
    install::known_folder,
    job::{Job, Limits},
    programs,
    registry::{self, Root},
};

const APP_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe";
const BELOW_PROGRAMS: &str = r"Microsoft\Edge\Application\msedge.exe";
/// Where organisations set what the browser may do.
const RULES: &str = r"SOFTWARE\Policies\Microsoft\Edge";
const LONGEST_PATH: usize = 1024;

/// What the browser is started with, besides where its window is and where it keeps its things. Each of
/// these leaves something out that would come between people and their page. Nothing here makes it less safe.
const ARGUMENTS: [&str; 8] = [
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-sync",
    "--disable-extensions",
    // Nobody wants the page of last time back, whatever ended it.
    "--hide-crash-restore-bubble",
    // The last one keeps the page alive while another window covers it.
    "--disable-features=msImplicitSignin,msEdgeWelcomePage,Translate,CalculateNativeWinOcclusion",
    // The pages that people try change all the time, so there is little to keep.
    "--disk-cache-size=52428800",
    // A window with a title and without the bars of a browser. It gets the page through the pipe.
    "--app=data:text/html,<title>SnapKub</title><meta name=color-scheme content='light dark'>",
];

/// The browser, only where administrators put it. Everybody can write the entries of a person.
pub(super) fn find() -> Option<PathBuf> {
    let named = registry::read_text_in(Root::Machine, APP_PATH, "", LONGEST_PATH)
        .map(|path| PathBuf::from(path.trim_matches('"')));
    let usual = [FOLDERID_ProgramFilesX86, FOLDERID_ProgramFiles]
        .iter()
        .filter_map(|id| Some(known_folder(id).ok()?.join(BELOW_PROGRAMS)));
    named
        .into_iter()
        .chain(usual)
        .find(|path| path.is_absolute() && path.is_file())
}

/// Whether the organisation has forbidden programs to steer the browser.
pub(super) fn is_forbidden() -> bool {
    [Root::Machine, Root::Person].into_iter().any(|root| {
        let rule = |name| registry::read_number(root, RULES, name);
        rule("RemoteDebuggingAllowed") == Some(0) || rule("DeveloperToolsAvailability") == Some(2)
    })
}

/// The browser while it runs. Without this it ends, and so do all the processes it has started.
pub(super) struct Edge {
    process: OwnedHandle,
    pub id: u32,
    job: Job,
}

/// The two ends that are ours.
pub(super) struct Ends {
    pub to: PipeWriter,
    pub from: PipeReader,
}

impl Edge {
    /// `profile` is the folder where it keeps cookies and everything else. `window` is a first guess, in
    /// units of the main screen.
    pub fn start(
        program: &Path,
        profile: &Path,
        window: PxRect,
    ) -> Result<(Self, Ends), PortError> {
        let job = Job::new(Limits {
            memory: None,
            work: None,
            ends_with_us: true,
        })?;
        let (theirs_in, to) = told("make a pipe", pipe())?;
        let (from, theirs_out) = told("make a pipe", pipe())?;
        let passed = [
            HANDLE(theirs_in.as_raw_handle()),
            HANDLE(theirs_out.as_raw_handle()),
        ];
        let line = command_line(program, profile, window, passed)?;
        let (process, id) = start(program, line, &passed, &job)?;
        Ok((Self { process, id, job }, Ends { to, from }))
    }

    /// Whether it has ended, after waiting this long for it.
    pub fn has_ended(&self, patience: Duration) -> bool {
        let millis = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is open.
        unsafe {
            WaitForSingleObject(HANDLE(self.process.as_raw_handle()), millis) == WAIT_OBJECT_0
        }
    }

    /// From now on it ends by itself, even when we are gone first. It still writes down what it keeps.
    pub fn let_go(&self) {
        // Otherwise it ends with us, a little early.
        let _ = self.job.let_go();
    }

    /// Ends all of it at once.
    pub fn end(&self) {
        self.job.end();
    }
}

fn command_line(
    program: &Path,
    profile: &Path,
    window: PxRect,
    [read, write]: [HANDLE; 2],
) -> Result<Vec<u16>, PortError> {
    let quote = u16::from(b'"');
    let mut line = registry::command_line(program, None)?;
    line.pop();
    let mut add = |words: Vec<u16>| {
        line.extend([u16::from(b' '), quote]);
        line.extend(words);
        line.push(quote);
    };
    let profile: Vec<u16> = profile.as_os_str().encode_wide().collect();
    // A backslash before the closing quote would make it a part of the path.
    if profile.contains(&quote) || profile.contains(&0) || profile.ends_with(&[u16::from(b'\\')]) {
        return Err(PortError::System {
            what: "make a command",
            code: ERROR_BAD_PATHNAME.to_hresult().0,
        });
    }
    add("--user-data-dir=".encode_utf16().chain(profile).collect());
    let window = [
        format!("--window-position={},{}", window.x, window.y),
        format!("--window-size={},{}", window.w, window.h),
    ];
    let pipes = [
        "--remote-debugging-pipe".to_owned(),
        // The numbers of handles mean nothing outside of the two processes.
        format!(
            "--remote-debugging-io-pipes={},{}",
            read.0 as usize, write.0 as usize
        ),
    ];
    for word in window.iter().chain(&pipes) {
        add(word.encode_utf16().collect());
    }
    for word in ARGUMENTS {
        add(word.encode_utf16().collect());
    }
    line.push(0);
    Ok(line)
}

/// Starts the program inside of the job, with exactly these handles.
fn start(
    program: &Path,
    mut line: Vec<u16>,
    handles: &[HANDLE; 2],
    job: &Job,
) -> Result<(OwnedHandle, u32), PortError> {
    let zero_ended =
        |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let folder = zero_ended(program.parent().unwrap_or(program));
    let program = zero_ended(program);
    let job = job.handle();
    let attributes = Attributes::new()?;
    let mut info = STARTUPINFOEXW {
        lpAttributeList: attributes.list,
        ..Default::default()
    };
    info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    let mut made = PROCESS_INFORMATION::default();
    // The list below says what this program inherits, and this keeps the handles from all others.
    let _alone = programs::alone();
    // SAFETY: the texts end in zero, and everything that is pointed to outlives the call. The new handles
    // have no other owner. Those that are handed on are ours.
    unsafe {
        attributes.set(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            handles.as_ptr().cast(),
            size_of_val(handles),
        )?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_JOB_LIST,
            (&raw const job).cast(),
            size_of_val(&job),
        )?;
        for handle in handles {
            SetHandleInformation(*handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)
                .step("hand on a pipe")?;
        }
        let started = CreateProcessW(
            PCWSTR(program.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            EXTENDED_STARTUPINFO_PRESENT,
            None,
            PCWSTR(folder.as_ptr()),
            &info.StartupInfo,
            &mut made,
        );
        for handle in handles {
            let _ = SetHandleInformation(*handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
        }
        started.step("start the browser")?;
        let _ = CloseHandle(made.hThread);
        Ok((
            OwnedHandle::from_raw_handle(made.hProcess.0),
            made.dwProcessId,
        ))
    }
}

/// The list of two attributes that a new process gets.
struct Attributes {
    /// Where the list lies.
    _room: Vec<usize>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}

impl Attributes {
    const COUNT: u32 = 2;

    fn new() -> Result<Self, PortError> {
        let mut size = 0;
        // SAFETY: the first call only says how much room the second one needs, and fails as it does so.
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, Self::COUNT, None, &mut size);
            let mut room = vec![0; size.div_ceil(size_of::<usize>())];
            let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(list), Self::COUNT, None, &mut size)
                .step("list what a process gets")?;
            Ok(Self { _room: room, list })
        }
    }

    /// # Safety
    /// `value` has to point to `size` bytes that outlive the list.
    unsafe fn set(&self, which: u32, value: *const c_void, size: usize) -> Result<(), PortError> {
        // SAFETY: the list is ready, and the caller answers for the value.
        unsafe {
            UpdateProcThreadAttribute(self.list, 0, which as usize, Some(value), size, None, None)
        }
        .step("list what a process gets")
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: the list was made in `new`, and nobody uses it any more.
        unsafe { DeleteProcThreadAttributeList(self.list) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: PxRect = PxRect::new(-10, 20, 400, 900);

    fn line(profile: &str) -> Result<String, PortError> {
        let handles = [HANDLE(8 as *mut _), HANDLE(12 as *mut _)];
        let program = Path::new(r"C:\Program Files\msedge.exe");
        let line = command_line(program, Path::new(profile), WINDOW, handles)?;
        Ok(String::from_utf16(line.strip_suffix(&[0]).unwrap()).unwrap())
    }

    #[test]
    fn every_argument_is_whole_and_the_pipes_are_named() {
        let line = line(r"C:\Users\A B\SnapKub\Web").unwrap();
        assert!(line.starts_with("\"C:\\Program Files\\msedge.exe\" \"--user-data-dir="));
        for part in [
            r#""--user-data-dir=C:\Users\A B\SnapKub\Web""#,
            r#""--window-position=-10,20""#,
            r#""--window-size=400,900""#,
            r#""--remote-debugging-pipe""#,
            r#""--remote-debugging-io-pipes=8,12""#,
        ] {
            assert!(line.contains(part), "{part} in {line}");
        }
        assert_eq!(line.matches('"').count() % 2, 0);
        // Whatever makes a browser less safe has no place here.
        for part in ["no-sandbox", "web-security", "ignore-certificate", "port"] {
            assert!(!line.contains(part), "{part}");
        }
    }

    #[test]
    fn a_folder_that_would_add_arguments_is_refused() {
        for profile in ["C:\\a\" --no-sandbox \"", "C:\\a\\", "C:\\a\0b"] {
            assert!(line(profile).is_err(), "{profile}");
        }
    }

    #[test]
    fn a_program_runs_inside_the_job_and_ends_with_it() {
        let windows = std::env::var_os("SystemRoot").unwrap();
        let program = Path::new(&windows).join(r"System32\cmd.exe");
        // It takes nothing of this for an order and waits for input that never comes.
        let (edge, ends) = Edge::start(&program, Path::new(r"C:\none"), WINDOW).unwrap();
        assert!(edge.id != 0);
        drop(ends);
        edge.end();
        assert!(edge.has_ended(Duration::from_secs(10)));
    }
}

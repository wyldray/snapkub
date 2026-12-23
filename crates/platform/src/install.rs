//! Putting the program where programs live, and taking it away again, for the person who is signed
//! in and for nobody else. Nothing here asks for more rights than that person has.
//!
//! The program file and the licences go to `%LOCALAPPDATA%\Programs\SnapKub`. A shortcut goes into
//! the Start menu, and one onto the Desktop if people want it. Windows' list of programs and the
//! Run key of "start with Windows" are the only places in the registry that are touched.
//!
//! Rules that hold all through:
//! - Only exact names are deleted, and never a folder with what is in it, except the one where the
//!   browser keeps its things for us. Whatever else lies in our folder stays, and so does the folder.
//! - A link or a junction is never followed. Where one lies in the way, nothing is changed.
//! - A new file is written beside the old one and then renamed over it. If a later step fails,
//!   everything this run did is taken back, and an older installation works as before.
//! - Whatever is read from the registry or from a shortcut may be nonsense: it is bounded, and when
//!   it is not what it should be it counts as not there.
//!
//! A running program file cannot be deleted. So the uninstaller, which is the installed program
//! itself, copies itself to a folder of its own in the temp folder and starts the copy with
//! `FINISH_FLAG`. The copy waits for the installed file to be free, removes everything and ends.
//!
//! Windows does not delete a program file while it runs, not even the copy's own. So the copy's file is
//! opened to be deleted when the last handle to it closes, and that handle is handed on: the copy
//! inherits it, and passes it to a small program of Windows that waits a moment longer than the copy
//! (`leave_nothing_behind`). If that fails, the next install sweeps the copy (`sweep_leftovers`).

use std::{
    ffi::{OsStr, OsString},
    fmt, fs,
    io::{self, Read},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Component, Path, PathBuf, Prefix},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use application::ports::{Autostart, PortError};
use windows::{
    Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_BAD_PATHNAME, ERROR_DIRECTORY, ERROR_FILE_TOO_LARGE,
            ERROR_FILENAME_EXCED_RANGE, ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER,
            ERROR_REPARSE_POINT_ENCOUNTERED, ERROR_SHARING_VIOLATION, HANDLE, HANDLE_FLAG_INHERIT,
            SetHandleInformation, WIN32_ERROR,
        },
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE, FILE_READ_ATTRIBUTES,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
            WIN32_FIND_DATAW,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ},
            Threading::{
                CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, DETACHED_PROCESS, GetCurrentProcess,
                OpenProcessToken,
            },
        },
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_UserProgramFiles, IShellLinkW,
            KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR},
};

use crate::{
    autostart::{Kept, RunKey},
    com::Com,
    error::{Step, from_io, told},
    programs,
    registry::{self, Stored},
    set_store::{make_private, random},
    settings_store, web,
};

/// What the installed program is started with when Windows' list of programs asks to remove it.
pub const UNINSTALL_FLAG: &str = "--uninstall";
/// What the copy that finishes the removal is started with.
pub const FINISH_FLAG: &str = "--finish-uninstall";
/// Goes after `FINISH_FLAG` when the settings are to go as well.
pub const FORGET_SETTINGS_FLAG: &str = "--forget-settings";

const NAME: &str = "SnapKub";
const PROGRAM: &str = "SnapKub.exe";
const LICENCES: &str = "LICENSES.txt";
const SHORTCUT: &str = "SnapKub.lnk";
/// A file that is written beside the one it will replace, and the one that it replaced.
const NEW: &str = ".new";
const OLD: &str = ".old";

const LARGEST_PROGRAM: u64 = 256 * 1024 * 1024;
const LARGEST_LICENCES: usize = 8 * 1024 * 1024;
/// A real shortcut is far smaller; anything bigger is not ours.
const LARGEST_SHORTCUT: u64 = 64 * 1024;
const LONGEST_VERSION: usize = 32;
const LONGEST_DESCRIPTION: usize = 200;
/// A path longer than this is refused, so that the names made beside it, such as `SnapKub.exe.old`,
/// stay under the 260 units that shortcuts and older programs can take.
const LONGEST_PATH: usize = 240;
/// A folder name in the registry is at most 255 units. No key path of ours comes near this.
const LONGEST_KEY: usize = 400;
/// The most that is read back from a value of ours.
const LONGEST_VALUE: usize = 4096;
/// What the folder of the copy that finishes the removal adds to the temp folder's path.
const HELPER_PATH_EXTRA: usize = 64;

const HELPER_FOLDER_PREFIX: &str = "snapkub-finish-";
/// A folder of an earlier copy is swept only after this, so a copy that is about to start stays.
const HELPER_AGE: Duration = Duration::from_secs(10 * 60);
/// How long the copy waits for the installed file to be free.
const PATIENCE: Duration = Duration::from_secs(60);
const WAIT_STEP: Duration = Duration::from_millis(100);
/// A browser that lost the app is gone within a fraction of this.
const BROWSER_ENDS: Duration = Duration::from_secs(10);

/// The values of our entry in Windows' list of programs.
const ENTRY_NAMES: [&str; 10] = [
    "DisplayName",
    "DisplayVersion",
    "Publisher",
    "DisplayIcon",
    "InstallLocation",
    "UninstallString",
    // Never written: `--uninstall` asks before it removes. An older one is taken away.
    "QuietUninstallString",
    "EstimatedSize",
    "NoModify",
    "NoRepair",
];

/// Where everything goes for the person who is signed in. Tests give their own places.
#[derive(Clone, Debug)]
pub struct Places {
    app_folder: PathBuf,
    start_menu: PathBuf,
    desktop: PathBuf,
    settings: PathBuf,
    /// Where the copy that finishes the removal is made.
    scratch: PathBuf,
    uninstall_key: String,
    run_key: String,
    approved_key: String,
}

impl Places {
    /// The places of the person who is signed in. Nothing is made or touched by asking.
    pub fn of_this_person() -> Result<Self, PortError> {
        Ok(Self {
            app_folder: known_folder(&FOLDERID_UserProgramFiles)?.join(NAME),
            start_menu: known_folder(&FOLDERID_Programs)?,
            desktop: known_folder(&FOLDERID_Desktop)?,
            settings: settings_store::profile_folder(),
            scratch: std::env::temp_dir(),
            uninstall_key: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SnapKub"
                .to_owned(),
            run_key: r"Software\Microsoft\Windows\CurrentVersion\Run".to_owned(),
            approved_key: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
                .to_owned(),
        })
    }

    /// Everything below `folder` and below the registry key `registry_key` of the person who is
    /// signed in, for tests and for trying the installer out.
    pub fn inside(folder: &Path, registry_key: &str) -> Self {
        Self {
            app_folder: folder.join("app"),
            start_menu: folder.join("start menu"),
            desktop: folder.join("desktop"),
            settings: folder.join("settings"),
            scratch: folder.join("scratch"),
            uninstall_key: format!(r"{registry_key}\Uninstall\{NAME}"),
            run_key: format!(r"{registry_key}\Run"),
            approved_key: format!(r"{registry_key}\StartupApproved\Run"),
        }
    }

    pub fn app_folder(&self) -> &Path {
        &self.app_folder
    }

    /// The program file when it is installed.
    pub fn program(&self) -> PathBuf {
        self.app_folder.join(PROGRAM)
    }

    /// Where the app keeps what people chose.
    pub fn settings_file(&self) -> PathBuf {
        self.settings.join(settings_store::FILE_NAMES[0])
    }

    fn licences(&self) -> PathBuf {
        self.app_folder.join(LICENCES)
    }

    fn start_shortcut(&self) -> PathBuf {
        self.start_menu.join(SHORTCUT)
    }

    fn desktop_shortcut(&self) -> PathBuf {
        self.desktop.join(SHORTCUT)
    }

    /// Start with Windows, for `program`, in the keys of these places.
    fn run_key_of(&self, program: PathBuf) -> RunKey {
        RunKey::at(program, self.run_key.clone(), self.approved_key.clone())
    }

    /// The files of ours in the app folder, and the names that they are written under first.
    fn names_in_app_folder(&self) -> [PathBuf; 6] {
        let (program, licences) = (self.program(), self.licences());
        [
            beside(&program, NEW),
            beside(&program, OLD),
            program,
            beside(&licences, NEW),
            beside(&licences, OLD),
            licences,
        ]
    }

    /// Whether these places are ones that can be used safely. Nothing is changed by asking.
    fn checked(&self) -> Result<(), PortError> {
        let folders = [
            &self.app_folder,
            &self.start_menu,
            &self.desktop,
            &self.settings,
            &self.scratch,
        ];
        for folder in folders {
            let climbs = folder.components().any(|part| part == Component::ParentDir);
            if !folder.is_absolute() || climbs {
                return Err(refused("check the places", ERROR_BAD_PATHNAME));
            }
        }
        let longest_made = [
            beside(&self.program(), NEW),
            beside(&self.licences(), NEW),
            self.start_shortcut(),
            self.desktop_shortcut(),
            self.settings.join("settings.json"),
            self.scratch.join("x".repeat(HELPER_PATH_EXTRA)),
        ];
        if longest_made.iter().any(|path| units(path) > LONGEST_PATH) {
            return Err(refused("check the places", ERROR_FILENAME_EXCED_RANGE));
        }
        for key in [&self.uninstall_key, &self.run_key, &self.approved_key] {
            if key.is_empty() || key.contains('\0') || key.encode_utf16().count() > LONGEST_KEY {
                return Err(refused("check the places", ERROR_BAD_PATHNAME));
            }
        }
        Ok(())
    }
}

/// What the new program is, and what is told about it.
pub struct Release<'a> {
    /// Digits and dots, such as `0.1.0`.
    pub version: &'a str,
    pub licences: &'a [u8],
    /// The tooltip of the shortcuts. The caller chooses the words.
    pub description: &'a str,
}

/// What people ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    pub desktop_icon: bool,
    pub starts_with_windows: bool,
}

/// What is installed now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
    /// A shortcut of ours is on the Desktop.
    pub desktop_icon: bool,
    pub starts_with_windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The program file cannot be replaced or deleted because it still runs.
    InUse,
    Failed(PortError),
}

impl From<PortError> for Problem {
    fn from(error: PortError) -> Self {
        Self::Failed(error)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse => f.write_str("the program file is in use"),
            Self::Failed(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for Problem {}

/// How far an uninstall has come when `uninstall` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// Everything is gone.
    Done,
    /// The program that asked is the installed one. A copy of it, which was started, finishes the
    /// job after the caller has ended, so the caller must end now.
    AfterExit,
}

/// Copies the program file that `from` names into place, and does the rest of the installing.
/// Answers with where the program is. `from` may be the installed program itself, which is then
/// not copied but only repaired around. On an error nothing is left changed.
pub fn install(
    places: &Places,
    from: &Path,
    release: &Release,
    wishes: Wishes,
) -> Result<PathBuf, Problem> {
    places.checked()?;
    check_release(release)?;
    // The file is opened once, and what is copied is what was measured here.
    let mut source = told("open the new program", fs::File::open(from))?;
    let size = told("measure the new program", source.metadata())?.len();
    if size == 0 || size > LARGEST_PROGRAM {
        return Err(refused("check the new program", ERROR_FILE_TOO_LARGE).into());
    }
    check_app_folder(places, true)?;
    check_shortcut_places(places, wishes)?;
    let program = places.program();
    let already_there =
        identity_of_path(&program).is_some_and(|there| Some(there) == identity_of_file(&source));
    if !already_there {
        check_free(&program)?;
    }
    sweep_leftovers(places);
    settle_leftovers(places)?;

    let mut job = Job {
        places,
        from,
        release,
        wishes,
        journal: Journal::default(),
    };
    match job.run(&mut source, size, already_there) {
        Ok(()) => {
            job.journal.finish();
            Ok(program)
        }
        Err(problem) => {
            job.journal.undo();
            Err(problem)
        }
    }
}

/// What is installed now, if anything.
pub fn installed(places: &Places) -> Option<Installed> {
    places.checked().ok()?;
    let program = places.program();
    if look(&program).ok()? != Found::File {
        return None;
    }
    let version = registry::read_text(&places.uninstall_key, "DisplayVersion", LONGEST_VERSION + 1)
        .filter(|text| is_version(text))?;
    // Has a name, because COM has to run until the shortcut has been read.
    let com = Com::start();
    let desktop_icon = com.is_ok() && points_to(&places.desktop_shortcut(), &program);
    drop(com);
    Some(Installed {
        version,
        desktop_icon,
        starts_with_windows: starts_with_windows(places),
    })
}

/// Whether Windows starts the app, from here or from an older place. People who had a copy that was never
/// installed would otherwise go on with that one.
pub fn starts_with_windows(places: &Places) -> bool {
    places.run_key_of(places.program()).starts_a_copy()
}

/// Takes the installation away. When the caller is the installed program itself, this only starts
/// the copy that does it, and the caller must end now.
pub fn uninstall(places: &Places, forgets_settings: bool) -> Result<Removal, Problem> {
    let mut arguments = vec![OsString::from(FINISH_FLAG)];
    if forgets_settings {
        arguments.push(OsString::from(FORGET_SETTINGS_FLAG));
    }
    uninstall_with(places, forgets_settings, &arguments)
}

/// `uninstall`, with the arguments that the copy is started with.
fn uninstall_with(
    places: &Places,
    forgets_settings: bool,
    helper_arguments: &[OsString],
) -> Result<Removal, Problem> {
    places.checked()?;
    sweep_leftovers(places);
    if runs_from(places) {
        // Looked at here as well, so that people are told before anything starts.
        check_removal(places, forgets_settings)?;
        hand_over(places, helper_arguments)?;
        return Ok(Removal::AfterExit);
    }
    remove_everything(places, forgets_settings, Duration::ZERO)?;
    Ok(Removal::Done)
}

/// What the process is for that `FINISH_FLAG` starts. `forgets_settings` is whether
/// `FORGET_SETTINGS_FLAG` came after it. It may take as long as `PATIENCE`.
pub fn finish_uninstall(places: &Places, forgets_settings: bool) -> Result<(), Problem> {
    finish_after(places, forgets_settings, PATIENCE)
}

/// The last thing that the process does that `FINISH_FLAG` starts. What it starts knows nothing about
/// us. It only keeps the handles that it inherits, and with them goes the file of this process.
pub fn leave_nothing_behind() {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
    let folder = Path::new(&windows).join("System32");
    // It waits for a signal that nobody sends, and gives up.
    let mut command = Command::new(folder.join("waitfor.exe"));
    command
        .args(["/t", "3", "SnapKubIsGone"])
        .current_dir(&folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0);
    let _ = programs::spawn(&mut command);
}

fn finish_after(
    places: &Places,
    forgets_settings: bool,
    patience: Duration,
) -> Result<(), Problem> {
    // From the installed place the copy could never get its own file free, and would only wait.
    if runs_from(places) {
        return Err(refused("finish the removal", ERROR_ACCESS_DENIED).into());
    }
    remove_everything(places, forgets_settings, patience)
}

/// Starts the installed program, on its own: it goes on when the caller ends.
pub fn start(program: &Path) -> Result<(), PortError> {
    if !program.is_absolute() || units(program) > LONGEST_PATH {
        return Err(refused("start the program", ERROR_BAD_PATHNAME));
    }
    let Some(folder) = program.parent() else {
        return Err(refused("start the program", ERROR_BAD_PATHNAME));
    };
    let started = if is_raised() {
        // The app would keep the rights of an administrator. What the desktop starts has people's own.
        let windows =
            std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
        let desktop = Path::new(&windows).join("explorer.exe");
        start_apart(&desktop, &[program.as_os_str()], folder)
    } else {
        start_apart(program, &[], folder)
    };
    told("start the program", started)
}

/// Whether this process has more rights than people's other programs.
pub(crate) fn is_raised() -> bool {
    let (mut token, mut raised, mut written) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
    let size = size_of_val(&raised) as u32;
    // SAFETY: the new handle has no other owner, and the answer has room for what is asked for.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let token = OwnedHandle::from_raw_handle(token.0);
        let answer = Some((&raw mut raised).cast());
        let asked = HANDLE(token.as_raw_handle());
        GetTokenInformation(asked, TokenElevation, answer, size, &mut written).is_ok()
            && raised.TokenIsElevated != 0
    }
}

/// Whether this process runs from the installed place.
pub fn runs_from(places: &Places) -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|me| identity_of_path(&me))
        .is_some_and(|me| Some(me) == identity_of_path(&places.program()))
}

/// Takes away the copies that earlier removals left in the temp folder. Only a folder that is named
/// as such and holds the program file can go, and only when no one runs from it.
pub fn sweep_leftovers(places: &Places) {
    sweep_older_than(places, HELPER_AGE);
}

fn sweep_older_than(places: &Places, least_age: Duration) {
    let Ok(entries) = fs::read_dir(&places.scratch) else {
        return;
    };
    for entry in entries.flatten() {
        if !is_helper_folder(&entry.file_name()) {
            continue;
        }
        let folder = entry.path();
        let is_old = fs::symlink_metadata(&folder)
            .and_then(|meta| meta.created())
            .ok()
            .and_then(|created| created.elapsed().ok())
            .is_some_and(|age| age >= least_age);
        if look(&folder) == Ok(Found::Folder) && is_old {
            let _ = remove_ours(&folder.join(PROGRAM));
            // Stays if there is anything else in it.
            let _ = fs::remove_dir(&folder);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Putting in

/// One run of `install`, and what it needs to take back.
struct Job<'a> {
    places: &'a Places,
    from: &'a Path,
    release: &'a Release<'a>,
    wishes: Wishes,
    journal: Journal,
}

impl Job<'_> {
    fn run(
        &mut self,
        source: &mut fs::File,
        size: u64,
        already_there: bool,
    ) -> Result<(), Problem> {
        self.make_app_folder()?;
        if !already_there {
            self.put_file(&self.places.program(), |new| write_from(new, source, size))?;
        }
        let licences = self.release.licences;
        self.put_file(&self.places.licences(), |new| {
            write_from(new, &mut &*licences, licences.len() as u64)
        })?;
        self.shortcuts()?;
        self.entries(size + licences.len() as u64)
    }

    fn make_app_folder(&mut self) -> Result<(), Problem> {
        let folder = self.places.app_folder();
        match look(folder)? {
            Found::Folder => {}
            Found::Nothing => {
                if let Some(parent) = folder.parent() {
                    told("make the app folder", fs::create_dir_all(parent))?;
                }
                told("make the app folder", fs::create_dir(folder))?;
                self.journal.push(Undo::RemoveFolder(folder.to_owned()));
            }
            Found::File | Found::Link => {
                return Err(refused("make the app folder", ERROR_DIRECTORY).into());
            }
        }
        Ok(())
    }

    /// `write` makes the new file beside `target`. Then the new one takes the place of the old
    /// one, which waits beside until everything has worked.
    fn put_file(
        &mut self,
        target: &Path,
        write: impl FnOnce(&Path) -> Result<(), Problem>,
    ) -> Result<(), Problem> {
        let (new, old) = (beside(target, NEW), beside(target, OLD));
        write(&new)?;
        self.journal.push(Undo::Remove(new.clone()));
        if look(target)? == Found::File {
            move_file(target, &old)?;
            self.journal.push(Undo::MoveBack {
                aside: old.clone(),
                home: target.to_owned(),
            });
            self.journal.aside.push(old);
        }
        move_file(&new, target)?;
        self.journal.push(Undo::Remove(target.to_owned()));
        Ok(())
    }

    fn shortcuts(&mut self) -> Result<(), Problem> {
        let program = self.places.program();
        let _com = Com::start()?;
        self.put_shortcut(&self.places.start_shortcut())?;
        let desktop = self.places.desktop_shortcut();
        if self.wishes.desktop_icon {
            self.put_shortcut(&desktop)
        } else {
            self.take_shortcut(&desktop, &program)
        }
    }

    /// Our name is ours: a shortcut that is there under it is replaced, wherever it pointed.
    fn put_shortcut(&mut self, shortcut: &Path) -> Result<(), Problem> {
        match look(shortcut)? {
            Found::Nothing => {
                if let Some(folder) = shortcut.parent().filter(|folder| !folder.exists()) {
                    told("make the shortcut folder", fs::create_dir_all(folder))?;
                    self.journal.push(Undo::RemoveFolder(folder.to_owned()));
                }
                self.journal.push(Undo::Remove(shortcut.to_owned()));
            }
            Found::File => {
                let content = read_small(shortcut)?;
                self.journal.push(Undo::Rewrite {
                    path: shortcut.to_owned(),
                    content,
                });
            }
            Found::Folder | Found::Link => {
                return Err(refused("make the shortcut", ERROR_REPARSE_POINT_ENCOUNTERED).into());
            }
        }
        let program = self.places.program();
        write_shortcut(
            shortcut,
            &program,
            self.places.app_folder(),
            self.release.description,
        )?;
        Ok(())
    }

    /// People do not want it: a shortcut of ours goes, one that points elsewhere stays.
    fn take_shortcut(&mut self, shortcut: &Path, program: &Path) -> Result<(), Problem> {
        if !points_to(shortcut, program) {
            return Ok(());
        }
        let content = read_small(shortcut)?;
        self.journal.push(Undo::Rewrite {
            path: shortcut.to_owned(),
            content,
        });
        told("remove the shortcut", fs::remove_file(shortcut))?;
        Ok(())
    }

    /// Windows' list of programs, and start with Windows.
    fn entries(&mut self, size: u64) -> Result<(), Problem> {
        let program = self.places.program();
        let run = self.places.run_key_of(program.clone());
        self.journal.push(Undo::Run(run.keep(), run.clone()));
        self.journal
            .push(Undo::Entries(Entries::take(&self.places.uninstall_key)));
        write_entries(self.places, self.release.version, &program, size)?;
        if self.wishes.starts_with_windows {
            run.set(true)?;
        } else if run.starts_a_copy() {
            run.set(false)?;
        } else {
            run.remove_if_ours()?;
            // Switched on while the program ran from where it was downloaded.
            self.places
                .run_key_of(self.from.to_owned())
                .remove_if_ours()?;
        }
        Ok(())
    }
}

/// What a run of `install` did, so that it can be taken back.
#[derive(Default)]
struct Journal {
    steps: Vec<Undo>,
    /// The older files that were moved aside. They go when everything has worked.
    aside: Vec<PathBuf>,
}

enum Undo {
    /// A file that this run made.
    Remove(PathBuf),
    RemoveFolder(PathBuf),
    /// A file that this run moved out of the way.
    MoveBack {
        aside: PathBuf,
        home: PathBuf,
    },
    /// A small file that this run replaced or deleted.
    Rewrite {
        path: PathBuf,
        content: Vec<u8>,
    },
    Run(Kept, RunKey),
    Entries(Entries),
}

impl Journal {
    fn push(&mut self, step: Undo) {
        self.steps.push(step);
    }

    /// Everything worked: the older files are not needed.
    fn finish(&mut self) {
        for old in self.aside.drain(..) {
            // Stays, to be swept by the next run, if a program that was started just now holds it.
            let _ = fs::remove_file(old);
        }
    }

    /// The last step first. Goes on after a failure, because it is the last resort.
    fn undo(&mut self) {
        for step in self.steps.drain(..).rev() {
            match step {
                Undo::Remove(path) => {
                    let _ = fs::remove_file(path);
                }
                Undo::RemoveFolder(path) => {
                    let _ = fs::remove_dir(path);
                }
                Undo::MoveBack { aside, home } => {
                    let _ = fs::rename(aside, home);
                }
                Undo::Rewrite { path, content } => {
                    let _ = fs::write(path, content);
                }
                Undo::Run(kept, key) => key.put_back(&kept),
                Undo::Entries(entries) => entries.put_back(),
            }
        }
    }
}

/// The values of our entry in Windows' list of programs, as they were.
#[derive(Debug, PartialEq, Eq)]
struct Entries {
    key: String,
    existed: bool,
    before: Vec<(&'static str, Option<Stored>)>,
}

impl Entries {
    fn take(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            existed: registry::key_exists(key),
            before: ENTRY_NAMES
                .iter()
                .map(|name| (*name, registry::read_any(key, name, LONGEST_VALUE)))
                .collect(),
        }
    }

    fn put_back(&self) {
        if !self.existed {
            let _ = registry::remove_key(&self.key);
            return;
        }
        for (name, stored) in &self.before {
            let _ = match stored {
                Some(Stored { kind, data }) => registry::write(&self.key, name, *kind, data),
                None => registry::remove_value(&self.key, name),
            };
        }
    }
}

fn write_entries(
    places: &Places,
    version: &str,
    program: &Path,
    size: u64,
) -> Result<(), PortError> {
    let key = places.uninstall_key.as_str();
    let text = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let path = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    registry::write_text(key, "DisplayName", &text(NAME))?;
    registry::write_text(key, "DisplayVersion", &text(version))?;
    registry::write_text(key, "Publisher", &text(NAME))?;
    registry::write_text(key, "DisplayIcon", &path(program))?;
    registry::write_text(key, "InstallLocation", &path(places.app_folder()))?;
    registry::write_text(
        key,
        "UninstallString",
        &registry::command_line(program, Some(UNINSTALL_FLAG))?,
    )?;
    registry::remove_value(key, "QuietUninstallString")?;
    let kilobytes = u32::try_from(size.div_ceil(1024)).unwrap_or(u32::MAX);
    registry::write_number(key, "EstimatedSize", kilobytes)?;
    registry::write_number(key, "NoModify", 1)?;
    registry::write_number(key, "NoRepair", 1)
}

fn check_release(release: &Release) -> Result<(), PortError> {
    if !is_version(release.version) {
        return Err(refused("check the version", ERROR_INVALID_PARAMETER));
    }
    let description = release.description;
    if description.chars().count() > LONGEST_DESCRIPTION
        || description.chars().any(char::is_control)
    {
        return Err(refused("check the description", ERROR_INVALID_PARAMETER));
    }
    if release.licences.len() > LARGEST_LICENCES {
        return Err(refused("check the licences", ERROR_FILE_TOO_LARGE));
    }
    Ok(())
}

/// Digits and dots, starting and ending with a digit, and short.
fn is_version(text: &str) -> bool {
    text.len() <= LONGEST_VERSION
        && text.starts_with(|c: char| c.is_ascii_digit())
        && text.ends_with(|c: char| c.is_ascii_digit())
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !text.contains("..")
}

// ---------------------------------------------------------------------------------------------
// Taking away

/// Takes away what `install` put in place, and nothing else.
fn remove_everything(
    places: &Places,
    forgets_settings: bool,
    patience: Duration,
) -> Result<(), Problem> {
    places.checked()?;
    // All is looked at before anything is changed, so a link anywhere means that nothing is touched.
    check_removal(places, forgets_settings)?;
    let program = places.program();
    wait_until_free(&program, patience)?;

    let mut outcome = Outcome::default();
    outcome.note(
        places
            .run_key_of(program.clone())
            .remove_if_ours()
            .map_err(Problem::from),
    );
    match Com::start() {
        Ok(_com) => {
            for shortcut in [places.start_shortcut(), places.desktop_shortcut()] {
                if points_to(&shortcut, &program) {
                    outcome.note(remove_ours(&shortcut));
                }
            }
        }
        Err(error) => outcome.note(Err(error.into())),
    }
    outcome.note(registry::remove_key(&places.uninstall_key).map_err(Problem::from));
    // The program file last: nothing here makes a mistake with it that cannot wait.
    for file in places.names_in_app_folder() {
        if file != program {
            outcome.note(remove_ours(&file));
        }
    }
    outcome.note(delete_when_free(&program, patience));
    // Only an empty folder goes.
    let _ = fs::remove_dir(places.app_folder());
    if forgets_settings {
        for name in settings_store::FILE_NAMES {
            outcome.note(remove_ours(&places.settings.join(name)));
        }
        // Whoever was signed in to a page there does not want to stay so.
        outcome.note(forget_pages(&places.settings.join(web::FOLDER)));
        let _ = fs::remove_dir(&places.settings);
    }
    outcome.first.map_or(Ok(()), Err)
}

/// Goes on after a failure and keeps the first.
#[derive(Default)]
struct Outcome {
    first: Option<Problem>,
}

impl Outcome {
    fn note(&mut self, result: Result<(), Problem>) {
        if let Err(problem) = result {
            self.first.get_or_insert(problem);
        }
    }
}

/// A real file with an exact name, and nothing else, is deleted. On a link this would remove only
/// the link, but links are looked for before.
fn remove_ours(path: &Path) -> Result<(), Problem> {
    if look(path)? == Found::File {
        told("remove a file", fs::remove_file(path))?;
    }
    Ok(())
}

/// Waits until `program` can be opened for writing, which a running program cannot.
fn wait_until_free(program: &Path, patience: Duration) -> Result<(), Problem> {
    let started = Instant::now();
    loop {
        match check_free(program) {
            Err(Problem::InUse) if started.elapsed() < patience => sleep(WAIT_STEP),
            other => return other,
        }
    }
}

/// Deletes the program file, and waits for as long as it cannot be deleted for being in use.
fn delete_when_free(program: &Path, patience: Duration) -> Result<(), Problem> {
    let started = Instant::now();
    loop {
        if look(program)? != Found::File {
            return Ok(());
        }
        match fs::remove_file(program) {
            Ok(()) => return Ok(()),
            Err(error) if is_in_use(&error) && started.elapsed() < patience => sleep(WAIT_STEP),
            Err(error) => return Err(problem_of("remove the program", &error)),
        }
    }
}

/// Deletes what web pages left behind. The browser may still be on its way out.
fn forget_pages(folder: &Path) -> Result<(), Problem> {
    let started = Instant::now();
    loop {
        match web::forget(folder) {
            Ok(()) => return Ok(()),
            Err(_) if started.elapsed() < BROWSER_ENDS => sleep(WAIT_STEP),
            Err(error) => return Err(problem_of("remove what web pages left", &error)),
        }
    }
}

/// Makes a copy of the running program in a folder of its own and starts it with `arguments`.
fn hand_over(places: &Places, arguments: &[OsString]) -> Result<(), Problem> {
    let me = told("find our own file", std::env::current_exe())?;
    told("make the copy folder", fs::create_dir_all(&places.scratch))?;
    let folder = places
        .scratch
        .join(format!("{HELPER_FOLDER_PREFIX}{:032x}", random()?));
    make_private(&folder)?;
    let copy = folder.join(PROGRAM);
    let started = (|| -> Result<(), Problem> {
        let mut source = told("open our own file", fs::File::open(&me))?;
        let size = told("measure our own file", source.metadata())?.len();
        if size == 0 || size > LARGEST_PROGRAM {
            return Err(refused("check our own file", ERROR_FILE_TOO_LARGE).into());
        }
        write_from(&copy, &mut source, size)?;
        // Kept open until this process has ended. They go when nobody has them open any more.
        for doomed in [&copy, &folder] {
            if let Ok(handle) = open_to_delete(doomed) {
                std::mem::forget(handle);
            }
        }
        let arguments: Vec<&OsStr> = arguments.iter().map(OsString::as_os_str).collect();
        told(
            "start the copy",
            start_apart(&copy, &arguments, &places.scratch),
        )?;
        Ok(())
    })();
    if started.is_err() {
        let _ = fs::remove_file(&copy);
        let _ = fs::remove_dir(&folder);
    }
    started
}

/// A handle that every program gets that is started from now on. When the last one of them closes it,
/// the file goes, or the folder if it is empty.
fn open_to_delete(path: &Path) -> io::Result<fs::File> {
    let handle = fs::OpenOptions::new()
        .access_mode(DELETE.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags((FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_BACKUP_SEMANTICS).0)
        .open(path)?;
    // SAFETY: the handle is open.
    unsafe {
        let raw = HANDLE(handle.as_raw_handle());
        SetHandleInformation(raw, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
    }
    Ok(handle)
}

/// A program that goes on after this one ends, with nothing to do with this one's windows, input
/// and output. It leaves the job that this process is in, where Windows lets it.
fn start_apart(program: &Path, arguments: &[&OsStr], folder: &Path) -> io::Result<()> {
    let command = |flags| {
        let mut command = Command::new(program);
        command
            .args(arguments)
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags);
        command
    };
    let flags = DETACHED_PROCESS.0;
    let child = programs::spawn(&mut command(flags | CREATE_BREAKAWAY_FROM_JOB.0))
        .or_else(|_| programs::spawn(&mut command(flags)))?;
    // The child goes on without us.
    drop(child);
    Ok(())
}

fn is_helper_folder(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(HELPER_FOLDER_PREFIX))
        .is_some_and(|rest| {
            rest.len() == 32 && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

// ---------------------------------------------------------------------------------------------
// Looking before changing

/// What lies at a path, without following a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Nothing,
    File,
    Folder,
    /// A symbolic link, a junction or any other reparse point.
    Link,
}

fn look(path: &Path) -> Result<Found, PortError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 => Ok(Found::Link),
        Ok(meta) if meta.is_dir() => Ok(Found::Folder),
        Ok(_) => Ok(Found::File),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Found::Nothing),
        Err(error) => Err(from_io("look at a file", &error)),
    }
}

/// The app folder, and every file of ours in it, are not links. When `making`, a folder where a
/// file of ours belongs is refused as well.
fn check_app_folder(places: &Places, making: bool) -> Result<(), PortError> {
    if look(places.app_folder())? == Found::Link {
        return Err(refused(
            "check the app folder",
            ERROR_REPARSE_POINT_ENCOUNTERED,
        ));
    }
    for file in places.names_in_app_folder() {
        match look(&file)? {
            Found::Link => {
                return Err(refused(
                    "check the app folder",
                    ERROR_REPARSE_POINT_ENCOUNTERED,
                ));
            }
            Found::Folder if making => {
                return Err(refused("check the app folder", ERROR_DIRECTORY));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The shortcuts that are written must not be links: a write would go to where they point.
fn check_shortcut_places(places: &Places, wishes: Wishes) -> Result<(), PortError> {
    let mut written = vec![places.start_shortcut()];
    if wishes.desktop_icon {
        written.push(places.desktop_shortcut());
    }
    for shortcut in written {
        if matches!(look(&shortcut)?, Found::Link | Found::Folder) {
            return Err(refused(
                "check the shortcuts",
                ERROR_REPARSE_POINT_ENCOUNTERED,
            ));
        }
        if look(&shortcut)? == Found::File
            && fs::symlink_metadata(&shortcut).is_ok_and(|meta| meta.len() > LARGEST_SHORTCUT)
        {
            return Err(refused("check the shortcuts", ERROR_FILE_TOO_LARGE));
        }
    }
    Ok(())
}

/// What a removal would touch is not a link.
fn check_removal(places: &Places, forgets_settings: bool) -> Result<(), PortError> {
    check_app_folder(places, false)?;
    if forgets_settings {
        if look(&places.settings)? == Found::Link {
            return Err(refused(
                "check the settings folder",
                ERROR_REPARSE_POINT_ENCOUNTERED,
            ));
        }
        for name in settings_store::FILE_NAMES.into_iter().chain([web::FOLDER]) {
            if look(&places.settings.join(name))? == Found::Link {
                return Err(refused(
                    "check the settings folder",
                    ERROR_REPARSE_POINT_ENCOUNTERED,
                ));
            }
        }
    }
    Ok(())
}

/// Debris of a run that was cut short. A file that was written and not put in place goes. An older
/// file that was moved aside comes back if its place is empty, and goes otherwise.
fn settle_leftovers(places: &Places) -> Result<(), PortError> {
    for target in [places.program(), places.licences()] {
        let (new, old) = (beside(&target, NEW), beside(&target, OLD));
        remove_ours(&new).map_err(into_port_error)?;
        if look(&old)? == Found::File {
            if look(&target)? == Found::Nothing {
                told("restore a file", fs::rename(&old, &target))?;
            } else {
                remove_ours(&old).map_err(into_port_error)?;
            }
        }
    }
    Ok(())
}

fn into_port_error(problem: Problem) -> PortError {
    match problem {
        Problem::Failed(error) => error,
        Problem::InUse => refused("remove a file", ERROR_SHARING_VIOLATION),
    }
}

/// Opens the file for writing, which no running program lets anyone do, and lets go of it again.
fn check_free(program: &Path) -> Result<(), Problem> {
    if look(program)? == Found::Nothing {
        return Ok(());
    }
    let opened = fs::OpenOptions::new()
        .write(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .open(program);
    match opened {
        Ok(_file) => Ok(()),
        Err(error) => Err(problem_of("check the program", &error)),
    }
}

fn is_in_use(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32)
        || error.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32)
}

fn problem_of(what: &'static str, error: &io::Error) -> Problem {
    if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) {
        Problem::InUse
    } else {
        Problem::Failed(from_io(what, error))
    }
}

fn move_file(from: &Path, to: &Path) -> Result<(), Problem> {
    fs::rename(from, to).map_err(|error| problem_of("move a file", &error))
}

/// Writes `expected` bytes from `source` into a new file at `path`, and flushes them to the disk. A
/// file that is there already goes first. A file that does not hold what it should is deleted.
fn write_from(path: &Path, source: &mut impl Read, expected: u64) -> Result<(), Problem> {
    remove_ours(path)?;
    let written = (|| -> io::Result<u64> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        // One more than expected: a source that grew is told by that, and no more is read.
        let copied = io::copy(&mut source.by_ref().take(expected + 1), &mut file)?;
        file.sync_all()?;
        Ok(copied)
    })();
    match written {
        Ok(copied) if copied == expected => Ok(()),
        other => {
            let _ = fs::remove_file(path);
            match other {
                Ok(_) => Err(refused("write a file", ERROR_INVALID_DATA).into()),
                Err(error) => Err(problem_of("write a file", &error)),
            }
        }
    }
}

fn read_small(path: &Path) -> Result<Vec<u8>, PortError> {
    let mut content = Vec::new();
    told(
        "read a shortcut",
        fs::File::open(path)
            .and_then(|file| file.take(LARGEST_SHORTCUT + 1).read_to_end(&mut content)),
    )?;
    if content.len() as u64 > LARGEST_SHORTCUT {
        return Err(refused("read a shortcut", ERROR_FILE_TOO_LARGE));
    }
    Ok(content)
}

/// `path` with `suffix` after its name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn units(path: &Path) -> usize {
    path.as_os_str().encode_wide().count()
}

fn refused(what: &'static str, code: WIN32_ERROR) -> PortError {
    PortError::System {
        what,
        code: code.0 as i32,
    }
}

/// Which file it is, whatever it is called and however it is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    volume: u32,
    index: u64,
    size: u64,
}

fn identity_of_file(file: &fs::File) -> Option<Identity> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle belongs to `file`, which is alive, and Windows fills in `info`.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    Some(Identity {
        volume: info.dwVolumeSerialNumber,
        index: u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
        size: u64::from(info.nFileSizeHigh) << 32 | u64::from(info.nFileSizeLow),
    })
}

fn identity_of_path(path: &Path) -> Option<Identity> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .open(path)
        .ok()?;
    identity_of_file(&file)
}

// ---------------------------------------------------------------------------------------------
// Windows' own folders and shortcuts

pub(crate) fn known_folder(id: &GUID) -> Result<PathBuf, PortError> {
    // SAFETY: Windows allocates the path, and it is freed once after it has been copied.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).step("find a folder")?;
        let folder = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(folder)
    }
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// A shortcut to `program`, which starts in `folder`. COM must be running.
fn write_shortcut(
    shortcut: &Path,
    program: &Path,
    folder: &Path,
    description: &str,
) -> Result<(), PortError> {
    let (program, folder, shortcut) = (wide(program), wide(folder), wide(shortcut));
    // SAFETY: COM is running on this thread, and all texts end in zero and outlive the calls.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).step("make a shortcut")?;
        link.SetPath(PCWSTR(program.as_ptr()))
            .step("set the target")?;
        link.SetWorkingDirectory(PCWSTR(folder.as_ptr()))
            .step("set the folder")?;
        link.SetDescription(&HSTRING::from(description))
            .step("set the description")?;
        link.SetIconLocation(PCWSTR(program.as_ptr()), 0)
            .step("set the icon")?;
        let file: IPersistFile = link.cast().step("save the shortcut")?;
        file.Save(PCWSTR(shortcut.as_ptr()), true)
            .step("save the shortcut")
    }
}

/// What a shortcut starts. `None` when it is not a shortcut that can be read. COM must be running.
fn target_of(shortcut: &Path) -> Option<PathBuf> {
    let shortcut = wide(shortcut);
    let mut target = [0u16; 260];
    // SAFETY: COM is running on this thread, the text ends in zero, and the buffer is as long as
    // the call is told.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(shortcut.as_ptr()), STGM_READ).ok()?;
        // The raw path: nothing is looked for, so a program that has moved is not searched for.
        link.GetPath(&mut target, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 4)
            .ok()?;
    }
    let length = target.iter().position(|unit| *unit == 0)?;
    Some(PathBuf::from(OsString::from_wide(&target[..length])))
}

/// Whether `shortcut` is a real shortcut file that starts `program`. COM must be running.
fn points_to(shortcut: &Path, program: &Path) -> bool {
    let is_small_file = look(shortcut) == Ok(Found::File)
        && fs::symlink_metadata(shortcut).is_ok_and(|meta| meta.len() <= LARGEST_SHORTCUT);
    if !is_small_file {
        return false;
    }
    target_of(shortcut).is_some_and(|target| {
        target.as_os_str().eq_ignore_ascii_case(program.as_os_str())
            // The same file under another name, such as a short one. A shortcut that someone else
            // made may name anything, so only a drive of this machine is opened for this.
            || (is_on_a_drive(&target)
                && identity_of_path(&target)
                    .is_some_and(|there| Some(there) == identity_of_path(program)))
    })
}

/// `C:\...` and no network name or device.
fn is_on_a_drive(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    )
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, process::Child};

    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, RegDeleteTreeW,
    };

    use super::*;

    const ALL: Wishes = Wishes {
        desktop_icon: true,
        starts_with_windows: true,
    };
    const NONE: Wishes = Wishes {
        desktop_icon: false,
        starts_with_windows: false,
    };
    const VALUE: &str = "SnapKub";

    /// A folder in the temp folder and a registry key, both gone when the test ends, whatever
    /// happens in it. Nothing outside of them is ever touched.
    struct Sandbox {
        folder: PathBuf,
        key: String,
    }

    impl Sandbox {
        fn new() -> Self {
            let id = random().unwrap();
            let folder = std::env::temp_dir().join(format!("snapkub install test {id:032x}"));
            fs::create_dir(&folder).unwrap();
            Self {
                folder,
                key: format!(r"Software\SnapKub-Test-{id:032x}"),
            }
        }

        fn places(&self) -> Places {
            Places::inside(&self.folder, &self.key)
        }

        /// A program file that is "downloaded", with `content`.
        fn download(&self, content: &[u8]) -> PathBuf {
            let folder = self.folder.join("download");
            fs::create_dir_all(&folder).unwrap();
            let file = folder.join(PROGRAM);
            fs::write(&file, content).unwrap();
            file
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let key = wide(&self.key);
            // SAFETY: the text ends in zero, and the key is one that this test made.
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
            }
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    /// A program that was started by a test, which is ended when the test is.
    struct Running(Child);

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn release<'a>(version: &'a str, licences: &'a [u8]) -> Release<'a> {
        Release {
            version,
            licences,
            description: "Takes pictures of the screen",
        }
    }

    fn eventually(mut done: impl FnMut() -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(40) {
            if done() {
                return true;
            }
            sleep(Duration::from_millis(100));
        }
        done()
    }

    /// Everything that a run could have changed, in files and in the registry. A folder and a
    /// link are both `None`, and only a folder is looked into.
    #[derive(Debug, PartialEq, Eq)]
    struct State {
        files: BTreeMap<PathBuf, Option<Vec<u8>>>,
        entries: Entries,
        run: Kept,
    }

    fn state_of(sandbox: &Sandbox) -> State {
        fn walk(folder: &Path, base: &Path, into: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                let relative = entry.path().strip_prefix(base).unwrap().to_owned();
                let kind = entry.file_type().unwrap();
                if kind.is_symlink() {
                    into.insert(relative, None);
                } else if kind.is_dir() {
                    into.insert(relative, None);
                    walk(&entry.path(), base, into);
                } else {
                    into.insert(relative, Some(fs::read(entry.path()).unwrap()));
                }
            }
        }
        let places = sandbox.places();
        let mut files = BTreeMap::new();
        walk(&sandbox.folder, &sandbox.folder, &mut files);
        State {
            files,
            entries: Entries::take(&places.uninstall_key),
            run: places.run_key_of(places.program()).keep(),
        }
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn text(places: &Places, name: &str) -> Option<String> {
        registry::read_text(&places.uninstall_key, name, 600)
    }

    fn number(places: &Places, name: &str) -> Option<u32> {
        registry::read_number(registry::Root::Person, &places.uninstall_key, name)
    }

    fn run_value(places: &Places) -> Option<String> {
        registry::read_text(&places.run_key, VALUE, 600)
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// The same place, whether it is called by its long names or its short ones.
    fn same_place(one: &Path, other: &Path) -> bool {
        fs::canonicalize(one).unwrap() == fs::canonicalize(other).unwrap()
    }

    /// Failed at the step called `step`, which tells how far a run came before it was taken back.
    fn is_failure_of(outcome: &Result<PathBuf, Problem>, step: &str) -> bool {
        matches!(
            outcome,
            Err(Problem::Failed(PortError::System { what, .. })) if *what == step
        )
    }

    fn quoted(path: &Path) -> String {
        format!("\"{}\"", path.display())
    }

    fn make_junction(link: &Path, target: &Path) {
        let linked = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(linked.status.success());
    }

    /// Reads a shortcut: its target, folder, text and icon.
    fn read_shortcut(shortcut: &Path) -> (PathBuf, PathBuf, String, PathBuf) {
        let _com = Com::start().unwrap();
        let shortcut = wide(shortcut);
        let (mut target, mut folder, mut note, mut icon) =
            ([0u16; 260], [0u16; 260], [0u16; 260], [0u16; 260]);
        let mut index = -1;
        // SAFETY: COM is running, the text ends in zero, and each buffer is as long as it is told.
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Load(PCWSTR(shortcut.as_ptr()), STGM_READ).unwrap();
            link.GetPath(&mut target, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 4)
                .unwrap();
            link.GetWorkingDirectory(&mut folder).unwrap();
            link.GetDescription(&mut note).unwrap();
            link.GetIconLocation(&mut icon, &mut index).unwrap();
        }
        assert_eq!(index, 0);
        let path = |units: &[u16]| {
            let end = units.iter().position(|unit| *unit == 0).unwrap();
            OsString::from_wide(&units[..end])
        };
        (
            PathBuf::from(path(&target)),
            PathBuf::from(path(&folder)),
            path(&note).into_string().unwrap(),
            PathBuf::from(path(&icon)),
        )
    }

    // The children of tests. Each does nothing unless a test started it for its purpose.

    #[test]
    fn child_that_waits() {
        if std::env::var_os("SNAPKUB_TEST_WAIT").is_some() {
            sleep(Duration::from_secs(120));
        }
    }

    fn places_of_the_parent() -> (Places, bool) {
        let folder = PathBuf::from(std::env::var_os("SNAPKUB_TEST_FOLDER").unwrap());
        let key = std::env::var("SNAPKUB_TEST_KEY").unwrap();
        (
            Places::inside(&folder, &key),
            std::env::var_os("SNAPKUB_TEST_FORGET").is_some(),
        )
    }

    /// The installed program, asked to remove itself.
    #[test]
    fn child_that_uninstalls() {
        if std::env::var_os("SNAPKUB_TEST_UNINSTALL").is_none() {
            return;
        }
        let (places, forgets) = places_of_the_parent();
        assert!(runs_from(&places));
        // The copy must refuse to run from the installed place, and change nothing by it.
        assert!(finish_after(&places, forgets, Duration::ZERO).is_err());
        let finishing = [
            OsString::from("--exact"),
            OsString::from("install::tests::child_that_finishes"),
            OsString::from("--nocapture"),
        ];
        assert_eq!(
            uninstall_with(&places, forgets, &finishing),
            Ok(Removal::AfterExit)
        );
        assert!(places.program().exists());
    }

    /// The copy that finishes the removal.
    #[test]
    fn child_that_finishes() {
        if std::env::var_os("SNAPKUB_TEST_UNINSTALL").is_none() {
            return;
        }
        let (places, forgets) = places_of_the_parent();
        assert!(!runs_from(&places));
        finish_after(&places, forgets, Duration::from_secs(30)).unwrap();
        leave_nothing_behind();
    }

    // Putting in

    #[test]
    fn a_fresh_install_makes_the_two_files_the_shortcuts_and_the_entries() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"the program");
        let program = install(&places, &from, &release("0.1.0", b"the licences"), ALL).unwrap();

        assert_eq!(program, places.program());
        assert_eq!(
            names_in(places.app_folder()),
            ["LICENSES.txt", "SnapKub.exe"]
        );
        assert_eq!(fs::read(&program).unwrap(), b"the program");
        assert_eq!(fs::read(places.licences()).unwrap(), b"the licences");

        for shortcut in [places.start_shortcut(), places.desktop_shortcut()] {
            let (target, folder, note, icon) = read_shortcut(&shortcut);
            assert!(same_place(&target, &program));
            assert!(same_place(&folder, places.app_folder()));
            assert_eq!(note, "Takes pictures of the screen");
            assert!(same_place(&icon, &program));
        }

        assert_eq!(text(&places, "DisplayName").as_deref(), Some("SnapKub"));
        assert_eq!(text(&places, "DisplayVersion").as_deref(), Some("0.1.0"));
        assert_eq!(text(&places, "Publisher").as_deref(), Some("SnapKub"));
        assert_eq!(
            text(&places, "DisplayIcon"),
            Some(program.display().to_string())
        );
        assert_eq!(
            text(&places, "InstallLocation"),
            Some(places.app_folder().display().to_string())
        );
        assert_eq!(
            text(&places, "UninstallString"),
            Some(format!("{} --uninstall", quoted(&program)))
        );
        assert_eq!(text(&places, "QuietUninstallString"), None);
        assert_eq!(number(&places, "EstimatedSize"), Some(1));
        assert_eq!(number(&places, "NoModify"), Some(1));
        assert_eq!(number(&places, "NoRepair"), Some(1));
        assert_eq!(run_value(&places), Some(quoted(&program)));
        assert_eq!(
            installed(&places),
            Some(Installed {
                version: "0.1.0".to_owned(),
                desktop_icon: true,
                starts_with_windows: true,
            })
        );
    }

    #[test]
    fn installing_over_an_older_version_replaces_what_it_made_and_leaves_nothing_beside() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        install(
            &places,
            &sandbox.download(b"older program"),
            &release("0.1.0", b"older licences"),
            ALL,
        )
        .unwrap();
        let from = sandbox.download(b"newer program");
        let newer = release("0.2.10", b"newer licences");
        install(&places, &from, &newer, ALL).unwrap();
        assert_eq!(
            names_in(places.app_folder()),
            ["LICENSES.txt", "SnapKub.exe"]
        );
        assert_eq!(fs::read(places.program()).unwrap(), b"newer program");
        assert_eq!(fs::read(places.licences()).unwrap(), b"newer licences");
        assert_eq!(text(&places, "DisplayVersion").as_deref(), Some("0.2.10"));
        // The same version again is as normal as a newer one.
        install(&places, &from, &newer, ALL).unwrap();
        assert_eq!(
            names_in(places.app_folder()),
            ["LICENSES.txt", "SnapKub.exe"]
        );
    }

    #[test]
    fn wishes_are_followed_in_both_directions() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let program = places.program();
        let release = release("1.0", b"licences");
        install(&places, &from, &release, ALL).unwrap();
        // People once switched it off in Windows' own settings.
        registry::write(&places.approved_key, VALUE, REG_BINARY, &[3, 0, 0, 0]).unwrap();

        install(&places, &from, &release, NONE).unwrap();
        assert!(!places.desktop_shortcut().exists());
        assert!(places.start_shortcut().exists());
        assert_eq!(run_value(&places), None);
        assert_eq!(
            installed(&places).map(|now| (now.desktop_icon, now.starts_with_windows)),
            Some((false, false))
        );
        assert!(registry::read_any(&places.approved_key, VALUE, 64).is_none());

        registry::write(&places.approved_key, VALUE, REG_BINARY, &[3, 0, 0, 0]).unwrap();
        install(&places, &from, &release, ALL).unwrap();
        assert!(places.desktop_shortcut().exists());
        assert_eq!(run_value(&places), Some(quoted(&program)));
        assert!(places.run_key_of(program).is_on());
    }

    #[test]
    fn a_run_value_of_another_program_stays_unless_people_want_ours() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let other = r#""C:\Other\Thing.exe""#;
        registry::write_text(&places.run_key, VALUE, &units(other)).unwrap();
        install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
        assert_eq!(run_value(&places).as_deref(), Some(other));
        uninstall(&places, false).unwrap();
        assert_eq!(run_value(&places).as_deref(), Some(other));
        install(&places, &from, &release("1.0", b"l"), ALL).unwrap();
        assert_eq!(run_value(&places), Some(quoted(&places.program())));
    }

    #[test]
    fn a_failed_first_install_leaves_nothing_behind() {
        let sandbox = Sandbox::new();
        let from = sandbox.download(b"program");
        let mut places = sandbox.places();
        // A key name that is far too long for Windows, so the last step fails.
        places.run_key = format!(r"{}\{}", places.run_key, "x".repeat(300));
        let before = state_of(&sandbox);
        let outcome = install(&places, &from, &release("1.0", b"licences"), ALL);
        assert!(
            is_failure_of(&outcome, "change start with Windows"),
            "{outcome:?}"
        );
        assert_eq!(state_of(&sandbox), before);
        assert!(!places.app_folder().exists());
        assert!(!places.start_shortcut().exists());
        assert!(!registry::key_exists(&places.uninstall_key));
    }

    #[test]
    fn a_failure_at_the_last_step_brings_the_older_installation_back_whole() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        install(
            &places,
            &sandbox.download(b"older program"),
            &release("0.1.0", b"older licences"),
            ALL,
        )
        .unwrap();
        registry::write_text(&places.run_key, VALUE, &units(r#""C:\Older\Place.exe""#)).unwrap();
        let from = sandbox.download(b"newer program");
        let before = state_of(&sandbox);

        // The files, the shortcuts and the entries are done when this step fails.
        let mut broken = places.clone();
        broken.run_key = format!(r"{}\{}", places.run_key, "x".repeat(300));
        let outcome = install(&broken, &from, &release("0.2.0", b"newer licences"), ALL);
        assert!(
            is_failure_of(&outcome, "change start with Windows"),
            "{outcome:?}"
        );
        assert_eq!(state_of(&sandbox), before);
        assert_eq!(fs::read(places.program()).unwrap(), b"older program");
        assert_eq!(installed(&places).unwrap().version, "0.1.0");
    }

    #[test]
    fn a_failure_in_the_shortcuts_brings_the_older_files_back() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        install(
            &places,
            &sandbox.download(b"older program"),
            &release("0.1.0", b"older licences"),
            NONE,
        )
        .unwrap();
        // The Desktop is something that no shortcut can be made in.
        fs::write(&places.desktop, b"a file").unwrap();
        let from = sandbox.download(b"newer program");
        let before = state_of(&sandbox);
        let outcome = install(&places, &from, &release("0.2.0", b"newer licences"), ALL);
        assert!(is_failure_of(&outcome, "save the shortcut"), "{outcome:?}");
        assert_eq!(state_of(&sandbox), before);
        assert_eq!(fs::read(places.licences()).unwrap(), b"older licences");
    }

    #[test]
    fn a_program_that_runs_is_never_replaced_or_removed_and_nothing_changes() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        // The installed program is a copy of this test program, and it runs.
        let this = std::env::current_exe().unwrap();
        install(&places, &this, &release("0.1.0", b"licences"), ALL).unwrap();
        let running = Running(
            Command::new(places.program())
                .args(["--exact", "install::tests::child_that_waits", "--nocapture"])
                .env("SNAPKUB_TEST_WAIT", "1")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        assert!(eventually(
            || check_free(&places.program()) == Err(Problem::InUse)
        ));

        let from = sandbox.download(b"newer program");
        let newer = release("0.2.0", b"newer licences");
        let before = state_of(&sandbox);
        assert_eq!(install(&places, &from, &newer, NONE), Err(Problem::InUse));
        assert_eq!(uninstall(&places, true), Err(Problem::InUse));
        assert_eq!(state_of(&sandbox), before);

        drop(running);
        // Another program that holds the file and shares it with no one counts the same.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(places.program())
            .unwrap();
        assert_eq!(install(&places, &from, &newer, NONE), Err(Problem::InUse));
        drop(held);
        install(&places, &from, &newer, NONE).unwrap();
        assert_eq!(fs::read(places.program()).unwrap(), b"newer program");
    }

    #[test]
    fn installing_the_program_that_is_already_installed_copies_nothing_and_repairs_the_rest() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let program = places.program();
        let release = release("0.1.0", b"licences");
        install(&places, &sandbox.download(b"the program"), &release, NONE).unwrap();
        let identity = identity_of_path(&program).unwrap();
        fs::remove_file(places.start_shortcut()).unwrap();
        registry::remove_key(&places.uninstall_key).unwrap();
        assert_eq!(installed(&places), None);

        install(&places, &program, &release, ALL).unwrap();
        assert_eq!(identity_of_path(&program), Some(identity));
        assert_eq!(fs::read(&program).unwrap(), b"the program");
        assert_eq!(
            names_in(places.app_folder()),
            ["LICENSES.txt", "SnapKub.exe"]
        );
        assert!(places.start_shortcut().exists());
        assert_eq!(installed(&places).unwrap().version, "0.1.0");
    }

    #[test]
    fn debris_of_a_run_that_was_cut_short_is_settled_by_the_next_install() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        fs::create_dir_all(places.app_folder()).unwrap();
        let program = places.program();
        // Cut after the older file was moved aside.
        fs::write(beside(&program, OLD), b"older program").unwrap();
        fs::write(beside(&program, NEW), b"half").unwrap();
        // Cut after the newer file was put in place.
        fs::write(places.licences(), b"licences").unwrap();
        fs::write(beside(&places.licences(), OLD), b"stale").unwrap();

        let from = sandbox.download(b"newer program");
        install(&places, &from, &release("0.2.0", b"newer licences"), NONE).unwrap();
        assert_eq!(
            names_in(places.app_folder()),
            ["LICENSES.txt", "SnapKub.exe"]
        );
        assert_eq!(fs::read(&program).unwrap(), b"newer program");
    }

    // What is told to the installer

    #[test]
    fn a_version_that_is_not_digits_and_dots_or_is_too_long_is_refused() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let too_long = "1.".repeat(16) + "1";
        let wrong = [
            "",
            ".",
            "1.",
            ".1",
            "1..2",
            "1.0-beta",
            "1.0 ",
            "v1.0",
            "1,0",
            "\u{661}.\u{662}",
            "1.0\0",
            too_long.as_str(),
        ];
        for version in wrong {
            let outcome = install(&places, &from, &release(version, b"l"), ALL);
            assert!(outcome.is_err(), "{version:?}");
        }
        assert!(!places.app_folder().exists());
        let longest = "1.".repeat(15) + "1";
        assert_eq!(longest.len(), LONGEST_VERSION - 1);
        assert!(install(&places, &from, &release(&longest, b"l"), NONE).is_ok());
        let exactly = longest + "2";
        assert_eq!(exactly.len(), LONGEST_VERSION);
        assert!(install(&places, &from, &release(&exactly, b"l"), NONE).is_ok());
    }

    #[test]
    fn a_description_licences_or_program_that_are_too_big_are_refused() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let make = |description: &str, licences: &[u8]| {
            install(
                &places,
                &from,
                &Release {
                    version: "1.0",
                    licences,
                    description,
                },
                NONE,
            )
        };
        assert!(make(&"x".repeat(LONGEST_DESCRIPTION + 1), b"l").is_err());
        assert!(make("line\nbreak", b"l").is_err());
        assert!(make("x", &vec![0; LARGEST_LICENCES + 1]).is_err());
        assert!(!places.app_folder().exists());
        assert!(make(&"x".repeat(LONGEST_DESCRIPTION), &vec![0; LARGEST_LICENCES]).is_ok());

        let empty = sandbox.download(b"");
        let outcome = install(&places, &empty, &release("1.0", b"l"), NONE);
        assert!(matches!(outcome, Err(Problem::Failed(_))));
        let huge = sandbox.folder.join("huge.exe");
        let file = fs::File::create(&huge).unwrap();
        file.set_len(LARGEST_PROGRAM + 1).unwrap();
        drop(file);
        let outcome = install(&places, &huge, &release("1.0", b"l"), NONE);
        assert!(matches!(outcome, Err(Problem::Failed(_))));
        assert_eq!(fs::read(places.program()).unwrap(), b"program");
        fs::remove_file(huge).unwrap();
    }

    #[test]
    fn a_copy_that_comes_out_another_size_than_measured_is_refused_and_removed() {
        let sandbox = Sandbox::new();
        let path = sandbox.folder.join("copy.exe");
        for (source, expected) in [(&b"abc"[..], 10), (&b"abcdefghijkl"[..], 10), (&b""[..], 3)] {
            let outcome = write_from(&path, &mut &*source, expected);
            assert!(matches!(outcome, Err(Problem::Failed(_))));
            assert!(!path.exists());
        }
        write_from(&path, &mut &b"abcdefghij"[..], 10).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"abcdefghij");
        // A leftover under the name goes first.
        write_from(&path, &mut &b"xy"[..], 2).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"xy");
    }

    #[test]
    fn places_that_are_too_long_or_not_whole_are_refused() {
        let sandbox = Sandbox::new();
        let from = sandbox.download(b"program");
        let release = release("1.0", b"l");
        let long = Places::inside(&Path::new(r"C:\").join("a".repeat(250)), &sandbox.key);
        assert!(matches!(
            install(&long, &from, &release, NONE),
            Err(Problem::Failed(_))
        ));
        assert!(matches!(uninstall(&long, false), Err(Problem::Failed(_))));
        let relative = Places::inside(Path::new("here"), &sandbox.key);
        assert!(install(&relative, &from, &release, NONE).is_err());
        let climbing = Places::inside(&sandbox.folder.join("..").join("x"), &sandbox.key);
        assert!(install(&climbing, &from, &release, NONE).is_err());
        let mut keyless = sandbox.places();
        keyless.uninstall_key = String::new();
        assert!(install(&keyless, &from, &release, NONE).is_err());
        assert!(start(Path::new("SnapKub.exe")).is_err());
        assert!(start(&Path::new(r"C:\").join("a".repeat(300))).is_err());
        // A command that Windows would not start is refused, not cut.
        let command = registry::command_line(&Path::new(r"C:\").join("a".repeat(40_000)), None);
        assert!(command.is_err());
        assert!(registry::command_line(Path::new(r"C:\a\b.exe"), Some("--x")).is_ok());
        assert!(registry::command_line(Path::new("C:\\a\"b.exe"), None).is_err());
    }

    #[test]
    fn nonsense_in_the_registry_counts_as_not_installed_or_not_ours() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        install(&places, &from, &release("1.0", b"l"), ALL).unwrap();
        assert!(installed(&places).is_some());
        let key = &places.uninstall_key;
        let version = |units: &[u16]| registry::write_text(key, "DisplayVersion", units).unwrap();

        version(&units(&"9".repeat(5_000)));
        assert_eq!(installed(&places), None);
        version(&units(
            "1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0",
        ));
        assert_eq!(installed(&places), None);
        version(&units("../../x"));
        assert_eq!(installed(&places), None);
        version(&[0xd800, 0x31, 0]);
        assert_eq!(installed(&places), None);
        registry::write(key, "DisplayVersion", REG_BINARY, &[1, 2, 3]).unwrap();
        assert_eq!(installed(&places), None);
        registry::write(key, "DisplayVersion", REG_DWORD, &7u32.to_le_bytes()).unwrap();
        assert_eq!(installed(&places), None);
        registry::remove_value(key, "DisplayVersion").unwrap();
        assert_eq!(installed(&places), None);
        version(&units("2.5"));
        assert_eq!(installed(&places).unwrap().version, "2.5");

        // The Run value may be anything as well.
        registry::write(&places.run_key, VALUE, REG_BINARY, &[0xff; 70_000]).unwrap();
        assert!(!installed(&places).unwrap().starts_with_windows);
        registry::write_text(&places.run_key, VALUE, &units(&"x".repeat(70_000))).unwrap();
        assert!(!installed(&places).unwrap().starts_with_windows);
        install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
        uninstall(&places, false).unwrap();
        assert!(!registry::key_exists(key));
    }

    // Shortcuts

    #[test]
    fn a_shortcut_that_points_elsewhere_is_not_ours_to_remove_but_our_name_is_ours_to_write() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let other = sandbox.folder.join("other.exe");
        fs::write(&other, b"another program").unwrap();
        fs::create_dir_all(&places.start_menu).unwrap();
        fs::create_dir_all(&places.desktop).unwrap();
        {
            let _com = Com::start().unwrap();
            for shortcut in [places.start_shortcut(), places.desktop_shortcut()] {
                write_shortcut(&shortcut, &other, &sandbox.folder, "someone else's").unwrap();
            }
        }
        let desktop_before = fs::read(places.desktop_shortcut()).unwrap();

        // Not wanted on the Desktop: the one that is not ours stays.
        install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
        assert_eq!(fs::read(places.desktop_shortcut()).unwrap(), desktop_before);
        assert!(!installed(&places).unwrap().desktop_icon);
        // The Start menu got ours, under our name.
        assert!(same_place(
            &read_shortcut(&places.start_shortcut()).0,
            &places.program()
        ));

        // Taken away: the same.
        uninstall(&places, false).unwrap();
        assert_eq!(fs::read(places.desktop_shortcut()).unwrap(), desktop_before);
        assert!(!places.start_shortcut().exists());
        assert!(other.exists());

        // Wanted on the Desktop: our name is ours.
        install(&places, &from, &release("1.0", b"l"), ALL).unwrap();
        assert!(same_place(
            &read_shortcut(&places.desktop_shortcut()).0,
            &places.program()
        ));
        assert!(installed(&places).unwrap().desktop_icon);
    }

    #[test]
    fn files_that_are_not_shortcuts_are_never_taken_for_ours() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        for content in [Vec::new(), b"not a shortcut".to_vec(), vec![0x4c; 70_000]] {
            install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
            fs::create_dir_all(&places.desktop).unwrap();
            fs::write(places.desktop_shortcut(), &content).unwrap();
            assert!(!installed(&places).unwrap().desktop_icon);
            uninstall(&places, false).unwrap();
            assert_eq!(fs::read(places.desktop_shortcut()).unwrap(), content);
        }
    }

    #[test]
    fn a_shortcut_reads_back_with_the_target_the_folder_the_text_and_the_icon() {
        let sandbox = Sandbox::new();
        let folder = sandbox.folder.join("a folder with spaces \u{e9}\u{fc}");
        fs::create_dir(&folder).unwrap();
        let program = folder.join("Program \u{e9}.exe");
        fs::write(&program, b"x").unwrap();
        let shortcut = sandbox.folder.join("Link.lnk");
        {
            let _com = Com::start().unwrap();
            write_shortcut(&shortcut, &program, &folder, "A tooltip \u{e9}\u{fc}").unwrap();
            assert!(points_to(&shortcut, &program));
            assert!(!points_to(&shortcut, &folder.join("Another.exe")));
            let upper = PathBuf::from(program.to_string_lossy().to_uppercase());
            assert!(points_to(&shortcut, &upper));
        }
        let (target, working, note, icon) = read_shortcut(&shortcut);
        assert!(same_place(&target, &program));
        assert!(same_place(&working, &folder));
        assert_eq!(note, "A tooltip \u{e9}\u{fc}");
        assert!(same_place(&icon, &program));
    }

    // Links

    #[test]
    fn a_junction_as_the_app_folder_or_among_its_files_is_refused_and_nothing_behind_it_is_touched()
    {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let elsewhere = sandbox.folder.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join(PROGRAM), b"precious one").unwrap();
        fs::write(elsewhere.join(LICENCES), b"precious two").unwrap();
        let release = release("1.0", b"l");

        make_junction(places.app_folder(), &elsewhere);
        let before = state_of(&sandbox);
        assert!(matches!(
            install(&places, &from, &release, ALL),
            Err(Problem::Failed(_))
        ));
        assert!(matches!(uninstall(&places, true), Err(Problem::Failed(_))));
        assert_eq!(state_of(&sandbox), before);
        fs::remove_dir(places.app_folder()).unwrap();

        // A real folder with a link among its files, which is a link to a folder.
        fs::create_dir(places.app_folder()).unwrap();
        make_junction(&places.licences(), &elsewhere);
        let before = state_of(&sandbox);
        assert!(matches!(
            install(&places, &from, &release, ALL),
            Err(Problem::Failed(_))
        ));
        assert!(matches!(uninstall(&places, true), Err(Problem::Failed(_))));
        assert_eq!(state_of(&sandbox), before);
        fs::remove_dir(places.licences()).unwrap();

        // The same for the folder of the settings.
        make_junction(&places.settings, &elsewhere);
        install(&places, &from, &release, NONE).unwrap();
        let before = state_of(&sandbox);
        assert!(matches!(uninstall(&places, true), Err(Problem::Failed(_))));
        assert_eq!(state_of(&sandbox), before);
        fs::remove_dir(&places.settings).unwrap();

        // And for the shortcut that would be written.
        fs::remove_file(places.start_shortcut()).unwrap();
        make_junction(&places.start_shortcut(), &elsewhere);
        assert!(matches!(
            install(&places, &from, &release, NONE),
            Err(Problem::Failed(_))
        ));
        fs::remove_dir(places.start_shortcut()).unwrap();
        assert_eq!(fs::read(elsewhere.join(PROGRAM)).unwrap(), b"precious one");
        assert_eq!(fs::read(elsewhere.join(LICENCES)).unwrap(), b"precious two");
    }

    #[test]
    fn a_link_in_place_of_the_folder_for_web_pages_is_refused() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
        let elsewhere = sandbox.folder.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("mine.txt"), b"mine").unwrap();
        fs::create_dir_all(&places.settings).unwrap();
        make_junction(&places.settings.join(web::FOLDER), &elsewhere);

        uninstall(&places, true).unwrap_err();
        // Nothing was touched, on neither side.
        assert!(places.program().exists());
        assert_eq!(names_in(&elsewhere), ["mine.txt"]);
    }

    #[test]
    fn a_symbolic_link_in_place_of_the_program_file_is_refused() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        let precious = sandbox.folder.join("precious.exe");
        fs::write(&precious, b"precious").unwrap();
        fs::create_dir_all(places.app_folder()).unwrap();
        if std::os::windows::fs::symlink_file(&precious, places.program()).is_err() {
            eprintln!("skipped: this machine does not let a test make symbolic links");
            return;
        }
        let before = state_of(&sandbox);
        assert!(matches!(
            install(&places, &from, &release("1.0", b"l"), ALL),
            Err(Problem::Failed(_))
        ));
        assert!(matches!(uninstall(&places, true), Err(Problem::Failed(_))));
        assert_eq!(state_of(&sandbox), before);
        assert_eq!(fs::read(&precious).unwrap(), b"precious");
    }

    // Taking away

    #[test]
    fn an_uninstall_takes_what_is_ours_and_leaves_a_strange_file_with_its_folder() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let from = sandbox.download(b"program");
        install(&places, &from, &release("1.0", b"l"), ALL).unwrap();
        fs::write(places.app_folder().join("notes.txt"), b"mine").unwrap();
        fs::create_dir_all(&places.settings).unwrap();
        for name in settings_store::FILE_NAMES {
            fs::write(places.settings.join(name), b"{}").unwrap();
        }
        fs::write(places.settings.join("other.json"), b"{}").unwrap();
        let pages = places.settings.join(web::FOLDER);
        fs::create_dir_all(pages.join("Default")).unwrap();
        fs::write(pages.join("Default").join("Cookies"), b"signed in").unwrap();

        // The settings stay unless people say so.
        assert_eq!(uninstall(&places, false), Ok(Removal::Done));
        assert_eq!(names_in(places.app_folder()), ["notes.txt"]);
        assert!(!places.program().exists());
        assert!(!places.start_shortcut().exists());
        assert!(!places.desktop_shortcut().exists());
        assert!(!registry::key_exists(&places.uninstall_key));
        assert_eq!(run_value(&places), None);
        assert_eq!(names_in(&places.settings).len(), 4);

        install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
        assert_eq!(uninstall(&places, true), Ok(Removal::Done));
        assert_eq!(names_in(&places.settings), ["other.json"]);
        assert!(!pages.exists());
        assert_eq!(names_in(places.app_folder()), ["notes.txt"]);

        // A folder named like a file of ours is not a file of ours: an install refuses it, and an
        // uninstall leaves it.
        install(&places, &from, &release("1.0", b"l"), NONE).unwrap();
        fs::create_dir(beside(&places.program(), NEW)).unwrap();
        install(&places, &from, &release("1.0", b"l"), NONE).unwrap_err();
        assert_eq!(uninstall(&places, false), Ok(Removal::Done));
        assert_eq!(
            names_in(places.app_folder()),
            ["SnapKub.exe.new", "notes.txt"]
        );

        // Without the strangers in them, the folders go as well.
        fs::remove_file(places.settings.join("other.json")).unwrap();
        fs::remove_file(places.app_folder().join("notes.txt")).unwrap();
        fs::remove_dir(beside(&places.program(), NEW)).unwrap();
        install(&places, &from, &release("1.0", b"l"), ALL).unwrap();
        fs::write(places.settings.join(settings_store::FILE_NAMES[0]), b"{}").unwrap();
        assert_eq!(uninstall(&places, true), Ok(Removal::Done));
        assert!(!places.app_folder().exists());
        assert!(!places.settings.exists());
        // Nothing to remove is not an error.
        assert_eq!(uninstall(&places, true), Ok(Removal::Done));
        assert_eq!(installed(&places), None);
    }

    #[test]
    fn the_uninstaller_of_an_installed_program_hands_over_to_a_copy_that_removes_it_all() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        let this = std::env::current_exe().unwrap();
        install(&places, &this, &release("0.1.0", b"licences"), ALL).unwrap();
        fs::create_dir_all(&places.settings).unwrap();
        fs::write(places.settings.join(settings_store::FILE_NAMES[0]), b"{}").unwrap();

        // The installed program, a copy of this test program, asks to be removed.
        let status = Command::new(places.program())
            .args([
                "--exact",
                "install::tests::child_that_uninstalls",
                "--nocapture",
            ])
            .env("SNAPKUB_TEST_UNINSTALL", "1")
            .env("SNAPKUB_TEST_FOLDER", &sandbox.folder)
            .env("SNAPKUB_TEST_KEY", &sandbox.key)
            .env("SNAPKUB_TEST_FORGET", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");

        // The copy takes over when the installed program has ended.
        let gone = eventually(|| {
            !places.app_folder().exists()
                && !places.settings.exists()
                && !registry::key_exists(&places.uninstall_key)
        });
        assert!(gone, "{:?}", state_of(&sandbox).files.keys());
        assert!(!places.start_shortcut().exists());
        assert!(!places.desktop_shortcut().exists());
        assert_eq!(run_value(&places), None);

        // The copy itself goes a moment later.
        let helper_folders = || {
            fs::read_dir(&places.scratch)
                .unwrap()
                .flatten()
                .filter(|entry| is_helper_folder(&entry.file_name()))
                .count()
        };
        assert!(eventually(|| helper_folders() == 0));
    }

    #[test]
    fn a_sweep_takes_only_old_copies_of_ours_and_only_the_program_file_in_them() {
        let sandbox = Sandbox::new();
        let places = sandbox.places();
        fs::create_dir_all(&places.scratch).unwrap();
        let named = |digit: &str| {
            places
                .scratch
                .join(format!("{HELPER_FOLDER_PREFIX}{}", digit.repeat(32)))
        };
        let (plain, strange, badly_named, link) = (named("a"), named("b"), named("g"), named("c"));
        let elsewhere = sandbox.folder.join("elsewhere");
        for folder in [&plain, &strange, &badly_named, &elsewhere] {
            fs::create_dir(folder).unwrap();
            fs::write(folder.join(PROGRAM), b"copy").unwrap();
        }
        fs::write(strange.join("other.txt"), b"x").unwrap();
        make_junction(&link, &elsewhere);

        // Just made: a copy that is about to start must stay.
        sweep_leftovers(&places);
        assert!(plain.join(PROGRAM).exists());

        sweep_older_than(&places, Duration::ZERO);
        assert!(!plain.exists());
        assert!(!strange.join(PROGRAM).exists());
        assert!(strange.join("other.txt").exists());
        assert!(badly_named.join(PROGRAM).exists());
        assert!(elsewhere.join(PROGRAM).exists());
        fs::remove_dir(&link).unwrap();
    }

    // Windows' own places

    #[test]
    fn the_places_of_a_person_are_the_per_user_ones_and_asking_makes_nothing() {
        let places = Places::of_this_person().unwrap();
        places.checked().unwrap();
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        let folder = local.join("Programs").join("SnapKub");
        assert_eq!(places.app_folder(), folder);
        assert_eq!(places.program(), folder.join(PROGRAM));
        assert!(places.start_menu.ends_with(r"Start Menu\Programs"));
        assert!(places.desktop.is_absolute());
        assert_eq!(places.settings, settings_store::profile_folder());
        assert_eq!(
            places.uninstall_key,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SnapKub"
        );
        assert_eq!(
            places.run_key,
            r"Software\Microsoft\Windows\CurrentVersion\Run"
        );
    }

    #[test]
    fn a_program_is_started_and_a_missing_one_is_an_error() {
        let sandbox = Sandbox::new();
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        assert!(start(&system.join("whoami.exe")).is_ok());
        assert!(start(&sandbox.folder.join("missing.exe")).is_err());
    }

    #[test]
    fn this_test_program_does_not_run_from_a_place_that_it_is_not_installed_in() {
        let sandbox = Sandbox::new();
        assert!(!runs_from(&sandbox.places()));
    }
}

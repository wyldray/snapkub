//! The file that a recording goes into.
//!
//! Until the recording is complete the file carries a mark that tells Windows to delete it together
//! with its last handle. Whatever ends the process, half a recording never stays behind.

use std::{
    ffi::{OsString, c_void},
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::sleep,
    time::Duration,
};

use application::ports::PortError;
use windows::{
    Win32::{
        Foundation::{
            E_NOTIMPL, E_POINTER, GENERIC_READ, GENERIC_WRITE, HANDLE, S_OK, STG_E_INVALIDFUNCTION,
            STG_E_READFAULT, STG_E_WRITEFAULT,
        },
        Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_RENAME_INFO, FileDispositionInfo, FileRenameInfo,
            GetDiskFreeSpaceExW, MOVE_FILE_FLAGS, MoveFileExW, SetFileInformationByHandle,
        },
        System::Com::{
            CoTaskMemFree, ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG,
            STATSTG, STGC, STGM_READWRITE, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR,
            STREAM_SEEK_END, STREAM_SEEK_SET,
        },
        UI::Shell::{FOLDERID_Videos, KF_FLAG_CREATE, SHGetKnownFolderPath},
    },
    core::{HRESULT, HSTRING, Ref, Result, implement},
};

use crate::error::{Step, told};

/// Our own folder among people's videos.
const FOLDER: &str = "SnapKub";

/// What the name of a finished recording ends with.
pub(super) const KIND: &str = "mp4";
/// How many recordings can begin within one second. The next one finds no name.
const MOST_NAMES: u32 = 100;

/// Where recordings go. The folder may not exist yet.
pub(super) fn videos() -> std::result::Result<PathBuf, PortError> {
    // SAFETY: Windows allocates the path, and it is freed once after it has been copied.
    let videos = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_CREATE, None)
            .step("find the folder for videos")?;
        let videos = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        videos
    };
    Ok(videos.join(FOLDER))
}

/// How many bytes this person can still write there. `None` when Windows cannot say.
pub(super) fn room_in(folder: &Path) -> Option<u64> {
    let mut room = 0;
    // SAFETY: the path and the number outlive the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut room), None, None) }.ok()?;
    Some(room)
}

/// A recording on its way.
pub(super) struct Reel {
    folder: PathBuf,
    /// What was asked for.
    wanted: String,
    /// What was free, with its kind.
    name: String,
    part: PathBuf,
    /// Not every drive knows the mark.
    is_marked: bool,
    /// Nobody deletes it any more, whatever goes wrong with its name.
    is_complete: bool,
    tape: Arc<Tape>,
}

impl Reel {
    /// Makes the folder if need be. `name` comes without its kind, and another one like it is taken
    /// when there is such a file already.
    pub(super) fn new(folder: &Path, name: &str) -> std::result::Result<Self, PortError> {
        told("make the folder for recordings", fs::create_dir_all(folder))?;
        let mut trouble = io::Error::from(ErrorKind::AlreadyExists);
        for free in names(name) {
            if fs::symlink_metadata(folder.join(&free)).is_ok() {
                continue;
            }
            let part = folder.join(format!("{free}.part"));
            let file = OpenOptions::new()
                .access_mode(GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0)
                .share_mode(0)
                .create_new(true)
                .write(true)
                .open(&part);
            let file = match file {
                Ok(file) => file,
                // The second is what Windows says of a name whose file carries the mark.
                Err(e) if is_taken(&e) || e.kind() == ErrorKind::PermissionDenied => {
                    trouble = e;
                    continue;
                }
                Err(e) => return told("make the file for a recording", Err(e)),
            };
            return Ok(Self {
                folder: folder.to_owned(),
                wanted: name.to_owned(),
                name: free,
                part,
                is_marked: doom(&file, true).is_ok(),
                is_complete: false,
                tape: Arc::new(Tape {
                    file: Mutex::new(Some(file)),
                    length: AtomicU64::new(0),
                    broken: AtomicBool::new(false),
                }),
            });
        }
        told("make the file for a recording", Err(trouble))
    }

    /// The file for Media Foundation to write to.
    pub(super) fn stream(&self) -> IStream {
        Spool(self.tape.clone()).into()
    }

    pub(super) fn bytes(&self) -> u64 {
        self.tape.length.load(Ordering::Relaxed)
    }

    /// Something could not be written, or not read back.
    pub(super) fn is_broken(&self) -> bool {
        self.tape.broken.load(Ordering::Relaxed)
    }

    /// The recording is complete. Gives it its real name, and never that of another file.
    pub(super) fn keep(mut self) -> std::result::Result<PathBuf, PortError> {
        let Some(file) = self.tape.file().take() else {
            return told("keep a recording", Err(ErrorKind::NotFound.into()));
        };
        told("write a recording to the disk", file.sync_all())?;
        if self.is_marked {
            told("keep a recording", doom(&file, false))?;
        }
        self.is_complete = true;
        // While it is ours alone, no program that looks at every new file can be in the way.
        if let Ok(to) = self.name_it(|to| rename_open(&file, to)) {
            return Ok(to);
        }
        // Not every drive can do that.
        drop(file);
        told(
            "name a recording",
            self.name_it(|to| rename(&self.part, to)),
        )
    }

    fn name_it(&self, rename: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
        // The first is the name that was free at the start.
        for name in std::iter::once(self.name.clone()).chain(names(&self.wanted)) {
            let to = self.folder.join(name);
            match rename(&to) {
                Ok(()) => return Ok(to),
                Err(e) if is_taken(&e) => {}
                Err(e) => return Err(e),
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}

impl Drop for Reel {
    /// Leaves nothing behind of a recording that did not come to its end.
    fn drop(&mut self) {
        if self.is_complete {
            return;
        }
        let file = self.tape.file().take();
        if let Some(file) = &file {
            let _ = doom(file, true);
        }
        drop(file);
        let _ = fs::remove_file(&self.part);
    }
}

fn names(name: &str) -> impl Iterator<Item = String> {
    let more = (2..=MOST_NAMES).map(move |n| format!("{name} ({n}).{KIND}"));
    std::iter::once(format!("{name}.{KIND}")).chain(more)
}

fn is_taken(e: &io::Error) -> bool {
    e.kind() == ErrorKind::AlreadyExists
}

/// Whether Windows deletes the file when nobody has it open any more.
fn doom(file: &File, doomed: bool) -> io::Result<()> {
    let wish = FILE_DISPOSITION_INFO {
        DeleteFile: doomed.into(),
    };
    // SAFETY: the handle is open, and the size belongs to `wish`.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&raw const wish).cast(),
            size_of_val(&wish) as u32,
        )
    }
    .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}

/// Gives an open file another name on the same drive. It never replaces a file.
fn rename_open(file: &File, to: &Path) -> io::Result<()> {
    let name: Vec<u16> = to.as_os_str().encode_wide().collect();
    let bytes = size_of_val(name.as_slice());
    // The struct has room for one character, so this is the end that Windows wants to see as well.
    let size = size_of::<FILE_RENAME_INFO>() + bytes;
    let mut room = vec![0_u64; size.div_ceil(size_of::<u64>())];
    let wish = room.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: `room` is large enough for the struct with the whole name, aligned for it, and all zeros,
    // which means that nothing is replaced. The handle is open.
    unsafe {
        (&raw mut (*wish).FileNameLength).write(bytes as u32);
        let place = (&raw mut (*wish).FileName).cast::<u16>();
        place.copy_from_nonoverlapping(name.as_ptr(), name.len());
        let file = HANDLE(file.as_raw_handle());
        SetFileInformationByHandle(file, FileRenameInfo, wish.cast(), size as u32)
    }
    .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}

/// Unlike the standard library's, it never replaces a file.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    // Programs that look at every new file may hold it for a moment.
    const TRIES: u32 = 20;
    let (from, to) = (HSTRING::from(from), HSTRING::from(to));
    let mut tries = 0;
    loop {
        // SAFETY: both paths outlive the call.
        let Err(e) = (unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }) else {
            return Ok(());
        };
        let e = io::Error::from_raw_os_error(e.code().0 & 0xffff);
        tries += 1;
        if is_taken(&e) || tries >= TRIES {
            return Err(e);
        }
        sleep(Duration::from_millis(100));
    }
}

/// The open file, until the recording is over. Media Foundation may hold on to its stream for longer.
struct Tape {
    file: Mutex<Option<File>>,
    length: AtomicU64,
    broken: AtomicBool,
}

impl Tape {
    fn file(&self) -> MutexGuard<'_, Option<File>> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, act: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
        let mut file = self.file();
        let result = match file.as_mut() {
            Some(file) => act(file),
            None => Err(ErrorKind::NotFound.into()),
        };
        if result.is_err() {
            self.broken.store(true, Ordering::Relaxed);
        }
        result
    }
}

/// The file as Media Foundation knows it.
#[implement(IStream)]
struct Spool(Arc<Tape>);

impl ISequentialStream_Impl for Spool_Impl {
    fn Read(&self, to: *mut c_void, count: u32, done: *mut u32) -> HRESULT {
        if to.is_null() {
            return E_POINTER;
        }
        // SAFETY: the caller lends this many bytes until the call returns. They may hold anything, so
        // they are zeroed before they count as bytes.
        let to = unsafe {
            to.write_bytes(0, count as usize);
            std::slice::from_raw_parts_mut(to.cast::<u8>(), count as usize)
        };
        let read = self.0.with(|file| {
            let mut read = 0;
            while let Some(rest) = to.get_mut(read..).filter(|rest| !rest.is_empty()) {
                match file.read(rest)? {
                    0 => break,
                    n => read += n,
                }
            }
            Ok(read as u32)
        });
        answer(done, read, STG_E_READFAULT)
    }

    fn Write(&self, from: *const c_void, count: u32, done: *mut u32) -> HRESULT {
        if from.is_null() {
            return E_POINTER;
        }
        // SAFETY: the caller lends this many bytes until the call returns.
        let from = unsafe { std::slice::from_raw_parts(from.cast::<u8>(), count as usize) };
        let written = self.0.with(|file| {
            file.write_all(from)?;
            let end = file.stream_position()?;
            self.0.length.fetch_max(end, Ordering::Relaxed);
            Ok(count)
        });
        answer(done, written, STG_E_WRITEFAULT)
    }
}

fn answer(done: *mut u32, count: io::Result<u32>, trouble: HRESULT) -> HRESULT {
    if !done.is_null() {
        // SAFETY: the caller gives a place for the number or nothing.
        unsafe { done.write(count.as_ref().copied().unwrap_or(0)) };
    }
    count.map_or(trouble, |_| S_OK)
}

impl IStream_Impl for Spool_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let to = match from {
            STREAM_SEEK_SET => SeekFrom::Start(by.cast_unsigned()),
            STREAM_SEEK_CUR => SeekFrom::Current(by),
            STREAM_SEEK_END => SeekFrom::End(by),
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let at = self.0.with(|file| file.seek(to))?;
        if !now.is_null() {
            // SAFETY: the caller gives a place for the number or nothing.
            unsafe { now.write(at) };
        }
        Ok(())
    }

    fn SetSize(&self, size: u64) -> Result<()> {
        Ok(self.0.with(|file| file.set_len(size))?)
    }

    /// Everything goes to the disk at the end, in one go.
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn Stat(&self, about: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if about.is_null() {
            return Err(E_POINTER.into());
        }
        let size = self.0.with(|file| Ok(file.metadata()?.len()))?;
        // SAFETY: the caller gives a place for the answer. There is no name in it that would have to be
        // freed.
        unsafe {
            about.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: size,
                grfMode: STGM_READWRITE,
                ..Default::default()
            });
        }
        Ok(())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("snapkub-reel-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn files(&self) -> Vec<String> {
            let files = fs::read_dir(&self.0).unwrap();
            let mut files: Vec<_> = files
                .map(|file| file.unwrap().file_name().into_string().unwrap())
                .collect();
            files.sort();
            files
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(stream: &IStream, bytes: &[u8]) -> HRESULT {
        let mut done = 0;
        // SAFETY: the bytes and the number outlive the call.
        let wrote =
            unsafe { stream.Write(bytes.as_ptr().cast(), bytes.len() as u32, Some(&mut done)) };
        assert!(wrote.is_err() || done as usize == bytes.len());
        wrote
    }

    #[test]
    fn only_a_finished_recording_stays_and_it_replaces_nothing() {
        let folder = Folder::new("keep");
        let place = folder.0.join("deeper");
        fs::create_dir_all(&place).unwrap();
        fs::write(place.join("a.b.mp4"), b"older").unwrap();
        let first = Reel::new(&place, "a.b").unwrap();
        let second = Reel::new(&place, "a.b").unwrap();
        let third = Reel::new(&place, "a.b").unwrap();
        assert!(write(&first.stream(), b"first").is_ok());
        assert_eq!(first.bytes(), 5);
        // Somebody else takes the name in the meantime.
        fs::write(place.join("a.b (2).mp4"), b"other").unwrap();
        let held = first.stream();
        let first = first.keep().unwrap();
        assert_eq!(first, place.join("a.b (3).mp4"));
        assert_eq!(fs::read(first).unwrap(), b"first");
        // Whoever still holds the stream cannot change the file any more.
        assert!(write(&held, b"more").is_err());
        drop(second);
        assert_eq!(third.keep().unwrap(), place.join("a.b (4).mp4"));
        let left: Vec<_> = fs::read_dir(&place).unwrap().collect();
        assert_eq!(left.len(), 4);
    }

    #[test]
    fn a_complete_recording_is_never_deleted_even_if_it_cannot_be_named() {
        let folder = Folder::new("named");
        let mut reel = Reel::new(&folder.0, "a").unwrap();
        assert!(write(&reel.stream(), b"all of it").is_ok());
        // No file can have such a name.
        (reel.name, reel.wanted) = ("a?.mp4".to_owned(), "a?".to_owned());
        assert!(reel.keep().is_err());
        assert_eq!(folder.files(), ["a.mp4.part"]);
        assert_eq!(fs::read(folder.0.join("a.mp4.part")).unwrap(), b"all of it");
    }

    #[test]
    fn both_ways_to_name_a_file_refuse_a_name_that_is_taken() {
        let folder = Folder::new("taken");
        fs::create_dir(&folder.0).unwrap();
        let (old, new) = (folder.0.join("old"), folder.0.join("ชื่อใหม่ ยาวกว่าเดิม.mp4"));
        fs::write(folder.0.join("taken"), b"other").unwrap();
        fs::write(&old, b"mine").unwrap();
        let open = || {
            let access = GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0;
            OpenOptions::new()
                .access_mode(access)
                .share_mode(0)
                .open(&old)
        };
        let taken = folder.0.join("taken");
        assert!(is_taken(
            &rename_open(&open().unwrap(), &taken).unwrap_err()
        ));
        assert!(is_taken(&rename(&old, &taken).unwrap_err()));
        assert_eq!(fs::read(&taken).unwrap(), b"other");
        rename_open(&open().unwrap(), &new).unwrap();
        assert_eq!(fs::read(&new).unwrap(), b"mine");
        rename(&new, &old).unwrap();
        assert_eq!(folder.files(), ["old", "taken"]);
    }

    #[test]
    fn windows_deletes_the_file_with_its_last_handle() {
        let folder = Folder::new("doom");
        let reel = Reel::new(&folder.0, "a").unwrap();
        assert!(reel.is_marked);
        assert_eq!(folder.files(), ["a.mp4.part"]);
        // As when the process ends: nothing of ours cleans up.
        let file = reel.tape.file().take();
        drop(file);
        assert!(folder.files().is_empty());
    }

    #[test]
    fn media_foundation_can_go_back_and_forth() {
        let folder = Folder::new("seek");
        let reel = Reel::new(&folder.0, "a").unwrap();
        let stream = reel.stream();
        assert!(write(&stream, b"0123456789").is_ok());
        let mut read = [0_u8; 20];
        let (mut at, mut count) = (0, 0);
        // SAFETY: all places outlive the calls.
        unsafe {
            stream.Seek(4, STREAM_SEEK_SET, Some(&mut at)).unwrap();
            assert_eq!(at, 4);
            assert!(write(&stream, b"xy").is_ok());
            stream.Seek(-3, STREAM_SEEK_CUR, None).unwrap();
            let all = read.as_mut_ptr().cast();
            stream.Read(all, 20, Some(&mut count)).unwrap();
            assert_eq!(&read[..count as usize], b"3xy6789");
            let mut about = STATSTG::default();
            stream.Stat(&mut about, STATFLAG(0)).unwrap();
            assert_eq!(about.cbSize, 10);
            assert!(!reel.is_broken());
            assert!(stream.Seek(-1, STREAM_SEEK_SET, None).is_err());
        }
        assert!(reel.is_broken());
        assert_eq!(reel.bytes(), 10);
    }

    #[test]
    fn a_place_that_cannot_be_written_to_is_refused() {
        let folder = Folder::new("refused");
        fs::create_dir(&folder.0).unwrap();
        let file = folder.0.join("file");
        fs::write(&file, b"").unwrap();
        assert!(Reel::new(&file, "a").is_err());
        assert!(Reel::new(&folder.0, "a?b").is_err());
        assert_eq!(folder.files(), ["file"]);
        assert!(room_in(&folder.0).unwrap() > 0);
        assert_eq!(room_in(Path::new(r"C:\no\such\folder")), None);
    }
}

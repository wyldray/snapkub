//! The pictures of the current set: PNG files in a folder of their own under the temp folder. Only
//! the person signed in can open it, and it goes away with the app. What a crash leaves behind is
//! swept up at the next start.
//!
//! A paste of files gets its own subfolder inside it, holding links to the pictures under the names
//! `SnapKub 1.png`, `SnapKub 2.png` and so on. The program that pasted may keep using those files
//! for a while, so an earlier paste's folder is not deleted when the next one is made, and the very
//! last ones even outlive their set. Only a few are kept, and none after the app ends.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::OsStr,
    fs, io,
    io::Read,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use application::ports::{PortError, SetStore};
use domain::picture_set::{MAX_PICTURES, PictureId};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::CreateDirectoryW,
    },
    core::{PCWSTR, w},
};

use crate::error::{Step, told};

/// Nothing is inherited from the temp folder. Whoever owns a file may do anything with it, and
/// nobody else is named. The same holds for every file made inside.
const OWNER_ONLY: PCWSTR = w!("D:P(A;OICI;FA;;;OW)");

/// How many pastes of files keep their folder. Older ones are deleted when a newer one is made.
const MAX_PASTE_FOLDERS: usize = 8;
/// How many of them stay when a new set starts. The pictures of the old set are gone by then, so
/// these take real space on the disk.
const PASTES_THAT_OUTLIVE_A_SET: usize = 2;
/// Names made by this app: `p` and a counter, and `SnapKub ` with a step number.
const PASTE_FOLDER_PREFIX: &str = "p";
const EXPORT_PREFIX: &str = "SnapKub ";
const PNG_SUFFIX: &str = ".png";
/// A counter or a step number never has more digits than this, so a longer name is not ours.
const MAX_DIGITS: usize = 20;

pub struct SetFolder {
    home: PathBuf,
    /// Made when the first picture arrives, so most runs never touch the disk.
    folder: RefCell<Option<PathBuf>>,
    /// The folders of the latest pastes of files, oldest first. All are inside `folder`.
    pastes: RefCell<VecDeque<Paste>>,
    /// Pastes that nobody needs any more, but of which a program had a file open.
    stuck: RefCell<Vec<PathBuf>>,
    pastes_made: Cell<u64>,
}

/// The files made for one paste.
#[derive(Clone)]
struct Paste {
    folder: PathBuf,
    /// Which picture has which step number in its name.
    pictures: Vec<(usize, PictureId)>,
    /// The ones of them that a program had open when an edit came. Their files are out of date.
    late: Vec<(usize, PictureId)>,
}

impl Paste {
    /// Puts the picture as it is now in the place of the old file. Answers whether the old one is
    /// gone.
    fn renew(&self, set_folder: &Path, number: usize, id: PictureId) -> bool {
        let is_gone = fs::remove_file(export_name(&self.folder, number)).is_ok();
        if is_gone {
            export_file(set_folder, &self.folder, number, id, link_file);
        }
        is_gone
    }
}

impl SetFolder {
    pub fn in_temp() -> Self {
        Self::under(std::env::temp_dir().join("SnapKub"))
    }

    /// Keeps the set in `home`, which is swept first, so this must wait until no other copy of
    /// the app that uses the same `home` is running.
    pub fn under(home: PathBuf) -> Self {
        sweep(&home);
        Self {
            home,
            folder: RefCell::default(),
            pastes: RefCell::default(),
            stuck: RefCell::default(),
            pastes_made: Cell::new(0),
        }
    }

    fn folder(&self) -> Result<PathBuf, PortError> {
        // Copied out first: asking the disk must not happen while a borrow is held.
        let known = self.folder.borrow().clone();
        if let Some(folder) = known.filter(|f| is_folder(f)) {
            return Ok(folder);
        }
        told("make the set folder", fs::create_dir_all(&self.home))?;
        let folder = self.home.join(format!("{:032x}", random()?));
        make_private(&folder)?;
        // Folders of pastes made in a folder that is gone are gone with it.
        self.pastes.borrow_mut().clear();
        *self.folder.borrow_mut() = Some(folder.clone());
        Ok(folder)
    }

    /// A new, empty folder for one paste. It fails if the name is taken, so nobody can have laid
    /// one out beforehand.
    fn make_paste_folder(&self, set_folder: &Path) -> Result<PathBuf, PortError> {
        let count = self.pastes_made.get().saturating_add(1);
        self.pastes_made.set(count);
        let paste = set_folder.join(format!("{PASTE_FOLDER_PREFIX}{count}"));
        told("make a paste folder", fs::create_dir(&paste))?;
        Ok(paste)
    }

    /// Starts keeping a paste's folder, and deletes the oldest beyond the limit.
    fn keep_paste_folder(&self, paste: Paste) {
        self.pastes.borrow_mut().push_back(paste);
        self.keep_latest_pastes(MAX_PASTE_FOLDERS);
    }

    /// Deletes all but the latest `most` pastes. What a program has open goes later, in `mend`.
    fn keep_latest_pastes(&self, most: usize) {
        for old in self.oldest_pastes_beyond(most) {
            if take_away_paste(&old.folder).is_err() {
                self.stuck.borrow_mut().push(old.folder);
            }
        }
    }

    /// An edited picture takes the place of the old one in earlier pastes, too. A program that
    /// reads its file late, or one that remembers what was copied, must not find what people have
    /// covered since.
    fn renew_pastes(&self, set_folder: &Path, id: PictureId) {
        let mut pastes = self.pastes.take();
        for paste in &mut pastes {
            for (number, _) in paste.pictures.iter().filter(|(_, pasted)| *pasted == id) {
                let place = (*number, id);
                // A file that is being read right now stays as it is until `mend` gets it.
                if !paste.renew(set_folder, *number, id) && !paste.late.contains(&place) {
                    paste.late.push(place);
                }
            }
        }
        self.pastes.replace(pastes);
    }

    fn renew_late_files(&self) -> bool {
        let Some(set_folder) = self.folder.borrow().clone() else {
            return false;
        };
        let mut pastes = self.pastes.take();
        for paste in &mut pastes {
            let late = std::mem::take(&mut paste.late);
            let is_late =
                |(number, id): &(usize, PictureId)| !paste.renew(&set_folder, *number, *id);
            paste.late = late.into_iter().filter(is_late).collect();
        }
        let some_are_left = pastes.iter().any(|paste| !paste.late.is_empty());
        self.pastes.replace(pastes);
        some_are_left
    }

    /// Stops keeping all but the latest `most` pastes, and answers which ones those were.
    fn oldest_pastes_beyond(&self, most: usize) -> Vec<Paste> {
        let mut kept = self.pastes.borrow_mut();
        let extra = kept.len().saturating_sub(most);
        kept.drain(..extra).collect()
    }

    /// Everything goes, whoever may still be using it.
    pub fn take_all_away(&self) {
        let _ = self.try_to_take_all_away();
    }

    fn try_to_take_all_away(&self) -> io::Result<()> {
        self.pastes.borrow_mut().clear();
        self.stuck.borrow_mut().clear();
        self.folder.take().map_or(Ok(()), |f| take_away(&f))
    }

    fn file(&self, id: PictureId) -> Option<PathBuf> {
        let folder = self.folder.borrow();
        Some(folder.as_ref()?.join(format!("{}.png", id.get())))
    }
}

impl SetStore for SetFolder {
    fn keep(&self, id: PictureId, png: &[u8]) -> Result<(), PortError> {
        let folder = self.folder()?;
        let file = folder.join(format!("{}.png", id.get()));
        let next = file.with_extension("new");
        let written = fs::write(&next, png).and_then(|()| fs::rename(&next, &file));
        if written.is_err() {
            let _ = fs::remove_file(&next);
        }
        told("keep a picture", written)?;
        self.renew_pastes(&folder, id);
        Ok(())
    }

    fn read(&self, id: PictureId, most: usize) -> Result<Vec<u8>, PortError> {
        const WHAT: &str = "read a picture";
        let file = self.file(id).ok_or(PortError::BadPicture)?;
        let file = told(WHAT, fs::File::open(file))?;
        let len = told(WHAT, file.metadata())?.len();
        let len = usize::try_from(len).map_err(|_| PortError::BadPicture)?;
        if len > most {
            return Err(PortError::BadPicture);
        }
        let mut png = Vec::new();
        png.try_reserve_exact(len)
            .map_err(|_| PortError::BadPicture)?;
        // Never more than was reserved, even if the file grows meanwhile.
        told(WHAT, file.take(len as u64).read_to_end(&mut png))?;
        Ok(png)
    }

    fn png_len(&self, id: PictureId) -> Result<usize, PortError> {
        let file = self.file(id).ok_or(PortError::BadPicture)?;
        let len = told("measure a picture", fs::metadata(file))?.len();
        usize::try_from(len).map_err(|_| PortError::BadPicture)
    }

    fn mend(&self) -> bool {
        let mut stuck = self.stuck.take();
        stuck.retain(|folder| take_away_paste(folder).is_err() && is_folder(folder));
        let some_are_stuck = !stuck.is_empty();
        self.stuck.replace(stuck);
        self.renew_late_files() || some_are_stuck
    }

    fn remove(&self, id: PictureId) -> Result<(), PortError> {
        match self.file(id).map(fs::remove_file) {
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => told("remove a picture", Err(e)),
            _ => Ok(()),
        }
    }

    fn clear(&self) -> Result<(), PortError> {
        // Whatever is not kept any more is deleted with the rest of the folder.
        self.keep_latest_pastes(PASTES_THAT_OUTLIVE_A_SET);
        let kept: Vec<_> = self
            .pastes
            .borrow()
            .iter()
            .map(|p| p.folder.clone())
            .collect();
        let folder = self.folder.borrow().clone();
        let cleared = match folder {
            Some(folder) if !kept.is_empty() => {
                entries(&folder).and_then(|found| delete_ours(found, &kept))
            }
            _ => self.try_to_take_all_away(),
        };
        told("clear the set", cleared)
    }

    fn export(&self, pictures: &[(usize, PictureId)]) -> Result<Vec<Option<PathBuf>>, PortError> {
        if pictures.is_empty() || pictures.len() > MAX_PICTURES {
            return Err(PortError::BadPicture);
        }
        let set_folder = self.folder()?;
        let paste = self.make_paste_folder(&set_folder)?;
        let files: Vec<Option<PathBuf>> = pictures
            .iter()
            .map(|(number, id)| export_file(&set_folder, &paste, *number, *id, link_file))
            .collect();
        if files.iter().any(Option::is_some) {
            self.keep_paste_folder(Paste {
                folder: paste,
                pictures: pictures.to_vec(),
                late: Vec::new(),
            });
        } else {
            let _ = fs::remove_dir(&paste);
        }
        Ok(files)
    }
}

impl Drop for SetFolder {
    fn drop(&mut self) {
        self.take_all_away();
        // Stays if something that is not ours is in there.
        let _ = fs::remove_dir(&self.home);
    }
}

/// Takes away what earlier runs left. Nothing but folders and files named the way this app names
/// them is touched, and a link is never followed to where it points.
fn sweep(home: &Path) {
    for entry in entries(home).into_iter().flatten() {
        if is_our_folder(&entry.file_name()) {
            let _ = take_away(&entry.path());
        }
    }
}

/// Deletes the folder of a set with all it holds. Where a file cannot be deleted the rest still
/// goes, and the error says that the folder is still there.
fn take_away(folder: &Path) -> io::Result<()> {
    let _ = delete_ours(entries(folder)?, &[]);
    fs::remove_dir(folder)
}

/// Deletes the pictures found in the folder of a set, and its pastes except for those in `kept`.
/// Goes on after a failure, and answers with the first one.
fn delete_ours(found: impl Iterator<Item = fs::DirEntry>, kept: &[PathBuf]) -> io::Result<()> {
    let mut outcome = Ok(());
    for entry in found {
        let (name, path) = (entry.file_name(), entry.path());
        let gone = if is_our_file(&name) {
            // On a link this removes the link.
            fs::remove_file(path)
        } else if is_our_paste_folder(&name) && !kept.contains(&path) {
            take_away_paste(&path)
        } else {
            Ok(())
        };
        outcome = outcome.and(gone);
    }
    outcome
}

/// What is in a real folder. A link or a junction is refused, so nothing is ever deleted where one
/// points to.
fn entries(folder: &Path) -> io::Result<impl Iterator<Item = fs::DirEntry>> {
    if !is_folder(folder) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(fs::read_dir(folder)?.flatten())
}

/// Deletes one paste's folder, which holds nothing but files named by this app.
fn take_away_paste(folder: &Path) -> io::Result<()> {
    for entry in entries(folder)? {
        if is_our_export(&entry.file_name()) {
            // On a link this removes the link. A hard link leaves the picture itself alone.
            let _ = fs::remove_file(entry.path());
        }
    }
    fs::remove_dir(folder)
}

fn link_file(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)
}

fn export_name(paste: &Path, number: usize) -> PathBuf {
    paste.join(format!("{EXPORT_PREFIX}{number}{PNG_SUFFIX}"))
}

/// Puts one picture in a paste folder as `SnapKub {number}.png`. A link costs no space, and when
/// the disk will not make one the file is copied instead. `None` when neither works.
fn export_file(
    set_folder: &Path,
    paste: &Path,
    number: usize,
    id: PictureId,
    link: fn(&Path, &Path) -> io::Result<()>,
) -> Option<PathBuf> {
    // A step number is a small number. Anything else would make a name that is not ours.
    if !(1..=MAX_PICTURES).contains(&number) {
        return None;
    }
    let from = set_folder.join(format!("{}{PNG_SUFFIX}", id.get()));
    let to = export_name(paste, number);
    let made = link(&from, &to).or_else(|_| fs::copy(&from, &to).map(drop));
    if made.is_err() {
        // A half-made copy must not be pasted.
        let _ = fs::remove_file(&to);
        return None;
    }
    Some(to)
}

/// A real folder. Links and junctions say no.
fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn is_our_folder(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|n| n.len() == 32 && n.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// `p` and a counter.
fn is_our_paste_folder(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|n| n.strip_prefix(PASTE_FOLDER_PREFIX))
        .is_some_and(is_counter)
}

/// `SnapKub ` and a step number, then `.png`.
fn is_our_export(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|n| n.strip_prefix(EXPORT_PREFIX))
        .and_then(|n| n.strip_suffix(PNG_SUFFIX))
        .is_some_and(is_counter)
}

fn is_counter(text: &str) -> bool {
    (1..=MAX_DIGITS).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

fn is_our_file(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|n| n.strip_suffix(".png").or_else(|| n.strip_suffix(".new")))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn random() -> Result<u128, PortError> {
    let mut bytes = [0; 16];
    // SAFETY: the buffer is ours for the length of the call.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .step("name the set folder")?;
    Ok(u128::from_ne_bytes(bytes))
}

/// Fails if the folder is already there, so nobody can lay one out for us beforehand.
pub(crate) fn make_private(folder: &Path) -> Result<(), PortError> {
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut rights = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the text and the path end in zero and outlive the calls. Windows allocates `rights`,
    // nothing uses it after the folder is made, and it is freed once.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            OWNER_ONLY,
            SDDL_REVISION_1,
            &mut rights,
            None,
        )
        .step("protect the set folder")?;
        let wanted = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: rights.0,
            bInheritHandle: false.into(),
        };
        let made = CreateDirectoryW(PCWSTR(path.as_ptr()), Some(&wanted));
        LocalFree(Some(HLOCAL(rights.0)));
        made.step("make the set folder")
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use application::collect::MAX_SET_BYTES;
    use domain::{geometry::PxSize, picture_set::PictureSet};
    use windows::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            Security::{
                Authorization::{
                    ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
                    SE_FILE_OBJECT,
                },
                DACL_SECURITY_INFORMATION,
            },
        },
        core::PWSTR,
    };

    use super::*;

    /// A place in the temp folder that is gone when the test ends, whatever happens in it.
    struct Place(PathBuf);

    impl Place {
        fn new() -> Self {
            let place = std::env::temp_dir().join(format!("snapkub-test-{:x}", random().unwrap()));
            fs::create_dir(&place).unwrap();
            Self(place)
        }

        fn store(&self) -> SetFolder {
            SetFolder::under(self.0.join("SnapKub"))
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ids(count: usize) -> Vec<PictureId> {
        let mut set = PictureSet::new();
        (0..count)
            .map(|_| set.add(PxSize::new(1, 1)).unwrap())
            .collect()
    }

    fn make_junction(link: &Path, target: &Path) {
        let linked = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(linked.status.success());
    }

    fn rights_of(path: &Path) -> String {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut held = PSECURITY_DESCRIPTOR::default();
        let mut text = PWSTR::null();
        // SAFETY: as in `make_private`; both blocks are freed after the text is copied.
        unsafe {
            let code = GetNamedSecurityInfoW(
                PCWSTR(path.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                &mut held,
            );
            assert_eq!(code, ERROR_SUCCESS);
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                held,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                None,
            )
            .unwrap();
            let copy = text.to_string().unwrap();
            LocalFree(Some(HLOCAL(text.0.cast())));
            LocalFree(Some(HLOCAL(held.0)));
            copy
        }
    }

    #[test]
    fn a_picture_comes_back_and_a_new_one_takes_its_place() {
        let place = Place::new();
        let store = place.store();
        let id = ids(1)[0];
        assert!(store.read(id, MAX_SET_BYTES).is_err() && store.png_len(id).is_err());
        store.keep(id, b"first").unwrap();
        store.keep(id, b"second").unwrap();
        assert_eq!(store.read(id, MAX_SET_BYTES).unwrap(), b"second");
        assert_eq!(store.png_len(id).unwrap(), b"second".len());
        assert!(store.read(id, b"second".len() - 1).is_err());
        store.remove(id).unwrap();
        store.remove(id).unwrap();
        assert!(store.read(id, MAX_SET_BYTES).is_err());
    }

    #[test]
    fn nothing_stays_on_the_disk_after_a_clear_or_at_the_end() {
        let place = Place::new();
        let store = place.store();
        assert!(!store.home.exists());
        for id in ids(3) {
            store.keep(id, b"png").unwrap();
        }
        store.clear().unwrap();
        assert_eq!(fs::read_dir(&store.home).unwrap().count(), 0);
        store.keep(ids(1)[0], b"png").unwrap();
        drop(store);
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 0);
    }

    #[test]
    fn only_the_owner_is_named_on_the_folder_and_on_each_file() {
        let place = Place::new();
        let store = place.store();
        let id = ids(1)[0];
        store.keep(id, b"png").unwrap();
        let file = store.file(id).unwrap();
        assert_eq!(
            rights_of(file.parent().unwrap()),
            "D:P(A;OICI;FA;;;OW)".to_owned()
        );
        assert_eq!(rights_of(&file), "D:(A;ID;FA;;;OW)".to_owned());
    }

    #[test]
    fn a_start_sweeps_what_a_crash_left_and_touches_nothing_else() {
        let place = Place::new();
        let home = place.0.join("SnapKub");
        let left = home.join("0123456789abcdef0123456789abcdef");
        let other = home.join("notes");
        let elsewhere = place.0.join("elsewhere");
        for folder in [&left, &other, &elsewhere] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("1.png"), b"png").unwrap();
        }
        let link = home.join("ffffffffffffffffffffffffffffffff");
        make_junction(&link, &elsewhere);

        let _store = place.store();
        assert!(!left.exists());
        assert!(other.join("1.png").exists());
        assert!(elsewhere.join("1.png").exists());
    }

    fn kept(store: &SetFolder, count: usize) -> Vec<PictureId> {
        let ids = ids(count);
        for (at, id) in ids.iter().enumerate() {
            store.keep(*id, format!("png {at}").as_bytes()).unwrap();
        }
        ids
    }

    fn numbered(ids: &[PictureId]) -> Vec<(usize, PictureId)> {
        ids.iter()
            .copied()
            .enumerate()
            .map(|(at, id)| (at + 1, id))
            .collect()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_paste_of_files_holds_every_picture_in_order_under_its_step_name() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 3);
        let files = store.export(&numbered(&ids)).unwrap();
        let files: Vec<_> = files.into_iter().map(Option::unwrap).collect();
        let found: Vec<_> = files
            .iter()
            .map(|f| f.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(found, ["SnapKub 1.png", "SnapKub 2.png", "SnapKub 3.png"]);
        for (at, file) in files.iter().enumerate() {
            assert_eq!(fs::read(file).unwrap(), format!("png {at}").as_bytes());
        }
        // The pictures of the set are still where they were.
        assert_eq!(store.read(ids[1], MAX_SET_BYTES).unwrap(), b"png 1");
        // Everything is inside the private folder of the set.
        let folder = store.folder().unwrap();
        assert!(
            files
                .iter()
                .all(|f| f.parent().unwrap().parent() == Some(&folder))
        );
    }

    #[test]
    fn a_picture_that_cannot_be_made_into_a_file_leaves_a_gap_and_the_rest_come() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 3);
        store.remove(ids[1]).unwrap();
        let mut wanted = numbered(&ids);
        // Step numbers outside the set's range would make names that are not ours.
        wanted.push((0, ids[0]));
        wanted.push((MAX_PICTURES + 1, ids[0]));
        let files = store.export(&wanted).unwrap();
        assert_eq!(
            files.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, true, false, false]
        );
        assert_eq!(fs::read(files[2].as_ref().unwrap()).unwrap(), b"png 2");
    }

    #[test]
    fn nothing_to_export_or_too_much_is_refused_and_no_folder_is_left_when_all_fail() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        assert!(store.export(&[]).is_err());
        let many = vec![(1, ids[0]); MAX_PICTURES + 1];
        assert!(store.export(&many).is_err());
        store.remove(ids[0]).unwrap();
        assert_eq!(store.export(&numbered(&ids)).unwrap(), [None]);
        assert_eq!(names(&store.folder().unwrap()), Vec::<String>::new());
    }

    #[test]
    fn the_files_of_an_earlier_paste_stay_but_never_show_what_was_edited_away() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 2);
        let first = store.export(&numbered(&ids)).unwrap();
        store.keep(ids[0], b"edited").unwrap();
        let second = store.export(&numbered(&ids)).unwrap();
        let folder =
            |files: &[Option<PathBuf>]| files[0].clone().unwrap().parent().unwrap().to_owned();
        assert_ne!(folder(&first), folder(&second));
        for files in [first, second] {
            let read = |n: usize| fs::read(files[n].as_ref().unwrap()).unwrap();
            assert_eq!(read(0), b"edited");
            assert_eq!(read(1), b"png 1");
        }
    }

    #[test]
    fn a_pasted_file_that_is_being_read_does_not_stop_an_edit() {
        use std::os::windows::fs::OpenOptionsExt;

        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        let pasted = store.export(&numbered(&ids)).unwrap()[0].clone().unwrap();
        // Sharing for reading only: nobody may delete the file while it is open.
        let mut reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&pasted)
            .unwrap();
        store.keep(ids[0], b"edited").unwrap();
        let mut seen = Vec::new();
        reader.read_to_end(&mut seen).unwrap();
        assert_eq!(seen, b"png 0");
        assert_eq!(store.read(ids[0], 100).unwrap(), b"edited");
        // The program that reads it later finds the edited one.
        assert!(store.mend());
        assert_eq!(fs::read(&pasted).unwrap(), b"png 0");
        drop(reader);
        assert!(!store.mend());
        assert_eq!(fs::read(&pasted).unwrap(), b"edited");
    }

    #[test]
    fn an_old_paste_that_is_being_read_goes_as_soon_as_it_can() {
        use std::os::windows::fs::OpenOptionsExt;

        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        let pasted = store.export(&numbered(&ids)).unwrap()[0].clone().unwrap();
        let only_reading = || {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&pasted)
        };
        let reader = only_reading().unwrap();
        for _ in 0..MAX_PASTE_FOLDERS {
            store.export(&numbered(&ids)).unwrap();
        }
        assert!(pasted.exists() && store.mend());
        drop(reader);
        assert!(!store.mend());
        assert!(!pasted.parent().unwrap().exists());
    }

    #[test]
    fn only_the_latest_pastes_keep_their_folder_and_the_oldest_go_first() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        for _ in 0..MAX_PASTE_FOLDERS + 2 {
            store.export(&numbered(&ids)).unwrap();
        }
        let mut left = names(&store.folder().unwrap());
        left.retain(|n| n.starts_with('p'));
        let mut wanted: Vec<_> = (3..=MAX_PASTE_FOLDERS + 2)
            .map(|n| format!("p{n}"))
            .collect();
        wanted.sort();
        assert_eq!(left, wanted);
    }

    #[test]
    fn a_paste_folder_that_a_program_still_holds_does_not_stop_the_next_paste() {
        use std::os::windows::fs::OpenOptionsExt;

        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        let held = store.export(&numbered(&ids)).unwrap()[0].clone().unwrap();
        // Sharing for reading only: nobody may delete the file while it is open.
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&held)
            .unwrap();
        for _ in 0..MAX_PASTE_FOLDERS + 1 {
            assert!(store.export(&numbered(&ids)).is_ok());
        }
        assert!(
            held.exists(),
            "it could not be deleted, and that is all right"
        );
        drop(open);
        // Once the program lets go, the clear takes it as well.
        store.clear().unwrap();
        assert!(!held.exists());
        drop(store);
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 0);
    }

    #[test]
    fn the_latest_pastes_outlive_their_set_and_everything_else_goes_with_it() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 2);
        let paste = |ids: &[PictureId]| store.export(&numbered(ids)).unwrap()[0].clone().unwrap();
        let (old, first, second) = (paste(&ids), paste(&ids), paste(&ids));
        store.clear().unwrap();
        // The program that pasted can go on reading, though the pictures of the set are gone.
        assert!(!old.exists());
        for file in [&first, &second] {
            assert_eq!(fs::read(file).unwrap(), b"png 0");
        }
        assert!(store.read(ids[0], MAX_SET_BYTES).is_err());
        assert_eq!(names(&store.folder().unwrap()), ["p2", "p3"]);

        // A set that is never pasted changes nothing. Newer pastes take the place of older ones.
        kept(&store, 1);
        store.clear().unwrap();
        assert_eq!(names(&store.folder().unwrap()), ["p2", "p3"]);
        let third = paste(&kept(&store, 1));
        store.clear().unwrap();
        assert!(!first.exists() && second.exists() && third.exists());

        // However many sets there are, no more than the limit stays.
        for _ in 0..MAX_PASTE_FOLDERS {
            paste(&kept(&store, 1));
        }
        assert!(!second.exists() && !third.exists());
        let left = names(&store.folder().unwrap());
        let pastes = left.iter().filter(|n| n.starts_with('p')).count();
        assert_eq!(pastes, MAX_PASTE_FOLDERS);
        drop(store);
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 0);
    }

    #[test]
    fn neither_a_clear_nor_the_end_follows_a_link_that_was_laid_out_like_a_paste() {
        let place = Place::new();
        let elsewhere = place.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let strangers = elsewhere.join("SnapKub 1.png");
        fs::write(&strangers, b"mine").unwrap();
        let store = place.store();
        let ids = kept(&store, 1);
        let pasted = store.export(&numbered(&ids)).unwrap()[0].clone().unwrap();
        let folder = store.folder().unwrap();
        make_junction(&folder.join("p99"), &elsewhere);
        // One that took the place of a paste we know of.
        fs::remove_dir_all(pasted.parent().unwrap()).unwrap();
        make_junction(pasted.parent().unwrap(), &elsewhere);

        assert!(store.clear().is_err());
        assert!(store.read(ids[0], MAX_SET_BYTES).is_err());
        assert!(strangers.exists());
        drop(store);
        assert!(strangers.exists());
    }

    #[test]
    fn a_file_is_copied_when_it_cannot_be_linked() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        let set_folder = store.folder().unwrap();
        let paste = set_folder.join("p1");
        fs::create_dir(&paste).unwrap();
        let refuse = |_: &Path, _: &Path| Err(io::ErrorKind::Unsupported.into());
        let copy = export_file(&set_folder, &paste, 1, ids[0], refuse).unwrap();
        assert_eq!(fs::read(copy).unwrap(), b"png 0");
        // Copying fails as well when the picture is gone, and then nothing is left in the folder.
        store.remove(ids[0]).unwrap();
        assert_eq!(export_file(&set_folder, &paste, 2, ids[0], refuse), None);
        assert_eq!(names(&paste), ["SnapKub 1.png"]);
    }

    #[test]
    fn exported_files_carry_only_the_owner_rights_like_the_pictures() {
        let place = Place::new();
        let store = place.store();
        let ids = kept(&store, 1);
        let file = store.export(&numbered(&ids)).unwrap()[0].clone().unwrap();
        assert_eq!(rights_of(&file), "D:(A;ID;FA;;;OW)".to_owned());
        assert_eq!(
            rights_of(file.parent().unwrap()),
            "D:(A;OICIID;FA;;;OW)".to_owned()
        );
    }

    #[test]
    fn a_start_sweeps_old_paste_folders_and_neither_follows_a_link_nor_removes_strangers() {
        let place = Place::new();
        let home = place.0.join("SnapKub");
        let left = home.join("0123456789abcdef0123456789abcdef");
        let elsewhere = place.0.join("elsewhere");
        for folder in [&left.join("p1"), &left.join("p3"), &elsewhere] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(left.join("p1").join("SnapKub 1.png"), b"png").unwrap();
        fs::write(left.join("p1").join("SnapKub 2.png"), b"png").unwrap();
        fs::write(left.join("p3").join("notes.txt"), b"mine").unwrap();
        fs::write(elsewhere.join("SnapKub 1.png"), b"png").unwrap();
        make_junction(&left.join("p2"), &elsewhere);

        let _store = place.store();
        assert!(!left.join("p1").exists());
        assert!(left.join("p3").join("notes.txt").exists());
        assert!(elsewhere.join("SnapKub 1.png").exists());
    }
}

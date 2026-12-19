//! The pictures of the current set: PNG files in a folder of their own under the temp folder. Only
//! the person signed in can open it, and it goes away with the app. What a crash leaves behind is
//! swept up at the next start.

use std::{
    cell::RefCell,
    ffi::OsStr,
    fs, io,
    io::Read,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use application::{
    collect::MAX_SET_BYTES,
    ports::{PortError, SetStore},
};
use domain::picture_set::PictureId;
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

use crate::error::Step;

/// Nothing is inherited from the temp folder. Whoever owns a file may do anything with it, and
/// nobody else is named. The same holds for every file made inside.
const OWNER_ONLY: PCWSTR = w!("D:P(A;OICI;FA;;;OW)");

pub struct SetFolder {
    home: PathBuf,
    /// Made when the first picture arrives, so most runs never touch the disk.
    folder: RefCell<Option<PathBuf>>,
}

impl SetFolder {
    pub fn in_temp() -> Self {
        Self::under(std::env::temp_dir().join("SnapKub"))
    }

    /// Sweeps `home` first, so this must wait until no other copy of the app is running.
    fn under(home: PathBuf) -> Self {
        sweep(&home);
        Self {
            home,
            folder: RefCell::default(),
        }
    }

    fn folder(&self) -> Result<PathBuf, PortError> {
        if let Some(folder) = self.folder.borrow().as_ref().filter(|f| is_folder(f)) {
            return Ok(folder.clone());
        }
        told("make the set folder", fs::create_dir_all(&self.home))?;
        let folder = self.home.join(format!("{:032x}", random()?));
        make_private(&folder)?;
        *self.folder.borrow_mut() = Some(folder.clone());
        Ok(folder)
    }

    fn file(&self, id: PictureId) -> Option<PathBuf> {
        let folder = self.folder.borrow();
        Some(folder.as_ref()?.join(format!("{}.png", id.get())))
    }
}

impl SetStore for SetFolder {
    fn keep(&self, id: PictureId, png: &[u8]) -> Result<(), PortError> {
        let file = self.folder()?.join(format!("{}.png", id.get()));
        let next = file.with_extension("new");
        let written = fs::write(&next, png).and_then(|()| fs::rename(&next, &file));
        if written.is_err() {
            let _ = fs::remove_file(&next);
        }
        told("keep a picture", written)
    }

    fn read(&self, id: PictureId) -> Result<Vec<u8>, PortError> {
        let file = self.file(id).ok_or(PortError::BadPicture)?;
        let mut png = Vec::new();
        let most = MAX_SET_BYTES as u64 + 1;
        told(
            "read a picture",
            fs::File::open(file).and_then(|f| f.take(most).read_to_end(&mut png)),
        )?;
        if png.len() > MAX_SET_BYTES {
            return Err(PortError::BadPicture);
        }
        Ok(png)
    }

    fn remove(&self, id: PictureId) -> Result<(), PortError> {
        match self.file(id).map(fs::remove_file) {
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => told("remove a picture", Err(e)),
            _ => Ok(()),
        }
    }

    fn clear(&self) -> Result<(), PortError> {
        match self.folder.take() {
            Some(folder) => told("clear the set", take_away(&folder)),
            None => Ok(()),
        }
    }
}

impl Drop for SetFolder {
    fn drop(&mut self) {
        let _ = self.clear();
        // Stays if something that is not ours is in there.
        let _ = fs::remove_dir(&self.home);
    }
}

/// Takes away what earlier runs left. Nothing but folders and files named the way this app names
/// them is touched, and a link is never followed to where it points.
fn sweep(home: &Path) {
    if !is_folder(home) {
        return;
    }
    for entry in fs::read_dir(home).into_iter().flatten().flatten() {
        let path = entry.path();
        if is_our_folder(&entry.file_name()) && is_folder(&path) {
            let _ = take_away(&path);
        }
    }
}

fn take_away(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)?.flatten() {
        if is_our_file(&entry.file_name()) {
            // On a link this removes the link.
            let _ = fs::remove_file(entry.path());
        }
    }
    fs::remove_dir(folder)
}

/// A real folder. Links and junctions say no.
fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn is_our_folder(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|n| n.len() == 32 && n.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn is_our_file(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|n| n.strip_suffix(".png").or_else(|| n.strip_suffix(".new")))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn random() -> Result<u128, PortError> {
    let mut bytes = [0; 16];
    // SAFETY: the buffer is ours for the length of the call.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .step("name the set folder")?;
    Ok(u128::from_ne_bytes(bytes))
}

/// Fails if the folder is already there, so nobody can lay one out for us beforehand.
fn make_private(folder: &Path) -> Result<(), PortError> {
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

fn told<T>(what: &'static str, result: io::Result<T>) -> Result<T, PortError> {
    // The error's own text may name the file, so only its number goes on.
    result.map_err(|e| PortError::System {
        what,
        code: e.raw_os_error().unwrap_or(-1),
    })
}

#[cfg(test)]
mod tests {
    use std::process::Command;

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
        assert!(store.read(id).is_err());
        store.keep(id, b"first").unwrap();
        store.keep(id, b"second").unwrap();
        assert_eq!(store.read(id).unwrap(), b"second");
        store.remove(id).unwrap();
        store.remove(id).unwrap();
        assert!(store.read(id).is_err());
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
        let linked = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([&link, &elsewhere])
            .output()
            .unwrap();
        assert!(linked.status.success());

        let _store = place.store();
        assert!(!left.exists());
        assert!(other.join("1.png").exists());
        assert!(elsewhere.join("1.png").exists());
    }
}

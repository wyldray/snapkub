//! Starting with Windows. The registry is the only place this is kept, so it can never disagree
//! with a copy of ours.

use std::path::{Path, PathBuf};

use application::ports::{Autostart, PortError};
use windows::Win32::System::Registry::RRF_RT_REG_BINARY;

use crate::{
    error::from_io,
    registry::{self, LONGEST_COMMAND, Root, Stored},
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "SnapKub";
/// Where Windows keeps what people switched off in Task Manager or in its own settings.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Starting with Windows, for one program file.
#[derive(Clone)]
pub struct RunKey {
    program: PathBuf,
    run: String,
    approved: String,
}

/// What the two values were, to put them back if something later fails.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    run: Option<Stored>,
    approved: Option<Stored>,
}

impl RunKey {
    /// For `program`, in the places where Windows looks.
    pub fn of(program: PathBuf) -> Self {
        Self::at(program, RUN.to_owned(), APPROVED.to_owned())
    }

    /// For the file that is running now.
    pub fn of_this_program() -> Result<Self, PortError> {
        let program = std::env::current_exe().map_err(|e| from_io("find our own file", &e))?;
        Ok(Self::of(program))
    }

    /// The same with other keys than Windows' own, so that a test never touches the real ones.
    pub(crate) fn at(program: PathBuf, run: String, approved: String) -> Self {
        Self {
            program,
            run,
            approved,
        }
    }

    /// People switched it off outside the app. Windows marks that with an odd first byte.
    fn is_held_back(&self) -> bool {
        registry::read(Root::Person, &self.approved, NAME, RRF_RT_REG_BINARY, 64)
            .and_then(|v| v.data.first().copied())
            .is_some_and(|state| state & 1 == 1)
    }

    /// What Windows will start is this very file, not one from an older place.
    pub(crate) fn starts_us(&self) -> bool {
        let stored = registry::read_text(&self.run, NAME, LONGEST_COMMAND);
        let ours = registry::command_line(&self.program, None)
            .ok()
            .and_then(|line| String::from_utf16(line.strip_suffix(&[0])?).ok());
        match (stored, ours) {
            (Some(stored), Some(ours)) => stored.eq_ignore_ascii_case(&ours),
            _ => false,
        }
    }

    /// Windows will start the app from some place, such as an older one that was never installed.
    pub(crate) fn starts_a_copy(&self) -> bool {
        let stored = registry::read_text(&self.run, NAME, LONGEST_COMMAND);
        let names_us = stored.is_some_and(|stored| {
            let path = Path::new(stored.trim().trim_matches('"'));
            match (path.file_name(), self.program.file_name()) {
                (Some(there), Some(ours)) => there.eq_ignore_ascii_case(ours),
                _ => false,
            }
        });
        names_us && !self.is_held_back()
    }

    /// Takes our value away when it starts this file, and what people switched off along with it.
    /// A value that starts another program stays.
    pub(crate) fn remove_if_ours(&self) -> Result<(), PortError> {
        if self.starts_us() {
            registry::remove_value(&self.run, NAME)?;
        }
        if registry::read_any(&self.run, NAME, LONGEST_COMMAND * 2).is_none() {
            registry::remove_value(&self.approved, NAME)?;
        }
        Ok(())
    }

    pub(crate) fn keep(&self) -> Kept {
        Kept {
            run: registry::read_any(&self.run, NAME, LONGEST_COMMAND * 2),
            approved: registry::read_any(&self.approved, NAME, 64),
        }
    }

    /// As it was when `keep` was called. Goes on after a failure, because it is the last resort.
    pub(crate) fn put_back(&self, kept: &Kept) {
        for (subkey, value) in [(&self.run, &kept.run), (&self.approved, &kept.approved)] {
            let _ = match value {
                Some(stored) => registry::write(subkey, NAME, stored.kind, &stored.data),
                None => registry::remove_value(subkey, NAME),
            };
        }
    }
}

impl Autostart for RunKey {
    fn is_on(&self) -> bool {
        self.starts_us() && !self.is_held_back()
    }

    fn set(&self, on: bool) -> Result<(), PortError> {
        let done = if on {
            registry::command_line(&self.program, None).and_then(|command| {
                if self.is_held_back() {
                    // People now ask for it here, so the older "no" is out of date.
                    let _ = registry::remove_value(&self.approved, NAME);
                }
                registry::write_text(&self.run, NAME, &command)
            })
        } else {
            registry::remove_value(&self.run, NAME)
        };
        done.map_err(|e| match e {
            PortError::System { code, .. } => PortError::System {
                what: "change start with Windows",
                code,
            },
            other => other,
        })
    }
}

#[cfg(test)]
mod tests {
    use windows::{
        Win32::System::Registry::{HKEY_CURRENT_USER, REG_BINARY, RegDeleteTreeW},
        core::PCWSTR,
    };

    use super::*;
    use crate::set_store::random;

    /// Keys of a test's own, below `HKEY_CURRENT_USER`, that are gone when the test ends. The
    /// real keys of Windows are never touched.
    struct Keys(String);

    impl Keys {
        fn new() -> Self {
            Self(format!(r"Software\SnapKub-Test-{:032x}", random().unwrap()))
        }

        fn for_program(&self, program: &str) -> RunKey {
            RunKey::at(
                PathBuf::from(program),
                format!(r"{}\Run", self.0),
                format!(r"{}\Approved", self.0),
            )
        }
    }

    impl Drop for Keys {
        fn drop(&mut self) {
            let key: Vec<u16> = self.0.encode_utf16().chain([0]).collect();
            // SAFETY: the text ends in zero, and the key is one that this test made.
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
            }
        }
    }

    const PROGRAM: &str = r"C:\Program Files\Some Place\SnapKub.exe";

    fn value(key: &RunKey) -> Option<String> {
        registry::read_text(&key.run, NAME, 600)
    }

    #[test]
    fn the_value_is_the_quoted_path_and_it_is_on_until_it_is_taken_away() {
        let keys = Keys::new();
        let key = keys.for_program(PROGRAM);
        assert!(!key.is_on());
        key.set(true).unwrap();
        assert_eq!(value(&key), Some(format!("\"{PROGRAM}\"")));
        assert!(key.is_on());
        key.set(false).unwrap();
        assert_eq!(value(&key), None);
        assert!(!key.is_on());
        // Nothing to take away is no error.
        key.set(false).unwrap();
    }

    #[test]
    fn a_value_that_starts_another_file_is_not_ours_and_stays() {
        let keys = Keys::new();
        let key = keys.for_program(PROGRAM);
        keys.for_program(r"C:\Older\SnapKub.exe").set(true).unwrap();
        assert!(!key.is_on());
        key.remove_if_ours().unwrap();
        assert_eq!(value(&key).as_deref(), Some(r#""C:\Older\SnapKub.exe""#));
        // Windows' paths do not care about capitals.
        keys.for_program(&PROGRAM.to_uppercase()).set(true).unwrap();
        assert!(key.is_on());
        key.remove_if_ours().unwrap();
        assert_eq!(value(&key), None);
    }

    #[test]
    fn an_older_copy_counts_until_people_switch_it_off() {
        let keys = Keys::new();
        let key = keys.for_program(PROGRAM);
        assert!(!key.starts_a_copy());
        let older = keys.for_program(r"C:\Older\snapkub.exe");
        older.set(true).unwrap();
        assert!(key.starts_a_copy() && !key.is_on());
        registry::write(&key.approved, NAME, REG_BINARY, &[3, 0]).unwrap();
        assert!(!key.starts_a_copy());
        keys.for_program(r"C:\Older\Other.exe").set(true).unwrap();
        assert!(!key.starts_a_copy());
    }

    #[test]
    fn what_people_switched_off_in_windows_counts_until_they_ask_for_it_here() {
        let keys = Keys::new();
        let key = keys.for_program(PROGRAM);
        key.set(true).unwrap();
        registry::write(&key.approved, NAME, REG_BINARY, &[3, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        assert!(!key.is_on());
        key.set(true).unwrap();
        assert!(key.is_on());
        assert_eq!(registry::read_any(&key.approved, NAME, 64), None);
        // A leftover goes with the value that it belonged to.
        registry::write(&key.approved, NAME, REG_BINARY, &[3, 0]).unwrap();
        key.remove_if_ours().unwrap();
        assert_eq!(registry::read_any(&key.approved, NAME, 64), None);
    }

    #[test]
    fn what_was_there_comes_back_whatever_kind_it_was() {
        let keys = Keys::new();
        let key = keys.for_program(PROGRAM);
        registry::write(&key.run, NAME, REG_BINARY, &[1, 2, 3]).unwrap();
        let kept = key.keep();
        key.set(true).unwrap();
        key.put_back(&kept);
        assert_eq!(key.keep(), kept);
        registry::remove_value(&key.run, NAME).unwrap();
        let none = key.keep();
        key.set(true).unwrap();
        key.put_back(&none);
        assert_eq!(value(&key), None);
    }

    #[test]
    fn a_path_that_cannot_be_quoted_or_is_too_long_is_refused() {
        let keys = Keys::new();
        for program in [
            "C:\\a\"b.exe".to_owned(),
            format!(r"C:\{}", "a".repeat(40_000)),
        ] {
            let key = keys.for_program(&program);
            assert!(key.set(true).is_err());
            assert!(!key.is_on());
        }
    }

    #[test]
    fn this_program_is_the_file_that_runs() {
        let key = RunKey::of_this_program().unwrap();
        assert_eq!(key.program, std::env::current_exe().unwrap());
        assert_eq!(key.run, RUN);
        assert_eq!(key.approved, APPROVED);
    }
}

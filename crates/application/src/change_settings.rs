//! Changing a setting takes effect first and is remembered second, so what is stored always works.

use domain::{hotkey::Hotkey, settings::Settings};

use crate::ports::{HotkeyRegistrar, SettingsStore};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyChange {
    Done,
    /// Works until the app closes, but could not be written down.
    NotStored,
    /// Another program holds it. Says whether the old key still works.
    Taken {
        old_works: bool,
    },
}

impl KeyChange {
    /// Some key starts a capture now.
    pub fn key_works(self) -> bool {
        !matches!(self, Self::Taken { old_works: false })
    }
}

/// Switches the capture key. If the new one is taken, the old one keeps working.
pub fn change_hotkey(
    settings: &mut Settings,
    hotkey: Hotkey,
    keys: &dyn HotkeyRegistrar,
    store: &dyn SettingsStore,
) -> KeyChange {
    if keys.register(hotkey).is_err() {
        return KeyChange::Taken {
            old_works: hotkey != settings.hotkey && keys.register(settings.hotkey).is_ok(),
        };
    }
    settings.hotkey = hotkey;
    match store.save(settings) {
        Ok(()) => KeyChange::Done,
        Err(_) => KeyChange::NotStored,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::ports::PortError;

    struct Fake {
        taken: Hotkey,
        active: RefCell<Option<Hotkey>>,
        saved: RefCell<Option<Settings>>,
    }

    impl HotkeyRegistrar for Fake {
        fn register(&self, h: Hotkey) -> Result<(), PortError> {
            let ok = h != self.taken;
            *self.active.borrow_mut() = ok.then_some(h);
            ok.then_some(()).ok_or(PortError::System {
                what: "register",
                code: 1409,
            })
        }
    }

    impl SettingsStore for Fake {
        fn load(&self) -> Settings {
            Settings::default()
        }

        fn save(&self, s: &Settings) -> Result<(), PortError> {
            *self.saved.borrow_mut() = Some(s.clone());
            Ok(())
        }
    }

    #[test]
    fn a_taken_key_leaves_the_old_one_working_and_stored() {
        let (f12, f9): (Hotkey, Hotkey) = ("F12".parse().unwrap(), "F9".parse().unwrap());
        let fake = Fake {
            taken: f12,
            active: RefCell::new(None),
            saved: RefCell::new(None),
        };
        let mut s = Settings::default();
        assert_eq!(
            change_hotkey(&mut s, f12, &fake, &fake),
            KeyChange::Taken { old_works: true }
        );
        assert_eq!(*fake.active.borrow(), Some(Hotkey::PRINT_SCREEN));
        assert_eq!(s.hotkey, Hotkey::PRINT_SCREEN);
        assert_eq!(*fake.saved.borrow(), None);
        assert_eq!(change_hotkey(&mut s, f9, &fake, &fake), KeyChange::Done);
        assert_eq!(fake.saved.borrow().as_ref().map(|s| s.hotkey), Some(f9));
    }

    #[test]
    fn choosing_a_taken_key_again_does_not_make_it_work() {
        let fake = Fake {
            taken: Hotkey::PRINT_SCREEN,
            active: RefCell::new(None),
            saved: RefCell::new(None),
        };
        let mut s = Settings::default();
        let change = change_hotkey(&mut s, Hotkey::PRINT_SCREEN, &fake, &fake);
        assert_eq!(change, KeyChange::Taken { old_works: false });
        assert!(!change.key_works());
    }
}

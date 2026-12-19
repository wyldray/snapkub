//! Changing a setting takes effect first and is remembered second, so what is stored always works.

use domain::{hotkey::Hotkey, settings::Settings};

use crate::ports::{HotkeyRegistrar, PortError, SettingsStore};

/// Switches the capture key. If the new one is taken, the old one keeps working.
pub fn change_hotkey(
    settings: &mut Settings,
    hotkey: Hotkey,
    keys: &dyn HotkeyRegistrar,
    store: &dyn SettingsStore,
) -> Result<(), PortError> {
    if let Err(taken) = keys.register(hotkey) {
        keys.register(settings.hotkey)?;
        return Err(taken);
    }
    settings.hotkey = hotkey;
    store.save(settings)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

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
            *self.saved.borrow_mut() = Some(*s);
            Ok(())
        }
    }

    #[test]
    fn a_taken_key_leaves_the_old_one_working_and_stored() {
        let (f12, ctrl_s): (Hotkey, Hotkey) = ("F12".parse().unwrap(), "Ctrl + S".parse().unwrap());
        let fake = Fake {
            taken: f12,
            active: RefCell::new(None),
            saved: RefCell::new(None),
        };
        let mut s = Settings::default();
        assert!(change_hotkey(&mut s, f12, &fake, &fake).is_err());
        assert_eq!(*fake.active.borrow(), Some(Hotkey::PRINT_SCREEN));
        assert_eq!(
            (s.hotkey, *fake.saved.borrow()),
            (Hotkey::PRINT_SCREEN, None)
        );
        change_hotkey(&mut s, ctrl_s, &fake, &fake).unwrap();
        assert_eq!(fake.saved.borrow().unwrap().hotkey, ctrl_s);
    }
}

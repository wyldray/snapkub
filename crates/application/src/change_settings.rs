//! Changing a setting takes effect first and is remembered second, so what is stored always works.

use domain::{hotkey::Hotkey, settings::Settings};

use crate::ports::{HotkeyRegistrar, PortError, SettingsStore, SnippingToolSwitch};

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

/// Tells Windows to let go of Print Screen. It does so a moment later.
pub fn take_print_screen(
    settings: &mut Settings,
    snipping_tool: &dyn SnippingToolSwitch,
    store: &dyn SettingsStore,
) -> Result<(), PortError> {
    if snipping_tool.is_on() {
        snipping_tool.set(false)?;
        settings.took_print_screen = true;
        // If the disk refuses, the key still comes. Only the way back is forgotten.
        let _ = store.save(settings);
    }
    Ok(())
}

/// Print Screen must not be left without a use. Call this when the capture key may have become
/// another one, and when waiting for Print Screen was in vain.
pub fn leave_unused_print_screen(
    settings: &mut Settings,
    snipping_tool: &dyn SnippingToolSwitch,
    store: &dyn SettingsStore,
) {
    if settings.took_print_screen && settings.hotkey != Hotkey::PRINT_SCREEN {
        give_print_screen_back(settings, snipping_tool);
        // If the disk refuses, the next start gives the key back once more.
        let _ = store.save(settings);
    }
}

/// Print Screen opens Snipping Tool again, if it was the app that stopped that.
pub fn give_print_screen_back(settings: &mut Settings, snipping_tool: &dyn SnippingToolSwitch) {
    if settings.took_print_screen && snipping_tool.set(true).is_ok() {
        settings.took_print_screen = false;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    struct Fake {
        taken: Hotkey,
        active: RefCell<Option<Hotkey>>,
        saved: RefCell<Option<Settings>>,
        snipping_tool: Cell<bool>,
    }

    impl Fake {
        fn where_others_hold(taken: Hotkey) -> Self {
            Self {
                taken,
                active: RefCell::new(None),
                saved: RefCell::new(None),
                snipping_tool: Cell::new(true),
            }
        }
    }

    impl SnippingToolSwitch for Fake {
        fn is_on(&self) -> bool {
            self.snipping_tool.get()
        }

        fn set(&self, on: bool) -> Result<(), PortError> {
            self.snipping_tool.set(on);
            Ok(())
        }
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
        let fake = Fake::where_others_hold(f12);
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
        let fake = Fake::where_others_hold(Hotkey::PRINT_SCREEN);
        let mut s = Settings::default();
        let change = change_hotkey(&mut s, Hotkey::PRINT_SCREEN, &fake, &fake);
        assert_eq!(change, KeyChange::Taken { old_works: false });
        assert!(!change.key_works());
    }

    #[test]
    fn print_screen_goes_back_to_windows_only_when_it_came_from_there() {
        let f9: Hotkey = "F9".parse().unwrap();
        let fake = Fake::where_others_hold("F12".parse().unwrap());
        let mut s = Settings::default();
        take_print_screen(&mut s, &fake, &fake).unwrap();
        assert!(!fake.is_on() && s.took_print_screen);
        assert!(fake.saved.borrow().as_ref().unwrap().took_print_screen);

        // It stays here while it is the capture key.
        leave_unused_print_screen(&mut s, &fake, &fake);
        assert!(!fake.is_on() && s.took_print_screen);
        change_hotkey(&mut s, f9, &fake, &fake);
        leave_unused_print_screen(&mut s, &fake, &fake);
        assert!(fake.is_on() && !s.took_print_screen);
        assert!(!fake.saved.borrow().as_ref().unwrap().took_print_screen);

        // People switched it off themselves.
        fake.set(false).unwrap();
        take_print_screen(&mut s, &fake, &fake).unwrap();
        leave_unused_print_screen(&mut s, &fake, &fake);
        assert!(!fake.is_on());
    }

    #[test]
    fn print_screen_that_never_came_opens_snipping_tool_again() {
        let fake = Fake::where_others_hold(Hotkey::PRINT_SCREEN);
        let mut s = Settings {
            hotkey: "F9".parse().unwrap(),
            ..Settings::default()
        };
        take_print_screen(&mut s, &fake, &fake).unwrap();
        let change = change_hotkey(&mut s, Hotkey::PRINT_SCREEN, &fake, &fake);
        assert_eq!(change, KeyChange::Taken { old_works: true });
        leave_unused_print_screen(&mut s, &fake, &fake);
        assert!(fake.is_on() && !s.took_print_screen);
        assert!(!fake.saved.borrow().as_ref().unwrap().took_print_screen);
    }
}

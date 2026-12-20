//! The switch in Windows that opens Snipping Tool with the Print Screen key. People find it in the
//! settings of the keyboard. Windows looks at it all the time, so a change holds at once.

use application::ports::{PortError, SnippingToolSwitch};
use windows::Win32::System::Registry::RRF_RT_REG_DWORD;

use crate::registry;

const KEYBOARD: &str = r"Control Panel\Keyboard";
const NAME: &str = "PrintScreenKeyForSnippingEnabled";

pub struct PrintScreenSwitch {
    keyboard: String,
}

impl PrintScreenSwitch {
    pub fn of_windows() -> Self {
        Self {
            keyboard: KEYBOARD.to_owned(),
        }
    }
}

impl SnippingToolSwitch for PrintScreenSwitch {
    /// Windows writes the value only when people move the switch, and until then it is on.
    fn is_on(&self) -> bool {
        registry::read(&self.keyboard, NAME, RRF_RT_REG_DWORD, 4).is_none_or(|v| v.data != [0; 4])
    }

    fn set(&self, on: bool) -> Result<(), PortError> {
        registry::write_number(&self.keyboard, NAME, on.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{registry::remove_key, set_store::random};

    #[test]
    fn the_switch_is_on_until_it_is_moved() {
        // Never the real one.
        let switch = PrintScreenSwitch {
            keyboard: format!(r"Software\SnapKub-Test-{:032x}", random().unwrap()),
        };
        assert!(switch.is_on());
        switch.set(false).unwrap();
        assert!(!switch.is_on());
        switch.set(true).unwrap();
        assert!(switch.is_on());
        remove_key(&switch.keyboard).unwrap();
    }
}

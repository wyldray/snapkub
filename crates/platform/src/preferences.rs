//! What the person has chosen in Windows itself.

use std::{mem::size_of, time::Duration};

use windows::{
    Win32::{
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Input::KeyboardAndMouse::GetDoubleClickTime,
            WindowsAndMessaging::{
                SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_ACTION,
                SystemParametersInfoW,
            },
        },
    },
    core::{BOOL, PCWSTR, w},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub dark: bool,
    /// Animations are switched off in Windows.
    pub calm: bool,
    pub high_contrast: bool,
}

impl Preferences {
    pub fn read() -> Self {
        let mut animations = BOOL(1);
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        ask(SPI_GETCLIENTAREAANIMATION, 0, &mut animations);
        let size = contrast.cbSize;
        ask(SPI_GETHIGHCONTRAST, size, &mut contrast);
        Self {
            dark: dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("AppsUseLightTheme"),
            ) == Some(0),
            calm: !animations.as_bool(),
            high_contrast: contrast.dwFlags.contains(HCF_HIGHCONTRASTON),
        }
    }
}

/// Whether Windows keeps the Print Screen key for Snipping Tool. Missing means it does.
pub fn print_screen_opens_snipping_tool() -> bool {
    dword(
        w!(r"Control Panel\Keyboard"),
        w!("PrintScreenKeyForSnippingEnabled"),
    ) != Some(0)
}

/// The second press of a double click comes within this time.
pub fn double_click_time() -> Duration {
    // SAFETY: takes no arguments.
    Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
}

/// Fills `value`, or leaves it as it was when Windows has no answer.
fn ask<T>(what: SYSTEM_PARAMETERS_INFO_ACTION, size: u32, value: &mut T) {
    // SAFETY: each caller pairs the question with the type Windows documents for it.
    unsafe {
        let _ = SystemParametersInfoW(
            what,
            size,
            Some(std::ptr::from_mut(value).cast()),
            Default::default(),
        );
    }
}

fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: the flag makes Windows refuse anything but a DWORD, which is what `value` holds.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

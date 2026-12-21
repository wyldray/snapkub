//! What the person has chosen in Windows itself.

use std::{mem::size_of, time::Duration};

use domain::geometry::PxSize;
use windows::{
    Win32::{
        Graphics::Gdi::{COLOR_WINDOW, GetSysColor},
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            HiDpi::GetSystemMetricsForDpi,
            Input::KeyboardAndMouse::GetDoubleClickTime,
            WindowsAndMessaging::{
                SM_CXDOUBLECLK, SM_CYDOUBLECLK, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
                SYSTEM_PARAMETERS_INFO_ACTION, SystemParametersInfoW,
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
        let high_contrast = contrast.dwFlags.contains(HCF_HIGHCONTRASTON);
        Self {
            // The contrast themes come with colours of their own and leave the other switch alone.
            dark: if high_contrast {
                windows_are_dark()
            } else {
                dword(
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                    w!("AppsUseLightTheme"),
                ) == Some(0)
            },
            calm: !animations.as_bool(),
            high_contrast,
        }
    }
}

fn windows_are_dark() -> bool {
    // SAFETY: takes a number and gives one back.
    let colour = unsafe { GetSysColor(COLOR_WINDOW) };
    is_dark(colour)
}

/// `colour` is as Windows writes it: red in the lowest byte, blue in the third.
fn is_dark(colour: u32) -> bool {
    let [red, green, blue, _] = colour.to_le_bytes().map(u32::from);
    299 * red + 587 * green + 114 * blue < 1000 * 128
}

/// The second press of a double click comes within this time.
pub fn double_click_time() -> Duration {
    // SAFETY: takes no arguments.
    Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
}

/// The second press of a double click comes within a box this large around the first, on a screen
/// with `dpi`.
pub fn double_click_box(dpi: u32) -> PxSize {
    // SAFETY: takes plain numbers.
    let side = |which| unsafe { GetSystemMetricsForDpi(which, dpi) };
    PxSize::new(side(SM_CXDOUBLECLK), side(SM_CYDOUBLECLK))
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

/// Narrator does not tell programs that it runs, as other screen readers do. It only writes it down
/// here, and it may have been stopped without taking it back.
pub fn narrator_may_run() -> bool {
    let state = dword(
        w!(r"Software\Microsoft\Narrator\NoRoam"),
        w!("RunningState"),
    );
    state.is_some_and(|state| state != 0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contrast_themes_of_windows_are_told_apart() {
        // Aquatic, Dusk and Night sky have dark windows, and Desert has light ones.
        for (colour, dark) in [
            (0x20_20_20, true),
            (0x36_32_2D, true),
            (0, true),
            (0xEF_FA_FF, false),
        ] {
            assert_eq!(is_dark(colour), dark, "{colour:06x}");
        }
    }
}

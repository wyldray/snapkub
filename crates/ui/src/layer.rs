//! A window that is nothing but one see-through bitmap, shown at any place, size and opacity.

use std::rc::Rc;

use application::ports::PortError;
use domain::geometry::{PxPoint, PxRect, PxSize};
use platform::{
    dib::Dib,
    focus,
    window::{Handler, Window},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION},
        UI::WindowsAndMessaging::{
            GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST,
            IsIconic, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowDisplayAffinity,
            SetWindowPos, ShowWindow, ULW_ALPHA, UPDATELAYEREDWINDOWINFO,
            UpdateLayeredWindowIndirect, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE, WS_EX_APPWINDOW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_MINIMIZEBOX, WS_POPUP,
        },
    },
    core::w,
};

use crate::surface::stretch;

#[derive(Clone, Copy, Debug, Default)]
pub struct Nature {
    /// Always above other windows.
    pub on_top: bool,
    /// Never takes the keyboard, not even when people click it.
    pub quiet: bool,
    /// Clicks go to whatever is behind.
    pub ghost: bool,
    /// Can be found in the taskbar and with Alt+Tab.
    pub listed: bool,
}

pub struct Layer {
    window: Window,
}

impl Layer {
    /// Nothing is seen before the first `show`. A layer always lies right above its `owner`, and
    /// has to be dropped before it.
    pub fn new(
        place: PxRect,
        nature: Nature,
        owner: Option<&Layer>,
        handler: Rc<dyn Handler>,
    ) -> Result<Self, PortError> {
        let style = [
            (true, WS_EX_LAYERED),
            (nature.listed, WS_EX_APPWINDOW),
            (!nature.listed, WS_EX_TOOLWINDOW),
            (nature.on_top, WS_EX_TOPMOST),
            (nature.quiet || nature.ghost, WS_EX_NOACTIVATE),
            (nature.ghost, WS_EX_TRANSPARENT),
        ]
        .into_iter()
        .filter(|(wanted, _)| *wanted)
        .fold(WINDOW_EX_STYLE(0), |all, (_, one)| all | one);
        // Windows in the taskbar go away and come back with a click on their button there.
        let frame = if nature.listed {
            WS_POPUP | WS_MINIMIZEBOX
        } else {
            WS_POPUP
        };
        // What is only there to be seen or to be passed through has no name, or a screen reader
        // reads it out as another window of the app.
        let title = if nature.ghost { w!("") } else { w!("SnapKub") };
        let window = Window::new(
            title,
            style,
            frame,
            place,
            owner.map(Layer::handle),
            handler,
        )?;
        // SAFETY: the window is ours. Being left out of captures is a nicety: if Windows refuses,
        // the window still works.
        unsafe {
            let _ = SetWindowDisplayAffinity(window.handle(), WDA_EXCLUDEFROMCAPTURE);
        }
        Ok(Self { window })
    }

    pub fn handle(&self) -> HWND {
        self.window.handle()
    }

    /// Makes the window visible without taking the keyboard.
    pub fn reveal(&self) {
        // SAFETY: the window is ours.
        unsafe {
            let _ = ShowWindow(self.handle(), SW_SHOWNOACTIVATE);
        }
    }

    /// Out of sight, and out of the taskbar too.
    pub fn hide(&self) {
        // SAFETY: the window is ours.
        unsafe {
            let _ = ShowWindow(self.handle(), SW_HIDE);
        }
    }

    /// Goes down to the taskbar. Only a window in the taskbar can come back from there.
    pub fn minimise(&self) {
        // SAFETY: the window is ours.
        unsafe {
            let _ = ShowWindow(self.handle(), SW_MINIMIZE);
        }
    }

    /// Puts the window in front and gives it the keyboard, even if people have minimised it.
    pub fn raise(&self) {
        // SAFETY: the window is ours.
        unsafe {
            if IsIconic(self.handle()).as_bool() {
                let _ = ShowWindow(self.handle(), SW_RESTORE);
            }
        }
        focus::take(self.handle());
    }

    /// Lies right behind `front`, and no longer above everything if `front` does not either.
    pub fn lie_behind(&self, front: &Self) {
        self.lie_after(front.handle());
    }

    /// Whether nothing is between `window` and this one, which lies on it.
    pub fn is_right_above(&self, window: HWND) -> bool {
        above(window) == Some(self.handle())
    }

    /// Lies right above `window`, which may be one of another program, and no longer above everything.
    pub fn lie_above(&self, window: HWND) {
        let above = above(window).filter(|above| *above != self.handle());
        match above.filter(|above| !is_on_top(*above)) {
            Some(above) => self.lie_after(above),
            // It is the highest of the ordinary windows. Windows does not let a program that nobody works in
            // go to the top of those, except from above.
            None => {
                self.lie_after(HWND_TOPMOST);
                self.lie_after(HWND_NOTOPMOST);
            }
        }
    }

    /// Lies above all ordinary windows again.
    pub fn go_on_top(&self) {
        self.lie_after(HWND_TOPMOST);
    }

    fn lie_after(&self, after: HWND) {
        // SAFETY: the window is ours. `after` is one of ours too, or a constant that Windows knows.
        unsafe {
            let _ = SetWindowPos(
                self.handle(),
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Moves the window with the picture it shows.
    pub fn move_to(&self, corner: PxPoint) {
        // SAFETY: the window is ours.
        unsafe {
            let _ = SetWindowPos(
                self.handle(),
                None,
                corner.x,
                corner.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Shows `picture`, stretched to fill `place`. Windows keeps its own copy of it.
    pub fn show(&self, picture: &Dib, place: PxRect, opacity: f32) -> Result<(), PortError> {
        if place.size() == picture.size() {
            return self.put(picture, place.origin(), opacity, None);
        }
        self.show_pixels(picture.argb(), picture.size(), place, opacity)
    }

    /// As `show`, for pixels that live anywhere.
    pub fn show_pixels(
        &self,
        pixels: &[u32],
        size: PxSize,
        place: PxRect,
        opacity: f32,
    ) -> Result<(), PortError> {
        let mut dib = Dib::new(place.size())?;
        stretch(pixels, size, dib.argb_mut(), place.size());
        self.put(&dib, place.origin(), opacity, None)
    }

    /// Shows a picture that differs from the last one only in `part`. It has the same size and stays
    /// where it is.
    pub fn show_part(&self, picture: &Dib, corner: PxPoint, part: PxRect) -> Result<(), PortError> {
        self.put(picture, corner, 1.0, Some(part))
    }

    fn put(
        &self,
        picture: &Dib,
        corner: PxPoint,
        opacity: f32,
        part: Option<PxRect>,
    ) -> Result<(), PortError> {
        let size = picture.size();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let (corner, from) = (
            POINT {
                x: corner.x,
                y: corner.y,
            },
            POINT::default(),
        );
        let size = SIZE {
            cx: size.w,
            cy: size.h,
        };
        let part = part.map(|r| RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        });
        // SAFETY: the window is ours.
        let is_down = unsafe { IsIconic(self.handle()) }.as_bool();
        // A place would take the window out of the taskbar. Windows knows where it comes back to.
        let to = if is_down {
            std::ptr::null()
        } else {
            &raw const corner
        };
        let update = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            pptDst: to,
            psize: &size,
            hdcSrc: picture.dc(),
            pptSrc: &from,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: part.as_ref().map_or(std::ptr::null(), |r| r),
            ..Default::default()
        };
        // SAFETY: every pointer is to a local, and the bitmap lives until the call returns.
        unsafe { UpdateLayeredWindowIndirect(self.handle(), &update) }
            .ok()
            .map_err(|e| PortError::System {
                what: "show window",
                code: e.code().0,
            })
    }
}

/// The window right above this one, seen or not.
fn above(window: HWND) -> Option<HWND> {
    // SAFETY: a plain question. A window that is gone gives an error.
    unsafe { GetWindow(window, GW_HWNDPREV) }.ok()
}

fn is_on_top(window: HWND) -> bool {
    // SAFETY: a plain question. A window that is gone gives 0.
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    style as u32 & WS_EX_TOPMOST.0 != 0
}

/// For windows that only show something.
pub struct Deaf;

impl Handler for Deaf {
    fn handle(&self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::undocumented_unsafe_blocks)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_HWNDNEXT, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowTextW,
    };

    use super::*;

    /// Never shown, but Windows keeps it in its place between the others.
    fn layer(on_top: bool) -> Layer {
        let nature = Nature {
            on_top,
            quiet: true,
            ..Nature::default()
        };
        Layer::new(PxRect::new(0, 0, 8, 8), nature, None, Rc::new(Deaf)).unwrap()
    }

    fn is_on_top(layer: &Layer) -> bool {
        let style = unsafe { GetWindowLongW(layer.handle(), GWL_EXSTYLE) };
        style as u32 & WS_EX_TOPMOST.0 != 0
    }

    fn lies_below(lower: &Layer, upper: &Layer) -> bool {
        let next = |at| unsafe { GetWindow(at, GW_HWNDNEXT) }.ok();
        std::iter::successors(next(upper.handle()), |at| next(*at))
            .any(|window| window == lower.handle())
    }

    #[test]
    fn what_was_on_top_lies_behind_an_ordinary_window_until_it_may_come_back() {
        let (board, editor) = (layer(true), layer(false));
        assert!(is_on_top(&board) && lies_below(&editor, &board));
        board.lie_behind(&editor);
        assert!(!is_on_top(&board) && lies_below(&board, &editor));
        board.go_on_top();
        assert!(is_on_top(&board) && lies_below(&editor, &board));
    }

    fn title_of(layer: &Layer) -> String {
        let mut text = [0u16; 32];
        let length = unsafe { GetWindowTextW(layer.handle(), &mut text) };
        String::from_utf16_lossy(&text[..usize::try_from(length).unwrap()])
    }

    #[test]
    fn shadows_and_tips_have_no_name_but_panels_do() {
        let nature = |ghost| Nature {
            ghost,
            quiet: true,
            ..Nature::default()
        };
        let made = |ghost| {
            let place = PxRect::new(0, 0, 8, 8);
            Layer::new(place, nature(ghost), None, Rc::new(Deaf)).unwrap()
        };
        assert_eq!(title_of(&made(false)), "SnapKub");
        assert_eq!(title_of(&made(true)), "");
    }
}

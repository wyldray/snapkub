//! One monitor, covered by its own frozen picture.

use std::{rc::Rc, time::Instant};

use application::ports::{PortError, Screen};
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    motion,
    picture::Picture,
};
use platform::window::Window;
use windows::{
    Win32::{
        Foundation::COLORREF,
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC,
            SetDIBitsToDevice, ValidateRect,
        },
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::{
                IDC_CROSS, LWA_ALPHA, SW_SHOWNOACTIVATE, SetForegroundWindow,
                SetLayeredWindowAttributes, ShowWindow, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};

use super::{
    base::{Look, compose},
    sprites::Sprite,
};
use crate::{inbox::Inbox, surface::Surface};

/// Rows painted at a time, so painting a whole screen needs only a small buffer.
const BAND: i32 = 64;

pub struct Sheet {
    window: Window,
    pub inbox: Rc<Inbox>,
    pub place: PxRect,
    pub scale: Scale,
    pub picture: Picture,
    shown_at: Instant,
    alpha: u8,
    /// All of it still has to be painted.
    pub untouched: bool,
}

impl Sheet {
    /// Starts invisible; `fade_in` brings it up.
    pub fn new(screen: Screen, picture: Picture) -> Result<Self, PortError> {
        let inbox = Rc::new(Inbox::new(IDC_CROSS, true));
        let window = Window::new(
            w!("SnapKub"),
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            WS_POPUP,
            screen.place,
            inbox.clone(),
        )?;
        let sheet = Self {
            window,
            inbox,
            place: screen.place,
            scale: screen.scale,
            picture,
            shown_at: Instant::now(),
            alpha: 0,
            untouched: true,
        };
        sheet.set_alpha(0);
        // SAFETY: the window is ours. It is painted before it fades in, so Windows need not ask
        // for a first paint.
        unsafe {
            let _ = ShowWindow(sheet.window.handle(), SW_SHOWNOACTIVATE);
            let _ = ValidateRect(Some(sheet.window.handle()), None);
        }
        Ok(sheet)
    }

    /// The mouse stays with this window across monitors until it is let go.
    pub fn hold_mouse(&self) {
        // SAFETY: the window is ours.
        unsafe { SetCapture(self.window.handle()) };
    }

    pub fn let_mouse_go(&self) {
        // SAFETY: not having the mouse is fine.
        unsafe {
            let _ = ReleaseCapture();
        }
    }

    pub fn take_focus(&self) {
        // SAFETY: the window is ours. If Windows refuses, the mouse still works.
        unsafe {
            let _ = SetForegroundWindow(self.window.handle());
        }
    }

    /// `true` while there is more to come.
    pub fn fade_in(&mut self, now: Instant, calm: bool) -> bool {
        let elapsed = now.saturating_duration_since(self.shown_at);
        let alpha = (motion::OVERLAY_OPEN.progress(elapsed, calm) * 255.0).round() as u8;
        if alpha != self.alpha {
            self.alpha = alpha;
            self.set_alpha(alpha);
        }
        alpha < u8::MAX
    }

    fn set_alpha(&self, alpha: u8) {
        // SAFETY: the window is ours and layered.
        unsafe {
            let _ = SetLayeredWindowAttributes(
                self.window.handle(),
                COLORREF::default(),
                alpha,
                LWA_ALPHA,
            );
        }
    }

    /// What a piece of glass at `r` would cover.
    pub fn behind(&self, look: &Look, r: PxRect) -> Vec<u32> {
        let mut out = vec![0; r.size().area().unwrap_or(0)];
        compose(&self.picture, self.place, look, r, &mut out);
        out
    }

    /// Builds one part of the desk, band by band, and puts it on the window.
    pub fn paint(&self, look: &Look, part: PxRect, tops: &[&Sprite], band: &mut Vec<u32>) {
        // SAFETY: the context belongs to our window and is released below.
        let dc = unsafe { GetDC(Some(self.window.handle())) };
        for y in (part.y..part.bottom()).step_by(BAND as usize) {
            let r = PxRect::new(part.x, y, part.w, BAND.min(part.bottom() - y));
            band.resize(r.size().area().unwrap_or(0), 0);
            compose(&self.picture, self.place, look, r, band);
            let mut surface = Surface {
                pixels: band,
                size: r.size(),
            };
            let all = PxRect::new(0, 0, r.w, r.h);
            for top in tops {
                let cover = top.cover();
                let at = PxPoint::new(cover.x - r.x, cover.y - r.y);
                surface.lay(top.pixels(), cover.size(), at, all, top.opacity);
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: r.w,
                    biHeight: -r.h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            // SAFETY: the band holds exactly `r.w * r.h` pixels, as `info` says.
            unsafe {
                SetDIBitsToDevice(
                    dc,
                    r.x - self.place.x,
                    r.y - self.place.y,
                    r.w as u32,
                    r.h as u32,
                    0,
                    0,
                    0,
                    r.h as u32,
                    band.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
            }
        }
        // SAFETY: taken above, from the same window.
        unsafe { ReleaseDC(Some(self.window.handle()), dc) };
    }
}

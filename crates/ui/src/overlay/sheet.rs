//! One monitor, covered by its own frozen picture.

use std::{rc::Rc, time::Instant};

use application::ports::{PortError, Screen};
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    motion,
    picture::Picture,
};
use platform::{focus, hotkey::BorrowedKeys, window::Window};
use windows::{
    Win32::{
        Foundation::COLORREF,
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC,
            SetDIBitsToDevice, ValidateRect,
        },
        UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_TAB},
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SW_SHOWNOACTIVATE,
            SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
            WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{HSTRING, PCWSTR},
};

use super::{
    base::{Look, compose},
    sprites::Sprite,
};
use crate::{
    inbox::{Cursor, Inbox, Queue},
    surface::Surface,
};

/// Full-width rows painted at a time, so painting a whole screen needs only a small buffer. Narrow
/// parts take more rows for the same buffer.
const BAND: i32 = 64;

pub struct Sheet {
    window: Window,
    inbox: Rc<Inbox>,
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
    pub fn new(
        screen: Screen,
        picture: Picture,
        queue: Rc<Queue>,
        title: &str,
    ) -> Result<Self, PortError> {
        let origin = screen.place.origin();
        let inbox = Rc::new(Inbox::sharing(queue, origin, Cursor::Cross, true));
        // Only the text of the window is needed while it is made.
        let title = HSTRING::from(title);
        let window = Window::new(
            PCWSTR(title.as_ptr()),
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            WS_POPUP,
            screen.place,
            None,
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
        self.inbox.hold_mouse(self.window.handle());
    }

    /// The pointer has to be on this window.
    pub fn set_cursor(&self, cursor: Cursor) {
        self.inbox.set_cursor(cursor);
    }

    pub fn let_mouse_go(&self) {
        self.inbox.let_mouse_go();
    }

    /// Windows may refuse the keyboard, for example while another program has a menu open. Then the
    /// keys people need here are borrowed, or they would go to a program nobody can see.
    pub fn take_focus(&self) -> Option<BorrowedKeys> {
        if focus::take(self.window.handle()) {
            return None;
        }
        let keys = [VK_RETURN, VK_ESCAPE, VK_TAB];
        Some(BorrowedKeys::new(self.window.handle(), &keys))
    }

    /// What a screen reader reads out: what people can do here.
    pub fn say(&self, words: &str) {
        let words = HSTRING::from(words);
        // SAFETY: the window is ours and copies the text.
        unsafe {
            let _ = SetWindowTextW(self.window.handle(), &words);
        }
    }

    /// Has to be painted again because Windows lost some of it.
    pub fn note_uncovered(&mut self) {
        self.untouched |= self.inbox.take_uncovered();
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

    /// From now on clicks reach the programs behind, so nobody has to wait for the show to end.
    pub fn let_clicks_through(&self) {
        // SAFETY: the window is ours; only one style is added.
        unsafe {
            let style = GetWindowLongPtrW(self.window.handle(), GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.window.handle(), GWL_EXSTYLE, style | through);
        }
    }

    /// Gives way to the real screen, `share` of the way.
    pub fn fade_out(&mut self, share: f32) {
        self.alpha = ((1.0 - share) * 255.0).round() as u8;
        self.set_alpha(self.alpha);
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
        let rows = (self.place.w / part.w.max(1)).max(1) * BAND;
        for y in (part.y..part.bottom()).step_by(rows as usize) {
            let r = PxRect::new(part.x, y, part.w, rows.min(part.bottom() - y));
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

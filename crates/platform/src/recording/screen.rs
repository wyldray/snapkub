//! A part of the screen as it is right now, with the pointer on it.

use application::ports::PortError;
use domain::geometry::{PxRect, PxSize};
use windows::{
    Win32::{
        Foundation::{HANDLE, RECT},
        Graphics::Gdi::{
            BitBlt, DeleteObject, GetDC, GetMonitorInfoW, HALFTONE, HMONITOR,
            MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, ReleaseDC, SRCCOPY,
            SetStretchBltMode, StretchBlt,
        },
        System::{
            StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO},
            Threading::GetCurrentThreadId,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo,
                HICON, ICONINFO,
            },
        },
    },
    core::BOOL,
};

use crate::{dib::Dib, screens::rect};

/// What came of a look at the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Seen,
    /// Windows shows something else for now, such as the question whether a program may change the
    /// computer, or it could not copy this one time. The last picture is still there.
    Missed,
    /// The screen is gone, or is another one than at the start.
    Gone,
}

pub(super) trait Pictures {
    fn look(&mut self) -> Look;
    /// What was seen last.
    fn argb(&self) -> &[u32];
}

/// This thread counts in the pixels that the screens really have, as the app does, for as long as this
/// lives. Otherwise Windows would move and stretch the area.
pub(super) struct TruePixels(DPI_AWARENESS_CONTEXT);

impl TruePixels {
    pub(super) fn on_this_thread() -> Self {
        // SAFETY: takes a constant and changes only how this thread counts.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for TruePixels {
    fn drop(&mut self) {
        // SAFETY: puts back what was there before.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

pub(super) struct Screen {
    area: PxRect,
    /// What of the area is in the video.
    seen: PxRect,
    monitor: HMONITOR,
    place: PxRect,
    dib: Dib,
}

impl Screen {
    /// `None` when the area does not lie on one screen.
    pub(super) fn new(area: PxRect, size: PxSize) -> Result<Option<Self>, PortError> {
        let Some((monitor, place)) = monitor_with(area) else {
            return Ok(None);
        };
        // One row or column more than the video has is not worth softening the whole picture for.
        let fits = area.w - size.w < 2 && area.h - size.h < 2;
        let seen = if fits { size } else { area.size() };
        Ok(Some(Self {
            area,
            seen: PxRect::new(area.x, area.y, seen.w, seen.h),
            monitor,
            place,
            dib: Dib::new(size)?,
        }))
    }

    fn copy(&self) -> bool {
        let (seen, size) = (self.seen, self.dib.size());
        // SAFETY: the bitmap is ours, and the desktop's context is released on every path.
        unsafe {
            let desktop = GetDC(None);
            if desktop.is_invalid() {
                return false;
            }
            let to = self.dib.dc();
            let copied = if seen.size() == size {
                BitBlt(
                    to,
                    0,
                    0,
                    size.w,
                    size.h,
                    Some(desktop),
                    seen.x,
                    seen.y,
                    SRCCOPY,
                )
                .is_ok()
            } else {
                SetStretchBltMode(to, HALFTONE);
                StretchBlt(
                    to,
                    0,
                    0,
                    size.w,
                    size.h,
                    Some(desktop),
                    seen.x,
                    seen.y,
                    seen.w,
                    seen.h,
                    SRCCOPY,
                )
                .as_bool()
            };
            ReleaseDC(None, desktop);
            copied
        }
    }

    /// Windows does not count the pointer as part of the screen.
    fn draw_pointer(&self) {
        let mut pointer = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `pointer` and `shape` outlive the calls. The two bitmaps are copies made for us, and
        // are deleted once. A pointer that its program has just destroyed only gives an error.
        unsafe {
            if GetCursorInfo(&mut pointer).is_err() || pointer.flags != CURSOR_SHOWING {
                return;
            }
            let icon = HICON(pointer.hCursor.0);
            let mut shape = ICONINFO::default();
            if GetIconInfo(icon, &mut shape).is_err() {
                return;
            }
            for bitmap in [shape.hbmMask, shape.hbmColor] {
                if !bitmap.is_invalid() {
                    let _ = DeleteObject(bitmap.into());
                }
            }
            let at = |pointer: i32, hot: u32, start: i32, whole: i32, film: i32| {
                let on_area = pointer.saturating_sub(start);
                // In a smaller video the tip stays where it points, and the pointer keeps its size.
                let on_film = i64::from(on_area) * i64::from(film) / i64::from(whole.max(1));
                (on_film as i32).saturating_sub(hot as i32)
            };
            let (seen, size) = (self.seen, self.dib.size());
            let x = at(
                pointer.ptScreenPos.x,
                shape.xHotspot,
                seen.x,
                seen.w,
                size.w,
            );
            let y = at(
                pointer.ptScreenPos.y,
                shape.yHotspot,
                seen.y,
                seen.h,
                size.h,
            );
            let _ = DrawIconEx(self.dib.dc(), x, y, icon, 0, 0, 0, None, DI_NORMAL);
        }
    }
}

impl Pictures for Screen {
    fn look(&mut self) -> Look {
        if monitor_with(self.area) != Some((self.monitor, self.place)) {
            return Look::Gone;
        }
        // Without this check Windows may hand out black or an old picture.
        if !people_see_our_desktop() || !self.copy() {
            return Look::Missed;
        }
        self.draw_pointer();
        Look::Seen
    }

    fn argb(&self) -> &[u32] {
        self.dib.argb()
    }
}

/// The one screen that the whole area lies on, and where that screen is.
fn monitor_with(area: PxRect) -> Option<(HMONITOR, PxRect)> {
    let wanted = RECT {
        left: area.x,
        top: area.y,
        right: area.x.checked_add(area.w)?,
        bottom: area.y.checked_add(area.h)?,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: both structures outlive the calls, and `cbSize` is set.
    let monitor = unsafe {
        let monitor = MonitorFromRect(&wanted, MONITOR_DEFAULTTONULL);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        monitor
    };
    let place = info.rcMonitor;
    let holds = place.left <= wanted.left
        && place.top <= wanted.top
        && place.right >= wanted.right
        && place.bottom >= wanted.bottom;
    holds.then(|| (monitor, rect(place)))
}

/// `false` while the lock screen or a question of Windows covers everything.
fn people_see_our_desktop() -> bool {
    let mut sees = BOOL(0);
    // SAFETY: the desktop belongs to this thread and need not be closed. `sees` outlives the call and
    // has the size that is given.
    let asked = unsafe {
        GetThreadDesktop(GetCurrentThreadId()).and_then(|desktop| {
            GetUserObjectInformationW(
                HANDLE(desktop.0),
                UOI_IO,
                Some((&raw mut sees).cast()),
                size_of::<BOOL>() as u32,
                None,
            )
        })
    };
    asked.is_err() || sees.as_bool()
}

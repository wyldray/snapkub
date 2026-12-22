//! Monitors, and freezing what is on them.

use std::{mem::size_of, sync::Arc};

use application::ports::{PortError, Screen, ScreenSource};
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    picture::Picture,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, LPARAM, POINT, RECT, TRUE},
        Graphics::Gdi::{
            BitBlt, EnumDisplayMonitors, GetDC, GetMonitorInfoW, HDC, HMONITOR,
            MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, SRCCOPY,
        },
        System::StationsAndDesktops::{
            CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::GetCursorPos,
        },
    },
    core::BOOL,
};

use crate::{
    dib::Dib,
    error::{Step, last_error},
};

pub struct Desk;

pub(crate) fn rect(r: RECT) -> PxRect {
    PxRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn pointer() -> PxPoint {
    let mut p = POINT::default();
    // SAFETY: `p` outlives the call. On failure it stays at the origin.
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    PxPoint::new(p.x, p.y)
}

/// Whether the screens show something that only Windows may see, like the lock screen.
pub fn is_locked() -> bool {
    // SAFETY: a desktop that opens is closed at once and not used.
    let opened = unsafe {
        OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
            .and_then(|desktop| CloseDesktop(desktop))
    };
    // Other failures say nothing about people, for example where there is no input at all.
    opened.is_err_and(|e| e.code() == ERROR_ACCESS_DENIED.to_hresult())
}

/// What the taskbar leaves of the screen where `near` is, or of the one closest to it.
pub fn work_area(near: PxPoint) -> Option<(PxRect, Scale)> {
    let near = POINT {
        x: near.x,
        y: near.y,
    };
    // SAFETY: takes plain values. Without any monitor it gives none, and `describe` sees that.
    let monitor = unsafe { MonitorFromPoint(near, MONITOR_DEFAULTTONEAREST) };
    let (info, scale) = describe(monitor)?;
    Some((rect(info.rcWork), scale))
}

fn monitors() -> Vec<HMONITOR> {
    extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive and not otherwise used during the call.
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(m) };
        TRUE
    }
    let mut list: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only runs inside this call, while `list` is alive.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

fn describe(m: HMONITOR) -> Option<(MONITORINFO, Scale)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut unused) = (96, 96);
    // SAFETY: every out-pointer is a local that outlives the calls, and `cbSize` is set.
    unsafe {
        GetMonitorInfoW(m, &mut info).ok().ok()?;
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused).ok()?;
    }
    Some((info, Scale::from_dpi(dpi)))
}

impl ScreenSource for Desk {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        let list: Vec<Screen> = monitors()
            .into_iter()
            .filter_map(describe)
            .map(|(info, scale)| Screen {
                place: rect(info.rcMonitor),
                scale,
            })
            .collect();
        if list.is_empty() {
            return Err(last_error("list screens"));
        }
        Ok(list)
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let mut dib = Dib::new(place.size())?;
        // SAFETY: the desktop context is released right below, on every path.
        let copied = unsafe {
            let desktop = GetDC(None);
            let copied = BitBlt(
                dib.dc(),
                0,
                0,
                place.w,
                place.h,
                Some(desktop),
                place.x,
                place.y,
                SRCCOPY,
            );
            ReleaseDC(None, desktop);
            copied
        };
        copied.step("copy screen")?;
        // The desktop leaves the top byte unset, which a PNG would read as transparent.
        for p in dib.argb_mut() {
            *p |= 0xff00_0000;
        }
        let frozen = dib.freeze().ok_or(PortError::BadPicture)?;
        Ok(Picture::share(Arc::new(frozen))?)
    }
}

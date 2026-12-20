//! The scissors next to the clock.

use std::mem::{replace, size_of};

use application::ports::PortError;
use domain::geometry::{PxRect, PxSize};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{CreateBitmap, DeleteObject},
    UI::{
        Shell::{
            NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_WARNING, NIM_ADD,
            NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4,
            NOTIFYICONDATAW, NOTIFYICONDATAW_0, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect,
            Shell_NotifyIconW,
        },
        WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO},
    },
};

use crate::error::{Step, last_error};

const ICON_ID: u32 = 1;

pub struct TrayIcon {
    data: NOTIFYICONDATAW,
    size: PxSize,
}

impl TrayIcon {
    /// `argb` is the icon as `Dib` holds it, colours multiplied by alpha. Clicks arrive at `window`
    /// as `message`. Nothing shows before `show`.
    pub fn new(
        window: HWND,
        message: u32,
        tip: &str,
        size: PxSize,
        argb: &[u32],
    ) -> Result<Self, PortError> {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: message,
            hIcon: icon(size, argb)?,
            Anonymous: NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            },
            ..Default::default()
        };
        fill(&mut data.szTip, tip);
        Ok(Self { data, size })
    }

    pub fn size(&self) -> PxSize {
        self.size
    }

    /// Shows another picture in the same place.
    pub fn change_icon(&mut self, size: PxSize, argb: &[u32]) -> Result<(), PortError> {
        let old = replace(&mut self.data.hIcon, icon(size, argb)?);
        self.size = size;
        self.send(NIM_MODIFY);
        // SAFETY: the icon is ours and the tray shows the new one.
        unsafe {
            let _ = DestroyIcon(old);
        }
        Ok(())
    }

    /// Fails while Explorer is still starting. Also used when it restarts and forgets every icon.
    pub fn show(&self) -> Result<(), PortError> {
        self.send(NIM_ADD)
            .then_some(())
            .ok_or_else(|| last_error("add tray icon"))?;
        self.send(NIM_SETVERSION);
        Ok(())
    }

    /// A short message from Windows' own corner of the screen, for when no window of ours is open.
    pub fn tell(&self, text: &str) {
        let mut data = self.data;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        fill(&mut data.szInfo, text);
        // SAFETY: `data` is complete, with its size set.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn place(&self) -> Option<PxRect> {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.data.hWnd,
            uID: ICON_ID,
            ..Default::default()
        };
        // SAFETY: `id` is complete and outlives the call.
        unsafe { Shell_NotifyIconGetRect(&id) }
            .ok()
            .map(crate::screens::rect)
    }

    fn send(&self, what: NOTIFY_ICON_MESSAGE) -> bool {
        // SAFETY: `data` is complete, with its size set.
        unsafe { Shell_NotifyIconW(what, &self.data) }.as_bool()
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.send(NIM_DELETE);
        // SAFETY: the icon is ours and the tray no longer shows it.
        unsafe {
            let _ = DestroyIcon(self.data.hIcon);
        }
    }
}

/// Copies a text, cut to fit. The last slot stays zero and ends it.
fn fill(to: &mut [u16], text: &str) {
    let room = to.len().saturating_sub(1);
    for (to, from) in to.iter_mut().zip(text.encode_utf16().take(room)) {
        *to = from;
    }
}

/// Icons keep the full colour next to the alpha, unlike everything else we draw.
fn undo_alpha(p: u32) -> u32 {
    let [b, g, r, a] = p.to_le_bytes();
    let full = |c: u8| (u32::from(c) * 255 / u32::from(a.max(1))).min(255) as u8;
    u32::from_le_bytes([full(b), full(g), full(r), a])
}

fn icon(size: PxSize, argb: &[u32]) -> Result<HICON, PortError> {
    let area = domain::picture::checked_area(size)?;
    if argb.len() != area {
        return Err(PortError::BadPicture);
    }
    // Mask rows are padded to 16 bits. Windows ignores the mask when the colours carry alpha.
    let argb: Vec<u32> = argb.iter().map(|p| undo_alpha(*p)).collect();
    let mask = vec![0u8; (size.w as usize).div_ceil(16) * 2 * size.h as usize];
    // SAFETY: both buffers hold exactly one bitmap of `size`, and Windows copies them.
    unsafe {
        let colour = CreateBitmap(size.w, size.h, 1, 32, Some(argb.as_ptr().cast()));
        let mask = CreateBitmap(size.w, size.h, 1, 1, Some(mask.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: colour,
            ..Default::default()
        });
        let _ = DeleteObject(colour.into());
        let _ = DeleteObject(mask.into());
        icon.step("create icon")
    }
}

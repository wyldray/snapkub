//! Puts a picture on the clipboard as a promise. Windows comes back for the data only when another
//! program pastes, so nothing is built that nobody wants.

use std::{cell::RefCell, rc::Rc, thread::sleep, time::Duration};

use application::ports::{ClipboardWriter, Format, Offered, PortError, Rendered};
use domain::picture::Picture;
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HWND, SetLastError, WIN32_ERROR},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardOwner, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::CF_DIB,
        },
    },
    core::w,
};

use crate::error::{Step, last_error};

/// Another program may hold the clipboard for a moment.
const TRIES: u32 = 8;
const PAUSE: Duration = Duration::from_millis(15);
const DIB_HEADER: usize = 40;

pub struct Clipboard {
    owner: HWND,
    formats: Formats,
    offer: RefCell<Option<Rc<dyn Offered>>>,
}

struct Formats {
    png: u32,
    /// Both keep an automatic copy, which may still show private things, out of Win+V and the cloud.
    history: u32,
    cloud: u32,
}

impl Clipboard {
    /// `owner` is the window that Windows asks for the data later.
    pub fn new(owner: HWND) -> Self {
        // SAFETY: the names are constant strings; a failure gives 0, which is never used as a format.
        let formats = unsafe {
            Formats {
                png: RegisterClipboardFormatW(w!("PNG")),
                history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                cloud: RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            }
        };
        Self {
            owner,
            formats,
            offer: RefCell::new(None),
        }
    }

    /// Answers `WM_RENDERFORMAT`: a program is pasting right now and the clipboard is already open.
    pub fn render(&self, format: u32) -> Result<(), PortError> {
        let offer = self.offer.borrow().clone();
        let Some(offer) = offer else {
            return Ok(());
        };
        if format == self.formats.png {
            match offer.render(Format::Png)? {
                Rendered::Bytes(png) => put(format, &png),
                _ => Err(PortError::BadPicture),
            }
        } else if format == u32::from(CF_DIB.0) {
            match offer.render(Format::Bitmap)? {
                Rendered::Picture(picture) => put(format, &device_independent(&picture)?),
                _ => Err(PortError::BadPicture),
            }
        } else {
            Ok(())
        }
    }

    /// Answers `WM_RENDERALLFORMATS`: we are closing, so leave the real data behind.
    pub fn render_all(&self) -> Result<(), PortError> {
        let _open = Open::new(self.owner)?;
        // SAFETY: takes no arguments.
        if unsafe { GetClipboardOwner() }.ok() != Some(self.owner) {
            return Ok(());
        }
        self.render(self.formats.png)?;
        self.render(u32::from(CF_DIB.0))
    }

    /// Answers `WM_DESTROYCLIPBOARD`: something else was copied.
    pub fn forget(&self) {
        self.offer.replace(None);
    }
}

impl ClipboardWriter for Clipboard {
    fn offer(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
        let _open = Open::new(self.owner)?;
        // SAFETY: the clipboard is open. This sends `WM_DESTROYCLIPBOARD` to the owner before us.
        unsafe { EmptyClipboard() }.step("empty clipboard")?;
        self.offer.replace(Some(what));
        for flag in [self.formats.history, self.formats.cloud] {
            put(flag, &0u32.to_le_bytes())?;
        }
        for promise in [self.formats.png, u32::from(CF_DIB.0)] {
            // A promise returns a null handle even when it works, so only the error code tells.
            // SAFETY: the clipboard is open and a null handle is how Windows takes a promise.
            let made = unsafe {
                SetLastError(WIN32_ERROR(0));
                SetClipboardData(promise, None)
            };
            if let Err(e) = made
                && e.code().is_err()
            {
                return Err(e).step("promise picture");
            }
        }
        Ok(())
    }
}

/// The clipboard, open until this is dropped.
struct Open;

impl Open {
    fn new(owner: HWND) -> Result<Self, PortError> {
        for _ in 1..TRIES {
            // SAFETY: `owner` is our own live window.
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Ok(Self);
            }
            sleep(PAUSE);
        }
        // SAFETY: as above.
        unsafe { OpenClipboard(Some(owner)) }
            .step("open clipboard")
            .map(|()| Self)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: we opened it.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Hands a copy of `data` to the clipboard, which then owns it.
fn put(format: u32, data: &[u8]) -> Result<(), PortError> {
    // SAFETY: the block is exactly as long as `data` and is locked while we write. On success it
    // belongs to Windows; on failure it is still ours, so we free it.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, data.len()).step("reserve clipboard memory")?;
        let to = GlobalLock(block);
        if to.is_null() {
            let error = last_error("lock clipboard memory");
            let _ = GlobalFree(Some(block));
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast::<u8>(), data.len());
        // Reports an "error" with code 0 when the last lock is released.
        let _ = GlobalUnlock(block);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(block.0))) {
            let _ = GlobalFree(Some(block));
            return Err(e).step("set clipboard data");
        }
    }
    Ok(())
}

/// The plain 24-bit bitmap that every program understands: bottom row first, rows padded to four
/// bytes, see-through parts on white.
fn device_independent(picture: &Picture) -> Result<Vec<u8>, PortError> {
    let size = picture.size();
    let stride = (size.w as usize * 3).next_multiple_of(4);
    let body = stride
        .checked_mul(size.h as usize)
        .filter(|n| u32::try_from(*n).is_ok())
        .ok_or(PortError::BadPicture)?;
    let mut out = Vec::with_capacity(DIB_HEADER + body);
    out.extend((DIB_HEADER as u32).to_le_bytes());
    out.extend(size.w.to_le_bytes());
    out.extend(size.h.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((body as u32).to_le_bytes());
    out.resize(DIB_HEADER, 0);
    for y in (0..size.h).rev() {
        let start = out.len();
        out.extend(picture.row(y).iter().flat_map(|p| on_white(*p)));
        out.resize(start + stride, 0);
    }
    Ok(out)
}

fn on_white(argb: u32) -> [u8; 3] {
    let [b, g, r, a] = argb.to_le_bytes();
    let a = u32::from(a);
    [b, g, r].map(|c| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::geometry::PxSize;

    #[test]
    fn the_plain_bitmap_is_upside_down_padded_and_opaque() {
        let p = Picture::new(PxSize::new(1, 2), vec![0xff01_0203, 0x00aa_bbcc]).unwrap();
        let d = device_independent(&p).unwrap();
        assert_eq!(d.len(), DIB_HEADER + 8);
        assert_eq!(d[40..], [255, 255, 255, 0, 3, 2, 1, 0]);
        assert_eq!(d[14..16], [24, 0]);
    }
}

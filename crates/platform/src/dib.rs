//! Bitmaps whose pixels both Windows and Rust can reach.

use std::{ffi::c_void, mem::size_of, ptr::NonNull};

use application::ports::PortError;
use domain::{
    geometry::PxSize,
    picture::{Pixels, checked_area},
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, HGDIOBJ, SelectObject,
};

use crate::error::{Step, last_error};

/// The bitmap alone: 32 bits per pixel, top row first.
pub struct Frozen {
    bitmap: HBITMAP,
    bits: NonNull<u32>,
    size: PxSize,
    area: usize,
}

// SAFETY: the pixels are plain memory owned by this value. After `Dib::freeze` nothing writes to
// them, and the bitmap handle is only used once more, to delete it, which any thread may do.
unsafe impl Send for Frozen {}
// SAFETY: as above, shared access is read-only.
unsafe impl Sync for Frozen {}

/// A bitmap with a device context, ready to draw on.
pub struct Dib {
    dc: HDC,
    before: HGDIOBJ,
    frozen: Option<Frozen>,
}

impl Dib {
    pub fn new(size: PxSize) -> Result<Self, PortError> {
        let area = checked_area(size)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.w,
                biHeight: -size.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` describes the bitmap fully and `bits` outlives the call.
        let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
            .step("create bitmap")?;
        let Some(bits) = NonNull::new(bits.cast::<u32>()) else {
            return Err(last_error("map bitmap"));
        };
        let frozen = Frozen {
            bitmap,
            bits,
            size,
            area,
        };
        // SAFETY: creates a context of our own; it is deleted in `drop`.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err(last_error("create device context"));
        }
        // SAFETY: both handles are alive and belong to this value.
        let before = unsafe { SelectObject(dc, bitmap.into()) };
        Ok(Self {
            dc,
            before,
            frozen: Some(frozen),
        })
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn size(&self) -> PxSize {
        self.frozen.as_ref().map_or(PxSize::default(), |f| f.size)
    }

    /// The pixels, after everything Windows still had to draw is drawn.
    pub fn argb(&self) -> &[u32] {
        flush();
        self.frozen.as_ref().map_or(&[], |f| f.argb())
    }

    pub fn argb_mut(&mut self) -> &mut [u32] {
        flush();
        self.frozen.as_mut().map_or(&mut [], |f| {
            // SAFETY: `bits` covers `area` pixels, and `&mut self` makes this the only access.
            unsafe { std::slice::from_raw_parts_mut(f.bits.as_ptr(), f.area) }
        })
    }

    /// Ends drawing and keeps only the pixels.
    pub fn freeze(mut self) -> Option<Frozen> {
        flush();
        self.release_dc();
        self.frozen.take()
    }

    fn release_dc(&mut self) {
        if self.dc.is_invalid() {
            return;
        }
        // SAFETY: restores the context's first bitmap, as GDI asks, then deletes our own context.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteDC(self.dc);
        }
        self.dc = HDC::default();
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        self.release_dc();
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        // SAFETY: the bitmap is ours and no context holds it any more.
        unsafe {
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

impl Pixels for Frozen {
    fn size(&self) -> PxSize {
        self.size
    }

    fn argb(&self) -> &[u32] {
        // SAFETY: `bits` covers `area` pixels for as long as the bitmap lives.
        unsafe { std::slice::from_raw_parts(self.bits.as_ptr(), self.area) }
    }
}

fn flush() {
    // SAFETY: takes no arguments and only waits for this thread's own drawing.
    unsafe {
        let _ = GdiFlush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_written_in_rust_are_still_there_after_freezing() {
        let mut d = Dib::new(PxSize::new(5, 3)).unwrap();
        d.argb_mut()[7] = 0xff12_3456;
        let f = d.freeze().unwrap();
        assert_eq!((f.argb().len(), f.argb()[7]), (15, 0xff12_3456));
    }

    #[test]
    fn impossible_sizes_are_refused() {
        assert!(Dib::new(PxSize::new(0, 3)).is_err());
        assert!(Dib::new(PxSize::new(1 << 20, 1 << 20)).is_err());
    }
}

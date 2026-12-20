//! A picture is a block of opaque-by-convention BGRA pixels that many places can share for free.

use std::sync::{Arc, Weak};

use crate::geometry::{PxPoint, PxRect, PxSize};

/// No single picture may be larger than this, wherever it comes from.
pub const MAX_PIXELS: usize = 100_000_000;

/// Anything that can lend its pixels, row by row from the top, as `0xAARRGGBB`.
pub trait Pixels: Send + Sync {
    fn size(&self) -> PxSize;
    fn argb(&self) -> &[u32];
}

#[derive(Clone)]
pub struct Picture(Arc<dyn Pixels>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    #[error("a picture needs a width and a height")]
    Empty,
    #[error("the picture is larger than {MAX_PIXELS} pixels")]
    TooLarge,
    #[error("the pixel data does not match the picture's size")]
    WrongLength,
}

struct Owned {
    size: PxSize,
    argb: Vec<u32>,
}

impl Pixels for Owned {
    fn size(&self) -> PxSize {
        self.size
    }

    fn argb(&self) -> &[u32] {
        &self.argb
    }
}

fn weaker(pixel: u32) -> u32 {
    let [b, g, r, a] = pixel.to_le_bytes();
    let share = |v: u8| ((u32::from(v) * u32::from(a) + 127) / 255) as u8;
    u32::from_le_bytes([share(b), share(g), share(r), a])
}

/// Checks a size before anyone reserves memory for it.
pub fn checked_area(size: PxSize) -> Result<usize, PictureError> {
    let area = size.area().ok_or(PictureError::Empty)?;
    if area > MAX_PIXELS {
        return Err(PictureError::TooLarge);
    }
    Ok(area)
}

impl Picture {
    pub fn new(size: PxSize, argb: Vec<u32>) -> Result<Self, PictureError> {
        Self::share(Arc::new(Owned { size, argb }))
    }

    /// Uses pixels that live somewhere else, without copying them.
    pub fn share(pixels: Arc<dyn Pixels>) -> Result<Self, PictureError> {
        if checked_area(pixels.size())? != pixels.argb().len() {
            return Err(PictureError::WrongLength);
        }
        Ok(Self(pixels))
    }

    pub fn size(&self) -> PxSize {
        self.0.size()
    }

    pub fn trace(&self) -> Trace {
        Trace(Arc::downgrade(&self.0))
    }

    /// With the colours of pixels that can be seen through made weaker by as much, as drawing needs it.
    /// Files hold them at full strength. Most pictures have no such pixels and stay as they are.
    pub fn weakened(self) -> Result<Self, PictureError> {
        if self.argb().iter().all(|p| p >> 24 == 0xFF) {
            return Ok(self);
        }
        Self::new(
            self.size(),
            self.argb().iter().map(|p| weaker(*p)).collect(),
        )
    }

    pub fn argb(&self) -> &[u32] {
        self.0.argb()
    }

    /// One row, or an empty slice when the row does not exist.
    pub fn row(&self, y: i32) -> &[u32] {
        let w = self.size().w as usize;
        usize::try_from(y)
            .ok()
            .and_then(|y| self.argb().get(y * w..(y + 1) * w))
            .unwrap_or(&[])
    }

    pub fn pixel(&self, p: PxPoint) -> Option<u32> {
        let x = usize::try_from(p.x).ok()?;
        self.row(p.y).get(x).copied()
    }
}

/// Two pictures are the same when they share their pixels. Looking at every pixel would take far too long
/// for what is asked so often.
impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(Arc::as_ptr(&self.0), Arc::as_ptr(&other.0))
    }
}

impl Eq for Picture {}

/// Knows a picture again, but does not keep its pixels in memory.
#[derive(Clone)]
pub struct Trace(Weak<dyn Pixels>);

impl Trace {
    pub fn is_of(&self, picture: &Picture) -> bool {
        std::ptr::addr_eq(self.0.as_ptr(), Arc::as_ptr(&picture.0))
    }

    /// Nobody has the picture any more.
    pub fn is_cold(&self) -> bool {
        self.0.strong_count() == 0
    }
}

impl std::fmt::Debug for Picture {
    /// Never prints pixels: a picture can hold private things.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} x {})", self.size().w, self.size().h)
    }
}

/// Cuts `area` out of a desktop made of several screens. Places no screen covers stay transparent.
pub fn cut(area: PxRect, screens: &[(PxRect, Picture)]) -> Result<Picture, PictureError> {
    let mut out = vec![0u32; checked_area(area.size())?];
    for (place, picture) in screens {
        let Some(part) = area.intersect(*place) else {
            continue;
        };
        for y in part.y..part.bottom() {
            let from = (part.x - place.x) as usize;
            let to = ((y - area.y) * area.w + part.x - area.x) as usize;
            let n = part.w as usize;
            if let (Some(src), Some(dst)) = (
                picture.row(y - place.y).get(from..from + n),
                out.get_mut(to..to + n),
            ) {
                dst.copy_from_slice(src);
            }
        }
    }
    Picture::new(area.size(), out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: i32, h: i32, colour: u32) -> Picture {
        Picture::new(PxSize::new(w, h), vec![colour; (w * h) as usize]).unwrap()
    }

    #[test]
    fn a_picture_is_known_again_by_its_pixels_in_memory_and_not_kept_by_that() {
        let size = PxSize::new(2, 1);
        let picture = Picture::new(size, vec![1, 2]).unwrap();
        let alike = Picture::new(size, vec![1, 2]).unwrap();
        assert!(picture == picture.clone() && picture != alike);
        let trace = picture.trace();
        assert!(trace.is_of(&picture) && !trace.is_of(&alike));
        assert!(!trace.is_cold());
        drop(picture);
        assert!(trace.is_cold());
    }

    #[test]
    fn colours_are_weakened_only_where_they_can_be_seen_through() {
        let size = PxSize::new(3, 1);
        let solid = Picture::new(size, vec![0xFF12_3456; 3]).unwrap();
        assert_eq!(solid.clone().weakened().unwrap(), solid);
        let mixed = Picture::new(size, vec![0xFF12_3456, 0x80FF_8000, 0x00FF_FFFF]).unwrap();
        let weak = mixed.weakened().unwrap();
        assert_eq!(weak.argb(), [0xFF12_3456, 0x8080_4000, 0]);
    }

    #[test]
    fn a_cut_across_two_screens_joins_them_and_leaves_gaps_clear() {
        // The second screen sits to the left and starts lower, like a real uneven desk.
        let screens = [
            (PxRect::new(0, 0, 4, 4), flat(4, 4, 1)),
            (PxRect::new(-4, 2, 4, 4), flat(4, 4, 2)),
        ];
        let p = cut(PxRect::new(-1, 1, 2, 2), &screens).unwrap();
        assert_eq!(p.argb(), [0, 1, 2, 1]);
    }

    #[test]
    fn size_is_checked_before_memory_is_reserved() {
        assert_eq!(
            checked_area(PxSize::new(i32::MAX, i32::MAX)),
            Err(PictureError::TooLarge)
        );
        assert!(matches!(
            cut(PxRect::new(0, 0, 0, 5), &[]),
            Err(PictureError::Empty)
        ));
    }

    #[test]
    fn data_of_the_wrong_length_is_refused() {
        assert!(matches!(
            Picture::new(PxSize::new(2, 2), vec![0; 3]),
            Err(PictureError::WrongLength)
        ));
    }

    #[test]
    fn rows_and_pixels_outside_the_picture_are_absent() {
        let p = flat(3, 2, 7);
        assert!(p.row(-1).is_empty() && p.row(2).is_empty());
        assert_eq!(p.pixel(PxPoint::new(2, 1)), Some(7));
        assert_eq!(p.pixel(PxPoint::new(3, 1)), None);
    }
}

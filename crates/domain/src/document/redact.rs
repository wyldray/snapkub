//! Hiding private data for good. A cover is not a layer to be drawn: its pixels are gone from the picture.

use super::geom::PicRect;
use super::mark::Swatch;
use crate::picture::{Picture, PictureError};

/// What a covered pixel becomes: the design's ink, fully opaque, so nothing drawn later can show through.
pub const COVER_ARGB: u32 = Swatch::INK_ARGB;

/// A copy of `picture` in which every pixel a cover touches, even by a sliver, is solid `COVER_ARGB`.
///
/// Edges round outward and are cut to the picture. This runs on the whole picture, before any crop or
/// drawing, so no edge of a crop can leave a covered pixel behind. Without covers the picture is shared, not copied.
pub fn cover_up(picture: &Picture, covers: &[PicRect]) -> Result<Picture, PictureError> {
    let size = picture.size();
    let areas: Vec<_> = covers
        .iter()
        .filter_map(|c| c.pixels_within(size))
        .collect();
    if areas.is_empty() {
        return Ok(picture.clone());
    }
    let width = usize::try_from(size.w).map_err(|_| PictureError::Empty)?;
    let mut pixels = picture.argb().to_vec();
    for area in areas {
        for y in area.y..area.bottom() {
            if let Some(row) = row_part(&mut pixels, width, y, area.x, area.w) {
                row.fill(COVER_ARGB);
            }
        }
    }
    Picture::new(size, pixels)
}

/// `count` pixels of row `y` from column `x`, or `None` if they are not all there.
fn row_part(pixels: &mut [u32], width: usize, y: i32, x: i32, count: i32) -> Option<&mut [u32]> {
    let start = usize::try_from(y)
        .ok()?
        .checked_mul(width)?
        .checked_add(usize::try_from(x).ok()?)?;
    let end = start.checked_add(usize::try_from(count).ok()?)?;
    pixels.get_mut(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::PicPoint;
    use crate::geometry::{PxPoint, PxSize};

    /// Every pixel is different and none equals the cover colour, so any survivor is recognisable.
    fn distinct(w: i32, h: i32) -> Picture {
        let pixels = (0..w * h).map(|i| 0xFF00_0000 | (i as u32 + 1)).collect();
        Picture::new(PxSize::new(w, h), pixels).unwrap()
    }

    /// Tiny deterministic generator, so the test needs no crate and fails the same way every time.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A number in `low..high` with plenty of fractions, sometimes landing exactly on a whole pixel.
        fn edge(&mut self, low: f32, high: f32) -> f32 {
            let unit = (self.next() % 1_000_003) as f32 / 1_000_003.0;
            let v = low + unit * (high - low);
            if self.next().is_multiple_of(5) {
                v.round()
            } else {
                v
            }
        }
    }

    #[test]
    fn nothing_that_a_cover_touches_keeps_its_original_value() {
        let (w, h) = (23, 17);
        let original = distinct(w, h);
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        for _ in 0..3_000 {
            // Reaches well outside the picture on every side, and may be a hair thin.
            let (a, b) = (dice.edge(-8.0, 31.0), dice.edge(-8.0, 31.0));
            let (c, d) = (dice.edge(-8.0, 25.0), dice.edge(-8.0, 25.0));
            let cover = PicRect::between(PicPoint::new(a, c), PicPoint::new(b, d));
            let out = cover_up(&original, &[cover]).unwrap();
            assert_eq!(out.size(), original.size());
            for y in 0..h {
                for x in 0..w {
                    let (px, py) = (x as f32, y as f32);
                    // The pixel is the square px..px+1, py..py+1; a cover touches it if they overlap at all.
                    let touched = cover.left < px + 1.0
                        && cover.right > px
                        && cover.top < py + 1.0
                        && cover.bottom > py;
                    let at = PxPoint::new(x, y);
                    let (before, after) = (original.pixel(at).unwrap(), out.pixel(at).unwrap());
                    if touched {
                        assert_eq!(after, COVER_ARGB, "pixel {x},{y} survived under {cover:?}");
                    } else {
                        assert_eq!(after, before, "pixel {x},{y} changed outside {cover:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn many_covers_together_leave_no_original_pixel_under_any_of_them() {
        let original = distinct(40, 30);
        let covers = [
            PicRect::new(0.5, 0.5, 3.2, 3.2),
            PicRect::new(10.0, 10.0, 20.0, 12.0),
            PicRect::new(19.9, 11.9, 30.1, 25.5),
            PicRect::new(-50.0, 28.4, 90.0, 99.0),
        ];
        let out = cover_up(&original, &covers).unwrap();
        let covered = |x: i32, y: i32| {
            let (px, py) = (x as f32, y as f32);
            covers
                .iter()
                .any(|c| c.left < px + 1.0 && c.right > px && c.top < py + 1.0 && c.bottom > py)
        };
        for y in 0..30 {
            for x in 0..40 {
                let at = PxPoint::new(x, y);
                let after = out.pixel(at).unwrap();
                assert_eq!(covered(x, y), after == COVER_ARGB, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn a_cover_is_always_fully_opaque() {
        assert_eq!(COVER_ARGB >> 24, 0xFF);
        let see_through = Picture::new(PxSize::new(2, 1), vec![0x0012_3456, 0x8000_0000]).unwrap();
        let out = cover_up(&see_through, &[PicRect::new(0.0, 0.0, 2.0, 1.0)]).unwrap();
        assert_eq!(out.argb(), [COVER_ARGB, COVER_ARGB]);
    }

    #[test]
    fn without_a_cover_the_pixels_are_shared_not_copied() {
        let p = distinct(4, 4);
        let out = cover_up(&p, &[]).unwrap();
        assert!(std::ptr::eq(p.argb().as_ptr(), out.argb().as_ptr()));
        let missed = cover_up(&p, &[PicRect::new(10.0, 10.0, 20.0, 20.0)]).unwrap();
        assert!(std::ptr::eq(p.argb().as_ptr(), missed.argb().as_ptr()));
    }

    #[test]
    fn odd_numbers_cannot_break_it_and_only_ever_cover_more() {
        let p = distinct(5, 5);
        let nan = PicRect::new(f32::NAN, f32::NAN, f32::NAN, f32::NAN);
        let out = cover_up(&p, &[nan]).unwrap();
        assert!(out.argb().iter().all(|v| *v == COVER_ARGB));
        let huge = cover_up(&p, &[PicRect::new(f32::MIN, f32::MIN, f32::MAX, f32::MAX)]).unwrap();
        assert!(huge.argb().iter().all(|v| *v == COVER_ARGB));
    }
}

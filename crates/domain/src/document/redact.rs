//! Hiding private data for good. A cover is not a layer to be drawn: its pixels are gone from the picture.

use super::geom::PicRect;
use super::mark::Swatch;
use crate::geometry::PxRect;
use crate::picture::Picture;

/// What a covered pixel becomes: the design's ink, fully opaque, so nothing drawn later can show through.
pub const COVER_ARGB: u32 = Swatch::INK_ARGB;

/// Copies the part `kept` of `picture` to `rows`, one by one from the top. Every pixel a cover touches,
/// even by a sliver, arrives as solid `COVER_ARGB`.
///
/// Edges round outward and are worked out on the whole picture, so no edge of a crop can leave a covered
/// pixel behind.
pub(super) fn copy_covered<'a>(
    picture: &Picture,
    covers: &[PicRect],
    kept: PxRect,
    rows: impl Iterator<Item = &'a mut [u32]>,
) {
    let covered: Vec<PxRect> = covers
        .iter()
        .filter_map(|c| c.pixels_within(picture.size()))
        .collect();
    let (Ok(start), Ok(width)) = (usize::try_from(kept.x), usize::try_from(kept.w)) else {
        return;
    };
    // Which pixel of a row the column is. Those before the row count as its first.
    let column = |x: i32| usize::try_from(x - kept.x).unwrap_or(0);
    for (y, row) in (kept.y..kept.bottom()).zip(rows) {
        let original = picture.row(y).iter().skip(start).take(width);
        for (to, from) in row.iter_mut().zip(original) {
            *to = *from;
        }
        // No other row is read before this one is safe.
        for area in covered.iter().filter(|a| (a.y..a.bottom()).contains(&y)) {
            let hidden = row.iter_mut().take(column(area.right()));
            hidden.skip(column(area.x)).for_each(|p| *p = COVER_ARGB);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::PicPoint;
    use crate::geometry::{PxPoint, PxSize};

    /// The part `kept` with everything under the covers gone, as a picture of its own.
    fn kept_part(picture: &Picture, covers: &[PicRect], kept: PxRect) -> Picture {
        let mut pixels = vec![0; kept.size().area().unwrap()];
        let rows = pixels.chunks_exact_mut(kept.w as usize);
        copy_covered(picture, covers, kept, rows);
        Picture::new(kept.size(), pixels).unwrap()
    }

    fn cover_up(picture: &Picture, covers: &[PicRect]) -> Picture {
        let size = picture.size();
        kept_part(picture, covers, PxRect::new(0, 0, size.w, size.h))
    }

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
            let out = cover_up(&original, &[cover]);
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
        let out = cover_up(&original, &covers);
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
        let out = cover_up(&see_through, &[PicRect::new(0.0, 0.0, 2.0, 1.0)]);
        assert_eq!(out.argb(), [COVER_ARGB, COVER_ARGB]);
    }

    #[test]
    fn a_crop_cuts_the_picture_but_never_moves_a_cover() {
        let original = distinct(23, 17);
        let mut dice = Dice(0x1234_5678_9ABC_DEF1);
        for _ in 0..500 {
            let mut corner = || PicPoint::new(dice.edge(-8.0, 31.0), dice.edge(-8.0, 25.0));
            let covers = [(); 3].map(|()| PicRect::between(corner(), corner()));
            let whole = cover_up(&original, &covers);
            let (x, y) = ((dice.next() % 20) as i32, (dice.next() % 14) as i32);
            let (w, h) = (
                (dice.next() % (23 - x as u64)) as i32 + 1,
                (dice.next() % (17 - y as u64)) as i32 + 1,
            );
            let part = kept_part(&original, &covers, PxRect::new(x, y, w, h));
            for (px, py) in (0..h).flat_map(|py| (0..w).map(move |px| (px, py))) {
                let there = whole.pixel(PxPoint::new(x + px, y + py));
                assert_eq!(part.pixel(PxPoint::new(px, py)), there, "{px},{py}");
            }
        }
    }

    #[test]
    fn odd_numbers_cannot_break_it_and_only_ever_cover_more() {
        let p = distinct(5, 5);
        let nan = PicRect::new(f32::NAN, f32::NAN, f32::NAN, f32::NAN);
        let out = cover_up(&p, &[nan]);
        assert!(out.argb().iter().all(|v| *v == COVER_ARGB));
        let huge = cover_up(&p, &[PicRect::new(f32::MIN, f32::MIN, f32::MAX, f32::MAX)]);
        assert!(huge.argb().iter().all(|v| *v == COVER_ARGB));
    }
}

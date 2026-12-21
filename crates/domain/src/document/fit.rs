//! Where the finished picture stands on the screen, and which part of the picture a screen pixel shows.
//! A picture that is too long to be read as a whole keeps its width and scrolls.

use super::Document;
use super::geom::PicPoint;
use crate::geometry::{PxPoint, PxRect, PxSize};

/// So many times as high as it is wide, a picture is higher than any screen: one that stands on its side is
/// 1.78 times as high. Those are always shown as a whole.
const LONG_FROM: f32 = 1.9;
/// A long picture scrolls if showing all of it would leave less than this of the size that its width alone
/// allows. Down to here people can still read it.
const READABLE: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Screen pixels per picture pixel.
    zoom: f32,
    /// The finished picture, backdrop included. Only a long one is partly out of sight.
    sheet: PxRect,
    /// The part of it that people see.
    seen: PxRect,
    /// The picture itself.
    image: PxRect,
    kept: PxRect,
}

impl Fit {
    /// How much larger than life a small picture is shown at most in a window of its usual size.
    /// Whole steps keep its pixels sharp.
    pub const LARGEST: f32 = 2.0;

    /// As large as `room` allows and in the middle of it. A picture that fits is never blurred: it is
    /// shown pixel for pixel, or twice as large if even that fits. A long one is as wide as `room`
    /// allows, and its upper end is in sight.
    pub fn new(document: &Document, room: PxRect) -> Self {
        Self::up_to(document, room, Self::LARGEST)
    }

    /// As `new`, but a small picture may grow to `largest` times its size.
    pub fn up_to(document: &Document, room: PxRect, largest: f32) -> Self {
        let kept = document.crop();
        let padding = document.padding();
        let whole = |side: i32| side.max(1) as f32 + 2.0 * padding as f32;
        let across = room.w as f32 / whole(kept.w);
        let is_long = is_long(kept.size(), room.size());
        let most = if is_long {
            across.min(1.0)
        } else {
            across.min(room.h as f32 / whole(kept.h))
        };
        let zoom = if most >= 1.0 {
            most.min(largest.max(1.0)).floor()
        } else {
            most.max(f32::EPSILON)
        };
        let side = |v: f32| ((v * zoom).round() as i32).max(1);
        let pad = (padding as f32 * zoom).round() as i32;
        let image = PxSize::new(side(kept.w as f32), side(kept.h as f32));
        let sheet = PxSize::new(image.w + 2 * pad, image.h + 2 * pad);
        let h = if is_long { room.h } else { sheet.h };
        let corner = PxPoint::new(room.x + (room.w - sheet.w) / 2, room.y + (room.h - h) / 2);
        Self {
            zoom,
            sheet: PxRect::new(corner.x, corner.y, sheet.w, sheet.h),
            seen: PxRect::new(corner.x, corner.y, sheet.w, h),
            image: PxRect::new(corner.x + pad, corner.y + pad, image.w, image.h),
            kept,
        }
    }

    /// The same picture scrolled down by so many screen pixels, but not past its end. These are whole
    /// pixels, so that the picture and what is drawn on it move by exactly as much.
    pub fn scrolled(self, down: i32) -> Self {
        let up = -down.clamp(0, self.scroll_most());
        let top = self.seen.y + up;
        Self {
            sheet: PxRect {
                y: top,
                ..self.sheet
            },
            image: self.image.offset(0, top - self.sheet.y),
            ..self
        }
    }

    /// How far down it is scrolled.
    pub fn scroll(&self) -> i32 {
        self.seen.y - self.sheet.y
    }

    /// How far down it can be scrolled. Nothing, if all of it is in sight.
    pub fn scroll_most(&self) -> i32 {
        self.sheet.h - self.seen.h
    }

    /// Only a part of it is in sight.
    pub fn is_long(&self) -> bool {
        self.scroll_most() > 0
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn sheet(&self) -> PxRect {
        self.sheet
    }

    pub fn seen(&self) -> PxRect {
        self.seen
    }

    pub fn image(&self) -> PxRect {
        self.image
    }

    /// The spot on the picture under a screen pixel. Beside the picture it is the nearest edge, so
    /// that a drag can start or end outside. Beside what people see of a long one it is the nearest
    /// spot that they see.
    pub fn to_picture(&self, at: PxPoint) -> PicPoint {
        let part = |at: i32, from: i32, kept: i32, length: i32| {
            let into = (at - from) as f32 + 0.5;
            kept as f32 + (into / self.zoom).clamp(0.0, length as f32)
        };
        // One pixel further on both sides, or nobody could reach the edges of the picture itself.
        let y = at.y.clamp(self.seen.y - 1, self.seen.bottom());
        PicPoint::new(
            part(at.x, self.image.x, self.kept.x, self.kept.w),
            part(y, self.image.y, self.kept.y, self.kept.h),
        )
    }

    /// Where a spot of the picture is on the screen.
    pub fn to_screen(&self, p: PicPoint) -> PicPoint {
        PicPoint::new(
            self.image.x as f32 + (p.x - self.kept.x as f32) * self.zoom,
            self.image.y as f32 + (p.y - self.kept.y as f32) * self.zoom,
        )
    }
}

/// Whether people scroll through a picture of this size instead of seeing all of it in `room`. The
/// backdrop does not count, so it comes and goes without changing that.
fn is_long(picture: PxSize, room: PxSize) -> bool {
    let share = |room: i32, side: i32| room as f32 / side.max(1) as f32;
    let (across, down) = (share(room.w, picture.w), share(room.h, picture.h));
    picture.h as f32 > LONG_FROM * picture.w as f32 && down < READABLE * across.min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Swatch;
    use crate::picture::Picture;

    fn document(w: i32, h: i32) -> Document {
        let size = PxSize::new(w, h);
        Document::new(Picture::new(size, vec![0; (w * h) as usize]).unwrap())
    }

    const ROOM: PxRect = PxRect::new(100, 50, 1000, 600);

    #[test]
    fn a_picture_that_fits_is_shown_pixel_for_pixel() {
        let fit = Fit::new(&document(800, 500), ROOM);
        assert_eq!(fit.zoom(), 1.0);
        assert_eq!(fit.image(), PxRect::new(200, 100, 800, 500));
        assert_eq!(fit.sheet(), fit.image());
    }

    #[test]
    fn a_tiny_one_is_doubled_but_never_more() {
        let fit = Fit::new(&document(40, 20), ROOM);
        assert_eq!((fit.zoom(), fit.image().w), (2.0, 80));
    }

    #[test]
    fn a_window_that_fills_the_screen_lets_a_tiny_one_grow_further_in_whole_steps() {
        let room = PxRect::new(100, 50, 1900, 1000);
        let fit = Fit::up_to(&document(300, 200), room, 4.0);
        assert_eq!(
            (fit.zoom(), fit.image().size()),
            (4.0, PxSize::new(1200, 800))
        );
        // As large as it fits, and never blurred.
        let fit = Fit::up_to(&document(600, 400), room, 4.0);
        assert_eq!(fit.zoom(), 2.0);
        assert!(fit.sheet().w <= room.w && fit.sheet().h <= room.h);
        assert_eq!(
            Fit::up_to(&document(40, 20), ROOM, 2.0),
            Fit::new(&document(40, 20), ROOM)
        );
    }

    #[test]
    fn a_large_one_shrinks_until_all_of_it_shows() {
        let fit = Fit::new(&document(4000, 1000), ROOM);
        assert_eq!(fit.zoom(), 0.25);
        assert_eq!(fit.image(), PxRect::new(100, 225, 1000, 250));
    }

    #[test]
    fn the_backdrop_takes_its_share_of_the_room() {
        let plain = document(800, 500).at_density(2.0);
        let with = plain.with_background(Some(Swatch::Orange)).unwrap();
        let fit = Fit::new(&with, ROOM);
        assert!(fit.zoom() < 1.0);
        assert!(fit.sheet().h <= 600 && fit.sheet().w <= 1000);
        assert!(fit.image().x > fit.sheet().x);
    }

    #[test]
    fn a_spot_goes_to_the_screen_and_back() {
        let cropped = document(400, 300)
            .with_crop(Some(PxRect::new(100, 50, 200, 100)))
            .unwrap();
        let fit = Fit::new(&cropped, ROOM);
        let first = fit.image().origin();
        let spot = fit.to_picture(first);
        assert_eq!(spot, PicPoint::new(100.25, 50.25));
        let back = fit.to_screen(spot);
        assert_eq!(
            back,
            PicPoint::new(first.x as f32 + 0.5, first.y as f32 + 0.5)
        );
    }

    /// What people saw before there were long pictures.
    fn all_of_it(size: PxSize, room: PxRect) -> f32 {
        let share = |room: i32, side: i32| room as f32 / side as f32;
        share(room.w, size.w).min(share(room.h, size.h))
    }

    #[test]
    fn whole_screens_are_shown_as_a_whole_in_any_window() {
        let screens = [
            (1920, 1080),
            (1920, 1200),
            (3440, 1440),
            (1080, 1920),
            (1200, 1920),
            (1440, 2560),
            (2160, 3840),
        ];
        let rooms = [(1700, 866), (1004, 462), (2400, 1130), (3600, 1900)];
        for (w, h) in screens {
            for (room_w, room_h) in rooms {
                let room = PxRect::new(92, 78, room_w, room_h);
                let fit = Fit::new(&document(w, h), room);
                assert!(!fit.is_long() && fit.seen() == fit.sheet(), "{w} x {h}");
                let zoom = all_of_it(PxSize::new(w, h), room);
                assert_eq!(fit.zoom(), zoom.min(1.0), "{w} x {h}");
            }
        }
    }

    #[test]
    fn a_picture_is_long_only_if_nobody_could_read_all_of_it_at_once() {
        let is_long = |w, h| Fit::new(&document(w, h), ROOM).is_long();
        assert!(is_long(1200, 20_000));
        // Two pages of a whole window.
        assert!(is_long(1900, 4000));
        // High, but there is still something to read.
        assert!(!is_long(400, 1300));
        assert!(is_long(400, 1400));
        // As wide as it is high, it is no better with more room below.
        assert!(!is_long(4000, 4000));
    }

    #[test]
    fn a_long_one_is_as_wide_as_there_is_room_and_never_larger_than_life() {
        let wide = Fit::new(&document(2000, 9000), ROOM);
        assert_eq!((wide.zoom(), wide.seen()), (0.5, ROOM));
        assert_eq!(wide.sheet(), PxRect::new(100, 50, 1000, 4500));
        let narrow = Fit::new(&document(300, 9000), ROOM);
        assert_eq!(narrow.zoom(), 1.0);
        assert_eq!(narrow.seen(), PxRect::new(450, 50, 300, 600));
        assert_eq!(narrow.scroll_most(), 9000 - 600);
    }

    #[test]
    fn the_backdrop_never_decides_whether_a_picture_is_long() {
        for h in (1200..1500).step_by(10) {
            let plain = document(400, h).at_density(2.0);
            let with = plain.with_background(Some(Swatch::Orange)).unwrap();
            let is_long = |document| Fit::new(document, ROOM).is_long();
            assert_eq!(is_long(&plain), is_long(&with), "{h}");
        }
    }

    #[test]
    fn scrolling_stops_at_both_ends_and_leaves_short_pictures_alone() {
        let fit = Fit::new(&document(2000, 9000), ROOM);
        assert_eq!(fit.scrolled(-5), fit);
        let end = fit.scrolled(i32::MAX);
        assert_eq!((end.scroll(), end.seen()), (4500 - 600, ROOM));
        assert_eq!(end.sheet().bottom(), ROOM.bottom());
        // It does not add up.
        assert_eq!(fit.scrolled(700).scrolled(300), fit.scrolled(300));
        let short = Fit::new(&document(800, 500), ROOM);
        assert_eq!(short.scrolled(100), short);
    }

    #[test]
    fn a_spot_goes_to_the_screen_and_back_however_far_it_is_scrolled() {
        let plain = document(1300, 9000).at_density(1.5);
        let with = plain.with_background(Some(Swatch::Orange)).unwrap();
        for document in [plain, with] {
            let top = Fit::new(&document, ROOM);
            assert!(top.zoom() < 1.0);
            for down in [0, 1, 333, 4000, top.scroll_most()] {
                let fit = top.scrolled(down);
                for (x, y) in [(150, 130), (600, 333), (1000, 560)] {
                    let back = fit.to_screen(fit.to_picture(PxPoint::new(x, y)));
                    let off = (back.x - x as f32 - 0.5).hypot(back.y - y as f32 - 0.5);
                    assert!(off < 0.01, "{down}: {off}");
                }
                // What is drawn on the picture moves by exactly as much as the picture.
                let spot = PicPoint::new(700.0, 4321.0);
                let moved = top.to_screen(spot).y - fit.to_screen(spot).y;
                assert!((moved - down as f32).abs() < 0.01, "{down}: {moved}");
            }
        }
    }

    #[test]
    fn nobody_gets_hold_of_rows_that_are_out_of_sight() {
        let top = Fit::new(&document(1000, 9000), ROOM);
        let row = |fit: Fit, y| fit.to_picture(PxPoint::new(300, y)).y;
        let middle = top.scrolled(3000);
        assert_eq!((row(middle, -900), row(middle, 9000)), (2999.5, 3600.5));
        // At the ends, all of the picture is within reach.
        assert_eq!(row(top, 0), 0.0);
        assert_eq!(row(top.scrolled(i32::MAX), 9000), 9000.0);
    }

    #[test]
    fn beside_the_picture_counts_as_its_edge() {
        let fit = Fit::new(&document(800, 500), ROOM);
        assert_eq!(
            fit.to_picture(PxPoint::new(-9000, -9000)),
            PicPoint::new(0.0, 0.0)
        );
        assert_eq!(
            fit.to_picture(PxPoint::new(9000, 9000)),
            PicPoint::new(800.0, 500.0)
        );
    }
}

//! Where the finished picture stands on the screen, and which part of the picture a screen pixel shows.

use super::Document;
use super::geom::PicPoint;
use crate::geometry::{PxPoint, PxRect, PxSize};

/// How much larger than life a small picture is shown at most. Whole steps keep its pixels sharp.
const LARGEST: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Screen pixels per picture pixel.
    zoom: f32,
    /// The finished picture, backdrop included.
    sheet: PxRect,
    /// The picture itself.
    image: PxRect,
    kept: PxRect,
}

impl Fit {
    /// As large as `room` allows and in the middle of it. A picture that fits is never blurred: it is
    /// shown pixel for pixel, or twice as large if even that fits.
    pub fn new(document: &Document, room: PxRect) -> Self {
        let kept = document.crop();
        let padding = document.padding();
        let whole = |side: i32| side.max(1) as f32 + 2.0 * padding as f32;
        let most = (room.w as f32 / whole(kept.w)).min(room.h as f32 / whole(kept.h));
        let zoom = if most >= 1.0 {
            most.min(LARGEST).floor()
        } else {
            most.max(f32::EPSILON)
        };
        let side = |v: f32| ((v * zoom).round() as i32).max(1);
        let pad = (padding as f32 * zoom).round() as i32;
        let image = PxSize::new(side(kept.w as f32), side(kept.h as f32));
        let sheet = PxSize::new(image.w + 2 * pad, image.h + 2 * pad);
        let corner = PxPoint::new(
            room.x + (room.w - sheet.w) / 2,
            room.y + (room.h - sheet.h) / 2,
        );
        Self {
            zoom,
            sheet: PxRect::new(corner.x, corner.y, sheet.w, sheet.h),
            image: PxRect::new(corner.x + pad, corner.y + pad, image.w, image.h),
            kept,
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn sheet(&self) -> PxRect {
        self.sheet
    }

    pub fn image(&self) -> PxRect {
        self.image
    }

    /// The spot on the picture under a screen pixel. Beside the picture it is the nearest edge, so
    /// that a drag can start or end outside.
    pub fn to_picture(&self, at: PxPoint) -> PicPoint {
        let part = |at: i32, from: i32, kept: i32, length: i32| {
            let into = (at - from) as f32 + 0.5;
            kept as f32 + (into / self.zoom).clamp(0.0, length as f32)
        };
        PicPoint::new(
            part(at.x, self.image.x, self.kept.x, self.kept.w),
            part(at.y, self.image.y, self.kept.y, self.kept.h),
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

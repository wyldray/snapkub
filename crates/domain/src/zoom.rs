//! How large a pinned picture is shown.

use crate::{geometry::PxSize, scaling};

const LEAST: f32 = 0.3;
const MOST: f32 = 2.0;
/// One notch of the wheel, or one press of a button.
const STEP: f32 = 1.1;
/// So close to full size that people mean full size, where every pixel is sharp.
const NEARLY_FULL: f32 = 0.03;
/// A picture as large as the screen would hide everything, so it starts at this share of it.
const START_SHARE: f32 = 0.75;
/// Nothing gets larger than this many screens, whatever the factor says.
const LARGEST_IN_SCREENS: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    picture: PxSize,
    factor: f32,
    least: f32,
    most: f32,
}

impl Zoom {
    /// Pixel for pixel if that fits in `room`, the free part of a screen. Smaller otherwise.
    pub fn new(picture: PxSize, room: PxSize) -> Self {
        let fits = picture.w < room.w && picture.h < room.h;
        let factor = if fits {
            1.0
        } else {
            let part = |side: i32| (side as f32 * START_SHARE) as i32;
            let size = scaling::fit(picture, PxSize::new(part(room.w), part(room.h)));
            (size.w as f32 / picture.w.max(1) as f32).max(size.h as f32 / picture.h.max(1) as f32)
        };
        let area = |size: PxSize| size.w.max(1) as f32 * size.h.max(1) as f32;
        let largest = (LARGEST_IN_SCREENS * area(room) / area(picture)).sqrt();
        Self {
            picture,
            factor,
            least: LEAST.min(factor),
            most: MOST.min(largest).max(factor),
        }
    }

    pub fn size(&self) -> PxSize {
        let side = |v: i32| ((v as f32 * self.factor).round() as i32).max(1);
        PxSize::new(side(self.picture.w), side(self.picture.h))
    }

    pub fn percent(&self) -> i32 {
        (self.factor * 100.0).round() as i32
    }

    pub fn can_grow(&self) -> bool {
        self.factor < self.most
    }

    pub fn can_shrink(&self) -> bool {
        self.factor > self.least
    }

    /// Larger for more than zero notches, smaller for less.
    pub fn turn(&mut self, notches: f32) {
        if notches.is_finite() {
            self.set(self.factor * STEP.powf(notches));
        }
    }

    /// As much larger or smaller as `other`, which another picture has.
    pub fn follow(&mut self, other: &Self) {
        self.set(other.factor);
    }

    pub fn to_full_size(&mut self) {
        self.set(1.0);
    }

    fn set(&mut self, factor: f32) {
        let nearly = (factor - 1.0).abs() < NEARLY_FULL;
        self.factor = if nearly { 1.0 } else { factor }.clamp(self.least, self.most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: PxSize = PxSize::new(2560, 1392);

    #[test]
    fn small_pictures_start_pixel_for_pixel() {
        let zoom = Zoom::new(PxSize::new(901, 601), ROOM);
        assert_eq!(zoom.size(), PxSize::new(901, 601));
        assert_eq!(zoom.percent(), 100);
    }

    #[test]
    fn a_picture_of_the_whole_screen_leaves_room_around_it() {
        let zoom = Zoom::new(PxSize::new(2560, 1440), ROOM);
        assert_eq!(zoom.size(), PxSize::new(1856, 1044));
    }

    #[test]
    fn there_and_back_again_is_full_size() {
        let mut zoom = Zoom::new(PxSize::new(901, 601), ROOM);
        for notches in [1.0, 1.0, -1.0, -1.0, -1.0, 1.0] {
            zoom.turn(notches);
        }
        assert_eq!(zoom.percent(), 100);
        assert_eq!(zoom.size(), PxSize::new(901, 601));
    }

    #[test]
    fn another_picture_takes_over_how_large_the_first_was() {
        let mut first = Zoom::new(PxSize::new(901, 601), ROOM);
        first.turn(-2.0);
        let mut second = Zoom::new(PxSize::new(400, 300), ROOM);
        second.follow(&first);
        assert_eq!(second.percent(), first.percent());
        let mut same = Zoom::new(PxSize::new(901, 601), ROOM);
        same.follow(&first);
        assert_eq!(same.size(), first.size());
    }

    #[test]
    fn it_stops_at_both_ends() {
        let mut zoom = Zoom::new(PxSize::new(400, 300), ROOM);
        zoom.turn(50.0);
        assert_eq!((zoom.percent(), zoom.can_grow()), (200, false));
        zoom.turn(-90.0);
        assert_eq!((zoom.percent(), zoom.can_shrink()), (30, false));
        zoom.turn(f32::NAN);
        assert_eq!(zoom.percent(), 30);
    }

    #[test]
    fn huge_pictures_never_fill_the_memory() {
        for picture in [PxSize::new(10_000, 10_000), PxSize::new(40_000, 2), ROOM] {
            let mut zoom = Zoom::new(picture, ROOM);
            zoom.turn(1000.0);
            let size = zoom.size();
            let area = i64::from(size.w) * i64::from(size.h);
            assert!(area <= 2 * 2560 * 1392 + 20_000, "{size:?}");
        }
    }

    #[test]
    fn nothing_is_ever_empty() {
        let mut zoom = Zoom::new(PxSize::new(1, 1), ROOM);
        zoom.turn(-100.0);
        assert_eq!(zoom.size(), PxSize::new(1, 1));
    }
}

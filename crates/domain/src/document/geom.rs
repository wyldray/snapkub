//! Points and boxes in picture pixels with fractions, which marks need and `geometry` does not have.

use crate::geometry::{PxRect, PxSize};

/// Pixel numbers beyond this are nonsense for a picture; keeping them small keeps sums from overflowing.
const FAR: i64 = 1 << 29;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PicPoint {
    pub x: f32,
    pub y: f32,
}

/// A box stored by its four edges, so no edge is ever worked out by adding a width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PicRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub centre: PicPoint,
    pub radius: f32,
}

impl PicPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
}

impl PicRect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The whole picture.
    pub fn of_size(size: PxSize) -> Self {
        Self::new(0.0, 0.0, size.w.max(0) as f32, size.h.max(0) as f32)
    }

    /// The box between two corners, whichever way they were dragged.
    pub fn between(a: PicPoint, b: PicPoint) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    pub fn is_finite(self) -> bool {
        self.left.is_finite()
            && self.top.is_finite()
            && self.right.is_finite()
            && self.bottom.is_finite()
    }

    pub fn contains(self, p: PicPoint) -> bool {
        p.x >= self.left && p.x <= self.right && p.y >= self.top && p.y <= self.bottom
    }

    pub fn moved(self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.left + dx,
            self.top + dy,
            self.right + dx,
            self.bottom + dy,
        )
    }

    pub fn grow(self, by: f32) -> Self {
        Self::new(
            self.left - by,
            self.top - by,
            self.right + by,
            self.bottom + by,
        )
    }

    pub fn union(self, other: Self) -> Self {
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }

    /// The nearest point inside the box. Written with `max`/`min` because `clamp` panics on odd limits.
    pub fn clamp_point(self, p: PicPoint) -> PicPoint {
        PicPoint::new(
            p.x.max(self.left).min(self.right),
            p.y.max(self.top).min(self.bottom),
        )
    }

    /// The box with each edge pulled inside `area`.
    pub fn clamp_within(self, area: Self) -> Self {
        Self::between(
            area.clamp_point(PicPoint::new(self.left, self.top)),
            area.clamp_point(PicPoint::new(self.right, self.bottom)),
        )
    }

    /// Whole pixels that hold the box, rounding every edge away from the middle. For repainting.
    pub fn pixels(self) -> PxRect {
        let [left, top, right, bottom] = self.outward();
        rect_from_edges(left, top, right, bottom)
    }

    /// Like `pixels`, but only the part that lies on a picture of this size.
    pub fn pixels_within(self, size: PxSize) -> Option<PxRect> {
        let [left, top, right, bottom] = self.outward();
        let rect = rect_from_edges(
            left.max(0),
            top.max(0),
            right.min(i64::from(size.w)),
            bottom.min(i64::from(size.h)),
        );
        (!rect.is_empty()).then_some(rect)
    }

    /// Floor of the near edges and ceiling of the far ones. Worked in `f64`, where every `f32` is exact.
    /// An edge that is not a number reaches as far as it can, so a cover with one would hide too much, never too little.
    fn outward(self) -> [i64; 4] {
        let edge = |v: f32, round: fn(f64) -> f64, if_nan: i64| {
            if v.is_nan() {
                return if_nan;
            }
            (round(f64::from(v)) as i64).clamp(-FAR, FAR)
        };
        [
            edge(self.left, f64::floor, -FAR),
            edge(self.top, f64::floor, -FAR),
            edge(self.right, f64::ceil, FAR),
            edge(self.bottom, f64::ceil, FAR),
        ]
    }
}

fn rect_from_edges(left: i64, top: i64, right: i64, bottom: i64) -> PxRect {
    // The edges are within +-FAR, so the differences fit.
    let side = |near: i64, far: i64| i32::try_from(far - near).unwrap_or(0);
    PxRect::new(
        i32::try_from(left).unwrap_or(0),
        i32::try_from(top).unwrap_or(0),
        side(left, right),
        side(top, bottom),
    )
}

/// How far a point is from the segment `a`-`b`, which may be a single point.
pub fn distance_to_segment(p: PicPoint, a: PicPoint, b: PicPoint) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length_sq = dx * dx + dy * dy;
    if length_sq <= f32::EPSILON {
        return p.distance(a);
    }
    let along = (((p.x - a.x) * dx + (p.y - a.y) * dy) / length_sq).clamp(0.0, 1.0);
    p.distance(PicPoint::new(a.x + along * dx, a.y + along * dy))
}

/// How far a point is from the line a rectangle is drawn with, inside or out.
pub fn distance_to_outline(p: PicPoint, r: PicRect) -> f32 {
    let outside_x = (r.left - p.x).max(p.x - r.right).max(0.0);
    let outside_y = (r.top - p.y).max(p.y - r.bottom).max(0.0);
    if outside_x > 0.0 || outside_y > 0.0 {
        return outside_x.hypot(outside_y);
    }
    (p.x - r.left)
        .min(r.right - p.x)
        .min(p.y - r.top)
        .min(r.bottom - p.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_round_every_edge_outward_even_when_negative() {
        let r = PicRect::new(-0.2, 1.0, 2.0, 3.01);
        assert_eq!(r.pixels(), PxRect::new(-1, 1, 3, 3));
    }

    #[test]
    fn pixels_within_cuts_to_the_picture_and_drops_what_misses_it() {
        let size = PxSize::new(10, 10);
        assert_eq!(
            PicRect::new(-5.5, 8.2, 3.1, 40.0).pixels_within(size),
            Some(PxRect::new(0, 8, 4, 2))
        );
        assert_eq!(PicRect::new(10.0, 0.0, 12.0, 5.0).pixels_within(size), None);
        assert_eq!(PicRect::new(3.0, 3.0, 3.0, 9.0).pixels_within(size), None);
    }

    #[test]
    fn absurd_edges_stay_finite_and_do_not_overflow() {
        let r = PicRect::new(f32::MIN, f32::MIN, f32::MAX, f32::MAX).pixels();
        assert!(r.w > 0 && r.h > 0);
        // A missing edge reaches as far as it can instead of vanishing.
        let nan = PicRect::new(f32::NAN, 0.0, 1.0, 1.0).pixels();
        assert!(nan.x < -1_000_000 && nan.right() == 1);
    }

    #[test]
    fn clamping_never_panics_even_with_an_upside_down_area() {
        let upside_down = PicRect::new(10.0, 10.0, 0.0, 0.0);
        let p = upside_down.clamp_point(PicPoint::new(5.0, 5.0));
        assert!(p.is_finite());
    }

    #[test]
    fn distances_to_a_segment_and_to_an_outline() {
        let (a, b) = (PicPoint::new(0.0, 0.0), PicPoint::new(10.0, 0.0));
        assert_eq!(distance_to_segment(PicPoint::new(5.0, 3.0), a, b), 3.0);
        assert_eq!(distance_to_segment(PicPoint::new(-4.0, 3.0), a, b), 5.0);
        assert_eq!(
            distance_to_segment(PicPoint::new(1.0, 1.0), a, a),
            2f32.sqrt()
        );
        let r = PicRect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(distance_to_outline(PicPoint::new(5.0, 2.0), r), 2.0);
        assert_eq!(distance_to_outline(PicPoint::new(13.0, 14.0), r), 5.0);
    }
}

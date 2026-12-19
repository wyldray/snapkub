//! Two kinds of coordinates that cannot be mixed up: `Px*` are real screen pixels across all
//! monitors (and can be negative), `Dip*` are design units that a monitor's `Scale` turns into pixels.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxSize {
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PxRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DipPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DipSize {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DipRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// How many real pixels one design unit takes on a monitor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale(f32);

impl PxPoint {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// The longer of the two distances, which is all a drag threshold needs.
    pub fn reach(self, other: Self) -> i32 {
        (self.x - other.x).abs().max((self.y - other.y).abs())
    }
}

impl DipSize {
    pub const fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }
}

impl PxSize {
    pub const fn new(w: i32, h: i32) -> Self {
        Self { w, h }
    }

    /// Number of pixels, or `None` when a side is not positive or the product does not fit.
    pub fn area(self) -> Option<usize> {
        let w = usize::try_from(self.w).ok().filter(|w| *w > 0)?;
        let h = usize::try_from(self.h).ok().filter(|h| *h > 0)?;
        w.checked_mul(h)
    }
}

impl PxRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// The smallest rectangle that holds both pixels.
    pub fn covering(a: PxPoint, b: PxPoint) -> Self {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs() + 1,
            (a.y - b.y).abs() + 1,
        )
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn size(self) -> PxSize {
        PxSize::new(self.w, self.h)
    }

    pub const fn origin(self) -> PxPoint {
        PxPoint::new(self.x, self.y)
    }

    pub const fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn contains(self, p: PxPoint) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let r = Self::new(
            x,
            y,
            self.right().min(other.right()) - x,
            self.bottom().min(other.bottom()) - y,
        );
        (!r.is_empty()).then_some(r)
    }

    /// The smallest rectangle around both. An empty one adds nothing.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    pub const fn grow(self, by: i32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2 * by, self.h + 2 * by)
    }

    pub const fn middle(self) -> PxPoint {
        PxPoint::new(self.x + self.w / 2, self.y + self.h / 2)
    }

    /// Grown or shrunk by `factor` while the spot `still` stays where it is.
    pub fn scaled_about(self, still: PxPoint, factor: f32) -> Self {
        let place = |v: i32, still: i32| ((v - still) as f32 * factor).round() as i32 + still;
        let (x, y) = (place(self.x, still.x), place(self.y, still.y));
        Self::new(
            x,
            y,
            (place(self.right(), still.x) - x).max(1),
            (place(self.bottom(), still.y) - y).max(1),
        )
    }

    /// At another size, while the spot `still` stays over the same part of it.
    pub fn resized_about(self, still: PxPoint, size: PxSize) -> Self {
        let place = |from: i32, still: i32, have: i32, want: i32| {
            let share = (still - from) as f32 / have.max(1) as f32;
            still - (share * want as f32).round() as i32
        };
        Self::new(
            place(self.x, still.x, self.w, size.w),
            place(self.y, still.y, self.h, size.h),
            size.w,
            size.h,
        )
    }

    /// Moved as little as needed to lie inside `room`. What does not fit sticks out at the end.
    pub fn kept_in(self, room: Self) -> Self {
        Self::new(
            self.x.min(room.right() - self.w).max(room.x),
            self.y.min(room.bottom() - self.h).max(room.y),
            self.w,
            self.h,
        )
    }

    /// Part of the way from here to `to`.
    pub fn toward(self, to: Self, share: f32) -> Self {
        let step = |a: i32, b: i32| a + ((b - a) as f32 * share).round() as i32;
        let (x, y) = (step(self.x, to.x), step(self.y, to.y));
        Self::new(
            x,
            y,
            (step(self.right(), to.right()) - x).max(1),
            (step(self.bottom(), to.bottom()) - y).max(1),
        )
    }

    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

impl DipRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn size(self) -> DipSize {
        DipSize {
            w: self.w,
            h: self.h,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn centre(self) -> DipPoint {
        DipPoint {
            x: self.x + self.w / 2.0,
            y: self.y + self.h / 2.0,
        }
    }

    pub fn contains(self, p: DipPoint) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    pub fn inset(self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.w - 2.0 * by,
            self.h - 2.0 * by,
        )
    }

    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

impl Scale {
    const BASE_DPI: f32 = 96.0;

    pub const ONE: Self = Self(1.0);

    /// Windows scales between 100% and 500%; anything else is a bad reading.
    pub fn from_dpi(dpi: u32) -> Self {
        Self((dpi as f32 / Self::BASE_DPI).clamp(1.0, 5.0))
    }

    pub fn dpi(self) -> u32 {
        (self.0 * Self::BASE_DPI).round() as u32
    }

    pub const fn factor(self) -> f32 {
        self.0
    }

    pub fn px(self, dip: f32) -> i32 {
        (dip * self.0).round() as i32
    }

    pub fn dip(self, px: i32) -> f32 {
        px as f32 / self.0
    }

    pub fn size_px(self, s: DipSize) -> PxSize {
        PxSize::new(self.px(s.w), self.px(s.h))
    }

    /// Neighbours stay neighbours: each edge is rounded on its own.
    pub fn rect_px(self, r: DipRect) -> PxRect {
        let (x, y) = (self.px(r.x), self.px(r.y));
        PxRect::new(x, y, self.px(r.right()) - x, self.px(r.bottom()) - y)
    }

    pub fn rect_dip(self, r: PxRect) -> DipRect {
        DipRect::new(self.dip(r.x), self.dip(r.y), self.dip(r.w), self.dip(r.h))
    }

    pub fn point_dip(self, p: PxPoint) -> DipPoint {
        DipPoint {
            x: self.dip(p.x),
            y: self.dip(p.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_in_any_order_and_negative_positions_make_the_same_rectangle() {
        let (a, b) = (PxPoint::new(-1823, -1440), PxPoint::new(40, -200));
        assert_eq!(
            PxRect::covering(a, b),
            PxRect::new(-1823, -1440, 1864, 1241)
        );
        assert_eq!(PxRect::covering(b, a), PxRect::covering(a, b));
    }

    #[test]
    fn edges_belong_to_one_rectangle_only() {
        let left = PxRect::new(-10, 0, 10, 10);
        let right = PxRect::new(0, 0, 10, 10);
        let p = PxPoint::new(0, 5);
        assert!(!left.contains(p) && right.contains(p));
        assert_eq!(left.intersect(right), None);
    }

    #[test]
    fn union_ignores_empty() {
        let r = PxRect::new(3, 4, 5, 6);
        assert_eq!(r.union(PxRect::default()), r);
        assert_eq!(PxRect::default().union(r), r);
    }

    #[test]
    fn area_refuses_nonsense() {
        assert_eq!(PxSize::new(0, 5).area(), None);
        assert_eq!(PxSize::new(-3, 5).area(), None);
        assert_eq!(PxSize::new(3, 5).area(), Some(15));
    }

    #[test]
    fn scale_rounds_to_whole_pixels() {
        let s = Scale::from_dpi(144);
        assert_eq!(s.px(12.0), 18);
        assert_eq!(s.px(1.5), 2);
        assert_eq!(Scale::from_dpi(0).factor(), 1.0);
    }
}

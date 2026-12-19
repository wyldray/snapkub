//! Laying pictures on top of each other.

use domain::{
    geometry::{PxPoint, PxRect, PxSize},
    rows::each_row,
};

/// A borrowed bitmap. Colours are already multiplied by their alpha.
pub struct Surface<'a> {
    pub pixels: &'a mut [u32],
    pub size: PxSize,
}

impl Surface<'_> {
    fn bounds(&self) -> PxRect {
        PxRect::new(0, 0, self.size.w, self.size.h)
    }

    /// The part of row `y` between two columns that are known to be inside.
    fn span(&mut self, x: i32, y: i32, w: i32) -> &mut [u32] {
        let start = (y * self.size.w + x) as usize;
        self.pixels
            .get_mut(start..start + w as usize)
            .unwrap_or(&mut [])
    }

    /// Takes away everything inside `part`.
    pub fn clear(&mut self, part: PxRect) {
        let Some(part) = part.intersect(self.bounds()) else {
            return;
        };
        for y in part.y..part.bottom() {
            self.span(part.x, y, part.w).fill(0);
        }
    }

    /// Lays `top` at `at`, seen at `opacity`, and only inside `clip`.
    pub fn lay(&mut self, top: &[u32], size: PxSize, at: PxPoint, clip: PxRect, opacity: f32) {
        let share = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
        let place = PxRect::new(at.x, at.y, size.w, size.h);
        let Some(part) = place
            .intersect(self.bounds())
            .and_then(|p| p.intersect(clip))
        else {
            return;
        };
        for y in part.y..part.bottom() {
            let from = ((y - at.y) * size.w + part.x - at.x) as usize;
            let Some(row) = top.get(from..from + part.w as usize) else {
                return;
            };
            for (to, p) in self.span(part.x, y, part.w).iter_mut().zip(row) {
                *to = over(*p, *to, share);
            }
        }
    }

    /// Lays an opaque picture with round corners over what is there.
    pub fn lay_round(&mut self, top: &[u32], size: PxSize, at: PxPoint, clip: PxRect, radius: f32) {
        let place = PxRect::new(at.x, at.y, size.w, size.h);
        let Some(part) = place
            .intersect(self.bounds())
            .and_then(|p| p.intersect(clip))
        else {
            return;
        };
        let radius = radius.min(size.w.min(size.h) as f32 / 2.0);
        let reach = radius.ceil() as i32;
        for y in part.y..part.bottom() {
            let from = ((y - at.y) * size.w + part.x - at.x) as usize;
            let Some(row) = top.get(from..from + part.w as usize) else {
                return;
            };
            let into =
                |v: i32, side: i32| (v.min(side - 1 - v) < reach).then(|| v.min(side - 1 - v));
            let deep = into(y - at.y, size.h);
            for ((x, to), p) in (part.x..).zip(self.span(part.x, y, part.w)).zip(row) {
                let share = match (into(x - at.x, size.w), deep) {
                    (Some(x), Some(y)) => {
                        let away = |v: i32| (radius - v as f32 - 0.5).max(0.0);
                        let cover = radius + 0.5 - away(x).hypot(away(y));
                        (cover.clamp(0.0, 1.0) * 256.0) as u32
                    }
                    _ => 256,
                };
                *to = over(*p, *to, share);
            }
        }
    }

    /// A copy of one area. Places outside repeat nothing and stay clear.
    pub fn copy(&self, r: PxRect) -> Vec<u32> {
        let mut out = vec![0; r.size().area().unwrap_or(0)];
        let Some(part) = r.intersect(self.bounds()) else {
            return out;
        };
        for y in part.y..part.bottom() {
            let from = (y * self.size.w + part.x) as usize;
            let to = ((y - r.y) * r.w + part.x - r.x) as usize;
            let n = part.w as usize;
            if let (Some(a), Some(b)) = (self.pixels.get(from..from + n), out.get_mut(to..to + n)) {
                b.copy_from_slice(a);
            }
        }
        out
    }
}

/// `top` over `under`, with `top` weakened to `share` of 256.
pub fn over(top: u32, under: u32, share: u32) -> u32 {
    let top = scale(top, share);
    match 255 - (top >> 24) {
        0 => top,
        left => top + weaken(under, left),
    }
}

/// Every channel times `share` of 255, rounded, so an opaque picture stays exactly opaque.
fn weaken(p: u32, share: u32) -> u32 {
    let part = |v: u32| {
        let v = (v & 0x00ff_00ff) * share + 0x0080_0080;
        ((v + ((v >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
    };
    part(p) | part(p >> 8) << 8
}

/// Every channel times `share` of 256, two channels at a time.
pub fn scale(p: u32, share: u32) -> u32 {
    if share >= 256 {
        return p;
    }
    let even = (((p & 0x00ff_00ff) * share) >> 8) & 0x00ff_00ff;
    let odd = (((p >> 8) & 0x00ff_00ff) * share) & 0xff00_ff00;
    even | odd
}

/// Between two pixels: `t` of 256 is how much of `b`. Two equal pixels stay exactly what they are.
fn mix(a: u32, b: u32, t: u32) -> u32 {
    const PAIR: u32 = 0x00ff_00ff;
    let part =
        |a: u32, b: u32| (((a & PAIR) * (256 - t) + (b & PAIR) * t + 0x0080_0080) >> 8) & PAIR;
    part(a, b) | part(a >> 8, b >> 8) << 8
}

/// Draws `from` over all of `to`, smoothly. Good for sizes that are close to each other and for things
/// that move; `domain::scaling` makes better pictures of things that stand still.
pub fn stretch(from: &[u32], size: PxSize, to: &mut [u32], to_size: PxSize) {
    let (w, h) = (size.w as usize, size.h as usize);
    if size.area() != Some(from.len()) || to_size.area() != Some(to.len()) {
        return;
    }
    if size == to_size {
        to.copy_from_slice(from);
        return;
    }
    // For each target column or row: the two nearest source ones, and how much of the second.
    let spot = |i: usize, from: usize, to: i32| {
        let at = (i as f32 + 0.5) * from as f32 / to as f32 - 0.5;
        let at = at.clamp(0.0, (from - 1) as f32);
        let first = at as usize;
        (
            first,
            (first + 1).min(from - 1),
            (at.fract() * 256.0) as u32,
        )
    };
    let columns: Vec<_> = (0..to_size.w as usize)
        .map(|x| spot(x, w, to_size.w))
        .collect();
    each_row(to, to_size.w as usize, |y, row| {
        let (y0, y1, down) = spot(y, h, to_size.h);
        let (Some(upper), Some(lower)) = (
            from.get(y0 * w..(y0 + 1) * w),
            from.get(y1 * w..(y1 + 1) * w),
        ) else {
            return;
        };
        for (p, (x0, x1, across)) in row.iter_mut().zip(&columns) {
            let pair = |row: &[u32]| mix(row[*x0], row[*x1], *across);
            *p = mix(pair(upper), pair(lower), down);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_covers_and_clear_leaves() {
        assert_eq!(over(0xff11_2233, 0xff44_5566, 256), 0xff11_2233);
        assert_eq!(over(0, 0xff44_5566, 256), 0xff44_5566);
        let half = over(0x8080_8080, 0xff00_0000, 256);
        assert_eq!(half >> 24, 0xff);
        assert!((0x80..=0x81).contains(&(half & 0xff)), "{half:08x}");
    }

    #[test]
    fn laying_across_the_edge_keeps_to_the_surface() {
        let mut px = vec![0xff00_0000; 9];
        let mut s = Surface {
            pixels: &mut px,
            size: PxSize::new(3, 3),
        };
        let all = PxRect::new(0, 0, 3, 3);
        let white = [0xffff_ffff; 4];
        s.lay(&white, PxSize::new(2, 2), PxPoint::new(-1, -1), all, 1.0);
        s.lay(&white, PxSize::new(2, 2), PxPoint::new(2, 2), all, 1.0);
        s.lay(&white, PxSize::new(2, 2), PxPoint::new(9, 9), all, 1.0);
        let lit: Vec<usize> = (0..9).filter(|i| px[*i] == 0xffff_ffff).collect();
        assert_eq!(lit, [0, 8]);
    }

    #[test]
    fn stretching_keeps_colours_and_sides() {
        let from = [0xffff_0000, 0xff00_00ff, 0xffff_0000, 0xff00_00ff];
        let size = PxSize::new(2, 2);
        let mut same = vec![0; 4];
        stretch(&from, size, &mut same, size);
        assert_eq!(same, from);
        let mut wide = vec![0; 8 * 3];
        stretch(&from, size, &mut wide, PxSize::new(8, 3));
        for row in wide.chunks_exact(8) {
            assert_eq!((row[0], row[7]), (0xffff_0000, 0xff00_00ff));
            assert!(row.iter().all(|p| p >> 24 == 0xff), "{row:08x?}");
        }
    }
}

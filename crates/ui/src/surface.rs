//! Laying pictures on top of each other.

use domain::geometry::{PxPoint, PxRect, PxSize};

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

/// Redraws `from` grown or shrunk around `anchor`, both bitmaps being the same size.
pub fn resize(from: &[u32], size: PxSize, anchor: PxPoint, factor: f32, to: &mut [u32]) {
    let (w, h) = (size.w as usize, size.h as usize);
    if from.len() != w * h || to.len() != w * h || factor <= 0.0 {
        return;
    }
    let source = |v: usize, a: i32| (v as f32 + 0.5 - a as f32) / factor + a as f32 - 0.5;
    let pixel = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= size.w || y >= size.h {
            return 0;
        }
        from.get(y as usize * w + x as usize).copied().unwrap_or(0)
    };
    for (y, row) in to.chunks_exact_mut(w).enumerate() {
        let sy = source(y, anchor.y);
        let (y0, fy) = (sy.floor() as i32, ((sy - sy.floor()) * 256.0) as u32);
        for (x, p) in row.iter_mut().enumerate() {
            let sx = source(x, anchor.x);
            let (x0, fx) = (sx.floor() as i32, ((sx - sx.floor()) * 256.0) as u32);
            let mix = |a, b, t| scale(a, 256 - t) + scale(b, t);
            *p = mix(
                mix(pixel(x0, y0), pixel(x0 + 1, y0), fx),
                mix(pixel(x0, y0 + 1), pixel(x0 + 1, y0 + 1), fx),
                fy,
            );
        }
    }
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
    fn resizing_by_one_changes_nothing() {
        let from: Vec<u32> = (0..12u32).map(|i| 0xff00_0000 | (i * 9)).collect();
        let mut to = vec![0; 12];
        resize(&from, PxSize::new(4, 3), PxPoint::new(1, 2), 1.0, &mut to);
        assert_eq!(from, to);
    }
}

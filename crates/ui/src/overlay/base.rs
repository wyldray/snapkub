//! The frozen screen: dim everywhere, bright where the choice is, with a frame around it.

use domain::{
    geometry::{PxPoint, PxRect, Scale},
    picture::Picture,
};

use crate::{
    surface::{over, scale},
    theme::{Colour, DIM, FRAME_HALO, SNAP, WHITE},
};

/// `1 - DIM`, as a share of 256.
const LIGHT_LEFT: u32 = ((1.0 - DIM) * 256.0) as u32;
const OPAQUE: u32 = 0xff00_0000;

/// What the frozen screens look like at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub hole: PxRect,
    pub ring: Ring,
}

/// The frame. It stays outside the hole, so it never hides a pixel that will be captured, except
/// where the hole touches the end of the screen and there is no outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub outer: PxRect,
    pub halo: i32,
    pub line: i32,
    pub dash: Option<Dash>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ink {
    Halo,
    Snap,
    White,
}

/// Orange dashes on white, in pixels along the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dash {
    pub on: f32,
    pub period: f32,
    /// How far the dashes have run.
    pub run: f32,
}

impl Ring {
    /// `bounds` is the part of the desk the frame may use.
    pub fn around(hole: PxRect, bounds: PxRect, line: f32, s: Scale, dash: Option<Dash>) -> Self {
        let (halo, line) = ((s.factor() as i32).max(1), s.px(line));
        let outer = hole.grow(line + 2 * halo);
        Self {
            outer: outer.intersect(bounds).unwrap_or(outer),
            halo,
            line,
            dash,
        }
    }

    fn width(&self) -> i32 {
        self.line + 2 * self.halo
    }

    /// The four sides, for repainting only those.
    pub fn sides(&self) -> [PxRect; 4] {
        let (o, t) = (self.outer, self.width());
        [
            PxRect::new(o.x, o.y, o.w, t),
            PxRect::new(o.x, o.bottom() - t, o.w, t),
            PxRect::new(o.x, o.y + t, t, (o.h - 2 * t).max(0)),
            PxRect::new(o.right() - t, o.y + t, t, (o.h - 2 * t).max(0)),
        ]
    }

    /// The frame's colour at a spot inside `outer`, or `None` where it is open.
    fn at(&self, p: PxPoint) -> Option<Ink> {
        let o = self.outer;
        let (left, up) = (p.x - o.x, p.y - o.y);
        let (right, down) = (o.right() - 1 - p.x, o.bottom() - 1 - p.y);
        let depth = left.min(up).min(right).min(down);
        if depth < 0 || depth >= self.width() {
            return None;
        }
        if depth < self.halo || depth >= self.halo + self.line {
            return Some(Ink::Halo);
        }
        let Some(dash) = self.dash else {
            return Some(Ink::Snap);
        };
        // Clockwise from the top left corner, like the design's outline.
        let along = if depth == up {
            left
        } else if depth == right {
            o.w + up
        } else if depth == down {
            o.w + o.h + right
        } else {
            2 * o.w + o.h + down
        };
        let phase = (along as f32 - dash.run).rem_euclid(dash.period);
        Some(if phase < dash.on {
            Ink::Snap
        } else {
            Ink::White
        })
    }
}

/// Writes one area of the desk into `out`, which holds exactly that area. `place` is where the
/// picture's screen stands.
pub fn compose(picture: &Picture, place: PxRect, look: &Look, area: PxRect, out: &mut [u32]) {
    let w = area.w.max(1) as usize;
    for (y, row) in (area.y..).zip(out.chunks_exact_mut(w)) {
        row.fill(OPAQUE);
        let Some(seen) = PxRect::new(area.x, y, area.w, 1).intersect(place) else {
            continue;
        };
        let source = picture.row(y - place.y);
        let from = (seen.x - place.x) as usize;
        let Some(source) = source.get(from..from + seen.w as usize) else {
            continue;
        };
        let row = &mut row[(seen.x - area.x) as usize..][..source.len()];
        let bright = look.hole.intersect(seen).map_or(0..0, |b| {
            (b.x - seen.x) as usize..(b.right() - seen.x) as usize
        });
        darken(&source[..bright.start], &mut row[..bright.start]);
        row[bright.clone()].copy_from_slice(&source[bright.clone()]);
        darken(&source[bright.end..], &mut row[bright.end..]);
    }
    let [halo, snap, white] = [FRAME_HALO, SNAP, WHITE].map(flat);
    for side in look.ring.sides() {
        let Some(part) = side.intersect(area) else {
            continue;
        };
        for y in part.y..part.bottom() {
            for x in part.x..part.right() {
                let i = (y - area.y) as usize * w + (x - area.x) as usize;
                if let (Some(ink), Some(p)) = (look.ring.at(PxPoint::new(x, y)), out.get_mut(i)) {
                    let top = match ink {
                        Ink::Halo => halo,
                        Ink::Snap => snap,
                        Ink::White => white,
                    };
                    *p = over(top, *p, 256);
                }
            }
        }
    }
}

fn darken(from: &[u32], to: &mut [u32]) {
    for (t, p) in to.iter_mut().zip(from) {
        *t = scale(*p, LIGHT_LEFT) | OPAQUE;
    }
}

/// A colour as a pixel, multiplied by its own alpha.
fn flat(c: Colour) -> u32 {
    let byte = |v: f32| (v * c.a * 255.0).round() as u32;
    byte(1.0) << 24 | byte(c.r) << 16 | byte(c.g) << 8 | byte(c.b)
}

/// What has to be painted again when the look changes from `a` to `b`.
pub fn changes(a: &Look, b: &Look) -> Vec<PxRect> {
    let mut all = Vec::new();
    if a.hole != b.hole {
        all.extend(without(a.hole, b.hole));
        all.extend(without(b.hole, a.hole));
    }
    if a.ring != b.ring {
        for (old, new) in a.ring.sides().into_iter().zip(b.ring.sides()) {
            // During a drag the frame moves by a few pixels, and one strip is quicker than two.
            if old.intersect(new).is_some() {
                all.push(old.union(new));
            } else {
                all.extend([old, new]);
            }
        }
    }
    all
}

/// The parts of `a` that are not in `b`.
fn without(a: PxRect, b: PxRect) -> Vec<PxRect> {
    let Some(shared) = a.intersect(b) else {
        return vec![a];
    };
    [
        PxRect::new(a.x, a.y, a.w, shared.y - a.y),
        PxRect::new(a.x, shared.bottom(), a.w, a.bottom() - shared.bottom()),
        PxRect::new(a.x, shared.y, shared.x - a.x, shared.h),
        PxRect::new(
            shared.right(),
            shared.y,
            a.right() - shared.right(),
            shared.h,
        ),
    ]
    .into_iter()
    .filter(|r| !r.is_empty())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::geometry::PxSize;

    const PLACE: PxRect = PxRect::new(-20, 10, 60, 40);

    fn picture() -> Picture {
        Picture::new(PxSize::new(60, 40), vec![0xffc8_6432; 2400]).unwrap()
    }

    fn look(hole: PxRect) -> Look {
        Look {
            hole,
            ring: Ring::around(hole, PLACE, 3.0, Scale::ONE, None),
        }
    }

    fn painted(look: &Look) -> Vec<u32> {
        let mut out = vec![0; 2400];
        compose(&picture(), PLACE, look, PLACE, &mut out);
        out
    }

    #[test]
    fn the_hole_keeps_every_pixel_and_the_rest_is_dim() {
        let hole = PxRect::new(0, 25, 20, 10);
        let out = painted(&look(hole));
        for (i, p) in out.iter().enumerate() {
            let at = PxPoint::new(i as i32 % 60 - 20, i as i32 / 60 + 10);
            if hole.contains(at) {
                assert_eq!(*p, 0xffc8_6432);
            } else {
                assert!(*p != 0xffc8_6432 && *p >> 24 == 0xff);
            }
        }
        // 48% black over 0xC86432, give or take the rounding.
        let [b, g, r, _] = out[0].to_le_bytes();
        for (is, should) in [(r, 104), (g, 52), (b, 26)] {
            assert!(u8::abs_diff(is, should) <= 1, "{is} {should}");
        }
    }

    #[test]
    fn repainting_only_the_changes_gives_the_same_picture() {
        let a = look(PxRect::new(-10, 15, 20, 10));
        for hole in [
            PxRect::new(-5, 20, 30, 20),
            PxRect::new(20, 30, 5, 5),
            PLACE,
            PxRect::new(3, 18, 2, 2),
        ] {
            let b = look(hole);
            let mut out = painted(&a);
            for r in changes(&a, &b) {
                let Some(r) = r.intersect(PLACE) else {
                    continue;
                };
                let mut part = vec![0; r.size().area().unwrap()];
                compose(&picture(), PLACE, &b, r, &mut part);
                for (i, p) in part.iter().enumerate() {
                    let (x, y) = (i as i32 % r.w + r.x, i as i32 / r.w + r.y);
                    out[((y - PLACE.y) * 60 + x - PLACE.x) as usize] = *p;
                }
            }
            assert!(out == painted(&b), "{hole:?}");
        }
    }

    #[test]
    fn a_whole_screen_still_shows_its_frame() {
        let l = look(PLACE);
        assert_eq!(l.ring.outer, PLACE);
        assert_eq!(painted(&l)[60 * 2 + 2], flat(SNAP));
    }

    #[test]
    fn places_off_the_screen_are_black() {
        let mut out = vec![7; 16];
        let area = PxRect::new(-24, 10, 4, 4);
        compose(&picture(), PLACE, &look(PLACE), area, &mut out);
        assert!(out.iter().all(|p| *p == OPAQUE));
    }
}

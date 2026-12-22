//! The pictures of a video: how large they are, what they may cost, and their colours as a video
//! keeps them.

use crate::geometry::PxSize;

pub const FRAMES_PER_SECOND: u32 = 30;
/// Smaller than this is no video, and some encoders refuse it.
pub const LEAST_SIDE: i32 = 48;
/// What the encoder of Windows takes, for a screen that lies down and for one that stands up.
const LONGEST_SIDE: i32 = 4096;
const SHORTEST_LONG_SIDE: i32 = 2304;

/// The size of the video for this part of a screen. Its colours are kept for blocks of two by two, so
/// both sides are even, and one row or column may be left out. `None` when the part is too small.
pub fn film_size(area: PxSize) -> Option<PxSize> {
    if area.w < LEAST_SIDE || area.h < LEAST_SIDE {
        return None;
    }
    let (long, short) = (area.w.max(area.h), area.w.min(area.h));
    // The side that is furthest over its limit decides.
    let (have, most) = if i64::from(long) * i64::from(SHORTEST_LONG_SIDE)
        >= i64::from(short) * i64::from(LONGEST_SIDE)
    {
        (long, LONGEST_SIDE)
    } else {
        (short, SHORTEST_LONG_SIDE)
    };
    let side = |v: i32| {
        let v = if have > most {
            // Both factors fit in 32 bits, and the result is not larger than `v`.
            (i64::from(v) * i64::from(most) / i64::from(have)) as i32
        } else {
            v
        };
        (v & !1).max(LEAST_SIDE)
    };
    Some(PxSize::new(side(area.w), side(area.h)))
}

/// Bits per second that a video of this size may take on average while much is moving.
///
/// Edges of letters are what costs, and the number of edges grows with the number of pixels: a ninth
/// of a bit for each pixel of each frame keeps small text sharp while it scrolls. A screen that stands
/// still takes far less than this.
pub fn bit_rate(film: PxSize) -> u32 {
    const LEAST: u64 = 1_000_000;
    const MOST: u64 = 40_000_000;
    let pixels = film.area().unwrap_or(0) as u64;
    let rate = pixels.saturating_mul(u64::from(FRAMES_PER_SECOND)) / 9;
    rate.clamp(LEAST, MOST) as u32
}

/// How many bytes one picture of this size takes in a video: its brightness, and then its colours in
/// pairs, for blocks of two by two. This is the layout that is called NV12.
pub fn film_bytes(film: PxSize) -> usize {
    let area = film.area().unwrap_or(0);
    area + area / 2
}

// Colours as BT.709 has them, in the range that videos use: 16 to 235 for brightness and 16 to 240 for
// the two colours. In shares of 65536.
const BRIGHT: [u32; 3] = [11_966, 40_254, 4_064];
const BLUE: [i32; 3] = [-6_596, -22_189, 28_785];
const RED: [i32; 3] = [28_785, -26_145, -2_640];
const HALF: u32 = 1 << 15;

/// Fills `out` with the picture as a video keeps it. Both sides of `film` are even. When the lengths do
/// not match, as much as there is gets done.
pub fn develop(argb: &[u32], film: PxSize, out: &mut [u8]) {
    let (Ok(w), Some(area)) = (usize::try_from(film.w), film.area()) else {
        return;
    };
    let Some((bright, colours)) = out.split_at_mut_checked(area) else {
        return;
    };
    let pairs = argb
        .chunks_exact(2 * w)
        .zip(bright.chunks_exact_mut(2 * w))
        .zip(colours.chunks_exact_mut(w));
    for ((rows, bright), colours) in pairs {
        for (y, p) in bright.iter_mut().zip(rows) {
            *y = brightness(*p);
        }
        let (above, below) = rows.split_at(w);
        let blocks = above.chunks_exact(2).zip(below.chunks_exact(2));
        for (uv, (above, below)) in colours.chunks_exact_mut(2).zip(blocks) {
            if let ([u, v], [a, b], [c, d]) = (uv, above, below) {
                [*u, *v] = colour([*a, *b, *c, *d]);
            }
        }
    }
}

fn parts(p: u32) -> [u32; 3] {
    [p >> 16 & 0xff, p >> 8 & 0xff, p & 0xff]
}

fn brightness(p: u32) -> u8 {
    let [r, g, b] = parts(p);
    let [kr, kg, kb] = BRIGHT;
    ((r * kr + g * kg + b * kb + (16 << 16) + HALF) >> 16) as u8
}

/// The colour that four pixels have together.
fn colour(four: [u32; 4]) -> [u8; 2] {
    let [mut r, mut g, mut b] = [0; 3];
    for p in four {
        let [pr, pg, pb] = parts(p);
        r += pr as i32;
        g += pg as i32;
        b += pb as i32;
    }
    let share = |[kr, kg, kb]: [i32; 3]| {
        // Four pixels, so two more bits.
        ((r * kr + g * kg + b * kb + (128 << 18) + (1 << 17)) >> 18) as u8
    };
    [share(BLUE), share(RED)]
}

/// A number that changes whenever the picture does. Two pictures that differ in one pixel never have
/// the same one, and others have it by a chance that nobody will live to see.
pub fn trace_of(argb: &[u32]) -> u64 {
    const LANES: usize = 4;
    // Odd, so that every step can be undone and no difference gets lost on the way.
    const FACTOR: u64 = 0x9E37_79B9_7F4A_7C15;
    let step = |lane: u64, v: u64| (lane ^ v).wrapping_mul(FACTOR).rotate_left(29);
    let mut lanes = [1_u64, 2, 3, 4];
    let mut blocks = argb.chunks_exact(2 * LANES);
    for block in &mut blocks {
        for (lane, pair) in lanes.iter_mut().zip(block.chunks_exact(2)) {
            if let [a, b] = pair {
                *lane = step(*lane, u64::from(*a) << 32 | u64::from(*b));
            }
        }
    }
    let rest = blocks.remainder().iter().map(|p| u64::from(*p));
    lanes.into_iter().chain(rest).fold(argb.len() as u64, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_is_even_and_no_larger_than_the_encoder_takes() {
        let size = |w, h| film_size(PxSize::new(w, h));
        assert_eq!(size(1920, 1080), Some(PxSize::new(1920, 1080)));
        assert_eq!(size(641, 361), Some(PxSize::new(640, 360)));
        assert_eq!(size(48, 49), Some(PxSize::new(48, 48)));
        assert_eq!(size(47, 500), None);
        assert_eq!(size(500, 47), None);
        assert_eq!(size(-5, 500), None);
        assert_eq!(size(5120, 2880), Some(PxSize::new(4096, 2304)));
        assert_eq!(size(2880, 5120), Some(PxSize::new(2304, 4096)));
        assert_eq!(size(5120, 1440), Some(PxSize::new(4096, 1152)));
        assert_eq!(size(3000, 3000), Some(PxSize::new(2304, 2304)));
        for (w, h) in [
            (7680, 4320),
            (i32::MAX, i32::MAX),
            (i32::MAX, 48),
            (4097, 2305),
        ] {
            let film = size(w, h).unwrap();
            assert!(film.w % 2 == 0 && film.h % 2 == 0, "{film:?}");
            assert!(film.w.max(film.h) <= 4096 && film.w.min(film.h) <= 2304);
        }
    }

    #[test]
    fn the_bit_rate_grows_with_the_size_and_has_limits() {
        assert_eq!(bit_rate(PxSize::new(48, 48)), 1_000_000);
        assert_eq!(bit_rate(PxSize::new(1920, 1080)), 6_912_000);
        assert_eq!(bit_rate(PxSize::new(i32::MAX, i32::MAX)), 40_000_000);
        assert_eq!(bit_rate(PxSize::new(0, 0)), 1_000_000);
    }

    /// Back to red, green and blue, straight from what BT.709 says.
    fn shown([y, u, v]: [u8; 3]) -> [f64; 3] {
        let y = (f64::from(y) - 16.0) / 219.0;
        let (u, v) = (
            (f64::from(u) - 128.0) / 224.0,
            (f64::from(v) - 128.0) / 224.0,
        );
        let r = y + 1.5748 * v;
        let b = y + 1.8556 * u;
        let g = (y - 0.2126 * r - 0.0722 * b) / 0.7152;
        [r * 255.0, g * 255.0, b * 255.0]
    }

    #[test]
    fn colours_come_back_as_they_were() {
        let film = PxSize::new(2, 2);
        for p in [
            0x00_0000, 0xff_ffff, 0xff_0000, 0x00_ff00, 0x00_00ff, 0xff_6413, 0x80_8080, 0x12_3456,
            0xff_ff00, 0x00_ffff, 0xff_00ff,
        ] {
            let mut out = [0; 6];
            // The top byte says nothing about the colour.
            develop(&[p, p | 0xff00_0000, p, p], film, &mut out);
            assert_eq!(out[..4], [out[0]; 4]);
            let back = shown([out[0], out[4], out[5]]);
            for (have, want) in back.iter().zip(parts(p)) {
                assert!((have - f64::from(want)).abs() < 2.5, "{p:06x}: {back:?}");
            }
        }
    }

    #[test]
    fn every_pixel_lands_in_its_place() {
        let film = PxSize::new(6, 4);
        for at in 0..24 {
            let mut argb = [0; 24];
            argb[at] = 0xffffff;
            let mut out = [0; 36];
            develop(&argb, film, &mut out);
            let lit = |r: std::ops::Range<usize>| r.filter(|i| out[*i] == 235).collect::<Vec<_>>();
            assert_eq!(lit(0..24), [at]);
            assert!(out[24..].iter().all(|c| *c == 128));
        }
        let mut argb = [0; 24];
        argb[6 * 3 + 5] = 0x0000ff;
        let mut out = [0; 36];
        develop(&argb, film, &mut out);
        let coloured = (24..36).filter(|i| out[*i] != 128).collect::<Vec<_>>();
        assert_eq!(coloured, [34, 35]);
    }

    #[test]
    fn lengths_that_do_not_match_do_no_harm() {
        develop(&[1; 7], PxSize::new(4, 4), &mut [0; 24]);
        develop(&[1; 16], PxSize::new(4, 4), &mut [0; 5]);
        develop(&[1; 16], PxSize::new(0, 4), &mut [0; 24]);
        develop(&[], PxSize::new(-4, -4), &mut []);
        assert_eq!(film_bytes(PxSize::new(4, 4)), 24);
        assert_eq!(film_bytes(PxSize::new(-4, 4)), 0);
    }

    #[test]
    fn a_change_of_one_pixel_is_always_noticed() {
        let mut argb: Vec<u32> = (0..101).map(|i| i * 77).collect();
        let before = trace_of(&argb);
        assert_eq!(before, trace_of(&argb));
        for i in 0..argb.len() {
            for bit in 0..32 {
                argb[i] ^= 1 << bit;
                assert_ne!(trace_of(&argb), before);
                argb[i] ^= 1 << bit;
            }
        }
        assert_ne!(trace_of(&argb[..100]), before);
    }
}

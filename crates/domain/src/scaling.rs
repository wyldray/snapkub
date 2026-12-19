//! Making pictures smaller or larger without losing thin lines or adding jagged edges.

use crate::{
    geometry::PxSize,
    picture::{Picture, PictureError, checked_area},
    rows::each_row,
};

/// Shares are kept as whole numbers; this one means "all of it".
const WHOLE: u32 = 1 << 14;
/// Averaging whole blocks first is many times quicker, and at this ratio nobody can see it.
const BLOCKS_FROM: i32 = 4;
/// Sixteen by sixteen full channels still fit in sixteen bits.
const LARGEST_BLOCK: i32 = 16;

/// The largest size with the same shape that fits in `room`, but never larger than the picture.
pub fn fit(picture: PxSize, room: PxSize) -> PxSize {
    let share = |have: i32, want: i32| want as f32 / have.max(1) as f32;
    let k = share(picture.w, room.w)
        .min(share(picture.h, room.h))
        .min(1.0);
    let side = |v: i32| ((v as f32 * k).round() as i32).max(1);
    PxSize::new(side(picture.w), side(picture.h))
}

/// The picture at another size. Every pixel of the original has its share in the result.
pub fn scaled(picture: &Picture, size: PxSize) -> Result<Picture, PictureError> {
    checked_area(size)?;
    let from = picture.size();
    if from == size {
        return Ok(picture.clone());
    }
    let ratio = (from.w / size.w).min(from.h / size.h);
    if ratio >= BLOCKS_FROM {
        // Leaves a factor of two or more for the exact step.
        return scaled(&in_blocks(picture, (ratio / 2).min(LARGEST_BLOCK))?, size);
    }
    // Sideways first, then down.
    let across = Shares::new(from.w, size.w);
    let w = size.w as usize;
    let mut rows = vec![0; checked_area(PxSize::new(size.w, from.h))?];
    each_row(&mut rows, w, |y, out| {
        let row = picture.row(y as i32);
        for (to, (first, shares)) in out.iter_mut().zip(across.iter()) {
            let mut sums = [WHOLE / 2; 4];
            for (p, share) in row.get(first..).unwrap_or(&[]).iter().zip(shares) {
                add(&mut sums, *p, *share);
            }
            *to = settle(sums);
        }
    });
    let down = Shares::new(from.h, size.h);
    let mut out = vec![0; checked_area(size)?];
    each_row(&mut out, w, |y, out| {
        let mut sums = vec![[WHOLE / 2; 4]; w];
        let (first, shares) = down.of(y);
        let rows = rows.get(first * w..).unwrap_or(&[]).chunks_exact(w);
        for (row, share) in rows.zip(shares).filter(|(_, share)| **share > 0) {
            for (sums, p) in sums.iter_mut().zip(row) {
                add(sums, *p, *share);
            }
        }
        for (to, sums) in out.iter_mut().zip(sums) {
            *to = settle(sums);
        }
    });
    Picture::new(size, out)
}

/// Half as wide and half as high, quickly.
pub fn halved(picture: &Picture) -> Result<Picture, PictureError> {
    in_blocks(picture, 2)
}

/// Every pixel as a block of `times` by `times`, for a close look at something small.
pub fn magnified(picture: &Picture, times: i32) -> Result<Picture, PictureError> {
    let times = times.max(1);
    let from = picture.size();
    let side = |v: i32| v.checked_mul(times).ok_or(PictureError::TooLarge);
    let size = PxSize::new(side(from.w)?, side(from.h)?);
    let mut out = vec![0; checked_area(size)?];
    each_row(&mut out, size.w as usize, |y, out| {
        let blocks = out.chunks_exact_mut(times as usize);
        for (block, p) in blocks.zip(picture.row(y as i32 / times)) {
            block.fill(*p);
        }
    });
    Picture::new(size, out)
}

/// For each target pixel: which source pixels it is made of, and how much of each.
struct Shares {
    firsts: Vec<usize>,
    width: usize,
    all: Vec<u32>,
}

impl Shares {
    fn new(from: i32, to: i32) -> Self {
        let ratio = from as f32 / to as f32;
        // Shrinking has to look at every source pixel; growing only at the two nearest.
        let reach = ratio.max(1.0);
        let width = (2.0 * reach).ceil() as usize + 1;
        let mut shares = Self {
            firsts: Vec::with_capacity(to as usize),
            width,
            all: Vec::with_capacity(to as usize * width),
        };
        for i in 0..to {
            let centre = (i as f32 + 0.5) * ratio - 0.5;
            let first = ((centre - reach).ceil() as i32).clamp(0, (from - 1).max(0));
            let weigh = |j: i32| {
                if j < from {
                    (1.0 - (j as f32 - centre).abs() / reach).max(0.0)
                } else {
                    0.0
                }
            };
            let weights: Vec<f32> = (first..).take(width).map(weigh).collect();
            let sum: f32 = weights.iter().sum::<f32>().max(1e-6);
            let start = shares.all.len();
            shares
                .all
                .extend(weights.iter().map(|w| (w / sum * WHOLE as f32) as u32));
            // Rounding must not make the picture darker.
            let given: u32 = shares.all.iter().skip(start).sum();
            if let Some(most) = shares.all.iter_mut().skip(start).max() {
                *most += WHOLE - given.min(WHOLE);
            }
            shares.firsts.push(first as usize);
        }
        shares
    }

    fn of(&self, i: usize) -> (usize, &[u32]) {
        let shares = self.all.get(i * self.width..(i + 1) * self.width);
        let first = self.firsts.get(i).copied().unwrap_or(0);
        (first, shares.unwrap_or(&[]))
    }

    fn iter(&self) -> impl Iterator<Item = (usize, &[u32])> {
        self.firsts
            .iter()
            .copied()
            .zip(self.all.chunks_exact(self.width))
    }
}

fn add(sums: &mut [u32; 4], p: u32, share: u32) {
    for (sum, channel) in sums.iter_mut().zip(p.to_le_bytes()) {
        *sum += u32::from(channel) * share;
    }
}

fn settle(sums: [u32; 4]) -> u32 {
    u32::from_le_bytes(sums.map(|s| (s / WHOLE).min(255) as u8))
}

/// Averages blocks of `n` by `n` pixels. Edges that do not fill a block are left out, which is less
/// than one pixel of the final picture.
fn in_blocks(picture: &Picture, n: i32) -> Result<Picture, PictureError> {
    const PAIR: u32 = 0x00ff_00ff;
    let size = PxSize::new(picture.size().w / n, picture.size().h / n);
    let mut out = Vec::with_capacity(checked_area(size)?);
    let (w, n) = (size.w as usize, n as usize);
    let area = (n * n) as u32;
    let mut sums = vec![[0u32; 2]; w];
    for y in 0..size.h {
        sums.fill([0; 2]);
        for row in (0..n as i32).map(|i| picture.row(y * n as i32 + i)) {
            for (sum, block) in sums.iter_mut().zip(row.chunks_exact(n)) {
                for p in block {
                    // Two channels at a time, sixteen bits for each.
                    sum[0] += p & PAIR;
                    sum[1] += (p >> 8) & PAIR;
                }
            }
        }
        let part = |pair: u32| {
            let round = |v: u32| (v + area / 2) / area;
            round(pair & 0xffff) | round(pair >> 16) << 16
        };
        out.extend(sums.iter().map(|[even, odd]| part(*even) | part(*odd) << 8));
    }
    Picture::new(size, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(w: i32, h: i32, pixel: impl Fn(i32, i32) -> u32) -> Picture {
        let argb = (0..w * h).map(|i| pixel(i % w, i / w)).collect();
        Picture::new(PxSize::new(w, h), argb).unwrap()
    }

    fn mean(p: &Picture) -> f32 {
        let sum: u64 = p.argb().iter().map(|v| u64::from(v & 0xff)).sum();
        sum as f32 / p.argb().len() as f32
    }

    #[test]
    fn a_flat_picture_stays_flat_at_any_size() {
        let flat = made(400, 300, |_, _| 0xff12_80ff);
        for (w, h) in [(399, 299), (256, 112), (40, 30), (7, 3), (1, 1), (431, 333)] {
            let out = scaled(&flat, PxSize::new(w, h)).unwrap();
            assert_eq!(out.size(), PxSize::new(w, h));
            assert!(
                out.argb().iter().all(|p| *p == 0xff12_80ff),
                "{w} x {h}: {:08x}",
                out.argb()[0]
            );
        }
    }

    #[test]
    fn thin_lines_keep_their_share_of_the_light() {
        // One white line in eight: half of them would vanish if pixels were merely picked.
        let lines = made(
            800,
            80,
            |x, _| {
                if x % 8 == 0 { 0xffff_ffff } else { 0xff00_0000 }
            },
        );
        for w in [700, 333, 100, 61] {
            let out = scaled(&lines, PxSize::new(w, w / 10)).unwrap();
            assert!(
                (mean(&out) - 255.0 / 8.0).abs() < 2.0,
                "{w}: {}",
                mean(&out)
            );
        }
    }

    #[test]
    fn left_stays_left_and_top_stays_top() {
        let p = made(200, 100, |x, y| {
            0xff00_0000 | ((x * 255 / 199) as u32) << 16 | (y * 255 / 99) as u32
        });
        let out = scaled(&p, PxSize::new(20, 10)).unwrap();
        let red = |x: usize| (out.row(5)[x] >> 16) & 0xff;
        let blue = |y: i32| out.row(y)[10] & 0xff;
        assert!((0..19).all(|x| red(x) < red(x + 1)));
        assert!((0..9).all(|y| blue(y) < blue(y + 1)));
    }

    #[test]
    fn pictures_fit_but_never_grow() {
        let room = PxSize::new(256, 112);
        assert_eq!(fit(PxSize::new(2560, 1440), room), PxSize::new(199, 112));
        assert_eq!(fit(PxSize::new(100, 40), room), PxSize::new(100, 40));
        assert_eq!(fit(PxSize::new(5000, 1), room), PxSize::new(256, 1));
    }

    #[test]
    fn impossible_sizes_are_refused() {
        let p = made(4, 4, |_, _| 0);
        assert!(scaled(&p, PxSize::new(0, 4)).is_err());
        assert!(scaled(&p, PxSize::new(1 << 20, 1 << 20)).is_err());
    }
}

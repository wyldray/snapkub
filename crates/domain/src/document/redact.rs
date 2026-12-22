//! Hiding private data for good. A cover is not a layer to be drawn: its pixels are gone from the picture.
//!
//! What is drawn in their place looks like a blur but is not one. Blurred letters can be worked out again,
//! so nothing here depends on what lies under a cover, not even on whether something does.

use super::geom::PicRect;
use crate::geometry::{PxPoint, PxRect, PxSize};
use crate::picture::Picture;

/// Where nothing around a cover can be seen.
const NEUTRAL_ARGB: u32 = 0xFFB8_B8B8;

/// How round a cover is and how far apart its streaks are, in design units.
const CORNER: f32 = 5.0;
const STREAKS_APART: f32 = 26.0;
/// No cover has more rows of streaks. A large one gets larger streaks.
const MOST_STREAKS: f32 = 12.0;
/// How many shades a row of streaks is high, and how many a cover is wide at most.
const FINENESS: f32 = 8.0;
const WIDEST: f32 = 1024.0;

/// How much of the darker or lighter colour is in the plate, and how much a streak adds.
const PLATE: f32 = 0.10;
const STREAK: f32 = 0.38;

/// How long the streaks are, in rows. They look like words, but are always these.
const WORDS: [f32; 11] = [2.4, 1.5, 3.1, 1.1, 2.0, 2.8, 1.4, 3.6, 1.8, 1.2, 2.5];
const WORDS_APART: f32 = 0.12;

/// How far from a cover its surroundings are looked at, and at how many spots on each side.
const REACH: [i32; 2] = [1, 3];
const SPOTS: i32 = 48;

/// What is drawn where a cover lies. Made from the cover's size and from what can be seen around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Veil {
    /// Whole pixels of the picture. All of them are replaced, the ones outside the round corners too.
    pub place: PxRect,
    /// The colour of the surroundings.
    pub ground: u32,
    pub corner: f32,
    /// Few and soft, to be stretched over `place`.
    pub shades: Shades,
}

/// Solid colours, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shades {
    pub size: PxSize,
    pub argb: Vec<u32>,
}

/// The pixels that covers replace: every one they touch, even by a sliver. Edges round outward and are
/// worked out on the whole picture, so no edge of a crop can leave a covered pixel behind.
pub(super) fn places(size: PxSize, covers: impl Iterator<Item = PicRect>) -> Vec<PxRect> {
    covers.filter_map(|c| c.pixels_within(size)).collect()
}

/// Copies the part `kept` of `picture` to `rows`, one by one from the top. Every pixel in one of the
/// `places` arrives in the colour that goes with it instead.
pub(super) fn copy_covered<'a>(
    picture: &Picture,
    places: &[(PxRect, u32)],
    kept: PxRect,
    rows: impl Iterator<Item = &'a mut [u32]>,
) {
    let (Ok(start), Ok(width)) = (usize::try_from(kept.x), usize::try_from(kept.w)) else {
        return;
    };
    // Which pixel of a row the column is. Those before the row count as its first.
    let column = |x: i32| usize::try_from(x - kept.x).unwrap_or(0);
    for (y, row) in (kept.y..kept.bottom()).zip(rows) {
        let original = picture.row(y).iter().skip(start).take(width);
        for (to, from) in row.iter_mut().zip(original) {
            *to = *from;
        }
        // No other row is read before this one is safe.
        let covered = places
            .iter()
            .filter(|(a, _)| (a.y..a.bottom()).contains(&y));
        for (area, ground) in covered {
            let hidden = row.iter_mut().take(column(area.right()));
            hidden.skip(column(area.x)).for_each(|p| *p = *ground);
        }
    }
}

/// The usual colour just outside `place`. Only what people can see counts: nothing under any of the
/// `covered` places and nothing outside `kept`.
pub(super) fn ground(picture: &Picture, place: PxRect, covered: &[PxRect], kept: PxRect) -> u32 {
    let near = place.grow(REACH.iter().copied().fold(0, i32::max));
    let covered: Vec<PxRect> = covered
        .iter()
        .copied()
        .filter(|c| c.intersect(near).is_some())
        .collect();
    let along = |start: i32, length: i32| {
        let count = length.clamp(1, SPOTS);
        (0..count).map(move |i| {
            let step = i64::from(length) * i64::from(2 * i + 1) / i64::from(2 * count);
            start + i32::try_from(step).unwrap_or(0)
        })
    };
    let mut parts: [Vec<u8>; 3] = Default::default();
    let mut look = |x: i32, y: i32| {
        let at = PxPoint::new(x, y);
        if !kept.contains(at) || covered.iter().any(|c| c.contains(at)) {
            return;
        }
        // What is see-through has no colour of its own.
        let seen = picture.pixel(at).map(u32::to_be_bytes);
        if let Some([0xff, colour @ ..]) = seen {
            parts.iter_mut().zip(colour).for_each(|(p, c)| p.push(c));
        }
    };
    for away in REACH {
        for x in along(place.x, place.w) {
            look(x, place.y - away);
            look(x, place.bottom() - 1 + away);
        }
        for y in along(place.y, place.h) {
            look(place.x - away, y);
            look(place.right() - 1 + away, y);
        }
    }
    // The middle one, so that a few letters beside the cover do not matter.
    let [r, g, b] = parts.map(|mut part| {
        part.sort_unstable();
        part.get(part.len() / 2).copied()
    });
    match (r, g, b) {
        (Some(r), Some(g), Some(b)) => u32::from_be_bytes([0xff, r, g, b]),
        _ => NEUTRAL_ARGB,
    }
}

impl Veil {
    pub(super) fn new(place: PxRect, ground: u32, density: f32) -> Self {
        let (w, h) = (place.w.max(1) as f32, place.h.max(1) as f32);
        let streaks = (h / (STREAKS_APART * density)).round();
        let streaks = streaks.clamp(1.0, MOST_STREAKS);
        // How high a row of streaks is, which is also the measure for everything along it.
        let pitch = h / streaks;
        let size = PxSize::new(
            (w * FINENESS / pitch).ceil().clamp(1.0, w.min(WIDEST)) as i32,
            (streaks * FINENESS).clamp(1.0, h) as i32,
        );
        let long = w / pitch;
        let mut argb = Vec::new();
        for y in 0..size.h {
            let down = (y as f32 + 0.5) / size.h as f32 * streaks;
            // Strongest in the middle of its row.
            let away = (down.fract() - 0.5) / 0.2;
            let height = (-0.5 * away * away).exp();
            let row = down as usize;
            for x in 0..size.w {
                let along = (x as f32 + 0.5) / size.w as f32 * long;
                let strength = PLATE + STREAK * height * streak(row, along, long);
                argb.push(mixed(ground, strength));
            }
        }
        Self {
            place,
            ground,
            corner: (CORNER * density).min(w.min(h) / 2.0),
            shades: Shades { size, argb },
        }
    }
}

/// How strong the streaks of a row are here, from 0 to 1. `along` is how far from its start this is and
/// `long` how long it is, in rows.
fn streak(row: usize, along: f32, long: f32) -> f32 {
    let soft = |v: f32| {
        let v = (v / 0.42).clamp(0.0, 1.0);
        v * v * (3.0 - 2.0 * v)
    };
    let edge = 0.22_f32.min(long / 8.0);
    let inner = along - edge;
    let around: f32 = WORDS.iter().map(|w| w + WORDS_APART).sum();
    let mut rest = inner.max(0.0) % around;
    let mut strength = 0.0;
    for word in WORDS
        .iter()
        .cycle()
        .skip(row * 4 % WORDS.len())
        .take(WORDS.len())
    {
        if rest < word + WORDS_APART {
            strength = soft(rest) * soft(word - rest);
            break;
        }
        rest -= word + WORDS_APART;
    }
    // Uneven, like letters.
    let uneven = 0.86 + 0.14 * (inner * 9.7 + row as f32 * 1.7).sin();
    strength * uneven * soft(2.0 * inner) * soft(2.0 * (long - edge - along))
}

/// The ground with this share of black in it, or of white where the ground is dark.
fn mixed(ground: u32, share: f32) -> u32 {
    let [_, r, g, b] = ground.to_be_bytes();
    let light = 0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b);
    let goal = if light > 110.0 { 20.0 } else { 235.0 };
    let part = |v: u8| (f32::from(v) + (goal - f32::from(v)) * share).round() as u8;
    u32::from_be_bytes([0xff, part(r), part(g), part(b)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::PicPoint;

    /// Stands for any colour that a cover may have.
    const GONE: u32 = 0xFF00_0000;

    /// The part `kept` with everything under the covers gone, as a picture of its own.
    fn kept_part(picture: &Picture, covers: &[PicRect], kept: PxRect) -> Picture {
        let mut pixels = vec![0; kept.size().area().unwrap()];
        let rows = pixels.chunks_exact_mut(kept.w as usize);
        let places = places(picture.size(), covers.iter().copied());
        let places: Vec<_> = places.into_iter().map(|p| (p, GONE)).collect();
        copy_covered(picture, &places, kept, rows);
        Picture::new(kept.size(), pixels).unwrap()
    }

    fn cover_up(picture: &Picture, covers: &[PicRect]) -> Picture {
        let size = picture.size();
        kept_part(picture, covers, PxRect::new(0, 0, size.w, size.h))
    }

    /// Every pixel is different and none equals the cover colour, so any survivor is recognisable.
    fn distinct(w: i32, h: i32) -> Picture {
        let pixels = (0..w * h).map(|i| 0xFF00_0000 | (i as u32 + 1)).collect();
        Picture::new(PxSize::new(w, h), pixels).unwrap()
    }

    /// Tiny deterministic generator, so the test needs no crate and fails the same way every time.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A number in `low..high` with plenty of fractions, sometimes landing exactly on a whole pixel.
        fn edge(&mut self, low: f32, high: f32) -> f32 {
            let unit = (self.next() % 1_000_003) as f32 / 1_000_003.0;
            let v = low + unit * (high - low);
            if self.next().is_multiple_of(5) {
                v.round()
            } else {
                v
            }
        }
    }

    #[test]
    fn nothing_that_a_cover_touches_keeps_its_original_value() {
        let (w, h) = (23, 17);
        let original = distinct(w, h);
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        for _ in 0..3_000 {
            // Reaches well outside the picture on every side, and may be a hair thin.
            let (a, b) = (dice.edge(-8.0, 31.0), dice.edge(-8.0, 31.0));
            let (c, d) = (dice.edge(-8.0, 25.0), dice.edge(-8.0, 25.0));
            let cover = PicRect::between(PicPoint::new(a, c), PicPoint::new(b, d));
            let out = cover_up(&original, &[cover]);
            assert_eq!(out.size(), original.size());
            for y in 0..h {
                for x in 0..w {
                    let (px, py) = (x as f32, y as f32);
                    // The pixel is the square px..px+1, py..py+1; a cover touches it if they overlap at all.
                    let touched = cover.left < px + 1.0
                        && cover.right > px
                        && cover.top < py + 1.0
                        && cover.bottom > py;
                    let at = PxPoint::new(x, y);
                    let (before, after) = (original.pixel(at).unwrap(), out.pixel(at).unwrap());
                    if touched {
                        assert_eq!(after, GONE, "pixel {x},{y} survived under {cover:?}");
                    } else {
                        assert_eq!(after, before, "pixel {x},{y} changed outside {cover:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn many_covers_together_leave_no_original_pixel_under_any_of_them() {
        let original = distinct(40, 30);
        let covers = [
            PicRect::new(0.5, 0.5, 3.2, 3.2),
            PicRect::new(10.0, 10.0, 20.0, 12.0),
            PicRect::new(19.9, 11.9, 30.1, 25.5),
            PicRect::new(-50.0, 28.4, 90.0, 99.0),
        ];
        let out = cover_up(&original, &covers);
        let covered = |x: i32, y: i32| {
            let (px, py) = (x as f32, y as f32);
            covers
                .iter()
                .any(|c| c.left < px + 1.0 && c.right > px && c.top < py + 1.0 && c.bottom > py)
        };
        for y in 0..30 {
            for x in 0..40 {
                let at = PxPoint::new(x, y);
                let after = out.pixel(at).unwrap();
                assert_eq!(covered(x, y), after == GONE, "pixel {x},{y}");
            }
        }
    }

    fn veil(picture: &Picture, cover: PicRect, others: &[PicRect]) -> Veil {
        let all = PxRect::new(0, 0, picture.size().w, picture.size().h);
        let covers = others.iter().copied().chain([cover]);
        let covered = places(picture.size(), covers);
        let place = cover.pixels_within(picture.size()).unwrap();
        Veil::new(place, ground(picture, place, &covered, all), 1.0)
    }

    #[test]
    fn a_cover_is_always_fully_opaque() {
        let see_through = Picture::new(PxSize::new(9, 9), vec![0x8012_3456; 81]).unwrap();
        let veil = veil(&see_through, PicRect::new(2.0, 2.0, 7.0, 7.0), &[]);
        assert_eq!(veil.ground, NEUTRAL_ARGB);
        assert!(veil.shades.argb.iter().all(|c| c >> 24 == 0xff));
    }

    #[test]
    fn what_lies_under_covers_changes_nothing_about_them() {
        let size = PxSize::new(90, 60);
        let cover = PicRect::new(20.3, 20.0, 70.0, 40.0);
        // One that touches it and one that lies just beside it.
        let others = [
            PicRect::new(60.0, 30.0, 80.5, 50.0),
            PicRect::new(16.0, 18.0, 19.5, 42.0),
        ];
        let hidden = places(size, others.into_iter().chain([cover]));
        let mut dice = Dice(0x0F1E_2D3C_4B5A_6978);
        let mut looks = (0..40).map(|_| {
            let pixels = (0..90 * 60).map(|i| {
                let at = PxPoint::new(i % 90, i / 90);
                if hidden.iter().any(|h| h.contains(at)) {
                    0xff00_0000 | dice.next() as u32
                } else {
                    0xff00_0000 | ((i as u32 * 7919) & 0x00ff_ffff)
                }
            });
            let picture = Picture::new(size, pixels.collect()).unwrap();
            veil(&picture, cover, &others)
        });
        let first = looks.next().unwrap();
        assert!(looks.all(|look| look == first));
    }

    #[test]
    fn a_cover_takes_the_colour_around_it_and_not_that_of_the_letters() {
        let size = PxSize::new(200, 60);
        // White, with a dark letter that reaches the left edge of the cover.
        let pixels = (0..200 * 60).map(|i| {
            let is_letter = (30..42).contains(&(i % 200)) && (22..36).contains(&(i / 200));
            if is_letter { 0xff10_1010 } else { 0xffff_ffff }
        });
        let picture = Picture::new(size, pixels.collect()).unwrap();
        let veil = veil(&picture, PicRect::new(40.0, 18.0, 160.0, 40.0), &[]);
        assert_eq!(veil.ground, 0xffff_ffff);
        let darkest = veil.shades.argb.iter().min().unwrap();
        let lightest = veil.shades.argb.iter().max().unwrap();
        // It can be told from the paper, and its streaks from its plate.
        assert!(*lightest < 0xffee_eeee, "{lightest:x}");
        assert!(*darkest < 0xffb0_b0b0, "{darkest:x}");
    }

    #[test]
    fn a_cover_on_dark_ground_is_lighter_than_the_ground() {
        let picture = Picture::new(PxSize::new(80, 60), vec![0xff20_2020; 80 * 60]).unwrap();
        let veil = veil(&picture, PicRect::new(10.0, 18.0, 70.0, 40.0), &[]);
        assert!(veil.shades.argb.iter().all(|c| *c > 0xff30_3030));
    }

    #[test]
    fn a_cover_of_any_size_has_few_shades() {
        for (w, h) in [(1, 1), (1, 9_000), (9_000, 1), (9_000, 9_000), (300, 24)] {
            for density in [1.0, 3.0] {
                let veil = Veil::new(PxRect::new(0, 0, w, h), 0xffff_ffff, density);
                let Shades { size, argb } = veil.shades;
                assert_eq!(size.area(), Some(argb.len()));
                assert!(size.w <= w.min(1024) && size.h <= h.min(96), "{size:?}");
                assert!(size.w > 0 && size.h > 0);
                assert!(veil.corner * 2.0 <= w.min(h) as f32);
            }
        }
    }

    #[test]
    fn a_cover_that_grows_keeps_its_first_streaks() {
        let row = |w: i32| {
            let veil = Veil::new(PxRect::new(0, 0, w, 24), 0xffff_ffff, 1.0);
            let Shades { size, argb } = veil.shades;
            let start = (size.h / 2 * size.w) as usize;
            argb[start..start + 30].to_vec()
        };
        assert_eq!(row(240), row(480));
    }

    #[test]
    fn a_crop_cuts_the_picture_but_never_moves_a_cover() {
        let original = distinct(23, 17);
        let mut dice = Dice(0x1234_5678_9ABC_DEF1);
        for _ in 0..500 {
            let mut corner = || PicPoint::new(dice.edge(-8.0, 31.0), dice.edge(-8.0, 25.0));
            let covers = [(); 3].map(|()| PicRect::between(corner(), corner()));
            let whole = cover_up(&original, &covers);
            let (x, y) = ((dice.next() % 20) as i32, (dice.next() % 14) as i32);
            let (w, h) = (
                (dice.next() % (23 - x as u64)) as i32 + 1,
                (dice.next() % (17 - y as u64)) as i32 + 1,
            );
            let part = kept_part(&original, &covers, PxRect::new(x, y, w, h));
            for (px, py) in (0..h).flat_map(|py| (0..w).map(move |px| (px, py))) {
                let there = whole.pixel(PxPoint::new(x + px, y + py));
                assert_eq!(part.pixel(PxPoint::new(px, py)), there, "{px},{py}");
            }
        }
    }

    #[test]
    fn odd_numbers_cannot_break_it_and_only_ever_cover_more() {
        let p = distinct(5, 5);
        let nan = PicRect::new(f32::NAN, f32::NAN, f32::NAN, f32::NAN);
        let out = cover_up(&p, &[nan]);
        assert!(out.argb().iter().all(|v| *v == GONE));
        let huge = cover_up(&p, &[PicRect::new(f32::MIN, f32::MIN, f32::MAX, f32::MAX)]);
        assert!(huge.argb().iter().all(|v| *v == GONE));
    }
}

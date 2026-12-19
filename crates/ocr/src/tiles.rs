//! Cuts a picture into overlapping tiles for the detector, and joins the boxes of a line that two
//! tiles saw. The detector's memory depends on the tile, not on the picture.

use crate::shape::{Bounds, Quad, order_corners, smallest_rectangle};

/// No picture takes more tiles than this, so the time stays bounded. A picture that would need
/// more is looked at a little smaller.
pub const MAX_TILES: usize = 1024;

/// The shipped detector squeezes a picture until its long side is this many pixels.
const SHIPPED_LONG_SIDE: f64 = 1280.0;
const SHIPPED_ENLARGE_LIMIT: f64 = 4.0;

/// The white margin round the picture, so text at the edge has something to stand against.
const MARGIN_SHARE: f64 = 0.05;
const MARGIN_LEAST: i64 = 8;
const MARGIN_MOST: i64 = 32;

/// The detector wants sizes in steps of this.
const STEP: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileSettings {
    /// Detector pixels per picture pixel for pictures too big to enlarge.
    pub scale: f32,
    /// How far a small picture may be enlarged, aiming for the shipped long side of 1280.
    pub enlarge_limit: f32,
    pub tile_width: usize,
    pub tile_height: usize,
    /// How far neighbouring tiles overlap, in detector pixels.
    pub overlap: usize,
}

/// Where the tiles are. All tiles have one size, so the detector is prepared once.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub scale: f32,
    pub margin: i64,
    pub tile_width: usize,
    pub tile_height: usize,
    /// The top left of every tile, in detector pixels counted from the margin's corner.
    pub origins: Vec<(i64, i64)>,
}

fn round_up(value: i64, step: usize) -> i64 {
    let step = step as i64;
    (value + step - 1) / step * step
}

/// How many tiles of `tile` cover `extent`, each starting `tile - overlap` after the last.
fn tiles_along(extent: i64, tile: usize, overlap: usize) -> usize {
    let tile = tile as i64;
    if extent <= tile {
        return 1;
    }
    let step = (tile - overlap as i64).max(1);
    ((extent - tile + step - 1) / step + 1) as usize
}

/// Where the tiles start along one side. The last one is moved back to end at the side's end.
fn origins_along(extent: i64, tile: usize, overlap: usize) -> Vec<i64> {
    let count = tiles_along(extent, tile, overlap);
    let step = (tile as i64 - overlap as i64).max(1);
    let mut origins: Vec<i64> = (0..count as i64 - 1).map(|n| n * step).collect();
    origins.push((extent - tile as i64).max(0));
    origins
}

pub fn plan(width: usize, height: usize, settings: &TileSettings) -> Plan {
    let shorter = width.min(height) as f64;
    let margin = ((shorter * MARGIN_SHARE) as i64).clamp(MARGIN_LEAST, MARGIN_MOST);
    let padded_width = width as f64 + 2.0 * margin as f64;
    let padded_height = height as f64 + 2.0 * margin as f64;
    let fit = (SHIPPED_LONG_SIDE / padded_width.max(padded_height)).min(SHIPPED_ENLARGE_LIMIT);
    let mut scale = f64::from(settings.scale).max(fit.min(f64::from(settings.enlarge_limit)));
    let tile_width_limit = settings.tile_width.max(STEP);
    let tile_height_limit = settings.tile_height.max(STEP);
    let overlap = settings
        .overlap
        .min(tile_width_limit.min(tile_height_limit) / 2);
    for _ in 0..64 {
        let enlarged_width = (padded_width * scale).ceil() as i64;
        let enlarged_height = (padded_height * scale).ceil() as i64;
        let tile_width =
            tile_width_limit.min(round_up(enlarged_width, STEP).max(STEP as i64) as usize);
        let tile_height =
            tile_height_limit.min(round_up(enlarged_height, STEP).max(STEP as i64) as usize);
        let across = tiles_along(enlarged_width, tile_width, overlap);
        let down = tiles_along(enlarged_height, tile_height, overlap);
        if across.checked_mul(down).is_some_and(|n| n <= MAX_TILES) {
            let rows = origins_along(enlarged_height, tile_height, overlap);
            let columns = origins_along(enlarged_width, tile_width, overlap);
            let origins = rows
                .iter()
                .flat_map(|top| columns.iter().map(move |left| (*left, *top)))
                .collect();
            return Plan {
                scale: scale as f32,
                margin,
                tile_width,
                tile_height,
                origins,
            };
        }
        scale *= 0.85;
    }
    // Unreachable in practice: by now the whole picture is a speck.
    Plan {
        scale: scale as f32,
        margin,
        tile_width: STEP,
        tile_height: STEP,
        origins: vec![(0, 0)],
    }
}

/// A box that one tile found, and which tile it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub quad: Quad,
    pub tile: usize,
}

struct Groups {
    parent: Vec<usize>,
}

impl Groups {
    fn new(count: usize) -> Self {
        Self {
            parent: (0..count).collect(),
        }
    }

    fn root(&mut self, mut item: usize) -> usize {
        // Walk up, then point everything on the way straight at the root.
        let mut top = item;
        while let Some(&up) = self.parent.get(top) {
            if up == top {
                break;
            }
            top = up;
        }
        while let Some(up) = self.parent.get_mut(item) {
            if *up == top {
                break;
            }
            item = std::mem::replace(up, top);
        }
        top
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        // The earlier box stays the root, so groups keep the order of their first member.
        let (keep, drop) = (a.min(b), a.max(b));
        if let Some(parent) = self.parent.get_mut(drop) {
            *parent = keep;
        }
    }
}

/// Two boxes are the same line seen twice when they overlap, or nearly touch, along the line, and
/// cover mostly the same rows.
fn same_line(a: &Bounds, b: &Bounds) -> bool {
    let shorter = a.height().min(b.height());
    let gap = a.left.max(b.left) - a.right.min(b.right);
    let shared_rows = a.bottom.min(b.bottom) - a.top.max(b.top);
    gap <= 0.3 * shorter && shared_rows >= 0.5 * shorter && shorter > 0.0
}

/// Joins the boxes that different tiles found of one line. Boxes from one tile are never joined
/// to each other: the detector already decided they are separate. The result keeps the order of
/// the first box of each group.
pub fn join(found: &[Found]) -> Vec<Quad> {
    let bounds: Vec<Bounds> = found.iter().map(|f| f.quad.bounds()).collect();
    let mut by_left: Vec<usize> = (0..found.len()).collect();
    by_left.sort_by(|a, b| {
        let left = |i: &usize| bounds.get(*i).map_or(0.0, |b| b.left);
        left(a).total_cmp(&left(b))
    });
    let mut groups = Groups::new(found.len());
    for (position, &a) in by_left.iter().enumerate() {
        let Some(bounds_a) = bounds.get(a) else {
            continue;
        };
        for &b in by_left.iter().skip(position + 1) {
            let Some(bounds_b) = bounds.get(b) else {
                continue;
            };
            // Sorted by left edge: nothing further along starts closer than this one, and the
            // allowed gap is never more than a third of this box's height.
            if bounds_b.left - bounds_a.right > 0.3 * bounds_a.height() {
                break;
            }
            let different_tiles = found.get(a).map(|f| f.tile) != found.get(b).map(|f| f.tile);
            if different_tiles && same_line(bounds_a, bounds_b) {
                groups.join(a, b);
            }
        }
    }
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); found.len()];
    for index in 0..found.len() {
        let root = groups.root(index);
        if let Some(list) = members.get_mut(root) {
            list.push(index);
        }
    }
    members
        .iter()
        .filter(|list| !list.is_empty())
        .filter_map(|list| {
            let [only] = list.as_slice() else {
                let corners: Vec<_> = list
                    .iter()
                    .filter_map(|i| found.get(*i))
                    .flat_map(|f| f.quad.corners)
                    .collect();
                return smallest_rectangle(&corners).map(|r| order_corners(r.corners));
            };
            found.get(*only).map(|f| f.quad)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Point;

    fn settings() -> TileSettings {
        TileSettings {
            scale: 1.0,
            enlarge_limit: 1.0,
            tile_width: 640,
            tile_height: 640,
            overlap: 96,
        }
    }

    fn found(left: f32, top: f32, right: f32, bottom: f32, tile: usize) -> Found {
        Found {
            quad: Quad::new([
                Point::new(left, top),
                Point::new(right, top),
                Point::new(right, bottom),
                Point::new(left, bottom),
            ]),
            tile,
        }
    }

    #[test]
    fn a_small_picture_is_one_tile_sized_to_it() {
        let plan = plan(300, 200, &settings());
        assert_eq!(plan.origins, [(0, 0)]);
        assert_eq!((plan.tile_width, plan.tile_height), (320, 224));
        assert_eq!(plan.margin, 10);
    }

    #[test]
    fn a_big_picture_gets_tiles_that_overlap_and_end_at_the_edge() {
        let plan = plan(1920, 1080, &settings());
        let (width, height) = (1920 + 2 * plan.margin, 1080 + 2 * plan.margin);
        assert_eq!((plan.tile_width, plan.tile_height), (640, 640));
        let last = plan.origins.last().copied().expect("tiles");
        assert_eq!(last, (width - 640, height - 640));
        let columns: Vec<i64> = plan
            .origins
            .iter()
            .filter(|o| o.1 == 0)
            .map(|o| o.0)
            .collect();
        // Each tile starts 544 after the last, so neighbours share 96 columns, and the last
        // one is moved back to end at the edge.
        assert_eq!(columns.get(1).copied(), Some(544));
        assert!(
            columns
                .windows(2)
                .all(|w| w[1] > w[0] && w[1] - w[0] <= 544)
        );
        assert!(plan.origins.len() >= 6 && plan.origins.len() <= 12);
    }

    #[test]
    fn small_pictures_are_enlarged_as_far_as_allowed_and_no_further() {
        let mut enlarged = settings();
        enlarged.enlarge_limit = 2.0;
        assert_eq!(plan(500, 300, &enlarged).scale, 2.0);
        enlarged.enlarge_limit = 100.0;
        // The shipped rule: the long side reaches 1280 pixels, at most four times as big.
        assert_eq!(plan(100, 40, &enlarged).scale, 4.0);
    }

    #[test]
    fn the_tile_count_is_bounded_for_enormous_pictures() {
        let wide = plan(100_000, 1_000, &settings());
        assert!(wide.origins.len() <= MAX_TILES);
        assert!(wide.scale <= 1.0);
        let tall = plan(1_000, 100_000, &settings());
        assert!(tall.origins.len() <= MAX_TILES);
    }

    #[test]
    fn nonsense_settings_still_give_a_plan() {
        let nonsense = TileSettings {
            scale: 0.0,
            enlarge_limit: 0.0,
            tile_width: 0,
            tile_height: 5,
            overlap: 10_000,
        };
        let plan = plan(50, 50, &nonsense);
        assert!(!plan.origins.is_empty());
        assert!(plan.tile_width >= STEP && plan.tile_height >= STEP);
    }

    #[test]
    fn two_boxes_of_one_line_from_different_tiles_become_one() {
        let joined = join(&[
            found(10.0, 10.0, 300.0, 30.0, 0),
            found(250.0, 11.0, 600.0, 31.0, 1),
        ]);
        assert_eq!(joined.len(), 1);
        let bounds = joined[0].bounds();
        assert!((bounds.left - 10.0).abs() < 0.01 && (bounds.right - 600.0).abs() < 0.01);
        assert!((bounds.top - 10.0).abs() < 0.01 && (bounds.bottom - 31.0).abs() < 0.01);
    }

    #[test]
    fn the_same_word_in_the_overlap_of_two_tiles_is_kept_once() {
        let joined = join(&[
            found(100.0, 10.0, 160.0, 30.0, 0),
            found(101.0, 11.0, 161.0, 31.0, 1),
        ]);
        assert_eq!(joined.len(), 1);
    }

    #[test]
    fn a_sliver_of_a_cut_line_joins_the_whole_line() {
        let joined = join(&[
            found(0.0, 100.0, 400.0, 120.0, 1),
            found(50.0, 112.0, 200.0, 124.0, 0),
        ]);
        assert_eq!(joined.len(), 1);
    }

    #[test]
    fn boxes_of_one_tile_stay_apart_even_when_they_touch() {
        let joined = join(&[
            found(0.0, 10.0, 100.0, 30.0, 0),
            found(100.0, 10.0, 200.0, 30.0, 0),
        ]);
        assert_eq!(joined.len(), 2);
    }

    #[test]
    fn different_rows_and_distant_boxes_stay_apart() {
        let joined = join(&[
            found(0.0, 10.0, 300.0, 30.0, 0),
            found(0.0, 40.0, 300.0, 60.0, 1),
            found(500.0, 10.0, 600.0, 30.0, 1),
        ]);
        assert_eq!(joined.len(), 3);
    }

    #[test]
    fn a_chain_of_tiles_joins_into_one_long_line_in_order() {
        let pieces: Vec<Found> = (0..5)
            .map(|n| found(n as f32 * 400.0, 10.0, n as f32 * 400.0 + 500.0, 30.0, n))
            .collect();
        let joined = join(&pieces);
        assert_eq!(joined.len(), 1);
        assert!((joined[0].bounds().right - 2100.0).abs() < 0.01);
    }

    #[test]
    fn nothing_joins_to_nothing() {
        assert!(join(&[]).is_empty());
    }
}

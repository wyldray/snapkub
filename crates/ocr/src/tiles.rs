//! Cuts a picture into overlapping tiles for the detector, and joins the boxes of a line that two
//! tiles saw. The detector's memory depends on the tile, not on the picture.

use crate::shape::{Bounds, Point, Quad, order_corners, smallest_rectangle};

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

/// A box at least this wide compared with the widest one of its line saw as good as all of it.
const WIDE_SHARE: f32 = 0.9;

/// The tiles a box can share a line with: two each way, as the last one is moved back. More than
/// these are not remembered, so boxes that make no sense cannot take much memory or time.
const MOST_NEIGHBOURS: usize = 24;

/// A box over more rows than this is something else than rows of text run together.
const MOST_ROWS_IN_A_BRIDGE: f32 = 3.0;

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

impl Plan {
    /// How far a box in the picture is from the nearest upper or lower edge of its tile, in
    /// picture pixels. Below zero the edge cuts through it. An edge with no more picture behind it
    /// cuts nothing, so it does not count.
    pub fn clearance(&self, tile: usize, bounds: &Bounds) -> f32 {
        let (Some(&(_, top)), Some(&(_, last_top))) = (self.origins.get(tile), self.origins.last())
        else {
            return 0.0;
        };
        let in_picture = |row: i64| row as f32 / self.scale - self.margin as f32;
        let above = if top > 0 {
            bounds.top - in_picture(top)
        } else {
            f32::INFINITY
        };
        let below = if top < last_top {
            in_picture(top + self.tile_height as i64) - bounds.bottom
        } else {
            f32::INFINITY
        };
        above.min(below)
    }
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

/// A box that one tile found, and how the tile saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub quad: Quad,
    pub tile: usize,
    /// See [`Plan::clearance`].
    pub clearance: f32,
}

/// A found box with the upright box around it. The tile is copied, because it is asked for in the
/// innermost loop.
struct Seen<'a> {
    found: &'a Found,
    tile: usize,
    bounds: Bounds,
}

/// Two boxes cover mostly the same rows.
fn same_rows(a: &Bounds, b: &Bounds) -> bool {
    let shorter = a.height().min(b.height());
    let shared = a.bottom.min(b.bottom) - a.top.max(b.top);
    shared >= 0.5 * shorter && shorter > 0.0
}

/// Two boxes are the same line seen twice when they overlap, or nearly touch, along the line, and
/// cover mostly the same rows.
fn same_line(a: &Bounds, b: &Bounds) -> bool {
    let gap = a.left.max(b.left) - a.right.min(b.right);
    gap <= 0.3 * a.height().min(b.height()) && same_rows(a, b)
}

/// Calls `visit` with the places of every two boxes that different tiles found of one line.
/// `seen` must be sorted by top edge.
fn each_pair(seen: &[Seen], mut visit: impl FnMut(usize, usize)) {
    for (a, first) in seen.iter().enumerate() {
        for (b, second) in seen.iter().enumerate().skip(a + 1) {
            // Every box further on starts even lower, so none of them shares a row with this one.
            if second.bounds.top >= first.bounds.bottom {
                break;
            }
            if first.tile != second.tile && same_line(&first.bounds, &second.bounds) {
                visit(a, b);
            }
        }
    }
}

/// Which boxes lie over two rows that another tile keeps apart. The detector ran those rows
/// together, as it may do where the edge of its tile cuts through the letters.
fn bridges(seen: &[Seen]) -> Vec<bool> {
    // For each box, the first one of every other tile that it is the same line as.
    let mut met: Vec<Vec<&Seen>> = seen.iter().map(|_| Vec::new()).collect();
    let mut bridges = vec![false; seen.len()];
    each_pair(seen, |a, b| {
        for (this, other) in [(a, b), (b, a)] {
            let (Some(met), Some(other)) = (met.get_mut(this), seen.get(other)) else {
                continue;
            };
            match met.iter().find(|m| m.tile == other.tile) {
                None if met.len() < MOST_NEIGHBOURS => met.push(other),
                None => {}
                Some(first) if same_rows(&first.bounds, &other.bounds) => {}
                Some(_) => {
                    if let Some(bridge) = bridges.get_mut(this) {
                        *bridge = true;
                    }
                }
            }
        }
    });
    bridges
}

/// The boxes of one line.
#[derive(Clone, Default)]
struct Line {
    /// Boxes of this line and no other.
    members: Vec<usize>,
    /// Of the bridges that lie over this line and others, the one that reaches furthest left and
    /// the one that reaches furthest right. They only make the line longer.
    lent: Option<(usize, usize)>,
}

/// Which boxes are one line. Every box starts as a line of its own, at its own place.
struct Lines {
    line_of: Vec<usize>,
    lines: Vec<Line>,
}

impl Lines {
    fn new(count: usize) -> Self {
        let alone = |index| Line {
            members: vec![index],
            lent: None,
        };
        Self {
            line_of: (0..count).collect(),
            lines: (0..count).map(alone).collect(),
        }
    }

    fn members(&self, line: usize) -> &[usize] {
        self.lines.get(line).map_or(&[], |l| l.members.as_slice())
    }

    /// Makes one line of the lines of two boxes, unless that would put two rows of one tile
    /// together: the detector already decided they are separate.
    fn join(&mut self, seen: &[Seen], a: usize, b: usize) {
        let (Some(&a), Some(&b)) = (self.line_of.get(a), self.line_of.get(b)) else {
            return;
        };
        if a == b || self.holds_two_rows_of_one_tile(seen, a, b) {
            return;
        }
        // The shorter list moves, so no box moves more than a few times.
        let (keep, gone) = if self.members(a).len() >= self.members(b).len() {
            (a, b)
        } else {
            (b, a)
        };
        let moved = self.take(gone).members;
        for index in &moved {
            if let Some(line) = self.line_of.get_mut(*index) {
                *line = keep;
            }
        }
        if let Some(line) = self.lines.get_mut(keep) {
            line.members.extend(moved);
        }
    }

    fn holds_two_rows_of_one_tile(&self, seen: &[Seen], a: usize, b: usize) -> bool {
        let boxes = |line| self.members(line).iter().filter_map(|i| seen.get(*i));
        boxes(a).any(|x| boxes(b).any(|y| x.tile == y.tile && !same_rows(&x.bounds, &y.bounds)))
    }

    /// Gives a bridge to the line of another box. From then on it is no line of its own.
    fn lend(&mut self, seen: &[Seen], bridge: usize, to: usize) {
        let left = |index: usize| seen.get(index).map_or(0.0, |s| s.bounds.left);
        let right = |index: usize| seen.get(index).map_or(0.0, |s| s.bounds.right);
        let line = self.line_of.get(to).and_then(|l| self.lines.get_mut(*l));
        if let Some(line) = line {
            let (mut first, mut last) = line.lent.unwrap_or((bridge, bridge));
            if left(bridge) < left(first) {
                first = bridge;
            }
            if right(bridge) > right(last) {
                last = bridge;
            }
            line.lent = Some((first, last));
            self.take(bridge);
        }
    }

    fn take(&mut self, line: usize) -> Line {
        self.lines
            .get_mut(line)
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

/// The box of `lead` made longer until it reaches the ends of all the others.
///
/// A box is at most a degree or so off, but that is many pixels at the far end of a long line. So
/// every box in `clear` has a say in the slope, and wide ones far more than narrow ones.
fn stretched(lead: &Quad, clear: &[&Seen], all: &[&Seen]) -> Quad {
    let centre = lead.centre();
    // The middles of the left and the right edge, counted from the middle of the lead.
    let ends = |seen: &Seen| {
        let [top_left, top_right, bottom_right, bottom_left] = seen.found.quad.corners;
        [(top_left, bottom_left), (top_right, bottom_right)].map(|(above, below)| {
            (
                (above.x + below.x) / 2.0 - centre.x,
                (above.y + below.y) / 2.0 - centre.y,
            )
        })
    };
    let (mut run, mut rise) = (0.0, 0.0);
    for seen in clear {
        let weight = seen.bounds.width() * seen.bounds.width();
        for (x, y) in ends(seen) {
            run += weight * x * x;
            rise += weight * x * y;
        }
    }
    let length = run.hypot(rise);
    if !(length > 0.0 && length.is_finite()) {
        return *lead;
    }
    let (across, down) = (run / length, rise / length);
    let (mut start, mut end) = (0.0f32, 0.0f32);
    for (x, y) in all.iter().flat_map(|seen| ends(seen)) {
        let along = x * across + y * down;
        start = start.min(along);
        end = end.max(along);
    }
    let half = lead.left_edge() / 2.0;
    let corner = |along: f32, below: f32| {
        Point::new(
            centre.x + along * across - below * down,
            centre.y + along * down + below * across,
        )
    };
    Quad::new([
        corner(start, -half),
        corner(end, -half),
        corner(end, half),
        corner(start, half),
    ])
}

/// The box of a line from everything the tiles saw of it.
fn whole_line(members: &[&Seen], lent: &[&Seen]) -> Option<Quad> {
    if let ([only], []) = (members, lent) {
        return Some(only.found.quad);
    }
    let largest = |values: &mut dyn Iterator<Item = f32>| values.fold(f32::MIN, f32::max);
    let tallest = largest(&mut members.iter().map(|s| s.bounds.height()));
    let clearest = largest(&mut members.iter().map(|s| s.found.clearance));
    if clearest < 0.0 {
        // Every tile cut through the letters, which happens when they are taller than the
        // overlap. Only all the boxes together hold all of them.
        let corners: Vec<Point> = members.iter().flat_map(|s| s.found.quad.corners).collect();
        return smallest_rectangle(&corners).map(|r| order_corners(r.corners));
    }
    // Letters an edge cuts through, or comes close to, give a badly shaped box. A line's height
    // away from the edge is clear enough.
    let enough = (clearest.min(tallest) - tallest / 4.0).max(0.0);
    let clear: Vec<&Seen> = members
        .iter()
        .filter(|s| s.found.clearance >= enough)
        .copied()
        .collect();
    // The boxes that saw the most of the line know its rows best, and of those the one furthest
    // from the edges of its tile.
    let widest = largest(&mut clear.iter().map(|s| s.bounds.width()));
    let lead = clear
        .iter()
        .filter(|s| s.bounds.width() >= WIDE_SHARE * widest)
        .max_by(|a, b| a.found.clearance.total_cmp(&b.found.clearance))?;
    let all = [members, lent].concat();
    let covers_all = all
        .iter()
        .all(|s| s.bounds.left >= lead.bounds.left && s.bounds.right <= lead.bounds.right);
    Some(if covers_all {
        lead.found.quad
    } else {
        stretched(&lead.found.quad, &clear, &all)
    })
}

/// Puts the boxes that are one line together.
fn lines_of(seen: &[Seen]) -> Lines {
    let bridges = bridges(seen);
    let is_bridge = |index: usize| bridges.get(index).copied().unwrap_or(false);
    let mut lines = Lines::new(seen.len());
    each_pair(seen, |a, b| {
        if !is_bridge(a) && !is_bridge(b) {
            lines.join(seen, a, b);
        }
    });
    if !bridges.contains(&true) {
        return lines;
    }
    let height = |index: usize| seen.get(index).map_or(0.0, |s| s.bounds.height());
    each_pair(seen, |a, b| {
        for (bridge, other) in [(a, b), (b, a)] {
            // Something much taller than the line is not a few rows run together. It may be a
            // picture beside the text.
            if is_bridge(bridge)
                && !is_bridge(other)
                && height(bridge) <= MOST_ROWS_IN_A_BRIDGE * height(other)
            {
                lines.lend(seen, bridge, other);
            }
        }
    });
    lines
}

/// Joins the boxes that different tiles found of one line. The rows of the joined box come from
/// the tile that saw the line best, and the other boxes only make it longer. Two rows of one tile
/// never end up in one box.
///
/// In the worst case every box is held against every other one, so the time grows with the square
/// of their number. `MAX_CANDIDATES` keeps it to about a second even for boxes piled on top of
/// each other, and to a few hundredths of one for the lines of a real picture.
pub fn join(found: &[Found]) -> Vec<Quad> {
    let mut seen: Vec<Seen> = found
        .iter()
        .map(|found| Seen {
            found,
            tile: found.tile,
            bounds: found.quad.bounds(),
        })
        .collect();
    seen.sort_by(|a, b| a.bounds.top.total_cmp(&b.bounds.top));
    lines_of(&seen)
        .lines
        .iter()
        .filter(|line| !line.members.is_empty())
        .filter_map(|line| {
            let at = |index: &usize| seen.get(*index);
            let members: Vec<&Seen> = line.members.iter().filter_map(at).collect();
            let lent = line.lent.map(|(first, last)| [first, last]);
            let lent: Vec<&Seen> = lent.iter().flatten().filter_map(at).collect();
            whole_line(&members, &lent)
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

    /// An upright box far from the edges of its tile.
    fn found(left: f32, top: f32, right: f32, bottom: f32, tile: usize) -> Found {
        tilted(left, top, right, bottom, 0.0, tile)
    }

    /// The same, with the right edge `drop` lower than the left one.
    fn tilted(left: f32, top: f32, right: f32, bottom: f32, drop: f32, tile: usize) -> Found {
        Found {
            quad: Quad::new([
                Point::new(left, top),
                Point::new(right, top + drop),
                Point::new(right, bottom + drop),
                Point::new(left, bottom),
            ]),
            tile,
            clearance: 100.0,
        }
    }

    fn near_edge(found: Found, clearance: f32) -> Found {
        Found { clearance, ..found }
    }

    /// The left, top, right and bottom of each box, in whole pixels, from left to right and top
    /// to bottom.
    fn places(quads: &[Quad]) -> Vec<(i32, i32, i32, i32)> {
        let whole = |value: f32| value.round() as i32;
        let mut places: Vec<_> = quads
            .iter()
            .map(Quad::bounds)
            .map(|b| (whole(b.left), whole(b.top), whole(b.right), whole(b.bottom)))
            .collect();
        places.sort_unstable();
        places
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
        assert!((bounds.left - 10.0).abs() < 0.1 && (bounds.right - 600.0).abs() < 0.1);
        // It is as high as one of them, not as both together.
        assert!((joined[0].left_edge() - 20.0).abs() < 0.01);
        assert!(bounds.top > 9.0 && bounds.bottom < 32.0, "{bounds:?}");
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
    fn a_badly_shaped_piece_at_a_tiles_edge_adds_length_but_no_height() {
        // What two tiles said of a chat message: the second one saw only its last letters.
        let joined = join(&[
            found(286.0, 95.0, 487.0, 117.0, 0),
            found(459.0, 86.0, 499.0, 127.0, 1),
        ]);
        assert_eq!(places(&joined), [(286, 95, 499, 117)]);
    }

    #[test]
    fn a_piece_that_another_box_covers_changes_nothing() {
        let line = found(20.0, 121.0, 163.0, 142.0, 1);
        let joined = join(&[line, tilted(21.0, 123.0, 64.0, 145.0, -4.0, 0)]);
        assert_eq!(joined, [line.quad]);
    }

    #[test]
    fn the_rows_come_from_the_tile_that_does_not_cut_the_line() {
        // The upper tile ends in the middle of the letters and saw more of the line's length.
        let joined = join(&[
            near_edge(found(0.0, 100.0, 500.0, 112.0, 0), -2.0),
            near_edge(found(100.0, 101.0, 500.0, 123.0, 4), 60.0),
        ]);
        assert_eq!(places(&joined), [(0, 101, 500, 123)]);
        // When both see all of it, being further from the edge counts for nothing.
        let joined = join(&[
            near_edge(found(0.0, 100.0, 500.0, 122.0, 0), 30.0),
            near_edge(found(440.0, 98.0, 500.0, 126.0, 4), 70.0),
        ]);
        assert_eq!(places(&joined), [(0, 100, 500, 122)]);
    }

    #[test]
    fn letters_taller_than_the_overlap_are_put_together_from_all_tiles() {
        let joined = join(&[
            near_edge(found(10.0, 500.0, 600.0, 612.0, 0), -4.0),
            near_edge(found(10.0, 508.0, 600.0, 650.0, 4), -4.0),
        ]);
        assert_eq!(places(&joined), [(10, 500, 600, 650)]);
    }

    #[test]
    fn two_rows_of_one_tile_are_never_joined_through_a_third_box() {
        let rows = [
            found(0.0, 10.0, 300.0, 30.0, 0),
            found(0.0, 34.0, 300.0, 54.0, 0),
        ];
        let both = [(0, 10, 300, 30), (0, 34, 300, 54)];
        let covered = found(200.0, 12.0, 300.0, 52.0, 1);
        assert_eq!(places(&join(&[rows[0], rows[1], covered])), both);
        assert_eq!(places(&join(&[covered, rows[0], rows[1]])), both);
        // One that reaches further makes both rows longer, so the rest of neither is lost.
        let longer = found(200.0, 12.0, 400.0, 52.0, 1);
        assert_eq!(
            places(&join(&[rows[0], longer, rows[1]])),
            [(0, 10, 400, 30), (0, 34, 400, 54)]
        );
    }

    #[test]
    fn two_rows_of_one_tile_are_not_joined_through_a_chain_either() {
        let joined = join(&[
            found(0.0, 10.0, 300.0, 30.0, 0),
            found(0.0, 34.0, 300.0, 54.0, 0),
            // Each shares half its rows with the next one.
            found(100.0, 18.0, 300.0, 38.0, 1),
            found(100.0, 26.0, 300.0, 46.0, 2),
        ]);
        assert_eq!(joined.len(), 2);
        assert!(joined.iter().all(|quad| quad.left_edge() < 20.5));
    }

    #[test]
    fn a_picture_beside_the_text_does_not_make_its_lines_longer() {
        let joined = join(&[
            found(0.0, 10.0, 300.0, 30.0, 0),
            found(0.0, 34.0, 300.0, 54.0, 0),
            found(295.0, 0.0, 400.0, 110.0, 1),
        ]);
        assert_eq!(
            places(&joined),
            [(0, 10, 300, 30), (0, 34, 300, 54), (295, 0, 400, 110)]
        );
    }

    #[test]
    fn a_long_tilted_line_keeps_its_slope_to_the_far_end() {
        // Five pieces of a line that drops 10 pixels in every 500, the widest one a little off.
        let mut pieces: Vec<Found> = (0..5)
            .map(|n| {
                let left = n as f32 * 400.0;
                tilted(left, left / 50.0, left + 500.0, left / 50.0 + 20.0, 10.0, n)
            })
            .collect();
        pieces[0] = tilted(0.0, 0.0, 505.0, 20.0, 13.0, 0);
        let joined = join(&pieces);
        assert_eq!(joined.len(), 1);
        let right = (joined[0].corners[1].y + joined[0].corners[2].y) / 2.0;
        assert!((right - 52.0).abs() < 4.0, "{right}");
        assert!((joined[0].left_edge() - 20.0).abs() < 0.1);
    }

    #[test]
    fn only_edges_with_more_picture_behind_them_come_near_a_box() {
        let plan = plan(1920, 1080, &settings());
        let place = |top: f32, bottom: f32| found(0.0, top, 100.0, bottom, 0).quad.bounds();
        // The first tile covers the rows from -32 to 608.
        assert_eq!(plan.clearance(0, &place(0.0, 20.0)), 588.0);
        assert_eq!(plan.clearance(0, &place(600.0, 620.0)), -12.0);
        // The last one starts at 472 and ends with the picture.
        let last = plan.origins.len() - 1;
        assert_eq!(plan.clearance(last, &place(500.0, 1080.0)), 28.0);
        assert_eq!(plan.clearance(usize::MAX, &place(0.0, 20.0)), 0.0);
        let small = super::plan(300, 200, &settings());
        assert_eq!(small.clearance(0, &place(0.0, 200.0)), f32::INFINITY);
    }

    #[test]
    fn nothing_joins_to_nothing() {
        assert!(join(&[]).is_empty());
    }
}

//! Finds lines of text: runs the detector over each tile of the picture, turns its answer into
//! boxes, and joins the boxes of a line that two tiles saw.

use crate::{
    contour::trace_borders,
    error::OcrError,
    limits::{MAX_BOXES, MAX_CANDIDATES},
    models,
    network::{Network, answer_values, blank_input, fill_input},
    raster::{Raster, Window},
    shape::{Point, Quad, mean_inside, order_corners, smallest_rectangle_of},
    tiles::{self, Found, TileSettings},
    tuning::Tuning,
};

/// An area whose pixels differ by no more than this in every channel has no text in it, so the
/// detector is not run on it.
const FLAT_TOLERANCE: i32 = 2;

/// What turns the detector's chances into boxes.
#[derive(Clone, Copy, Debug)]
pub struct BoxRules {
    pub threshold: f32,
    pub box_threshold: f32,
    pub unclip: f32,
    pub min_side: f32,
}

/// The boxes that were found, and whether a limit or a failure left some out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Boxes {
    pub quads: Vec<Quad>,
    pub is_partial: bool,
}

/// Boxes of the blobs in the detector's answer, in the answer's own pixels. `chances` holds a
/// number from 0 to 1 for each pixel, row after row. At most `limit` blobs are looked at.
pub fn boxes_from_chances(
    chances: &[f32],
    width: usize,
    height: usize,
    rules: &BoxRules,
    limit: usize,
) -> Boxes {
    let mut boxes = Boxes::default();
    if width.checked_mul(height) != Some(chances.len()) {
        return boxes;
    }
    // A chance that is not a number is not above anything, so it counts as no text.
    let map: Vec<u8> = chances
        .iter()
        .map(|c| u8::from(*c > rules.threshold))
        .collect();
    let mut pairs: Vec<(f64, f64)> = Vec::new();
    let mut seen = 0usize;
    // One blob more than the limit is asked for, to know whether there is one.
    trace_borders(&map, width, height, limit.saturating_add(1), |points| {
        seen += 1;
        if seen > limit {
            boxes.is_partial = true;
            return;
        }
        pairs.clear();
        pairs.extend(points.iter().map(|(x, y)| (f64::from(*x), f64::from(*y))));
        if let Some(quad) = box_of_blob(&pairs, chances, width, height, rules) {
            boxes.quads.push(quad);
        }
    });
    boxes
}

/// False when either side is not a number, so a damaged answer is never taken for a good one.
fn at_least(value: f32, bound: f32) -> bool {
    value >= bound
}

fn box_of_blob(
    points: &[(f64, f64)],
    chances: &[f32],
    width: usize,
    height: usize,
    rules: &BoxRules,
) -> Option<Quad> {
    let rectangle = smallest_rectangle_of(points)?;
    if !at_least(rectangle.short_side(), rules.min_side) {
        return None;
    }
    let quad = order_corners(rectangle.corners);
    if !at_least(
        mean_inside(chances, width, height, &quad),
        rules.box_threshold,
    ) {
        return None;
    }
    grow(&quad, rules)
}

/// Moves every side out by area times `unclip` over perimeter. The detector draws a line's
/// blob tighter than the line, and this gives the edges back.
fn grow(quad: &Quad, rules: &BoxRules) -> Option<Quad> {
    let [top_left, top_right, bottom_right, bottom_left] = quad.corners;
    let (across, down) = (quad.top_edge(), quad.left_edge());
    if !(across > 0.0 && down > 0.0) {
        return None;
    }
    let distance = across * down * rules.unclip / (2.0 * (across + down));
    if !at_least(across.min(down) + 2.0 * distance, rules.min_side + 2.0) {
        return None;
    }
    let along = Point::new(
        (top_right.x - top_left.x) / across * distance,
        (top_right.y - top_left.y) / across * distance,
    );
    let below = Point::new(
        (bottom_left.x - top_left.x) / down * distance,
        (bottom_left.y - top_left.y) / down * distance,
    );
    let moved = |corner: Point, sign_along: f32, sign_below: f32| {
        Point::new(
            corner.x + sign_along * along.x + sign_below * below.x,
            corner.y + sign_along * along.y + sign_below * below.y,
        )
    };
    Some(order_corners([
        moved(top_left, -1.0, -1.0),
        moved(top_right, 1.0, -1.0),
        moved(bottom_right, 1.0, 1.0),
        moved(bottom_left, -1.0, 1.0),
    ]))
}

/// Finds the boxes of all lines in the picture, in the picture's pixels, from top to bottom.
/// The detector is loaded when a tile needs it and gone again when this returns.
pub fn detect(raster: &Raster, tuning: &Tuning) -> Result<Boxes, OcrError> {
    let (width, height) = (raster.width(), raster.height());
    let plan = tiles::plan(
        width,
        height,
        &TileSettings {
            scale: tuning.scale,
            enlarge_limit: tuning.enlarge_limit,
            tile_width: tuning.tile_width,
            tile_height: tuning.tile_height,
            overlap: tuning.overlap,
        },
    );
    let rules = BoxRules {
        threshold: tuning.threshold,
        box_threshold: tuning.box_threshold,
        unclip: tuning.unclip,
        min_side: tuning.min_side,
    };
    let mut network: Option<Network> = None;
    let mut found: Vec<Found> = Vec::new();
    let mut is_partial = false;
    let (mut attempted, mut failed) = (0usize, 0usize);
    for (tile, &(left, top)) in plan.origins.iter().enumerate() {
        let window = Window {
            left,
            top,
            width: plan.tile_width,
            height: plan.tile_height,
            scale: plan.scale,
            margin: plan.margin,
        };
        if raster.is_flat(window.source_area(), FLAT_TOLERANCE) {
            continue;
        }
        if found.len() >= MAX_CANDIDATES {
            is_partial = true;
            break;
        }
        if network.is_none() {
            network = Some(Network::load(
                models::DETECTOR,
                [
                    Some(1),
                    Some(3),
                    Some(plan.tile_height),
                    Some(plan.tile_width),
                ],
            )?);
        }
        let Some(loaded) = network.as_ref() else {
            continue;
        };
        attempted += 1;
        // A tile that fails is skipped. The others may still hold the text.
        match run_tile(loaded, raster, &window, &rules) {
            Ok(boxes) => {
                is_partial |= boxes.is_partial;
                found.extend(boxes.quads.into_iter().map(|quad| Found {
                    quad,
                    tile,
                    clearance: plan.clearance(tile, &quad.bounds()),
                }));
            }
            Err(_) => failed += 1,
        }
    }
    if attempted > 0 && failed == attempted {
        return Err(OcrError::Run);
    }
    is_partial |= failed > 0 || found.len() > MAX_CANDIDATES;
    found.truncate(MAX_CANDIDATES);
    drop(network);
    let last_x = (width - 1) as f32;
    let last_y = (height - 1) as f32;
    for item in &mut found {
        item.quad = item
            .quad
            .map(|p| Point::new(p.x.clamp(0.0, last_x), p.y.clamp(0.0, last_y)));
    }
    let mut lines: Vec<Quad> = tiles::join(&found)
        .into_iter()
        .map(|quad| taller(&quad, tuning.vertical_padding, last_y))
        .filter(|quad| {
            let bounds = quad.bounds();
            bounds.width() >= 2.0 && bounds.height() >= 2.0
        })
        .collect();
    // When there are too many, the upper ones are kept.
    lines.sort_by(|a, b| a.centre().y.total_cmp(&b.centre().y));
    is_partial |= lines.len() > MAX_BOXES;
    lines.truncate(MAX_BOXES);
    Ok(Boxes {
        quads: lines,
        is_partial,
    })
}

/// Thai marks stand above and below the letters, so a box grows in height. The two top corners
/// move up and the two bottom ones down, each by half of the extra.
fn taller(quad: &Quad, share: f32, last_y: f32) -> Quad {
    let extra = quad.left_edge().max(1.0) * share / 2.0;
    let mut corners = quad.corners;
    for (index, corner) in corners.iter_mut().enumerate() {
        let moved = if index < 2 {
            corner.y - extra
        } else {
            corner.y + extra
        };
        corner.y = moved.clamp(0.0, last_y);
    }
    Quad::new(corners)
}

fn run_tile(
    network: &Network,
    raster: &Raster,
    window: &Window,
    rules: &BoxRules,
) -> Result<Boxes, OcrError> {
    let (width, height) = (window.width, window.height);
    let mut input = blank_input(&[1, 3, height, width])?;
    fill_input(&mut input, |values| {
        raster.fill_detector_input(window, values)
    })?;
    let answer = network.run(input)?;
    let chances = answer_values(&answer, &[1, 1, height, width])?;
    let scale = f64::from(window.scale);
    let to_picture = |p: Point| {
        Point::new(
            ((window.left as f64 + f64::from(p.x) + 0.5) / scale - 0.5 - window.margin as f64)
                as f32,
            ((window.top as f64 + f64::from(p.y) + 0.5) / scale - 0.5 - window.margin as f64)
                as f32,
        )
    };
    let mut boxes = boxes_from_chances(chances, width, height, rules, MAX_BOXES);
    for quad in &mut boxes.quads {
        *quad = quad.map(to_picture);
    }
    Ok(boxes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: BoxRules = BoxRules {
        threshold: 0.2,
        box_threshold: 0.4,
        unclip: 1.4,
        min_side: 3.0,
    };

    /// A map of `width` by `height` with chance `value` in the rectangle and 0 elsewhere.
    fn map_with(
        width: usize,
        height: usize,
        area: (usize, usize, usize, usize),
        value: f32,
    ) -> Vec<f32> {
        (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                if x >= area.0 && x < area.2 && y >= area.1 && y < area.3 {
                    value
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// The boxes in a map 100 by 60.
    fn quads(chances: &[f32]) -> Vec<Quad> {
        boxes_from_chances(chances, 100, 60, &RULES, 10).quads
    }

    #[test]
    fn a_blob_becomes_a_box_grown_by_area_over_perimeter() {
        let chances = map_with(100, 60, (20, 20, 61, 31), 0.9);
        let boxes = quads(&chances);
        assert_eq!(boxes.len(), 1);
        // The blob's pixel centres span 40 by 10. Area 400, perimeter 100, so it grows by 5.6.
        let bounds = boxes[0].bounds();
        assert!((bounds.left - (20.0 - 5.6)).abs() < 0.05, "{bounds:?}");
        assert!((bounds.right - (60.0 + 5.6)).abs() < 0.05, "{bounds:?}");
        assert!((bounds.top - (20.0 - 5.6)).abs() < 0.05, "{bounds:?}");
        assert!((bounds.bottom - (30.0 + 5.6)).abs() < 0.05, "{bounds:?}");
    }

    #[test]
    fn the_corners_come_out_top_left_first() {
        let chances = map_with(100, 60, (20, 20, 61, 31), 0.9);
        let quad = quads(&chances)[0];
        assert!(quad.corners[0].x < quad.corners[1].x && quad.corners[0].y < quad.corners[3].y);
        assert!(quad.corners[2].x > quad.corners[3].x && quad.corners[2].y > quad.corners[1].y);
    }

    #[test]
    fn weak_and_tiny_blobs_are_thrown_away() {
        // Above the pixel threshold but below the box threshold.
        let weak = map_with(100, 60, (20, 20, 61, 31), 0.3);
        assert!(quads(&weak).is_empty());
        // A speck whose short side is below three pixels.
        let speck = map_with(100, 60, (20, 20, 40, 22), 0.9);
        assert!(quads(&speck).is_empty());
        // Below the pixel threshold nothing is seen at all.
        let faint = map_with(100, 60, (20, 20, 61, 31), 0.1);
        assert!(quads(&faint).is_empty());
    }

    #[test]
    fn answers_that_are_not_numbers_make_no_boxes_and_no_trouble() {
        let mut chances = map_with(100, 60, (20, 20, 61, 31), f32::NAN);
        assert!(quads(&chances).is_empty());
        chances.iter_mut().for_each(|c| *c = f32::INFINITY);
        // Everything is text: one blob that is the whole map. It must not hang or panic.
        assert!(quads(&chances).len() <= 1);
        chances.iter_mut().for_each(|c| *c = f32::NEG_INFINITY);
        assert!(quads(&chances).is_empty());
    }

    #[test]
    fn a_map_of_the_wrong_length_makes_no_boxes() {
        let boxes = boxes_from_chances(&[0.9; 10], 4, 4, &RULES, 10);
        assert_eq!(boxes, Boxes::default());
    }

    #[test]
    fn at_most_the_limit_of_blobs_are_looked_at_and_the_answer_says_so() {
        let mut chances = vec![0.0f32; 100 * 20];
        for n in 0..8 {
            for y in 5..15 {
                for x in 0..9 {
                    chances[y * 100 + n * 12 + x] = 0.9;
                }
            }
        }
        for (limit, count, is_partial) in [(100, 8, false), (8, 8, false), (3, 3, true)] {
            let boxes = boxes_from_chances(&chances, 100, 20, &RULES, limit);
            assert_eq!((boxes.quads.len(), boxes.is_partial), (count, is_partial));
        }
    }

    #[test]
    fn a_box_grows_taller_by_the_share_and_stays_inside_the_picture() {
        let quad = Quad::new([
            Point::new(10.0, 10.0),
            Point::new(60.0, 10.0),
            Point::new(60.0, 30.0),
            Point::new(10.0, 30.0),
        ]);
        let taller_quad = taller(&quad, 0.3, 100.0);
        assert!((taller_quad.corners[0].y - 7.0).abs() < 1e-4);
        assert!((taller_quad.corners[2].y - 33.0).abs() < 1e-4);
        let at_edge = taller(&quad, 5.0, 31.0);
        assert_eq!((at_edge.corners[0].y, at_edge.corners[3].y), (0.0, 31.0));
    }
}

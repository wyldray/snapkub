//! Cutting a line out of the picture and making it ready for the reader: 48 rows high, dark
//! letters on a light ground, whatever the colours of the picture were.

use crate::{
    limits::{LINE_HEIGHT, MAX_LINE_WIDTH},
    raster::{Raster, luma},
    shape::Quad,
};

/// The cut-out is made at its own size first. A box this big in pixels is cut at a smaller size
/// instead, so no box can ask for much memory.
const MAX_WORK_PIXELS: usize = 1 << 20;

/// The rows of the background are the top and bottom eighths of the line.
const BACKGROUND_ROWS: usize = LINE_HEIGHT / 6;

/// The background is smoothed along the line with a median this wide (odd).
const BACKGROUND_WINDOW: usize = LINE_HEIGHT | 1;

/// A line ready for the reader: `LINE_HEIGHT` rows of `width` grey values, row after row.
/// 255 is the page and 0 is full ink. There is no `Debug`: the pixels may be private.
pub struct Line {
    pub width: usize,
    pub pixels: Vec<u8>,
}

/// How many pixels across and down the first cut of a box has. There is no answer for a box whose
/// corners are not numbers.
fn cut_size(quad: &Quad, enlarge: f32) -> Option<(f64, f64)> {
    // Zero asks for the cut to be made at the final height straight away.
    let enlarge = if enlarge > 0.0 {
        enlarge
    } else {
        (LINE_HEIGHT as f32 / quad.height().max(1.0)).max(1.0)
    };
    let (across, down) = (
        f64::from(quad.width() * enlarge),
        f64::from(quad.height() * enlarge),
    );
    // `max` below would turn a number that is not one into 1, so this comes first.
    if !across.is_finite() || !down.is_finite() {
        return None;
    }
    Some((across.max(1.0), down.trunc().max(1.0)))
}

/// How wide the box is when its line is `LINE_HEIGHT` high.
pub fn width_for_reader(quad: &Quad, enlarge: f32) -> Option<f64> {
    cut_size(quad, enlarge).map(|(across, down)| LINE_HEIGHT as f64 * across / down)
}

/// Cuts the line out of the picture. `enlarge` is how much bigger than the picture shows it the
/// first cut is made. Lines wider than the reader allows are cut off at its limit, so they are
/// split before they come here.
pub fn cut_line(raster: &Raster, quad: &Quad, enlarge: f32) -> Option<Line> {
    let (across, down) = cut_size(quad, enlarge)?;
    let across = across.trunc();
    let rows = LINE_HEIGHT as f64;
    let widest = MAX_LINE_WIDTH as f64;
    let wanted = (rows * across / down).ceil().max(1.0);
    // Of a line that is too wide, only the part the reader can take is cut.
    let kept = if wanted > widest {
        (widest * down / rows).ceil().min(across)
    } else {
        across
    };
    let final_width = wanted.min(widest) as usize;
    let (mut work_width, mut work_height) = (kept, down);
    if work_width * work_height > MAX_WORK_PIXELS as f64 {
        let shrink = (MAX_WORK_PIXELS as f64 / (work_width * work_height)).sqrt();
        work_width = (work_width * shrink).floor().max(1.0);
        work_height = (work_height * shrink).floor().max(1.0);
    }
    let (work_columns, work_rows) = (work_width as usize, work_height as usize);
    let work = warp(
        raster,
        quad,
        (across, down),
        (kept, down),
        (work_columns, work_rows),
    );
    let resized = resize(&work, work_columns, work_rows, final_width);
    Some(Line {
        width: final_width,
        pixels: flatten(&resized, final_width),
    })
}

/// Samples the box on a grid of `columns` by `rows`. The box is `whole` pixels across and down,
/// and the grid covers its first `part` pixels.
fn warp(
    raster: &Raster,
    quad: &Quad,
    whole: (f64, f64),
    part: (f64, f64),
    grid: (usize, usize),
) -> Vec<u8> {
    let [top_left, top_right, _, bottom_left] = quad.corners;
    let (columns, rows) = grid;
    let along = (
        f64::from(top_right.x - top_left.x) / whole.0,
        f64::from(top_right.y - top_left.y) / whole.0,
    );
    let below = (
        f64::from(bottom_left.x - top_left.x) / whole.1,
        f64::from(bottom_left.y - top_left.y) / whole.1,
    );
    let (step_x, step_y) = (part.0 / columns as f64, part.1 / rows as f64);
    let mut out = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        let down = row as f64 * step_y;
        for column in 0..columns {
            let across = column as f64 * step_x;
            let x = f64::from(top_left.x) + across * along.0 + down * below.0;
            let y = f64::from(top_left.y) + across * along.1 + down * below.1;
            out.push(sample_cubic(raster, x, y));
        }
    }
    out
}

/// The weights of the four pixels round a point, `fraction` of the way from the second to the
/// third. This is the cubic that OpenCV uses.
fn cubic_weights(fraction: f64) -> [f64; 4] {
    const A: f64 = -0.75;
    let first = ((A * (fraction + 1.0) - 5.0 * A) * (fraction + 1.0) + 8.0 * A) * (fraction + 1.0)
        - 4.0 * A;
    let second = ((A + 2.0) * fraction - (A + 3.0)) * fraction * fraction + 1.0;
    let rest = 1.0 - fraction;
    let third = ((A + 2.0) * rest - (A + 3.0)) * rest * rest + 1.0;
    [first, second, third, 1.0 - first - second - third]
}

fn sample_cubic(raster: &Raster, x: f64, y: f64) -> u8 {
    if !x.is_finite() || !y.is_finite() {
        return 255;
    }
    let (floor_x, floor_y) = (x.floor(), y.floor());
    let (weights_x, weights_y) = (cubic_weights(x - floor_x), cubic_weights(y - floor_y));
    // Far outside the picture every pixel is the nearest edge one, so the clamp below is enough.
    let (left, top) = (
        floor_x.clamp(-1e9, 1e9) as i64 - 1,
        floor_y.clamp(-1e9, 1e9) as i64 - 1,
    );
    let mut total = 0.0;
    for (j, weight_y) in weights_y.iter().enumerate() {
        for (i, weight_x) in weights_x.iter().enumerate() {
            let pixel = raster.pixel_clamped(left + i as i64, top + j as i64);
            total += f64::from(luma(pixel)) * weight_x * weight_y;
        }
    }
    (total + 0.5).clamp(0.0, 255.0) as u8
}

/// Makes the cut `LINE_HEIGHT` high and `width` wide, by blending the nearest two pixels each
/// way. Like the model's training, this does not smooth when it shrinks.
fn resize(source: &[u8], columns: usize, rows: usize, width: usize) -> Vec<u8> {
    let scale_x = columns as f64 / width as f64;
    let scale_y = rows as f64 / LINE_HEIGHT as f64;
    let split = |position: f64, size: usize| -> (usize, usize, f64) {
        let position = position.max(0.0);
        let first = (position.floor() as usize).min(size.saturating_sub(1));
        let next = (first + 1).min(size.saturating_sub(1));
        let fraction = if first + 1 >= size {
            0.0
        } else {
            position - first as f64
        };
        (first, next, fraction)
    };
    let at = |column: usize, row: usize| {
        source
            .get(row * columns + column)
            .copied()
            .map_or(255.0, f64::from)
    };
    let mut out = Vec::with_capacity(width * LINE_HEIGHT);
    for y in 0..LINE_HEIGHT {
        let (row, row_next, fy) = split((y as f64 + 0.5) * scale_y - 0.5, rows);
        for x in 0..width {
            let (column, column_next, fx) = split((x as f64 + 0.5) * scale_x - 0.5, columns);
            let top = at(column, row) + (at(column_next, row) - at(column, row)) * fx;
            let bottom =
                at(column, row_next) + (at(column_next, row_next) - at(column, row_next)) * fx;
            out.push((top + (bottom - top) * fy + 0.5).clamp(0.0, 255.0) as u8);
        }
    }
    out
}

/// Turns a line of any colours into dark letters on a light ground. The ground of each column
/// is found from the first and last rows, smoothed along the line. The letters are what differs
/// from it, stretched so that nearly all the ink reaches black.
fn flatten(grey: &[u8], width: usize) -> Vec<u8> {
    let rows: Vec<&[u8]> = grey.chunks_exact(width.max(1)).collect();
    let edge_rows = rows
        .iter()
        .take(BACKGROUND_ROWS)
        .chain(rows.iter().rev().take(BACKGROUND_ROWS));
    let edges: Vec<&&[u8]> = edge_rows.collect();
    let ground: Vec<u8> = (0..width)
        .map(|x| {
            let mut column: Vec<u8> = edges.iter().filter_map(|row| row.get(x).copied()).collect();
            column.sort_unstable();
            let middle = column.len() / 2;
            let pair = (
                u32::from(column.get(middle.saturating_sub(1)).copied().unwrap_or(255)),
                u32::from(column.get(middle).copied().unwrap_or(255)),
            );
            ((pair.0 + pair.1) / 2) as u8
        })
        .collect();
    let half = BACKGROUND_WINDOW / 2;
    let smooth: Vec<u8> = (0..width)
        .map(|x| {
            let mut near: Vec<u8> = (x as isize - half as isize..=(x + half) as isize)
                .filter_map(|at| {
                    ground
                        .get(at.clamp(0, width as isize - 1) as usize)
                        .copied()
                })
                .collect();
            near.sort_unstable();
            near.get(near.len() / 2).copied().unwrap_or(255)
        })
        .collect();
    let differences: Vec<u8> = rows
        .iter()
        .flat_map(|row| row.iter().zip(&smooth))
        .map(|(g, ground)| g.abs_diff(*ground))
        .collect();
    let mut histogram = [0usize; 256];
    for d in &differences {
        if let Some(count) = histogram.get_mut(usize::from(*d)) {
            *count += 1;
        }
    }
    // The smallest difference that 98 in 100 pixels do not exceed.
    let enough = 0.98 * differences.len() as f64;
    let mut seen = 0usize;
    let reach = histogram
        .iter()
        .position(|count| {
            seen += count;
            seen as f64 >= enough
        })
        .unwrap_or(255);
    let top = (reach as f64).max(24.0);
    let gain = (255.0 / top) as f32;
    differences
        .iter()
        .map(|d| (255.0 - (f32::from(*d) * gain).clamp(0.0, 255.0)) as u8)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Point;
    use domain::{geometry::PxSize, picture::Picture};

    /// A picture of `background` with a `ink` rectangle at `area` (left, top, right, bottom).
    fn picture(
        width: i32,
        height: i32,
        background: u32,
        ink: u32,
        area: (i32, i32, i32, i32),
    ) -> Picture {
        let argb = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                let inside = x >= area.0 && x < area.2 && y >= area.1 && y < area.3;
                if inside { ink } else { background }
            })
            .collect();
        Picture::new(PxSize::new(width, height), argb).expect("a picture")
    }

    fn quad(left: f32, top: f32, right: f32, bottom: f32) -> Quad {
        Quad::new([
            Point::new(left, top),
            Point::new(right, top),
            Point::new(right, bottom),
            Point::new(left, bottom),
        ])
    }

    #[test]
    fn dark_text_on_light_and_light_text_on_dark_give_the_same_polarity() {
        // A strip 8 rows high is stretched to 48. Ink in the middle rows only.
        let mut dark_on_light = Vec::new();
        let mut light_on_dark = Vec::new();
        for y in 0..LINE_HEIGHT {
            for x in 0..100 {
                let ink = (16..32).contains(&y) && (20..80).contains(&x);
                dark_on_light.push(if ink { 30u8 } else { 230 });
                light_on_dark.push(if ink { 220u8 } else { 25 });
            }
        }
        for flat in [flatten(&dark_on_light, 100), flatten(&light_on_dark, 100)] {
            let ink = flat[24 * 100 + 50];
            let page = flat[2 * 100 + 50];
            assert!(ink < 30, "ink {ink}");
            assert!(page > 240, "page {page}");
        }
    }

    #[test]
    fn a_line_with_no_ink_comes_out_all_page() {
        let flat = flatten(&vec![128u8; LINE_HEIGHT * 64], 64);
        assert!(flat.iter().all(|v| *v == 255));
    }

    #[test]
    fn a_background_that_fades_along_the_line_is_followed() {
        let mut fade = Vec::new();
        for _ in 0..LINE_HEIGHT {
            for x in 0..200 {
                fade.push((50 + x / 2) as u8);
            }
        }
        let flat = flatten(&fade, 200);
        // What is left of the fade after following it is a step or two, which is nowhere near ink.
        assert!(flat.iter().all(|v| *v > 200));
    }

    #[test]
    fn a_box_is_cut_to_48_rows_and_the_width_that_keeps_its_shape() {
        let p = picture(200, 60, 0xFFFF_FFFF, 0xFF00_0000, (40, 20, 120, 34));
        let raster = Raster::new(&p).expect("a raster");
        let line = cut_line(&raster, &quad(30.0, 15.0, 130.0, 40.0), 1.0).expect("a line");
        // 100 by 25 pixels: at 48 rows high that is 192 wide.
        assert_eq!(line.width, 192);
        assert_eq!(line.pixels.len(), 192 * LINE_HEIGHT);
        let ink = line.pixels.iter().filter(|v| **v < 100).count();
        assert!(ink > 192 * 15, "ink {ink}");
    }

    #[test]
    fn a_line_wider_than_the_reader_allows_is_cut_off_at_the_limit() {
        let p = picture(8000, 40, 0xFFFF_FFFF, 0xFF00_0000, (10, 10, 7990, 30));
        let raster = Raster::new(&p).expect("a raster");
        let line = cut_line(&raster, &quad(0.0, 5.0, 7999.0, 35.0), 1.0).expect("a line");
        assert_eq!(line.width, MAX_LINE_WIDTH);
        assert_eq!(line.pixels.len(), MAX_LINE_WIDTH * LINE_HEIGHT);
    }

    #[test]
    fn a_huge_box_is_cut_at_a_smaller_size_not_refused() {
        let p = picture(3000, 3000, 0xFFFF_FFFF, 0xFF00_0000, (100, 100, 2900, 2900));
        let raster = Raster::new(&p).expect("a raster");
        let line = cut_line(&raster, &quad(0.0, 0.0, 2999.0, 2999.0), 1.0).expect("a line");
        assert_eq!(line.pixels.len(), line.width * LINE_HEIGHT);
        assert!(line.width <= MAX_LINE_WIDTH);
    }

    #[test]
    fn boxes_that_are_not_numbers_give_no_line() {
        let p = picture(20, 20, 0xFFFF_FFFF, 0xFF00_0000, (5, 5, 10, 10));
        let raster = Raster::new(&p).expect("a raster");
        assert!(cut_line(&raster, &quad(f32::NAN, 0.0, 10.0, 10.0), 1.0).is_none());
        // A box far outside the picture reads the nearest edge pixels and still gives a line.
        let far = cut_line(&raster, &quad(-500.0, -500.0, -400.0, -450.0), 1.0).expect("a line");
        assert!(far.pixels.iter().all(|v| *v == 255));
    }

    #[test]
    fn the_cubic_weights_add_up_to_one_and_pick_the_pixel_on_a_whole_position() {
        for fraction in [0.0, 0.25, 0.5, 0.9] {
            assert!((cubic_weights(fraction).iter().sum::<f64>() - 1.0).abs() < 1e-12);
        }
        let weights = cubic_weights(0.0);
        assert!(
            (weights[1] - 1.0).abs() < 1e-12
                && weights[0].abs() < 1e-12
                && weights[2].abs() < 1e-12
        );
    }
}

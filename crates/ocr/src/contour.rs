//! Finds the borders of the blobs in a black-and-white map, the way OpenCV's `findContours` does
//! with every border listed and straight runs reduced to their end points (Suzuki and Abe, 1985).
//!
//! Everything is a loop over a grid that is one cell larger than the map on every side, so no step
//! can leave it, and nothing calls itself.

/// Calls `visit` with the corner points of each border, `(x, y)` in the map's own pixels, until
/// `limit` borders have been visited. Returns how many were. A map of the wrong size has none.
pub fn trace_borders(
    map: &[u8],
    width: usize,
    height: usize,
    limit: usize,
    mut visit: impl FnMut(&[(i32, i32)]),
) -> usize {
    let stride = width.saturating_add(2);
    let Some(cells) = stride.checked_mul(height.saturating_add(2)) else {
        return 0;
    };
    if width == 0 || height == 0 || width.checked_mul(height) != Some(map.len()) {
        return 0;
    }
    // 0 is background. 1 is a blob pixel nobody has walked past yet. Walked borders leave their
    // number behind, negative where the border turns away from the right.
    let mut grid = vec![0i32; cells];
    for (target, row) in grid
        .chunks_exact_mut(stride)
        .skip(1)
        .zip(map.chunks_exact(width))
    {
        for (cell, &value) in target.iter_mut().skip(1).zip(row) {
            *cell = i32::from(value != 0);
        }
    }
    let offsets = neighbour_offsets(stride);
    let mut points: Vec<(i32, i32)> = Vec::new();
    // Number 1 is the frame around the map, so the first border is number 2.
    let mut number = 1i32;
    let mut visited = 0usize;
    for row in 1..=height {
        for column in 1..=width {
            let index = row * stride + column;
            let value = grid.get(index).copied().unwrap_or(0);
            if value == 0 {
                continue;
            }
            let west = grid.get(index - 1).copied().unwrap_or(0);
            let east = grid.get(index + 1).copied().unwrap_or(0);
            let from = if value == 1 && west == 0 {
                index - 1
            } else if value >= 1 && east == 0 {
                index + 1
            } else {
                continue;
            };
            if visited >= limit {
                return visited;
            }
            number = number.saturating_add(1);
            points.clear();
            walk_border(
                &mut grid,
                &offsets,
                stride,
                index,
                from,
                number,
                &mut points,
            );
            close_border(&mut points);
            visit(&points);
            visited += 1;
        }
    }
    visited
}

/// Where the eight neighbours of a cell are, clockwise on the screen from the one to the east.
fn neighbour_offsets(stride: usize) -> [isize; 8] {
    let s = stride as isize;
    [1, s + 1, s, s - 1, -1, -s - 1, -s, -s + 1]
}

fn neighbour(offsets: &[isize; 8], centre: usize, direction: usize) -> usize {
    centre.wrapping_add_signed(offsets[direction % 8])
}

/// Which way `other` lies from `centre`.
fn direction_to(offsets: &[isize; 8], centre: usize, other: usize) -> usize {
    (0..8)
        .find(|d| neighbour(offsets, centre, *d) == other)
        .unwrap_or(0)
}

fn walk_border(
    grid: &mut [i32],
    offsets: &[isize; 8],
    stride: usize,
    start: usize,
    from: usize,
    number: i32,
    points: &mut Vec<(i32, i32)>,
) {
    let value = |grid: &[i32], index: usize| grid.get(index).copied().unwrap_or(0);
    let place = |index: usize| ((index % stride) as i32 - 1, (index / stride) as i32 - 1);
    // Look clockwise from the empty cell the border starts beside for the first blob pixel.
    let turn = direction_to(offsets, start, from);
    let first = (0..8)
        .map(|step| neighbour(offsets, start, turn + step))
        .find(|candidate| value(grid, *candidate) != 0);
    let Some(first) = first else {
        // A single pixel on its own.
        if let Some(cell) = grid.get_mut(start) {
            *cell = -number;
        }
        add_point(points, place(start));
        return;
    };
    let (mut previous, mut current) = (first, start);
    // Every step uses a border pixel at most four times, so this is never reached.
    let mut budget = grid.len().saturating_mul(8).saturating_add(8);
    while budget > 0 {
        budget -= 1;
        // Look counter-clockwise from the pixel just left, for the next pixel on the border.
        let back = direction_to(offsets, current, previous);
        let mut east_was_empty = false;
        let mut next = None;
        for step in 1..=8 {
            let direction = back + 8 - step;
            let candidate = neighbour(offsets, current, direction);
            if value(grid, candidate) != 0 {
                next = Some(candidate);
                break;
            }
            east_was_empty |= direction.is_multiple_of(8);
        }
        let Some(next) = next else {
            return;
        };
        if let Some(cell) = grid.get_mut(current) {
            if east_was_empty {
                *cell = -number;
            } else if *cell == 1 {
                *cell = number;
            }
        }
        add_point(points, place(current));
        if next == start && current == first {
            return;
        }
        previous = current;
        current = next;
    }
}

/// Whether `b` lies on the straight run from `a` to `c`, so that it is no corner.
fn on_one_run(a: (i32, i32), b: (i32, i32), c: (i32, i32)) -> bool {
    let (ax, ay) = (i64::from(b.0 - a.0), i64::from(b.1 - a.1));
    let (bx, by) = (i64::from(c.0 - b.0), i64::from(c.1 - b.1));
    ax * by - ay * bx == 0 && ax * bx + ay * by > 0
}

/// Adds a point, and drops the one before it when the three lie on one straight run.
fn add_point(points: &mut Vec<(i32, i32)>, point: (i32, i32)) {
    if let [.., a, b] = points.as_slice()
        && on_one_run(*a, *b, point)
    {
        points.pop();
    }
    points.push(point);
}

/// The border is closed, so the last point may also be in the middle of a run that goes on at
/// the first point.
fn close_border(points: &mut Vec<(i32, i32)>) {
    if let ([first, ..], [.., a, b]) = (points.as_slice(), points.as_slice())
        && points.len() >= 3
        && on_one_run(*a, *b, *first)
    {
        points.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn borders_of(rows: &[&str], limit: usize) -> Vec<Vec<(i32, i32)>> {
        let width = rows.first().map_or(0, |r| r.len());
        let map: Vec<u8> = rows
            .iter()
            .flat_map(|row| row.bytes().map(|b| u8::from(b == b'#')))
            .collect();
        let mut found = Vec::new();
        trace_borders(&map, width, rows.len(), limit, |points| {
            found.push(points.to_vec())
        });
        found
    }

    #[test]
    fn a_solid_block_has_one_border_with_four_corners() {
        let found = borders_of(&["......", ".####.", ".####.", ".####.", "......"], 10);
        assert_eq!(found.len(), 1);
        let mut corners = found[0].clone();
        corners.sort();
        assert_eq!(corners, [(1, 1), (1, 3), (4, 1), (4, 3)]);
    }

    #[test]
    fn a_ring_has_an_outer_border_and_a_hole_border() {
        let found = borders_of(&["#######", "#.....#", "#.....#", "#.....#", "#######"], 10);
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn separate_blobs_each_have_a_border_and_diagonal_pixels_are_one_blob() {
        assert_eq!(borders_of(&["##...##", "##...##"], 10).len(), 2);
        assert_eq!(borders_of(&["#...", ".#..", "..#."], 10).len(), 1);
        assert_eq!(borders_of(&["#.", ".."], 10)[0], [(0, 0)]);
    }

    #[test]
    fn only_the_first_borders_up_to_the_limit_are_visited() {
        let rows = ["#.#.#.#.#"; 1];
        assert_eq!(borders_of(&rows, 3).len(), 3);
        assert_eq!(borders_of(&rows, 0).len(), 0);
    }

    #[test]
    fn empty_maps_and_maps_of_the_wrong_size_have_no_borders() {
        assert!(borders_of(&["....", "...."], 10).is_empty());
        assert_eq!(trace_borders(&[1, 1, 1], 2, 2, 10, |_| {}), 0);
        assert_eq!(trace_borders(&[], 0, 0, 10, |_| {}), 0);
        assert_eq!(trace_borders(&[1], usize::MAX, 1, 10, |_| {}), 0);
    }

    #[test]
    fn a_noisy_map_ends_and_stays_within_the_limit() {
        // A checkerboard is the worst case for a border walker.
        let width = 64;
        let map: Vec<u8> = (0..width * width)
            .map(|i| u8::from((i / width + i % width) % 2 == 0))
            .collect();
        let count = trace_borders(&map, width, width, 3000, |_| {});
        assert!((1..=3000).contains(&count));
        let full = vec![1u8; width * width];
        assert_eq!(trace_borders(&full, width, width, 3000, |_| {}), 1);
    }
}

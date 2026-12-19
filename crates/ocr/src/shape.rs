//! Points, the four corners of a line of text, and the plain geometry that finds them.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// The smallest upright box around some points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Bounds {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
}

/// The four corners of a line of text: top left, top right, bottom right, bottom left.
/// A line may sit a little tilted, so the corners are not always an upright box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub corners: [Point; 4],
}

impl Quad {
    pub const fn new(corners: [Point; 4]) -> Self {
        Self { corners }
    }

    /// Length of the top edge.
    pub fn top_edge(&self) -> f32 {
        self.corners[0].distance(self.corners[1])
    }

    /// Length of the left edge, which is the height of the line.
    pub fn left_edge(&self) -> f32 {
        self.corners[0].distance(self.corners[3])
    }

    /// The longer of the top and bottom edges.
    pub fn width(&self) -> f32 {
        self.top_edge()
            .max(self.corners[3].distance(self.corners[2]))
    }

    /// The longer of the left and right edges.
    pub fn height(&self) -> f32 {
        self.left_edge()
            .max(self.corners[1].distance(self.corners[2]))
    }

    pub fn bounds(&self) -> Bounds {
        let mut bounds = Bounds {
            left: f32::INFINITY,
            top: f32::INFINITY,
            right: f32::NEG_INFINITY,
            bottom: f32::NEG_INFINITY,
        };
        for corner in &self.corners {
            bounds.left = bounds.left.min(corner.x);
            bounds.right = bounds.right.max(corner.x);
            bounds.top = bounds.top.min(corner.y);
            bounds.bottom = bounds.bottom.max(corner.y);
        }
        bounds
    }

    /// The middle of the four corners.
    pub fn centre(&self) -> Point {
        let sum = self
            .corners
            .iter()
            .fold((0.0, 0.0), |sum, c| (sum.0 + c.x, sum.1 + c.y));
        Point::new(sum.0 / 4.0, sum.1 / 4.0)
    }

    /// Moves every corner through `change`.
    pub fn map(&self, change: impl Fn(Point) -> Point) -> Self {
        Self::new(self.corners.map(change))
    }
}

/// Puts four corners in the order of a [`Quad`]: the two left ones first, top before bottom, then
/// the two right ones.
pub fn order_corners(mut points: [Point; 4]) -> Quad {
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    let [mut left_a, mut left_b, mut right_a, mut right_b] = points;
    if left_a.y > left_b.y {
        std::mem::swap(&mut left_a, &mut left_b);
    }
    if right_a.y > right_b.y {
        std::mem::swap(&mut right_a, &mut right_b);
    }
    Quad::new([left_a, right_a, right_b, left_b])
}

/// A rectangle that may be tilted, with its two side lengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    pub corners: [Point; 4],
    pub width: f32,
    pub height: f32,
}

impl Rectangle {
    pub fn short_side(&self) -> f32 {
        self.width.min(self.height)
    }
}

type Pair = (f64, f64);

fn cross(origin: Pair, a: Pair, b: Pair) -> f64 {
    (a.0 - origin.0) * (b.1 - origin.1) - (a.1 - origin.1) * (b.0 - origin.0)
}

/// The corners of the convex hull, going round once. Points that are not finite are ignored.
fn convex_hull(points: &[Pair]) -> Vec<Pair> {
    let mut sorted: Vec<Pair> = points
        .iter()
        .copied()
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    sorted.dedup();
    if sorted.len() < 3 {
        return sorted;
    }
    // The lower chain going right, then the upper chain coming back. The last point of each is
    // the first of the other, so it is left off once.
    let mut hull = half_hull(sorted.iter());
    hull.pop();
    let mut upper = half_hull(sorted.iter().rev());
    upper.pop();
    hull.append(&mut upper);
    hull
}

/// One side of the hull. A point that would make the chain turn the wrong way is dropped.
fn half_hull<'a>(points: impl Iterator<Item = &'a Pair>) -> Vec<Pair> {
    let mut chain: Vec<Pair> = Vec::new();
    for &point in points {
        while let [.., a, b] = chain.as_slice() {
            if cross(*a, *b, point) > 0.0 {
                break;
            }
            chain.pop();
        }
        chain.push(point);
    }
    chain
}

/// The smallest rectangle, tilted or not, that holds all the points. One side of it lies along
/// one edge of the convex hull, so every edge is tried.
pub fn smallest_rectangle(points: &[Point]) -> Option<Rectangle> {
    let pairs: Vec<Pair> = points
        .iter()
        .map(|p| (f64::from(p.x), f64::from(p.y)))
        .collect();
    smallest_rectangle_of(&pairs)
}

pub fn smallest_rectangle_of(points: &[Pair]) -> Option<Rectangle> {
    let hull = convex_hull(points);
    let first = *hull.first()?;
    let point = |p: Pair| Point::new(p.0 as f32, p.1 as f32);
    if hull.len() < 3 {
        let last = *hull.last().unwrap_or(&first);
        let length = (last.0 - first.0).hypot(last.1 - first.1) as f32;
        return Some(Rectangle {
            corners: [point(first), point(last), point(last), point(first)],
            width: length,
            height: 0.0,
        });
    }
    let mut best: Option<(f64, Rectangle)> = None;
    for (index, &a) in hull.iter().enumerate() {
        let b = hull.get((index + 1) % hull.len()).copied().unwrap_or(a);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        if length <= 0.0 {
            continue;
        }
        let (ux, uy) = (dx / length, dy / length);
        let (vx, vy) = (-uy, ux);
        let (mut u_min, mut u_max, mut v_min, mut v_max) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in &hull {
            let (px, py) = (p.0 - a.0, p.1 - a.1);
            let (u, v) = (px * ux + py * uy, px * vx + py * vy);
            u_min = u_min.min(u);
            u_max = u_max.max(u);
            v_min = v_min.min(v);
            v_max = v_max.max(v);
        }
        let area = (u_max - u_min) * (v_max - v_min);
        if best.as_ref().is_none_or(|(smallest, _)| area < *smallest) {
            let corner = |u: f64, v: f64| point((a.0 + ux * u + vx * v, a.1 + uy * u + vy * v));
            best = Some((
                area,
                Rectangle {
                    corners: [
                        corner(u_min, v_min),
                        corner(u_max, v_min),
                        corner(u_max, v_max),
                        corner(u_min, v_max),
                    ],
                    width: (u_max - u_min) as f32,
                    height: (v_max - v_min) as f32,
                },
            ));
        }
    }
    best.map(|(_, rectangle)| rectangle)
}

/// The mean of `values` (a picture `width` by `height`) over the pixels inside the corners.
/// The corners are cut to whole pixels first, and the edges count as inside.
pub fn mean_inside(values: &[f32], width: usize, height: usize, quad: &Quad) -> f32 {
    if width == 0 || height == 0 {
        return 0.0;
    }
    let bounds = quad.bounds();
    let clip = |value: f32, size: usize| value.max(0.0).min((size - 1) as f32) as usize;
    let (left, right) = (
        clip(bounds.left.floor(), width),
        clip(bounds.right.ceil(), width),
    );
    let (top, bottom) = (
        clip(bounds.top.floor(), height),
        clip(bounds.bottom.ceil(), height),
    );
    let local = quad
        .corners
        .map(|p| ((p.x - left as f32) as i32, (p.y - top as f32) as i32));
    let (mut sum, mut count) = (0.0f64, 0u64);
    for y in top..=bottom {
        let row_y = (y - top) as i32;
        let Some((first, last)) = span_at(&local, row_y) else {
            continue;
        };
        let from = first.max(0) as usize;
        let to = (last.max(-1) + 1) as usize;
        let to = to.min(right - left + 1);
        let Some(row) = values.get(y * width..(y + 1) * width) else {
            continue;
        };
        if let Some(cells) = row.get(left + from..left + to.max(from)) {
            sum += cells.iter().map(|v| f64::from(*v)).sum::<f64>();
            count += cells.len() as u64;
        }
    }
    if count == 0 {
        0.0
    } else {
        (sum / count as f64) as f32
    }
}

/// The first and last whole column of the polygon on one row, if the row touches it.
fn span_at(polygon: &[(i32, i32); 4], row: i32) -> Option<(i32, i32)> {
    let (mut first, mut last) = (i32::MAX, i32::MIN);
    for index in 0..4 {
        let (ax, ay) = polygon[index];
        let (bx, by) = polygon[(index + 1) % 4];
        if ay == by {
            if row == ay {
                first = first.min(ax).min(bx);
                last = last.max(ax).max(bx);
            }
        } else if row >= ay.min(by) && row <= ay.max(by) {
            let along = f64::from(row - ay) / f64::from(by - ay);
            let x = (f64::from(ax) + along * f64::from(bx - ax)).round() as i32;
            first = first.min(x);
            last = last.max(x);
        }
    }
    (first <= last).then_some((first, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, y: f32, size: f32) -> Vec<Point> {
        vec![
            Point::new(x, y),
            Point::new(x + size, y),
            Point::new(x + size, y + size),
            Point::new(x, y + size),
        ]
    }

    #[test]
    fn the_hull_of_a_square_with_points_inside_is_its_four_corners() {
        let mut points: Vec<Pair> = vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        points.extend([(1.0, 1.0), (2.0, 2.0), (3.0, 1.0), (2.0, 0.0), (0.0, 0.0)]);
        assert_eq!(convex_hull(&points).len(), 4);
    }

    #[test]
    fn an_upright_rectangle_is_found_with_its_sides() {
        let points = vec![
            Point::new(10.0, 20.0),
            Point::new(50.0, 20.0),
            Point::new(50.0, 30.0),
            Point::new(10.0, 30.0),
            Point::new(30.0, 25.0),
        ];
        let rectangle = smallest_rectangle(&points).expect("a rectangle");
        let mut sides = [rectangle.width, rectangle.height];
        sides.sort_by(f32::total_cmp);
        assert!((sides[0] - 10.0).abs() < 1e-3 && (sides[1] - 40.0).abs() < 1e-3);
        assert!((rectangle.short_side() - 10.0).abs() < 1e-3);
    }

    #[test]
    fn a_tilted_rectangle_is_found_not_its_upright_box() {
        // A 20 by 4 rectangle turned by 45 degrees: the upright box would be much larger.
        let turn = |x: f32, y: f32| {
            let scale = std::f32::consts::FRAC_1_SQRT_2;
            Point::new((x - y) * scale, (x + y) * scale)
        };
        let points = [(0.0, 0.0), (20.0, 0.0), (20.0, 4.0), (0.0, 4.0)].map(|(x, y)| turn(x, y));
        let rectangle = smallest_rectangle(&points).expect("a rectangle");
        let mut sides = [rectangle.width, rectangle.height];
        sides.sort_by(f32::total_cmp);
        assert!(
            (sides[0] - 4.0).abs() < 0.01 && (sides[1] - 20.0).abs() < 0.01,
            "{sides:?}"
        );
    }

    #[test]
    fn one_point_or_a_segment_gives_a_rectangle_with_no_thickness() {
        let one = smallest_rectangle(&[Point::new(3.0, 3.0)]).expect("a rectangle");
        assert_eq!((one.width, one.height), (0.0, 0.0));
        let two =
            smallest_rectangle(&[Point::new(0.0, 0.0), Point::new(3.0, 4.0)]).expect("a rectangle");
        assert_eq!((two.width, two.height), (5.0, 0.0));
        assert!(smallest_rectangle(&[]).is_none());
        assert!(smallest_rectangle(&[Point::new(f32::NAN, 1.0)]).is_none());
    }

    #[test]
    fn corners_are_ordered_top_left_top_right_bottom_right_bottom_left() {
        let quad = order_corners([
            Point::new(10.0, 5.0),
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 5.0),
        ]);
        assert_eq!(
            quad.corners,
            [
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(10.0, 5.0),
                Point::new(0.0, 5.0)
            ]
        );
        assert_eq!((quad.width(), quad.height()), (10.0, 5.0));
        assert_eq!(quad.centre(), Point::new(5.0, 2.5));
    }

    #[test]
    fn the_mean_is_taken_over_the_pixels_inside_the_corners() {
        // Left half of an 8 by 4 map is 1.0, right half 0.0.
        let values: Vec<f32> = (0..32).map(|i| if i % 8 < 4 { 1.0 } else { 0.0 }).collect();
        let quad = |x0: f32, x1: f32| {
            order_corners([
                Point::new(x0, 0.0),
                Point::new(x1, 0.0),
                Point::new(x1, 3.0),
                Point::new(x0, 3.0),
            ])
        };
        assert!((mean_inside(&values, 8, 4, &quad(0.0, 3.0)) - 1.0).abs() < 1e-6);
        assert!(mean_inside(&values, 8, 4, &quad(4.0, 7.0)).abs() < 1e-6);
        assert!((mean_inside(&values, 8, 4, &quad(2.0, 5.0)) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_mean_stays_inside_the_map_for_corners_outside_it() {
        let values = vec![0.5f32; 16];
        let far = order_corners(
            square(-100.0, -100.0, 300.0)
                .try_into()
                .expect("four corners"),
        );
        assert!((mean_inside(&values, 4, 4, &far) - 0.5).abs() < 1e-6);
        let nowhere = order_corners([Point::new(f32::NAN, f32::NAN); 4]);
        let _ = mean_inside(&values, 4, 4, &nowhere);
        assert_eq!(mean_inside(&[], 0, 0, &far), 0.0);
    }
}

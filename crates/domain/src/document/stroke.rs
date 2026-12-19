//! The points of a hand-drawn line, cleaned of noise and kept small.

use std::sync::Arc;

use super::geom::{PicPoint, PicRect, distance_to_segment};

/// A mouse reports a point every millisecond or so; a stroke this long is a scribble, and one more point adds nothing.
pub const MAX_RAW_STROKE_POINTS: usize = 5_000;

/// A shape needs far fewer points than this. It keeps one stroke near 8 KB, so 500 marks stay under 4 MB.
pub const MAX_STROKE_POINTS: usize = 1_000;

/// Half a pixel is below what a 4 px pen shows, so points that stray less than this add nothing.
const TOLERANCE: f32 = 0.5;

/// Doubling from half a pixel passes any picture's size in fewer rounds than this.
const MAX_ROUNDS: usize = 40;

/// At least two distinct points, none of them NaN or infinite, at most `MAX_STROKE_POINTS`.
#[derive(Clone, PartialEq)]
pub struct Stroke(Arc<[PicPoint]>);

impl Stroke {
    /// `None` when fewer than two distinct usable points are left.
    pub fn new(points: &[PicPoint]) -> Option<Self> {
        let spread = spread_out(points);
        if spread.len() < 2 {
            return None;
        }
        Some(Self(thin(spread).into()))
    }

    pub fn points(&self) -> &[PicPoint] {
        &self.0
    }

    /// The same line with every point pulled inside `area`.
    pub fn clamped_to(&self, area: PicRect) -> Option<Self> {
        let moved: Vec<PicPoint> = self.0.iter().map(|p| area.clamp_point(*p)).collect();
        Self::new(&moved)
    }

    /// Every point moved by `f`, with no thinning, so a plain move changes nothing else.
    /// Only for moves that keep the numbers finite.
    pub(super) fn mapped(&self, f: impl Fn(PicPoint) -> PicPoint) -> Self {
        Self(self.0.iter().map(|p| f(*p)).collect())
    }

    /// Where the points reach, before the width of the pen is added.
    pub fn extent(&self) -> PicRect {
        let mut points = self.0.iter();
        let Some(first) = points.next() else {
            return PicRect::default();
        };
        points.fold(PicRect::between(*first, *first), |r, p| {
            r.union(PicRect::between(*p, *p))
        })
    }
}

impl std::fmt::Debug for Stroke {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stroke({} points)", self.0.len())
    }
}

/// Drops points that are not numbers or sit on top of the last one kept, and stops at the cap.
fn spread_out(points: &[PicPoint]) -> Vec<PicPoint> {
    let mut kept: Vec<PicPoint> = Vec::new();
    for p in points.iter().filter(|p| p.is_finite()) {
        if kept
            .last()
            .is_none_or(|last| last.distance(*p) >= TOLERANCE)
        {
            kept.push(*p);
        }
        if kept.len() >= MAX_RAW_STROKE_POINTS {
            break;
        }
    }
    kept
}

/// Thins with a wider tolerance each round until the stroke fits the cap.
fn thin(points: Vec<PicPoint>) -> Vec<PicPoint> {
    let mut tolerance = TOLERANCE;
    let mut points = simplify(&points, tolerance);
    for _ in 0..MAX_ROUNDS {
        if points.len() <= MAX_STROKE_POINTS {
            break;
        }
        tolerance *= 2.0;
        points = simplify(&points, tolerance);
    }
    // The rounds cannot fail to fit, but the cap is a promise, so keep it even so.
    points.truncate(MAX_STROKE_POINTS);
    points
}

/// Ramer-Douglas-Peucker with a stack instead of recursion, so a long stroke cannot overflow the call stack.
fn simplify(points: &[PicPoint], tolerance: f32) -> Vec<PicPoint> {
    let mut keep = vec![false; points.len()];
    if let Some(first) = keep.first_mut() {
        *first = true;
    }
    if let Some(last) = keep.last_mut() {
        *last = true;
    }
    let mut spans = vec![(0, points.len().saturating_sub(1))];
    while let Some((first, last)) = spans.pop() {
        let Some((far, distance)) = farthest(points, first, last) else {
            continue;
        };
        if distance > tolerance {
            if let Some(flag) = keep.get_mut(far) {
                *flag = true;
            }
            spans.push((first, far));
            spans.push((far, last));
        }
    }
    points
        .iter()
        .zip(&keep)
        .filter_map(|(p, kept)| kept.then_some(*p))
        .collect()
}

/// The point between `first` and `last` that strays furthest from the straight line joining them.
fn farthest(points: &[PicPoint], first: usize, last: usize) -> Option<(usize, f32)> {
    let span = points.get(first..=last)?;
    let (a, b) = (span.first()?, span.last()?);
    span.iter()
        .enumerate()
        .map(|(i, p)| (first + i, distance_to_segment(*p, *a, *b)))
        .max_by(|x, y| x.1.total_cmp(&y.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    #[test]
    fn points_on_a_straight_line_collapse_to_the_two_ends() {
        let line: Vec<PicPoint> = (0..200).map(|i| pt(i as f32 * 2.0, 10.0)).collect();
        let s = Stroke::new(&line).unwrap();
        assert_eq!(s.points(), [pt(0.0, 10.0), pt(398.0, 10.0)]);
    }

    #[test]
    fn a_corner_keeps_its_corner() {
        let mut path: Vec<PicPoint> = (0..50).map(|i| pt(i as f32, 0.0)).collect();
        path.extend((1..50).map(|i| pt(49.0, i as f32)));
        let s = Stroke::new(&path).unwrap();
        assert_eq!(s.points(), [pt(0.0, 0.0), pt(49.0, 0.0), pt(49.0, 49.0)]);
    }

    #[test]
    fn bad_numbers_are_dropped_and_a_stroke_with_nothing_left_is_refused() {
        let noisy = [
            pt(f32::NAN, 1.0),
            pt(0.0, 0.0),
            pt(f32::INFINITY, 2.0),
            pt(30.0, 0.0),
        ];
        let s = Stroke::new(&noisy).unwrap();
        assert!(s.points().iter().all(|p| p.is_finite()));
        assert_eq!(s.points().len(), 2);
        assert!(Stroke::new(&[pt(f32::NAN, 0.0), pt(1.0, f32::NAN)]).is_none());
        assert!(Stroke::new(&[pt(3.0, 3.0), pt(3.1, 3.1)]).is_none());
    }

    #[test]
    fn a_wiggly_scribble_never_goes_over_the_cap() {
        // Far more raw points than allowed, each leaving the line by a lot, so thinning has to work hard.
        let scribble: Vec<PicPoint> = (0..20_000)
            .map(|i| pt(i as f32 * 0.7, if i % 2 == 0 { 0.0 } else { 40.0 }))
            .collect();
        let s = Stroke::new(&scribble).unwrap();
        assert!(s.points().len() <= MAX_STROKE_POINTS);
        assert!(s.points().len() >= 2);
    }

    #[test]
    fn extent_covers_all_points() {
        let s = Stroke::new(&[pt(5.0, 9.0), pt(1.0, 2.0), pt(8.0, 4.0)]).unwrap();
        assert_eq!(s.extent(), PicRect::new(1.0, 2.0, 8.0, 9.0));
    }
}

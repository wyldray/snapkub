//! The points of a hand-drawn line, cleaned of noise and kept small.

use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

use super::geom::{PicPoint, PicRect};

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

/// Follows the line and keeps a point only where a straight line from the last kept one would miss
/// something in between. What is kept of a line stays the same while the line grows, so it does not
/// tremble while people draw, and every point costs the same.
fn simplify(points: &[PicPoint], tolerance: f32) -> Vec<PicPoint> {
    let Some((first, rest)) = points.split_first() else {
        return Vec::new();
    };
    let mut kept = vec![*first];
    let mut last = *first;
    let mut sight = Sight::from(last, tolerance);
    for p in rest {
        if !sight.holds(*p) {
            kept.push(last);
            sight = Sight::from(last, tolerance);
        }
        sight.pass(*p);
        last = *p;
    }
    if !rest.is_empty() {
        kept.push(last);
    }
    kept
}

/// Which way the line may go on from a kept point and still pass everything since then closely.
struct Sight {
    from: PicPoint,
    tolerance: f32,
    /// How far away the line has been.
    reach: f32,
    cone: Option<Cone>,
}

/// Angles in radians. The two sides are measured from the middle, so that they never jump at half a
/// turn.
struct Cone {
    middle: f32,
    left: f32,
    right: f32,
}

impl Sight {
    fn from(from: PicPoint, tolerance: f32) -> Self {
        Self {
            from,
            tolerance,
            reach: 0.0,
            cone: None,
        }
    }

    /// Whether a straight line to `p` misses nothing. A line that comes back has to keep the place
    /// where it turned.
    fn holds(&self, p: PicPoint) -> bool {
        let away = self.from.distance(p);
        if away + self.tolerance < self.reach {
            return false;
        }
        self.cone.as_ref().is_none_or(|cone| {
            let turn = cone.turn_to(self.heading(p));
            away <= self.tolerance || (cone.left..=cone.right).contains(&turn)
        })
    }

    fn pass(&mut self, p: PicPoint) {
        let away = self.from.distance(p);
        self.reach = self.reach.max(away);
        // This close to the beginning every direction is right.
        if away <= self.tolerance {
            return;
        }
        let heading = self.heading(p);
        let half = (self.tolerance / away).asin();
        let cone = self.cone.get_or_insert(Cone {
            middle: heading,
            left: -half,
            right: half,
        });
        let turn = cone.turn_to(heading);
        cone.left = cone.left.max(turn - half);
        cone.right = cone.right.min(turn + half);
    }

    fn heading(&self, p: PicPoint) -> f32 {
        (p.y - self.from.y).atan2(p.x - self.from.x)
    }
}

impl Cone {
    /// From the middle to `heading`, the short way round.
    fn turn_to(&self, heading: f32) -> f32 {
        let turn = heading - self.middle;
        if turn > PI {
            turn - TAU
        } else if turn < -PI {
            turn + TAU
        } else {
            turn
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::geom::distance_to_segment, *};

    /// A hand that draws loops, with the small steps and the shaking of a real one.
    fn loops(count: usize) -> Vec<PicPoint> {
        (0..count)
            .map(|i| {
                let (t, shake) = (i as f32 * 0.04, (i * 7 % 5) as f32 * 0.2);
                pt(
                    400.0 + 90.0 * t.cos() + 3.0 * t + shake,
                    300.0 + 70.0 * (1.3 * t).sin(),
                )
            })
            .collect()
    }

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
    fn the_thinned_line_passes_everything_closely() {
        let mut there_and_back: Vec<PicPoint> = (0..60).map(|i| pt(i as f32 * 3.0, 5.0)).collect();
        there_and_back.extend((0..40).map(|i| pt(177.0 - i as f32 * 3.0, 5.2)));
        for raw in [loops(900), there_and_back] {
            let s = Stroke::new(&raw).unwrap();
            assert!(s.points().len() < raw.len() / 2);
            for p in &raw {
                let near = |pair: &[PicPoint]| distance_to_segment(*p, pair[0], pair[1]);
                let off = s.points().windows(2).map(near).fold(f32::MAX, f32::min);
                assert!(off <= 2.0 * TOLERANCE, "{p:?} is {off} off");
            }
        }
    }

    #[test]
    fn a_growing_line_keeps_what_it_had_but_its_end() {
        let raw = loops(400);
        let mut before = Stroke::new(&raw[..9]).unwrap();
        for n in 10..=raw.len() {
            let after = Stroke::new(&raw[..n]).unwrap();
            let (_, had) = before.points().split_last().unwrap();
            assert!(after.points().starts_with(had), "at {n}");
            before = after;
        }
    }

    #[test]
    fn extent_covers_all_points() {
        let s = Stroke::new(&[pt(5.0, 9.0), pt(1.0, 2.0), pt(8.0, 4.0)]).unwrap();
        assert_eq!(s.extent(), PicRect::new(1.0, 2.0, 8.0, 9.0));
    }
}

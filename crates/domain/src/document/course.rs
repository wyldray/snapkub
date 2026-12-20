//! The way that an arrow takes from one end to the other.

use super::geom::{PicPoint, PicRect};

/// What people choose for the next arrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bend {
    #[default]
    Straight,
    Curve,
    /// Two straight lines that meet in a corner.
    Corner,
    /// Three straight lines, the middle one across the other two.
    Step,
}

/// A bend and the point that people can drag to shape it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Course {
    #[default]
    Straight,
    /// Through this point, half way along.
    Curve(PicPoint),
    /// The corner.
    Corner(PicPoint),
    /// The middle line goes through this point.
    Step(PicPoint),
}

/// How far a new curve swings to the side, as a share of the way between its ends.
const SWING: f32 = 0.22;
/// Straight pieces that make up a curve.
const PIECES: u8 = 64;
/// An arrow that is flatter than this has no way across to speak of, in pixels.
const FLAT: f32 = 1.0;

impl Bend {
    /// In the order in which people see them.
    pub const ALL: [Self; 4] = [Self::Straight, Self::Curve, Self::Corner, Self::Step];

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Straight => "straight",
            Self::Curve => "curve",
            Self::Corner => "corner",
            Self::Step => "step",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|bend| bend.key() == key)
    }

    /// As it looks before people shape it.
    pub fn course(self, from: PicPoint, to: PicPoint, area: PicRect) -> Course {
        let middle = between(from, to);
        match self {
            Self::Straight => Course::Straight,
            Self::Curve => {
                // Up, or to the right where there is no up.
                let side = if to.x < from.x { -SWING } else { SWING };
                let (dx, dy) = ((to.x - from.x) * side, (to.y - from.y) * side);
                Course::Curve(area.clamp_point(middle.offset(dy, -dx)))
            }
            Self::Corner => Course::Corner(PicPoint::new(to.x, from.y)),
            Self::Step => Course::Step(middle),
        }
    }
}

impl Course {
    pub fn bend(self) -> Bend {
        match self {
            Self::Straight => Bend::Straight,
            Self::Curve(_) => Bend::Curve,
            Self::Corner(_) => Bend::Corner,
            Self::Step(_) => Bend::Step,
        }
    }

    /// The same bend with its point somewhere else.
    pub(super) fn mapped(self, change: impl FnOnce(PicPoint) -> PicPoint) -> Self {
        match self {
            Self::Straight => Self::Straight,
            Self::Curve(p) => Self::Curve(change(p)),
            Self::Corner(p) => Self::Corner(change(p)),
            Self::Step(p) => Self::Step(change(p)),
        }
    }

    /// The point that shapes it.
    pub(super) fn point(self) -> Option<PicPoint> {
        match self {
            Self::Straight => None,
            Self::Curve(p) | Self::Corner(p) | Self::Step(p) => Some(p),
        }
    }

    /// Where people take hold of that point, which is always on the line.
    pub(super) fn grip(self, from: PicPoint, to: PicPoint) -> Option<PicPoint> {
        match self {
            Self::Step(_) => {
                let [a, b] = crossing(self.point()?, from, to);
                Some(between(a, b))
            }
            _ => self.point(),
        }
    }

    /// The whole way, as straight pieces.
    pub fn points(self, from: PicPoint, to: PicPoint) -> Vec<PicPoint> {
        let mut points = match self {
            Self::Straight => vec![from, to],
            Self::Corner(corner) => vec![from, corner, to],
            Self::Step(p) => {
                let [a, b] = crossing(p, from, to);
                vec![from, a, b, to]
            }
            Self::Curve(p) => {
                // A curve with one control point goes through `p` half way if that point is here.
                let middle = between(from, to);
                let pull = p.offset(p.x - middle.x, p.y - middle.y);
                let at = |i: u8| {
                    let t = f32::from(i) / f32::from(PIECES);
                    let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
                    PicPoint::new(
                        a * from.x + b * pull.x + c * to.x,
                        a * from.y + b * pull.y + c * to.y,
                    )
                };
                (0..=PIECES).map(at).collect()
            }
        };
        points.dedup();
        points
    }

    /// The same shape between two other ends.
    pub(super) fn stretched(self, old: [PicPoint; 2], new: [PicPoint; 2], area: PicRect) -> Self {
        let Some(p) = self.point() else {
            return self;
        };
        let moved = match self {
            // Corners stay square to the picture.
            Self::Corner(_) | Self::Step(_) => PicPoint::new(
                along(p.x, [old[0].x, old[1].x], [new[0].x, new[1].x]),
                along(p.y, [old[0].y, old[1].y], [new[0].y, new[1].y]),
            ),
            // A curve turns with its ends.
            _ => {
                let (was, is) = (way(old), way(new));
                let length = was.0 * was.0 + was.1 * was.1;
                let off = (p.x - old[0].x, p.y - old[0].y);
                let ahead = (off.0 * was.0 + off.1 * was.1) / length.max(FLAT);
                let aside = (off.1 * was.0 - off.0 * was.1) / length.max(FLAT);
                new[0].offset(ahead * is.0 - aside * is.1, ahead * is.1 + aside * is.0)
            }
        };
        self.mapped(|_| area.clamp_point(moved))
    }

    /// Its point dragged to `to`. Under Shift a corner becomes a right angle, and the others bend half
    /// way between the ends.
    pub(super) fn shaped(self, to: PicPoint, ends: [PicPoint; 2], constrain: bool) -> Self {
        let [a, b] = ends;
        let middle = between(a, b);
        match self {
            Self::Straight => self,
            Self::Corner(_) if constrain => {
                let (one, other) = (PicPoint::new(b.x, a.y), PicPoint::new(a.x, b.y));
                let is_first = to.distance(one) <= to.distance(other);
                Self::Corner(if is_first { one } else { other })
            }
            Self::Corner(_) => Self::Corner(to),
            Self::Curve(_) if constrain => {
                let (dx, dy) = way(ends);
                let length = (dx * dx + dy * dy).max(FLAT);
                let aside = ((to.y - middle.y) * dx - (to.x - middle.x) * dy) / length;
                Self::Curve(middle.offset(-aside * dy, aside * dx))
            }
            Self::Curve(_) => Self::Curve(to),
            // Only one of its numbers counts. The other one is kept where the line is.
            Self::Step(_) => {
                let [c, d] = crossing(if constrain { middle } else { to }, a, b);
                Self::Step(between(c, d))
            }
        }
    }
}

fn between(a: PicPoint, b: PicPoint) -> PicPoint {
    PicPoint::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

fn way([a, b]: [PicPoint; 2]) -> (f32, f32) {
    (b.x - a.x, b.y - a.y)
}

/// Both ends of the middle line of a step. It goes across the longer way between the ends.
fn crossing(p: PicPoint, from: PicPoint, to: PicPoint) -> [PicPoint; 2] {
    if (to.x - from.x).abs() >= (to.y - from.y).abs() {
        [PicPoint::new(p.x, from.y), PicPoint::new(p.x, to.y)]
    } else {
        [PicPoint::new(from.x, p.y), PicPoint::new(to.x, p.y)]
    }
}

/// Where `v` is between two other ends, if it keeps its share of the way.
fn along(v: f32, old: [f32; 2], new: [f32; 2]) -> f32 {
    let span = old[1] - old[0];
    if span.abs() < FLAT {
        return v - old[0] + new[0];
    }
    new[0] + (v - old[0]) / span * (new[1] - new[0])
}

/// The way without its first `start` and its last `end` pixels. Nothing where it is not that long.
pub(super) fn trimmed(points: &[PicPoint], start: f32, end: f32) -> Option<Vec<PicPoint>> {
    let without_end = cut(points.iter().rev().copied(), end)?;
    cut(without_end.into_iter().rev(), start)
}

/// The points that are left after `length`, beginning with the one that is exactly there.
fn cut(points: impl Iterator<Item = PicPoint>, length: f32) -> Option<Vec<PicPoint>> {
    let mut points = points.peekable();
    let mut left = length;
    let mut at = points.next()?;
    while let Some(next) = points.peek() {
        let far = at.distance(*next);
        if far > left {
            let share = left / far;
            let first = at.offset((next.x - at.x) * share, (next.y - at.y) * share);
            return Some([first].into_iter().chain(points).collect());
        }
        left -= far;
        at = *next;
        points.next();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: PicPoint = PicPoint::new(100.0, 100.0);
    const TO: PicPoint = PicPoint::new(300.0, 200.0);
    const AREA: PicRect = PicRect::new(0.0, 0.0, 400.0, 400.0);

    #[test]
    fn every_key_leads_back_to_its_bend() {
        for bend in Bend::ALL {
            assert_eq!(Bend::from_key(bend.key()), Some(bend));
            assert_eq!(bend.course(FROM, TO, AREA).bend(), bend);
        }
        assert_eq!(Bend::from_key("round"), None);
    }

    #[test]
    fn every_way_begins_and_ends_where_the_arrow_does() {
        for bend in Bend::ALL {
            let course = bend.course(FROM, TO, AREA);
            let points = course.points(FROM, TO);
            assert_eq!((points[0], points[points.len() - 1]), (FROM, TO));
            // What people take hold of is on the line.
            if let Some(grip) = course.grip(FROM, TO) {
                let near = |pair: &[PicPoint]| {
                    super::super::geom::distance_to_segment(grip, pair[0], pair[1])
                };
                let nearest = points.windows(2).map(near).fold(f32::MAX, f32::min);
                assert!(nearest < 0.1, "{bend:?} is {nearest} away");
            }
        }
        let step = Bend::Step.course(FROM, TO, AREA).points(FROM, TO);
        let corners = [PicPoint::new(200.0, 100.0), PicPoint::new(200.0, 200.0)];
        assert_eq!(step[1..3], corners);
    }

    #[test]
    fn a_bend_keeps_its_shape_when_an_end_moves() {
        let ends = [FROM, TO];
        // The corner was right above the end, and still is.
        let elsewhere = [FROM, PicPoint::new(50.0, 380.0)];
        let corner = Bend::Corner.course(FROM, TO, AREA);
        let moved = corner.stretched(ends, elsewhere, AREA);
        assert_eq!(moved, Course::Corner(PicPoint::new(50.0, 100.0)));
        // A curve that is turned as a whole looks the same.
        let flat = [PicPoint::new(100.0, 200.0), PicPoint::new(300.0, 200.0)];
        let upright = [PicPoint::new(200.0, 100.0), PicPoint::new(200.0, 300.0)];
        let curve = Course::Curve(PicPoint::new(200.0, 160.0));
        let Course::Curve(turned) = curve.stretched(flat, upright, AREA) else {
            unreachable!("a curve stays a curve");
        };
        assert!(
            turned.distance(PicPoint::new(240.0, 200.0)) < 1e-3,
            "{turned:?}"
        );
        // An arrow as flat as this one has nothing to keep a share of.
        let flat_step = Bend::Step.course(flat[0], flat[1], AREA);
        let moved = flat_step.stretched(flat, ends, AREA);
        assert!(moved.point().unwrap().is_finite());
    }

    #[test]
    fn shift_makes_a_bend_even() {
        let corner = Bend::Corner.course(FROM, TO, AREA);
        let near_the_other = PicPoint::new(120.0, 190.0);
        let square = corner.shaped(near_the_other, [FROM, TO], true);
        assert_eq!(square, Course::Corner(PicPoint::new(100.0, 200.0)));
        let free = corner.shaped(near_the_other, [FROM, TO], false);
        assert_eq!(free, Course::Corner(near_the_other));
        let ends = [PicPoint::new(100.0, 100.0), PicPoint::new(200.0, 100.0)];
        let curve = Course::Curve(PicPoint::new(150.0, 80.0));
        let even = curve.shaped(PicPoint::new(120.0, 60.0), ends, true);
        assert_eq!(even, Course::Curve(PicPoint::new(150.0, 60.0)));
        let step = Bend::Step.course(FROM, TO, AREA);
        let aside = step.shaped(PicPoint::new(350.0, 10.0), [FROM, TO], false);
        assert_eq!(aside, Course::Step(PicPoint::new(350.0, 150.0)));
        assert_eq!(aside.shaped(FROM, [FROM, TO], true), step);
    }

    #[test]
    fn a_way_can_be_cut_at_both_ends_but_not_to_nothing() {
        let points = [
            PicPoint::new(0.0, 0.0),
            PicPoint::new(10.0, 0.0),
            PicPoint::new(10.0, 10.0),
        ];
        let shorter = [
            PicPoint::new(4.0, 0.0),
            PicPoint::new(10.0, 0.0),
            PicPoint::new(10.0, 3.0),
        ];
        assert_eq!(trimmed(&points, 4.0, 7.0).unwrap(), shorter);
        // Past the corner from one side.
        assert_eq!(trimmed(&points, 12.0, 0.0).unwrap().len(), 2);
        assert_eq!(trimmed(&points, 0.0, 0.0).unwrap(), points);
        assert!(trimmed(&points, 15.0, 6.0).is_none());
        assert!(trimmed(&[], 0.0, 0.0).is_none());
    }
}

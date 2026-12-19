//! The points of a hand-drawn line, cleaned of noise and kept small.
//!
//! A line is made one point at a time by a `StrokeBuilder`. A point costs the same however long the
//! line is already, and the points that were left out are forgotten, so people may draw for as long as
//! they like and the memory stays the same. `Stroke::new` runs the very same builder.

use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

use super::geom::{PicPoint, PicRect};

/// A shape needs far fewer points than this. One stroke of this many points is about 24 KB, so 500
/// marks stay under 12 MB. Measured with the painter: a line this long is repainted in about 2 ms, so
/// one move of the pen stays under 4 ms, and it grows with the number of points.
pub const MAX_STROKE_POINTS: usize = 3_000;

/// Half a pixel is below what a 4 px pen shows, so points that stray less than this add nothing, and a
/// point closer than this to the one before it is no new point.
const TOLERANCE: f32 = 0.5;

/// Each time a line is too long, its tolerance grows by this share, so that a round takes away only
/// the turns that matter least.
const GROWTH: f32 = 1.25;

/// The tolerance stops growing here, far beyond any picture, so that it never reaches infinity.
const WIDEST_TOLERANCE: f32 = (1 << 29) as f32;

/// A line that is too long is thinned down to this many turns, so that the next thinning is a good many
/// points away and the work is shared by all of them.
const THINNED_TO: usize = MAX_STROKE_POINTS - MAX_STROKE_POINTS / 8;

const _: () = assert!(THINNED_TO > 4 && THINNED_TO + 1 < MAX_STROKE_POINTS);

/// At least two distinct points, none of them NaN or infinite, at most `MAX_STROKE_POINTS`.
#[derive(Clone, PartialEq)]
pub struct Stroke(Arc<[PicPoint]>);

impl Stroke {
    /// `None` when fewer than two distinct usable points are left.
    pub fn new(points: &[PicPoint]) -> Option<Self> {
        let mut builder = StrokeBuilder::new();
        for p in points {
            builder.push(*p);
        }
        builder.stroke()
    }

    pub fn points(&self) -> &[PicPoint] {
        &self.0
    }

    /// The same stroke when all of it is inside `area`. Otherwise the line as it would have been drawn
    /// with the pointer held to the area: it runs along the edge, not straight across to where the
    /// outside points were pulled.
    pub fn clamped_to(&self, area: PicRect) -> Option<Self> {
        if self.0.iter().all(|p| area.contains(*p)) {
            return Some(self.clone());
        }
        let mut builder = StrokeBuilder::within(area);
        let mut from = None;
        for p in self.0.iter() {
            if let Some(from) = from {
                for crossing in crossings(from, *p, area) {
                    builder.push(crossing);
                }
            }
            builder.push(*p);
            from = Some(*p);
        }
        builder.stroke()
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

/// A line as it grows. Points that are not numbers, and points that sit on top of the one before, are
/// ignored. What is kept of the line stays the same while it grows, so it does not tremble while people
/// draw, until it has more turns than a stroke may have: then the turns that matter least go, and the
/// line goes on growing to wherever the pointer goes.
#[derive(Clone, Debug)]
pub struct StrokeBuilder {
    /// Every point is pulled inside this, so a line that is dragged off the picture runs along its edge.
    area: Option<PicRect>,
    /// How far the line may stray from the points it was given. It grows when the line is thinned.
    tolerance: f32,
    /// `None` until the first point.
    line: Option<Line>,
}

#[derive(Clone, Debug)]
struct Line {
    /// Where the line turned, from its first point. The last of them is where `sight` starts.
    corners: Vec<PicPoint>,
    /// The newest point. It becomes a corner when the line turns after it.
    newest: PicPoint,
    /// Whether any point came after the first.
    grown: bool,
    sight: Sight,
}

impl StrokeBuilder {
    /// A line that goes wherever its points go.
    pub fn new() -> Self {
        Self {
            area: None,
            tolerance: TOLERANCE,
            line: None,
        }
    }

    /// A line that is held to `area`: each point is pulled inside it before anything else is done.
    pub fn within(area: PicRect) -> Self {
        Self {
            area: Some(area),
            ..Self::new()
        }
    }

    /// Takes in the next point of the line, with the same small work for every point.
    pub fn push(&mut self, p: PicPoint) {
        if !p.is_finite() {
            return;
        }
        let p = self.area.map_or(p, |area| area.clamp_point(p));
        let Some(line) = &mut self.line else {
            self.line = Some(Line::start(p, self.tolerance));
            return;
        };
        if line.newest.distance(p) < TOLERANCE {
            return;
        }
        line.add(p, self.tolerance);
        if line.corners.len() >= MAX_STROKE_POINTS {
            self.thin();
        }
    }

    /// The line as it is now, or `None` while fewer than two distinct points came in.
    pub fn stroke(&self) -> Option<Stroke> {
        let line = self.line.as_ref().filter(|line| line.grown)?;
        Some(Stroke(line.points().collect()))
    }

    /// Makes room for more turns by dropping the ones that change the line least. The tolerance goes up
    /// in small steps, only until enough is gone, so that nobody sees the line change.
    fn thin(&mut self) {
        let Some(line) = &mut self.line else {
            return;
        };
        while line.corners.len() > THINNED_TO && self.tolerance < WIDEST_TOLERANCE {
            self.tolerance = (self.tolerance * GROWTH).min(WIDEST_TOLERANCE);
            line.corners = simplify(&line.corners, self.tolerance);
        }
        // Turns that are wider apart than any picture are all that matter, so there is nothing least
        // to drop. The limit is a promise, so keep it with every other point.
        while line.corners.len() > THINNED_TO {
            line.corners = every_other(&line.corners);
        }
    }
}

impl Default for StrokeBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    fn start(first: PicPoint, tolerance: f32) -> Self {
        Self {
            corners: vec![first],
            newest: first,
            grown: false,
            sight: Sight::from(first, tolerance),
        }
    }

    /// Follows the line to `p` and keeps a point only where a straight line from the last kept one
    /// would miss something in between. A line that comes back has to keep the place where it turned.
    fn add(&mut self, p: PicPoint, tolerance: f32) {
        if !self.sight.holds(p) {
            self.corners.push(self.newest);
            self.sight = Sight::from(self.newest, tolerance);
        }
        self.sight.pass(p);
        self.newest = p;
        self.grown = true;
    }

    /// The corners and the newest point: the line as it looks now.
    fn points(&self) -> impl Iterator<Item = PicPoint> + '_ {
        let corners = self.corners.iter().copied();
        corners.chain(self.grown.then_some(self.newest))
    }
}

/// The same line with fewer turns: what a builder does, for a line that is there already.
fn simplify(points: &[PicPoint], tolerance: f32) -> Vec<PicPoint> {
    let Some((first, rest)) = points.split_first() else {
        return Vec::new();
    };
    let mut line = Line::start(*first, tolerance);
    for p in rest {
        line.add(*p, tolerance);
    }
    line.points().collect()
}

/// Half of the points, the first and the last among them.
fn every_other(points: &[PicPoint]) -> Vec<PicPoint> {
    let mut kept: Vec<PicPoint> = points.iter().copied().step_by(2).collect();
    if let Some(last) = points.last().filter(|_| points.len().is_multiple_of(2)) {
        kept.push(*last);
    }
    kept
}

/// Where a straight line from `a` to `b` crosses the sides of `area`, in the order it passes them. A line
/// that is held to `area` turns at each of these places and nowhere else.
fn crossings(a: PicPoint, b: PicPoint, area: PicRect) -> Vec<PicPoint> {
    let sides = [
        (a.x, b.x, area.left),
        (a.x, b.x, area.right),
        (a.y, b.y, area.top),
        (a.y, b.y, area.bottom),
    ];
    // A side that the line never meets gives a share that is infinite or not a number, which is out.
    let mut shares: Vec<f32> = sides
        .iter()
        .map(|(from, to, side)| (side - from) / (to - from))
        .filter(|share| *share > 0.0 && *share < 1.0)
        .collect();
    shares.sort_by(f32::total_cmp);
    let at = |share: f32| PicPoint::new(a.x + share * (b.x - a.x), a.y + share * (b.y - a.y));
    shares.into_iter().map(at).collect()
}

/// Which way the line may go on from a kept point and still pass everything since then closely.
#[derive(Clone, Debug)]
struct Sight {
    from: PicPoint,
    tolerance: f32,
    /// How far away the line has been.
    reach: f32,
    cone: Option<Cone>,
}

/// Angles in radians. The two sides are measured from the middle, so that they never jump at half a
/// turn.
#[derive(Clone, Debug)]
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

    /// A hand that wanders all over a picture of 1000 by 1000, a few tens of pixels at a time.
    fn scribble(count: usize) -> Vec<PicPoint> {
        let mut seed = 12_345u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let (mut x, mut y) = (500.0, 500.0);
        (0..count)
            .map(|_| {
                x = (x + next() * 60.0).clamp(0.0, 1000.0);
                y = (y + next() * 60.0).clamp(0.0, 1000.0);
                pt(x, y)
            })
            .collect()
    }

    /// Up and down between 0 and `height` at every step of one pixel.
    fn zigzag(count: usize, height: f32) -> Vec<PicPoint> {
        let high = |i: usize| if i.is_multiple_of(2) { 0.0 } else { height };
        (0..count).map(|i| pt(i as f32, high(i))).collect()
    }

    /// How far the point that is farthest from the line is away from it.
    fn worst_miss(raw: &[PicPoint], stroke: &Stroke) -> f32 {
        let miss = |p: &PicPoint| {
            let near = |pair: &[PicPoint]| distance_to_segment(*p, pair[0], pair[1]);
            stroke
                .points()
                .windows(2)
                .map(near)
                .fold(f32::MAX, f32::min)
        };
        raw.iter().map(miss).fold(0.0, f32::max)
    }

    fn size_of(builder: &StrokeBuilder) -> usize {
        builder.stroke().map_or(0, |s| s.points().len())
    }

    #[test]
    fn a_line_of_fifty_thousand_points_still_ends_where_the_pointer_is() {
        let mut raw = scribble(50_000);
        raw.push(pt(1_500.0, 1_500.0));
        let s = Stroke::new(&raw).unwrap();
        assert!(s.points().len() <= MAX_STROKE_POINTS);
        assert_eq!(s.points().first(), raw.first());
        assert_eq!(s.points().last(), raw.last());
        // A smooth line of as many points is not thinned at all, and ends there too.
        let long: Vec<PicPoint> = (0..50_000)
            .map(|i| pt(i as f32 * 0.6, (i as f32 * 0.001).sin() * 80.0))
            .collect();
        let s = Stroke::new(&long).unwrap();
        assert_eq!(s.points().last(), long.last());
        assert!(worst_miss(&long, &s) <= 2.0 * TOLERANCE);
    }

    #[test]
    fn a_line_below_the_limit_keeps_what_it_had_while_it_grows() {
        let raw = loops(3_000);
        let mut builder = StrokeBuilder::new();
        let mut before: Option<Stroke> = None;
        for (n, p) in raw.iter().enumerate() {
            builder.push(*p);
            let Some(after) = builder.stroke() else {
                continue;
            };
            if let Some(before) = &before {
                let (_, had) = before.points().split_last().unwrap();
                assert!(after.points().starts_with(had), "at {n}");
            }
            before = Some(after);
        }
        let after = before.unwrap();
        assert_eq!(builder.tolerance, TOLERANCE, "it was thinned");
        assert!(after.points().len() > 100);
        assert_eq!(Some(after), Stroke::new(&raw));
    }

    #[test]
    fn a_line_above_the_limit_only_changes_when_it_is_thinned() {
        let raw = scribble(30_000);
        let mut builder = StrokeBuilder::new();
        let (mut before, mut tolerance, mut thinned) = (None::<Stroke>, TOLERANCE, 0);
        for (n, p) in raw.iter().enumerate() {
            builder.push(*p);
            let Some(after) = builder.stroke() else {
                continue;
            };
            if let Some(before) = &before {
                let (_, had) = before.points().split_last().unwrap();
                if builder.tolerance == tolerance {
                    assert!(after.points().starts_with(had), "at {n}");
                } else {
                    thinned += 1;
                }
            }
            (before, tolerance) = (Some(after), builder.tolerance);
        }
        // It was thinned now and then, and not at every point.
        assert!((2..200).contains(&thinned), "{thinned} times");
    }

    #[test]
    fn a_point_that_is_too_close_to_the_last_one_that_counted_is_skipped() {
        let mut builder = StrokeBuilder::new();
        builder.push(pt(0.0, 0.0));
        assert!(builder.stroke().is_none());
        // Each is near the one before, but the third is half a pixel from the first.
        for x in [0.3, 0.45, 0.6] {
            builder.push(pt(x, 0.0));
        }
        builder.push(pt(10.0, 0.0));
        let s = builder.stroke().unwrap();
        assert_eq!(s.points(), [pt(0.0, 0.0), pt(10.0, 0.0)]);
    }

    #[test]
    fn points_that_are_not_numbers_are_ignored_whenever_they_come() {
        let mut builder = StrokeBuilder::new();
        builder.push(pt(f32::NAN, 0.0));
        builder.push(pt(0.0, f32::INFINITY));
        assert!(builder.stroke().is_none());
        for p in [pt(0.0, 0.0), pt(f32::NEG_INFINITY, 5.0), pt(30.0, 0.0)] {
            builder.push(p);
        }
        builder.push(pt(f32::NAN, f32::NAN));
        let s = builder.stroke().unwrap();
        assert_eq!(s.points(), [pt(0.0, 0.0), pt(30.0, 0.0)]);
        // Held to a picture, they are refused before they are pulled onto it.
        let mut held = StrokeBuilder::within(PicRect::new(0.0, 0.0, 100.0, 100.0));
        held.push(pt(f32::NAN, 50.0));
        held.push(pt(f32::INFINITY, 50.0));
        assert!(held.stroke().is_none());
    }

    #[test]
    fn the_limit_holds_whatever_comes_in() {
        let wide = f32::MAX;
        let as_wide_as_numbers_go = |i: usize| {
            let side = if i.is_multiple_of(2) { -wide } else { wide };
            pt(side, side)
        };
        let spiral = |i: usize| {
            let (turn, reach) = (i as f32 * 0.7, i as f32 * 0.05);
            pt(500.0 + reach * turn.cos(), 500.0 + reach * turn.sin())
        };
        let inputs: [(&str, Vec<PicPoint>); 5] = [
            ("noise", scribble(40_000)),
            ("a tight zigzag", zigzag(40_000, 40.0)),
            ("a spiral", (0..40_000).map(spiral).collect()),
            (
                "a zigzag across all numbers",
                (0..40_000).map(as_wide_as_numbers_go).collect(),
            ),
            (
                "a zigzag as high as a picture can be",
                (0..40_000)
                    .map(|i| pt(i as f32 * 1.0e20, if i % 2 == 0 { 0.0 } else { 1.0e30 }))
                    .collect(),
            ),
        ];
        for (what, raw) in inputs {
            let mut builder = StrokeBuilder::new();
            for (n, p) in raw.iter().enumerate() {
                builder.push(*p);
                if n % 97 == 0 {
                    assert!(size_of(&builder) <= MAX_STROKE_POINTS, "{what} at {n}");
                }
            }
            let s = builder.stroke().unwrap();
            assert!(s.points().len() <= MAX_STROKE_POINTS, "{what}");
            assert!(s.points().iter().all(|p| p.is_finite()), "{what}");
            assert_eq!(s.points().first(), raw.first(), "{what}");
            assert_eq!(s.points().last(), raw.last(), "{what}");
        }
    }

    #[test]
    fn turns_wider_than_any_picture_are_thinned_by_halves() {
        // No tolerance that a picture could use makes these turns small, so only halving keeps the limit.
        let mut builder = StrokeBuilder::new();
        let ends = [pt(-f32::MAX, 0.0), pt(f32::MAX, 0.0)];
        for i in 0..20_000 {
            builder.push(ends[i % 2]);
        }
        assert_eq!(builder.tolerance, WIDEST_TOLERANCE);
        let s = builder.stroke().unwrap();
        assert!(s.points().len() <= MAX_STROKE_POINTS);
        assert!(s.points().len() > 100);
        assert_eq!(s.points().last(), ends.last());
    }

    #[test]
    fn a_tight_zigzag_above_the_limit_stays_close_to_what_was_drawn() {
        // 6,000 turns, each a step of one pixel along and up or down by the height: more than a stroke
        // may keep, so some of the turns must go.
        for height in [3.0, 8.0] {
            let raw = zigzag(6_000, height);
            let s = Stroke::new(&raw).unwrap();
            assert!(s.points().len() <= MAX_STROKE_POINTS);
            // Thinning stopped at about as much as it had to: it did not flatten the zigzag all at once.
            assert!(s.points().len() >= 500, "{} points", s.points().len());
            // Nothing is farther from the line than the zigzag is high.
            let worst = worst_miss(&raw, &s);
            assert!(worst <= height, "{worst} off a zigzag of {height}");
            assert_eq!(s.points().last(), raw.last());
        }
    }

    #[test]
    fn thinning_drops_the_small_turns_and_keeps_the_big_ones() {
        // A shake of 3 pixels that is too long for a stroke, with a bump of 30 pixels in the middle.
        let mut raw = zigzag(2_000, 3.0);
        raw.extend((0..30).map(|i| pt(2_000.0 + i as f32, -(i.min(29 - i) as f32) * 2.0)));
        raw.extend(
            zigzag(2_000, 3.0)
                .into_iter()
                .map(|p| p.offset(2_030.0, 0.0)),
        );
        let s = Stroke::new(&raw).unwrap();
        assert!(s.points().len() <= MAX_STROKE_POINTS);
        let apex = pt(2_014.0, -28.0);
        let nearest = |p: &PicPoint| p.distance(apex);
        let off = s.points().iter().map(nearest).fold(f32::MAX, f32::min);
        assert!(off <= 2.0, "the bump is {off} away");
        assert!(worst_miss(&raw, &s) <= 3.5);
    }

    #[test]
    fn a_line_that_was_thinned_goes_on_to_wherever_the_pointer_goes() {
        let mut builder = StrokeBuilder::new();
        for p in scribble(20_000) {
            builder.push(p);
        }
        assert!(builder.tolerance > TOLERANCE, "it was not thinned");
        let far = [
            pt(2_000.0, 1_000.0),
            pt(2_000.0, 3_000.0),
            pt(-500.0, 3_000.0),
        ];
        for p in far {
            builder.push(p);
        }
        let s = builder.stroke().unwrap();
        assert_eq!(s.points().last(), far.last());
        assert!(s.points().ends_with(&far[..2]) || s.points().ends_with(&far[1..]));
    }

    #[test]
    fn every_other_point_is_a_half_that_keeps_both_ends() {
        let line: Vec<PicPoint> = (0..7).map(|i| pt(i as f32, 0.0)).collect();
        assert_eq!(every_other(&line).len(), 4);
        assert_eq!(every_other(&line[..6]).len(), 4);
        for n in [2, 3, 4, 5, 6, 7] {
            let half = every_other(&line[..n]);
            assert_eq!(half.first(), line.first());
            assert_eq!(half.last(), line[..n].last());
        }
    }

    #[test]
    fn a_stroke_that_is_inside_comes_back_as_it_was() {
        let inside = PicRect::new(0.0, 0.0, 1_000.0, 1_000.0);
        let s = Stroke::new(&loops(900)).unwrap();
        let same = s.clamped_to(inside).unwrap();
        assert!(Arc::ptr_eq(&s.0, &same.0));
        // Right on the edge is inside.
        let edge = Stroke::new(&[pt(0.0, 0.0), pt(1_000.0, 0.0), pt(1_000.0, 1_000.0)]).unwrap();
        assert!(edge.clamped_to(inside).unwrap() == edge);
    }

    #[test]
    fn a_line_dragged_off_the_picture_runs_along_its_edge() {
        let area = PicRect::new(0.0, 0.0, 400.0, 300.0);
        let mut builder = StrokeBuilder::within(area);
        // One pixel at a time, up and to the right, far past the corner.
        for i in 0..=650 {
            builder.push(pt(350.0 + i as f32, 250.0 - i as f32));
        }
        let s = builder.stroke().unwrap();
        assert!(s.points().len() <= 4, "{:?}", s.points());
        assert!(s.points().iter().all(|p| area.contains(*p)));
        // After the first point, none of it is away from the right edge.
        assert!(s.points()[1..].iter().all(|p| p.x == 400.0));
        assert_eq!(s.points().last(), Some(&pt(400.0, 0.0)));
        // Nothing swings through the picture: the middle of the edge is on the line.
        let on_edge = |pair: &[PicPoint]| distance_to_segment(pt(400.0, 100.0), pair[0], pair[1]);
        let off = s.points().windows(2).map(on_edge).fold(f32::MAX, f32::min);
        assert!(off < 0.01, "{off}");
    }

    #[test]
    fn a_stroke_that_was_drawn_off_the_picture_is_made_to_run_along_the_edge() {
        let area = PicRect::new(0.0, 0.0, 400.0, 300.0);
        // As a straight line is kept: its two ends.
        let s = Stroke::new(&[pt(350.0, 250.0), pt(1_000.0, -400.0)]).unwrap();
        let held = s.clamped_to(area).unwrap();
        // The line leaves by the right edge, and then it follows that edge up to the corner.
        let right_edge = [pt(350.0, 250.0), pt(400.0, 200.0), pt(400.0, 0.0)];
        assert_near(held.points(), &right_edge);
        // The same when the stroke came in from outside and went out again.
        let across = [pt(-100.0, 150.0), pt(500.0, 150.0), pt(500.0, -200.0)];
        let held = Stroke::new(&across).unwrap().clamped_to(area).unwrap();
        let along_the_edges = [pt(0.0, 150.0), pt(400.0, 150.0), pt(400.0, 0.0)];
        assert_near(held.points(), &along_the_edges);
    }

    fn assert_near(got: &[PicPoint], want: &[PicPoint]) {
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (got_point, want_point) in got.iter().zip(want) {
            assert!(got_point.distance(*want_point) < 0.01, "{got:?}");
        }
    }

    #[test]
    fn extent_covers_all_points() {
        let s = Stroke::new(&[pt(5.0, 9.0), pt(1.0, 2.0), pt(8.0, 4.0)]).unwrap();
        assert_eq!(s.extent(), PicRect::new(1.0, 2.0, 8.0, 9.0));
    }
}

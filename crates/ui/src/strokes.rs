//! Draws lines the way people chose them: with gaps, two side by side, or as a wave.

use std::f32::consts::TAU;

use domain::{
    document::{DOUBLE_APART, DOUBLE_WIDTH, LineStyle, WAVE_HEIGHT, WAVE_LENGTH},
    geometry::{DipPoint, DipRect},
};

use crate::{
    painter::{Nib, Painter},
    theme::Colour,
};

/// Points for each wave. Their corners are round, so this many look like a curve.
const WAVE_POINTS: f32 = 12.0;
/// Points for all waves of one line. A line that needs more goes on without waves.
const MOST_POINTS: usize = 40_000;
/// Points for a quarter of a circle.
const QUARTER: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// How wide a plain line is. All other styles are measured in this.
    pub width: f32,
    pub style: LineStyle,
}

impl From<f32> for Look {
    /// A plain line.
    fn from(width: f32) -> Self {
        let style = LineStyle::Solid;
        Self { width, style }
    }
}

impl Look {
    /// With gaps, if it has any.
    fn nib(self) -> Nib {
        Nib {
            width: self.width,
            gaps: gaps(self.style),
        }
    }

    fn wave(self) -> Wave {
        Wave {
            height: self.width * WAVE_HEIGHT,
            length: self.width * WAVE_LENGTH,
        }
    }
}

/// How long a dash, the gap after it, the next dash and so on are, in line widths. Round ends make each
/// dash one width longer and each gap as much shorter.
fn gaps(style: LineStyle) -> &'static [f32] {
    match style {
        LineStyle::Solid | LineStyle::Double | LineStyle::Wave => &[],
        LineStyle::Dashed => &[2.2, 2.6],
        LineStyle::LongDashed => &[6.0, 3.0],
        LineStyle::Dotted => &[0.0, 2.0],
        LineStyle::DashDot => &[3.6, 2.4, 0.0, 2.4],
        LineStyle::DashDotDot => &[3.6, 2.2, 0.0, 2.0, 0.0, 2.2],
    }
}

/// A line that people draw by hand. Its beginning stays as it is while they go on.
pub fn along(p: &Painter, points: &[DipPoint], look: Look, colour: Colour) {
    match look.style {
        LineStyle::Double => beside(p, points, look, colour),
        LineStyle::Wave => {
            let waves = waves(&Way::new(points, false), look.wave());
            p.line(&waves, look.width, colour);
        }
        _ => p.line(points, look.nib(), colour),
    }
}

/// A line between two ends that are known. A whole number of waves fits between them.
pub fn between(p: &Painter, points: &[DipPoint], look: Look, colour: Colour) {
    if look.style != LineStyle::Wave {
        return along(p, points, look, colour);
    }
    let way = Way::new(points, false);
    let wave = look.wave().fitted(way.length(), 0.5);
    p.line(&waves(&way, wave), look.width, colour);
}

/// What a line goes around.
#[derive(Clone, Copy)]
pub enum Outline<'a> {
    /// With corners of this radius.
    Box(DipRect, f32),
    Oval(DipRect),
    Corners(&'a [DipPoint]),
}

impl Outline<'_> {
    fn draw(self, p: &Painter, nib: Nib, colour: Colour) {
        match self {
            Self::Box(r, radius) => p.outline(r, radius, nib, colour),
            Self::Oval(r) => p.oval(r, Some(nib), colour),
            Self::Corners(corners) => p.polygon(corners, Some(nib), colour),
        }
    }

    /// Once around it.
    fn points(self) -> Vec<DipPoint> {
        match self {
            Self::Box(r, radius) => round_corners(r, radius, radius),
            Self::Oval(r) => round_corners(r, r.w / 2.0, r.h / 2.0),
            Self::Corners(corners) => corners.to_vec(),
        }
    }
}

/// A line all around something. Its style fits, so that nobody can see where it begins.
pub fn around(p: &Painter, outline: Outline, look: Look, colour: Colour) {
    match look.style {
        LineStyle::Double => around_twice(p, outline, look.width, colour),
        LineStyle::Wave => {
            let way = Way::new(&outline.points(), true);
            let wave = look.wave().fitted(way.length(), 1.0);
            p.polygon(&waves(&way, wave), Some(look.width.into()), colour);
        }
        _ => outline.draw(p, look.nib(), colour),
    }
}

/// One line around it and one inside, as long as there is room for that one.
fn around_twice(p: &Painter, outline: Outline, width: f32, colour: Colour) {
    let nib = Nib::from(width * DOUBLE_WIDTH);
    outline.draw(p, nib, colour);
    let by = width * DOUBLE_APART;
    let has_room = |r: DipRect| r.w.min(r.h) > 2.0 * by;
    match outline {
        Outline::Box(r, radius) if has_room(r) => {
            Outline::Box(r.inset(by), (radius - by).max(0.0)).draw(p, nib, colour);
        }
        Outline::Oval(r) if has_room(r) => Outline::Oval(r.inset(by)).draw(p, nib, colour),
        Outline::Corners(corners) => {
            if let Some(corners) = inset(corners, by) {
                Outline::Corners(&corners).draw(p, nib, colour);
            }
        }
        Outline::Box(..) | Outline::Oval(_) => {}
    }
}

/// Two thin lines, one on each side of the way.
fn beside(p: &Painter, points: &[DipPoint], look: Look, colour: Colour) {
    let way = Way::new(points, false);
    for by in [-0.5, 0.5].map(|side| side * DOUBLE_APART * look.width) {
        let moved = way.points.iter().zip(&way.at);
        let moved = moved.map(|(point, at)| way.aside(*point, *at, look.width, by));
        p.line(
            &moved.collect::<Vec<_>>(),
            look.width * DOUBLE_WIDTH,
            colour,
        );
    }
}

#[derive(Clone, Copy)]
struct Wave {
    height: f32,
    length: f32,
}

impl Wave {
    /// A little longer or shorter, so that a whole number of these `parts` of it makes up `way`.
    fn fitted(self, way: f32, part: f32) -> Self {
        let count = (way / (self.length * part)).round().max(1.0);
        Self {
            length: way / (count * part),
            ..self
        }
    }
}

/// Follows the way and swings from one side to the other.
fn waves(way: &Way, wave: Wave) -> Vec<DipPoint> {
    let length = way.length();
    let step = wave.length / WAVE_POINTS;
    let is_sound = step > 0.0 && length > 0.0 && length.is_finite();
    if !is_sound {
        return way.points.clone();
    }
    let swung = |at: f32| {
        let swing = (at / wave.length * TAU).sin() * wave.height;
        way.aside(way.place(at), at, wave.length / 4.0, swing)
    };
    let count = (length / step) as usize;
    let last = count.min(MOST_POINTS);
    let mut points: Vec<DipPoint> = (0..=last).map(|i| swung(i as f32 * step)).collect();
    if way.is_closed {
        return points;
    }
    if count > MOST_POINTS {
        let reached = last as f32 * step;
        let rest = way.points.iter().zip(&way.at);
        points.extend(rest.filter(|(_, at)| **at > reached).map(|(p, _)| *p));
    } else {
        points.push(swung(length));
    }
    points
}

/// A line with the distance from its beginning to each of its points.
struct Way {
    points: Vec<DipPoint>,
    at: Vec<f32>,
    is_closed: bool,
}

impl Way {
    /// Where it `is_closed`, it goes back to its first point.
    fn new(points: &[DipPoint], is_closed: bool) -> Self {
        let mut points = points.to_vec();
        if is_closed {
            points.extend(points.first().copied());
        }
        let mut gone = 0.0;
        let mut last = points.first().copied().unwrap_or_default();
        let at = points.iter().map(|point| {
            gone += (point.x - last.x).hypot(point.y - last.y);
            last = *point;
            gone
        });
        Self {
            at: at.collect(),
            points,
            is_closed,
        }
    }

    fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The point this far from the beginning. Past the ends it is the end, or goes around again.
    fn place(&self, at: f32) -> DipPoint {
        let length = self.length();
        let at = if self.is_closed && length > 0.0 {
            at.rem_euclid(length)
        } else {
            at.clamp(0.0, length)
        };
        let next = self.at.partition_point(|a| *a < at).max(1);
        let around = |i: usize| Some((*self.points.get(i)?, *self.at.get(i)?));
        let (Some((a, from)), Some((b, to))) = (around(next - 1), around(next)) else {
            return self.points.last().copied().unwrap_or_default();
        };
        let share = if to > from {
            (at - from) / (to - from)
        } else {
            0.0
        };
        DipPoint {
            x: a.x + (b.x - a.x) * share,
            y: a.y + (b.y - a.y) * share,
        }
    }

    /// `point`, which is `at` on the way, moved to the side by `by`. What lies up to `sight` before and
    /// after it says where the side is, so that corners become round.
    fn aside(&self, point: DipPoint, at: f32, sight: f32, by: f32) -> DipPoint {
        let (a, b) = (self.place(at - sight), self.place(at + sight));
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length = dx.hypot(dy);
        if length <= f32::EPSILON {
            return point;
        }
        DipPoint {
            x: point.x - dy / length * by,
            y: point.y + dx / length * by,
        }
    }
}

/// Once around a box whose corners are quarters of an ellipse.
fn round_corners(r: DipRect, rx: f32, ry: f32) -> Vec<DipPoint> {
    let (left, right) = (r.x + rx, r.right() - rx);
    let (top, bottom) = (r.y + ry, r.bottom() - ry);
    let centres = [(right, bottom), (left, bottom), (left, top), (right, top)];
    let quarters = centres.into_iter().zip(0u8..);
    let points = quarters.flat_map(|((x, y), quarter)| {
        (0..=QUARTER).map(move |i| {
            let turn = f32::from(quarter) + f32::from(i) / f32::from(QUARTER);
            let (sin, cos) = (turn * TAU / 4.0).sin_cos();
            DipPoint {
                x: x + rx * cos,
                y: y + ry * sin,
            }
        })
    });
    points.collect()
}

/// The same figure with all sides moved in by `by`. Nothing where it is too small for that.
fn inset(corners: &[DipPoint], by: f32) -> Option<Vec<DipPoint>> {
    let next = || corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next());
    let sides: Vec<(f32, f32)> = sides.map(|(a, b)| (b.x - a.x, b.y - a.y)).collect();
    let area = corners.iter().zip(next());
    let area: f32 = area.map(|(a, b)| a.x * b.y - b.x * a.y).sum();
    let inward = |(x, y): (f32, f32)| {
        let length = x.hypot(y) * area.signum();
        (-y / length, x / length)
    };
    let before = sides.iter().cycle().skip(sides.len().checked_sub(1)?);
    let moved = corners.iter().zip(before.zip(&sides));
    let moved = moved.map(|(corner, (before, after))| {
        let (a, b) = (inward(*before), inward(*after));
        let far = by / (1.0 + a.0 * b.0 + a.1 * b.1);
        DipPoint {
            x: corner.x + (a.0 + b.0) * far,
            y: corner.y + (a.1 + b.1) * far,
        }
    });
    let moved: Vec<DipPoint> = moved.collect();
    // A side that now runs the other way has been moved past the middle.
    let next = moved.iter().cycle().skip(1);
    let mut kept = moved.iter().zip(next).zip(&sides);
    kept.all(|((a, b), side)| (b.x - a.x) * side.0 + (b.y - a.y) * side.1 > 0.0)
        .then_some(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> DipPoint {
        DipPoint { x, y }
    }

    const WAVE: Wave = Wave {
        height: 3.0,
        length: 24.0,
    };

    #[test]
    fn a_wave_swings_to_both_sides_and_ends_where_the_line_ends() {
        let way = Way::new(&[at(0.0, 0.0), at(100.0, 0.0)], false);
        let points = waves(&way, WAVE.fitted(way.length(), 0.5));
        let (first, last) = (points[0], points[points.len() - 1]);
        assert!(first.x.abs() < 1e-3 && first.y.abs() < 1e-3);
        assert!(
            (last.x - 100.0).abs() < 0.1 && last.y.abs() < 0.1,
            "{last:?}"
        );
        let high = points.iter().map(|p| p.y).fold(0.0, f32::max);
        let low = points.iter().map(|p| p.y).fold(0.0, f32::min);
        assert!((2.8..3.01).contains(&high) && (-3.01..-2.8).contains(&low));
    }

    #[test]
    fn a_wave_that_goes_on_keeps_its_beginning() {
        let line = |count: u16| -> Vec<DipPoint> {
            let points = (0..count).map(|i| at(f32::from(i) * 5.0, f32::from(i % 7)));
            points.collect()
        };
        let wave = |count| waves(&Way::new(&line(count), false), WAVE);
        let (before, after) = (wave(40), wave(80));
        // All but what is less than one wave away from the old end.
        let settled = before.len() - WAVE_POINTS as usize;
        for (a, b) in before[..settled].iter().zip(&after) {
            assert!((a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3);
        }
    }

    #[test]
    fn a_wave_around_a_figure_has_no_seam() {
        let corners = [at(0.0, 0.0), at(90.0, 0.0), at(90.0, 70.0), at(0.0, 70.0)];
        let way = Way::new(&corners, true);
        let wave = WAVE.fitted(way.length(), 1.0);
        let points = waves(&way, wave);
        let step = wave.length / WAVE_POINTS;
        let next = points.iter().cycle().skip(1);
        for (a, b) in points.iter().zip(next) {
            let far = (b.x - a.x).hypot(b.y - a.y);
            assert!(far < 3.0 * step, "{a:?} to {b:?}");
        }
    }

    #[test]
    fn lines_without_a_length_or_without_end_are_harmless() {
        for points in [vec![], vec![at(3.0, 3.0)], vec![at(3.0, 3.0); 4]] {
            assert_eq!(waves(&Way::new(&points, false), WAVE), points);
        }
        // Longer than there are points for: the rest of it is straight, and there.
        let long = [at(0.0, 0.0), at(5.0, 0.0), at(1e6, 0.0)];
        let points = waves(&Way::new(&long, false), WAVE);
        assert_eq!(points.last(), Some(&at(1e6, 0.0)));
        assert!(points.len() < MOST_POINTS + 5);
    }

    #[test]
    fn figures_shrink_evenly_until_nothing_is_left() {
        let square = [at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)];
        let smaller = [at(2.0, 2.0), at(8.0, 2.0), at(8.0, 8.0), at(2.0, 8.0)];
        assert_eq!(inset(&square, 2.0).unwrap(), smaller);
        let mut other_way = square;
        other_way.reverse();
        let mut inner = inset(&other_way, 2.0).unwrap();
        inner.reverse();
        assert_eq!(inner, smaller);
        assert!(inset(&square, 6.0).is_none());
        assert!(inset(&[], 1.0).is_none());
    }

    #[test]
    fn an_oval_is_round_all_the_way() {
        let r = DipRect::new(10.0, 20.0, 80.0, 40.0);
        for p in round_corners(r, 40.0, 20.0) {
            let (x, y) = ((p.x - 50.0) / 40.0, (p.y - 40.0) / 20.0);
            assert!((x.hypot(y) - 1.0).abs() < 1e-3);
        }
    }
}

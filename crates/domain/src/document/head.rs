//! What is at the ends of an arrow.

use super::course::trimmed;
use super::geom::{Circle, PicPoint};
use super::line::{Line, LineStyle};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Head {
    /// Two lines that meet at the tip, as the design draws it.
    #[default]
    Open,
    Solid,
    /// Solid, with a notch at the back.
    Sharp,
    Hollow,
    Dot,
    /// An open head at each end.
    Both,
    /// A short line across each end, to show how far something reaches.
    Bars,
    Nothing,
}

/// Each side of a head is this long and leans this many radians off the shaft, in design units.
const LENGTH: f32 = 18.0;
const ANGLE: f32 = 0.5;
/// The sides of a sharp head are longer and lean less.
const SHARP_LENGTH: f32 = 1.25;
const SHARP_ANGLE: f32 = 0.42;
/// How deep its notch is, as a share of the head.
const NOTCH: f32 = 0.28;
/// How large a dot is and how far a bar reaches to each side, as shares of the length of a side.
const DOT: f32 = 0.42;
const BAR: f32 = 0.5;
/// Two lines side by side end this much before an open head, in widths of a plain line. They would stick
/// out of it.
const DOUBLE_ENDS: f32 = 1.5;

/// A piece of an arrow, as it has to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// A line through these points that never has gaps.
    Line(Vec<PicPoint>),
    /// The same, back to the first point.
    Ring(Vec<PicPoint>),
    /// Full of colour between these corners.
    Full(Vec<PicPoint>),
    Disc(Circle),
}

/// Everything there is to draw of an arrow.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    /// The part that can have gaps or waves. Nothing where the head is longer than the arrow.
    pub shaft: Option<Vec<PicPoint>>,
    pub parts: Vec<Part>,
}

impl Head {
    /// In the order in which people see them.
    pub const ALL: [Self; 8] = [
        Self::Open,
        Self::Solid,
        Self::Sharp,
        Self::Hollow,
        Self::Dot,
        Self::Both,
        Self::Bars,
        Self::Nothing,
    ];

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Solid => "solid",
            Self::Sharp => "sharp",
            Self::Hollow => "hollow",
            Self::Dot => "dot",
            Self::Both => "both",
            Self::Bars => "bars",
            Self::Nothing => "nothing",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|head| head.key() == key)
    }

    /// The arrow that goes `way` with this head. `density` is how many pixels a design unit takes.
    pub fn arrow(self, way: &[PicPoint], line: Line, density: f32) -> Arrow {
        let size = LENGTH * line.width.times_in_head() * density;
        let back = End::new(way.iter().copied(), size);
        let there = End::new(way.iter().rev().copied(), size);
        let ends = match line.style {
            LineStyle::Double => DOUBLE_ENDS * line.width.units() * density,
            _ => 0.0,
        };
        let shaft = |start, end| trimmed(way, start, end);
        let depth = size * ANGLE.cos();
        let (shaft, parts) = match self {
            Self::Open => (shaft(0.0, ends), vec![Part::Line(there.wings(size))]),
            Self::Both => {
                let heads = [back, there].map(|end| Part::Line(end.wings(size)));
                (shaft(ends, ends), heads.into())
            }
            // A little of the shaft is under the head, or a gap would show between them.
            Self::Solid => (shaft(0.0, depth * 0.9), vec![Part::Full(there.wings(size))]),
            Self::Hollow => (shaft(0.0, depth), vec![Part::Ring(there.wings(size))]),
            Self::Sharp => {
                let side = size * SHARP_LENGTH;
                let (depth, half) = (side * SHARP_ANGLE.cos(), side * SHARP_ANGLE.sin());
                let notch = depth * (1.0 - NOTCH);
                let corners = [(depth, half), (0.0, 0.0), (depth, -half), (notch, 0.0)];
                let corners = corners.map(|(behind, aside)| there.at(behind, aside));
                (shaft(0.0, notch * 0.95), vec![Part::Full(corners.into())])
            }
            Self::Dot => {
                let (centre, radius) = (there.tip, size * DOT);
                (shaft(0.0, 0.0), vec![Part::Disc(Circle { centre, radius })])
            }
            Self::Bars => {
                let half = size * BAR;
                let bars = [back, there]
                    .map(|end| Part::Line(vec![end.at(0.0, half), end.at(0.0, -half)]));
                (shaft(0.0, 0.0), bars.into())
            }
            Self::Nothing => (shaft(0.0, 0.0), vec![]),
        };
        Arrow { shaft, parts }
    }
}

/// One end of an arrow, and the way it points.
#[derive(Clone, Copy)]
struct End {
    tip: PicPoint,
    cos: f32,
    sin: f32,
}

impl End {
    /// `way` begins at the tip and leads away from it. Its first `sight` pixels say where the tip points,
    /// so that a head sits well on a curve.
    fn new(way: impl Iterator<Item = PicPoint>, sight: f32) -> Self {
        let mut way = way.peekable();
        let tip = way.peek().copied().unwrap_or_default();
        let mut behind = tip;
        for point in way {
            let far = tip.distance(point);
            if far > sight {
                let share = (sight - tip.distance(behind)).max(0.0) / behind.distance(point);
                behind = behind.offset((point.x - behind.x) * share, (point.y - behind.y) * share);
                break;
            }
            behind = point;
        }
        let (sin, cos) = (tip.y - behind.y).atan2(tip.x - behind.x).sin_cos();
        Self { tip, cos, sin }
    }

    /// The point this far behind the tip and beside the shaft.
    fn at(self, behind: f32, aside: f32) -> PicPoint {
        self.tip.offset(
            -behind * self.cos - aside * self.sin,
            -behind * self.sin + aside * self.cos,
        )
    }

    /// From one corner to the tip and on to the other corner, with sides of this length.
    fn wings(self, side: f32) -> Vec<PicPoint> {
        let (behind, aside) = (side * ANGLE.cos(), side * ANGLE.sin());
        vec![self.at(behind, aside), self.tip, self.at(behind, -aside)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::line::LineWidth;

    const FROM: PicPoint = PicPoint::new(0.0, 0.0);
    const TO: PicPoint = PicPoint::new(100.0, 0.0);

    /// The three points of a head that is one line.
    fn wings(arrow: &Arrow) -> Option<&[PicPoint]> {
        arrow.parts.iter().find_map(|part| match part {
            Part::Line(wings) => Some(wings.as_slice()),
            _ => None,
        })
    }

    #[test]
    fn every_key_leads_back_to_its_head() {
        for head in Head::ALL {
            assert_eq!(Head::from_key(head.key()), Some(head));
        }
        assert_eq!(Head::from_key("round"), None);
    }

    #[test]
    fn the_corners_of_the_open_head_are_where_the_design_has_them() {
        let arrow = Head::Open.arrow(&[FROM, TO], Line::default(), 1.0);
        let (back, side) = (LENGTH * ANGLE.cos(), LENGTH * ANGLE.sin());
        let corners = wings(&arrow).unwrap();
        for (corner, aside) in [(corners[0], side), (corners[2], -side)] {
            assert!((corner.x - (100.0 - back)).abs() < 1e-3);
            assert!((corner.y - aside).abs() < 1e-3);
        }
        assert_eq!(corners[1], TO);
        let twice = Head::Open.arrow(&[FROM, TO], Line::default(), 2.0);
        assert!((100.0 - wings(&twice).unwrap()[0].x - 2.0 * back).abs() < 1e-3);
    }

    #[test]
    fn the_shaft_stays_behind_heads_that_would_show_it() {
        let thick = Line {
            width: LineWidth::nearest(11.0),
            ..Line::default()
        };
        for head in [Head::Solid, Head::Sharp, Head::Hollow] {
            let arrow = head.arrow(&[FROM, TO], thick, 1.0);
            let shaft = arrow.shaft.unwrap();
            assert_eq!(shaft[0], FROM);
            assert!(
                shaft[1].x < 80.0 && shaft[1].x > 40.0,
                "{head:?}: {shaft:?}"
            );
            // An arrow shorter than its head is only the head.
            let near = PicPoint::new(8.0, 0.0);
            let short = head.arrow(&[FROM, near], Line::default(), 1.0);
            assert_eq!((short.shaft, short.parts.len()), (None, 1));
        }
        let plain = Head::Nothing.arrow(&[FROM, TO], Line::default(), 1.0);
        assert_eq!((plain.shaft, plain.parts), (Some(vec![FROM, TO]), vec![]));
    }

    #[test]
    fn two_heads_look_away_from_each_other() {
        let arrow = Head::Both.arrow(&[FROM, TO], Line::default(), 1.0);
        let tips = arrow.parts.iter().map(|part| match part {
            Part::Line(wings) => (wings[1], wings[0].x - wings[1].x),
            _ => (FROM, 0.0),
        });
        let tips: Vec<_> = tips.collect();
        assert_eq!((tips[0].0, tips[1].0), (FROM, TO));
        assert!(tips[0].1 > 0.0 && tips[1].1 < 0.0);
    }

    #[test]
    fn a_head_points_where_the_last_part_of_the_way_goes() {
        let corner = PicPoint::new(100.0, 0.0);
        let down = PicPoint::new(100.0, 80.0);
        let arrow = Head::Open.arrow(&[FROM, corner, down], Line::default(), 1.0);
        let corners = wings(&arrow).unwrap();
        assert!((corners[0].y - corners[2].y).abs() < 1e-3 && corners[0].y < 80.0);
        // Nothing but a point has no direction, and is still harmless.
        let nowhere = Head::Both.arrow(&[FROM], Line::default(), 1.0);
        assert!(nowhere.shaft.is_none());
        assert!(wings(&nowhere).unwrap().iter().all(|p| p.is_finite()));
    }
}

//! The shapes that people draw around things or fill. Each one is as large as the box people drag.

use std::f32::consts::{PI, TAU};

use super::geom::{PicPoint, PicRect, distance_to_segment};

/// How round the corners of `Figure::Round` are, in design units.
pub const ROUND_CORNER: f32 = 14.0;

/// How far the inner corners of a star are from its middle, if the outer ones are at 1.
const STAR_INNER: f32 = 0.44;
/// For telling what is under the pointer, an ellipse has this many corners.
const ELLIPSE_CORNERS: u8 = 48;
/// Half the angle between two corners of a star.
const TENTH: f32 = PI / 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Figure {
    #[default]
    Box,
    Round,
    Ellipse,
    Triangle,
    Diamond,
    Pentagon,
    Hexagon,
    Star,
}

impl Figure {
    /// In the order in which people see them.
    pub const ALL: [Self; 8] = [
        Self::Box,
        Self::Round,
        Self::Ellipse,
        Self::Triangle,
        Self::Diamond,
        Self::Pentagon,
        Self::Hexagon,
        Self::Star,
    ];

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Round => "round",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::Diamond => "diamond",
            Self::Pentagon => "pentagon",
            Self::Hexagon => "hexagon",
            Self::Star => "star",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|figure| figure.key() == key)
    }

    /// The corners, once around, so that the figure touches all sides of `r`. What is round has nearly
    /// this outline.
    pub fn corners(self, r: PicRect) -> Vec<PicPoint> {
        let at = |(x, y): (f32, f32)| PicPoint::new(r.left + x * r.width(), r.top + y * r.height());
        let all = |corners: &[(f32, f32)]| corners.iter().copied().map(at).collect();
        match self {
            Self::Box | Self::Round => all(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Self::Triangle => all(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Self::Diamond => all(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            Self::Hexagon => all(&[
                (0.25, 0.0),
                (0.75, 0.0),
                (1.0, 0.5),
                (0.75, 1.0),
                (0.25, 1.0),
                (0.0, 0.5),
            ]),
            Self::Pentagon => (0..5).map(|i| at(fifth(i * 2, 1.0))).collect(),
            Self::Star => (0..10)
                .map(|i| at(fifth(i, if i % 2 == 0 { 1.0 } else { STAR_INNER })))
                .collect(),
            Self::Ellipse => (0..ELLIPSE_CORNERS)
                .map(|i| {
                    let turn = f32::from(i) / f32::from(ELLIPSE_CORNERS) * TAU;
                    at((0.5 + turn.cos() / 2.0, 0.5 + turn.sin() / 2.0))
                })
                .collect(),
        }
    }

    /// Whether a point is on the line of the figure, give or take `reach`, or inside a filled one.
    pub(super) fn is_under(self, r: PicRect, is_filled: bool, p: PicPoint, reach: f32) -> bool {
        is_on(&self.corners(r), is_filled, p, reach)
    }
}

/// Whether a point is on the line around `corners`, give or take `reach`, or inside a filled one.
pub(super) fn is_on(corners: &[PicPoint], is_filled: bool, p: PicPoint, reach: f32) -> bool {
    let next = corners.iter().cycle().skip(1);
    let mut is_inside = false;
    for (a, b) in corners.iter().zip(next) {
        if distance_to_segment(p, *a, *b) <= reach {
            return true;
        }
        // Every side that a line from the point to the far right crosses changes the answer.
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            is_inside ^= x > p.x;
        }
    }
    is_filled && is_inside
}

/// The corner of a star or a pentagon after `tenths` of the way around, from the top, as shares of the
/// box that the five outer corners touch.
fn fifth(tenths: u8, far: f32) -> (f32, f32) {
    let turn = f32::from(tenths) * TENTH;
    let half_width = (2.0 * TENTH).sin();
    let height = 1.0 + TENTH.cos();
    (
        0.5 + far * turn.sin() / (2.0 * half_width),
        (1.0 - far * turn.cos()) / height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: PicRect = PicRect::new(100.0, 50.0, 300.0, 150.0);

    #[test]
    fn every_figure_touches_all_sides_of_its_box_and_never_leaves_it() {
        for figure in Figure::ALL {
            let corners = figure.corners(R).into_iter();
            let reach = corners
                .map(|p| PicRect::between(p, p))
                .reduce(PicRect::union)
                .unwrap();
            for (a, b) in [
                (reach.left, R.left),
                (reach.top, R.top),
                (reach.right, R.right),
                (reach.bottom, R.bottom),
            ] {
                assert!((a - b).abs() < 0.01, "{figure:?}: {reach:?}");
            }
        }
    }

    #[test]
    fn the_middle_belongs_to_a_figure_only_when_it_is_filled() {
        let middle = PicPoint::new(200.0, 100.0);
        for figure in Figure::ALL {
            assert!(!figure.is_under(R, false, middle, 4.0), "{figure:?}");
            assert!(figure.is_under(R, true, middle, 4.0), "{figure:?}");
            // What is far outside never does.
            let outside = PicPoint::new(99.0, 45.0);
            assert!(!figure.is_under(R, true, outside, 4.0), "{figure:?}");
        }
        // The corner of the box is far from the side of a triangle.
        let corner = PicPoint::new(102.0, 52.0);
        assert!(Figure::Box.is_under(R, false, corner, 4.0));
        assert!(!Figure::Triangle.is_under(R, true, corner, 4.0));
    }

    #[test]
    fn every_figure_is_found_again_by_its_key() {
        for figure in Figure::ALL {
            assert_eq!(Figure::from_key(figure.key()), Some(figure));
        }
    }
}

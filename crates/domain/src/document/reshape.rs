//! Handles to grab a mark by, and what dragging one does. Shift's two rules live here too.

use std::f32::consts::FRAC_1_SQRT_2;
use std::f32::consts::FRAC_PI_4;

use super::badge::direction;
use super::geom::{PicPoint, PicRect};
use super::mark::Shape;

/// A grip on a selected mark. Boxes and strokes have the eight round the box; arrows have their two ends
/// and their bend, and step numbers that point have their tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
    Start,
    End,
    /// What shapes the way between the ends of an arrow.
    Bend,
}

impl Handle {
    fn is_corner(self) -> bool {
        self.across(PicRect::default()).is_some()
    }

    /// The corner of a box that stays where it is while this one is dragged. `None` for a side.
    fn across(self, r: PicRect) -> Option<PicPoint> {
        match self {
            Self::TopLeft => Some(PicPoint::new(r.right, r.bottom)),
            Self::TopRight => Some(PicPoint::new(r.left, r.bottom)),
            Self::BottomRight => Some(PicPoint::new(r.left, r.top)),
            Self::BottomLeft => Some(PicPoint::new(r.right, r.top)),
            _ => None,
        }
    }
}

/// Eight compass directions in steps of 45 degrees, starting east and turning towards the bottom of the picture.
/// A table, so straight up and straight across come out exactly straight.
const COMPASS: [(f32, f32); 8] = [
    (1.0, 0.0),
    (FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    (0.0, 1.0),
    (-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    (-1.0, 0.0),
    (-FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
    (0.0, -1.0),
    (FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
];

/// Where a dragged end lands under Shift: along the nearest of the eight directions,
/// as far as the pointer went, but never off the picture.
pub(super) fn snap_to_45(fixed: PicPoint, moving: PicPoint, area: PicRect) -> PicPoint {
    let (dx, dy) = (moving.x - fixed.x, moving.y - fixed.y);
    let length = dx.hypot(dy);
    if length <= 0.0 {
        return moving;
    }
    let step = (dy.atan2(dx) / FRAC_PI_4).round() as i32;
    let slot = usize::try_from(step.rem_euclid(8)).unwrap_or(0);
    let (ux, uy) = COMPASS.get(slot).copied().unwrap_or((1.0, 0.0));
    let reach = length
        .min(room(fixed.x, ux, area.left, area.right))
        .min(room(fixed.y, uy, area.top, area.bottom))
        .max(0.0);
    PicPoint::new(fixed.x + ux * reach, fixed.y + uy * reach)
}

/// Where the dragged corner of a frame lands under Shift: a square with the longer side,
/// shrunk if it would not fit on the picture.
pub(super) fn square_corner(fixed: PicPoint, moving: PicPoint, area: PicRect) -> PicPoint {
    alike_corner(fixed, moving, (1.0, 1.0), area)
}

/// Where the dragged corner lands when the box keeps the proportions of `sides`. The box follows the
/// pointer along the side that is pulled further, and shrinks if it would not fit on the picture.
fn alike_corner(fixed: PicPoint, moving: PicPoint, sides: (f32, f32), area: PicRect) -> PicPoint {
    let (dx, dy) = (moving.x - fixed.x, moving.y - fixed.y);
    let (w, h) = (sign(dx) * sides.0, sign(dy) * sides.1);
    let times = (dx / w)
        .max(dy / h)
        .min(room(fixed.x, w, area.left, area.right))
        .min(room(fixed.y, h, area.top, area.bottom))
        .max(0.0);
    PicPoint::new(fixed.x + w * times, fixed.y + h * times)
}

/// How far one can go from `at` in direction `toward` (any size, only its sign matters) before leaving `low..high`.
fn room(at: f32, toward: f32, low: f32, high: f32) -> f32 {
    if toward > 0.0 {
        (high - at) / toward
    } else if toward < 0.0 {
        (at - low) / -toward
    } else {
        f32::INFINITY
    }
}

fn sign(v: f32) -> f32 {
    if v < 0.0 { -1.0 } else { 1.0 }
}

impl Shape {
    /// Where to draw the grips. Marks with no grips, such as text, can only be moved.
    pub fn handles(&self, density: f32) -> Vec<(Handle, PicPoint)> {
        match self {
            Self::Arrow {
                from, to, course, ..
            } => {
                let bend = course.grip(*from, *to).map(|at| (Handle::Bend, at));
                let ends = [(Handle::Start, *from), (Handle::End, *to)];
                ends.into_iter().chain(bend).collect()
            }
            Self::Pen { .. }
            | Self::Highlighter { .. }
            | Self::Figure { .. }
            | Self::Cover { .. } => box_handles(self.extent()).to_vec(),
            // Their proportions stay, so there is nothing to pull at their sides.
            Self::Icon { rect, .. } | Self::Picture { rect, .. } => {
                box_handles(*rect).into_iter().step_by(2).collect()
            }
            Self::Step { at, badge, aim, .. } => {
                let tip = badge.tip(*at, *aim, density);
                tip.map(|tip| (Handle::End, tip)).into_iter().collect()
            }
            Self::Text { .. } => Vec::new(),
        }
    }

    /// The mark with one grip dragged to `to`, which must be finite and on the picture.
    /// `constrain` is Shift: what points turns in 45 degree steps and a frame stays square.
    /// `None` when this mark has no such grip.
    pub(super) fn reshaped(
        &self,
        handle: Handle,
        to: PicPoint,
        constrain: bool,
        area: PicRect,
    ) -> Option<Self> {
        let mut shape = self.clone();
        match &mut shape {
            Self::Arrow {
                from,
                to: tip,
                course,
                ..
            } => {
                let old = [*from, *tip];
                match handle {
                    Handle::Start => *from = end_for(*tip, to, constrain, area),
                    Handle::End => *tip = end_for(*from, to, constrain, area),
                    Handle::Bend if course.point().is_some() => {
                        *course = course.shaped(to, old, constrain);
                    }
                    _ => return None,
                }
                let new = [*from, *tip];
                if new != old {
                    *course = course.stretched(old, new, area);
                }
            }
            Self::Figure { rect, .. } | Self::Highlighter { rect, .. } => {
                *rect = dragged_box(*rect, handle, to, constrain, area)?;
            }
            Self::Icon { rect, .. } if handle.is_corner() => {
                *rect = dragged_box(*rect, handle, to, true, area)?;
            }
            Self::Picture { rect, .. } => {
                let fixed = handle.across(*rect)?;
                let sides = (rect.width(), rect.height());
                *rect = PicRect::between(fixed, alike_corner(fixed, to, sides, area));
            }
            Self::Cover { rect } => *rect = dragged_box(*rect, handle, to, false, area)?,
            Self::Pen { stroke, .. } => {
                let old = stroke.extent();
                let new = dragged_box(old, handle, to, false, area)?;
                *stroke = stroke.mapped(|p| {
                    PicPoint::new(
                        rescale(p.x, (old.left, old.right), (new.left, new.right)),
                        rescale(p.y, (old.top, old.bottom), (new.top, new.bottom)),
                    )
                });
            }
            // The tip only turns around the number.
            Self::Step { at, badge, aim, .. } if handle == Handle::End && badge.points() => {
                *aim = direction(*at, to, constrain).unwrap_or(*aim);
            }
            Self::Text { .. } | Self::Step { .. } | Self::Icon { .. } => return None,
        }
        Some(shape)
    }
}

fn end_for(fixed: PicPoint, to: PicPoint, constrain: bool, area: PicRect) -> PicPoint {
    if constrain {
        snap_to_45(fixed, to, area)
    } else {
        to
    }
}

fn box_handles(r: PicRect) -> [(Handle, PicPoint); 8] {
    let (mid_x, mid_y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    [
        (Handle::TopLeft, PicPoint::new(r.left, r.top)),
        (Handle::Top, PicPoint::new(mid_x, r.top)),
        (Handle::TopRight, PicPoint::new(r.right, r.top)),
        (Handle::Right, PicPoint::new(r.right, mid_y)),
        (Handle::BottomRight, PicPoint::new(r.right, r.bottom)),
        (Handle::Bottom, PicPoint::new(mid_x, r.bottom)),
        (Handle::BottomLeft, PicPoint::new(r.left, r.bottom)),
        (Handle::Left, PicPoint::new(r.left, mid_y)),
    ]
}

/// The box after dragging one of its grips. The far corner (or far edge) stays put, so dragging
/// past it flips the box instead of breaking it.
fn dragged_box(
    r: PicRect,
    handle: Handle,
    to: PicPoint,
    square: bool,
    area: PicRect,
) -> Option<PicRect> {
    if let Some(fixed) = handle.across(r) {
        let moving = if square {
            square_corner(fixed, to, area)
        } else {
            to
        };
        return Some(PicRect::between(fixed, moving));
    }
    let (fixed, moving) = match handle {
        Handle::Top => (
            PicPoint::new(r.right, r.bottom),
            PicPoint::new(r.left, to.y),
        ),
        Handle::Bottom => (PicPoint::new(r.left, r.top), PicPoint::new(r.right, to.y)),
        Handle::Left => (PicPoint::new(r.right, r.top), PicPoint::new(to.x, r.bottom)),
        Handle::Right => (PicPoint::new(r.left, r.top), PicPoint::new(to.x, r.bottom)),
        _ => return None,
    };
    Some(PicRect::between(fixed, moving))
}

/// Where `v` lands when the span `from` is stretched onto the span `onto`. A flat span has no scale, so it just moves.
fn rescale(v: f32, from: (f32, f32), onto: (f32, f32)) -> f32 {
    let span = from.1 - from.0;
    if span <= f32::EPSILON {
        return onto.0;
    }
    onto.0 + (v - from.0) * (onto.1 - onto.0) / span
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::badge::{Badge, DOWN};
    use crate::document::course::Course;
    use crate::document::figure::Figure;
    use crate::document::head::Head;
    use crate::document::icon::Icon;
    use crate::document::line::Line;
    use crate::document::mark::Swatch;
    use crate::document::stroke::Stroke;
    use crate::geometry::PxSize;
    use crate::picture::Picture;

    const AREA: PicRect = PicRect::new(0.0, 0.0, 400.0, 300.0);

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    fn frame(l: f32, t: f32, r: f32, b: f32) -> Shape {
        Shape::Figure {
            rect: PicRect::new(l, t, r, b),
            colour: Swatch::Orange,
            line: Line::default(),
            figure: Figure::Box,
            is_filled: false,
        }
    }

    #[test]
    fn shift_turns_an_arrow_in_45_degree_steps_and_keeps_axes_exact() {
        let from = pt(100.0, 100.0);
        // Nearly flat goes exactly flat, at the length the pointer travelled.
        let flat = snap_to_45(from, pt(200.0, 108.0), AREA);
        assert_eq!(flat.y, 100.0);
        assert!((flat.x - (100.0 + 100.0f32.hypot(8.0))).abs() < 1e-3);
        // Nearly up goes exactly up.
        let up = snap_to_45(from, pt(103.0, 20.0), AREA);
        assert_eq!(up.x, 100.0);
        assert!(up.y < 100.0);
        // Nearly diagonal goes exactly diagonal.
        let diagonal = snap_to_45(from, pt(180.0, 170.0), AREA);
        assert!(((diagonal.x - 100.0) - (diagonal.y - 100.0)).abs() < 1e-3);
        // All eight compass slots are used.
        let centre = pt(200.0, 150.0);
        let slots: std::collections::HashSet<(i32, i32)> = (0..8)
            .map(|i| {
                let a = i as f32 * FRAC_PI_4 + 0.1;
                let target = pt(centre.x + 50.0 * a.cos(), centre.y + 50.0 * a.sin());
                let p = snap_to_45(centre, target, AREA);
                let len = (p.x - centre.x).hypot(p.y - centre.y);
                (
                    ((p.x - centre.x) / len).round() as i32,
                    ((p.y - centre.y) / len).round() as i32,
                )
            })
            .collect();
        assert_eq!(slots.len(), 8);
    }

    #[test]
    fn a_snapped_arrow_stops_at_the_edge_of_the_picture() {
        let end = snap_to_45(pt(350.0, 150.0), pt(900.0, 160.0), AREA);
        assert_eq!(end, pt(400.0, 150.0));
        let corner = snap_to_45(pt(390.0, 290.0), pt(500.0, 500.0), AREA);
        assert!(corner.x <= 400.001 && corner.y <= 300.001);
        assert!((corner.x - 390.0 - (corner.y - 290.0)).abs() < 1e-3);
        assert_eq!(snap_to_45(pt(5.0, 5.0), pt(5.0, 5.0), AREA), pt(5.0, 5.0));
    }

    #[test]
    fn shift_makes_a_frame_square_and_shrinks_it_to_fit() {
        let c = square_corner(pt(100.0, 100.0), pt(180.0, 130.0), AREA);
        assert_eq!(c, pt(180.0, 180.0));
        let up_left = square_corner(pt(100.0, 100.0), pt(60.0, 90.0), AREA);
        assert_eq!(up_left, pt(60.0, 60.0));
        // Near the bottom edge the square gets smaller rather than turning into a rectangle.
        let squeezed = square_corner(pt(100.0, 250.0), pt(300.0, 280.0), AREA);
        assert_eq!(squeezed, pt(150.0, 300.0));
    }

    #[test]
    fn a_frame_is_resized_from_any_of_its_eight_grips() {
        let f = frame(100.0, 100.0, 200.0, 160.0);
        let to = |h, x, y| f.reshaped(h, pt(x, y), false, AREA).unwrap().extent();
        assert_eq!(
            to(Handle::BottomRight, 250.0, 200.0),
            PicRect::new(100.0, 100.0, 250.0, 200.0)
        );
        assert_eq!(
            to(Handle::TopLeft, 90.0, 80.0),
            PicRect::new(90.0, 80.0, 200.0, 160.0)
        );
        assert_eq!(
            to(Handle::Top, 999.0, 70.0),
            PicRect::new(100.0, 70.0, 200.0, 160.0)
        );
        assert_eq!(
            to(Handle::Right, 230.0, 999.0),
            PicRect::new(100.0, 100.0, 230.0, 160.0)
        );
        assert_eq!(
            to(Handle::Left, 50.0, 999.0),
            PicRect::new(50.0, 100.0, 200.0, 160.0)
        );
        assert_eq!(
            to(Handle::Bottom, 999.0, 190.0),
            PicRect::new(100.0, 100.0, 200.0, 190.0)
        );
        assert_eq!(
            to(Handle::TopRight, 220.0, 90.0),
            PicRect::new(100.0, 90.0, 220.0, 160.0)
        );
        assert_eq!(
            to(Handle::BottomLeft, 80.0, 170.0),
            PicRect::new(80.0, 100.0, 200.0, 170.0)
        );
    }

    #[test]
    fn dragging_a_grip_past_the_far_side_flips_the_box() {
        let f = frame(100.0, 100.0, 200.0, 160.0);
        let flipped = f
            .reshaped(Handle::Right, pt(60.0, 0.0), false, AREA)
            .unwrap();
        assert_eq!(flipped.extent(), PicRect::new(60.0, 100.0, 100.0, 160.0));
    }

    #[test]
    fn a_frame_stays_square_when_a_corner_is_dragged_with_shift_but_edges_are_free() {
        let f = frame(100.0, 100.0, 200.0, 160.0);
        let square = f
            .reshaped(Handle::BottomRight, pt(260.0, 180.0), true, AREA)
            .unwrap();
        let r = square.extent();
        assert_eq!(r.width(), r.height());
        let edge = f
            .reshaped(Handle::Right, pt(260.0, 0.0), true, AREA)
            .unwrap();
        assert_eq!(edge.extent().width(), 160.0);
        assert_eq!(edge.extent().height(), 60.0);
    }

    #[test]
    fn arrow_ends_move_alone_and_snap_with_shift() {
        let a = Shape::Arrow {
            from: pt(100.0, 100.0),
            to: pt(200.0, 100.0),
            course: Course::Straight,
            colour: Swatch::Blue,
            line: Line::default(),
            head: Head::default(),
        };
        let moved = a
            .reshaped(Handle::End, pt(230.0, 40.0), false, AREA)
            .unwrap();
        assert!(
            matches!(moved, Shape::Arrow { from, to, .. } if from == pt(100.0, 100.0) && to == pt(230.0, 40.0))
        );
        let start = a
            .reshaped(Handle::Start, pt(30.0, 90.0), true, AREA)
            .unwrap();
        assert!(
            matches!(start, Shape::Arrow { from, to, .. } if from.y == 100.0 && to == pt(200.0, 100.0))
        );
        assert!(a.reshaped(Handle::Top, pt(0.0, 0.0), false, AREA).is_none());
    }

    #[test]
    fn a_stroke_is_scaled_to_its_dragged_box() {
        let s = Shape::Pen {
            stroke: Stroke::new(&[pt(100.0, 100.0), pt(150.0, 140.0), pt(200.0, 100.0)]).unwrap(),
            colour: Swatch::Black,
            line: Line::default(),
        };
        let bigger = s
            .reshaped(Handle::BottomRight, pt(300.0, 180.0), false, AREA)
            .unwrap();
        assert_eq!(bigger.extent(), PicRect::new(100.0, 100.0, 300.0, 180.0));
        let points = match &bigger {
            Shape::Pen { stroke, .. } => stroke.points().to_vec(),
            _ => Vec::new(),
        };
        assert_eq!(points.get(1), Some(&pt(200.0, 180.0)));
    }

    #[test]
    fn an_icon_is_pulled_by_its_corners_and_stays_square() {
        let icon = Shape::Icon {
            rect: PicRect::new(100.0, 100.0, 150.0, 150.0),
            colour: Swatch::Orange,
            line: Line::default(),
            icon: Icon::Heart,
        };
        assert_eq!(icon.handles(1.0).len(), 4);
        let pulled = icon.reshaped(Handle::BottomRight, pt(200.0, 130.0), false, AREA);
        let wanted = PicRect::new(100.0, 100.0, 200.0, 200.0);
        assert_eq!(pulled.unwrap().extent(), wanted);
        let by_a_side = icon.reshaped(Handle::Right, pt(200.0, 130.0), false, AREA);
        assert!(by_a_side.is_none());
    }

    #[test]
    fn a_picture_keeps_its_proportions_and_stays_on_the_other_one() {
        let pixels = vec![0xFF00_0000; 8];
        let placed = Shape::Picture {
            rect: PicRect::new(100.0, 100.0, 200.0, 150.0),
            picture: Picture::new(PxSize::new(4, 2), pixels).unwrap(),
        };
        assert_eq!(placed.handles(1.0).len(), 4);
        let pulled = |handle, to| {
            let next = placed.reshaped(handle, to, false, AREA);
            next.map(|shape| shape.extent())
        };
        // The pointer went further down than across.
        let larger = pulled(Handle::BottomRight, pt(220.0, 200.0));
        assert_eq!(larger, Some(PicRect::new(100.0, 100.0, 300.0, 200.0)));
        let smaller = pulled(Handle::TopLeft, pt(150.0, 130.0));
        assert_eq!(smaller, Some(PicRect::new(150.0, 125.0, 200.0, 150.0)));
        let most = pulled(Handle::BottomRight, pt(400.0, 300.0));
        assert_eq!(most, Some(PicRect::new(100.0, 100.0, 400.0, 250.0)));
        assert_eq!(pulled(Handle::Bottom, pt(150.0, 200.0)), None);
    }

    #[test]
    fn a_number_is_turned_by_its_tip_and_one_without_a_tip_has_no_grip() {
        let n = Shape::Step {
            at: pt(10.0, 10.0),
            colour: Swatch::Orange,
            badge: Badge::Disc,
            aim: DOWN,
        };
        assert!(n.handles(1.0).is_empty());
        assert!(n.reshaped(Handle::End, pt(0.0, 0.0), false, AREA).is_none());
        let n = Shape::Step {
            at: pt(100.0, 100.0),
            colour: Swatch::Orange,
            badge: Badge::Drop,
            aim: DOWN,
        };
        let tip = |shape: &Shape| shape.handles(1.0).first().map(|(_, at)| *at);
        assert!(tip(&n).unwrap().distance(pt(100.0, 130.0)) < 0.01);
        let turned = n.reshaped(Handle::End, pt(300.0, 110.0), true, AREA);
        assert!(tip(&turned.unwrap()).unwrap().distance(pt(130.0, 100.0)) < 0.01);
        // Nobody can tell where it should point.
        let same = n.reshaped(Handle::End, pt(100.0, 100.0), false, AREA);
        assert_eq!(same, Some(n));
    }

    #[test]
    fn grips_sit_on_the_corners_and_middles() {
        let grips = frame(0.0, 0.0, 100.0, 50.0).handles(1.0);
        assert_eq!(grips.len(), 8);
        assert!(grips.contains(&(Handle::Right, pt(100.0, 25.0))));
        assert!(grips.contains(&(Handle::TopLeft, pt(0.0, 0.0))));
    }
}

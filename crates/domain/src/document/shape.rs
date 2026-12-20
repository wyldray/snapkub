//! The geometry of each kind of mark: what it covers, what is under a point, where the renderer draws.
//! Sizes are the design's. `density` is how many picture pixels one of its units takes.

use super::badge::BADGE_TIP;
use super::geom::{Circle, PicPoint, PicRect, distance_to_segment};
use super::icon::ICON_LINE;
use super::line::{Line, LineWidth};
use super::mark::{
    ARROW_HEAD_ANGLE, ARROW_HEAD_LENGTH, ARROW_WIDTH, BADGE_RADIUS, FIGURE_WIDTH, PEN_WIDTH, Shape,
    Swatch, TEXT_SIZE, Text,
};
use super::stroke::Stroke;
use crate::typing::hangs_on;

/// Distance between the baselines of two lines of text.
pub const TEXT_LINE_HEIGHT: f32 = 1.5 * TEXT_SIZE;

/// Edges are soft, so a repaint reaches one pixel past what the shape strictly covers.
const ANTIALIAS_MARGIN: f32 = 1.0;
/// Half as wide as the tail of a step number is, seen from far enough away.
const TAIL: f32 = 4.0;

/// How big a text is taken to be, as shares of the text size. The renderer measures the real thing;
/// the document cannot, so it guesses twice: wide, so a repaint never misses a letter, and snug, so a
/// click lands near the words.
struct TextFit {
    advance: fn(char) -> f32,
    before: f32,
    above: f32,
    below: f32,
    /// For each mark that lies on top of two others.
    piled: f32,
}

/// More than any sign took in the fonts of Windows.
const WIDE_FIT: TextFit = TextFit {
    advance: widest,
    before: 0.55,
    above: 1.65,
    below: 1.05,
    piled: 0.35,
};
/// Other fonts can be wilder, such as those that look like handwriting. With the growth they get, none
/// on a machine with Windows and Office took more than 1.15 times the room.
const WILDEST: f32 = 1.25;
const SNUG_FIT: TextFit = TextFit {
    advance: |_| 0.6,
    before: 0.0,
    above: 0.9,
    below: 0.3,
    piled: 0.0,
};

/// How many marks on one letter fit into the height of an ordinary line.
const ORDINARY_PILE: usize = 2;

/// The most that fonts give to a sign of this kind.
fn widest(c: char) -> f32 {
    match c {
        // Latin, Thai, and the square ones of Chinese, Japanese and Korean.
        '\0'..='\u{036F}'
        | '\u{0E00}'..='\u{0E7F}'
        | '\u{1E00}'..='\u{1EFF}'
        | '\u{3000}'..='\u{9FFF}'
        | '\u{AC00}'..='\u{D7AF}'
        | '\u{FF00}'..='\u{FFEF}' => 1.2,
        // Greek, Cyrillic, signs and emoji.
        '\u{0370}'..='\u{052F}' | '\u{2000}'..='\u{2BFF}' | '\u{1F000}'.. => 1.65,
        _ => 5.0,
    }
}

/// The two corners of the head of an arrow that ends at `to`.
pub fn arrow_head(from: PicPoint, to: PicPoint, width: LineWidth, density: f32) -> [PicPoint; 2] {
    let length = ARROW_HEAD_LENGTH * width.times_in_head() * density;
    let heading = (to.y - from.y).atan2(to.x - from.x);
    let corner = |lean: f32| {
        let angle = heading + lean;
        PicPoint::new(to.x - length * angle.cos(), to.y - length * angle.sin())
    };
    [corner(ARROW_HEAD_ANGLE), corner(-ARROW_HEAD_ANGLE)]
}

/// The disc a step number sits in.
pub fn badge_circle(centre: PicPoint, density: f32) -> Circle {
    Circle {
        centre,
        radius: BADGE_RADIUS * density,
    }
}

impl Shape {
    /// `None` for a cover and for a picture, whose colours are not a choice.
    pub fn colour(&self) -> Option<Swatch> {
        match self {
            Self::Pen { colour, .. }
            | Self::Highlighter { colour, .. }
            | Self::Arrow { colour, .. }
            | Self::Figure { colour, .. }
            | Self::Icon { colour, .. }
            | Self::Text { colour, .. }
            | Self::Step { colour, .. } => Some(*colour),
            Self::Picture { .. } | Self::Cover { .. } => None,
        }
    }

    /// The same mark in another colour; `None` where that is not a choice.
    pub fn recoloured(&self, colour: Swatch) -> Option<Self> {
        let mut shape = self.clone();
        match &mut shape {
            Self::Pen { colour: c, .. }
            | Self::Highlighter { colour: c, .. }
            | Self::Arrow { colour: c, .. }
            | Self::Figure { colour: c, .. }
            | Self::Icon { colour: c, .. }
            | Self::Text { colour: c, .. }
            | Self::Step { colour: c, .. } => *c = colour,
            Self::Picture { .. } | Self::Cover { .. } => return None,
        }
        Some(shape)
    }

    /// `None` for what is not drawn with a line that people can choose.
    pub fn line(&self) -> Option<Line> {
        match self {
            Self::Pen { line, .. }
            | Self::Arrow { line, .. }
            | Self::Figure { line, .. }
            | Self::Icon { line, .. } => Some(*line),
            Self::Highlighter { .. }
            | Self::Picture { .. }
            | Self::Text { .. }
            | Self::Step { .. }
            | Self::Cover { .. } => None,
        }
    }

    /// The same mark drawn with another line; `None` where that is not a choice.
    pub fn relined(&self, wanted: Line) -> Option<Self> {
        let mut shape = self.clone();
        match &mut shape {
            Self::Pen { line, .. }
            | Self::Arrow { line, .. }
            | Self::Figure { line, .. }
            | Self::Icon { line, .. } => *line = wanted,
            Self::Highlighter { .. }
            | Self::Picture { .. }
            | Self::Text { .. }
            | Self::Step { .. }
            | Self::Cover { .. } => return None,
        }
        Some(shape)
    }

    /// Where the defining points reach, without the width of the line. Moves are kept inside the picture by this.
    pub fn extent(&self) -> PicRect {
        match self {
            Self::Pen { stroke, .. } => stroke.extent(),
            Self::Arrow { from, to, .. } => PicRect::between(*from, *to),
            Self::Figure { rect, .. }
            | Self::Highlighter { rect, .. }
            | Self::Icon { rect, .. }
            | Self::Picture { rect, .. }
            | Self::Cover { rect } => *rect,
            Self::Text { at, .. } | Self::Step { at, .. } => PicRect::between(*at, *at),
        }
    }

    /// Everything the mark can paint on, stroke width and soft edges included. Repaint only this.
    pub fn outer_bounds(&self, density: f32) -> PicRect {
        let margin = ANTIALIAS_MARGIN;
        match self {
            Self::Arrow { from, to, line, .. } => {
                let [a, b] = arrow_head(*from, *to, line.width, density);
                let reach = [a, b].iter().fold(PicRect::between(*from, *to), |r, p| {
                    r.union(PicRect::between(*p, *p))
                });
                reach.grow(self.half_width(density) + margin)
            }
            Self::Text { at, text, font, .. } => {
                let room = if font.is_some() { WILDEST } else { 1.0 };
                text_box(*at, text, &WIDE_FIT, room, density).grow(margin)
            }
            Self::Step { at, badge, .. } => {
                // Far enough for a tip in every direction.
                let reach = if badge.points() {
                    BADGE_TIP
                } else {
                    BADGE_RADIUS
                };
                PicRect::between(*at, *at).grow(reach * density + margin)
            }
            Self::Icon { rect, line, .. } => {
                // The usual line stays inside the box. What is thicker can reach out of it.
                let more = (line.width.times_in_icon() - 1.0).max(0.0);
                rect.grow(more * ICON_LINE * rect.width() / 2.0 + margin)
            }
            Self::Highlighter { rect, .. } | Self::Picture { rect, .. } | Self::Cover { rect } => {
                rect.grow(margin)
            }
            Self::Pen { .. } | Self::Figure { .. } => {
                self.extent().grow(self.half_width(density) + margin)
            }
        }
    }

    /// Where the mark can look different from a moment ago, when it was `before`. Repaint only this.
    /// Of a line that grew, this is the end and not the whole line.
    pub fn change_since(&self, before: &Self, density: f32) -> PicRect {
        let whole = self
            .outer_bounds(density)
            .union(before.outer_bounds(density));
        if (self.colour(), self.line()) != (before.colour(), before.line()) {
            return whole;
        }
        let (Self::Pen { stroke: old, .. }, Self::Pen { stroke: new, .. }) = (before, self) else {
            return whole;
        };
        let (old, new) = (old.points(), new.points());
        let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        // Where the lines part, the last point they share changes from an end to a corner.
        let parting = same.saturating_sub(1);
        let ends = old.iter().skip(parting).chain(new.iter().skip(parting));
        ends.map(|p| PicRect::between(*p, *p))
            .reduce(PicRect::union)
            .map_or(whole, |end| {
                end.grow(self.half_width(density) + ANTIALIAS_MARGIN)
            })
    }

    /// Whether a point, give or take `tolerance`, is on the mark. The open space inside a figure is not.
    pub fn is_under(&self, p: PicPoint, tolerance: f32, density: f32) -> bool {
        match self {
            Self::Pen { stroke, .. } => near_line(stroke, p, self.half_width(density) + tolerance),
            Self::Arrow { from, to, line, .. } => {
                let [a, b] = arrow_head(*from, *to, line.width, density);
                let reach = self.half_width(density) + tolerance;
                [(*from, *to), (a, *to), (b, *to)]
                    .iter()
                    .any(|(s, e)| distance_to_segment(p, *s, *e) <= reach)
            }
            Self::Figure {
                rect,
                figure,
                is_filled,
                ..
            } => {
                let reach = self.half_width(density) + tolerance;
                figure.is_under(*rect, *is_filled, p, reach)
            }
            Self::Highlighter { rect, .. }
            | Self::Icon { rect, .. }
            | Self::Picture { rect, .. }
            | Self::Cover { rect } => rect.grow(tolerance).contains(p),
            Self::Step { at, badge, aim, .. } => {
                let tip = badge.tip(*at, *aim, density);
                let is_on_tail = tip.is_some_and(|tip| {
                    distance_to_segment(p, *at, tip) <= TAIL * density + tolerance
                });
                is_on_tail || p.distance(*at) <= BADGE_RADIUS * density + tolerance
            }
            Self::Text { at, text, .. } => text_box(*at, text, &SNUG_FIT, 1.0, density)
                .grow(tolerance)
                .contains(p),
        }
    }

    /// The mark moved over. `dx` and `dy` must be finite and keep the mark on the picture.
    pub(super) fn translated(&self, dx: f32, dy: f32) -> Self {
        let mut shape = self.clone();
        match &mut shape {
            Self::Pen { stroke, .. } => {
                *stroke = stroke.mapped(|p| p.offset(dx, dy));
            }
            Self::Arrow { from, to, .. } => {
                *from = from.offset(dx, dy);
                *to = to.offset(dx, dy);
            }
            Self::Figure { rect, .. }
            | Self::Highlighter { rect, .. }
            | Self::Icon { rect, .. }
            | Self::Picture { rect, .. }
            | Self::Cover { rect } => {
                *rect = rect.moved(dx, dy);
            }
            Self::Text { at, .. } | Self::Step { at, .. } => *at = at.offset(dx, dy),
        }
        shape
    }

    /// Half the width of the line the mark is drawn with.
    fn half_width(&self, density: f32) -> f32 {
        let width = match self {
            Self::Pen { .. } => PEN_WIDTH,
            Self::Arrow { .. } => ARROW_WIDTH,
            Self::Figure { .. } => FIGURE_WIDTH,
            Self::Highlighter { .. }
            | Self::Icon { .. }
            | Self::Picture { .. }
            | Self::Text { .. }
            | Self::Step { .. }
            | Self::Cover { .. } => 0.0,
        };
        let times = self.line().map_or(1.0, |line| line.width.times());
        width * times * density / 2.0
    }
}

fn near_line(stroke: &Stroke, p: PicPoint, reach: f32) -> bool {
    stroke.points().windows(2).any(|pair| match pair {
        [a, b] => distance_to_segment(p, *a, *b) <= reach,
        _ => false,
    })
}

/// A box for the text, with letters that take `room` times as much as `fit` says. `at` is the left end
/// of the first baseline.
fn text_box(at: PicPoint, text: &Text, fit: &TextFit, room: f32, density: f32) -> PicRect {
    let lines = text.as_str().split('\n');
    let width = lines
        .clone()
        .map(|line| line.chars().map(fit.advance).sum())
        .fold(0.0, f32::max);
    let last_baseline = lines.skip(1).count() as f32 * TEXT_LINE_HEIGHT * density;
    let pile = highest_pile(text.as_str()).saturating_sub(ORDINARY_PILE) as f32 * fit.piled;
    let size = TEXT_SIZE * room * density;
    PicRect::new(
        at.x - fit.before * size,
        at.y - (fit.above + pile) * size,
        at.x + width * size,
        at.y + last_baseline + (fit.below + pile) * size,
    )
}

/// The most marks that lie on one letter.
fn highest_pile(text: &str) -> usize {
    let piles = text.split(|c| !hangs_on(c));
    piles.map(|marks| marks.chars().count()).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::badge::{Badge, DOWN};
    use crate::document::figure::Figure;

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    fn arrow(from: PicPoint, to: PicPoint) -> Shape {
        Shape::Arrow {
            from,
            to,
            colour: Swatch::Orange,
            line: Line::default(),
        }
    }

    #[test]
    fn arrow_head_corners_sit_behind_the_tip_at_the_designs_angle() {
        let [a, b] = arrow_head(pt(0.0, 0.0), pt(100.0, 0.0), LineWidth::Normal, 1.0);
        let back = ARROW_HEAD_LENGTH * ARROW_HEAD_ANGLE.cos();
        let side = ARROW_HEAD_LENGTH * ARROW_HEAD_ANGLE.sin();
        assert!((a.x - (100.0 - back)).abs() < 1e-4 && (a.y + side).abs() < 1e-4);
        assert!((b.x - (100.0 - back)).abs() < 1e-4 && (b.y - side).abs() < 1e-4);
        assert!((a.distance(pt(100.0, 0.0)) - ARROW_HEAD_LENGTH).abs() < 1e-4);
    }

    #[test]
    fn the_badge_is_a_disc_round_the_click() {
        let c = badge_circle(pt(30.0, 40.0), 1.0);
        assert_eq!((c.centre, c.radius), (pt(30.0, 40.0), 17.0));
    }

    #[test]
    fn outer_bounds_include_the_width_of_the_line() {
        let pen = Shape::Pen {
            stroke: Stroke::new(&[pt(10.0, 10.0), pt(50.0, 30.0)]).unwrap(),
            colour: Swatch::Blue,
            line: Line::default(),
        };
        // Half of 4 px plus the soft-edge margin.
        assert_eq!(pen.outer_bounds(1.0), PicRect::new(7.0, 7.0, 53.0, 33.0));
        let frame = Shape::Figure {
            rect: PicRect::new(10.0, 10.0, 20.0, 20.0),
            colour: Swatch::Green,
            line: Line::default(),
            figure: Figure::Box,
            is_filled: false,
        };
        assert_eq!(frame.outer_bounds(1.0), PicRect::new(7.0, 7.0, 23.0, 23.0));
        let marker = Shape::Highlighter {
            rect: PicRect::new(10.0, 10.0, 60.0, 30.0),
            colour: Swatch::Yellow,
        };
        assert_eq!(marker.outer_bounds(2.0), PicRect::new(9.0, 9.0, 61.0, 31.0));
    }

    #[test]
    fn a_thicker_line_reaches_further_and_is_easier_to_hit() {
        let usual = arrow(pt(0.0, 0.0), pt(100.0, 0.0));
        let heavy = usual
            .relined(Line {
                width: LineWidth::Heavy,
                ..Line::default()
            })
            .unwrap();
        let beside = pt(40.0, 5.0);
        assert!(!usual.is_under(beside, 0.0, 1.0) && heavy.is_under(beside, 0.0, 1.0));
        let (thin, thick) = (usual.outer_bounds(1.0), heavy.outer_bounds(1.0));
        assert!(thick.top < thin.top && thick.right > thin.right);
        // Its head is larger too, and all of it is inside.
        let [a, b] = arrow_head(pt(0.0, 0.0), pt(100.0, 0.0), LineWidth::Heavy, 1.0);
        assert!(thick.contains(a) && thick.contains(b) && !thin.contains(a));
        // Another line means that all of it looks different.
        assert_eq!(heavy.change_since(&usual, 1.0), thick);
    }

    #[test]
    fn what_has_no_line_keeps_none() {
        let cover = Shape::Cover {
            rect: PicRect::new(1.0, 1.0, 9.0, 9.0),
        };
        assert_eq!(cover.line(), None);
        assert!(cover.relined(Line::default()).is_none());
    }

    #[test]
    fn an_arrows_bounds_hold_its_head_even_when_it_points_backwards() {
        let a = arrow(pt(100.0, 100.0), pt(50.0, 100.0));
        let bounds = a.outer_bounds(1.0);
        let [c1, c2] = arrow_head(pt(100.0, 100.0), pt(50.0, 100.0), LineWidth::Normal, 1.0);
        assert!(bounds.contains(c1) && bounds.contains(c2));
        assert!(bounds.left < 50.0 && bounds.right > 100.0);
    }

    #[test]
    fn step_and_cover_bounds() {
        let step = Shape::Step {
            at: pt(100.0, 100.0),
            colour: Swatch::Orange,
            badge: Badge::Disc,
            aim: DOWN,
        };
        assert_eq!(
            step.outer_bounds(1.0),
            PicRect::new(82.0, 82.0, 118.0, 118.0)
        );
        let cover = Shape::Cover {
            rect: PicRect::new(1.5, 2.5, 9.0, 9.0),
        };
        assert_eq!(cover.outer_bounds(1.0), PicRect::new(0.5, 1.5, 10.0, 10.0));
    }

    #[test]
    fn text_bounds_grow_with_lines_and_length_and_are_wider_than_the_click_box() {
        let one = Shape::Text {
            at: pt(10.0, 100.0),
            text: Text::new("hello").unwrap(),
            colour: Swatch::Black,
            font: None,
        };
        let two = Shape::Text {
            at: pt(10.0, 100.0),
            text: Text::new("hello\nhello world").unwrap(),
            colour: Swatch::Black,
            font: None,
        };
        assert!(two.outer_bounds(1.0).bottom > one.outer_bounds(1.0).bottom);
        assert!(two.outer_bounds(1.0).right > one.outer_bounds(1.0).right);
        // Just right of the letters is still inside the repaint box but outside the click box.
        let past_the_word = pt(10.0 + 5.0 * 0.6 * TEXT_SIZE + 8.0, 95.0);
        assert!(one.outer_bounds(1.0).contains(past_the_word));
        assert!(!one.is_under(past_the_word, 0.0, 1.0));
        assert!(one.is_under(pt(20.0, 95.0), 0.0, 1.0));
    }

    #[test]
    fn marks_that_pile_up_on_one_letter_are_inside_the_bounds() {
        let bounds = |words: &str| {
            let text = Text::new(words).unwrap();
            let text = Shape::Text {
                at: pt(0.0, 0.0),
                text,
                colour: Swatch::Black,
                font: None,
            };
            text.outer_bounds(1.0)
        };
        let plain = bounds("กี่");
        let piled = bounds(&format!("ก{}", "\u{0E48}".repeat(30)));
        assert!(piled.top < plain.top - 7.0 * TEXT_SIZE);
        assert!(piled.bottom > plain.bottom);
    }

    #[test]
    fn frames_are_hit_on_the_line_and_not_in_the_open_middle() {
        let frame = Shape::Figure {
            rect: PicRect::new(10.0, 10.0, 110.0, 110.0),
            colour: Swatch::Orange,
            line: Line::default(),
            figure: Figure::Box,
            is_filled: false,
        };
        assert!(frame.is_under(pt(10.0, 60.0), 0.0, 1.0));
        assert!(frame.is_under(pt(13.0, 60.0), 1.5, 1.0));
        assert!(!frame.is_under(pt(60.0, 60.0), 5.0, 1.0));
        assert!(!frame.is_under(pt(200.0, 60.0), 5.0, 1.0));
    }

    #[test]
    fn covers_discs_and_strokes_are_hit_where_they_paint() {
        let cover = Shape::Cover {
            rect: PicRect::new(10.0, 10.0, 50.0, 30.0),
        };
        assert!(cover.is_under(pt(30.0, 20.0), 0.0, 1.0));
        assert!(cover.is_under(pt(52.0, 20.0), 3.0, 1.0));
        assert!(!cover.is_under(pt(60.0, 20.0), 3.0, 1.0));
        let step = Shape::Step {
            at: pt(100.0, 100.0),
            colour: Swatch::Blue,
            badge: Badge::Disc,
            aim: DOWN,
        };
        assert!(step.is_under(pt(110.0, 110.0), 0.0, 1.0));
        assert!(!step.is_under(pt(120.0, 120.0), 0.0, 1.0));
        let marker = Shape::Highlighter {
            rect: PicRect::new(0.0, 0.0, 100.0, 24.0),
            colour: Swatch::Yellow,
        };
        // All of it, not only its edge.
        assert!(marker.is_under(pt(50.0, 12.0), 0.0, 1.0));
        assert!(!marker.is_under(pt(50.0, 26.0), 0.0, 1.0));
        assert!(marker.is_under(pt(50.0, 26.0), 3.0, 1.0));
    }

    #[test]
    fn arrows_are_hit_on_the_shaft_and_on_the_head() {
        let a = arrow(pt(0.0, 0.0), pt(100.0, 0.0));
        let [corner, _] = arrow_head(pt(0.0, 0.0), pt(100.0, 0.0), LineWidth::Normal, 1.0);
        assert!(a.is_under(pt(40.0, 1.0), 0.0, 1.0));
        assert!(a.is_under(corner, 0.0, 1.0));
        assert!(!a.is_under(pt(40.0, 10.0), 0.0, 1.0));
    }

    #[test]
    fn recolouring_skips_covers() {
        let cover = Shape::Cover {
            rect: PicRect::new(0.0, 0.0, 9.0, 9.0),
        };
        assert!(cover.recoloured(Swatch::Blue).is_none());
        assert_eq!(cover.colour(), None);
        let a = arrow(pt(0.0, 0.0), pt(9.0, 9.0));
        assert_eq!(
            a.recoloured(Swatch::Blue).unwrap().colour(),
            Some(Swatch::Blue)
        );
    }

    #[test]
    fn marks_take_more_pixels_on_a_denser_screen() {
        let step = Shape::Step {
            at: pt(100.0, 100.0),
            colour: Swatch::Orange,
            badge: Badge::Disc,
            aim: DOWN,
        };
        assert!(step.is_under(pt(100.0, 125.0), 0.0, 1.5));
        assert!(!step.is_under(pt(100.0, 125.0), 0.0, 1.0));
        assert_eq!(
            step.outer_bounds(2.0),
            PicRect::new(65.0, 65.0, 135.0, 135.0)
        );
        let [one, _] = arrow_head(pt(0.0, 0.0), pt(100.0, 0.0), LineWidth::Normal, 1.0);
        let [two, _] = arrow_head(pt(0.0, 0.0), pt(100.0, 0.0), LineWidth::Normal, 2.0);
        assert!((100.0 - two.x - 2.0 * (100.0 - one.x)).abs() < 1e-3);
    }
}

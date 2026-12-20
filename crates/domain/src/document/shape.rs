//! The geometry of each kind of mark: what it covers, what is under a point, where the renderer draws.
//! Sizes are the design's. `density` is how many picture pixels one of its units takes.

use super::badge::BADGE_TIP;
use super::figure::is_on;
use super::geom::{Circle, PicPoint, PicRect, distance_to_segment};
use super::head::{Arrow, Part};
use super::icon::ICON_LINE;
use super::line::Line;
use super::mark::{BADGE_RADIUS, Lettering, Shape, Swatch, Text};
use crate::typing::hangs_on;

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
            Self::Arrow {
                from, to, course, ..
            } => {
                let ends = PicRect::between(*from, *to);
                let grip = course.grip(*from, *to);
                grip.map_or(ends, |p| ends.union(PicRect::between(p, p)))
            }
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
            Self::Arrow {
                from,
                to,
                course,
                line,
                head,
                ..
            } => {
                let way = course.points(*from, *to);
                let Arrow { parts, .. } = head.arrow(&way, *line, density);
                let all = parts.iter().map(part_bounds);
                let reach = all.fold(bounds_of(&way), PicRect::union);
                reach.grow(self.half_width(density) + margin)
            }
            Self::Text {
                at, text, letters, ..
            } => {
                let is_own = letters.font.is_none();
                let room = if is_own { 1.0 } else { WILDEST };
                text_box(*at, (text, letters), &WIDE_FIT, room, density).grow(margin)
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
        let unsettled = self.line().map_or(0.0, |line| line.style.unsettled());
        let parting = before_length(new, parting, unsettled * self.width(density));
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
            Self::Pen { stroke, .. } => {
                is_near(stroke.points(), p, self.half_width(density) + tolerance)
            }
            Self::Arrow {
                from,
                to,
                course,
                line,
                head,
                ..
            } => {
                let reach = self.half_width(density) + tolerance;
                let way = course.points(*from, *to);
                let Arrow { parts, .. } = head.arrow(&way, *line, density);
                is_near(&way, p, reach) || parts.iter().any(|part| is_on_part(part, p, reach))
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
            Self::Text {
                at, text, letters, ..
            } => text_box(*at, (text, letters), &SNUG_FIT, 1.0, density)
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
            Self::Arrow {
                from, to, course, ..
            } => {
                *from = from.offset(dx, dy);
                *to = to.offset(dx, dy);
                *course = course.mapped(|p| p.offset(dx, dy));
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

    /// How far the line of the mark reaches to each side of where it runs.
    fn half_width(&self, density: f32) -> f32 {
        let reach = self.line().map_or(0.5, |line| line.style.reach());
        reach * self.width(density)
    }

    /// The width of the line the mark is drawn with, if that line is a plain one.
    fn width(&self, density: f32) -> f32 {
        self.line().map_or(0.0, |line| line.width.units()) * density
    }
}

/// The first of `points` that is at least `length` before the one at `index`, along the line.
fn before_length(points: &[PicPoint], index: usize, length: f32) -> usize {
    let mut left = length;
    let mut at = index;
    while left > 0.0
        && let Some(previous) = at.checked_sub(1)
        && let (Some(a), Some(b)) = (points.get(previous), points.get(at))
    {
        left -= a.distance(*b);
        at = previous;
    }
    at
}

fn bounds_of(points: &[PicPoint]) -> PicRect {
    let points = points.iter().map(|p| PicRect::between(*p, *p));
    points.reduce(PicRect::union).unwrap_or_default()
}

fn part_bounds(part: &Part) -> PicRect {
    match part {
        Part::Line(points) | Part::Ring(points) | Part::Full(points) => bounds_of(points),
        Part::Disc(Circle { centre, radius }) => PicRect::between(*centre, *centre).grow(*radius),
    }
}

fn is_on_part(part: &Part, p: PicPoint, reach: f32) -> bool {
    match part {
        Part::Line(points) => is_near(points, p, reach),
        // Nobody aims at the line around the open space in a head.
        Part::Ring(points) | Part::Full(points) => is_on(points, true, p, reach),
        Part::Disc(Circle { centre, radius }) => p.distance(*centre) <= radius + reach,
    }
}

fn is_near(line: &[PicPoint], p: PicPoint, reach: f32) -> bool {
    line.windows(2).any(|pair| match pair {
        [a, b] => distance_to_segment(p, *a, *b) <= reach,
        _ => false,
    })
}

/// A box for the text, with letters that take `room` times as much as `fit` says. `at` is the left end
/// of the first baseline.
fn text_box(
    at: PicPoint,
    (text, letters): (&Text, &Lettering),
    fit: &TextFit,
    room: f32,
    density: f32,
) -> PicRect {
    let lines = text.as_str().split('\n');
    let width = lines
        .clone()
        .map(|line| line.chars().map(fit.advance).sum())
        .fold(0.0, f32::max);
    let last_baseline = lines.skip(1).count() as f32 * letters.size.line_height() * density;
    let pile = highest_pile(text.as_str()).saturating_sub(ORDINARY_PILE) as f32 * fit.piled;
    let size = letters.size.units() * room * density;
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
    use crate::document::course::{Bend, Course};
    use crate::document::figure::Figure;
    use crate::document::head::Head;
    use crate::document::line::{LineStyle, LineWidth};
    use crate::document::mark::TextSize;
    use crate::document::stroke::Stroke;

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    fn arrow(from: PicPoint, to: PicPoint) -> Shape {
        with_head(from, to, Head::Open)
    }

    fn with_head(from: PicPoint, to: PicPoint, head: Head) -> Shape {
        Shape::Arrow {
            from,
            to,
            course: Course::Straight,
            colour: Swatch::Orange,
            line: Line::default(),
            head,
        }
    }

    /// The two corners of an open head.
    fn corners(from: PicPoint, to: PicPoint, line: Line) -> [PicPoint; 2] {
        match Head::Open.arrow(&[from, to], line, 1.0).parts.as_slice() {
            [Part::Line(wings)] => [wings[0], wings[2]],
            _ => unreachable!("an open head is one line"),
        }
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
        let thick_line = Line {
            width: LineWidth::nearest(14.0),
            ..Line::default()
        };
        let heavy = usual.relined(thick_line).unwrap();
        let beside = pt(40.0, 5.0);
        assert!(!usual.is_under(beside, 0.0, 1.0) && heavy.is_under(beside, 0.0, 1.0));
        let (thin, thick) = (usual.outer_bounds(1.0), heavy.outer_bounds(1.0));
        assert!(thick.top < thin.top && thick.right > thin.right);
        // Its head is larger too, and all of it is inside.
        let [a, b] = corners(pt(0.0, 0.0), pt(100.0, 0.0), thick_line);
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
        let [c1, c2] = corners(pt(100.0, 100.0), pt(50.0, 100.0), Line::default());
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
            letters: Lettering::default(),
        };
        let two = Shape::Text {
            at: pt(10.0, 100.0),
            text: Text::new("hello\nhello world").unwrap(),
            colour: Swatch::Black,
            letters: Lettering::default(),
        };
        assert!(two.outer_bounds(1.0).bottom > one.outer_bounds(1.0).bottom);
        assert!(two.outer_bounds(1.0).right > one.outer_bounds(1.0).right);
        // Just right of the letters is still inside the repaint box but outside the click box.
        let past_the_word = pt(10.0 + 5.0 * 0.6 * TextSize::default().units() + 8.0, 95.0);
        assert!(one.outer_bounds(1.0).contains(past_the_word));
        assert!(!one.is_under(past_the_word, 0.0, 1.0));
        assert!(one.is_under(pt(20.0, 95.0), 0.0, 1.0));
    }

    #[test]
    fn large_letters_take_more_room_and_are_easier_to_hit() {
        let of_size = |size| Shape::Text {
            at: pt(0.0, 0.0),
            text: Text::new("one\ntwo").unwrap(),
            colour: Swatch::Black,
            letters: Lettering { font: None, size },
        };
        let [small, .., large] = TextSize::ALL.map(of_size);
        let times = small.outer_bounds(1.0).height() / large.outer_bounds(1.0).height();
        assert!((0.05..0.2).contains(&times), "{times}");
        let beside = pt(60.0, 100.0);
        assert!(large.is_under(beside, 0.0, 1.0) && !small.is_under(beside, 0.0, 1.0));
    }

    #[test]
    fn marks_that_pile_up_on_one_letter_are_inside_the_bounds() {
        let bounds = |words: &str| {
            let text = Text::new(words).unwrap();
            let text = Shape::Text {
                at: pt(0.0, 0.0),
                text,
                colour: Swatch::Black,
                letters: Lettering::default(),
            };
            text.outer_bounds(1.0)
        };
        let plain = bounds("กี่");
        let piled = bounds(&format!("ก{}", "\u{0E48}".repeat(30)));
        assert!(piled.top < plain.top - 7.0 * TextSize::default().units());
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
        let [corner, _] = corners(pt(0.0, 0.0), pt(100.0, 0.0), Line::default());
        assert!(a.is_under(pt(40.0, 1.0), 0.0, 1.0));
        assert!(a.is_under(corner, 0.0, 1.0));
        assert!(!a.is_under(pt(40.0, 10.0), 0.0, 1.0));
        // Full heads are hit all over, and bars at both ends.
        let beside = pt(88.0, 4.0);
        assert!(!a.is_under(beside, -1.0, 1.0));
        let solid = with_head(pt(0.0, 0.0), pt(100.0, 0.0), Head::Solid);
        assert!(solid.is_under(beside, -1.0, 1.0));
        let dot = with_head(pt(0.0, 0.0), pt(100.0, 0.0), Head::Dot);
        assert!(dot.is_under(pt(106.0, 0.0), 0.0, 1.0));
        let bars = with_head(pt(0.0, 0.0), pt(100.0, 0.0), Head::Bars);
        assert!(bars.is_under(pt(0.0, 8.0), 0.0, 1.0) && bars.is_under(pt(100.0, -8.0), 0.0, 1.0));
    }

    #[test]
    fn a_bent_arrow_is_where_its_line_runs() {
        let area = PicRect::new(0.0, 0.0, 300.0, 300.0);
        let (from, to) = (pt(50.0, 200.0), pt(250.0, 100.0));
        for bend in [Bend::Curve, Bend::Corner, Bend::Step] {
            let course = bend.course(from, to, area);
            let grip = course.grip(from, to).unwrap();
            let Shape::Arrow {
                colour, line, head, ..
            } = arrow(from, to)
            else {
                unreachable!("an arrow is an arrow");
            };
            let bent = Shape::Arrow {
                from,
                to,
                course,
                colour,
                line,
                head,
            };
            assert!(bent.is_under(grip, 0.0, 1.0), "{bend:?}");
            // Half way between the ends there is nothing, unless the middle line runs there.
            let middle = pt(150.0, 150.0);
            assert_eq!(bent.is_under(middle, 0.0, 1.0), bend == Bend::Step);
            let moved = bent.translated(5.0, -7.0);
            assert_eq!(moved.extent(), bent.extent().moved(5.0, -7.0));
            assert!(moved.is_under(grip.offset(5.0, -7.0), 0.0, 1.0));
            let bounds = bent.outer_bounds(1.0);
            assert!(course.points(from, to).iter().all(|p| bounds.contains(*p)));
        }
    }

    #[test]
    fn a_growing_wave_is_repainted_as_far_back_as_it_can_change() {
        // Not straight, or it would be a line with only two points.
        let place = |i: u16| pt(f32::from(i) * 4.0, 50.0 + f32::from(i % 2) * 6.0);
        let pen = |count: u16, style| {
            let points: Vec<PicPoint> = (0..count).map(place).collect();
            Shape::Pen {
                stroke: Stroke::new(&points).unwrap(),
                colour: Swatch::Blue,
                line: Line {
                    style,
                    ..Line::default()
                },
            }
        };
        let start = |style| pen(51, style).change_since(&pen(50, style), 1.0).left;
        // The end of the old line is at 196.
        assert!(start(LineStyle::Dashed) > 190.0);
        let wave = start(LineStyle::Wave);
        assert!(wave < 196.0 - 12.0 && wave > 150.0, "{wave}");
        // It swings further than its own width.
        let high = |style| pen(50, style).outer_bounds(1.0).top;
        assert!(high(LineStyle::Wave) < high(LineStyle::Solid) - 3.0);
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
    }
}

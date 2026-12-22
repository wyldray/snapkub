//! The picture editor's document: the original picture, what was drawn on it, the part kept and the backdrop.
//! It is a value. Every change gives back a new document that shares what it did not touch,
//! so undo is just keeping the old ones.
//!
//! All marks are in picture pixels, not screen pixels, so zoom never changes them.
//! Dragging a mark: keep the document from when the drag began and ask it for the result of the whole drag
//! each time, rather than adding up small moves.

mod badge;
mod choices;
mod course;
mod figure;
mod fit;
mod geom;
mod head;
mod history;
mod icon;
mod line;
mod mark;
mod redact;
mod reshape;
mod shape;
mod stroke;

use std::sync::Arc;

pub use badge::{BADGE_TIP, Badge, DOWN};
pub use choices::Choices;
pub use course::{Bend, Course};
pub use figure::{Figure, ROUND_CORNER};
pub use fit::Fit;
pub use geom::{Circle, PicPoint, PicRect};
pub use head::{Arrow, Head, Part};
pub use history::{History, MAX_UNDO_STEPS};
pub use icon::{ICON_LINE, ICON_SIZE, Icon};
pub use line::{DOUBLE_APART, DOUBLE_WIDTH, Line, LineStyle, LineWidth, WAVE_HEIGHT, WAVE_LENGTH};
pub use mark::{
    BADGE_FONT_SIZE, BADGE_RADIUS, FontName, HIGHLIGHTER_ALPHA, Lettering, MAX_FONT_GROWTH,
    MAX_FONT_NAME_CHARS, MAX_TEXT_CHARS, Mark, MarkId, Shape, Swatch, Text, TextSize,
};
pub use redact::{Shades, Veil};
pub use reshape::Handle;
pub use shape::badge_circle;
pub use stroke::{MAX_STROKE_POINTS, Stroke, StrokeBuilder};

use crate::geometry::{PxRect, PxSize};
use crate::picture::{MAX_PIXELS, Picture, PictureError, checked_area};
use reshape::{snap_to_45, square_corner};

/// A walkthrough rarely needs a few dozen marks. 500 keeps every undo step and every click test cheap.
pub const MAX_MARKS: usize = 500;

/// Step numbers begin at one of these. Nobody counts further, and more digits do not fit into a badge.
pub const FIRST_NUMBERS: std::ops::RangeInclusive<u32> = 1..=99;

/// The design throws away a crop smaller than this: it is a slip of the hand, not a crop.
pub const MIN_CROP_SIDE: i32 = 16;

/// All pictures that were put on this one, with those that only undo brings back.
pub const MAX_PLACED_PIXELS: usize = MAX_PIXELS;

/// A drag shorter than this is a slip too, so it makes no arrow, frame or cover.
pub const MIN_DRAG: f32 = 2.0;

/// The backdrop reaches this far past the picture on every side, in design units.
pub const BACKGROUND_PADDING: f32 = 36.0;
/// The picture's own corners are rounded by this much when it sits on a backdrop, in design units.
pub const BACKGROUND_CORNER: f32 = 10.0;

/// Windows scales screens from 100% up. Anything stranger than this is not a screen.
const DENSITIES: std::ops::RangeInclusive<f32> = 0.5..=5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    #[error("there is no such mark")]
    NoSuchMark,
    #[error("a position or size was not a number")]
    NotFinite,
    #[error("a picture holds at most {MAX_MARKS} marks")]
    TooManyMarks,
    #[error("the pictures on a picture have at most {MAX_PLACED_PIXELS} pixels together")]
    TooManyPixels,
    #[error("that is too small to be a mark")]
    TooSmall,
    #[error("a text mark needs some text")]
    EmptyText,
    #[error("only text marks have text")]
    NotText,
    #[error("only arrows have a head and a bend")]
    NotArrow,
    #[error("only step numbers have a badge")]
    NotStep,
    #[error("only figures have another figure in the same box")]
    NotFigure,
    #[error("only icons have another icon in the same place")]
    NotIcon,
    #[error("this mark is not drawn with a line")]
    NoLine,
    #[error("a cover keeps one colour, so that it always hides")]
    NoColour,
    #[error("this mark cannot be changed from that handle")]
    NoSuchHandle,
    #[error("the part to keep must be at least {MIN_CROP_SIDE} pixels each way")]
    CropTooSmall,
    #[error(transparent)]
    Picture(#[from] PictureError),
}

#[derive(Clone, Debug)]
pub struct Document {
    picture: Picture,
    /// Bottom to top. Each mark is shared with every other document that still has it.
    marks: Arc<[Arc<Mark>]>,
    /// `None` keeps the whole picture.
    crop: Option<PxRect>,
    background: Option<Swatch>,
    /// How many picture pixels a design unit takes, so that marks are as large as what they point at.
    density: f32,
    /// What the first step number says.
    first_number: u32,
    next_id: u32,
}

impl Document {
    pub fn new(picture: Picture) -> Self {
        Self {
            picture,
            marks: Arc::from(Vec::new()),
            crop: None,
            background: None,
            density: 1.0,
            first_number: *FIRST_NUMBERS.start(),
            next_id: 0,
        }
    }

    /// For a picture of a screen that Windows scales: `1.5` at 150%.
    pub fn at_density(self, density: f32) -> Self {
        let density = if density.is_finite() { density } else { 1.0 };
        Self {
            density: density.clamp(*DENSITIES.start(), *DENSITIES.end()),
            ..self
        }
    }

    pub fn density(&self) -> f32 {
        self.density
    }

    /// The original, never changed. Share it; do not copy it.
    pub fn picture(&self) -> &Picture {
        &self.picture
    }

    /// Bottom to top, the order they are drawn in.
    pub fn marks(&self) -> &[Arc<Mark>] {
        &self.marks
    }

    pub fn mark(&self, id: MarkId) -> Option<&Mark> {
        self.marks.iter().map(Arc::as_ref).find(|m| m.id == id)
    }

    /// Whether people could not tell the two apart. Both come from the same picture.
    fn looks_like(&self, other: &Self) -> bool {
        let same = |(a, b): (&Arc<Mark>, &Arc<Mark>)| Arc::ptr_eq(a, b) || a == b;
        (self.crop, self.background, self.first_number)
            == (other.crop, other.background, other.first_number)
            && self.marks.len() == other.marks.len()
            && self.marks.iter().zip(other.marks.iter()).all(same)
    }

    /// The label of a step number: its place among the step numbers, counted from `first_number`.
    /// Worked out each time, so deleting one makes the rest close ranks and no number is skipped.
    pub fn step_number(&self, id: MarkId) -> Option<u32> {
        let mut count = 0u32;
        for mark in self.marks.iter() {
            let is_step = matches!(mark.shape, Shape::Step { .. });
            if is_step {
                count = count.saturating_add(1);
            }
            if mark.id == id {
                return is_step.then(|| self.first_number.saturating_add(count - 1));
            }
        }
        None
    }

    pub fn first_number(&self) -> u32 {
        self.first_number
    }

    /// Step numbers begin at this one, or at the nearest that can be the first.
    pub fn counted_from(&self, number: u32) -> Self {
        Self {
            first_number: number.clamp(*FIRST_NUMBERS.start(), *FIRST_NUMBERS.end()),
            ..self.clone()
        }
    }

    pub fn has_steps(&self) -> bool {
        let is_step = |mark: &Arc<Mark>| matches!(mark.shape, Shape::Step { .. });
        self.marks.iter().any(is_step)
    }

    /// The part of the picture that is kept: all of it unless cropped.
    pub fn crop(&self) -> PxRect {
        self.crop.unwrap_or_else(|| whole(self.picture.size()))
    }

    pub fn background(&self) -> Option<Swatch> {
        self.background
    }

    /// The size of the finished image: the kept part, plus the backdrop. Refuses anything over the pixel limit.
    pub fn output_size(&self) -> Result<PxSize, PictureError> {
        padded_size(self.crop().size(), self.padding())
    }

    /// How far the backdrop reaches past the picture on every side, in pixels. Zero without one.
    pub fn padding(&self) -> i32 {
        match self.background {
            Some(_) => (BACKGROUND_PADDING * self.density).round() as i32,
            None => 0,
        }
    }

    /// The part of the picture that shows at this place of the finished image, if any does.
    pub fn from_output(&self, place: PxRect) -> Option<PicRect> {
        let (crop, pad) = (self.crop(), self.padding());
        let r = place.offset(crop.x - pad, crop.y - pad).intersect(crop)?;
        let corner = |x, y| PicPoint::new(x as f32, y as f32);
        Some(PicRect::between(
            corner(r.x, r.y),
            corner(r.right(), r.bottom()),
        ))
    }

    /// Copies the part of the picture that is kept to `rows`, from its first row to its last, with every
    /// covered pixel replaced for good. Anything that leaves the app (copy, save, pin, text reading)
    /// must start from this, before anything else is drawn.
    pub fn copy_kept<'a>(&self, rows: impl Iterator<Item = &'a mut [u32]>) {
        let covered = self.covered();
        let ground = |place| redact::ground(&self.picture, place, &covered, self.crop());
        let places: Vec<_> = covered.iter().map(|p| (*p, ground(*p))).collect();
        redact::copy_covered(&self.picture, &places, self.crop(), rows);
    }

    /// What to draw where this cover lies. `None` if it is not on the picture.
    pub fn veil(&self, cover: PicRect) -> Option<Veil> {
        let place = cover.pixels_within(self.picture.size())?;
        let ground = redact::ground(&self.picture, place, &self.covered(), self.crop());
        Some(Veil::new(place, ground, self.density))
    }

    /// The pixels that nobody may see any more.
    fn covered(&self) -> Vec<PxRect> {
        let covers = self.marks.iter().filter_map(|m| match &m.shape {
            Shape::Cover { rect } => Some(*rect),
            _ => None,
        });
        redact::places(self.picture.size(), covers)
    }

    /// An arrow as dragged between two ends. With `snap` (Shift) it turns in 45 degree steps. Use the
    /// same call to show the arrow while dragging and to add it afterwards, so what is shown is what is
    /// made.
    pub fn arrow_from_drag(
        &self,
        [from, to]: [PicPoint; 2],
        colour: Swatch,
        choices: &Choices,
        snap: bool,
    ) -> Shape {
        let area = self.area();
        // What is no number stays one, and is refused later.
        let is_sound = from.is_finite() && to.is_finite();
        let (from, to) = if is_sound {
            (area.clamp_point(from), area.clamp_point(to))
        } else {
            (from, to)
        };
        let to = if snap && is_sound {
            snap_to_45(from, to, area)
        } else {
            to
        };
        Shape::Arrow {
            from,
            to,
            course: choices.bend.course(from, to, area),
            colour,
            line: choices.line,
            head: choices.head,
        }
    }

    /// A step number for what is at `spot`. One that points has its tip there, and hangs where there is
    /// room for it on the part of the picture that is kept.
    pub fn step_at(&self, spot: PicPoint, colour: Swatch, badge: Badge) -> Shape {
        let (hung, aim) = badge::hung_on(spot, self.kept_area(), self.density);
        Shape::Step {
            at: if badge.points() { hung } else { spot },
            colour,
            badge,
            aim,
        }
    }

    /// A step number whose tip stays at `spot` while people pull the number towards `to`. With `snap`
    /// (Shift) it turns in 45 degree steps.
    pub fn step_from_drag(
        &self,
        spot: PicPoint,
        to: PicPoint,
        colour: Swatch,
        badge: Badge,
        snap: bool,
    ) -> Shape {
        let is_pulled = spot.distance(to) > BADGE_RADIUS * self.density / 2.0;
        match badge::direction(to, spot, snap).filter(|_| is_pulled && badge.points()) {
            Some(aim) => Shape::Step {
                at: badge::towards(spot, aim, -BADGE_TIP * self.density),
                colour,
                badge,
                aim,
            },
            None => self.step_at(spot, colour, badge),
        }
    }

    /// An icon as large as usual around `spot`, but all of it on the part of the picture that is kept.
    pub fn icon_at(&self, spot: PicPoint, colour: Swatch, line: Line, icon: Icon) -> Shape {
        let crop = self.kept_area();
        let side = (ICON_SIZE * self.density)
            .min(crop.width())
            .min(crop.height());
        let kept = |v: f32, low: f32, high: f32| (v - side / 2.0).min(high - side).max(low);
        let (x, y) = (
            kept(spot.x, crop.left, crop.right),
            kept(spot.y, crop.top, crop.bottom),
        );
        Shape::Icon {
            rect: PicRect::new(x, y, x + side, y + side),
            colour,
            line,
            icon,
        }
    }

    /// Another picture in the middle of what people see of the part that is kept. It leaves enough of what
    /// is below to see, and is never larger than it is by itself.
    pub fn picture_in_the_middle(&self, seen: PicRect, picture: Picture) -> Shape {
        let kept = self.kept_area();
        let crop = if seen.is_finite() {
            seen.clamp_within(kept)
        } else {
            kept
        };
        let size = picture.size();
        let (w, h) = (size.w as f32, size.h as f32);
        let times = (crop.width() / 2.0 / w)
            .min(crop.height() / 2.0 / h)
            .min(1.0);
        // However thin it is, there is something to see and to take hold of.
        let side = |v: f32| (v * times).max(MIN_DRAG);
        let (w, h) = (side(w), side(h));
        let left = ((crop.left + crop.right - w) / 2.0).round();
        let top = ((crop.top + crop.bottom - h) / 2.0).round();
        Shape::Picture {
            rect: PicRect::new(left, top, left + w, top + h),
            picture,
        }
    }

    /// The pictures that were put on this one.
    pub fn placed(&self) -> impl Iterator<Item = &Picture> {
        self.marks.iter().filter_map(|mark| match &mark.shape {
            Shape::Picture { picture, .. } => Some(picture),
            _ => None,
        })
    }

    /// An icon as large as people drag it, or as usual while they have not gone far.
    pub fn icon_from_drag(
        &self,
        from: PicPoint,
        to: PicPoint,
        colour: Swatch,
        line: Line,
        icon: Icon,
    ) -> Shape {
        if from.distance(to) <= BADGE_RADIUS * self.density / 2.0 {
            return self.icon_at(from, colour, line, icon);
        }
        Shape::Icon {
            rect: self.box_from_drag(from, to, true),
            colour,
            line,
            icon,
        }
    }

    /// The box of a figure or a highlight as dragged. With `square` (Shift) the sides are equal.
    pub fn box_from_drag(&self, a: PicPoint, b: PicPoint, square: bool) -> PicRect {
        let area = self.area();
        if !a.is_finite() || !b.is_finite() {
            // Left as it is, so that adding it is refused instead of the bad number being quietly mended.
            return PicRect::new(a.x, a.y, b.x, b.y);
        }
        let b = if square {
            square_corner(area.clamp_point(a), area.clamp_point(b), area)
        } else {
            b
        };
        PicRect::between(a, b)
    }

    /// The topmost mark under a point that is `wanted`. `tolerance` is how far off a click may be, in
    /// picture pixels, which the caller works out from the zoom so that marks are as easy to hit at
    /// every zoom.
    pub fn hit(
        &self,
        at: PicPoint,
        tolerance: f32,
        wanted: impl Fn(&Mark) -> bool,
    ) -> Option<MarkId> {
        if !at.is_finite() {
            return None;
        }
        let tolerance = sane_tolerance(tolerance);
        self.marks
            .iter()
            .rev()
            .find(|m| wanted(m) && m.shape.is_under(at, tolerance, self.density))
            .map(|m| m.id)
    }

    /// Where to draw the grips of a selected mark.
    pub fn handles(&self, id: MarkId) -> Vec<(Handle, PicPoint)> {
        self.mark(id)
            .map(|m| m.shape.handles(self.density))
            .unwrap_or_default()
    }

    /// The grip of a selected mark nearest to a point, if one is close enough.
    pub fn handle_at(&self, id: MarkId, at: PicPoint, tolerance: f32) -> Option<Handle> {
        let reach = sane_tolerance(tolerance);
        self.handles(id)
            .into_iter()
            .map(|(handle, spot)| (handle, spot.distance(at)))
            .filter(|(_, distance)| *distance <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(handle, _)| handle)
    }

    /// A line for the pen or the highlighter, to be made one point at a time. Every point is pulled onto
    /// the picture as it comes, so a line that is dragged off the picture runs along its edge.
    pub fn stroke_builder(&self) -> StrokeBuilder {
        StrokeBuilder::within(self.area())
    }

    /// Puts a mark on top. Text is cleaned, and everything is pulled inside the picture, a stroke along
    /// its edge. Anything that is not a number, or too small to see, is refused.
    pub fn with_mark(&self, shape: Shape) -> Result<(Self, MarkId), DocumentError> {
        if self.marks.len() >= MAX_MARKS {
            return Err(DocumentError::TooManyMarks);
        }
        let shape = self.fitted(shape)?;
        if let Shape::Picture { picture, .. } = &shape
            && pixels_of(self.placed().chain([picture])) > MAX_PLACED_PIXELS
        {
            return Err(DocumentError::TooManyPixels);
        }
        let next_id = self
            .next_id
            .checked_add(1)
            .ok_or(DocumentError::TooManyMarks)?;
        let id = MarkId(self.next_id);
        let mut marks = self.marks.to_vec();
        marks.push(Arc::new(Mark { id, shape }));
        let document = Self {
            marks: marks.into(),
            next_id,
            ..self.clone()
        };
        Ok((document, id))
    }

    pub fn without_mark(&self, id: MarkId) -> Result<Self, DocumentError> {
        let (index, _) = self.find(id)?;
        let mut marks = self.marks.to_vec();
        marks.remove(index);
        Ok(self.with_marks(marks))
    }

    /// The mark moved by `dx`, `dy` picture pixels, stopping where it would leave the picture.
    pub fn with_moved(&self, id: MarkId, dx: f32, dy: f32) -> Result<Self, DocumentError> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(DocumentError::NotFinite);
        }
        let (index, mark) = self.find(id)?;
        let (area, reach) = (self.area(), mark.shape.extent());
        let dx = dx.max(area.left - reach.left).min(area.right - reach.right);
        let dy = dy.max(area.top - reach.top).min(area.bottom - reach.bottom);
        self.replacing(index, mark.shape.translated(dx, dy))
    }

    /// The mark with one grip dragged to `to`. `constrain` is Shift: arrows turn in 45 degree steps and
    /// frames stay square. A grip that the mark does not have is refused.
    pub fn with_reshaped(
        &self,
        id: MarkId,
        handle: Handle,
        to: PicPoint,
        constrain: bool,
    ) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let to = self.fitted_point(to)?;
        let shape = mark
            .shape
            .reshaped(handle, to, constrain, self.area())
            .ok_or(DocumentError::NoSuchHandle)?;
        self.replacing(index, self.fitted(shape)?)
    }

    pub fn with_colour(&self, id: MarkId, colour: Swatch) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let shape = mark
            .shape
            .recoloured(colour)
            .ok_or(DocumentError::NoColour)?;
        self.replacing(index, shape)
    }

    /// The mark drawn with a thicker or thinner line. Refused for marks without one.
    pub fn with_width(&self, id: MarkId, width: LineWidth) -> Result<Self, DocumentError> {
        self.with_line(id, |line| Line { width, ..line })
    }

    /// The mark drawn with a line of another style. Refused for marks without one.
    pub fn with_style(&self, id: MarkId, style: LineStyle) -> Result<Self, DocumentError> {
        self.with_line(id, |line| Line { style, ..line })
    }

    fn with_line(
        &self,
        id: MarkId,
        change: impl FnOnce(Line) -> Line,
    ) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let line = mark.shape.line().ok_or(DocumentError::NoLine)?;
        let shape = mark.shape.relined(change(line));
        self.replacing(index, shape.ok_or(DocumentError::NoLine)?)
    }

    /// The arrow with another head. Refused for every other mark.
    pub fn with_head(&self, id: MarkId, wanted: Head) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Arrow { head, .. } = &mut shape else {
            return Err(DocumentError::NotArrow);
        };
        *head = wanted;
        self.replacing(index, shape)
    }

    /// The arrow with another way between its ends. One that has such a way already keeps its shape.
    /// Refused for every other mark.
    pub fn with_bend(&self, id: MarkId, wanted: Bend) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Arrow {
            from, to, course, ..
        } = &mut shape
        else {
            return Err(DocumentError::NotArrow);
        };
        if course.bend() != wanted {
            *course = wanted.course(*from, *to, self.area());
        }
        self.replacing(index, shape)
    }

    /// New words for a text mark. Empty text is refused: delete the mark instead.
    pub fn with_text(&self, id: MarkId, words: &str) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Text { text, .. } = &mut shape else {
            return Err(DocumentError::NotText);
        };
        *text = Text::new(words).ok_or(DocumentError::EmptyText)?;
        self.replacing(index, shape)
    }

    /// Other letters for a text mark.
    pub fn with_letters(&self, id: MarkId, wanted: Lettering) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Text { letters, .. } = &mut shape else {
            return Err(DocumentError::NotText);
        };
        *letters = wanted;
        self.replacing(index, shape)
    }

    /// Another badge behind a step number. The number stays where it is.
    pub fn with_badge(&self, id: MarkId, wanted: Badge) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Step { badge, .. } = &mut shape else {
            return Err(DocumentError::NotStep);
        };
        *badge = wanted;
        self.replacing(index, shape)
    }

    /// Another figure in the same box.
    pub fn with_figure(
        &self,
        id: MarkId,
        wanted: Figure,
        filled: bool,
    ) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Figure {
            figure, is_filled, ..
        } = &mut shape
        else {
            return Err(DocumentError::NotFigure);
        };
        (*figure, *is_filled) = (wanted, filled);
        self.replacing(index, shape)
    }

    /// Another icon in the same place.
    pub fn with_icon(&self, id: MarkId, wanted: Icon) -> Result<Self, DocumentError> {
        let (index, mark) = self.find(id)?;
        let mut shape = mark.shape.clone();
        let Shape::Icon { icon, .. } = &mut shape else {
            return Err(DocumentError::NotIcon);
        };
        *icon = wanted;
        self.replacing(index, shape)
    }

    /// Keeps only `wanted` (in picture pixels), cut to the picture. `None` keeps all of it again.
    /// A box dragged backwards is the same box. Smaller than `MIN_CROP_SIDE` after cutting is refused.
    pub fn with_crop(&self, wanted: Option<PxRect>) -> Result<Self, DocumentError> {
        let size = self.picture.size();
        let crop = match wanted {
            Some(wanted) => Some(fit_crop(wanted, size)?).filter(|c| *c != whole(size)),
            None => None,
        };
        Ok(Self {
            crop,
            ..self.clone()
        })
    }

    /// A backdrop behind the picture, or none. Refused if the image would then be over the pixel limit.
    pub fn with_background(&self, background: Option<Swatch>) -> Result<Self, DocumentError> {
        let next = Self {
            background,
            ..self.clone()
        };
        next.output_size()?;
        Ok(next)
    }

    fn kept_area(&self) -> PicRect {
        let crop = self.crop();
        PicRect::of_size(crop.size()).moved(crop.x as f32, crop.y as f32)
    }

    fn area(&self) -> PicRect {
        PicRect::of_size(self.picture.size())
    }

    fn find(&self, id: MarkId) -> Result<(usize, &Mark), DocumentError> {
        self.marks
            .iter()
            .enumerate()
            .find(|(_, m)| m.id == id)
            .map(|(i, m)| (i, m.as_ref()))
            .ok_or(DocumentError::NoSuchMark)
    }

    fn with_marks(&self, marks: Vec<Arc<Mark>>) -> Self {
        Self {
            marks: marks.into(),
            ..self.clone()
        }
    }

    /// The same document with the mark at `index` given a new shape (and checked on the way).
    fn replacing(&self, index: usize, shape: Shape) -> Result<Self, DocumentError> {
        let shape = self.fitted(shape)?;
        let mut marks = self.marks.to_vec();
        let slot = marks.get_mut(index).ok_or(DocumentError::NoSuchMark)?;
        *slot = Arc::new(Mark { id: slot.id, shape });
        Ok(self.with_marks(marks))
    }

    fn fitted_point(&self, p: PicPoint) -> Result<PicPoint, DocumentError> {
        if !p.is_finite() {
            return Err(DocumentError::NotFinite);
        }
        Ok(self.area().clamp_point(p))
    }

    fn fitted_rect(&self, r: PicRect) -> Result<PicRect, DocumentError> {
        if !r.is_finite() {
            return Err(DocumentError::NotFinite);
        }
        let corners = PicRect::between(
            PicPoint::new(r.left, r.top),
            PicPoint::new(r.right, r.bottom),
        );
        Ok(corners.clamp_within(self.area()))
    }

    /// A box that does something to everything in it has to have an area. Without one, a cover would hide
    /// nothing and look as if it did.
    fn fitted_area(&self, r: PicRect) -> Result<PicRect, DocumentError> {
        let rect = self.fitted_rect(r)?;
        if rect.width().min(rect.height()) < MIN_DRAG {
            return Err(DocumentError::TooSmall);
        }
        Ok(rect)
    }

    /// The gate every mark passes on the way in: numbers are real, everything is on the picture, and
    /// nothing is too small to be seen.
    fn fitted(&self, shape: Shape) -> Result<Shape, DocumentError> {
        let area = self.area();
        Ok(match shape {
            Shape::Pen {
                stroke,
                colour,
                line,
            } => Shape::Pen {
                stroke: stroke.clamped_to(area).ok_or(DocumentError::TooSmall)?,
                colour,
                line,
            },
            Shape::Arrow {
                from,
                to,
                course,
                colour,
                line,
                head,
            } => {
                let (from, to) = (self.fitted_point(from)?, self.fitted_point(to)?);
                if let Some(point) = course.point() {
                    self.fitted_point(point)?;
                }
                if from.distance(to) < MIN_DRAG {
                    return Err(DocumentError::TooSmall);
                }
                Shape::Arrow {
                    from,
                    to,
                    course: course.mapped(|p| area.clamp_point(p)),
                    colour,
                    line,
                    head,
                }
            }
            Shape::Figure {
                rect,
                colour,
                line,
                figure,
                is_filled,
            } => {
                let rect = if is_filled {
                    self.fitted_area(rect)?
                } else {
                    self.fitted_rect(rect)?
                };
                // A line can be seen even where the box is flat.
                if rect.width().max(rect.height()) < MIN_DRAG {
                    return Err(DocumentError::TooSmall);
                }
                Shape::Figure {
                    rect,
                    colour,
                    line,
                    figure,
                    is_filled,
                }
            }
            Shape::Icon {
                rect,
                colour,
                line,
                icon,
            } => Shape::Icon {
                rect: self.fitted_area(rect)?,
                colour,
                line,
                icon,
            },
            Shape::Picture { rect, picture } => Shape::Picture {
                rect: self.fitted_area(rect)?,
                picture,
            },
            Shape::Highlighter { rect, colour } => Shape::Highlighter {
                rect: self.fitted_area(rect)?,
                colour,
            },
            Shape::Cover { rect } => Shape::Cover {
                rect: self.fitted_area(rect)?,
            },
            Shape::Text {
                at,
                text,
                colour,
                letters,
            } => Shape::Text {
                at: self.fitted_point(at)?,
                text,
                colour,
                letters,
            },
            Shape::Step {
                at,
                colour,
                badge,
                aim,
            } => Shape::Step {
                at: self.fitted_point(at)?,
                colour,
                badge,
                aim: aim
                    .is_finite()
                    .then_some(aim)
                    .ok_or(DocumentError::NotFinite)?,
            },
        })
    }
}

/// How many pixels there are in memory for these pictures. One that is there twice counts once.
fn pixels_of<'a>(pictures: impl Iterator<Item = &'a Picture>) -> usize {
    let mut seen: Vec<&Picture> = Vec::new();
    for picture in pictures {
        if !seen.contains(&picture) {
            seen.push(picture);
        }
    }
    let areas = seen.iter().map(|picture| picture.argb().len());
    areas.fold(0, usize::saturating_add)
}

fn whole(size: PxSize) -> PxRect {
    PxRect::new(0, 0, size.w, size.h)
}

/// `kept` with `padding` on every side, checked before anyone reserves memory for it.
fn padded_size(kept: PxSize, padding: i32) -> Result<PxSize, PictureError> {
    let grown = |side: i32| side.checked_add(2 * padding).ok_or(PictureError::TooLarge);
    let size = PxSize::new(grown(kept.w)?, grown(kept.h)?);
    checked_area(size)?;
    Ok(size)
}

/// A tolerance that is not a number, or is negative, is no tolerance.
fn sane_tolerance(tolerance: f32) -> f32 {
    if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    }
}

/// The part of `wanted` that lies on the picture. Worked in `i64` so that no position or size,
/// however large, can overflow.
fn fit_crop(wanted: PxRect, size: PxSize) -> Result<PxRect, DocumentError> {
    let edges = |start: i32, length: i32| {
        let (a, b) = (i64::from(start), i64::from(start) + i64::from(length));
        (a.min(b), a.max(b))
    };
    let ((left, right), (top, bottom)) = (edges(wanted.x, wanted.w), edges(wanted.y, wanted.h));
    let (left, top) = (left.max(0), top.max(0));
    let (right, bottom) = (right.min(i64::from(size.w)), bottom.min(i64::from(size.h)));
    // A picture smaller than the minimum can still be kept whole.
    let (least_w, least_h) = (MIN_CROP_SIDE.min(size.w), MIN_CROP_SIDE.min(size.h));
    if right - left < i64::from(least_w) || bottom - top < i64::from(least_h) {
        return Err(DocumentError::CropTooSmall);
    }
    let to_i32 = |v: i64| i32::try_from(v).map_err(|_| DocumentError::CropTooSmall);
    Ok(PxRect::new(
        to_i32(left)?,
        to_i32(top)?,
        to_i32(right - left)?,
        to_i32(bottom - top)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    fn blank(w: i32, h: i32) -> Document {
        let size = PxSize::new(w, h);
        Document::new(Picture::new(size, vec![0xFF11_2233; (w * h) as usize]).unwrap())
    }

    fn add(d: &Document, shape: Shape) -> (Document, MarkId) {
        d.with_mark(shape).unwrap()
    }

    fn step(at: PicPoint) -> Shape {
        Shape::Step {
            at,
            colour: Swatch::Orange,
            badge: Badge::Disc,
            aim: DOWN,
        }
    }

    fn frame(l: f32, t: f32, r: f32, b: f32) -> Shape {
        Shape::Figure {
            rect: PicRect::new(l, t, r, b),
            colour: Swatch::Blue,
            line: Line::default(),
            figure: Figure::Box,
            is_filled: false,
        }
    }

    fn cover(l: f32, t: f32, r: f32, b: f32) -> Shape {
        Shape::Cover {
            rect: PicRect::new(l, t, r, b),
        }
    }

    fn pen(points: &[PicPoint]) -> Shape {
        Shape::Pen {
            stroke: Stroke::new(points).unwrap(),
            colour: Swatch::Black,
            line: Line::default(),
        }
    }

    fn extent(d: &Document, id: MarkId) -> PicRect {
        d.mark(id).unwrap().shape.extent()
    }

    /// What is left of the picture once the covers have done their work.
    fn kept(d: &Document) -> Picture {
        let size = d.crop().size();
        let mut pixels = vec![0; size.area().unwrap()];
        d.copy_kept(pixels.chunks_exact_mut(size.w as usize));
        Picture::new(size, pixels).unwrap()
    }

    /// The points of a pen line; nothing for any other mark.
    fn stroke_points(d: &Document, id: MarkId) -> Vec<PicPoint> {
        match d.mark(id).map(|m| &m.shape) {
            Some(Shape::Pen { stroke, .. }) => stroke.points().to_vec(),
            _ => Vec::new(),
        }
    }

    fn words(d: &Document, id: MarkId) -> String {
        match d.mark(id).map(|m| &m.shape) {
            Some(Shape::Text { text, .. }) => text.as_str().to_owned(),
            _ => String::new(),
        }
    }

    #[test]
    fn a_change_gives_a_new_document_and_shares_the_rest() {
        let d0 = blank(200, 100);
        let (d1, a) = add(&d0, step(pt(10.0, 10.0)));
        let (d2, b) = add(&d1, step(pt(50.0, 10.0)));
        assert_eq!(
            (d0.marks().len(), d1.marks().len(), d2.marks().len()),
            (0, 1, 2)
        );
        // The picture and the untouched mark are the same memory, not copies.
        assert!(std::ptr::eq(d0.picture().argb(), d2.picture().argb()));
        assert!(Arc::ptr_eq(&d1.marks()[0], &d2.marks()[0]));
        let d3 = d2.with_moved(b, 5.0, 0.0).unwrap();
        assert!(Arc::ptr_eq(&d2.marks()[0], &d3.marks()[0]));
        assert!(!Arc::ptr_eq(&d2.marks()[1], &d3.marks()[1]));
        assert_ne!(a, b);
        assert_eq!(extent(&d2, b).left, 50.0);
    }

    #[test]
    fn the_topmost_mark_is_hit_first() {
        let d = blank(300, 200);
        let any = |_: &Mark| true;
        let (d, bottom) = add(&d, cover(50.0, 50.0, 150.0, 150.0));
        let (d, middle) = add(&d, frame(60.0, 60.0, 140.0, 140.0));
        let (d, top) = add(&d, step(pt(100.0, 100.0)));
        assert_eq!(d.hit(pt(100.0, 100.0), 0.0, any), Some(top));
        // On the frame line, away from the number: the frame is above the cover.
        assert_eq!(d.hit(pt(60.0, 100.0), 0.0, any), Some(middle));
        // Inside the cover only.
        assert_eq!(d.hit(pt(55.0, 55.0), 0.0, any), Some(bottom));
        assert_eq!(d.hit(pt(250.0, 180.0), 0.0, any), None);
        // Whoever looks for a cover sees through what lies on it.
        let is_cover = |m: &Mark| matches!(m.shape, Shape::Cover { .. });
        assert_eq!(d.hit(pt(100.0, 100.0), 0.0, is_cover), Some(bottom));
        // Take the top one away and the next shows through.
        let d = d.without_mark(top).unwrap();
        assert_eq!(d.hit(pt(100.0, 100.0), 0.0, any), Some(bottom));
    }

    #[test]
    fn tolerance_makes_thin_marks_easier_to_hit_and_bad_values_do_nothing() {
        let d = blank(300, 200);
        let any = |_: &Mark| true;
        let (d, line) = add(&d, pen(&[pt(10.0, 100.0), pt(200.0, 100.0)]));
        assert_eq!(d.hit(pt(100.0, 108.0), 0.0, any), None);
        assert_eq!(d.hit(pt(100.0, 108.0), 8.0, any), Some(line));
        assert_eq!(d.hit(pt(100.0, 108.0), f32::NAN, any), None);
        assert_eq!(d.hit(pt(100.0, 108.0), -5.0, any), None);
        assert_eq!(d.hit(pt(f32::NAN, 100.0), 8.0, any), None);
    }

    #[test]
    fn every_kind_can_be_moved_and_stops_at_the_edge_of_the_picture() {
        let d = blank(300, 200);
        let shapes = [
            pen(&[pt(10.0, 10.0), pt(40.0, 30.0)]),
            Shape::Highlighter {
                rect: PicRect::new(10.0, 10.0, 40.0, 30.0),
                colour: Swatch::Yellow,
            },
            Shape::Arrow {
                from: pt(10.0, 10.0),
                to: pt(40.0, 30.0),
                course: Course::Curve(pt(12.0, 28.0)),
                colour: Swatch::Green,
                line: Line::default(),
                head: Head::default(),
            },
            frame(10.0, 10.0, 40.0, 30.0),
            Shape::Text {
                at: pt(10.0, 10.0),
                text: Text::new("hi").unwrap(),
                colour: Swatch::White,
                letters: Lettering::default(),
            },
            step(pt(10.0, 10.0)),
            cover(10.0, 10.0, 40.0, 30.0),
        ];
        for shape in shapes {
            let (d, id) = add(&d, shape);
            let before = extent(&d, id);
            let moved = d.with_moved(id, 25.5, -4.0).unwrap();
            let after = extent(&moved, id);
            assert_eq!((after.left, after.top), (before.left + 25.5, 6.0));
            assert_eq!(
                (after.width(), after.height()),
                (before.width(), before.height())
            );
            // Far past every edge: it stops with its points on the edge, never off the picture.
            let far = d.with_moved(id, 5_000.0, 5_000.0).unwrap();
            let end = extent(&far, id);
            assert_eq!((end.right, end.bottom), (300.0, 200.0));
            let back = d.with_moved(id, -5_000.0, -5_000.0).unwrap();
            let start = extent(&back, id);
            assert_eq!((start.left, start.top), (0.0, 0.0));
        }
    }

    #[test]
    fn a_moved_stroke_keeps_every_point_exactly() {
        let d = blank(300, 200);
        let points = [
            pt(10.0, 10.0),
            pt(30.0, 50.0),
            pt(60.0, 20.0),
            pt(90.0, 60.0),
        ];
        let (d, id) = add(&d, pen(&points));
        let moved = d.with_moved(id, 7.0, 3.0).unwrap();
        let expected: Vec<PicPoint> = points.iter().map(|p| p.offset(7.0, 3.0)).collect();
        assert_eq!(stroke_points(&moved, id), expected);
    }

    #[test]
    fn reshaping_works_through_the_document_for_boxes_arrows_and_strokes() {
        let d = blank(300, 200);
        let (d, f) = add(&d, frame(100.0, 100.0, 200.0, 160.0));
        let bigger = d
            .with_reshaped(f, Handle::BottomRight, pt(250.0, 190.0), false)
            .unwrap();
        assert_eq!(extent(&bigger, f), PicRect::new(100.0, 100.0, 250.0, 190.0));
        let square = d
            .with_reshaped(f, Handle::BottomRight, pt(250.0, 190.0), true)
            .unwrap();
        assert_eq!(extent(&square, f).width(), extent(&square, f).height());

        let (d, c) = add(&d, cover(10.0, 10.0, 60.0, 40.0));
        let wider = d
            .with_reshaped(c, Handle::Right, pt(120.0, 999.0), false)
            .unwrap();
        assert_eq!(extent(&wider, c), PicRect::new(10.0, 10.0, 120.0, 40.0));
        // Shift does not bend a cover into a square: a cover hides what the person dragged over.
        let free = d
            .with_reshaped(c, Handle::BottomRight, pt(120.0, 50.0), true)
            .unwrap();
        assert_eq!(extent(&free, c), PicRect::new(10.0, 10.0, 120.0, 50.0));

        let (d, a) = add(
            &d,
            d.arrow_from_drag(
                [pt(20.0, 150.0), pt(80.0, 150.0)],
                Swatch::Blue,
                &Choices::default(),
                false,
            ),
        );
        let turned = d
            .with_reshaped(a, Handle::End, pt(80.0, 100.0), false)
            .unwrap();
        assert_eq!(extent(&turned, a), PicRect::new(20.0, 100.0, 80.0, 150.0));
        let snapped = d
            .with_reshaped(a, Handle::End, pt(82.0, 128.0), true)
            .unwrap();
        // Up and to the right by a little: Shift straightens it to flat.
        assert!(matches!(snapped.mark(a).unwrap().shape, Shape::Arrow { to, .. } if to.y == 150.0));

        let (d, p) = add(
            &d,
            pen(&[pt(150.0, 20.0), pt(180.0, 60.0), pt(210.0, 20.0)]),
        );
        let scaled = d
            .with_reshaped(p, Handle::BottomRight, pt(270.0, 100.0), false)
            .unwrap();
        assert_eq!(extent(&scaled, p), PicRect::new(150.0, 20.0, 270.0, 100.0));
    }

    #[test]
    fn reshaping_refuses_missing_grips_and_bad_numbers() {
        let d = blank(300, 200);
        let (d, n) = add(&d, step(pt(50.0, 50.0)));
        assert_eq!(
            d.with_reshaped(n, Handle::Right, pt(60.0, 60.0), false)
                .unwrap_err(),
            DocumentError::NoSuchHandle
        );
        let (d, f) = add(&d, frame(10.0, 10.0, 50.0, 50.0));
        assert_eq!(
            d.with_reshaped(f, Handle::Start, pt(60.0, 60.0), false)
                .unwrap_err(),
            DocumentError::NoSuchHandle
        );
        assert_eq!(
            d.with_reshaped(f, Handle::Right, pt(f32::NAN, 60.0), false)
                .unwrap_err(),
            DocumentError::NotFinite
        );
        // Squeezing a cover flat would hide nothing.
        let (d, c) = add(&d, cover(100.0, 100.0, 140.0, 140.0));
        assert_eq!(
            d.with_reshaped(c, Handle::Right, pt(100.5, 0.0), false)
                .unwrap_err(),
            DocumentError::TooSmall
        );
    }

    #[test]
    fn grips_can_be_found_by_pointing() {
        let d = blank(300, 200);
        let (d, f) = add(&d, frame(100.0, 100.0, 200.0, 160.0));
        assert_eq!(d.handle_at(f, pt(102.0, 99.0), 6.0), Some(Handle::TopLeft));
        assert_eq!(d.handle_at(f, pt(150.0, 161.0), 6.0), Some(Handle::Bottom));
        assert_eq!(d.handle_at(f, pt(150.0, 130.0), 6.0), None);
        assert_eq!(d.handles(f).len(), 8);
        assert!(d.handles(MarkId(999)).is_empty());
    }

    #[test]
    fn step_numbers_count_up_by_themselves_and_close_ranks_after_a_delete() {
        let d = blank(300, 200);
        let (d, one) = add(&d, step(pt(10.0, 10.0)));
        let (d, _line) = add(&d, frame(20.0, 20.0, 90.0, 90.0));
        let (d, two) = add(&d, step(pt(50.0, 10.0)));
        let (d, three) = add(&d, step(pt(90.0, 10.0)));
        let numbers = |d: &Document| -> Vec<Option<u32>> {
            d.marks().iter().map(|m| d.step_number(m.id)).collect()
        };
        assert_eq!(numbers(&d), [Some(1), None, Some(2), Some(3)]);
        assert_eq!(
            (d.step_number(one), d.step_number(three)),
            (Some(1), Some(3))
        );
        // Deleting the middle one: the last becomes 2, with no gap.
        let d = d.without_mark(two).unwrap();
        assert_eq!(numbers(&d), [Some(1), None, Some(2)]);
        assert_eq!(d.step_number(three), Some(2));
        // The next one added carries on from the highest.
        let (d, four) = add(&d, step(pt(10.0, 60.0)));
        assert_eq!(d.step_number(four), Some(3));
        // Deleting the first renumbers everything after it.
        let d = d.without_mark(one).unwrap();
        assert_eq!(
            (d.step_number(three), d.step_number(four)),
            (Some(1), Some(2))
        );
        assert_eq!(d.step_number(one), None);
        // A picture that is the next one of several goes on counting.
        let next = d.counted_from(4);
        assert_eq!(numbers(&next), [None, Some(4), Some(5)]);
        assert!(!next.looks_like(&d) && next.has_steps() && !blank(20, 20).has_steps());
        for (number, first) in [(0, 1), (99, 99), (u32::MAX, 99)] {
            assert_eq!(d.counted_from(number).first_number(), first);
        }
    }

    #[test]
    fn colour_and_text_can_change_but_a_cover_keeps_its_colour() {
        let d = blank(300, 200);
        let (d, t) = add(
            &d,
            Shape::Text {
                at: pt(10.0, 40.0),
                text: Text::new("old").unwrap(),
                colour: Swatch::Orange,
                letters: Lettering::default(),
            },
        );
        let d2 = d
            .with_colour(t, Swatch::Green)
            .unwrap()
            .with_text(t, "new\nwords")
            .unwrap();
        assert!(
            matches!(&d2.mark(t).unwrap().shape, Shape::Text { text, colour: Swatch::Green, .. } if text.as_str() == "new\nwords")
        );
        assert_eq!(
            d.with_text(t, " \n ").unwrap_err(),
            DocumentError::EmptyText
        );
        let (d, c) = add(&d, cover(10.0, 100.0, 80.0, 130.0));
        assert_eq!(
            d.with_colour(c, Swatch::Blue).unwrap_err(),
            DocumentError::NoColour
        );
        assert_eq!(d.with_text(c, "x").unwrap_err(), DocumentError::NotText);
        assert_eq!(
            d.with_colour(MarkId(77), Swatch::Blue).unwrap_err(),
            DocumentError::NoSuchMark
        );
    }

    #[test]
    fn text_is_cleaned_on_the_way_in_and_cut_at_the_cap() {
        let d = blank(300, 200);
        let long = "ก".repeat(MAX_TEXT_CHARS * 2);
        let (d, t) = add(
            &d,
            Shape::Text {
                at: pt(10.0, 40.0),
                text: Text::new(&long).unwrap(),
                colour: Swatch::Black,
                letters: Lettering::default(),
            },
        );
        assert_eq!(words(&d, t).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn numbers_that_are_not_numbers_are_refused_or_cleaned_never_stored() {
        let d = blank(300, 200);
        let nan = f32::NAN;
        for shape in [
            step(pt(nan, 5.0)),
            step(pt(5.0, f32::INFINITY)),
            frame(0.0, 0.0, nan, 50.0),
            cover(0.0, f32::NEG_INFINITY, 50.0, 50.0),
            Shape::Arrow {
                from: pt(nan, 0.0),
                to: pt(50.0, 50.0),
                course: Course::Straight,
                colour: Swatch::Blue,
                line: Line::default(),
                head: Head::default(),
            },
            Shape::Text {
                at: pt(nan, nan),
                text: Text::new("x").unwrap(),
                colour: Swatch::Blue,
                letters: Lettering::default(),
            },
        ] {
            assert_eq!(d.with_mark(shape).unwrap_err(), DocumentError::NotFinite);
        }
        // A stroke is cleaned: the bad points go and the good ones stay.
        let (d, p) = add(
            &d,
            pen(&[
                pt(0.0, 0.0),
                pt(nan, 5.0),
                pt(40.0, 40.0),
                pt(f32::INFINITY, 1.0),
            ]),
        );
        let kept = stroke_points(&d, p);
        assert!(kept.iter().all(|q| q.is_finite()));
        assert_eq!(kept.len(), 2);
        // Moves and reads with bad numbers do nothing.
        assert_eq!(
            d.with_moved(p, nan, 0.0).unwrap_err(),
            DocumentError::NotFinite
        );
        assert_eq!(
            d.with_moved(p, 0.0, f32::INFINITY).unwrap_err(),
            DocumentError::NotFinite
        );
        let arrow = d.arrow_from_drag(
            [pt(nan, 0.0), pt(10.0, 10.0)],
            Swatch::Blue,
            &Choices::default(),
            true,
        );
        assert_eq!(d.with_mark(arrow).unwrap_err(), DocumentError::NotFinite);
        let square = Shape::Figure {
            rect: d.box_from_drag(pt(0.0, 0.0), pt(nan, 10.0), true),
            colour: Swatch::Blue,
            line: Line::default(),
            figure: Figure::Box,
            is_filled: false,
        };
        assert_eq!(d.with_mark(square).unwrap_err(), DocumentError::NotFinite);
    }

    #[test]
    fn a_stroke_with_nothing_but_bad_numbers_cannot_even_be_made() {
        assert!(Stroke::new(&[pt(f32::NAN, f32::NAN), pt(f32::NAN, 0.0)]).is_none());
    }

    #[test]
    fn marks_are_pulled_onto_the_picture_and_slips_are_refused() {
        let d = blank(100, 80);
        let (d, s) = add(&d, step(pt(-30.0, 500.0)));
        assert_eq!(extent(&d, s), PicRect::new(0.0, 80.0, 0.0, 80.0));
        let (d, f) = add(&d, frame(-10.0, -10.0, 400.0, 30.0));
        assert_eq!(extent(&d, f), PicRect::new(0.0, 0.0, 100.0, 30.0));
        let tiny = d.with_mark(cover(10.0, 10.0, 11.0, 50.0)).unwrap_err();
        assert_eq!(tiny, DocumentError::TooSmall);
        let dot = d.with_mark(Shape::Arrow {
            from: pt(5.0, 5.0),
            to: pt(5.5, 5.5),
            course: Course::Straight,
            colour: Swatch::Blue,
            line: Line::default(),
            head: Head::default(),
        });
        assert_eq!(dot.unwrap_err(), DocumentError::TooSmall);
        // A frame or a cover dragged right off the picture has nothing left.
        assert_eq!(
            d.with_mark(cover(300.0, 300.0, 400.0, 400.0)).unwrap_err(),
            DocumentError::TooSmall
        );
    }

    #[test]
    fn shift_keeps_new_arrows_and_boxes_true_even_at_the_edge() {
        let d = blank(400, 300);
        let (d, a) = add(
            &d,
            d.arrow_from_drag(
                [pt(100.0, 100.0), pt(260.0, 112.0)],
                Swatch::Orange,
                &Choices::default(),
                true,
            ),
        );
        let flat = d.mark(a).unwrap();
        assert!(matches!(flat.shape, Shape::Arrow { from, to, .. } if from.y == to.y));
        let square = d.box_from_drag(pt(300.0, 250.0), pt(399.0, 290.0), true);
        assert_eq!(square.width(), square.height());
        let free = d.box_from_drag(pt(300.0, 250.0), pt(399.0, 290.0), false);
        assert_ne!(free.width(), free.height());
    }

    #[test]
    fn the_number_of_marks_is_capped() {
        let mut d = blank(300, 200);
        for i in 0..MAX_MARKS {
            d = add(&d, step(pt(i as f32 % 300.0, 10.0))).0;
        }
        assert_eq!(d.marks().len(), MAX_MARKS);
        assert_eq!(
            d.with_mark(step(pt(5.0, 5.0))).unwrap_err(),
            DocumentError::TooManyMarks
        );
        // Deleting one makes room again.
        let first = d.marks()[0].id;
        let d = d.without_mark(first).unwrap();
        assert!(d.with_mark(step(pt(5.0, 5.0))).is_ok());
    }

    #[test]
    fn a_strokes_points_are_capped_and_a_huge_scribble_is_still_fast_and_inside_the_picture() {
        let d = blank(300, 200);
        // 50,000 raw points, many outside the picture.
        let raw: Vec<PicPoint> = (0..50_000)
            .map(|i| {
                pt(
                    (i as f32 * 0.37).sin() * 400.0,
                    (i as f32 * 0.11).cos() * 300.0,
                )
            })
            .collect();
        let (d, id) = add(
            &d,
            Shape::Pen {
                stroke: Stroke::new(&raw).unwrap(),
                colour: Swatch::Blue,
                line: Line::default(),
            },
        );
        let kept = stroke_points(&d, id);
        assert!(kept.len() >= 2 && kept.len() <= MAX_STROKE_POINTS);
        let picture = PicRect::of_size(PxSize::new(300, 200));
        assert!(kept.iter().all(|p| picture.contains(*p)));
    }

    #[test]
    fn crop_is_cut_to_the_picture_flipped_if_backwards_and_refused_when_too_small() {
        let d = blank(200, 100);
        // Negative corner: only what is on the picture stays.
        let c = d.with_crop(Some(PxRect::new(-50, -20, 120, 70))).unwrap();
        assert_eq!(c.crop(), PxRect::new(0, 0, 70, 50));
        // Bigger than the picture: that is no crop at all.
        let all = d
            .with_crop(Some(PxRect::new(-1_000, -1_000, 5_000, 5_000)))
            .unwrap();
        assert_eq!(all.crop(), PxRect::new(0, 0, 200, 100));
        assert!(all.crop.is_none());
        // Sticking out on the far side.
        let far = d.with_crop(Some(PxRect::new(150, 60, 500, 500))).unwrap();
        assert_eq!(far.crop(), PxRect::new(150, 60, 50, 40));
        // Dragged up and to the left: negative width and height.
        let back = d.with_crop(Some(PxRect::new(100, 80, -60, -50))).unwrap();
        assert_eq!(back.crop(), PxRect::new(40, 30, 60, 50));
        // Too small, or nothing left on the picture.
        for bad in [
            PxRect::new(10, 10, 15, 15),
            PxRect::new(-10, -10, 20, 20),
            PxRect::new(500, 500, 50, 50),
            PxRect::new(0, 0, 0, 0),
            PxRect::new(10, 10, 100, 0),
        ] {
            assert_eq!(
                d.with_crop(Some(bad)).unwrap_err(),
                DocumentError::CropTooSmall,
                "{bad:?}"
            );
        }
        // Extreme numbers cannot overflow.
        for wild in [
            PxRect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX),
            PxRect::new(i32::MAX, i32::MAX, i32::MAX, i32::MAX),
            PxRect::new(i32::MIN, 0, i32::MIN, i32::MIN),
            PxRect::new(0, 0, i32::MAX, i32::MAX),
        ] {
            let _ = d.with_crop(Some(wild));
        }
        assert_eq!(
            d.with_crop(Some(PxRect::new(i32::MAX, 0, i32::MAX, 50)))
                .unwrap_err(),
            DocumentError::CropTooSmall
        );
        assert_eq!(
            d.with_crop(Some(PxRect::new(0, 0, i32::MAX, i32::MAX)))
                .unwrap()
                .crop(),
            PxRect::new(0, 0, 200, 100)
        );
        // Removing the crop keeps everything again.
        assert_eq!(
            c.with_crop(None).unwrap().crop(),
            PxRect::new(0, 0, 200, 100)
        );
    }

    #[test]
    fn a_picture_smaller_than_the_minimum_crop_can_still_be_kept_whole() {
        let d = blank(10, 8);
        assert_eq!(
            d.with_crop(Some(PxRect::new(0, 0, 10, 8))).unwrap().crop(),
            PxRect::new(0, 0, 10, 8)
        );
        assert_eq!(
            d.with_crop(Some(PxRect::new(0, 0, 5, 8))).unwrap_err(),
            DocumentError::CropTooSmall
        );
    }

    #[test]
    fn places_of_the_finished_image_lead_back_to_the_picture() {
        let whole = blank(200, 100);
        let place = PxRect::new(20, 30, 40, 10);
        let there = |x: f32, y: f32| PicRect::new(x, y, x + 40.0, y + 10.0);
        assert_eq!(whole.from_output(place), Some(there(20.0, 30.0)));
        let cropped = whole.with_crop(Some(PxRect::new(10, 5, 100, 80))).unwrap();
        assert_eq!(cropped.from_output(place), Some(there(30.0, 35.0)));
        // The backdrop is 36 wide on every side.
        let on = cropped.with_background(Some(Swatch::White)).unwrap();
        let beside = PxRect::new(26, 41, 40, 10);
        let reached = PicRect::new(10.0, 10.0, 40.0, 20.0);
        assert_eq!(on.from_output(beside), Some(reached));
        assert_eq!(on.from_output(PxRect::new(0, 0, 36, 36)), None);
    }

    #[test]
    fn output_size_adds_the_backdrop_and_refuses_what_is_too_big() {
        let d = blank(200, 100);
        assert_eq!(d.output_size(), Ok(PxSize::new(200, 100)));
        let on = d.with_background(Some(Swatch::White)).unwrap();
        assert_eq!(on.output_size(), Ok(PxSize::new(272, 172)));
        let cropped = on.with_crop(Some(PxRect::new(10, 10, 100, 50))).unwrap();
        assert_eq!(cropped.output_size(), Ok(PxSize::new(172, 122)));
        let off = on.with_background(None).unwrap();
        assert_eq!(off.background(), None);
        assert_eq!(off.output_size(), Ok(PxSize::new(200, 100)));
    }

    #[test]
    fn a_backdrop_that_would_push_the_image_over_the_limit_is_refused() {
        // 10,000 x 9,999 is just under the limit; the backdrop's 72 extra pixels each way push it over.
        let size = PxSize::new(10_000, 9_999);
        assert_eq!(padded_size(size, 0), Ok(size));
        assert_eq!(padded_size(size, 36), Err(PictureError::TooLarge));
        // A strip that is long but thin, and sizes whose sum would overflow, are refused without a panic.
        assert_eq!(
            padded_size(PxSize::new(99_999_999, 1), 36),
            Err(PictureError::TooLarge)
        );
        assert_eq!(
            padded_size(PxSize::new(i32::MAX, 1), 36),
            Err(PictureError::TooLarge)
        );
        assert_eq!(
            padded_size(PxSize::new(i32::MAX, i32::MAX), 0),
            Err(PictureError::TooLarge)
        );
    }

    #[test]
    fn covers_hide_pixels_whatever_the_crop_or_backdrop() {
        // What must not be seen has a colour of its own. Rounds outward: 10..31 by 5..21.
        let (open, secret) = (0xFF11_2233, 0xFFEE_0011);
        let is_secret = |x: i32, y: i32| (10..31).contains(&x) && (5..21).contains(&y);
        let pixels = (0..60 * 40).map(|i| {
            if is_secret(i % 60, i / 60) {
                secret
            } else {
                open
            }
        });
        let picture = Picture::new(PxSize::new(60, 40), pixels.collect()).unwrap();
        let (d, _) = add(&Document::new(picture), cover(10.5, 5.5, 30.2, 20.9));
        let (d, _) = add(&d, step(pt(50.0, 30.0)));
        let plain = kept(&d);
        assert!(plain.argb().iter().all(|p| *p == open));
        // A crop that cuts through the cover, and a backdrop, change nothing about what is hidden.
        let styled = d
            .with_crop(Some(PxRect::new(20, 10, 30, 25)))
            .unwrap()
            .with_background(Some(Swatch::Yellow))
            .unwrap();
        let after = kept(&styled);
        assert_eq!(after.size(), PxSize::new(30, 25));
        assert!(after.argb().iter().all(|p| *p == open));
        // The original is untouched.
        let at = crate::geometry::PxPoint::new(15, 10);
        assert_eq!(d.picture().pixel(at), Some(secret));
    }

    #[test]
    fn debug_output_shows_no_words_and_no_pixels() {
        let d = blank(50, 50);
        let (d, _) = add(
            &d,
            Shape::Text {
                at: pt(5.0, 20.0),
                text: Text::new("account 12345").unwrap(),
                colour: Swatch::Blue,
                letters: Lettering::default(),
            },
        );
        let shown = format!("{d:?}");
        assert!(!shown.contains("12345") && !shown.contains("account"));
    }
}

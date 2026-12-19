//! The "joined" picture: every picture of a set below each other on a white ground, for programs
//! that take one picture at a time. This only decides where things go and moves pixels.
//!
//! The design, in units of one 96th of an inch: 18 units of white all round, 18 between pictures,
//! pictures aligned left, a one-pixel line around each. With step numbers on, a round badge of
//! 34 units sits to the left of each picture with 14 units between. Drawing the badge itself is
//! left to whoever can draw text; it comes in as a picture of the size asked for.

use crate::{
    geometry::{PxRect, PxSize},
    picture::{Picture, PictureError, checked_area},
    picture_set::MAX_PICTURES,
};

/// What shows through wherever no picture covers.
pub const GROUND: u32 = 0xFFFF_FFFF;
/// The line around each picture.
pub const LINE: u32 = 0xFFE6_DFDA;

const PADDING_UNITS: u64 = 18;
const GAP_UNITS: u64 = 18;
const BADGE_UNITS: u64 = 34;
const BADGE_GAP_UNITS: u64 = 14;
const UNITS_PER_INCH: u64 = 96;
/// Windows goes up to 500 percent, which is 480. Anything far beyond is a mistake, not a screen.
const MAX_DPI: u32 = 2_400;
/// The line stays one pixel wide however sharp the screen is.
const LINE_WIDTH: i32 = 1;

/// All distances of the design, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    padding: i32,
    gap: i32,
    /// The side of the badge and the space after it, or `None` when there are no numbers.
    badge: Option<(i32, i32)>,
}

impl Metrics {
    /// The design at `dpi` pixels to the inch.
    pub fn new(dpi: u32, numbered: bool) -> Result<Self, StackError> {
        if dpi == 0 || dpi > MAX_DPI {
            return Err(StackError::BadMeasure);
        }
        let pixels = |units: u64| {
            // Rounded to the nearest pixel.
            let scaled = units
                .checked_mul(u64::from(dpi))
                .and_then(|v| v.checked_add(UNITS_PER_INCH / 2))
                .ok_or(StackError::TooLarge)?
                / UNITS_PER_INCH;
            i32::try_from(scaled).map_err(|_| StackError::TooLarge)
        };
        let badge = if numbered {
            Some((pixels(BADGE_UNITS)?, pixels(BADGE_GAP_UNITS)?))
        } else {
            None
        };
        Ok(Self {
            padding: pixels(PADDING_UNITS)?,
            gap: pixels(GAP_UNITS)?,
            badge,
        })
    }

    /// The side of the square badge in pixels, or `None` when numbers are off.
    pub fn badge_side(&self) -> Option<i32> {
        self.badge.map(|(side, _)| side)
    }
}

/// Where one picture goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The picture's own pixels, inside its line.
    pub picture: PxRect,
    /// The picture and the line around it.
    pub frame: PxRect,
    /// Where the step badge goes, when numbers are on. Its top is level with the frame's top.
    pub badge: Option<PxRect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    size: PxSize,
    places: Vec<Place>,
}

impl Layout {
    pub fn size(&self) -> PxSize {
        self.size
    }

    /// One place per picture, in the order the sizes were given.
    pub fn places(&self) -> &[Place] {
        &self.places
    }

    /// A white sheet of the right size to draw on. Fails instead of crashing when the memory for
    /// it cannot be had.
    pub fn canvas(&self) -> Result<Canvas, StackError> {
        let area = checked_area(self.size).map_err(into_stack_error)?;
        let width = usize::try_from(self.size.w).map_err(|_| StackError::TooLarge)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(area)
            .map_err(|_| StackError::TooLarge)?;
        pixels.resize(area, GROUND);
        Ok(Canvas {
            size: self.size,
            width,
            pixels,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StackError {
    #[error("there is nothing to stack")]
    Nothing,
    #[error("a stack holds at most {MAX_PICTURES} pictures")]
    TooMany,
    #[error("a size or a resolution is not usable")]
    BadMeasure,
    #[error("the joined picture would be too large")]
    TooLarge,
    #[error("a picture is not the one the layout was planned for")]
    Mismatch,
}

/// Works out the size of the joined picture and the place of each part.
pub fn plan(sizes: &[PxSize], metrics: Metrics) -> Result<Layout, StackError> {
    if sizes.is_empty() {
        return Err(StackError::Nothing);
    }
    if sizes.len() > MAX_PICTURES {
        return Err(StackError::TooMany);
    }
    let badge_side = metrics.badge_side();
    let frame_x = match metrics.badge {
        Some((side, after)) => add(add(metrics.padding, side)?, after)?,
        None => metrics.padding,
    };
    let mut places = Vec::with_capacity(sizes.len());
    let (mut widest, mut y) = (0, metrics.padding);
    for (i, size) in sizes.iter().enumerate() {
        if i > 0 {
            y = add(y, metrics.gap)?;
        }
        let (place, row) = place_at(*size, frame_x, y, metrics.padding, badge_side)?;
        widest = widest.max(place.frame.w);
        y = add(y, row)?;
        places.push(place);
    }
    let size = PxSize::new(
        add(add(frame_x, widest)?, metrics.padding)?,
        add(y, metrics.padding)?,
    );
    checked_area(size).map_err(into_stack_error)?;
    Ok(Layout { size, places })
}

/// One picture with its line, set down with its top at `y`. Gives back its place and how many
/// rows it takes, which is more than its own height when a badge is taller.
fn place_at(
    size: PxSize,
    frame_x: i32,
    y: i32,
    badge_x: i32,
    badge_side: Option<i32>,
) -> Result<(Place, i32), StackError> {
    if size.w <= 0 || size.h <= 0 {
        return Err(StackError::BadMeasure);
    }
    let around = LINE_WIDTH.checked_mul(2).ok_or(StackError::TooLarge)?;
    let frame = PxRect::new(frame_x, y, add(size.w, around)?, add(size.h, around)?);
    let picture = PxRect::new(
        add(frame_x, LINE_WIDTH)?,
        add(y, LINE_WIDTH)?,
        size.w,
        size.h,
    );
    let badge = badge_side.map(|side| PxRect::new(badge_x, y, side, side));
    let row = frame.h.max(badge_side.unwrap_or(0));
    Ok((
        Place {
            picture,
            frame,
            badge,
        },
        row,
    ))
}

/// The joined picture while it is being drawn. Pictures go in one at a time, so only one of them
/// has to be in memory next to it.
pub struct Canvas {
    size: PxSize,
    width: usize,
    pixels: Vec<u32>,
}

impl Canvas {
    /// Draws a picture and the line around it. The picture must be the size the layout planned.
    pub fn put(&mut self, place: &Place, picture: &Picture) -> Result<(), StackError> {
        if picture.size() != place.picture.size() {
            return Err(StackError::Mismatch);
        }
        self.outline(place.frame)?;
        self.blend(place.picture, picture)
    }

    /// Draws a step badge. See-through parts show what is below, which is the white ground.
    pub fn put_badge(&mut self, place: &Place, badge: &Picture) -> Result<(), StackError> {
        let at = place.badge.ok_or(StackError::Mismatch)?;
        if badge.size() != at.size() {
            return Err(StackError::Mismatch);
        }
        self.blend(at, badge)
    }

    pub fn finish(self) -> Result<Picture, StackError> {
        Picture::new(self.size, self.pixels).map_err(into_stack_error)
    }

    /// The four edges of `frame`, one pixel thick, drawn inside it.
    fn outline(&mut self, frame: PxRect) -> Result<(), StackError> {
        let (Some(last_row), Some(last_column), Some(inner_height)) = (
            frame.h.checked_sub(1),
            frame.w.checked_sub(1),
            frame.h.checked_sub(2),
        ) else {
            return Err(StackError::Mismatch);
        };
        let below_top = add(frame.y, 1)?;
        let edges = [
            PxRect::new(frame.x, frame.y, frame.w, 1),
            PxRect::new(frame.x, add(frame.y, last_row)?, frame.w, 1),
            PxRect::new(frame.x, below_top, 1, inner_height),
            PxRect::new(add(frame.x, last_column)?, below_top, 1, inner_height),
        ];
        for edge in edges {
            for row in 0..edge.h {
                self.row_mut(edge.x, add(edge.y, row)?, edge.w)?.fill(LINE);
            }
        }
        Ok(())
    }

    /// Lays `picture` over `at`, row by row, with see-through parts showing what was there.
    fn blend(&mut self, at: PxRect, picture: &Picture) -> Result<(), StackError> {
        for row in 0..at.h {
            let source = picture.row(row);
            let target = self.row_mut(at.x, add(at.y, row)?, at.w)?;
            if source.len() != target.len() {
                return Err(StackError::Mismatch);
            }
            for (below, above) in target.iter_mut().zip(source) {
                *below = over(*below, *above);
            }
        }
        Ok(())
    }

    /// `w` pixels of one row, or `Mismatch` when they are not all inside the canvas.
    fn row_mut(&mut self, x: i32, y: i32, w: i32) -> Result<&mut [u32], StackError> {
        let (x, y, w) = (to_index(x)?, to_index(y)?, to_index(w)?);
        let start = y
            .checked_mul(self.width)
            .and_then(|v| v.checked_add(x))
            .ok_or(StackError::Mismatch)?;
        let end = start.checked_add(w).ok_or(StackError::Mismatch)?;
        // A row never runs past the right edge into the next one.
        if x.checked_add(w).is_none_or(|right| right > self.width) {
            return Err(StackError::Mismatch);
        }
        self.pixels.get_mut(start..end).ok_or(StackError::Mismatch)
    }
}

/// `above` laid over the opaque pixel `below`. The result is always opaque.
fn over(below: u32, above: u32) -> u32 {
    let [ab, ag, ar, alpha] = above.to_le_bytes();
    if alpha == 0xFF {
        return above;
    }
    let [bb, bg, br, _] = below.to_le_bytes();
    let alpha = u32::from(alpha);
    let mix = |top: u8, under: u8| {
        let value = (u32::from(top) * alpha + u32::from(under) * (255 - alpha) + 127) / 255;
        // At most 255 by construction; the fallback is never used.
        u8::try_from(value).unwrap_or(u8::MAX)
    };
    u32::from_le_bytes([mix(ab, bb), mix(ag, bg), mix(ar, br), 0xFF])
}

fn to_index(n: i32) -> Result<usize, StackError> {
    usize::try_from(n).map_err(|_| StackError::Mismatch)
}

fn add(a: i32, b: i32) -> Result<i32, StackError> {
    a.checked_add(b).ok_or(StackError::TooLarge)
}

fn into_stack_error(e: PictureError) -> StackError {
    match e {
        PictureError::TooLarge => StackError::TooLarge,
        PictureError::Empty | PictureError::WrongLength => StackError::BadMeasure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: i32, h: i32) -> PxSize {
        PxSize::new(w, h)
    }

    fn flat(w: i32, h: i32, colour: u32) -> Picture {
        Picture::new(size(w, h), vec![colour; (w * h) as usize]).unwrap()
    }

    fn at(dpi: u32, numbered: bool) -> Metrics {
        Metrics::new(dpi, numbered).unwrap()
    }

    /// A design with tiny distances, so a whole picture fits in a test: 1 pixel of white round
    /// the edge, 1 between pictures, a badge of 2 with 1 after it.
    fn tiny(numbered: bool) -> Metrics {
        Metrics {
            padding: 1,
            gap: 1,
            badge: numbered.then_some((2, 1)),
        }
    }

    #[test]
    fn the_design_is_18_18_34_14_units_of_a_96th_of_an_inch() {
        let plain = at(96, false);
        assert_eq!((plain.padding, plain.gap, plain.badge), (18, 18, None));
        assert_eq!(at(96, true).badge, Some((34, 14)));
        assert_eq!(at(96, true).badge_side(), Some(34));
        assert_eq!(plain.badge_side(), None);
        // 150 percent: every unit is one and a half pixels.
        let big = at(144, true);
        assert_eq!((big.padding, big.gap, big.badge), (27, 27, Some((51, 21))));
        assert_eq!(at(192, true).badge, Some((68, 28)));
    }

    #[test]
    fn units_are_rounded_to_the_nearest_pixel() {
        // 18 * 100 / 96 = 18.75, 34 * 100 / 96 = 35.4, 14 * 100 / 96 = 14.6
        let m = at(100, true);
        assert_eq!((m.padding, m.badge), (19, Some((35, 15))));
    }

    #[test]
    fn a_resolution_that_is_missing_or_absurd_is_refused() {
        assert_eq!(Metrics::new(0, true), Err(StackError::BadMeasure));
        assert_eq!(Metrics::new(MAX_DPI + 1, true), Err(StackError::BadMeasure));
        assert!(Metrics::new(MAX_DPI, true).is_ok());
    }

    #[test]
    fn without_numbers_pictures_sit_left_with_padding_and_gap_in_order() {
        let layout = plan(&[size(2, 1), size(5, 2), size(3, 1)], at(96, false)).unwrap();
        // Frames are the pictures plus a pixel all round: 4x3, 7x4 and 5x3.
        assert_eq!(
            layout.size(),
            size(18 + 7 + 18, 18 + 3 + 18 + 4 + 18 + 3 + 18)
        );
        let frames: Vec<_> = layout.places().iter().map(|p| p.frame).collect();
        assert_eq!(
            frames,
            [
                PxRect::new(18, 18, 4, 3),
                PxRect::new(18, 39, 7, 4),
                PxRect::new(18, 61, 5, 3)
            ]
        );
        let pictures: Vec<_> = layout.places().iter().map(|p| p.picture).collect();
        assert_eq!(pictures[1], PxRect::new(19, 40, 5, 2));
        assert!(layout.places().iter().all(|p| p.badge.is_none()));
    }

    #[test]
    fn with_numbers_a_badge_column_of_34_and_14_opens_to_the_left() {
        let layout = plan(&[size(100, 60), size(80, 20)], at(96, true)).unwrap();
        let [first, second] = [layout.places()[0], layout.places()[1]];
        assert_eq!(first.badge, Some(PxRect::new(18, 18, 34, 34)));
        assert_eq!(first.frame, PxRect::new(18 + 34 + 14, 18, 102, 62));
        assert_eq!(first.picture, PxRect::new(67, 19, 100, 60));
        // A picture lower than the badge still gets the badge's height, so rows never overlap.
        assert_eq!(second.frame.y, 18 + 62 + 18);
        assert_eq!(second.badge, Some(PxRect::new(18, 98, 34, 34)));
        assert_eq!(layout.size(), size(18 + 34 + 14 + 102 + 18, 98 + 34 + 18));
    }

    #[test]
    fn a_short_picture_takes_the_height_of_its_badge_and_a_tall_one_its_own() {
        let layout = plan(&[size(10, 5), size(10, 50)], at(96, true)).unwrap();
        // The first row is 34 high (the badge), the second 52 (picture and line).
        assert_eq!(layout.places()[1].frame.y, 18 + 34 + 18);
        assert_eq!(layout.size().h, 18 + 34 + 18 + 52 + 18);
    }

    #[test]
    fn a_tiny_stack_with_numbers_is_pixel_exact() {
        let (w, l, a, b, k) = (GROUND, LINE, 0xFF10_0000, 0xFF00_2000, 0xFFFF_6413);
        let layout = plan(&[size(2, 1), size(1, 1)], tiny(true)).unwrap();
        // 1 + 2 + 1 + 4 + 1 across; 1 + 3 + 1 + 3 + 1 down (the badge is 2 high, a frame 3).
        assert_eq!(layout.size(), size(9, 9));
        let mut canvas = layout.canvas().unwrap();
        canvas
            .put(
                &layout.places()[0],
                &Picture::new(size(2, 1), vec![a, a + 1]).unwrap(),
            )
            .unwrap();
        canvas
            .put(
                &layout.places()[1],
                &Picture::new(size(1, 1), vec![b]).unwrap(),
            )
            .unwrap();
        canvas
            .put_badge(&layout.places()[0], &flat(2, 2, k))
            .unwrap();
        let joined = canvas.finish().unwrap();
        #[rustfmt::skip]
        let expected = [
            w, w, w, w, w, w, w, w, w,
            w, k, k, w, l, l, l, l, w,
            w, k, k, w, l, a, a + 1, l, w,
            w, w, w, w, l, l, l, l, w,
            w, w, w, w, w, w, w, w, w,
            w, w, w, w, l, l, l, w, w,
            w, w, w, w, l, b, l, w, w,
            w, w, w, w, l, l, l, w, w,
            w, w, w, w, w, w, w, w, w,
        ];
        assert_eq!(joined.argb(), expected);
    }

    #[test]
    fn a_tiny_stack_without_numbers_has_no_badge_column() {
        let (w, l, a) = (GROUND, LINE, 0xFF10_0000);
        let layout = plan(&[size(1, 1)], tiny(false)).unwrap();
        assert_eq!(layout.size(), size(5, 5));
        let mut canvas = layout.canvas().unwrap();
        canvas.put(&layout.places()[0], &flat(1, 1, a)).unwrap();
        assert_eq!(
            canvas.finish().unwrap().argb(),
            [
                w, w, w, w, w, //
                w, l, l, l, w, //
                w, l, a, l, w, //
                w, l, l, l, w, //
                w, w, w, w, w,
            ]
        );
    }

    #[test]
    fn see_through_pixels_show_the_white_ground_and_the_result_is_opaque() {
        let layout = plan(&[size(2, 1)], tiny(true)).unwrap();
        let mut canvas = layout.canvas().unwrap();
        let place = layout.places()[0];
        // Fully see-through white, half see-through black, solid.
        canvas
            .put(
                &place,
                &Picture::new(size(2, 1), vec![0x0012_3456, 0x8000_0000]).unwrap(),
            )
            .unwrap();
        let badge = Picture::new(
            size(2, 2),
            vec![0x0000_0000, 0xFFAA_BBCC, 0x80FF_0000, 0x0100_0000],
        )
        .unwrap();
        canvas.put_badge(&place, &badge).unwrap();
        let joined = canvas.finish().unwrap();
        let pixel = |x, y| joined.pixel(crate::geometry::PxPoint::new(x, y)).unwrap();
        assert_eq!((pixel(5, 2), pixel(6, 2)), (GROUND, 0xFF7F_7F7F));
        assert_eq!(pixel(1, 1), GROUND);
        assert_eq!(pixel(2, 1), 0xFFAA_BBCC);
        assert_eq!(pixel(1, 2), 0xFFFF_7F7F);
        assert_eq!(pixel(2, 2), 0xFFFE_FEFE);
        assert!(joined.argb().iter().all(|p| p >> 24 == 0xFF));
    }

    #[test]
    fn a_picture_or_badge_of_the_wrong_size_is_refused_and_nothing_is_drawn() {
        let layout = plan(&[size(2, 2)], tiny(true)).unwrap();
        let mut canvas = layout.canvas().unwrap();
        let place = layout.places()[0];
        assert_eq!(
            canvas.put(&place, &flat(2, 1, 1)),
            Err(StackError::Mismatch)
        );
        assert_eq!(
            canvas.put_badge(&place, &flat(3, 3, 1)),
            Err(StackError::Mismatch)
        );
        let plain = plan(&[size(2, 2)], tiny(false)).unwrap();
        assert_eq!(
            canvas.put_badge(&plain.places()[0], &flat(2, 2, 1)),
            Err(StackError::Mismatch)
        );
        assert!(canvas.finish().unwrap().argb().iter().all(|p| *p == GROUND));
    }

    #[test]
    fn a_place_outside_the_canvas_is_refused_instead_of_written() {
        let small = plan(&[size(1, 1)], tiny(false)).unwrap();
        let big = plan(&[size(1, 1), size(1, 1), size(4, 4)], tiny(false)).unwrap();
        let mut canvas = small.canvas().unwrap();
        assert_eq!(
            canvas.put(&big.places()[2], &flat(4, 4, 1)),
            Err(StackError::Mismatch)
        );
        // One that starts inside but runs past the right edge must not wrap to the next row.
        let wide = plan(&[size(3, 1)], tiny(false)).unwrap();
        assert_eq!(
            canvas.put(&wide.places()[0], &flat(3, 1, 1)),
            Err(StackError::Mismatch)
        );
    }

    #[test]
    fn sizes_that_overflow_or_pass_the_pixel_limit_are_refused() {
        let plain = at(96, false);
        // The heights add up past what an i32 can hold.
        assert_eq!(
            plan(&[size(1, i32::MAX), size(1, 1)], plain).unwrap_err(),
            StackError::TooLarge
        );
        // A picture and its line already do not fit.
        assert_eq!(
            plan(&[size(1, i32::MAX - 1)], plain).unwrap_err(),
            StackError::TooLarge
        );
        // Every number fits, but the picture would not fit in memory.
        assert_eq!(
            plan(&[size(i32::MAX - 100, i32::MAX - 100)], plain).unwrap_err(),
            StackError::TooLarge
        );
        assert_eq!(
            plan(&[size(10_000, 6_000), size(10_000, 5_000)], plain).unwrap_err(),
            StackError::TooLarge
        );
    }

    #[test]
    fn nonsense_input_is_refused_not_guessed_at() {
        let plain = at(96, false);
        assert_eq!(plan(&[], plain).unwrap_err(), StackError::Nothing);
        assert_eq!(
            plan(&[size(0, 5)], plain).unwrap_err(),
            StackError::BadMeasure
        );
        assert_eq!(
            plan(&[size(5, -1)], plain).unwrap_err(),
            StackError::BadMeasure
        );
        let many = vec![size(1, 1); MAX_PICTURES + 1];
        assert_eq!(plan(&many, plain).unwrap_err(), StackError::TooMany);
        assert_eq!(
            plan(&[size(1, 1); MAX_PICTURES], plain).map(|l| l.places().len()),
            Ok(MAX_PICTURES)
        );
    }
}

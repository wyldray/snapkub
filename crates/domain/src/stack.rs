//! The "joined" picture: every picture of a set stacked top to bottom on a white ground, for
//! programs that take one picture at a time. This only decides where things go and moves pixels.
//! Drawing the step numbers is left to whoever can draw text, into the label rectangles.

use crate::{
    geometry::{PxRect, PxSize},
    picture::{Picture, PictureError, checked_area},
    picture_set::MAX_PICTURES,
};

/// What shows through wherever no picture covers.
pub const GROUND: u32 = 0xFFFF_FFFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackItem {
    pub size: PxSize,
    /// Room for a step number above the picture. `None` leaves no room.
    pub label_height: Option<i32>,
}

/// Where one picture goes, and the strip above it that is kept for its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub picture: PxRect,
    /// As wide as the whole stack so a label has all the room it could want.
    pub label: Option<PxRect>,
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

    /// One place per picture, in the order the pictures were given.
    pub fn places(&self) -> &[Place] {
        &self.places
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StackError {
    #[error("there is nothing to stack")]
    Nothing,
    #[error("a stack holds at most {MAX_PICTURES} pictures")]
    TooMany,
    #[error("a size, a gap or a label height is not usable")]
    BadMeasure,
    #[error("the joined picture would be too large")]
    TooLarge,
    #[error("the pictures are not the ones the layout was planned for")]
    Mismatch,
}

/// Works out the size of the joined picture and the place of each part. `gap` is the space
/// left between one picture (or label) and the one before.
pub fn plan(items: &[StackItem], gap: i32) -> Result<Layout, StackError> {
    if items.is_empty() {
        return Err(StackError::Nothing);
    }
    if items.len() > MAX_PICTURES {
        return Err(StackError::TooMany);
    }
    if gap < 0 {
        return Err(StackError::BadMeasure);
    }
    let mut places = Vec::with_capacity(items.len());
    let (mut width, mut y) = (0, 0);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            y = add(y, gap)?;
        }
        let (place, bottom) = place_at(item, y)?;
        places.push(place);
        width = width.max(item.size.w);
        y = bottom;
    }
    let size = PxSize::new(width, y);
    checked_area(size).map_err(into_stack_error)?;
    widen_labels(&mut places, width);
    Ok(Layout { size, places })
}

/// Joins the pictures into one. They must be the ones the layout was planned for, in order.
pub fn compose(layout: &Layout, pictures: &[Picture]) -> Result<Picture, StackError> {
    if pictures.len() != layout.places.len() {
        return Err(StackError::Mismatch);
    }
    let area = checked_area(layout.size).map_err(into_stack_error)?;
    let width = usize::try_from(layout.size.w).map_err(|_| StackError::Mismatch)?;
    let mut out = vec![GROUND; area];
    for (place, picture) in layout.places.iter().zip(pictures) {
        copy_rows(&mut out, width, place.picture, picture).ok_or(StackError::Mismatch)?;
    }
    Picture::new(layout.size, out).map_err(into_stack_error)
}

/// Sets one item down with its top (or its label's top) at `y`. Gives back the place and the
/// first free row under it.
fn place_at(item: &StackItem, y: i32) -> Result<(Place, i32), StackError> {
    if item.size.w <= 0 || item.size.h <= 0 {
        return Err(StackError::BadMeasure);
    }
    let (label, top) = match item.label_height {
        None => (None, y),
        Some(height) if height > 0 => (Some(PxRect::new(0, y, 0, height)), add(y, height)?),
        Some(_) => return Err(StackError::BadMeasure),
    };
    let picture = PxRect::new(0, top, item.size.w, item.size.h);
    Ok((Place { picture, label }, add(top, item.size.h)?))
}

fn widen_labels(places: &mut [Place], width: i32) {
    for label in places.iter_mut().filter_map(|place| place.label.as_mut()) {
        label.w = width;
    }
}

/// Copies a picture row by row into the joined one. `None` means the picture does not fit where
/// the layout says, which a layout made by `plan` never does.
fn copy_rows(out: &mut [u32], width: usize, at: PxRect, picture: &Picture) -> Option<()> {
    if picture.size() != at.size() {
        return None;
    }
    let (x, w) = (usize::try_from(at.x).ok()?, usize::try_from(at.w).ok()?);
    for row in 0..at.h {
        let y = usize::try_from(at.y.checked_add(row)?).ok()?;
        let start = y.checked_mul(width)?.checked_add(x)?;
        let target = out.get_mut(start..start.checked_add(w)?)?;
        let source = picture.row(row);
        if source.len() != w {
            return None;
        }
        target.copy_from_slice(source);
    }
    Some(())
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

    fn item(w: i32, h: i32, label_height: Option<i32>) -> StackItem {
        StackItem {
            size: PxSize::new(w, h),
            label_height,
        }
    }

    fn flat(w: i32, h: i32, colour: u32) -> Picture {
        Picture::new(PxSize::new(w, h), vec![colour; (w * h) as usize]).unwrap()
    }

    #[test]
    fn pictures_are_left_aligned_in_order_with_the_gap_between() {
        let layout = plan(&[item(2, 1, None), item(5, 2, None), item(3, 1, None)], 4).unwrap();
        assert_eq!(layout.size(), PxSize::new(5, 12));
        let tops: Vec<_> = layout.places().iter().map(|p| p.picture).collect();
        assert_eq!(
            tops,
            [
                PxRect::new(0, 0, 2, 1),
                PxRect::new(0, 5, 5, 2),
                PxRect::new(0, 11, 3, 1)
            ]
        );
    }

    #[test]
    fn a_label_strip_sits_above_its_picture_and_spans_the_stack() {
        let layout = plan(&[item(2, 1, Some(3)), item(6, 1, None)], 2).unwrap();
        assert_eq!(layout.size(), PxSize::new(6, 7));
        let first = layout.places()[0];
        assert_eq!(first.label, Some(PxRect::new(0, 0, 6, 3)));
        assert_eq!(first.picture, PxRect::new(0, 3, 2, 1));
        assert_eq!(layout.places()[1].label, None);
        assert_eq!(layout.places()[1].picture, PxRect::new(0, 6, 6, 1));
    }

    #[test]
    fn a_tiny_stack_is_pixel_exact_with_white_everywhere_else() {
        let (w, a, b) = (GROUND, 0xFF10_0000, 0xFF00_2000);
        let items = [item(2, 1, Some(1)), item(1, 2, None)];
        let layout = plan(&items, 1).unwrap();
        let joined = compose(
            &layout,
            &[
                Picture::new(PxSize::new(2, 1), vec![a, a + 1]).unwrap(),
                Picture::new(PxSize::new(1, 2), vec![b, b + 1]).unwrap(),
            ],
        )
        .unwrap();
        assert_eq!(joined.size(), PxSize::new(2, 5));
        assert_eq!(joined.argb(), [w, w, a, a + 1, w, w, b, w, b + 1, w]);
    }

    #[test]
    fn a_wrong_set_of_pictures_is_refused() {
        let layout = plan(&[item(2, 2, None), item(1, 1, None)], 0).unwrap();
        assert_eq!(
            compose(&layout, &[flat(2, 2, 1)]).unwrap_err(),
            StackError::Mismatch
        );
        assert_eq!(
            compose(&layout, &[flat(2, 2, 1), flat(2, 1, 1)]).unwrap_err(),
            StackError::Mismatch
        );
    }

    #[test]
    fn sizes_that_overflow_or_pass_the_pixel_limit_are_refused() {
        // The heights add up past what an i32 can hold.
        assert_eq!(
            plan(&[item(1, i32::MAX, None), item(1, 1, None)], 0).unwrap_err(),
            StackError::TooLarge
        );
        // The gap alone does it.
        assert_eq!(
            plan(&[item(1, 1, None), item(1, 1, None)], i32::MAX).unwrap_err(),
            StackError::TooLarge
        );
        // A label height does it.
        assert_eq!(
            plan(&[item(1, i32::MAX - 1, Some(2))], 0).unwrap_err(),
            StackError::TooLarge
        );
        // Every number fits, but the picture would not fit in memory.
        assert_eq!(
            plan(&[item(i32::MAX, i32::MAX, None)], 0).unwrap_err(),
            StackError::TooLarge
        );
        assert_eq!(
            plan(&[item(10_000, 6_000, None), item(10_000, 5_000, None)], 0).unwrap_err(),
            StackError::TooLarge
        );
    }

    #[test]
    fn nonsense_input_is_refused_not_guessed_at() {
        assert_eq!(plan(&[], 0).unwrap_err(), StackError::Nothing);
        assert_eq!(
            plan(&[item(0, 5, None)], 0).unwrap_err(),
            StackError::BadMeasure
        );
        assert_eq!(
            plan(&[item(5, -1, None)], 0).unwrap_err(),
            StackError::BadMeasure
        );
        assert_eq!(
            plan(&[item(5, 5, Some(0))], 0).unwrap_err(),
            StackError::BadMeasure
        );
        assert_eq!(
            plan(&[item(5, 5, None)], -1).unwrap_err(),
            StackError::BadMeasure
        );
        let many = vec![item(1, 1, None); MAX_PICTURES + 1];
        assert_eq!(plan(&many, 0).unwrap_err(), StackError::TooMany);
    }
}

//! The reader itself: finds the lines, reads them, and lays them out.
//!
//! Only one model is in memory at a time. The detector is gone before the first reader is
//! loaded, and the first reader is gone before the second one is.

use application::ports::{PortError, TextLine, TextReader};
use domain::{geometry::PxRect, picture::Picture};

use crate::{
    crop::cut_line,
    detect::detect,
    dictionary::Dictionary,
    error::OcrError,
    layout::{self, Entry},
    limits::MAX_TEXT_CHARACTERS,
    raster::Raster,
    recognise::{Reader, Reading},
    shape::{Bounds, Quad},
    text::{clean, mixed},
    tuning::Tuning,
};

/// Reads Thai and English text with the OpenThai models.
#[derive(Clone, Debug, Default)]
pub struct OpenThaiReader {
    tuning: Tuning,
}

impl OpenThaiReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// For experiments. Numbers that would break the reader are put back in range.
    pub fn with_tuning(tuning: Tuning) -> Self {
        Self {
            tuning: tuning.sanitised(),
        }
    }

    pub fn tuning(&self) -> &Tuning {
        &self.tuning
    }
}

impl TextReader for OpenThaiReader {
    fn read(&self, picture: &Picture) -> Result<Vec<TextLine>, PortError> {
        let raster = Raster::new(picture).ok_or(PortError::BadPicture)?;
        Ok(self.lines(&raster)?)
    }
}

impl OpenThaiReader {
    fn lines(&self, raster: &Raster) -> Result<Vec<TextLine>, OcrError> {
        let tuning = &self.tuning;
        let quads = detect(raster, tuning)?;
        if quads.is_empty() {
            return Ok(Vec::new());
        }
        let dictionary = Dictionary::new();
        let readings = read_all(raster, &quads, &dictionary, tuning)?;
        let typical = layout::typical_height(&quads);
        let entries: Vec<Entry> = quads
            .iter()
            .zip(readings)
            .filter_map(|(quad, reading)| {
                let reading = reading?;
                Some(Entry {
                    quad: *quad,
                    text: clean(&reading.text),
                    confidence: reading.confidence,
                })
            })
            .collect();
        let kept = layout::keep(entries, typical, tuning.drop_below);
        let mut lines = Vec::new();
        let mut budget = MAX_TEXT_CHARACTERS;
        for row in layout::rows(&kept, typical) {
            let length = row.text.chars().count();
            if length > budget {
                break;
            }
            budget -= length;
            lines.push(TextLine {
                place: pixel_rect(&row.bounds, raster),
                text: row.text,
            });
        }
        Ok(lines)
    }
}

/// The row's box as whole pixels, inside the picture.
fn pixel_rect(bounds: &Bounds, raster: &Raster) -> PxRect {
    let limit = |size: usize| i32::try_from(size).unwrap_or(i32::MAX).saturating_sub(1);
    let (last_x, last_y) = (limit(raster.width()), limit(raster.height()));
    let left = (bounds.left.floor() as i32).clamp(0, last_x);
    let top = (bounds.top.floor() as i32).clamp(0, last_y);
    let right = (bounds.right.ceil() as i32).clamp(left, last_x);
    let bottom = (bounds.bottom.ceil() as i32).clamp(top, last_y);
    PxRect::new(left, top, right - left + 1, bottom - top + 1)
}

/// Reads every box. A box that cannot be cut or read gets no reading, and the others go on.
fn read_all(
    raster: &Raster,
    quads: &[Quad],
    dictionary: &Dictionary,
    tuning: &Tuning,
) -> Result<Vec<Option<Reading>>, OcrError> {
    let mut readings = read_with(&Reader::first()?, raster, quads, dictionary, tuning, None);
    if tuning.second_reader {
        // Lines where Latin letters sit inside Thai words are what a loopless font does to the
        // first reader. The second reader knows those fonts better. Its answer is only kept when
        // it has fewer such letters.
        let suspects: Vec<usize> = readings
            .iter()
            .enumerate()
            .filter(|(_, reading)| reading.as_ref().is_some_and(|r| mixed(&r.text) >= 1))
            .map(|(index, _)| index)
            .collect();
        if !suspects.is_empty() {
            let second = Reader::second()?;
            let again = read_with(&second, raster, quads, dictionary, tuning, Some(&suspects));
            for (index, answer) in suspects.iter().zip(again) {
                let better = match (&answer, readings.get(*index)) {
                    (Some(new), Some(Some(old))) => mixed(&new.text) < mixed(&old.text),
                    _ => false,
                };
                if let (true, Some(slot)) = (better, readings.get_mut(*index)) {
                    *slot = answer;
                }
            }
        }
    }
    Ok(readings)
}

/// Reads the boxes in `only`, or all of them, one at a time so that no more than one line is
/// ever held in memory. The answers come in the order of the boxes asked for.
fn read_with(
    reader: &Reader,
    raster: &Raster,
    quads: &[Quad],
    dictionary: &Dictionary,
    tuning: &Tuning,
    only: Option<&[usize]>,
) -> Vec<Option<Reading>> {
    let read_one = |quad: &Quad| {
        let line = cut_line(raster, quad, tuning.crop_enlarge)?;
        reader.read(&line, dictionary).ok()
    };
    match only {
        Some(indices) => indices
            .iter()
            .map(|index| quads.get(*index).and_then(read_one))
            .collect(),
        None => quads.iter().map(read_one).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::geometry::PxSize;

    #[test]
    fn a_row_box_is_whole_pixels_inside_the_picture() {
        let picture =
            Picture::new(PxSize::new(100, 50), vec![0xFFFF_FFFF; 5000]).expect("a picture");
        let raster = Raster::new(&picture).expect("a raster");
        let inside = Bounds {
            left: 10.2,
            top: 5.7,
            right: 40.1,
            bottom: 20.0,
        };
        assert_eq!(pixel_rect(&inside, &raster), PxRect::new(10, 5, 32, 16));
        let outside = Bounds {
            left: -30.0,
            top: -2.0,
            right: 500.0,
            bottom: 900.0,
        };
        assert_eq!(pixel_rect(&outside, &raster), PxRect::new(0, 0, 100, 50));
        let nowhere = Bounds {
            left: f32::NAN,
            top: f32::NAN,
            right: f32::NAN,
            bottom: f32::NAN,
        };
        let rect = pixel_rect(&nowhere, &raster);
        assert!(rect.w >= 1 && rect.h >= 1);
    }

    #[test]
    fn the_defaults_are_kept_and_nonsense_is_put_in_range() {
        assert_eq!(OpenThaiReader::new().tuning(), &Tuning::default());
        let reader = OpenThaiReader::with_tuning(Tuning {
            scale: f32::NAN,
            ..Tuning::default()
        });
        assert_eq!(reader.tuning().scale, Tuning::default().scale);
    }
}

//! The reader itself: finds the lines, reads them, and lays them out.
//!
//! Only one model is in memory at a time. The detector is gone before the first reader is
//! loaded, and the first reader is gone before the second one is.

use application::ports::{PortError, PrivateSpots, TextLine, TextReader, TextReading};
use domain::{geometry::PxRect, picture::Picture};

use crate::{
    crop::cut_line,
    detect::{Boxes, detect},
    dictionary::Dictionary,
    error::OcrError,
    layout::{self, Entry, Row},
    limits::{MAX_PIECES, MAX_TEXT_CHARACTERS},
    raster::Raster,
    recognise::{Reader, Reading},
    shape::{Bounds, Quad},
    split::{Piece, split_line},
    spots,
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
    fn read(&self, picture: &Picture) -> Result<TextReading, PortError> {
        let raster = Raster::new(picture).ok_or(PortError::BadPicture)?;
        Ok(self.read_raster(&raster)?)
    }

    fn find_private(&self, picture: &Picture) -> Result<PrivateSpots, PortError> {
        let raster = Raster::new(picture).ok_or(PortError::BadPicture)?;
        let lines = self.read_lines(&raster)?;
        Ok(spots::find(&raster, &lines))
    }
}

/// What was found and read in a picture, before it is laid out.
pub struct Lines {
    /// One box for each line.
    pub quads: Vec<Quad>,
    pub pieces: Vec<PieceOf>,
    /// One for each piece. `None` where it could not be read.
    pub readings: Vec<Option<Reading>>,
    pub is_partial: bool,
}

impl OpenThaiReader {
    fn read_lines(&self, raster: &Raster) -> Result<Lines, OcrError> {
        let tuning = &self.tuning;
        let Boxes {
            quads,
            mut is_partial,
        } = detect(raster, tuning)?;
        let (pieces, too_many) = pieces_of(raster, &quads, tuning.crop_enlarge);
        let dictionary = Dictionary::new();
        // Lines are cut out one at a time, so no more than one is ever held in memory.
        let open = |load: fn() -> Result<Reader, OcrError>| {
            let (reader, dictionary) = (load()?, &dictionary);
            Ok(move |piece: &Piece| {
                let line = cut_line(raster, &piece.quad, tuning.crop_enlarge)?;
                reader.read(&line, dictionary).ok()
            })
        };
        let readings = read_all(
            &pieces,
            || open(Reader::first),
            tuning.second_reader.then_some(|| open(Reader::second)),
        )?;
        is_partial |= too_many || readings.iter().any(Option::is_none);
        Ok(Lines {
            quads,
            pieces,
            readings,
            is_partial,
        })
    }

    fn read_raster(&self, raster: &Raster) -> Result<TextReading, OcrError> {
        let tuning = &self.tuning;
        let Lines {
            quads,
            pieces,
            readings,
            is_partial,
        } = self.read_lines(raster)?;
        let typical = layout::typical_height(&quads);
        let entries = entries(&quads, &pieces, readings);
        let kept = layout::keep(entries, typical, tuning.drop_below);
        let rows = layout::rows(&kept, typical);
        let (lines, cut_short) = within_budget(rows, MAX_TEXT_CHARACTERS);
        Ok(TextReading {
            lines: lines
                .into_iter()
                .map(|row| TextLine {
                    place: pixel_rect(&row.bounds, raster),
                    text: row.text,
                })
                .collect(),
            is_partial: is_partial || cut_short,
        })
    }
}

/// The first rows that together hold no more than `budget` characters, and whether any are left.
fn within_budget(mut rows: Vec<Row>, mut budget: usize) -> (Vec<Row>, bool) {
    let fitting = rows
        .iter()
        .take_while(|row| {
            let left = budget.checked_sub(row.text.chars().count());
            budget = left.unwrap_or(0);
            left.is_some()
        })
        .count();
    let cut_short = fitting < rows.len();
    rows.truncate(fitting);
    (rows, cut_short)
}

/// The row's box as whole pixels, inside the picture.
pub fn pixel_rect(bounds: &Bounds, raster: &Raster) -> PxRect {
    let limit = |size: usize| i32::try_from(size).unwrap_or(i32::MAX).saturating_sub(1);
    let (last_x, last_y) = (limit(raster.width()), limit(raster.height()));
    let left = (bounds.left.floor() as i32).clamp(0, last_x);
    let top = (bounds.top.floor() as i32).clamp(0, last_y);
    let right = (bounds.right.ceil() as i32).clamp(left, last_x);
    let bottom = (bounds.bottom.ceil() as i32).clamp(top, last_y);
    PxRect::new(left, top, right - left + 1, bottom - top + 1)
}

/// A piece of a line, and the place of that line in the list of boxes.
pub struct PieceOf {
    pub line: usize,
    pub piece: Piece,
}

/// The pieces of all lines, line after line, and whether there were more than are read.
fn pieces_of(raster: &Raster, quads: &[Quad], enlarge: f32) -> (Vec<PieceOf>, bool) {
    let mut all = quads.iter().enumerate().flat_map(|(line, quad)| {
        split_line(raster, quad, enlarge).map(move |piece| PieceOf { line, piece })
    });
    let pieces = all.by_ref().take(MAX_PIECES).collect();
    (pieces, all.next().is_some())
}

/// Reads every piece. One that cannot be cut or read gets no reading, and the others go on. Only
/// when none can be read is that an error, so it is never taken for a picture without text.
///
/// `first` and `second` load a reader, which is gone again before the other one is loaded.
fn read_all<R: Fn(&Piece) -> Option<Reading>>(
    pieces: &[PieceOf],
    first: impl FnOnce() -> Result<R, OcrError>,
    second: Option<impl FnOnce() -> Result<R, OcrError>>,
) -> Result<Vec<Option<Reading>>, OcrError> {
    if pieces.is_empty() {
        return Ok(Vec::new());
    }
    let read = first()?;
    let mut readings: Vec<_> = pieces.iter().map(|p| read(&p.piece)).collect();
    drop(read);
    if readings.iter().all(Option::is_none) {
        return Err(OcrError::Run);
    }
    // Latin letters inside Thai words are what a loopless font does to the first reader. The
    // second reader knows those fonts better. Its answer is only kept when it has fewer such
    // letters. A line in pieces is judged piece by piece, because that is how it is read.
    let suspects: Vec<(&Piece, &mut Reading)> = pieces
        .iter()
        .zip(&mut readings)
        .filter_map(|(p, reading)| {
            let old = reading.as_mut().filter(|r| mixed(&r.text) >= 1)?;
            Some((&p.piece, old))
        })
        .collect();
    // When the second reader cannot be loaded the first answers stand.
    if !suspects.is_empty()
        && let Some(Ok(read)) = second.map(|load| load())
    {
        for (piece, old) in suspects {
            if let Some(new) = read(piece)
                && mixed(&new.text) < mixed(&old.text)
            {
                *old = new;
            }
        }
    }
    Ok(readings)
}

/// One entry for each line of which at least one piece was read.
fn entries(quads: &[Quad], pieces: &[PieceOf], readings: Vec<Option<Reading>>) -> Vec<Entry> {
    let read: Vec<(&PieceOf, Reading)> = pieces
        .iter()
        .zip(readings)
        .filter_map(|(piece, reading)| Some((piece, reading?)))
        .collect();
    read.chunk_by(|a, b| a.0.line == b.0.line)
        .filter_map(|line| {
            let quad = quads.get(line.first()?.0.line)?;
            let whole = Reading::joined(line.iter().map(|(p, r)| (p.piece.after_space, r)));
            Some(Entry {
                quad: *quad,
                text: clean(&whole.text),
                confidence: whole.confidence,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Point;
    use domain::geometry::PxSize;
    use std::cell::Cell;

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

    fn quads(count: usize, width: f32) -> Vec<Quad> {
        let corners = [(0.0, 5.0), (width, 5.0), (width, 25.0), (0.0, 25.0)];
        vec![Quad::new(corners.map(|(x, y)| Point::new(x, y))); count]
    }

    fn blank(width: i32) -> Picture {
        let pixels = vec![0xFFFF_FFFF; width as usize * 30];
        Picture::new(PxSize::new(width, 30), pixels).expect("a picture")
    }

    /// As many lines of one piece each.
    fn lines(count: usize) -> Vec<PieceOf> {
        let picture = blank(100);
        let raster = Raster::new(&picture).expect("a raster");
        pieces_of(&raster, &quads(count, 100.0), 2.0).0
    }

    /// A reader that gives these answers one after another.
    fn says(answers: &[Option<&str>]) -> Result<impl Fn(&Piece) -> Option<Reading>, OcrError> {
        let answers: Vec<Option<String>> = answers.iter().map(|a| a.map(str::to_owned)).collect();
        let next = Cell::new(0);
        Ok(move |_: &Piece| {
            let text = answers.get(next.replace(next.get() + 1)).cloned()??;
            Some(Reading {
                text,
                confidence: 0.9,
                places: Vec::new(),
            })
        })
    }

    fn texts(readings: &[Option<Reading>]) -> Vec<&str> {
        let mut texts = Vec::new();
        for reading in readings {
            texts.push(reading.as_ref().map_or("-", |r| r.text.as_str()));
        }
        texts
    }

    #[test]
    fn no_more_pieces_are_read_than_the_limit_and_the_answer_says_so() {
        let picture = blank(5_000);
        let raster = Raster::new(&picture).expect("a raster");
        let (pieces, too_many) = pieces_of(&raster, &quads(MAX_PIECES, 100.0), 2.0);
        assert_eq!((pieces.len(), too_many), (MAX_PIECES, false));
        // One line takes several pieces, so the last lines are left out.
        let mut all = quads(1, 5_000.0);
        all.extend(quads(MAX_PIECES - 1, 100.0));
        let (pieces, too_many) = pieces_of(&raster, &all, 2.0);
        assert_eq!((pieces.len(), too_many), (MAX_PIECES, true));
        assert!(pieces.iter().filter(|p| p.line == 0).count() > 1);
    }

    #[test]
    fn a_second_reader_that_cannot_be_loaded_leaves_the_first_answers() {
        let first = || says(&[Some("ภาพUn"), Some("text")]);
        let broken = || Err(OcrError::Load);
        let readings = read_all(&lines(2), first, Some(broken)).expect("readings");
        assert_eq!(texts(&readings), ["ภาพUn", "text"]);
    }

    #[test]
    fn the_second_reader_is_asked_about_mixed_lines_and_kept_when_it_mixes_less() {
        let first = || says(&[Some("ภาพUn"), Some("text"), Some("ภาพU")]);
        let second = || says(&[Some("ภาพนี้"), Some("ภาพUU")]);
        let readings = read_all(&lines(3), first, Some(second)).expect("readings");
        assert_eq!(texts(&readings), ["ภาพนี้", "text", "ภาพU"]);
    }

    #[test]
    fn one_line_that_fails_is_left_out_but_all_of_them_are_an_error() {
        let none = None::<fn() -> Result<_, OcrError>>;
        let readings = read_all(&lines(2), || says(&[None, Some("text")]), none);
        assert_eq!(texts(&readings.expect("readings")), ["-", "text"]);
        let failed = read_all(&lines(2), || says(&[None, None]), none);
        assert_eq!(failed, Err(OcrError::Run));
        // With no lines at all nothing failed.
        assert_eq!(read_all(&[], || says(&[]), none), Ok(Vec::new()));
    }

    #[test]
    fn the_pieces_of_a_line_become_one_entry_with_the_whole_lines_box() {
        let picture = blank(5_000);
        let raster = Raster::new(&picture).expect("a raster");
        let mut all = quads(1, 100.0);
        all.extend(quads(1, 3_000.0));
        let (pieces, _) = pieces_of(&raster, &all, 2.0);
        assert_eq!(
            pieces.iter().map(|p| p.line).collect::<Vec<_>>(),
            [0, 1, 1, 1]
        );
        let answers = [None, Some("one"), None, Some("two")].map(|text| {
            text.map(|text| Reading {
                text: text.to_owned(),
                confidence: 0.9,
                places: Vec::new(),
            })
        });
        let entries = entries(&all, &pieces, answers.to_vec());
        assert_eq!(entries.len(), 1);
        // The picture is blank, so every cut is as wide as a space.
        assert_eq!(entries[0].text, "one two");
        assert_eq!(entries[0].quad, all[1]);
    }

    #[test]
    fn rows_past_the_character_budget_are_left_out_and_the_answer_says_so() {
        let row = |text: &str| Row {
            text: text.to_owned(),
            bounds: quads(1, 10.0)[0].bounds(),
        };
        let rows = || vec![row("ภาพ"), row("four"), row("x")];
        for (budget, count, cut_short) in [(8, 3, false), (7, 2, true), (5, 1, true), (0, 0, true)]
        {
            let (kept, is_cut_short) = within_budget(rows(), budget);
            assert_eq!((kept.len(), is_cut_short), (count, cut_short), "{budget}");
        }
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

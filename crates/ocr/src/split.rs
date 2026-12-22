//! Splits a line that is wider than the reader can take into pieces that are not.

use crate::{
    crop::{Line, cut_line, width_for_reader},
    limits::{LINE_HEIGHT, MAX_LINE_WIDTH},
    raster::Raster,
    shape::{Point, Quad},
};

/// The end of a piece is looked for in this many columns, which hold a few words. No piece of a
/// line that is split is shorter than this.
const SEARCH_WIDTH: usize = MAX_LINE_WIDTH / 4;

/// A column is a gap when its ink is at most this much more than that of the emptiest column.
/// This is the ink of one black pixel. The emptiest column is not always blank: the line may be
/// underlined.
const GAP_INK: u32 = 255;

/// A gap this wide is a space. The gaps between the letters of a word are narrower.
const SPACE_WIDTH: usize = LINE_HEIGHT / 6;

/// A part of a line that the reader can take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub quad: Quad,
    /// The line was cut at a space, so one goes in front of this piece's text.
    pub after_space: bool,
}

/// The pieces of a line from left to right. A line that the reader can take is one piece, its own
/// box. The pieces are made as they are asked for, so the caller decides how many are too many.
pub fn split_line<'a>(
    raster: &'a Raster<'a>,
    quad: &'a Quad,
    enlarge: f32,
) -> impl Iterator<Item = Piece> + 'a {
    let (widest, search) = (MAX_LINE_WIDTH as f64, SEARCH_WIDTH as f64);
    let total = width_for_reader(quad, enlarge).unwrap_or(0.0);
    let mut after_space = false;
    let mut next_start = Some(0.0);
    std::iter::from_fn(move || {
        let start = next_start.take()?;
        let left = total - start;
        if left <= widest {
            return Some(Piece {
                quad: if start > 0.0 {
                    part_of(quad, start / total, 1.0)
                } else {
                    *quad
                },
                after_space,
            });
        }
        // The last piece must not be just a letter or two, which are harder to read alone.
        let limit = start + widest.min(left - search);
        let window = part_of(quad, (limit - search) / total, limit / total);
        // Without a gap to be found the piece is as long as it may be.
        let (share, is_space) =
            cut_line(raster, &window, enlarge).map_or((1.0, false), |line| widest_gap(&line));
        let end = limit - search + search * share;
        let piece = Piece {
            quad: part_of(quad, start / total, end / total),
            after_space,
        };
        after_space = is_space;
        next_start = Some(end);
        Some(piece)
    })
}

/// The part of a line's box between two places along it, each from 0 (left) to 1 (right).
pub fn part_of(quad: &Quad, from: f64, to: f64) -> Quad {
    let [top_left, top_right, bottom_right, bottom_left] = quad.corners;
    let between = |a: Point, b: Point, share: f64| {
        let share = share as f32;
        Point::new(a.x + (b.x - a.x) * share, a.y + (b.y - a.y) * share)
    };
    Quad::new([
        between(top_left, top_right, from),
        between(top_left, top_right, to),
        between(bottom_left, bottom_right, to),
        between(bottom_left, bottom_right, from),
    ])
}

/// The middle of the widest gap between letters, from 0 (left) to 1 (right), and whether it is a
/// space. Of equally wide gaps the last one wins.
fn widest_gap(line: &Line) -> (f64, bool) {
    let mut ink = vec![0u32; line.width];
    for row in line.pixels.chunks_exact(line.width.max(1)) {
        for (sum, value) in ink.iter_mut().zip(row) {
            *sum += u32::from(255 - value);
        }
    }
    let most = ink.iter().min().copied().unwrap_or(0) + GAP_INK;
    let (mut widest, mut gap) = (0..0, 0..0);
    for (column, ink) in ink.iter().enumerate() {
        if *ink > most {
            gap = column + 1..column + 1;
            continue;
        }
        gap.end = column + 1;
        if gap.len() >= widest.len() {
            widest = gap.clone();
        }
    }
    let middle = (widest.start + widest.end) as f64 / 2.0;
    (
        middle / line.width.max(1) as f64,
        widest.len() >= SPACE_WIDTH,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{geometry::PxSize, picture::Picture};

    const INK: u32 = 0xFF00_0000;
    const PAGE: u32 = 0xFFFF_FFFF;

    /// A picture 40 pixels high with upright strokes in the rows 10 to 30, wherever `is_stroke`
    /// says so. `underline` draws a line under them from one end to the other.
    fn strokes(width: i32, underline: bool, is_stroke: impl Fn(i32) -> bool) -> Picture {
        let argb = (0..40)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                let letter = (10..30).contains(&y) && is_stroke(x);
                let line = underline && (32..34).contains(&y);
                if letter || line { INK } else { PAGE }
            })
            .collect();
        Picture::new(PxSize::new(width, 40), argb).expect("a picture")
    }

    /// Words of five letters. A letter is 8 pixels wide, with 2 to the next one and 10 to the
    /// next word.
    fn words(x: i32) -> bool {
        let in_word = x % 58;
        in_word < 48 && in_word % 10 < 8
    }

    /// The box of the rows 5 to 35, so that a line 2000 pixels long just fits the reader.
    fn whole(width: i32) -> Quad {
        let right = width as f32;
        Quad::new([
            Point::new(0.0, 5.0),
            Point::new(right, 5.0),
            Point::new(right, 35.0),
            Point::new(0.0, 35.0),
        ])
    }

    /// Splits a picture's line, after checking that the pieces follow each other from end to end
    /// and that the reader can take every one of them.
    fn pieces(picture: &Picture) -> Vec<Piece> {
        let raster = Raster::new(picture).expect("a raster");
        let quad = whole(picture.size().w);
        let pieces: Vec<Piece> = split_line(&raster, &quad, 2.0).take(1000).collect();
        let ends = |piece: &Piece| (piece.quad.corners[0], piece.quad.corners[1]);
        assert_eq!(pieces.first().map(|p| ends(p).0), Some(quad.corners[0]));
        assert_eq!(pieces.last().map(|p| ends(p).1), Some(quad.corners[1]));
        assert!(pieces.windows(2).all(|p| ends(&p[0]).1 == ends(&p[1]).0));
        for piece in &pieces {
            let width = width_for_reader(&piece.quad, 2.0).expect("a width");
            assert!(width < MAX_LINE_WIDTH as f64 + 0.1, "{width}");
            assert!(
                pieces.len() == 1 || width > SEARCH_WIDTH as f64 - 0.1,
                "{width}"
            );
        }
        pieces
    }

    /// The columns of the picture where the line was cut.
    fn cuts(pieces: &[Piece]) -> Vec<i32> {
        let starts = pieces.iter().map(|p| p.quad.corners[0].x.round() as i32);
        starts.skip(1).collect()
    }

    #[test]
    fn a_line_the_reader_can_take_is_one_piece_and_its_own_box() {
        let found = pieces(&strokes(2000, false, words));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].quad, found[0].after_space), (whole(2000), false));
    }

    #[test]
    fn a_wide_line_is_cut_between_words() {
        for underline in [false, true] {
            let found = pieces(&strokes(7000, underline, words));
            assert!(found.len() >= 4, "{}", found.len());
            for cut in cuts(&found) {
                // Well inside the ten empty columns between two words.
                assert!((50..57).contains(&(cut % 58)), "cut at {cut}");
            }
            assert!(!found[0].after_space);
            assert!(found.iter().skip(1).all(|p| p.after_space));
        }
    }

    #[test]
    fn a_line_without_spaces_is_cut_between_letters_and_gets_no_space() {
        let found = pieces(&strokes(5000, false, |x| x % 10 < 7));
        assert!(found.len() >= 3);
        for cut in cuts(&found) {
            assert!(cut % 10 >= 7 || cut % 10 == 0, "cut at {cut}");
        }
        assert!(found.iter().all(|p| !p.after_space));
    }

    #[test]
    fn a_line_without_any_gap_is_still_read_to_its_end() {
        let found = pieces(&strokes(5000, false, |_| true));
        assert!(found.len() >= 3);
    }

    #[test]
    fn a_line_just_too_wide_does_not_leave_a_scrap_at_the_end() {
        assert_eq!(pieces(&strokes(2010, false, words)).len(), 2);
    }

    #[test]
    fn the_pieces_of_a_line_thousands_of_times_as_long_as_high_come_to_an_end() {
        let picture = strokes(20_000, false, words);
        let raster = Raster::new(&picture).expect("a raster");
        let mut thin = whole(20_000);
        thin.corners[2].y = 7.0;
        thin.corners[3].y = 7.0;
        let total = width_for_reader(&thin, 2.0).expect("a width");
        let most = (total / (MAX_LINE_WIDTH - 2 * SEARCH_WIDTH) as f64) as usize + 2;
        assert!(split_line(&raster, &thin, 2.0).count() <= most);
    }

    #[test]
    fn a_box_that_is_not_made_of_numbers_is_one_piece() {
        let picture = strokes(100, false, words);
        let raster = Raster::new(&picture).expect("a raster");
        let mut nowhere = whole(100);
        nowhere.corners[1].x = f32::NAN;
        nowhere.corners[2].x = f32::NAN;
        assert_eq!(split_line(&raster, &nowhere, 2.0).take(5).count(), 1);
    }
}

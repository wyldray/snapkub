//! Where on the picture the private parts of what was read stand.
//!
//! The reader says where along a piece it saw each character, to within a few pixels. Those
//! places are carried through the joining of pieces, the cleaning of the text and the laying out
//! of rows, the rules of the domain say which characters are private, and the answer is the part
//! of the picture they stand on. Where a place cannot be known it is the whole piece, because too
//! much covered is better than too little.

use application::ports::PrivateSpots;
use domain::private::{Glyph, private_spans};

use crate::{
    layout::{self, Entry},
    limits::MAX_TEXT_CHARACTERS,
    raster::Raster,
    reader::{Lines, PieceOf, pixel_rect},
    recognise::Reading,
    shape::{Bounds, Quad},
    split::part_of,
    text::clean,
};

/// A character is taken to be this wide, at least and at most, as shares of the line's height.
const NARROWEST: f32 = 0.3;
const WIDEST: f32 = 0.7;

/// Room above and below a line, as a share of its height, and the least of it in pixels.
const MARGIN_SHARE: f32 = 0.1;
const LEAST_MARGIN: f32 = 2.0;

/// The cleaning drops and merges a few characters. This many are looked through to find the one
/// a character came from. Thai letters may be made of several, so for them the look is short.
const LOOK: usize = 8;
const LOOK_THAI: usize = 3;

/// A character and the stretch of a piece it stands on, from 0 (left) to 1 (right).
#[derive(Clone, Copy)]
struct Placed {
    character: char,
    piece: usize,
    from: f32,
    to: f32,
    /// The width of one character of this piece, on the same scale.
    width: f32,
}

/// The characters of one piece, each with its stretch.
fn placed(piece: usize, quad: &Quad, reading: &Reading) -> Vec<Placed> {
    let count = reading.text.chars().count();
    let known = reading.places.len() == count && reading.places.iter().all(|p| p.is_finite());
    let height_share = quad.left_edge().max(1.0) / quad.width().max(1.0);
    let advance = match (reading.places.first(), reading.places.last()) {
        (Some(first), Some(last)) if count > 1 => (last - first) / (count - 1) as f32,
        _ => 0.0,
    };
    let width = advance
        .max(NARROWEST * height_share)
        .min(WIDEST * height_share)
        .min(1.0);
    reading
        .text
        .chars()
        .enumerate()
        .map(|(i, character)| {
            let (from, to) = match reading.places.get(i) {
                Some(at) if known => (
                    (at - width / 2.0).clamp(0.0, 1.0),
                    (at + width / 2.0).clamp(0.0, 1.0),
                ),
                _ => (0.0, 1.0),
            };
            Placed {
                character,
                piece,
                from,
                to,
                width,
            }
        })
        .collect()
}

/// The characters of one line, joined as its text is: see `Reading::joined`.
fn line_of(line: &[PieceOf], first_piece: usize, readings: &[Option<Reading>]) -> Vec<Placed> {
    let mut all = Vec::new();
    for (offset, (part, reading)) in line.iter().zip(readings).enumerate() {
        let Some(reading) = reading else { continue };
        let piece = first_piece + offset;
        if part.piece.after_space {
            all.push(Placed {
                character: ' ',
                piece,
                from: 0.0,
                to: 0.0,
                width: 0.0,
            });
        }
        all.extend(placed(piece, &part.piece.quad, reading));
    }
    all
}

/// Characters the cleaning turns into each other count as the same.
fn same_look(c: char) -> char {
    match c {
        'O' | 'o' | '0' | '\u{0E50}' => '0',
        'W' | 'w' | '\u{0E1E}' => 'W',
        other => other,
    }
}

/// Gives every character of the cleaned text the place of the one it came from.
fn align(raw: &[Placed], cleaned: &str) -> Vec<Placed> {
    let mut next = 0;
    cleaned
        .chars()
        .filter_map(|character| {
            let is_thai = ('\u{0E01}'..='\u{0E4F}').contains(&character);
            let look = if is_thai { LOOK_THAI } else { LOOK };
            let found = raw
                .iter()
                .enumerate()
                .skip(next)
                .take(look)
                .find(|(_, p)| same_look(p.character) == same_look(character));
            if let Some((index, place)) = found {
                next = index + 1;
                return Some(Placed {
                    character,
                    ..*place
                });
            }
            let near = *raw.get(next).or_else(|| raw.last())?;
            // A Thai letter made of several is where they were. Anything else that is not found
            // is somewhere on the piece.
            let (from, to) = if is_thai {
                (near.from, near.to)
            } else {
                (0.0, 1.0)
            };
            Some(Placed {
                character,
                from,
                to,
                ..near
            })
        })
        .collect()
}

/// How far across the picture a share of a piece is, along its middle.
fn across(quad: &Quad, share: f32) -> f32 {
    let [top_left, top_right, bottom_right, bottom_left] = quad.corners;
    let left = (top_left.x + bottom_left.x) / 2.0;
    let right = (top_right.x + bottom_right.x) / 2.0;
    left + (right - left) * share
}

/// The box that covers these characters: their stretch of each piece, one character wider on both
/// sides but not past the piece, at the full height of the line and a little more.
fn cover(characters: &[Placed], pieces: &[PieceOf]) -> Bounds {
    // The stretch on each piece. The characters of one piece follow each other.
    let mut stretches: Vec<Placed> = Vec::new();
    for place in characters {
        match stretches.last_mut() {
            Some(last) if last.piece == place.piece => {
                last.from = last.from.min(place.from);
                last.to = last.to.max(place.to);
                last.width = last.width.max(place.width);
            }
            _ => stretches.push(*place),
        }
    }
    layout::union(stretches.iter().filter_map(|stretch| {
        let quad = &pieces.get(stretch.piece)?.piece.quad;
        let from = (stretch.from - stretch.width).max(0.0);
        let to = (stretch.to + stretch.width).min(1.0);
        let bounds = part_of(quad, f64::from(from), f64::from(to)).bounds();
        let margin = (MARGIN_SHARE * quad.left_edge()).max(LEAST_MARGIN);
        Some(Bounds {
            left: bounds.left,
            top: bounds.top - margin,
            right: bounds.right,
            bottom: bounds.bottom + margin,
        })
    }))
}

/// One entry for each line of which something was read, and its characters.
fn entries(lines: &Lines) -> (Vec<Entry>, Vec<Vec<Placed>>) {
    let mut entries = Vec::new();
    let mut characters = Vec::new();
    let mut first_piece = 0;
    for line in lines.pieces.chunk_by(|a, b| a.line == b.line) {
        let readings = lines
            .readings
            .get(first_piece..first_piece + line.len())
            .unwrap_or_default();
        let raw = line_of(line, first_piece, readings);
        first_piece += line.len();
        let text: String = raw.iter().map(|p| p.character).collect();
        let cleaned = clean(&text);
        let Some(quad) = line.first().and_then(|p| lines.quads.get(p.line)) else {
            continue;
        };
        if cleaned.is_empty() {
            continue;
        }
        characters.push(align(&raw, &cleaned));
        entries.push(Entry {
            quad: *quad,
            text: cleaned,
            confidence: 1.0,
        });
    }
    (entries, characters)
}

/// The places to cover. Unlike the ordinary reading this drops no line for being unsure or short:
/// a number that is hard to read can still be read by the person who gets the picture.
pub fn find(raster: &Raster, lines: &Lines) -> PrivateSpots {
    let (entries, characters) = entries(lines);
    let typical = layout::typical_height(&lines.quads);
    let mut places = Vec::new();
    let mut is_partial = lines.is_partial;
    let mut budget = MAX_TEXT_CHARACTERS;
    for members in layout::arrange(&entries, typical) {
        let mut row: Vec<Glyph> = Vec::new();
        // For each glyph, the character it stands for. The space between two boxes has none.
        let mut sources: Vec<Option<Placed>> = Vec::new();
        for member in members.iter().filter_map(|i| characters.get(*i)) {
            let glyphs = member.iter().filter_map(|place| {
                let quad = &lines.pieces.get(place.piece)?.piece.quad;
                let glyph = Glyph {
                    character: place.character,
                    left: across(quad, place.from),
                    right: across(quad, place.to),
                };
                Some((glyph, *place))
            });
            for (i, (glyph, place)) in glyphs.enumerate() {
                if i == 0
                    && let Some(last) = row.last()
                {
                    row.push(Glyph {
                        character: ' ',
                        left: last.right,
                        right: glyph.left,
                    });
                    sources.push(None);
                }
                row.push(glyph);
                sources.push(Some(place));
            }
        }
        let Some(left) = budget.checked_sub(row.len()) else {
            is_partial = true;
            break;
        };
        budget = left;
        for span in private_spans(&row) {
            let covered: Vec<Placed> = sources
                .get(span)
                .unwrap_or_default()
                .iter()
                .flatten()
                .copied()
                .collect();
            if covered.is_empty() {
                continue;
            }
            if places.len() == PrivateSpots::MOST {
                return PrivateSpots {
                    places,
                    is_partial: true,
                };
            }
            places.push(pixel_rect(&cover(&covered, &lines.pieces), raster));
        }
    }
    PrivateSpots { places, is_partial }
}

#[cfg(test)]
mod tests {
    use domain::{
        geometry::{PxRect, PxSize},
        picture::Picture,
    };

    use super::*;
    use crate::{shape::Point, split::Piece};

    fn point(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    fn quad(left: f32, top: f32, right: f32, bottom: f32) -> Quad {
        Quad::new([
            point(left, top),
            point(right, top),
            point(right, bottom),
            point(left, bottom),
        ])
    }

    /// A reading of a piece `width` pixels wide that saw its characters 10 pixels apart,
    /// starting `from` pixels along it.
    fn reading(text: &str, from: f32, width: f32) -> Option<Reading> {
        let places = (0..text.chars().count())
            .map(|i| (from + 5.0 + 10.0 * i as f32) / width)
            .collect();
        Some(Reading {
            text: text.to_owned(),
            confidence: 0.9,
            places,
        })
    }

    fn piece(line: usize, quad: Quad, after_space: bool) -> PieceOf {
        PieceOf {
            line,
            piece: Piece { quad, after_space },
        }
    }

    fn found(
        quads: Vec<Quad>,
        pieces: Vec<PieceOf>,
        readings: Vec<Option<Reading>>,
    ) -> Vec<PxRect> {
        let picture =
            Picture::new(PxSize::new(1000, 200), vec![0xFFFF_FFFF; 200_000]).expect("a picture");
        let raster = Raster::new(&picture).expect("a raster");
        let lines = Lines {
            quads,
            pieces,
            readings,
            is_partial: false,
        };
        let spots = find(&raster, &lines);
        assert!(!spots.is_partial);
        spots.places
    }

    /// The box holds the characters that start at `from` and end at `to` across the picture, and
    /// no more than two characters beside them.
    fn assert_covers(place: PxRect, from: i32, to: i32) {
        assert!(place.x <= from && place.right() >= to, "{place:?}");
        assert!(
            place.x >= from - 20 && place.right() <= to + 20,
            "{place:?}"
        );
    }

    #[test]
    fn the_box_covers_the_number_and_a_character_each_side() {
        let line = quad(100.0, 50.0, 500.0, 70.0);
        // "Tel " is 40 pixels, then ten digits of 10 pixels each.
        let places = found(
            vec![line],
            vec![piece(0, line, false)],
            vec![reading("Tel 0812345678 now", 0.0, 400.0)],
        );
        assert_eq!(places.len(), 1);
        assert_covers(places[0], 140, 240);
        assert!(places[0].y <= 48 && places[0].bottom() >= 72);
        assert!(places[0].y >= 46 && places[0].bottom() <= 74);
    }

    #[test]
    fn a_number_cut_into_pieces_is_covered_over_both() {
        let whole = quad(100.0, 50.0, 500.0, 70.0);
        let (first, second) = (part_of(&whole, 0.0, 0.5), part_of(&whole, 0.5, 1.0));
        let places = found(
            vec![whole],
            vec![piece(0, first, false), piece(0, second, true)],
            vec![
                reading("id 081 234", 100.0, 200.0),
                reading("5678 ok", 0.0, 200.0),
            ],
        );
        assert_eq!(places.len(), 1);
        assert_covers(places[0], 230, 340);
    }

    #[test]
    fn a_number_over_two_boxes_side_by_side_is_covered_over_both() {
        let label = quad(100.0, 50.0, 180.0, 70.0);
        let number = quad(190.0, 51.0, 240.0, 71.0);
        let more = quad(250.0, 50.0, 290.0, 70.0);
        let places = found(
            vec![more, label, number],
            vec![
                piece(0, more, false),
                piece(1, label, false),
                piece(2, number, false),
            ],
            vec![
                reading("5678", 0.0, 40.0),
                reading("Phone 08", 0.0, 80.0),
                reading("1 234", 0.0, 50.0),
            ],
        );
        assert_eq!(places.len(), 1);
        assert!(
            places[0].x <= 160 && places[0].right() >= 290,
            "{:?}",
            places[0]
        );
        // Not past the box that holds the first digit.
        assert!(places[0].x >= 100);
    }

    #[test]
    fn a_tilted_line_is_covered_where_the_number_is() {
        // Falls 40 pixels over its 400.
        let line = Quad::new([
            point(100.0, 50.0),
            point(500.0, 90.0),
            point(500.0, 110.0),
            point(100.0, 70.0),
        ]);
        let places = found(
            vec![line],
            vec![piece(0, line, false)],
            vec![reading(
                "ab 0812345678 cdefghijklmnopqrstuvwxyz",
                0.0,
                400.0,
            )],
        );
        assert_eq!(places.len(), 1);
        // The digits run from 130 to 230 across, where the line is from 53 to 83 down.
        assert_covers(places[0], 130, 230);
        assert!(
            places[0].y <= 53 && places[0].bottom() >= 83,
            "{:?}",
            places[0]
        );
        assert!(places[0].h < 50, "{:?}", places[0]);
    }

    #[test]
    fn a_reading_without_places_covers_the_whole_piece() {
        let line = quad(100.0, 50.0, 500.0, 70.0);
        let lost = Some(Reading {
            text: "call 0812345678".to_owned(),
            confidence: 0.9,
            places: Vec::new(),
        });
        let places = found(vec![line], vec![piece(0, line, false)], vec![lost]);
        assert_eq!(places.len(), 1);
        assert!(places[0].x <= 100 && places[0].right() >= 500);
    }

    #[test]
    fn an_unread_piece_is_skipped_and_the_others_still_count() {
        let (a, b) = (quad(0.0, 10.0, 200.0, 30.0), quad(0.0, 60.0, 200.0, 80.0));
        let places = found(
            vec![a, b],
            vec![piece(0, a, false), piece(1, b, false)],
            vec![None, reading("0812345678", 0.0, 200.0)],
        );
        assert_eq!(places.len(), 1);
        assert!(places[0].y >= 50);
    }

    #[test]
    fn a_thai_zero_read_as_a_letter_keeps_its_place() {
        // The cleaning turns "O" beside a Thai digit into a Thai zero and drops spaces.
        let raw = placed(
            0,
            &quad(0.0, 0.0, 200.0, 20.0),
            &reading("  O๘๑  ๒๓๔", 0.0, 200.0).expect("a reading"),
        );
        let text: String = raw.iter().map(|p| p.character).collect();
        let aligned = align(&raw, &clean(&text));
        let seen: String = aligned.iter().map(|p| p.character).collect();
        assert_eq!(seen, "๐๘๑ ๒๓๔");
        for (place, index) in aligned.iter().zip([2, 3, 4, 5, 7, 8, 9]) {
            assert_eq!(place.from, raw[index].from, "{index}");
        }
    }

    #[test]
    fn marks_the_cleaning_reorders_or_joins_do_not_move_the_digits() {
        // A tone typed before its vowel, sara am written apart, then a number.
        let text = "น\u{0E49}\u{0E34}น\u{0E4D}\u{0E32} 0812345678";
        let raw = placed(
            0,
            &quad(0.0, 0.0, 300.0, 20.0),
            &reading(text, 0.0, 300.0).expect("a reading"),
        );
        let aligned = align(&raw, &clean(text));
        let digits = |all: &[Placed]| -> Vec<f32> {
            all.iter()
                .filter(|p| p.character.is_ascii_digit())
                .map(|p| p.from)
                .collect()
        };
        assert_eq!(digits(&aligned), digits(&raw));
        assert_eq!(digits(&aligned).len(), 10);
    }

    #[test]
    fn a_character_that_cannot_be_found_is_the_whole_piece() {
        let raw = placed(
            0,
            &quad(0.0, 0.0, 200.0, 20.0),
            &reading("12", 0.0, 200.0).expect("a reading"),
        );
        let aligned = align(&raw, "12x");
        assert_eq!((aligned[2].from, aligned[2].to), (0.0, 1.0));
    }

    #[test]
    fn no_more_places_are_given_than_the_most_and_the_answer_says_so() {
        let picture =
            Picture::new(PxSize::new(100, 4000), vec![0xFFFF_FFFF; 400_000]).expect("a picture");
        let raster = Raster::new(&picture).expect("a raster");
        let quads: Vec<Quad> = (0..PrivateSpots::MOST + 1)
            .map(|i| quad(0.0, 30.0 * i as f32, 100.0, 30.0 * i as f32 + 20.0))
            .collect();
        let pieces = quads
            .iter()
            .enumerate()
            .map(|(i, q)| piece(i, *q, false))
            .collect();
        let readings = quads
            .iter()
            .map(|_| reading("0812345678", 0.0, 100.0))
            .collect();
        let spots = find(
            &raster,
            &Lines {
                quads,
                pieces,
                readings,
                is_partial: false,
            },
        );
        assert_eq!(spots.places.len(), PrivateSpots::MOST);
        assert!(spots.is_partial);
        for place in spots.places {
            assert!(place.x >= 0 && place.y >= 0 && place.w > 0 && place.h > 0);
            assert!(place.right() <= 100 && place.bottom() <= 4000);
        }
    }
}

//! Which readings to keep, and how the kept ones are laid out as rows of text.

use crate::{
    shape::{Bounds, Quad},
    text::invalid_share,
};

/// A reading is dropped when it is less sure than this and has many impossible Thai marks.
const JUNK_BELOW: f32 = 0.9;
const JUNK_INVALID: f32 = 0.05;

/// A line must have this many characters, not counting spaces. A single digit or letter is
/// allowed when its box is about as tall as the others, which is a page number or a bullet.
const LEAST_CHARACTERS: usize = 2;
const LEAST_CHARACTERS_SHORT: usize = 1;
const SHORT_LINE_HEIGHT_SHARE: f32 = 0.62;

/// Boxes at least this tall compared with the typical line make rows. Smaller ones, like the
/// small grey time beside a chat message, join the row they sit in.
const FULL_HEIGHT_SHARE: f32 = 0.6;

/// Boxes belong to one row when their middles are within this share of the typical height.
const ROW_SHARE: f32 = 0.5;

/// One box and what was read in it.
#[derive(Clone)]
pub struct Entry {
    pub quad: Quad,
    pub text: String,
    pub confidence: f32,
}

/// One visual row of text.
#[derive(Clone)]
pub struct Row {
    pub text: String,
    pub bounds: Bounds,
}

fn height_of(quad: &Quad) -> f32 {
    quad.left_edge().max(1.0)
}

/// The height of a typical line, from the boxes that are at least twice as wide as tall. With
/// fewer than three of those, from all of them.
pub fn typical_height(quads: &[Quad]) -> f32 {
    let lines: Vec<f32> = quads
        .iter()
        .filter(|quad| quad.top_edge() >= 2.0 * height_of(quad))
        .map(height_of)
        .collect();
    let mut heights = if lines.len() >= 3 {
        lines
    } else {
        quads.iter().map(height_of).collect()
    };
    heights.sort_by(f32::total_cmp);
    let middle = heights.len() / 2;
    match (heights.get(middle.wrapping_sub(1)), heights.get(middle)) {
        (Some(low), Some(high)) if heights.len() % 2 == 0 => (low + high) / 2.0,
        (_, Some(only)) => *only,
        _ => 0.0,
    }
}

fn is_digit_or_latin(c: char) -> bool {
    c.is_ascii_alphanumeric() || ('\u{0E50}'..='\u{0E59}').contains(&c)
}

/// Drops the readings that are empty, too unsure, too short, or look like noise.
pub fn keep(entries: Vec<Entry>, typical: f32, drop_below: f32) -> Vec<Entry> {
    entries
        .into_iter()
        .filter(|entry| {
            let bare: Vec<char> = entry.text.chars().filter(|c| *c != ' ').collect();
            let short_allowed = !bare.is_empty()
                && bare.iter().all(|c| is_digit_or_latin(*c))
                && height_of(&entry.quad) / typical >= SHORT_LINE_HEIGHT_SHARE;
            let least = if short_allowed {
                LEAST_CHARACTERS_SHORT
            } else {
                LEAST_CHARACTERS
            };
            !entry.text.is_empty()
                && entry.confidence >= drop_below
                && bare.len() >= least
                && !(entry.confidence < JUNK_BELOW && invalid_share(&entry.text) > JUNK_INVALID)
        })
        .collect()
}

/// Puts boxes that are sorted from top to bottom into rows. A box belongs to the row above it when
/// its middle is within `ROW_SHARE` of a line's height of that row's.
fn stack(
    sorted: &[usize],
    middle: impl Fn(usize) -> f32,
    line_height: impl Fn(usize) -> f32,
) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for &index in sorted {
        let near = rows.last_mut().filter(|row| {
            let height = row
                .iter()
                .map(|i| line_height(*i))
                .fold(line_height(index), f32::max);
            (middle(index) - mean(row, &middle)).abs() <= ROW_SHARE * height
        });
        match near {
            Some(row) => row.push(index),
            None => rows.push(vec![index]),
        }
    }
    rows
}

fn mean(members: &[usize], value: impl Fn(usize) -> f32) -> f32 {
    members.iter().map(|i| value(*i)).sum::<f32>() / members.len().max(1) as f32
}

/// One box lies over or under the other: they share columns, but hardly any rows. Boxes grow a
/// little past the letters, so two lines of text may touch and still be two lines.
fn is_stacked(a: &Bounds, b: &Bounds) -> bool {
    let columns = a.right.min(b.right) - a.left.max(b.left);
    let rows = a.bottom.min(b.bottom) - a.top.max(b.top);
    columns > 0.5 * a.width().min(b.width()) && rows < 0.5 * a.height().min(b.height())
}

/// Groups the readings into rows from top to bottom, and each row from left to right.
pub fn rows(entries: &[Entry], typical: f32) -> Vec<Row> {
    arrange(entries, typical)
        .into_iter()
        .map(|members| {
            let members: Vec<&Entry> = members.iter().filter_map(|i| entries.get(*i)).collect();
            Row {
                text: members
                    .iter()
                    .map(|e| e.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                bounds: union(members.iter().map(|e| e.quad.bounds())),
            }
        })
        .collect()
}

/// Which entries make each row, rows from top to bottom and their entries from left to right.
pub fn arrange(entries: &[Entry], typical: f32) -> Vec<Vec<usize>> {
    let centre = |index: usize| entries.get(index).map(|e| e.quad.centre());
    let vertical = |index: usize| centre(index).map_or(0.0, |c| c.y);
    let horizontal = |index: usize| centre(index).map_or(0.0, |c| c.x);
    let height = |index: usize| entries.get(index).map_or(0.0, |e| height_of(&e.quad));
    let bounds: Vec<Bounds> = entries.iter().map(|e| e.quad.bounds()).collect();

    let mut sorted: Vec<usize> = (0..entries.len()).collect();
    sorted.sort_by(|a, b| vertical(*a).total_cmp(&vertical(*b)));
    let (full, small): (Vec<usize>, Vec<usize>) = sorted
        .into_iter()
        .partition(|index| height(*index) >= FULL_HEIGHT_SHARE * typical);

    let placed = |rows: Vec<Vec<usize>>| {
        rows.into_iter()
            .map(|members| (mean(&members, vertical), members))
            .collect::<Vec<_>>()
    };
    let mut rows = placed(stack(&full, vertical, |_| typical));
    // A small box beside no full row is part of small print. Those lines are closer together than
    // full ones, so their own height says which boxes are one row.
    let mut small_print = Vec::new();
    for index in small {
        let stacked = |other: &usize| match (bounds.get(index), bounds.get(*other)) {
            (Some(a), Some(b)) => is_stacked(a, b),
            _ => false,
        };
        let nearest = rows
            .iter_mut()
            .filter(|(_, members)| !members.iter().any(stacked))
            .map(|(middle, members)| ((vertical(index) - *middle).abs(), members))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match nearest {
            Some((distance, members)) if distance <= ROW_SHARE * typical + 0.5 * height(index) => {
                members.push(index)
            }
            _ => small_print.push(index),
        }
    }
    rows.extend(placed(stack(&small_print, vertical, height)));
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter()
        .map(|(_, mut members)| {
            members.sort_by(|a, b| horizontal(*a).total_cmp(&horizontal(*b)));
            members
        })
        .collect()
}

pub fn union(all: impl Iterator<Item = Bounds>) -> Bounds {
    all.fold(
        Bounds {
            left: f32::INFINITY,
            top: f32::INFINITY,
            right: f32::NEG_INFINITY,
            bottom: f32::NEG_INFINITY,
        },
        |sum, b| Bounds {
            left: sum.left.min(b.left),
            top: sum.top.min(b.top),
            right: sum.right.max(b.right),
            bottom: sum.bottom.max(b.bottom),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Point;

    fn quad(left: f32, top: f32, right: f32, bottom: f32) -> Quad {
        Quad::new([
            Point::new(left, top),
            Point::new(right, top),
            Point::new(right, bottom),
            Point::new(left, bottom),
        ])
    }

    fn entry(left: f32, top: f32, right: f32, bottom: f32, text: &str, confidence: f32) -> Entry {
        Entry {
            quad: quad(left, top, right, bottom),
            text: text.to_owned(),
            confidence,
        }
    }

    fn texts(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn the_typical_height_is_the_median_of_the_wide_boxes() {
        let quads = [
            quad(0.0, 0.0, 100.0, 10.0),
            quad(0.0, 20.0, 100.0, 40.0),
            quad(0.0, 50.0, 100.0, 80.0),
            // Tall and narrow: not a line, so it does not count.
            quad(0.0, 100.0, 10.0, 400.0),
        ];
        assert_eq!(typical_height(&quads), 20.0);
        // Fewer than three wide boxes: all of them count, and an even number averages the middle two.
        assert_eq!(typical_height(&quads[..2]), 15.0);
        assert_eq!(typical_height(&[]), 0.0);
    }

    #[test]
    fn empty_unsure_and_too_short_readings_are_dropped() {
        let entries = vec![
            entry(0.0, 0.0, 100.0, 20.0, "hello", 0.95),
            entry(0.0, 0.0, 100.0, 20.0, "", 0.99),
            entry(0.0, 0.0, 100.0, 20.0, "unsure", 0.4),
            entry(0.0, 0.0, 100.0, 20.0, "ก", 0.99),
        ];
        let kept = keep(entries, 20.0, 0.5);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].text, "hello");
    }

    #[test]
    fn one_digit_or_letter_is_kept_only_when_its_box_is_tall_enough() {
        let tall = entry(0.0, 0.0, 30.0, 20.0, "7", 0.9);
        let small = entry(0.0, 0.0, 30.0, 8.0, "7", 0.9);
        let thai = entry(0.0, 0.0, 30.0, 20.0, "ก", 0.9);
        let kept = keep(vec![tall, small, thai], 20.0, 0.5);
        assert_eq!(kept.len(), 1);
        assert!((kept[0].quad.left_edge() - 20.0).abs() < 1e-6);
    }

    #[test]
    fn noise_with_impossible_marks_is_dropped_unless_the_reader_was_sure() {
        let noise = "\u{0E34}\u{0E34}\u{0E34}ก";
        let kept = keep(
            vec![
                entry(0.0, 0.0, 100.0, 20.0, noise, 0.8),
                entry(0.0, 0.0, 100.0, 20.0, noise, 0.95),
            ],
            20.0,
            0.5,
        );
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].confidence, 0.95);
    }

    #[test]
    fn boxes_on_one_row_read_left_to_right_and_rows_read_top_to_bottom() {
        let entries = vec![
            entry(200.0, 52.0, 260.0, 72.0, "c", 0.9),
            entry(0.0, 50.0, 80.0, 70.0, "a", 0.9),
            entry(0.0, 10.0, 80.0, 30.0, "first", 0.9),
            entry(100.0, 51.0, 180.0, 71.0, "b", 0.9),
        ];
        let result = rows(&entries, 20.0);
        assert_eq!(texts(&result), ["first", "a b c"]);
        assert_eq!(
            (result[1].bounds.left, result[1].bounds.right),
            (0.0, 260.0)
        );
    }

    #[test]
    fn a_small_box_joins_the_row_it_sits_in_or_starts_its_own() {
        let entries = vec![
            entry(0.0, 10.0, 200.0, 30.0, "message", 0.9),
            // A small time stamp beside the message, a little lower.
            entry(210.0, 20.0, 240.0, 30.0, "09:41", 0.9),
            // Another one far below everything.
            entry(210.0, 200.0, 240.0, 210.0, "09:44", 0.9),
        ];
        let result = rows(&entries, 20.0);
        assert_eq!(texts(&result), ["message 09:41", "09:44"]);
    }

    #[test]
    fn when_every_box_is_small_they_still_make_rows() {
        let entries = vec![
            entry(0.0, 0.0, 30.0, 5.0, "x", 0.9),
            entry(0.0, 200.0, 30.0, 205.0, "y", 0.9),
        ];
        let result = rows(&entries, 100.0);
        assert_eq!(texts(&result), ["x", "y"]);
    }

    /// Five lines `big` pixels high and four lines `small` pixels high under them, each with the
    /// line pitch of ordinary text. Every line is one box, and the last letters reach furthest.
    fn body_and_note(big: f32, small: f32) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut top = 0.0;
        for (index, text) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
            let right = 300.0 - 20.0 * index as f32;
            entries.push(entry(0.0, top, right, top + big, text, 0.9));
            top += big * 1.1;
        }
        top += small;
        // The middles go left as the lines go down, so a wrong row shows as a wrong order.
        for (index, text) in ["one", "two", "three", "four"].into_iter().enumerate() {
            let right = 250.0 - 30.0 * index as f32;
            entries.push(entry(0.0, top, right, top + small, text, 0.9));
            top += small * 0.95;
        }
        entries
    }

    #[test]
    fn small_print_under_big_lines_keeps_its_lines_in_order() {
        for (big, small) in [(28.0, 12.0), (28.0, 14.0), (32.0, 14.0), (40.0, 13.0)] {
            let entries = body_and_note(big, small);
            let quads: Vec<Quad> = entries.iter().map(|e| e.quad).collect();
            let result = rows(&entries, typical_height(&quads));
            assert_eq!(
                texts(&result),
                ["a", "b", "c", "d", "e", "one", "two", "three", "four"],
                "{big} over {small}"
            );
        }
    }

    #[test]
    fn a_small_line_right_under_a_big_one_is_a_row_of_its_own() {
        let entries = vec![
            entry(0.0, 0.0, 100.0, 34.0, "title", 0.9),
            // The boxes touch, and the middle of the lower one is further left.
            entry(0.0, 32.0, 80.0, 50.0, "subtitle", 0.9),
            entry(120.0, 18.0, 160.0, 32.0, "beside", 0.9),
        ];
        let result = rows(&entries, 34.0);
        assert_eq!(texts(&result), ["title beside", "subtitle"]);
    }

    #[test]
    fn small_boxes_side_by_side_are_one_row_of_small_print() {
        let entries = vec![
            entry(0.0, 0.0, 200.0, 30.0, "title", 0.9),
            entry(120.0, 101.0, 180.0, 112.0, "right", 0.9),
            entry(0.0, 100.0, 100.0, 112.0, "left", 0.9),
            entry(0.0, 113.0, 100.0, 125.0, "under", 0.9),
        ];
        let result = rows(&entries, 30.0);
        assert_eq!(texts(&result), ["title", "left right", "under"]);
    }

    #[test]
    fn nothing_makes_no_rows() {
        assert!(rows(&[], 20.0).is_empty());
    }
}

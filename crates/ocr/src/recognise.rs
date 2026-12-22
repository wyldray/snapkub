//! Reads one line with a reader network and turns its answer into text.

use crate::{
    crop::Line,
    dictionary::{CLASS_COUNT, Dictionary},
    error::OcrError,
    limits::{LINE_HEIGHT, MAX_LINE_CHARACTERS, MAX_LINE_WIDTH},
    models,
    network::{Network, answer_values, blank_input, fill_input},
};

/// Narrower lines are padded with mid-grey to this width, which the networks need at least.
const LEAST_WIDTH: usize = 16;

/// One frame of an answer stands for this many columns of the line.
const COLUMNS_PER_FRAME: usize = 8;

/// What a reader made of one line, and how sure it was, from 0 to 1.
#[derive(Clone, PartialEq)]
pub struct Reading {
    pub text: String,
    pub confidence: f32,
    /// Where each character of the text was seen, along the line from 0 (left) to 1 (right).
    pub places: Vec<f32>,
}

impl std::fmt::Debug for Reading {
    /// Never prints the text: it is what the person captured.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Reading({} characters, confidence {})",
            self.text.chars().count(),
            self.confidence
        )
    }
}

impl Reading {
    /// The reading of a line from those of its pieces, each with whether a space goes in front of
    /// it. The confidence is the mean over all characters, as it is for a line read whole.
    pub fn joined<'a>(pieces: impl IntoIterator<Item = (bool, &'a Self)>) -> Self {
        let mut text = String::new();
        let (mut total, mut count) = (0.0f32, 0usize);
        for (after_space, piece) in pieces {
            if after_space {
                text.push(' ');
            }
            text.push_str(&piece.text);
            let characters = piece.text.chars().count();
            total += piece.confidence * characters as f32;
            count += characters;
        }
        Self {
            text,
            confidence: total / count.max(1) as f32,
            // A place along one piece says nothing about the joined line.
            places: Vec::new(),
        }
    }
}

pub struct Reader {
    network: Network,
}

impl Reader {
    pub fn first() -> Result<Self, OcrError> {
        Self::load(models::READER)
    }

    pub fn second() -> Result<Self, OcrError> {
        Self::load(models::SECOND_READER)
    }

    /// Lines come in one at a time with any width, so the width is left free.
    fn load(bytes: &[u8]) -> Result<Self, OcrError> {
        Ok(Self {
            network: Network::load(bytes, [Some(1), Some(3), Some(LINE_HEIGHT), None])?,
        })
    }

    pub fn read(&self, line: &Line, dictionary: &Dictionary) -> Result<Reading, OcrError> {
        let width = line.width.clamp(LEAST_WIDTH, MAX_LINE_WIDTH);
        let mut input = blank_input(&[1, 3, LINE_HEIGHT, width])?;
        fill_input(&mut input, |values| {
            // The three channels are the same grey, from -1 (ink) to 1 (page). Where the line is
            // padded the value stays 0.
            for plane in values.chunks_exact_mut(LINE_HEIGHT * width) {
                for (target, source) in plane
                    .chunks_exact_mut(width)
                    .zip(line.pixels.chunks_exact(line.width.max(1)))
                {
                    for (value, grey) in target.iter_mut().zip(source) {
                        *value = (f32::from(*grey) / 255.0 - 0.5) / 0.5;
                    }
                }
            }
        })?;
        let answer = self.network.run(input)?;
        // The network makes one frame for about eight columns. More than that is not its answer.
        let frames = width.div_ceil(2).div_ceil(2).div_ceil(2);
        let shape = answer.shape().to_vec();
        let [1, count, classes] = shape.as_slice() else {
            return Err(OcrError::Shape);
        };
        if *classes != CLASS_COUNT || *count > frames {
            return Err(OcrError::Shape);
        }
        let probabilities = answer_values(&answer, &shape)?;
        Ok(decode(probabilities, dictionary, line.width))
    }
}

/// Turns the frames of an answer into text. In each frame the likeliest class wins. A run of the
/// same class is one character, a run of "nothing" separates characters, and a character's
/// confidence is the chance at the first frame of its run. The line's confidence is their mean.
/// A character stands in the middle of its run, on a line `width` columns wide.
pub fn decode(probabilities: &[f32], dictionary: &Dictionary, width: usize) -> Reading {
    let mut text = String::new();
    let (mut total, mut count) = (0.0f32, 0u32);
    let mut previous = usize::MAX;
    // The first and last frame of the run of each character.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut in_run = false;
    for (index, frame) in probabilities.chunks_exact(CLASS_COUNT).enumerate() {
        let (class, chance) = likeliest(frame);
        if class != previous {
            in_run = false;
            if class != 0
                && let Some(character) = dictionary.character(class)
                && (count as usize) < MAX_LINE_CHARACTERS
            {
                text.push(character);
                runs.push((index, index));
                total += chance;
                count += 1;
                in_run = true;
            }
        } else if in_run && let Some(run) = runs.last_mut() {
            run.1 = index;
        }
        previous = class;
    }
    let places = runs
        .into_iter()
        .map(|(first, last)| {
            let column = (first + last + 1) * COLUMNS_PER_FRAME / 2;
            (column as f32 / width.max(1) as f32).min(1.0)
        })
        .collect();
    Reading {
        text,
        places,
        confidence: if count == 0 {
            0.0
        } else {
            total / count as f32
        },
    }
}

/// The first class with the highest chance, and the chance clipped to 0..1. Numbers that are
/// not numbers never win, so a damaged frame says "nothing".
fn likeliest(frame: &[f32]) -> (usize, f32) {
    let mut best = (0usize, f32::NEG_INFINITY);
    for (class, chance) in frame.iter().enumerate() {
        if *chance > best.1 {
            best = (class, *chance);
        }
    }
    if best.1 == f32::NEG_INFINITY {
        return (0, 0.0);
    }
    (best.0, best.1.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(data: &[f32], dictionary: &Dictionary) -> Reading {
        decode(
            data,
            dictionary,
            data.len() / CLASS_COUNT * COLUMNS_PER_FRAME,
        )
    }

    /// Frames that each name one class with chance 0.9, the rest of the chance spread thin.
    fn frames(classes: &[usize]) -> Vec<f32> {
        classes
            .iter()
            .flat_map(|class| {
                (0..CLASS_COUNT).map(move |c| if c == *class { 0.9 } else { 0.1 / 529.0 })
            })
            .collect()
    }

    #[test]
    fn a_run_of_one_class_is_one_character() {
        let dictionary = Dictionary::new();
        // "A A" in classes: 32, 32, blank, 32, then space (529), then 33 ("B").
        let reading = decoded(&frames(&[32, 32, 0, 32, 529, 33]), &dictionary);
        assert_eq!(reading.text, "AA B");
    }

    #[test]
    fn nothing_between_equal_classes_keeps_both() {
        let dictionary = Dictionary::new();
        assert_eq!(decoded(&frames(&[32, 0, 32]), &dictionary).text, "AA");
        assert_eq!(decoded(&frames(&[32, 32, 32]), &dictionary).text, "A");
        assert_eq!(decoded(&frames(&[0, 0, 0]), &dictionary).text, "");
    }

    #[test]
    fn confidence_is_the_mean_of_the_first_frame_of_each_run() {
        let dictionary = Dictionary::new();
        let mut data = frames(&[32, 32, 33]);
        // Make the second frame of the first run more sure: it must not count.
        data[CLASS_COUNT + 32] = 0.99;
        data[2 * CLASS_COUNT + 33] = 0.5;
        let reading = decoded(&data, &dictionary);
        assert_eq!(reading.text, "AB");
        assert!(
            (reading.confidence - 0.7).abs() < 1e-6,
            "{}",
            reading.confidence
        );
        assert_eq!(decoded(&frames(&[0]), &dictionary).confidence, 0.0);
    }

    #[test]
    fn a_character_stands_in_the_middle_of_its_run() {
        let dictionary = Dictionary::new();
        // Frame 1 alone, frames 3 to 5, and frame 7, of a line 80 columns wide.
        let classes = [0, 32, 0, 33, 33, 33, 0, 34, 0, 0];
        let reading = decode(&frames(&classes), &dictionary, 80);
        assert_eq!(reading.text, "ABC");
        assert_eq!(reading.places, [12.0 / 80.0, 36.0 / 80.0, 60.0 / 80.0]);
        // Padding past the end of a narrow line is still the end.
        assert_eq!(decode(&frames(&[0, 32]), &dictionary, 4).places, [1.0]);
    }

    #[test]
    fn frames_with_numbers_that_are_not_numbers_say_nothing() {
        let dictionary = Dictionary::new();
        let mut data = frames(&[32, 33, 34]);
        for value in data.iter_mut().skip(CLASS_COUNT).take(CLASS_COUNT) {
            *value = f32::NAN;
        }
        assert_eq!(decoded(&data, &dictionary).text, "AC");
        let mut infinite = frames(&[32]);
        infinite[33] = f32::INFINITY;
        let reading = decoded(&infinite, &dictionary);
        assert_eq!(reading.text, "B");
        assert_eq!(reading.confidence, 1.0);
        let all_nan = vec![f32::NAN; CLASS_COUNT * 3];
        assert_eq!(decoded(&all_nan, &dictionary).text, "");
    }

    #[test]
    fn a_partial_frame_at_the_end_is_ignored() {
        let dictionary = Dictionary::new();
        let mut data = frames(&[32]);
        data.extend([0.5; 10]);
        assert_eq!(decoded(&data, &dictionary).text, "A");
    }

    #[test]
    fn a_line_never_comes_out_longer_than_the_limit() {
        let dictionary = Dictionary::new();
        let classes: Vec<usize> = (0..MAX_LINE_CHARACTERS * 2)
            .flat_map(|i| [32 + i % 2, 0])
            .collect();
        assert_eq!(
            decoded(&frames(&classes), &dictionary).text.chars().count(),
            MAX_LINE_CHARACTERS
        );
    }

    #[test]
    fn pieces_are_joined_with_a_space_only_where_one_was_cut() {
        let piece = |text: &str, confidence| Reading {
            text: text.to_owned(),
            confidence,
            places: Vec::new(),
        };
        let pieces = [piece("one two", 0.9), piece("three", 0.5), piece("", 0.0)];
        let spaces = [false, true, false];
        let whole = Reading::joined(spaces.into_iter().zip(&pieces));
        assert_eq!(whole.text, "one two three");
        // Seven characters at 0.9 and five at 0.5. The empty piece does not count.
        assert!((whole.confidence - 8.8 / 12.0).abs() < 1e-6);
        let thai = Reading::joined([(false, &piece("ภา", 0.8)), (false, &piece("พ", 0.8))]);
        assert_eq!(thai.text, "ภาพ");
        assert_eq!(Reading::joined([]).confidence, 0.0);
    }

    #[test]
    fn debug_output_never_shows_the_text() {
        let reading = Reading {
            text: "secret".to_owned(),
            confidence: 0.5,
            places: Vec::new(),
        };
        let shown = format!("{reading:?}");
        assert!(!shown.contains("secret") && shown.contains("6 characters"));
    }
}

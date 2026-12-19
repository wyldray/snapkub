//! The bounds that keep one picture from costing more than a fixed amount of memory and time,
//! whatever it holds. A picture beyond a bound is read as far as the bound allows, and the answer
//! says that a part is missing. It is never an error.

use application::ports::TextReading;

/// Lines of text found in one picture.
pub const MAX_BOXES: usize = TextReading::MOST_LINES;

/// Boxes found by single tiles before the ones of one line are joined. Neighbouring tiles see
/// the same line twice, so this is a few times `MAX_BOXES`. The time that joining takes grows with
/// the square of this number. At this many it is about a second and a half in the worst case.
pub const MAX_CANDIDATES: usize = 12_000;

/// Every line is read at this height, in pixels.
pub const LINE_HEIGHT: usize = 48;

/// The widest a line may be at that height. The reader was trained on lines up to this width.
/// Wider ones are read in pieces.
pub const MAX_LINE_WIDTH: usize = 3_200;

/// Pieces read in one picture. Most lines are one piece, so this is as many as there are lines.
pub const MAX_PIECES: usize = MAX_BOXES;

/// The characters of one piece. The reader makes one frame for each eight pixels of width, so this
/// can never be reached by an honest line. It holds anyway.
pub const MAX_LINE_CHARACTERS: usize = 400;

/// All the text of one picture, in characters.
pub const MAX_TEXT_CHARACTERS: usize = TextReading::MOST_CHARACTERS;

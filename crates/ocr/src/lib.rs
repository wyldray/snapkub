//! Reads Thai and English text from a picture, offline, on the CPU.
//!
//! The pipeline follows the OpenThai OCR models: a detector finds lines of text, each line is cut
//! out and flattened to dark letters on a light ground, and a reader turns it into characters.
//! The detector works on overlapping tiles of a fixed size, so the memory it needs depends on
//! the tile and not on the size of the picture. The models are part of the program, nothing is
//! read from disk, nothing is sent anywhere, and nothing is logged.
//!
//! Every picture is untrusted. The bounds in [`limits`] hold whatever it contains.

#![forbid(unsafe_code)]

mod contour;
mod crop;
mod detect;
mod dictionary;
mod error;
mod layout;
pub mod limits;
mod models;
mod network;
mod raster;
mod reader;
mod recognise;
mod shape;
mod split;
mod spots;
mod text;
mod tiles;
mod tuning;

pub use error::OcrError;
pub use reader::OpenThaiReader;
pub use text::canonical;
pub use tuning::Tuning;

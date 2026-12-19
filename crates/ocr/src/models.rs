//! The models and the character list, linked into the program so nothing is read at run time.

/// Finds lines of text.
pub const DETECTOR: &[u8] = include_bytes!("../../../models/openthai-ocr-text/det.onnx");
/// Reads one line.
pub const READER: &[u8] = include_bytes!("../../../models/openthai-ocr-text/rec.onnx");
/// A second reader, asked only about lines where Latin letters sit inside Thai words.
pub const SECOND_READER: &[u8] = include_bytes!("../../../models/openthai-ocr-text/rec2.onnx");
/// One character per line. Line `n` (from one) is class `n` of the readers.
pub const DICTIONARY: &str = include_str!("../../../models/openthai-ocr-text/rec_dict.txt");

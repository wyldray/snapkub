//! The whole reader on two small real pictures: a line of Thai and two lines of English.
//!
//! The pictures are crops of the test screens the reader was measured on. They sit in
//! `tests/data` and are cut so that each holds only lines the reader gets exactly right. The
//! three tests together take about three seconds in a debug build.

use application::ports::{PictureCodec, TextReader};
use ocr::OpenThaiReader;
use platform::codec::PngCodec;

fn read(png: &[u8]) -> Result<Vec<String>, String> {
    let picture = PngCodec.decode(png).map_err(|e| e.to_string())?;
    let lines = OpenThaiReader::new()
        .read(&picture)
        .map_err(|e| e.to_string())?;
    Ok(lines.into_iter().map(|line| line.text).collect())
}

#[test]
fn a_thai_line_is_read_exactly() {
    let rows = read(include_bytes!("data/thai_line.png")).expect("a reading");
    assert_eq!(rows, ["ยืนยันการลบภาพ"]);
}

#[test]
fn two_english_lines_are_read_in_order() {
    let rows = read(include_bytes!("data/english_lines.png")).expect("a reading");
    assert_eq!(
        rows,
        [
            "About this app",
            "Capture any part of your screen with a single shortcut."
        ]
    );
}

#[test]
fn a_picture_with_no_text_gives_no_lines() {
    let blank = domain::picture::Picture::new(
        domain::geometry::PxSize::new(300, 200),
        vec![0xFFFF_FFFF; 300 * 200],
    )
    .expect("a picture");
    assert!(
        OpenThaiReader::new()
            .read(&blank)
            .expect("a reading")
            .is_empty()
    );
}

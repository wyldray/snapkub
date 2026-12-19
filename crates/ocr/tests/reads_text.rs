//! The whole reader on two small real pictures: a line of Thai and two lines of English.
//!
//! The pictures are crops of the test screens the reader was measured on. They sit in
//! `tests/data` and are cut so that each holds only lines the reader gets exactly right. The
//! tests together take about ten seconds in a debug build.

use application::ports::{PictureCodec, TextReader, TextReading};
use domain::{
    geometry::{PxPoint, PxSize},
    picture::Picture,
};
use ocr::OpenThaiReader;
use platform::codec::PngCodec;

const THAI: &[u8] = include_bytes!("data/thai_line.png");
const ENGLISH: &[u8] = include_bytes!("data/english_lines.png");
const WHITE: u32 = 0xFFFF_FFFF;

fn picture(png: &[u8]) -> Result<Picture, String> {
    PngCodec.decode(png).map_err(|e| e.to_string())
}

/// The text of every row. Nothing may be missing.
fn read(picture: &Picture) -> Result<Vec<String>, String> {
    let reading = OpenThaiReader::new()
        .read(picture)
        .map_err(|e| e.to_string())?;
    if reading.is_partial {
        return Err("a part is missing".to_owned());
    }
    Ok(reading.lines.into_iter().map(|line| line.text).collect())
}

/// One long line: a strip of a picture (its left, right, top and bottom) many times over, with
/// `gap` empty columns after each.
fn repeated(
    source: &Picture,
    strip: (i32, i32, i32, i32),
    gap: i32,
    times: i32,
) -> Result<Picture, String> {
    let (left, right, top, bottom) = strip;
    let step = right - left + gap;
    let size = PxSize::new(step * times + 40, bottom - top + 40);
    let pixels = (0..size.h)
        .flat_map(|y| (0..size.w).map(move |x| (x - 20, y - 20)))
        .map(|(x, y)| {
            let inside = (0..step * times).contains(&x) && (0..bottom - top).contains(&y);
            let column = x.rem_euclid(step);
            if inside && column < right - left {
                source
                    .pixel(PxPoint::new(left + column, top + y))
                    .unwrap_or(WHITE)
            } else {
                WHITE
            }
        })
        .collect();
    Picture::new(size, pixels).map_err(|e| e.to_string())
}

#[test]
fn a_thai_line_is_read_exactly() {
    let rows = read(&picture(THAI).expect("a picture")).expect("a reading");
    assert_eq!(rows, ["ยืนยันการลบภาพ"]);
}

#[test]
fn two_english_lines_are_read_in_order() {
    let rows = read(&picture(ENGLISH).expect("a picture")).expect("a reading");
    assert_eq!(
        rows,
        [
            "About this app",
            "Capture any part of your screen with a single shortcut."
        ]
    );
}

#[test]
fn a_line_much_wider_than_the_reader_takes_is_read_to_its_end() {
    let sentence = "Capture any part of your screen with a single shortcut.";
    let source = picture(ENGLISH).expect("a picture");
    let wide = repeated(&source, (14, 363, 51, 65), 5, 10).expect("a picture");
    assert_eq!(read(&wide).expect("a reading"), [[sentence; 10].join(" ")]);
}

#[test]
fn a_wide_thai_line_gets_no_spaces_where_it_was_cut() {
    let source = picture(THAI).expect("a picture");
    let wide = repeated(&source, (22, 210, 18, 40), 2, 20).expect("a picture");
    assert_eq!(read(&wide).expect("a reading"), ["ยืนยันการลบภาพ".repeat(20)]);
}

#[test]
fn a_picture_with_no_text_gives_no_lines() {
    let blank = Picture::new(PxSize::new(300, 200), vec![WHITE; 300 * 200]).expect("a picture");
    let reading = OpenThaiReader::new().read(&blank).expect("a reading");
    assert_eq!(reading, TextReading::default());
}

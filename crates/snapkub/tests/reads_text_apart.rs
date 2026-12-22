//! The program that people run, started as the process that reads text.

use std::{
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use application::ports::{PictureCodec, PortError, PrivateSpots, TextReading};
use domain::{geometry::PxSize, picture::Picture};
use platform::{codec::PngCodec, host::Host, reading::Reader};

const THAI: &[u8] = include_bytes!("../../ocr/tests/data/thai_line.png");
/// A made-up phone number and e-mail address.
const PRIVATE: &[u8] = include_bytes!("../../ocr/tests/data/private_light.png");

fn reader() -> Result<Reader, PortError> {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_snapkub"));
    Ok(Reader::new(Host::new()?.waker()).with_program(program))
}

fn read(reader: &mut Reader, png: &[u8]) -> Result<Option<TextReading>, PortError> {
    reader.read(Arc::from(png))?;
    let since = Instant::now();
    loop {
        if let Some(answer) = reader.answer() {
            return Ok(answer);
        }
        assert!(since.elapsed() < Duration::from_secs(100), "no answer");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn text_comes_back_from_the_other_process() {
    let mut reader = reader().unwrap();
    let reading = read(&mut reader, THAI).unwrap().unwrap();
    assert!(!reading.is_partial);
    assert_eq!(reading.lines.len(), 1);
    let line = &reading.lines[0];
    assert!(line.text.chars().count() > 5);
    let size = PngCodec.decode(THAI).unwrap().size();
    assert!(line.place.w > 0 && line.place.right() <= size.w);
    assert!(line.place.h > 0 && line.place.bottom() <= size.h);
    // A picture without text is an answer too.
    let white = Picture::new(PxSize::new(64, 64), vec![0xFFFF_FFFF; 64 * 64]).unwrap();
    let png = PngCodec.encode(&white).unwrap();
    let reading = read(&mut reader, &png).unwrap();
    assert_eq!(reading, Some(TextReading::default()));
}

#[test]
fn what_is_no_picture_gives_no_answer_and_the_app_lives_on() {
    let mut reader = reader().unwrap();
    assert!(read(&mut reader, b"not a picture").unwrap().is_none());
    // It looks like one until it is opened.
    let half = THAI.get(..THAI.len() / 2).unwrap();
    assert!(read(&mut reader, half).unwrap().is_none());
    assert!(!reader.is_reading());
}

fn find(reader: &mut Reader, png: &[u8]) -> Result<Option<PrivateSpots>, PortError> {
    reader.find_private(Arc::from(png))?;
    let since = Instant::now();
    loop {
        if let Some(spots) = reader.spots() {
            return Ok(spots);
        }
        assert!(since.elapsed() < Duration::from_secs(100), "no answer");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn private_places_come_back_from_the_other_process() {
    let mut reader = reader().unwrap();
    let spots = find(&mut reader, PRIVATE).unwrap().unwrap();
    assert!(!spots.is_partial);
    assert_eq!(spots.places.len(), 2);
    // Nothing private is an answer too, and no answer is something else.
    let spots = find(&mut reader, THAI).unwrap();
    assert_eq!(spots, Some(PrivateSpots::default()));
    let half = THAI.get(..THAI.len() / 2).unwrap();
    assert!(find(&mut reader, half).unwrap().is_none());
    assert!(find(&mut reader, b"not a picture").is_err());
    assert!(!reader.is_reading());
}

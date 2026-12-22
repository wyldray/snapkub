//! The whole finder on five small synthetic pictures. Every name, number and address in them is
//! made up.
//!
//! They were drawn by a browser, and the box of each secret is that of its ink, measured on the
//! picture. The tests together take some seconds in a debug build.

use application::ports::{PictureCodec, PrivateSpots, TextReader};
use domain::{geometry::PxPoint, picture::Picture};
use ocr::OpenThaiReader;
use platform::codec::PngCodec;

/// Left, top, right and bottom; the last two are just outside.
type Ink = (i32, i32, i32, i32);

fn find(png: &[u8]) -> Result<(Picture, PrivateSpots), String> {
    let picture = PngCodec.decode(png).map_err(|e| e.to_string())?;
    let spots = OpenThaiReader::new()
        .find_private(&picture)
        .map_err(|e| e.to_string())?;
    Ok((picture, spots))
}

/// Every secret is wholly covered, nothing is covered where there is none, and no other text of
/// the picture is covered by more than a sliver.
fn check(png: &[u8], secrets: &[Ink], others: &[Ink]) -> Result<(), String> {
    let (picture, spots) = find(png)?;
    assert!(!spots.is_partial);
    let size = picture.size();
    for place in &spots.places {
        assert!(place.x >= 0 && place.y >= 0 && place.w > 0 && place.h > 0);
        assert!(place.right() <= size.w && place.bottom() <= size.h);
    }
    let pixels = |(left, top, right, bottom): Ink| {
        (top..bottom).flat_map(move |y| (left..right).map(move |x| PxPoint::new(x, y)))
    };
    let is_covered = |p: PxPoint| spots.places.iter().any(|place| place.contains(p));
    for (number, secret) in secrets.iter().enumerate() {
        assert!(
            pixels(*secret).all(is_covered),
            "secret {number} of {:?}",
            spots.places
        );
    }
    for place in &spots.places {
        assert!(
            secrets
                .iter()
                .any(|secret| pixels(*secret).any(|p| place.contains(p))),
            "a place with no secret: {place:?}"
        );
    }
    for (number, other) in others.iter().enumerate() {
        let covered = pixels(*other).filter(|p| is_covered(*p)).count();
        assert!(covered * 5 <= pixels(*other).count(), "other text {number}");
    }
    Ok(())
}

#[test]
fn a_phone_and_an_address_on_a_light_page_and_not_the_price() -> Result<(), String> {
    check(
        include_bytes!("data/private_light.png"),
        &[(158, 16, 253, 27), (53, 48, 226, 64)],
        &[(80, 83, 146, 96), (219, 83, 299, 96)],
    )
}

#[test]
fn an_id_and_an_account_on_a_dark_page_and_not_the_document_number() -> Result<(), String> {
    check(
        include_bytes!("data/private_dark.png"),
        &[(119, 14, 234, 24), (93, 43, 184, 53)],
        &[(93, 72, 146, 85), (193, 72, 208, 82)],
    )
}

#[test]
fn small_english_text_with_a_card_and_not_the_dates() -> Result<(), String> {
    check(
        include_bytes!("data/private_small.png"),
        &[(43, 12, 149, 21), (51, 37, 186, 49), (52, 87, 142, 96)],
        &[(177, 12, 206, 21), (44, 62, 89, 73), (137, 62, 198, 71)],
    )
}

#[test]
fn a_line_read_in_pieces_is_covered_in_the_right_places() -> Result<(), String> {
    check(
        include_bytes!("data/private_long.png"),
        &[(507, 18, 601, 29), (684, 17, 824, 33), (1337, 18, 1441, 29)],
        &[(935, 18, 995, 30), (1121, 18, 1179, 31)],
    )
}

#[test]
fn tilted_lines_are_covered() -> Result<(), String> {
    check(
        include_bytes!("data/private_tilted.png"),
        &[(83, 29, 176, 45), (62, 98, 218, 119)],
        &[],
    )
}

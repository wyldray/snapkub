//! Draws the app's mark in every size that Windows asks a program for, and puts them into one icon
//! file. `cargo run --release -p ui --example icon -- assets/icon/snapkub.ico`
#![allow(clippy::unwrap_used)]

use std::{fs, sync::Arc};

use application::ports::PictureCodec;
use domain::{
    geometry::{DipRect, PxPoint, PxSize, Scale},
    picture::Picture,
};
use platform::{codec::PngCodec, dib::Dib};
use ui::{icons, painter::Studio};

/// For the title bar, the taskbar and File Explorer at 100% to 400%.
const SIDES: [u8; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 0];
const LARGEST: i32 = 256;

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let studio = Studio::new().unwrap();
    let pictures = SIDES.map(|side| drawn(&studio, width(side)));
    let mut file = Vec::new();
    for word in [0, 1, SIDES.len() as u16] {
        file.extend(word.to_le_bytes());
    }
    let mut at = file.len() + 16 * SIDES.len();
    for (side, png) in SIDES.iter().zip(&pictures) {
        // Width and height, no palette, one plane of 32 bits.
        file.extend([*side, *side, 0, 0, 1, 0, 32, 0]);
        file.extend((png.len() as u32).to_le_bytes());
        file.extend((at as u32).to_le_bytes());
        at += png.len();
    }
    for png in &pictures {
        file.extend(&**png);
    }
    fs::write(path, file).unwrap();
}

/// An icon file has one byte for a side, so it writes the largest one as 0.
fn width(side: u8) -> i32 {
    if side == 0 { LARGEST } else { i32::from(side) }
}

fn drawn(studio: &Studio, side: i32) -> Arc<[u8]> {
    let size = PxSize::new(side, side);
    let mut dib = Dib::new(size).unwrap();
    let all = DipRect::new(0.0, 0.0, side as f32, side as f32);
    studio
        .paint(&mut dib, Scale::ONE, PxPoint::default(), |p| {
            icons::mark(p, all);
        })
        .unwrap();
    let pixels = dib.argb().iter().map(|pixel| plain(*pixel)).collect();
    PngCodec
        .encode(&Picture::new(size, pixels).unwrap())
        .unwrap()
}

/// Windows draws with colours that are darkened where they are seen through. A file has the colour
/// itself.
fn plain(pixel: u32) -> u32 {
    let [alpha, colours @ ..] = pixel.to_be_bytes();
    let [r, g, b] = colours.map(|c| {
        let whole = u32::from(c) * 255 / u32::from(alpha).max(1);
        whole.min(255) as u8
    });
    u32::from_be_bytes([alpha, r, g, b])
}

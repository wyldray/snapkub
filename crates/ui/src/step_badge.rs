//! Draws a step number with what lies behind it, on a picture and on the buttons where people choose
//! the kind.

use domain::{
    document::{BADGE_FONT_SIZE, BADGE_RADIUS, BADGE_TIP, Badge},
    geometry::{DipPoint, DipRect},
};

use crate::{
    painter::{Align, Painter, Type},
    theme::Colour,
};

/// The paths are drawn in a square of this side, with the number in the middle and the tip at the
/// right edge.
const VIEW: f32 = 2.0 * BADGE_TIP;
const DROP: &str = "M60 30C52 33 44 47 30 47A17 17 0 0 1 30 13C44 13 52 27 60 30Z";
const NEEDLE: &str = "M60 30L42 39.5V20.5Z";
const TAIL: &str = "M60 30L36 41V19Z";
const SIGN: &str = "M17.5 14.5H41L60 30L41 45.5H17.5A4 4 0 0 1 13.5 41.5V18.5A4 4 0 0 1 17.5 14.5Z";

/// Numbers with three digits need smaller ones to stay in their badge.
const LONG_NUMBER: usize = 3;
const LONG_NUMBER_SIZE: f32 = 0.74;
/// Digits are as high as 0.74 of their size, so half of that puts them in the middle.
const HALF_A_DIGIT: f32 = 0.37;

#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub body: Colour,
    /// Behind the number, where that is not the body.
    pub middle: Colour,
    /// The number on the body.
    pub on_body: Colour,
}

/// `at` is the middle of the number, `aim` the direction of the tip and `unit` how large a design unit
/// is.
pub fn paint(
    p: &Painter,
    badge: Badge,
    (at, aim): (DipPoint, f32),
    unit: f32,
    colours: &Colours,
    number: &str,
) {
    let body = colours.body;
    let square = |half: f32| {
        let half = half * unit;
        DipRect::new(at.x - half, at.y - half, 2.0 * half, 2.0 * half)
    };
    let turned = |path: &str| {
        p.turned(at, 1.0, aim.to_degrees(), || {
            p.shape(path, VIEW, square(VIEW / 2.0), body);
        });
    };
    let disc = |radius: f32, colour: Colour| p.dot(at, radius * unit, colour);
    // How much of the usual size the digits have, and whether they are on the light middle.
    let (size, is_on_middle) = match badge {
        Badge::Disc => {
            disc(BADGE_RADIUS, body);
            (1.0, false)
        }
        Badge::Drop => {
            turned(DROP);
            (1.0, false)
        }
        Badge::Pin => {
            turned(DROP);
            disc(12.5, colours.middle);
            (0.82, true)
        }
        Badge::Needle => {
            turned(NEEDLE);
            disc(BADGE_RADIUS, body);
            (1.0, false)
        }
        Badge::Bubble => {
            turned(TAIL);
            p.fill(square(15.5), 5.0 * unit, body);
            (1.0, false)
        }
        Badge::Sign => {
            turned(SIGN);
            (1.0, false)
        }
        Badge::Ring => {
            disc(BADGE_RADIUS, body);
            disc(BADGE_RADIUS - 3.0, colours.middle);
            (0.9, true)
        }
        Badge::Tile => {
            p.fill(square(16.0), 4.0 * unit, body);
            (1.0, false)
        }
    };
    let long = if number.len() < LONG_NUMBER {
        1.0
    } else {
        LONG_NUMBER_SIZE
    };
    let style = Type::medium(BADGE_FONT_SIZE * size * long * unit);
    let ink = if is_on_middle { body } else { colours.on_body };
    let foot = DipPoint {
        x: at.x,
        y: at.y + HALF_A_DIGIT * style.size,
    };
    p.words(number, foot, style, Align::Centre, ink);
}

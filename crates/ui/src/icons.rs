//! The design's icons: SVG path data on a 24 unit square, drawn as round strokes.

use domain::geometry::{DipPoint, DipRect};

use crate::{
    painter::Painter,
    theme::{Colour, SNAP, WHITE},
};

pub const VIEW: f32 = 24.0;
pub const STROKE: f32 = 2.2;

pub const PICTURE: &str = "M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zM4.5 16.5l4.3-4.3 4 4 2.7-2.7 4 4M15.5 8.5h.01";
pub const SLIDERS: &str = "M4 8h7M18 8h2M4 16h2M13 16h7M12 8a2.7 2.7 0 1 0 5.4 0a2.7 2.7 0 1 0-5.4 0M7 16a2.7 2.7 0 1 0 5.4 0a2.7 2.7 0 1 0-5.4 0";
pub const POWER: &str = "M12 4v7M7.5 7a7.2 7.2 0 1 0 9 0";
pub const CLOSE: &str = "M17.5 6.5l-11 11M6.5 6.5l11 11";

const UPPER_BLADE: &str = "M3.2 7a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0-5.6 0M8.2 8.9L19 19";
const LOWER_BLADE: &str = "M3.2 17a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0-5.6 0M8.2 15.1L19 5";

/// The scissors. `open` turns each blade by that many degrees, for the moment of the cut.
pub fn scissors(p: &Painter, r: DipRect, stroke: f32, open: f32, colour: Colour) {
    for (blade, way) in [(UPPER_BLADE, 1.0), (LOWER_BLADE, -1.0)] {
        p.turned(r.centre(), 1.0, way * open, || {
            p.icon(blade, VIEW, r, stroke, colour);
        });
    }
}

/// The app's own mark: white scissors on orange. Fills `r`.
pub fn mark(p: &Painter, r: DipRect) {
    let unit = r.w / 32.0;
    p.fill(r, 7.0 * unit, SNAP);
    scissors(p, r.inset(5.0 * unit), 2.6, 0.0, WHITE);
}

/// How far the blades stand apart at a share of the cut's time.
pub fn blade_angle(time: f32) -> f32 {
    if time <= 0.5 {
        8.0 + (-24.0 - 8.0) * time * 2.0
    } else {
        -24.0 * (2.0 - time * 2.0)
    }
}

/// The middle of a square of `side` at the left end of `r`.
pub fn leading(r: DipRect, pad: f32, side: f32) -> DipRect {
    let c = DipPoint {
        x: r.x + pad + side / 2.0,
        y: r.centre().y,
    };
    DipRect::new(c.x - side / 2.0, c.y - side / 2.0, side, side)
}

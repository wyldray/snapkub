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
pub const EDIT: &str = "M4.5 19.5l1-4.3L16 4.8a2.3 2.3 0 0 1 3.3 3.3L8.8 18.5z";
pub const PIN: &str = "M9 4h6l-.8 6 3.3 3.8h-11L9.8 10zM12 13.8V20.5";
pub const SAVE: &str = "M12 4v11M7.5 10.8L12 15.3l4.5-4.5M5 19.8h14";
pub const DOWN: &str = "M6 9.5l6 6 6-6";
pub const TICK: &str = "M5 12.5l4.5 4.5L19.5 7";
pub const READ: &str = "M4 8V6.5A2.5 2.5 0 0 1 6.5 4H8M4 16v1.5A2.5 2.5 0 0 0 6.5 20H8M16 4h1.5A2.5 2.5 0 0 1 20 6.5V8M16 20h1.5a2.5 2.5 0 0 0 2.5-2.5V16M8.5 9h7M12 9v6.5";
pub const MORE: &str =
    "M13 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-7M18.5 2.5v6M15.5 5.5h6";
pub const MINUS: &str = "M5.5 12h13";
pub const PLUS: &str = "M12 5.5v13M5.5 12h13";
pub const COPY: &str = "M9 11a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2zM15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3";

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

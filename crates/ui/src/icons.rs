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
/// The buttons that every window has, beside the one for closing.
pub const MINIMISE: &str = "M6.5 12h11";
pub const FILL: &str = "M6.5 7.5a1 1 0 0 1 1-1h9a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1z";
pub const UNFILL: &str = "M9 9V7.5a1 1 0 0 1 1-1h6.5a1 1 0 0 1 1 1V14a1 1 0 0 1-1 1H15M6.5 10a1 1 0 0 1 1-1h6.5a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1H7.5a1 1 0 0 1-1-1z";
pub const EDIT: &str = "M4.5 19.5l1-4.3L16 4.8a2.3 2.3 0 0 1 3.3 3.3L8.8 18.5z";
pub const PIN: &str = "M9 4h6l-.8 6 3.3 3.8h-11L9.8 10zM12 13.8V20.5";
pub const SAVE: &str = "M12 4v11M7.5 10.8L12 15.3l4.5-4.5M5 19.8h14";
/// A tall page, and the way down along it.
pub const LONG: &str = "M5.5 3.5h6a1.5 1.5 0 0 1 1.5 1.5v14a1.5 1.5 0 0 1-1.5 1.5h-6a1.5 1.5 0 0 1-1.5-1.5V5a1.5 1.5 0 0 1 1.5-1.5zM18.5 5v13.5M15.8 15.8l2.7 2.7 2.7-2.7";
/// A camera for films.
pub const VIDEO: &str = "M4.5 6.5h9.5a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5H4.5A1.5 1.5 0 0 1 3 16V8a1.5 1.5 0 0 1 1.5-1.5zM15.5 10.8L21 7.8v8.4l-5.5-3";
/// A screen with a phone in front of it.
pub const DEVICES: &str = "M9.8 17H5a1.5 1.5 0 0 1-1.5-1.5v-9A1.5 1.5 0 0 1 5 5h11.5A1.5 1.5 0 0 1 18 6.5M14.7 10h4.6a1.5 1.5 0 0 1 1.5 1.5v6.5a1.5 1.5 0 0 1-1.5 1.5h-4.6a1.5 1.5 0 0 1-1.5-1.5v-6.5a1.5 1.5 0 0 1 1.5-1.5z";
pub const FIND: &str = "M4.5 10.5a6 6 0 1 0 12 0a6 6 0 1 0-12 0M15 15l4.5 4.5";
/// A clock.
pub const LATER: &str = "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M12 7.5V12l3 2";
pub const DOWN: &str = "M6 9.5l6 6 6-6";
pub const TICK: &str = "M5 12.5l4.5 4.5L19.5 7";
pub const READ: &str = "M4 8V6.5A2.5 2.5 0 0 1 6.5 4H8M4 16v1.5A2.5 2.5 0 0 0 6.5 20H8M16 4h1.5A2.5 2.5 0 0 1 20 6.5V8M16 20h1.5a2.5 2.5 0 0 0 2.5-2.5V16M8.5 9h7M12 9v6.5";
pub const MORE: &str =
    "M13 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-7M18.5 2.5v6M15.5 5.5h6";
pub const BIN: &str = "M4.5 7h15M10 11v5.5M14 11v5.5M6.5 7l.9 12.5h9.2l.9-12.5M9.5 7V4.5h5V7";
pub const WARNING: &str = "M12 4.5 21 19.5H3zM12 10v4M12 16.6v.2";
pub const MINUS: &str = "M5.5 12h13";
pub const PLUS: &str = "M12 5.5v13M5.5 12h13";
pub const COPY: &str = "M9 11a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2zM15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3";
pub const AGAIN: &str =
    "M19.5 12a7.5 7.5 0 1 1-7.5-7.5c2.1 0 4.1.9 5.6 2.3L19.5 8.7M19.5 4.5v4.2h-4.2";

pub const UNDO: &str = "M9 14L5 10l4-4M5 10h10a4.5 4.5 0 0 1 0 9h-2";
pub const REDO: &str = "M15 14l4-4-4-4M19 10H9a4.5 4.5 0 0 0 0 9h2";
pub const HIGHLIGHTER: &str =
    "M3 19h4L17.5 8.5a2.8 2.8 0 1 0-4-4L3 15v4M12.5 5.5l4 4M4.5 13.5l4 4M21 15v4h-8l4-4z";
pub const ARROW: &str = "M17 7L6 18M8 7h9v9";
pub const FIGURE: &str = "M5 6a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1z";
/// The lower half of the figure, cut from corner to corner.
pub const HALF: &str = "M19 6v12a1 1 0 0 1-1 1H6z";
pub const FOLDER: &str = "M3 6.5A1.5 1.5 0 0 1 4.5 5h4.7l2.5 2.7h7.8A1.5 1.5 0 0 1 21 9.2v8.3a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z";
pub const SMILE: &str =
    "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M8.8 9.8v.01M15.2 9.8v.01M8 14a4.8 4.8 0 0 0 8 0";
pub const TEXT: &str = "M6 8V5h12v3M12 5v14M9 19h6";
pub const STEP: &str = "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M10 10l2-2v8";
pub const COVER: &str = "M4 5h10M4 10h16v4H4zM4 19h7";
/// The part of `COVER` that is filled.
pub const COVER_BAR: &str = "M4 10h16v4H4z";
pub const CROP: &str = "M8 4v11a1 1 0 0 0 1 1h11M4 8h11a1 1 0 0 1 1 1v11";
pub const BACKDROP: &str =
    "M4 5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1zM8 8h8v8H8z";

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

//! What lies behind a step number. Most kinds have a tip that points at what the step is about.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use super::geom::{PicPoint, PicRect};
use super::mark::BADGE_RADIUS;

/// From the middle of the number to the tip. The same for every kind, so that a tip stays where it
/// points when people try another kind.
pub const BADGE_TIP: f32 = 30.0;

/// Straight down, as a pin on a map.
pub const DOWN: f32 = FRAC_PI_2;

/// The eight directions in steps of 45 degrees, the best one first. The number hangs above its tip
/// unless the edge of the picture is in the way.
const DIRECTIONS: [f32; 8] = [
    DOWN,
    FRAC_PI_4,
    3.0 * FRAC_PI_4,
    -DOWN,
    -3.0 * FRAC_PI_4,
    -FRAC_PI_4,
    0.0,
    4.0 * FRAC_PI_4,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Badge {
    Disc,
    #[default]
    Drop,
    /// A drop with a light middle.
    Pin,
    /// A disc with a short sharp tail.
    Needle,
    /// A box with a tail, as around the words of a comic.
    Bubble,
    /// A sign whose one end is sharp.
    Sign,
    /// Only the line of a disc, with a light middle.
    Ring,
    Tile,
}

impl Badge {
    /// In the order in which people see them.
    pub const ALL: [Self; 8] = [
        Self::Drop,
        Self::Pin,
        Self::Needle,
        Self::Bubble,
        Self::Sign,
        Self::Disc,
        Self::Ring,
        Self::Tile,
    ];

    pub fn points(self) -> bool {
        !matches!(self, Self::Disc | Self::Ring | Self::Tile)
    }

    /// The tip of a badge around a number at `at` that points in the direction `aim`.
    pub fn tip(self, at: PicPoint, aim: f32, density: f32) -> Option<PicPoint> {
        self.points().then(|| towards(at, aim, BADGE_TIP * density))
    }

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Disc => "disc",
            Self::Drop => "drop",
            Self::Pin => "pin",
            Self::Needle => "needle",
            Self::Bubble => "bubble",
            Self::Sign => "sign",
            Self::Ring => "ring",
            Self::Tile => "tile",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|badge| badge.key() == key)
    }
}

/// Where the number goes when its tip is at `tip`, and the direction that the tip points in. All of
/// the number is in `area` if there is a direction that allows it.
pub(super) fn hung_on(tip: PicPoint, area: PicRect, density: f32) -> (PicPoint, f32) {
    let inner = area.grow(-BADGE_RADIUS * density);
    let number = |aim: f32| towards(tip, aim, -BADGE_TIP * density);
    let fitting = DIRECTIONS
        .into_iter()
        .find(|aim| inner.contains(number(*aim)));
    let aim = fitting.unwrap_or(DOWN);
    (number(aim), aim)
}

/// The direction from one point to another, in steps of 45 degrees if people want that. `None` when
/// they are the same.
pub(super) fn direction(from: PicPoint, to: PicPoint, in_steps: bool) -> Option<f32> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if dx.hypot(dy) <= f32::EPSILON {
        return None;
    }
    let aim = dy.atan2(dx);
    Some(if in_steps {
        (aim / FRAC_PI_4).round() * FRAC_PI_4
    } else {
        aim
    })
}

pub(super) fn towards(from: PicPoint, aim: f32, distance: f32) -> PicPoint {
    from.offset(aim.cos() * distance, aim.sin() * distance)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: PicRect = PicRect::new(0.0, 0.0, 400.0, 300.0);

    #[test]
    fn a_number_hangs_above_its_tip_and_turns_away_from_the_edges() {
        for (x, y, dx, dy) in [
            (200.0, 150.0, 0.0, -30.0),
            (200.0, 5.0, 0.0, 30.0),
            (2.0, 150.0, 21.2, -21.2),
            (398.0, 150.0, -21.2, -21.2),
            (2.0, 2.0, 21.2, 21.2),
            (398.0, 2.0, -21.2, 21.2),
        ] {
            let tip = PicPoint::new(x, y);
            let (at, aim) = hung_on(tip, AREA, 1.0);
            let off = (at.x - x - dx).hypot(at.y - y - dy);
            assert!(off < 0.1, "{tip:?} hangs at {at:?}");
            let back = Badge::Drop.tip(at, aim, 1.0).unwrap();
            assert!(back.distance(tip) < 0.01);
        }
        // Nothing fits on a tiny picture, and it still points.
        let tiny = PicRect::new(0.0, 0.0, 20.0, 20.0);
        assert_eq!(hung_on(PicPoint::new(10.0, 10.0), tiny, 1.0).1, DOWN);
    }

    #[test]
    fn every_kind_is_found_again_by_its_key() {
        for badge in Badge::ALL {
            assert_eq!(Badge::from_key(badge.key()), Some(badge));
        }
        assert_eq!(Badge::from_key("Drop"), None);
    }
}

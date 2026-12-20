//! The frame around a part of the screen while that part goes on living inside it.

use std::rc::Rc;

use application::ports::PortError;
use domain::geometry::{PxPoint, PxRect, Scale};

use crate::{
    layer::{Deaf, Layer, Nature},
    theme::{Colour, FRAME_HALO, SNAP},
};

/// The line, and the soft edge on both of its sides.
const LINE: f32 = 3.0;
const HALO: f32 = 1.0;

/// Four narrow windows, so that nothing lies between people and what they scroll.
pub struct AreaRing {
    _sides: Vec<Layer>,
}

impl AreaRing {
    /// Just outside of `area`, or inside where `screen` ends there. It never shows up in a picture.
    pub fn around(area: PxRect, screen: PxRect, scale: Scale) -> Result<Self, PortError> {
        let ring = Ring::new(area, screen, scale);
        let nature = Nature {
            on_top: true,
            ghost: true,
            ..Nature::default()
        };
        let mut sides = Vec::with_capacity(4);
        for side in ring.sides().into_iter().filter(|side| !side.is_empty()) {
            let layer = Layer::new(side, nature, None, Rc::new(Deaf))?;
            layer.show_pixels(&ring.pixels(side), side.size(), side, 1.0)?;
            layer.reveal();
            sides.push(layer);
        }
        Ok(Self { _sides: sides })
    }
}

struct Ring {
    inner: PxRect,
    halo: i32,
    width: i32,
}

impl Ring {
    fn new(area: PxRect, screen: PxRect, scale: Scale) -> Self {
        let halo = scale.px(HALO).max(1);
        let width = scale.px(LINE).max(1) + 2 * halo;
        let outer = area.grow(width);
        let outer = outer.intersect(screen).unwrap_or(outer);
        Self {
            inner: outer.grow(-width),
            halo,
            width,
        }
    }

    /// Above and below at full width, then left and right between them.
    fn sides(&self) -> [PxRect; 4] {
        let (inner, w) = (self.inner, self.width);
        let outer = inner.grow(w);
        [
            PxRect { h: w, ..outer },
            PxRect {
                y: inner.bottom(),
                h: w,
                ..outer
            },
            PxRect {
                x: outer.x,
                w,
                ..inner
            },
            PxRect {
                x: inner.right(),
                w,
                ..inner
            },
        ]
    }

    fn pixels(&self, side: PxRect) -> Vec<u32> {
        let (line, halo) = (premultiplied(SNAP), premultiplied(FRAME_HALO));
        let colour = |at: PxPoint| {
            let across = (self.inner.x - at.x).max(at.x - self.inner.right() + 1);
            let down = (self.inner.y - at.y).max(at.y - self.inner.bottom() + 1);
            let from_inside = across.max(down);
            let is_line = from_inside > self.halo && from_inside <= self.width - self.halo;
            if is_line { line } else { halo }
        };
        let rows = side.y..side.bottom();
        rows.flat_map(|y| (side.x..side.right()).map(move |x| PxPoint::new(x, y)))
            .map(colour)
            .collect()
    }
}

fn premultiplied(c: Colour) -> u32 {
    let byte = |share: f32| (share * 255.0).round() as u32;
    byte(c.a) << 24 | byte(c.r * c.a) << 16 | byte(c.g * c.a) << 8 | byte(c.b * c.a)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: PxRect = PxRect::new(-1600, 0, 1600, 900);

    #[test]
    fn the_frame_lies_around_the_area_and_leaves_it_free() {
        let area = PxRect::new(-1200, 200, 400, 300);
        let ring = Ring::new(area, SCREEN, Scale::from_dpi(144));
        assert_eq!(ring.inner, area);
        for side in ring.sides() {
            assert_eq!(side.intersect(area), None);
            assert_eq!(ring.pixels(side).len(), (side.w * side.h) as usize);
            assert!(ring.pixels(side).contains(&0xFFFF_6413));
        }
    }

    #[test]
    fn the_frame_stays_on_the_screen() {
        for area in [SCREEN, PxRect::new(-1600, 500, 700, 400)] {
            for side in Ring::new(area, SCREEN, Scale::from_dpi(120)).sides() {
                assert_eq!(side.intersect(SCREEN), Some(side), "{area:?}");
            }
        }
    }
}

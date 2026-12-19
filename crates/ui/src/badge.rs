//! The numbered disc in front of each step of a joined picture.

use std::rc::Rc;

use application::ports::{Badge, PortError};
use domain::{
    geometry::{DipRect, PxPoint, PxSize, Scale},
    picture::Picture,
};
use platform::dib::Dib;

use crate::{
    painter::{Align, Type, Workshop},
    theme::{SNAP, WHITE},
};

/// The disc as it was designed. Any other size is this one, scaled.
const SIDE: f32 = 34.0;
const NUMBER: Type = Type::medium(18.0);

pub struct Disc {
    workshop: Rc<Workshop>,
}

impl Disc {
    pub fn new(workshop: Rc<Workshop>) -> Self {
        Self { workshop }
    }
}

impl Badge for Disc {
    fn badge(&self, step: usize, side: i32) -> Result<Picture, PortError> {
        let size = PxSize::new(side, side);
        let scale = Scale::from_dpi((side as f32 / SIDE * 96.0).round() as u32);
        let mut dib = Dib::new(size)?;
        let all = DipRect::new(0.0, 0.0, scale.dip(side), scale.dip(side));
        let studio = self.workshop.studio()?;
        studio.paint(&mut dib, scale, PxPoint::default(), |p| {
            p.dot(all.centre(), all.w / 2.0, SNAP);
            p.text(&step.to_string(), all, NUMBER, Align::Centre, WHITE);
        })?;
        Ok(Picture::new(
            size,
            dib.argb().iter().map(|p| straight(*p)).collect(),
        )?)
    }
}

/// Drawing leaves colours multiplied by how opaque they are. Pictures hold them plain.
fn straight(p: u32) -> u32 {
    let [b, g, r, a] = p.to_le_bytes();
    if a == 0 {
        return 0;
    }
    let plain = |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
    u32::from_le_bytes([plain(b), plain(g), plain(r), a])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_is_orange_with_a_white_number_and_clear_corners() {
        let disc = Disc::new(Rc::default());
        for (step, side) in [(1, 34), (30, 51)] {
            let p = disc.badge(step, side).unwrap();
            assert_eq!(p.size(), PxSize::new(side, side));
            assert_eq!(p.argb()[0], 0);
            let edge = p.row(side / 2)[3];
            assert_eq!(edge, 0xffff_6413);
            assert!(p.argb().contains(&0xffff_ffff));
        }
    }

    #[test]
    fn half_see_through_colours_come_back() {
        assert_eq!(straight(0x8080_320a), 0x80ff_6414);
        assert_eq!(straight(0xff12_3456), 0xff12_3456);
        assert_eq!(straight(0), 0);
    }
}

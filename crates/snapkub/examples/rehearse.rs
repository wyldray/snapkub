//! The real app in front of a painted screen. It can run where there is no screen to look at, such
//! as on a window station of its own, so a test can capture and copy without touching anything
//! of the person at the computer.
#![windows_subsystem = "windows"]

use std::{process::ExitCode, sync::Arc};

use application::ports::{PictureCodec, PortError, Screen, ScreenSource};
use domain::{
    geometry::{PxPoint, PxRect},
    picture::Picture,
};
use platform::{codec::PngCodec, screens::Desk};

/// Names a PNG file that the first monitor shows, for a capture of something real.
const SCREEN: &str = "SNAPKUB_SCREEN";

/// The real monitors, showing a pattern that is different at every spot.
struct Painted {
    screen: Option<Picture>,
}

impl ScreenSource for Painted {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let pixels = (place.y..place.y + place.h)
            .flat_map(|y| (place.x..place.x + place.w).map(move |x| self.colour_at(x, y)))
            .collect();
        Ok(Picture::new(place.size(), pixels)?)
    }
}

impl Painted {
    fn colour_at(&self, x: i32, y: i32) -> u32 {
        if let Some(screen) = &self.screen
            && PxRect::new(0, 0, screen.size().w, screen.size().h).contains(PxPoint::new(x, y))
        {
            return screen.argb()[(y * screen.size().w + x) as usize];
        }
        let part = |v: i32| (v & 0xff) as u32;
        0xff00_0000 | part(x >> 2) << 16 | part(y >> 2) << 8 | part((x >> 4) ^ (y >> 4))
    }
}

fn main() -> ExitCode {
    let file = std::env::var_os(SCREEN).and_then(|path| std::fs::read(path).ok());
    let screen = file.and_then(|png| PngCodec.decode(&png).ok());
    // Next to the copy that people use.
    snapkub::run(Arc::new(Painted { screen }), "SnapKub.Rehearsal")
}

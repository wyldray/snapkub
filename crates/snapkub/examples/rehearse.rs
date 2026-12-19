//! The real app in front of a painted screen. It can run where there is no screen to look at, such
//! as on a window station of its own, so a test can capture and copy without touching anything
//! of the person at the computer.
#![windows_subsystem = "windows"]

use std::{process::ExitCode, sync::Arc};

use application::ports::{PortError, Screen, ScreenSource};
use domain::{geometry::PxRect, picture::Picture};
use platform::screens::Desk;

/// The real monitors, showing a pattern that is different at every spot.
struct Painted;

impl ScreenSource for Painted {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let pixels = (place.y..place.y + place.h)
            .flat_map(|y| (place.x..place.x + place.w).map(move |x| colour_at(x, y)))
            .collect();
        Ok(Picture::new(place.size(), pixels)?)
    }
}

fn colour_at(x: i32, y: i32) -> u32 {
    let part = |v: i32| (v & 0xff) as u32;
    0xff00_0000 | part(x >> 2) << 16 | part(y >> 2) << 8 | part((x >> 4) ^ (y >> 4))
}

fn main() -> ExitCode {
    // Next to the copy that people use.
    snapkub::run(Arc::new(Painted), "SnapKub.Rehearsal")
}

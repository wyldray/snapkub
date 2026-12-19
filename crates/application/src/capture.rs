//! One capture, from the key press to the finished picture.

use domain::{
    geometry::{PxPoint, PxRect},
    picture::{Picture, cut},
    selection::Selection,
};

use crate::ports::{PortError, Screen, ScreenSource, WindowFinder};

/// A press becomes a drag after this many design units.
const DRAG_THRESHOLD: f32 = 4.0;

pub struct Capture {
    screens: Vec<Screen>,
    shots: Vec<Option<Picture>>,
    pub selection: Selection,
}

impl Capture {
    /// Looks at the desk but takes no picture yet, so the caller can freeze the busiest screen first.
    pub fn start(
        source: &dyn ScreenSource,
        finder: &dyn WindowFinder,
        pointer: PxPoint,
    ) -> Result<Self, PortError> {
        let screens = source.screens()?;
        let scale = screens
            .iter()
            .find(|s| s.place.contains(pointer))
            .or(screens.first())
            .map_or(1, |s| s.scale.px(DRAG_THRESHOLD));
        let places = screens.iter().map(|s| s.place).collect();
        Ok(Self {
            shots: vec![None; screens.len()],
            selection: Selection::new(places, finder.windows(), scale, pointer),
            screens,
        })
    }

    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    pub fn shot(&self, index: usize) -> Option<&Picture> {
        self.shots.get(index)?.as_ref()
    }

    pub fn add_shot(&mut self, index: usize, picture: Picture) {
        if let Some(slot) = self.shots.get_mut(index) {
            *slot = Some(picture);
        }
    }

    /// Cuts the chosen area. A screen that is not frozen yet is taken now.
    pub fn finish(&self, source: &dyn ScreenSource, area: PxRect) -> Result<Picture, PortError> {
        let mut parts = Vec::with_capacity(self.screens.len());
        for (screen, shot) in self.screens.iter().zip(&self.shots) {
            if area.intersect(screen.place).is_none() {
                continue;
            }
            let picture = match shot {
                Some(picture) => picture.clone(),
                None => source.grab(screen.place)?,
            };
            parts.push((screen.place, picture));
        }
        Ok(cut(area, &parts)?)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use domain::geometry::Scale;

    struct Desk {
        grabs: AtomicUsize,
    }

    impl ScreenSource for Desk {
        fn screens(&self) -> Result<Vec<Screen>, PortError> {
            Ok([(0, 144), (-8, 96)]
                .map(|(x, dpi)| Screen {
                    place: PxRect::new(x, 0, 8, 8),
                    scale: Scale::from_dpi(dpi),
                })
                .to_vec())
        }

        fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
            self.grabs.fetch_add(1, Ordering::Relaxed);
            let colour = if place.x < 0 { 2 } else { 1 };
            Ok(Picture::new(place.size(), vec![colour; 64])?)
        }
    }

    impl WindowFinder for Desk {
        fn windows(&self) -> Vec<PxRect> {
            vec![]
        }
    }

    #[test]
    fn only_the_screens_in_the_area_are_needed() {
        let desk = Desk {
            grabs: AtomicUsize::new(0),
        };
        let mut c = Capture::start(&desk, &desk, PxPoint::new(1, 1)).unwrap();
        let first = desk.grab(c.screens()[0].place).unwrap();
        c.add_shot(0, first);
        let p = c.finish(&desk, PxRect::new(2, 2, 3, 1)).unwrap();
        assert_eq!(p.argb(), [1, 1, 1]);
        assert_eq!(desk.grabs.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_late_screen_is_taken_when_the_area_needs_it() {
        let desk = Desk {
            grabs: AtomicUsize::new(0),
        };
        let mut c = Capture::start(&desk, &desk, PxPoint::new(1, 1)).unwrap();
        let first = desk.grab(c.screens()[0].place).unwrap();
        c.add_shot(0, first);
        let p = c.finish(&desk, PxRect::new(-1, 0, 2, 1)).unwrap();
        assert_eq!(p.argb(), [2, 1]);
        assert_eq!(desk.grabs.load(Ordering::Relaxed), 2);
    }
}

//! What will be captured: the window under the pointer, or the area being dragged.

use crate::geometry::{PxPoint, PxRect};

/// A smaller result is a slip of the hand, not a capture.
const SMALLEST: i32 = 8;

#[derive(Clone, Debug)]
pub struct Selection {
    screens: Vec<PxRect>,
    /// Front to back.
    windows: Vec<PxRect>,
    /// How far the pointer must travel before a press becomes a drag.
    threshold: i32,
    pointer: PxPoint,
    press: Option<Press>,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    at: PxPoint,
    dragging: bool,
}

impl Selection {
    pub fn new(
        screens: Vec<PxRect>,
        windows: Vec<PxRect>,
        threshold: i32,
        pointer: PxPoint,
    ) -> Self {
        Self {
            screens,
            windows,
            threshold,
            pointer,
            press: None,
        }
    }

    pub fn pointer(&self) -> PxPoint {
        self.pointer
    }

    pub fn is_dragging(&self) -> bool {
        self.press.is_some_and(|p| p.dragging)
    }

    /// The frame to draw right now.
    pub fn rect(&self) -> PxRect {
        match self.press {
            Some(p) if p.dragging => PxRect::covering(p.at, self.pointer),
            Some(p) => self.under(p.at),
            None => self.under(self.pointer),
        }
    }

    pub fn press(&mut self, at: PxPoint) {
        self.pointer = at;
        self.press = Some(Press {
            at,
            dragging: false,
        });
    }

    pub fn move_to(&mut self, p: PxPoint) {
        self.pointer = p;
        if let Some(press) = &mut self.press {
            press.dragging |= press.at.reach(p) > self.threshold;
        }
    }

    /// Ends a press. `None` means nothing worth capturing, and choosing goes on.
    pub fn release(&mut self, at: PxPoint) -> Option<PxRect> {
        self.press?;
        self.move_to(at);
        let rect = self.rect();
        self.press = None;
        (rect.w >= SMALLEST && rect.h >= SMALLEST).then_some(rect)
    }

    /// Drops a press that something else interrupted.
    pub fn let_go(&mut self) {
        self.press = None;
    }

    pub fn whole_screen(&self) -> PxRect {
        self.screen_at(self.pointer)
    }

    fn under(&self, p: PxPoint) -> PxRect {
        let screen = self.screen_at(p);
        self.windows
            .iter()
            .find(|w| w.contains(p))
            .and_then(|w| self.visible(*w))
            .unwrap_or(screen)
    }

    /// A window can hang off the desk; only the part on a screen can be captured.
    fn visible(&self, w: PxRect) -> Option<PxRect> {
        let seen = self
            .screens
            .iter()
            .filter_map(|s| s.intersect(w))
            .fold(PxRect::default(), PxRect::union);
        (!seen.is_empty()).then_some(seen)
    }

    fn screen_at(&self, p: PxPoint) -> PxRect {
        self.screens
            .iter()
            .find(|s| s.contains(p))
            .or(self.screens.first())
            .copied()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: PxRect = PxRect::new(0, 0, 2560, 1440);
    const ABOVE: PxRect = PxRect::new(-1823, -1440, 3440, 1440);

    fn at(x: i32, y: i32) -> PxPoint {
        PxPoint::new(x, y)
    }

    fn selection(windows: Vec<PxRect>) -> Selection {
        Selection::new(vec![MAIN, ABOVE], windows, 6, at(100, 100))
    }

    #[test]
    fn pointing_picks_the_front_window_then_the_screen() {
        let (front, back) = (PxRect::new(50, 50, 200, 200), PxRect::new(0, 0, 900, 900));
        let mut s = selection(vec![front, back]);
        assert_eq!(s.rect(), front);
        s.move_to(at(600, 600));
        assert_eq!(s.rect(), back);
        s.move_to(at(2000, 1000));
        assert_eq!(s.rect(), MAIN);
        s.move_to(at(-500, -700));
        assert_eq!(s.rect(), ABOVE);
    }

    #[test]
    fn a_click_with_a_shaky_hand_still_takes_the_window() {
        let w = PxRect::new(50, 50, 200, 200);
        let mut s = selection(vec![w]);
        s.press(at(100, 100));
        s.move_to(at(104, 97));
        assert_eq!(s.release(at(105, 98)), Some(w));
    }

    #[test]
    fn a_drag_goes_across_screens_in_any_direction() {
        let mut s = selection(vec![]);
        s.press(at(300, 200));
        s.move_to(at(-200, -400));
        assert!(s.is_dragging());
        assert_eq!(
            s.release(at(-200, -400)),
            Some(PxRect::new(-200, -400, 501, 601))
        );
    }

    #[test]
    fn coming_back_to_the_start_stays_a_drag_and_captures_nothing() {
        let mut s = selection(vec![]);
        s.press(at(300, 200));
        s.move_to(at(500, 400));
        assert_eq!(s.release(at(301, 201)), None);
        assert!(!s.is_dragging());
    }

    #[test]
    fn a_window_hanging_off_the_desk_is_trimmed() {
        let s = selection(vec![PxRect::new(-300, 50, 600, 2000)]);
        assert_eq!(s.rect(), PxRect::new(0, 50, 300, 1390));
    }

    #[test]
    fn releasing_without_a_press_does_nothing() {
        assert_eq!(selection(vec![]).release(at(1, 1)), None);
    }
}

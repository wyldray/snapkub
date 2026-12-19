//! Where everything is in the editor's window, in design units.

use domain::{
    document::{BACKGROUND_PADDING, Document},
    geometry::{DipRect, DipSize, PxSize, Scale},
};

const HEADER: f32 = 56.0;
/// Between the edge of the window and what floats in it.
pub const EDGE: f32 = 14.0;
const BUTTONS_TOP: f32 = 12.0;
const PANE: f32 = 48.0;
const PANE_PAD: f32 = 2.0;
const BUTTON: f32 = 44.0;
const GAP: f32 = 10.0;
const SAVE: f32 = 116.0;
const MAIN: f32 = 150.0;
const TOOLS_TOP: f32 = HEADER + 22.0;
const TOOLS_PAD: f32 = 5.0;
const TOOLS_GAP: f32 = 2.0;
/// Tools that draw are apart from those that take away or add around.
const TOOLS_BREAK: f32 = 12.0;
pub const TOOLS: usize = 9;
/// This many come before the break.
const TOOLS_DRAWING: usize = 6;
/// The tools take this much of the window's left side.
const SIDE: f32 = EDGE + BUTTON + 2.0 * TOOLS_PAD;
/// Around the picture, for its shadow and for drags that begin beside it.
const MARGIN: f32 = 24.0;
/// Below the picture, for the colours.
const BOTTOM: f32 = 80.0;
const COLOURS: DipSize = DipSize { w: 276.0, h: 54.0 };
const QUESTION: DipSize = DipSize { w: 580.0, h: 68.0 };
const LOSE: f32 = 88.0;
const KEEP: f32 = 152.0;
/// One line of the hint.
const LINE: f32 = 21.75;
const LEAST: DipSize = DipSize {
    w: 1120.0,
    h: 620.0,
};
/// What stays free around the window on a small screen.
const AROUND: f32 = 8.0;
/// Below this there is no room for the app's name.
const NAME_FROM: f32 = 740.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub size: DipSize,
}

impl Plan {
    /// Large enough to show the picture as large as it is, with a backdrop too, as long as the screen
    /// has the room. `free` is the part of the screen that windows can use.
    pub fn new(document: &Document, scale: Scale, free: PxSize) -> Self {
        let picture = document.picture().size();
        let pad = 2.0 * BACKGROUND_PADDING * document.density();
        let side = |px: i32| (px as f32 + pad) / scale.factor();
        let wanted = DipSize {
            w: side(picture.w) + SIDE + 2.0 * MARGIN,
            h: side(picture.h) + TOOLS_TOP + BOTTOM,
        };
        let most = |px: i32| scale.dip(px) - 2.0 * AROUND;
        Self {
            size: DipSize {
                w: wanted.w.max(LEAST.w).min(most(free.w)),
                h: wanted.h.max(LEAST.h).min(most(free.h)),
            },
        }
    }

    pub fn all(&self) -> DipRect {
        DipRect::new(0.0, 0.0, self.size.w, self.size.h)
    }

    /// The window can be held here to move it.
    pub fn header(&self) -> DipRect {
        DipRect::new(0.0, 0.0, self.size.w, HEADER)
    }

    /// Everything that is not a bar: here people work on the picture.
    pub fn canvas(&self) -> DipRect {
        DipRect::new(SIDE, HEADER, self.size.w - SIDE, self.size.h - HEADER)
    }

    /// The picture stays inside this.
    pub fn room(&self) -> DipRect {
        let (x, y) = (SIDE + MARGIN, TOOLS_TOP);
        DipRect::new(x, y, self.size.w - x - MARGIN, self.size.h - y - BOTTOM)
    }

    // The header

    pub fn mark(&self) -> DipRect {
        DipRect::new(20.0, BUTTONS_TOP + 7.0, 34.0, 34.0)
    }

    /// Nothing where the buttons need the room.
    pub fn name(&self) -> Option<DipRect> {
        let x = self.mark().right() + 12.0;
        (self.size.w >= NAME_FROM).then(|| DipRect::new(x, BUTTONS_TOP, 120.0, PANE))
    }

    pub fn close_pane(&self) -> DipRect {
        let x = self.size.w - EDGE - PANE;
        DipRect::new(x, BUTTONS_TOP, PANE, PANE)
    }

    pub fn main(&self) -> DipRect {
        left_of(self.close_pane(), MAIN)
    }

    /// Holds `icons` square buttons and the one for saving.
    pub fn out_pane(&self, icons: usize) -> DipRect {
        let w = icons as f32 * BUTTON + SAVE + 2.0 * PANE_PAD;
        left_of(self.main(), w)
    }

    pub fn save(&self, icons: usize) -> DipRect {
        let pane = self.out_pane(icons);
        let x = pane.right() - PANE_PAD - SAVE;
        DipRect::new(x, pane.y + PANE_PAD, SAVE, BUTTON)
    }

    pub fn steps_pane(&self, icons: usize) -> DipRect {
        left_of(self.out_pane(icons), 2.0 * BUTTON + 2.0 * PANE_PAD)
    }

    // The tools

    /// Smaller than they should be only where the window cannot be high enough.
    fn tool_side(&self) -> f32 {
        let free = self.size.h - TOOLS_TOP - EDGE - 2.0 * TOOLS_PAD - TOOLS_BREAK;
        (free / TOOLS as f32 - TOOLS_GAP).min(BUTTON)
    }

    pub fn tools_pane(&self) -> DipRect {
        let h = self.tool(TOOLS - 1).bottom() + TOOLS_PAD - TOOLS_TOP;
        DipRect::new(EDGE, TOOLS_TOP, BUTTON + 2.0 * TOOLS_PAD, h)
    }

    pub fn tool(&self, index: usize) -> DipRect {
        let side = self.tool_side();
        let apart = if index < TOOLS_DRAWING {
            0.0
        } else {
            TOOLS_BREAK
        };
        let y = TOOLS_TOP + TOOLS_PAD + index as f32 * (side + TOOLS_GAP) + apart;
        DipRect::new(EDGE + TOOLS_PAD, y, BUTTON, side)
    }

    // Below the picture

    fn below(&self, size: DipSize, up: f32) -> DipRect {
        let canvas = self.canvas();
        let w = size.w.min(canvas.w - 2.0 * EDGE);
        let x = canvas.centre().x - w / 2.0;
        DipRect::new(x, self.size.h - up - size.h, w, size.h)
    }

    pub fn colours(&self) -> DipRect {
        self.below(COLOURS, EDGE)
    }

    pub fn colour(&self, index: usize) -> DipRect {
        let middle = self.colours().centre();
        let x = middle.x + (index as f32 - 3.0) * BUTTON;
        DipRect::new(x, middle.y - BUTTON / 2.0, BUTTON, BUTTON)
    }

    pub fn question(&self) -> DipRect {
        self.below(QUESTION, EDGE - 2.0)
    }

    pub fn keep(&self) -> DipRect {
        let bar = self.question();
        let x = bar.right() - 12.0 - KEEP;
        DipRect::new(x, bar.centre().y - BUTTON / 2.0, KEEP, BUTTON)
    }

    pub fn lose(&self) -> DipRect {
        let keep = self.keep();
        DipRect::new(keep.x - 8.0 - LOSE, keep.y, LOSE, BUTTON)
    }

    /// Two lines about the tool in the hand, as wide as what is in the middle leaves room for.
    pub fn hint(&self) -> [DipRect; 2] {
        let x = SIDE + 22.0;
        let w = self.colours().x - x - 8.0;
        [2.0, 1.0].map(|up| DipRect::new(x, self.size.h - 16.0 - up * LINE, w, LINE))
    }

    /// For the size of the finished picture.
    pub fn measure(&self) -> DipRect {
        let x = self.colours().right() + 8.0;
        let y = self.size.h - 16.0 - LINE;
        DipRect::new(x, y, self.size.w - 24.0 - x, LINE)
    }
}

/// The buttons in a pane of the header, from left to right.
pub fn in_pane(pane: DipRect, index: usize) -> DipRect {
    let x = pane.x + PANE_PAD + index as f32 * BUTTON;
    DipRect::new(x, pane.y + PANE_PAD, BUTTON, BUTTON)
}

fn left_of(r: DipRect, w: f32) -> DipRect {
    DipRect::new(r.x - GAP - w, BUTTONS_TOP, w, PANE)
}

#[cfg(test)]
mod tests {
    use domain::picture::Picture;

    use super::*;

    fn plan(picture: PxSize, dpi: u32, free: PxSize) -> Plan {
        let pixels = vec![0xFFFF_FFFF; (picture.w * picture.h) as usize];
        let scale = Scale::from_dpi(dpi);
        let picture = Picture::new(picture, pixels).unwrap();
        let document = Document::new(picture).at_density(scale.factor());
        Plan::new(&document, scale, free)
    }

    const SMALL: PxSize = PxSize::new(300, 200);

    #[test]
    fn a_small_picture_gets_the_window_of_the_design() {
        let plan = plan(SMALL, 144, PxSize::new(2560, 1368));
        assert_eq!(plan.size, LEAST);
        assert_eq!(plan.tool(0), DipRect::new(19.0, 83.0, 44.0, 44.0));
        assert_eq!(plan.main(), DipRect::new(898.0, 12.0, 150.0, 48.0));
        assert_eq!(plan.out_pane(2).w, 208.0);
        assert_eq!(plan.steps_pane(2).w, 92.0);
    }

    #[test]
    fn the_window_grows_with_the_picture_up_to_the_screen() {
        let free = PxSize::new(2560, 1368);
        let larger = plan(PxSize::new(1800, 900), 144, free);
        let scale = Scale::from_dpi(144);
        // The picture fits as it is, and with a backdrop too.
        assert!(larger.room().w >= scale.dip(1800) + 71.0);
        assert!(larger.room().h >= scale.dip(900) + 71.0);
        let full = plan(PxSize::new(2560, 1440), 144, free);
        assert!(scale.px(full.size.w) <= 2560 && scale.px(full.size.h) <= 1368);
    }

    #[test]
    fn nothing_is_out_of_reach_on_a_small_screen() {
        // 1080 lines at 200%, less the taskbar, and an old notebook at 125%.
        for (dpi, free) in [(192, PxSize::new(1920, 984)), (120, PxSize::new(1366, 708))] {
            let plan = plan(SMALL, dpi, free);
            let tools = plan.tools_pane();
            assert!(tools.bottom() <= plan.size.h - EDGE + 0.01, "{plan:?}");
            assert!(plan.tool(0).h >= 32.0, "{plan:?}");
            assert!(plan.steps_pane(2).x > plan.mark().right(), "{plan:?}");
            assert!(plan.room().h > 200.0, "{plan:?}");
            assert!(plan.question().x >= plan.canvas().x, "{plan:?}");
        }
    }

    #[test]
    fn bars_do_not_lie_on_each_other_or_on_the_picture() {
        let plan = plan(SMALL, 96, PxSize::new(1920, 1040));
        for bar in [plan.colours(), plan.question()] {
            assert!(bar.y >= plan.room().bottom());
            assert!(bar.x > plan.tools_pane().right());
        }
        assert!(plan.hint().iter().all(|r| r.right() <= plan.colours().x));
        assert!(plan.measure().x >= plan.colours().right());
        assert!(plan.colour(5).right() <= plan.colours().right() - 5.0);
    }
}

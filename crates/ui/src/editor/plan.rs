//! Where everything is in the editor's window, in design units.

use domain::{
    document::{BACKGROUND_PADDING, Badge, Document, Figure, Fit},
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
const TOOLS_GAP: f32 = 1.0;
/// Tools that draw are apart from those that take away or add around.
const TOOLS_BREAK: f32 = 10.0;
pub const TOOLS: usize = 11;
/// This many come before the break.
const TOOLS_DRAWING: usize = 8;
/// The tools take this much of the window's left side.
const SIDE: f32 = EDGE + BUTTON + 2.0 * TOOLS_PAD;
/// Around the picture, for its shadow and for drags that begin beside it.
const MARGIN: f32 = 24.0;
/// Beside the picture, in its margin.
const SCROLL_WAY: f32 = 18.0;
/// Below the picture, for the colours.
const BOTTOM: f32 = 80.0;
const COLOURS: DipSize = DipSize { w: 276.0, h: 54.0 };
/// Around what the tool in the hand adds to the colours. The line that parts them is in the first one.
const TRAY_BEFORE: f32 = 7.0;
const TRAY_AFTER: f32 = 6.0;
/// The size of the picture is only shown where all of it has room.
const MEASURE: f32 = 116.0;
/// Between the bar and what opens above it.
const ABOVE_BAR: f32 = 8.0;
/// Holds only the button for choosing a picture.
const BROWSE: DipSize = DipSize { w: 218.0, h: 54.0 };
/// How high a warning is, and what is free beside its words. Its icon is in there, too.
const WARNING: f32 = 48.0;
pub const WARNING_PAD: f32 = 46.0;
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
const NAME_FROM: f32 = 828.0;
/// In a window that fills the screen a small picture may grow this much, in whole steps so that it
/// stays sharp.
const LARGEST_FILLING: f32 = 4.0;
/// The buttons for the window itself, as in other windows: down to the taskbar, all of the screen,
/// and closing.
pub const WINDOW_BUTTONS: usize = 3;

/// What the tool in the hand adds to the colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tray {
    Nothing,
    /// Only the button for lines, which figures and icons have too.
    Line,
    /// The button that opens the list of fonts, and how large the letters are.
    Font,
    /// The kinds of badges for step numbers, and where they begin to count.
    Badges,
    /// The figures, and whether they are filled.
    Figures,
    /// The button that opens the icons.
    Icon,
}

/// Small buttons next to each other, such as those for the badges.
const SMALL: f32 = 38.0;
/// A number between a button for less and one for more, and the words before it.
const NUMBER: f32 = 34.0;
const STEPPER: f32 = 2.0 * SMALL + NUMBER;
const STEPPER_WORDS: f32 = 48.0;
const FONT_BUTTON: f32 = 188.0;
/// The button that opens the lines, at the end of the tray.
const LINE_BUTTON: f32 = 90.0;
const ICONS_BUTTON: f32 = 168.0;
/// Between them and a button that does something else.
const APART: f32 = 10.0;

impl Tray {
    fn width(self) -> f32 {
        let inside = match self {
            Self::Nothing => return 0.0,
            Self::Line => LINE_BUTTON,
            Self::Font => FONT_BUTTON + APART + STEPPER,
            Self::Badges => Badge::ALL.len() as f32 * SMALL + APART + STEPPER_WORDS + STEPPER,
            Self::Figures => Figure::ALL.len() as f32 * SMALL + APART + BUTTON + LINE_BUTTON,
            Self::Icon => ICONS_BUTTON + LINE_BUTTON,
        };
        TRAY_BEFORE + inside + TRAY_AFTER
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub size: DipSize,
    /// The window takes all of the screen.
    pub fills: bool,
}

impl Plan {
    /// Large enough to show the picture as large as it is, with a backdrop too, as long as the screen
    /// has the room, or all of the screen if it `fills` it. `free` is the part of the screen that
    /// windows can use.
    pub fn new(document: &Document, scale: Scale, free: PxSize, fills: bool) -> Self {
        let picture = document.picture().size();
        let pad = 2.0 * BACKGROUND_PADDING * document.density();
        let side = |px: i32| (px as f32 + pad) / scale.factor();
        let wanted = DipSize {
            w: side(picture.w) + SIDE + 2.0 * MARGIN,
            h: side(picture.h) + TOOLS_TOP + BOTTOM,
        };
        let most = |px: i32| scale.dip(px) - 2.0 * AROUND;
        let size = if fills {
            DipSize {
                w: most(free.w),
                h: most(free.h),
            }
        } else {
            DipSize {
                w: wanted.w.max(LEAST.w).min(most(free.w)),
                h: wanted.h.max(LEAST.h).min(most(free.h)),
            }
        };
        Self { size, fills }
    }

    /// How much larger than life a small picture may be shown.
    pub fn largest_zoom(&self) -> f32 {
        if self.fills {
            LARGEST_FILLING
        } else {
            Fit::LARGEST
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

    /// The way of the scroll bar of a long picture, as wide as what people can take hold of. It is at the
    /// right edge, as high as the picture.
    pub fn scroll_way(&self) -> DipRect {
        let room = self.room();
        let x = self.size.w - SCROLL_WAY;
        DipRect::new(x, room.y, SCROLL_WAY, room.h)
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

    /// Holds the buttons for the window itself.
    pub fn window_pane(&self) -> DipRect {
        let w = WINDOW_BUTTONS as f32 * BUTTON + 2.0 * PANE_PAD;
        DipRect::new(self.size.w - EDGE - w, BUTTONS_TOP, w, PANE)
    }

    pub fn main(&self) -> DipRect {
        left_of(self.window_pane(), MAIN)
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
        left_of(self.out_pane(icons), 3.0 * BUTTON + 2.0 * PANE_PAD)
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

    /// The bar with the colours and the tray. The colours stay where they are for every tool, as long
    /// as the window is wide enough.
    pub fn bar(&self, tray: Tray) -> DipRect {
        let colours = self.below(COLOURS, EDGE);
        let w = colours.w + tray.width();
        let most = self.canvas().right() - EDGE - w;
        DipRect::new(colours.x.min(most), colours.y, w, colours.h)
    }

    pub fn colour(&self, tray: Tray, index: usize) -> DipRect {
        let bar = self.bar(tray);
        let x = bar.x + COLOURS.w / 2.0 + (index as f32 - 3.0) * BUTTON;
        DipRect::new(x, bar.centre().y - BUTTON / 2.0, BUTTON, BUTTON)
    }

    /// What is in the tray, as high as a button.
    pub fn tray(&self, tray: Tray) -> DipRect {
        let bar = self.bar(tray);
        let x = bar.right() - tray.width() + TRAY_BEFORE;
        let y = bar.centre().y - BUTTON / 2.0;
        DipRect::new(x, y, bar.right() - TRAY_AFTER - x, BUTTON)
    }

    /// One of the small buttons in the tray.
    pub fn small(&self, tray: Tray, index: usize) -> DipRect {
        let r = self.tray(tray);
        DipRect::new(r.x + index as f32 * SMALL, r.y, SMALL, r.h)
    }

    /// The button that opens the list of fonts.
    pub fn fonts_button(&self) -> DipRect {
        let r = self.tray(Tray::Font);
        DipRect::new(r.x, r.y, FONT_BUTTON, r.h)
    }

    /// At the end of the tray: the button for less, the number, and the button for more.
    pub fn stepper(&self, tray: Tray) -> [DipRect; 3] {
        let r = self.tray(tray);
        let x = r.right() - STEPPER;
        [(0.0, SMALL), (SMALL, NUMBER), (SMALL + NUMBER, SMALL)]
            .map(|(along, w)| DipRect::new(x + along, r.y, w, r.h))
    }

    /// The words before the number, which say what it counts.
    pub fn stepper_words(&self, tray: Tray) -> DipRect {
        let [less, ..] = self.stepper(tray);
        DipRect::new(less.x - STEPPER_WORDS, less.y, STEPPER_WORDS, less.h)
    }

    /// Whether figures are filled.
    pub fn filled(&self) -> DipRect {
        let line = self.line_button(Tray::Figures);
        DipRect::new(line.x - BUTTON, line.y, BUTTON, line.h)
    }

    /// The button that opens the icons.
    pub fn icons_button(&self) -> DipRect {
        let r = self.tray(Tray::Icon);
        DipRect::new(r.x, r.y, ICONS_BUTTON, r.h)
    }

    /// The button that opens the lines. Only in trays that have one.
    pub fn line_button(&self, tray: Tray) -> DipRect {
        let r = self.tray(tray);
        DipRect::new(r.right() - LINE_BUTTON, r.y, LINE_BUTTON, r.h)
    }

    /// The line between the colours and the tray.
    pub fn tray_line(&self, tray: Tray) -> DipRect {
        let r = self.tray(tray);
        DipRect::new(r.x - TRAY_BEFORE, r.y + 8.0, 1.0, r.h - 16.0)
    }

    /// What opens above `button`, as large as `size` if the window is high enough.
    pub fn popup(&self, button: DipRect, size: DipSize) -> DipRect {
        let bottom = self.below(COLOURS, EDGE).y - ABOVE_BAR;
        let h = size.h.min(bottom - HEADER - ABOVE_BAR);
        let x = button.x.min(self.canvas().right() - EDGE - size.w);
        DipRect::new(x, bottom - h, size.w, h)
    }

    pub fn browse_bar(&self) -> DipRect {
        self.below(BROWSE, EDGE)
    }

    pub fn browse(&self) -> DipRect {
        self.browse_bar().inset((BROWSE.h - BUTTON) / 2.0)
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

    /// What people have to know now, above the bar. `w` is how wide the words are.
    pub fn warning(&self, w: f32) -> DipRect {
        let canvas = self.canvas();
        let w = (w + 2.0 * WARNING_PAD).min(canvas.w - 2.0 * EDGE);
        let y = self.below(COLOURS, EDGE).y - ABOVE_BAR - WARNING;
        DipRect::new(canvas.centre().x - w / 2.0, y, w, WARNING)
    }

    /// Two lines about the tool in the hand, as wide as what is in the middle leaves room for.
    pub fn hint(&self, tray: Tray) -> [DipRect; 2] {
        let x = SIDE + 22.0;
        let w = self.bar(tray).x - x - 8.0;
        [2.0, 1.0].map(|up| DipRect::new(x, self.size.h - 16.0 - up * LINE, w, LINE))
    }

    /// For the size of the finished picture. Nothing where the bar needs the room.
    pub fn measure(&self, tray: Tray) -> Option<DipRect> {
        let x = self.bar(tray).right() + 8.0;
        let y = self.size.h - 16.0 - LINE;
        let w = self.size.w - 24.0 - x;
        (w >= MEASURE).then(|| DipRect::new(x, y, w, LINE))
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
        Plan::new(&document, scale, free, false)
    }

    const SMALL: PxSize = PxSize::new(300, 200);

    #[test]
    fn a_small_picture_gets_the_window_of_the_design() {
        let plan = plan(SMALL, 144, PxSize::new(2560, 1368));
        assert_eq!(plan.size, LEAST);
        assert_eq!(plan.tool(0), DipRect::new(19.0, 83.0, 44.0, 44.0));
        assert_eq!(plan.main(), DipRect::new(810.0, 12.0, 150.0, 48.0));
        assert_eq!(plan.window_pane(), DipRect::new(970.0, 12.0, 136.0, 48.0));
        assert_eq!(plan.out_pane(2).w, 208.0);
        assert_eq!(plan.steps_pane(2).w, 136.0);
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
    fn a_window_that_fills_the_screen_takes_all_of_it_but_the_edge() {
        let free = PxSize::new(1920, 1032);
        let scale = Scale::from_dpi(96);
        let usual = plan(SMALL, 96, free);
        let document = Document::new(Picture::new(SMALL, vec![0; 60_000]).unwrap());
        let full = Plan::new(&document, scale, free, true);
        assert_eq!(full.size, DipSize::new(1904.0, 1016.0));
        assert!(full.room().w > usual.room().w && full.room().h > usual.room().h);
        assert_eq!((usual.largest_zoom(), full.largest_zoom()), (2.0, 4.0));
        // A picture as large as the screen gets all of it anyway.
        let large = Document::new(Picture::new(free, vec![0; 1920 * 1032]).unwrap());
        let both = [false, true].map(|fills| Plan::new(&large, scale, free, fills).size);
        assert_eq!(both[0], both[1]);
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
            let name = plan.name().map_or(plan.mark(), |name| name);
            assert!(plan.steps_pane(2).x > name.right(), "{plan:?}");
            assert!(plan.window_pane().right() <= plan.size.w - EDGE + 0.01);
            assert!(plan.room().h > 200.0, "{plan:?}");
            assert!(plan.question().x >= plan.canvas().x, "{plan:?}");
        }
    }

    #[test]
    fn bars_do_not_lie_on_each_other_or_on_the_picture() {
        let plan = plan(SMALL, 96, PxSize::new(1920, 1040));
        for bar in [
            plan.bar(Tray::Nothing),
            plan.bar(Tray::Font),
            plan.question(),
        ] {
            assert!(bar.y >= plan.room().bottom());
            assert!(bar.x > plan.tools_pane().right());
        }
        let bar = plan.bar(Tray::Nothing);
        assert!(plan.hint(Tray::Nothing).iter().all(|r| r.right() <= bar.x));
        let measure = plan.measure(Tray::Nothing);
        assert!(measure.is_some_and(|r| r.x >= bar.right()));
        assert!(plan.colour(Tray::Nothing, 5).right() <= bar.right() - 5.0);
    }

    #[test]
    fn the_tray_comes_after_the_colours_and_moves_them_only_in_a_narrow_window() {
        let wide = plan(SMALL, 96, PxSize::new(1920, 1040));
        let narrow = plan(SMALL, 192, PxSize::new(1920, 984));
        assert_eq!(wide.colour(Tray::Font, 0), wide.colour(Tray::Nothing, 0));
        for plan in [wide, narrow] {
            let (bar, tray) = (plan.bar(Tray::Font), plan.tray(Tray::Font));
            assert!(tray.x > plan.colour(Tray::Font, 5).right(), "{plan:?}");
            assert!(tray.right() < bar.right(), "{plan:?}");
            assert!(bar.right() <= plan.size.w - EDGE + 0.01, "{plan:?}");
            for tray in [Tray::Font, Tray::Badges] {
                let [less, number, more] = plan.stepper(tray);
                let before = match tray {
                    Tray::Badges => plan.small(tray, Badge::ALL.len() - 1),
                    _ => plan.fonts_button(),
                };
                assert!(before.right() < plan.stepper_words(tray).x || tray == Tray::Font);
                assert!(before.right() < less.x && less.right() <= number.x);
                assert!(more.right() < plan.bar(tray).right());
                assert!(plan.bar(tray).x > plan.tools_pane().right(), "{plan:?}");
                assert!(plan.bar(tray).right() <= plan.size.w - EDGE + 0.01);
            }
            for tray in [Tray::Line, Tray::Figures, Tray::Icon] {
                let (bar, line) = (plan.bar(tray), plan.line_button(tray));
                assert!(line.x > plan.colour(tray, 5).right(), "{plan:?}");
                assert!(line.right() < bar.right(), "{plan:?}");
                assert!(bar.right() <= plan.size.w - EDGE + 0.01, "{plan:?}");
                assert!(bar.x > plan.tools_pane().right(), "{plan:?}");
            }
            let figures = plan.small(Tray::Figures, Figure::ALL.len() - 1);
            assert!(figures.right() < plan.filled().x);
            let size = DipSize { w: 320.0, h: 400.0 };
            let popup = plan.popup(tray, size);
            assert!(popup.y > HEADER && popup.bottom() < bar.y, "{plan:?}");
            assert!(popup.right() <= plan.size.w - EDGE, "{plan:?}");
        }
    }
}

//! The glass pieces that float over the frozen screen: size tag, magnifier and hint strip.

use application::ports::PortError;
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, Scale},
    picture::Picture,
};
use platform::dib::Dib;

use super::Take;
use crate::{
    glass::{Glass, Pane},
    icons,
    painter::{Align, Painter, Studio, Type},
    strings::overlay as words,
    theme::{Colour, DARK_INK, FRAME_HALO, LENS_SKIN, SNAP, Skin, Theme, WHITE, corner},
};

/// The overlay is light glass in both themes: it lies on a darkened picture.
const THEME: Theme = Theme::LIGHT;

/// One piece of glass with something written on it.
pub struct Sprite {
    pane: Pane,
    dib: Dib,
    scale: Scale,
    size: PxRect,
    /// The glass on the desk, without its shadow. `None` while it is hidden.
    pub at: Option<PxPoint>,
    pub opacity: f32,
}

impl Sprite {
    pub fn new(glass: Glass, skin: Skin, size: DipSize, scale: Scale) -> Result<Self, PortError> {
        let px = scale.size_px(size);
        let pane = Pane::new(glass, skin, scale, px);
        let mut dib = Dib::new(pane.outer().size())?;
        pane.cast(dib.argb_mut());
        Ok(Self {
            pane,
            dib,
            scale,
            size: PxRect::new(0, 0, px.w, px.h),
            at: None,
            opacity: 1.0,
        })
    }

    /// The glass itself, if it stood at `at`.
    pub fn glass_at(&self, at: PxPoint) -> PxRect {
        self.size.offset(at.x, at.y)
    }

    /// Glass and shadow on the desk. Empty while hidden.
    pub fn cover(&self) -> PxRect {
        match self.at {
            Some(at) if self.opacity > 0.0 => self.pane.outer().offset(at.x, at.y),
            _ => PxRect::default(),
        }
    }

    pub fn pixels(&self) -> &[u32] {
        self.dib.argb()
    }

    /// Shows what is behind through the glass and writes on it.
    pub fn renew(
        &mut self,
        studio: &Studio,
        behind: &[u32],
        write: impl FnOnce(&Painter),
    ) -> Result<(), PortError> {
        self.pane.pour(behind, self.dib.argb_mut());
        let outer = self.pane.outer();
        let origin = PxPoint::new(-outer.x, -outer.y);
        studio.paint(&mut self.dib, self.scale, origin, write)
    }
}

/// What the tag shows in front of the size.
#[derive(Clone, Copy, PartialEq)]
pub enum Sign {
    /// Open by that many degrees.
    Scissors(f32),
    Long,
}

impl Sign {
    pub fn of(take: Take) -> Self {
        match take {
            Take::Seen => Self::Scissors(0.0),
            Take::Long => Self::Long,
        }
    }
}

pub mod tag {
    use super::*;

    pub const SIZE: DipSize = DipSize { w: 158.0, h: 40.0 };
    /// From the top of the choice up to the top of the tag.
    const ABOVE: f32 = 52.0;
    const INSIDE: f32 = 10.0;

    pub fn new(scale: Scale) -> Result<Sprite, PortError> {
        Sprite::new(Glass::STRIP, THEME.panel, SIZE, scale)
    }

    /// Above the choice, or inside it when there is no room above.
    pub fn place(hole: PxRect, screen: PxRect, scale: Scale) -> PxPoint {
        let size = scale.size_px(SIZE);
        let above = hole.y - scale.px(ABOVE);
        let (x, y) = if above >= screen.y {
            (hole.x, above)
        } else {
            let inside = scale.px(INSIDE);
            (hole.x + inside, hole.y.max(screen.y) + inside)
        };
        let keep = |v: i32, from: i32, to: i32| v.min(to).max(from);
        PxPoint::new(
            keep(x, screen.x, screen.right() - size.w),
            keep(y, screen.y, screen.bottom() - size.h),
        )
    }

    pub fn size_text(hole: PxRect) -> String {
        format!("{} × {}", hole.w, hole.h)
    }

    pub fn write(p: &Painter, text: &str, sign: Sign) {
        let chip = DipRect::new(4.0, 4.0, 32.0, 32.0);
        p.fill(chip, corner::SMALL, SNAP);
        let icon = chip.inset(6.0);
        match sign {
            Sign::Scissors(blades) => icons::scissors(p, icon, 2.6, blades, WHITE),
            Sign::Long => p.icon(icons::LONG, icons::VIEW, icon, 2.4, WHITE),
        }
        let rest = DipRect::new(36.0, 0.0, SIZE.w - 44.0, SIZE.h);
        p.text(text, rest, Type::medium(16.0), Align::Centre, THEME.ink);
    }
}

pub mod lens {
    use super::*;

    pub const SIZE: DipSize = DipSize { w: 168.0, h: 168.0 };
    pub const LABEL: DipSize = DipSize { w: 196.0, h: 36.0 };
    const ZOOM: f32 = 4.0;
    const GAP: f32 = 8.0;
    /// From the pointer to the nearest corner of the magnifier.
    const AWAY: f32 = 22.0;
    const MARKS: &str = "M44 84H76M92 84H124M84 44V76M84 92V124";

    pub fn new(scale: Scale) -> Result<[Sprite; 2], PortError> {
        Ok([
            Sprite::new(Glass::LENS, LENS_SKIN, SIZE, scale)?,
            Sprite::new(Glass::STRIP, THEME.panel, LABEL, scale)?,
        ])
    }

    /// Where the magnifier and its label go: below right of the pointer, or on the side with room.
    pub fn place(pointer: PxPoint, screen: PxRect, scale: Scale) -> [PxPoint; 2] {
        let away = scale.px(AWAY);
        let (w, h) = (scale.px(LABEL.w), scale.px(SIZE.h + GAP + LABEL.h));
        let side = |p: i32, size: i32, end: i32| {
            if p + away + size + scale.px(GAP) > end {
                p - away - size
            } else {
                p + away
            }
        };
        let x = side(pointer.x, w, screen.right());
        let y = side(pointer.y, h, screen.bottom());
        [
            PxPoint::new(x + (w - scale.px(SIZE.w)) / 2, y),
            PxPoint::new(x, y + scale.px(SIZE.h + GAP)),
        ]
    }

    fn cell(scale: Scale) -> i32 {
        scale.px(ZOOM).max(2)
    }

    /// The pixels around the pointer, enlarged with hard edges, the pointer's own in the middle.
    pub fn enlarge(picture: &Picture, pointer: PxPoint, scale: Scale) -> Vec<u32> {
        let size = scale.size_px(SIZE);
        let cell = cell(scale);
        let source = |i: i32, n: i32| (i - (n - cell) / 2).div_euclid(cell);
        let columns: Vec<i32> = (0..size.w).map(|i| pointer.x + source(i, size.w)).collect();
        (0..size.h)
            .flat_map(|j| {
                let y = pointer.y + source(j, size.h);
                columns
                    .iter()
                    .map(move |x| picture.pixel(PxPoint::new(*x, y)).unwrap_or(0xff23_1f1d))
            })
            .collect()
    }

    pub fn write(p: &Painter, scale: Scale) {
        let all = DipRect::new(0.0, 0.0, SIZE.w, SIZE.h);
        // The dark edge keeps the marks visible on orange.
        p.icon(MARKS, SIZE.w, all, 4.0, FRAME_HALO);
        p.icon(MARKS, SIZE.w, all, 2.0, SNAP);
        let size = scale.size_px(SIZE);
        let cell = cell(scale);
        let r = DipRect::new(
            scale.dip((size.w - cell) / 2),
            scale.dip((size.h - cell) / 2),
            scale.dip(cell),
            scale.dip(cell),
        )
        .inset(-1.5);
        p.outline(r, 0.0, 3.0, DARK_INK);
        p.outline(r, 0.0, 1.0, WHITE);
    }

    /// Where the pointer is on its screen, and the colour there.
    pub fn write_label(p: &Painter, at: PxPoint, argb: u32) {
        let all = DipRect::new(12.0, 0.0, LABEL.w - 24.0, LABEL.h);
        let style = Type::regular(14.0);
        let place = format!("{}, {}", at.x, at.y);
        p.text(&place, all, style, Align::Left, THEME.ink);
        let hex = format!("#{:06X}", argb & 0x00ff_ffff);
        p.text(&hex, all, style, Align::Right, THEME.ink);
        let w = p.measure(&hex, style);
        let swatch = DipRect::new(all.right() - w - 20.0, all.centre().y - 7.0, 14.0, 14.0);
        p.fill(swatch.inset(-1.0), 5.0, DARK_INK);
        p.fill(swatch, 4.0, Colour::rgb(argb & 0x00ff_ffff));
    }
}

pub mod hint {
    use super::*;

    const HEIGHT: f32 = 46.0;
    const TOP: f32 = 18.0;
    const KEY_HEIGHT: f32 = 24.0;
    /// It gives way when the pointer comes this close.
    const SHY: f32 = 28.0;

    fn size(take: Take) -> DipSize {
        let w = match take {
            Take::Seen => 740.0,
            Take::Long => 800.0,
        };
        DipSize { w, h: HEIGHT }
    }

    pub fn new(take: Take, scale: Scale) -> Result<Sprite, PortError> {
        Sprite::new(Glass::STRIP, THEME.panel, size(take), scale)
    }

    pub fn place(take: Take, screen: PxRect, scale: Scale) -> PxPoint {
        PxPoint::new(
            screen.x + (screen.w - scale.px(size(take).w)) / 2,
            screen.y + scale.px(TOP),
        )
    }

    pub fn is_near(take: Take, pointer: PxPoint, screen: PxRect, scale: Scale) -> bool {
        let (at, size) = (place(take, screen, scale), scale.size_px(size(take)));
        PxRect::new(at.x, at.y, size.w, size.h)
            .grow(scale.px(SHY))
            .contains(pointer)
    }

    pub fn write(p: &Painter, take: Take) {
        let (drag, other) = match take {
            Take::Seen => (words::DRAG, words::LONG),
            Take::Long => (words::DRAG_LONG, words::SEEN),
        };
        let parts = [
            (None, drag),
            (None, words::CLICK),
            (Some(words::ENTER), words::WHOLE),
            (Some(words::TAB), other),
            (Some(words::ESC), words::CANCEL),
        ];
        let (text, small) = (Type::regular(15.0), Type::regular(14.0));
        let key_width = |k: Option<&str>| k.map_or(0.0, |k| p.measure(k, small) + 16.0);
        let widths = parts.map(|(key, word)| {
            let gap = if key.is_some() { 8.0 } else { 0.0 };
            key_width(key) + gap + p.measure(word, text)
        });
        let room = size(take).w - 40.0 - widths.iter().sum::<f32>();
        let mut at = DipPoint { x: 20.0, y: 0.0 };
        for ((key, word), w) in parts.into_iter().zip(widths) {
            let mut x = at.x;
            if let Some(key) = key {
                let top = (HEIGHT - KEY_HEIGHT) / 2.0;
                let cap = DipRect::new(x, top, key_width(Some(key)), KEY_HEIGHT);
                p.fill(cap, corner::SMALL, WHITE);
                p.outline(cap.inset(0.5), corner::SMALL - 0.5, 1.0, THEME.line);
                p.text(key, cap, small, Align::Centre, DARK_INK);
                x = cap.right() + 8.0;
            }
            let r = DipRect::new(x, at.y, w, HEIGHT);
            p.text(word, r, text, Align::Left, THEME.ink);
            at.x += w + room / 4.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::geometry::PxSize;

    const SCREEN: PxRect = PxRect::new(-1823, -1440, 3440, 1440);

    #[test]
    fn the_tag_stays_on_its_screen() {
        let s = Scale::from_dpi(120);
        let size = s.size_px(tag::SIZE);
        for hole in [
            SCREEN,
            PxRect::new(-1823, -1440, 10, 10),
            PxRect::new(1600, -20, 17, 20),
            PxRect::new(-2000, -1500, 4000, 100),
        ] {
            let at = tag::place(hole, SCREEN, s);
            let r = PxRect::new(at.x, at.y, size.w, size.h);
            assert_eq!(r.intersect(SCREEN), Some(r), "{hole:?}");
        }
    }

    #[test]
    fn the_magnifier_never_covers_the_pointer_or_leaves_the_screen() {
        let s = Scale::from_dpi(120);
        for p in [
            PxPoint::new(-1823, -1440),
            PxPoint::new(1616, -1),
            PxPoint::new(0, -700),
            PxPoint::new(1616, -1440),
        ] {
            for (at, size) in lens::place(p, SCREEN, s)
                .into_iter()
                .zip([lens::SIZE, lens::LABEL])
            {
                let size = s.size_px(size);
                let r = PxRect::new(at.x, at.y, size.w, size.h);
                assert!(!r.contains(p));
                assert_eq!(r.intersect(SCREEN), Some(r), "{p:?}");
            }
        }
    }

    #[test]
    fn the_magnifier_has_the_pointed_pixel_in_its_middle() {
        let mut px = vec![0xffff_ffff; 100];
        px[5 * 10 + 4] = 0xff00_0001;
        let picture = Picture::new(PxSize::new(10, 10), px).unwrap();
        for dpi in [96, 120, 144, 192] {
            let s = Scale::from_dpi(dpi);
            let size = s.size_px(lens::SIZE);
            let big = lens::enlarge(&picture, PxPoint::new(4, 5), s);
            let middle = (size.h / 2) * size.w + size.w / 2;
            assert_eq!(big[middle as usize], 0xff00_0001, "{dpi}");
            let shown = big.iter().filter(|p| **p == 0xff00_0001).count() as i32;
            assert_eq!(shown, s.px(4.0).pow(2), "{dpi}");
        }
    }
}

//! Draws a panel: glass at the bottom, then what its view puts there, then the buttons.

use application::ports::PortError;
use domain::{
    geometry::{DipRect, DipSize, PxPoint, PxRect, PxSize, Scale},
    motion::{self, mix},
    picture::Picture,
};
use platform::dib::Dib;

use crate::{
    glass::{Blur, Glass, Pane, Plate},
    painter::{Painter, Studio, Type},
    panel::{Kind, View},
    surface::Surface,
    theme::{Colour, Skin, Theme},
};

/// A bitmap in the making, for drawing and glass in turns.
pub struct Stage<'a> {
    studio: &'a Studio,
    dib: &'a mut Dib,
    /// Nothing changes outside this.
    part: PxRect,
    scale: Scale,
    theme: Theme,
}

/// A soft shadow below something.
#[derive(Clone, Copy, Debug)]
pub struct Drop {
    pub down: f32,
    pub blur: f32,
    pub colour: Colour,
}

impl Stage<'_> {
    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// How wide a line of text is.
    pub fn measure(&self, text: &str, style: Type) -> f32 {
        self.studio.measure(text, style)
    }

    /// Draws something on a sheet of its own, to put down as a whole.
    pub fn apart(
        &self,
        size: DipSize,
        draw: impl FnOnce(&mut Stage),
    ) -> Result<Picture, PortError> {
        let mut dib = Dib::new(self.scale.size_px(size))?;
        draw(&mut Stage {
            studio: self.studio,
            part: whole(&dib),
            dib: &mut dib,
            scale: self.scale,
            theme: self.theme,
        });
        Ok(Picture::new(dib.size(), dib.argb().to_vec())?)
    }

    pub fn paint(&mut self, draw: impl FnOnce(&Painter)) -> Result<(), PortError> {
        self.studio
            .paint_part(self.dib, self.part, self.scale, PxPoint::default(), draw)
    }

    /// Takes away everything that was drawn before.
    pub fn clear(&mut self) {
        let part = self.part;
        self.surface().clear(part);
    }

    /// Pours a pane over what is already there. Nothing changes outside `clip`.
    pub fn glass(&mut self, r: DipRect, glass: Glass, skin: Skin, clip: DipRect) {
        let place = self.px(r);
        let clip = self.px(clip);
        let pane = Pane::new(glass, skin, self.scale, place.size());
        let outer = pane.outer();
        let mut top = vec![0; outer.size().area().unwrap_or(0)];
        pane.cast(&mut top);
        pane.pour(&self.surface().copy(place), &mut top);
        self.lay(&top, outer.offset(place.x, place.y), clip);
    }

    /// The shadow of a box at `r`.
    pub fn shadow(&mut self, r: PxRect, drop: Drop, clip: DipRect) {
        let clip = self.px(clip);
        let blur = Blur::new(r.size(), self.scale, drop.down, drop.blur);
        let outer = blur.outer();
        self.lay(&blur.render(drop.colour), outer.offset(r.x, r.y), clip);
    }

    /// Puts a picture there, pixel for pixel.
    pub fn picture(&mut self, picture: &Picture, at: PxPoint, clip: DipRect) {
        let clip = self.px(clip);
        let size = picture.size();
        self.lay(
            picture.argb(),
            PxRect::new(at.x, at.y, size.w, size.h),
            clip,
        );
    }

    /// As `picture`, with round corners.
    pub fn round_picture(&mut self, picture: &Picture, at: PxPoint, clip: DipRect, radius: f32) {
        let Some(clip) = self.px(clip).intersect(self.part) else {
            return;
        };
        let radius = radius * self.scale.factor();
        self.surface()
            .lay_round(picture.argb(), picture.size(), at, clip, radius);
    }

    fn plate(&mut self, r: DipRect, radius: f32) {
        let place = self.px(r);
        let plate = Plate::new(radius, self.scale, place.size());
        let outer = plate.outer().offset(place.x, place.y);
        if outer.intersect(self.part).is_some() {
            self.lay(&plate.render(), outer, self.part);
        }
    }

    fn surface(&mut self) -> Surface<'_> {
        let size = self.dib.size();
        Surface {
            pixels: self.dib.argb_mut(),
            size,
        }
    }

    fn lay(&mut self, top: &[u32], place: PxRect, clip: PxRect) {
        if let Some(clip) = clip.intersect(self.part) {
            self.surface()
                .lay(top, place.size(), place.origin(), clip, 1.0);
        }
    }

    pub fn px(&self, r: DipRect) -> PxRect {
        self.scale.rect_px(r)
    }
}

fn whole(dib: &Dib) -> PxRect {
    let size = dib.size();
    PxRect::new(0, 0, size.w, size.h)
}

/// How the buttons look at this moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    /// How far the pressed button has gone down, 0 to 1.
    pub down: f32,
    pub focus: Option<usize>,
}

/// Draws one complete panel. Also used without a window, to compare with the design.
pub struct Face {
    size: PxSize,
    scale: Scale,
    theme: Theme,
    pane: Pane,
    /// Everything that stays while buttons are touched. Gone while the panel rests.
    base: Option<Dib>,
    /// The same with its buttons, if it has any.
    frame: Option<Dib>,
}

impl Face {
    /// `behind` is what the panel covers: exactly the panel's size in pixels. Nobody looks at it when
    /// the view is solid.
    pub fn new<V: View>(
        studio: &Studio,
        view: &V,
        theme: Theme,
        scale: Scale,
        behind: &[u32],
    ) -> Result<Self, PortError> {
        let size = scale.size_px(view.size());
        let mut face = Self {
            size,
            scale,
            theme,
            base: None,
            frame: None,
            pane: Pane::new(view.glass(), view.skin(&theme), scale, size),
        };
        face.pour(studio, view, behind)?;
        Ok(face)
    }

    pub fn size(&self) -> PxSize {
        self.size
    }

    /// Shows something new through the glass. `draw` has to follow.
    pub fn pour<V: View>(
        &mut self,
        studio: &Studio,
        view: &V,
        behind: &[u32],
    ) -> Result<(), PortError> {
        let mut base = match self.base.take() {
            Some(base) => base,
            None => Dib::new(self.size)?,
        };
        if !view.is_solid() {
            let covered = view.covered(self.scale);
            self.pane.pour_bare(behind, base.argb_mut(), covered);
        }
        self.base = Some(base);
        self.dress(studio, view);
        Ok(())
    }

    /// Draws what lies under the buttons again, over the glass as it is. For views that cover it.
    pub fn dress<V: View>(&mut self, studio: &Studio, view: &V) {
        if let Some(base) = &mut self.base {
            view.dress(&mut Stage {
                studio,
                part: whole(base),
                dib: base,
                scale: self.scale,
                theme: self.theme,
            });
        }
    }

    /// What the panel looks like. Nothing while it rests.
    pub fn front(&self) -> Option<&Dib> {
        self.frame.as_ref().or(self.base.as_ref())
    }

    /// Frees the bitmaps. `pour` brings them back.
    pub fn rest(&mut self) {
        self.base = None;
        self.frame = None;
    }

    pub fn is_resting(&self) -> bool {
        self.base.is_none()
    }

    /// Where the shadow lies, seen from the panel's top left corner.
    pub fn outer(&self) -> PxRect {
        self.pane.outer()
    }

    /// The shadow alone. The panel lies on top of it.
    pub fn shadow(&self) -> Result<Dib, PortError> {
        let mut dib = Dib::new(self.outer().size())?;
        self.pane.cast(dib.argb_mut());
        Ok(dib)
    }

    pub fn draw<V: View>(
        &mut self,
        studio: &Studio,
        view: &V,
        touch: Touch,
    ) -> Result<(), PortError> {
        let all = PxRect::new(0, 0, self.size.w, self.size.h);
        self.draw_part(studio, view, touch, all)
    }

    /// As `draw`, when nothing outside `part` looks different from the last time.
    pub fn draw_part<V: View>(
        &mut self,
        studio: &Studio,
        view: &V,
        touch: Touch,
        part: PxRect,
    ) -> Result<(), PortError> {
        let controls = view.controls();
        let Some(base) = self.base.as_ref().filter(|_| !view.is_finished()) else {
            return Ok(());
        };
        let all = whole(base);
        let (mut frame, part) = match self.frame.take() {
            Some(frame) => (frame, part.intersect(all)),
            None => (Dib::new(self.size)?, Some(all)),
        };
        let Some(part) = part else {
            self.frame = Some(frame);
            return Ok(());
        };
        copy_part(base, &mut frame, part);
        let size = |i: usize| {
            let down = if touch.pressed == Some(i) {
                touch.down
            } else {
                0.0
            };
            mix(1.0, motion::PRESS_SCALE, down)
        };
        let theme = self.theme;
        let mut stage = Stage {
            studio,
            dib: &mut frame,
            part,
            scale: self.scale,
            theme,
        };
        view.set_out(&mut stage);
        for (i, c) in controls.iter().enumerate() {
            if c.kind == Kind::Main {
                stage.plate(shrunk(c.place, size(i)), c.radius);
            }
        }
        let done = stage.paint(|p| {
            view.paint(p, &theme);
            for (i, c) in controls.iter().enumerate() {
                let hover = touch.hover == Some(i);
                let draw = || {
                    p.turned(c.place.centre(), size(i), 0.0, || {
                        if c.kind == Kind::Plain && hover {
                            p.fill(c.place, c.radius, theme.ink.alpha(0.09));
                        }
                        view.paint_control(c, hover, p, &theme);
                    });
                };
                let outline = || {
                    if touch.focus == Some(i) {
                        p.outline(c.place.inset(-3.0), c.radius + 3.0, 2.0, theme.ink);
                    }
                };
                match c.within {
                    Some(within) => {
                        p.clipped(within, draw);
                        p.clipped(within.inset(-4.0), outline);
                    }
                    None => {
                        draw();
                        outline();
                    }
                }
            }
        });
        self.frame = Some(frame);
        done
    }
}

/// Both bitmaps have the same size, and `part` lies within it.
fn copy_part(from: &Dib, to: &mut Dib, part: PxRect) {
    let width = from.size().w as usize;
    let rows = part.y as usize * width..part.bottom() as usize * width;
    let span = part.x as usize..part.right() as usize;
    let to = to.argb_mut()[rows.clone()].chunks_exact_mut(width);
    for (to, from) in to.zip(from.argb()[rows].chunks_exact(width)) {
        to[span.clone()].copy_from_slice(&from[span.clone()]);
    }
}

fn shrunk(r: DipRect, factor: f32) -> DipRect {
    let (w, h) = (r.w * factor, r.h * factor);
    DipRect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h)
}

//! A few words next to a button that has only an icon, once the pointer rests on it.

use std::{rc::Rc, time::Duration};

use application::ports::PortError;
use domain::geometry::{DipRect, DipSize, PxPoint, PxRect, PxSize, Scale};
use platform::dib::Dib;

use crate::{
    glass::Blur,
    kit::Kit,
    layer::{Deaf, Layer, Nature},
    painter::{Align, Type},
    theme::{SHADOW, corner},
};

/// How long the pointer has to rest first.
pub const WAIT: Duration = Duration::from_millis(500);
const HEIGHT: f32 = 30.0;
const PAD: f32 = 10.0;
/// Between the button and the words.
const GAP: f32 = 6.0;
const STYLE: Type = Type::regular(14.0);

/// Goes away when it is dropped.
pub struct Tip {
    _layer: Layer,
}

impl Tip {
    /// `button` is where the button stands on the desk.
    pub fn open(
        words: &str,
        button: PxRect,
        scale: Scale,
        kit: &Kit,
        owner: &Layer,
    ) -> Result<Self, PortError> {
        let studio = kit.studio()?;
        let theme = kit.theme();
        let size = DipSize {
            w: studio.measure(words, STYLE).ceil() + 2.0 * PAD,
            h: HEIGHT,
        };
        let room = kit
            .source
            .screens()?
            .iter()
            .find(|s| s.place.contains(button.middle()))
            .map(|s| s.place);
        let place = place(button, scale.size_px(size), scale.px(GAP), room);

        let blur = Blur::new(place.size(), scale, 2.0, 8.0);
        let outer = blur.outer();
        let mut dib = Dib::new(outer.size())?;
        dib.argb_mut()
            .copy_from_slice(&blur.render(SHADOW.alpha(0.26)));
        let origin = PxPoint::new(-outer.x, -outer.y);
        let all = DipRect::new(0.0, 0.0, size.w, size.h);
        studio.paint(&mut dib, scale, origin, |p| {
            p.fill(all, corner::SMALL, theme.surface);
            p.outline(all.inset(0.5), corner::SMALL, 1.0, theme.sheet_edge);
            p.text(words, all, STYLE, Align::Centre, theme.ink);
        })?;

        let nature = Nature {
            on_top: true,
            ghost: true,
            quiet: true,
            ..Nature::default()
        };
        let cover = outer.offset(place.x, place.y);
        let layer = Layer::new(cover, nature, Some(owner), Rc::new(Deaf))?;
        layer.show(&dib, cover, 1.0)?;
        layer.reveal();
        Ok(Self { _layer: layer })
    }
}

/// Above the button, or below it when the screen ends there.
fn place(button: PxRect, size: PxSize, gap: i32, room: Option<PxRect>) -> PxRect {
    let x = button.middle().x - size.w / 2;
    let above = PxRect::new(x, button.y - gap - size.h, size.w, size.h);
    let Some(room) = room else {
        return above;
    };
    let chosen = if above.y >= room.y {
        above
    } else {
        PxRect {
            y: button.bottom() + gap,
            ..above
        }
    };
    chosen.kept_in(room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_stay_on_the_screen_and_off_the_button() {
        let room = PxRect::new(-2560, 0, 2560, 1440);
        let size = PxSize::new(200, 45);
        for button in [
            PxRect::new(-1200, 700, 66, 66),
            PxRect::new(-2560, 0, 66, 66),
            PxRect::new(-66, 1374, 66, 66),
            PxRect::new(-66, 10, 66, 66),
        ] {
            let at = place(button, size, 9, Some(room));
            assert_eq!(at.intersect(room), Some(at), "{button:?}");
            assert_eq!(at.intersect(button), None, "{button:?}");
        }
    }
}

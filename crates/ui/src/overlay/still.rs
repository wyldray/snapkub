//! One finished frame without opening a window, to compare with the design.

use application::ports::PortError;
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    picture::Picture,
};

use super::{
    LINE, SNIPPED_LINE, Take,
    bar::{Layout, Shows},
    base::{Look, Ring, compose},
    dash,
    sprites::{Sign, lens, tag},
};
use crate::{painter::Studio, strings::overlay as words, surface::Surface};

/// With a pointer, people are still choosing. Without one, the cut was just made.
pub fn still(
    studio: &Studio,
    picture: &Picture,
    hole: PxRect,
    pointer: Option<PxPoint>,
    scale: Scale,
    take: Take,
) -> Result<Vec<u32>, PortError> {
    let place = PxRect::new(0, 0, picture.size().w, picture.size().h);
    let (line, dash) = match pointer {
        Some(_) => (LINE, Some(dash(scale, 0.0))),
        None => (SNIPPED_LINE, None),
    };
    let look = Look {
        hole,
        ring: Ring::around(hole, place, line, scale, dash),
    };
    let shown = |r: PxRect| {
        let mut out = vec![0; r.size().area().unwrap_or(0)];
        compose(picture, place, &look, r, &mut out);
        out
    };

    let mut sprites = Vec::new();
    let mut bar = None;
    let mut is_on_bar = false;
    if let Some(pointer) = pointer {
        let layout = Layout::new(studio, place, scale);
        let mut strip = layout.sprite(scale)?;
        let at = layout.place(place, scale);
        strip.at = Some(at);
        let under = strip.under(pointer);
        is_on_bar = under.is_some();
        let shows = Shows {
            take,
            pointed: under.and_then(|p| layout.button_at(p, take)),
            is_down: false,
        };
        strip.renew(studio, &shown(strip.glass_at(at)), |p| {
            layout.write(p, shows);
        })?;
        bar = Some(strip.glass_at(at));
        sprites.push(strip);
    }
    let mut size = tag::new(scale)?;
    let at = tag::place(hole, place, bar, scale);
    let text = match pointer {
        Some(_) => tag::size_text(hole, take),
        None => words::SNIPPED.to_owned(),
    };
    size.renew(studio, &shown(size.glass_at(at)), |p| {
        tag::write(p, &text, Sign::of(take));
    })?;
    size.at = Some(at);
    sprites.push(size);
    if let Some(pointer) = pointer.filter(|_| !is_on_bar) {
        let [mut glass, mut label] = lens::new(scale)?;
        let [at, label_at] = lens::place(pointer, place, scale);
        glass.renew(studio, &lens::enlarge(picture, pointer, scale), |p| {
            lens::write(p, scale);
        })?;
        glass.at = Some(at);
        let colour = picture.pixel(pointer).unwrap_or(0);
        label.renew(studio, &shown(label.glass_at(label_at)), |p| {
            lens::write_label(p, pointer, colour);
        })?;
        label.at = Some(label_at);
        sprites.extend([glass, label]);
    }

    let mut out = shown(place);
    let mut surface = Surface {
        pixels: &mut out,
        size: picture.size(),
    };
    for s in &sprites {
        let cover = s.cover();
        surface.lay(s.pixels(), cover.size(), cover.origin(), place, 1.0);
    }
    Ok(out)
}

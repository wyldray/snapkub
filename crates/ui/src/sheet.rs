//! A picture with everything people did to it. Marks are drawn here and nowhere else, so what people
//! see while they work is what they get when they paste.

use application::ports::PortError;
use domain::{
    document::{
        Arrow, BACKGROUND_CORNER, Document, Figure, HIGHLIGHTER_ALPHA, Head, Lettering, Line, Mark,
        MarkId, Part, PicPoint, PicRect, ROUND_CORNER, Shape, Swatch, Text,
    },
    geometry::{DipPoint, DipRect, PxPoint, PxRect, PxSize, Scale},
    picture::{Picture, checked_area},
};
use platform::dib::Dib;

use crate::{
    fonts::Face,
    icons, mark_icons,
    painter::{Align, Painter, Studio, Type, Weight},
    step_badge,
    strokes::{self, Look, Outline},
    surface::{Surface, over},
    theme::Colour,
};

/// The finished picture is drawn in pieces of this size, so that its own pixels are the only large
/// thing in memory.
const PIECE: i32 = 1024;

/// The line around a head, in widths of the arrow's own. A full head has one only to make it as round as
/// the line is.
const FULL_HEAD: f32 = 0.4;
const HOLLOW_HEAD: f32 = 0.6;

pub fn colour(swatch: Swatch) -> Colour {
    Colour::rgb(swatch.argb() & 0x00ff_ffff)
}

/// How the words of a text look. `size` is that of our own font, which is a little stronger than
/// usual. Others are as their makers meant them, but not smaller.
pub fn text_style(face: Face, size: f32) -> Type {
    let weight = if face == Face::OWN {
        Weight::Medium
    } else {
        Weight::Regular
    };
    Type {
        size: face.grown(size),
        weight,
        face,
    }
}

/// How letters on a picture look. `face` is that of their font.
fn style_of(letters: &Lettering, face: Face, density: f32) -> Type {
    text_style(face, letters.size.units() * density)
}

/// Draws every mark, with one drawing unit for each pixel of the picture. `but` is left out, because
/// people are typing in its place.
pub fn draw_marks(p: &Painter, document: &Document, but: Option<MarkId>) {
    for mark in document.marks().iter().filter(|m| Some(m.id) != but) {
        draw_mark(p, document, mark);
    }
}

fn draw_mark(p: &Painter, document: &Document, mark: &Mark) {
    let density = document.density();
    match &mark.shape {
        Shape::Pen {
            stroke,
            colour: c,
            line,
        } => {
            strokes::along(p, &dips(stroke.points()), look(*line, density), colour(*c));
        }
        Shape::Highlighter { rect, colour: c } => {
            p.fill(dip_rect(*rect), 0.0, colour(*c).alpha(HIGHLIGHTER_ALPHA));
        }
        Shape::Arrow {
            from,
            to,
            course,
            colour: c,
            line,
            head,
        } => {
            let way = course.points(*from, *to);
            paint_arrow(p, &way, (*line, *head), density, colour(*c));
        }
        Shape::Figure {
            rect,
            colour: c,
            line,
            figure,
            is_filled,
        } => {
            let line = (!is_filled).then(|| look(*line, density));
            paint_figure(p, *figure, dip_rect(*rect), density, line, colour(*c));
        }
        Shape::Icon {
            rect,
            colour: c,
            line,
            icon,
        } => {
            let stroke = mark_icons::STROKE * line.width.times_in_icon();
            let path = mark_icons::path(*icon);
            p.icon(path, icons::VIEW, dip_rect(*rect), stroke, colour(*c));
        }
        Shape::Picture { rect, picture } => p.picture(picture, dip_rect(*rect)),
        Shape::Text {
            at,
            text,
            colour: c,
            letters,
        } => {
            let style = style_of(letters, p.face(letters.font.as_ref()), density);
            // Whoever repaints a part of the picture counts on these bounds, so nothing may stick out.
            let bounds = dip_rect(mark.shape.outer_bounds(density));
            p.clipped(bounds, || {
                for (line, row) in text.as_str().split('\n').zip(0u16..) {
                    let down = f32::from(row) * letters.size.line_height() * density;
                    let at = dip(at.offset(0.0, down));
                    p.words(line, at, style, Align::Left, colour(*c));
                }
            });
        }
        Shape::Step {
            at,
            colour: c,
            badge,
            aim,
        } => {
            let number = document.step_number(mark.id).unwrap_or(1).to_string();
            let on_body = Colour::rgb(c.badge_label_argb() & 0x00ff_ffff);
            let colours = step_badge::Colours {
                body: colour(*c),
                middle: on_body,
                on_body,
            };
            step_badge::paint(p, *badge, (dip(*at), *aim), density, &colours, &number);
        }
        Shape::Cover { rect } => {
            if let Some(veil) = document.veil(*rect) {
                // Whole pixels, the same ones the finished picture loses, also around the corners.
                let place = px_rect(veil.place);
                p.fill(place, 0.0, Colour::rgb(veil.ground & 0x00ff_ffff));
                p.shades(place, veil.corner, &veil.shades);
            }
        }
    }
}

/// The line as it is drawn where a design unit is as large as `unit`.
pub fn look(line: Line, unit: f32) -> Look {
    Look {
        width: line.width.units() * unit,
        style: line.style,
    }
}

/// An arrow that goes this way. `unit` is how large a design unit is.
pub fn paint_arrow(
    p: &Painter,
    way: &[PicPoint],
    (line, head): (Line, Head),
    unit: f32,
    colour: Colour,
) {
    let Arrow { shaft, parts } = head.arrow(way, line, unit);
    let look = look(line, unit);
    if let Some(shaft) = shaft {
        strokes::between(p, &dips(&shaft), look, colour);
    }
    for part in parts {
        match part {
            Part::Line(points) => p.line(&dips(&points), look.width, colour),
            Part::Ring(corners) => {
                let nib = (look.width * HOLLOW_HEAD).into();
                p.polygon(&dips(&corners), Some(nib), colour);
            }
            Part::Full(corners) => {
                let (corners, nib) = (dips(&corners), (look.width * FULL_HEAD).into());
                p.polygon(&corners, None, colour);
                p.polygon(&corners, Some(nib), colour);
            }
            Part::Disc(disc) => p.dot(dip(disc.centre), disc.radius, colour),
        }
    }
}

/// Full of colour, or only a line. `unit` is how large a design unit is.
pub fn paint_figure(
    p: &Painter,
    figure: Figure,
    r: DipRect,
    unit: f32,
    line: Option<Look>,
    colour: Colour,
) {
    let corners: Vec<DipPoint>;
    let outline = match figure {
        Figure::Box => Outline::Box(r, 0.0),
        Figure::Round => {
            let radius = (ROUND_CORNER * unit).min(r.w / 2.0).min(r.h / 2.0);
            Outline::Box(r, radius)
        }
        Figure::Ellipse => Outline::Oval(r),
        _ => {
            let place = PicRect::new(r.x, r.y, r.right(), r.bottom());
            corners = dips(&figure.corners(place));
            Outline::Corners(&corners)
        }
    };
    match (line, outline) {
        (Some(look), _) => strokes::around(p, outline, look, colour),
        (None, Outline::Box(r, radius)) => p.fill(r, radius, colour),
        (None, Outline::Oval(r)) => p.oval(r, None, colour),
        (None, Outline::Corners(corners)) => p.polygon(corners, None, colour),
    }
}

fn dips(points: &[PicPoint]) -> Vec<DipPoint> {
    points.iter().map(|p| dip(*p)).collect()
}

fn dip(p: PicPoint) -> DipPoint {
    DipPoint { x: p.x, y: p.y }
}

fn dip_rect(r: PicRect) -> DipRect {
    DipRect::new(r.left, r.top, r.width(), r.height())
}

fn px_rect(r: PxRect) -> DipRect {
    Scale::ONE.rect_dip(r)
}

/// How far a line of text reaches above and below where it stands, as shares of its size. Thai marks
/// stack up high.
const ABOVE: f32 = 1.1;
const BELOW: f32 = 0.42;
/// Between text and the edge of the picture.
const TEXT_MARGIN: f32 = 4.0;

/// Where the words of a text are, as people see them.
pub fn words_place(
    p: &Painter,
    at: PicPoint,
    text: &Text,
    letters: &Lettering,
    density: f32,
) -> PicRect {
    let style = style_of(letters, p.face(letters.font.as_ref()), density);
    let lines = text.as_str().split('\n');
    let more = lines.clone().skip(1).count() as f32 * letters.size.line_height() * density;
    let widest = lines.map(|l| p.measure(l, style)).fold(0.0, f32::max);
    PicRect::new(
        at.x,
        at.y - ABOVE * style.size,
        at.x + widest,
        at.y + more + BELOW * style.size,
    )
}

/// Where words that people typed at `at` go so that all of them can be seen: what is too long for the
/// right edge moves to the left, and what is too long for the picture goes on below.
pub fn seat(
    studio: &Studio,
    document: &Document,
    at: PicPoint,
    words: &str,
    letters: &Lettering,
) -> (PicPoint, String) {
    let density = document.density();
    let style = style_of(letters, studio.face(letters.font.as_ref()), density);
    let margin = TEXT_MARGIN * density;
    let crop = document.crop();
    let room = (crop.w as f32 - 2.0 * margin).max(style.size);
    let words = if studio.measure(words, style) > room {
        studio
            .wrapped(words, style, room)
            .unwrap_or_else(|_| words.to_owned())
    } else {
        words.to_owned()
    };
    let widest = words
        .split('\n')
        .map(|line| studio.measure(line.trim_end(), style))
        .fold(0.0, f32::max);
    let more = words.matches('\n').count() as f32 * letters.size.line_height() * density;
    let kept = |v: f32, least: f32, most: f32| v.min(most).max(least);
    let x = kept(
        at.x,
        crop.x as f32 + margin,
        crop.right() as f32 - margin - widest,
    );
    let y = kept(
        at.y,
        crop.y as f32 + ABOVE * style.size,
        crop.bottom() as f32 - BELOW * style.size - more,
    );
    (PicPoint::new(x, y), words)
}

/// What leaves the editor: one flat picture. Nothing under a cover is in it, because the covered
/// pixels are gone before anything is drawn. Besides the original it is the only large thing in memory.
pub fn finished(studio: &Studio, document: &Document) -> Result<Picture, PortError> {
    let size = document.output_size()?;
    let (crop, backdrop) = (document.crop(), document.background());
    let is_whole = crop.size() == document.picture().size();
    if is_whole && document.marks().is_empty() && backdrop.is_none() {
        return Ok(document.picture().clone());
    }
    let pad = document.padding();
    let image = PxRect::new(pad, pad, crop.w, crop.h);
    let ground = backdrop.map_or(0, Swatch::argb);
    let mut pixels = vec![ground; checked_area(size)?];
    document.copy_kept(parts_of_rows(&mut pixels, size, image));
    if backdrop.is_some() {
        let corner = BACKGROUND_CORNER * document.density();
        blend_into(&mut pixels, size, image, corner, ground);
    }
    let mut sheet = Surface {
        pixels: &mut pixels,
        size,
    };
    mark_pieces(studio, document, &mut sheet, image)?;
    // The window shows them at another size.
    studio.forget_pictures();
    Ok(Picture::new(size, pixels)?)
}

/// The part of every row that lies in `r`, which is on the sheet.
fn parts_of_rows(pixels: &mut [u32], size: PxSize, r: PxRect) -> impl Iterator<Item = &mut [u32]> {
    let rows = pixels.chunks_exact_mut(size.w.max(1) as usize);
    let rows = rows.skip(r.y as usize).take(r.h as usize);
    rows.map(move |row| {
        let part = row.get_mut(r.x as usize..r.right() as usize);
        part.unwrap_or_default()
    })
}

/// Lets the backdrop show around the round corners of the picture that was copied onto it, and where the
/// picture is see-through. The same corners as `Surface::lay_round` makes.
fn blend_into(pixels: &mut [u32], size: PxSize, image: PxRect, corner: f32, ground: u32) {
    let radius = corner.min(image.w.min(image.h) as f32 / 2.0);
    // How far a pixel is past the middle of the corner's circle, on the way to the edge.
    let past = |v: i32, side: i32| (radius - v.min(side - 1 - v) as f32 - 0.5).max(0.0);
    for (y, row) in (0..).zip(parts_of_rows(pixels, size, image)) {
        let down = past(y, image.h);
        for (x, pixel) in (0..).zip(row) {
            let share = if down > 0.0 {
                let inside = radius + 0.5 - past(x, image.w).hypot(down);
                (inside.clamp(0.0, 1.0) * 256.0) as u32
            } else {
                256
            };
            *pixel = over(*pixel, ground, share);
        }
    }
}

fn mark_pieces(
    studio: &Studio,
    document: &Document,
    sheet: &mut Surface,
    image: PxRect,
) -> Result<(), PortError> {
    let crop = document.crop();
    // From the picture to the sheet.
    let (dx, dy) = (image.x - crop.x, image.y - crop.y);
    let reach: Vec<PxRect> = document
        .marks()
        .iter()
        .map(|m| m.shape.outer_bounds(document.density()).pixels())
        .filter_map(|r| r.offset(dx, dy).intersect(image))
        .collect();
    let mut dib: Option<Dib> = None;
    for piece in pieces(sheet.size) {
        if !reach.iter().any(|r| r.intersect(piece).is_some()) {
            continue;
        }
        let mut canvas = match dib.take().filter(|d| d.size() == piece.size()) {
            Some(canvas) => canvas,
            None => Dib::new(piece.size())?,
        };
        let rows = canvas.argb_mut().chunks_exact_mut(piece.w as usize);
        let there = parts_of_rows(sheet.pixels, sheet.size, piece);
        for (to, from) in rows.zip(there) {
            to.iter_mut().zip(from).for_each(|(to, from)| *to = *from);
        }
        let origin = PxPoint::new(-piece.x, -piece.y);
        studio.paint(&mut canvas, Scale::ONE, origin, |p| {
            within(p, document, px_rect(image), 1.0, || {
                let origin = DipPoint {
                    x: dx as f32,
                    y: dy as f32,
                };
                p.placed(origin, 1.0, || draw_marks(p, document, None));
            });
        })?;
        let all = PxRect::new(0, 0, sheet.size.w, sheet.size.h);
        sheet.lay(canvas.argb(), piece.size(), piece.origin(), all, 1.0);
        dib = Some(canvas);
    }
    Ok(())
}

/// Keeps `draw` on the picture, whose corners are round when it lies on a backdrop. `zoom` is how many
/// drawing units a picture pixel takes here.
pub fn within(p: &Painter, document: &Document, image: DipRect, zoom: f32, draw: impl FnOnce()) {
    if document.background().is_some() {
        p.inside(image, BACKGROUND_CORNER * document.density() * zoom, draw);
    } else {
        p.clipped(image, draw);
    }
}

fn pieces(size: PxSize) -> impl Iterator<Item = PxRect> {
    let starts = |length: i32| (0..length).step_by(PIECE as usize);
    starts(size.h).flat_map(move |y| {
        starts(size.w).map(move |x| PxRect::new(x, y, PIECE.min(size.w - x), PIECE.min(size.h - y)))
    })
}

#[cfg(test)]
mod tests {
    use domain::document::{Badge, Bend, DOWN, FontName, Icon, LineStyle, LineWidth, TextSize};

    use super::*;
    use crate::theme::SHADOW;

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    /// No two pixels are alike and none is a colour anything is drawn in, so one that survives can be
    /// told.
    fn noise(w: i32, h: i32) -> Picture {
        let pixels = (0..(w * h) as u32).map(|i| 0xFF00_0000 | (i * 7 + 1));
        Picture::new(PxSize::new(w, h), pixels.collect()).unwrap()
    }

    fn with(document: &Document, shape: Shape) -> Document {
        document.with_mark(shape).unwrap().0
    }

    #[test]
    fn untouched_pictures_are_not_even_copied() {
        let studio = Studio::new().unwrap();
        let document = Document::new(noise(50, 40));
        let out = finished(&studio, &document).unwrap();
        assert!(std::ptr::eq(
            out.argb().as_ptr(),
            document.picture().argb().as_ptr()
        ));
    }

    #[test]
    fn nothing_under_a_cover_leaves_the_editor() {
        let studio = Studio::new().unwrap();
        // Two pictures that differ in every pixel under the covers and nowhere else.
        let picture = noise(1300, 60);
        let is_hidden = |x: usize, y: usize| {
            ((1000..1051).contains(&x) && (10..41).contains(&y))
                || ((1040..1070).contains(&x) && (30..50).contains(&y))
        };
        let other = (0..).zip(picture.argb()).map(|(i, pixel)| {
            let flips = is_hidden(i % 1300, i / 1300);
            if flips { pixel ^ 0x00ff_ffff } else { *pixel }
        });
        let other = Picture::new(picture.size(), other.collect()).unwrap();
        // Across the border of two pieces, off the pixel grid, with a see-through box on top.
        let marked = |picture: &Picture| {
            let mut document = Document::new(picture.clone());
            for rect in [
                PicRect::new(1000.4, 10.6, 1050.2, 40.1),
                PicRect::new(1040.0, 30.0, 1070.0, 50.0),
            ] {
                document = with(&document, Shape::Cover { rect });
            }
            let rect = PicRect::new(900.0, 13.0, 1200.0, 37.0);
            let colour = Swatch::White;
            with(&document, Shape::Highlighter { rect, colour })
        };
        let documents = [&picture, &other].map(marked);
        for crop in [None, Some(PxRect::new(990, 5, 200, 50))] {
            for background in [None, Some(Swatch::Orange)] {
                let [one, two] = documents.each_ref().map(|document| {
                    let document = document
                        .with_crop(crop)
                        .and_then(|d| d.with_background(background))
                        .unwrap();
                    finished(&studio, &document).unwrap()
                });
                assert!(one.argb() == two.argb(), "{crop:?}, {background:?}");
            }
        }
    }

    #[test]
    fn marks_change_only_the_pixels_around_them() {
        let studio = Studio::new().unwrap();
        let picture = noise(300, 200);
        let document = with(
            &Document::new(picture.clone()),
            Shape::Figure {
                rect: PicRect::new(100.0, 50.0, 200.0, 150.0),
                colour: Swatch::Blue,
                line: Line::default(),
                figure: Figure::Box,
                is_filled: false,
            },
        );
        let out = finished(&studio, &document).unwrap();
        for p in [(0, 0), (90, 50), (150, 100), (299, 199), (150, 160)] {
            let at = PxPoint::new(p.0, p.1);
            assert_eq!(out.pixel(at), picture.pixel(at), "{p:?}");
        }
        assert_eq!(out.pixel(PxPoint::new(150, 50)), Some(Swatch::Blue.argb()));
        assert!(out.argb().iter().all(|p| p >> 24 == 0xff));
    }

    #[test]
    fn pieces_meet_without_a_seam() {
        let studio = Studio::new().unwrap();
        let size = PxSize::new(2100, 1060);
        let grey = Picture::new(size, vec![0xFF80_8080; 2100 * 1060]).unwrap();
        let document = with(
            &Document::new(grey),
            Shape::Highlighter {
                rect: PicRect::new(900.0, 1012.0, 1200.0, 1036.0),
                colour: Swatch::Yellow,
            },
        );
        let out = finished(&studio, &document).unwrap();
        let middle = out.pixel(PxPoint::new(1000, 1024));
        assert_ne!(middle, Some(0xFF80_8080));
        for (x, y) in [(1023, 1023), (1024, 1023), (1023, 1024), (1024, 1024)] {
            assert_eq!(out.pixel(PxPoint::new(x, y)), middle, "{x}, {y}");
        }
    }

    #[test]
    fn a_backdrop_goes_round_the_part_that_is_kept() {
        let studio = Studio::new().unwrap();
        let document = Document::new(noise(300, 200))
            .at_density(1.5)
            .with_crop(Some(PxRect::new(100, 50, 100, 80)))
            .and_then(|d| d.with_background(Some(Swatch::Green)))
            .unwrap();
        let out = finished(&studio, &document).unwrap();
        assert_eq!(out.size(), PxSize::new(100 + 108, 80 + 108));
        let green = Some(Swatch::Green.argb());
        assert_eq!(out.pixel(PxPoint::new(5, 5)), green);
        // The round corner of the picture.
        assert_eq!(out.pixel(PxPoint::new(54, 54)), green);
        let middle = out.pixel(PxPoint::new(54 + 50, 54 + 40));
        assert_eq!(middle, document.picture().pixel(PxPoint::new(150, 90)));
    }

    #[test]
    fn long_text_moves_and_wraps_until_all_of_it_is_seen() {
        let studio = Studio::new().unwrap();
        let document = Document::new(noise(400, 300));
        let letters = Lettering::default();
        let seat = |at, words| seat(&studio, &document, at, words, &letters);
        assert_eq!(
            seat(pt(20.0, 100.0), "สั้น"),
            (pt(20.0, 100.0), "สั้น".to_owned())
        );
        // Too close to the right and the bottom.
        let (at, words) = seat(pt(390.0, 299.0), "กดปุ่มนี้");
        assert!(at.x < 350.0 && at.y < 295.0);
        let style = style_of(&letters, Face::OWN, 1.0);
        assert!(at.x + studio.measure(&words, style) <= 396.5);
        // Wider than the whole picture.
        let long = "กดปุ่มนี้แล้วรอจนกว่าหน้าจอจะเปลี่ยนเป็นสีเขียวทั้งหมดก่อนไปขั้นต่อไป";
        let (at, words) = seat(pt(200.0, 290.0), long);
        assert!(words.contains('\n'));
        assert_eq!(words.replace('\n', ""), long);
        assert!((4.0..40.0).contains(&at.x));
        let last = at.y + words.matches('\n').count() as f32 * letters.size.line_height();
        assert!(last < 292.0);
    }

    #[test]
    fn text_and_numbers_are_really_drawn() {
        let studio = Studio::new().unwrap();
        let size = PxSize::new(300, 200);
        let white = Picture::new(size, vec![0xFFFF_FFFF; 60_000]).unwrap();
        let mut document = Document::new(white);
        document = with(
            &document,
            Shape::Text {
                at: pt(20.0, 60.0),
                text: Text::new("กดปุ่มนี้\nแล้วรอ").unwrap(),
                colour: Swatch::Black,
                letters: Lettering::default(),
            },
        );
        document = with(
            &document,
            Shape::Step {
                at: pt(250.0, 100.0),
                colour: Swatch::Orange,
                badge: Badge::Disc,
                aim: DOWN,
            },
        );
        let out = finished(&studio, &document).unwrap();
        let ink = |r: PxRect, is: fn(u32) -> bool| {
            (r.y..r.bottom())
                .flat_map(|y| (r.x..r.right()).map(move |x| PxPoint::new(x, y)))
                .filter(|p| out.pixel(*p).is_some_and(is))
                .count()
        };
        let dark = |p: u32| p & 0xff < 0x60;
        // Both lines, each standing on its own baseline.
        assert!(ink(PxRect::new(20, 36, 120, 24), dark) > 100);
        assert!(ink(PxRect::new(20, 72, 120, 24), dark) > 100);
        // A white digit in the middle of an orange disc.
        let white = |p: u32| p == 0xFFFF_FFFF;
        let digit = PxRect::new(240, 90, 20, 20);
        assert!(ink(digit, white) > 20);
        let up = ink(PxRect::new(240, 83, 20, 17), white);
        let down = ink(PxRect::new(240, 100, 20, 17), white);
        assert!(up > 0 && down > 0);
    }

    #[test]
    fn gaps_go_evenly_around_a_figure_and_leave_the_picture_to_see() {
        let studio = Studio::new().unwrap();
        let blank = Picture::new(PxSize::new(200, 200), vec![0xFFFF_FFFF; 40_000]).unwrap();
        for style in [LineStyle::Dashed, LineStyle::Dotted] {
            let document = with(
                &Document::new(blank.clone()),
                Shape::Figure {
                    rect: PicRect::new(40.0, 40.0, 161.0, 157.0),
                    colour: Swatch::Black,
                    line: Line {
                        width: LineWidth::default(),
                        style,
                    },
                    figure: Figure::Ellipse,
                    is_filled: false,
                },
            );
            let out = finished(&studio, &document).unwrap();
            // Along the line, how long every stretch of the same kind is.
            let centre = (100.5, 98.5);
            let is_ink: Vec<bool> = (0..3600u16)
                .map(|i| f32::from(i).to_radians() / 10.0)
                .map(|a| (centre.0 + 60.5 * a.cos(), centre.1 + 58.5 * a.sin()))
                .map(|(x, y)| out.pixel(PxPoint::new(x as i32, y as i32)))
                .map(|pixel| pixel.is_some_and(|p| p & 0xff < 0x90))
                .collect();
            let first = (1..3600).find(|i| is_ink[*i] != is_ink[i - 1]).unwrap();
            let around: Vec<bool> = is_ink[first..]
                .iter()
                .chain(&is_ink[..first])
                .copied()
                .collect();
            let runs: Vec<(bool, usize)> = around
                .chunk_by(|a, b| a == b)
                .map(|r| (r[0], r.len()))
                .collect();
            assert!(runs.len() > 30, "{style:?}: {runs:?}");
            for kind in [true, false] {
                let lengths = || runs.iter().filter(|r| r.0 == kind).map(|r| r.1);
                let (least, most) = (lengths().min().unwrap(), lengths().max().unwrap());
                assert!(most - least < 30, "{style:?} {kind}: {least} to {most}");
            }
        }
    }

    #[test]
    fn lines_of_every_kind_stay_inside_the_bounds_that_are_repainted_for_them() {
        let studio = Studio::new().unwrap();
        let size = PxSize::new(200, 200);
        let colour = Swatch::Blue;
        let lines = || {
            let widths = [1.0, 4.0, 15.0].map(LineWidth::nearest).into_iter();
            widths.flat_map(|width| LineStyle::ALL.map(|style| Line { width, style }))
        };
        let figures = Figure::ALL.into_iter().flat_map(|figure| {
            let boxes = [(false, 60.0), (true, 60.0), (false, 110.0)];
            boxes.into_iter().flat_map(move |(is_filled, bottom)| {
                lines().map(move |line| Shape::Figure {
                    rect: PicRect::new(40.0, 50.0, 160.0, bottom),
                    colour,
                    line,
                    figure,
                    is_filled,
                })
            })
        });
        let icons = Icon::all().flat_map(|icon| {
            // They have only this style.
            let lines = lines().filter(|line| line.style == LineStyle::Solid);
            lines.map(move |line| Shape::Icon {
                rect: PicRect::new(50.0, 50.0, 150.0, 150.0),
                colour,
                line,
                icon,
            })
        });
        let (from, to) = (pt(60.0, 140.0), pt(150.0, 80.0));
        let ends = Head::ALL.into_iter().flat_map(|head| {
            let bends = Bend::ALL.into_iter();
            bends.map(move |bend| (head, bend))
        });
        let arrows = ends.flat_map(|(head, bend)| {
            lines().map(move |line| Shape::Arrow {
                from,
                to,
                course: bend.course(from, to, PicRect::of_size(size)),
                colour,
                line,
                head,
            })
        });
        for shape in figures.chain(icons).chain(arrows) {
            let bounds = shape.outer_bounds(2.0).pixels();
            let blank = Picture::new(size, vec![0xFFFF_FFFF; 40_000]).unwrap();
            let document = with(&Document::new(blank).at_density(2.0), shape.clone());
            let mut canvas = Dib::new(size).unwrap();
            studio
                .paint(&mut canvas, Scale::ONE, PxPoint::default(), |p| {
                    draw_marks(p, &document, None);
                })
                .unwrap();
            let mut drawn = 0;
            for (pixel, i) in canvas.argb().iter().zip(0..) {
                let at = PxPoint::new(i % size.w, i / size.w);
                assert!(*pixel == 0 || bounds.contains(at), "{shape:?} at {at:?}");
                drawn += u32::from(*pixel != 0);
            }
            assert!(drawn > 100, "{shape:?} cannot be seen");
        }
    }

    #[test]
    fn placed_pictures_are_sharp_and_stay_inside_the_bounds_that_are_repainted_for_them() {
        let studio = Studio::new().unwrap();
        let size = PxSize::new(1200, 60);
        let blank = Picture::new(size, vec![0xFFFF_FFFF; 72_000]).unwrap();
        let picture = noise(40, 30);
        // Across the border of two pieces, on whole pixels and between them.
        for (left, top) in [(1000.0, 10.0), (1003.4, 12.6), (1000.5, 10.5)] {
            let rect = PicRect::new(left, top, left + 40.0, top + 30.0);
            let picture = picture.clone();
            let shape = Shape::Picture { rect, picture };
            let bounds = shape.outer_bounds(1.0).pixels();
            let document = with(&Document::new(blank.clone()), shape);
            let out = finished(&studio, &document).unwrap();
            let Shape::Picture { picture, .. } = &document.marks().last().unwrap().shape else {
                unreachable!()
            };
            let whole = |v: f32| (v + 0.5).floor() as i32;
            let start = PxPoint::new(whole(left), whole(top));
            let place = PxRect::new(start.x, start.y, 40, 30);
            for y in 0..size.h {
                for x in 0..size.w {
                    let at = PxPoint::new(x, y);
                    let pixel = out.pixel(at).unwrap();
                    if place.contains(at) {
                        let inside = PxPoint::new(x - place.x, y - place.y);
                        assert_eq!(Some(pixel), picture.pixel(inside), "{at:?} {rect:?}");
                    } else {
                        assert_eq!(pixel, 0xFFFF_FFFF, "{at:?} {rect:?}");
                    }
                    assert!(pixel == 0xFFFF_FFFF || bounds.contains(at), "{at:?}");
                }
            }
        }
    }

    #[test]
    fn what_is_see_through_in_a_placed_picture_lets_the_rest_show() {
        let studio = Studio::new().unwrap();
        let blue = Picture::new(PxSize::new(20, 20), vec![0xFF00_00FF; 400]).unwrap();
        let half_red = Picture::new(PxSize::new(10, 10), vec![0x80FF_0000; 100]).unwrap();
        let shape = Shape::Picture {
            rect: PicRect::new(5.0, 5.0, 15.0, 15.0),
            picture: half_red.weakened().unwrap(),
        };
        let out = finished(&studio, &with(&Document::new(blue), shape)).unwrap();
        let [b, g, r, a] = out.pixel(PxPoint::new(9, 9)).unwrap().to_le_bytes();
        assert!(r.abs_diff(128) < 3 && b.abs_diff(127) < 3, "{r} {b}");
        assert_eq!((g, a), (0, 255));
    }

    #[test]
    fn badges_stay_inside_the_bounds_that_are_repainted_for_them_and_reach_their_tips() {
        let studio = Studio::new().unwrap();
        let density = 2.0;
        let size = PxSize::new(300, 300);
        let at = pt(150.0, 150.0);
        for (badge, turn) in Badge::ALL
            .into_iter()
            .flat_map(|b| (0..8u8).map(move |t| (b, t)))
        {
            let aim = DOWN + f32::from(turn) * 0.7;
            let shape = Shape::Step {
                at,
                colour: Swatch::Blue,
                badge,
                aim,
            };
            let bounds = shape.outer_bounds(density).pixels();
            let blank = Picture::new(size, vec![0xFFFF_FFFF; 90_000]).unwrap();
            let document = Document::new(blank).at_density(density);
            let document = with(&document, shape);
            let mut canvas = Dib::new(size).unwrap();
            studio
                .paint(&mut canvas, Scale::ONE, PxPoint::default(), |p| {
                    draw_marks(p, &document, None);
                })
                .unwrap();
            let drawn = |x: i32, y: i32| {
                let pixel = canvas.argb().get((y * size.w + x) as usize);
                pixel.is_some_and(|p| *p != 0)
            };
            for (x, y) in (0..size.h).flat_map(|y| (0..size.w).map(move |x| (x, y))) {
                let is_inside = bounds.contains(PxPoint::new(x, y));
                assert!(is_inside || !drawn(x, y), "{badge:?} {aim} at {x}, {y}");
            }
            // A little before the very tip, which is thinner than a pixel.
            if badge.points() {
                let (x, y) = (at.x + 54.0 * aim.cos(), at.y + 54.0 * aim.sin());
                assert!(drawn(x as i32, y as i32), "{badge:?} {aim} has no tip");
            }
        }
    }

    fn note(at: PicPoint, words: &str) -> Shape {
        Shape::Text {
            at,
            text: Text::new(words).unwrap(),
            colour: Swatch::Black,
            letters: Lettering::default(),
        }
    }

    const HARD_WORDS: [&str; 9] = [
        "กี่ปู่ ฎีกา ๛ ฒ",
        "ก\u{0E49}\u{0E49}\u{0E49}\u{0E49}\u{0E49}\u{0E49}น",
        "WWWW@@@@",
        "ฟ้า\nญี่ปุ่น",
        "ЩЮЖ ΩΨ",
        "\u{0301}Å ‱ ™",
        "👨\u{200D}👩\u{200D}👧🇹🇭👍🏽",
        "日本語 한국어",
        "ﷺ",
    ];

    #[test]
    fn letters_stay_inside_the_bounds_that_are_repainted_for_them() {
        let studio = Studio::new().unwrap();
        let density = 2.0;
        let size = PxSize::new(1200, 700);
        let usual = TextSize::default();
        let [smallest, .., large, _, _] = TextSize::ALL;
        let looks = [
            (None, usual),
            (FontName::new("Arial"), usual),
            (FontName::new("Leelawadee UI"), usual),
            (None, smallest),
            (None, large),
        ]
        .map(|(font, size)| Lettering { font, size });
        let cases = HARD_WORDS.map(|words| looks.clone().map(|letters| (words, letters)));
        for (words, letters) in cases.into_iter().flatten() {
            let at = pt(200.0, 350.0);
            let style = style_of(&letters, studio.face(letters.font.as_ref()), density);
            let line_height = letters.size.line_height();
            let mut shape = note(at, words);
            if let Shape::Text { letters: slot, .. } = &mut shape {
                *slot = letters;
            }
            let bounds = shape.outer_bounds(density).pixels();
            let mut canvas = Dib::new(size).unwrap();
            studio
                .paint(&mut canvas, Scale::ONE, PxPoint::default(), |p| {
                    for (line, row) in words.split('\n').zip(0u16..) {
                        let down = f32::from(row) * line_height * density;
                        let at = dip(at.offset(0.0, down));
                        p.words(line, at, style, Align::Left, SHADOW);
                    }
                })
                .unwrap();
            let inked = (0..).zip(canvas.argb()).filter(|(_, pixel)| **pixel != 0);
            let mut inked = inked.map(|(i, _)| PxPoint::new(i % size.w, i / size.w));
            let first = inked.next();
            assert!(first.is_some_and(|p| bounds.contains(p)), "{words}");
            assert!(inked.all(|p| bounds.contains(p)), "{words}");
        }
    }

    #[test]
    fn words_look_the_same_where_two_pieces_of_the_finished_picture_meet() {
        let studio = Studio::new().unwrap();
        let size = PxSize::new(1600, 300);
        let white = vec![0xFFFF_FFFF; size.area().unwrap()];
        let blank = Document::new(Picture::new(size, white).unwrap());
        let written = |x: i32, words: &str| {
            let at = pt(x as f32, 150.0);
            let document = blank.with_mark(note(at, words)).unwrap().0;
            finished(&studio, &document).unwrap()
        };
        for words in HARD_WORDS {
            let whole = written(300, words);
            // The seam goes through a letter, or comes right after the bounds would end if they were
            // too tight.
            for x in [PIECE - 4, PIECE - 37, PIECE - 90] {
                let cut = written(x, words);
                for y in 0..size.h {
                    let row = |picture: &Picture, from: i32| {
                        let from = from as usize - 40;
                        picture.row(y)[from..from + 440].to_vec()
                    };
                    assert_eq!(row(&whole, 300), row(&cut, x), "{words} at {x}, row {y}");
                }
            }
        }
    }
}

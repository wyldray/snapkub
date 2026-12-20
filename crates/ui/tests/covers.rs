//! What lies under a cover never leaves the editor, whatever else people did to the picture. If two
//! pictures that share no pixel give the same result under the covers, nothing of them is left there.
#![allow(clippy::unwrap_used)]

use domain::{
    document::{
        Badge, Bend, Document, Figure, Handle, Head, Icon, Lettering, Line, LineStyle, LineWidth,
        MarkId, PicPoint, PicRect, Shape, Stroke, Swatch, Text,
    },
    geometry::{PxPoint, PxRect, PxSize},
    picture::Picture,
};
use ui::{painter::Studio, sheet};

/// Wider than one piece of the export.
const SIZE: PxSize = PxSize::new(1100, 90);

/// Gives the same numbers every time, so that a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + self.below(100_003) as f32 / 100_003.0 * (high - low)
    }

    /// On the picture or a little beside it, and hardly ever on a whole pixel.
    fn spot(&mut self) -> PicPoint {
        PicPoint::new(self.between(-30.0, 1130.0), self.between(-30.0, 120.0))
    }

    fn colour(&mut self) -> Swatch {
        Swatch::ALL[self.below(6) as usize]
    }

    /// Half of them are covers, long and flat like a line of text.
    fn shape(&mut self, placed: &Picture) -> Option<Shape> {
        let (from, to, colour) = (self.spot(), self.spot(), self.colour());
        let stroke = || Stroke::new(&[from, to]);
        let line = Line {
            width: LineWidth::nearest(self.between(1.0, 12.0)),
            style: LineStyle::ALL[self.below(8) as usize],
        };
        Some(match self.below(13) {
            0 => Shape::Pen {
                stroke: stroke()?,
                colour,
                line,
            },
            1 => Shape::Highlighter {
                rect: PicRect::between(from, to),
                colour,
            },
            2 => Shape::Text {
                at: from,
                text: Text::new("ลับ secret 😀")?,
                colour,
                letters: Lettering::default(),
            },
            3 => Shape::Step {
                at: from,
                colour,
                badge: Badge::ALL[self.below(8) as usize],
                aim: to.x,
            },
            4 => Shape::Figure {
                rect: PicRect::between(from, to),
                colour,
                line,
                figure: Figure::ALL[self.below(8) as usize],
                is_filled: self.below(2) == 0,
            },
            5 => Shape::Icon {
                rect: PicRect::between(from, from.offset(40.0, 40.0)),
                colour,
                line,
                icon: Icon::Info,
            },
            6 => Shape::Picture {
                rect: PicRect::between(from, from.offset(to.x / 4.0 + 8.0, to.y / 4.0 + 8.0)),
                picture: placed.clone(),
            },
            7 => Shape::Arrow {
                from,
                to,
                course: Bend::ALL[self.below(4) as usize].course(from, to, PicRect::of_size(SIZE)),
                colour,
                line,
                head: Head::ALL[self.below(8) as usize],
            },
            _ => {
                let (w, h) = (self.between(-90.0, 90.0), self.between(-20.0, 20.0));
                let rect = PicRect::between(from, from.offset(w, h));
                Shape::Cover { rect }
            }
        })
    }

    /// Marks above and below covers, covers that were moved and pulled, and all of it cropped or on a
    /// backdrop.
    fn document(&mut self, picture: &Picture, placed: &Picture) -> Document {
        let density = [1.0, 1.25, 1.5, 2.0, 3.0][self.below(5) as usize];
        let mut document = Document::new(picture.clone()).at_density(density);
        for _ in 0..self.below(9) + 1 {
            let Some((next, id)) = self.shape(placed).and_then(|s| document.with_mark(s).ok())
            else {
                continue;
            };
            document = next;
            let to = self.spot();
            let changed = match self.below(3) {
                0 => document.with_moved(id, to.x / 20.0, to.y / 5.0),
                1 => document.with_reshaped(id, Handle::BottomRight, to, false),
                _ => continue,
            };
            document = changed.unwrap_or(document);
        }
        if self.below(2) == 0 {
            let (x, y) = (self.below(800) as i32, self.below(50) as i32);
            let (w, h) = (self.below(280) as i32, self.below(60) as i32);
            let crop = PxRect::new(x, y, w + 20, h + 16);
            document = document.with_crop(Some(crop)).unwrap_or(document);
        }
        let backdrop = (self.below(2) == 0).then(|| self.colour());
        document.with_background(backdrop).unwrap()
    }
}

/// The same work on another picture.
fn repeated(document: &Document, picture: &Picture) -> Document {
    let start = Document::new(picture.clone()).at_density(document.density());
    let marks = document.marks().iter();
    let drawn = marks.fold(start, |d, m| d.with_mark(m.shape.clone()).unwrap().0);
    let cropped = drawn.with_crop(Some(document.crop())).unwrap();
    cropped.with_background(document.background()).unwrap()
}

fn covers(document: &Document) -> Vec<(MarkId, PicRect)> {
    let marks = document.marks().iter();
    let covers = marks.filter(|m| matches!(m.shape, Shape::Cover { .. }));
    covers.map(|m| (m.id, m.shape.extent())).collect()
}

#[test]
fn no_document_lets_a_covered_pixel_out() {
    let studio = Studio::new().unwrap();
    let colours = (0..SIZE.area().unwrap() as u32).map(|i| i.wrapping_mul(2_654_435_761) >> 8);
    let colours: Vec<u32> = colours.map(|c| 0xFF00_0000 | c).collect();
    let opposite = colours.iter().map(|c| c ^ 0x00FF_FFFF).collect();
    let picture = Picture::new(SIZE, colours).unwrap();
    let opposite = Picture::new(SIZE, opposite).unwrap();
    // Half of what is put on them can be seen through.
    let shade = |i: i32| if i % 2 == 0 { 0xFF40_8020 } else { 0x8040_2010 };
    let placed = Picture::new(PxSize::new(40, 30), (0..1200).map(shade).collect()).unwrap();
    let mut dice = Dice(0x1234_5678_9ABC_DEF1);
    let (mut hidden, mut seen) = (0, 0);
    for round in 0..150 {
        let document = dice.document(&picture, &placed);
        let out = sheet::finished(&studio, &document).unwrap();
        let other = sheet::finished(&studio, &repeated(&document, &opposite)).unwrap();
        let (crop, pad, covers) = (document.crop(), document.padding(), covers(&document));
        for y in crop.y..crop.bottom() {
            for x in crop.x..crop.right() {
                let at = PxPoint::new(x - crop.x + pad, y - crop.y + pad);
                let is_same = out.pixel(at).unwrap() == other.pixel(at).unwrap();
                let (left, top) = (x as f32, y as f32);
                // A cover that only touches a pixel hides all of it.
                let over = covers.iter().find(|(_, r)| {
                    r.left < left + 1.0 && r.right > left && r.top < top + 1.0 && r.bottom > top
                });
                match over {
                    Some((id, r)) => {
                        assert!(is_same, "round {round}: {x}, {y} under {id:?} {r:?}");
                        hidden += 1;
                    }
                    None if !is_same => seen += 1,
                    None => {}
                }
            }
        }
    }
    // Enough was covered, and the two pictures really differ where nothing is.
    assert!(hidden > 50_000 && seen > 1_000_000, "{hidden}, {seen}");
}

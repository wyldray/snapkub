//! The offer for a whole set of pictures on the clipboard. It is made from a snapshot of the set,
//! so changing the set afterwards changes nothing about what is pasted. Nothing is read, drawn or
//! built until a program asks for a format, and nothing that was built is kept.
//!
//! A set of several pictures is offered as rich text, HTML and files, each holding every picture
//! apart and in order, and as one joined picture for programs that take only one. With the joined
//! switch on, only the joined picture is offered. One picture alone is offered as itself.
//!
//! When the joined picture would be too large, the pictures in it are made smaller together. The
//! formats that hold them apart always keep them at full size.
//!
//! A picture that cannot be read is left out and the rest still paste. Which steps were left out
//! can be asked afterwards, so the app can tell people.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use domain::{
    geometry::PxSize,
    picture::Picture,
    picture_set::{PictureItem, PictureSet},
    scaling::scaled,
    stack::{self, Canvas, Layout, Metrics, Place, StackError},
};

use crate::{
    collect::{self, MAX_SET_BYTES, Piece, read_png},
    paste::{Page, Paste, PasteError, PasteItem},
    ports::{
        Badge, Format, Offered, PictureCodec, PortError, Rendered, SetStore, WriteInto,
        bitmap_weight,
    },
};

/// The room for text on an ordinary page, less a line for the heading. Larger pictures are shrunk
/// to fit, because a word processor cuts off what does not. Smaller ones keep their own size.
const PAGE: Page = Page {
    width: 9_000,
    height: 12_500,
};

/// The joined picture takes four times as many bytes as it has pixels while it is drawn, and as
/// many again when it is handed over. Six steps of a 4K screen still keep their full size.
const MOST_JOINED: usize = 50_000_000;

const ALONE: &[Format] = &[Format::Png, Format::Bitmap];
const JOINED_ONLY: &[Format] = ALONE;
const APART_AND_JOINED: &[Format] = &[
    Format::Rich,
    Format::Html,
    Format::Files,
    Format::Png,
    Format::Bitmap,
];

/// Either `Paste::rtf` or `Paste::html`.
type Plan = fn(&[PasteItem], &dyn Fn(usize) -> String, Page) -> Result<Paste, PasteError>;

/// Step numbers, counted from one.
type Steps = RefCell<BTreeSet<usize>>;

pub struct SetOffer {
    set: PictureSet,
    store: Rc<dyn SetStore>,
    codec: Rc<dyn PictureCodec>,
    badge: Rc<dyn Badge>,
    /// How many pixels make an inch. It sets how large pictures appear and how big the design is.
    dpi: u32,
    /// The words before a picture, made from its step number.
    heading: Box<dyn Fn(usize) -> String>,
    formats: &'static [Format],
    /// The joined picture never has more pixels than this.
    most_pixels: usize,
    /// The steps that could not be pasted in some format so far. What is written later, when the
    /// offer has answered already, still adds to it.
    left_out: Rc<Steps>,
}

impl SetOffer {
    /// `set` is the snapshot to offer. `heading` makes the line before a picture from its step
    /// number, and is only used while steps are shown.
    pub fn new(
        set: PictureSet,
        store: Rc<dyn SetStore>,
        codec: Rc<dyn PictureCodec>,
        badge: Rc<dyn Badge>,
        dpi: u32,
        heading: impl Fn(usize) -> String + 'static,
    ) -> Rc<Self> {
        let formats: &'static [Format] = match (set.len(), set.is_joined()) {
            (0, _) => &[],
            (1, _) => ALONE,
            (_, true) => JOINED_ONLY,
            (_, false) => APART_AND_JOINED,
        };
        Rc::new(Self {
            set,
            store,
            codec,
            badge,
            dpi,
            heading: Box::new(heading),
            formats,
            most_pixels: MOST_JOINED,
            left_out: Rc::default(),
        })
    }

    /// The steps that were missing when a program asked for some format, in order. It grows as
    /// programs ask, so look again after a paste.
    pub fn left_out(&self) -> Vec<usize> {
        self.left_out.borrow().iter().copied().collect()
    }

    /// The picture, when the set has just one.
    fn alone(&self) -> Option<PictureItem> {
        match self.set.items() {
            [only] => Some(*only),
            _ => None,
        }
    }

    /// The pictures apart from each other, in one text. Only the sizes of the files are looked at
    /// here. The pictures are read while the text is written.
    fn apart(&self, plan: Plan) -> Result<Rendered, PortError> {
        let gathered = collect::gather(&self.set, &*self.store);
        self.note_left_out(gathered.skipped.iter().copied());
        let paste = plan(&gathered.paste_items(self.dpi), &*self.heading, PAGE)?;
        Ok(Rendered::InPlace(Box::new(Apart {
            paste,
            pieces: gathered.pieces,
            store: self.store.clone(),
            left_out: self.left_out.clone(),
        })))
    }

    fn files(&self) -> Result<Rendered, PortError> {
        let wanted: Vec<_> = self
            .set
            .items()
            .iter()
            .enumerate()
            .map(|(at, item)| (at + 1, item.id))
            .collect();
        let made = self.store.export(&wanted)?;
        // One answer for each picture, or the store is not to be trusted.
        if made.len() != wanted.len() {
            return Err(PortError::BadPicture);
        }
        let mut files = Vec::with_capacity(made.len());
        for ((number, _), file) in wanted.iter().zip(made) {
            match file {
                Some(file) => files.push(file),
                None => self.note_left_out([*number]),
            }
        }
        if files.is_empty() {
            return Err(PortError::BadPicture);
        }
        Ok(Rendered::Files(files))
    }

    fn png(&self) -> Result<Rendered, PortError> {
        if let Some(item) = self.alone() {
            // What is kept already is the PNG that is wanted.
            return self.alone_png(item).map(Rendered::Built);
        }
        let joined = self.joined()?;
        Ok(Rendered::Bytes(self.codec.encode(&joined)?))
    }

    fn bitmap(&self) -> Result<Rendered, PortError> {
        if let Some(item) = self.alone() {
            return self.alone_picture(item).map(Rendered::Picture);
        }
        self.joined().map(Rendered::Picture)
    }

    fn alone_png(&self, item: PictureItem) -> Result<Vec<u8>, PortError> {
        read_png(&*self.store, item.id, MAX_SET_BYTES).ok_or_else(|| {
            self.note_left_out([1]);
            PortError::BadPicture
        })
    }

    fn alone_picture(&self, item: PictureItem) -> Result<Picture, PortError> {
        self.read_picture(item).ok_or_else(|| {
            self.note_left_out([1]);
            PortError::BadPicture
        })
    }

    /// Every readable picture below each other. Pictures are read one at a time. When one turns
    /// out to be unreadable it is left out and the joining starts over without it, which
    /// beats leaving a hole or holding every picture in memory to check them first.
    fn joined(&self) -> Result<Picture, PortError> {
        let mut skipped = BTreeSet::new();
        let result = self.join_without(&mut skipped);
        if result.is_err() {
            // Nothing is pasted, and people should hear that. It takes a computer that is out of
            // memory, or a set without a single readable picture.
            skipped.extend(1..=self.set.len());
        }
        self.note_left_out(skipped);
        result
    }

    fn join_without(&self, skipped: &mut BTreeSet<usize>) -> Result<Picture, PortError> {
        loop {
            let steps: Vec<(usize, PictureItem)> = self
                .set
                .items()
                .iter()
                .enumerate()
                .map(|(at, item)| (at + 1, *item))
                .filter(|(number, _)| !skipped.contains(number))
                .collect();
            if steps.is_empty() {
                return Err(PortError::BadPicture);
            }
            // Each round leaves out one more picture, so this ends.
            match self.draw(&steps)? {
                Drawn::Done(picture) => return Ok(picture),
                Drawn::Unreadable(number) => {
                    skipped.insert(number);
                }
            }
        }
    }

    /// Plans from the sizes the set knows, so the memory for the whole result is reserved before
    /// any picture is read.
    fn draw(&self, steps: &[(usize, PictureItem)]) -> Result<Drawn, PortError> {
        let metrics = Metrics::new(self.dpi, self.set.steps_on())?;
        let layout = self.layout(steps.iter().map(|(_, item)| item), metrics)?;
        let mut canvas = layout.canvas()?;
        for ((number, item), place) in steps.iter().zip(layout.places()) {
            let Some(picture) = self.read_at_size(*item, place.picture.size()) else {
                return Ok(Drawn::Unreadable(*number));
            };
            // Gone again before the next one is read.
            canvas.put(place, &picture)?;
        }
        // Badges come last, so starting over after an unreadable picture does not draw them twice.
        if let Some(side) = metrics.badge_side() {
            for ((number, _), place) in steps.iter().zip(layout.places()) {
                self.put_badge(&mut canvas, place, *number, side);
            }
        }
        Ok(Drawn::Done(canvas.finish()?))
    }

    fn layout<'a>(
        &self,
        items: impl Iterator<Item = &'a PictureItem>,
        metrics: Metrics,
    ) -> Result<Layout, StackError> {
        let sizes: Vec<PxSize> = items.map(|item| item.size).collect();
        stack::plan_to_fit(&sizes, metrics, self.most_pixels)
    }

    /// The size of the joined picture if every picture can be read, or of the only picture.
    fn whole_size(&self) -> Result<PxSize, StackError> {
        if let Some(item) = self.alone() {
            return Ok(item.size);
        }
        let metrics = Metrics::new(self.dpi, self.set.steps_on())?;
        Ok(self.layout(self.set.items().iter(), metrics)?.size())
    }

    /// How many bytes the PNGs of all pictures have together.
    fn pngs_weight(&self) -> usize {
        let lengths = self.set.items().iter().map(|i| self.store.png_len(i.id));
        lengths.flatten().fold(0, usize::saturating_add)
    }

    /// A step without its badge is better than no paste, so a badge that cannot be drawn, or
    /// comes back in the wrong size, is left out.
    fn put_badge(&self, canvas: &mut Canvas, place: &Place, number: usize, side: i32) {
        if let Ok(badge) = self.badge.badge(number, side) {
            let _ = canvas.put_badge(place, &badge);
        }
    }

    /// The picture of an item at the size it has in the joined picture. The original is gone again
    /// when this returns.
    fn read_at_size(&self, item: PictureItem, size: PxSize) -> Option<Picture> {
        scaled(&self.read_picture(item)?, size).ok()
    }

    /// The picture of an item, if its file can be read and holds a picture of the size the set
    /// has on record.
    fn read_picture(&self, item: PictureItem) -> Option<Picture> {
        let png = read_png(&*self.store, item.id, MAX_SET_BYTES)?;
        let picture = self.codec.decode(&png).ok()?;
        (picture.size() == item.size).then_some(picture)
    }

    fn note_left_out(&self, steps: impl IntoIterator<Item = usize>) {
        self.left_out.borrow_mut().extend(steps);
    }
}

/// Rich text or a web page that is planned and waits for a place to be written to.
struct Apart {
    paste: Paste,
    /// One for each item of the paste.
    pieces: Vec<Piece>,
    store: Rc<dyn SetStore>,
    left_out: Rc<Steps>,
}

impl WriteInto for Apart {
    fn room(&self) -> usize {
        self.paste.room()
    }

    fn write_into(&self, out: &mut [u8]) -> Result<usize, PortError> {
        let mut png_of = |at: usize| {
            let piece = self.pieces.get(at)?;
            let png = piece.read(&*self.store);
            if png.is_none() {
                self.left_out.borrow_mut().insert(piece.number);
            }
            png
        };
        Ok(self.paste.write(out, &mut png_of)?)
    }
}

enum Drawn {
    Done(Picture),
    /// The step of the picture that could not be read.
    Unreadable(usize),
}

impl Offered for SetOffer {
    fn formats(&self) -> &[Format] {
        self.formats
    }

    fn render(&self, format: Format) -> Result<Rendered, PortError> {
        if !self.formats.contains(&format) {
            return Err(PortError::NotOffered);
        }
        match format {
            Format::Rich => self.apart(Paste::rtf),
            Format::Html => self.apart(Paste::html),
            Format::Files => self.files(),
            Format::Png => self.png(),
            Format::Bitmap => self.bitmap(),
        }
    }

    fn weight(&self, format: Format) -> usize {
        match format {
            // Two digits for each byte.
            Format::Rich => self.pngs_weight().saturating_mul(2),
            // Four digits for three bytes.
            Format::Html => (self.pngs_weight() / 3).saturating_mul(4),
            Format::Files => 0,
            // Joining pictures changes little about how well they pack.
            Format::Png => self.pngs_weight(),
            Format::Bitmap => self.whole_size().map_or(0, bitmap_weight),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use domain::{
        geometry::PxPoint,
        picture_set::PictureId,
        stack::{GROUND, LINE},
    };

    use super::*;
    use crate::{
        collect::PNG_SIGNATURE,
        testing::{Memory, Plain, Stamps, badge_colour, plain_png},
    };

    const DPI: u32 = 96;
    const SIZE: PxSize = PxSize::new(2, 1);

    fn colour(n: usize) -> u32 {
        0xFF00_0000 | ((n as u32) << 16) | 0x55
    }

    /// Two pixels of a colour that tells the picture's number.
    fn picture(n: usize) -> Picture {
        Picture::new(SIZE, vec![colour(n), colour(n) + 1]).unwrap()
    }

    struct Rig {
        offer: Rc<SetOffer>,
        memory: Rc<Memory>,
        stamps: Rc<Stamps>,
        codec: Rc<Plain>,
        headings: Rc<RefCell<Vec<usize>>>,
        ids: Vec<PictureId>,
    }

    fn rig(count: usize, joined: bool, steps: bool) -> Rig {
        let memory = Rc::new(Memory::default());
        let mut set = PictureSet::new();
        set.set_joined(joined);
        set.set_steps(steps);
        let ids: Vec<_> = (1..=count)
            .map(|n| {
                let id = set.add(SIZE).unwrap();
                memory.keep(id, &plain_png(&picture(n))).unwrap();
                id
            })
            .collect();
        let (stamps, codec) = (Rc::new(Stamps::default()), Rc::new(Plain::default()));
        let headings = Rc::new(RefCell::new(Vec::new()));
        let asked = headings.clone();
        let offer = SetOffer::new(
            set,
            memory.clone(),
            codec.clone(),
            stamps.clone(),
            DPI,
            move |n| {
                asked.borrow_mut().push(n);
                format!("Step {n}")
            },
        );
        Rig {
            offer,
            memory,
            stamps,
            codec,
            headings,
            ids,
        }
    }

    fn bitmap(rig: &Rig) -> Picture {
        rig.offer
            .render(Format::Bitmap)
            .unwrap()
            .into_picture()
            .unwrap()
    }

    fn text(rig: &Rig, format: Format) -> String {
        let bytes = rig.offer.render(format).unwrap().into_bytes().unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn at(picture: &Picture, x: i32, y: i32) -> u32 {
        picture.pixel(PxPoint::new(x, y)).unwrap()
    }

    /// Where the design puts three of our pictures.
    fn places(count: usize, numbered: bool) -> (PxSize, Vec<Place>) {
        let layout = stack::plan(&vec![SIZE; count], Metrics::new(DPI, numbered).unwrap()).unwrap();
        (layout.size(), layout.places().to_vec())
    }

    #[test]
    fn nothing_is_read_drawn_or_built_until_a_program_asks() {
        let r = rig(3, false, true);
        assert_eq!(r.memory.reads.get(), 0);
        assert!(r.stamps.asked.borrow().is_empty());
        assert!(r.headings.borrow().is_empty());
        assert_eq!(r.codec.most.load(Ordering::SeqCst), 0);
        assert!(r.offer.left_out().is_empty());
    }

    #[test]
    fn the_formats_follow_the_set_best_first() {
        use Format::*;
        assert_eq!(rig(0, false, true).offer.formats(), []);
        assert_eq!(rig(1, false, true).offer.formats(), [Png, Bitmap]);
        assert_eq!(rig(1, true, true).offer.formats(), [Png, Bitmap]);
        assert_eq!(
            rig(3, false, true).offer.formats(),
            [Rich, Html, Files, Png, Bitmap]
        );
        assert_eq!(rig(3, true, true).offer.formats(), [Png, Bitmap]);
    }

    #[test]
    fn a_format_that_is_not_offered_is_refused() {
        let joined = rig(3, true, true);
        for format in [Format::Rich, Format::Html, Format::Files] {
            assert_eq!(
                joined.offer.render(format).unwrap_err(),
                PortError::NotOffered
            );
        }
        let empty = rig(0, false, true);
        assert_eq!(
            empty.offer.render(Format::Png).unwrap_err(),
            PortError::NotOffered
        );
        assert_eq!(joined.memory.reads.get(), 0);
    }

    #[test]
    fn one_picture_is_offered_as_itself_with_no_number_and_no_heading() {
        let r = rig(1, true, true);
        let png = r.offer.render(Format::Png).unwrap().into_bytes().unwrap();
        assert_eq!(png, plain_png(&picture(1)));
        assert_eq!(bitmap(&r).argb(), picture(1).argb());
        assert!(r.stamps.asked.borrow().is_empty());
        assert!(r.headings.borrow().is_empty());
    }

    #[test]
    fn one_unreadable_picture_alone_fails_its_formats_and_is_reported() {
        let r = rig(1, false, true);
        r.memory.files.borrow_mut().clear();
        assert!(r.offer.render(Format::Png).is_err());
        assert!(r.offer.render(Format::Bitmap).is_err());
        assert_eq!(r.offer.left_out(), [1]);
    }

    #[test]
    fn rich_text_and_html_hold_every_picture_in_order_with_a_heading_before_each() {
        let r = rig(3, false, true);
        for (format, picture_marker) in [(Format::Rich, "\\pict"), (Format::Html, "<img ")] {
            let page = text(&r, format);
            assert_eq!(page.matches(picture_marker).count(), 3, "{format:?}");
            let heading_at = |n: usize| page.find(&format!("Step {n}")).unwrap();
            assert!(heading_at(1) < heading_at(2) && heading_at(2) < heading_at(3));
        }
        let rich = text(&r, Format::Rich);
        let first = rich.find(&hex(&plain_png(&picture(1)))).unwrap();
        let second = rich.find(&hex(&plain_png(&picture(2)))).unwrap();
        let third = rich.find(&hex(&plain_png(&picture(3)))).unwrap();
        assert!(first < second && second < third);
        assert!(text(&r, Format::Html).starts_with("Version:0.9"));
    }

    #[test]
    fn with_steps_off_there_are_no_headings_and_no_badges() {
        let r = rig(3, false, false);
        assert!(!text(&r, Format::Rich).contains("Step"));
        assert!(!text(&r, Format::Html).contains("Step"));
        bitmap(&r);
        assert!(r.headings.borrow().is_empty());
        assert!(r.stamps.asked.borrow().is_empty());
    }

    #[test]
    fn files_come_in_paste_order_named_for_their_steps() {
        let r = rig(3, false, true);
        let files = r.offer.render(Format::Files).unwrap().into_files().unwrap();
        let names: Vec<_> = files.iter().map(|f| f.to_str().unwrap()).collect();
        assert_eq!(names, ["SnapKub 1.png", "SnapKub 2.png", "SnapKub 3.png"]);
    }

    #[test]
    fn the_joined_picture_has_every_picture_at_its_place_with_its_badge() {
        let r = rig(3, false, true);
        let joined = bitmap(&r);
        let (size, places) = places(3, true);
        assert_eq!(joined.size(), size);
        assert_eq!(at(&joined, 0, 0), GROUND);
        for (n, place) in places.iter().enumerate().map(|(i, p)| (i + 1, p)) {
            let (x, y) = (place.picture.x, place.picture.y);
            assert_eq!(
                (at(&joined, x, y), at(&joined, x + 1, y)),
                (colour(n), colour(n) + 1)
            );
            assert_eq!(at(&joined, place.frame.x, place.frame.y), LINE);
            let badge = place.badge.unwrap();
            assert_eq!(at(&joined, badge.x + 1, badge.y + 1), badge_colour(n));
            // The badge's see-through corner shows the white ground.
            assert_eq!(at(&joined, badge.x, badge.y), GROUND);
        }
        assert_eq!(*r.stamps.asked.borrow(), [(1, 34), (2, 34), (3, 34)]);
        // Both formats carry the same joined picture.
        let png = r.offer.render(Format::Png).unwrap().into_bytes().unwrap();
        assert_eq!(r.codec.decode(&png).unwrap().argb(), joined.argb());
    }

    #[test]
    fn without_numbers_the_pictures_start_right_after_the_padding() {
        let r = rig(2, false, false);
        let joined = bitmap(&r);
        let (size, places) = places(2, false);
        assert_eq!(joined.size(), size);
        assert_eq!(places[0].picture.x, 18 + 1);
        assert_eq!(at(&joined, 19, places[1].picture.y), colour(2));
        assert!(places.iter().all(|p| p.badge.is_none()));
    }

    #[test]
    fn the_joined_switch_still_offers_the_joined_picture() {
        let r = rig(3, true, true);
        assert_eq!(bitmap(&r).size(), places(3, true).0);
    }

    #[test]
    fn an_unreadable_picture_is_left_out_of_every_format_and_the_rest_still_paste() {
        let r = rig(4, false, true);
        r.memory.files.borrow_mut().remove(&r.ids[1].get());
        let rich = text(&r, Format::Rich);
        assert_eq!(rich.matches("\\pict").count(), 3);
        assert!(!rich.contains("Step 2"));
        assert_eq!(*r.headings.borrow(), [1, 3, 4]);
        let files = r.offer.render(Format::Files).unwrap().into_files().unwrap();
        let names: Vec<_> = files.iter().map(|f| f.to_str().unwrap()).collect();
        assert_eq!(names, ["SnapKub 1.png", "SnapKub 3.png", "SnapKub 4.png"]);
        let joined = bitmap(&r);
        assert_eq!(joined.size(), places(3, true).0);
        // The badges keep the numbers of the steps, so the gap shows.
        let asked: Vec<_> = r
            .stamps
            .asked
            .borrow()
            .iter()
            .map(|(step, _)| *step)
            .collect();
        assert_eq!(asked, [1, 3, 4]);
        assert_eq!(r.offer.left_out(), [2]);
    }

    #[test]
    fn rich_text_and_html_read_their_pictures_only_while_they_are_written() {
        let r = rig(3, false, true);
        for format in [Format::Rich, Format::Html] {
            let before = r.memory.reads.get();
            let rendered = r.offer.render(format).unwrap();
            assert_eq!(r.memory.reads.get(), before);
            rendered.into_bytes().unwrap();
            assert_eq!(r.memory.reads.get(), before + 3);
        }
    }

    #[test]
    fn a_file_that_turns_out_to_be_no_picture_is_left_out_while_writing_and_reported() {
        let r = rig(3, false, true);
        r.memory
            .files
            .borrow_mut()
            .insert(r.ids[1].get(), b"not a png at all".to_vec());
        for (format, picture_marker) in [(Format::Rich, "\\pict"), (Format::Html, "<img ")] {
            r.offer.left_out.borrow_mut().clear();
            let page = text(&r, format);
            assert_eq!(page.matches(picture_marker).count(), 2, "{format:?}");
            assert!(!page.contains("Step 2") && page.contains("Step 3"));
            assert_eq!(r.offer.left_out(), [2]);
        }
    }

    #[test]
    fn files_that_all_vanish_before_the_writing_fail_the_paste_and_are_reported() {
        let r = rig(2, false, true);
        let Rendered::InPlace(page) = r.offer.render(Format::Rich).unwrap() else {
            unreachable!("rich text is written in place");
        };
        r.memory.files.borrow_mut().clear();
        let mut out = vec![0; page.room()];
        assert_eq!(
            page.write_into(&mut out).unwrap_err(),
            PortError::Paste(PasteError::Nothing)
        );
        assert_eq!(r.offer.left_out(), [1, 2]);
    }

    #[test]
    fn a_picture_that_reads_but_does_not_decode_is_left_out_of_the_joined_picture_only() {
        let r = rig(3, false, true);
        let mut damaged = PNG_SIGNATURE.to_vec();
        damaged.extend([1, 2, 3]);
        r.memory.files.borrow_mut().insert(r.ids[1].get(), damaged);
        assert_eq!(bitmap(&r).size(), places(2, true).0);
        assert_eq!(r.offer.left_out(), [2]);
        // Starting over without it must not leave pictures alive that nobody needs.
        assert_eq!(r.codec.live.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_picture_that_is_not_the_size_on_record_is_left_out() {
        let r = rig(3, false, true);
        let wide = Picture::new(PxSize::new(3, 1), vec![1; 3]).unwrap();
        r.memory
            .files
            .borrow_mut()
            .insert(r.ids[2].get(), plain_png(&wide));
        assert_eq!(bitmap(&r).size(), places(2, true).0);
        assert_eq!(r.offer.left_out(), [3]);
    }

    #[test]
    fn when_no_picture_can_be_read_every_format_fails_and_none_takes_the_app_down() {
        let r = rig(3, false, true);
        r.memory.files.borrow_mut().clear();
        for format in r.offer.formats() {
            assert!(r.offer.render(*format).is_err(), "{format:?}");
        }
        assert_eq!(r.offer.left_out(), [1, 2, 3]);
    }

    /// A set of three wide pictures, each of one colour, whose joined picture has to make do with
    /// fewer pixels than it needs at full size.
    fn crowded() -> Rig {
        const WIDE: PxSize = PxSize::new(200, 100);
        let mut r = rig(3, false, true);
        let mut set = PictureSet::new();
        r.ids.clear();
        for n in 1..=3 {
            let id = set.add(WIDE).unwrap();
            let picture = Picture::new(WIDE, vec![colour(n); 200 * 100]).unwrap();
            r.memory.keep(id, &plain_png(&picture)).unwrap();
            r.ids.push(id);
        }
        let offer = Rc::get_mut(&mut r.offer).unwrap();
        offer.set = set;
        offer.most_pixels = 60_000;
        r
    }

    #[test]
    fn a_joined_picture_that_would_be_too_large_holds_every_picture_smaller() {
        let r = crowded();
        let joined = bitmap(&r);
        let area = joined.size().area().unwrap();
        assert!((58_000..=60_000).contains(&area), "{area}");
        let metrics = Metrics::new(DPI, true).unwrap();
        let wide = [PxSize::new(200, 100); 3];
        let layout = stack::plan_to_fit(&wide, metrics, 60_000).unwrap();
        assert_eq!(joined.size(), layout.size());
        for (n, place) in (1..).zip(layout.places()) {
            let (frame, inside) = (place.frame, place.picture);
            assert!(inside.w < 200 && inside.h < 100);
            for (x, y) in [(0, 0), (inside.w - 1, inside.h - 1)] {
                assert_eq!(at(&joined, inside.x + x, inside.y + y), colour(n));
            }
            assert_eq!(at(&joined, frame.x, frame.y), LINE);
            let badge = place.badge.unwrap();
            assert_eq!(at(&joined, badge.x + 1, badge.y + 1), badge_colour(n));
        }
        // The numbers are as large as ever.
        assert_eq!(*r.stamps.asked.borrow(), [(1, 34), (2, 34), (3, 34)]);
        assert!(r.offer.left_out().is_empty());
        assert_eq!(r.codec.most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_formats_that_hold_pictures_apart_keep_them_at_full_size() {
        let r = crowded();
        let rich = text(&r, Format::Rich);
        assert_eq!(rich.matches("\\picw200\\pich100").count(), 3);
    }

    #[test]
    fn when_the_joined_picture_cannot_be_made_at_all_every_step_is_reported() {
        let mut r = rig(3, false, true);
        // Not even the white space fits.
        Rc::get_mut(&mut r.offer).unwrap().most_pixels = 100;
        for format in [Format::Png, Format::Bitmap] {
            assert_eq!(
                r.offer.render(format).unwrap_err(),
                PortError::Stack(StackError::TooLarge)
            );
        }
        assert_eq!(r.memory.reads.get(), 0);
        assert_eq!(r.offer.left_out(), [1, 2, 3]);
    }

    #[test]
    fn pictures_are_decoded_one_at_a_time() {
        let r = rig(6, false, true);
        bitmap(&r);
        assert_eq!(r.codec.most.load(Ordering::SeqCst), 1);
        assert_eq!(r.codec.live.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_badge_that_fails_or_is_the_wrong_size_leaves_a_blank_but_the_paste_goes_on() {
        let r = rig(3, false, true);
        r.stamps.fail_for.borrow_mut().push(2);
        let joined = bitmap(&r);
        let (_, places) = places(3, true);
        let blank = |n: usize| {
            let badge = places[n - 1].badge.unwrap();
            at(&joined, badge.x + 1, badge.y + 1)
        };
        assert_eq!(
            (blank(1), blank(2), blank(3)),
            (badge_colour(1), GROUND, badge_colour(3))
        );
        r.stamps.wrong_size.set(true);
        assert_eq!(blank_of(&bitmap(&r), &places), [GROUND; 3]);
        assert!(r.offer.left_out().is_empty());
    }

    fn blank_of(joined: &Picture, places: &[Place]) -> Vec<u32> {
        places
            .iter()
            .map(|p| {
                let badge = p.badge.unwrap();
                at(joined, badge.x + 1, badge.y + 1)
            })
            .collect()
    }

    #[test]
    fn the_weight_of_a_format_is_known_without_reading_or_drawing_anything() {
        let r = rig(3, false, true);
        let png = plain_png(&picture(1)).len();
        let area = places(3, true).0.area().unwrap();
        let weights: Vec<_> = r
            .offer
            .formats()
            .iter()
            .map(|format| r.offer.weight(*format))
            .collect();
        assert_eq!(weights, [6 * png, 4 * png, 0, 3 * png, 3 * area]);
        assert_eq!(r.memory.reads.get(), 0);
        assert!(r.stamps.asked.borrow().is_empty());
        // One picture alone is as large as it is, with nothing around it.
        assert_eq!(rig(1, false, true).offer.weight(Format::Bitmap), 3 * 2);
        // A joined picture that has to shrink weighs what is left of it.
        assert!(crowded().offer.weight(Format::Bitmap) <= 3 * 60_000);
        // A picture without a file weighs nothing, and finding that out reports nothing.
        r.memory.files.borrow_mut().remove(&r.ids[0].get());
        assert_eq!(r.offer.weight(Format::Png), 2 * png);
        assert!(r.offer.left_out().is_empty());
    }

    #[test]
    fn nothing_that_was_built_is_kept_so_each_request_reads_again() {
        let r = rig(3, false, true);
        bitmap(&r);
        let once = r.memory.reads.get();
        assert_eq!(once, 3);
        bitmap(&r);
        assert_eq!(r.memory.reads.get(), 2 * once);
    }

    #[test]
    fn a_full_set_of_thirty_pastes_in_every_format() {
        let r = rig(30, false, true);
        for format in r.offer.formats() {
            assert!(r.offer.render(*format).is_ok(), "{format:?}");
        }
        assert!(r.offer.left_out().is_empty());
    }
}

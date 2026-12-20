//! How much memory the finished picture needs while it is made. Alone in its file, because it counts
//! everything that this process reserves.
#![allow(clippy::unwrap_used)]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

use domain::{
    document::{Document, Figure, PicRect, Shape, Swatch},
    geometry::{PxRect, PxSize},
    picture::Picture,
};
use ui::{painter::Studio, sheet};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: hands every call to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), SeqCst) + layout.size();
        MOST.fetch_max(now, SeqCst);
        // SAFETY: the caller keeps the rules for `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), SeqCst);
        // SAFETY: `place` came from `alloc` above.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn an_export_holds_one_picture_besides_the_original() {
    let studio = Studio::new().unwrap();
    let size = PxSize::new(3840, 2160);
    let area = size.area().unwrap();
    let plain = Document::new(Picture::new(size, vec![0xFF80_8080; area]).unwrap());
    let rect = PicRect::new(10.5, 10.5, 300.0, 40.0);
    let colour = Swatch::Blue;
    let framed = plain
        .with_mark(Shape::Figure {
            rect,
            colour,
            figure: Figure::Box,
            is_filled: false,
        })
        .unwrap()
        .0;
    let covered = framed.with_mark(Shape::Cover { rect }).unwrap().0;
    let cropped = covered.with_crop(Some(PxRect::new(1, 1, 3838, 2158)));
    let cropped = cropped.unwrap();
    let on_backdrop = cropped.with_background(Some(Swatch::Orange)).unwrap();
    for (what, document) in [
        ("a frame", framed),
        ("a cover", covered),
        ("a cover and a crop", cropped),
        ("a cover, a crop and a backdrop", on_backdrop),
    ] {
        let before = NOW.load(SeqCst);
        MOST.store(before, SeqCst);
        let out = sheet::finished(&studio, &document).unwrap();
        let most = (MOST.load(SeqCst) - before) as f64;
        let pictures = most / size_of_val(out.argb()) as f64;
        assert!(pictures < 1.1, "{what}: {pictures:.2} pictures");
    }
}

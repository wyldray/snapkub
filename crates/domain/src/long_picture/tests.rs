use super::*;
use crate::geometry::PxSize;

const WHITE: u32 = 0xFFFF_FFFF;
const INK: u32 = 0xFF20_2020;

/// Something to scroll through, in a window that has more than that.
#[derive(Clone, Copy)]
struct Window {
    w: i32,
    h: i32,
    title: i32,
    status: i32,
    /// Lists that stand still on both sides.
    left: i32,
    right: i32,
    /// Rows of the page.
    length: i32,
    has_bar: bool,
    /// A picture that never stops, as rows of the page.
    film: Option<(i32, i32)>,
}

const PLAIN: Window = Window {
    w: 320,
    h: 240,
    title: 0,
    status: 0,
    left: 0,
    right: 0,
    length: 2000,
    has_bar: false,
    film: None,
};

fn noise(a: i32, b: i32, c: i32) -> u32 {
    let mut v = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    v ^= (c as u32).wrapping_mul(0xC2B2_AE3D);
    v = (v ^ (v >> 15)).wrapping_mul(0x2C1B_3C6D);
    v ^ (v >> 13)
}

/// Lines of something like letters, 22 rows each, of which the last nine are empty. `kind` tells places
/// with different words apart.
fn letters(x: i32, y: i32, kind: i32) -> u32 {
    let (line, row) = (y.div_euclid(22), y.rem_euclid(22));
    let letter = x.div_euclid(9);
    let is_short = letter > 12 + (noise(line, kind, 7) % 30) as i32;
    if row >= 13 || x.rem_euclid(9) > 6 || is_short || line % 9 == 8 {
        return WHITE;
    }
    let shape = noise(line, letter, kind) % 26;
    let dot = noise(shape as i32, x.rem_euclid(9) / 2, row / 2);
    if dot.is_multiple_of(3) { INK } else { WHITE }
}

impl Window {
    fn view(&self) -> i32 {
        self.h - self.title - self.status
    }

    fn end(&self) -> i32 {
        self.length - self.view()
    }

    fn page(&self, x: i32, y: i32, time: i32) -> u32 {
        match self.film {
            Some((from, to)) if (from..to).contains(&y) => noise(x, y, time) | 0xFF00_0000,
            _ => letters(x - self.left, y, 1),
        }
    }

    /// What is on the screen after scrolling down to row `at` of the page.
    fn seen(&self, at: i32, time: i32) -> Frame {
        let mut pixels = Vec::with_capacity((self.w * self.h) as usize);
        for y in 0..self.h {
            for x in 0..self.w {
                pixels.push(self.pixel(x, y, at, time));
            }
        }
        Frame::new(Picture::new(PxSize::new(self.w, self.h), pixels).unwrap())
    }

    fn pixel(&self, x: i32, y: i32, at: i32, time: i32) -> u32 {
        if y < self.title {
            return letters(x, y, 2) & 0xFFFF_D0D0;
        }
        if y >= self.h - self.status {
            return letters(x, y, 3) & 0xFFD0_FFD0;
        }
        if x < self.left || x >= self.w - self.right {
            return letters(x, y, 4) & 0xFFD0_D0FF;
        }
        if self.has_bar && x >= self.w - 12 {
            let top = self.title + at * self.view() / self.length;
            let is_thumb = (top..top + self.view() * self.view() / self.length).contains(&y);
            return if is_thumb { 0xFF80_8080 } else { 0xFFF0_F0F0 };
        }
        self.page(x, y - self.title + at, time)
    }

    fn scrolled(&self, stops: impl IntoIterator<Item = i32>) -> LongPicture {
        let mut stops = stops.into_iter();
        let mut long = LongPicture::new(self.seen(stops.next().unwrap(), 0));
        let mut before = 0;
        for (at, time) in stops.zip(1..) {
            assert_eq!(
                long.add(self.seen(at, time)),
                Step::Down(at - before),
                "{at}"
            );
            before = at;
        }
        long
    }
}

fn stops(step: i32, end: i32) -> impl Iterator<Item = i32> {
    (0..)
        .map(move |i| i * step)
        .take_while(move |at| *at < end)
        .chain([end])
}

fn pixel(picture: &Picture, x: i32, y: i32) -> u32 {
    picture.row(y)[x as usize]
}

#[test]
fn a_page_comes_out_whole_and_in_one_piece_whatever_the_steps_are() {
    for step in [1, 7, 60, 133, 200] {
        let window = Window {
            length: if step < 60 { 500 } else { 2000 },
            ..PLAIN
        };
        let long = window.scrolled(stops(step, window.end()));
        assert_eq!(long.height(), window.length);
        let picture = long.finish().unwrap();
        assert_eq!(picture.size(), PxSize::new(320, window.length));
        for (i, pixel) in picture.argb().iter().enumerate() {
            let (x, y) = (i as i32 % 320, i as i32 / 320);
            assert_eq!(*pixel, window.page(x, y, 0), "step {step}: {x}, {y}");
        }
    }
}

#[test]
fn a_title_and_a_status_line_are_there_once() {
    let window = Window {
        title: 50,
        status: 30,
        has_bar: true,
        ..PLAIN
    };
    let long = window.scrolled(stops(90, window.end()));
    assert!((window.view() - 25..=window.view() + 25).contains(&long.view()));
    let picture = long.finish().unwrap();
    let height = window.length + 80;
    assert_eq!(picture.size().h, height);
    for y in 0..height {
        for x in 0..window.w - 12 {
            let wanted = if y < 50 {
                window.pixel(x, y, 0, 0)
            } else if y >= height - 30 {
                window.pixel(x, y - height + window.h, 0, 0)
            } else {
                window.page(x, y - 50, 0)
            };
            assert_eq!(pixel(&picture, x, y), wanted, "{x}, {y}");
        }
    }
    // The scroll bar is as it was at the start, and below that its track goes on.
    for y in 50..height - 30 {
        let bar = window.pixel(315, y.min(window.h - 31), 0, 0);
        assert_eq!(pixel(&picture, 315, y), bar, "{y}");
    }
}

#[test]
fn lists_at_the_sides_do_not_come_again_and_again() {
    let window = Window {
        w: 480,
        title: 40,
        status: 24,
        left: 100,
        right: 90,
        ..PLAIN
    };
    let picture = window.scrolled(stops(70, window.end())).finish().unwrap();
    let height = window.length + 64;
    assert_eq!(picture.size().h, height);
    for y in 0..height {
        for x in 0..window.w {
            let is_side = x < window.left || x >= window.w - window.right;
            let wanted = if y >= height - window.status {
                window.pixel(x, y - height + window.h, 0, 0)
            } else if is_side && y >= window.h - window.status {
                WHITE & 0xFFD0_D0FF
            } else if is_side || y < window.title {
                window.pixel(x, y, 0, 0)
            } else {
                window.page(x, y - window.title, 0)
            };
            assert_eq!(pixel(&picture, x, y), wanted, "{x}, {y}");
        }
    }
}

/// A frame with something else in some of its pixels.
fn with(frame: &Frame, other: impl Fn(i32, i32) -> Option<u32>) -> Frame {
    let size = frame.picture().size();
    let pixels = frame.picture().argb().iter().zip(0..);
    let pixels = pixels.map(|(p, i)| other(i % size.w, i / size.w).unwrap_or(*p));
    Frame::new(Picture::new(size, pixels.collect()).unwrap())
}

#[test]
fn a_button_that_floats_half_beside_the_page_is_there_once_and_whole() {
    let window = Window {
        w: 400,
        right: 90,
        ..PLAIN
    };
    let button = |x: i32, y: i32| {
        let (dx, dy) = (x - 305, y - 200);
        (dx * dx + dy * dy < 400).then_some(0xFFFF_6413)
    };
    let seen = |at| with(&window.seen(at, 0), button);
    let mut long = LongPicture::new(seen(0));
    for at in stops(90, window.end()).skip(1) {
        long.add(seen(at));
    }
    let picture = long.finish().unwrap();
    let above = picture.size().h - window.h;
    let orange = picture.argb().iter().zip(0..);
    let mut count = 0;
    for (_, i) in orange.filter(|(p, _)| **p == 0xFFFF_6413) {
        assert!(button(i % 400, i / 400 - above).is_some(), "{}", i / 400);
        count += 1;
    }
    let wanted = (0..240 * 400).filter(|i| button(i % 400, i / 400).is_some());
    assert_eq!(count, wanted.count());
}

#[test]
fn a_small_map_of_the_page_at_the_right_goes_its_own_way() {
    let map = |at: i32| {
        with(&PLAIN.seen(at, 0), |x, y| {
            let dot = letters((x - 250) * 4, (y + at / 8) * 4, 1);
            (x >= 250).then_some(dot)
        })
    };
    let mut long = LongPicture::new(map(0));
    for at in (1..=12).map(|i| i * 70) {
        assert_eq!(long.add(map(at)), Step::Down(70));
    }
    let picture = long.finish().unwrap();
    assert_eq!(pixel(&picture, 60, 700), PLAIN.page(60, 700, 0));
}

#[test]
fn a_large_picture_that_comes_in_late_is_no_trouble() {
    let late = Window {
        film: Some((200, 310)),
        ..PLAIN
    };
    let mut long = LongPicture::new(PLAIN.seen(100, 0));
    assert_eq!(long.look(&late.seen(100, 3)), Step::Same);
    assert_eq!(long.look(&late.seen(160, 3)), Step::Down(60));
    assert_eq!(long.add(late.seen(60, 3)), Step::Up(40));
}

#[test]
fn what_plays_in_the_page_does_not_stop_it() {
    let window = Window {
        film: Some((300, 380)),
        ..PLAIN
    };
    let picture = window.scrolled(stops(80, window.end())).finish().unwrap();
    assert_eq!(picture.size().h, window.length);
    for y in (0..300).chain(380..window.length) {
        assert_eq!(pixel(&picture, 20, y), window.page(20, y, 0), "{y}");
    }
}

#[test]
fn nothing_is_joined_that_does_not_belong_together() {
    let window = Window { title: 30, ..PLAIN };
    let mut long = LongPicture::new(window.seen(0, 0));
    assert_eq!(long.look(&window.seen(0, 1)), Step::Same);
    // Further than the view is high, and then back to where the two overlap.
    assert_eq!(long.add(window.seen(900, 0)), Step::Lost);
    assert_eq!(long.add(window.seen(120, 0)), Step::Down(120));
    assert_eq!(long.add(window.seen(20, 0)), Step::Up(100));
    assert_eq!(long.add(window.seen(150, 0)), Step::Down(30));
    assert_eq!(long.height(), window.h + 150);
    let other = Frame::new(Picture::new(PxSize::new(320, 10), vec![INK; 3200]).unwrap());
    assert_eq!(long.add(other), Step::Lost);
}

#[test]
fn rows_that_look_alike_are_not_taken_for_each_other() {
    // A list in which only the names are different.
    let list = |at: i32| {
        let pixels = (0..240 * 320).map(|i| {
            let (x, y) = (i % 320, i / 320 + at);
            let name = if x < 120 { y / 22 } else { 5 };
            letters(x, (y % 22) + 22 * (name % 8), name)
        });
        Frame::new(Picture::new(PxSize::new(320, 240), pixels.collect()).unwrap())
    };
    let long = LongPicture::new(list(0));
    assert_eq!(long.look(&list(66)), Step::Down(66));
    assert_eq!(long.look(&list(660)), Step::Lost);
}

#[test]
fn a_blink_is_no_move_and_a_late_picture_is_taken() {
    let mut long = LongPicture::new(PLAIN.seen(0, 0));
    let mut pixels = PLAIN.seen(0, 0).picture().argb().to_vec();
    for y in 150..166 {
        pixels[y * 320 + 100] = INK ^ 0xFF;
    }
    let blinking = Frame::new(Picture::new(PxSize::new(320, 240), pixels).unwrap());
    assert_eq!(long.add(blinking), Step::Same);
    assert_eq!(long.finish().unwrap().row(150)[100], INK ^ 0xFF);

    // Empty while it came into view, and there before it left.
    let late = Window {
        film: Some((260, 300)),
        ..PLAIN
    };
    let mut long = LongPicture::new(PLAIN.seen(0, 0));
    assert_eq!(long.add(PLAIN.seen(100, 0)), Step::Down(100));
    assert_eq!(long.add(late.seen(200, 5)), Step::Down(100));
    assert_eq!(long.add(late.seen(300, 5)), Step::Down(100));
    let picture = long.finish().unwrap();
    assert_eq!(pixel(&picture, 9, 270), late.page(9, 270, 5));
}

#[test]
fn there_is_an_end_to_how_long_it_gets() {
    let mut long = LongPicture::new(PLAIN.seen(0, 0));
    assert!(!long.is_full());
    long.gone_rows = MOST_ROWS - 2 * PLAIN.h;
    assert!(!long.is_full());
    long.gone_rows += 1;
    assert!(long.is_full());
}

#[test]
fn empty_and_tiny_views_are_no_trouble() {
    for (w, h) in [(1, 1), (3, 40), (40, 3), (320, 200)] {
        let blank = || {
            let pixels = vec![WHITE; (w * h) as usize];
            Frame::new(Picture::new(PxSize::new(w, h), pixels).unwrap())
        };
        let mut long = LongPicture::new(blank());
        assert_eq!(long.add(blank()), Step::Same);
        assert_eq!(long.finish().unwrap().size(), PxSize::new(w, h));
    }
}

/// Run with `cargo test --release -p domain -- --ignored --nocapture fast`.
#[test]
#[ignore = "only to see how long it takes"]
fn a_look_is_fast_enough_to_have_many_in_a_second() {
    let window = Window {
        w: 1600,
        h: 1000,
        title: 80,
        has_bar: true,
        length: 9000,
        ..PLAIN
    };
    let long = LongPicture::new(window.seen(0, 0));
    for at in [0, 300, 700, 4000] {
        let picture = window.seen(at, 0).picture().clone();
        let start = std::time::Instant::now();
        let frame = Frame::new(picture);
        let marked = start.elapsed();
        let step = long.look(&frame);
        println!(
            "{at}: {step:?}, marks {marked:?}, all {:?}",
            start.elapsed()
        );
    }
}

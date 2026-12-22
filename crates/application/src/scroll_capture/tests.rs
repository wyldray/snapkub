use std::sync::{Mutex, MutexGuard};

use domain::geometry::{PxSize, Scale};

use super::*;
use crate::ports::Screen;

const WHITE: u32 = 0xFFFF_FFFF;
const AREA: PxRect = PxRect::new(40, 30, 300, 200);

/// A page in a window, and how that window scrolls.
#[derive(Clone, Copy)]
struct Page {
    length: i32,
    title: i32,
    /// Rows for one notch. Nothing scrolls without any.
    notch: i32,
    /// Hears whole notches only.
    is_coarse: bool,
    /// Something plays at the lower end.
    film: i32,
    /// Nothing above this hears the wheel.
    bar: i32,
    /// These rows come in three looks after they have come into view.
    late: (i32, i32),
    /// The fourth turn goes so many rows too far.
    slip: i32,
    /// So many rows go away a moment after the end has come into view.
    shrinks: i32,
}

const PAGE: Page = Page {
    length: 1500,
    title: 20,
    notch: 60,
    is_coarse: false,
    film: 0,
    bar: 0,
    late: (0, 0),
    slip: 0,
    shrinks: 0,
};

/// Where the page is, where it glides to, and what else goes on.
#[derive(Default)]
struct State {
    at: i32,
    to: i32,
    /// What is left of a notch.
    rest: i32,
    time: i32,
    /// For how many looks the late rows have been in view.
    shown: i32,
    /// For how many looks the end has been in view.
    ended: i32,
    pointer: PxPoint,
    /// Which one lies under the pointer.
    window: usize,
    turns: Vec<i32>,
}

struct Desk {
    page: Page,
    state: Mutex<State>,
}

/// One capture on a desk with its own clock.
struct Try {
    desk: Desk,
    capture: ScrollCapture,
    now: Instant,
}

fn noise(a: i32, b: i32) -> u32 {
    let mut v = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    v = (v ^ (v >> 15)).wrapping_mul(0x2C1B_3C6D);
    v ^ (v >> 13)
}

impl Page {
    fn pixel(&self, x: i32, y: i32, time: i32) -> u32 {
        if y >= self.length - self.film {
            return noise(x / 3 + time * 97, y / 3) | 0xFF00_0000;
        }
        let is_gap = y % 16 > 9 || x % 8 > 5;
        let is_ink = noise(x / 2 + 1000 * (y / 16), y % 16).is_multiple_of(3);
        if is_ink && !is_gap {
            0xFF00_0000
        } else {
            WHITE
        }
    }

    fn end(&self) -> i32 {
        self.length - (AREA.h - self.title)
    }
}

impl Desk {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl Try {
    fn new(page: Page) -> Self {
        let now = Instant::now();
        let state = State {
            pointer: PxPoint::new(AREA.right(), AREA.bottom()),
            ..State::default()
        };
        Self {
            desk: Desk {
                page,
                state: Mutex::new(state),
            },
            capture: ScrollCapture::new(AREA, now),
            now,
        }
    }

    /// One that was told to scroll by itself right away.
    fn rolling(page: Page) -> Self {
        let mut this = Self::new(page);
        this.roll(true);
        this
    }

    fn roll(&mut self, on: bool) {
        self.capture.roll(on, self.now, &self.desk);
    }

    fn look(&mut self) -> Option<End> {
        self.now += LOOK_AGAIN;
        let looked = self.capture.look(self.now, &self.desk, &self.desk);
        looked.unwrap()
    }

    /// Looks until it ends by itself, or so many times.
    fn run(&mut self, most: usize) -> Option<End> {
        (0..most).find_map(|_| self.look())
    }

    /// As with a scroll bar, which does not glide.
    fn jump(&mut self, rows: i32) {
        self.scroll(rows);
        let mut state = self.desk.state();
        state.at = state.to;
    }

    fn scroll(&mut self, rows: i32) {
        let end = self.desk.page.end();
        let mut state = self.desk.state();
        state.to = (state.to + rows).clamp(0, end);
    }

    /// It has the title and the first `rows` of the page.
    fn check(self, rows: i32) {
        let page = self.desk.page;
        let picture = self.capture.finish().unwrap().unwrap();
        assert_eq!(picture.size(), PxSize::new(AREA.w, rows + page.title));
        for y in 0..rows.min(page.length - page.film) {
            for (x, pixel) in (0..).zip(picture.row(y + page.title)) {
                assert_eq!(*pixel, page.pixel(x, y, 0), "{x}, {y}");
            }
        }
    }
}

impl ScreenSource for Desk {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Ok(vec![Screen {
            place: PxRect::new(0, 0, 800, 600),
            scale: Scale::ONE,
        }])
    }

    /// Glides a third of the way with every look.
    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let page = self.page;
        let (late, late_end) = page.late;
        let (at, time, is_there) = {
            let mut state = self.state();
            let left = state.to - state.at;
            state.at += if left.abs() < 4 { left } else { left / 3 };
            state.time += 1;
            state.ended += i32::from(state.at == page.end());
            if page.shrinks > 0 && state.ended > 8 {
                state.at = state.at.min(page.end() - page.shrinks);
                state.to = state.at;
            }
            let is_in_view = late < late_end && state.at + place.h > late;
            state.shown += i32::from(is_in_view);
            (state.at, state.time, state.shown > 3)
        };
        let pixels = (0..place.w * place.h).map(|i| {
            let (x, y) = (i % place.w, i / place.w);
            if y < page.title {
                return 0xFF33_66CC;
            }
            let row = y - page.title + at;
            if !is_there && (late..late_end).contains(&row) {
                return WHITE;
            }
            page.pixel(x, row, time)
        });
        Ok(Picture::new(place.size(), pixels.collect())?)
    }
}

impl Wheel for Desk {
    fn pointer(&self) -> PxPoint {
        self.state().pointer
    }

    fn put_pointer(&self, at: PxPoint) {
        self.state().pointer = at;
    }

    /// The bar is a window of its own.
    fn window_under(&self) -> usize {
        let state = self.state();
        if state.pointer.y < AREA.y + self.page.bar {
            99
        } else {
            state.window
        }
    }

    fn turn(&self, by: i32) -> bool {
        let page = self.page;
        let mut state = self.state();
        state.turns.push(by);
        if state.pointer.y < AREA.y + page.bar {
            return true;
        }
        state.rest += by;
        let unit = if page.is_coarse { WHEEL_NOTCH } else { 1 };
        let turned = state.rest / unit * unit;
        state.rest -= turned;
        let slip = if state.turns.len() == 4 { page.slip } else { 0 };
        state.to = (state.to - turned * page.notch / WHEEL_NOTCH + slip).clamp(0, page.end());
        true
    }
}

#[test]
fn a_page_is_scrolled_to_its_end_and_comes_out_whole() {
    let mut this = Try::rolling(PAGE);
    assert_eq!(this.run(400), Some(End::Bottom));
    assert_eq!(this.desk.state().pointer, AREA.middle());
    // After the first notch it knows how far it may go.
    assert_eq!(this.desk.state().turns[..2], [-120, -120]);
    assert_eq!(this.capture.height(), PAGE.length + PAGE.title);
    this.check(PAGE.length);
}

#[test]
fn steps_get_as_long_as_the_view_allows() {
    for (notch, is_coarse) in [
        (9, false),
        (9, true),
        (60, true),
        (130, false),
        (500, false),
    ] {
        let page = Page {
            notch,
            is_coarse,
            ..PAGE
        };
        let mut this = Try::rolling(page);
        assert_eq!(this.run(900), Some(End::Bottom), "{notch}");
        let turns = this.desk.state().turns.clone();
        assert!(turns.len() < 40, "{notch}: {turns:?}");
        this.check(PAGE.length);
    }
}

#[test]
fn something_that_plays_at_the_end_does_not_keep_it_going() {
    let page = Page { film: 120, ..PAGE };
    let mut this = Try::rolling(page);
    assert_eq!(this.run(900), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn what_comes_in_late_is_waited_for() {
    let page = Page {
        late: (600, 690),
        ..PAGE
    };
    let mut this = Try::rolling(page);
    assert_eq!(this.run(400), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn one_step_that_went_too_far_does_not_make_all_others_short() {
    let page = Page {
        length: 4000,
        slip: 260,
        ..PAGE
    };
    let mut this = Try::rolling(page);
    assert_eq!(this.run(900), Some(End::Bottom));
    let turns = this.desk.state().turns.clone();
    assert!(turns[3] < 0 && turns[4] > 0, "{turns:?}");
    let back = turns[4..].iter().position(|by| *by == turns[3]);
    assert!(back.is_some_and(|i| i < 6), "{turns:?}");
    this.check(page.length);
}

#[test]
fn it_waits_while_the_pointer_is_somewhere_else() {
    let mut this = Try::rolling(PAGE);
    this.run(30);
    assert_eq!(this.capture.mode(), Mode::Rolling);
    this.desk.state().pointer = PxPoint::new(700, 500);
    this.run(30);
    assert_eq!(this.capture.mode(), Mode::Paused);
    let turns = this.desk.state().turns.len();
    assert_eq!(this.run(50), None);
    assert_eq!(this.desk.state().turns.len(), turns);
    this.desk.state().pointer = AREA.middle();
    assert_eq!(this.run(400), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn it_goes_back_only_where_it_scrolled() {
    let page = Page {
        length: 4000,
        slip: 260,
        ..PAGE
    };
    let away = |state: &mut State| state.pointer = PxPoint::new(700, 500);
    let covered = |state: &mut State| state.window = 7;
    for leave in [&away as &dyn Fn(&mut State), &covered] {
        let mut this = Try::rolling(page);
        while this.desk.state().turns.len() < 4 {
            this.look();
        }
        leave(&mut this.desk.state());
        assert_eq!(this.run(100), None);
        assert_eq!(this.capture.mode(), Mode::Paused);
        assert_eq!(this.desk.state().turns.len(), 4);
        {
            let mut state = this.desk.state();
            state.pointer = AREA.middle();
            state.window = 0;
        }
        assert_eq!(this.run(900), Some(End::Bottom));
        this.check(page.length);
    }
}

#[test]
fn a_page_that_gets_shorter_at_its_end_still_ends() {
    let page = Page {
        shrinks: 40,
        ..PAGE
    };
    let mut this = Try::rolling(page);
    assert_eq!(this.run(400), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn it_goes_on_by_itself_where_people_scrolled() {
    let button = PxPoint::new(AREA.right() + 50, AREA.bottom() + 50);
    let there = PxPoint::new(AREA.x + 60, AREA.y + 90);
    let mut this = Try::new(PAGE);
    this.desk.state().pointer = there;
    this.run(5);
    this.scroll(170);
    this.run(20);
    this.desk.state().pointer = button;
    this.run(5);
    this.roll(true);
    assert_eq!(this.desk.state().pointer, there);
    assert_eq!(this.run(400), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn it_tries_the_middle_when_people_had_the_pointer_on_a_toolbar() {
    let mut this = Try::new(Page { bar: 60, ..PAGE });
    this.desk.state().pointer = PxPoint::new(AREA.x + 60, AREA.y + 40);
    this.run(5);
    this.scroll(170);
    this.run(20);
    this.roll(true);
    assert_eq!(this.run(400), Some(End::Bottom));
    assert_eq!(this.desk.state().pointer, AREA.middle());
    this.check(PAGE.length);
}

#[test]
fn it_comes_down_again_to_where_the_picture_ends() {
    let cases = [25, 130, 500].map(|notch| [40, 100, 150].map(|back| (notch, back)));
    for (notch, back) in cases.into_iter().flatten() {
        let mut this = Try::new(Page { notch, ..PAGE });
        this.run(5);
        for _ in 0..4 {
            this.scroll(100);
            this.run(20);
        }
        this.scroll(-back);
        this.run(20);
        let height = this.capture.height();
        this.roll(true);
        assert_eq!(this.run(1500), Some(End::Bottom), "{notch}, {back}");
        assert!(this.capture.height() > height);
        this.check(PAGE.length);
    }
}

#[test]
fn people_can_take_over_and_give_it_back() {
    let mut this = Try::rolling(PAGE);
    this.run(40);
    assert_eq!(this.capture.mode(), Mode::Rolling);
    this.roll(false);
    let turns = this.desk.state().turns.len();
    this.run(40);
    assert_eq!(this.capture.mode(), Mode::ByHand);
    this.scroll(120);
    this.run(20);
    assert_eq!(this.desk.state().turns.len(), turns);
    this.roll(true);
    assert_eq!(this.run(400), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn it_does_not_scroll_on_from_a_place_that_does_not_join() {
    let mut this = Try::new(PAGE);
    this.run(5);
    this.jump(900);
    this.run(6);
    assert_eq!(this.capture.mode(), Mode::Behind);
    this.roll(true);
    this.run(20);
    assert_eq!(this.capture.mode(), Mode::Behind);
    assert!(this.desk.state().turns.is_empty());
}

#[test]
fn what_people_scroll_while_the_wheel_does_nothing_is_not_the_end() {
    let mut this = Try::rolling(Page { notch: 0, ..PAGE });
    this.run(5);
    // They have the pointer on the scroll bar.
    let bar = PxPoint::new(AREA.right() - 3, AREA.y + 60);
    this.desk.state().pointer = bar;
    this.jump(60);
    assert_eq!(this.run(200), None);
    assert_eq!(this.capture.mode(), Mode::Stuck);
    this.check(60 + AREA.h - PAGE.title);
}

#[test]
fn people_can_go_back_up_while_it_waits() {
    for (notch, back) in [(9, 100), (9, 150), (60, 100), (130, 60)] {
        let mut this = Try::rolling(Page { notch, ..PAGE });
        while this.capture.height() < 600 {
            this.look();
        }
        this.desk.state().pointer = PxPoint::new(700, 500);
        this.run(30);
        assert_eq!(this.capture.mode(), Mode::Paused);
        this.jump(-back);
        this.run(10);
        this.desk.state().pointer = AREA.middle();
        assert_eq!(this.run(1500), Some(End::Bottom), "{notch}, {back}");
        this.check(PAGE.length);
    }
}

#[test]
fn people_can_go_back_up_while_it_scrolls() {
    let mut this = Try::rolling(Page { notch: 9, ..PAGE });
    while this.capture.height() < 600 {
        this.look();
    }
    this.scroll(-150);
    assert_eq!(this.run(900), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn it_ends_where_people_had_reached_the_end_and_gone_back_a_little() {
    let mut this = Try::new(PAGE);
    this.run(5);
    for _ in 0..20 {
        this.scroll(100);
        this.run(20);
    }
    this.scroll(-90);
    this.run(20);
    this.roll(true);
    assert_eq!(this.run(200), Some(End::Bottom));
    this.check(PAGE.length);
}

#[test]
fn another_window_that_came_over_the_place_is_left_alone() {
    let mut this = Try::new(PAGE);
    let there = PxPoint::new(AREA.x + 60, AREA.y + 90);
    this.desk.state().pointer = there;
    this.run(5);
    this.scroll(100);
    this.run(20);
    this.desk.state().window = 7;
    this.roll(true);
    assert_eq!(this.desk.state().pointer, AREA.middle());
}

#[test]
fn what_people_saw_last_is_there_even_if_it_still_moved() {
    let mut this = Try::new(PAGE);
    this.run(5);
    this.jump(40);
    this.look();
    this.check(40 + AREA.h - PAGE.title);
}

#[test]
fn people_can_scroll_before_the_first_view_stands_still() {
    let mut this = Try::new(PAGE);
    this.look();
    for _ in 0..4 {
        this.jump(30);
        this.look();
    }
    this.run(5);
    this.check(120 + AREA.h - PAGE.title);
}

#[test]
fn it_only_says_so_when_people_stay_lost() {
    let mut this = Try::new(PAGE);
    this.run(5);
    this.jump(600);
    this.look();
    this.look();
    assert_eq!(this.capture.mode(), Mode::ByHand);
    this.jump(-560);
    this.run(5);
    assert_eq!(this.capture.mode(), Mode::ByHand);
    this.check(40 + AREA.h - PAGE.title);
}

#[test]
fn it_never_ends_by_itself_where_only_people_have_scrolled() {
    let mut this = Try::new(PAGE);
    this.run(5);
    for _ in 0..20 {
        this.scroll(100);
        this.run(20);
    }
    assert_eq!(this.capture.height(), PAGE.length + PAGE.title);
    // The wheel does nothing here, and only people know whether that is because this is the end.
    this.roll(true);
    assert_eq!(this.run(300), None);
    assert_eq!(this.capture.mode(), Mode::Stuck);
    this.scroll(-60);
    this.run(20);
    assert_eq!(this.capture.mode(), Mode::ByHand);
    this.check(PAGE.length);
}

#[test]
fn people_scroll_at_any_speed_and_nothing_else_does() {
    for rows in [3, 25, 60, 130, 160] {
        let mut this = Try::new(PAGE);
        this.run(5);
        while this.desk.state().at < this.desk.page.end() {
            this.jump(rows);
            this.look();
        }
        this.run(5);
        assert_eq!(this.capture.mode(), Mode::ByHand, "{rows}");
        let state = this.desk.state();
        assert!(state.turns.is_empty());
        assert_eq!(state.pointer, PxPoint::new(AREA.right(), AREA.bottom()));
        drop(state);
        this.check(PAGE.length);
    }
}

#[test]
fn a_short_step_before_a_long_one_is_the_link() {
    let mut this = Try::new(PAGE);
    this.run(5);
    this.jump(40);
    this.look();
    this.jump(150);
    this.run(5);
    assert_eq!(this.capture.mode(), Mode::ByHand);
    this.check(190 + AREA.h - PAGE.title);
}

#[test]
fn it_looks_closely_only_while_something_moves() {
    let mut this = Try::new(PAGE);
    this.look();
    assert_eq!(this.capture.pause(), LOOK_AGAIN);
    this.run(6);
    assert_eq!(this.capture.pause(), LOOK_IDLY);
    this.jump(20);
    this.look();
    assert_eq!(this.capture.pause(), LOOK_CLOSELY);
    // Back up, where nothing is new, it is no different once that stands still.
    this.run(5);
    this.jump(-20);
    this.run(5);
    assert_eq!(this.capture.pause(), LOOK_IDLY);
    // They reach for the scroll bar.
    this.desk.state().pointer.x -= 3;
    this.look();
    assert_eq!(this.capture.pause(), LOOK_AGAIN);
}

#[test]
fn people_scroll_where_the_wheel_does_nothing() {
    let mut this = Try::rolling(Page { notch: 0, ..PAGE });
    assert_eq!(this.run(120), None);
    assert_eq!(this.capture.mode(), Mode::Stuck);
    let turns = this.desk.state().turns.len();
    for _ in 0..5 {
        this.scroll(70);
        this.run(12);
    }
    // Back up a little, which changes nothing, and then too far.
    this.scroll(-100);
    this.run(12);
    assert_eq!(this.capture.mode(), Mode::ByHand);
    let end = this.desk.page.end();
    this.scroll(end);
    this.run(30);
    assert_eq!(this.capture.mode(), Mode::Behind);
    this.scroll(400 - end);
    this.run(30);
    assert_eq!(this.capture.mode(), Mode::ByHand);
    assert_eq!(this.desk.state().turns.len(), turns);
    // It glided past that spot, and what it showed on the way counts too.
    let rows = this.capture.height() - PAGE.title;
    assert!(rows >= 400 + AREA.h - PAGE.title);
    this.check(rows);
}

#[test]
fn an_early_end_gives_what_is_there() {
    let mut this = Try::new(PAGE);
    assert!(ScrollCapture::new(AREA, this.now).finish().is_none());
    this.look();
    this.check(AREA.h - PAGE.title);
}

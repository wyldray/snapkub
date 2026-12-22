use std::{
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use application::ports::{Screen, WHEEL_NOTCH};
use domain::geometry::PxPoint;
use platform::{
    event_loop,
    host::Host,
    screens::Desk,
    stage::{Actor, Stage},
};
use ui::painter::Workshop;

use super::*;

const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;
const AREA: PxRect = PxRect::new(200, 150, 300, 240);
/// How long the page is, and what one notch moves.
const LENGTH: i32 = 900;
const NOTCH: i32 = 60;

/// A page that scrolls at once, and the pointer over it.
#[derive(Default)]
struct Page {
    at: Mutex<(i32, PxPoint)>,
}

fn pixel(x: i32, y: i32) -> u32 {
    0xFF00_0000 | (y as u32 * 1009 + x as u32 / 4).wrapping_mul(0x9E37_79B1) >> 8
}

impl Page {
    fn go_to(&self, top: i32) {
        self.at.lock().unwrap().0 = top;
    }
}

impl ScreenSource for Page {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let top = self.at.lock().unwrap().0;
        let rows = (0..place.h).flat_map(|y| (0..place.w).map(move |x| pixel(x, top + y)));
        Ok(Picture::new(place.size(), rows.collect())?)
    }
}

impl Wheel for Page {
    fn pointer(&self) -> PxPoint {
        self.at.lock().unwrap().1
    }

    fn put_pointer(&self, at: PxPoint) {
        self.at.lock().unwrap().1 = at;
    }

    fn window_under(&self) -> usize {
        0
    }

    fn turn(&self, by: i32) -> bool {
        let mut at = self.at.lock().unwrap();
        at.0 = (at.0 - by * NOTCH / WHEEL_NOTCH).clamp(0, LENGTH - AREA.h);
        true
    }
}

struct Rig {
    window: LongWindow,
    page: Arc<Page>,
    panel: Actor,
    _host: Host,
    _stage: Stage,
}

impl Rig {
    fn new() -> Self {
        let stage = Stage::enter().unwrap();
        let host = Host::new().unwrap();
        let page = Arc::new(Page::default());
        let kit = Kit {
            workshop: Rc::new(Workshop::default()),
            source: page.clone(),
            preferences: Preferences {
                calm: true,
                ..Preferences::read()
            },
        };
        let part = Part {
            area: AREA,
            screen: PxRect::new(0, 0, 1024, 768),
            scale: Scale::ONE,
        };
        let window = LongWindow::open(kit, part).unwrap();
        let panel = stage.standing_at(window.panel.place()).unwrap();
        Self {
            window,
            page,
            panel,
            _host: host,
            _stage: stage,
        }
    }

    /// Clicks the button that says who scrolls.
    fn switch(&mut self) {
        let place = self.window.panel.place();
        self.panel.click(PxPoint::new(place.w - 230, place.h / 2));
        let time = double_click_time() + Duration::from_millis(30);
        assert_eq!(self.run(time), None);
    }

    fn roll_past_what_is_quickly_taken(&mut self) {
        self.switch();
        while self.window.panel.view.screens <= QUICKLY_TAKEN {
            assert_eq!(self.run(Duration::from_millis(50)), None);
        }
    }

    /// Lets it run for so long, or until it ends.
    fn run(&mut self, time: Duration) -> Option<Ended> {
        let end = Instant::now() + time;
        let mut ended = None;
        event_loop::run(|| {
            let now = Instant::now();
            let (over, next) = self.window.turn(now, &*self.page, &*self.page);
            ended = over;
            if over.is_some() || now >= end {
                return Next::Quit;
            }
            next.sooner(Next::WaitFor(end - now))
        });
        ended
    }

    fn check(self, rows: std::ops::RangeInclusive<i32>) {
        let (picture, part) = self.window.finish(&*self.page);
        let picture = picture.unwrap();
        assert_eq!(part.area, AREA);
        assert!(rows.contains(&picture.size().h), "{:?}", picture.size());
        for y in 0..picture.size().h {
            let is_right = (0..).zip(picture.row(y)).all(|(x, p)| *p == pixel(x, y));
            assert!(is_right, "row {y}");
        }
    }
}

#[test]
fn it_scrolls_to_the_end_by_itself_on_request() {
    let mut rig = Rig::new();
    let place = rig.window.panel.place();
    assert_eq!(place.intersect(AREA), None);
    rig.switch();
    assert!(rig.window.capture.mode().is_by_itself());
    assert_eq!(rig.run(Duration::from_secs(20)), Some(Ended::Done));
    rig.check(LENGTH..=LENGTH);
}

#[test]
fn it_follows_people_who_scroll() {
    let mut rig = Rig::new();
    assert_eq!(rig.run(Duration::from_millis(300)), None);
    assert_eq!(rig.window.capture.height(), AREA.h);
    let mut at = 0;
    while at < LENGTH - AREA.h {
        at = (at + AREA.h / 2).min(LENGTH - AREA.h);
        rig.page.go_to(at);
        assert_eq!(rig.run(Duration::from_millis(100)), None);
    }
    // It leaves the end to them, and says how far it is.
    assert_eq!(rig.run(Duration::from_millis(600)), None);
    let view = rig.window.panel.view;
    assert_eq!(view.mode, Mode::ByHand);
    assert_eq!(view.screens, long_panel::screens(LENGTH, AREA.h));
    rig.panel.key(ENTER);
    assert_eq!(rig.run(Duration::from_secs(1)), Some(Ended::Done));
    rig.check(LENGTH..=LENGTH);
}

#[test]
fn people_can_take_the_scrolling_back() {
    let mut rig = Rig::new();
    rig.switch();
    rig.run(Duration::from_millis(300));
    rig.switch();
    assert_eq!(rig.window.capture.mode(), Mode::ByHand);
    rig.run(Duration::from_millis(600));
    let so_far = rig.window.capture.height();
    assert!(so_far < LENGTH);
    rig.run(Duration::from_millis(600));
    assert_eq!(rig.window.capture.height(), so_far);
}

#[test]
fn a_second_click_neither_stops_it_nor_reaches_the_page() {
    let mut rig = Rig::new();
    rig.page.put_pointer(PxPoint::new(5, 5));
    let place = rig.window.panel.place();
    let button = PxPoint::new(place.w - 230, place.h / 2);
    rig.panel.click(button);
    assert_eq!(rig.run(Duration::from_millis(60)), None);
    assert_eq!(rig.window.panel.view.mode, Mode::Rolling);
    assert_eq!(rig.page.pointer(), PxPoint::new(5, 5));
    rig.panel.click(button);
    assert_eq!(rig.run(double_click_time()), None);
    assert!(rig.window.capture.mode().is_by_itself());
    assert_eq!(rig.page.pointer(), AREA.middle());
}

#[test]
fn enter_ends_it_with_what_is_there() {
    let mut rig = Rig::new();
    rig.switch();
    assert_eq!(rig.run(Duration::from_millis(700)), None);
    rig.panel.key(ENTER);
    assert_eq!(rig.run(Duration::from_secs(1)), Some(Ended::Done));
    rig.check(AREA.h..=LENGTH);
}

#[test]
fn esc_gives_it_up() {
    let mut rig = Rig::new();
    rig.panel.key(ESC);
    assert_eq!(rig.run(Duration::from_secs(1)), Some(Ended::Cancelled));
}

#[test]
fn what_took_a_while_is_not_thrown_away_without_a_question() {
    let mut rig = Rig::new();
    rig.roll_past_what_is_quickly_taken();
    rig.panel.key(ESC);
    assert_eq!(rig.run(Duration::from_millis(300)), None);
    assert!(rig.window.panel.view.is_asking);
    let so_far = rig.window.capture.height();
    // Nothing scrolls meanwhile, and Esc goes back to where it was.
    assert_eq!(rig.run(Duration::from_millis(500)), None);
    assert_eq!(rig.window.capture.height(), so_far);
    rig.panel.key(ESC);
    assert_eq!(rig.run(Duration::from_millis(30)), None);
    assert!(!rig.window.panel.view.is_asking);
    rig.panel.key(ESC);
    assert_eq!(rig.run(Duration::from_millis(30)), None);
    rig.panel.key(ENTER);
    assert_eq!(rig.run(Duration::from_secs(1)), Some(Ended::Done));
    rig.check(so_far..=LENGTH);
}

#[test]
fn people_can_throw_it_away_once_they_were_asked() {
    let mut rig = Rig::new();
    rig.roll_past_what_is_quickly_taken();
    rig.panel.key(ESC);
    assert_eq!(rig.run(Duration::from_millis(50)), None);
    let place = rig.window.panel.place();
    let at = PxPoint::new(place.w - 130, long_panel::SIZE.h as i32 / 2);
    rig.panel.click(at);
    assert_eq!(rig.run(Duration::from_secs(1)), Some(Ended::Cancelled));
}

#[test]
fn the_button_ends_it_before_anything_has_moved() {
    let mut rig = Rig::new();
    let place = rig.window.panel.place();
    let size = long_panel::SIZE;
    rig.panel
        .click(PxPoint::new(place.w - 130, size.h as i32 / 2));
    assert_eq!(rig.run(Duration::from_secs(1)), Some(Ended::Done));
    rig.check(AREA.h..=AREA.h);
}

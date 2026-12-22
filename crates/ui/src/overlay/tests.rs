//! Real windows on a stage that nobody sees, clicked as people do.

use std::{sync::Arc, time::Duration};

use application::ports::{Screen, ScreenSource, WindowFinder};
use platform::{
    preferences::Preferences,
    stage::{Actor, Stage},
};

use super::*;
use crate::{inbox::KeyPress, painter::Workshop};

const LEFT: PxRect = PxRect::new(0, 0, 1600, 900);
const RIGHT: PxRect = PxRect::new(1600, 0, 1200, 800);
/// It lies under the bar too.
const WINDOW: PxRect = PxRect::new(100, 10, 1400, 690);
const ENTER: u16 = 0x0D;
const TAB: u16 = 0x09;
const TAB_KEY: KeyPress = KeyPress {
    code: TAB,
    ctrl: false,
    alt: false,
    shift: false,
    repeat: false,
};

struct Desk;

impl ScreenSource for Desk {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        let screen = |place| Screen {
            place,
            scale: Scale::ONE,
        };
        Ok(vec![screen(LEFT), screen(RIGHT)])
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let pixels = vec![0xffff_ffff; place.size().area().unwrap()];
        Ok(Picture::new(place.size(), pixels)?)
    }
}

impl WindowFinder for Desk {
    fn windows(&self) -> Vec<PxRect> {
        vec![WINDOW]
    }
}

struct Rig {
    overlay: Overlay,
    left: Actor,
    right: Actor,
    _stage: Stage,
}

impl Rig {
    fn new(take: Take) -> Self {
        let stage = Stage::enter().unwrap();
        let kit = Kit {
            workshop: Rc::new(Workshop::default()),
            source: Arc::new(Desk),
            preferences: Preferences {
                dark: false,
                calm: true,
                high_contrast: false,
            },
        };
        let capture = Capture::start(&Desk, &Desk, PxPoint::new(300, 400)).unwrap();
        let mut overlay = Overlay::new(kit, capture, take);
        for (i, place) in [LEFT, RIGHT].into_iter().enumerate() {
            overlay.add(i, Desk.grab(place).unwrap()).unwrap();
        }
        let mut rig = Self {
            overlay,
            left: stage.standing_at(LEFT).unwrap(),
            right: stage.standing_at(RIGHT).unwrap(),
            _stage: stage,
        };
        assert_eq!(rig.turn(), None);
        rig
    }

    fn turn(&mut self) -> Option<OverlayEvent> {
        let event = self.overlay.events();
        self.overlay.tick(Instant::now()).unwrap();
        event
    }

    /// The middle of a button, on the desk.
    fn spot(&self, button: Button) -> PxPoint {
        let bar = self.overlay.bar.as_ref().unwrap();
        let (_, r) = bar.layout.buttons().find(|(b, _)| *b == button).unwrap();
        self.on_bar(r.centre())
    }

    fn on_bar(&self, p: DipPoint) -> PxPoint {
        let at = self.overlay.bar.as_ref().unwrap().glass.sprite.at.unwrap();
        PxPoint::new(at.x + p.x as i32, at.y + p.y as i32)
    }

    fn click(&mut self, button: Button) -> Option<OverlayEvent> {
        self.left.click(self.spot(button));
        self.turn()
    }
}

#[test]
fn one_click_goes_to_another_way_and_back_and_takes_nothing_yet() {
    let mut rig = Rig::new(Take::Seen);
    let before = rig.spot(Button::Cancel);
    for take in [Take::Long, Take::Long, Take::Video, Take::Seen] {
        assert_eq!(rig.click(Button::Take(take)), None);
        assert_eq!(rig.overlay.take(), take);
        assert!(rig.overlay.is_choosing());
    }
    for take in [Take::Long, Take::Video, Take::Seen, Take::Long] {
        rig.left.key(TAB);
        assert_eq!(rig.turn(), None);
        assert_eq!(rig.overlay.take(), take);
    }
    assert_eq!(rig.spot(Button::Cancel), before, "a button moved");
    // The way it is taken stays as chosen until something is chosen.
    rig.left.click(PxPoint::new(300, 400));
    assert_eq!(rig.turn(), Some(OverlayEvent::Chosen(WINDOW)));
    assert_eq!(rig.overlay.take(), Take::Long);
}

#[test]
fn the_buttons_do_what_the_keys_do() {
    let mut rig = Rig::new(Take::Seen);
    let whole = Some(OverlayEvent::Chosen(LEFT));
    assert_eq!(rig.click(Button::Whole), whole);
    rig.left.key(ENTER);
    assert_eq!(rig.turn(), whole);
    assert_eq!(rig.click(Button::Cancel), Some(OverlayEvent::Cancelled));
}

#[test]
fn a_wait_can_follow_every_way_to_take_a_picture() {
    let mut rig = Rig::new(Take::Seen);
    for (take, delay) in [
        (Take::Seen, Delay::Three),
        (Take::Long, Delay::Ten),
        (Take::Video, Delay::Five),
    ] {
        rig.click(Button::Take(take));
        let later = Some(OverlayEvent::Later(delay));
        assert_eq!(rig.click(Button::Later(delay)), later);
        assert_eq!(rig.overlay.take(), take);
    }
}

#[test]
fn a_press_that_leaves_the_button_does_nothing() {
    let mut rig = Rig::new(Take::Seen);
    let from = rig.spot(Button::Cancel);
    for to in [PxPoint::new(300, 400), rig.spot(Button::Whole)] {
        rig.left.drag(from, to);
        assert_eq!(rig.turn(), None);
        assert_eq!(rig.overlay.pressed, None);
    }
}

#[test]
fn a_click_on_the_bar_beside_its_buttons_takes_nothing() {
    let mut rig = Rig::new(Take::Seen);
    let gap = {
        let bar = rig.overlay.bar.as_ref().unwrap();
        let of = |b| bar.layout.buttons().find(|(c, _)| *c == b).unwrap().1;
        let (whole, cancel) = (of(Button::Whole), of(Button::Cancel));
        let x = f32::midpoint(whole.right(), cancel.x);
        rig.on_bar(DipPoint { x, y: 20.0 })
    };
    for at in [gap, rig.on_bar(DipPoint { x: 2.0, y: 2.0 })] {
        rig.left.click(at);
        assert_eq!(rig.turn(), None);
        assert!(rig.overlay.is_choosing() && !rig.overlay.pressed_bar);
    }
    // What comes after that is a choice again.
    rig.left.click(PxPoint::new(300, 400));
    assert_eq!(rig.turn(), Some(OverlayEvent::Chosen(WINDOW)));
}

#[test]
fn something_that_comes_in_between_lets_go_of_the_button() {
    let mut rig = Rig::new(Take::Seen);
    let at = rig.spot(Button::Cancel);
    for between in [Input::Interrupted, Input::Key(TAB_KEY)] {
        rig.overlay.inputs.put(Input::Press(at));
        rig.overlay.inputs.put(between);
        assert_eq!(rig.turn(), None);
    }
    assert_eq!(rig.overlay.take(), Take::Long);
    rig.overlay.inputs.put(Input::Interrupted);
    rig.overlay.inputs.put(Input::Release(at));
    assert_eq!(rig.turn(), None);
    assert!(rig.overlay.is_choosing());
}

#[test]
fn the_frame_shows_the_whole_screen_before_people_click_that() {
    let mut rig = Rig::new(Take::Seen);
    assert_eq!(rig.overlay.hole, WINDOW);
    for (button, hole) in [(Button::Whole, LEFT), (Button::Cancel, WINDOW)] {
        rig.overlay.inputs.put(Input::Move(rig.spot(button)));
        rig.turn();
        assert_eq!(rig.overlay.hole, hole);
        assert!(rig.overlay.is_on_bar());
    }
}

#[test]
fn dashes_that_run_under_the_bar_do_not_draw_it_again() {
    let mut rig = Rig::new(Take::Seen);
    let look = rig.overlay.painted.unwrap();
    let place = rig.on_bar(DipPoint::default());
    let mut damage = vec![PxRect::new(place.x, place.y, 9, 9)];
    let step = |rig: &mut Rig, look: &Look, damage: &mut Vec<PxRect>| {
        rig.overlay.step_bar(look, Instant::now(), true, damage)
    };
    step(&mut rig, &look, &mut damage).unwrap();
    assert_eq!(damage.len(), 1);
    let moved = Look { hole: LEFT, ..look };
    step(&mut rig, &moved, &mut damage).unwrap();
    assert_eq!(damage.len(), 2);
}

#[test]
fn people_can_start_to_drag_on_the_bar_between_its_buttons() {
    let mut rig = Rig::new(Take::Seen);
    let from = rig.on_bar(DipPoint { x: 2.0, y: 2.0 });
    let to = PxPoint::new(from.x + 300, from.y + 200);
    rig.left.drag(from, to);
    let chosen = PxRect::covering(from, to);
    assert_eq!(rig.turn(), Some(OverlayEvent::Chosen(chosen)));
}

#[test]
fn the_second_click_on_the_button_that_opened_this_goes_nowhere() {
    let mut rig = Rig::new(Take::Seen);
    rig.overlay.deaf_until = Some(Instant::now() + Duration::from_secs(60));
    assert_eq!(rig.click(Button::Cancel), None);
    rig.overlay.deaf_until = None;
    assert_eq!(rig.click(Button::Cancel), Some(OverlayEvent::Cancelled));
}

#[test]
fn the_bar_goes_along_to_the_screen_with_the_pointer_and_away_while_dragging() {
    let mut rig = Rig::new(Take::Seen);
    let place = |rig: &Rig| rig.overlay.bar.as_ref().map(|b| b.glass.home);
    assert_eq!(place(&rig), Some(0));
    let move_to = |rig: &Rig, x, y| rig.overlay.inputs.put(Input::Move(PxPoint::new(x, y)));
    move_to(&rig, 1900, 500);
    rig.turn();
    assert_eq!(place(&rig), Some(1));
    let whole = rig.spot(Button::Whole);
    rig.right.click(PxPoint::new(whole.x - RIGHT.x, whole.y));
    assert_eq!(rig.turn(), Some(OverlayEvent::Chosen(RIGHT)));

    rig.overlay
        .inputs
        .put(Input::Press(PxPoint::new(1900, 500)));
    move_to(&rig, 2000, 600);
    rig.turn();
    assert_eq!(place(&rig), None);
    // Nothing worth taking, so choosing goes on, with the bar.
    move_to(&rig, 1900, 500);
    let end = Input::Release(PxPoint::new(1900, 500));
    rig.overlay.inputs.put(end);
    assert_eq!(rig.turn(), None);
    assert_eq!(place(&rig), Some(1));
}

#[test]
fn the_magnifier_gives_way_to_the_buttons() {
    let mut rig = Rig::new(Take::Seen);
    assert!(rig.overlay.lens.is_some());
    rig.overlay
        .inputs
        .put(Input::Move(rig.spot(Button::Take(Take::Long))));
    rig.turn();
    assert!(rig.overlay.lens.is_none());
    rig.overlay.inputs.put(Input::Move(PxPoint::new(300, 400)));
    rig.turn();
    assert!(rig.overlay.lens.is_some());
}

#[test]
fn a_hop_starts_and_ends_exactly() {
    let (a, b) = (PxRect::new(-5, 3, 10, 10), PxRect::new(100, -50, 33, 7));
    assert_eq!((between(a, b, 0.0), between(a, b, 1.0)), (a, b));
}

#[test]
fn growing_keeps_the_middle() {
    let r = PxRect::new(100, 100, 200, 100);
    assert_eq!(grown(r, 1.0), r);
    assert_eq!(grown(r, 1.1), PxRect::new(90, 95, 220, 110));
}

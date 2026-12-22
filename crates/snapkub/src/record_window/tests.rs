use std::{cell::RefCell, rc::Rc, sync::Arc};

use application::ports::{Screen, ScreenSource};
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    picture::Picture,
};
use platform::{
    event_loop,
    host::Host,
    recording::News,
    screens::Desk,
    stage::{Actor, Stage as Theatre},
};
use ui::painter::Workshop;

use super::*;
use crate::filming::set::{self, Set};

const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;
const AREA: PxRect = PxRect::new(200, 150, 400, 300);
const SCREEN: PxRect = PxRect::new(0, 0, 1024, 768);

/// Screens with nothing on them.
struct Plain;

impl ScreenSource for Plain {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let count = (place.w * place.h) as usize;
        Ok(Picture::new(place.size(), vec![0xffe0_e0e0; count])?)
    }
}

struct Rig {
    window: RecordWindow,
    set: Rc<RefCell<Set>>,
    panel: Actor,
    _host: Host,
    _stage: Theatre,
}

impl Rig {
    fn new(area: PxRect) -> Self {
        Self::on(|| (area, SCREEN))
    }

    /// Asks for the place only when the screens are counted as the app counts them.
    fn on(place: impl Fn() -> (PxRect, PxRect)) -> Self {
        let stage = Theatre::enter().unwrap();
        let host = Host::new().unwrap();
        let kit = Kit {
            workshop: Rc::new(Workshop::default()),
            source: Arc::new(Plain),
            preferences: Preferences {
                calm: true,
                ..Preferences::read()
            },
        };
        let (area, screen) = place();
        let part = Part {
            area,
            screen,
            scale: Scale::ONE,
        };
        let (camera, set) = set::camera();
        let hotkey = Some("PrtScn".to_owned());
        let sound = Sound::default();
        let window = RecordWindow::open(kit, part, sound, hotkey, camera, host.waker()).unwrap();
        let panel = stage.standing_at(window.panel.place()).unwrap();
        Self {
            window,
            set,
            panel,
            _host: host,
            _stage: stage,
        }
    }

    /// Lets it run for so long, and gathers what it says.
    fn run(&mut self, millis: u64) -> Vec<Told> {
        let end = Instant::now() + Duration::from_millis(millis);
        let mut all = Vec::new();
        event_loop::run(|| {
            let now = Instant::now();
            let (told, next) = self.window.turn(now);
            let is_over = told == Some(Told::Over);
            all.extend(told);
            if is_over || now >= end {
                return Next::Quit;
            }
            next.sooner(Next::WaitFor(end - now))
        });
        all
    }

    /// Clicks like somebody who has looked at the button first.
    fn press(&mut self, command: RecordCommand) -> Vec<Told> {
        let look = double_click_time().as_millis() as u64 + 30;
        let mut told = self.run(look);
        self.click(command);
        told.extend(self.run(50));
        told
    }

    fn click(&self, command: RecordCommand) {
        let controls = self.window.panel.view.controls();
        let button = controls.iter().find(|c| c.command == command).unwrap();
        let at = button.place.centre();
        self.panel.click(PxPoint::new(at.x as i32, at.y as i32));
    }

    fn stage(&self) -> &Stage {
        &self.window.panel.view.stage
    }

    fn hears(&mut self, news: News) -> Vec<Told> {
        self.set.borrow_mut().news.push_back(news);
        self.run(30)
    }
}

#[test]
fn a_video_from_the_first_click_to_the_last() {
    let mut rig = Rig::new(AREA);
    assert!(rig.window.has_keys && rig.window.ring.is_some());
    rig.press(RecordCommand::Microphone);
    assert_eq!(
        rig.window.sound(),
        Sound {
            computer: false,
            microphone: true
        }
    );
    let wide = rig.window.panel.place();
    rig.press(RecordCommand::Begin);
    assert_eq!(*rig.stage(), Stage::Counting(3));
    // Whoever types while it counts and records does so in another program.
    assert!(!rig.window.has_keys);
    let narrow = rig.window.panel.place();
    assert!(narrow.w < wide.w && narrow.intersect(AREA).is_none());
    assert!((narrow.middle().x - wide.middle().x).abs() <= 1);
    // The second half of a double click does not stop what the first one began.
    rig.click(RecordCommand::Cancel);
    rig.run(50);
    assert_eq!(*rig.stage(), Stage::Counting(3));
    rig.run(3_000);
    assert_eq!(*rig.stage(), Stage::Starting);
    let asked = rig.set.borrow().asked.clone();
    assert!(
        matches!(asked[..], [ask] if ask.area == AREA && ask.microphone && !ask.computer_sound)
    );
    rig.hears(News::Started);
    assert_eq!(*rig.stage(), Stage::Rolling(0));
    rig.run(1_050);
    assert_eq!(*rig.stage(), Stage::Rolling(1));
    assert!(rig.window.ring.is_some() && rig.window.is_busy());
    rig.press(RecordCommand::Stop);
    assert_eq!(*rig.stage(), Stage::Saving);
    assert!(rig.window.ring.is_none());
    let file = PathBuf::from("Z:/nowhere/film.mp4");
    let told = rig.hears(News::Ended(Ok(set::recorded(file.clone()))));
    assert_eq!(told, [Told::Made(file)]);
    rig.window.show_copied(true);
    rig.run(20);
    let done = |note| Stage::Done {
        seconds: 5,
        note,
        is_copied: true,
    };
    assert_eq!(*rig.stage(), done(None));
    // Somebody has moved the file meanwhile.
    assert_eq!(rig.press(RecordCommand::Delete), []);
    assert_eq!(*rig.stage(), done(Some(words::FILE_GONE)));
    assert_eq!(rig.press(RecordCommand::Close), [Told::Over]);
}

#[test]
fn the_keys_begin_it_and_leave_it() {
    let mut rig = Rig::new(AREA);
    rig.panel.key(ENTER);
    rig.run(30);
    assert_eq!(*rig.stage(), Stage::Counting(3));
    rig.window.stop();
    rig.run(30);
    assert_eq!(*rig.stage(), Stage::Ready(None));
    assert!(rig.window.has_keys);
    rig.window.leave_keys_to_others(true);
    rig.run(30);
    assert!(!rig.window.has_keys);
    rig.window.leave_keys_to_others(false);
    rig.run(30);
    rig.panel.key(ESC);
    assert_eq!(rig.run(500), [Told::Over]);
}

#[test]
fn trouble_leaves_everything_ready_for_another_try() {
    let mut rig = Rig::new(AREA);
    rig.press(RecordCommand::Microphone);
    rig.press(RecordCommand::Begin);
    rig.run(3_000);
    rig.hears(News::Ended(Err(Trouble::NoMicrophone)));
    assert_eq!(*rig.stage(), Stage::Ready(Some(words::NO_MICROPHONE)));
    assert_eq!(rig.window.sound(), Sound::default());
    rig.run(30);
    assert!(!rig.window.panel.view.microphone.is_on());
    let place = rig.window.panel.place();
    assert_eq!(place.intersect(SCREEN), Some(place));
    assert!(rig.window.ring.is_some());
}

#[test]
fn a_video_that_was_lost_takes_no_keys_and_shows_the_place_again() {
    let mut rig = Rig::new(AREA);
    rig.press(RecordCommand::Begin);
    rig.run(3_000);
    rig.hears(News::Started);
    rig.press(RecordCommand::Stop);
    assert!(rig.window.ring.is_none() && !rig.window.has_failed());
    rig.hears(News::Ended(Err(Trouble::CannotWrite)));
    assert!(rig.window.has_failed() && rig.window.ring.is_some());
    // Enter belongs to the program where people type by now.
    assert!(!rig.window.has_keys);
    rig.press(RecordCommand::Begin);
    assert_eq!(*rig.stage(), Stage::Counting(3));
}

#[test]
fn a_place_that_was_only_chosen_goes_with_its_screen() {
    let mut rig = Rig::new(AREA);
    rig.window.screens_changed();
    assert_eq!(rig.run(500), [Told::Over]);
}

#[test]
fn a_video_of_the_whole_screen_has_its_panel_on_it() {
    let rig = Rig::on(|| {
        let screen = Desk.screens().unwrap()[0].place;
        (screen, screen)
    });
    let screen = rig.window.filming.ask.area;
    let place = rig.window.panel.place();
    assert_eq!(place.intersect(screen), Some(place));
}

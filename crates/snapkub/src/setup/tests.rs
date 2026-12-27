//! Whole installations, in a folder and a registry key of their own, on a stage where nobody sees the
//! window.

use std::{cell::Cell, fs, os::windows::fs::OpenOptionsExt, process::id};

use application::ports::Screen;
use domain::{
    geometry::{PxPoint, PxRect},
    picture::Picture,
};
use platform::{
    host::{Host, HostEvent},
    screens::Desk,
    stage::{self, Stage as Theatre},
};
use ui::panel::Kind;

use super::*;

struct Grey;

impl ScreenSource for Grey {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let count = (place.w * place.h) as usize;
        Ok(Picture::new(place.size(), vec![0xffe0_e0e0; count])?)
    }
}

/// Nobody may look at the screen.
struct Blind;

impl ScreenSource for Blind {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, _: PxRect) -> Result<Picture, PortError> {
        Err(PortError::BadPicture)
    }
}

struct Moved(Cell<Option<bool>>);

impl SnippingToolSwitch for Moved {
    fn is_on(&self) -> bool {
        self.0.get().unwrap_or_default()
    }

    fn set(&self, on: bool) -> Result<(), PortError> {
        self.0.set(Some(on));
        Ok(())
    }
}

struct Rig {
    window: Option<SetupWindow>,
    places: Places,
    folder: PathBuf,
    key: String,
    source: Arc<dyn ScreenSource>,
    theatre: Theatre,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.window = None;
        stage::forget_registry_key(&self.key);
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Rig {
    fn new(name: &str) -> Self {
        Self::in_front_of(Arc::new(Grey), name)
    }

    fn in_front_of(source: Arc<dyn ScreenSource>, name: &str) -> Self {
        let theatre = Theatre::enter().unwrap();
        let folder = std::env::temp_dir().join(format!("snapkub-setup-{name}-{}", id()));
        fs::create_dir(&folder).unwrap();
        let key = format!(r"{}{name}-{}", stage::TEST_KEYS, id());
        let mut rig = Self {
            window: None,
            places: Places::inside(&folder, &key),
            folder,
            key,
            source,
            theatre,
        };
        rig.open(Errand::Install);
        rig
    }

    fn open(&mut self, errand: Errand) {
        self.window = None;
        let kit = Kit {
            workshop: Rc::new(Workshop::default()),
            source: self.source.clone(),
            preferences: Preferences {
                dark: false,
                calm: true,
                high_contrast: false,
            },
        };
        self.window = Some(SetupWindow::open(errand, self.places.clone(), kit).unwrap());
        self.run(40);
    }

    fn window(&self) -> &SetupWindow {
        self.window.as_ref().unwrap()
    }

    fn page(&self) -> &SetupPage {
        &self.window().panel.view
    }

    fn run(&mut self, millis: u64) {
        let window = self.window.as_mut().unwrap();
        let end = Instant::now() + Duration::from_millis(millis);
        event_loop::run(|| {
            let next = window.turn(Instant::now());
            if Instant::now() < end {
                next.sooner(Next::WaitFor(Duration::from_millis(5)))
            } else {
                Next::Quit
            }
        });
    }

    fn until(&mut self, is_so: impl Fn(&SetupWindow) -> bool) {
        let since = Instant::now();
        while !is_so(self.window()) {
            let step = self.page().step;
            assert!(since.elapsed() < Duration::from_secs(20), "still {step:?}");
            self.run(20);
        }
    }

    fn press(&mut self, command: SetupCommand) {
        let panel = &self.window().panel;
        let controls = panel.view.controls();
        let button = controls.iter().find(|c| c.command == command).unwrap();
        assert_ne!(button.kind, Kind::Off);
        let middle: PxPoint = panel.scale().rect_px(button.place).middle();
        self.theatre.listed().unwrap().click(middle);
        self.run(40);
    }
}

#[test]
fn people_can_install_and_remove_where_nobody_may_look_at_the_screen() {
    let mut rig = Rig::in_front_of(Arc::new(Blind), "blind");
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
    assert!(rig.places.program().exists() && rig.window().went_well);
    rig.open(Errand::Uninstall);
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
    assert!(install::installed(&rig.places).is_none());
}

#[test]
fn the_window_installs_updates_and_removes() {
    let mut rig = Rig::new("whole");
    assert_eq!(rig.page().standing, Standing::Nothing);
    rig.press(SetupCommand::ToggleIcon);
    rig.press(SetupCommand::ToggleAutostart);
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
    let program = rig.places.program();
    assert!(program.exists() && rig.window().went_well);
    let there = install::installed(&rig.places).unwrap();
    assert_eq!(there.version, VERSION);
    assert!(!there.desktop_icon && there.starts_with_windows);

    // What people chose the last time is there again.
    rig.open(Errand::Install);
    assert_eq!(rig.page().standing, Standing::Same);
    assert!(!rig.page().desktop_icon.is_on() && rig.page().autostart.is_on());
    rig.press(SetupCommand::ToggleIcon);
    assert!(rig.page().desktop_icon.is_on());
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
    assert!(install::installed(&rig.places).unwrap().desktop_icon);

    // Somebody took the program away before it could be opened.
    fs::remove_file(&program).unwrap();
    rig.press(SetupCommand::Go);
    assert_eq!(rig.page().step, Step::Failed(Reason::CannotOpen));

    rig.open(Errand::Uninstall);
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
    assert!(!rig.places.app_folder().exists());
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.is_closed());
}

#[test]
fn the_app_is_asked_to_end_and_never_made_to() {
    let mut rig = Rig::new("asks");
    let app = Host::new().unwrap();
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Waiting);
    let asked = || std::iter::from_fn(|| app.next_event()).collect::<Vec<_>>();
    assert!(asked().contains(&HostEvent::AskedToClose));
    assert!(!rig.places.program().exists());

    // The app asked people something, and they stayed. The button asks once more.
    rig.press(SetupCommand::Go);
    assert_eq!(rig.page().step, Step::Busy);
    rig.run(40);
    assert!(asked().contains(&HostEvent::AskedToClose));
    rig.until(|w| w.panel.view.step == Step::Waiting);

    // Then they let it end, and the work goes on by itself.
    drop(app);
    rig.until(|w| w.panel.view.step == Step::Done);
    assert!(rig.places.program().exists());
}

#[test]
fn a_file_that_is_held_is_tried_again_for_a_while_and_then_people_hear_of_it() {
    let mut rig = Rig::new("held");
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
    let only_reading = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(rig.places.program());
    let held = only_reading.unwrap();
    rig.open(Errand::Uninstall);
    rig.press(SetupCommand::Go);
    rig.run(600);
    assert_eq!(rig.page().step, Step::Busy);
    let now = Instant::now();
    let window = rig.window.as_mut().unwrap();
    if let Stage::Held { until, .. } | Stage::Working { until, .. } = &mut window.stage {
        *until = now;
    }
    rig.until(|w| w.panel.view.step == Step::Failed(Reason::InUse));
    assert!(install::installed(&rig.places).is_some());
    drop(held);
    rig.press(SetupCommand::Go);
    rig.until(|w| w.panel.view.step == Step::Done);
}

#[test]
fn print_screen_opens_snipping_tool_again_when_the_app_had_stopped_that() {
    let rig = Rig::new("key");
    let file = JsonFile::new(rig.places.settings_file());
    let mut settings = file.load();
    let switch = Moved(Cell::new(None));
    file.save(&settings).unwrap();
    assert!(matches!(
        take_away(&rig.places, false, &switch),
        Outcome::Removed
    ));
    assert_eq!(switch.0.get(), None);

    for forgets in [false, true] {
        settings.took_print_screen = true;
        file.save(&settings).unwrap();
        switch.0.set(None);
        take_away(&rig.places, forgets, &switch);
        assert_eq!(switch.0.get(), Some(true));
        assert!(!file.load().took_print_screen);
        assert_eq!(rig.places.settings_file().exists(), !forgets);
    }
}

#[test]
fn nothing_stops_the_work_halfway() {
    let mut rig = Rig::new("busy");
    rig.window.as_mut().unwrap().show(Step::Busy);
    rig.theatre.listed().unwrap().close();
    rig.run(40);
    assert!(!rig.window().panel.is_closing());
    rig.window.as_mut().unwrap().show(Step::Ready);
    rig.theatre.listed().unwrap().close();
    rig.until(|w| w.panel.is_closed());
}

#[test]
fn the_file_name_and_the_flags_say_what_to_do() {
    let says = |name: &str, flag: &str, after: &str| {
        errand(Path::new(name), OsStr::new(flag), OsStr::new(after))
    };
    let install = Some(Errand::Install);
    for name in [
        "SnapKub-Setup-0.2.0.exe",
        r"C:\a\snapkub setup (1).exe",
        "SETUP.exe",
    ] {
        assert_eq!(says(name, "", ""), install, "{name}");
    }
    assert_eq!(says(r"C:\setup\SnapKub.exe", "", ""), None);
    assert_eq!(says("SnapKub.exe", "--install", ""), install);
    assert_eq!(says("SnapKub.exe", "--nonsense", ""), None);
    let uninstall = Some(Errand::Uninstall);
    assert_eq!(says("SnapKub.exe", "--uninstall", ""), uninstall);
    let finish = |forgets| Some(Errand::Finish { forgets });
    let flag = install::FINISH_FLAG;
    assert_eq!(says("SnapKub.exe", flag, ""), finish(false));
    let forget = install::FORGET_SETTINGS_FLAG;
    assert_eq!(says("SnapKub.exe", flag, forget), finish(true));
}

#[test]
fn versions_are_compared_by_their_numbers() {
    let numbers: Vec<u32> = VERSION.split('.').map(|n| n.parse().unwrap()).collect();
    let [major, minor, patch] = numbers[..] else {
        unreachable!()
    };
    // The last number that is not zero, one less. What comes after it does not matter.
    let older = match (minor, patch) {
        (0, 0) => format!("{}.999.999", major - 1),
        (_, 0) => format!("{major}.{}.999", minor - 1),
        _ => format!("{major}.{minor}.{}", patch - 1),
    };
    assert_eq!(standing(&older), Standing::Older(older.clone()));
    let newer = format!("{major}.{}.0", minor + 10);
    assert_eq!(standing(&newer), Standing::Newer(newer.clone()));
    assert_eq!(standing(VERSION), Standing::Same);
    assert_eq!(
        standing(&format!("{major}.{minor}.{patch}.0")),
        Standing::Same
    );
}

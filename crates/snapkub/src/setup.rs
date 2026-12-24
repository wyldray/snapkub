//! Puts the app on the computer and takes it away, with one window for each. It is the same program as
//! the app, so the file that people get is not larger than the app.

use std::{
    cmp::Ordering,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::ExitCode,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use application::{
    change_settings::give_print_screen_back,
    ports::{PortError, Screen, ScreenSource, SettingsStore, SnippingToolSwitch},
};
use domain::{geometry::PxRect, picture::Picture};
use platform::{
    event_loop::{self, Next},
    host,
    install::{self, Places, Problem, Release, Removal, Wishes},
    instance::OnlyOne,
    preferences::Preferences,
    settings_store::JsonFile,
    shell,
    snipping_tool::PrintScreenSwitch,
};
use ui::{
    painter::Workshop,
    panel::{Kit, Panel, PanelEvent, Stand, View},
    setup_page::{Reason, SetupCommand, SetupPage, Standing, Step, Work},
    strings::{self, setup as words},
    switch::Switch,
};

use crate::placing;

/// Shows the window that installs, whatever the file is called.
const INSTALL_FLAG: &str = "--install";
/// A file with this in its name installs when it is opened.
const SETUP: &str = "setup";
/// Only one window puts in or takes away at a time.
const RUNNING: &str = "SnapKub.Setup";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// About the colour of the window itself, light and dark.
const PAPER: u32 = 0xffff_ffff;
const DARK_PAPER: u32 = 0xff20_1a17;
/// Made by `release/pack.ps1`. See `build/main.rs`.
const LICENCES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/LICENSES.txt"));

/// How long the app may take to end before people are told that it is in the way.
const QUIET: Duration = Duration::from_millis(900);
const LOOK_AGAIN: Duration = Duration::from_millis(80);
const STARTER_ENDS: Duration = Duration::from_secs(5);
/// The program file is still held for a moment after the app has ended.
const LET_GO: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errand {
    Install,
    Uninstall,
    /// The copy that `Uninstall` started goes on where the installed program could not.
    Finish {
        forgets: bool,
    },
}

/// What the program was started for, if it is this.
pub fn errand(program: &Path, flag: &OsStr, after_flag: &OsStr) -> Option<Errand> {
    let name = program.file_stem().unwrap_or_default().to_string_lossy();
    match flag.to_str() {
        Some(install::FINISH_FLAG) => Some(Errand::Finish {
            forgets: after_flag == install::FORGET_SETTINGS_FLAG,
        }),
        Some(install::UNINSTALL_FLAG) => Some(Errand::Uninstall),
        Some(INSTALL_FLAG) => Some(Errand::Install),
        _ if name.to_lowercase().contains(SETUP) => Some(Errand::Install),
        _ => None,
    }
}

/// The whole life of the process that runs an errand. `source` is what shows through the window.
pub fn run(errand: Errand, places: Places, source: Arc<dyn ScreenSource>) -> ExitCode {
    let is_copy = matches!(errand, Errand::Finish { .. });
    // The one that started this copy is just ending. Whoever is there after that is putting the app in
    // again, and this would take it away from under them.
    let patience = if is_copy {
        STARTER_ENDS
    } else {
        Duration::ZERO
    };
    let Some(_only) = claimed(patience) else {
        shell::alert(strings::APP, words::ALREADY_OPEN);
        if is_copy {
            install::leave_nothing_behind();
        }
        return ExitCode::SUCCESS;
    };
    let kit = Kit {
        workshop: Rc::new(Workshop::default()),
        source,
        preferences: Preferences::read(),
    };
    let done = match SetupWindow::open(errand, places.clone(), kit) {
        Ok(mut window) => {
            event_loop::run(|| window.turn(Instant::now()));
            window.went_well
        }
        // Without a window the copy still has to finish what people asked for.
        Err(_) => match errand {
            Errand::Finish { forgets } => install::finish_uninstall(&places, forgets).is_ok(),
            Errand::Install | Errand::Uninstall => {
                shell::alert(strings::APP, words::CANNOT_SHOW);
                false
            }
        },
    };
    if is_copy {
        install::leave_nothing_behind();
    }
    if done {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The right to be the only one that puts in or takes away, as soon as it is free.
fn claimed(patience: Duration) -> Option<OnlyOne> {
    let since = Instant::now();
    loop {
        let only = OnlyOne::claim(RUNNING);
        if only.is_some() || since.elapsed() >= patience {
            return only;
        }
        thread::sleep(LOOK_AGAIN);
    }
}

/// How a piece of work ended.
#[derive(Debug)]
enum Outcome {
    Installed(PathBuf),
    Removed,
    /// A copy goes on after this process.
    HandedOver,
    Failed(Problem),
}

/// The desk behind the window, or plain paper where nobody may look at it. People have to be able to put
/// the app in, and to take it away, on such a computer too.
struct DeskOrPaper {
    desk: Arc<dyn ScreenSource>,
    paper: u32,
}

impl ScreenSource for DeskOrPaper {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        self.desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        self.desk.grab(place).or_else(|_| {
            let count = place.size().area().ok_or(PortError::BadPicture)?;
            Ok(Picture::new(place.size(), vec![self.paper; count])?)
        })
    }
}

enum Stage {
    /// Waits for people.
    Still,
    /// The app was asked to end at this time.
    Ending(Instant),
    /// The work is done on a thread of its own. Until then a file may be held by a program that is just
    /// ending.
    Working {
        outcome: Receiver<Outcome>,
        until: Instant,
    },
    /// The file was held. Tries again after this moment.
    Held { again: Instant, until: Instant },
}

struct SetupWindow {
    panel: Panel<SetupPage>,
    errand: Errand,
    places: Places,
    stage: Stage,
    /// Where the app was installed.
    program: Option<PathBuf>,
    went_well: bool,
    calm: bool,
}

impl SetupWindow {
    fn open(errand: Errand, places: Places, mut kit: Kit) -> Result<Self, PortError> {
        kit.source = Arc::new(DeskOrPaper {
            desk: kit.source,
            paper: if kit.preferences.dark {
                DARK_PAPER
            } else {
                PAPER
            },
        });
        let there = install::installed(&places);
        let work = match errand {
            Errand::Install => Work::Install,
            Errand::Uninstall | Errand::Finish { .. } => Work::Uninstall,
        };
        let page = SetupPage {
            work,
            step: Step::Ready,
            version: VERSION,
            standing: there
                .as_ref()
                .map_or(Standing::Nothing, |there| standing(&there.version)),
            folder: places.app_folder().display().to_string(),
            desktop_icon: Switch::new(there.as_ref().is_none_or(|there| there.desktop_icon)),
            autostart: Switch::new(install::starts_with_windows(&places)),
            forgets: Switch::new(false),
        };
        let calm = kit.preferences.calm;
        let stand = Stand {
            listed: true,
            ..placing::in_the_middle(page.size()).ok_or(PortError::BadPicture)?
        };
        let mut window = Self {
            panel: Panel::open(page, kit, stand)?,
            errand,
            places,
            stage: Stage::Still,
            program: None,
            went_well: false,
            calm,
        };
        if matches!(errand, Errand::Finish { .. }) {
            window.work(Instant::now());
        }
        Ok(window)
    }

    fn turn(&mut self, now: Instant) -> Next {
        for event in self.panel.events() {
            self.react(event, now);
        }
        let mut next = self.go_on(now);
        let page = &mut self.panel.view;
        let switches = [
            &mut page.desktop_icon,
            &mut page.autostart,
            &mut page.forgets,
        ];
        let moved = switches.map(|switch| switch.step(now, self.calm));
        if moved.contains(&true) {
            next = Next::Frame;
            self.redraw();
        }
        next = next.sooner(self.panel.tick(now));
        if self.panel.is_closed() {
            Next::Quit
        } else {
            next
        }
    }

    fn react(&mut self, event: PanelEvent<SetupCommand>, now: Instant) {
        let is_busy = self.panel.view.step == Step::Busy;
        let page = &mut self.panel.view;
        let turn = |switch: &mut Switch| switch.turn(!switch.is_on());
        match event {
            // Half an installation is worse than a second of patience.
            _ if is_busy => {}
            PanelEvent::Dismissed
            | PanelEvent::Closed
            | PanelEvent::Chosen(SetupCommand::Close) => self.panel.close(),
            PanelEvent::Chosen(SetupCommand::Go) => self.go(now),
            PanelEvent::Chosen(SetupCommand::ToggleIcon) => turn(&mut page.desktop_icon),
            PanelEvent::Chosen(SetupCommand::ToggleAutostart) => turn(&mut page.autostart),
            PanelEvent::Chosen(SetupCommand::ToggleForget) => turn(&mut page.forgets),
            _ => {}
        }
    }

    /// The large button.
    fn go(&mut self, now: Instant) {
        let page = &self.panel.view;
        match (page.work, page.step) {
            (Work::Install, Step::Done | Step::Failed(Reason::CannotOpen)) => self.open_app(),
            (Work::Uninstall, Step::Done | Step::Failed(Reason::LeftOver)) => self.panel.close(),
            _ if host::ask_running_copy_to_end() => {
                self.stage = Stage::Ending(now);
                self.show(Step::Busy);
            }
            _ => self.work(now),
        }
    }

    fn open_app(&mut self) {
        let program = self.program.clone();
        let program = program.unwrap_or_else(|| self.places.program());
        if install::start(&program).is_ok() {
            self.panel.close();
        } else {
            self.show(Step::Failed(Reason::CannotOpen));
        }
    }

    fn work(&mut self, now: Instant) {
        self.begin(now + LET_GO);
    }

    fn begin(&mut self, until: Instant) {
        let (places, errand) = (self.places.clone(), self.errand);
        let page = &self.panel.view;
        let wishes = Wishes {
            desktop_icon: page.desktop_icon.is_on(),
            starts_with_windows: page.autostart.is_on(),
        };
        let forgets = page.forgets.is_on();
        let (send, outcome) = channel();
        let act = move || {
            let _ = send.send(match errand {
                Errand::Install => put_in(&places, wishes),
                Errand::Uninstall => take_away(&places, forgets, &PrintScreenSwitch::of_windows()),
                Errand::Finish { forgets } => install::finish_uninstall(&places, forgets)
                    .map_or_else(Outcome::Failed, |()| Outcome::Removed),
            });
        };
        let thread = thread::Builder::new().name("setup".to_owned());
        if thread.spawn(act).is_ok() {
            self.stage = Stage::Working { outcome, until };
            self.show(Step::Busy);
        } else {
            self.stage = Stage::Still;
            self.show(Step::Failed(Reason::Refused));
        }
    }

    /// Looks how far things are.
    fn go_on(&mut self, now: Instant) -> Next {
        match &self.stage {
            Stage::Still => return Next::Wait,
            Stage::Ending(_) if !host::is_there_a_running_copy() => self.work(now),
            Stage::Ending(since) => {
                let is_late = now.saturating_duration_since(*since) > QUIET;
                if is_late && self.panel.view.step != Step::Waiting {
                    self.show(Step::Waiting);
                }
            }
            Stage::Held { again, until } => {
                if now >= *again {
                    self.begin(*until);
                }
            }
            Stage::Working { outcome, until } => match outcome.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.fail(Reason::Refused),
                Ok(Outcome::Failed(Problem::InUse)) if now < *until => {
                    self.stage = Stage::Held {
                        again: now + LOOK_AGAIN,
                        until: *until,
                    };
                }
                Ok(outcome) => self.take(outcome),
            },
        }
        Next::WaitFor(LOOK_AGAIN)
    }

    fn take(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Installed(program) => {
                self.program = Some(program);
                self.succeed();
            }
            Outcome::Removed => self.succeed(),
            // The copy shows how it ends. It waits until this program is gone.
            Outcome::HandedOver => {
                self.went_well = true;
                self.stage = Stage::Still;
                self.panel.close();
            }
            Outcome::Failed(Problem::InUse) => self.fail(Reason::InUse),
            // Once it is no longer in Windows' list, trying again is not possible.
            Outcome::Failed(Problem::Failed(_)) => {
                let is_there = install::installed(&self.places).is_some();
                let is_removal = self.panel.view.work == Work::Uninstall;
                self.fail(if is_removal && !is_there {
                    Reason::LeftOver
                } else {
                    Reason::Refused
                });
            }
        }
    }

    fn succeed(&mut self) {
        self.went_well = true;
        self.stage = Stage::Still;
        self.show(Step::Done);
    }

    fn fail(&mut self, reason: Reason) {
        self.stage = Stage::Still;
        self.show(Step::Failed(reason));
    }

    fn show(&mut self, step: Step) {
        self.panel.view.step = step;
        self.redraw();
    }

    /// A failed redraw leaves the last picture standing, and the panel tries again by itself.
    fn redraw(&mut self) {
        let _ = self.panel.refresh();
    }
}

fn put_in(places: &Places, wishes: Wishes) -> Outcome {
    let Ok(from) = std::env::current_exe() else {
        return Outcome::Failed(Problem::Failed(PortError::BadPicture));
    };
    let release = Release {
        version: VERSION,
        licences: LICENCES,
        description: words::ABOUT,
    };
    install::install(places, &from, &release, wishes)
        .map_or_else(Outcome::Failed, Outcome::Installed)
}

/// Takes the app away. If it had taken Print Screen from Snipping Tool, that goes back too.
fn take_away(places: &Places, forgets: bool, snipping_tool: &dyn SnippingToolSwitch) -> Outcome {
    let kept = JsonFile::new(places.settings_file());
    // Read first, because the settings may go along.
    let mut settings = kept.load();
    let removal = install::uninstall(places, forgets);
    // A file that is held can keep the rest from going, and the app is gone all the same.
    let is_gone = removal.is_ok() || install::installed(places).is_none();
    if settings.took_print_screen && is_gone {
        give_print_screen_back(&mut settings, snipping_tool);
        if places.settings_file().exists() {
            // Without this the next installation only offers to take the key again.
            let _ = kept.save(&settings);
        }
    }
    match removal {
        Ok(Removal::Done) => Outcome::Removed,
        Ok(Removal::AfterExit) => Outcome::HandedOver,
        Err(problem) => Outcome::Failed(problem),
    }
}

/// How the version that is installed compares with this one.
fn standing(there: &str) -> Standing {
    let parts = |version: &str| -> Vec<u32> {
        let parts = version.split('.').map(|part| part.parse().unwrap_or(0));
        let mut parts: Vec<u32> = parts.collect();
        // So that 1.0 is the same as 1.0.0.
        while parts.last() == Some(&0) {
            parts.pop();
        }
        parts
    };
    match parts(there).cmp(&parts(VERSION)) {
        Ordering::Less => Standing::Older(there.to_owned()),
        Ordering::Equal => Standing::Same,
        Ordering::Greater => Standing::Newer(there.to_owned()),
    }
}

#[cfg(test)]
mod tests;

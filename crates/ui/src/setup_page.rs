//! The window that puts the app on the computer, and the one that takes it away again.

use std::borrow::Cow;

use domain::geometry::{DipPoint, DipRect, DipSize};

use crate::{
    glass::Glass,
    icons,
    painter::{Align, Painter, Type},
    panel::{Control, Kind, Stage, View},
    strings::{self, setup as words},
    switch::Switch,
    theme::{KEY_SKIN, SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupCommand {
    Close,
    /// What the window is for, or what comes after it.
    Go,
    ToggleIcon,
    ToggleAutostart,
    ToggleForget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Install,
    Uninstall,
}

/// What is installed already, next to what would be installed now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Nothing,
    Older(String),
    Same,
    Newer(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Ready,
    Busy,
    /// The app runs and was asked to end. It may be asking people something first.
    Waiting,
    Done,
    Failed(Reason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Something has the program file open.
    InUse,
    /// Nothing was changed.
    Refused,
    /// It is installed, but did not start.
    CannotOpen,
    /// Removed, except for some files.
    LeftOver,
}

pub struct SetupPage {
    pub work: Work,
    pub step: Step,
    /// Of this program.
    pub version: &'static str,
    pub standing: Standing,
    /// Where the app goes, or is.
    pub folder: String,
    pub desktop_icon: Switch,
    pub autostart: Switch,
    pub forgets: Switch,
}

const WIDTH: f32 = 460.0;
const SIDE: f32 = 18.0;
const INDENT: f32 = 10.0;
const TOP: f32 = 16.0;
const HEADER: f32 = 44.0;
const ROOM: f32 = WIDTH - 2.0 * SIDE;
const STAGE: DipRect = DipRect::new(SIDE, TOP + HEADER + 10.0, ROOM, 150.0);
const PLATE: f32 = 100.0;
const MARK: f32 = 68.0;
const HEADING: DipRect = DipRect::new(SIDE + INDENT, STAGE.y + STAGE.h + 16.0, ROOM - INDENT, 28.0);
const LINE: f32 = 23.0;
const SAID: DipRect = DipRect::new(
    HEADING.x,
    HEADING.y + HEADING.h + 2.0,
    HEADING.w,
    2.0 * LINE,
);
const FIRST_ROW: f32 = SAID.y + SAID.h + 12.0;
const ROW: f32 = 58.0;
const GO: f32 = 52.0;
const SAID_STYLE: Type = Type::regular(15.0);
const NOTE_HEADING: u32 = 1;
const NOTE_SAID: u32 = 2;
const WAVES: [&str; 3] = [
    "M-20 130C70 40 150 170 240 90S380 0 450 50",
    "M-20 70C70 -20 150 110 240 30S380 -60 450 -10",
    "M-20 190C70 100 150 230 240 150S380 60 450 110",
];

impl SetupPage {
    /// The switches that there are now, from top to bottom.
    fn switches(&self) -> Vec<(SetupCommand, &'static str, &Switch)> {
        match (self.work, self.step) {
            (_, Step::Done | Step::Failed(Reason::LeftOver | Reason::CannotOpen)) => Vec::new(),
            (Work::Install, _) => vec![
                (
                    SetupCommand::ToggleIcon,
                    words::DESKTOP_ICON,
                    &self.desktop_icon,
                ),
                (
                    SetupCommand::ToggleAutostart,
                    strings::settings::AUTOSTART,
                    &self.autostart,
                ),
            ],
            (Work::Uninstall, _) => {
                vec![(SetupCommand::ToggleForget, words::FORGET, &self.forgets)]
            }
        }
    }

    fn row(i: usize) -> DipRect {
        DipRect::new(HEADING.x, FIRST_ROW + i as f32 * ROW, HEADING.w, ROW)
    }

    fn go_place(&self) -> DipRect {
        let rows = self.switches().len() as f32 * ROW;
        DipRect::new(SIDE, FIRST_ROW + rows + 8.0, ROOM, GO)
    }

    fn is_busy(&self) -> bool {
        self.step == Step::Busy
    }

    fn name(&self) -> &'static str {
        match self.work {
            Work::Install => words::INSTALL_TITLE,
            Work::Uninstall => words::UNINSTALL_TITLE,
        }
    }

    /// What the window has to say, and up to two lines below it.
    fn says(&self) -> (Cow<'static, str>, Cow<'static, str>) {
        use Reason as R;
        let (heading, said) = match (self.work, self.step) {
            (_, Step::Waiting) => return (words::STILL_OPEN.into(), words::ANSWER_FIRST.into()),
            (Work::Install, Step::Ready | Step::Busy) => {
                let (heading, said) = self.offer();
                return (heading, format!("{said}\n{}", self.folder).into());
            }
            (Work::Install, Step::Done) if self.desktop_icon.is_on() => {
                (words::INSTALLED, words::OPEN_FROM_BOTH)
            }
            (Work::Install, Step::Done) => (words::INSTALLED, words::OPEN_FROM_START),
            (Work::Install, Step::Failed(R::CannotOpen)) => (words::INSTALLED, words::CANNOT_OPEN),
            (Work::Install, Step::Failed(R::InUse)) => (words::NOT_INSTALLED, words::IN_USE),
            (Work::Install, Step::Failed(_)) => (words::NOT_INSTALLED, words::NO_ROOM),
            (Work::Uninstall, Step::Ready | Step::Busy) => (words::REMOVES, words::PICTURES_STAY),
            (Work::Uninstall, Step::Done) => (words::REMOVED, words::COME_BACK),
            (Work::Uninstall, Step::Failed(R::LeftOver)) => {
                let said = format!("{}\n{}", words::REMOVE_FOLDER, self.folder);
                return (words::LEFT_OVER.into(), said.into());
            }
            (Work::Uninstall, Step::Failed(R::InUse)) => (words::NOT_REMOVED, words::IN_USE),
            (Work::Uninstall, Step::Failed(_)) => (words::NOT_REMOVED, words::RESTART_FIRST),
        };
        (heading.into(), said.into())
    }

    fn offer(&self) -> (Cow<'static, str>, Cow<'static, str>) {
        match &self.standing {
            Standing::Nothing => (words::version(self.version).into(), words::WHERE.into()),
            Standing::Older(was) => (
                words::update(was, self.version).into(),
                words::SETTINGS_STAY.into(),
            ),
            Standing::Same => (words::is_there(self.version).into(), words::REPAIRS.into()),
            Standing::Newer(there) => (
                words::is_newer(there).into(),
                words::goes_back(self.version).into(),
            ),
        }
    }

    fn go_words(&self) -> Cow<'static, str> {
        let label = match (self.work, self.step) {
            (Work::Install, Step::Ready) => match self.standing {
                Standing::Nothing => words::INSTALL,
                Standing::Older(_) => words::UPDATE,
                Standing::Same => words::AGAIN,
                Standing::Newer(_) => return words::instead(self.version).into(),
            },
            (Work::Install, Step::Busy) => words::INSTALLING,
            (Work::Install, Step::Done) => words::OPEN,
            (Work::Uninstall, Step::Ready) => words::UNINSTALL,
            (Work::Uninstall, Step::Busy) => words::REMOVING,
            (_, Step::Waiting) => words::CLOSE_APP,
            (Work::Uninstall, Step::Done | Step::Failed(Reason::LeftOver)) => words::FINISHED,
            (_, Step::Failed(_)) => words::TRY_AGAIN,
        };
        label.into()
    }

    fn plate() -> DipRect {
        let c = STAGE.centre();
        DipRect::new(c.x - PLATE / 2.0, c.y - PLATE / 2.0, PLATE, PLATE)
    }
}

impl View for SetupPage {
    type Command = SetupCommand;

    fn size(&self) -> DipSize {
        DipSize {
            w: WIDTH,
            h: self.go_place().bottom() + SIDE,
        }
    }

    fn controls(&self) -> Vec<Control<SetupCommand>> {
        let is_still = matches!(self.step, Step::Ready | Step::Failed(_));
        let or_off = |is_on: bool, c: Control<SetupCommand>| Control {
            kind: if is_on { c.kind } else { Kind::Off },
            ..c
        };
        let rows = self.switches().into_iter().enumerate();
        let mut all: Vec<_> = rows
            .map(|(i, (command, ..))| {
                let r = Self::row(i);
                let place = DipRect::new(r.right() - 76.0, r.centre().y - 22.0, 76.0, 44.0);
                let switch = Control {
                    radius: 22.0,
                    ..Control::plain(command, place)
                };
                or_off(is_still, switch)
            })
            .collect();
        let go = Control::main(SetupCommand::Go, self.go_place());
        all.push(or_off(!self.is_busy(), go));
        let close = DipRect::new(WIDTH - SIDE - 44.0, TOP, 44.0, HEADER);
        all.push(or_off(
            !self.is_busy(),
            Control::plain(SetupCommand::Close, close),
        ));
        all
    }

    fn can_drag(&self, at: DipPoint) -> bool {
        at.y < STAGE.bottom()
    }

    fn dress(&self, stage: &mut Stage) {
        // A stage that fails to draw leaves a plain panel, which still works.
        let _ = stage.paint(|p| {
            p.fill(STAGE, corner::BUTTON, SNAP);
            p.inside(STAGE, corner::BUTTON, || {
                let square = DipRect::new(STAGE.x, STAGE.y, STAGE.w, STAGE.w);
                for wave in WAVES {
                    p.icon(wave, STAGE.w, square, 22.0, WHITE.alpha(0.3));
                }
            });
        });
        stage.glass(Self::plate(), Glass::STRIP, KEY_SKIN, STAGE);
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let header = DipRect::new(HEADING.x, TOP, 340.0, HEADER);
        let style = Type::medium(22.0);
        p.text(self.name(), header, style, Align::Left, theme.ink);

        // Orange on orange needs white between.
        p.fill(Self::plate(), corner::BUTTON, WHITE);
        let c = Self::plate().centre();
        let mark = DipRect::new(c.x - MARK / 2.0, c.y - MARK / 2.0, MARK, MARK);
        if self.step == Step::Done {
            p.icon(icons::TICK, icons::VIEW, mark, icons::STROKE, SNAP);
        } else {
            icons::mark(p, mark);
        }

        let (heading, said) = self.says();
        let style = Type::medium(18.0);
        let ink = match self.step {
            Step::Failed(_) | Step::Waiting => theme.snap_text,
            _ => theme.ink,
        };
        p.text(&heading, HEADING, style, Align::Left, ink);
        for (i, line) in said.split('\n').enumerate() {
            let r = DipRect::new(SAID.x, SAID.y + i as f32 * LINE, SAID.w, LINE);
            let line = shortened(p, line, SAID.w);
            p.text(&line, r, SAID_STYLE, Align::Left, theme.muted);
        }
        for (i, (_, label, _)) in self.switches().into_iter().enumerate() {
            let r = Self::row(i);
            p.fill(DipRect::new(SIDE, r.y, ROOM, 1.0), 0.0, theme.line);
            p.text(label, r, Type::medium(17.0), Align::Left, theme.ink);
        }
    }

    fn paint_control(&self, c: &Control<SetupCommand>, _: bool, p: &Painter, theme: &Theme) {
        let switch = |switch: &Switch| {
            let track = DipRect::new(c.place.x + 6.0, c.place.y + 6.0, 64.0, 32.0);
            switch.paint(track, p, theme);
        };
        match c.command {
            SetupCommand::Close => {
                let ink = if c.kind == Kind::Off {
                    theme.muted
                } else {
                    theme.ink
                };
                let icon = DipRect::new(c.place.x + 11.0, c.place.y + 11.0, 22.0, 22.0);
                p.icon(icons::CLOSE, icons::VIEW, icon, icons::STROKE, ink);
            }
            SetupCommand::Go => {
                let ink = if c.kind == Kind::Off {
                    theme.muted
                } else {
                    WHITE
                };
                let style = Type::medium(18.0);
                p.text(&self.go_words(), c.place, style, Align::Centre, ink);
            }
            SetupCommand::ToggleIcon => switch(&self.desktop_icon),
            SetupCommand::ToggleAutostart => switch(&self.autostart),
            SetupCommand::ToggleForget => switch(&self.forgets),
        }
    }

    fn title(&self) -> Cow<'_, str> {
        self.name().into()
    }

    fn spoken(&self, c: &Control<SetupCommand>) -> Spoken {
        let switch = |name, switch: &Switch| Spoken::new(name).role(Role::Switch(switch.is_on()));
        match c.command {
            SetupCommand::Close => Spoken::new(strings::settings::CLOSE),
            SetupCommand::Go => Spoken::named(&self.go_words()),
            SetupCommand::ToggleIcon => switch(words::DESKTOP_ICON, &self.desktop_icon),
            SetupCommand::ToggleAutostart => switch(strings::settings::AUTOSTART, &self.autostart),
            SetupCommand::ToggleForget => switch(words::FORGET, &self.forgets),
        }
    }

    fn notes(&self) -> Vec<Note> {
        let (heading, said) = self.says();
        vec![
            Note::new(NOTE_HEADING, heading, HEADING),
            Note::new(NOTE_SAID, said.replace('\n', " "), SAID),
        ]
    }

    /// How it went, as soon as that is known.
    fn news(&self) -> Vec<String> {
        if matches!(self.step, Step::Ready) {
            return Vec::new();
        }
        let (heading, said) = self.says();
        match self.step {
            Step::Busy => vec![self.go_words().into_owned()],
            _ => vec![heading.into_owned(), said.replace('\n', " ")],
        }
    }
}

/// A folder that is too long for the line loses its middle. Where it begins and ends says the most.
fn shortened(p: &Painter, line: &str, room: f32) -> String {
    let fits = |line: &str| p.measure(line, SAID_STYLE) <= room;
    let parts: Vec<&str> = line.split('\\').collect();
    let (Some(first), false) = (parts.first(), fits(line)) else {
        return line.to_owned();
    };
    (2..parts.len())
        .filter_map(|from| Some(format!("{first}\\…\\{}", parts.get(from..)?.join("\\"))))
        .find(|line| fits(line))
        .unwrap_or_else(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use domain::geometry::Scale;

    use super::*;
    use crate::{
        heard::{assert_named, named},
        painter::Studio,
    };

    const FOLDER: &str = r"C:\Users\somebody\AppData\Local\Programs\SnapKub";

    fn page(work: Work, step: Step) -> SetupPage {
        SetupPage {
            work,
            step,
            version: "0.2.0",
            standing: Standing::Nothing,
            folder: FOLDER.to_owned(),
            desktop_icon: Switch::new(true),
            autostart: Switch::new(false),
            forgets: Switch::new(false),
        }
    }

    const STEPS: [Step; 8] = [
        Step::Ready,
        Step::Busy,
        Step::Waiting,
        Step::Done,
        Step::Failed(Reason::InUse),
        Step::Failed(Reason::Refused),
        Step::Failed(Reason::CannotOpen),
        Step::Failed(Reason::LeftOver),
    ];

    fn standings() -> [Standing; 4] {
        let long = || "65535.65535.65535".to_owned();
        [
            Standing::Nothing,
            Standing::Older(long()),
            Standing::Same,
            Standing::Newer(long()),
        ]
    }

    #[test]
    fn every_state_tells_a_screen_reader_what_there_is() {
        for work in [Work::Install, Work::Uninstall] {
            for step in STEPS {
                for standing in standings() {
                    let mut page = page(work, step);
                    page.standing = standing;
                    let scene = assert_named(&page, &format!("{work:?} {step:?}"));
                    named(&scene, &page.go_words());
                    assert!(page.says().1.lines().count() <= 2);
                }
            }
        }
    }

    #[test]
    fn all_words_fit_where_they_stand() {
        let studio = Studio::new().unwrap();
        let fits = |words: &str, style: Type, room: f32| {
            let wide = studio.measure(words, style);
            assert!(wide <= room, "{words}: {wide} in {room}");
        };
        for work in [Work::Install, Work::Uninstall] {
            for step in STEPS {
                for standing in standings() {
                    let mut page = page(work, step);
                    page.standing = standing;
                    let (heading, said) = page.says();
                    fits(&heading, Type::medium(18.0), HEADING.w);
                    for line in said.lines().filter(|line| !line.contains('\\')) {
                        fits(line, SAID_STYLE, SAID.w);
                    }
                    fits(&page.go_words(), Type::medium(18.0), ROOM - 20.0);
                    for (_, label, _) in page.switches() {
                        fits(label, Type::medium(17.0), HEADING.w - 90.0);
                    }
                }
            }
        }
    }

    #[test]
    fn a_long_folder_keeps_its_beginning_and_its_end() {
        let studio = Studio::new().unwrap();
        let mut dib = platform::dib::Dib::new(domain::geometry::PxSize::new(4, 4)).unwrap();
        let origin = domain::geometry::PxPoint::default();
        studio
            .paint(&mut dib, Scale::ONE, origin, |p| {
                assert_eq!(shortened(p, r"C:\a\b", SAID.w), r"C:\a\b");
                let long = format!(r"C:\Users\{}\Programs\SnapKub", "somebody".repeat(9));
                assert_eq!(shortened(p, &long, SAID.w), r"C:\…\Programs\SnapKub");
            })
            .unwrap();
    }

    #[test]
    fn nothing_can_be_pressed_while_files_are_copied() {
        for work in [Work::Install, Work::Uninstall] {
            let busy = page(work, Step::Busy).controls();
            assert!(busy.iter().all(|c| c.kind == Kind::Off));
            // While it waits for the app people can still change their mind about all of it.
            let waiting = page(work, Step::Waiting).controls();
            let can = |command| {
                waiting
                    .iter()
                    .any(|c| c.command == command && c.kind != Kind::Off)
            };
            assert!(can(SetupCommand::Go) && can(SetupCommand::Close));
            assert!(!can(SetupCommand::ToggleIcon) && !can(SetupCommand::ToggleForget));
        }
    }
}

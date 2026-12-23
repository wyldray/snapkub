//! What lies under a web page that people look at in several sizes: which device it is shown as, and
//! the buttons that capture all of it.

use std::{borrow::Cow, time::Instant};

use domain::{
    geometry::{DipPoint, DipRect, DipSize, Scale},
    motion,
    web::{Device, Lack, Trouble},
};
use platform::event_loop::Next;

pub use crate::editor::Change;
use crate::{
    below::Below,
    icons,
    painter::{Align, Painter, Type},
    panel::{Control, Kind, View},
    strings::web as words,
    text_panel::scan_at,
    theme::{SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizesCommand {
    /// The page as this device shows it.
    Show(Device),
    /// Loads the page again.
    Reload,
    /// All of the page in the size that people look at.
    CaptureOne,
    CaptureAll,
    /// Ends the capture, and people go on looking.
    Cancel,
    /// Closes the web page.
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizesStage {
    Looking,
    /// The page is being laid out in another size. People can still choose one.
    Opening,
    Capturing {
        device: Device,
        /// Which capture it is, counted from 1, and how many there will be.
        number: usize,
        of: usize,
    },
    Failed(Trouble),
    /// There are captures, but not all of what people wanted.
    Captured(Lack),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SizesPanel {
    device: Device,
    /// How large the page is in its window. At 1 it is as large as on the device.
    zoom: f32,
    stage: SizesStage,
    /// Others can listen to what goes to the page and back.
    is_unsafe: bool,
    scale: Scale,
    /// When the capture began.
    since: Instant,
    /// How far along the light is, 0 to 1, if one moves at all.
    light: Option<f32>,
}

const ROW: f32 = 76.0;
const PAD: f32 = 16.0;
const EDGE: f32 = 12.0;
const HEIGHT: f32 = 44.0;
const TOP: f32 = (ROW - HEIGHT) / 2.0;
const GAP: f32 = 6.0;
const TEXT_WIDTH: f32 = 146.0;
/// The devices lie in one box, next to each other.
const SWITCH: DipRect = DipRect::new(PAD + TEXT_WIDTH + 12.0, TOP, 252.0, HEIGHT);
/// Between the edge of that box and what is chosen.
const RIM: f32 = 3.0;
const RELOAD: DipRect = DipRect::new(SWITCH.x + SWITCH.w + GAP, TOP, HEIGHT, HEIGHT);
const ONE: DipRect = DipRect::new(RELOAD.x + RELOAD.w + GAP, TOP, 100.0, HEIGHT);
const ALL: DipRect = DipRect::new(ONE.x + ONE.w + GAP, TOP, 157.0, HEIGHT);
const CLOSE: DipRect = DipRect::new(ALL.x + ALL.w + GAP, TOP, HEIGHT, HEIGHT);
const WIDTH: f32 = CLOSE.x + CLOSE.w + EDGE;
const CANCEL: DipRect = DipRect::new(CLOSE.x - GAP - 80.0, TOP, 80.0, HEIGHT);
/// While a capture is made there is more room for words.
const TEXT_WIDTH_CAPTURING: f32 = 214.0;
const BAR_LEFT: f32 = PAD + TEXT_WIDTH_CAPTURING + 14.0;
/// How far the captures are, with a piece for each.
const BAR: DipRect = DipRect::new(BAR_LEFT, ROW / 2.0 - 3.0, CANCEL.x - 18.0 - BAR_LEFT, 6.0);
/// How much of a piece is lit.
const LIT: f32 = 0.36;
const BELOW: Below = Below {
    row: ROW,
    icon: PAD,
    words: PAD + 32.0,
    right: WIDTH - PAD,
};
const TITLE: Type = Type::medium(18.0);
const DETAIL: Type = Type::regular(14.0);
const LABEL: Type = Type::regular(16.0);
const CHOSEN: Type = Type::medium(16.0);
const MAIN_LABEL: Type = Type::medium(17.0);
/// For a button with nothing to do.
const FAINT: f32 = 0.07;
/// Numbers of the notes. A number is never used for another note.
const NOTE_DEVICE: u32 = 1;
const NOTE_CAPTURING: u32 = 2;
const NOTE_BELOW: u32 = 3;
const NOTE_UNSAFE: u32 = 4;
const NOTE_CUT: u32 = 5;

impl SizesPanel {
    /// `scale` is that of the screen the panel will stand on.
    pub fn new(device: Device, scale: Scale) -> Self {
        Self {
            device,
            zoom: 1.0,
            stage: SizesStage::Looking,
            is_unsafe: false,
            scale,
            since: Instant::now(),
            light: None,
        }
    }

    /// People see the page as `device` shows it, `zoom` times as large as there.
    pub fn set_view(&mut self, device: Device, zoom: f32) {
        self.device = device;
        self.zoom = zoom;
    }

    pub fn set_stage(&mut self, stage: SizesStage) {
        if !self.is_capturing() {
            self.since = Instant::now();
            self.light = None;
        }
        self.stage = stage;
    }

    /// Whether to warn people that others can listen. Nothing else that the panel has to say hides it.
    pub fn set_unsafe(&mut self, is_unsafe: bool) {
        self.is_unsafe = is_unsafe;
    }

    /// How high the panel is as long as people only look at a page.
    pub const fn height(is_unsafe: bool) -> f32 {
        ROW + Below::height(is_unsafe as usize)
    }

    fn is_capturing(&self) -> bool {
        matches!(self.stage, SizesStage::Capturing { .. })
    }

    /// Moves the light on. Answers what looks different, and when to come back.
    pub fn step(&mut self, now: Instant, calm: bool) -> (Change, Next) {
        let moves = self.is_capturing() && !calm;
        // Half as fast as over a picture that is read: this takes longer.
        let gone = now.saturating_duration_since(self.since) / 2;
        let light = moves.then(|| scan_at(gone));
        let change = if std::mem::replace(&mut self.light, light) == light || !self.is_capturing() {
            Change::Nothing
        } else {
            Change::Parts(vec![self.scale.rect_px(BAR)])
        };
        // The page is being drawn at the same time, and that comes first.
        let next = if moves {
            Next::WaitFor(motion::DASH_FRAME)
        } else {
            Next::Wait
        };
        (change, next)
    }

    fn heading(&self) -> String {
        match self.stage {
            SizesStage::Capturing { device, number, of } => words::capturing(device, number, of),
            _ => words::size(self.device),
        }
    }

    fn detail(&self) -> Cow<'static, str> {
        match self.stage {
            SizesStage::Capturing { device, .. } => words::size(device).into(),
            SizesStage::Opening => words::OPENING.into(),
            _ if self.zoom < 1.0 => words::shrunk(self.device).into(),
            _ => words::name(self.device).into(),
        }
    }

    /// The lines under the buttons, each with the number of its note.
    fn below(&self) -> Vec<(u32, Cow<'static, str>)> {
        let mut lines = Vec::new();
        match self.stage {
            SizesStage::Failed(trouble) => lines.push((NOTE_BELOW, words::trouble(trouble).into())),
            SizesStage::Captured(lack) => {
                if lack.missing().next().is_some() {
                    lines.push((NOTE_BELOW, words::missing(lack.missing()).into()));
                }
                if lack.is_cut {
                    lines.push((NOTE_CUT, words::CUT_SHORT.into()));
                }
            }
            SizesStage::Looking | SizesStage::Opening | SizesStage::Capturing { .. } => {}
        }
        if self.is_unsafe {
            lines.push((NOTE_UNSAFE, words::UNSAFE.into()));
        }
        lines
    }

    /// Where the two lines at the left end are.
    fn lines(&self) -> (DipRect, DipRect) {
        let w = if self.is_capturing() {
            TEXT_WIDTH_CAPTURING
        } else {
            TEXT_WIDTH
        };
        let line = |y, h| DipRect::new(PAD, y, w, h);
        (line(16.4, 24.3), line(40.7, 18.9))
    }

    /// The captures that are made are orange, and a light goes back and forth where one is being
    /// made. For people who want calm that piece stays half lit.
    fn paint_bar(&self, number: usize, of: usize, p: &Painter, theme: &Theme) {
        let of = of.clamp(1, Device::ALL.len());
        let w = (BAR.w + GAP) / of as f32 - GAP;
        let round = BAR.h / 2.0;
        for i in 0..of {
            let piece = DipRect::new(BAR.x + i as f32 * (w + GAP), BAR.y, w, BAR.h);
            if i + 1 < number {
                p.fill(piece, round, SNAP);
                continue;
            }
            p.fill(piece, round, theme.line);
            if i + 1 > number {
                continue;
            }
            match self.light {
                Some(at) => {
                    let x = piece.x + at * w * (1.0 - LIT);
                    p.fill(DipRect::new(x, BAR.y, w * LIT, BAR.h), round, SNAP);
                }
                None => p.fill(DipRect::new(piece.x, BAR.y, w / 2.0, BAR.h), round, SNAP),
            }
        }
    }

    fn paint_device(&self, device: Device, r: DipRect, hover: bool, p: &Painter, theme: &Theme) {
        let (style, ink) = if device == self.device {
            p.fill(r, corner::SMALL, SNAP);
            (CHOSEN, WHITE)
        } else {
            if hover {
                p.fill(r, corner::SMALL, theme.ink.alpha(0.09));
            }
            (LABEL, theme.ink)
        };
        p.text(words::name(device), r, style, Align::Centre, ink);
    }
}

/// Where this device is in the switch.
const fn place_of(device: Device) -> DipRect {
    const PHONE: f32 = 70.0;
    const TABLET: f32 = 82.0;
    let (x, w) = match device {
        Device::Phone => (0.0, PHONE),
        Device::Tablet => (PHONE, TABLET),
        Device::Desktop => (PHONE + TABLET, SWITCH.w - 2.0 * RIM - PHONE - TABLET),
    };
    DipRect::new(SWITCH.x + RIM + x, SWITCH.y + RIM, w, SWITCH.h - 2.0 * RIM)
}

impl View for SizesPanel {
    type Command = SizesCommand;

    fn size(&self) -> DipSize {
        DipSize::new(WIDTH, ROW + Below::height(self.below().len()))
    }

    fn controls(&self) -> Vec<Control<SizesCommand>> {
        use SizesCommand as C;
        let close = Control::plain(C::Close, CLOSE).tip(words::CLOSE);
        if self.is_capturing() {
            return vec![Control::plain(C::Cancel, CANCEL), close];
        }
        let is_opening = self.stage == SizesStage::Opening;
        let when_open = |c: Control<C>| Control {
            kind: if is_opening { Kind::Off } else { c.kind },
            ..c
        };
        let devices = Device::ALL.map(|device| Control {
            // What is chosen has a ground of its own.
            kind: Kind::Bare,
            radius: corner::SMALL,
            ..Control::plain(C::Show(device), place_of(device))
        });
        let rest = [
            when_open(Control::plain(C::Reload, RELOAD).tip(words::RELOAD)),
            when_open(Control::plain(C::CaptureOne, ONE).tip(words::CAPTURE_ONE_TIP)),
            when_open(Control::main(C::CaptureAll, ALL).tip(words::CAPTURE_ALL_TIP)),
            close,
        ];
        devices.into_iter().chain(rest).collect()
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    fn rescale(&mut self, scale: Scale) {
        self.scale = scale;
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let (first, second) = self.lines();
        p.text(&self.heading(), first, TITLE, Align::Left, theme.ink);
        p.text(&self.detail(), second, DETAIL, Align::Left, theme.muted);
        if let SizesStage::Capturing { number, of, .. } = self.stage {
            self.paint_bar(number, of, p, theme);
        } else {
            p.fill(SWITCH, corner::BUTTON, theme.surface);
            let edge = SWITCH.inset(0.5);
            p.outline(edge, corner::BUTTON - 0.5, 1.0, theme.line);
        }
        for (i, (_, words)) in self.below().iter().enumerate() {
            BELOW.line(i).paint(icons::WARNING, words, p, theme);
        }
    }

    fn paint_control(&self, c: &Control<SizesCommand>, hover: bool, p: &Painter, theme: &Theme) {
        let is_off = c.kind == Kind::Off;
        let ink = if is_off {
            theme.ink.alpha(0.4)
        } else {
            theme.ink
        };
        let icon = |path| {
            let square = c.place.inset(11.0);
            p.icon(path, icons::VIEW, square, icons::STROKE, ink);
        };
        let label = |words, style, ink| p.text(words, c.place, style, Align::Centre, ink);
        match c.command {
            SizesCommand::Show(device) => self.paint_device(device, c.place, hover, p, theme),
            SizesCommand::Reload => icon(icons::AGAIN),
            SizesCommand::CaptureOne => label(words::CAPTURE_ONE, LABEL, ink),
            SizesCommand::CaptureAll if is_off => {
                p.fill(c.place, c.radius, theme.ink.alpha(FAINT));
                label(words::CAPTURE_ALL, MAIN_LABEL, ink);
            }
            SizesCommand::CaptureAll => label(words::CAPTURE_ALL, MAIN_LABEL, WHITE),
            SizesCommand::Cancel => label(words::CANCEL, LABEL, ink),
            SizesCommand::Close => icon(icons::CLOSE),
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<SizesCommand>) -> Spoken {
        match c.command {
            SizesCommand::Show(device) => Spoken::new(words::name(device))
                .hint(&words::size(device))
                .role(Role::Choice(device == self.device)),
            SizesCommand::Reload => Spoken::new(words::RELOAD),
            SizesCommand::CaptureOne => {
                Spoken::new(words::CAPTURE_ONE).hint(words::CAPTURE_ONE_TIP)
            }
            SizesCommand::CaptureAll => {
                Spoken::new(words::CAPTURE_ALL).hint(words::CAPTURE_ALL_TIP)
            }
            SizesCommand::Cancel => Spoken::new(words::CANCEL),
            SizesCommand::Close => Spoken::new(words::CLOSE),
        }
    }

    /// Both lines at the left end are one for people who hear them.
    fn notes(&self) -> Vec<Note> {
        let (first, second) = self.lines();
        let place = DipRect::new(first.x, first.y, first.w, second.bottom() - first.y);
        let mut notes = vec![if self.is_capturing() {
            Note::new(NOTE_CAPTURING, self.heading(), place)
        } else {
            let words = format!("{} {}", self.heading(), self.detail());
            Note::new(NOTE_DEVICE, words, place)
        }];
        let below = self.below().into_iter().enumerate();
        notes.extend(below.map(|(i, (number, words))| {
            Note::new(number, words.into_owned(), BELOW.line(i).place())
        }));
        notes
    }

    fn news(&self) -> Vec<String> {
        // What stays true during a capture is not told again after it.
        let heading = self.is_capturing().then(|| self.heading());
        let below = self
            .below()
            .into_iter()
            .map(|(_, words)| words.into_owned());
        heading.into_iter().chain(below).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        below,
        heard::{assert_named, named, names},
        painter::Studio,
    };

    fn capturing(device: Device, number: usize, of: usize) -> SizesStage {
        SizesStage::Capturing { device, number, of }
    }

    /// All that can be missing of three captures.
    fn lacks() -> impl Iterator<Item = Lack> {
        let some = (0..7).map(|sum| {
            let devices = Device::ALL.into_iter().enumerate();
            devices.filter(move |(i, _)| sum & (1 << i) != 0)
        });
        some.flat_map(|some| {
            let devices = some.map(|(_, device)| device);
            [false, true].map(|is_cut| Lack::new(devices.clone(), is_cut))
        })
    }

    fn stages() -> Vec<SizesStage> {
        let troubles = [
            Trouble::NoBrowser,
            Trouble::Forbidden,
            Trouble::TooManyRights,
            Trouble::Offline,
            Trouble::NoSuchName,
            Trouble::NoAnswer,
            Trouble::NoSafeWay,
            Trouble::NoPage,
            Trouble::NoPicture,
            Trouble::Other,
        ];
        let captures = Device::ALL
            .into_iter()
            .enumerate()
            .flat_map(|(i, device)| [capturing(device, 1, 1), capturing(device, i + 1, 3)]);
        [SizesStage::Looking, SizesStage::Opening]
            .into_iter()
            .chain(lacks().map(SizesStage::Captured))
            .chain(captures)
            .chain(troubles.map(SizesStage::Failed))
            .collect()
    }

    fn all() -> Vec<SizesPanel> {
        let views = Device::ALL.map(|device| [(device, 1.0), (device, 0.6)]);
        let views = views.into_iter().flatten();
        let panels = |(device, zoom), stage| {
            [false, true].map(|is_unsafe| {
                let mut panel = SizesPanel::new(device, Scale::ONE);
                panel.set_view(device, zoom);
                panel.set_stage(stage);
                panel.set_unsafe(is_unsafe);
                panel
            })
        };
        views
            .flat_map(|view| {
                let stages = stages().into_iter();
                stages.flat_map(move |stage| panels(view, stage))
            })
            .collect()
    }

    fn label(command: SizesCommand) -> Option<(&'static str, Type)> {
        match command {
            SizesCommand::Show(device) => Some((words::name(device), CHOSEN)),
            SizesCommand::CaptureOne => Some((words::CAPTURE_ONE, LABEL)),
            SizesCommand::CaptureAll => Some((words::CAPTURE_ALL, MAIN_LABEL)),
            SizesCommand::Cancel => Some((words::CANCEL, LABEL)),
            SizesCommand::Reload | SizesCommand::Close => None,
        }
    }

    #[test]
    fn words_fit_in_every_stage_and_everything_has_a_name() {
        let studio = Studio::new().unwrap();
        for panel in all() {
            assert_named(&panel, &format!("{panel:?}"));
            let heading = studio.measure(&panel.heading(), TITLE);
            let detail = studio.measure(&panel.detail(), DETAIL);
            let room = panel.lines().0;
            assert!(
                heading.max(detail) <= room.w,
                "{panel:?}: {heading} {detail}"
            );
            for (i, (_, words)) in panel.below().iter().enumerate() {
                let wide = studio.measure(words, below::STYLE);
                let place = BELOW.line(i).place();
                assert!(wide <= place.w, "{words}: {wide}");
                assert!(place.bottom() <= panel.size().h, "{panel:?}");
            }
            let mut left = room.right();
            for c in panel.controls() {
                assert!(c.place.x >= left, "{:?}", c.command);
                left = c.place.right();
                if let Some((words, style)) = label(c.command) {
                    let wide = studio.measure(words, style);
                    assert!(wide + 12.0 <= c.place.w, "{words}: {wide}");
                }
            }
            assert_eq!(left + EDGE, panel.size().w);
        }
    }

    #[test]
    fn nothing_jumps_when_a_capture_begins_or_ends() {
        for panel in all() {
            let h = ROW + Below::height(panel.below().len());
            assert_eq!(panel.size(), DipSize::new(WIDTH, h), "{:?}", panel.stage);
            let last = panel.controls().last().copied().unwrap();
            assert_eq!((last.command, last.place), (SizesCommand::Close, CLOSE));
        }
    }

    #[test]
    fn a_capture_leaves_only_ways_to_end_it() {
        let mut panel = SizesPanel::new(Device::Phone, Scale::ONE);
        panel.set_stage(capturing(Device::Tablet, 2, 3));
        let left = panel
            .controls()
            .iter()
            .map(|c| c.command)
            .collect::<Vec<_>>();
        assert_eq!(left, [SizesCommand::Cancel, SizesCommand::Close]);
        assert_eq!(panel.news(), ["กำลังแคป แท็บเล็ต 2/3"]);
        panel.set_stage(capturing(Device::Phone, 1, 1));
        assert_eq!(panel.news(), ["กำลังแคป มือถือ"]);
    }

    #[test]
    fn people_can_choose_another_size_while_one_is_laid_out() {
        let mut panel = SizesPanel::new(Device::Phone, Scale::ONE);
        panel.set_stage(SizesStage::Opening);
        for c in panel.controls() {
            let works = matches!(c.command, SizesCommand::Show(_) | SizesCommand::Close);
            assert_eq!(c.kind != Kind::Off, works, "{:?}", c.command);
        }
    }

    #[test]
    fn people_are_warned_of_an_unsafe_page_whatever_else_there_is_to_say() {
        for stage in stages() {
            let mut panel = SizesPanel::new(Device::Phone, Scale::ONE);
            panel.set_stage(stage);
            let warning = words::UNSAFE.to_owned();
            assert!(!panel.news().contains(&warning));
            panel.set_unsafe(true);
            named(&assert_named(&panel, "unsafe"), words::UNSAFE);
            // It is there all the time, so nobody hears it anew after each capture.
            assert_eq!(panel.news().last(), Some(&warning), "{stage:?}");
        }
    }

    #[test]
    fn people_are_told_all_that_the_captures_lack() {
        let mut panel = SizesPanel::new(Device::Phone, Scale::ONE);
        panel.set_unsafe(true);
        assert_eq!(panel.size().h, SizesPanel::height(true));
        panel.set_stage(SizesStage::Captured(Lack::new([Device::Tablet], true)));
        let missing = "ยังไม่มีภาพขนาดแท็บเล็ต เลือก \"แท็บเล็ต\" แล้วกด \"แคปขนาดนี้\"";
        assert_eq!(panel.news(), [missing, words::CUT_SHORT, words::UNSAFE]);
        assert_eq!(panel.size().h, ROW + Below::height(3));
        panel.set_unsafe(false);
        let two = [Device::Tablet, Device::Desktop];
        panel.set_stage(SizesStage::Captured(Lack::new(two, false)));
        let missing = "ยังไม่มีภาพขนาดแท็บเล็ตและเดสก์ท็อป เลือกทีละขนาด แล้วกด \"แคปขนาดนี้\"";
        assert_eq!(panel.news(), [missing]);
    }

    #[test]
    fn the_switch_says_which_device_is_chosen() {
        let mut panel = SizesPanel::new(Device::Phone, Scale::ONE);
        panel.set_view(Device::Tablet, 0.7);
        let scene = assert_named(&panel, "tablet");
        assert_eq!(names(&scene)[0], "820 × 1180 แท็บเล็ต ย่อให้พอดีจอ");
        for device in Device::ALL {
            let role = named(&scene, words::name(device)).role;
            assert_eq!(role, Role::Choice(device == Device::Tablet));
        }
    }

    #[test]
    fn the_light_moves_only_during_a_capture_and_not_for_people_who_want_calm() {
        let mut panel = SizesPanel::new(Device::Phone, Scale::ONE);
        let later = |ms| Instant::now() + Duration::from_millis(ms);
        let still = (Change::Nothing, Next::Wait);
        assert_eq!(panel.step(later(50), false), still);
        panel.set_stage(capturing(Device::Phone, 1, 3));
        assert_eq!(panel.step(later(50), true), still);
        for ms in [100, 300, 500] {
            let (change, next) = panel.step(later(ms), false);
            assert_eq!(change, Change::Parts(vec![Scale::ONE.rect_px(BAR)]));
            assert_eq!(next, Next::WaitFor(motion::DASH_FRAME));
        }
        // The next capture goes on with the same light.
        let light = panel.light;
        panel.set_stage(capturing(Device::Tablet, 2, 3));
        assert_eq!(panel.light, light);
        panel.set_stage(SizesStage::Looking);
        assert_eq!(panel.step(later(600), false), still);
    }

    #[test]
    fn strange_numbers_do_no_harm() {
        let mut panel = SizesPanel::new(Device::Desktop, Scale::ONE);
        panel.set_view(Device::Desktop, f32::NAN);
        assert_eq!(panel.detail(), words::name(Device::Desktop));
        for (number, of) in [(0, 0), (9, 2), (usize::MAX, usize::MAX)] {
            panel.set_stage(capturing(Device::Desktop, number, of));
            assert_eq!(panel.size().w, WIDTH);
        }
    }
}

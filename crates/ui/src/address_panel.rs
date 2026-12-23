//! Where people say which web page they want to see in several sizes: a field for its address, and
//! below it what went wrong with the last one.
//!
//! The address is private. It can tell where people work, or hold a key. Nothing here prints it.

use std::{borrow::Cow, time::Instant};

use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, Scale},
    web::{LONGEST_ADDRESS, NoAddress, Trouble},
};
use platform::event_loop::Next;

pub use crate::editor::Change;
use crate::{
    below::{self, Below},
    icons,
    inbox::{Cursor, KeyPress},
    painter::{Align, Painter, Studio, Type},
    panel::{Control, Hand, Kind, View},
    strings::{keys, web as words},
    text_field::{Look, TextField, Wish},
    theme::{SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressCommand {
    /// The field. The Tab key gets to it as to a button, and the pointer puts the caret down in it.
    Words,
    Open,
    /// Takes away the sign-ins and cookies that the web window keeps.
    Forget,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressStage {
    Typing,
    /// The words are no address of a web page.
    Refused(NoAddress),
    /// The page did not open.
    Failed(Trouble),
    /// The sign-ins and cookies are gone.
    Forgotten,
    Opening,
}

/// What the panel needs its window for.
#[derive(Clone, PartialEq, Eq)]
pub enum AddressWish {
    /// Open the page that `words` names.
    Open,
    Cancel,
    Forget,
    /// Put these words on the clipboard. With `cut` the field loses them once they are there, and
    /// typing nothing does that.
    CopyWords {
        words: String,
        cut: bool,
    },
    /// Type the words that are on the clipboard.
    PasteWords,
    /// The keyboard goes on to this button.
    Focus(AddressCommand),
}

impl std::fmt::Debug for AddressWish {
    /// Never prints the words: they are an address, or a part of one.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Cancel => f.write_str("Cancel"),
            Self::Forget => f.write_str("Forget"),
            Self::CopyWords { words, cut } => {
                let count = words.chars().count();
                write!(f, "CopyWords({count} characters, cut: {cut})")
            }
            Self::PasteWords => f.write_str("PasteWords"),
            Self::Focus(command) => write!(f, "Focus({command:?})"),
        }
    }
}

pub struct AddressPanel {
    /// Nothing if the words could not be laid out. The next key tries again.
    field: Option<TextField>,
    stage: AddressStage,
    scale: Scale,
    /// Keys go to the field and not to the buttons.
    has_caret: bool,
    /// People are working in the window.
    is_active: bool,
    /// The caret shows at this moment.
    blinks: bool,
    can_forget: bool,
}

const ROW: f32 = 76.0;
const PAD: f32 = 16.0;
const EDGE: f32 = 12.0;
const HEIGHT: f32 = 44.0;
const TOP: f32 = (ROW - HEIGHT) / 2.0;
const GAP: f32 = 6.0;
const CHIP: DipRect = DipRect::new(PAD, TOP, HEIGHT, HEIGHT);
const TEXT_LEFT: f32 = PAD + HEIGHT + 14.0;
const TEXT_WIDTH: f32 = 154.0;
const FIELD: DipRect = DipRect::new(TEXT_LEFT + TEXT_WIDTH + 14.0, TOP, 408.0, HEIGHT);
/// Down to where the letters stand in the field.
const BASELINE: f32 = 28.0;
const OPEN: DipRect = DipRect::new(FIELD.x + FIELD.w + 14.0, TOP, 104.0, HEIGHT);
const CANCEL: DipRect = DipRect::new(OPEN.x + OPEN.w + GAP, TOP, 76.0, HEIGHT);
/// At the very end, so that nothing moves when it comes or goes.
const FORGET: DipRect = DipRect::new(CANCEL.x + CANCEL.w + GAP, TOP, HEIGHT, HEIGHT);
/// Without the button for forgetting.
const WIDTH: f32 = CANCEL.x + CANCEL.w + EDGE;
const BELOW: Below = Below {
    row: ROW,
    icon: PAD + 11.0,
    words: TEXT_LEFT,
    right: WIDTH - PAD,
};
const TITLE: Type = Type::medium(18.0);
const DETAIL: Type = Type::regular(14.0);
const TYPED: Type = Type::regular(17.0);
const LABEL: Type = Type::regular(16.0);
const MAIN_LABEL: Type = Type::medium(17.0);
/// For a button with nothing to do.
const FAINT: f32 = 0.07;
/// Of longer words nobody reads the rest, whatever is in them.
const MOST_READ: usize = 4 * LONGEST_ADDRESS;
/// Numbers of the notes. A number is never used for another note.
const NOTE_HINT: u32 = 1;
const NOTE_BELOW: u32 = 2;

mod codes {
    pub const TAB: u16 = 0x09;
    pub const ESC: u16 = 0x1B;
}

impl AddressPanel {
    /// `words` are what people most likely want to open. All of them are selected, so that others
    /// take their place at once. `scale` is that of the screen the panel will stand on.
    pub fn new(words: &str, studio: &Studio, scale: Scale) -> Self {
        let mut panel = Self {
            field: empty_field(studio),
            stage: AddressStage::Typing,
            scale,
            has_caret: true,
            is_active: true,
            blinks: true,
            can_forget: false,
        };
        panel.type_words(words, studio);
        panel.select_all();
        panel
    }

    pub fn words(&self) -> String {
        self.text().to_owned()
    }

    fn text(&self) -> &str {
        self.field.as_ref().map_or("", TextField::text)
    }

    pub fn set_stage(&mut self, stage: AddressStage) {
        self.stage = stage;
        if let Some(field) = &mut self.field {
            // A drag that is still going on ends with the field.
            field.let_go();
        }
    }

    /// Whether the web window keeps any sign-ins or cookies.
    pub fn set_can_forget(&mut self, can_forget: bool) {
        self.can_forget = can_forget;
    }

    fn is_opening(&self) -> bool {
        self.stage == AddressStage::Opening
    }

    fn can_open(&self) -> bool {
        !self.is_opening() && !self.text().trim().is_empty()
    }

    // Buttons, keys and the pointer

    pub fn choose(&mut self, command: AddressCommand, studio: &Studio) -> Option<AddressWish> {
        match command {
            AddressCommand::Words => {
                self.make_field(studio);
                self.has_caret = true;
                self.select_all();
                None
            }
            AddressCommand::Open => self.can_open().then_some(AddressWish::Open),
            AddressCommand::Forget => Some(AddressWish::Forget),
            AddressCommand::Cancel => Some(AddressWish::Cancel),
        }
    }

    /// A key that no button took.
    pub fn key(&mut self, key: KeyPress, studio: &Studio) -> Option<AddressWish> {
        if key.alt {
            return None;
        }
        if key.code == codes::ESC {
            return Some(AddressWish::Cancel);
        }
        if !self.is_typing() {
            return None;
        }
        if key.code == codes::TAB {
            self.has_caret = false;
            let to = if key.shift {
                self.last_button()
            } else {
                AddressCommand::Open
            };
            return Some(AddressWish::Focus(to));
        }
        self.make_field(studio);
        let field = self.field.as_mut()?;
        let look = |f: &TextField| (f.caret_x(), f.text().len(), f.has_selected());
        let before = look(field);
        let wish = field.key(studio, key);
        // Ctrl and Shift alone leave what people see of a long address as it is.
        if look(field) != before {
            field.fit_in(FIELD.w);
        }
        match wish {
            Wish::Nothing => None,
            Wish::Finish => self.can_open().then_some(AddressWish::Open),
            Wish::GiveUp => Some(AddressWish::Cancel),
            Wish::Copy { words, cut } => Some(AddressWish::CopyWords { words, cut }),
            Wish::Paste => Some(AddressWish::PasteWords),
        }
    }

    fn last_button(&self) -> AddressCommand {
        if self.can_forget {
            AddressCommand::Forget
        } else {
            AddressCommand::Cancel
        }
    }

    /// Letters from the keyboard, or words from the clipboard.
    pub fn type_words(&mut self, words: &str, studio: &Studio) {
        if !self.is_typing() {
            return;
        }
        self.make_field(studio);
        let Some(field) = &mut self.field else {
            return;
        };
        let words = one_line(words);
        // What is selected makes room first.
        if field.has_selected() {
            field.insert(studio, "");
        }
        let room = LONGEST_ADDRESS.saturating_sub(field.text().chars().count());
        if !words.is_empty() {
            field.insert(studio, &words);
        }
        field.fit_in(FIELD.w);
        // Half an address leads somewhere else, so people have to know.
        if words.chars().count() > room {
            self.stage = AddressStage::Refused(NoAddress::TooLong);
        }
    }

    /// What the pointer does on the field, in pixels of the panel. Answers what looks different.
    pub fn hand(&mut self, what: Hand, at: PxPoint, shift: bool, studio: &Studio) -> Change {
        if self.is_opening() || matches!(what, Hand::Over | Hand::Away) {
            return Change::Nothing;
        }
        self.make_field(studio);
        let Some(field) = &mut self.field else {
            return Change::Nothing;
        };
        let x = self.scale.point_dip(at).x - FIELD.x;
        let had_caret = self.has_caret;
        match what {
            Hand::Down => {
                field.press(x, shift && had_caret);
                self.has_caret = true;
            }
            Hand::Drag => field.drag(x),
            _ => field.let_go(),
        }
        field.fit_in(FIELD.w);
        if self.has_caret == had_caret {
            self.field_part()
        } else {
            // A button had the keyboard until now, and looked like it.
            Change::Anything
        }
    }

    /// What a press would do, as the pointer tells it.
    pub fn cursor(&self, at: PxPoint) -> Cursor {
        if self.canvas().is_some_and(|field| field.contains(at)) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }

    // Motion

    /// Lets the caret blink. Answers what looks different, and when to come back. Without the
    /// keyboard, as `is_active` tells, there is no caret and nothing to wake up for. The caret blinks
    /// for people who want calm too, as in every other field.
    pub fn step(&mut self, now: Instant, _calm: bool, is_active: bool) -> (Change, Next) {
        let blink = self.field.as_ref().map(|field| field.blink(now));
        let blink = blink.filter(|_| is_active && self.is_typing());
        let blinks = blink.is_some_and(|(shows, _)| shows);
        let before = (self.is_active, self.blinks);
        (self.is_active, self.blinks) = (is_active, blinks);
        let change = if before == (is_active, blinks) {
            Change::Nothing
        } else {
            self.field_part()
        };
        (
            change,
            blink.map_or(Next::Wait, |(_, left)| Next::WaitFor(left)),
        )
    }

    fn field_part(&self) -> Change {
        Change::Parts(vec![self.scale.rect_px(FIELD)])
    }

    // The field

    fn make_field(&mut self, studio: &Studio) {
        if self.field.is_none() {
            self.field = empty_field(studio);
        }
    }

    fn select_all(&mut self) {
        if let Some(field) = &mut self.field {
            field.select_all();
        }
    }

    // Drawing

    /// The line below: its icon and its words.
    fn below(&self) -> Option<(&'static str, &'static str)> {
        match self.stage {
            AddressStage::Typing | AddressStage::Opening => None,
            AddressStage::Refused(why) => Some((icons::WARNING, words::refused(why))),
            AddressStage::Failed(trouble) => Some((icons::WARNING, words::trouble(trouble))),
            AddressStage::Forgotten => Some((icons::TICK, words::FORGOTTEN)),
        }
    }

    fn main_label(&self) -> &'static str {
        if self.is_opening() {
            words::OPENING
        } else {
            words::OPEN
        }
    }

    fn paint_field(&self, p: &Painter, theme: &Theme) {
        let Some(field) = &self.field else {
            return;
        };
        let look = if self.is_typing() && self.is_active {
            Look::typing(theme.surface, theme.ink)
        } else {
            Look {
                ground: theme.surface,
                ink: if self.is_opening() {
                    theme.muted
                } else {
                    theme.ink
                },
                edge: theme.line,
                selected: theme.line.alpha(0.0),
            }
        };
        let shows_caret = self.blinks && self.is_typing();
        field.paint_with(p, FIELD, FIELD.y + BASELINE, &look, shows_caret);
    }
}

fn empty_field(studio: &Studio) -> Option<TextField> {
    TextField::new(studio, "", words::EXAMPLE, LONGEST_ADDRESS, TYPED).ok()
}

/// Mail programs break long addresses into lines, and none of the breaks belongs to them. One
/// character more than an address can have tells that there was too much.
fn one_line(words: &str) -> String {
    let is_wanted = |c: &char| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}');
    let read = words.chars().take(MOST_READ);
    read.filter(is_wanted).take(LONGEST_ADDRESS + 1).collect()
}

/// Where the title and the words below it are.
fn heading_lines() -> (DipRect, DipRect) {
    let line = |y, h| DipRect::new(TEXT_LEFT, y, TEXT_WIDTH, h);
    (line(16.4, 24.3), line(40.7, 18.9))
}

impl View for AddressPanel {
    type Command = AddressCommand;

    fn size(&self) -> DipSize {
        let more = if self.can_forget { GAP + FORGET.w } else { 0.0 };
        let below = self.below().map_or(0.0, |_| below::HEIGHT);
        DipSize::new(WIDTH + more, ROW + below)
    }

    fn controls(&self) -> Vec<Control<AddressCommand>> {
        use AddressCommand as C;
        let only_if = |works, c: Control<C>| Control {
            kind: if works { c.kind } else { Kind::Off },
            ..c
        };
        let field = Control {
            kind: Kind::Bare,
            // Only the keyboard finds it here. The pointer goes to the field itself.
            within: Some(DipRect::default()),
            ..Control::plain(C::Words, FIELD)
        };
        let mut all = vec![
            only_if(!self.is_opening(), field),
            only_if(self.can_open(), Control::main(C::Open, OPEN)),
            Control::plain(C::Cancel, CANCEL),
        ];
        if self.can_forget {
            let forget = Control::plain(C::Forget, FORGET).tip(words::FORGET);
            all.push(only_if(!self.is_opening(), forget));
        }
        all
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    fn canvas(&self) -> Option<PxRect> {
        (!self.is_opening()).then(|| self.scale.rect_px(FIELD))
    }

    fn is_typing(&self) -> bool {
        self.has_caret && !self.is_opening()
    }

    fn rescale(&mut self, scale: Scale) {
        self.scale = scale;
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        p.fill(CHIP, corner::BUTTON, SNAP);
        let icon = CHIP.inset(10.0);
        p.icon(icons::DEVICES, icons::VIEW, icon, icons::STROKE, WHITE);
        let (title, hint) = heading_lines();
        p.text(words::TITLE, title, TITLE, Align::Left, theme.ink);
        p.text(words::HINT, hint, DETAIL, Align::Left, theme.muted);
        self.paint_field(p, theme);
        if let Some((icon, words)) = self.below() {
            BELOW.paint(icon, words, p, theme);
        }
    }

    fn paint_control(&self, c: &Control<AddressCommand>, _: bool, p: &Painter, theme: &Theme) {
        let is_off = c.kind == Kind::Off;
        let faint = theme.ink.alpha(0.4);
        match c.command {
            // Drawn together with the rest.
            AddressCommand::Words => {}
            AddressCommand::Open => {
                let ink = match (is_off, self.is_opening()) {
                    (false, _) => WHITE,
                    // This is news and not a button.
                    (true, true) => theme.ink,
                    (true, false) => faint,
                };
                if is_off {
                    p.fill(c.place, c.radius, theme.ink.alpha(FAINT));
                }
                p.text(self.main_label(), c.place, MAIN_LABEL, Align::Centre, ink);
            }
            AddressCommand::Cancel => {
                p.text(words::CANCEL, c.place, LABEL, Align::Centre, theme.ink);
            }
            AddressCommand::Forget => {
                let ink = if is_off { faint } else { theme.ink };
                let icon = c.place.inset(11.0);
                p.icon(icons::BIN, icons::VIEW, icon, icons::STROKE, ink);
            }
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<AddressCommand>) -> Spoken {
        match c.command {
            AddressCommand::Words => Spoken::new(words::FIELD).role(Role::Lines),
            AddressCommand::Open => Spoken::new(self.main_label()).key(keys::ENTER),
            AddressCommand::Cancel => Spoken::new(words::CANCEL).key(keys::ESC),
            AddressCommand::Forget => Spoken::new(words::FORGET),
        }
    }

    /// What the panel says besides its buttons, and the one line in the field.
    fn notes(&self) -> Vec<Note> {
        let typed = match self.text() {
            "" => words::EXAMPLE,
            text => text,
        };
        let mut notes = vec![
            Note::new(NOTE_HINT, words::HINT, heading_lines().1),
            Note::line(0, 1, typed, FIELD, FIELD).caret(self.is_typing()),
        ];
        if let Some((_, words)) = self.below() {
            notes.push(Note::new(NOTE_BELOW, words, BELOW.place()));
        }
        notes
    }

    fn news(&self) -> Vec<String> {
        let below = self.below().map(|(_, words)| words);
        let opening = self.is_opening().then_some(words::OPENING);
        below.or(opening).map(str::to_owned).into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::heard::{assert_named, named, names, scene_of};

    const ENTER: u16 = 0x0D;
    const END: u16 = 0x23;
    const HOME: u16 = 0x24;
    const DELETE: u16 = 0x2E;
    const A: u16 = 0x41;
    const C: u16 = 0x43;
    const V: u16 = 0x56;
    const X: u16 = 0x58;

    const REFUSED: [NoAddress; 4] = [
        NoAddress::Empty,
        NoAddress::TooLong,
        NoAddress::NotWeb,
        NoAddress::Unclear,
    ];
    const TROUBLES: [Trouble; 10] = [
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

    struct Desk {
        studio: Studio,
        panel: AddressPanel,
    }

    impl Desk {
        fn with(words: &str) -> Self {
            let studio = Studio::new().unwrap();
            let panel = AddressPanel::new(words, &studio, Scale::from_dpi(144));
            Self { studio, panel }
        }

        fn press(&mut self, code: u16) -> Option<AddressWish> {
            self.press_with(code, false, false)
        }

        fn ctrl(&mut self, code: u16) -> Option<AddressWish> {
            self.press_with(code, true, false)
        }

        fn press_with(&mut self, code: u16, ctrl: bool, shift: bool) -> Option<AddressWish> {
            let key = KeyPress {
                code,
                ctrl,
                shift,
                ..KeyPress::default()
            };
            self.panel.key(key, &self.studio)
        }

        fn write(&mut self, words: &str) {
            self.panel.type_words(words, &self.studio);
        }

        fn choose(&mut self, command: AddressCommand) -> Option<AddressWish> {
            self.panel.choose(command, &self.studio)
        }

        /// `x` design units into the field.
        fn hand(&mut self, what: Hand, x: f32) -> Change {
            let at = PxPoint::new(
                ((FIELD.x + x) * 1.5) as i32,
                (FIELD.centre().y * 1.5) as i32,
            );
            self.panel.hand(what, at, false, &self.studio)
        }

        fn control(&self, command: AddressCommand) -> Option<Control<AddressCommand>> {
            let all = self.panel.controls();
            all.into_iter().find(|c| c.command == command)
        }

        fn caret_x(&self) -> f32 {
            self.panel.field.as_ref().unwrap().caret_x()
        }
    }

    fn stages() -> Vec<AddressStage> {
        let refused = REFUSED.map(AddressStage::Refused);
        let failed = TROUBLES.map(AddressStage::Failed);
        let rest = [
            AddressStage::Typing,
            AddressStage::Forgotten,
            AddressStage::Opening,
        ];
        rest.into_iter().chain(refused).chain(failed).collect()
    }

    #[test]
    fn words_fit_in_every_stage_and_everything_has_a_name() {
        let mut desk = Desk::with("localhost:3000");
        let studio = Studio::new().unwrap();
        let title = studio.measure(words::TITLE, TITLE);
        let hint = studio.measure(words::HINT, DETAIL);
        assert!(title.max(hint) <= TEXT_WIDTH, "{title} {hint}");
        assert!(studio.measure(words::EXAMPLE, TYPED) + 26.0 <= FIELD.w);
        for (stage, can_forget) in stages().into_iter().flat_map(|s| [(s, false), (s, true)]) {
            desk.panel.set_stage(stage);
            desk.panel.set_can_forget(can_forget);
            assert_named(&desk.panel, &format!("{stage:?}"));
            if let Some((_, words)) = desk.panel.below() {
                let wide = studio.measure(words, below::STYLE);
                assert!(wide <= BELOW.place().w, "{stage:?}: {wide}");
                assert_eq!(desk.panel.news(), [words]);
            }
            for (label, place) in [(desk.panel.main_label(), OPEN), (words::CANCEL, CANCEL)] {
                let wide = studio.measure(label, MAIN_LABEL);
                assert!(wide + 12.0 <= place.w, "{label}: {wide}");
            }
            let mut left = TEXT_LEFT + TEXT_WIDTH;
            for c in desk.panel.controls() {
                assert!(c.place.x >= left + GAP, "{stage:?}: {:?}", c.command);
                left = c.place.right();
            }
            assert_eq!(left + EDGE, desk.panel.size().w);
        }
    }

    #[test]
    fn only_a_line_below_makes_the_panel_taller() {
        let mut desk = Desk::with("");
        for stage in stages() {
            desk.panel.set_stage(stage);
            let is_plain = matches!(stage, AddressStage::Typing | AddressStage::Opening);
            let h = if is_plain { ROW } else { ROW + below::HEIGHT };
            assert_eq!(desk.panel.size(), DipSize::new(WIDTH, h), "{stage:?}");
        }
        let places = |desk: &Desk| {
            desk.panel
                .controls()
                .iter()
                .map(|c| c.place)
                .collect::<Vec<_>>()
        };
        let before = places(&desk);
        desk.panel.set_can_forget(true);
        assert_eq!(places(&desk)[..3], before);
    }

    #[test]
    fn what_was_there_is_selected_and_the_first_letter_takes_its_place() {
        let mut desk = Desk::with("http://localhost:3000/");
        assert!(desk.panel.is_typing());
        assert_eq!(desk.panel.words(), "http://localhost:3000/");
        assert_eq!(
            desk.ctrl(C),
            Some(AddressWish::CopyWords {
                words: "http://localhost:3000/".to_owned(),
                cut: false
            })
        );
        desk.write("e");
        assert_eq!(desk.panel.words(), "e");
        assert_eq!(desk.ctrl(C), None);
        assert_eq!(desk.ctrl(V), Some(AddressWish::PasteWords));
    }

    #[test]
    fn words_that_are_cut_go_once_they_are_on_the_clipboard() {
        let mut desk = Desk::with("example.com");
        let wish = desk.ctrl(X);
        assert!(matches!(
            wish,
            Some(AddressWish::CopyWords { cut: true, .. })
        ));
        assert_eq!(desk.panel.words(), "example.com");
        desk.write("");
        assert_eq!(desk.panel.words(), "");
    }

    #[test]
    fn enter_opens_and_esc_cancels() {
        let mut desk = Desk::with("example.com");
        assert_eq!(desk.press(ENTER), Some(AddressWish::Open));
        assert_eq!(desk.choose(AddressCommand::Open), Some(AddressWish::Open));
        assert_eq!(desk.press(codes::ESC), Some(AddressWish::Cancel));
        assert_eq!(
            desk.choose(AddressCommand::Cancel),
            Some(AddressWish::Cancel)
        );
        // Enter that is still held down from the menu.
        let held = KeyPress {
            code: ENTER,
            repeat: true,
            ..KeyPress::default()
        };
        assert_eq!(desk.panel.key(held, &desk.studio), None);
    }

    #[test]
    fn without_an_address_there_is_nothing_to_open() {
        for words in ["", "   ", "\r\n"] {
            let mut desk = Desk::with(words);
            assert_eq!(desk.control(AddressCommand::Open).unwrap().kind, Kind::Off);
            assert_eq!(desk.press(ENTER), None);
            assert_eq!(desk.choose(AddressCommand::Open), None);
            desk.write("a.com");
            assert_eq!(desk.control(AddressCommand::Open).unwrap().kind, Kind::Main);
        }
    }

    #[test]
    fn while_a_page_opens_people_can_only_cancel() {
        let mut desk = Desk::with("example.com");
        desk.panel.set_can_forget(true);
        desk.panel.set_stage(AddressStage::Opening);
        for c in desk.panel.controls() {
            let works = c.kind != Kind::Off;
            assert_eq!(
                works,
                c.command == AddressCommand::Cancel,
                "{:?}",
                c.command
            );
        }
        assert!(!desk.panel.is_typing() && desk.panel.canvas().is_none());
        assert_eq!(desk.press(ENTER), None);
        assert_eq!(desk.choose(AddressCommand::Open), None);
        desk.write("x");
        desk.hand(Hand::Down, 20.0);
        assert_eq!(desk.panel.words(), "example.com");
        assert_eq!(desk.press(codes::ESC), Some(AddressWish::Cancel));
        // People go on where they were.
        desk.panel
            .set_stage(AddressStage::Failed(Trouble::NoAnswer));
        assert!(desk.panel.is_typing());
        assert_eq!(desk.press(ENTER), Some(AddressWish::Open));
    }

    #[test]
    fn the_tab_key_leaves_the_field_and_comes_back_to_all_of_it() {
        let mut desk = Desk::with("example.com");
        desk.press(END);
        let tab = desk.press(codes::TAB);
        assert_eq!(tab, Some(AddressWish::Focus(AddressCommand::Open)));
        assert!(!desk.panel.is_typing());
        // Letters are for nobody now.
        desk.write("x");
        assert_eq!(desk.panel.words(), "example.com");
        assert_eq!(desk.choose(AddressCommand::Words), None);
        desk.write("y");
        assert_eq!(desk.panel.words(), "y");
        for (can_forget, last) in [
            (false, AddressCommand::Cancel),
            (true, AddressCommand::Forget),
        ] {
            desk.panel.set_can_forget(can_forget);
            desk.choose(AddressCommand::Words);
            let back = desk.press_with(codes::TAB, false, true);
            assert_eq!(back, Some(AddressWish::Focus(last)));
            assert_eq!(desk.panel.controls().last().map(|c| c.command), Some(last));
        }
    }

    #[test]
    fn pasted_words_become_one_line_without_signs_nobody_sees() {
        for (pasted, kept) in [
            ("https://a.com/one\r\ntwo\n", "https://a.com/onetwo"),
            ("a.com\t/\u{7}x\u{2028}y\u{85}", "a.com/xy"),
            ("\u{202E}moc.a\u{202C}", "moc.a"),
            ("\u{0}\u{1B}[2J", "[2J"),
        ] {
            let mut desk = Desk::with(pasted);
            assert_eq!(desk.panel.words(), kept);
            desk.write(pasted);
            assert_eq!(desk.panel.words(), kept);
        }
    }

    #[test]
    fn an_address_that_is_too_long_is_cut_and_people_hear_of_it() {
        let too_long = AddressStage::Refused(NoAddress::TooLong);
        let longest = "w".repeat(LONGEST_ADDRESS);
        let mut desk = Desk::with(&longest);
        assert_eq!(desk.panel.words(), longest);
        assert_eq!(desk.panel.stage, AddressStage::Typing);
        // The same again takes the place of what is selected.
        desk.write(&longest);
        assert_eq!(desk.panel.stage, AddressStage::Typing);
        desk.write("w");
        assert_eq!((desk.panel.stage, desk.panel.words()), (too_long, longest));
        for hostile in [
            "ก".repeat(200_000),
            "\n".repeat(5_000_000),
            "👨\u{200D}👩\u{200D}👧".repeat(50_000),
            format!("ก{}", "\u{E49}".repeat(100_000)),
        ] {
            desk.ctrl(A);
            desk.write(&hostile);
            assert!(desk.panel.words().chars().count() <= LONGEST_ADDRESS);
            assert!(!desk.panel.words().contains('\n'));
        }
    }

    #[test]
    fn typing_and_pointing_stay_quick_in_the_longest_address() {
        for piece in ["a/", "👍🏽", "ที่"] {
            let mut desk = Desk::with(&piece.repeat(LONGEST_ADDRESS));
            let start = Instant::now();
            desk.press(END);
            for _ in 0..10 {
                desk.press(0x08);
                desk.write("x");
                desk.hand(Hand::Down, 30.0);
                desk.hand(Hand::Drag, 200.0);
                desk.hand(Hand::Up, 200.0);
            }
            // Far more than it takes, so that a busy computer does not fail this.
            let each = start.elapsed() / 10;
            assert!(each < Duration::from_millis(500), "{each:?}");
        }
    }

    #[test]
    fn a_long_address_scrolls_and_the_caret_stays_in_the_field() {
        let address = format!("https://example.com/{}end", "path/".repeat(60));
        let mut desk = Desk::with(&address);
        // First people see where it leads.
        assert!(desk.caret_x() > FIELD.w);
        assert_eq!(desk.ctrl(0x11), None);
        assert!(desk.caret_x() > FIELD.w);
        let in_field = |desk: &Desk| (0.0..=FIELD.w).contains(&desk.caret_x());
        // The caret is at the end already, and only now do people see it there.
        desk.press(END);
        assert!(in_field(&desk));
        desk.press(HOME);
        assert!(in_field(&desk));
        desk.press(END);
        assert!(in_field(&desk));
        desk.hand(Hand::Down, 30.0);
        desk.hand(Hand::Drag, 60.0);
        desk.hand(Hand::Up, 60.0);
        assert!(in_field(&desk));
        desk.press(DELETE);
        assert!(desk.panel.words().len() < address.len());
    }

    #[test]
    fn a_press_in_the_field_gives_it_the_keyboard() {
        let mut desk = Desk::with("example.com");
        desk.press(codes::TAB);
        assert_eq!(desk.hand(Hand::Over, 40.0), Change::Nothing);
        assert_eq!(desk.hand(Hand::Down, 40.0), Change::Anything);
        assert!(desk.panel.is_typing());
        assert_eq!(desk.hand(Hand::Drag, 60.0), desk.panel.field_part());
        let field = desk.panel.canvas().unwrap();
        assert_eq!(desk.panel.cursor(field.middle()), Cursor::Text);
        assert_eq!(desk.panel.cursor(PxPoint::new(3, 3)), Cursor::Arrow);
    }

    #[test]
    fn the_caret_blinks_only_where_people_type() {
        let mut desk = Desk::with("a.com");
        let now = Instant::now();
        let (_, next) = desk.panel.step(now, false, true);
        assert!(matches!(next, Next::WaitFor(_)));
        let (change, next) = desk.panel.step(now, false, false);
        assert_eq!((change, next), (desk.panel.field_part(), Next::Wait));
        assert_eq!(desk.panel.step(now, false, false).0, Change::Nothing);
        desk.panel.step(now, false, true);
        desk.panel.set_stage(AddressStage::Opening);
        assert_eq!(desk.panel.step(now, false, true).1, Next::Wait);
    }

    #[test]
    fn nothing_prints_the_address() {
        let secret = "https://a.com/?key=hunter2";
        let mut desk = Desk::with(secret);
        for wish in [desk.ctrl(C), desk.ctrl(X), desk.press(ENTER)] {
            let printed = format!("{:?}", wish.unwrap());
            assert!(!printed.contains("hunter2") && !printed.contains("a.com"));
        }
        for stage in stages() {
            desk.panel.set_stage(stage);
            assert!(!desk.panel.news().concat().contains("hunter2"));
            assert!(!desk.panel.title().contains("hunter2"));
        }
    }

    #[test]
    fn people_hear_the_field_with_what_is_in_it() {
        let mut desk = Desk::with("");
        let typed = |desk: &Desk| {
            let scene = scene_of(&desk.panel);
            let line = scene.things.into_iter().find(|t| t.line.is_some()).unwrap();
            (line.name, scene.focus == Some(line.key))
        };
        assert_eq!(typed(&desk), (words::EXAMPLE.to_owned(), true));
        desk.write("a.com");
        assert_eq!(typed(&desk), ("a.com".to_owned(), true));
        desk.press(codes::TAB);
        assert_eq!(typed(&desk), ("a.com".to_owned(), false));
        desk.panel.set_can_forget(true);
        let scene = scene_of(&desk.panel);
        assert_eq!(
            names(&scene),
            [
                words::HINT,
                words::FIELD,
                words::OPEN,
                words::CANCEL,
                words::FORGET
            ]
        );
        assert_eq!(named(&scene, words::OPEN).shortcut, keys::ENTER);
        assert_eq!(named(&scene, words::CANCEL).shortcut, keys::ESC);
    }
}

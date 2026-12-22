//! The window in which people draw on a picture. What the tools do is in `application::edit`; this
//! turns the pointer, the keys and the buttons into that, and shows the result.

mod font_list;
mod icon_grid;
mod line_menu;
mod long;
mod look;
mod plan;
mod popup;
#[cfg(test)]
mod tests;

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

use application::{
    edit::{Editing, Picked, Released, Spot, Tool, Under},
    ports::PortError,
};
use domain::{
    document::{
        Badge, Bend, Choices, Document, DocumentError, Figure, Fit, Handle, Head, Icon, Lettering,
        LineStyle, LineWidth, Mark, MarkId, PicRect, Shape, Swatch,
    },
    geometry::{DipPoint, DipRect, PxPoint, PxRect, PxSize, Scale},
    motion::{self, Motion, mix},
    picture::Picture,
};
use platform::event_loop::Next;

use crate::{
    inbox::{Cursor, KeyPress},
    painter::{Studio, Type},
    panel::{Control, Hand},
    sheet,
    strings::editor as words,
    text_field::{self, TextField, Wish},
};
use font_list::FontList;
use icon_grid::IconGrid;
use line_menu::{LineMenu, Offer};
use long::Travel;
use plan::{Plan, Tray};
use popup::{Answer, Popup, keys};

/// Most characters of one text. More belongs into a document.
pub const MOST_TYPED: usize = 200;
/// How far off a mark the pointer may be, in design units.
const REACH: f32 = 8.0;
/// What looks different after people did something.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Nothing,
    /// Only these places of the window.
    Parts(Vec<PxRect>),
    Anything,
}

impl Change {
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Nothing, only) | (only, Self::Nothing) => only,
            (Self::Parts(mut parts), Self::Parts(more)) => {
                parts.extend(more);
                Self::Parts(parts)
            }
            _ => Self::Anything,
        }
    }
}

/// What a movement of the hand changes, as it is at one moment.
enum InHand {
    Mark(Mark),
    Crop(PicRect),
}

/// Drawing may begin this far beside the picture, because people aim at its edge.
const BESIDE: f32 = 24.0;
/// Text that people type is never smaller than this on the screen, however small the picture.
const LEAST_TYPED: f32 = 16.0;
/// The field stays at least this wide, also over a tiny picture.
const LEAST_FIELD: f32 = 240.0;

/// How far Shift and an arrow key move something, in pixels of the picture.
const FAR: f32 = 10.0;
/// A second Enter that comes within this time still belongs to the words.
const SOON: Duration = Duration::from_millis(600);
/// Long enough to read two short sentences.
const WARNING_STAYS: Duration = Duration::from_secs(7);

/// Where the picture goes when people are done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    Clipboard,
    Set,
    Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorCommand {
    Undo,
    Redo,
    /// Takes away what was touched last.
    Delete,
    Read,
    Pin,
    Save,
    /// Copies, or puts the picture back where it came from.
    Main,
    /// Sends the window down to the taskbar.
    Minimise,
    /// The window takes all of the screen, or goes back to its usual size.
    FillScreen,
    Close,
    Tool(Tool),
    Backdrop,
    Colour(Swatch),
    /// Opens or closes the list of fonts.
    Fonts,
    /// The font in this row of the list.
    Font(usize),
    /// The next size of letters.
    Smaller,
    Larger,
    Badge(Badge),
    /// Where the step numbers begin.
    CountDown,
    CountUp,
    Figure(Figure),
    /// Figures are full of colour, or only a line again.
    Filled,
    /// Opens or closes the icons.
    Icons,
    Icon(Icon),
    /// Opens or closes the lines.
    Lines,
    Width(LineWidth),
    Thinner,
    Thicker,
    Style(LineStyle),
    Bend(Bend),
    Head(Head),
    /// Chooses a picture from a file to put on this one.
    Browse,
    /// Finds what is private in the picture and covers it.
    FindPrivate,
    StopFinding,
    /// Answers to the question before closing.
    Lose,
    Keep,
}

/// What the editor needs somebody else for.
#[derive(Clone, PartialEq, Eq)]
pub enum Want {
    /// Put the finished picture on the clipboard.
    Copy,
    Save,
    Pin,
    Read,
    /// Put the finished picture where it belongs, then close.
    Finish,
    Close,
    /// Put these words on the clipboard. With `cut` the field loses them once they are there.
    CopyWords {
        words: String,
        cut: bool,
    },
    /// Type the words that are on the clipboard.
    PasteWords,
    /// Say that the picture is too large for a backdrop.
    TooLarge,
    /// Say that the picture is full of marks.
    TooMany,
    /// Let people choose a picture from their files.
    Browse,
    /// Say that there is no room for more pictures.
    TooManyPictures,
    /// Find what is private in the picture and cover it.
    FindPrivate,
    StopFinding,
    /// The window has another size now, and goes to the middle of its screen.
    Reshape,
    /// Send the window down to the taskbar.
    Minimise,
}

impl std::fmt::Debug for Want {
    /// Never prints the words: they are private.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Copy => "Copy",
            Self::Save => "Save",
            Self::Pin => "Pin",
            Self::Read => "Read",
            Self::Finish => "Finish",
            Self::Close => "Close",
            Self::CopyWords { words, cut } => {
                let count = words.chars().count();
                return write!(f, "CopyWords({count} characters, cut: {cut})");
            }
            Self::PasteWords => "PasteWords",
            Self::TooLarge => "TooLarge",
            Self::TooMany => "TooMany",
            Self::Browse => "Browse",
            Self::TooManyPictures => "TooManyPictures",
            Self::FindPrivate => "FindPrivate",
            Self::StopFinding => "StopFinding",
            Self::Reshape => "Reshape",
            Self::Minimise => "Minimise",
        };
        f.write_str(name)
    }
}

/// What worked just now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    Copied,
    Saved,
    Pinned,
    /// A picture from a file is on this one.
    Placed,
}

/// Text that people are typing on the picture.
struct Writing {
    spot: Spot,
    /// What was there before.
    before: String,
    /// How the words looked then.
    looked: (Lettering, Swatch),
    field: TextField,
    place: DipRect,
    /// How far above the foot of the words it reaches.
    above: f32,
    /// Whether the caret was there when it was drawn last.
    caret: bool,
}

/// The picture settles into a new shape.
struct Pop {
    motion: Motion,
    from: f32,
    since: Instant,
    /// The picture without marks, as it is shown when nothing moves.
    sheet: RefCell<Option<Picture>>,
}

/// What `dress` drew. When this changes it has to draw again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dressed {
    /// The place of the picture.
    seen: PxRect,
    /// Nothing for a long picture: its rows move, and `set_out` draws them.
    sheet: Option<Fit>,
    background: Option<Swatch>,
    settles: bool,
    bar: Bar,
}

/// What is below the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bar {
    Nothing,
    /// The button for choosing a picture.
    Pictures,
    /// The button for finding what is private.
    Covers,
    Colours(Tray),
    Question,
}

pub struct Editor {
    editing: Editing,
    home: Home,
    /// The app ends once the question is answered.
    ends_app: bool,
    plan: Plan,
    scale: Scale,
    /// The part of the screen that windows can use.
    free: PxSize,
    writing: Option<Writing>,
    /// What the pointer is at. Nothing where a press would do nothing.
    under: Option<Under>,
    /// What the pointer did last, where, and whether Shift was down. A long picture moves under it.
    last_hand: (Hand, PxPoint, bool),
    travel: Travel,
    is_asking: bool,
    /// Somebody is looking for what is private in the picture.
    is_finding: bool,
    /// What is open above the bar.
    popup: Option<Popup>,
    done: Option<(Done, Instant)>,
    /// What did not work, and what to do about it.
    warning: Option<(Cow<'static, str>, Instant)>,
    /// When people typed words to their end.
    wrote: Option<Instant>,
    pop: Option<Pop>,
    /// How large the picture is drawn while it settles.
    grown: f32,
    /// When the last step was, and whether it went back.
    stepped: Option<(Instant, bool)>,
    /// How much of the marks shows after it.
    fresh: f32,
    dressed: Cell<Option<Dressed>>,
}

impl Editor {
    /// `free` is the part of the screen that windows can use.
    pub fn new(editing: Editing, home: Home, scale: Scale, free: PxSize) -> Self {
        Self {
            plan: Plan::new(editing.document(), scale, free, false),
            editing,
            home,
            ends_app: false,
            scale,
            free,
            writing: None,
            under: None,
            last_hand: (Hand::Away, PxPoint::default(), false),
            travel: Travel::default(),
            is_asking: false,
            is_finding: false,
            popup: None,
            done: None,
            warning: None,
            wrote: None,
            pop: None,
            grown: 1.0,
            stepped: None,
            fresh: 1.0,
            dressed: Cell::new(None),
        }
    }

    /// Takes all of the screen from the start, if people want it so.
    pub fn filling_screen(mut self, fills: bool) -> Self {
        self.plan = Plan::new(self.document(), self.scale, self.free, fills);
        self
    }

    /// Whether the window takes all of the screen.
    pub fn fills_screen(&self) -> bool {
        self.plan.fills
    }

    /// Whether filling the screen, or going back, changes the size of the window. A large picture
    /// takes all of the screen anyway.
    pub fn can_fill(&self) -> bool {
        let other = Plan::new(self.document(), self.scale, self.free, !self.plan.fills);
        other.size != self.plan.size
    }

    /// Where the picture goes can change while people edit it: its set may take it in or lose it.
    /// `ends_app` says that the app waits for an answer to end. Answers whether that looks different.
    pub fn expect(&mut self, home: Home, ends_app: bool) -> bool {
        let is_new = (self.home, self.ends_app) != (home, ends_app);
        (self.home, self.ends_app) = (home, ends_app);
        is_new
    }

    /// The picture as it is now.
    pub fn document(&self) -> &Document {
        self.editing.document()
    }

    /// What people chose last for marks that can look one way or another.
    pub fn choices(&self) -> &Choices {
        self.editing.choices()
    }

    /// The tool in the hand.
    pub fn tool(&self) -> Tool {
        self.editing.tool()
    }

    /// A number that only this state of the picture has.
    pub fn revision(&self) -> u64 {
        self.editing.revision()
    }

    /// The finished picture, without what people are still typing.
    pub fn finished(&self, studio: &Studio) -> Result<Picture, PortError> {
        sheet::finished(studio, self.document())
    }

    /// Where the picture is on the window, or what people see of a long one.
    pub fn sheet_place(&self) -> PxRect {
        self.fit().seen()
    }

    pub fn is_asking(&self) -> bool {
        self.is_asking
    }

    pub fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    /// Closing now would lose something.
    pub fn is_dirty(&self) -> bool {
        self.editing.is_dirty() || self.has_typed()
    }

    fn has_typed(&self) -> bool {
        self.writing
            .as_ref()
            .is_some_and(|w| w.field.text().trim() != w.before.trim())
    }

    /// Something worked. `revision` is the state of the picture that it worked for.
    pub fn show_done(&mut self, done: Done, revision: u64) {
        // A copy or a file is not yet the picture in the set or on the pin.
        if self.home == Home::Clipboard {
            self.editing.mark_safe_as(revision);
        }
        self.done = Some((done, Instant::now()));
        self.is_asking &= self.is_dirty();
    }

    /// The picture as it was at `revision` is where it belongs, and people can go on with it.
    pub fn show_kept(&mut self, revision: u64) {
        self.editing.mark_safe_as(revision);
        self.done = Some((Done::Copied, Instant::now()));
        self.is_asking &= self.is_dirty();
    }

    /// The picture as it was at `revision` is no longer anywhere else.
    pub fn show_lost(&mut self, revision: u64) {
        self.editing.mark_lost(revision);
    }

    /// Whether there is work that would be lost, but for words that people are still typing.
    pub fn has_unsaved_marks(&self) -> bool {
        self.editing.is_dirty()
    }

    /// Says what did not work where people are looking, until they go on or have had the time to read it.
    pub fn warn(&mut self, words: impl Into<Cow<'static, str>>) {
        // What lies over the picture would hide it.
        self.popup = None;
        self.warning = Some((words.into(), Instant::now()));
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_ref().map(|(words, _)| &**words)
    }

    /// The window stands on another screen now. Typing goes on.
    pub fn arrange(&mut self, scale: Scale, free: PxSize, studio: &Studio) {
        self.reshaped(|editor| {
            (editor.scale, editor.free) = (scale, free);
            editor.plan = Plan::new(editor.document(), scale, free, editor.plan.fills);
        });
        self.lay_out(studio);
    }

    /// Takes all of the screen, or goes back to the usual size. Typing goes on.
    fn fill_screen(&mut self, studio: &Studio) -> Option<Want> {
        self.reshaped(|e| e.plan = Plan::new(e.document(), e.scale, e.free, !e.plan.fills));
        self.lay_out(studio);
        Some(Want::Reshape)
    }

    /// What lies on the window finds its place again, after the window got another size.
    fn lay_out(&mut self, studio: &Studio) {
        self.under = None;
        self.lay_field(studio);
        let tray = self.tray();
        if let Some(popup) = &mut self.popup {
            popup.lay(&self.plan, tray);
        }
    }

    fn fit(&self) -> Fit {
        let room = self.scale.rect_px(self.plan.room());
        let largest = self.plan.largest_zoom();
        Fit::up_to(self.document(), room, largest).scrolled(self.scale.px(self.travel.at()))
    }

    fn bar(&self) -> Bar {
        // A colour would change nothing that people can see.
        let is_colourless = matches!(
            self.editing.tool(),
            Tool::Picture | Tool::Cover | Tool::Crop
        ) && self.editing.picked() != Picked::Backdrop;
        match self.editing.tool() {
            _ if self.is_asking => Bar::Question,
            // Whatever is in the hand meanwhile, people see that it goes on and can stop it.
            _ if self.is_finding => Bar::Covers,
            Tool::Picture if is_colourless => Bar::Pictures,
            Tool::Cover if is_colourless => Bar::Covers,
            _ if is_colourless => Bar::Nothing,
            _ => Bar::Colours(self.tray()),
        }
    }

    /// What the tool in the hand adds to the colours.
    fn tray(&self) -> Tray {
        match self.editing.tool() {
            _ if self.editing.picked() == Picked::Backdrop => Tray::Nothing,
            Tool::Text => Tray::Font,
            Tool::Step => Tray::Badges,
            Tool::Figure => Tray::Figures,
            Tool::Icon => Tray::Icon,
            Tool::Pen | Tool::Arrow => Tray::Line,
            _ => Tray::Nothing,
        }
    }

    fn look_of_dress(&self) -> Dressed {
        let fit = self.fit();
        Dressed {
            seen: fit.seen(),
            sheet: (!fit.is_long()).then_some(fit),
            background: self.document().background(),
            settles: self.pop.is_some(),
            bar: self.bar(),
        }
    }

    /// Something changed that `dress` draws.
    pub fn needs_dress(&self) -> bool {
        self.dressed.get() != Some(self.look_of_dress())
    }

    // Buttons and keys

    pub fn choose(&mut self, command: EditorCommand, studio: &Studio) -> Option<Want> {
        // What does nothing leaves everything as it was.
        if command == EditorCommand::FillScreen && !self.can_fill() {
            return None;
        }
        // Whatever people do, what was open has done its part.
        let popup = self.popup.take();
        self.warning = None;
        // Colours and letters are for the words that people are typing, too, and the size of the
        // window changes nothing about them.
        let keeps_writing = matches!(
            command,
            EditorCommand::Colour(_)
                | EditorCommand::Fonts
                | EditorCommand::Font(_)
                | EditorCommand::Smaller
                | EditorCommand::Larger
                | EditorCommand::Minimise
                | EditorCommand::FillScreen
        );
        if !keeps_writing {
            let full = self.finish_writing(studio);
            // A step back makes room for the words, and people can always leave.
            let goes_on = matches!(
                command,
                EditorCommand::Undo | EditorCommand::Close | EditorCommand::Lose
            );
            if full.is_some() && !goes_on {
                return full;
            }
        }
        let was_asking = std::mem::take(&mut self.is_asking);
        match command {
            EditorCommand::Undo => self.take_step(Editing::undo, true),
            EditorCommand::Redo => self.take_step(Editing::redo, false),
            EditorCommand::Delete => self.delete(),
            EditorCommand::Read => return Some(Want::Read),
            EditorCommand::Pin => return Some(Want::Pin),
            EditorCommand::Save => return Some(Want::Save),
            EditorCommand::Main => {
                return Some(match self.home {
                    Home::Clipboard => Want::Copy,
                    Home::Set | Home::Pin => Want::Finish,
                });
            }
            EditorCommand::Close => {
                self.is_asking = was_asking;
                return self.leave();
            }
            // The question stays until people answer it.
            EditorCommand::Minimise => {
                self.is_asking = was_asking;
                return Some(Want::Minimise);
            }
            EditorCommand::FillScreen => {
                self.is_asking = was_asking;
                return self.fill_screen(studio);
            }
            EditorCommand::Tool(tool) => {
                self.editing.take(tool);
                // Another tool takes hold of other marks.
                self.under = None;
                // Nobody can know which icon would come.
                if tool == Tool::Icon && self.choices().icon.is_none() {
                    self.open_icons();
                }
                // The tool has nothing to take hold of before that.
                if tool == Tool::Picture && !self.has_pictures() {
                    return Some(Want::Browse);
                }
            }
            EditorCommand::Browse => return Some(Want::Browse),
            EditorCommand::FindPrivate => return Some(Want::FindPrivate),
            EditorCommand::StopFinding => return Some(Want::StopFinding),
            EditorCommand::Backdrop => {
                if self.reshaped(|e| e.editing.toggle_backdrop()).is_err() {
                    return Some(Want::TooLarge);
                }
                self.pop(motion::BACKDROP, motion::BACKDROP_FROM_SCALE);
            }
            EditorCommand::Colour(colour) => self.editing.choose(colour),
            EditorCommand::Badge(badge) => self.editing.choose_badge(badge),
            EditorCommand::CountDown | EditorCommand::CountUp => {
                let now = self.editing.first_number();
                let next = if command == EditorCommand::CountUp {
                    now.saturating_add(1)
                } else {
                    now.saturating_sub(1)
                };
                self.editing.choose_first_number(next);
            }
            EditorCommand::Figure(figure) => {
                let is_filled = self.choices().is_filled;
                self.editing.choose_figure(figure, is_filled);
            }
            EditorCommand::Filled => {
                let Choices {
                    figure, is_filled, ..
                } = *self.choices();
                self.editing.choose_figure(figure, !is_filled);
            }
            EditorCommand::Icons if !matches!(popup, Some(Popup::Icons(_))) => self.open_icons(),
            EditorCommand::Icon(icon) => self.editing.choose_icon(icon),
            EditorCommand::Fonts if popup.is_none() => self.open_fonts(studio),
            EditorCommand::Lines if !matches!(popup, Some(Popup::Lines(_))) => self.open_lines(),
            EditorCommand::Fonts | EditorCommand::Icons | EditorCommand::Lines => {}
            EditorCommand::Width(_)
            | EditorCommand::Thinner
            | EditorCommand::Thicker
            | EditorCommand::Style(_)
            | EditorCommand::Bend(_)
            | EditorCommand::Head(_) => {
                // It was open and stays so.
                self.popup = popup;
                self.use_line(command);
            }
            EditorCommand::Font(row) => {
                if let Some(Popup::Fonts(list)) = popup
                    && let Some(font) = list.font(row)
                {
                    let size = self.choices().letters.size;
                    self.use_letters(Lettering { font, size }, studio);
                }
            }
            EditorCommand::Smaller | EditorCommand::Larger => {
                let mut letters = self.choices().letters.clone();
                let next = if command == EditorCommand::Larger {
                    letters.size.larger()
                } else {
                    letters.size.smaller()
                };
                if let Some(size) = next {
                    letters.size = size;
                    self.use_letters(letters, studio);
                }
            }
            // The question stays in sight while the window closes, and if keeping fails.
            EditorCommand::Lose => {
                self.is_asking = was_asking;
                return Some(Want::Close);
            }
            EditorCommand::Keep => {
                self.is_asking = was_asking;
                return Some(Want::Finish);
            }
        }
        None
    }

    fn has_pictures(&self) -> bool {
        self.document().placed().next().is_some()
    }

    /// No picture that is put on this one needs to be larger.
    pub fn picture_size(&self) -> PxSize {
        self.document().picture().size()
    }

    /// Puts a picture that people chose on this one. Answers what to say if there is no room for it.
    pub fn place(&mut self, picture: Picture, studio: &Studio) -> Option<Want> {
        if let Some(full) = self.finish_writing(studio) {
            return Some(full);
        }
        self.popup = None;
        self.under = None;
        // People went on working, so they no longer want to leave.
        self.is_asking = false;
        match self.editing.place(picture, self.seen_of_picture()) {
            Ok(()) => {
                self.reveal_picked();
                self.done = Some((Done::Placed, Instant::now()));
                None
            }
            Err(DocumentError::TooManyPixels) => Some(Want::TooManyPictures),
            Err(_) => Some(Want::TooMany),
        }
    }

    /// Somebody looks for what is private in the picture, or no longer does.
    pub fn show_finding(&mut self, is_finding: bool) {
        self.is_finding = is_finding;
    }

    /// People are drawing or typing, so nothing else may change the picture right now.
    pub fn is_in_use(&self) -> bool {
        self.is_writing() || self.editing.is_dragging()
    }

    /// Covers these places of the finished picture, in one step.
    pub fn cover(&mut self, places: &[PxRect]) -> Result<(), DocumentError> {
        let document = self.document();
        let places = places.iter().filter_map(|r| document.from_output(*r));
        let places: Vec<_> = places.collect();
        self.popup = None;
        self.under = None;
        self.editing.cover_all(&places)
    }

    pub fn has_covers(&self) -> bool {
        let mut marks = self.document().marks().iter();
        marks.any(|mark| matches!(mark.shape, Shape::Cover { .. }))
    }

    /// What people see of the picture now.
    fn seen_of_picture(&self) -> PicRect {
        let fit = self.fit();
        let seen = fit.seen();
        let first = fit.to_picture(seen.origin());
        let last = fit.to_picture(PxPoint::new(seen.right(), seen.bottom()));
        PicRect::between(first, last)
    }

    fn open_fonts(&mut self, studio: &Studio) {
        self.popup = Some(Popup::Fonts(FontList::new(
            studio.installed_fonts(),
            self.choices().letters.font.as_ref(),
            self.plan.popup(self.plan.fonts_button(), font_list::SIZE),
        )));
    }

    fn open_icons(&mut self) {
        let place = self.plan.popup(self.plan.icons_button(), icon_grid::SIZE);
        self.popup = Some(Popup::Icons(IconGrid::new(self.choices().icon, place)));
    }

    fn open_lines(&mut self) {
        let offer = self.offer();
        let button = self.plan.line_button(self.tray());
        let place = self.plan.popup(button, line_menu::size(offer));
        let menu = LineMenu::new(self.choices().clone(), offer, place);
        self.popup = Some(Popup::Lines(menu));
    }

    /// What people can choose for the lines of the tool in the hand.
    fn offer(&self) -> Offer {
        match self.editing.tool() {
            Tool::Icon => Offer::Widths,
            Tool::Arrow => Offer::Arrows,
            _ => Offer::Styles,
        }
    }

    /// For the mark that was touched last, and for what comes next.
    fn use_line(&mut self, command: EditorCommand) {
        let now = self.choices().line.width;
        match command {
            EditorCommand::Width(width) => self.editing.choose_width(width),
            EditorCommand::Thinner => self.editing.choose_width(now.changed(-1.0)),
            EditorCommand::Thicker => self.editing.choose_width(now.changed(1.0)),
            EditorCommand::Style(style) => self.editing.choose_style(style),
            EditorCommand::Bend(bend) => self.editing.choose_bend(bend),
            EditorCommand::Head(head) => self.editing.choose_head(head),
            _ => return,
        }
        let now = self.editing.choices().clone();
        if let Some(Popup::Lines(menu)) = &mut self.popup {
            menu.show(now);
        }
    }

    /// The pointer went to this spot with the knob of the widths in its hand, if `is_press` or before.
    fn slide_width(&mut self, at: PxPoint, is_press: bool) {
        let at = self.scale.point_dip(at);
        let Some(Popup::Lines(menu)) = &mut self.popup else {
            return;
        };
        let width = if is_press {
            menu.press(at)
        } else {
            menu.slide(at)
        };
        if let Some(width) = width.filter(|width| *width != self.choices().line.width) {
            self.use_line(EditorCommand::Width(width));
        }
    }

    /// What is full of colour has no line.
    fn has_line(&self) -> bool {
        self.editing.tool() != Tool::Figure || !self.choices().is_filled
    }

    /// For the text that was touched last, and for what comes next.
    fn use_letters(&mut self, letters: Lettering, studio: &Studio) {
        let next = self.editing.in_letters(&letters, |document, at, words| {
            sheet::seat(studio, document, at, words, &letters)
        });
        self.editing.choose_letters(letters, next);
        self.lay_field(studio);
    }

    /// People want to close the window. With work that would be lost it asks first.
    pub fn leave(&mut self) -> Option<Want> {
        self.is_asking = self.is_dirty();
        (!self.is_asking).then_some(Want::Close)
    }

    /// The Esc key takes back the smallest thing that is going on. While people type, it belongs to the
    /// text box and does not come here.
    pub fn escape(&mut self) -> Option<Want> {
        self.popup = None;
        self.warning = None;
        if self.editing.call_off() || std::mem::take(&mut self.is_asking) || self.editing.unpick() {
            return None;
        }
        self.leave()
    }

    /// A key that no button took.
    pub fn key(&mut self, key: KeyPress, studio: &Studio) -> Option<Want> {
        match self.popup.as_mut().map(|popup| popup.key(key)) {
            None | Some(Answer::NotMine) => {}
            Some(Answer::Nothing) => return None,
            Some(Answer::Take(command)) => return self.choose(command, studio),
            Some(Answer::Close) => {
                self.popup = None;
                return None;
            }
        }
        if self.is_writing() && !self.is_for_picture(key) {
            return self.type_key(key, studio);
        }
        if key.alt {
            return None;
        }
        if !key.ctrl && self.popup.is_none() && self.nudge(key) {
            return None;
        }
        let is_plain = !key.ctrl && !key.shift;
        if is_plain && self.popup.is_none() && self.scroll_by_key(key.code) {
            return None;
        }
        let command = match (key.ctrl, key.shift, key.code) {
            (true, false, Z) => EditorCommand::Undo,
            (true, false, Y) | (true, true, Z) => EditorCommand::Redo,
            _ if key.repeat => return None,
            // Copies this one picture, wherever it belongs.
            (true, false, C | INSERT) => {
                let full = self.finish_writing(studio);
                if full.is_some() {
                    return full;
                }
                self.is_asking = false;
                return Some(Want::Copy);
            }
            (true, false, S) => EditorCommand::Save,
            (false, false, keys::F11) => EditorCommand::FillScreen,
            (false, false, keys::ENTER) => {
                // Who ends words with two of them does not want to leave.
                let is_second = self.wrote.is_some_and(|at| at.elapsed() < SOON);
                return (!is_second).then_some(Want::Finish);
            }
            (false, _, DELETE | BACKSPACE) => {
                self.delete();
                return None;
            }
            (false, false, code) => TOOL_KEYS.iter().find(|(key, _)| *key == code)?.1,
            _ => return None,
        };
        self.choose(command, studio)
    }

    /// Whether a key that comes while people type is meant for the picture, because the words have
    /// no use for it.
    fn is_for_picture(&self, key: KeyPress) -> bool {
        let has_selected = self
            .writing
            .as_ref()
            .is_some_and(|w| w.field.has_selected());
        if key.code == keys::F11 {
            return !key.ctrl && !key.alt && !key.shift;
        }
        let is_free = match key.code {
            S | Y | Z => true,
            C | INSERT => !has_selected,
            _ => false,
        };
        key.ctrl && !key.alt && is_free
    }

    /// The arrow keys move what was touched last. Answers whether this was one of them, and there was
    /// something to move.
    fn nudge(&mut self, key: KeyPress) -> bool {
        let (x, y) = match key.code {
            keys::LEFT => (-1.0, 0.0),
            keys::UP => (0.0, -1.0),
            keys::RIGHT => (1.0, 0.0),
            keys::DOWN => (0.0, 1.0),
            _ => return false,
        };
        let far = if key.shift { FAR } else { 1.0 };
        let moved = self.editing.nudge(x * far, y * far);
        if moved {
            self.reveal_picked();
        }
        moved
    }

    fn delete(&mut self) {
        self.reshaped(|editor| editor.editing.delete());
        // It may have been under the pointer.
        self.under = None;
    }

    fn take_step(&mut self, step: fn(&mut Editing) -> bool, is_back: bool) {
        if self.reshaped(|editor| step(&mut editor.editing)) {
            self.stepped = Some((Instant::now(), is_back));
            // The mark under the pointer may be gone.
            self.under = None;
        }
    }

    // Typing

    fn type_key(&mut self, key: KeyPress, studio: &Studio) -> Option<Want> {
        let wish = self.writing.as_mut()?.field.key(studio, key);
        let want = match wish {
            Wish::Nothing => None,
            Wish::Finish => {
                self.wrote = Some(Instant::now());
                self.finish_writing(studio)
            }
            Wish::GiveUp => {
                if let Some(Writing { looked, .. }) = self.writing.take() {
                    let (letters, colour) = looked;
                    self.editing.choose(colour);
                    self.use_letters(letters, studio);
                }
                None
            }
            Wish::Copy { words, cut } => Some(Want::CopyWords { words, cut }),
            Wish::Paste => Some(Want::PasteWords),
        };
        self.lay_field(studio);
        self.reveal_field();
        want
    }

    /// The wheel turned by so many notches.
    pub fn turn_wheel(&mut self, notches: f32) -> Change {
        let Some(popup) = &mut self.popup else {
            return self.scroll_by_wheel(notches);
        };
        if let Some(command) = popup.turn_wheel(notches) {
            self.use_line(command);
        }
        Change::Anything
    }

    /// Letters from the keyboard, or words from the clipboard.
    pub fn type_words(&mut self, words: &str, studio: &Studio) {
        // What is open listens to the keys and not to their letters.
        if self.popup.is_some() {
            return;
        }
        if let Some(writing) = &mut self.writing {
            writing.field.insert(studio, words);
        }
        self.lay_field(studio);
        self.reveal_field();
    }

    fn start_writing(&mut self, spot: Spot, studio: &Studio) {
        let words = spot.mark.and_then(|id| self.editing.words(id));
        // Where its lines end is worked out again afterwards.
        let before = words.unwrap_or_default().replace('\n', "");
        let field = TextField::new(
            studio,
            &before,
            words::TYPE_HERE,
            MOST_TYPED,
            self.typed_style(studio),
        );
        self.under = None;
        let looked = (self.choices().letters.clone(), self.editing.colour());
        self.writing = field.ok().map(|field| Writing {
            spot,
            before,
            looked,
            field,
            place: DipRect::default(),
            above: 0.0,
            caret: true,
        });
        self.lay_field(studio);
        self.reveal_field();
    }

    /// As large as the text will be on the picture.
    fn typed_style(&self, studio: &Studio) -> Type {
        let letters = &self.choices().letters;
        let px = letters.size.units() * self.document().density() * self.fit().zoom();
        let face = studio.face(letters.font.as_ref());
        sheet::text_style(face, (px / self.scale.factor()).max(LEAST_TYPED))
    }

    /// Gives the field the size of its words, and puts it where the text will be.
    fn lay_field(&mut self, studio: &Studio) {
        let (style, fit) = (self.typed_style(studio), self.fit());
        let room = self.plan.canvas().w - 2.0 * plan::EDGE;
        let image = self.scale.rect_dip(fit.image());
        let Some(writing) = &mut self.writing else {
            return;
        };
        let field = &mut writing.field;
        field.set_style(studio, style);
        let w = field
            .wanted_width(studio)
            .min(image.w.max(LEAST_FIELD))
            .min(room);
        field.fit_in(w);
        writing.above = style.size * 1.25;
        (writing.place.w, writing.place.h) = (w, style.size * 1.9);
        self.seat_field();
    }

    /// Puts the field where the text will be, and keeps all of it in the window. On a long picture it
    /// stays on the picture instead, and scrolls with it.
    fn seat_field(&mut self) {
        let (fit, scale, canvas) = (self.fit(), self.scale, self.plan.canvas());
        let Some(writing) = &mut self.writing else {
            return;
        };
        let image = scale.rect_dip(fit.image());
        let at = fit.to_screen(writing.spot.at);
        let (x, y) = (at.x / scale.factor(), at.y / scale.factor());
        let kept = |v: f32, least: f32, most: f32| v.min(most).max(least);
        let DipRect { w, h, .. } = writing.place;
        // First on the picture, as the text itself, then inside the window.
        let x = kept(
            x - text_field::PAD,
            image.x - text_field::PAD,
            image.right() + text_field::PAD - w,
        );
        let (top, bottom) = if fit.is_long() {
            (image.y, image.bottom())
        } else {
            (canvas.y, canvas.bottom() - plan::EDGE)
        };
        writing.place.x = kept(x, canvas.x + plan::EDGE, canvas.right() - plan::EDGE - w);
        writing.place.y = kept(y - writing.above, top, bottom - h);
    }

    /// Whether the part of the field that people see is here.
    fn is_on_field(&self, at: DipPoint) -> bool {
        let is_on = |writing: &Writing| writing.place.contains(at);
        self.lane().contains(at) && self.writing.as_ref().is_some_and(is_on)
    }

    /// Puts what people typed on the picture. Words that find no place there stay in the field.
    pub fn finish_writing(&mut self, studio: &Studio) -> Option<Want> {
        let has_typed = self.has_typed();
        let writing = self.writing.take().filter(|_| has_typed)?;
        let words = writing.field.text().trim_end();
        let letters = &self.choices().letters;
        let (at, words) = sheet::seat(studio, self.document(), writing.spot.at, words, letters);
        let mark = writing.spot.mark;
        if self.editing.write(&Spot { at, mark }, &words) {
            return None;
        }
        self.writing = Some(writing);
        Some(Want::TooMany)
    }

    // The pointer

    /// What the pointer does between the bars, in pixels of the window. Answers whether anything looks
    /// different now.
    pub fn hand(&mut self, what: Hand, at: PxPoint, constrain: bool, studio: &Studio) -> Change {
        let held = self.held_mark();
        self.last_hand = (what, at, constrain);
        match what {
            Hand::Away => self.under = None,
            Hand::Over => self.under = self.look_under(at),
            Hand::Down => self.press(at, constrain, studio),
            Hand::Drag if self.travel.is_held() => self.drag_bar(at),
            Hand::Drag => {
                let before = self.in_hand();
                self.drag(at, constrain, studio);
                return self.change_since(before);
            }
            Hand::Up => {
                self.let_go(studio);
                self.under = self.look_under(at);
            }
            Hand::Lost => {
                self.editing.call_off();
                self.travel.let_go();
                self.let_knob_go();
                if let Some(writing) = &mut self.writing {
                    writing.field.let_go();
                }
            }
        }
        // The pointer passes over the picture all the time, so this has to cost nothing.
        if matches!(what, Hand::Over | Hand::Away) && self.held_mark() == held {
            Change::Nothing
        } else {
            Change::Anything
        }
    }

    fn in_hand(&self) -> Option<InHand> {
        let crop = self.editing.cropping().map(InHand::Crop);
        crop.or_else(|| self.editing.in_hand().cloned().map(InHand::Mark))
    }

    /// What one step of a drag changed. The first one also changes buttons and hints.
    fn change_since(&self, before: Option<InHand>) -> Change {
        let density = self.document().density();
        let (place, also) = match (before, self.in_hand()) {
            (Some(InHand::Mark(old)), Some(InHand::Mark(new))) if old.id == new.id => {
                (new.shape.change_since(&old.shape, density), None)
            }
            (Some(InHand::Crop(old)), Some(InHand::Crop(new))) => {
                (old.union(new), self.plan.measure(Tray::Nothing))
            }
            _ => return Change::Anything,
        };
        let place = self.box_on_window(place).inset(-look::GRIP);
        let place = self.scale.rect_px(place);
        let lane = self.scale.rect_px(self.lane().inset(-look::GRIP));
        let parts = [place.intersect(lane), also.map(|r| self.scale.rect_px(r))];
        Change::Parts(parts.into_iter().flatten().collect())
    }

    fn look_under(&self, at: PxPoint) -> Option<Under> {
        let is_free = self.writing.is_none()
            && self.popup.is_none()
            && !self.is_on_bar(at)
            && self.begins_at(at);
        is_free.then(|| {
            let spot = self.fit().to_picture(at);
            self.editing.under(spot, self.reach())
        })
    }

    /// `REACH` in pixels of the picture.
    fn reach(&self) -> f32 {
        REACH * self.scale.factor() / self.fit().zoom()
    }

    fn is_on_bar(&self, at: PxPoint) -> bool {
        let at = self.scale.point_dip(at);
        match self.bar() {
            _ if self.is_on_scroll_way(at) => true,
            Bar::Nothing => false,
            Bar::Pictures | Bar::Covers => self.plan.browse_bar().contains(at),
            Bar::Colours(tray) => self.plan.bar(tray).contains(at),
            Bar::Question => self.plan.question().contains(at),
        }
    }

    /// Whether the tool in the hand can begin here.
    fn begins_at(&self, at: PxPoint) -> bool {
        let beside = match self.editing.tool() {
            // People often begin a crop far outside, to get all of one side.
            Tool::Crop => return true,
            // Something would appear where nobody pointed.
            Tool::Text | Tool::Step | Tool::Icon | Tool::Picture => 0,
            _ => self.scale.px(BESIDE),
        };
        let fit = self.fit();
        let image = fit.image().intersect(fit.seen());
        image.is_some_and(|image| image.grow(beside).contains(at))
    }

    fn press(&mut self, at: PxPoint, shift: bool, studio: &Studio) {
        if let Some(popup) = &self.popup {
            // A click beside it closes it.
            if popup.contains(self.scale.point_dip(at)) {
                return self.slide_width(at, true);
            }
            self.popup = None;
            // It starts nothing new where a click is enough to put something on the picture.
            if matches!(self.editing.tool(), Tool::Text | Tool::Step | Tool::Icon) {
                return;
            }
        }
        let p = self.scale.point_dip(at);
        if self.is_on_scroll_way(p) {
            return self.press_scroll_way(p);
        }
        let is_on_field = self.is_on_field(p);
        if let Some(writing) = &mut self.writing {
            if is_on_field {
                writing.field.press(p.x - writing.place.x, shift);
            } else {
                // A click beside the field ends the typing. It starts nothing new.
                self.finish_writing(studio);
            }
            return;
        }
        if self.is_on_bar(at) || !self.begins_at(at) {
            return;
        }
        self.is_asking = false;
        self.warning = None;
        let spot = self.fit().to_picture(at);
        if let Some(spot) = self.editing.press(spot, self.reach()) {
            // People point at the middle of a line, not at its foot.
            let down = 0.35 * self.choices().letters.size.units() * self.document().density();
            let at = spot.at.offset(0.0, down);
            self.start_writing(Spot { at, ..spot }, studio);
        }
    }

    fn drag(&mut self, at: PxPoint, constrain: bool, studio: &Studio) {
        self.slide_width(at, false);
        if let Some(writing) = &mut self.writing {
            writing.field.drag(self.scale.dip(at.x) - writing.place.x);
            self.lay_field(studio);
            return;
        }
        let spot = self.fit().to_picture(at);
        self.editing.drag(spot, constrain);
    }

    fn let_knob_go(&mut self) {
        if let Some(Popup::Lines(menu)) = &mut self.popup {
            menu.let_go();
        }
    }

    fn let_go(&mut self, studio: &Studio) {
        self.travel.let_go();
        self.let_knob_go();
        if let Some(writing) = &mut self.writing {
            writing.field.let_go();
            return;
        }
        match self.reshaped(|editor| editor.editing.release()) {
            Released::Nothing => {}
            Released::Cropped => self.pop(motion::CROPPED, motion::CROPPED_FROM_SCALE),
            Released::Write(spot) => self.start_writing(spot, studio),
        }
    }

    /// What a press would do, as the pointer tells it.
    pub fn cursor(&self, at: PxPoint) -> Cursor {
        if self.popup.is_some() {
            return Cursor::Arrow;
        }
        if self.is_writing() {
            let is_on = self.is_on_field(self.scale.point_dip(at));
            return if is_on { Cursor::Text } else { Cursor::Arrow };
        }
        match self.under {
            None => Cursor::Arrow,
            Some(Under::Ground) if self.editing.tool() == Tool::Text => Cursor::Text,
            Some(Under::Ground) => Cursor::Cross,
            Some(Under::Mark(_)) => Cursor::Move,
            Some(Under::Grip(_, handle)) => match handle {
                Handle::TopLeft | Handle::BottomRight => Cursor::Falling,
                Handle::TopRight | Handle::BottomLeft => Cursor::Rising,
                Handle::Top | Handle::Bottom => Cursor::Tall,
                Handle::Left | Handle::Right => Cursor::Wide,
                Handle::Start | Handle::End | Handle::Bend => Cursor::Move,
            },
        }
    }

    /// The mark whose grips are shown: the one under the pointer, or else the one that is picked.
    fn held_mark(&self) -> Option<MarkId> {
        if self.writing.is_some() {
            return None;
        }
        match (self.under, self.editing.picked()) {
            (Some(Under::Mark(id) | Under::Grip(id, _)), _) | (_, Picked::Mark(id)) => Some(id),
            _ => None,
        }
    }

    // Motion

    fn pop(&mut self, motion: Motion, from: f32) {
        if self.fit().is_long() {
            return;
        }
        self.pop = Some(Pop {
            motion,
            from,
            since: Instant::now(),
            sheet: RefCell::default(),
        });
        self.grown = from;
    }

    /// Moves the animations on. Answers whether anything looks different, and when to come back.
    /// Without the keyboard, as `is_active` tells, there is no caret and nothing to wake up for.
    pub fn step(&mut self, now: Instant, calm: bool, is_active: bool) -> (bool, Next) {
        let mut changed = false;
        let mut next = Next::Wait;
        if self.step_scroll(now, calm) {
            changed = true;
            if self.travel.is_moving() {
                next = Next::Frame;
            }
        }
        let since = |start: Instant| now.saturating_duration_since(start);
        if let Some(pop) = &self.pop {
            let elapsed = since(pop.since);
            self.grown = mix(pop.from, 1.0, pop.motion.progress(elapsed, calm));
            if pop.motion.is_over(elapsed, calm) {
                self.pop = None;
                self.grown = 1.0;
            }
            (changed, next) = (true, Next::Frame);
        }
        if let Some((stepped, _)) = self.stepped {
            let elapsed = since(stepped);
            let t = motion::STEP_BACK.progress(elapsed, calm);
            self.fresh = mix(motion::STEP_BACK_FROM, 1.0, t);
            if motion::STEP_BACK.is_over(elapsed, calm) {
                self.stepped = None;
                self.fresh = 1.0;
            }
            (changed, next) = (true, Next::Frame);
        }
        if let Some((_, start)) = self.done {
            match motion::DONE_STAYS.checked_sub(since(start)) {
                Some(left) if !left.is_zero() => next = next.sooner(Next::WaitFor(left)),
                _ => {
                    self.done = None;
                    changed = true;
                }
            }
        }
        if let Some((_, start)) = self.warning {
            match WARNING_STAYS.checked_sub(since(start)) {
                Some(left) if !left.is_zero() => next = next.sooner(Next::WaitFor(left)),
                _ => {
                    self.warning = None;
                    changed = true;
                }
            }
        }
        if let Some(popup) = &mut self.popup {
            let (moved, goes_on) = popup.step(now, calm);
            changed |= moved;
            if goes_on {
                next = Next::Frame;
            }
        }
        if let Some(writing) = &mut self.writing {
            let (shows, left) = writing.field.blink(now);
            let shows = shows && is_active;
            changed |= shows != writing.caret;
            writing.caret = shows;
            if is_active {
                next = next.sooner(Next::WaitFor(left));
            }
        }
        (changed, next)
    }
}

/// One of several things of which people have one.
fn choice(is_on: bool, command: EditorCommand, place: DipRect) -> Control<EditorCommand> {
    if is_on {
        Control::main(command, place)
    } else {
        Control::plain(command, place)
    }
}

fn centred(r: DipRect, side: f32) -> DipRect {
    let DipPoint { x, y } = r.centre();
    DipRect::new(x - side / 2.0, y - side / 2.0, side, side)
}

const BACKSPACE: u16 = 0x08;
const INSERT: u16 = 0x2D;
const DELETE: u16 = 0x2E;
const C: u16 = 0x43;
const S: u16 = 0x53;
const Y: u16 = 0x59;
const Z: u16 = 0x5A;

/// The key of every tool, in the order of their buttons. These are places on the keyboard, so they
/// work while the keyboard is set to Thai.
const TOOL_KEYS: [(u16, EditorCommand); plan::TOOLS] = [
    (0x50, EditorCommand::Tool(Tool::Pen)),
    (0x48, EditorCommand::Tool(Tool::Highlighter)),
    (0x41, EditorCommand::Tool(Tool::Arrow)),
    (0x52, EditorCommand::Tool(Tool::Figure)),
    (0x54, EditorCommand::Tool(Tool::Text)),
    (0x4E, EditorCommand::Tool(Tool::Step)),
    (0x45, EditorCommand::Tool(Tool::Icon)),
    (0x49, EditorCommand::Tool(Tool::Picture)),
    (0x42, EditorCommand::Tool(Tool::Cover)),
    (C, EditorCommand::Tool(Tool::Crop)),
    (0x47, EditorCommand::Backdrop),
];

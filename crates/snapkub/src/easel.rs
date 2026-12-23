//! The one picture that people are editing: where it came from, and where it goes when they are
//! done. Work that nobody kept is never thrown away without asking.

use std::{
    borrow::Cow,
    rc::Rc,
    time::{Duration, Instant},
};

use application::{
    edit::Tool,
    pictures::Pictures,
    ports::{CopyCount, PortError, PrivateSpots},
    shelf::Shelf,
};
use domain::{document::Choices, geometry::PxRect, picture_set::PictureId};
use platform::{
    event_loop::Next,
    open::{self, Opener},
    preferences::{Preferences, double_click_time},
    reading::Reader,
    save::Saver,
};
use ui::{
    editor::{Done, Home, Want},
    panel::Kit,
    strings::notice,
    text_panel,
};

use crate::{
    asks::{Ask, Notice, tell},
    editor_window::EditorWindow,
    pins::{PinId, Pins},
    placing,
    set_corner::SetCorner,
    texts::Texts,
};

const NORMAL_DPI: f32 = 96.0;
/// Another program has the clipboard only for a moment.
const AGAIN: Duration = Duration::from_millis(50);

/// What is being edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A picture on its own, usually the latest.
    Alone,
    Step(PictureId),
    Pin(PinId),
}

/// A picture that people want to edit.
pub struct Order {
    pub subject: Subject,
    pub shelf: Rc<Shelf>,
    /// Where they see it now. The editor grows out of there.
    pub from: PxRect,
    /// Where on the desk it was taken, if that is known.
    pub taken: Option<PxRect>,
}

/// Everything that a picture can come from or go to.
pub struct Around<'a> {
    pub pictures: &'a mut Pictures,
    pub pins: &'a mut Pins,
    pub set: &'a mut SetCorner,
    pub saver: &'a mut Saver,
    pub opener: &'a mut Opener,
    pub finder: &'a mut Reader,
    pub texts: &'a mut Texts,
    pub asks: &'a mut Vec<Ask>,
}

/// What people asked for while the editor still had work that nobody had kept.
enum Then {
    Edit(Order),
    Quit,
}

pub struct Easel {
    kit: Kit,
    work: Option<Work>,
    /// Happens once no editor is open, and not at all if people go on working in it.
    then: Option<Then>,
    /// The file dialog can outlive the editor it was opened from.
    saving: Option<Saving>,
    /// How the marks in the next editor look at first, and the tool that people had in their hand last.
    choices: Choices,
    tool: Tool,
    /// The next editor takes all of the screen, as the last one did.
    fills_screen: bool,
}

struct Work {
    window: EditorWindow,
    subject: Subject,
    /// The picture as the app had it last: as it came, or as people copied it since.
    shelf: Rc<Shelf>,
    taken: Option<PxRect>,
    /// The window had the keyboard at the last look.
    was_active: bool,
    /// It had the keyboard once and does not have it now.
    is_left: bool,
    /// The state of the picture that was put on the clipboard last without being asked to, and whether it
    /// went into the set.
    handed_out: Option<(u64, bool)>,
    /// The same, as long as nothing else keeps that state.
    only_handed_out: Option<u64>,
    /// When a file dialog was asked for.
    asked_at: Option<Instant>,
    search: Option<Search>,
    /// People asked to have things covered, and do not know yet that not all of that was done.
    is_bare: bool,
    /// Another program reads the picture just now, so that it could not be held back.
    is_slipping: bool,
}

/// Somebody is looking for what is private in the picture.
struct Search {
    /// The state of the picture that is looked through.
    revision: u64,
    since: Instant,
}

struct Saving {
    /// What people edited, and what they made of it.
    old: Rc<Shelf>,
    new: Rc<Shelf>,
    /// The state of the picture that this is, as long as its editor is open.
    revision: Option<u64>,
}

impl Easel {
    pub fn new(kit: Kit) -> Self {
        Self {
            kit,
            work: None,
            then: None,
            saving: None,
            choices: Choices::default(),
            tool: Tool::Pen,
            fills_screen: false,
        }
    }

    /// Marks look like this from now on, and editors take all of the screen or not, until people
    /// choose something else.
    pub fn begin_with(&mut self, choices: Choices, fills_screen: bool) {
        self.choices = choices;
        self.fills_screen = fills_screen;
    }

    pub fn is_still(&self) -> bool {
        self.work.as_ref().is_none_or(|work| work.window.is_still())
    }

    /// Gives back what is only needed to draw.
    pub fn rest(&mut self) {
        if let Some(work) = &mut self.work {
            work.window.rest();
        }
    }

    pub fn screens_changed(&mut self) {
        if let Some(work) = &mut self.work {
            work.window.screens_changed();
        }
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        if let Some(work) = &mut self.work {
            // It keeps its old look if it cannot be drawn now. The work in it stays.
            let _ = work.window.set_preferences(preferences);
        }
    }

    /// Words that people have copied in it since the last call.
    pub fn newly_copied(&self) -> Option<CopyCount> {
        self.work.as_ref()?.window.newly_copied()
    }

    /// The editor, while people are working in it.
    pub fn in_use(&self) -> Option<&EditorWindow> {
        let window = self.work.as_ref().map(|work| &work.window);
        window.filter(|w| w.is_active() && !w.is_closing())
    }

    /// The set is about to be copied. A picture of it goes along as people see it here, with what they have
    /// covered. Before that is possible nobody can paste the set.
    pub fn prepare_set(&mut self, around: &mut Around) {
        if let Some(work) = &mut self.work {
            work.find_home(around.pictures);
            work.prepare_set(around);
        }
    }

    /// Opens the editor for a picture in the next `turn`. There is only one, so the picture in it
    /// has to go first, and people are asked if that would lose something.
    pub fn edit(&mut self, order: Order, pictures: &Pictures) {
        if let Some(work) = &mut self.work {
            work.find_home(pictures);
            work.look_after_clipboard(pictures);
            if work.is_of(&order) && !work.window.is_closing() {
                return work.window.raise();
            }
            work.window.leave();
        }
        self.then = Some(Then::Edit(order));
    }

    /// Whether the app can end now. If not it asks in the editor, and `Ask::Quit` follows once
    /// people have answered.
    pub fn may_quit(&mut self, pictures: &Pictures) -> bool {
        if let Some(work) = &mut self.work {
            work.keep_only_if(pictures.offers_alone(&work.shelf));
        }
        let work = self.work.as_mut();
        let Some(work) = work.filter(|w| w.window.is_dirty() && !w.window.is_closing()) else {
            return true;
        };
        work.window.leave();
        self.then = Some(Then::Quit);
        false
    }

    /// People do something new, so they did not mean to end the app after all.
    pub fn go_on(&mut self) {
        self.then.take_if(|then| matches!(then, Then::Quit));
    }

    /// The picture that was being saved is on the disk.
    pub fn saved(&mut self, pictures: &mut Pictures) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        pictures.outdate(&saving.old, &saving.new);
        let (Some(work), Some(revision)) = (&mut self.work, saving.revision) else {
            return;
        };
        if Rc::ptr_eq(&work.shelf, &saving.old) {
            work.shelf = saving.new;
        }
        let was_asking = work.window.is_asking();
        work.window.show_done(Done::Saved, revision);
        // That was an answer, too: nothing is lost now, so what people asked for can go on.
        if self.then.is_some() && was_asking && !work.window.is_dirty() {
            work.window.close();
        }
    }

    /// As after a click on the button, but without the dialog.
    #[cfg(test)]
    pub fn pretend_to_save(&mut self, pictures: &Pictures) {
        self.saving = self.work.as_ref().map(|work| Saving {
            old: work.shelf.clone(),
            new: work.finished(pictures).unwrap(),
            revision: Some(work.window.revision()),
        });
    }

    #[cfg(test)]
    pub fn window(&self) -> Option<&EditorWindow> {
        self.work.as_ref().map(|work| &work.window)
    }

    /// The file dialog is gone, and nothing was saved.
    pub fn not_saved(&mut self) {
        self.saving = None;
    }

    fn start(&mut self, order: Order, around: &mut Around) {
        match self.open(&order, around.pictures) {
            Ok(window) => {
                if let Subject::Pin(id) = order.subject {
                    around.pins.set_aside(id);
                }
                self.work = Some(Work {
                    window,
                    subject: order.subject,
                    shelf: order.shelf,
                    taken: order.taken,
                    was_active: false,
                    is_left: false,
                    handed_out: None,
                    only_handed_out: None,
                    asked_at: None,
                    search: None,
                    is_bare: false,
                    is_slipping: false,
                });
            }
            Err(_) => tell(around.asks, notice::EDIT_FAILED),
        }
    }

    fn open(&self, order: &Order, pictures: &Pictures) -> Result<EditorWindow, PortError> {
        // Marks are as thick as on the screen of the latest picture. Older ones may come from
        // another screen, where that is a little more or less than people are used to.
        let density = pictures.dpi() as f32 / NORMAL_DPI;
        let home = order.subject.home(pictures);
        let picture = order.shelf.picture()?;
        let (kit, hand) = (self.kit.clone(), (self.tool, self.choices.clone()));
        let from = Some(order.from);
        EditorWindow::open(kit, picture, density, home, hand, from, self.fills_screen)
    }

    /// While `is_choosing` the frozen screens lie on top, and no other editor may come up.
    pub fn turn(&mut self, now: Instant, is_choosing: bool, around: &mut Around) -> Next {
        if self.work.is_none() {
            self.go_to_next(is_choosing, around);
        }
        let wants = self.work.as_mut().map(|work| {
            work.find_home(around.pictures);
            work.window.events()
        });
        for want in wants.into_iter().flatten() {
            self.grant(want, around);
        }
        self.hear_opener(around);
        self.hear_finder(around);
        let Some(work) = &mut self.work else {
            return Next::Wait;
        };
        work.look_after_leaving(around);
        work.look_after_clipboard(around.pictures);
        if *work.window.choices() != self.choices {
            self.choices = work.window.choices().clone();
            around.asks.push(Ask::Keep(self.choices.clone()));
        }
        self.tool = work.window.tool();
        if work.window.fills_screen() != self.fills_screen {
            self.fills_screen = work.window.fills_screen();
            around.asks.push(Ask::FillScreen(self.fills_screen));
        }
        if !work.window.is_asking() && !work.window.is_closing() {
            self.then = None;
        }
        let ends_app = matches!(self.then, Some(Then::Quit));
        work.window
            .expect(work.subject.home(around.pictures), ends_app);
        let is_followed = matches!(self.then, Some(Then::Edit(_)));
        work.window.hand_on(is_followed);
        let next = work.window.tick(now);
        if work.window.is_closed() {
            // Nothing is left to put a picture on.
            around.opener.call_off();
            around.finder.stop();
            around.pictures.let_go();
            let last = self.end(around.pins);
            // What people asked for meanwhile comes next.
            self.go_to_next(is_choosing, around);
            drop(last);
            return Next::Frame;
        }
        if work.is_slipping {
            return next.sooner(Next::WaitFor(AGAIN));
        }
        next
    }

    /// Takes the picture that people chose from their files.
    fn hear_opener(&mut self, around: &mut Around) {
        let picture = match around.opener.answer() {
            Some(open::Answer::Chosen(picture)) => picture,
            Some(open::Answer::Failed) => return self.warn(around.asks, notice::BROWSE_FAILED),
            Some(open::Answer::Cancelled) | None => return,
        };
        let window = self.work.as_mut().map(|work| &mut work.window);
        let Some(window) = window.filter(|w| !w.is_closing()) else {
            return;
        };
        match window.place(picture) {
            Ok(Some(want)) => self.grant(want, around),
            Ok(None) => {}
            Err(_) => self.warn(around.asks, notice::PLACE_PICTURE_FAILED),
        }
    }

    /// Covers what was found, as soon as people have nothing in the hand.
    fn hear_finder(&mut self, around: &mut Around) {
        let work = self.work.as_mut();
        let Some(work) = work.filter(|w| w.search.is_some() && !w.window.is_in_use()) else {
            return;
        };
        if let Some(found) = around.finder.spots() {
            work.cover(found, around);
        }
    }

    /// As if the finder had answered.
    #[cfg(test)]
    pub fn pretend_to_find(&mut self, found: Option<PrivateSpots>, around: &mut Around) {
        around.finder.stop();
        if let Some(work) = &mut self.work {
            work.cover(found, around);
        }
    }

    fn grant(&mut self, want: Want, around: &mut Around) {
        let Some(work) = &mut self.work else {
            return;
        };
        let is_pin = want == Want::Pin;
        let goes_out = matches!(
            want,
            Want::Copy | Want::Save | Want::Pin | Want::Read | Want::Finish
        );
        let done = match want {
            // People asked to have things covered, and would take the picture for that already.
            _ if goes_out && work.search.is_some() => Err(notice::STILL_FINDING),
            Want::Save if around.saver.is_asking() => work.unless_double_click(notice::SAVE_OPEN),
            Want::Save => work.save(around).map(|saving| self.saving = Some(saving)),
            other => work.grant(other, around),
        };
        match done {
            // Pins end with the app, so people who pin a picture stay.
            Ok(()) if is_pin => self.go_on(),
            Ok(()) => {}
            Err(words) => self.warn(around.asks, words),
        }
    }

    /// Says what did not work where people are looking: in the editor, or next to the clock if it goes.
    pub fn warn(&mut self, asks: &mut Vec<Ask>, words: Notice) {
        let window = self.work.as_mut().map(|work| &mut work.window);
        match window.filter(|window| !window.is_closing()) {
            Some(window) => window.warn(words),
            None => tell(asks, words),
        }
    }

    fn go_to_next(&mut self, is_choosing: bool, around: &mut Around) {
        match self.then.take() {
            Some(Then::Edit(order)) if !is_choosing => self.start(order, around),
            Some(Then::Quit) => around.asks.push(Ask::Quit),
            waiting => self.then = waiting,
        }
    }

    /// Answers with what is over. Its window still has the keyboard if that is to be handed on.
    fn end(&mut self, pins: &mut Pins) -> Option<Work> {
        let last = self.work.take();
        if let Some(Subject::Pin(id)) = last.as_ref().map(|work| work.subject) {
            pins.bring_back(id, None);
        }
        if let Some(saving) = &mut self.saving {
            saving.revision = None;
        }
        last
    }
}

impl Subject {
    fn home(self, pictures: &Pictures) -> Home {
        match self {
            Self::Step(id) if pictures.has(id) => Home::Set,
            // A picture that left its set belongs nowhere else.
            Self::Alone | Self::Step(_) => Home::Clipboard,
            Self::Pin(_) => Home::Pin,
        }
    }
}

impl Work {
    fn is_of(&self, order: &Order) -> bool {
        let is_same = self.subject != Subject::Alone || Rc::ptr_eq(&self.shelf, &order.shelf);
        self.subject == order.subject && is_same
    }

    /// A set may have taken the picture in since the editor opened. What people change goes there
    /// then, or the set would keep what they covered.
    fn find_home(&mut self, pictures: &Pictures) {
        if self.subject == Subject::Alone
            && let Some(id) = pictures.step_of(&self.shelf)
        {
            self.subject = Subject::Step(id);
        }
    }

    fn grant(&mut self, want: Want, around: &mut Around) -> Result<(), Notice> {
        match want {
            Want::Copy => {
                let revision = self.window.revision();
                self.copy(around)?;
                self.window.show_done(Done::Copied, revision);
            }
            Want::Pin => self.pin(around)?,
            Want::Finish => {
                self.keep(around)?;
                self.window.close();
            }
            Want::Close => {
                self.window.close();
                if let Subject::Pin(id) = self.subject {
                    around.pins.bring_back(id, None);
                }
            }
            Want::TooLarge => return Err(notice::TOO_LARGE),
            Want::TooMany => return Err(notice::TOO_MANY_MARKS),
            Want::TooManyPictures => return Err(notice::TOO_MANY_PICTURES),
            Want::Browse if around.opener.is_asking() => {
                return self.unless_double_click(notice::BROWSE_OPEN);
            }
            Want::Browse => {
                let asked = around.opener.ask(self.window.picture_size());
                asked.map_err(|_| notice::BROWSE_FAILED)?;
                self.asked_at = Some(Instant::now());
            }
            // The window does this itself. Here is what it could not do.
            Want::CopyWords { .. } => return Err(notice::COPY_FAILED),
            Want::Read => self.read(around)?,
            Want::FindPrivate => self.find_private(around)?,
            Want::StopFinding => {
                // The second half of a double click on the button that started it.
                let is_one = |search: &Search| search.since.elapsed() < double_click_time();
                if !self.search.as_ref().is_some_and(is_one) {
                    around.finder.stop();
                    self.search = None;
                    self.window.show_finding(false);
                }
            }
            // Saving is not over at once, and the window does the rest itself.
            Want::Save | Want::PasteWords | Want::Reshape | Want::Minimise => {}
        }
        Ok(())
    }

    /// The second half of a double click asks for nothing new.
    fn unless_double_click(&self, words: Notice) -> Result<(), Notice> {
        let is_one = |at: Instant| at.elapsed() < double_click_time();
        if self.asked_at.is_some_and(is_one) {
            Ok(())
        } else {
            Err(words)
        }
    }

    /// The picture as people would get it now.
    fn finished(&self, pictures: &Pictures) -> Result<Rc<Shelf>, PortError> {
        Ok(pictures.shelve(self.window.finished()?))
    }

    /// People kept `new`. From now on nothing hands out the picture from before.
    fn go_on_with(&mut self, new: Rc<Shelf>, pictures: &mut Pictures) {
        pictures.outdate(&self.shelf, &new);
        self.only_handed_out = None;
        self.shelf = new;
    }

    /// Puts the picture where it belongs.
    fn keep(&mut self, around: &mut Around) -> Result<(), Notice> {
        let home = self.subject.home(around.pictures);
        if home == Home::Clipboard {
            return self.copy(around);
        }
        let new = self.finished(around.pictures);
        let new = new.map_err(|_| notice::KEEP_FAILED)?;
        match self.subject {
            Subject::Step(id) => {
                let done = around.pictures.replace(id, &new);
                done.map_err(|_| notice::KEEP_FAILED)?;
                around.set.show_changes(around.pictures);
            }
            Subject::Pin(id) => around.pins.bring_back(id, Some(new.clone())),
            Subject::Alone => {}
        }
        self.go_on_with(new, around.pictures);
        Ok(())
    }

    /// What people are about to paste is the picture as it is here. While something in it is still to
    /// be covered, they cannot paste it at all.
    fn look_after_leaving(&mut self, around: &mut Around) {
        let is_active = self.window.is_active();
        let has_left = std::mem::replace(&mut self.was_active, is_active) && !is_active;
        self.is_left = !is_active && (self.is_left || has_left);
        self.is_bare &= self.search.is_some() || !is_active;
        self.is_slipping = false;
        if self.is_bare && !self.window.is_closing() {
            let is_offered = self.is_offered_in_set(around.pictures)
                || around.pictures.offers_alone(&self.shelf);
            // People can still bring it back into the set.
            if let Subject::Step(id) = self.subject
                && !is_active
            {
                around.pictures.hold_set(id);
            }
            if !is_active && is_offered {
                self.is_slipping = !around.pictures.hold_back();
            }
            return;
        }
        self.hand_out_on_leaving(has_left, around);
        around.pictures.let_go();
    }

    fn prepare_set(&mut self, around: &mut Around) {
        let Subject::Step(id) = self.subject else {
            return;
        };
        // One that was ended is not copied any more, and what is kept in it would be gone with it. One that is
        // full is not copied with what comes next.
        let grows = around.pictures.open_set().is_some() && !around.pictures.is_full();
        let is_in_set = grows && self.subject.home(around.pictures) == Home::Set;
        // Whoever works in the editor has to leave it to paste, and it is handed out then.
        if !is_in_set || !self.is_left || self.window.is_closing() {
            return;
        }
        if self.is_bare {
            return around.pictures.hold_set(id);
        }
        let revision = self.window.revision();
        if !self.window.has_unsaved_marks() || self.handed_out == Some((revision, true)) {
            return;
        }
        if self.keep(around).is_err() {
            // The next turn tries it once more, and says so if it still does not work.
            return around.pictures.hold_set(id);
        }
        self.handed_out = Some((revision, true));
        // To click somewhere else is no answer to a question.
        if !self.window.is_asking() {
            self.window.show_kept(revision);
        }
    }

    /// People go to another window, most likely to paste. If they would get this picture, they get
    /// it as they see it here: what they covered must not show up in a chat. What another program
    /// copied since stays.
    fn hand_out_on_leaving(&mut self, has_left: bool, around: &mut Around) {
        let revision = self.window.revision();
        let in_set = self.is_offered_in_set(around.pictures);
        let is_new = match self.handed_out {
            // The set may have been copied since, and still has the picture from before.
            Some((last, was_in_set)) => last != revision || (in_set && !was_in_set),
            None => true,
        };
        let is_due = has_left || (in_set && self.is_left);
        if !is_due || !is_new || !self.window.has_unsaved_marks() || self.window.is_closing() {
            return;
        }
        let is_alone = around.pictures.offers_alone(&self.shelf);
        // The card hands out the latest picture too, even if something else was copied since.
        if !in_set && !is_alone && !around.pictures.is_latest(&self.shelf) {
            return;
        }
        match self.hand_out(around) {
            Ok(()) => self.handed_out = Some((revision, in_set)),
            Err(words) => {
                // Better nothing to paste than something that people have covered.
                if in_set || is_alone {
                    around.pictures.take_back();
                }
                // Nobody looks at the editor now.
                return tell(around.asks, words);
            }
        }
        // To click somewhere else is no answer to a question.
        if self.window.is_asking() {
            return;
        }
        if in_set {
            self.window.show_kept(revision);
        } else if is_alone && self.subject.home(around.pictures) == Home::Clipboard {
            // A pin, or a set that was not copied, still has the picture from before.
            self.window.show_kept(revision);
            self.only_handed_out = Some(revision);
        }
    }

    /// What was only put on the clipboard is not safe for long: the next capture takes its place.
    fn look_after_clipboard(&mut self, pictures: &Pictures) {
        let is_there = pictures.offers_alone(&self.shelf) || pictures.is_latest(&self.shelf);
        self.keep_only_if(is_there && !pictures.is_behind());
    }

    /// Closing asks again if the state that was only handed out is gone.
    fn keep_only_if(&mut self, is_there: bool) {
        if let Some(revision) = self.only_handed_out.take_if(|_| !is_there) {
            self.window.show_lost(revision);
        }
    }

    fn is_offered_in_set(&self, pictures: &Pictures) -> bool {
        matches!(self.subject, Subject::Step(id) if pictures.offers_in_set(id))
    }

    /// Puts the picture as it is now in the place of the older one on the clipboard.
    fn hand_out(&mut self, around: &mut Around) -> Result<(), Notice> {
        if self.is_offered_in_set(around.pictures) {
            return self.keep(around);
        }
        let new = self.finished(around.pictures);
        let new = new.map_err(|_| notice::FINISH_FAILED)?;
        self.go_on_with(new, around.pictures);
        Ok(())
    }

    /// Copies this one picture, wherever it belongs.
    fn copy(&mut self, around: &mut Around) -> Result<(), Notice> {
        let new = self.finished(around.pictures);
        let new = new.map_err(|_| notice::FINISH_FAILED)?;
        if around.pictures.copy_chosen(&new).is_err() {
            // People have to know now whether they can close the editor, so nothing is tried later.
            around.pictures.stop_catching_up();
            return Err(notice::COPY_FAILED);
        }
        self.go_on_with(new, around.pictures);
        Ok(())
    }

    /// Opens the file dialog. People answer it in their own time.
    fn save(&mut self, around: &mut Around) -> Result<Saving, Notice> {
        let revision = Some(self.window.revision());
        let new = self.finished(around.pictures);
        let new = new.map_err(|_| notice::SAVE_FAILED)?;
        // Packed first, so that only the file is kept while the dialog is open.
        let png = new.pack().and_then(|()| new.png());
        let asked = png.and_then(|png| around.saver.ask(png));
        asked.map_err(|_| notice::SAVE_FAILED)?;
        self.asked_at = Some(Instant::now());
        Ok(Saving {
            old: self.shelf.clone(),
            new,
            revision,
        })
    }

    /// Reads the text in the picture as people see it. Nothing is kept by that.
    fn read(&self, around: &mut Around) -> Result<(), Notice> {
        let shown = self.finished(around.pictures).ok();
        let spot = placing::corner_spot(text_panel::SIZE, around.set.place());
        let started = shown
            .zip(spot)
            .map(|(shown, spot)| around.texts.read(shown, spot));
        match started {
            Some(Ok(())) => Ok(()),
            _ => Err(notice::READ_FAILED),
        }
    }

    /// Looks through the picture as people see it, so nothing is found that is covered already.
    fn find_private(&mut self, around: &mut Around) -> Result<(), Notice> {
        let revision = self.window.revision();
        let shown = self.finished(around.pictures);
        let png = shown.and_then(|shown| shown.png());
        let started = png.and_then(|png| around.finder.find_private(png));
        self.search = started.is_ok().then(|| Search {
            revision,
            since: Instant::now(),
        });
        self.is_bare = true;
        self.window.show_finding(started.is_ok());
        started.map_err(|_| notice::FIND_FAILED)
    }

    /// Covers what was found and says what people still have to do. `None` is a picture that could not
    /// be looked through.
    fn cover(&mut self, found: Option<PrivateSpots>, around: &mut Around) {
        let Some(search) = self.search.take() else {
            return;
        };
        // They may have shown more of the picture meanwhile, or written something on it.
        if found.is_some() && search.revision != self.window.revision() {
            if let Err(words) = self.find_private(around) {
                self.window.warn(words);
            }
            return;
        }
        self.window.show_finding(false);
        let had_covers = self.window.has_covers();
        self.is_bare = true;
        let words: Cow<'static, str> = match found {
            None => notice::FIND_FAILED.into(),
            Some(PrivateSpots { places, .. }) if self.window.cover(&places).is_err() => {
                notice::TOO_MANY_MARKS.into()
            }
            Some(PrivateSpots { places, is_partial }) => {
                // What may still show something has to wait until people have read that.
                self.is_bare = is_partial || (places.is_empty() && !had_covers);
                match (places.len(), is_partial) {
                    (0, true) => notice::FOUND_NOTHING_THERE.into(),
                    (0, false) if had_covers => notice::FOUND_NO_MORE.into(),
                    (0, false) => notice::FOUND_NOTHING.into(),
                    (count, true) => notice::covered_partly(count).into(),
                    (count, false) => notice::covered(count).into(),
                }
            }
        };
        self.window.warn(words);
        // They may be in another window by now, about to paste. That has to be the covered picture.
        self.was_active |= !self.is_bare;
    }

    /// Pins the picture. Nothing is left to do here then, unless it belongs to a set that does not
    /// have the changes yet.
    fn pin(&mut self, around: &mut Around) -> Result<(), Notice> {
        let revision = self.window.revision();
        let new = self.finished(around.pictures);
        let new = new.map_err(|_| notice::PIN_FAILED)?;
        around.pins.add(new.clone(), self.taken)?;
        self.go_on_with(new, around.pictures);
        self.window.show_done(Done::Pinned, revision);
        self.window.leave();
        Ok(())
    }
}

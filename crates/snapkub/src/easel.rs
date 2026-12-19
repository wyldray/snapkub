//! The one picture that people are editing: where it came from, and where it goes when they are
//! done. Work that nobody kept is never thrown away without asking.

use std::{rc::Rc, time::Instant};

use application::{collect::CollectError, pictures::Pictures, ports::PortError, shelf::Shelf};
use domain::{
    geometry::PxRect,
    picture_set::{PictureId, SetError},
};
use platform::{event_loop::Next, preferences::Preferences, save::Saver};
use ui::{
    editor::{Done, Home, Want},
    panel::Kit,
    strings::notice,
};

use crate::{
    asks::{Ask, Notice, tell},
    editor_window::EditorWindow,
    pins::{PinId, Pins},
    set_corner::SetCorner,
};

const NORMAL_DPI: f32 = 96.0;

/// What is being edited.
pub enum Subject {
    /// A picture on its own, usually the latest.
    Alone(Rc<Shelf>),
    Step(PictureId),
    Pin(PinId),
}

impl Subject {
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Alone(a), Self::Alone(b)) => Rc::ptr_eq(a, b),
            (Self::Step(a), Self::Step(b)) => a == b,
            (Self::Pin(a), Self::Pin(b)) => a == b,
            _ => false,
        }
    }

    fn home(&self) -> Home {
        match self {
            Self::Alone(_) => Home::Clipboard,
            Self::Step(_) => Home::Set,
            Self::Pin(_) => Home::Pin,
        }
    }
}

/// A picture that people want to edit.
pub struct Order {
    pub subject: Subject,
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
    /// Happens once the editor is closed, and not at all if people go on working.
    then: Option<Then>,
}

struct Work {
    window: EditorWindow,
    subject: Subject,
    taken: Option<PxRect>,
    /// The state of the picture that the file dialog is open for.
    saving: Option<u64>,
}

impl Easel {
    pub fn new(kit: Kit) -> Self {
        Self {
            kit,
            work: None,
            then: None,
        }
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

    /// The editor, while people are working in it.
    pub fn in_use(&self) -> Option<&EditorWindow> {
        let window = self.work.as_ref().map(|work| &work.window);
        window.filter(|w| w.is_active() && !w.is_closing())
    }

    /// Opens the editor for a picture. There is only one, so the picture in it has to go first, and
    /// people are asked if that would lose something.
    pub fn edit(&mut self, order: Order, around: &mut Around) {
        let Some(work) = &mut self.work else {
            return self.start(order, around);
        };
        if work.subject.is(&order.subject) && !work.window.is_closing() {
            return work.window.raise();
        }
        work.window.leave();
        self.then = Some(Then::Edit(order));
    }

    /// Whether the app can end now. If not it asks in the editor, and `Ask::Quit` follows once
    /// people have answered.
    pub fn may_quit(&mut self) -> bool {
        let Some(work) = self.work.as_mut().filter(|w| w.window.is_dirty()) else {
            return true;
        };
        work.window.leave();
        self.then = Some(Then::Quit);
        false
    }

    /// The picture that was being saved is on the disk.
    pub fn saved(&mut self) {
        if let Some(work) = &mut self.work
            && let Some(revision) = work.saving.take()
        {
            work.window.show_done(Done::Saved, revision);
        }
    }

    /// The file dialog is gone, and nothing was saved.
    pub fn not_saved(&mut self) {
        if let Some(work) = &mut self.work {
            work.saving = None;
        }
    }

    fn start(&mut self, order: Order, around: &mut Around) {
        match self.open(&order, around) {
            Ok(window) => {
                if let Subject::Pin(id) = order.subject {
                    around.pins.set_aside(id);
                }
                self.work = Some(Work {
                    window,
                    subject: order.subject,
                    taken: order.taken,
                    saving: None,
                });
            }
            Err(_) => tell(around.asks, notice::EDIT_FAILED),
        }
    }

    fn open(&self, order: &Order, around: &Around) -> Result<EditorWindow, CollectError> {
        let picture = match &order.subject {
            Subject::Alone(shelf) => shelf.picture()?,
            Subject::Step(id) => around.pictures.picture_of(*id)?,
            Subject::Pin(id) => {
                let shelf = around.pins.shelf(*id).ok_or(SetError::NotFound)?;
                shelf.picture()?
            }
        };
        // Marks are as thick as on the screen of the latest picture. Older ones may come from
        // another screen, where that is a little more or less than people are used to.
        let density = around.pictures.dpi() as f32 / NORMAL_DPI;
        let home = order.subject.home();
        let from = Some(order.from);
        let window = EditorWindow::open(self.kit.clone(), picture, density, home, from)?;
        Ok(window)
    }

    pub fn turn(&mut self, now: Instant, around: &mut Around) -> Next {
        let wants = self.work.as_mut().map(|work| work.window.events());
        for want in wants.into_iter().flatten() {
            if let Some(work) = &mut self.work
                && let Err(words) = work.grant(want, around)
            {
                tell(around.asks, words);
            }
        }
        let Some(work) = &mut self.work else {
            return Next::Wait;
        };
        if !work.window.is_asking() && !work.window.is_closing() {
            self.then = None;
        }
        match work.window.tick(now) {
            Ok(next) if !work.window.is_closed() => next,
            // It cannot be drawn right now, but the work in it is not lost.
            Err(_) if work.window.is_dirty() && !work.window.is_closing() => Next::Wait,
            _ => self.end(around),
        }
    }

    fn end(&mut self, around: &mut Around) -> Next {
        if let Some(work) = self.work.take()
            && let Subject::Pin(id) = work.subject
            && let Err(words) = around.pins.bring_back(id, None)
        {
            tell(around.asks, words);
        }
        match self.then.take() {
            Some(Then::Edit(order)) => self.start(order, around),
            Some(Then::Quit) => around.asks.push(Ask::Quit),
            None => {}
        }
        // What came up just now is drawn in the next turn.
        Next::Frame
    }
}

impl Work {
    fn grant(&mut self, want: Want, around: &mut Around) -> Result<(), Notice> {
        match want {
            Want::Copy => self.copy(around)?,
            Want::Save => self.save(around)?,
            Want::Pin => self.pin(around)?,
            Want::Finish => {
                self.keep(around)?;
                self.window.close();
            }
            Want::Close => {
                self.window.close();
                if let Subject::Pin(id) = self.subject {
                    around.pins.bring_back(id, None)?;
                }
            }
            Want::TooLarge => return Err(notice::TOO_LARGE),
            Want::TooMany => return Err(notice::TOO_MANY_MARKS),
            // The window does the last two itself, and reading comes later.
            Want::Read | Want::CopyWords(_) | Want::PasteWords => {}
        }
        Ok(())
    }

    /// Puts the picture where it belongs.
    fn keep(&mut self, around: &mut Around) -> Result<(), Notice> {
        let finished = |work: &Self| work.window.finished().map_err(|_| notice::KEEP_FAILED);
        match self.subject {
            Subject::Alone(_) => self.copy(around),
            Subject::Step(id) => {
                let done = around.pictures.replace(id, finished(self)?);
                done.map_err(|e| match e {
                    CollectError::Set(SetError::NotFound) => notice::NOT_IN_SET,
                    _ => notice::KEEP_FAILED,
                })?;
                around.set.show_changes(around.pictures);
                Ok(())
            }
            Subject::Pin(id) => {
                let shelf = around.pictures.shelve(finished(self)?);
                around.pins.bring_back(id, Some(shelf))
            }
        }
    }

    /// Copies this one picture, wherever it belongs.
    fn copy(&mut self, around: &mut Around) -> Result<(), Notice> {
        let revision = self.window.revision();
        let picture = self.window.finished().map_err(|_| notice::COPY_FAILED)?;
        let done = match &mut self.subject {
            Subject::Alone(shelf) => {
                let new = around.pictures.copy_edited(shelf, picture);
                new.map(|new| *shelf = new)
            }
            Subject::Step(_) | Subject::Pin(_) => around.pictures.copy_chosen(picture).map(drop),
        };
        done.map_err(|_| notice::COPY_FAILED)?;
        self.window.show_done(Done::Copied, revision);
        Ok(())
    }

    fn save(&mut self, around: &mut Around) -> Result<(), Notice> {
        if around.saver.is_asking() {
            return Err(notice::SAVE_OPEN);
        }
        let revision = self.window.revision();
        self.ask_where(around).map_err(|_| notice::SAVE_FAILED)?;
        self.saving = Some(revision);
        Ok(())
    }

    fn ask_where(&self, around: &mut Around) -> Result<(), PortError> {
        let picture = self.window.finished()?;
        let png = around.pictures.shelve(picture).png()?;
        around.saver.ask(png)
    }

    /// Pins the picture. Nothing is left to do here then, unless it belongs to a set that does not
    /// have the changes yet.
    fn pin(&mut self, around: &mut Around) -> Result<(), Notice> {
        let revision = self.window.revision();
        let picture = self.window.finished().map_err(|_| notice::PIN_FAILED)?;
        let shelf = around.pictures.shelve(picture);
        around.pins.add(shelf, self.taken)?;
        self.window.show_done(Done::Pinned, revision);
        self.window.leave();
        Ok(())
    }
}

//! The text in a picture, while people look through it. There is one panel for that: another
//! picture takes the place of the one it shows.

use std::{rc::Rc, time::Instant};

use application::{
    ports::{PortError, TextReading},
    shelf::Shelf,
};
use domain::geometry::{PxPoint, PxRect};
use platform::{
    event_loop::Next, focus::Focus, preferences::Preferences, reading::Reader, screens::work_area,
};
use ui::{
    painter::Studio,
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand, View},
    strings::notice,
    text_panel::{Change, MOST_TYPED, TextCommand, TextPanel, Want},
};

use crate::{
    asks::{Ask, tell},
    placing::{self, lower_right},
};

pub struct Texts {
    kit: Kit,
    reader: Reader,
    window: Option<TextWindow>,
    /// Who had the keyboard before the panel.
    before: Option<Focus>,
}

struct TextWindow {
    kit: Kit,
    panel: Panel<TextPanel>,
    /// What is read, for another try.
    shelf: Rc<Shelf>,
}

/// Up from the lower edge, which stays where it is when the panel takes another height.
const ANCHOR: (f32, f32) = (0.5, 1.0);

impl Texts {
    pub fn new(reader: Reader, kit: Kit) -> Self {
        Self {
            kit,
            reader,
            window: None,
            before: None,
        }
    }

    pub fn is_still(&self) -> bool {
        self.window
            .as_ref()
            .is_none_or(|w| w.panel.is_still() && !w.panel.is_active())
    }

    /// Gives back what is only needed to draw.
    pub fn rest(&mut self) {
        if let Some(window) = &mut self.window {
            window.panel.rest();
        }
    }

    /// Where the panel stands.
    pub fn place(&self) -> Option<PxRect> {
        let window = self.window.as_ref().filter(|w| !w.panel.is_closing());
        window.map(|w| w.panel.place())
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        if let Some(window) = &mut self.window {
            window.kit.preferences = preferences;
            // It keeps its old look if it cannot be drawn now. The text in it stays.
            let _ = window.panel.set_preferences(preferences);
        }
    }

    /// Comes back into sight if its monitor is gone.
    pub fn screens_changed(&mut self) {
        if let Some(window) = &mut self.window {
            let place = window.panel.place();
            if let Some((free, _)) = work_area(place.middle()) {
                window.panel.move_to(place.kept_in(free).origin());
            }
            window.panel.settle();
            window.fit();
        }
    }

    /// Shows a picture and starts to read it. A new panel has its lower right corner at `spot`.
    pub fn read(&mut self, shelf: Rc<Shelf>, spot: PxPoint) -> Result<(), PortError> {
        let open = self.window.as_mut().filter(|w| !w.panel.is_closing());
        if let Some(window) = open {
            window.take(shelf)?;
        } else {
            let before = self.before.take().or_else(Focus::now);
            self.window = Some(TextWindow::open(self.kit.clone(), shelf, spot)?);
            self.before = before;
        }
        self.start();
        Ok(())
    }

    fn start(&mut self) {
        let Some(window) = &mut self.window else {
            return;
        };
        // Packed first, so that only the file is kept while the panel is open.
        let png = window.shelf.pack().and_then(|()| window.shelf.png());
        if png.and_then(|png| self.reader.read(png)).is_err() {
            self.reader.stop();
            window.change(TextPanel::fail);
        }
    }

    /// Takes in what happened and moves the panel on.
    pub fn turn(&mut self, now: Instant, asks: &mut Vec<Ask>) -> Next {
        let answer = self.reader.answer();
        let Some(window) = &mut self.window else {
            return Next::Wait;
        };
        if let Some(answer) = answer {
            window.show(answer.as_ref());
        }
        let wants = window.events();
        for want in wants {
            self.grant(want, asks);
        }
        let Some(window) = &mut self.window else {
            return Next::Wait;
        };
        // People can paste without waiting for the panel to be gone.
        if window.panel.is_closing()
            && let Some(before) = self.before.take()
            && window.panel.is_active()
        {
            before.give_back();
        }
        match window.tick(now) {
            Ok(next) if !window.panel.is_closed() => next,
            _ => {
                self.reader.stop();
                self.window = None;
                Next::Wait
            }
        }
    }

    fn grant(&mut self, want: Want, asks: &mut Vec<Ask>) {
        let Some(window) = &mut self.window else {
            return;
        };
        match want {
            Want::CopyAll => {
                let words = window.panel.view.all_text();
                match window.panel.copy_words(&words) {
                    Ok(()) => window.change(TextPanel::copied),
                    Err(_) => tell(asks, notice::COPY_FAILED),
                }
            }
            Want::CopyWords { words, cut } => match window.panel.copy_words(&words) {
                Ok(()) if cut => window.type_words(""),
                Ok(()) => {}
                Err(_) => tell(asks, notice::COPY_FAILED),
            },
            Want::PasteWords => {
                if let Some(words) = window.panel.copied_words(MOST_TYPED) {
                    window.type_words(&words);
                }
            }
            Want::TryAgain => {
                window.change(TextPanel::read_again);
                self.start();
            }
            Want::Focus(command) => window.panel.focus_on(command),
            Want::Close => {
                // Nobody waits for the answer any more.
                self.reader.stop();
                window.panel.close();
            }
        }
    }

    /// As if the reader had answered.
    #[cfg(test)]
    pub fn pretend_to_read(&mut self, reading: &TextReading) {
        self.reader.stop();
        if let Some(window) = &mut self.window {
            window.show(Some(reading));
        }
    }

    #[cfg(test)]
    pub fn pretend_to_fail(&mut self) {
        self.reader.stop();
        if let Some(window) = &mut self.window {
            window.show(None);
        }
    }

    #[cfg(test)]
    pub fn panel(&self) -> Option<&Panel<TextPanel>> {
        self.window.as_ref().map(|w| &w.panel)
    }

    /// What is in the panel, as the reader gets it.
    #[cfg(test)]
    pub fn shelf(&self) -> Option<&Rc<Shelf>> {
        self.window.as_ref().map(|w| &w.shelf)
    }

    #[cfg(test)]
    pub fn is_reading(&self) -> bool {
        self.reader.is_reading()
    }
}

impl TextWindow {
    fn open(kit: Kit, shelf: Rc<Shelf>, spot: PxPoint) -> Result<Self, PortError> {
        let (_, scale) = placing::screen_at(spot).ok_or(PortError::BadPicture)?;
        let mut view = TextPanel::new(&shelf.picture()?, scale);
        view.set_room(room_at(spot));
        let stand = placing::up_from(spot, view.size()).ok_or(PortError::BadPicture)?;
        let stand = Stand {
            anchor: ANCHOR,
            // Ctrl+C and Esc work at once. Whoever was typing gets the keyboard back after that.
            keyboard: Keyboard::AtOnce,
            ..stand
        };
        Ok(Self {
            panel: Panel::open(view, kit.clone(), stand)?,
            kit,
            shelf,
        })
    }

    /// Goes on with another picture, in the same place.
    fn take(&mut self, shelf: Rc<Shelf>) -> Result<(), PortError> {
        let mut view = TextPanel::new(&shelf.picture()?, self.panel.scale());
        view.set_room(self.panel.view.room());
        self.shelf = shelf;
        self.change(|old| *old = view);
        self.panel.raise();
        Ok(())
    }

    fn show(&mut self, reading: Option<&TextReading>) {
        self.change(|view| match reading {
            Some(reading) => view.show(reading),
            None => view.fail(),
        });
    }

    /// Draws the panel again after a change. It may take another height then.
    fn change(&mut self, change: impl FnOnce(&mut TextPanel)) {
        let before = self.panel.place();
        change(&mut self.panel.view);
        let after = self.panel.place();
        // A failed redraw leaves the old look; the next change tries again.
        let _ = if after.size() != before.size() {
            let free = work_area(before.middle()).map_or(before, |(free, _)| free);
            let wanted = after.offset(0, before.bottom() - after.bottom());
            self.panel.reshape(wanted.kept_in(free).origin())
        } else if self.panel.view.needs_dress() {
            self.panel.redress()
        } else {
            self.panel.refresh()
        };
    }

    fn type_words(&mut self, words: &str) {
        if let Ok(studio) = self.kit.studio() {
            self.change(|view| view.type_words(words, &studio));
        }
    }

    /// After a move: takes on the height that the screen leaves there.
    fn fit(&mut self) {
        let room = room_at(lower_right(self.panel.place()));
        if self.panel.view.room() != room {
            self.change(|view| view.set_room(room));
        }
    }

    /// Handles what people did. Answers what the panel cannot do itself.
    fn events(&mut self) -> Vec<Want> {
        let Ok(studio) = self.kit.studio() else {
            // Nothing can be drawn either, so nobody sees what their clicks would do.
            self.panel.events().clear();
            return Vec::new();
        };
        let mut change = Change::Nothing;
        let mut wants = Vec::new();
        while let Some(event) = self.panel.next_event() {
            let (more, want) = self.follow(event, &studio);
            change = change.and(more);
            wants.extend(want);
        }
        self.look_at(change);
        wants
    }

    /// Answers what looks different, and what is left to do.
    fn follow(
        &mut self,
        event: PanelEvent<TextCommand>,
        studio: &Studio,
    ) -> (Change, Option<Want>) {
        let view = &mut self.panel.view;
        match event {
            PanelEvent::Chosen(command) => (Change::Anything, view.choose(command, studio)),
            // With the Tab key people come to the lines as to a button, and can type at once.
            PanelEvent::Focused(TextCommand::Lines) => {
                (Change::Anything, view.choose(TextCommand::Lines, studio))
            }
            PanelEvent::Key(key) => (Change::Anything, view.key(key, studio)),
            PanelEvent::Typed(letter) => {
                view.type_words(letter.encode_utf8(&mut [0; 4]), studio);
                (Change::Anything, None)
            }
            PanelEvent::Hand { what, at, shift } => {
                let change = view.hand(what, at, shift, studio);
                let cursor = view.cursor(at);
                self.panel.set_cursor(cursor);
                (change, None)
            }
            PanelEvent::Wheel(notches) => {
                view.turn_wheel(notches);
                (Change::Nothing, None)
            }
            PanelEvent::Moved => {
                // While it is carried it stays as it is, and it settles when it is put down.
                if !self.panel.is_carried() {
                    self.fit();
                }
                (Change::Nothing, None)
            }
            PanelEvent::Dismissed => (Change::Nothing, Some(Want::Close)),
            _ => (Change::Nothing, None),
        }
    }

    fn look_at(&mut self, change: Change) {
        match change {
            Change::Nothing => {}
            Change::Parts(parts) if !self.panel.view.needs_dress() => {
                self.panel.refresh_parts(&parts);
            }
            _ => self.change(|_| ()),
        }
    }

    fn tick(&mut self, now: Instant) -> Result<Next, PortError> {
        let calm = self.kit.preferences.calm;
        let is_active = self.panel.is_active();
        let (change, next) = self.panel.view.step(now, calm, is_active);
        self.look_at(change);
        Ok(next.sooner(self.panel.tick(now)?))
    }
}

fn room_at(spot: PxPoint) -> f32 {
    placing::height_room(Some(spot)).unwrap_or(f32::INFINITY)
}

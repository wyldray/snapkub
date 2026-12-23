//! The open set on the screen: a small bar while people work on something else, or the board with
//! all of its pictures. Both stand in the same spot, and only one of them at a time.

use std::time::Instant;

use application::{pictures::Pictures, ports::PortError};
use domain::{
    geometry::{DipSize, PxPoint, PxRect},
    picture_set::PictureId,
};
use platform::{event_loop::Next, preferences::Preferences};
use ui::{
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand, View},
    set_bar::{BarCommand, SetBar},
};

use crate::{
    asks::Ask,
    board_window::{BoardWindow, board_of},
    editor_window::{EditorWindow, make_way},
    placing::{self, lower_right},
};

pub struct SetCorner {
    kit: Kit,
    /// The capture key, as people read it.
    hotkey: String,
    /// What else stands in the corner.
    beside: Option<PxRect>,
    bar: Option<Panel<SetBar>>,
    board: Option<BoardWindow>,
    /// The lower right corner of the spot people moved it to.
    spot: Option<PxPoint>,
    /// Where the bar was that a new one takes the place of.
    before: Option<PxRect>,
    /// The editor is in use, so both lie behind it.
    is_behind: bool,
}

/// Out of the lower edge, where the spot is.
const ANCHOR: (f32, f32) = (0.5, 1.0);

impl SetCorner {
    pub fn new(kit: Kit) -> Self {
        Self {
            kit,
            hotkey: String::new(),
            beside: None,
            bar: None,
            board: None,
            spot: None,
            before: None,
            is_behind: false,
        }
    }

    pub fn is_still(&self) -> bool {
        self.bar.as_ref().is_none_or(Panel::is_still)
            && self.board.as_ref().is_none_or(BoardWindow::is_still)
    }

    /// Where the bar or the board is.
    pub fn place(&self) -> Option<PxRect> {
        let board = self.board.as_ref().filter(|b| !b.is_closing());
        let bar = self.bar.as_ref().filter(|b| !b.is_closing());
        board.map(BoardWindow::place).or(bar.map(Panel::place))
    }

    /// Something else stands at `place`, perhaps in the corner. What opens next goes next to it.
    pub fn stand_beside(&mut self, place: Option<PxRect>) {
        self.beside = place;
    }

    /// Gives back what is only needed to draw.
    pub fn rest(&mut self) {
        if let Some(bar) = &mut self.bar {
            bar.rest();
        }
        if let Some(board) = &mut self.board {
            board.rest();
        }
    }

    /// Takes both away at once. The set stays as it is, and so do the pictures taken out of it.
    pub fn clear(&mut self) {
        self.bar = None;
        self.board = None;
        self.before = None;
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        // One that cannot be drawn now keeps its old look.
        if let Some(bar) = &mut self.bar {
            let _ = bar.set_preferences(preferences);
        }
        if let Some(board) = &mut self.board {
            let _ = board.set_preferences(preferences);
        }
    }

    pub fn show_key(&mut self, hotkey: String) {
        self.hotkey = hotkey;
        if let Some(board) = &mut self.board {
            board.show_key(&self.hotkey);
        }
    }

    /// The picture on the board that people want to edit, and where they see it.
    pub fn picked(&mut self) -> Option<(PictureId, PxRect)> {
        self.board.as_mut().and_then(BoardWindow::picked)
    }

    /// Lies behind the editor while people work there, and above everything again after that.
    pub fn make_way(&mut self, editor: Option<&EditorWindow>) {
        if self.is_behind == editor.is_some() {
            return;
        }
        self.is_behind = editor.is_some();
        if let Some(bar) = &self.bar {
            make_way(bar, editor);
        }
        if let Some(board) = &self.board {
            board.make_way(editor);
        }
    }

    /// A picture of the set was edited.
    pub fn show_changes(&mut self, pictures: &Pictures) {
        if let Some(board) = self.board.as_mut().filter(|b| !b.is_closing()) {
            board.show(pictures);
        }
        // It shows the last picture. A new one comes up where it was.
        if let Some(bar) = self.bar.take() {
            self.before = Some(bar.place());
        }
    }

    /// Opens the board, or brings it to the front. `keyboard` says when a new one gets the keyboard.
    pub fn open_board(&mut self, pictures: &Pictures, keyboard: Keyboard) -> Result<(), PortError> {
        if let Some(board) = self.board.as_ref().filter(|b| !b.is_closing()) {
            board.raise();
            return Ok(());
        }
        let mut view = board_of(pictures, &self.hotkey);
        let near = self.bar.as_ref().map(Panel::place);
        view.set_room(self.room(near));
        let stand = Stand {
            keyboard,
            ..self.stand(view.size(), near)?
        };
        self.board = Some(BoardWindow::open(self.kit.clone(), stand, view)?);
        if let Some(bar) = &mut self.bar {
            bar.close();
        }
        Ok(())
    }

    fn open_bar(&mut self, pictures: &Pictures) -> Result<Panel<SetBar>, PortError> {
        let items = pictures.open_set().map_or(&[][..], |set| set.items());
        let top = items.last().and_then(|item| pictures.thumb(item.id));
        let is_copied = pictures.is_set_copied();
        let studio = self.kit.studio()?;
        let view = SetBar::new(top.cloned(), items.len(), is_copied, &studio);
        let near = self.board.as_ref().map(BoardWindow::place);
        let near = near.or(self.before.take());
        let stand = self.stand(view.size(), near)?;
        Panel::open(view, self.kit.clone(), stand)
    }

    /// Where people moved it to, or else where the other one is.
    fn spot(&self, near: Option<PxRect>) -> Option<PxPoint> {
        self.spot.or(near.map(lower_right))
    }

    /// The height that the screen leaves for the board where it will stand.
    fn room(&self, near: Option<PxRect>) -> f32 {
        placing::height_room(self.spot(near)).unwrap_or(f32::INFINITY)
    }

    /// Where people moved it to, or else where the other one is, or else in the corner.
    fn stand(&self, size: DipSize, near: Option<PxRect>) -> Result<Stand, PortError> {
        let stand = match self.spot(near) {
            Some(spot) => placing::up_from(spot, size, self.beside),
            None => placing::in_the_corner(size, self.beside),
        };
        let stand = stand.ok_or(PortError::BadPicture)?;
        Ok(Stand {
            anchor: ANCHOR,
            ..stand
        })
    }

    /// Takes in what happened and moves everything on. `has_room` says that nothing else stands in
    /// the corner, so that the bar may come up.
    pub fn turn(
        &mut self,
        now: Instant,
        has_room: bool,
        pictures: &mut Pictures,
        asks: &mut Vec<Ask>,
    ) -> Next {
        // The time of a picture that was taken out runs here, whatever the windows do.
        pictures.expire(now);
        self.hear_bar(pictures, asks);
        self.hear_board(pictures, asks);
        if has_room {
            self.show_bar(pictures);
        }
        let undo = pictures.time_left(now).map_or(Next::Wait, Next::WaitFor);
        self.run_bar(now).sooner(self.run_board(now)).sooner(undo)
    }

    fn is_board_open(&self) -> bool {
        self.board.as_ref().is_some_and(|b| !b.is_closing())
    }

    #[cfg(test)]
    pub fn shows(&self) -> (bool, bool) {
        (self.is_board_open(), self.bar.is_some())
    }

    /// As long as a set is open, people see it somewhere. A set without pictures that nobody looks
    /// at is over.
    fn show_bar(&mut self, pictures: &mut Pictures) {
        if self.is_board_open() || self.bar.is_some() {
            return;
        }
        match pictures.open_set().map(|set| set.is_empty()) {
            // What was taken out can still come back to it.
            Some(true) if pictures.removed_step().is_some() => {}
            Some(true) => pictures.end_set(),
            // Without its bar the set still grows with every capture.
            Some(false) => self.bar = self.open_bar(pictures).ok(),
            None => {}
        }
    }

    fn hear_bar(&mut self, pictures: &mut Pictures, asks: &mut Vec<Ask>) {
        let Some(bar) = &mut self.bar else {
            return;
        };
        let mut wants_board = false;
        for event in bar.events() {
            match event {
                PanelEvent::Chosen(BarCommand::All) if bar.view.is_copied => wants_board = true,
                PanelEvent::Chosen(BarCommand::All) => {
                    // If it does not work the bench tries again for a while, and then says so.
                    pictures.copy_set();
                }
                PanelEvent::Chosen(BarCommand::More) => asks.push(Ask::Capture),
                PanelEvent::Chosen(BarCommand::End) => {
                    pictures.end_set();
                    bar.close();
                }
                PanelEvent::Moved => self.spot = Some(lower_right(bar.place())),
                _ => {}
            }
        }
        let is_copied = pictures.is_set_copied();
        if bar.view.is_copied != is_copied && !bar.is_closing() {
            bar.view.is_copied = is_copied;
            // A failed redraw leaves the old look, and the panel tries again by itself.
            let _ = bar.refresh();
        }
        if wants_board {
            // If it cannot open the bar is still there.
            let _ = self.open_board(pictures, Keyboard::AtOnce);
        }
    }

    fn hear_board(&mut self, pictures: &mut Pictures, asks: &mut Vec<Ask>) {
        let Some(board) = &mut self.board else {
            return;
        };
        if board.events(pictures, asks) {
            let spot = lower_right(board.place());
            self.spot = Some(spot);
            // Another screen may leave another height.
            board.fit_to(placing::height_room(Some(spot)));
        }
        if !board.is_closing() {
            board.look_at(pictures);
        }
    }

    fn run_bar(&mut self, now: Instant) -> Next {
        let Some(bar) = &mut self.bar else {
            return Next::Wait;
        };
        let next = bar.tick(now);
        if bar.is_closed() {
            self.bar = None;
            return Next::Wait;
        }
        next
    }

    fn run_board(&mut self, now: Instant) -> Next {
        let Some(board) = &mut self.board else {
            return Next::Wait;
        };
        let next = board.tick(now);
        if board.is_closed() {
            self.board = None;
            return Next::Wait;
        }
        next
    }
}

//! The board at work: what people do with the pictures of the set, and how the board shows it.
//! The clipboard follows every change, as long as nobody copied something else in between.

use std::time::Instant;

use application::{pictures::Pictures, ports::PortError};
use domain::{
    geometry::PxRect,
    motion::{self, mix},
    picture_set::{PictureId, SetError},
};
use platform::{event_loop::Next, preferences::Preferences, screens::work_area};
use ui::{
    inbox::KeyPress,
    panel::{Kit, Panel, PanelEvent, Stand, View},
    set_board::{BoardCommand, SetBoard},
    strings::notice,
    switch::Switch,
};

use crate::{
    asks::Ask,
    editor_window::{EditorWindow, make_way},
};

pub struct BoardWindow {
    panel: Panel<SetBoard>,
    calm: bool,
    /// Something on it is sliding.
    is_moving: bool,
    /// When the pictures were copied last.
    copied: Option<Instant>,
    /// The picture people want to edit, and where they see it.
    picked: Option<(PictureId, PxRect)>,
}

/// A board that shows the set as it is now.
pub fn board_of(pictures: &Pictures, hotkey: &str) -> SetBoard {
    let mut board = SetBoard::new(hotkey.to_owned());
    if let Some(set) = pictures.open_set() {
        board.steps = Switch::new(set.steps_on());
        board.joined = Switch::new(set.is_joined());
    }
    fill(&mut board, pictures);
    board
}

fn fill(board: &mut SetBoard, pictures: &Pictures) {
    let items = pictures.open_set().map_or(&[][..], |set| set.items());
    board.show(items.iter().map(|item| {
        let device = item.look.map(|look| look.device);
        (item.id, pictures.thumb(item.id).cloned(), device)
    }));
    board.is_copied = pictures.is_set_copied();
    board.taken_out = pictures.removed_step();
}

impl BoardWindow {
    pub fn open(kit: Kit, stand: Stand, board: SetBoard) -> Result<Self, PortError> {
        Ok(Self {
            calm: kit.preferences.calm,
            is_moving: false,
            panel: Panel::open(board, kit, stand)?,
            copied: None,
            picked: None,
        })
    }

    pub fn place(&self) -> PxRect {
        self.panel.place()
    }

    pub fn picked(&mut self) -> Option<(PictureId, PxRect)> {
        self.picked.take()
    }

    /// Lies behind the editor while people work there, and above everything again after that.
    pub fn make_way(&self, editor: Option<&EditorWindow>) {
        make_way(&self.panel, editor);
    }

    pub fn close(&mut self) {
        self.panel.close();
    }

    pub fn is_closing(&self) -> bool {
        self.panel.is_closing()
    }

    pub fn is_closed(&self) -> bool {
        self.panel.is_closed()
    }

    pub fn raise(&self) {
        self.panel.raise();
    }

    pub fn is_still(&self) -> bool {
        self.panel.is_still() && !self.is_moving && self.copied.is_none()
    }

    /// Gives back what is only needed to draw.
    pub fn rest(&mut self) {
        self.panel.view.rest();
        self.panel.rest();
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.calm = preferences.calm;
        self.panel.set_preferences(preferences)
    }

    /// The screen leaves this much height, in design units. The grid of pictures gives way to it.
    pub fn fit_to(&mut self, room: Option<f32>) {
        let room = room.unwrap_or(f32::INFINITY);
        // While the board is carried it stays as it is, and it settles when it is put down.
        if !self.panel.is_carried() && self.panel.view.room() != room {
            self.change(|board| board.set_room(room));
        }
    }

    pub fn show_key(&mut self, hotkey: &str) {
        self.change(|board| hotkey.clone_into(&mut board.hotkey));
    }

    /// Another program may have copied something in the meantime, and a picture that was taken out
    /// may have run out of time.
    pub fn look_at(&mut self, pictures: &Pictures) {
        let (is_copied, taken_out) = (pictures.is_set_copied(), pictures.removed_step());
        let view = &self.panel.view;
        if view.is_copied != is_copied || view.taken_out != taken_out {
            self.change(|board| {
                board.is_copied = is_copied;
                board.taken_out = taken_out;
            });
        }
    }

    /// Handles what people did. Answers whether they moved the board to another spot.
    pub fn events(&mut self, pictures: &mut Pictures, asks: &mut Vec<Ask>) -> bool {
        let mut moved = false;
        for event in self.panel.events() {
            match event {
                PanelEvent::Chosen(command) => self.follow(command, pictures, asks),
                PanelEvent::Dismissed | PanelEvent::Closed => self.close(),
                PanelEvent::Focused(BoardCommand::Picture(id)) => {
                    self.change(|board| board.reveal(id));
                }
                PanelEvent::Carried {
                    what: BoardCommand::Picture(id),
                    by,
                    at,
                } => self.change(|board| board.carry(id, by, at)),
                PanelEvent::Dropped(_) => self.put_down(pictures),
                PanelEvent::Wheel(notches) => self.change(|board| board.turn_wheel(notches)),
                PanelEvent::Key(key) => self.press(key, pictures, asks),
                PanelEvent::Moved => moved = true,
                _ => {}
            }
        }
        moved
    }

    fn follow(&mut self, command: BoardCommand, pictures: &mut Pictures, asks: &mut Vec<Ask>) {
        match command {
            BoardCommand::Shrink => self.close(),
            BoardCommand::End => {
                pictures.end_set();
                self.close();
            }
            BoardCommand::CopyAgain => {
                // If it does not work the bench tries again for a while, and then says so.
                self.copy(pictures);
            }
            BoardCommand::Picture(id) => self.pick(id),
            BoardCommand::Remove(id) => self.take_out(id, pictures),
            BoardCommand::BringBack => self.bring_back(pictures, asks),
            BoardCommand::Steps => {
                let on = !self.panel.view.steps.is_on();
                pictures.set_steps(on);
                self.panel.view.steps.turn(on);
                self.show(pictures);
            }
            BoardCommand::Joined => {
                let on = !self.panel.view.joined.is_on();
                pictures.set_joined(on);
                self.panel.view.joined.turn(on);
                self.show(pictures);
            }
            BoardCommand::More => asks.push(Ask::Capture),
        }
    }

    fn pick(&mut self, id: PictureId) {
        let corner = self.panel.place().origin();
        let place = self.panel.view.picture_place(id);
        self.picked = place.map(|place| {
            let place = self.panel.scale().rect_px(place);
            (id, place.offset(corner.x, corner.y))
        });
    }

    /// What can be done with the keyboard alone, besides going to a button and pressing it.
    fn press(&mut self, key: KeyPress, pictures: &mut Pictures, asks: &mut Vec<Ask>) {
        const DELETE: u16 = 0x2E;
        const C: u16 = 0x43;
        const Z: u16 = 0x5A;
        match key.code {
            _ if key.alt && key.ctrl => return,
            C if key.ctrl => return self.copy(pictures),
            Z if key.ctrl => return self.bring_back(pictures, asks),
            _ => {}
        }
        let Some(BoardCommand::Picture(id)) = self.panel.focused() else {
            return;
        };
        let Some(at) = self.panel.view.index_of(id) else {
            return;
        };
        if key.code == DELETE {
            // A key held down must not take out picture after picture.
            if !key.repeat {
                self.take_out(id, pictures);
                let next = self.panel.view.picture_near(at);
                self.go_to(next.map_or(BoardCommand::More, BoardCommand::Picture));
            }
        } else if key.alt
            && let Some(to) = neighbour(at, key.code)
            && pictures.move_to(id, to)
        {
            self.show(pictures);
            self.go_to(BoardCommand::Picture(id));
        }
    }

    fn go_to(&mut self, command: BoardCommand) {
        self.panel.focus_on(command);
        if let BoardCommand::Picture(id) = command {
            self.change(|board| board.reveal(id));
        }
    }

    fn copy(&mut self, pictures: &mut Pictures) {
        if !self.panel.view.is_empty() {
            pictures.copy_set();
            self.show(pictures);
        }
    }

    fn take_out(&mut self, id: PictureId, pictures: &mut Pictures) {
        if pictures.remove(id, Instant::now()).is_some() {
            self.show(pictures);
        }
    }

    fn bring_back(&mut self, pictures: &mut Pictures, asks: &mut Vec<Ask>) {
        match pictures.put_back() {
            Ok(id) => {
                self.show(pictures);
                self.change(|board| board.reveal(id));
            }
            Err(SetError::Full) => asks.push(Ask::Tell(notice::BRING_BACK_FULL.to_owned())),
            // Nothing waits any more. The line under the pictures goes at the next look.
            Err(_) => {}
        }
    }

    fn put_down(&mut self, pictures: &mut Pictures) {
        if let Some((id, index)) = self.panel.view.put_down() {
            pictures.move_to(id, index);
        }
        self.show(pictures);
    }

    /// Shows the set as it is now, and that the clipboard has kept up with it.
    pub fn show(&mut self, pictures: &Pictures) {
        self.copied = pictures.is_set_copied().then(Instant::now);
        self.change(|board| fill(board, pictures));
    }

    /// Changes the board and draws it again. Its lower edge stays where it is.
    fn change(&mut self, change: impl FnOnce(&mut SetBoard)) {
        let before = self.panel.scale().size_px(self.panel.view.size());
        let place = self.panel.place();
        change(&mut self.panel.view);
        let after = self.panel.place();
        // A failed redraw leaves the old look, and the panel tries again by itself.
        let _ = if after.size() == before {
            self.panel.refresh()
        } else {
            let free = work_area(place.middle()).map_or(place, |(free, _)| free);
            let wanted = after.offset(0, place.bottom() - after.bottom());
            self.panel.reshape(wanted.kept_in(free).origin())
        };
    }

    pub fn tick(&mut self, now: Instant) -> Next {
        let ticking = self.step_tick(now);
        self.is_moving = self.panel.view.step(now, self.calm);
        let mut next = Next::Wait;
        if self.is_moving || ticking {
            let _ = self.panel.refresh();
            next = Next::Frame;
        }
        next.sooner(self.panel.tick(now))
    }

    /// The tick next to the status answers every change with a little jump.
    fn step_tick(&mut self, now: Instant) -> bool {
        let Some(since) = self.copied else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        let grown = motion::TICK.progress(elapsed, self.calm);
        self.panel.view.tick = mix(motion::TICK_FROM_SCALE, 1.0, grown);
        if motion::TICK.is_over(elapsed, self.calm) {
            self.copied = None;
        }
        true
    }
}

/// Where an arrow key takes the picture at `at`: one place along, or one row up or down.
fn neighbour(at: usize, key: u16) -> Option<usize> {
    const LEFT: u16 = 0x25;
    const UP: u16 = 0x26;
    const RIGHT: u16 = 0x27;
    const DOWN: u16 = 0x28;
    match key {
        LEFT => at.checked_sub(1),
        UP => at.checked_sub(2),
        RIGHT => Some(at + 1),
        DOWN => Some(at + 2),
        _ => None,
    }
}

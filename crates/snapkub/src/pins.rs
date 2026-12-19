//! All the pictures pinned to the screen.

use std::{rc::Rc, time::Instant};

use application::{pictures::Pictures, shelf::Shelf};
use domain::geometry::PxRect;
use platform::{event_loop::Next, preferences::Preferences};
use ui::{panel::Kit, strings::notice};

use crate::{
    asks::{Ask, Notice, tell},
    pin_window::{PinWindow, PinWish, Spot},
};

/// More than anybody can look at. Each one takes memory.
const MOST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinId(u64);

pub struct Pins {
    kit: Kit,
    list: Vec<Pin>,
    /// Off the screen while people edit it, or until it can come back.
    aside: Vec<Aside>,
    /// The one people want to edit, and where they see it.
    picked: Option<(PinId, PxRect)>,
    next: u64,
}

struct Pin {
    id: PinId,
    window: PinWindow,
}

struct Aside {
    id: PinId,
    shelf: Rc<Shelf>,
    spot: Spot,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Edited,
    /// Comes back as soon as nothing is in the way.
    Returning,
    /// It could not, and people know. Every turn tries again.
    Told,
}

impl Pins {
    pub fn new(kit: Kit) -> Self {
        Self {
            kit,
            list: Vec::new(),
            aside: Vec::new(),
            picked: None,
            next: 0,
        }
    }

    pub fn is_still(&self) -> bool {
        self.list.iter().all(|pin| pin.window.is_still())
    }

    /// Gives back what is only needed to draw.
    pub fn rest(&mut self) {
        self.list.iter_mut().for_each(|pin| pin.window.rest());
    }

    pub fn screens_changed(&mut self) {
        for pin in &mut self.list {
            pin.window.screens_changed();
        }
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        for pin in &mut self.list {
            // A pin that cannot be drawn now keeps its old look.
            let _ = pin.window.set_preferences(preferences);
        }
    }

    /// Pins a picture, right where it was taken if that is known.
    pub fn add(&mut self, shelf: Rc<Shelf>, taken: Option<PxRect>) -> Result<(), Notice> {
        if self.list.len() + self.aside.len() >= MOST {
            return Err(notice::TOO_MANY_PINS);
        }
        let window = PinWindow::open(self.kit.clone(), shelf, taken);
        let window = window.map_err(|_| notice::PIN_FAILED)?;
        let id = PinId(self.next);
        self.next += 1;
        self.list.push(Pin { id, window });
        Ok(())
    }

    // Editing

    pub fn picked(&mut self) -> Option<(PinId, PxRect)> {
        self.picked.take()
    }

    pub fn shelf(&self, id: PinId) -> Option<&Rc<Shelf>> {
        let pin = self.list.iter().find(|pin| pin.id == id)?;
        Some(pin.window.shelf())
    }

    /// How many are on the screen.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// As after a click on the button of the first one.
    #[cfg(test)]
    pub fn pick_first(&mut self) {
        self.picked = self.list.first().map(|pin| (pin.id, pin.window.place()));
    }

    /// Takes a pin off the screen until `bring_back`.
    pub fn set_aside(&mut self, id: PinId) {
        if let Some(at) = self.list.iter().position(|pin| pin.id == id) {
            let window = self.list.remove(at).window;
            self.aside.push(Aside {
                id,
                shelf: window.shelf().clone(),
                spot: window.spot(),
                stage: Stage::Edited,
            });
        }
    }

    /// Pins the one that was set aside again in its old spot, with another picture if there is one.
    /// That happens in the next `turn`. A pin that is back already stays as it is.
    pub fn bring_back(&mut self, id: PinId, edited: Option<Rc<Shelf>>) {
        let Some(aside) = self.aside.iter_mut().find(|aside| aside.id == id) else {
            return;
        };
        if let Some(edited) = edited {
            aside.shelf = edited;
        }
        if aside.stage == Stage::Edited {
            aside.stage = Stage::Returning;
        }
    }

    fn return_pins(&mut self, asks: &mut Vec<Ask>) {
        for mut aside in std::mem::take(&mut self.aside) {
            if aside.stage == Stage::Edited {
                self.aside.push(aside);
                continue;
            }
            match PinWindow::open_at(self.kit.clone(), aside.shelf.clone(), &aside.spot) {
                Ok(window) => self.list.push(Pin {
                    id: aside.id,
                    window,
                }),
                Err(_) => {
                    if aside.stage == Stage::Returning {
                        tell(asks, notice::PIN_FAILED);
                    }
                    aside.stage = Stage::Told;
                    self.aside.push(aside);
                }
            }
        }
    }

    /// While `is_choosing` the frozen screens lie on top, and nothing new may come up above them.
    pub fn turn(
        &mut self,
        now: Instant,
        is_choosing: bool,
        pictures: &mut Pictures,
        asks: &mut Vec<Ask>,
    ) -> Next {
        if !is_choosing {
            self.return_pins(asks);
        }
        let mut next = Next::Wait;
        for Pin { id, window } in &mut self.list {
            match window.events() {
                Some(PinWish::Copy) => match pictures.copy_other(window.shelf()) {
                    Ok(()) => window.show_copied(),
                    Err(_) => tell(asks, notice::COPY_FAILED),
                },
                Some(PinWish::Edit) => self.picked = Some((*id, window.place())),
                None => {}
            }
            match window.tick(now, is_choosing) {
                Ok(soon) => next = next.sooner(soon),
                Err(_) => window.close(),
            }
        }
        self.list.retain(|pin| !pin.window.is_closed());
        next
    }
}

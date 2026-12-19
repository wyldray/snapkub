//! Everything that stays on the screen after a capture, and what people do with it there.

use std::time::Instant;

use application::pictures::{Pictures, Taken};
use domain::{geometry::PxRect, picture::Picture};
use platform::{
    event_loop::Next,
    preferences::Preferences,
    save::{Answer, Saver},
};
use ui::{
    card::CardCommand,
    flight::Flight,
    panel::{Kit, Stand},
    strings::notice,
};

use crate::{
    asks::Ask,
    card_window::{CardWindow, Contents},
    pin_window::PinWindow,
    set_corner::SetCorner,
};

/// More than anybody can look at. Each one takes memory.
const MOST_PINS: usize = 20;

/// A picture that was just cut out of the frozen screens.
pub struct Cut {
    pub picture: Picture,
    /// Where it was on the desk.
    pub area: PxRect,
    /// People still see it there.
    pub is_seen: bool,
    pub dpi: u32,
    /// Where its card goes, and what the card will cover.
    pub card: Option<(Stand, Option<Picture>)>,
}

/// Fields are dropped from top to bottom: the piece in flight lies above the card.
pub struct Bench {
    flight: Option<Flight>,
    card: Option<CardWindow>,
    set: SetCorner,
    pins: Vec<PinWindow>,
    /// Where the latest picture was taken.
    area: Option<PxRect>,
    kit: Kit,
    pictures: Pictures,
    saver: Saver,
    /// What the file dialog is open for is still on the card.
    saving_card: bool,
    asks: Vec<Ask>,
}

impl Bench {
    pub fn new(pictures: Pictures, saver: Saver, kit: Kit) -> Self {
        Self {
            flight: None,
            card: None,
            set: SetCorner::new(kit.clone()),
            pins: Vec::new(),
            area: None,
            kit,
            pictures,
            saver,
            saving_card: false,
            asks: Vec::new(),
        }
    }

    /// Nothing here needs drawing tools or raw pixels right now.
    pub fn is_resting(&self) -> bool {
        self.flight.is_none()
            && self.card.is_none()
            && self.set.is_still()
            && self.pins.iter().all(PinWindow::is_still)
    }

    /// Gives back what only people who are looking need.
    pub fn rest(&mut self) {
        self.pins.iter_mut().for_each(PinWindow::rest);
        self.set.rest();
        self.pictures.rest();
    }

    pub fn has_latest(&self) -> bool {
        self.pictures.latest().is_some()
    }

    /// The screen is about to be captured: nothing may be in the way. Pins stay where they are, under
    /// the frozen screen.
    pub fn make_room(&mut self) {
        self.flight = None;
        self.drop_card();
        self.set.clear();
    }

    fn drop_card(&mut self) {
        self.card = None;
        self.saving_card = false;
    }

    /// A new picture: ready to paste first, then on its way to its card.
    pub fn receive(&mut self, cut: Cut) {
        self.make_room();
        self.area = Some(cut.area);
        let taken = self.pictures.take(cut.picture.clone(), cut.dpi);
        match taken {
            Taken::SetFull => self.tell(notice::SET_FULL),
            Taken::NotKept => self.tell(notice::NOT_KEPT),
            Taken::Alone | Taken::Step(_) => {}
        }
        let contents = Contents {
            picture: &cut.picture,
            step: match taken {
                Taken::Step(n) => Some(n),
                _ => None,
            },
            copied: self.pictures.copied(),
        };
        // Without its card the picture can still be pasted.
        let kit = self.kit.clone();
        self.card = cut.card.and_then(|(stand, behind)| {
            CardWindow::open(kit, stand, contents, behind.as_ref()).ok()
        });
        if let Some(card) = self.card.as_ref().filter(|_| cut.is_seen)
            && !self.kit.preferences.calm
        {
            self.flight = Flight::start(&cut.picture, cut.area, card.landing()).ok();
        }
    }

    /// Shows the latest picture once more, or all of its set if it belongs to one.
    pub fn show_latest(&mut self, stand: Option<Stand>) {
        if self.pictures.latest_is_in_set() {
            self.pictures.reopen_set();
            if self.set.open_board(&self.pictures).is_ok() {
                return self.drop_card();
            }
        }
        self.set.clear();
        let (Some(latest), Some(stand)) = (self.pictures.latest(), stand) else {
            return;
        };
        let opened = latest.picture().and_then(|picture| {
            let contents = Contents {
                picture: &picture,
                step: None,
                copied: self.pictures.copied(),
            };
            CardWindow::open(self.kit.clone(), stand, contents, None)
        });
        self.saving_card = false;
        self.card = opened.ok();
    }

    /// The picture left its set, so its card looks like the card of a picture that was alone.
    fn show_card_alone(&mut self) {
        let copied = self.pictures.copied();
        let picture = self.pictures.latest().and_then(|l| l.picture().ok());
        match (&mut self.card, picture) {
            (Some(card), Some(picture)) => card.leave_set(&picture, copied),
            (Some(card), None) => card.show_copied(copied),
            (None, _) => {}
        }
    }

    pub fn clipboard_taken(&mut self) {
        let copied = self.pictures.copied();
        if let Some(card) = &mut self.card {
            card.show_copied(copied);
        }
    }

    /// A program asked for the pictures. Says so if it could not have all of them.
    pub fn pasted(&mut self) {
        let left_out = self.pictures.newly_left_out();
        if !left_out.is_empty() {
            self.tell(&notice::left_out(&left_out));
        }
    }

    /// Monitors changed. What has a fixed place may now be out of reach.
    pub fn screens_changed(&mut self) {
        self.make_room();
        self.pins.iter_mut().for_each(PinWindow::screens_changed);
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        self.set.set_preferences(preferences);
        for pin in &mut self.pins {
            // A pin that cannot be drawn now keeps its old look.
            let _ = pin.set_preferences(preferences);
        }
        if let Some(card) = &mut self.card
            && card.set_preferences(preferences).is_err()
        {
            self.drop_card();
        }
    }

    /// The capture key changed.
    pub fn show_key(&mut self, hotkey: String) {
        self.set.show_key(hotkey);
    }

    fn tell(&mut self, words: &str) {
        self.asks.push(Ask::Tell(words.to_owned()));
    }

    /// Takes in what happened and moves everything on. While people choose what to capture, nothing
    /// new comes up.
    pub fn turn(&mut self, now: Instant, is_choosing: bool) -> (Vec<Ask>, Next) {
        self.hear_saver();
        let commands = self.card.as_mut().map(CardWindow::events);
        for command in commands.into_iter().flatten() {
            self.follow_card(command);
        }
        let next = self
            .run_flight(now)
            .sooner(self.run_card(now))
            .sooner(self.run_pins(now, is_choosing));
        let has_room = !is_choosing && self.card.is_none();
        let set = &mut self.set;
        let next = next.sooner(set.turn(now, has_room, &mut self.pictures, &mut self.asks));
        (std::mem::take(&mut self.asks), next)
    }

    fn run_flight(&mut self, now: Instant) -> Next {
        let next = self.flight.as_ref().and_then(|f| f.tick(now));
        if next.is_none() {
            self.flight = None;
        }
        next.unwrap_or(Next::Wait)
    }

    fn run_card(&mut self, now: Instant) -> Next {
        let Some(card) = &mut self.card else {
            return Next::Wait;
        };
        match card.tick(now, self.saving_card) {
            Ok(next) if !card.is_closed() => next,
            _ => {
                self.drop_card();
                Next::Wait
            }
        }
    }

    fn follow_card(&mut self, command: CardCommand) {
        match command {
            CardCommand::Save => self.save_latest(),
            CardCommand::More => match self.pictures.start_set() {
                Ok(()) => self.asks.push(Ask::Capture),
                Err(_) => self.tell(notice::NOT_KEPT),
            },
            CardCommand::Alone => {
                self.pictures.leave_out_latest();
                self.show_card_alone();
            }
            CardCommand::CopyAgain => {
                self.pictures.copy_latest();
                self.clipboard_taken();
            }
            CardCommand::Pin => self.pin_latest(),
            CardCommand::Edit | CardCommand::Read => {}
        }
    }

    // Pins

    fn pin_latest(&mut self) {
        let Some(latest) = self.pictures.latest().cloned() else {
            return;
        };
        if self.pins.len() >= MOST_PINS {
            return self.tell(notice::TOO_MANY_PINS);
        }
        match PinWindow::open(self.kit.clone(), latest, self.area) {
            Ok(pin) => {
                self.pins.push(pin);
                if let Some(card) = &mut self.card {
                    card.close();
                }
            }
            Err(_) => self.tell(notice::PIN_FAILED),
        }
    }

    fn run_pins(&mut self, now: Instant, is_choosing: bool) -> Next {
        let mut next = Next::Wait;
        for i in 0..self.pins.len() {
            let wanted = self
                .pins
                .get_mut(i)
                .and_then(|pin| pin.events().then(|| pin.shelf().clone()));
            if let Some(shelf) = wanted {
                let done = self.pictures.copy_other(&shelf);
                match self.pins.get_mut(i) {
                    Some(pin) if done.is_ok() => pin.show_copied(),
                    _ => self.tell(notice::COPY_FAILED),
                }
                self.clipboard_taken();
            }
            if let Some(pin) = self.pins.get_mut(i) {
                match pin.tick(now, is_choosing) {
                    Ok(soon) => next = next.sooner(soon),
                    Err(_) => pin.close(),
                }
            }
        }
        self.pins.retain(|pin| !pin.is_closed());
        next
    }

    // Saving

    fn save_latest(&mut self) {
        if self.saver.is_asking() {
            return self.tell(notice::SAVE_OPEN);
        }
        let png = match self.pictures.latest() {
            Some(latest) => latest.png(),
            None => return,
        };
        match png.and_then(|png| self.saver.ask(png)) {
            Ok(()) => self.saving_card = true,
            Err(_) => self.tell(notice::SAVE_FAILED),
        }
    }

    fn hear_saver(&mut self) {
        let Some(answer) = self.saver.answer() else {
            return;
        };
        let on_card = std::mem::take(&mut self.saving_card);
        match (answer, &mut self.card) {
            (Answer::Saved, Some(card)) if on_card => card.show_saved(),
            (Answer::Failed, _) => self.tell(notice::SAVE_FAILED),
            (Answer::Saved | Answer::Cancelled, _) => {}
        }
    }
}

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

use crate::card_window::{CardWindow, Contents};

/// What the bench cannot do itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Capture,
    Tell(String),
}

/// A picture that was just cut out of the frozen screens.
pub struct Cut {
    pub picture: Picture,
    /// Where it was on the desk, when people can still see it there.
    pub from: Option<PxRect>,
    pub dpi: u32,
    /// Where its card goes, and what the card will cover.
    pub card: Option<(Stand, Option<Picture>)>,
}

/// Fields are dropped from top to bottom: the piece in flight lies above the card.
pub struct Bench {
    flight: Option<Flight>,
    card: Option<CardWindow>,
    pictures: Pictures,
    saver: Saver,
    /// What the file dialog is open for is still on the card.
    saving_card: bool,
    asks: Vec<Ask>,
}

impl Bench {
    pub fn new(pictures: Pictures, saver: Saver) -> Self {
        Self {
            flight: None,
            card: None,
            pictures,
            saver,
            saving_card: false,
            asks: Vec::new(),
        }
    }

    /// Nothing here needs drawing tools or raw pixels right now.
    pub fn is_resting(&self) -> bool {
        self.flight.is_none() && self.card.is_none()
    }

    /// Gives back what only people who are looking need.
    pub fn rest(&self) {
        self.pictures.rest();
    }

    pub fn has_latest(&self) -> bool {
        self.pictures.latest().is_some()
    }

    /// The screen is about to be captured: nothing of ours may be in the way.
    pub fn make_room(&mut self) {
        self.flight = None;
        self.drop_card();
    }

    fn drop_card(&mut self) {
        self.card = None;
        self.saving_card = false;
    }

    /// A new picture: ready to paste first, then on its way to its card.
    pub fn receive(&mut self, cut: Cut, kit: Kit) {
        self.make_room();
        let taken = self.pictures.take(cut.picture.clone(), cut.dpi);
        match taken {
            Taken::SetFull => self.tell(notice::SET_FULL),
            Taken::NotKept => self.tell(notice::NOT_KEPT),
            Taken::Alone | Taken::Step(_) => {}
        }
        let calm = kit.preferences.calm;
        let contents = Contents {
            picture: &cut.picture,
            step: match taken {
                Taken::Step(n) => Some(n),
                _ => None,
            },
            copied: self.pictures.copied(),
        };
        // Without its card the picture can still be pasted.
        self.card = cut.card.and_then(|(stand, behind)| {
            CardWindow::open(kit, stand, contents, behind.as_ref()).ok()
        });
        if let (Some(card), Some(from), false) = (&self.card, cut.from, calm) {
            self.flight = Flight::start(&cut.picture, from, card.landing()).ok();
        }
    }

    /// Shows the latest picture once more.
    pub fn show_latest(&mut self, kit: Kit, stand: Option<Stand>) {
        let (Some(latest), Some(stand)) = (self.pictures.latest(), stand) else {
            return;
        };
        let opened = latest.picture().and_then(|picture| {
            let contents = Contents {
                picture: &picture,
                step: None,
                copied: self.pictures.copied(),
            };
            CardWindow::open(kit, stand, contents, None)
        });
        self.saving_card = false;
        self.card = opened.ok();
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
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        if let Some(card) = &mut self.card
            && card.set_preferences(preferences).is_err()
        {
            self.drop_card();
        }
    }

    fn tell(&mut self, words: &str) {
        self.asks.push(Ask::Tell(words.to_owned()));
    }

    /// Takes in what happened and moves everything on.
    pub fn turn(&mut self, now: Instant) -> (Vec<Ask>, Next) {
        self.hear_saver();
        let commands = self.card.as_mut().map(CardWindow::events);
        for command in commands.into_iter().flatten() {
            self.follow_card(command);
        }
        let next = self.run_flight(now).sooner(self.run_card(now));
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
                self.clipboard_taken();
            }
            CardCommand::CopyAgain => {
                self.pictures.copy_latest();
                self.clipboard_taken();
            }
            CardCommand::Pin | CardCommand::Edit | CardCommand::Read => {}
        }
    }

    // Saving

    fn save_latest(&mut self) {
        if self.saver.is_asking() {
            return;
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

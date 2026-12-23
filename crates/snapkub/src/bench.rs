//! Everything that stays on the screen after a capture, and what people do with it there.

use std::time::{Duration, Instant};

use application::{
    pictures::{Copied, Copies, Page, Pictures, Taken},
    ports::CopyCount,
};
use domain::{
    document::Choices,
    geometry::{PxRect, PxSize},
    picture::Picture,
};
use platform::{
    event_loop::Next,
    open::Opener,
    preferences::{Preferences, double_click_time},
    reading::Reader,
    save::{Answer, Saver},
};
use ui::{
    card::{CardCommand, Contents},
    flight::Flight,
    long_panel,
    panel::{Keyboard, Kit, Stand},
    strings::notice,
};

use crate::{
    asks::{Ask, Notice, tell},
    card_window::CardWindow,
    easel::{Around, Easel, Order, Subject},
    pins::Pins,
    placing::lower_right,
    set_corner::SetCorner,
    texts::Texts,
};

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
    texts: Texts,
    set: SetCorner,
    pins: Pins,
    easel: Easel,
    /// Where the latest picture was taken.
    area: Option<PxRect>,
    kit: Kit,
    pictures: Pictures,
    saver: Saver,
    opener: Opener,
    /// Looks for what is private in the picture that people are editing.
    finder: Reader,
    /// What the file dialog is open for is still on the card.
    saving_card: bool,
    /// When people last pressed the card's button for that.
    asked_at: Option<Instant>,
    behind: Option<Behind>,
    /// When to look again after files of earlier pastes that a program had open.
    mend_at: Instant,
    asks: Vec<Ask>,
}

/// Another program holds the clipboard, so a change to what is ready to paste has to wait.
struct Behind {
    since: Instant,
    /// When to try again.
    next: Instant,
}

/// Each try waits for the other program for a moment, so there may not be too many.
const TRY_EVERY: Duration = Duration::from_millis(400);
const MEND_EVERY: Duration = Duration::from_secs(2);
/// After so long people have to do something about it.
const TRY_FOR: Duration = Duration::from_secs(8);

impl Bench {
    /// `reader` is for the text in a picture, and `finder` for what is private in it. People may want
    /// both at the same time.
    pub fn new(
        pictures: Pictures,
        saver: Saver,
        opener: Opener,
        reader: Reader,
        finder: Reader,
        kit: Kit,
    ) -> Self {
        Self {
            flight: None,
            card: None,
            texts: Texts::new(reader, kit.clone()),
            set: SetCorner::new(kit.clone()),
            pins: Pins::new(kit.clone()),
            easel: Easel::new(kit.clone()),
            area: None,
            kit,
            pictures,
            saver,
            opener,
            finder,
            saving_card: false,
            asked_at: None,
            behind: None,
            mend_at: Instant::now(),
            asks: Vec::new(),
        }
    }

    /// Nothing here needs drawing tools or raw pixels right now.
    pub fn is_resting(&self) -> bool {
        self.flight.is_none()
            && self.card.is_none()
            && self.texts.is_still()
            && self.set.is_still()
            && self.pins.is_still()
            && self.easel.is_still()
    }

    /// Gives back what only people who are looking need.
    pub fn rest(&mut self) {
        self.pins.rest();
        self.easel.rest();
        self.texts.rest();
        self.set.rest();
        self.pictures.rest();
    }

    pub fn has_latest(&self) -> bool {
        self.pictures.latest().is_some()
    }

    /// Whether the app can end now. If not, `Ask::Quit` follows once people have answered.
    pub fn may_quit(&mut self) -> bool {
        self.easel.may_quit(&self.pictures)
    }

    /// How many pinned pictures would be gone with the app.
    pub fn pins(&self) -> usize {
        self.pins.count()
    }

    /// Where the text of a picture is shown. The next card goes next to it.
    pub fn text_place(&self) -> Option<PxRect> {
        self.texts.place()
    }

    /// The screen is about to be captured: nothing may be in the way. What people work in stays where
    /// it is, under the frozen screen.
    pub fn make_room(&mut self) {
        self.easel.go_on();
        self.clear();
    }

    fn clear(&mut self) {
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
        self.prepare_set();
        self.area = Some(cut.area);
        let taken = self.pictures.take(cut.picture.clone(), cut.dpi);
        let screens = long_panel::screens(cut.picture.size().h, cut.area.h);
        self.show_card(&cut.picture, screens, taken, cut.card);
        if let Some(card) = self.card.as_ref().filter(|_| cut.is_seen)
            && !self.kit.preferences.calm
        {
            self.flight = Flight::start(&cut.picture, cut.area, card.landing()).ok();
        }
    }

    /// The set may be copied with what comes next, and nothing in it that people have covered in the editor
    /// may show up again then.
    fn prepare_set(&mut self) {
        let (easel, mut around) = self.easel();
        easel.prepare_set(&mut around);
    }

    /// A new picture of a web page. People see it on its card, as any other. `quietly` means that it does not
    /// take the place of what they would paste now.
    pub fn receive_page(&mut self, page: Page, quietly: bool, stand: Option<Stand>) {
        self.clear();
        // What people still work on does not go into a set that nobody pastes now.
        if !quietly {
            self.prepare_set();
        }
        let (size, screen) = (page.size, page.look.device.size());
        let one_screen = PxSize::new(size.w, size.w * screen.h / screen.w);
        self.area = Some(PxRect::new(0, 0, one_screen.w, one_screen.h));
        let taken = self.pictures.take_page(page, quietly);
        let picture = self.pictures.latest().map(|latest| latest.picture());
        match picture {
            Some(Ok(picture)) => {
                let screens = long_panel::screens(size.h, one_screen.h);
                self.show_card(&picture, screens, taken, stand.map(|stand| (stand, None)));
            }
            // It can still be pasted.
            _ => self.warn_of(taken),
        }
    }

    /// What people have made ready to paste so far.
    pub fn copies(&self) -> Copies {
        self.pictures.copies()
    }

    /// The app has put something else than a picture on the clipboard.
    pub fn count_other(&mut self, put: CopyCount) {
        self.pictures.count_other(put);
    }

    /// Web pages take a while, and people may have copied something else since they asked for them. As long as
    /// they would paste that, no page may take its place.
    pub fn has_newer(&self, since: Copies) -> bool {
        self.pictures.has_newer(since)
    }

    /// How many more pictures the open set can hold, or a new one.
    pub fn room(&self) -> usize {
        self.pictures.room()
    }

    /// The same page on several devices. They are ready to paste at once, unless they come `quietly`, and
    /// people see them on the board. `keyboard` says when that gets the keyboard.
    pub fn receive_pages(&mut self, pages: Vec<Page>, quietly: bool, keyboard: Keyboard) {
        self.clear();
        if !quietly {
            self.prepare_set();
        }
        let all = pages.len();
        let kept = self.pictures.take_pages(pages, quietly);
        // Without the board the bar comes up for the set, as soon as nobody works in the editor.
        if kept > 0 && self.easel.in_use().is_none() {
            let _ = self.set.open_board(&self.pictures, keyboard);
        }
        if kept < all {
            self.tell(if self.pictures.is_full() {
                notice::NO_ROOM_FOR_PAGES
            } else {
                notice::PAGES_NOT_KEPT
            });
        }
    }

    /// Without its card the picture can still be pasted.
    fn show_card(
        &mut self,
        picture: &Picture,
        screens: i32,
        taken: Taken,
        card: Option<(Stand, Option<Picture>)>,
    ) {
        let contents = Contents {
            picture,
            screens,
            step: match taken {
                Taken::Step(n) => Some(n),
                _ => None,
            },
            copied: self.pictures.copied(),
        };
        let kit = self.kit.clone();
        self.card = card.and_then(|(stand, behind)| {
            CardWindow::open(kit, stand, contents, behind.as_ref()).ok()
        });
        self.warn_of(taken);
    }

    fn warn_of(&mut self, taken: Taken) {
        let words = match taken {
            Taken::SetFull => notice::SET_FULL,
            Taken::NotKept => notice::NOT_KEPT,
            Taken::Alone | Taken::Step(_) => return,
        };
        if self.pictures.copied() == Copied::No {
            // The card itself has to say that, and has the button for it.
            self.tell(words);
        } else {
            self.warn(words);
        }
    }

    /// Shows the latest picture once more, or all of its set if it belongs to one.
    pub fn show_latest(&mut self, stand: Option<Stand>) {
        if self.pictures.latest_is_in_set() {
            self.pictures.reopen_set();
            let opened = self.set.open_board(&self.pictures, Keyboard::AtOnce);
            if opened.is_ok() {
                return self.drop_card();
            }
        }
        self.set.clear();
        let (Some(latest), Some(stand)) = (self.pictures.latest(), stand) else {
            return;
        };
        let opened = latest.picture().and_then(|picture| {
            let height = picture.size().h;
            let contents = Contents {
                picture: &picture,
                screens: self.area.map_or(1, |a| long_panel::screens(height, a.h)),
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
    pub fn pasted(&mut self, worked: bool) {
        let left_out = self.pictures.newly_left_out();
        if !left_out.is_empty() {
            self.asks.push(Ask::Tell(notice::left_out(&left_out)));
        } else if !worked {
            self.tell(notice::PASTE_FAILED);
        }
    }

    /// Monitors changed. What has a fixed place may now be out of reach.
    pub fn screens_changed(&mut self) {
        self.make_room();
        self.pins.screens_changed();
        self.easel.screens_changed();
        self.texts.screens_changed();
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.kit.preferences = preferences;
        self.set.set_preferences(preferences);
        self.pins.set_preferences(preferences);
        self.easel.set_preferences(preferences);
        self.texts.set_preferences(preferences);
        if let Some(card) = &mut self.card
            && card.set_preferences(preferences).is_err()
        {
            self.drop_card();
        }
    }

    /// Marks look like this from now on, and editors take all of the screen or not, until people
    /// choose something else.
    pub fn begin_with(&mut self, choices: Choices, fills_screen: bool) {
        self.easel.begin_with(choices, fills_screen);
    }

    /// The capture key changed.
    pub fn show_key(&mut self, hotkey: String) {
        self.set.show_key(hotkey);
    }

    fn tell(&mut self, words: Notice) {
        tell(&mut self.asks, words);
    }

    /// Says what did not work on the card, where people are looking. Without one it is said next to
    /// the clock.
    pub fn warn(&mut self, words: Notice) {
        let kit = &self.kit;
        if !self.card.as_mut().is_some_and(|c| c.warn(words, kit)) {
            self.tell(words);
        }
    }

    /// Takes in what happened and moves everything on. While people choose what to capture, nothing
    /// new comes up.
    pub fn turn(&mut self, now: Instant, is_choosing: bool) -> (Vec<Ask>, Next) {
        self.hear_saver();
        let commands = self.card.as_mut().map(CardWindow::events);
        for command in commands.into_iter().flatten() {
            self.follow_card(command);
        }
        let next = self.run_flight(now).sooner(self.run_card(now));
        let (pictures, asks) = (&mut self.pictures, &mut self.asks);
        let next = next.sooner(self.pins.turn(now, is_choosing, pictures, asks));
        self.set.stand_beside(self.texts.place());
        let has_room = !is_choosing && self.card.is_none() && self.easel.in_use().is_none();
        let next = next.sooner(self.set.turn(now, has_room, pictures, asks));
        self.edit_picked();
        let next = next.sooner(self.run_easel(now, is_choosing));
        let next = next.sooner(self.texts.turn(now, &mut self.asks));
        let words = [self.easel.newly_copied(), self.texts.newly_copied()];
        for put in words.into_iter().flatten() {
            self.pictures.count_other(put);
        }
        let next = next
            .sooner(self.catch_up(now))
            .sooner(self.mend_pastes(now));
        // Any of them may have copied something else.
        self.clipboard_taken();
        (std::mem::take(&mut self.asks), next)
    }

    // Editing

    fn edit_picked(&mut self) {
        if let Some((id, from)) = self.pins.picked()
            && let Some(shelf) = self.pins.shelf(id).cloned()
        {
            self.edit(Order {
                subject: Subject::Pin(id),
                shelf,
                from,
                taken: None,
            });
        } else if let Some((id, from)) = self.set.picked() {
            match self.pictures.shelf_of(id) {
                Ok(shelf) => self.edit(Order {
                    subject: Subject::Step(id),
                    shelf,
                    from,
                    taken: None,
                }),
                Err(_) => self.tell(notice::EDIT_FAILED),
            }
        }
    }

    fn edit_latest(&mut self) {
        let (Some(latest), Some(card)) = (self.pictures.latest().cloned(), &mut self.card) else {
            return;
        };
        let from = card.landing();
        card.close();
        let step = self.pictures.latest_step();
        self.edit(Order {
            subject: step.map_or(Subject::Alone, Subject::Step),
            shelf: latest,
            from,
            taken: self.area,
        });
    }

    fn edit(&mut self, order: Order) {
        self.easel.edit(order, &self.pictures);
    }

    fn run_easel(&mut self, now: Instant, is_choosing: bool) -> Next {
        let (easel, mut around) = self.easel();
        let next = easel.turn(now, is_choosing, &mut around);
        self.set.make_way(self.easel.in_use());
        next
    }

    /// Copies a change later that another program was in the way of.
    fn catch_up(&mut self, now: Instant) -> Next {
        if !self.pictures.is_behind() {
            self.behind = None;
            return Next::Wait;
        }
        let behind = self.behind.get_or_insert(Behind {
            since: now,
            next: now + TRY_EVERY,
        });
        if now < behind.next {
            return Next::WaitFor(behind.next - now);
        }
        behind.next = now + TRY_EVERY;
        let is_hopeless = now.saturating_duration_since(behind.since) > TRY_FOR;
        self.pictures.catch_up();
        if self.pictures.is_behind() && is_hopeless {
            self.pictures.stop_catching_up();
            self.tell(notice::COPY_FAILED);
        }
        // What shows whether it is copied looks again.
        Next::Frame
    }

    /// Files of earlier pastes must not go on showing what people have covered since, once the
    /// program that reads them lets go.
    fn mend_pastes(&mut self, now: Instant) -> Next {
        if now < self.mend_at {
            return Next::WaitFor(self.mend_at - now);
        }
        if !self.pictures.mend_pastes() {
            return Next::Wait;
        }
        self.mend_at = now + MEND_EVERY;
        Next::WaitFor(MEND_EVERY)
    }

    fn easel(&mut self) -> (&mut Easel, Around<'_>) {
        let around = Around {
            pictures: &mut self.pictures,
            pins: &mut self.pins,
            set: &mut self.set,
            saver: &mut self.saver,
            opener: &mut self.opener,
            finder: &mut self.finder,
            texts: &mut self.texts,
            asks: &mut self.asks,
        };
        (&mut self.easel, around)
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
        let next = card.tick(now, self.saving_card);
        if card.is_closed() {
            self.drop_card();
            return Next::Wait;
        }
        next
    }

    fn follow_card(&mut self, command: CardCommand) {
        match command {
            CardCommand::Save => self.save_latest(),
            CardCommand::More => match self.pictures.start_set() {
                Ok(()) => self.asks.push(Ask::Capture),
                Err(_) => self.warn(notice::NOT_KEPT),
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
            CardCommand::Edit | CardCommand::Picture => self.edit_latest(),
            CardCommand::Read => self.read_latest(),
        }
    }

    // Pins

    fn pin_latest(&mut self) {
        let Some(latest) = self.pictures.latest().cloned() else {
            return;
        };
        match self.pins.add(latest, self.area) {
            Ok(()) => {
                if let Some(card) = &mut self.card {
                    card.close();
                }
            }
            Err(words) => self.warn(words),
        }
    }

    // Reading

    /// The panel with the text comes up where the card was.
    fn read_latest(&mut self) {
        let (Some(latest), Some(card)) = (self.pictures.latest().cloned(), &mut self.card) else {
            return;
        };
        match self.texts.read(latest, lower_right(card.place())) {
            Ok(()) => card.close(),
            Err(_) => self.warn(notice::READ_FAILED),
        }
    }

    // Saving

    fn save_latest(&mut self) {
        if self.saver.is_asking() {
            // The second half of a double click asks for nothing new.
            let is_same_click = self
                .asked_at
                .is_some_and(|at| at.elapsed() < double_click_time());
            if !is_same_click {
                self.warn(notice::SAVE_OPEN);
            }
            return;
        }
        let png = match self.pictures.latest() {
            Some(latest) => latest.png(),
            None => return,
        };
        match png.and_then(|png| self.saver.ask(png)) {
            Ok(()) => {
                self.saving_card = true;
                self.asked_at = Some(Instant::now());
            }
            Err(_) => self.warn(notice::SAVE_FAILED),
        }
    }

    fn hear_saver(&mut self) {
        let Some(answer) = self.saver.answer() else {
            return;
        };
        match answer {
            Answer::Saved => self.easel.saved(&mut self.pictures),
            Answer::Failed | Answer::Cancelled => self.easel.not_saved(),
        }
        let on_card = std::mem::take(&mut self.saving_card);
        match (answer, &mut self.card) {
            (Answer::Saved, Some(card)) if on_card => card.show_saved(),
            (Answer::Failed, _) if on_card => self.warn(notice::SAVE_FAILED),
            (Answer::Failed, _) => self.easel.warn(&mut self.asks, notice::SAVE_FAILED),
            (Answer::Saved | Answer::Cancelled, _) => {}
        }
    }
}

#[cfg(test)]
mod tests;

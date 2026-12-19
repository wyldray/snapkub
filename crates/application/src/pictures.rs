//! What has been captured and where it is now: the latest picture, the set it may belong to, and
//! which of them people get when they paste.
//!
//! The clipboard follows the set. The one exception: once another program has put something there,
//! it stays until people ask for the pictures again or capture a new one.

use std::{
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

use domain::{
    geometry::PxSize,
    motion::UNDO_STAYS,
    picture::Picture,
    picture_set::{MAX_PICTURES, PictureId, PictureSet, RemovedPicture, SetError},
    scaling,
};

use crate::{
    collect::{Collect, CollectError},
    ports::{Badge, ClipboardWriter, PictureCodec, PortError, SetStore},
    set_offer::SetOffer,
    shelf::{Chosen, Shelf},
};

/// How large the small pictures of a set are at most: sharp on the board of a screen at 200%.
const THUMB: PxSize = PxSize::new(284, 168);

/// Everything this needs from the outside.
pub struct Tools {
    pub codec: Rc<dyn PictureCodec>,
    pub store: Rc<dyn SetStore>,
    pub clipboard: Rc<dyn ClipboardWriter>,
    pub badge: Rc<dyn Badge>,
    /// The words before each picture of a set, made from its step number.
    pub heading: fn(usize) -> String,
}

/// What people would get if they pasted now, seen from the latest picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copied {
    Picture,
    /// This many pictures, ready to paste at once.
    Set(usize),
    /// Something else.
    No,
}

/// What became of a new picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    Alone,
    /// It joined the open set as this step.
    Step(usize),
    /// The set has no room left, so the picture stands alone.
    SetFull,
    /// It could not be kept with the set, so it stands alone.
    NotKept,
}

struct Latest {
    shelf: Rc<Shelf>,
    /// Its name in the set, if it belongs to one.
    id: Option<PictureId>,
}

/// A picture that was taken out of the set and may still come back.
struct Waiting {
    picture: RemovedPicture,
    /// Since when it waits. After `UNDO_STAYS` it is gone for good.
    since: Instant,
}

/// What was put on the clipboard last.
enum Offer {
    Latest,
    Set(Rc<SetOffer>),
    /// One picture that is not the latest, kept here so that it can be packed.
    Other(Rc<Shelf>),
}

pub struct Pictures {
    tools: Tools,
    collect: Collect,
    /// A small one for each picture of the set. One that could not be made is missing.
    thumbs: HashMap<PictureId, Rc<Shelf>>,
    /// New captures join the set.
    is_open: bool,
    latest: Option<Latest>,
    /// Can still come back, the one that left first at the front.
    removed: VecDeque<Waiting>,
    offer: Option<Offer>,
    /// How many steps of it are known to be unreadable.
    left_out: usize,
    /// How dense the screen was that the latest picture came from.
    dpi: u32,
}

impl Pictures {
    pub fn new(tools: Tools) -> Self {
        Self {
            collect: Collect::new(tools.codec.clone(), tools.store.clone()),
            tools,
            thumbs: HashMap::new(),
            is_open: false,
            latest: None,
            removed: VecDeque::new(),
            offer: None,
            left_out: 0,
            dpi: 96,
        }
    }

    // The latest picture

    /// Takes a new capture in and makes it ready to paste, with its set if one is open.
    pub fn take(&mut self, picture: Picture, dpi: u32) -> Taken {
        let shelf = self.shelve(picture);
        self.dpi = dpi;
        let (id, taken) = if self.is_open {
            match self.join(&shelf) {
                Ok(id) => (Some(id), Taken::Step(self.collect.set().len())),
                Err(CollectError::Set(SetError::Full)) => (None, Taken::SetFull),
                Err(_) => (None, Taken::NotKept),
            }
        } else {
            (None, Taken::Alone)
        };
        self.latest = Some(Latest { shelf, id });
        self.copy_latest();
        taken
    }

    fn join(&mut self, shelf: &Shelf) -> Result<PictureId, CollectError> {
        if self.collect.set().is_full() {
            return Err(SetError::Full.into());
        }
        let picture = shelf.picture()?;
        // Packed once for the set and for the shelf.
        shelf.pack()?;
        let id = self.collect.add_png(shelf.size(), &shelf.png()?)?;
        self.keep_thumb(id, &picture);
        Ok(id)
    }

    fn keep_thumb(&mut self, id: PictureId, picture: &Picture) {
        let size = scaling::fit(picture.size(), THUMB);
        match scaling::scaled(picture, size) {
            Ok(small) => self.thumbs.insert(id, self.shelve(small)),
            // None is better than one that shows what is no longer there.
            Err(_) => self.thumbs.remove(&id),
        };
    }

    /// A picture from elsewhere, kept the way all pictures are kept.
    pub fn shelve(&self, picture: Picture) -> Rc<Shelf> {
        Shelf::new(self.tools.codec.clone(), picture)
    }

    /// A small version of a picture of the set.
    pub fn thumb(&self, id: PictureId) -> Option<&Rc<Shelf>> {
        self.thumbs.get(&id)
    }

    /// Takes a picture that left the set off the disk too.
    fn discard(&mut self, removed: RemovedPicture) {
        self.thumbs.remove(&removed.id());
        // A file that cannot be deleted now is swept up at the next start.
        let _ = self.collect.discard(removed);
    }

    pub fn latest(&self) -> Option<&Rc<Shelf>> {
        self.latest.as_ref().map(|l| &l.shelf)
    }

    /// Whether the latest picture belongs to the set people can open again.
    pub fn latest_is_in_set(&self) -> bool {
        self.latest_step().is_some()
    }

    /// Which picture of the set the latest one is.
    pub fn latest_step(&self) -> Option<PictureId> {
        let id = self.latest.as_ref().and_then(|l| l.id)?;
        self.collect.set().get(id).map(|item| item.id)
    }

    /// How dense the screen was that the latest picture came from.
    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// Frees the raw pixels of all pictures. Where that fails they simply stay as they are.
    pub fn rest(&self) {
        let latest = self.latest.iter().map(|l| &l.shelf);
        let offered = match &self.offer {
            Some(Offer::Other(shelf)) => Some(shelf),
            _ => None,
        };
        for shelf in latest.chain(self.thumbs.values()).chain(offered) {
            let _ = shelf.pack();
        }
    }

    /// Puts the latest picture on the clipboard, with its set if it belongs to one.
    pub fn copy_latest(&mut self) {
        if self.latest_is_in_set() {
            self.copy_set();
        } else if let Some(latest) = &self.latest {
            let shelf = latest.shelf.clone();
            let done = self.tools.clipboard.offer(shelf);
            self.offer = done.is_ok().then_some(Offer::Latest);
        }
    }

    /// Takes the latest picture out of the set for good and copies it alone. The set stays.
    pub fn leave_out_latest(&mut self) {
        let id = self.latest.as_mut().and_then(|l| l.id.take());
        if let Some(removed) = id.and_then(|id| self.collect.remove(id).ok()) {
            self.discard(removed);
        }
        self.copy_latest();
    }

    /// Copies one picture alone, such as one on a pin.
    pub fn copy_other(&mut self, shelf: &Rc<Shelf>) -> Result<(), PortError> {
        let done = self.tools.clipboard.offer(shelf.clone());
        let offer = if self.is_latest(shelf) {
            Offer::Latest
        } else {
            Offer::Other(shelf.clone())
        };
        self.offer = done.is_ok().then_some(offer);
        done
    }

    pub fn is_latest(&self, shelf: &Rc<Shelf>) -> bool {
        self.latest()
            .is_some_and(|latest| Rc::ptr_eq(latest, shelf))
    }

    pub fn copied(&self) -> Copied {
        match &self.offer {
            Some(Offer::Latest) if self.tools.clipboard.is_ours() => Copied::Picture,
            Some(Offer::Set(_)) if self.latest_is_in_set() && self.is_set_copied() => {
                Copied::Set(self.collect.set().len())
            }
            _ => Copied::No,
        }
    }

    // Editing

    /// A picture of the set as it is now, to edit it.
    pub fn picture_of(&self, id: PictureId) -> Result<Picture, CollectError> {
        self.collect.picture(id)
    }

    /// Copies what people made of `old` in the editor. If `old` is still the latest picture the new
    /// one takes its place. Answers where the new one is kept.
    pub fn copy_edited(
        &mut self,
        old: &Rc<Shelf>,
        picture: Picture,
    ) -> Result<Rc<Shelf>, PortError> {
        let was_latest = self.is_latest(old);
        let shelf = self.copy_chosen(picture)?;
        if was_latest && let Some(latest) = &mut self.latest {
            latest.shelf = shelf.clone();
            self.offer = Some(Offer::Latest);
        }
        Ok(shelf)
    }

    /// Copies a picture from the editor alone, whatever set or pin it belongs to.
    pub fn copy_chosen(&mut self, picture: Picture) -> Result<Rc<Shelf>, PortError> {
        let shelf = self.shelve(picture);
        let done = self.tools.clipboard.offer(Rc::new(Chosen(shelf.clone())));
        self.offer = done.is_ok().then(|| Offer::Other(shelf.clone()));
        done.map(|()| shelf)
    }

    /// Puts an edited picture in the place of the one in the set.
    pub fn replace(&mut self, id: PictureId, picture: Picture) -> Result<(), CollectError> {
        self.collect.replace(id, &picture)?;
        self.keep_thumb(id, &picture);
        let shelf = self.shelve(picture);
        if let Some(latest) = self.latest.as_mut().filter(|l| l.id == Some(id)) {
            latest.shelf = shelf;
        }
        self.follow();
        Ok(())
    }

    // The set

    /// The latest picture becomes the first of a new set, unless a set is open already.
    pub fn start_set(&mut self) -> Result<(), CollectError> {
        if self.is_open {
            return Ok(());
        }
        let shelf = self.latest().ok_or(SetError::NotFound)?.clone();
        // Files that cannot be deleted now are swept up at the next start.
        let _ = self.collect.start_new();
        self.removed.clear();
        self.thumbs.clear();
        let id = self.join(&shelf)?;
        if let Some(latest) = &mut self.latest {
            latest.id = Some(id);
        }
        self.is_open = true;
        self.copy_set();
        Ok(())
    }

    /// New captures stand alone again. What was copied stays ready to paste.
    pub fn end_set(&mut self) {
        self.settle();
        self.is_open = false;
    }

    /// Goes on with the set that was ended last, as long as the latest picture belongs to it.
    pub fn reopen_set(&mut self) -> bool {
        self.is_open = self.is_open || self.latest_is_in_set();
        self.is_open
    }

    /// The set new captures join, if there is one.
    pub fn open_set(&self) -> Option<&PictureSet> {
        self.is_open.then(|| self.collect.set())
    }

    /// Whether pasting gives all of the set as it is now.
    pub fn is_set_copied(&self) -> bool {
        matches!(self.offer, Some(Offer::Set(_))) && self.tools.clipboard.is_ours()
    }

    pub fn copy_set(&mut self) {
        self.offer_set(|clipboard, offer| clipboard.offer(offer));
    }

    fn offer_set(&mut self, put: fn(&dyn ClipboardWriter, Rc<SetOffer>) -> Result<(), PortError>) {
        let offer = SetOffer::new(
            self.collect.set().clone(),
            self.tools.store.clone(),
            self.tools.codec.clone(),
            self.tools.badge.clone(),
            self.dpi,
            self.tools.heading,
        );
        let done = put(&*self.tools.clipboard, offer.clone());
        self.offer = done.is_ok().then_some(Offer::Set(offer));
        self.left_out = 0;
    }

    /// Takes a picture out of the set. For `UNDO_STAYS` after `now` it can come back, whatever
    /// else happens. Answers which step it was.
    pub fn remove(&mut self, id: PictureId, now: Instant) -> Option<usize> {
        let removed = self.collect.remove(id).ok()?;
        let step = removed.index() + 1;
        // A set that is filled and emptied again and again may not pile up files.
        if self.removed.len() >= MAX_PICTURES
            && let Some(oldest) = self.removed.pop_front()
        {
            self.discard(oldest.picture);
        }
        self.removed.push_back(Waiting {
            picture: removed,
            since: now,
        });
        self.follow();
        Some(step)
    }

    /// Returns the picture that was taken out last to its place. Says why when it cannot.
    pub fn put_back(&mut self) -> Result<PictureId, SetError> {
        let waiting = self.removed.pop_back().ok_or(SetError::NotFound)?;
        let id = waiting.picture.id();
        match self.collect.put_back(&waiting.picture) {
            Ok(()) => {
                self.follow();
                Ok(id)
            }
            Err(e) => {
                // It cannot come back any more, so its file goes too.
                self.discard(waiting.picture);
                Err(match e {
                    CollectError::Set(e) => e,
                    CollectError::Port(_) => SetError::NotFound,
                })
            }
        }
    }

    /// The step that the picture which `put_back` returns next goes to.
    pub fn removed_step(&self) -> Option<usize> {
        let latest = self.removed.back()?;
        // The set may have shrunk since, and then it goes to the end.
        Some(latest.picture.index().min(self.collect.set().len()) + 1)
    }

    /// Takes the pictures whose time is over off the disk.
    pub fn expire(&mut self, now: Instant) {
        while self.time_left(now).is_some_and(|left| left.is_zero())
            && let Some(gone) = self.removed.pop_front()
        {
            self.discard(gone.picture);
        }
    }

    /// How long the picture that has waited longest can still come back, if one waits.
    pub fn time_left(&self, now: Instant) -> Option<Duration> {
        let oldest = self.removed.front()?;
        let waited = now.saturating_duration_since(oldest.since);
        Some(UNDO_STAYS.saturating_sub(waited))
    }

    /// None of the pictures that were taken out will come back.
    pub fn settle(&mut self) {
        for gone in std::mem::take(&mut self.removed) {
            self.discard(gone.picture);
        }
    }

    /// Puts a picture at another place, counted from zero. Answers whether that changed anything.
    pub fn move_to(&mut self, id: PictureId, index: usize) -> bool {
        let moved = matches!(self.collect.set_mut().move_to(id, index), Ok(true));
        if moved {
            self.follow();
        }
        moved
    }

    pub fn set_steps(&mut self, on: bool) {
        self.collect.set_mut().set_steps(on);
        self.follow();
    }

    pub fn set_joined(&mut self, on: bool) {
        self.collect.set_mut().set_joined(on);
        self.follow();
    }

    /// After a change to the set: what was ready to paste is copied again as it is now.
    fn follow(&mut self) {
        if !self.is_set_copied() {
            return;
        }
        if self.collect.set().is_empty() {
            let _ = self.tools.clipboard.withdraw();
            self.offer = None;
        } else {
            // Another program may copy something right now, and that must stay.
            self.offer_set(|clipboard, offer| clipboard.replace(offer));
        }
    }

    /// The steps that could not be pasted, if there are more of them than at the last call.
    pub fn newly_left_out(&mut self) -> Vec<usize> {
        let now = match &self.offer {
            Some(Offer::Set(offer)) => offer.left_out(),
            _ => Vec::new(),
        };
        let more = now.len() > self.left_out;
        self.left_out = now.len();
        if more { now } else { Vec::new() }
    }

    /// The size of a picture of the set.
    pub fn size_of(&self, id: PictureId) -> Option<PxSize> {
        self.collect.set().get(id).map(|item| item.size)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::{
        ports::{Format, Offered},
        testing::{Memory, Plain, Stamps},
    };

    /// A clipboard that other programs can take.
    #[derive(Default)]
    struct Board {
        offer: RefCell<Option<Rc<dyn Offered>>>,
        offers: Cell<usize>,
        refuses: Cell<bool>,
        /// Another program copies something just before the next offer that follows a change.
        is_raced: Cell<bool>,
    }

    impl ClipboardWriter for Board {
        fn offer(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
            if self.refuses.get() || what.formats().is_empty() {
                return Err(PortError::NotOffered);
            }
            self.offers.set(self.offers.get() + 1);
            self.offer.replace(Some(what));
            Ok(())
        }

        fn replace(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
            if self.is_raced.get() {
                self.offer.replace(None);
                return Err(PortError::ClipboardTaken);
            }
            self.offer(what)
        }

        fn is_ours(&self) -> bool {
            self.offer.borrow().is_some()
        }

        fn withdraw(&self) -> Result<(), PortError> {
            self.offer.replace(None);
            Ok(())
        }
    }

    impl Board {
        fn pasted(&self, format: Format) -> Vec<u32> {
            let offer = self.offer.borrow().clone().unwrap();
            let picture = offer.render(format).unwrap().into_picture().unwrap();
            picture.argb().to_vec()
        }

        fn may_be_remembered(&self) -> bool {
            let offer = self.offer.borrow().clone().unwrap();
            offer.may_be_remembered()
        }

        fn is_whole_set(&self) -> bool {
            let offer = self.offer.borrow().clone().unwrap();
            offer.formats().contains(&Format::Rich)
        }
    }

    struct Rig {
        pictures: Pictures,
        board: Rc<Board>,
        memory: Rc<Memory>,
    }

    fn rig() -> Rig {
        let (board, memory) = (Rc::new(Board::default()), Rc::new(Memory::default()));
        let pictures = Pictures::new(Tools {
            codec: Rc::new(Plain::default()),
            store: memory.clone(),
            clipboard: board.clone(),
            badge: Rc::new(Stamps::default()),
            heading: |n| format!("{n}"),
        });
        Rig {
            pictures,
            board,
            memory,
        }
    }

    fn one(colour: u32) -> Picture {
        Picture::new(PxSize::new(1, 1), vec![colour]).unwrap()
    }

    impl Rig {
        fn take(&mut self, colour: u32) -> Taken {
            self.pictures.take(one(0xff00_0000 | colour), 96)
        }

        /// An open set of so many pictures.
        fn with_set(mut self, count: u32) -> Self {
            self.take(1);
            self.pictures.start_set().unwrap();
            for n in 2..=count {
                assert_eq!(self.take(n), Taken::Step(n as usize));
            }
            self
        }

        fn ids(&self) -> Vec<PictureId> {
            let set = self.pictures.open_set().unwrap();
            set.items().iter().map(|i| i.id).collect()
        }
    }

    #[test]
    fn a_capture_is_ready_to_paste_at_once_and_stands_alone() {
        let mut r = rig();
        assert_eq!(r.pictures.copied(), Copied::No);
        assert_eq!(r.take(7), Taken::Alone);
        assert_eq!(r.pictures.copied(), Copied::Picture);
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0007]);
        assert!(r.pictures.open_set().is_none());
        assert_eq!(r.memory.count(), 0);
    }

    #[test]
    fn capturing_more_makes_a_set_that_starts_with_the_latest_picture() {
        let mut r = rig().with_set(1);
        assert_eq!(r.pictures.copied(), Copied::Set(1));
        assert_eq!(r.take(2), Taken::Step(2));
        assert_eq!(r.pictures.copied(), Copied::Set(2));
        assert!(r.board.is_whole_set());
        // Asking for more while a set is open changes nothing.
        r.pictures.start_set().unwrap();
        assert_eq!(r.ids().len(), 2);
    }

    #[test]
    fn every_picture_of_the_set_has_a_small_one_until_it_is_gone_for_good() {
        let mut r = rig().with_set(3);
        let ids = r.ids();
        let has = |r: &Rig| -> Vec<bool> {
            ids.iter()
                .map(|id| r.pictures.thumb(*id).is_some())
                .collect()
        };
        assert_eq!(has(&r), [true; 3]);
        r.pictures.remove(ids[1], Instant::now());
        assert_eq!(has(&r), [true; 3]);
        r.pictures.settle();
        assert_eq!(has(&r), [true, false, true]);
        r.pictures.leave_out_latest();
        assert_eq!(has(&r), [true, false, false]);
        r.pictures.rest();
        assert!(r.pictures.thumb(ids[0]).unwrap().is_packed());
        // The next set starts with the latest picture and nothing of the old one.
        r.pictures.end_set();
        r.pictures.start_set().unwrap();
        assert_eq!(has(&r), [false; 3]);
        assert!(r.pictures.thumb(r.ids()[0]).is_some());
    }

    #[test]
    fn a_picture_left_out_is_copied_alone_and_the_set_stays() {
        let mut r = rig().with_set(3);
        r.pictures.leave_out_latest();
        assert_eq!(r.pictures.copied(), Copied::Picture);
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0003]);
        assert_eq!(r.ids().len(), 2);
        assert_eq!(r.memory.count(), 2);
        assert!(!r.pictures.is_set_copied());
        assert_eq!(r.take(4), Taken::Step(3));
        assert!(r.pictures.is_set_copied());
    }

    #[test]
    fn an_edited_picture_takes_the_place_of_the_latest_and_win_v_may_keep_it() {
        let mut r = rig();
        r.take(7);
        assert!(!r.board.may_be_remembered());
        let old = r.pictures.latest().unwrap().clone();
        let new = r.pictures.copy_edited(&old, one(0xff00_0070)).unwrap();
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0070]);
        assert!(r.board.may_be_remembered());
        assert_eq!(r.pictures.copied(), Copied::Picture);
        assert!(r.pictures.is_latest(&new) && !r.pictures.is_latest(&old));
        // It can be edited and copied again and again.
        r.pictures.copy_edited(&new, one(0xff00_0700)).unwrap();
        let latest = r.pictures.latest().unwrap().picture().unwrap();
        assert_eq!(latest.argb(), [0xff00_0700]);
    }

    #[test]
    fn a_newer_capture_stays_the_latest_when_an_older_one_is_copied_from_the_editor() {
        let mut r = rig();
        r.take(1);
        let old = r.pictures.latest().unwrap().clone();
        r.take(2);
        let new = r.pictures.copy_edited(&old, one(0xff00_0010)).unwrap();
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0010]);
        assert_eq!(r.pictures.copied(), Copied::No);
        let latest = r.pictures.latest().unwrap().picture().unwrap();
        assert_eq!(latest.argb(), [0xff00_0002]);
        // What is on the clipboard rests as a PNG like everything else.
        r.pictures.rest();
        assert!(new.is_packed());
    }

    #[test]
    fn a_copy_from_the_editor_that_fails_changes_nothing_else() {
        let mut r = rig();
        r.take(7);
        let old = r.pictures.latest().unwrap().clone();
        r.board.refuses.set(true);
        assert!(r.pictures.copy_edited(&old, one(0xff00_0070)).is_err());
        assert!(r.pictures.is_latest(&old));
        assert_eq!(r.pictures.copied(), Copied::No);
    }

    #[test]
    fn an_edited_picture_stays_in_its_place_in_the_set_and_is_copied_with_it() {
        let mut r = rig().with_set(3);
        let ids = r.ids();
        let picture = r.pictures.picture_of(ids[1]).unwrap();
        assert_eq!(picture.argb(), [0xff00_0002]);
        let offers = r.board.offers.get();
        r.pictures.replace(ids[1], one(0xff00_0020)).unwrap();
        assert_eq!(r.ids(), ids);
        assert_eq!(r.board.offers.get(), offers + 1);
        assert_eq!(r.pictures.copied(), Copied::Set(3));
        let small = r.pictures.thumb(ids[1]).unwrap().picture().unwrap();
        assert_eq!(small.argb(), [0xff00_0020]);
        let kept = r.pictures.picture_of(ids[1]).unwrap();
        assert_eq!(kept.argb(), [0xff00_0020]);
        // The latest picture is one of the set. It may not show what was covered there.
        r.pictures.replace(ids[2], one(0xff00_0030)).unwrap();
        let latest = r.pictures.latest().unwrap().picture().unwrap();
        assert_eq!(latest.argb(), [0xff00_0030]);
    }

    #[test]
    fn a_picture_that_left_the_set_cannot_be_edited_there() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        r.pictures.remove(ids[0], Instant::now());
        let gone = CollectError::Set(SetError::NotFound);
        assert_eq!(r.pictures.picture_of(ids[0]).unwrap_err(), gone);
        assert_eq!(r.pictures.replace(ids[0], one(9)).unwrap_err(), gone);
        assert_eq!(r.pictures.copied(), Copied::Set(1));
    }

    #[test]
    fn what_another_program_copied_is_never_taken_away_silently() {
        let mut r = rig().with_set(3);
        r.board.offer.replace(None);
        let before = r.board.offers.get();
        let ids = r.ids();
        assert!(r.pictures.move_to(ids[2], 0));
        r.pictures.set_steps(false);
        r.pictures.remove(ids[0], Instant::now());
        r.pictures.put_back().unwrap();
        assert_eq!(r.board.offers.get(), before);
        assert_eq!(r.pictures.copied(), Copied::No);
        r.pictures.copy_set();
        assert_eq!(r.pictures.copied(), Copied::Set(3));
    }

    #[test]
    fn losing_the_clipboard_during_a_change_is_noticed_and_a_new_capture_takes_it_back() {
        let mut r = rig().with_set(2);
        r.board.is_raced.set(true);
        r.pictures.set_joined(true);
        assert!(!r.pictures.is_set_copied());
        assert_eq!(r.pictures.copied(), Copied::No);
        assert_eq!(r.take(3), Taken::Step(3));
        assert_eq!(r.pictures.copied(), Copied::Set(3));
    }

    #[test]
    fn every_change_to_a_copied_set_is_copied_too() {
        let mut r = rig().with_set(3);
        let ids = r.ids();
        let before = r.board.offers.get();
        assert!(r.pictures.move_to(ids[0], 2));
        assert!(!r.pictures.move_to(ids[0], 2));
        r.pictures.set_joined(true);
        assert!(!r.board.is_whole_set());
        assert_eq!(r.board.offers.get(), before + 2);
    }

    #[test]
    fn the_latest_picture_taken_out_comes_back_first_to_its_old_place() {
        let mut r = rig().with_set(4);
        let (ids, now) = (r.ids(), Instant::now());
        assert_eq!(r.pictures.removed_step(), None);
        assert_eq!(r.pictures.remove(ids[1], now), Some(2));
        assert_eq!(r.pictures.remove(ids[2], now), Some(2));
        assert_eq!(r.memory.count(), 4);
        // The line under the pictures names the one that would come back.
        assert_eq!(r.pictures.removed_step(), Some(2));
        assert_eq!(r.pictures.put_back(), Ok(ids[2]));
        assert_eq!(r.pictures.removed_step(), Some(2));
        assert_eq!(r.pictures.put_back(), Ok(ids[1]));
        assert_eq!(r.pictures.removed_step(), None);
        assert_eq!(r.pictures.put_back(), Err(SetError::NotFound));
        assert_eq!(r.ids(), ids);
    }

    #[test]
    fn each_picture_taken_out_waits_its_own_time_whatever_else_happens() {
        let mut r = rig().with_set(3);
        let (ids, start) = (r.ids(), Instant::now());
        let later = |seconds: u64| start + Duration::from_secs(seconds);
        assert_eq!(r.pictures.time_left(start), None);
        r.pictures.remove(ids[0], start);
        r.pictures.remove(ids[1], later(2));
        // A new capture and an ended board change nothing about it.
        assert_eq!(r.take(9), Taken::Step(2));
        assert_eq!(
            r.pictures.time_left(later(2)),
            Some(UNDO_STAYS - Duration::from_secs(2))
        );
        r.pictures.expire(later(5));
        assert_eq!(r.memory.count(), 4);
        // The first one is over after its own six seconds, not after the second one's.
        r.pictures.expire(start + UNDO_STAYS);
        assert_eq!(r.memory.count(), 3);
        assert_eq!(
            r.pictures.time_left(start + UNDO_STAYS),
            Some(Duration::from_secs(2))
        );
        assert_eq!(r.pictures.removed_step(), Some(1));
        r.pictures.expire(later(2) + UNDO_STAYS);
        assert_eq!(r.memory.count(), 2);
        assert_eq!(r.pictures.time_left(later(60)), None);
        assert_eq!(r.pictures.put_back(), Err(SetError::NotFound));
        assert!(r.pictures.thumb(ids[0]).is_none() && r.pictures.thumb(ids[1]).is_none());
    }

    #[test]
    fn a_picture_that_cannot_return_because_the_set_is_full_is_gone_and_says_why() {
        let mut r = rig().with_set(MAX_PICTURES as u32);
        let (ids, now) = (r.ids(), Instant::now());
        r.pictures.remove(ids[3], now);
        r.pictures.remove(ids[0], now);
        assert_eq!(r.take(98), Taken::Step(MAX_PICTURES - 1));
        assert_eq!(r.take(99), Taken::Step(MAX_PICTURES));
        assert_eq!(r.pictures.put_back(), Err(SetError::Full));
        assert!(!r.memory.has(ids[0]));
        // The earlier one has no room either, and its turn is next.
        assert_eq!(r.pictures.removed_step(), Some(4));
    }

    #[test]
    fn what_is_taken_out_is_deleted_when_the_set_ends_or_a_new_one_starts() {
        let mut r = rig().with_set(3);
        let (ids, now) = (r.ids(), Instant::now());
        r.pictures.remove(ids[0], now);
        r.pictures.remove(ids[1], now);
        r.pictures.end_set();
        assert_eq!(r.memory.count(), 1);
        assert_eq!(r.pictures.time_left(now), None);
        assert_eq!(r.pictures.put_back(), Err(SetError::NotFound));

        let mut r = rig().with_set(3);
        let ids = r.ids();
        r.pictures.remove(ids[2], now);
        r.pictures.end_set();
        r.take(5);
        r.pictures.start_set().unwrap();
        assert_eq!(r.pictures.removed_step(), None);
        assert_eq!(r.memory.count(), 1);
    }

    #[test]
    fn only_so_many_pictures_wait_that_files_cannot_pile_up() {
        let mut r = rig().with_set(MAX_PICTURES as u32);
        let now = Instant::now();
        for _ in 0..MAX_PICTURES {
            let first = r.ids()[0];
            r.pictures.remove(first, now);
        }
        assert_eq!(r.memory.count(), MAX_PICTURES);
        for n in 0..3 {
            assert_eq!(r.take(n), Taken::Step(1));
            let first = r.ids()[0];
            r.pictures.remove(first, now);
        }
        assert_eq!(r.memory.count(), MAX_PICTURES);
    }

    #[test]
    fn an_emptied_set_leaves_nothing_to_paste() {
        let mut r = rig().with_set(1);
        let id = r.ids()[0];
        r.pictures.remove(id, Instant::now());
        assert!(!r.board.is_ours());
        assert_eq!(r.pictures.copied(), Copied::No);
        r.pictures.put_back().unwrap();
        // Something else may have been copied meanwhile, so people are asked.
        assert_eq!(r.pictures.copied(), Copied::No);
        assert_eq!(r.ids(), [id]);
    }

    #[test]
    fn an_ended_set_can_still_be_pasted_and_opened_again() {
        let mut r = rig().with_set(2);
        r.pictures.end_set();
        assert!(r.pictures.open_set().is_none());
        assert!(r.board.is_whole_set());
        assert!(r.pictures.reopen_set());
        assert_eq!(r.ids().len(), 2);
        r.pictures.end_set();
        // The next capture stands alone, and there is no way back.
        assert_eq!(r.take(9), Taken::Alone);
        assert!(!r.pictures.reopen_set());
        r.pictures.start_set().unwrap();
        assert_eq!(r.memory.count(), 1);
    }

    #[test]
    fn a_full_set_and_a_full_disk_leave_the_new_picture_alone_but_copied() {
        let mut r = rig().with_set(MAX_PICTURES as u32);
        assert_eq!(r.take(99), Taken::SetFull);
        assert_eq!(r.pictures.copied(), Copied::Picture);
        assert_eq!(r.ids().len(), MAX_PICTURES);

        let mut r = rig().with_set(2);
        *r.memory.fail_keep.borrow_mut() = true;
        assert_eq!(r.take(3), Taken::NotKept);
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0003]);
    }

    #[test]
    fn steps_that_cannot_be_pasted_are_told_once() {
        let mut r = rig().with_set(3);
        r.memory.fail_read.borrow_mut().push(r.ids()[1].get());
        assert!(r.pictures.newly_left_out().is_empty());
        let offer = r.board.offer.borrow().clone().unwrap();
        offer.render(Format::Rich).unwrap();
        assert_eq!(r.pictures.newly_left_out(), [2]);
        offer.render(Format::Html).unwrap();
        assert!(r.pictures.newly_left_out().is_empty());
    }

    #[test]
    fn a_busy_clipboard_is_told_and_can_be_tried_again() {
        let mut r = rig();
        r.board.refuses.set(true);
        assert_eq!(r.take(1), Taken::Alone);
        assert_eq!(r.pictures.copied(), Copied::No);
        r.board.refuses.set(false);
        r.pictures.copy_latest();
        assert_eq!(r.pictures.copied(), Copied::Picture);
    }

    #[test]
    fn copying_a_pin_is_not_mistaken_for_the_latest_picture() {
        let mut r = rig().with_set(2);
        let pin = Shelf::new(Rc::new(Plain::default()), one(5));
        r.pictures.copy_other(&pin).unwrap();
        assert_eq!(r.pictures.copied(), Copied::No);
        assert!(!r.pictures.is_set_copied());
    }
}

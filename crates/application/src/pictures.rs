//! What has been captured and where it is now: the latest picture, the set it may belong to, and
//! which of them people get when they paste.
//!
//! The clipboard follows the set. The one exception: once another program has put something there,
//! it stays until people ask for the pictures again or capture a new one.

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use domain::{
    geometry::{PxRect, PxSize},
    motion::UNDO_STAYS,
    picture::Picture,
    picture_set::{MAX_PICTURES, PictureId, PictureSet, RemovedPicture, SetError},
    scaling,
    web::{Device, Look},
};

use crate::{
    collect::{Collect, CollectError},
    ports::{Badge, ClipboardWriter, CopyCount, Offered, PictureCodec, PortError, SetStore},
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
    /// The words before each picture of a set, made from its step number and from the device on which it
    /// shows a web page. One of them is always there.
    pub heading: fn(Option<usize>, Option<Device>) -> String,
}

/// The picture of a whole web page, as it came from the browser.
pub struct Page {
    pub png: Arc<[u8]>,
    pub size: PxSize,
    pub look: Look,
}

impl fmt::Debug for Page {
    /// Never prints what is on the page.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page")
            .field("size", &self.size)
            .field("look", &self.look)
            .finish_non_exhaustive()
    }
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
    /// If it shows a web page.
    look: Option<Look>,
}

/// A picture that was taken out of the set and may still come back.
struct Waiting {
    picture: RemovedPicture,
    /// Since when it waits. After `UNDO_STAYS` it is gone for good.
    since: Instant,
}

/// What was put on the clipboard last.
#[derive(Clone)]
enum Offer {
    /// One picture alone. `chosen` says that people copied it from the editor.
    One {
        shelf: Rc<Shelf>,
        chosen: bool,
    },
    Set(Rc<SetOffer>),
}

impl Offer {
    fn what(&self) -> Rc<dyn Offered> {
        match self {
            Self::One {
                shelf,
                chosen: true,
            } => Rc::new(Chosen(shelf.clone())),
            Self::One { shelf, .. } => shelf.clone(),
            Self::Set(offer) => offer.clone(),
        }
    }
}

/// What people would paste while our offer is not on the clipboard yet.
#[derive(Clone, Copy)]
enum Behind {
    /// The offer as it was before a change.
    Older,
    /// What was there when people copied, at this count.
    Other(CopyCount),
}

/// What the small picture of a web page shows: the top, as people see it first, and of a high screen not even
/// all of that. All of a long page would be a thin line.
fn top_of(page: PxSize, device: Device) -> PxSize {
    let screen = device.size();
    let share = (screen.h as f32 / screen.w as f32).min(1.5);
    let rows = ((page.w as f32 * share) as i32).max(1);
    PxSize::new(page.w, page.h.min(rows))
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
    /// The clipboard does not have it yet, because another program was in the way.
    behind: Option<Behind>,
    /// The offer is kept off the clipboard since this count, because nobody may paste it as it is.
    held: Option<CopyCount>,
    /// With this picture in it the set does not get onto the clipboard, whatever people copy.
    unfit: Option<PictureId>,
    /// What the app has put there last that is no picture.
    other: Option<CopyCount>,
    /// How many steps of it are known to be unreadable.
    left_out: usize,
    /// How dense the screen was that people captured last.
    dpi: u32,
    copies: Copies,
}

/// How many times people have made something ready to paste. Whoever remembers it can tell later whether
/// they have done so again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Copies(u64);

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
            behind: None,
            held: None,
            unfit: None,
            other: None,
            left_out: 0,
            dpi: 96,
            copies: Copies::default(),
        }
    }

    pub fn copies(&self) -> Copies {
        self.copies
    }

    fn count_copy(&mut self) {
        self.copies.0 += 1;
    }

    /// Something of the app that is no picture is on the clipboard since `put`, such as a video or words.
    pub fn count_other(&mut self, put: CopyCount) {
        self.count_copy();
        self.other = Some(put);
    }

    /// Whether people would still paste something that they made ready after `since`.
    pub fn has_newer(&self, since: Copies) -> bool {
        let is_picture = self.offer.is_some() && self.would_paste();
        let is_there = is_picture || self.other == Some(self.tools.clipboard.count());
        self.copies > since && is_there
    }

    // The latest picture

    /// Takes a new capture in and makes it ready to paste, with its set if one is open.
    pub fn take(&mut self, picture: Picture, dpi: u32) -> Taken {
        self.dpi = dpi;
        let taken = self.take_in(self.shelve(picture), None);
        self.copy_latest();
        taken
    }

    /// The same for a web page. `quietly` means that it does not take the place of what people would paste
    /// now. A set that they would paste still grows with it.
    pub fn take_page(&mut self, page: Page, quietly: bool) -> Taken {
        let is_ready = self.is_set_ready();
        let taken = self.take_in(self.shelve_page(&page), Some(page.look));
        if is_ready && matches!(taken, Taken::Step(_)) {
            // While it is held back it stays so.
            self.follow();
        } else if !quietly {
            self.copy_latest();
        }
        taken
    }

    /// Takes in several web pages at once, and answers how many of them. They join the open set as long as that
    /// has room, or become a new one. One that cannot be kept leaves the others alone. `quietly` means the same
    /// as for one page, so a set that was ended goes on if people would paste it now.
    pub fn take_pages(&mut self, pages: Vec<Page>, quietly: bool) -> usize {
        if pages.is_empty() {
            return 0;
        }
        let was_open = self.is_open;
        let is_ready = self.is_set_ready();
        self.is_open |= quietly && is_ready;
        let grows = self.is_open && is_ready;
        if !self.is_open {
            self.empty_set();
        }
        let mut kept = 0;
        // Each one is gone again before the next is unpacked.
        for page in pages {
            let shelf = self.shelve_page(&page);
            let Ok(id) = self.join(&shelf, Some(page.look)) else {
                continue;
            };
            kept += 1;
            self.is_open = true;
            self.latest = Some(Latest {
                shelf,
                id: Some(id),
                look: Some(page.look),
            });
        }
        if kept == 0 {
            self.is_open = was_open;
        }
        if kept > 0 && !grows && !quietly {
            self.copy_set();
        } else {
            // It is larger now, or what was offered has gone with the old one.
            self.follow();
        }
        kept
    }

    /// Whether the set can take no more pictures, open or not.
    pub fn is_full(&self) -> bool {
        self.collect.set().is_full()
    }

    /// How many more pictures the set can hold that they would join.
    pub fn room(&self) -> usize {
        self.open_set().map_or(MAX_PICTURES, PictureSet::room)
    }

    fn take_in(&mut self, shelf: Rc<Shelf>, look: Option<Look>) -> Taken {
        let (id, taken) = if self.is_open {
            match self.join(&shelf, look) {
                Ok(id) => (Some(id), Taken::Step(self.collect.set().len())),
                Err(CollectError::Set(SetError::Full)) => (None, Taken::SetFull),
                Err(_) => (None, Taken::NotKept),
            }
        } else {
            (None, Taken::Alone)
        };
        self.latest = Some(Latest { shelf, id, look });
        taken
    }

    fn join(&mut self, shelf: &Shelf, look: Option<Look>) -> Result<PictureId, CollectError> {
        if self.collect.set().is_full() {
            return Err(SetError::Full.into());
        }
        let picture = shelf.picture()?;
        // Packed once for the set and for the shelf.
        shelf.pack()?;
        let id = self.collect.add_png(shelf.size(), &shelf.png()?, look)?;
        self.keep_thumb(id, &picture, look);
        Ok(id)
    }

    fn keep_thumb(&mut self, id: PictureId, picture: &Picture, look: Option<Look>) {
        let seen = look.map_or(picture.size(), |look| top_of(picture.size(), look.device));
        let (part, size) = (PxRect::new(0, 0, seen.w, seen.h), scaling::fit(seen, THUMB));
        match scaling::scaled_rows(picture, part, size, 0..size.h) {
            Ok(small) => self.thumbs.insert(id, self.shelve(small)),
            // None is better than one that shows what is no longer there.
            Err(_) => self.thumbs.remove(&id),
        };
    }

    /// A picture from elsewhere, kept the way all pictures are kept.
    pub fn shelve(&self, picture: Picture) -> Rc<Shelf> {
        Shelf::new(self.tools.codec.clone(), picture)
    }

    fn shelve_page(&self, page: &Page) -> Rc<Shelf> {
        Shelf::packed(self.tools.codec.clone(), page.size, page.png.clone())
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

    /// How dense the latest picture is.
    pub fn dpi(&self) -> u32 {
        let look = self.latest.as_ref().and_then(|l| l.look);
        look.map_or(self.dpi, |look| look.dpi)
    }

    /// Frees the raw pixels of all pictures. Where that fails they simply stay as they are.
    pub fn rest(&self) {
        let latest = self.latest.iter().map(|l| &l.shelf);
        let offered = match &self.offer {
            Some(Offer::One { shelf, .. }) => Some(shelf),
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
            // `copied` says when it did not work.
            let _ = self.offer_alone(&shelf, false);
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
        self.offer_alone(shelf, false)
    }

    fn offer_alone(&mut self, shelf: &Rc<Shelf>, chosen: bool) -> Result<(), PortError> {
        let shelf = shelf.clone();
        self.offer(Offer::One { shelf, chosen })
    }

    fn offer(&mut self, offer: Offer) -> Result<(), PortError> {
        self.held = None;
        self.count_copy();
        let waits = self.holds_set() && matches!(offer, Offer::Set(_));
        let then = self.tools.clipboard.count();
        let done = if waits {
            Ok(())
        } else {
            self.tools.clipboard.offer(offer.what())
        };
        self.offer = Some(offer);
        self.behind = (waits || done.is_err()).then_some(Behind::Other(then));
        if waits {
            self.hold_back();
        }
        done
    }

    pub fn is_latest(&self, shelf: &Rc<Shelf>) -> bool {
        self.latest()
            .is_some_and(|latest| Rc::ptr_eq(latest, shelf))
    }

    /// Whether `shelf` is the latest picture, and which one of the set it is then.
    pub fn step_of(&self, shelf: &Rc<Shelf>) -> Option<PictureId> {
        self.latest_step().filter(|_| self.is_latest(shelf))
    }

    /// Whether a picture is in the set now.
    pub fn has(&self, id: PictureId) -> bool {
        self.collect.set().get(id).is_some()
    }

    pub fn copied(&self) -> Copied {
        let is_ready = !self.is_behind() && self.tools.clipboard.is_ours();
        match &self.offer {
            Some(Offer::One { shelf, .. }) if is_ready && self.is_latest(shelf) => Copied::Picture,
            Some(Offer::Set(_)) if self.latest_is_in_set() && self.is_set_copied() => {
                Copied::Set(self.collect.set().len())
            }
            _ => Copied::No,
        }
    }

    /// Whether people would paste this very picture alone.
    pub fn offers_alone(&self, shelf: &Rc<Shelf>) -> bool {
        let is_it =
            matches!(&self.offer, Some(Offer::One { shelf: one, .. }) if Rc::ptr_eq(one, shelf));
        is_it && self.would_paste()
    }

    /// Whether people would paste the set, with this picture in it.
    pub fn offers_in_set(&self, id: PictureId) -> bool {
        self.offers_set() && self.has(id) && self.would_paste()
    }

    /// Whether people would paste the set, with something in it.
    fn is_set_ready(&self) -> bool {
        self.offers_set() && !self.collect.set().is_empty() && self.would_paste()
    }

    fn offers_set(&self) -> bool {
        matches!(self.offer, Some(Offer::Set(_)))
    }

    /// Takes what we offered off the clipboard, because it must not be pasted any more.
    pub fn take_back(&mut self) {
        // It fails if it is not ours any more, or while another program reads it.
        let _ = self.tools.clipboard.withdraw();
        self.offer = None;
        self.behind = None;
        self.held = None;
    }

    /// Takes what we offered off the clipboard until `let_go`, by which time it may have changed.
    /// While another program reads it that does not work: the answer is `false`, and this has to be
    /// called again.
    pub fn hold_back(&mut self) -> bool {
        if self.held.is_some() || self.offer.is_none() || !self.would_paste() {
            return true;
        }
        let clipboard = &self.tools.clipboard;
        let is_ours = clipboard.is_ours();
        let then = match self.behind {
            // It never got there.
            Some(Behind::Other(then)) if !is_ours => then,
            // Somebody else has copied since.
            _ if !is_ours => {
                (self.offer, self.behind) = (None, None);
                return true;
            }
            _ if clipboard.withdraw().is_err() => return false,
            _ => clipboard.count(),
        };
        self.behind = None;
        self.held = Some(then);
        true
    }

    /// This picture may still show what people want to cover. Until `let_go` no set with it gets onto the
    /// clipboard, whoever copies it.
    pub fn hold_set(&mut self, id: PictureId) {
        self.unfit = Some(id);
    }

    fn holds_set(&self) -> bool {
        self.unfit.is_some_and(|id| self.has(id))
    }

    /// Offers what was held back, as it is now. What another program copied since stays.
    pub fn let_go(&mut self) {
        self.unfit = None;
        if let Some(then) = self.held.take() {
            self.behind = Some(Behind::Other(then));
            self.renew();
        }
    }

    /// Whether our offer is on the clipboard, or will be once another program lets go of it or we do.
    fn would_paste(&self) -> bool {
        let clipboard = &self.tools.clipboard;
        let is_held = self.held.is_some_and(|then| then == clipboard.count());
        self.is_behind() || is_held || clipboard.is_ours()
    }

    // Editing

    /// A picture of the set as it is now, to edit it.
    pub fn shelf_of(&self, id: PictureId) -> Result<Rc<Shelf>, CollectError> {
        if let Some(latest) = self.latest().filter(|_| self.latest_step() == Some(id)) {
            return Ok(latest.clone());
        }
        let (size, png) = self.collect.png(id)?;
        Ok(Shelf::packed(self.tools.codec.clone(), size, png.into()))
    }

    /// Copies a picture from the editor alone, whatever set or pin it belongs to.
    pub fn copy_chosen(&mut self, shelf: &Rc<Shelf>) -> Result<(), PortError> {
        self.offer_alone(shelf, true)
    }

    /// People kept `new`, which they made of `old`. Wherever the app itself would still hand out
    /// `old`, it hands out the new one from now on: what somebody covered must not come back with
    /// the next paste. A picture in the set only changes with `replace`.
    pub fn outdate(&mut self, old: &Rc<Shelf>, new: &Rc<Shelf>) {
        let is_alone = !self.latest_is_in_set();
        let latest = self.latest.as_mut().map(|l| &mut l.shelf);
        if let Some(latest) = latest.filter(|l| is_alone && Rc::ptr_eq(l, old)) {
            *latest = new.clone();
        }
        if let Some(Offer::One { shelf, chosen }) = &mut self.offer
            && Rc::ptr_eq(shelf, old)
        {
            *shelf = new.clone();
            // Nobody pressed copy for this one, so the clipboard history does not get it.
            *chosen = false;
            if self.would_paste() {
                self.count_copy();
            }
            self.renew();
        }
    }

    /// Puts an edited picture in the place of the one in the set.
    pub fn replace(&mut self, id: PictureId, new: &Rc<Shelf>) -> Result<(), CollectError> {
        let picture = new.picture()?;
        // Packed once for the set and for the shelf.
        new.pack()?;
        self.collect.replace_png(id, new.size(), &new.png()?)?;
        let look = self.collect.set().get(id).and_then(|item| item.look);
        self.keep_thumb(id, &picture, look);
        if let Some(latest) = self.latest.as_mut().filter(|l| l.id == Some(id)) {
            let old = std::mem::replace(&mut latest.shelf, new.clone());
            // It may have been copied alone, such as from a pin.
            self.outdate(&old, new);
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
        let latest = self.latest.as_ref().ok_or(SetError::NotFound)?;
        let (shelf, look) = (latest.shelf.clone(), latest.look);
        // What nobody may paste alone they may not paste with the set either.
        let is_alone =
            matches!(&self.offer, Some(Offer::One { shelf: one, .. }) if Rc::ptr_eq(one, &shelf));
        let is_held = is_alone && self.held.is_some();
        self.empty_set();
        let id = match self.join(&shelf, look) {
            Ok(id) => id,
            Err(why) => {
                // What was offered may have gone with the old set.
                self.follow();
                return Err(why);
            }
        };
        if let Some(latest) = &mut self.latest {
            latest.id = Some(id);
        }
        self.is_open = true;
        if is_held {
            self.unfit = Some(id);
        }
        self.copy_set();
        Ok(())
    }

    fn empty_set(&mut self) {
        // Files that cannot be deleted now are swept up at the next start.
        let _ = self.collect.start_new();
        self.removed.clear();
        self.thumbs.clear();
    }

    /// New captures stand alone again. What was copied stays ready to paste.
    pub fn end_set(&mut self) {
        self.settle();
        self.is_open = false;
        if self.is_set_ready() {
            // They go to paste it now.
            self.count_copy();
        }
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
        self.offers_set() && !self.is_behind() && self.tools.clipboard.is_ours()
    }

    pub fn copy_set(&mut self) {
        self.left_out = 0;
        // `is_set_copied` says when it did not work.
        let _ = self.offer(Offer::Set(self.set_offer()));
    }

    fn set_offer(&self) -> Rc<SetOffer> {
        let set = self.collect.set();
        let devices: Vec<_> = set
            .items()
            .iter()
            .map(|item| item.look.map(|look| look.device))
            .collect();
        // Where every picture says what it is, nobody needs a number.
        let only_pages = set.has_only_pages();
        let heading = self.tools.heading;
        SetOffer::new(
            set.clone(),
            self.tools.store.clone(),
            self.tools.codec.clone(),
            self.tools.badge.clone(),
            self.set_dpi(),
            move |step: usize| {
                let device = devices.get(step.wrapping_sub(1)).copied().flatten();
                heading((!only_pages).then_some(step), device)
            },
        )
    }

    /// How dense the set is as a whole. One of web pages is as dense as the widest of them, which is as wide
    /// as all of them together below each other.
    fn set_dpi(&self) -> u32 {
        let set = self.collect.set();
        let widest = set.items().iter().max_by_key(|item| item.size.w);
        let look = widest.and_then(|item| item.look);
        look.filter(|_| set.has_only_pages())
            .map_or(self.dpi, |look| look.dpi)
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

    /// After a change to the set: if it was ready to paste, it is copied again as it is now.
    fn follow(&mut self) {
        if self.offers_set() {
            self.renew();
        }
    }

    /// Puts what is offered on the clipboard again as it is now. What another program copied since
    /// stays.
    fn renew(&mut self) {
        let is_empty = self.collect.set().is_empty();
        let offer = match &self.offer {
            Some(Offer::Set(_)) if is_empty => None,
            Some(Offer::Set(_)) => {
                self.left_out = 0;
                Some(Offer::Set(self.set_offer()))
            }
            Some(one) => Some(one.clone()),
            None => return,
        };
        let is_set = matches!(offer, Some(Offer::Set(_)));
        // Without the picture that it waited for, the set is fit to be pasted.
        if is_set
            && self.unfit.is_some_and(|id| !self.has(id))
            && let Some(then) = self.held.take()
        {
            self.behind = Some(Behind::Other(then));
        }
        if self.held.is_some() {
            if offer.is_none() {
                self.held = None;
            }
            self.offer = offer;
            return;
        }
        if is_set && self.holds_set() {
            self.offer = offer;
            if !self.hold_back() {
                self.behind = self.behind.or(Some(Behind::Older));
            }
            return;
        }
        let clipboard = &self.tools.clipboard;
        let behind = self.behind.take();
        let done = match (&offer, behind) {
            (Some(offer), Some(Behind::Other(then))) => clipboard.offer_late(offer.what(), then),
            (Some(offer), _) => clipboard.replace(offer.what()),
            (None, _) => clipboard.withdraw(),
        };
        match done {
            Ok(()) => self.offer = offer,
            Err(PortError::ClipboardTaken) => self.offer = None,
            // Another program holds the clipboard for a moment. What is on it is from before the
            // change, and people may have made that to take something out of the picture.
            Err(_) => self.behind = behind.or(Some(Behind::Older)),
        }
    }

    /// Tries again to renew files of earlier pastes that a program had open. Answers whether some are
    /// still left.
    pub fn mend_pastes(&self) -> bool {
        self.tools.store.mend()
    }

    /// Whether people would paste something older than what the app shows. `catch_up` tries to
    /// mend that.
    pub fn is_behind(&self) -> bool {
        self.behind.is_some()
    }

    pub fn catch_up(&mut self) {
        if self.is_behind() {
            self.renew();
        }
    }

    /// No more tries: nothing of ours counts as copied any more.
    pub fn stop_catching_up(&mut self) {
        if self.behind.take().is_some() {
            self.offer = None;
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
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::{
        ports::Format,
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
        count: Cell<u32>,
    }

    impl ClipboardWriter for Board {
        fn offer(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
            if self.refuses.get() || what.formats().is_empty() {
                return Err(PortError::NotOffered);
            }
            self.offers.set(self.offers.get() + 1);
            self.count.set(self.count.get() + 1);
            self.offer.replace(Some(what));
            Ok(())
        }

        fn offer_late(&self, what: Rc<dyn Offered>, then: CopyCount) -> Result<(), PortError> {
            if self.refuses.get() {
                return Err(PortError::NotOffered);
            }
            if self.count() != then && !self.is_ours() {
                return Err(PortError::ClipboardTaken);
            }
            self.offer(what)
        }

        fn count(&self) -> CopyCount {
            CopyCount(self.count.get())
        }

        fn replace(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
            if self.is_raced.get() || !self.is_ours() {
                self.offer.replace(None);
                return Err(PortError::ClipboardTaken);
            }
            self.offer(what)
        }

        fn is_ours(&self) -> bool {
            self.offer.borrow().is_some()
        }

        fn withdraw(&self) -> Result<(), PortError> {
            if self.refuses.get() {
                return Err(PortError::NotOffered);
            }
            self.count.set(self.count.get() + 1);
            self.offer.replace(None);
            Ok(())
        }
    }

    impl Board {
        fn someone_else_copies(&self) {
            self.count.set(self.count.get() + 1);
            self.offer.replace(None);
        }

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
            heading: |step, device| match (step, device) {
                (Some(step), None) => format!("{step}"),
                (step, device) => format!("{step:?} {device:?}"),
            },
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

        fn edited(&self, colour: u32) -> Rc<Shelf> {
            self.pictures.shelve(one(0xff00_0000 | colour))
        }

        /// What the editor does when people copy a picture that belongs nowhere else.
        fn copy_edited(&mut self, old: &Rc<Shelf>, colour: u32) -> Result<Rc<Shelf>, PortError> {
            let new = self.edited(colour);
            self.pictures.copy_chosen(&new)?;
            self.pictures.outdate(old, &new);
            Ok(new)
        }

        fn replace(&mut self, id: PictureId, colour: u32) -> Result<(), CollectError> {
            let new = self.edited(colour);
            self.pictures.replace(id, &new)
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
        let new = r.copy_edited(&old, 0x70).unwrap();
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0070]);
        assert!(r.board.may_be_remembered());
        assert_eq!(r.pictures.copied(), Copied::Picture);
        assert!(r.pictures.is_latest(&new) && !r.pictures.is_latest(&old));
        // It can be edited and copied again and again.
        r.copy_edited(&new, 0x700).unwrap();
        let latest = r.pictures.latest().unwrap().picture().unwrap();
        assert_eq!(latest.argb(), [0xff00_0700]);
    }

    #[test]
    fn a_newer_capture_stays_the_latest_when_an_older_one_is_copied_from_the_editor() {
        let mut r = rig();
        r.take(1);
        let old = r.pictures.latest().unwrap().clone();
        r.take(2);
        let new = r.copy_edited(&old, 0x10).unwrap();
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
        assert!(r.copy_edited(&old, 0x70).is_err());
        assert!(r.pictures.is_latest(&old));
        assert_eq!(r.pictures.copied(), Copied::No);
    }

    #[test]
    fn an_edited_picture_stays_in_its_place_in_the_set_and_is_copied_with_it() {
        let mut r = rig().with_set(3);
        let ids = r.ids();
        let picture = r.pictures.shelf_of(ids[1]).unwrap().picture().unwrap();
        assert_eq!(picture.argb(), [0xff00_0002]);
        let offers = r.board.offers.get();
        r.replace(ids[1], 0x20).unwrap();
        assert_eq!(r.ids(), ids);
        assert_eq!(r.board.offers.get(), offers + 1);
        assert_eq!(r.pictures.copied(), Copied::Set(3));
        let small = r.pictures.thumb(ids[1]).unwrap().picture().unwrap();
        assert_eq!(small.argb(), [0xff00_0020]);
        let kept = r.pictures.shelf_of(ids[1]).unwrap().picture().unwrap();
        assert_eq!(kept.argb(), [0xff00_0020]);
        // The latest picture is one of the set. It may not show what was covered there.
        r.replace(ids[2], 0x30).unwrap();
        let latest = r.pictures.latest().unwrap().picture().unwrap();
        assert_eq!(latest.argb(), [0xff00_0030]);
    }

    #[test]
    fn what_is_ready_to_paste_never_stays_behind_an_edit_that_was_kept() {
        let mut r = rig();
        r.take(1);
        // People only save the edited picture. The one before was copied when it was captured.
        let (old, new) = (r.pictures.latest().unwrap().clone(), r.edited(0x10));
        r.pictures.outdate(&old, &new);
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0010]);
        assert_eq!(r.pictures.copied(), Copied::Picture);
        // Nobody copied it, so Win+V still may not remember it.
        assert!(!r.board.may_be_remembered());
    }

    #[test]
    fn a_picture_of_the_set_that_was_copied_alone_follows_its_edit() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        let on_a_pin = r.pictures.latest().unwrap().clone();
        r.pictures.copy_other(&on_a_pin).unwrap();
        r.replace(ids[1], 0x20).unwrap();
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0020]);
        assert!(!r.board.is_whole_set());
    }

    #[test]
    fn an_edit_elsewhere_never_takes_the_latest_picture_out_of_step_with_its_set() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        let on_a_pin = r.pictures.latest().unwrap().clone();
        let edited = r.edited(0x20);
        r.pictures.outdate(&on_a_pin, &edited);
        assert!(r.pictures.is_latest(&on_a_pin));
        let kept = r.pictures.shelf_of(ids[1]).unwrap().picture().unwrap();
        assert_eq!(kept.argb(), [0xff00_0002]);
    }

    #[test]
    fn what_could_not_be_copied_at_once_is_copied_later_unless_somebody_else_copies() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        r.board.refuses.set(true);
        r.replace(ids[1], 0x20).unwrap();
        assert!(r.pictures.is_behind() && !r.pictures.is_set_copied());
        r.pictures.catch_up();
        assert!(r.pictures.is_behind());
        r.board.refuses.set(false);
        let offers = r.board.offers.get();
        r.pictures.catch_up();
        assert_eq!(r.board.offers.get(), offers + 1);
        assert_eq!(r.pictures.copied(), Copied::Set(2));
        assert!(!r.pictures.is_behind());
        // Nothing is left to do.
        r.pictures.catch_up();
        assert_eq!(r.board.offers.get(), offers + 1);

        r.board.refuses.set(true);
        r.take(3);
        r.board.refuses.set(false);
        r.board.someone_else_copies();
        r.pictures.catch_up();
        assert!(!r.pictures.is_behind());
        assert_eq!(r.pictures.copied(), Copied::No);
    }

    #[test]
    fn what_is_held_back_cannot_be_pasted_and_comes_back_as_it_is_by_then() {
        let mut r = rig();
        r.take(1);
        let old = r.pictures.latest().unwrap().clone();
        r.board.refuses.set(true);
        assert!(!r.pictures.hold_back() && r.board.is_ours());
        r.board.refuses.set(false);
        assert!(r.pictures.hold_back() && !r.board.is_ours());
        // It still belongs to what people have to look after.
        assert!(r.pictures.offers_alone(&old));
        r.pictures.catch_up();
        assert!(!r.board.is_ours());
        let new = r.edited(2);
        r.pictures.outdate(&old, &new);
        assert!(!r.board.is_ours());
        r.pictures.let_go();
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0002]);
        let offers = r.board.offers.get();
        r.pictures.let_go();
        assert_eq!(r.board.offers.get(), offers);
    }

    #[test]
    fn a_set_is_held_back_with_the_picture_in_it() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        assert!(r.pictures.hold_back() && !r.board.is_ours());
        r.replace(ids[0], 0x10).unwrap();
        assert!(!r.board.is_ours() && r.pictures.offers_in_set(ids[0]));
        r.pictures.let_go();
        assert!(r.board.is_whole_set());
        assert_eq!(r.pictures.copied(), Copied::Set(2));
        // What another program copied before that stays.
        r.board.refuses.set(true);
        r.replace(ids[0], 0x20).unwrap();
        r.board.someone_else_copies();
        r.board.refuses.set(false);
        let count = r.board.count();
        assert!(r.pictures.hold_back());
        r.pictures.let_go();
        assert_eq!((r.board.count(), r.pictures.copied()), (count, Copied::No));
    }

    #[test]
    fn what_somebody_copied_meanwhile_stays_and_a_new_copy_goes_before_what_is_held() {
        let mut r = rig();
        r.take(1);
        let old = r.pictures.latest().unwrap().clone();
        r.pictures.hold_back();
        r.board.someone_else_copies();
        assert!(!r.pictures.offers_alone(&old));
        r.pictures.let_go();
        assert!(!r.board.is_ours());
        assert_eq!(r.pictures.copied(), Copied::No);
        r.take(2);
        r.pictures.hold_back();
        r.take(3);
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0003]);
        r.pictures.hold_back();
        r.pictures.take_back();
        r.pictures.let_go();
        assert!(!r.board.is_ours());
    }

    #[test]
    fn a_first_copy_that_did_not_work_at_once_is_made_later() {
        let mut r = rig();
        // What is on the clipboard comes from another program.
        r.board.someone_else_copies();
        r.board.refuses.set(true);
        r.take(1);
        r.pictures.catch_up();
        assert!(r.pictures.is_behind());
        r.board.refuses.set(false);
        r.pictures.catch_up();
        assert_eq!(r.pictures.copied(), Copied::Picture);
        assert_eq!(r.board.pasted(Format::Bitmap), [0xff00_0001]);
    }

    #[test]
    fn a_picture_that_left_the_set_cannot_be_edited_there() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        r.pictures.remove(ids[0], Instant::now());
        let gone = CollectError::Set(SetError::NotFound);
        assert_eq!(r.pictures.shelf_of(ids[0]).map(drop).unwrap_err(), gone);
        assert_eq!(r.replace(ids[0], 9).unwrap_err(), gone);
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

    // Web pages

    fn page(device: Device, w: i32, h: i32) -> Page {
        let picture = Picture::new(PxSize::new(w, h), vec![0xff11_2233; (w * h) as usize]).unwrap();
        Page {
            png: Plain::default().encode(&picture).unwrap(),
            size: picture.size(),
            look: Look { device, dpi: 192 },
        }
    }

    fn three() -> Vec<Page> {
        [
            page(Device::Phone, 78, 900),
            page(Device::Tablet, 164, 400),
            page(Device::Desktop, 288, 180),
        ]
        .into()
    }

    fn devices(pictures: &Pictures) -> Vec<Option<Device>> {
        let items = pictures.open_set().unwrap().items().iter();
        items.map(|item| item.look.map(|l| l.device)).collect()
    }

    #[test]
    fn web_pages_become_a_set_of_their_own_that_is_ready_to_paste() {
        let mut r = rig();
        r.take(1);
        assert_eq!(r.pictures.take_pages(three(), false), 3);
        assert_eq!(devices(&r.pictures), Device::ALL.map(Some));
        assert!(r.pictures.is_set_copied());
        assert_eq!(r.pictures.copied(), Copied::Set(3));
        // The last one is the latest picture, and knows how dense it is.
        assert!(r.pictures.latest_is_in_set());
        assert_eq!(r.pictures.dpi(), 192);
        // What people capture next joins them.
        assert_eq!(r.take(2), Taken::Step(4));
        assert_eq!(r.pictures.dpi(), 96);
    }

    #[test]
    fn web_pages_join_an_open_set_as_long_as_it_has_room() {
        let mut r = rig().with_set(MAX_PICTURES as u32 - 3);
        assert_eq!(r.pictures.room(), 3);
        assert_eq!(r.pictures.take_pages(three(), false), 3);
        assert_eq!(r.pictures.room(), 0);

        let mut r = rig().with_set(MAX_PICTURES as u32 - 2);
        let before = r.ids();
        assert_eq!(r.pictures.take_pages(three(), false), 2);
        assert_eq!(r.ids()[..before.len()], before);
        assert_eq!(r.pictures.room(), 0);
        assert!(r.pictures.is_set_copied());
        r.pictures.end_set();
        assert_eq!(r.pictures.room(), MAX_PICTURES);
    }

    #[test]
    fn a_web_page_that_cannot_be_kept_leaves_the_others_alone() {
        let mut r = rig();
        let mut pages = three();
        pages[1].png = vec![1, 2, 3].into();
        assert_eq!(r.pictures.take_pages(pages, false), 2);
        let rest = [Some(Device::Phone), Some(Device::Desktop)];
        assert_eq!(devices(&r.pictures), rest);
        assert!(r.pictures.is_set_copied());
        // Without any there is no set.
        let mut r = rig();
        let mut pages = three();
        for page in &mut pages {
            page.png = vec![1, 2, 3].into();
        }
        assert_eq!(r.pictures.take_pages(pages, false), 0);
        assert!(r.pictures.open_set().is_none());
    }

    #[test]
    fn a_web_page_does_not_take_the_place_of_what_people_would_paste_now() {
        let phone = || page(Device::Phone, 78, 900);
        // A picture alone.
        let mut r = rig();
        r.take(1);
        let shelf = r.pictures.latest().unwrap().clone();
        assert_eq!(r.pictures.take_page(phone(), true), Taken::Alone);
        assert!(r.pictures.offers_alone(&shelf));
        assert_eq!(r.pictures.copied(), Copied::No);
        // They can still get the page.
        r.pictures.copy_latest();
        assert_eq!(r.pictures.copied(), Copied::Picture);

        // Next to an open set, which the page joins all the same.
        let mut r = rig().with_set(2);
        r.pictures.leave_out_latest();
        let shelf = r.pictures.latest().unwrap().clone();
        assert_eq!(r.pictures.take_page(phone(), true), Taken::Step(2));
        assert!(r.pictures.offers_alone(&shelf));
        assert!(!r.pictures.is_set_copied());

        // A set that was ended. It stays as it is.
        let mut r = rig().with_set(2);
        r.pictures.end_set();
        assert_eq!(r.pictures.take_page(phone(), true), Taken::Alone);
        assert!(r.pictures.is_set_copied());
    }

    #[test]
    fn several_web_pages_do_not_take_the_place_of_what_people_would_paste_now() {
        // A picture alone.
        let mut r = rig();
        r.take(1);
        let shelf = r.pictures.latest().unwrap().clone();
        assert_eq!(r.pictures.take_pages(three(), true), 3);
        assert_eq!(devices(&r.pictures), Device::ALL.map(Some));
        assert!(r.pictures.offers_alone(&shelf));
        assert!(!r.pictures.is_set_copied());

        // A set, whether it was ended or not. It grows, and nothing of it is lost.
        for is_ended in [false, true] {
            let mut r = rig().with_set(2);
            let before = r.ids();
            if is_ended {
                r.pictures.end_set();
            }
            assert_eq!(r.pictures.take_pages(three(), true), 3);
            assert_eq!(r.ids()[..2], before);
            assert_eq!(r.pictures.copied(), Copied::Set(5));
        }

        // The latest picture is no longer in it.
        let mut r = rig().with_set(3);
        let before = r.ids();
        r.pictures.remove(before[2], Instant::now());
        r.pictures.end_set();
        assert_eq!(r.pictures.take_pages(three(), true), 3);
        assert_eq!(r.ids()[..2], before[..2]);
        assert_eq!(r.pictures.copied(), Copied::Set(5));
    }

    #[test]
    fn what_people_make_ready_to_paste_counts_as_newer_as_long_as_it_is_there() {
        let mut r = rig();
        assert!(!r.pictures.has_newer(r.pictures.copies()));
        r.take(1);
        let since = r.pictures.copies();
        assert!(!r.pictures.has_newer(since));
        let shelf = r.pictures.latest().unwrap().clone();
        let ways: [fn(&mut Rig, &Rc<Shelf>); 5] = [
            |r, _| assert_eq!(r.take(2), Taken::Alone),
            |r, shelf| r.pictures.copy_other(shelf).unwrap(),
            |r, shelf| r.pictures.copy_chosen(shelf).unwrap(),
            |r, _| r.pictures.start_set().unwrap(),
            // They mean to paste it now.
            |r, _| r.pictures.end_set(),
        ];
        for copy in ways {
            let since = r.pictures.copies();
            copy(&mut r, &shelf);
            assert!(r.pictures.has_newer(since));
            assert!(!r.pictures.has_newer(r.pictures.copies()));
        }
        r.pictures.take_back();
        assert!(!r.pictures.has_newer(since));
    }

    #[test]
    fn a_set_that_is_held_back_stays_so_when_web_pages_join_it() {
        for quietly in [false, true] {
            let mut r = rig().with_set(2);
            assert!(r.pictures.hold_back() && !r.board.is_ours());
            let phone = page(Device::Phone, 78, 900);
            assert_eq!(r.pictures.take_page(phone, quietly), Taken::Step(3));
            assert_eq!(r.pictures.take_pages(three(), quietly), 3);
            assert!(!r.board.is_ours());
            r.pictures.let_go();
            assert_eq!(r.pictures.copied(), Copied::Set(6));
        }
    }

    #[test]
    fn a_set_that_must_not_be_pasted_yet_waits_whoever_copies_it() {
        let ways: [fn(&mut Rig); 5] = [
            |r| assert_eq!(r.take(3), Taken::Step(3)),
            |r| r.pictures.copy_set(),
            |r| r.pictures.copy_latest(),
            |r| {
                let phone = page(Device::Phone, 78, 900);
                assert_eq!(r.pictures.take_page(phone, false), Taken::Step(3));
            },
            |r| assert_eq!(r.pictures.take_pages(three(), false), 3),
        ];
        // Before that the set is ready to paste, held back, or not what people would paste.
        for before in 0..3 {
            for copy in ways {
                let mut r = rig().with_set(2);
                if before == 1 {
                    assert!(r.pictures.hold_back());
                } else if before == 2 {
                    let alone = r.edited(9);
                    r.pictures.copy_chosen(&alone).unwrap();
                }
                r.pictures.hold_set(r.ids()[1]);
                copy(&mut r);
                r.pictures.catch_up();
                assert!(!r.board.is_ours());
                assert_eq!(r.pictures.copied(), Copied::No);
                let all = r.ids().len();
                r.pictures.let_go();
                assert_eq!(r.pictures.copied(), Copied::Set(all));
                assert!(r.board.is_whole_set());
            }
        }
    }

    #[test]
    fn a_new_set_does_not_wait_for_what_was_in_the_old_one() {
        let mut r = rig().with_set(2);
        r.pictures.hold_set(r.ids()[1]);
        r.pictures.end_set();
        assert_eq!(r.pictures.take_pages(three(), false), 3);
        assert_eq!(r.pictures.copied(), Copied::Set(3));
        assert!(r.board.is_whole_set());
    }

    #[test]
    fn a_set_waits_only_as_long_as_the_picture_is_in_it() {
        let mut r = rig().with_set(3);
        let ids = r.ids();
        r.pictures.hold_set(ids[1]);
        assert!(r.pictures.hold_back() && !r.board.is_ours());
        r.pictures.remove(ids[1], Instant::now());
        assert_eq!(r.pictures.copied(), Copied::Set(2));
        assert!(r.board.is_ours());
        assert_eq!(r.take(4), Taken::Step(3));
        assert_eq!(r.pictures.copied(), Copied::Set(3));
        // People bring it back.
        r.pictures.put_back().unwrap();
        assert!(!r.board.is_ours());
        r.pictures.copy_set();
        assert!(!r.board.is_ours());
        r.pictures.let_go();
        assert_eq!(r.pictures.copied(), Copied::Set(4));
    }

    #[test]
    fn a_set_that_changes_while_a_program_reads_the_clipboard_still_waits() {
        let mut r = rig().with_set(2);
        let ids = r.ids();
        r.pictures.hold_set(ids[1]);
        r.board.refuses.set(true);
        r.take(3);
        // Nothing but the set as it was before is there, whatever changes in it now.
        let offers = r.board.offers.get();
        r.board.refuses.set(false);
        r.pictures.remove(ids[0], Instant::now());
        assert_eq!(r.board.offers.get(), offers);
        assert!(!r.board.is_ours() && !r.pictures.is_behind());
        r.pictures.let_go();
        assert_eq!(r.pictures.copied(), Copied::Set(2));
    }

    #[test]
    fn a_set_that_begins_with_a_picture_that_is_held_back_waits_with_it() {
        let mut r = rig();
        r.take(1);
        assert!(r.pictures.hold_back());
        r.pictures.start_set().unwrap();
        assert!(!r.board.is_ours());
        r.pictures.let_go();
        assert_eq!(r.pictures.copied(), Copied::Set(1));
    }

    #[test]
    fn a_program_that_reads_the_clipboard_delays_only_the_holding_back() {
        let mut r = rig().with_set(2);
        r.pictures.hold_set(r.ids()[1]);
        r.board.refuses.set(true);
        r.take(3);
        r.pictures.catch_up();
        // It still has what was there before.
        assert!(r.board.is_ours() && !r.pictures.hold_back());
        r.board.refuses.set(false);
        r.pictures.catch_up();
        assert!(!r.board.is_ours());
        r.pictures.let_go();
        assert_eq!(r.pictures.copied(), Copied::Set(3));
    }

    #[test]
    fn a_video_or_words_count_as_newer_as_long_as_they_are_there() {
        let mut r = rig();
        r.take(1);
        let since = r.pictures.copies();
        r.board.someone_else_copies();
        r.pictures.count_other(r.board.count());
        assert!(r.pictures.has_newer(since));
        assert!(!r.pictures.has_newer(r.pictures.copies()));
        assert_eq!(r.pictures.take_pages(three(), true), 3);
        assert!(!r.board.is_ours());

        // To go on with an older picture does not make them newer.
        let mut r = rig();
        r.take(1);
        r.board.someone_else_copies();
        r.pictures.count_other(r.board.count());
        let since = r.pictures.copies();
        let old = r.pictures.latest().unwrap().clone();
        let new = r.edited(2);
        r.pictures.outdate(&old, &new);
        assert!(!r.pictures.has_newer(since));

        // Something else took their place.
        r.pictures.count_other(r.board.count());
        r.board.someone_else_copies();
        assert!(!r.pictures.has_newer(since));
    }

    #[test]
    fn a_set_that_was_ended_stays_so_when_no_web_page_joins_it() {
        let mut r = rig().with_set(MAX_PICTURES as u32);
        r.pictures.end_set();
        assert_eq!(r.pictures.take_pages(three(), true), 0);
        assert!(r.pictures.open_set().is_none());
        assert_eq!(r.pictures.copied(), Copied::Set(MAX_PICTURES));
        assert_eq!(r.take(1), Taken::Alone);
    }

    #[test]
    fn nothing_is_tried_again_for_a_set_that_became_empty_while_it_was_held_back() {
        let mut r = rig().with_set(1);
        assert!(r.pictures.hold_back());
        r.pictures.remove(r.ids()[0], Instant::now());
        r.pictures.let_go();
        assert!(!r.pictures.is_behind());
        assert_eq!(r.pictures.copied(), Copied::No);
    }

    #[test]
    fn nothing_of_a_set_is_offered_once_its_pictures_are_gone() {
        let mut r = rig().with_set(2);
        r.pictures.end_set();
        let mut pages = three();
        for page in &mut pages {
            page.png = vec![1, 2, 3].into();
        }
        assert_eq!(r.pictures.take_pages(pages, false), 0);
        assert!(!r.pictures.is_set_copied());
        assert_eq!(r.pictures.copied(), Copied::No);
        assert!(!r.board.is_ours());
    }

    #[test]
    fn a_web_page_alone_keeps_its_device_when_it_begins_a_set() {
        let mut r = rig();
        let taken = r.pictures.take_page(page(Device::Phone, 78, 900), false);
        assert_eq!(taken, Taken::Alone);
        r.pictures.start_set().unwrap();
        r.take(2);
        assert_eq!(devices(&r.pictures), [Some(Device::Phone), None]);
        // An edited page is still one.
        let id = r.ids()[0];
        r.replace(id, 7).unwrap();
        assert_eq!(devices(&r.pictures), [Some(Device::Phone), None]);
    }

    #[test]
    fn the_small_picture_of_a_long_page_shows_its_top() {
        let mut r = rig();
        assert_eq!(r.pictures.take_pages(three(), false), 3);
        let sizes: Vec<_> = r
            .ids()
            .into_iter()
            .map(|id| r.pictures.thumb(id).unwrap().size())
            .collect();
        assert_eq!(sizes[0], PxSize::new(78, 117));
        assert_eq!(sizes[1], PxSize::new(117, 168));
        assert_eq!(sizes[2], PxSize::new(269, 168));
        // One that is shorter than that is seen whole.
        assert_eq!(top_of(PxSize::new(390, 100), Device::Phone).h, 100);
    }

    #[test]
    fn a_document_says_on_which_device_a_page_is_and_counts_only_where_that_does_not_tell_all() {
        let text = |r: &Rig| {
            let offer = r.pictures.set_offer();
            let Ok(crate::ports::Rendered::InPlace(html)) = offer.render(Format::Html) else {
                unreachable!("a set is written in place");
            };
            let mut out = vec![0; html.room()];
            let length = html.write_into(&mut out).unwrap();
            String::from_utf8_lossy(&out[..length]).into_owned()
        };
        let mut r = rig();
        assert_eq!(r.pictures.take_pages(three(), false), 3);
        let page = text(&r);
        assert!(page.contains("None Some(Phone)"));
        // As large as on a screen: 96 of the page to the inch, and 192 dots.
        assert!(page.contains("width=\"39\""), "{}", &page[..400]);
        r.take(4);
        let page = text(&r);
        assert!(page.contains("Some(1) Some(Phone)"));
        assert!(page.contains("<b>4</b>"));
    }
}

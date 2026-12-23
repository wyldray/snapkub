//! Captures that pile up into a set and are pasted together. This keeps the set and the files
//! behind it in step, and finds out which of the files are there when it is time to paste.

use std::rc::Rc;

use domain::{
    geometry::PxSize,
    picture::Picture,
    picture_set::{PictureId, PictureSet, RemovedPicture, SetError},
    web::Look,
};

use crate::{
    paste::PasteItem,
    ports::{PictureCodec, PortError, SetStore},
};

/// Every PNG starts with these eight bytes. Anything else is not worth putting in a paste.
pub(crate) const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Pictures for one paste may not add up to more than this. Beyond it the later pictures
/// are left out and reported, which beats running the app out of memory.
pub const MAX_SET_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CollectError {
    #[error(transparent)]
    Set(#[from] SetError),
    #[error(transparent)]
    Port(#[from] PortError),
}

/// One picture that the store has a file for, ready to be read when its turn comes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// Its step in the set, counted from one. It stays the same when others are skipped.
    pub number: usize,
    pub id: PictureId,
    pub size: PxSize,
    pub look: Option<Look>,
    /// How long its PNG is.
    pub bytes: usize,
}

impl Piece {
    /// The PNG, unless it is damaged or has grown since it was measured.
    pub(crate) fn read(&self, store: &dyn SetStore) -> Option<Vec<u8>> {
        read_png(store, self.id, self.bytes)
    }
}

/// Measures every picture of `set` without reading any, so that they never have to be in memory
/// all at once. One that has no file is skipped and listed.
pub fn gather(set: &PictureSet, store: &dyn SetStore) -> Gathered {
    gather_within(set, store, MAX_SET_BYTES)
}

fn gather_within(set: &PictureSet, store: &dyn SetStore, byte_budget: usize) -> Gathered {
    let mut gathered = Gathered {
        pieces: Vec::with_capacity(set.len()),
        skipped: Vec::new(),
        numbered: set.steps_on(),
    };
    let mut bytes_left = byte_budget;
    let mut measure = |id: PictureId| {
        let bytes = store.png_len(id).ok().filter(|bytes| *bytes > 0)?;
        bytes_left = bytes_left.checked_sub(bytes)?;
        Some(bytes)
    };
    for (index, item) in set.items().iter().enumerate() {
        let number = index + 1;
        match measure(item.id) {
            Some(bytes) => gathered.pieces.push(Piece {
                number,
                id: item.id,
                size: item.size,
                look: item.look,
                bytes,
            }),
            None => gathered.skipped.push(number),
        }
    }
    gathered
}

/// A readable PNG of at most `most` bytes, or nothing.
pub(crate) fn read_png(store: &dyn SetStore, id: PictureId, most: usize) -> Option<Vec<u8>> {
    let png = store.read(id, most).ok()?;
    (png.starts_with(&PNG_SIGNATURE) && png.len() <= most).then_some(png)
}

/// What there is of the set. A picture without a file is left out and listed, so one that is
/// missing never stops the others from being pasted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gathered {
    pub pieces: Vec<Piece>,
    /// Step numbers of the pictures that were left out, in order.
    pub skipped: Vec<usize>,
    /// Whether the pictures are to carry their step number.
    pub numbered: bool,
}

impl Gathered {
    /// The pieces as paste items. One resolution for all pictures of the screen keeps their sizes
    /// comparable. A web page has its own, which makes it as large as on a screen.
    pub fn paste_items(&self, dpi: u32) -> Vec<PasteItem> {
        self.pieces
            .iter()
            .map(|piece| PasteItem {
                step: self.numbered.then_some(piece.number),
                bytes: piece.bytes,
                size: piece.size,
                dpi: piece.look.map_or(dpi, |look| look.dpi),
            })
            .collect()
    }

    pub fn is_complete(&self) -> bool {
        self.skipped.is_empty()
    }
}

pub struct Collect {
    codec: Rc<dyn PictureCodec>,
    store: Rc<dyn SetStore>,
    set: PictureSet,
    byte_budget: usize,
}

impl Collect {
    pub fn new(codec: Rc<dyn PictureCodec>, store: Rc<dyn SetStore>) -> Self {
        Self {
            codec,
            store,
            set: PictureSet::new(),
            byte_budget: MAX_SET_BYTES,
        }
    }

    pub fn set(&self) -> &PictureSet {
        &self.set
    }

    /// For moving pictures about and flipping the switches, which touch no files. Adding,
    /// replacing and removing go through `Collect` so the files and the set stay together.
    pub fn set_mut(&mut self) -> &mut PictureSet {
        &mut self.set
    }

    /// Stores the picture and puts it last. If anything fails the set is as it was.
    pub fn add(&mut self, picture: &Picture) -> Result<PictureId, CollectError> {
        if self.set.is_full() {
            return Err(SetError::Full.into());
        }
        self.add_png(picture.size(), &self.codec.encode(picture)?, None)
    }

    /// As `add`, for a picture that is a PNG already.
    pub fn add_png(
        &mut self,
        size: PxSize,
        png: &[u8],
        look: Option<Look>,
    ) -> Result<PictureId, CollectError> {
        if self.set.is_full() {
            return Err(SetError::Full.into());
        }
        let id = self.set.next_id();
        self.store.keep(id, png)?;
        match self.set.add_with(size, look) {
            Ok(added) => Ok(added),
            Err(e) => {
                self.forget(id);
                Err(e.into())
            }
        }
    }

    /// Reads one picture back, so that people can edit it.
    pub fn png(&self, id: PictureId) -> Result<(PxSize, Vec<u8>), CollectError> {
        let item = self.set.get(id).ok_or(SetError::NotFound)?;
        Ok((item.size, self.store.read(id, self.byte_budget)?))
    }

    /// Stores an edited picture in place of the old one. The id and the place stay.
    pub fn replace_png(
        &mut self,
        id: PictureId,
        size: PxSize,
        png: &[u8],
    ) -> Result<(), CollectError> {
        if self.set.get(id).is_none() {
            return Err(SetError::NotFound.into());
        }
        self.store.keep(id, png)?;
        Ok(self.set.replace(id, size)?)
    }

    /// Takes a picture out of the set. Its file stays, so `put_back` can undo this until
    /// `discard` says it cannot come back any more.
    pub fn remove(&mut self, id: PictureId) -> Result<RemovedPicture, CollectError> {
        Ok(self.set.remove(id)?)
    }

    pub fn put_back(&mut self, removed: &RemovedPicture) -> Result<(), CollectError> {
        Ok(self.set.put_back(removed)?)
    }

    /// Deletes the file of a picture that will not be put back.
    pub fn discard(&self, removed: RemovedPicture) -> Result<(), PortError> {
        self.store.remove(removed.id())
    }

    /// Measures every picture of the set. One that has no file is skipped and listed.
    pub fn gather(&self) -> Gathered {
        gather_within(&self.set, &*self.store, self.byte_budget)
    }

    /// Empties the set and its files. The new set starts even if the old files cannot all be
    /// deleted: the error then only says some are left behind for the sweep at the next start.
    pub fn start_new(&mut self) -> Result<(), PortError> {
        self.set.clear();
        self.store.clear()
    }

    /// Best effort: a file that cannot be deleted now is swept up later.
    fn forget(&self, id: PictureId) {
        let _ = self.store.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::testing::{Memory, WRONG};
    use domain::picture_set::MAX_PICTURES;

    /// A PNG signature followed by each pixel's lowest byte: enough to tell pictures apart.
    struct Fake;

    impl PictureCodec for Fake {
        fn encode(&self, p: &Picture) -> Result<Arc<[u8]>, PortError> {
            let mut png = PNG_SIGNATURE.to_vec();
            png.extend(p.argb().iter().map(|v| *v as u8));
            Ok(png.into())
        }

        fn decode(&self, _: &[u8]) -> Result<Picture, PortError> {
            Err(PortError::BadPicture)
        }
    }

    fn picture(colour: u32) -> Picture {
        Picture::new(PxSize::new(2, 1), vec![colour; 2]).unwrap()
    }

    fn collect() -> (Collect, Rc<Memory>) {
        let memory = Rc::new(Memory::default());
        (Collect::new(Rc::new(Fake), memory.clone()), memory)
    }

    fn numbers(g: &Gathered) -> Vec<usize> {
        g.pieces.iter().map(|p| p.number).collect()
    }

    #[test]
    fn an_added_picture_is_stored_and_joins_the_set() {
        let (mut c, memory) = collect();
        let id = c.add(&picture(7)).unwrap();
        assert!(memory.has(id));
        assert_eq!(c.set().step_number(id), Some(1));
        assert_eq!(c.set().get(id).map(|i| i.size), Some(PxSize::new(2, 1)));
        let png = memory.read(id, MAX_SET_BYTES).unwrap();
        assert_eq!(png[PNG_SIGNATURE.len()..], [7, 7]);
    }

    #[test]
    fn if_storing_fails_the_set_stays_as_it_was() {
        let (mut c, memory) = collect();
        let first = c.add(&picture(1)).unwrap();
        *memory.fail_keep.borrow_mut() = true;
        assert_eq!(c.add(&picture(2)), Err(CollectError::Port(WRONG)));
        assert_eq!(c.set().len(), 1);
        assert_eq!(memory.count(), 1);
        *memory.fail_keep.borrow_mut() = false;
        let second = c.add(&picture(3)).unwrap();
        assert_ne!(first, second);
        assert_eq!(c.set().len(), 2);
    }

    #[test]
    fn the_thirty_first_picture_is_refused_before_anything_is_stored() {
        let (mut c, memory) = collect();
        for n in 0..MAX_PICTURES {
            c.add(&picture(n as u32)).unwrap();
        }
        assert_eq!(c.add(&picture(99)), Err(CollectError::Set(SetError::Full)));
        assert_eq!(memory.count(), MAX_PICTURES);
        assert_eq!(c.set().len(), MAX_PICTURES);
    }

    #[test]
    fn one_unreadable_picture_is_skipped_and_reported_by_its_step_number() {
        let (mut c, memory) = collect();
        let ids: Vec<_> = (1..=4).map(|n| c.add(&picture(n)).unwrap()).collect();
        memory.fail_read.borrow_mut().push(ids[1].get());
        let g = c.gather();
        assert_eq!(numbers(&g), [1, 3, 4]);
        assert_eq!(g.skipped, [2]);
        assert!(!g.is_complete());
        // The pictures that are left are the right ones, still numbered by their place.
        let png = g.pieces[1].read(&*memory).unwrap();
        assert_eq!(png[PNG_SIGNATURE.len()..], [3, 3]);
        assert_eq!(g.pieces[1].bytes, png.len());
    }

    #[test]
    fn gathering_measures_the_files_and_reads_none_of_them() {
        let (mut c, memory) = collect();
        c.add(&picture(1)).unwrap();
        c.add(&picture(2)).unwrap();
        assert!(c.gather().is_complete());
        assert_eq!(memory.reads.get(), 0);
    }

    #[test]
    fn a_missing_or_empty_file_is_skipped_and_a_damaged_one_is_found_when_it_is_read() {
        let (mut c, memory) = collect();
        let ids: Vec<_> = (1..=4).map(|n| c.add(&picture(n)).unwrap()).collect();
        memory.files.borrow_mut().remove(&ids[0].get());
        memory
            .files
            .borrow_mut()
            .insert(ids[2].get(), b"not a png".to_vec());
        memory.files.borrow_mut().insert(ids[3].get(), Vec::new());
        let g = c.gather();
        assert_eq!(numbers(&g), [2, 3]);
        assert_eq!(g.skipped, [1, 4]);
        let found: Vec<_> = g
            .pieces
            .iter()
            .map(|p| p.read(&*memory).is_some())
            .collect();
        assert_eq!(found, [true, false]);
    }

    #[test]
    fn a_file_that_has_grown_since_it_was_measured_is_not_read() {
        let (mut c, memory) = collect();
        let id = c.add(&picture(1)).unwrap();
        let g = c.gather();
        memory
            .files
            .borrow_mut()
            .entry(id.get())
            .and_modify(|png| png.push(0));
        assert_eq!(g.pieces[0].read(&*memory), None);
    }

    #[test]
    fn a_complete_set_gathers_whole_and_numbers_follow_the_switch() {
        let (mut c, _) = collect();
        c.add(&picture(1)).unwrap();
        c.add(&picture(2)).unwrap();
        let g = c.gather();
        assert!(g.is_complete());
        let steps: Vec<_> = g.paste_items(144).iter().map(|i| (i.step, i.dpi)).collect();
        assert_eq!(steps, [(Some(1), 144), (Some(2), 144)]);
        c.set_mut().set_steps(false);
        let plain = c.gather();
        assert!(plain.paste_items(96).iter().all(|i| i.step.is_none()));
    }

    #[test]
    fn a_removed_picture_keeps_its_file_until_it_is_discarded() {
        let (mut c, memory) = collect();
        let ids: Vec<_> = (1..=3).map(|n| c.add(&picture(n)).unwrap()).collect();
        let gone = c.remove(ids[1]).unwrap();
        assert!(memory.has(ids[1]));
        assert_eq!(numbers(&c.gather()), [1, 2]);
        c.put_back(&gone).unwrap();
        assert_eq!(numbers(&c.gather()), [1, 2, 3]);
        let again = c.remove(ids[1]).unwrap();
        c.discard(again).unwrap();
        assert!(!memory.has(ids[1]));
    }

    fn replace(c: &mut Collect, id: PictureId, picture: &Picture) -> Result<(), CollectError> {
        let png = c.codec.encode(picture)?;
        c.replace_png(id, picture.size(), &png)
    }

    #[test]
    fn an_edit_replaces_the_file_and_the_size_but_not_the_place() {
        let (mut c, memory) = collect();
        let ids: Vec<_> = (1..=3).map(|n| c.add(&picture(n)).unwrap()).collect();
        let edited = Picture::new(PxSize::new(3, 1), vec![9; 3]).unwrap();
        replace(&mut c, ids[1], &edited).unwrap();
        assert_eq!(c.set().step_number(ids[1]), Some(2));
        assert_eq!(c.set().get(ids[1]).map(|i| i.size), Some(PxSize::new(3, 1)));
        assert_eq!(
            memory.read(ids[1], MAX_SET_BYTES).unwrap()[PNG_SIGNATURE.len()..],
            [9, 9, 9]
        );
        *memory.fail_keep.borrow_mut() = true;
        assert_eq!(
            replace(&mut c, ids[1], &picture(5)),
            Err(CollectError::Port(WRONG))
        );
        assert_eq!(c.set().get(ids[1]).map(|i| i.size), Some(PxSize::new(3, 1)));
        assert_eq!(
            memory.read(ids[1], MAX_SET_BYTES).unwrap()[PNG_SIGNATURE.len()..],
            [9, 9, 9]
        );
    }

    #[test]
    fn replacing_a_picture_the_set_does_not_have_is_refused() {
        let (mut c, memory) = collect();
        let id = c.add(&picture(1)).unwrap();
        let gone = c.remove(id).unwrap();
        assert_eq!(
            replace(&mut c, gone.id(), &picture(2)),
            Err(CollectError::Set(SetError::NotFound))
        );
        assert_eq!(memory.count(), 1);
    }

    #[test]
    fn starting_a_new_set_clears_the_old_pictures_and_their_files() {
        let (mut c, memory) = collect();
        let old = c.add(&picture(1)).unwrap();
        c.add(&picture(2)).unwrap();
        c.start_new().unwrap();
        assert!(c.set().is_empty());
        assert_eq!(memory.count(), 0);
        let fresh = c.add(&picture(3)).unwrap();
        assert_ne!(old, fresh);
        assert_eq!(c.set().step_number(fresh), Some(1));
    }

    #[test]
    fn a_new_set_starts_even_when_the_old_files_cannot_all_be_deleted() {
        let (mut c, memory) = collect();
        c.add(&picture(1)).unwrap();
        *memory.fail_clear.borrow_mut() = true;
        assert_eq!(c.start_new(), Err(WRONG));
        assert!(c.set().is_empty());
    }

    #[test]
    fn pictures_that_would_pass_the_byte_budget_are_left_out_and_reported() {
        let (mut c, memory) = collect();
        let ids: Vec<_> = (1..=3).map(|n| c.add(&picture(n)).unwrap()).collect();
        // Two pictures of ten bytes fit; a third one would be the eleventh byte over.
        c.byte_budget = 2 * (PNG_SIGNATURE.len() + 2);
        let g = c.gather();
        assert_eq!(numbers(&g), [1, 2]);
        assert_eq!(g.skipped, [3]);
        assert!(memory.has(ids[2]), "left out of the paste, not deleted");
    }
}

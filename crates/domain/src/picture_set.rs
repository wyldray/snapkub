//! The pictures of one "capture several, paste once" session, in the order they will be pasted.
//! Only ids and sizes live here. The pixels are kept somewhere else.

use crate::{
    geometry::PxSize,
    picture::{PictureError, checked_area},
    web::Look,
};

/// One forgotten set must not be able to fill the disk or make a clipboard too big to paste.
pub const MAX_PICTURES: usize = 30;

/// Names a picture for as long as the app runs. Ids are never given out twice, so a picture that
/// was removed and comes back is still the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PictureId(u64);

impl PictureId {
    /// For adapters that need a stable name, such as a file name.
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureItem {
    pub id: PictureId,
    pub size: PxSize,
    /// Only a picture of a web page has one.
    pub look: Option<Look>,
}

/// A picture that was taken out and can still go back to the place it came from.
#[derive(Debug)]
pub struct RemovedPicture {
    item: PictureItem,
    index: usize,
}

impl RemovedPicture {
    pub fn id(&self) -> PictureId {
        self.item.id
    }

    /// The place it will return to, counted from zero.
    pub fn index(&self) -> usize {
        self.index
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SetError {
    #[error("a set holds at most {MAX_PICTURES} pictures")]
    Full,
    #[error("the set has no such picture")]
    NotFound,
    #[error("the set already has this picture")]
    Duplicate,
    #[error(transparent)]
    BadSize(#[from] PictureError),
}

#[derive(Clone, Debug)]
pub struct PictureSet {
    items: Vec<PictureItem>,
    next_id: u64,
    /// The first id of this set. Older pictures went away with the set they belonged to.
    first_id: u64,
    steps_on: bool,
    joined: bool,
}

impl Default for PictureSet {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_id: 0,
            first_id: 0,
            // Numbered steps are what a how-to writer wants most of the time.
            steps_on: true,
            joined: false,
        }
    }
}

impl PictureSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> &[PictureItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn is_full(&self) -> bool {
        self.items.len() >= MAX_PICTURES
    }

    pub fn get(&self, id: PictureId) -> Option<PictureItem> {
        self.position(id).and_then(|i| self.items.get(i).copied())
    }

    /// The id the next `add` will hand out, so a picture can be stored under it before it joins.
    pub fn next_id(&self) -> PictureId {
        PictureId(self.next_id)
    }

    /// Puts a picture last. The set is untouched when this fails.
    pub fn add(&mut self, size: PxSize) -> Result<PictureId, SetError> {
        self.add_with(size, None)
    }

    /// As `add`, for a picture that may show a web page.
    pub fn add_with(&mut self, size: PxSize, look: Option<Look>) -> Result<PictureId, SetError> {
        if self.is_full() {
            return Err(SetError::Full);
        }
        checked_area(size)?;
        let id = self.next_id();
        if self.position(id).is_some() {
            return Err(SetError::Duplicate);
        }
        self.items.push(PictureItem { id, size, look });
        self.next_id = self.next_id.saturating_add(1);
        Ok(id)
    }

    /// How many more pictures it can hold.
    pub fn room(&self) -> usize {
        MAX_PICTURES.saturating_sub(self.items.len())
    }

    /// Every picture shows a web page.
    pub fn has_only_pages(&self) -> bool {
        !self.is_empty() && self.items.iter().all(|item| item.look.is_some())
    }

    /// Takes a picture out and remembers where it was, so it can be taken back.
    pub fn remove(&mut self, id: PictureId) -> Result<RemovedPicture, SetError> {
        let index = self.position(id).ok_or(SetError::NotFound)?;
        let item = self.items.remove(index);
        Ok(RemovedPicture { item, index })
    }

    /// Returns a removed picture to its old place, or to the end if the set shrank since.
    pub fn put_back(&mut self, removed: &RemovedPicture) -> Result<(), SetError> {
        if self.is_full() {
            return Err(SetError::Full);
        }
        if self.position(removed.id()).is_some() {
            return Err(SetError::Duplicate);
        }
        if removed.id().0 < self.first_id {
            return Err(SetError::NotFound);
        }
        let index = removed.index.min(self.items.len());
        self.items.insert(index, removed.item);
        Ok(())
    }

    /// Moves a picture so it sits at `index`. An index past the end means the last place.
    /// Answers whether the order changed.
    pub fn move_to(&mut self, id: PictureId, index: usize) -> Result<bool, SetError> {
        let from = self.position(id).ok_or(SetError::NotFound)?;
        let to = index.min(self.items.len().saturating_sub(1));
        if from == to {
            return Ok(false);
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        Ok(true)
    }

    /// One place towards the first. Answers whether the order changed.
    pub fn step_up(&mut self, id: PictureId) -> Result<bool, SetError> {
        let at = self.position(id).ok_or(SetError::NotFound)?;
        self.move_to(id, at.saturating_sub(1))
    }

    /// One place towards the last. Answers whether the order changed.
    pub fn step_down(&mut self, id: PictureId) -> Result<bool, SetError> {
        let at = self.position(id).ok_or(SetError::NotFound)?;
        self.move_to(id, at.saturating_add(1))
    }

    /// Records a picture's new size after an edit. The id and the place stay.
    pub fn replace(&mut self, id: PictureId, size: PxSize) -> Result<(), SetError> {
        checked_area(size)?;
        let at = self.position(id).ok_or(SetError::NotFound)?;
        let item = self.items.get_mut(at).ok_or(SetError::NotFound)?;
        item.size = size;
        Ok(())
    }

    /// Where a picture sits, counted from zero.
    pub fn position(&self, id: PictureId) -> Option<usize> {
        self.items.iter().position(|item| item.id == id)
    }

    /// The step a picture stands for, counted from one, whether or not numbers are shown.
    pub fn step_number(&self, id: PictureId) -> Option<usize> {
        self.position(id).map(|at| at + 1)
    }

    /// The number to print next to a picture, or nothing when numbers are switched off.
    pub fn shown_step(&self, id: PictureId) -> Option<usize> {
        self.steps_on.then(|| self.step_number(id)).flatten()
    }

    pub fn steps_on(&self) -> bool {
        self.steps_on
    }

    pub fn set_steps(&mut self, on: bool) {
        self.steps_on = on;
    }

    /// Whether the set also goes on the clipboard as one long picture.
    pub fn is_joined(&self) -> bool {
        self.joined
    }

    pub fn set_joined(&mut self, on: bool) {
        self.joined = on;
    }

    /// Empties the set for a new one. Ids keep counting and the switches stay as the person
    /// left them, because they describe the program being pasted into, not the pictures.
    pub fn clear(&mut self) {
        self.items.clear();
        self.first_id = self.next_id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: PxSize = PxSize::new(40, 30);

    fn filled(n: usize) -> (PictureSet, Vec<PictureId>) {
        let mut set = PictureSet::new();
        let ids = (0..n).map(|_| set.add(SIZE).unwrap()).collect();
        (set, ids)
    }

    fn order(set: &PictureSet) -> Vec<PictureId> {
        set.items().iter().map(|item| item.id).collect()
    }

    #[test]
    fn pictures_are_kept_in_the_order_they_were_added() {
        let (set, ids) = filled(3);
        assert_eq!(order(&set), ids);
        assert_eq!(set.step_number(ids[2]), Some(3));
    }

    #[test]
    fn a_picture_does_not_come_back_into_the_next_set() {
        let (mut set, ids) = filled(2);
        let removed = set.remove(ids[0]).unwrap();
        set.clear();
        assert_eq!(set.put_back(&removed), Err(SetError::NotFound));
        assert!(set.is_empty());
    }

    #[test]
    fn the_thirty_first_picture_is_refused_and_nothing_changes() {
        let (mut set, ids) = filled(MAX_PICTURES);
        assert!(set.is_full());
        assert_eq!(set.add(SIZE), Err(SetError::Full));
        assert_eq!(order(&set), ids);
    }

    #[test]
    fn a_picture_moves_to_any_place_and_past_the_end_means_last() {
        let (mut set, ids) = filled(4);
        assert_eq!(set.move_to(ids[3], 0), Ok(true));
        assert_eq!(order(&set), [ids[3], ids[0], ids[1], ids[2]]);
        assert_eq!(set.move_to(ids[3], 99), Ok(true));
        assert_eq!(order(&set), [ids[0], ids[1], ids[2], ids[3]]);
        assert_eq!(set.move_to(ids[3], 3), Ok(false));
    }

    #[test]
    fn stepping_swaps_with_the_neighbour_and_stops_at_the_ends() {
        let (mut set, ids) = filled(3);
        assert_eq!(set.step_up(ids[0]), Ok(false));
        assert_eq!(set.step_down(ids[2]), Ok(false));
        assert_eq!(set.step_down(ids[0]), Ok(true));
        assert_eq!(order(&set), [ids[1], ids[0], ids[2]]);
        assert_eq!(set.step_up(ids[2]), Ok(true));
        assert_eq!(order(&set), [ids[1], ids[2], ids[0]]);
    }

    #[test]
    fn a_removed_picture_goes_back_to_the_same_place() {
        let (mut set, ids) = filled(4);
        let gone = set.remove(ids[1]).unwrap();
        assert_eq!(gone.index(), 1);
        assert_eq!(order(&set), [ids[0], ids[2], ids[3]]);
        assert_eq!(set.step_number(ids[2]), Some(2));
        set.put_back(&gone).unwrap();
        assert_eq!(order(&set), ids);
    }

    #[test]
    fn a_picture_taken_back_after_the_set_shrank_goes_last() {
        let (mut set, ids) = filled(4);
        let gone = set.remove(ids[3]).unwrap();
        set.remove(ids[2]).unwrap();
        set.remove(ids[1]).unwrap();
        set.put_back(&gone).unwrap();
        assert_eq!(order(&set), [ids[0], ids[3]]);
    }

    #[test]
    fn taking_back_is_refused_when_the_set_filled_up_or_it_is_already_there() {
        let (mut set, ids) = filled(MAX_PICTURES);
        let gone = set.remove(ids[5]).unwrap();
        let newcomer = set.add(SIZE).unwrap();
        assert_eq!(set.put_back(&gone), Err(SetError::Full));
        set.remove(newcomer).unwrap();
        set.put_back(&gone).unwrap();
        assert_eq!(set.put_back(&gone), Err(SetError::Full));
        set.remove(ids[0]).unwrap();
        assert_eq!(set.put_back(&gone), Err(SetError::Duplicate));
    }

    #[test]
    fn ids_are_never_given_out_twice() {
        let (mut set, ids) = filled(2);
        set.remove(ids[1]).unwrap();
        let next = set.add(SIZE).unwrap();
        assert!(!ids.contains(&next));
        assert_eq!(set.get(ids[1]), None);
    }

    #[test]
    fn the_next_id_is_the_one_that_add_hands_out() {
        let (mut set, _) = filled(2);
        let promised = set.next_id();
        assert_eq!(set.add(SIZE), Ok(promised));
        assert_ne!(set.next_id(), promised);
    }

    #[test]
    fn an_edit_changes_the_size_but_not_the_id_or_the_place() {
        let (mut set, ids) = filled(3);
        let edited = PxSize::new(7, 9);
        set.replace(ids[1], edited).unwrap();
        assert_eq!(order(&set), ids);
        assert_eq!(set.get(ids[1]).map(|item| item.size), Some(edited));
    }

    #[test]
    fn unknown_pictures_are_reported_not_ignored() {
        let (mut set, ids) = filled(1);
        let gone = set.remove(ids[0]).unwrap();
        assert_eq!(set.remove(ids[0]).unwrap_err(), SetError::NotFound);
        assert_eq!(set.move_to(ids[0], 0), Err(SetError::NotFound));
        assert_eq!(set.step_up(ids[0]), Err(SetError::NotFound));
        assert_eq!(set.replace(ids[0], SIZE), Err(SetError::NotFound));
        assert_eq!(set.step_number(gone.id()), None);
    }

    #[test]
    fn sizes_that_are_empty_or_too_large_are_refused() {
        let mut set = PictureSet::new();
        assert_eq!(
            set.add(PxSize::new(0, 5)),
            Err(SetError::BadSize(PictureError::Empty))
        );
        assert_eq!(
            set.add(PxSize::new(i32::MAX, i32::MAX)),
            Err(SetError::BadSize(PictureError::TooLarge))
        );
        assert!(set.is_empty());
        let id = set.add(SIZE).unwrap();
        assert_eq!(
            set.replace(id, PxSize::new(i32::MAX, 2)),
            Err(SetError::BadSize(PictureError::TooLarge))
        );
        assert_eq!(set.get(id).map(|item| item.size), Some(SIZE));
    }

    #[test]
    fn step_numbers_show_only_while_they_are_switched_on() {
        let (mut set, ids) = filled(2);
        assert!(set.steps_on());
        assert_eq!(set.shown_step(ids[1]), Some(2));
        set.set_steps(false);
        assert_eq!(set.shown_step(ids[1]), None);
        assert_eq!(set.step_number(ids[1]), Some(2));
    }

    #[test]
    fn clearing_starts_over_but_keeps_the_switches_and_the_ids_moving() {
        let (mut set, ids) = filled(3);
        set.set_joined(true);
        set.set_steps(false);
        set.clear();
        assert!(set.is_empty() && set.is_joined() && !set.steps_on());
        let fresh = set.add(SIZE).unwrap();
        assert!(!ids.contains(&fresh));
    }
}

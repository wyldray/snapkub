//! Undo and redo as a line of documents. A document shares almost everything with its neighbours, so keeping many is cheap.

use std::collections::VecDeque;

use super::{Document, MAX_PLACED_PIXELS, pixels_of};

/// Each step costs a list of pointers (about 4 KB at the most) and the marks it changed, so 200 stay under a megabyte.
pub const MAX_UNDO_STEPS: usize = 200;

/// A document and the number it was given when it joined the line.
/// The number is how "nothing changed" is told: undoing back to the saved state brings its number back too.
#[derive(Clone, Debug)]
struct Entry {
    document: Document,
    revision: u64,
}

/// Where a drag stands. The line is not touched before it ends, because only then is it clear whether
/// it became a step at all.
#[derive(Clone, Debug)]
enum Drag {
    None,
    /// Started, and nothing has been changed yet.
    Begun,
    /// Something has changed. This is how it was before.
    Going(Entry),
}

#[derive(Clone, Debug)]
pub struct History {
    /// Oldest first.
    past: VecDeque<Entry>,
    present: Entry,
    /// Nearest first.
    future: Vec<Entry>,
    saved: Option<u64>,
    next_revision: u64,
    drag: Drag,
}

impl History {
    /// Starts clean: a picture that has just been captured has nothing to lose.
    pub fn new(document: Document) -> Self {
        Self {
            past: VecDeque::new(),
            present: Entry {
                document,
                revision: 0,
            },
            future: Vec::new(),
            saved: Some(0),
            next_revision: 1,
            drag: Drag::None,
        }
    }

    pub fn current(&self) -> &Document {
        &self.present.document
    }

    pub fn can_undo(&self) -> bool {
        matches!(self.drag, Drag::None) && !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        matches!(self.drag, Drag::None) && !self.future.is_empty()
    }

    /// Anything that was changed since the last copy or save and not changed back.
    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.present.revision)
    }

    /// Call after a copy or a save: closing after this needs no question. `revision` is what was
    /// written; people may have gone on since.
    pub fn mark_saved_as(&mut self, revision: u64) {
        self.saved = Some(revision);
    }

    /// What was written as `revision` is gone again, such as from the clipboard.
    pub fn forget_saved(&mut self, revision: u64) {
        self.saved.take_if(|saved| *saved == revision);
    }

    /// A number that only this very state of the picture has.
    pub fn revision(&self) -> u64 {
        self.present.revision
    }

    /// Makes `next` the current document. One that shows nothing new is no step.
    pub fn commit(&mut self, next: Document) {
        if next.looks_like(self.current()) {
            return;
        }
        let entry = self.numbered(next);
        let before = std::mem::replace(&mut self.present, entry);
        match self.drag {
            Drag::None => self.step_on_from(before),
            Drag::Begun => self.drag = Drag::Going(before),
            Drag::Going(_) => {}
        }
    }

    /// Makes `next` the current document as a part of the last step, for changes that people try one
    /// after the other. Not for use during a drag. Answers whether there still is such a step.
    pub fn amend(&mut self, next: Document) -> bool {
        let is_step = match self.past.back() {
            None => {
                self.commit(next);
                return true;
            }
            // Back where they began: that is no step.
            Some(before) if before.document.looks_like(&next) => {
                if let Some(before) = self.past.pop_back() {
                    self.present = before;
                }
                false
            }
            Some(_) if next.looks_like(self.current()) => return true,
            Some(_) => {
                self.present = self.numbered(next);
                true
            }
        };
        self.future.clear();
        is_step
    }

    /// What the picture was like before the last step.
    pub fn before_last(&self) -> Option<&Document> {
        self.past.back().map(|entry| &entry.document)
    }

    fn numbered(&mut self, document: Document) -> Entry {
        let revision = self.next_revision;
        self.next_revision = self.next_revision.saturating_add(1);
        Entry { document, revision }
    }

    /// Redo is forgotten, since it belonged to a different future.
    fn step_on_from(&mut self, before: Entry) {
        self.future.clear();
        self.past.push_back(before);
        if self.past.len() > MAX_UNDO_STEPS {
            self.past.pop_front();
        }
        while self.placed_pixels() > MAX_PLACED_PIXELS && self.past.pop_front().is_some() {}
    }

    /// What all pictures take that were put on this one, in any step.
    fn placed_pixels(&self) -> usize {
        let steps = self.past.iter().chain([&self.present]);
        pixels_of(steps.flat_map(|step| step.document.placed()))
    }

    /// From here until `end_drag`, every `commit` is part of one undo step.
    pub fn begin_drag(&mut self) {
        self.drag = Drag::Begun;
    }

    /// A drag that ended where it began is no step.
    pub fn end_drag(&mut self) {
        if let Drag::Going(before) = std::mem::replace(&mut self.drag, Drag::None) {
            if before.document.looks_like(self.current()) {
                self.present = before;
            } else {
                self.step_on_from(before);
            }
        }
    }

    /// The drag was abandoned (Esc): everything is as before it, undo and redo too.
    pub fn cancel_drag(&mut self) {
        if let Drag::Going(before) = std::mem::replace(&mut self.drag, Drag::None) {
            self.present = before;
        }
    }

    /// `false` when there is nothing to undo, or a drag is still going.
    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        let Some(before) = self.past.pop_back() else {
            return false;
        };
        let after = std::mem::replace(&mut self.present, before);
        self.future.push(after);
        true
    }

    /// `false` when there is nothing to redo, or a drag is still going.
    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        let Some(after) = self.future.pop() else {
            return false;
        };
        let before = std::mem::replace(&mut self.present, after);
        self.past.push_back(before);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::document::DocumentError;
    use crate::document::{Badge, DOWN, PicPoint, PicRect, Shape, Swatch};
    use crate::geometry::PxSize;
    use crate::picture::{Picture, Pixels};

    fn blank() -> Document {
        let size = PxSize::new(100, 100);
        Document::new(Picture::new(size, vec![0; 10_000]).unwrap())
    }

    fn with_step(d: &Document, x: f32) -> Document {
        let step = Shape::Step {
            at: PicPoint::new(x, 50.0),
            colour: Swatch::Orange,
            badge: Badge::Disc,
            aim: DOWN,
        };
        d.with_mark(step).unwrap().0
    }

    fn marks(h: &History) -> usize {
        h.current().marks().len()
    }

    #[test]
    fn undo_and_redo_walk_the_line_and_a_new_change_drops_redo() {
        let mut h = History::new(blank());
        assert!(!h.can_undo() && !h.can_redo() && !h.undo() && !h.redo());
        h.commit(with_step(h.current(), 10.0));
        h.commit(with_step(h.current(), 20.0));
        assert_eq!(marks(&h), 2);
        assert!(h.undo() && h.undo());
        assert_eq!(marks(&h), 0);
        assert!(h.can_redo());
        assert!(h.redo());
        assert_eq!(marks(&h), 1);
        h.commit(with_step(h.current(), 30.0));
        assert!(!h.can_redo());
        assert_eq!(marks(&h), 2);
    }

    #[test]
    fn the_oldest_steps_go_when_the_pictures_in_them_take_too_much() {
        struct Lent(PxSize, Arc<[u32]>);
        impl Pixels for Lent {
            fn size(&self) -> PxSize {
                self.0
            }
            fn argb(&self) -> &[u32] {
                &self.1
            }
        }
        // Forty million pixels, which exist only once.
        let size = PxSize::new(8_000, 5_000);
        let pixels: Arc<[u32]> = vec![0; 40_000_000].into();
        let large = || Picture::share(Arc::new(Lent(size, pixels.clone()))).unwrap();
        let all = PicRect::of_size(size);
        let place = |h: &mut History, picture: Picture| {
            let shape = h.current().picture_in_the_middle(all, picture);
            h.commit(h.current().with_mark(shape).unwrap().0);
        };
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        let first = large();
        place(&mut h, first.clone());
        // The same one again costs nothing.
        place(&mut h, first.clone());
        place(&mut h, large());
        let full = h.current().picture_in_the_middle(all, large());
        let refused = h.current().with_mark(full).unwrap_err();
        assert_eq!(refused, DocumentError::TooManyPixels);
        // Two go, so there is room for one more, but not for the steps that still had both.
        for _ in 0..2 {
            let id = h
                .current()
                .marks()
                .iter()
                .find_map(|mark| match &mark.shape {
                    Shape::Picture { picture, .. } if *picture == first => Some(mark.id),
                    _ => None,
                });
            h.commit(h.current().without_mark(id.unwrap()).unwrap());
        }
        place(&mut h, large());
        let mut steps = 0;
        while h.undo() {
            steps += 1;
            assert!(h.current().placed().all(|picture| *picture != first));
        }
        assert_eq!(steps, 1);
    }

    #[test]
    fn a_whole_drag_is_one_undo_step() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        let id = h.current().marks()[0].id;
        h.begin_drag();
        let base = h.current().clone();
        for step in 1..=30 {
            h.commit(base.with_moved(id, step as f32, 0.0).unwrap());
        }
        h.end_drag();
        let moved_to = |h: &History| h.current().marks()[0].shape.extent().left;
        assert_eq!(moved_to(&h), 40.0);
        assert!(h.undo());
        assert_eq!(moved_to(&h), 10.0);
        assert!(h.undo());
        assert_eq!(marks(&h), 0);
        assert!(h.redo() && h.redo());
        assert_eq!(moved_to(&h), 40.0);
    }

    #[test]
    fn what_people_try_one_after_the_other_is_one_step() {
        let mut h = History::new(blank());
        h.commit(with_step(&blank(), 10.0));
        let safe = h.revision();
        h.mark_saved_as(safe);
        h.commit(with_step(h.current(), 20.0));
        let one = h.current().without_mark(h.current().marks()[1].id).unwrap();
        h.amend(with_step(&one, 30.0));
        h.amend(with_step(&one, 40.0));
        assert_eq!(marks(&h), 2);
        assert!(h.is_dirty());
        assert!(h.undo());
        assert_eq!((marks(&h), h.revision()), (1, safe));
        assert!(h.redo());
        // Back to how it was before the first try: nothing to undo, and nothing to lose.
        h.amend(one);
        assert_eq!((marks(&h), h.is_dirty(), h.can_redo()), (1, false, false));
        assert!(h.undo() && !h.can_undo());
    }

    #[test]
    fn undo_is_refused_while_a_drag_is_going() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        h.begin_drag();
        assert!(!h.can_undo() && !h.undo());
        h.end_drag();
        assert!(h.undo());
    }

    #[test]
    fn a_cancelled_drag_leaves_undo_and_redo_as_they_were() {
        let mut h = History::new(blank());
        // The line is full, so one more step would push the oldest off it.
        for i in 0..MAX_UNDO_STEPS {
            h.commit(with_step(h.current(), i as f32 % 99.0));
        }
        assert!(h.undo());
        let revision = h.revision();
        h.begin_drag();
        h.commit(with_step(h.current(), 20.0));
        h.commit(with_step(h.current(), 30.0));
        h.cancel_drag();
        assert_eq!((h.revision(), marks(&h)), (revision, MAX_UNDO_STEPS - 1));
        assert!(h.redo());
        assert_eq!(marks(&h), MAX_UNDO_STEPS);
        h.begin_drag();
        h.commit(with_step(h.current(), 20.0));
        h.cancel_drag();
        let undone = std::iter::repeat_with(|| h.undo()).take_while(|did| *did);
        assert_eq!(undone.count(), MAX_UNDO_STEPS);
        assert_eq!(marks(&h), 0);
        // A drag that never changed anything cancels to nothing at all.
        h.begin_drag();
        h.cancel_drag();
        assert!(h.can_redo());
    }

    #[test]
    fn what_changes_nothing_is_no_step() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        h.commit(with_step(h.current(), 20.0));
        assert!(h.undo());
        let revision = h.revision();
        let id = h.current().marks()[0].id;
        let base = h.current().clone();
        h.commit(base.with_moved(id, 0.0, 0.0).unwrap());
        h.begin_drag();
        for dx in [5.0, 9.0, 0.0] {
            h.commit(base.with_moved(id, dx, 0.0).unwrap());
        }
        h.end_drag();
        assert_eq!(h.revision(), revision);
        assert!(h.redo());
        assert!(h.undo() && h.undo() && !h.undo());
    }

    #[test]
    fn nothing_changed_again_after_undoing_back_to_the_saved_state() {
        let mut h = History::new(blank());
        assert!(!h.is_dirty());
        h.commit(with_step(h.current(), 10.0));
        assert!(h.is_dirty());
        h.mark_saved_as(h.revision());
        assert!(!h.is_dirty());
        h.commit(with_step(h.current(), 20.0));
        assert!(h.is_dirty());
        assert!(h.undo());
        assert!(!h.is_dirty());
        assert!(h.undo());
        assert!(h.is_dirty());
        assert!(h.redo());
        assert!(!h.is_dirty());
    }

    #[test]
    fn a_saved_state_that_was_replaced_never_looks_clean() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        h.mark_saved_as(h.revision());
        assert!(h.undo());
        // A different change takes the place of the saved state in the line.
        h.commit(with_step(h.current(), 99.0));
        assert!(h.is_dirty());
        assert!(h.undo());
        assert!(h.is_dirty());
    }

    #[test]
    fn a_folded_drag_ends_clean_if_it_ends_where_it_was_saved() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        h.mark_saved_as(h.revision());
        let id = h.current().marks()[0].id;
        h.begin_drag();
        let base = h.current().clone();
        h.commit(base.with_moved(id, 5.0, 0.0).unwrap());
        h.end_drag();
        assert!(h.is_dirty());
        assert!(h.undo());
        assert!(!h.is_dirty());
    }

    #[test]
    fn the_line_has_a_cap_and_forgets_the_oldest() {
        let mut h = History::new(blank());
        for _ in 0..MAX_UNDO_STEPS + 20 {
            h.commit(with_step(h.current(), 10.0));
        }
        let mut undone = 0;
        while h.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO_STEPS);
        // The first state has fallen off the line, so it is no longer reachable and the saved flag cannot match it.
        assert!(h.is_dirty());
    }
}

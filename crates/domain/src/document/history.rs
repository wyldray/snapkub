//! Undo and redo as a line of documents. A document shares almost everything with its neighbours, so keeping many is cheap.

use std::collections::VecDeque;

use super::Document;

/// Each step costs a list of pointers (about 4 KB at the most) and the marks it changed, so 200 stay under a megabyte.
pub const MAX_UNDO_STEPS: usize = 200;

/// A document and the number it was given when it joined the line.
/// The number is how "nothing changed" is told: undoing back to the saved state brings its number back too.
#[derive(Clone, Debug)]
struct Entry {
    document: Document,
    revision: u64,
}

/// Where a drag stands, so that all its small changes become one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    None,
    /// Started, and nothing has been changed yet.
    Begun,
    /// The first change is on the undo line; later ones replace it.
    Folding,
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
        self.drag == Drag::None && !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.drag == Drag::None && !self.future.is_empty()
    }

    /// Anything that was changed since the last copy or save and not changed back.
    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.present.revision)
    }

    /// Call after a copy or a save: closing after this needs no question.
    pub fn mark_saved(&mut self) {
        self.mark_saved_as(self.present.revision);
    }

    /// For a save that took a while. `revision` is what was written; people may have gone on since.
    pub fn mark_saved_as(&mut self, revision: u64) {
        self.saved = Some(revision);
    }

    /// A number that only this very state of the picture has.
    pub fn revision(&self) -> u64 {
        self.present.revision
    }

    /// Makes `next` the current document. Redo is forgotten, since it belonged to a different future.
    pub fn commit(&mut self, next: Document) {
        let entry = self.entry(next);
        self.future.clear();
        if self.drag == Drag::Folding {
            self.present = entry;
            return;
        }
        let before = std::mem::replace(&mut self.present, entry);
        self.past.push_back(before);
        if self.past.len() > MAX_UNDO_STEPS {
            self.past.pop_front();
        }
        if self.drag == Drag::Begun {
            self.drag = Drag::Folding;
        }
    }

    /// From here until `end_drag`, every `commit` is part of one undo step.
    pub fn begin_drag(&mut self) {
        self.drag = Drag::Begun;
    }

    pub fn end_drag(&mut self) {
        self.drag = Drag::None;
    }

    /// The drag was abandoned (Esc): back to how things were before it, leaving nothing to redo.
    pub fn cancel_drag(&mut self) {
        if self.drag == Drag::Folding
            && let Some(before) = self.past.pop_back()
        {
            self.present = before;
        }
        self.drag = Drag::None;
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

    fn entry(&mut self, document: Document) -> Entry {
        let revision = self.next_revision;
        self.next_revision = self.next_revision.saturating_add(1);
        Entry { document, revision }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{PicPoint, Shape, Swatch};
    use crate::geometry::PxSize;
    use crate::picture::Picture;

    fn blank() -> Document {
        let size = PxSize::new(100, 100);
        Document::new(Picture::new(size, vec![0; 10_000]).unwrap())
    }

    fn with_step(d: &Document, x: f32) -> Document {
        let step = Shape::Step {
            at: PicPoint::new(x, 50.0),
            colour: Swatch::Orange,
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
    fn undo_is_refused_while_a_drag_is_going() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        h.begin_drag();
        assert!(!h.can_undo() && !h.undo());
        h.end_drag();
        assert!(h.undo());
    }

    #[test]
    fn a_cancelled_drag_leaves_no_step_and_nothing_to_redo() {
        let mut h = History::new(blank());
        h.commit(with_step(h.current(), 10.0));
        h.begin_drag();
        h.commit(with_step(h.current(), 20.0));
        h.commit(with_step(h.current(), 30.0));
        h.cancel_drag();
        assert_eq!(marks(&h), 1);
        assert!(!h.can_redo());
        assert!(h.undo());
        assert_eq!(marks(&h), 0);
        // A drag that never changed anything cancels to nothing at all.
        h.begin_drag();
        h.cancel_drag();
        assert_eq!(marks(&h), 0);
    }

    #[test]
    fn nothing_changed_again_after_undoing_back_to_the_saved_state() {
        let mut h = History::new(blank());
        assert!(!h.is_dirty());
        h.commit(with_step(h.current(), 10.0));
        assert!(h.is_dirty());
        h.mark_saved();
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
        h.mark_saved();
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
        h.mark_saved();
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

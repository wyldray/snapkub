//! Joins what people see while something scrolls into one long picture.
//!
//! Every row is taken at the last moment before it leaves the view at the top. By then pictures that load
//! late are there, and whatever hangs over the lower edge has let go of it.

mod frame;
mod sides;

use std::mem;

pub use self::frame::Frame;
use self::{
    frame::{Column, Found, Shift},
    sides::Sides,
};
use crate::{
    geometry::PxSize,
    picture::{Picture, PictureError},
};

/// Higher pictures than this do not open in every program.
pub const MOST_ROWS: i32 = 30_000;
/// Half of what a picture may have at most, so that there is room for a backdrop and for copies.
pub const MOST_PIXELS: usize = 50_000_000;

/// What the next look at the screen has to do with the picture so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing has moved.
    Same,
    /// So many rows further down.
    Down(i32),
    /// Back up, where everything is in the picture already.
    Up(i32),
    /// Nothing here was there before, so nobody knows how it belongs together.
    Lost,
}

/// Titles of pages are hardly ever higher than so many hundredths of the view.
const BELOW_TITLE: i32 = 15;

pub struct LongPicture {
    first: Picture,
    /// The rows that have left the view, in pieces.
    gone: Vec<Vec<u32>>,
    gone_rows: i32,
    last: Frame,
    /// The first row of `last` that has not been taken yet.
    from: i32,
    /// Above this row something stands still, such as the title of a window.
    title: i32,
    /// Where something at the lower edge stands still.
    foot: i32,
    columns: Vec<Column>,
}

impl LongPicture {
    pub fn new(first: Frame) -> Self {
        Self {
            first: first.picture().clone(),
            gone: Vec::new(),
            gone_rows: 0,
            from: 0,
            title: 0,
            foot: first.height(),
            columns: vec![Column::default(); first.picture().size().w.max(0) as usize],
            last: first,
        }
    }

    /// How high the picture would be if this were the end.
    pub fn height(&self) -> i32 {
        self.gone_rows + self.last.height() - self.from
    }

    /// Another view might be too much.
    pub fn is_full(&self) -> bool {
        let size = self.last.picture().size();
        let rows = self.height() + size.h;
        let pixels = PxSize::new(size.w, rows).area();
        rows > MOST_ROWS || pixels.is_none_or(|pixels| pixels > MOST_PIXELS)
    }

    /// How high the part is that really moves.
    pub fn view(&self) -> i32 {
        (self.foot - self.title).max(1)
    }

    /// How this view follows from the last one, for `join`. Changes nothing.
    pub fn link(&self, now: &Frame) -> Link {
        Link(now.since(&self.last, self.title..self.foot))
    }

    /// What `add` would say. Changes nothing.
    pub fn look(&self, now: &Frame) -> Step {
        self.link(now).step()
    }

    /// Goes on with what people see now.
    pub fn add(&mut self, now: Frame) -> Step {
        let link = self.link(&now);
        let step = link.step();
        self.join(now, link);
        step
    }

    /// The same as `add` without comparing again. The link must be the one between the last view and
    /// this one.
    pub fn join(&mut self, now: Frame, link: Link) {
        match link.0 {
            // It may show more than before, such as a picture that has come in since.
            Found::Same => self.last = now,
            Found::Moved(shift) if shift.by > 0 => self.go_down(now, &shift),
            Found::Moved(_) | Found::Nothing => {}
        }
    }

    fn go_down(&mut self, now: Frame, shift: &Shift) {
        // A title that shines through is hard to tell from what scrolls under it, so the seam lies well
        // below. Not further than it has to: what comes in late is there in the later view.
        let body = &shift.body;
        let below = (now.height() * BELOW_TITLE / 100).min((body.end - body.start) / 2);
        let until = (shift.by + body.start + below).max(self.from);
        self.take(until);
        self.title = body.start;
        self.from = until - shift.by;
        self.foot = shift.foot;
        for (all, column) in self.columns.iter_mut().zip(&shift.columns) {
            all.moved = all.moved.saturating_add(column.moved);
            all.fixed = all.fixed.saturating_add(column.fixed);
        }
        self.last = now;
    }

    /// The rows of the last view above `until` will not be seen again.
    fn take(&mut self, until: i32) {
        if until > self.from {
            let w = self.last.picture().size().w;
            let rows = (self.from * w) as usize..(until * w) as usize;
            if let Some(rows) = self.last.picture().argb().get(rows) {
                self.gone.push(rows.to_vec());
                self.gone_rows += until - self.from;
            }
        }
    }

    pub fn finish(mut self) -> Result<Picture, PictureError> {
        if self.gone.is_empty() {
            return Ok(self.last.picture().clone());
        }
        let size = PxSize::new(self.last.picture().size().w, self.height());
        self.take(self.last.height());
        let mut pixels = Vec::with_capacity(crate::picture::checked_area(size)?);
        for rows in mem::take(&mut self.gone) {
            pixels.extend(rows);
        }
        let sides = Sides {
            columns: &self.columns,
            first: &self.first,
            last: self.last.picture(),
            foot: self.foot,
        };
        sides.quiet(&mut pixels);
        Picture::new(size, pixels)
    }
}

/// How a view follows from the one before it. Finding out takes long, so it is worth keeping.
pub struct Link(Found);

impl Link {
    pub fn step(&self) -> Step {
        match &self.0 {
            Found::Same => Step::Same,
            Found::Moved(shift) if shift.by > 0 => Step::Down(shift.by),
            Found::Moved(shift) => Step::Up(-shift.by),
            Found::Nothing => Step::Lost,
        }
    }
}

#[cfg(test)]
mod tests;

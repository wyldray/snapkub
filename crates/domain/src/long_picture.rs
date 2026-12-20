//! Joins what people see while something scrolls into one long picture.
//!
//! Every row is taken at the last moment before it leaves the view at the top. By then pictures that load
//! late are there, and whatever hangs over the lower edge has let go of it.

mod frame;

use std::mem;

pub use self::frame::Frame;
use self::frame::{Column, Found, Shift};
use crate::{
    geometry::PxSize,
    picture::{Picture, PictureError},
};

/// Higher pictures than this do not open in every program.
pub const MOST_ROWS: i32 = 30_000;
/// Half of what a picture may have at most, so that there is room for a backdrop and for copies.
pub const MOST_PIXELS: usize = 50_000_000;
/// Something at the side that is narrower than this is not worth a patch.
const NARROWEST_SIDE: usize = 4;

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

pub struct LongPicture {
    first: Picture,
    /// The rows that have left the view, in pieces.
    gone: Vec<Vec<u32>>,
    gone_rows: i32,
    last: Frame,
    /// The first row of `last` that has not been taken yet.
    from: i32,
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
        (self.foot - self.from).max(1)
    }

    /// What `add` would say. Changes nothing.
    pub fn look(&self, now: &Frame) -> Step {
        step(&now.since(&self.last))
    }

    /// Goes on with what people see now.
    pub fn add(&mut self, now: Frame) -> Step {
        let found = now.since(&self.last);
        let step = step(&found);
        match found {
            // It may show more than before, such as a picture that has come in since.
            Found::Same => self.last = now,
            Found::Moved(shift) if shift.by > 0 => self.go_down(now, &shift),
            Found::Moved(_) | Found::Nothing => {}
        }
        step
    }

    fn go_down(&mut self, now: Frame, shift: &Shift) {
        let until = (shift.by + shift.body.start).max(self.from);
        self.take(until);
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
        self.quiet_sides(&mut pixels);
        Picture::new(size, pixels)
    }

    /// What stands still beside the part that moves, such as a list of chats or the scroll bar, would be
    /// there again and again in slices. It is there once, at the top, and then only its ground.
    fn quiet_sides(&self, pixels: &mut [u32]) {
        let width = self.columns.len();
        let moves = |column: &Column| column.moves();
        let Some(left) = self.columns.iter().position(moves) else {
            return;
        };
        let right = self
            .columns
            .iter()
            .rposition(moves)
            .map_or(width, |x| x + 1);
        let height = pixels.len() / width.max(1);
        let top = self.foot.max(0) as usize;
        let foot = height.saturating_sub((self.last.height() - self.foot).max(0) as usize);
        for side in [0..left, right..width] {
            let fixed = self.columns[side.clone()].iter().filter(|c| c.is_fixed());
            if fixed.count() < NARROWEST_SIDE {
                continue;
            }
            for x in side {
                let ground = self.ground(x);
                let first = self.first.argb().iter().skip(x).step_by(width);
                let rows = pixels.iter_mut().skip(x).step_by(width).take(foot);
                let there = first.copied().take(top).chain(std::iter::repeat(ground));
                for (pixel, colour) in rows.zip(there) {
                    *pixel = colour;
                }
            }
        }
    }

    /// The colour that a column has most often.
    fn ground(&self, x: usize) -> u32 {
        let column = self.first.argb().iter().skip(x).step_by(self.columns.len());
        let mut colours: Vec<u32> = column.copied().collect();
        colours.sort_unstable();
        let runs = colours.chunk_by(|a, b| a == b);
        let longest = runs.max_by_key(|run| run.len());
        longest.and_then(|run| run.first()).copied().unwrap_or(0)
    }
}

fn step(found: &Found) -> Step {
    match found {
        Found::Same => Step::Same,
        Found::Moved(shift) if shift.by > 0 => Step::Down(shift.by),
        Found::Moved(shift) => Step::Up(-shift.by),
        Found::Nothing => Step::Lost,
    }
}

#[cfg(test)]
mod tests;

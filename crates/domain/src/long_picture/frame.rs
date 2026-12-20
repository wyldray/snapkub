//! What people saw at one moment, and how far it has moved since an earlier one.

use std::ops::Range;

use crate::picture::Picture;

/// Every row is known by what is in so many pieces of it, so that a part of the row that stands still does
/// not hide that the rest has moved.
const STRIPS: usize = 16;
/// Narrower pieces than this look the same too often.
const NARROWEST: usize = 24;
/// What is there more often than this says nothing about how far it has moved.
const COMMON: usize = 8;
/// So many distances are looked at closely, the likeliest first.
const TRIES: usize = 3;
/// So many rows have to have moved along, or it could be chance.
const LEAST_ROWS: i32 = 12;
/// Of the pieces of rows, so many in a hundred may look different although nothing has moved: something
/// blinks or plays.
const RESTLESS: usize = 8;
/// A row with fewer odd pixels than this is as good as one without.
const ODD: u32 = 3;

pub struct Frame {
    picture: Picture,
    strips: usize,
    /// One for each piece of each row. Odd for pieces that have more than one colour.
    marks: Vec<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Found {
    Same,
    Moved(Shift),
    Nothing,
}

/// What was at row `y + by` is at row `y` now.
#[derive(Debug, PartialEq)]
pub struct Shift {
    /// Never zero, and negative when people went back up.
    pub by: i32,
    /// The rows of the later frame that have moved along. Above them stands what does not move, such as
    /// the title of a window.
    pub body: Range<i32>,
    /// From this row on, something at the lower edge stands still. The height, if nothing does.
    pub foot: i32,
    pub columns: Vec<Column>,
}

/// In how many rows this column of pixels has moved along, and in how many it stood still.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub moved: u32,
    pub fixed: u32,
}

impl Column {
    pub fn moves(self) -> bool {
        self.moved > self.fixed
    }

    pub fn is_fixed(self) -> bool {
        self.fixed > self.moved
    }
}

/// What a pixel says about a move: it was drawn anew as the move would have it, it stayed although the
/// move would change it, or it did neither.
#[derive(Clone, Copy, PartialEq)]
enum Witness {
    Moved,
    Fixed,
    Odd,
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Moved,
    Fixed,
    Odd,
    Silent,
}

impl Frame {
    pub fn new(picture: Picture) -> Self {
        let width = picture.size().w.max(1) as usize;
        let strips = (width / NARROWEST).clamp(1, STRIPS);
        let mut marks = Vec::with_capacity(strips * picture.size().h.max(0) as usize);
        for row in picture.argb().chunks_exact(width) {
            marks.extend((0..strips).map(|k| {
                let piece = &row[k * width / strips..(k + 1) * width / strips];
                mark(piece, k as u64 + 1)
            }));
        }
        Self {
            picture,
            strips,
            marks,
        }
    }

    pub fn picture(&self) -> &Picture {
        &self.picture
    }

    pub fn height(&self) -> i32 {
        self.picture.size().h
    }

    /// How this frame follows from an earlier one.
    pub fn since(&self, before: &Self) -> Found {
        if self.picture.size() != before.picture.size() {
            return Found::Nothing;
        }
        let pairs = || self.marks.iter().zip(&before.marks);
        let changed = pairs().filter(|(a, b)| a != b).count();
        if changed == 0 {
            return Found::Same;
        }
        let found = self.likely_moves(before).into_iter().find_map(|by| {
            if by > 0 {
                self.check(before, by)
            } else {
                // Seen from the other side, people went down.
                let back = before.check(self, -by)?;
                Some(Shift { by, ..back })
            }
        });
        if let Some(shift) = found {
            return Found::Moved(shift);
        }
        let telling = pairs().filter(|(a, b)| (*a | *b) & 1 == 1).count();
        if changed * 100 <= telling * RESTLESS {
            Found::Same
        } else {
            Found::Nothing
        }
    }

    /// Distances that many pieces agree on, the likeliest first. Only what has changed has a vote, so what
    /// stands still does not count.
    fn likely_moves(&self, before: &Self) -> Vec<i32> {
        let strips = self.strips;
        let mut there: Vec<(u64, i32)> = (before.marks.iter().enumerate())
            .filter(|(_, mark)| **mark & 1 == 1)
            .map(|(i, mark)| (*mark, (i / strips) as i32))
            .collect();
        there.sort_unstable();
        let height = self.height();
        let mut votes = vec![0u32; 2 * height as usize];
        for (i, (mark, old)) in self.marks.iter().zip(&before.marks).enumerate() {
            if mark == old || mark & 1 == 0 {
                continue;
            }
            let first = there.partition_point(|(m, _)| m < mark);
            let alike = there[first..].iter().take_while(|(m, _)| m == mark);
            let rows: Vec<i32> = alike.take(COMMON + 1).map(|(_, y)| *y).collect();
            if rows.len() > COMMON {
                continue;
            }
            for y in rows {
                let at = y - (i / strips) as i32 + height;
                if let Some(vote) = votes.get_mut(at as usize) {
                    *vote += 1;
                }
            }
        }
        let mut best = Vec::with_capacity(TRIES);
        for _ in 0..TRIES {
            let most = votes.iter().enumerate().max_by_key(|(_, v)| **v);
            let Some((at, _)) = most.filter(|(_, v)| **v > 0) else {
                break;
            };
            votes[at] = 0;
            let by = at as i32 - height;
            if by != 0 {
                best.push(by);
            }
        }
        best
    }

    /// Looks at every pixel, whether it has moved up by this much.
    fn check(&self, before: &Self, by: i32) -> Option<Shift> {
        let width = self.picture.size().w as usize;
        let overlap = (self.height() - by).max(0) as usize;
        // Only the columns in which anything moves: a list at the side that stays does not matter.
        let mut moves = vec![false; width];
        self.each_pixel(before, by, |_, x, witness| {
            moves[x] |= witness == Witness::Moved
        });
        // In the order of `Witness`.
        let mut counts = vec![[0u32; 3]; overlap];
        self.each_pixel(before, by, |y, x, witness| {
            if moves[x] {
                counts[y][witness as usize] += 1;
            }
        });
        let rows: Vec<Row> = counts
            .iter()
            .map(|[moved, fixed, odd]| match () {
                () if fixed.max(odd) < &ODD && moved > &0 => Row::Moved,
                () if fixed.max(odd) < &ODD => Row::Silent,
                () if fixed >= odd => Row::Fixed,
                () => Row::Odd,
            })
            .collect();
        let body = longest_run(&rows)?;
        let moved = rows[body.clone()]
            .iter()
            .filter(|r| **r == Row::Moved)
            .count();
        let telling = rows.iter().filter(|r| **r != Row::Silent).count();
        if (moved as i32) < LEAST_ROWS || moved * 4 < telling {
            return None;
        }
        let below = rows[body.end..].iter().position(|r| *r == Row::Fixed);
        let foot = below.map_or(self.height(), |y| (body.end + y) as i32 + by);
        // What stands above or below the body says nothing about its sides.
        let mut columns = vec![Column::default(); width];
        self.each_pixel(before, by, |y, x, witness| match witness {
            Witness::Moved if body.contains(&y) => columns[x].moved += 1,
            Witness::Fixed if body.contains(&y) => columns[x].fixed += 1,
            _ => {}
        });
        Some(Shift {
            by,
            body: body.start as i32..body.end as i32,
            foot,
            columns,
        })
    }

    fn each_pixel(&self, before: &Self, by: i32, mut tell: impl FnMut(usize, usize, Witness)) {
        for y in 0..self.height() - by {
            let now = self.picture.row(y);
            let (here, there) = (before.picture.row(y), before.picture.row(y + by));
            for (x, ((now, here), there)) in now.iter().zip(here).zip(there).enumerate() {
                let witness = match (now == there, now == here) {
                    (true, false) => Witness::Moved,
                    (false, true) => Witness::Fixed,
                    (false, false) => Witness::Odd,
                    (true, true) => continue,
                };
                tell(y as usize, x, witness);
            }
        }
    }
}

/// The stretch with the most rows that moved, and few others between them.
fn longest_run(rows: &[Row]) -> Option<Range<usize>> {
    let (mut best, mut most) = (None, 0);
    let (mut start, mut sum) = (0, 0);
    for (y, row) in rows.iter().enumerate() {
        match row {
            Row::Moved => {
                if sum <= 0 {
                    (start, sum) = (y, 0);
                }
                sum += 1;
                if sum > most {
                    (best, most) = (Some(start..y + 1), sum);
                }
            }
            Row::Fixed | Row::Odd => sum -= 1,
            Row::Silent => {}
        }
    }
    best
}

/// Pieces that look the same have the same mark, and others hardly ever. What sees the screen leaves
/// nothing useful in the highest byte of a pixel.
fn mark(piece: &[u32], seed: u64) -> u64 {
    const MIX: u64 = 0x517c_c1b7_2722_0a95;
    let colour = |pixel: &u32| pixel & 0x00ff_ffff;
    let first = piece.first().map_or(0, colour);
    let (mut hash, mut is_plain) = (seed, true);
    for pixel in piece {
        let colour = colour(pixel);
        is_plain &= colour == first;
        hash = (hash.rotate_left(5) ^ u64::from(colour)).wrapping_mul(MIX);
    }
    hash & !1 | u64::from(!is_plain)
}

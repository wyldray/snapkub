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
const LEAST_ROWS: usize = 12;
/// At least one in so many rows that say anything has to have moved along.
const LEAST_SHARE: usize = 8;
/// Of the rows that would have moved, so many in a hundred may look different although nothing has:
/// something plays there, or a picture has come in.
const RESTLESS: usize = 70;
/// Where the part begins and ends that moves, so many rows that do neither weigh as much as one that
/// moved: a picture has come in between them.
const VAGUE: i32 = 4;
/// Where lines of text look much alike, some rows of them match in the wrong place too, but never all.
/// Between so many rows that match there may be one that does not.
const CLEAN: usize = 5;
/// What goes its own way at the right is at most one in so many columns.
const WIDEST_SIDE: usize = 4;
/// A row with fewer odd pixels than this is as good as one without.
const ODD: u32 = 3;
/// For mixing bits.
const MIX: u64 = 0x517c_c1b7_2722_0a95;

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

/// How many rows moved along, of those that say anything.
#[derive(Clone, Copy)]
struct Share {
    moved: usize,
    telling: usize,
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

    /// The same for frames that look the same, and hardly ever for others.
    pub fn print(&self) -> u64 {
        let mix = |all: u64, mark: &u64| (all.rotate_left(7) ^ mark).wrapping_mul(MIX);
        self.marks.iter().fold(0, mix)
    }

    /// How this frame follows from an earlier one. Only the rows in `body` can have moved, as far as
    /// anybody knows.
    pub fn since(&self, before: &Self, body: Range<i32>) -> Found {
        if self.picture.size() != before.picture.size() {
            return Found::Nothing;
        }
        if self.marks == before.marks {
            return Found::Same;
        }
        let mut best: Option<(Shift, Share)> = None;
        for by in self.likely_moves(before) {
            let found = if by > 0 {
                self.check(before, by)
            } else {
                // Seen from the other side, people went down.
                let back = before.check(self, -by);
                back.map(|(shift, share)| (Shift { by, ..shift }, share))
            };
            let Some((shift, share)) = found else {
                continue;
            };
            let is_sure = share.moved * 2 > share.telling;
            if best.as_ref().is_none_or(|(_, b)| share.moved > b.moved) {
                best = Some((shift, share));
            }
            if is_sure {
                break;
            }
        }
        match best {
            Some((shift, _)) => Found::Moved(shift),
            None if self.stands_still(before, &body) => Found::Same,
            None => Found::Nothing,
        }
    }

    /// Whether enough of the rows that could have moved are what they were. What never changes, such as a
    /// list at the side, has no say in this.
    fn stands_still(&self, before: &Self, body: &Range<i32>) -> bool {
        let strips = self.strips;
        let end = (body.end.max(0) as usize * strips).min(self.marks.len());
        let range = (body.start.max(0) as usize * strips).min(end)..end;
        let rows = || {
            let now = self.marks[range.clone()].chunks_exact(strips);
            now.zip(before.marks[range.clone()].chunks_exact(strips))
        };
        let mut is_lively = vec![false; strips];
        for (now, old) in rows() {
            for (lively, (a, b)) in is_lively.iter_mut().zip(now.iter().zip(old)) {
                *lively |= a != b;
            }
        }
        let (mut telling, mut changed) = (0, 0);
        for (now, old) in rows() {
            let pieces = now.iter().zip(old).zip(&is_lively);
            let (mut same, mut other) = (0, 0);
            for ((a, b), _) in pieces.filter(|(_, is_lively)| **is_lively) {
                other += usize::from(a != b);
                same += usize::from(a == b && a & 1 == 1);
            }
            telling += usize::from(same + other > 0);
            changed += usize::from(other > same);
        }
        changed * 100 <= telling * RESTLESS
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
    fn check(&self, before: &Self, by: i32) -> Option<(Shift, Share)> {
        let width = self.picture.size().w as usize;
        let overlap = (self.height() - by).max(0) as usize;
        // Only the columns in which anything moves: a list at the side that stays does not matter.
        let mut moves = vec![false; width];
        self.each_pixel(before, by, |_, x, witness| {
            moves[x] |= witness == Witness::Moved
        });
        let count = |moves: &[bool]| {
            // In the order of `Witness`.
            let mut counts = vec![[0u32; 3]; overlap];
            self.each_pixel(before, by, |y, x, witness| {
                if moves[x] {
                    counts[y][witness as usize] += 1;
                }
            });
            counts
        };
        let all = count(&moves);
        let side = width - width / WIDEST_SIDE;
        let edge = self.other_side(before, by, side, &all);
        let counts = if edge < width {
            moves[edge..].fill(false);
            count(&moves)
        } else {
            all
        };
        let rows: Vec<Row> = counts
            .iter()
            .map(|[moved, fixed, odd]| match () {
                () if fixed.max(odd) < &ODD && moved > &0 => Row::Moved,
                () if fixed.max(odd) < &ODD => Row::Silent,
                () if fixed >= odd => Row::Fixed,
                () => Row::Odd,
            })
            .collect();
        let proof = &rows[longest_run(&rows, 1)?];
        let moved = proof.iter().filter(|r| **r == Row::Moved).count();
        let is_telling = |row: &&Row| **row != Row::Silent;
        let others = proof.iter().filter(is_telling).count() - moved;
        let telling = rows.iter().filter(is_telling).count();
        if moved < LEAST_ROWS || others * CLEAN > moved || moved * LEAST_SHARE < telling {
            return None;
        }
        let body = longest_run(&rows, VAGUE)?;
        let below = rows[body.end..].iter().position(|r| *r == Row::Fixed);
        let foot = below.map_or(self.height(), |y| (body.end + y) as i32 + by);
        // What stands above or below the body says nothing about its sides.
        let mut columns = vec![Column::default(); width];
        self.each_pixel(before, by, |y, x, witness| match witness {
            Witness::Moved if body.contains(&y) => columns[x].moved += 1,
            Witness::Fixed if body.contains(&y) => columns[x].fixed += 1,
            Witness::Odd if x >= edge => columns[x].fixed += 1,
            _ => {}
        });
        let shift = Shift {
            by,
            body: body.start as i32..body.end as i32,
            foot,
            columns,
        };
        Some((shift, Share { moved, telling }))
    }

    /// At the right, a scroll bar or a small map of the whole page goes its own way. Gives the first
    /// column of that, or else the width. `counts` are the witnesses in each row, and what the columns
    /// before `side` say is taken as true.
    fn other_side(&self, before: &Self, by: i32, side: usize, counts: &[[u32; 3]]) -> usize {
        let width = self.picture.size().w as usize;
        let mut against = vec![0i32; width];
        let mut within = vec![0u32; counts.len()];
        self.each_pixel(before, by, |y, x, witness| {
            within[y] += u32::from(x >= side && witness != Witness::Moved);
        });
        self.each_pixel(before, by, |y, x, witness| {
            let [_, fixed, odd] = counts[y];
            if x >= side && fixed + odd < within[y] + ODD {
                against[x] += if witness == Witness::Moved { -1 } else { 1 };
            }
        });
        let (mut edge, mut most, mut sum) = (width, 0, 0);
        for x in (side..width).rev() {
            sum += against[x];
            if sum > most {
                (edge, most) = (x, sum);
            }
        }
        edge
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

/// The stretch with the most rows that moved, and few others between them. Of those that do neither, so
/// many count as one.
fn longest_run(rows: &[Row], vague: i32) -> Option<Range<usize>> {
    let (mut best, mut most) = (None, 0);
    let (mut start, mut sum) = (0, 0);
    for (y, row) in rows.iter().enumerate() {
        match row {
            Row::Moved => {
                if sum <= 0 {
                    (start, sum) = (y, 0);
                }
                sum += vague;
                if sum > most {
                    (best, most) = (Some(start..y + 1), sum);
                }
            }
            Row::Fixed => sum -= vague,
            Row::Odd => sum -= 1,
            Row::Silent => {}
        }
    }
    best
}

/// Pieces that look the same have the same mark, and others hardly ever. What sees the screen leaves
/// nothing useful in the highest byte of a pixel.
fn mark(piece: &[u32], seed: u64) -> u64 {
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

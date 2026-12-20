//! What stands still beside the part that moves, such as a list of chats or the scroll bar. In a long
//! picture it would be there again and again in slices.

use std::ops::Range;

use super::frame::Column;
use crate::picture::Picture;

/// Fewer columns that stand still are a chance, or the edge of a window.
const NARROWEST: usize = 8;
/// Neighbours whose colours differ by no more than this belong to the same thing.
const ALIKE: u32 = 48;

pub struct Sides<'a> {
    pub columns: &'a [Column],
    pub first: &'a Picture,
    pub last: &'a Picture,
    /// The row of the view where something at the lower edge stands still.
    pub foot: i32,
}

impl Sides<'_> {
    /// Leaves them there once, at the top. Below that there is only their ground.
    pub fn quiet(&self, pixels: &mut [u32]) {
        let width = self.columns.len();
        let moves = |column: &Column| column.moves();
        let (Some(left), Some(last)) = (
            self.columns.iter().position(moves),
            self.columns.iter().rposition(moves),
        ) else {
            return;
        };
        // Each with its column next to the part that moves, and the column of that part.
        let sides = [
            (0..left, left.wrapping_sub(1), left),
            (last + 1..width, last + 1, last),
        ];
        for (side, edge, beside) in sides {
            let fixed = self.columns[side.clone()].iter().filter(|c| c.is_fixed());
            if fixed.count() >= NARROWEST {
                self.quiet_side(pixels, &side, edge, beside);
            }
        }
    }

    fn quiet_side(&self, pixels: &mut [u32], side: &Range<usize>, edge: usize, beside: usize) {
        let width = self.columns.len();
        let height = pixels.len() / width;
        let (view, foot) = (self.last.size().h as usize, self.foot.max(0) as usize);
        let grounds: Vec<u32> = side.clone().map(|x| self.ground(x)).collect();
        let first = self.first.argb();
        for y in 0..height.saturating_sub(view.saturating_sub(foot)) {
            let row = &mut pixels[y * width..][side.clone()];
            if y < foot {
                row.copy_from_slice(&first[y * width..][side.clone()]);
            } else {
                row.copy_from_slice(&grounds);
            }
        }
        // What floats over both is whole in the last view only.
        let flood = |view: &Picture| self.floating(view, side, &grounds, edge, beside);
        for i in flood(self.first) {
            pixels[i] = grounds[i % width - side.start];
        }
        let above = (height - view) * width;
        for i in flood(self.last) {
            pixels[above + i] = self.last.argb()[i];
        }
    }

    /// The pixels at this side of something that floats over the page and lies half on the part that
    /// moves, such as the button for a chat. It is looked for in the lower half, where such things are.
    fn floating(
        &self,
        view: &Picture,
        side: &Range<usize>,
        grounds: &[u32],
        edge: usize,
        beside: usize,
    ) -> Vec<usize> {
        let width = self.columns.len();
        let pixels = view.argb();
        let rows = view.size().h as usize / 2..(self.foot.max(0) as usize);
        let stands_out = |x: usize, y: usize| pixels[y * width + x] != grounds[x - side.start];
        let mut seen = vec![false; pixels.len()];
        let mut next: Vec<(usize, usize)> = rows
            .clone()
            .filter(|y| stands_out(edge, *y))
            .filter(|y| are_alike(pixels[y * width + edge], pixels[y * width + beside]))
            .map(|y| (edge, y))
            .collect();
        let mut found = Vec::new();
        while let Some((x, y)) = next.pop() {
            let i = y * width + x;
            if seen[i] || !stands_out(x, y) {
                continue;
            }
            seen[i] = true;
            found.push(i);
            let around = [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ];
            let is_inside = |(x, y): &(usize, usize)| side.contains(x) && rows.contains(y);
            next.extend(around.into_iter().filter(is_inside));
        }
        found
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

fn are_alike(a: u32, b: u32) -> bool {
    let apart = |shift: u32| (a >> shift & 0xff).abs_diff(b >> shift & 0xff);
    apart(0) + apart(8) + apart(16) <= ALIKE
}

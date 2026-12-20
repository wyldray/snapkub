//! Sharing the work on a bitmap between a few threads, row by row.

use std::{sync::Mutex, thread};

/// Below this many pixels, starting more threads costs more than it saves.
const WORTH_SHARING: usize = 60_000;
const MOST_THREADS: usize = 4;

/// Calls `make` with the number and the pixels of every row of `out`, each `w` pixels wide.
pub fn each_row(out: &mut [u32], w: usize, make: impl Fn(usize, &mut [u32]) + Sync) {
    if w == 0 {
        return;
    }
    let workers = if out.len() < WORTH_SHARING {
        1
    } else {
        thread::available_parallelism().map_or(1, |n| n.get().min(MOST_THREADS))
    };
    let part = (out.len() / w).div_ceil(workers).max(1);
    let run = |from: usize, rows: &mut [u32]| {
        for (i, row) in rows.chunks_exact_mut(w).enumerate() {
            make(from + i, row);
        }
    };
    // Everybody takes the next part that is left, so a thread that Windows does not give us only
    // makes it slower.
    let parts = Mutex::new(out.chunks_mut(part * w).enumerate());
    let next = || parts.lock().ok().and_then(|mut parts| parts.next());
    let work = || {
        while let Some((i, rows)) = next() {
            run(i * part, rows);
        }
    };
    thread::scope(|scope| {
        for _ in 1..workers {
            let _ = thread::Builder::new().spawn_scoped(scope, work);
        }
        work();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_made_once_with_its_own_number() {
        for (w, h) in [(3, 2), (300, 401), (70_000, 3), (5, 0)] {
            let mut out = vec![0; w * h];
            each_row(&mut out, w, |y, row| {
                row.iter_mut().for_each(|p| *p += y as u32 + 1)
            });
            let right = |(i, p): (usize, &u32)| *p == (i / w) as u32 + 1;
            assert!(out.iter().enumerate().all(right), "{w} x {h}");
        }
    }
}

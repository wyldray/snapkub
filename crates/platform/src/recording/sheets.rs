//! The memory that pictures travel in on their way to the encoder.
//!
//! There are a few sheets and never more. When the encoder still holds all of them, a picture is left
//! out instead of waiting in line, so a slow computer costs smoothness and not memory.

use std::{
    ptr::NonNull,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER},
        Media::MediaFoundation::{IMFMediaBuffer, IMFMediaBuffer_Impl},
    },
    core::{Result, implement},
};

/// Encoders read many bytes at once, and do that best from here on.
#[repr(align(64))]
#[derive(Clone, Copy)]
struct Block {
    _bytes: [u8; 64],
}

/// Zeroed memory for one picture.
struct Sheet {
    blocks: NonNull<[Block]>,
    bytes: usize,
}

// SAFETY: plain memory that belongs to this value alone.
unsafe impl Send for Sheet {}
// SAFETY: shared access only copies the pointer. Who may follow it is said at `Loan`.
unsafe impl Sync for Sheet {}

impl Sheet {
    fn new(bytes: usize) -> Option<Self> {
        let count = bytes.div_ceil(size_of::<Block>());
        let mut blocks = Vec::new();
        blocks.try_reserve_exact(count).ok()?;
        blocks.resize(count, Block { _bytes: [0; 64] });
        let blocks = NonNull::from(Box::leak(blocks.into_boxed_slice()));
        Some(Self { blocks, bytes })
    }

    fn start(&self) -> *mut u8 {
        self.blocks.cast().as_ptr()
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: it came from a box in `new`, and this is the only place that takes it back.
        drop(unsafe { Box::from_raw(self.blocks.as_ptr()) });
    }
}

/// Where the sheets lie that nobody uses.
pub(super) struct Shelf(Arc<Mutex<Vec<Sheet>>>);

impl Shelf {
    /// `None` when there is not enough memory.
    pub(super) fn new(sheets: usize, bytes: usize) -> Option<Self> {
        let sheets = (0..sheets).map(|_| Sheet::new(bytes));
        let sheets = sheets.collect::<Option<Vec<_>>>()?;
        Some(Self(Arc::new(Mutex::new(sheets))))
    }

    /// `None` while the encoder has them all.
    pub(super) fn take(&self) -> Option<Blank> {
        let sheet = lock(&self.0).pop()?;
        Some(Blank(Loan {
            sheet: Some(sheet),
            home: self.0.clone(),
        }))
    }

    /// How many the encoder does not have.
    #[cfg(test)]
    pub(super) fn left(&self) -> usize {
        lock(&self.0).len()
    }
}

fn lock(sheets: &Mutex<Vec<Sheet>>) -> std::sync::MutexGuard<'_, Vec<Sheet>> {
    // Taking one out or putting one back cannot stop halfway.
    sheets.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Goes back to the shelf by itself, whoever is the last to let go of it.
struct Loan {
    sheet: Option<Sheet>,
    home: Arc<Mutex<Vec<Sheet>>>,
}

impl Drop for Loan {
    fn drop(&mut self) {
        if let Some(sheet) = self.sheet.take() {
            lock(&self.home).push(sheet);
        }
    }
}

/// A sheet that is still ours alone to write on.
pub(super) struct Blank(Loan);

impl Blank {
    pub(super) fn bytes(&mut self) -> &mut [u8] {
        match &self.0.sheet {
            // SAFETY: the memory is this long, zeroed when it was made, and `&mut self` makes this
            // the only access: Windows sees it only after `hand_over`, which takes `self`.
            Some(sheet) => unsafe { std::slice::from_raw_parts_mut(sheet.start(), sheet.bytes) },
            None => &mut [],
        }
    }

    pub(super) fn hand_over(self) -> IMFMediaBuffer {
        let bytes = self.0.sheet.as_ref().map_or(0, |sheet| sheet.bytes) as u32;
        Lent {
            loan: self.0,
            used: AtomicU32::new(bytes),
        }
        .into()
    }
}

/// The sheet as Media Foundation knows it.
#[implement(IMFMediaBuffer)]
struct Lent {
    loan: Loan,
    used: AtomicU32,
}

impl Lent {
    fn most(&self) -> u32 {
        self.loan.sheet.as_ref().map_or(0, |sheet| sheet.bytes) as u32
    }
}

impl IMFMediaBuffer_Impl for Lent_Impl {
    fn Lock(&self, start: *mut *mut u8, most: *mut u32, used: *mut u32) -> Result<()> {
        let Some(sheet) = &self.loan.sheet else {
            return Err(E_POINTER.into());
        };
        // SAFETY: the caller gives places for the answers or nothing. The memory they lead to stays
        // for as long as this object does, which the caller holds on to.
        unsafe {
            if start.is_null() {
                return Err(E_POINTER.into());
            }
            start.write(sheet.start());
            if !most.is_null() {
                most.write(self.most());
            }
            if !used.is_null() {
                used.write(self.used.load(Ordering::Relaxed));
            }
        }
        Ok(())
    }

    fn Unlock(&self) -> Result<()> {
        Ok(())
    }

    fn GetCurrentLength(&self) -> Result<u32> {
        Ok(self.used.load(Ordering::Relaxed))
    }

    fn SetCurrentLength(&self, used: u32) -> Result<()> {
        if used > self.most() {
            return Err(E_INVALIDARG.into());
        }
        self.used.store(used, Ordering::Relaxed);
        Ok(())
    }

    fn GetMaxLength(&self) -> Result<u32> {
        Ok(self.most())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_never_more_sheets_than_at_the_start() {
        let shelf = Shelf::new(2, 100).unwrap();
        let mut first = shelf.take().unwrap();
        first.bytes().fill(7);
        assert_eq!(first.bytes().len(), 100);
        let second = shelf.take().unwrap();
        assert!(shelf.take().is_none());
        drop(second);
        assert_eq!(shelf.left(), 1);
        // Windows may hold it longer than we do.
        let lent = first.hand_over();
        let also = lent.clone();
        drop(lent);
        assert_eq!(shelf.left(), 1);
        drop(also);
        assert_eq!(shelf.left(), 2);
    }

    #[test]
    fn windows_sees_what_was_written() {
        let shelf = Shelf::new(1, 65).unwrap();
        let mut blank = shelf.take().unwrap();
        blank.bytes()[64] = 9;
        let lent = blank.hand_over();
        let (mut start, mut most, mut used) = (std::ptr::null_mut(), 0, 0);
        // SAFETY: the places outlive the call, and the last byte lies inside the memory.
        unsafe {
            lent.Lock(&mut start, Some(&mut most), Some(&mut used))
                .unwrap();
            assert_eq!((most, used, *start.add(64)), (65, 65, 9));
            assert_eq!(start as usize % 64, 0);
            lent.Unlock().unwrap();
            assert!(lent.SetCurrentLength(66).is_err());
            lent.SetCurrentLength(3).unwrap();
            assert_eq!(lent.GetCurrentLength().unwrap(), 3);
        }
    }

    #[test]
    fn a_sheet_outlives_its_shelf() {
        let shelf = Shelf::new(1, 10).unwrap();
        let lent = shelf.take().unwrap().hand_over();
        drop(shelf);
        // SAFETY: takes no arguments.
        assert_eq!(unsafe { lent.GetMaxLength() }.unwrap(), 10);
    }
}

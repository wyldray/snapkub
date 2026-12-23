//! Puts a picture, or a whole set of them, on the clipboard as promises. Windows comes back for the
//! data only when another program pastes, so nothing is built that nobody wants, and nothing that
//! was built is kept: every answer is written into the clipboard's own memory and forgotten.
//!
//! Formats are promised best first, because a program takes the first one it understands. Two
//! small flags keep the automatic copy, which may show private things, out of Win+V and the cloud.

mod film;
pub mod words;

use std::{
    cell::{Cell, RefCell},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    rc::Rc,
    thread::sleep,
    time::Duration,
};

use application::ports::{ClipboardWriter, CopyCount, Format, Offered, PortError, Rendered};
use domain::{geometry::PxSize, picture::Picture, picture_set::MAX_PICTURES};
use windows::{
    Win32::{
        Foundation::{
            GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, SetLastError, WIN32_ERROR, WPARAM,
        },
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{CF_DIB, CF_HDROP},
        },
        UI::{
            Shell::DROPFILES,
            WindowsAndMessaging::{IsWindow, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NULL},
        },
    },
    core::w,
};

use crate::error::{Step, last_error};

/// Another program may hold the clipboard for a moment.
const TRIES: u32 = 8;
const PAUSE: Duration = Duration::from_millis(15);
/// A program that takes longer than this to say nothing is busy or has hung.
const ANSWER_WITHIN: Duration = Duration::from_millis(50);
const DIB_HEADER: usize = 40;
/// What a paste of files starts with, before the list of names.
const DROP_HEADER: usize = size_of::<DROPFILES>();
/// Windows' own longest path, counted in 16-bit units.
const MAX_NAME_UNITS: usize = 32_767;
/// Tells a program that pastes files to copy them and not to move them.
const DROPEFFECT_COPY: u32 = 1;
/// Together the formats we leave in Windows' memory when we end should not take more than this.
const MOST_LEFT_BEHIND: usize = 128 * 1024 * 1024;
/// What is left out first when they would. The bitmap costs the most, and the PNG holds the same
/// picture. Without the web page there is still the rich text. Those two always stay.
const LEFT_OUT_FIRST: [Format; 2] = [Format::Bitmap, Format::Html];

const _: () = assert!(DROP_HEADER == 20);

pub struct Clipboard {
    owner: HWND,
    formats: Formats,
    offer: RefCell<Option<Rc<dyn Offered>>>,
    /// True while we empty the clipboard ourselves, so that `WM_DESTROYCLIPBOARD` is not mistaken
    /// for another program copying something.
    emptying: Cell<bool>,
}

struct Formats {
    rich: u32,
    html: u32,
    png: u32,
    drop_effect: u32,
    /// Both keep an automatic copy, which may still show private things, out of Win+V and the cloud.
    history: u32,
    cloud: u32,
}

impl Formats {
    fn id(&self, format: Format) -> u32 {
        match format {
            Format::Rich => self.rich,
            Format::Html => self.html,
            Format::Files => u32::from(CF_HDROP.0),
            Format::Png => self.png,
            Format::Bitmap => u32::from(CF_DIB.0),
        }
    }

    fn format_of(&self, id: u32) -> Option<Format> {
        [
            Format::Rich,
            Format::Html,
            Format::Files,
            Format::Png,
            Format::Bitmap,
        ]
        .into_iter()
        .find(|format| self.id(*format) == id)
    }
}

impl Clipboard {
    /// `owner` is the window that Windows asks for the data later.
    pub fn new(owner: HWND) -> Self {
        // SAFETY: the names are constant strings; a failure gives 0, which is never used as a format.
        let formats = unsafe {
            Formats {
                rich: RegisterClipboardFormatW(w!("Rich Text Format")),
                html: RegisterClipboardFormatW(w!("HTML Format")),
                png: RegisterClipboardFormatW(w!("PNG")),
                drop_effect: RegisterClipboardFormatW(w!("Preferred DropEffect")),
                history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                cloud: RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            }
        };
        Self {
            owner,
            formats,
            offer: RefCell::new(None),
            emptying: Cell::new(false),
        }
    }

    /// Answers `WM_RENDERFORMAT`: a program is pasting right now and the clipboard is already open.
    pub fn render(&self, id: u32) -> Result<(), PortError> {
        // Cloned and released at once: asking for the data may take a while, and a program may ask
        // again, or take the clipboard, before we are done.
        let offer = self.offer.borrow().clone();
        let Some(offer) = offer else {
            return Err(PortError::NotOffered);
        };
        match self.formats.format_of(id) {
            Some(format) => self.render_format(&*offer, format),
            None => Ok(()),
        }
    }

    /// Answers `WM_RENDERALLFORMATS`: we are closing, so leave the real data behind. The files of
    /// a set go away with us, so they are not left behind: the clipboard is emptied and filled
    /// again with only what can still be had. That way no promise is left that cannot be kept.
    /// One format that fails does not stop the others, and what would take too much is not built.
    pub fn render_all(&self) -> Result<(), PortError> {
        let _open = Open::new(self.owner)?;
        // SAFETY: takes no arguments.
        if unsafe { GetClipboardOwner() }.ok() != Some(self.owner) {
            return Ok(());
        }
        let Some(offer) = self.offer.replace(None) else {
            return Ok(());
        };
        self.empty()?;
        let mut outcome = self.put_flags();
        for format in worth_leaving(&*offer) {
            let rendered = self.render_format(&*offer, format);
            outcome = outcome.and(rendered);
        }
        outcome
    }

    /// Answers `WM_DESTROYCLIPBOARD`, which comes whenever the clipboard is emptied. The offer is
    /// forgotten. Says whether another program took the clipboard from us, which is not the case
    /// when we emptied it ourselves to put a new offer on.
    pub fn was_taken(&self) -> bool {
        if self.emptying.get() {
            return false;
        }
        self.offer.replace(None).is_some()
    }

    /// Whether the program that filled the clipboard has stopped answering. Windows tells it when
    /// the clipboard is emptied and waits for it, so the next offer may take seconds.
    pub fn is_stuck(&self) -> bool {
        // SAFETY: takes no arguments.
        let Ok(before) = (unsafe { GetClipboardOwner() }) else {
            return false;
        };
        if before == self.owner {
            return false;
        }
        // SAFETY: an empty message to a window that may be gone by now. Nothing is passed on.
        unsafe {
            let answer = SendMessageTimeoutW(
                before,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                ANSWER_WITHIN.as_millis() as u32,
                None,
            );
            answer == LRESULT(0) && IsWindow(Some(before)).as_bool()
        }
    }

    /// Builds one format and writes it into the clipboard's memory. What was built is gone again
    /// when this returns.
    fn render_format(&self, offer: &dyn Offered, format: Format) -> Result<(), PortError> {
        let id = self.formats.id(format);
        match (format, offer.render(format)?) {
            (Format::Bitmap, Rendered::Picture(picture)) => put_bitmap(id, &picture),
            (Format::Files, Rendered::Files(files)) => put_files(id, &files),
            (Format::Bitmap | Format::Files, _) => Err(PortError::BadPicture),
            // Text formats end with a zero byte.
            (Format::Rich | Format::Html, rendered) => put_rendered(id, &rendered, true),
            (Format::Png, rendered) => put_rendered(id, &rendered, false),
        }
    }

    /// Empties the clipboard. The old owner, if that is us, hears about it during the call.
    fn empty(&self) -> Result<(), PortError> {
        self.emptying.set(true);
        // SAFETY: the clipboard is open. This sends `WM_DESTROYCLIPBOARD` to the owner before us.
        let emptied = unsafe { EmptyClipboard() };
        self.emptying.set(false);
        emptied.step("empty clipboard")
    }

    fn put_flags(&self) -> Result<(), PortError> {
        for flag in [self.formats.history, self.formats.cloud] {
            put_bytes(flag, &0u32.to_le_bytes(), false)?;
        }
        Ok(())
    }

    /// The flags first, then the drop effect when files are offered, which are real data, and
    /// then a promise for each format in the order the offer names them.
    fn promise_all(&self, offer: &dyn Offered) -> Result<(), PortError> {
        if !offer.may_be_remembered() {
            self.put_flags()?;
        }
        if offer.formats().contains(&Format::Files) {
            put_bytes(
                self.formats.drop_effect,
                &DROPEFFECT_COPY.to_le_bytes(),
                false,
            )?;
        }
        for format in offer.formats() {
            promise(self.formats.id(*format))?;
        }
        Ok(())
    }

    /// Opens the clipboard only if what we offered last is still on it.
    fn open_ours(&self) -> Result<Open, PortError> {
        if !self.is_ours() {
            return Err(PortError::ClipboardTaken);
        }
        let open = Open::new(self.owner)?;
        // Opening can take a few tries, and another program may have copied something meanwhile.
        // From here on nobody else can.
        if !self.is_ours() {
            return Err(PortError::ClipboardTaken);
        }
        Ok(open)
    }

    /// Puts an offer on the clipboard, which is open, in the place of whatever is there.
    fn put(&self, _open: &Open, what: Rc<dyn Offered>) -> Result<(), PortError> {
        self.empty()?;
        self.offer.replace(Some(what.clone()));
        let made = self.promise_all(&*what);
        if made.is_err() {
            // A promise without an offer behind it would paste nothing.
            let _ = self.empty();
            self.offer.replace(None);
        }
        made
    }
}

impl ClipboardWriter for Clipboard {
    fn offer(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
        can_be_offered(&*what)?;
        self.put(&Open::new(self.owner)?, what)
    }

    fn offer_late(&self, what: Rc<dyn Offered>, then: CopyCount) -> Result<(), PortError> {
        can_be_offered(&*what)?;
        let open = Open::new(self.owner)?;
        // It also grows when a program pastes what we offered before.
        if self.count() != then && !self.is_ours() {
            return Err(PortError::ClipboardTaken);
        }
        self.put(&open, what)
    }

    fn count(&self) -> CopyCount {
        count()
    }

    fn replace(&self, what: Rc<dyn Offered>) -> Result<(), PortError> {
        can_be_offered(&*what)?;
        // Another program may keep the clipboard from us for long. The promises that lie on it are
        // kept with the new data from here on, as people may have covered something in it.
        if self.is_ours() {
            self.offer.replace(Some(what.clone()));
        }
        self.put(&self.open_ours()?, what)
    }

    fn is_ours(&self) -> bool {
        let offered = self.offer.borrow().is_some();
        // SAFETY: takes no arguments.
        offered && unsafe { GetClipboardOwner() }.ok() == Some(self.owner)
    }

    fn withdraw(&self) -> Result<(), PortError> {
        let _open = self.open_ours()?;
        self.empty()?;
        self.offer.replace(None);
        Ok(())
    }
}

/// The formats to leave behind when we end, best first. The files go with us.
fn worth_leaving(offer: &dyn Offered) -> Vec<Format> {
    let all = offer.formats().iter().filter(|f| **f != Format::Files);
    let mut stay: Vec<(Format, usize)> = all.map(|f| (*f, offer.weight(*f))).collect();
    for heavy in LEFT_OUT_FIRST {
        let weights = stay.iter().map(|(_, weight)| *weight);
        if weights.fold(0, usize::saturating_add) > MOST_LEFT_BEHIND {
            stay.retain(|(format, _)| *format != heavy);
        }
    }
    stay.into_iter().map(|(format, _)| format).collect()
}

fn can_be_offered(what: &dyn Offered) -> Result<(), PortError> {
    if what.formats().is_empty() {
        return Err(PortError::NotOffered);
    }
    Ok(())
}

/// A promise returns a null handle even when it works, so only the error code tells.
fn promise(format: u32) -> Result<(), PortError> {
    // SAFETY: the clipboard is open and a null handle is how Windows takes a promise.
    let made = unsafe {
        SetLastError(WIN32_ERROR(0));
        SetClipboardData(format, None)
    };
    match made {
        Err(e) if e.code().is_err() => Err(e).step("promise picture"),
        _ => Ok(()),
    }
}

/// The clipboard, open until this is dropped.
struct Open;

impl Open {
    fn new(owner: HWND) -> Result<Self, PortError> {
        for _ in 1..TRIES {
            // SAFETY: `owner` is our own live window.
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Ok(Self);
            }
            sleep(PAUSE);
        }
        // SAFETY: as above.
        unsafe { OpenClipboard(Some(owner)) }
            .step("open clipboard")
            .map(|()| Self)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: we opened it.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// A block of memory being filled on its way to the clipboard. It starts out zeroed, and it is
/// freed again unless Windows takes it.
struct Block {
    handle: HGLOBAL,
    len: usize,
}

impl Block {
    fn new(len: usize) -> Result<Self, PortError> {
        if len == 0 {
            return Err(PortError::BadPicture);
        }
        // SAFETY: asks for `len` zeroed bytes. Until `give` the block is ours alone.
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, len) }
            .step("reserve clipboard memory")?;
        Ok(Self { handle, len })
    }

    /// Lets `write` fill the block's bytes.
    fn fill<T>(&self, write: impl FnOnce(&mut [u8]) -> T) -> Result<T, PortError> {
        // SAFETY: the block is alive and ours. It stays locked for as long as the slice is used,
        // which covers exactly the `len` bytes that were reserved. Nothing else points into it.
        unsafe {
            let at = GlobalLock(self.handle);
            if at.is_null() {
                return Err(last_error("lock clipboard memory"));
            }
            let written = write(std::slice::from_raw_parts_mut(at.cast::<u8>(), self.len));
            // Reports an "error" with code 0 when the last lock is released.
            let _ = GlobalUnlock(self.handle);
            Ok(written)
        }
    }

    /// Hands the block to the clipboard. On success it belongs to Windows, on failure to us.
    fn give(self, format: u32) -> Result<(), PortError> {
        // SAFETY: the clipboard is open, and so is a program that asked for data when we answer
        // `WM_RENDERFORMAT`. The block is complete and unlocked.
        let given = unsafe { SetClipboardData(format, Some(HANDLE(self.handle.0))) };
        match given {
            Ok(_) => {
                // Not ours to free any more.
                std::mem::forget(self);
                Ok(())
            }
            Err(e) => Err(e).step("set clipboard data"),
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: the block is still ours, because `give` forgets it once Windows has it.
        unsafe {
            let _ = GlobalFree(Some(self.handle));
        }
    }
}

/// How often something was copied on this computer so far.
fn count() -> CopyCount {
    // SAFETY: takes no arguments.
    CopyCount(unsafe { GetClipboardSequenceNumber() })
}

/// Puts `len` bytes on the clipboard, written by `write` straight into its memory.
fn put_with(
    format: u32,
    len: usize,
    write: impl FnOnce(&mut [u8]) -> Result<(), PortError>,
) -> Result<(), PortError> {
    let block = Block::new(len)?;
    block.fill(write)??;
    block.give(format)
}

/// What is plain bytes, or becomes that while it is written. When `end` is set at least one zero
/// byte comes after it.
fn put_rendered(format: u32, rendered: &Rendered, end: bool) -> Result<(), PortError> {
    let Rendered::InPlace(content) = rendered else {
        let bytes = rendered.as_bytes().ok_or(PortError::BadPicture)?;
        return put_bytes(format, bytes, end);
    };
    let room = content.room();
    let len = room
        .checked_add(usize::from(end))
        .ok_or(PortError::BadPicture)?;
    // The block starts zeroed, so whatever is not used of it stays zero.
    put_with(format, len, |out| {
        let out = out.get_mut(..room).ok_or(PortError::BadPicture)?;
        content.write_into(out).map(drop)
    })
}

/// `data` as it is, and when `end` is set one zero byte after it.
fn put_bytes(format: u32, data: &[u8], end: bool) -> Result<(), PortError> {
    let len = data
        .len()
        .checked_add(usize::from(end))
        .ok_or(PortError::BadPicture)?;
    put_with(format, len, |out| {
        out.get_mut(..data.len())
            .ok_or(PortError::BadPicture)?
            .copy_from_slice(data);
        Ok(())
    })
}

/// The plain 24-bit bitmap, written row by row into the clipboard's own memory.
fn put_bitmap(format: u32, picture: &Picture) -> Result<(), PortError> {
    put_with(format, bitmap_len(picture.size())?, |out| {
        write_bitmap(out, picture)
    })
}

fn put_files(format: u32, files: &[PathBuf]) -> Result<(), PortError> {
    put_with(format, drop_list_len(files)?, |out| {
        write_drop_list(out, files)
    })
}

/// How many bytes a row takes: three to a pixel, padded to a multiple of four.
fn row_stride(width: usize) -> Result<usize, PortError> {
    width
        .checked_mul(3)
        .and_then(|n| n.checked_next_multiple_of(4))
        .ok_or(PortError::BadPicture)
}

fn bitmap_body_len(size: PxSize) -> Result<usize, PortError> {
    let width = usize::try_from(size.w).map_err(|_| PortError::BadPicture)?;
    let height = usize::try_from(size.h).map_err(|_| PortError::BadPicture)?;
    row_stride(width)?
        .checked_mul(height)
        // The header tells the length of the pixels in 32 bits.
        .filter(|body| u32::try_from(*body).is_ok())
        .ok_or(PortError::BadPicture)
}

fn bitmap_len(size: PxSize) -> Result<usize, PortError> {
    bitmap_body_len(size)?
        .checked_add(DIB_HEADER)
        .ok_or(PortError::BadPicture)
}

/// The plain 24-bit bitmap that every program understands: bottom row first, rows padded to four
/// bytes, see-through parts on white. `out` is as long as `bitmap_len` says and starts zeroed.
fn write_bitmap(out: &mut [u8], picture: &Picture) -> Result<(), PortError> {
    let size = picture.size();
    let body_len = bitmap_body_len(size)?;
    let (header, body) = out
        .split_at_mut_checked(DIB_HEADER)
        .ok_or(PortError::BadPicture)?;
    if body.len() != body_len {
        return Err(PortError::BadPicture);
    }
    let in_32_bits = |n: usize| u32::try_from(n).map_err(|_| PortError::BadPicture);
    let mut fields = [0u8; DIB_HEADER];
    fields[0..4].copy_from_slice(&in_32_bits(DIB_HEADER)?.to_le_bytes());
    fields[4..8].copy_from_slice(&size.w.to_le_bytes());
    // A positive height says that the bottom row comes first.
    fields[8..12].copy_from_slice(&size.h.to_le_bytes());
    fields[12..14].copy_from_slice(&1u16.to_le_bytes());
    fields[14..16].copy_from_slice(&24u16.to_le_bytes());
    fields[20..24].copy_from_slice(&in_32_bits(body_len)?.to_le_bytes());
    header.copy_from_slice(&fields);
    let stride = row_stride(usize::try_from(size.w).map_err(|_| PortError::BadPicture)?)?;
    for (row, y) in body.chunks_exact_mut(stride).zip((0..size.h).rev()) {
        for (to, from) in row.chunks_exact_mut(3).zip(picture.row(y)) {
            to.copy_from_slice(&on_white(*from));
        }
    }
    Ok(())
}

fn on_white(argb: u32) -> [u8; 3] {
    let [b, g, r, a] = argb.to_le_bytes();
    let a = u32::from(a);
    [b, g, r].map(|c| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8)
}

/// How many 16-bit units a file's name takes. A name that is relative, empty, too long or holds a
/// zero is refused: a program that pastes files must never be sent somewhere unexpected.
fn name_units(file: &Path) -> Result<usize, PortError> {
    if !file.is_absolute() {
        return Err(PortError::BadPicture);
    }
    let mut units = 0usize;
    for unit in file.as_os_str().encode_wide() {
        if unit == 0 {
            return Err(PortError::BadPicture);
        }
        units += 1;
        if units > MAX_NAME_UNITS {
            return Err(PortError::BadPicture);
        }
    }
    Ok(units)
}

/// The header, every name with its zero, and one more zero to end the list.
fn drop_list_len(files: &[PathBuf]) -> Result<usize, PortError> {
    if files.is_empty() || files.len() > MAX_PICTURES {
        return Err(PortError::BadPicture);
    }
    let mut len = DROP_HEADER;
    for file in files {
        let name = name_units(file)?
            .checked_add(1)
            .and_then(|units| units.checked_mul(2))
            .ok_or(PortError::BadPicture)?;
        len = len.checked_add(name).ok_or(PortError::BadPicture)?;
    }
    len.checked_add(2).ok_or(PortError::BadPicture)
}

/// The block starts zeroed, so the zero after each name and the empty name that ends the list
/// are there already.
fn write_drop_list(out: &mut [u8], files: &[PathBuf]) -> Result<(), PortError> {
    if out.len() != drop_list_len(files)? {
        return Err(PortError::BadPicture);
    }
    let (header, mut names) = out
        .split_at_mut_checked(DROP_HEADER)
        .ok_or(PortError::BadPicture)?;
    let start = u32::try_from(DROP_HEADER).map_err(|_| PortError::BadPicture)?;
    let mut fields = [0u8; DROP_HEADER];
    // Where the names start; then the drop point and "outside the window" (both unused); then
    // "the names are 16-bit".
    fields[0..4].copy_from_slice(&start.to_le_bytes());
    fields[16..20].copy_from_slice(&1u32.to_le_bytes());
    header.copy_from_slice(&fields);
    for file in files {
        for unit in file.as_os_str().encode_wide() {
            let (to, rest) = names
                .split_first_chunk_mut::<2>()
                .ok_or(PortError::BadPicture)?;
            *to = unit.to_le_bytes();
            names = rest;
        }
        names = names.get_mut(2..).ok_or(PortError::BadPicture)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bitmap_of(picture: &Picture) -> Vec<u8> {
        let mut out = vec![0; bitmap_len(picture.size()).unwrap()];
        write_bitmap(&mut out, picture).unwrap();
        out
    }

    #[test]
    fn the_plain_bitmap_is_upside_down_padded_and_opaque() {
        let p = Picture::new(PxSize::new(1, 2), vec![0xff01_0203, 0x00aa_bbcc]).unwrap();
        let d = bitmap_of(&p);
        assert_eq!(d.len(), DIB_HEADER + 8);
        assert_eq!(d[40..], [255, 255, 255, 0, 3, 2, 1, 0]);
        assert_eq!(d[14..16], [24, 0]);
        // The length of the pixels, and a positive height for a bitmap that starts at the bottom.
        assert_eq!(d[20..24], 8u32.to_le_bytes());
        assert_eq!(d[8..12], 2i32.to_le_bytes());
    }

    #[test]
    fn rows_of_every_width_get_their_padding_and_the_right_pixels() {
        for width in 1..=9 {
            let argb = (0..width * 2)
                .map(|i| 0xff00_0000 | (i as u32 * 0x0001_0101))
                .collect();
            let p = Picture::new(PxSize::new(width, 2), argb).unwrap();
            let d = bitmap_of(&p);
            let w = width as usize;
            let stride = (w * 3).next_multiple_of(4);
            assert_eq!(d.len(), DIB_HEADER + 2 * stride);
            for y in 0..2usize {
                let row = &d[DIB_HEADER + (1 - y) * stride..][..stride];
                for x in 0..w {
                    let want = p.argb()[y * w + x].to_le_bytes();
                    assert_eq!(row[x * 3..x * 3 + 3], want[..3]);
                }
                assert!(row[w * 3..].iter().all(|b| *b == 0));
            }
        }
    }

    #[test]
    fn a_bitmap_that_does_not_fit_its_block_is_refused() {
        let p = Picture::new(PxSize::new(2, 2), vec![0; 4]).unwrap();
        let mut short = vec![0; bitmap_len(p.size()).unwrap() - 1];
        assert!(write_bitmap(&mut short, &p).is_err());
        assert!(bitmap_len(PxSize::new(i32::MAX, i32::MAX)).is_err());
        assert!(bitmap_len(PxSize::new(-1, 1)).is_err());
    }

    fn files(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_list_of_files_is_a_header_wide_names_and_a_double_zero_at_the_end() {
        let list = files(&[r"C:\a\SnapKub 1.png", r"C:\b.png"]);
        let mut out = vec![0xAA; drop_list_len(&list).unwrap()];
        // The block comes zeroed from Windows; writing must not depend on anything else.
        out.fill(0);
        write_drop_list(&mut out, &list).unwrap();
        let units: Vec<u16> = out[DROP_HEADER..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let text: Vec<String> = units
            .split(|u| *u == 0)
            .map(String::from_utf16_lossy)
            .collect();
        assert_eq!(text, [r"C:\a\SnapKub 1.png", r"C:\b.png", "", ""]);
        // Two zero units end the list, and nothing follows.
        assert_eq!(units[units.len() - 2..], [0, 0]);
        // The names start right after the header, and are wide.
        assert_eq!(out[0..4], 20u32.to_le_bytes());
        assert_eq!(out[16..20], 1u32.to_le_bytes());
        assert_eq!(out[4..16], [0; 12]);
    }

    #[test]
    fn names_that_are_empty_relative_too_long_or_too_many_are_refused() {
        assert!(drop_list_len(&[]).is_err());
        assert!(drop_list_len(&files(&["relative.png"])).is_err());
        assert!(drop_list_len(&files(&[""])).is_err());
        let long = format!(r"C:\{}", "a".repeat(MAX_NAME_UNITS));
        assert!(drop_list_len(&[PathBuf::from(long)]).is_err());
        let many = vec![PathBuf::from(r"C:\a.png"); MAX_PICTURES + 1];
        assert!(drop_list_len(&many).is_err());
        let full = vec![PathBuf::from(r"C:\a.png"); MAX_PICTURES];
        assert!(drop_list_len(&full).is_ok());
    }

    #[test]
    fn a_block_that_is_too_short_is_refused_not_overrun() {
        let list = files(&[r"C:\a.png"]);
        let mut short = vec![0; drop_list_len(&list).unwrap() - 1];
        assert!(write_drop_list(&mut short, &list).is_err());
        assert!(Block::new(0).is_err());
    }

    /// An offer that only knows how heavy its formats are.
    struct Weighed(Vec<Format>, fn(Format) -> usize);

    impl Offered for Weighed {
        fn formats(&self) -> &[Format] {
            &self.0
        }

        fn render(&self, _: Format) -> Result<Rendered, PortError> {
            Err(PortError::NotOffered)
        }

        fn weight(&self, format: Format) -> usize {
            (self.1)(format)
        }
    }

    #[test]
    fn what_is_too_heavy_to_leave_behind_goes_bitmap_first_and_never_the_last_two() {
        use Format::*;
        const MB: usize = 1024 * 1024;
        let left = |formats: &[Format], weight| worth_leaving(&Weighed(formats.to_vec(), weight));
        let all = [Rich, Html, Files, Png, Bitmap];
        // The files never stay, and cost nothing.
        assert_eq!(left(&all, |_| 32 * MB), [Rich, Html, Png, Bitmap]);
        assert_eq!(left(&all, |_| 32 * MB + 1), [Rich, Html, Png]);
        let thirty_screens = |format| match format {
            Rich => 180 * MB,
            Html => 120 * MB,
            Png => 90 * MB,
            Files => 0,
            Bitmap => 286 * MB,
        };
        assert_eq!(left(&all, thirty_screens), [Rich, Png]);
        assert_eq!(left(&all, |_| usize::MAX), [Rich, Png]);
        assert_eq!(left(&[Png, Bitmap], thirty_screens), [Png]);
        assert_eq!(left(&[Png, Bitmap], |_| 25 * MB), [Png, Bitmap]);
    }

    #[test]
    fn every_format_has_its_own_id_and_is_found_again_by_it() {
        let ids = Formats {
            rich: 0xC001,
            html: 0xC002,
            png: 0xC003,
            drop_effect: 0xC004,
            history: 0xC005,
            cloud: 0xC006,
        };
        for format in [
            Format::Rich,
            Format::Html,
            Format::Files,
            Format::Png,
            Format::Bitmap,
        ] {
            assert_eq!(ids.format_of(ids.id(format)), Some(format));
        }
        assert_eq!(ids.format_of(0xC004), None);
        assert_eq!(ids.id(Format::Files), 15);
        assert_eq!(ids.id(Format::Bitmap), 8);
    }
}

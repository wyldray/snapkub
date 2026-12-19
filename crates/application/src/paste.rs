//! Writes what goes on the clipboard when a whole set is pasted at once: RTF for word processors
//! and HTML for web editors, each holding every picture separately, in order, with an optional
//! heading before each. Both are planned from sizes alone, so the room for them can be reserved up
//! front. They are then written straight into it, with one picture in memory at a time.

use domain::{geometry::PxSize, picture::checked_area, picture_set::MAX_PICTURES};

/// A paste bigger than this would cost more memory than a clipboard is worth.
pub const MAX_PAYLOAD_BYTES: usize = 600 * 1024 * 1024;

/// A heading is a short line. Anything longer is cut, not trusted.
const MAX_HEADING_CHARS: usize = 200;

const TWIPS_PER_INCH: u128 = 1440;
/// A web page counts in CSS pixels, 96 to the inch.
const TWIPS_PER_CSS_PIXEL: u64 = 15;

/// Upper bounds on the fixed text around one picture. One that is too high only wastes a few
/// bytes, one that is too low makes the paste fail, so these are generous.
const RTF_PICTURE_OVERHEAD: usize = 160;
const RTF_HEADING_OVERHEAD: usize = RTF_HEADING_OPEN.len() + RTF_HEADING_CLOSE.len();
const HTML_PICTURE_OVERHEAD: usize = 200;
const HTML_HEADING_OVERHEAD: usize = HTML_HEADING_OPEN.len() + HTML_HEADING_CLOSE.len();

const RTF_OPEN: &[u8] = b"{\\rtf1\\ansi\\uc1\n";
const RTF_CLOSE: &[u8] = b"}";
/// Stays on the same page as its picture (`keepn`). Word keeps a weight of its own for Thai and
/// other complex scripts (`ab`).
const RTF_HEADING_OPEN: &[u8] = b"\\pard\\keepn\\b\\ab ";
const RTF_HEADING_CLOSE: &[u8] = b"\\b0\\ab0\\par\n";
const RTF_PICTURE_OPEN: &[u8] = b"\\pard{\\pict\\pngblip";
const RTF_PICTURE_CLOSE: &[u8] = b"}\\par\n";

const HTML_VERSION_LINE: &[u8] = b"Version:0.9\r\n";
const HTML_OFFSET_LABELS: [&[u8]; 4] = [
    b"StartHTML:",
    b"EndHTML:",
    b"StartFragment:",
    b"EndFragment:",
];
/// Offsets are padded to a fixed width so they can be written once the real values are known.
const HTML_OFFSET_DIGITS: usize = 10;
const HTML_LINE_END: &[u8] = b"\r\n";
const HTML_OPEN: &[u8] = b"<html><body>\r\n<!--StartFragment-->";
const HTML_CLOSE: &[u8] = b"<!--EndFragment-->\r\n</body></html>";
/// Stays on the same page as its picture.
const HTML_HEADING_OPEN: &[u8] = b"<p style=\"page-break-after:avoid\"><b>";
const HTML_HEADING_CLOSE: &[u8] = b"</b></p>";
const HTML_IMAGE_SOURCE: &[u8] = b"<p><img src=\"data:image/png;base64,";

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
const BASE64_DIGITS: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const BASE64_PAD: u8 = b'=';

/// One picture to paste. The picture itself is asked for when its turn comes.
#[derive(Clone, Copy, Debug)]
pub struct PasteItem {
    /// The step number for its heading, or `None` for a picture without one.
    pub step: Option<usize>,
    /// How many bytes its PNG has at most.
    pub bytes: usize,
    pub size: PxSize,
    /// How many pixels make an inch, which sets how large the picture appears when pasted.
    pub dpi: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasteError {
    #[error("there is nothing to paste")]
    Nothing,
    #[error("a paste holds at most {MAX_PICTURES} pictures")]
    TooMany,
    #[error("the paste would be too large")]
    TooBig,
    #[error("a picture has a size that cannot be used")]
    BadSize,
    #[error("a picture has no resolution")]
    BadDpi,
    #[error("a picture has no data")]
    EmptyPng,
    #[error("the page has no width")]
    BadPage,
}

/// The largest a picture may appear, in twips (a twentieth of a point).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub width: u32,
    pub height: u32,
}

/// A picture's size on the page, in twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Goal {
    w: u64,
    h: u64,
}

/// An item that passed every check, with its heading already escaped for the format at hand.
struct Part {
    bytes: usize,
    pixels: (u64, u64),
    goal: Goal,
    heading: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
enum Kind {
    Rich,
    Html,
}

/// A paste that is planned and measured but not written yet.
pub struct Paste {
    kind: Kind,
    parts: Vec<Part>,
    room: usize,
}

impl Paste {
    /// RTF with one `\pict` per picture. `heading` makes the line before a picture from its step
    /// number. Pictures larger than `page` shrink to fit it.
    pub fn rtf(
        items: &[PasteItem],
        heading: &dyn Fn(usize) -> String,
        page: Page,
    ) -> Result<Self, PasteError> {
        let parts = prepare(items, heading, page, rtf_text)?;
        let frame = RTF_OPEN.len() + RTF_CLOSE.len();
        Ok(Self {
            kind: Kind::Rich,
            room: total_size(frame, &parts, rtf_part_size)?,
            parts,
        })
    }

    /// HTML in the layout Windows wants on the clipboard: a header of byte offsets, then the page
    /// with the pictures between the fragment markers. Pictures are inlined as `data:` addresses.
    pub fn html(
        items: &[PasteItem],
        heading: &dyn Fn(usize) -> String,
        page: Page,
    ) -> Result<Self, PasteError> {
        let parts = prepare(items, heading, page, html_text)?;
        let frame = html_header_len() + HTML_OPEN.len() + HTML_CLOSE.len();
        Ok(Self {
            kind: Kind::Html,
            room: total_size(frame, &parts, html_part_size)?,
            parts,
        })
    }

    /// No more bytes than this are written.
    pub fn room(&self) -> usize {
        self.room
    }

    /// Writes to the start of `out` and answers how many bytes that took. `png_of` gives the PNG
    /// of an item by its place in the list. It is asked for one at a time, in order, and each is
    /// gone again before the next. An item it has nothing for is left out with its heading.
    pub fn write(&self, out: &mut [u8], png_of: &mut PngOf<'_>) -> Result<usize, PasteError> {
        let mut sink = Sink { out, at: 0 };
        match self.kind {
            Kind::Rich => self.write_rtf(&mut sink, png_of)?,
            Kind::Html => self.write_html(&mut sink, png_of)?,
        }
        Ok(sink.at)
    }

    fn write_rtf(&self, out: &mut Sink<'_>, png_of: &mut PngOf<'_>) -> Result<(), PasteError> {
        out.push(RTF_OPEN)?;
        self.write_parts(out, png_of, push_rtf_part)?;
        out.push(RTF_CLOSE)
    }

    fn write_html(&self, out: &mut Sink<'_>, png_of: &mut PngOf<'_>) -> Result<(), PasteError> {
        let slots = push_html_header(out)?;
        let start_html = out.at;
        out.push(HTML_OPEN)?;
        let start_fragment = out.at;
        self.write_parts(out, png_of, push_html_part)?;
        let end_fragment = out.at;
        out.push(HTML_CLOSE)?;
        let end_html = out.at;
        // StartHTML is where the header ends, which is where the page starts.
        let offsets = [start_html, end_html, start_fragment, end_fragment];
        for (slot, offset) in slots.into_iter().zip(offsets) {
            patch_offset(out, slot, offset)?;
        }
        Ok(())
    }

    fn write_parts(
        &self,
        out: &mut Sink<'_>,
        png_of: &mut PngOf<'_>,
        push: fn(&mut Sink<'_>, &Part, &[u8]) -> Result<(), PasteError>,
    ) -> Result<(), PasteError> {
        let before = out.at;
        for (at, part) in self.parts.iter().enumerate() {
            if let Some(png) = png_of(at) {
                push(out, part, &png)?;
            }
        }
        if out.at == before {
            return Err(PasteError::Nothing);
        }
        Ok(())
    }
}

/// Gives the PNG of an item by its place in the list, if it can be had.
pub type PngOf<'a> = dyn FnMut(usize) -> Option<Vec<u8>> + 'a;

/// The place that is written to, from its start. Running out of room is an error.
struct Sink<'a> {
    out: &'a mut [u8],
    at: usize,
}

impl Sink<'_> {
    /// The next `len` bytes, to be filled in.
    fn take(&mut self, len: usize) -> Result<&mut [u8], PasteError> {
        let end = self.at.checked_add(len).ok_or(PasteError::TooBig)?;
        let next = self.out.get_mut(self.at..end).ok_or(PasteError::TooBig)?;
        self.at = end;
        Ok(next)
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), PasteError> {
        self.take(bytes.len())?.copy_from_slice(bytes);
        Ok(())
    }

    fn push_number(&mut self, n: u64) -> Result<(), PasteError> {
        self.push(n.to_string().as_bytes())
    }
}

type Escape = fn(&str) -> Vec<u8>;

fn prepare(
    items: &[PasteItem],
    heading: &dyn Fn(usize) -> String,
    page: Page,
    escape: Escape,
) -> Result<Vec<Part>, PasteError> {
    if items.is_empty() {
        return Err(PasteError::Nothing);
    }
    if items.len() > MAX_PICTURES {
        return Err(PasteError::TooMany);
    }
    if page.width == 0 || page.height == 0 {
        return Err(PasteError::BadPage);
    }
    items
        .iter()
        .map(|item| {
            let pixels = checked_pixels(item)?;
            Ok(Part {
                bytes: item.bytes,
                pixels,
                goal: goal_size(pixels, item.dpi, page)?,
                heading: item.step.map(|step| escape(&heading(step))),
            })
        })
        .collect()
}

/// The picture's width and height in pixels, once the item is known to be sound.
fn checked_pixels(item: &PasteItem) -> Result<(u64, u64), PasteError> {
    checked_area(item.size).map_err(|_| PasteError::BadSize)?;
    if item.dpi == 0 {
        return Err(PasteError::BadDpi);
    }
    if item.bytes == 0 {
        return Err(PasteError::EmptyPng);
    }
    let w = u64::try_from(item.size.w).map_err(|_| PasteError::BadSize)?;
    let h = u64::try_from(item.size.h).map_err(|_| PasteError::BadSize)?;
    Ok((w, h))
}

/// How big the picture appears: its pixels at its own resolution, shrunk (never enlarged) to fit
/// the page while keeping its proportions.
fn goal_size((w, h): (u64, u64), dpi: u32, page: Page) -> Result<Goal, PasteError> {
    let dpi = u128::from(dpi);
    let natural = |pixels: u64| round_div(u128::from(pixels) * TWIPS_PER_INCH, dpi);
    let (w, h) = (natural(w), natural(h));
    let (widest, tallest) = (u128::from(page.width), u128::from(page.height));
    let (w, h) = if w > widest {
        (widest, round_div(h * widest, w))
    } else {
        (w, h)
    };
    let (w, h) = if h > tallest {
        (round_div(w * tallest, h), tallest)
    } else {
        (w, h)
    };
    // A picture too small to show would vanish, so it keeps at least one twip.
    let whole = |v: u128| u64::try_from(v.max(1)).map_err(|_| PasteError::TooBig);
    Ok(Goal {
        w: whole(w)?,
        h: whole(h)?,
    })
}

fn round_div(a: u128, b: u128) -> u128 {
    a.saturating_add(b / 2).checked_div(b).unwrap_or(0)
}

fn total_size(
    frame: usize,
    parts: &[Part],
    size_of: fn(&Part) -> Option<usize>,
) -> Result<usize, PasteError> {
    let total = parts
        .iter()
        .try_fold(frame, |sum, part| sum.checked_add(size_of(part)?))
        .ok_or(PasteError::TooBig)?;
    check_payload(total)
}

fn check_payload(total: usize) -> Result<usize, PasteError> {
    if total > MAX_PAYLOAD_BYTES {
        return Err(PasteError::TooBig);
    }
    Ok(total)
}

fn heading_len(part: &Part) -> usize {
    part.heading.as_ref().map_or(0, Vec::len)
}

fn rtf_part_size(part: &Part) -> Option<usize> {
    let heading = match part.heading {
        Some(_) => heading_len(part).checked_add(RTF_HEADING_OVERHEAD)?,
        None => 0,
    };
    heading
        .checked_add(RTF_PICTURE_OVERHEAD)?
        .checked_add(part.bytes.checked_mul(2)?)
}

fn html_part_size(part: &Part) -> Option<usize> {
    // The heading appears twice: as a line, and as the picture's description.
    let heading = match part.heading {
        Some(_) => heading_len(part)
            .checked_mul(2)?
            .checked_add(HTML_HEADING_OVERHEAD)?,
        None => 0,
    };
    heading
        .checked_add(HTML_PICTURE_OVERHEAD)?
        .checked_add(base64_len(part.bytes)?)
}

fn push_rtf_part(out: &mut Sink<'_>, part: &Part, png: &[u8]) -> Result<(), PasteError> {
    if let Some(heading) = &part.heading {
        out.push(RTF_HEADING_OPEN)?;
        out.push(heading)?;
        out.push(RTF_HEADING_CLOSE)?;
    }
    out.push(RTF_PICTURE_OPEN)?;
    let measures: [(&[u8], u64); 4] = [
        (b"\\picw", part.pixels.0),
        (b"\\pich", part.pixels.1),
        (b"\\picwgoal", part.goal.w),
        (b"\\pichgoal", part.goal.h),
    ];
    for (word, value) in measures {
        out.push(word)?;
        out.push_number(value)?;
    }
    out.push(b" ")?;
    push_hex(out, png)?;
    out.push(RTF_PICTURE_CLOSE)
}

fn push_html_part(out: &mut Sink<'_>, part: &Part, png: &[u8]) -> Result<(), PasteError> {
    let alt = part.heading.as_deref().unwrap_or_default();
    if let Some(heading) = &part.heading {
        out.push(HTML_HEADING_OPEN)?;
        out.push(heading)?;
        out.push(HTML_HEADING_CLOSE)?;
    }
    out.push(HTML_IMAGE_SOURCE)?;
    push_base64(out, png)?;
    out.push(b"\" width=\"")?;
    out.push_number(css_pixels(part.goal.w))?;
    out.push(b"\" height=\"")?;
    out.push_number(css_pixels(part.goal.h))?;
    out.push(b"\" alt=\"")?;
    out.push(alt)?;
    out.push(b"\"></p>")
}

fn css_pixels(twips: u64) -> u64 {
    let rounded = twips.saturating_add(TWIPS_PER_CSS_PIXEL / 2) / TWIPS_PER_CSS_PIXEL;
    rounded.max(1)
}

fn html_header_len() -> usize {
    let per_line = |label: &&[u8]| label.len() + HTML_OFFSET_DIGITS + HTML_LINE_END.len();
    HTML_VERSION_LINE.len() + HTML_OFFSET_LABELS.iter().map(per_line).sum::<usize>()
}

/// Writes the header with empty offsets and says where each one sits, so it can be filled in.
fn push_html_header(out: &mut Sink<'_>) -> Result<[usize; 4], PasteError> {
    out.push(HTML_VERSION_LINE)?;
    let mut slots = [0; 4];
    for (slot, label) in slots.iter_mut().zip(HTML_OFFSET_LABELS) {
        out.push(label)?;
        *slot = out.at;
        out.take(HTML_OFFSET_DIGITS)?.fill(b'0');
        out.push(HTML_LINE_END)?;
    }
    Ok(slots)
}

fn patch_offset(out: &mut Sink<'_>, slot: usize, offset: usize) -> Result<(), PasteError> {
    let digits = format!("{offset:0width$}", width = HTML_OFFSET_DIGITS);
    let room = out.out.get_mut(slot..slot + HTML_OFFSET_DIGITS);
    // A number that is too long for its width does not fit the header.
    match room {
        Some(room) if room.len() == digits.len() => room.copy_from_slice(digits.as_bytes()),
        _ => return Err(PasteError::TooBig),
    }
    Ok(())
}

fn push_hex(out: &mut Sink<'_>, bytes: &[u8]) -> Result<(), PasteError> {
    let len = bytes.len().checked_mul(2).ok_or(PasteError::TooBig)?;
    for (pair, byte) in out.take(len)?.chunks_exact_mut(2).zip(bytes) {
        let digit = |n: u8| HEX_DIGITS[usize::from(n)];
        pair.copy_from_slice(&[digit(byte >> 4), digit(byte & 0x0F)]);
    }
    Ok(())
}

fn base64_len(bytes: usize) -> Option<usize> {
    bytes.div_ceil(3).checked_mul(4)
}

/// Standard base64 (RFC 4648 section 4) with padding.
fn push_base64(out: &mut Sink<'_>, bytes: &[u8]) -> Result<(), PasteError> {
    let len = base64_len(bytes.len()).ok_or(PasteError::TooBig)?;
    for (four, three) in out.take(len)?.chunks_exact_mut(4).zip(bytes.chunks(3)) {
        let byte = |at: usize| three.get(at).map_or(0, |b| u32::from(*b));
        let n = byte(0) << 16 | byte(1) << 8 | byte(2);
        four.copy_from_slice(&[sextet(n, 18), sextet(n, 12), sextet(n, 6), sextet(n, 0)]);
        // One byte takes two digits, two take three, and the rest is padding.
        if let Some(unused) = four.get_mut(three.len() + 1..) {
            unused.fill(BASE64_PAD);
        }
    }
    Ok(())
}

/// Six bits of `n`, as a digit. The mask keeps the index inside the 64-entry table.
fn sextet(n: u32, shift: u32) -> u8 {
    BASE64_DIGITS[usize::try_from((n >> shift) & 0x3F).unwrap_or(0)]
}

/// Text for the inside of an RTF paragraph. Anything outside plain ASCII becomes `\uN?` with N as
/// a signed 16-bit number, which is how RTF names a UTF-16 unit.
fn rtf_text(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars().take(MAX_HEADING_CHARS) {
        match u8::try_from(ch) {
            Ok(b @ (b'\\' | b'{' | b'}')) => out.extend_from_slice(&[b'\\', b]),
            Ok(b) if b.is_ascii_graphic() || b == b' ' => out.push(b),
            _ if ch.is_control() => out.push(b' '),
            _ => push_utf16_units(&mut out, ch),
        }
    }
    out
}

fn push_utf16_units(out: &mut Vec<u8>, ch: char) {
    for unit in ch.encode_utf16(&mut [0; 2]).iter() {
        out.extend_from_slice(b"\\u");
        let signed = i16::from_le_bytes(unit.to_le_bytes());
        out.extend_from_slice(signed.to_string().as_bytes());
        out.push(b'?');
    }
}

/// Text for the inside of an HTML element or a quoted attribute.
fn html_text(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars().take(MAX_HEADING_CHARS) {
        match ch {
            '&' => out.extend_from_slice(b"&amp;"),
            '<' => out.extend_from_slice(b"&lt;"),
            '>' => out.extend_from_slice(b"&gt;"),
            '"' => out.extend_from_slice(b"&quot;"),
            '\'' => out.extend_from_slice(b"&#39;"),
            c if c.is_control() => out.push(b' '),
            c => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Page = Page {
        width: 9_000,
        height: 12_500,
    };
    const TINY: Page = Page {
        width: 1,
        height: 1,
    };
    const NO_PAGE: Page = Page { width: 0, ..PAGE };
    const DPI: u32 = 96;
    /// Characters picked for what they do to an escaper.
    const AWKWARD: &str = "a\\b{c}d é 가 😀\n";

    /// A picture to paste together with its data.
    #[derive(Clone, Copy)]
    struct Item<'a> {
        step: Option<usize>,
        png: &'a [u8],
        size: PxSize,
        dpi: u32,
    }

    type Plan = fn(&[PasteItem], &dyn Fn(usize) -> String, Page) -> Result<Paste, PasteError>;

    fn plan(
        plan: Plan,
        items: &[Item<'_>],
        heading: &dyn Fn(usize) -> String,
        page: Page,
    ) -> Result<Paste, PasteError> {
        let items: Vec<_> = items
            .iter()
            .map(|item| PasteItem {
                step: item.step,
                bytes: item.png.len(),
                size: item.size,
                dpi: item.dpi,
            })
            .collect();
        plan(&items, heading, page)
    }

    /// Writes into exactly as much room as was planned.
    fn write(paste: &Paste, png_of: &mut PngOf<'_>) -> Result<Vec<u8>, PasteError> {
        let mut out = vec![0; paste.room()];
        let len = paste.write(&mut out, png_of)?;
        assert!(out[len..].iter().all(|b| *b == 0));
        out.truncate(len);
        Ok(out)
    }

    fn rtf(
        items: &[Item<'_>],
        heading: &dyn Fn(usize) -> String,
        page: Page,
    ) -> Result<Vec<u8>, PasteError> {
        write(&plan(Paste::rtf, items, heading, page)?, &mut |at| {
            Some(items[at].png.to_vec())
        })
    }

    fn html(
        items: &[Item<'_>],
        heading: &dyn Fn(usize) -> String,
        page: Page,
    ) -> Result<Vec<u8>, PasteError> {
        write(&plan(Paste::html, items, heading, page)?, &mut |at| {
            Some(items[at].png.to_vec())
        })
    }

    fn item<'a>(step: Option<usize>, png: &'a [u8], w: i32, h: i32) -> Item<'a> {
        Item {
            step,
            png,
            size: PxSize::new(w, h),
            dpi: DPI,
        }
    }

    fn heading(step: usize) -> String {
        format!("ขั้นที่ {step}")
    }

    fn every_byte() -> Vec<u8> {
        (0..=255).collect()
    }

    // --- a small reader for what `rtf` writes, to prove nothing is lost on the way ---

    #[derive(Debug, PartialEq)]
    enum Block {
        Text(String),
        Picture(Pict),
    }

    #[derive(Debug, Default, PartialEq)]
    struct Pict {
        w: u64,
        h: u64,
        goal_w: u64,
        goal_h: u64,
        bytes: Vec<u8>,
    }

    /// Reads `\word` and its optional number from the byte after the backslash.
    fn control(rtf: &[u8], mut at: usize) -> (&[u8], Option<i64>, usize) {
        let start = at;
        while rtf[at].is_ascii_alphabetic() {
            at += 1;
        }
        let word = &rtf[start..at];
        let number_start = at;
        if rtf[at] == b'-' {
            at += 1;
        }
        while rtf[at].is_ascii_digit() {
            at += 1;
        }
        let number = std::str::from_utf8(&rtf[number_start..at])
            .unwrap()
            .parse()
            .ok();
        (word, number, at)
    }

    fn unhex(digits: &[u8]) -> Vec<u8> {
        digits
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    fn read_picture(rtf: &[u8], mut at: usize) -> (Pict, usize) {
        let mut pict = Pict::default();
        while rtf[at] == b'\\' {
            let (word, number, next) = control(rtf, at + 1);
            let value = u64::try_from(number.unwrap_or(0)).unwrap();
            match word {
                b"picw" => pict.w = value,
                b"pich" => pict.h = value,
                b"picwgoal" => pict.goal_w = value,
                b"pichgoal" => pict.goal_h = value,
                _ => {}
            }
            at = next;
        }
        assert_eq!(rtf[at], b' ', "hex starts after one space");
        let end = at + rtf[at..].iter().position(|b| *b == b'}').unwrap();
        pict.bytes = unhex(&rtf[at + 1..end]);
        (pict, end + 1)
    }

    fn read_rtf(rtf: &[u8]) -> Vec<Block> {
        let (mut blocks, mut text, mut at) = (Vec::new(), Vec::<u16>::new(), 0);
        while at < rtf.len() {
            match rtf[at] {
                b'\\' if b"\\{}".contains(&rtf[at + 1]) => {
                    text.push(u16::from(rtf[at + 1]));
                    at += 2;
                }
                b'\\' => {
                    let (word, number, mut next) = control(rtf, at + 1);
                    match word {
                        b"u" => {
                            let unit = i16::try_from(number.unwrap()).unwrap();
                            text.push(u16::from_le_bytes(unit.to_le_bytes()));
                            assert_eq!(rtf[next], b'?', "each escape names its stand-in");
                            next += 1;
                        }
                        b"par" if !text.is_empty() => {
                            blocks.push(Block::Text(String::from_utf16(&text).unwrap()));
                            text.clear();
                        }
                        _ => {}
                    }
                    at = next + usize::from(rtf[next] == b' ' && word != b"u");
                }
                b'{' if rtf[at..].starts_with(b"{\\pict") => {
                    let (pict, next) = read_picture(rtf, at + b"{\\pict".len());
                    blocks.push(Block::Picture(pict));
                    at = next;
                }
                b'{' | b'}' | b'\n' => at += 1,
                byte => {
                    text.push(u16::from(byte));
                    at += 1;
                }
            }
        }
        blocks
    }

    fn pictures(blocks: &[Block]) -> Vec<&Pict> {
        blocks
            .iter()
            .filter_map(|b| match b {
                Block::Picture(p) => Some(p),
                Block::Text(_) => None,
            })
            .collect()
    }

    // --- base64 ---

    fn base64(bytes: &[u8]) -> String {
        let mut out = vec![0; base64_len(bytes.len()).unwrap()];
        let mut sink = Sink {
            out: &mut out,
            at: 0,
        };
        push_base64(&mut sink, bytes).unwrap();
        assert_eq!(sink.at, sink.out.len());
        String::from_utf8(out).unwrap()
    }

    fn unbase64(text: &str) -> Vec<u8> {
        let value = |c: u8| BASE64_DIGITS.iter().position(|d| *d == c).unwrap() as u32;
        let digits = text.trim_end_matches('=').as_bytes();
        let mut out = Vec::new();
        for chunk in digits.chunks(4) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, c)| n | value(*c) << (18 - 6 * i));
            let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            out.extend_from_slice(&bytes[..chunk.len() - 1]);
        }
        out
    }

    #[test]
    fn base64_matches_the_rfc_4648_vectors() {
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, coded) in vectors {
            assert_eq!(base64(plain.as_bytes()), coded);
            assert_eq!(base64_len(plain.len()), Some(coded.len()));
        }
    }

    #[test]
    fn base64_of_every_byte_value_reads_back() {
        let bytes = every_byte();
        for len in [0, 1, 2, 3, 4, 254, 255, 256] {
            assert_eq!(unbase64(&base64(&bytes[..len])), bytes[..len]);
        }
    }

    // --- RTF ---

    #[test]
    fn rtf_gives_back_every_picture_in_order_each_after_its_heading() {
        let (a, b, c) = (every_byte(), vec![0, 255, 7], vec![1]);
        let items = [
            item(Some(1), &a, 640, 480),
            item(Some(2), &b, 100, 50),
            item(Some(3), &c, 8, 8),
        ];
        let blocks = read_rtf(&rtf(&items, &heading, PAGE).unwrap());
        assert_eq!(blocks.len(), 6);
        for (n, pair) in blocks.chunks(2).enumerate() {
            assert_eq!(pair[0], Block::Text(heading(n + 1)));
        }
        let got: Vec<&[u8]> = pictures(&blocks).iter().map(|p| &p.bytes[..]).collect();
        assert_eq!(got, [&a[..], &b[..], &c[..]]);
    }

    #[test]
    fn pictures_without_a_step_get_no_heading() {
        let png = [9, 9];
        let items = [item(None, &png, 10, 10), item(None, &png, 10, 10)];
        let blocks = read_rtf(&rtf(&items, &heading, PAGE).unwrap());
        assert_eq!(pictures(&blocks).len(), 2);
        assert_eq!(blocks.len(), 2);
    }

    #[test]
    fn thai_letters_are_written_as_signed_sixteen_bit_escapes() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        let text = String::from_utf8(rtf(&items, &|_| "ข".to_owned(), PAGE).unwrap()).unwrap();
        assert!(text.is_ascii());
        // U+0E02 is 3586: Thai sits below 32768, so its number is positive.
        assert!(text.contains("\\u3586?"));
    }

    #[test]
    fn units_above_32767_are_written_negative() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        // U+AC00 is 44032, so it becomes 44032 - 65536. The emoji is two UTF-16 units.
        let text = String::from_utf8(rtf(&items, &|_| "가😀".to_owned(), PAGE).unwrap()).unwrap();
        assert!(text.contains("\\u-21504?"), "{text}");
        assert!(text.contains("\\u-10179?\\u-8704?"), "{text}");
    }

    #[test]
    fn awkward_heading_text_is_escaped_and_reads_back_whole() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        let blocks = read_rtf(&rtf(&items, &|_| AWKWARD.to_owned(), PAGE).unwrap());
        // The newline cannot start a paragraph of its own, so it comes back as a space.
        assert_eq!(blocks[0], Block::Text("a\\b{c}d é 가 😀 ".to_owned()));
    }

    #[test]
    fn a_heading_is_cut_to_a_sane_length() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        let long = "x".repeat(MAX_HEADING_CHARS * 5);
        let blocks = read_rtf(&rtf(&items, &|_| long.clone(), PAGE).unwrap());
        assert_eq!(blocks[0], Block::Text("x".repeat(MAX_HEADING_CHARS)));
    }

    #[test]
    fn wide_pictures_shrink_to_the_page_and_keep_their_proportions() {
        let png = [1];
        // At 96 dpi, 1920 x 1080 pixels is 28800 x 16200 twips.
        let items = [item(None, &png, 1920, 1080)];
        let out = rtf(&items, &heading, PAGE).unwrap();
        let text = String::from_utf8(out.clone()).unwrap();
        let group = "{\\pict\\pngblip\\picw1920\\pich1080\\picwgoal9000\\pichgoal5063 01}";
        assert!(text.contains(group), "{text}");
        let blocks = read_rtf(&out);
        let p = pictures(&blocks)[0];
        assert_eq!((p.w, p.h), (1920, 1080));
        assert_eq!((p.goal_w, p.goal_h), (9_000, 5_063));
    }

    #[test]
    fn small_pictures_are_never_enlarged() {
        let png = [1];
        let items = [item(None, &png, 100, 50)];
        let blocks = read_rtf(&rtf(&items, &heading, PAGE).unwrap());
        let p = pictures(&blocks)[0];
        assert_eq!((p.goal_w, p.goal_h), (1_500, 750));
    }

    #[test]
    fn a_denser_screen_makes_the_same_pixels_smaller_on_the_page() {
        let png = [1];
        let mut dense = item(None, &png, 960, 480);
        dense.dpi = 192;
        let blocks = read_rtf(&rtf(&[dense], &heading, PAGE).unwrap());
        let p = pictures(&blocks)[0];
        assert_eq!((p.goal_w, p.goal_h), (7_200, 3_600));
    }

    #[test]
    fn a_picture_that_would_shrink_to_nothing_keeps_one_twip() {
        let png = [1];
        let items = [item(None, &png, 1, 1)];
        let blocks = read_rtf(&rtf(&items, &heading, TINY).unwrap());
        let p = pictures(&blocks)[0];
        assert_eq!((p.goal_w, p.goal_h), (1, 1));
    }

    // --- HTML ---

    struct Header {
        start_html: usize,
        end_html: usize,
        start_fragment: usize,
        end_fragment: usize,
    }

    fn read_header(out: &[u8]) -> Header {
        let first_tag = out.iter().position(|b| *b == b'<').unwrap();
        let text = std::str::from_utf8(&out[..first_tag]).unwrap();
        let mut lines = text.split("\r\n");
        assert_eq!(lines.next(), Some("Version:0.9"));
        let mut field = |name: &str| {
            let line = lines.next().unwrap();
            let digits = line.strip_prefix(name).unwrap();
            assert_eq!(digits.len(), HTML_OFFSET_DIGITS, "{line}");
            digits.parse::<usize>().unwrap()
        };
        Header {
            start_html: field("StartHTML:"),
            end_html: field("EndHTML:"),
            start_fragment: field("StartFragment:"),
            end_fragment: field("EndFragment:"),
        }
    }

    #[test]
    fn html_offsets_point_exactly_at_the_page_and_the_fragment() {
        let (a, b) = (every_byte(), vec![5, 4, 3, 2]);
        let items = [item(Some(1), &a, 300, 200), item(Some(2), &b, 20, 10)];
        let out = html(&items, &heading, PAGE).unwrap();
        let h = read_header(&out);
        assert!(out[h.start_html..].starts_with(b"<html>"));
        assert_eq!(h.end_html, out.len());
        let before = &out[..h.start_fragment];
        assert!(before.ends_with(b"<!--StartFragment-->"));
        assert!(out[h.end_fragment..].starts_with(b"<!--EndFragment-->"));
        let fragment = &out[h.start_fragment..h.end_fragment];
        assert!(fragment.starts_with(b"<p") && fragment.ends_with(b"</p>"));
        // Thai takes three bytes a letter, so offsets counted in letters would land elsewhere.
        assert!(fragment.len() > fragment.iter().filter(|b| b.is_ascii()).count());
    }

    #[test]
    fn html_pictures_are_inline_data_that_reads_back_in_order() {
        let (a, b) = (every_byte(), vec![5, 4, 3, 2]);
        let items = [item(Some(1), &a, 300, 200), item(None, &b, 20, 10)];
        let out = html(&items, &heading, PAGE).unwrap();
        let h = read_header(&out);
        let fragment = std::str::from_utf8(&out[h.start_fragment..h.end_fragment]).unwrap();
        let marker = "src=\"data:image/png;base64,";
        let coded: Vec<&str> = fragment
            .split(marker)
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap())
            .collect();
        assert_eq!(coded.len(), 2);
        assert_eq!(unbase64(coded[0]), a);
        assert_eq!(unbase64(coded[1]), b);
        assert!(fragment.contains("<b>ขั้นที่ 1</b></p>"));
        assert!(!fragment.contains("ขั้นที่ 2"));
        assert!(fragment.contains("width=\"300\" height=\"200\""));
    }

    #[test]
    fn html_text_is_escaped_everywhere_it_appears() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        let out = html(&items, &|_| "<i>\"a\" & 'b'</i>\n".to_owned(), PAGE).unwrap();
        let text = String::from_utf8(out).unwrap();
        let escaped = "&lt;i&gt;&quot;a&quot; &amp; &#39;b&#39;&lt;/i&gt; ";
        assert_eq!(
            text.matches(escaped).count(),
            2,
            "once as a line, once as alt"
        );
        assert!(!text.contains("<i>"));
    }

    #[test]
    fn html_pictures_shrink_to_the_page_like_rtf_ones() {
        let png = [1];
        // 9000 twips is 600 CSS pixels.
        let items = [item(None, &png, 1920, 1080)];
        let text = String::from_utf8(html(&items, &heading, PAGE).unwrap()).unwrap();
        assert!(text.contains("width=\"600\" height=\"338\""), "{text}");
    }

    // --- refusals ---

    #[test]
    fn nothing_to_paste_and_too_many_pictures_are_refused() {
        assert_eq!(rtf(&[], &heading, PAGE).unwrap_err(), PasteError::Nothing);
        assert_eq!(html(&[], &heading, PAGE).unwrap_err(), PasteError::Nothing);
        let png = [1];
        let many = vec![item(None, &png, 1, 1); MAX_PICTURES + 1];
        assert_eq!(rtf(&many, &heading, PAGE).unwrap_err(), PasteError::TooMany);
        assert_eq!(
            html(&many, &heading, PAGE).unwrap_err(),
            PasteError::TooMany
        );
        assert!(rtf(&many[..MAX_PICTURES], &heading, PAGE).is_ok());
    }

    #[test]
    fn sizes_that_overflow_or_pass_the_pixel_limit_are_refused() {
        let png = [1];
        for (w, h) in [
            (i32::MAX, i32::MAX),
            (i32::MAX, 2),
            (10_001, 10_000),
            (0, 4),
            (4, -1),
        ] {
            let items = [item(None, &png, w, h)];
            assert_eq!(
                rtf(&items, &heading, PAGE).unwrap_err(),
                PasteError::BadSize
            );
            assert_eq!(
                html(&items, &heading, PAGE).unwrap_err(),
                PasteError::BadSize
            );
        }
        let at_the_limit = [item(None, &png, 10_000, 10_000)];
        assert!(rtf(&at_the_limit, &heading, PAGE).is_ok());
    }

    #[test]
    fn pictures_without_data_or_resolution_and_pages_without_width_are_refused() {
        let png = [1];
        let mut no_dpi = item(None, &png, 4, 4);
        no_dpi.dpi = 0;
        assert_eq!(
            rtf(&[no_dpi], &heading, PAGE).unwrap_err(),
            PasteError::BadDpi
        );
        let empty = item(None, &[], 4, 4);
        assert_eq!(
            html(&[empty], &heading, PAGE).unwrap_err(),
            PasteError::EmptyPng
        );
        assert_eq!(
            rtf(&[item(None, &png, 4, 4)], &heading, NO_PAGE).unwrap_err(),
            PasteError::BadPage
        );
    }

    #[test]
    fn a_paste_over_the_byte_limit_is_refused_before_anything_is_reserved() {
        assert_eq!(check_payload(MAX_PAYLOAD_BYTES), Ok(MAX_PAYLOAD_BYTES));
        assert_eq!(
            check_payload(MAX_PAYLOAD_BYTES + 1),
            Err(PasteError::TooBig)
        );
        let huge = Part {
            bytes: 0,
            pixels: (1, 1),
            goal: Goal { w: 1, h: 1 },
            heading: None,
        };
        let sum = total_size(usize::MAX, &[huge], rtf_part_size);
        assert_eq!(sum, Err(PasteError::TooBig));
        assert_eq!(base64_len(usize::MAX), None);
    }

    // --- the room that is planned, and pictures that are missing when their turn comes ---

    #[test]
    fn the_planned_room_is_enough_for_the_longest_numbers_and_headings() {
        let png = every_byte();
        let no_limit = Page {
            width: u32::MAX,
            height: u32::MAX,
        };
        let long = |_: usize| "😀\"".repeat(MAX_HEADING_CHARS);
        for (w, h) in [(100_000_000, 1), (1, 100_000_000), (10_000, 10_000)] {
            let mut longest = item(Some(MAX_PICTURES), &png, w, h);
            longest.dpi = 1;
            let items = [longest; MAX_PICTURES];
            let rich = rtf(&items, &long, no_limit).unwrap();
            assert_eq!(pictures(&read_rtf(&rich)).len(), MAX_PICTURES);
            let page = html(&items, &long, no_limit).unwrap();
            assert_eq!(read_header(&page).end_html, page.len());
        }
    }

    #[test]
    fn a_picture_that_is_missing_at_its_turn_is_left_out_with_its_heading() {
        let (a, b, c) = (every_byte(), vec![5, 4, 3], vec![9]);
        let items = [
            item(Some(1), &a, 300, 200),
            item(Some(2), &b, 20, 10),
            item(Some(3), &c, 30, 10),
        ];
        let mut asked = Vec::new();
        let mut all_but_the_second = |at: usize| {
            asked.push(at);
            (at != 1).then(|| items[at].png.to_vec())
        };
        let paste = plan(Paste::rtf, &items, &heading, PAGE).unwrap();
        let blocks = read_rtf(&write(&paste, &mut all_but_the_second).unwrap());
        assert_eq!(blocks[0], Block::Text(heading(1)));
        assert_eq!(blocks[2], Block::Text(heading(3)));
        let got: Vec<_> = pictures(&blocks).iter().map(|p| p.bytes.clone()).collect();
        assert_eq!(got, [a.clone(), c.clone()]);

        let paste = plan(Paste::html, &items, &heading, PAGE).unwrap();
        let out = write(&paste, &mut all_but_the_second).unwrap();
        let h = read_header(&out);
        assert_eq!(h.end_html, out.len());
        assert!(out[h.end_fragment..].starts_with(b"<!--EndFragment-->"));
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("<img ").count(), 2);
        assert!(!text.contains(&heading(2)));
        // Each picture is asked for once, in order.
        assert_eq!(asked, [0, 1, 2, 0, 1, 2]);
    }

    #[test]
    fn when_every_picture_is_missing_there_is_nothing_to_paste() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        for kind in [Paste::rtf as Plan, Paste::html] {
            let paste = plan(kind, &items, &heading, PAGE).unwrap();
            let outcome = write(&paste, &mut |_| None);
            assert_eq!(outcome.unwrap_err(), PasteError::Nothing);
        }
    }

    #[test]
    fn a_picture_longer_than_planned_or_a_place_too_small_is_an_error_and_not_a_crash() {
        let png = [1];
        let items = [item(Some(1), &png, 4, 4)];
        for kind in [Paste::rtf as Plan, Paste::html] {
            let paste = plan(kind, &items, &heading, PAGE).unwrap();
            let longer = write(&paste, &mut |_| Some(vec![7; 10_000]));
            assert_eq!(longer.unwrap_err(), PasteError::TooBig);
            for len in 0..100 {
                let mut small = vec![0; len];
                let outcome = paste.write(&mut small, &mut |_| Some(png.to_vec()));
                assert_eq!(outcome.unwrap_err(), PasteError::TooBig);
            }
        }
    }
}

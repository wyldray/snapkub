//! Builds what goes on the clipboard when a whole set is pasted at once: RTF for word processors
//! and HTML for web editors, each holding every picture separately, in order, with an optional
//! heading before each. Both are made only when a program asks, in one buffer sized up front.

use domain::{geometry::PxSize, picture::checked_area, picture_set::MAX_PICTURES};

/// A paste bigger than this would cost more memory than a clipboard is worth.
pub const MAX_PAYLOAD_BYTES: usize = 600 * 1024 * 1024;

/// A heading is a short line. Anything longer is cut, not trusted.
const MAX_HEADING_CHARS: usize = 200;

const TWIPS_PER_INCH: u128 = 1440;
/// A web page counts in CSS pixels, 96 to the inch.
const TWIPS_PER_CSS_PIXEL: u64 = 15;

/// Upper bounds on the fixed text around one picture. A guess that is too high only wastes a few
/// bytes, one that is too low makes the buffer grow, so these are generous.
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

/// One picture to paste.
#[derive(Clone, Copy, Debug)]
pub struct PasteItem<'a> {
    /// The step number for its heading, or `None` for a picture without one.
    pub step: Option<usize>,
    pub png: &'a [u8],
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
struct Part<'a> {
    png: &'a [u8],
    pixels: (u64, u64),
    goal: Goal,
    heading: Option<Vec<u8>>,
}

type Escape = fn(&str) -> Vec<u8>;

/// RTF with one `\pict` per picture. `heading` makes the line before a picture from its step
/// number. Pictures larger than `page` shrink to fit it.
pub fn rtf(
    items: &[PasteItem<'_>],
    heading: &dyn Fn(usize) -> String,
    page: Page,
) -> Result<Vec<u8>, PasteError> {
    let parts = prepare(items, heading, page, rtf_text)?;
    let frame = RTF_OPEN.len() + RTF_CLOSE.len();
    let total = total_size(frame, &parts, rtf_part_size)?;
    let mut out = reserve(total)?;
    out.extend_from_slice(RTF_OPEN);
    for part in &parts {
        push_rtf_part(&mut out, part);
    }
    out.extend_from_slice(RTF_CLOSE);
    Ok(out)
}

/// HTML in the layout Windows wants on the clipboard: a header of byte offsets, then the page
/// with the pictures between the fragment markers. Pictures are inlined as `data:` addresses.
pub fn html(
    items: &[PasteItem<'_>],
    heading: &dyn Fn(usize) -> String,
    page: Page,
) -> Result<Vec<u8>, PasteError> {
    let parts = prepare(items, heading, page, html_text)?;
    let frame = html_header_len() + HTML_OPEN.len() + HTML_CLOSE.len();
    let total = total_size(frame, &parts, html_part_size)?;
    let mut out = reserve(total)?;
    let slots = push_html_header(&mut out);
    let start_html = out.len();
    out.extend_from_slice(HTML_OPEN);
    let start_fragment = out.len();
    for part in &parts {
        push_html_part(&mut out, part);
    }
    let end_fragment = out.len();
    out.extend_from_slice(HTML_CLOSE);
    let end_html = out.len();
    // StartHTML is where the header ends, which is where the page starts.
    let offsets = [start_html, end_html, start_fragment, end_fragment];
    for (slot, offset) in slots.into_iter().zip(offsets) {
        patch_offset(&mut out, slot, offset)?;
    }
    Ok(out)
}

fn prepare<'a>(
    items: &[PasteItem<'a>],
    heading: &dyn Fn(usize) -> String,
    page: Page,
    escape: Escape,
) -> Result<Vec<Part<'a>>, PasteError> {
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
                png: item.png,
                pixels,
                goal: goal_size(pixels, item.dpi, page)?,
                heading: item.step.map(|step| escape(&heading(step))),
            })
        })
        .collect()
}

/// The picture's width and height in pixels, once the item is known to be sound.
fn checked_pixels(item: &PasteItem<'_>) -> Result<(u64, u64), PasteError> {
    checked_area(item.size).map_err(|_| PasteError::BadSize)?;
    if item.dpi == 0 {
        return Err(PasteError::BadDpi);
    }
    if item.png.is_empty() {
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
    parts: &[Part<'_>],
    size_of: fn(&Part<'_>) -> Option<usize>,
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

/// Asks for the whole buffer at once. Failing to get it is an error, not a crash.
fn reserve(total: usize) -> Result<Vec<u8>, PasteError> {
    let mut out = Vec::new();
    out.try_reserve_exact(total)
        .map_err(|_| PasteError::TooBig)?;
    Ok(out)
}

fn heading_len(part: &Part<'_>) -> usize {
    part.heading.as_ref().map_or(0, Vec::len)
}

fn rtf_part_size(part: &Part<'_>) -> Option<usize> {
    let heading = match part.heading {
        Some(_) => heading_len(part).checked_add(RTF_HEADING_OVERHEAD)?,
        None => 0,
    };
    heading
        .checked_add(RTF_PICTURE_OVERHEAD)?
        .checked_add(part.png.len().checked_mul(2)?)
}

fn html_part_size(part: &Part<'_>) -> Option<usize> {
    // The heading appears twice: as a line, and as the picture's description.
    let heading = match part.heading {
        Some(_) => heading_len(part)
            .checked_mul(2)?
            .checked_add(HTML_HEADING_OVERHEAD)?,
        None => 0,
    };
    heading
        .checked_add(HTML_PICTURE_OVERHEAD)?
        .checked_add(base64_len(part.png.len())?)
}

fn push_rtf_part(out: &mut Vec<u8>, part: &Part<'_>) {
    if let Some(heading) = &part.heading {
        out.extend_from_slice(RTF_HEADING_OPEN);
        out.extend_from_slice(heading);
        out.extend_from_slice(RTF_HEADING_CLOSE);
    }
    out.extend_from_slice(RTF_PICTURE_OPEN);
    push_rtf_number(out, b"\\picw", part.pixels.0);
    push_rtf_number(out, b"\\pich", part.pixels.1);
    push_rtf_number(out, b"\\picwgoal", part.goal.w);
    push_rtf_number(out, b"\\pichgoal", part.goal.h);
    out.push(b' ');
    push_hex(out, part.png);
    out.extend_from_slice(RTF_PICTURE_CLOSE);
}

fn push_rtf_number(out: &mut Vec<u8>, word: &[u8], value: u64) {
    out.extend_from_slice(word);
    push_decimal(out, value);
}

fn push_html_part(out: &mut Vec<u8>, part: &Part<'_>) {
    let alt = part.heading.as_deref().unwrap_or_default();
    if let Some(heading) = &part.heading {
        out.extend_from_slice(HTML_HEADING_OPEN);
        out.extend_from_slice(heading);
        out.extend_from_slice(HTML_HEADING_CLOSE);
    }
    out.extend_from_slice(HTML_IMAGE_SOURCE);
    push_base64(out, part.png);
    out.extend_from_slice(b"\" width=\"");
    push_decimal(out, css_pixels(part.goal.w));
    out.extend_from_slice(b"\" height=\"");
    push_decimal(out, css_pixels(part.goal.h));
    out.extend_from_slice(b"\" alt=\"");
    out.extend_from_slice(alt);
    out.extend_from_slice(b"\"></p>");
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
fn push_html_header(out: &mut Vec<u8>) -> [usize; 4] {
    out.extend_from_slice(HTML_VERSION_LINE);
    HTML_OFFSET_LABELS.map(|label| {
        out.extend_from_slice(label);
        let slot = out.len();
        out.resize(slot + HTML_OFFSET_DIGITS, b'0');
        out.extend_from_slice(HTML_LINE_END);
        slot
    })
}

fn patch_offset(out: &mut [u8], slot: usize, mut offset: usize) -> Result<(), PasteError> {
    let digits = out
        .get_mut(slot..slot + HTML_OFFSET_DIGITS)
        .ok_or(PasteError::TooBig)?;
    for digit in digits.iter_mut().rev() {
        *digit = b'0' + digit_value(offset % 10);
        offset /= 10;
    }
    // Leftover value means the number did not fit in its width.
    if offset == 0 {
        Ok(())
    } else {
        Err(PasteError::TooBig)
    }
}

/// A single decimal digit as a number, for a value already known to be below ten.
fn digit_value(n: usize) -> u8 {
    u8::try_from(n).unwrap_or(0)
}

fn push_decimal(out: &mut Vec<u8>, mut n: u64) {
    let start = out.len();
    loop {
        out.push(b'0' + digit_value(usize::try_from(n % 10).unwrap_or(0)));
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if let Some(written) = out.get_mut(start..) {
        written.reverse();
    }
}

fn push_signed(out: &mut Vec<u8>, n: i16) {
    if n < 0 {
        out.push(b'-');
    }
    push_decimal(out, u64::from(n.unsigned_abs()));
}

fn push_hex(out: &mut Vec<u8>, bytes: &[u8]) {
    for byte in bytes {
        out.push(HEX_DIGITS[usize::from(byte >> 4)]);
        out.push(HEX_DIGITS[usize::from(byte & 0x0F)]);
    }
}

fn base64_len(bytes: usize) -> Option<usize> {
    bytes.div_ceil(3).checked_mul(4)
}

/// Standard base64 (RFC 4648 section 4) with padding.
fn push_base64(out: &mut Vec<u8>, bytes: &[u8]) {
    let mut chunks = bytes.chunks_exact(3);
    for chunk in chunks.by_ref() {
        if let &[a, b, c] = chunk {
            let n = u32::from(a) << 16 | u32::from(b) << 8 | u32::from(c);
            out.extend_from_slice(&[sextet(n, 18), sextet(n, 12), sextet(n, 6), sextet(n, 0)]);
        }
    }
    match *chunks.remainder() {
        [a] => {
            let n = u32::from(a) << 16;
            out.extend_from_slice(&[sextet(n, 18), sextet(n, 12), BASE64_PAD, BASE64_PAD]);
        }
        [a, b] => {
            let n = u32::from(a) << 16 | u32::from(b) << 8;
            out.extend_from_slice(&[sextet(n, 18), sextet(n, 12), sextet(n, 6), BASE64_PAD]);
        }
        _ => {}
    }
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
        push_signed(out, i16::from_le_bytes(unit.to_le_bytes()));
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

    fn item<'a>(step: Option<usize>, png: &'a [u8], w: i32, h: i32) -> PasteItem<'a> {
        PasteItem {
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
        let mut out = Vec::new();
        push_base64(&mut out, bytes);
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
            png: &[],
            pixels: (1, 1),
            goal: Goal { w: 1, h: 1 },
            heading: None,
        };
        let sum = total_size(usize::MAX, &[huge], rtf_part_size);
        assert_eq!(sum, Err(PasteError::TooBig));
        assert_eq!(base64_len(usize::MAX), None);
    }
}

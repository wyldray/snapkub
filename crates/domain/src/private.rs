//! Which parts of a row of text are private: phone numbers, e-mail addresses, Thai national ID
//! numbers, payment card numbers and bank account numbers.
//!
//! The text comes from a reader that makes mistakes, so this forgives them, and covers too much
//! rather than too little. A number whose check digit fails is still private. The row is
//! untrusted: every pass walks it once, or looks a bounded way round a place, so the time grows
//! with its length and nothing else.

use std::ops::Range;

/// One character of a row, and where it stands across the picture, in pixels.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub character: char,
    pub left: f32,
    pub right: f32,
}

impl std::fmt::Debug for Glyph {
    /// Never prints the character: it is what the person captured.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Glyph({}..{})", self.left, self.right)
    }
}

/// No private number has more digits than this.
const MOST_DIGITS: usize = 19;

/// Numbers further apart than this many character widths are in different places, such as two
/// cells of a table.
const FAR: f32 = 3.0;

/// A label counts when it starts no further back than this, and ends this close to the number.
const LABEL_REACH: usize = 32;
const LABEL_GAP: usize = 12;

/// With one of these labels before it, this many digits are enough.
const LABELLED_DIGITS: usize = 7;

/// Words that say a number or an address follows. Latin ones are matched without case.
const LABELS: [&str; 16] = [
    "โทร",
    "เบอร์",
    "มือถือ",
    "บัญชี",
    "บัตรประชาชน",
    "เลขประจำตัว",
    "พร้อมเพย์",
    "เมล",
    "tel",
    "phone",
    "mobile",
    "email",
    "e-mail",
    "fax",
    "account",
    "a/c",
];

/// Words that say an e-mail address follows.
const MAIL_LABELS: [&str; 2] = ["เมล", "mail"];

/// An address after such a label is no longer than this.
const LONGEST_ADDRESS: usize = 64;

/// The longest parts of an address before and after its `@`. No walk goes further, which keeps the
/// time of many of them in step with the length of the row.
const LONGEST_LOCAL: usize = 64;
const LONGEST_DOMAIN: usize = 255;

/// Endings that may follow a dot the reader put a space beside.
const ENDINGS: [&str; 14] = [
    "com", "net", "org", "co", "th", "in", "ac", "go", "or", "info", "io", "biz", "edu", "gov",
];

/// The private parts of a row, as ranges of positions in it, in order and apart.
pub fn private_spans(row: &[Glyph]) -> Vec<Range<usize>> {
    let mut marked = vec![false; row.len()];
    addresses(row, &mut marked);
    numbers(row, &mut marked);
    let mut spans: Vec<Range<usize>> = Vec::new();
    for (at, _) in marked.iter().enumerate().filter(|(_, marked)| **marked) {
        match spans.last_mut() {
            Some(last) if last.end == at => last.end = at + 1,
            _ => spans.push(at..at + 1),
        }
    }
    spans
}

fn mark(marked: &mut [bool], range: Range<usize>) {
    if let Some(part) = marked.get_mut(range) {
        part.fill(true);
    }
}

/// The character at a place, or nothing that means anything.
fn at(row: &[Glyph], index: usize) -> char {
    row.get(index).map_or('\0', |g| g.character)
}

fn before(row: &[Glyph], index: usize) -> char {
    index.checked_sub(1).map_or('\0', |i| at(row, i))
}

/// The value of a digit, and whether it really is one or a letter that looks like it.
fn digit(c: char) -> Option<(u8, bool)> {
    match c {
        '0'..='9' => Some((c as u8 - b'0', true)),
        '\u{0E50}'..='\u{0E59}' => Some(((c as u32 - 0x0E50) as u8, true)),
        'O' | 'o' => Some((0, false)),
        'l' | 'I' => Some((1, false)),
        'S' => Some((5, false)),
        'B' => Some((8, false)),
        _ => None,
    }
}

/// A letter that can only be a letter.
fn is_plain_letter(c: char) -> bool {
    c.is_ascii_alphabetic() && digit(c).is_none()
}

/// A run of digits with nothing between them.
#[derive(Clone, Copy)]
struct Group {
    start: usize,
    end: usize,
    /// Digits that were read as digits.
    real: usize,
    /// The first two digits.
    head: [u8; 2],
    /// The value, for groups of four digits or fewer.
    value: u32,
    /// Part of a price, a date, a time or a percentage.
    is_other: bool,
}

impl Group {
    fn len(&self) -> usize {
        self.end - self.start
    }
}

fn groups(row: &[Glyph]) -> Vec<Group> {
    let mut groups = Vec::new();
    let mut next = 0;
    while next < row.len() {
        if digit(at(row, next)).is_none() {
            next += 1;
            continue;
        }
        let (mut start, mut end) = (next, next);
        while digit(at(row, end)).is_some() {
            end += 1;
        }
        next = end;
        let is_look_alike = |i: usize| digit(at(row, i)).is_some_and(|(_, real)| !real);
        // A look-alike that touches a word is a letter of that word, as in "Tel081".
        if is_plain_letter(before(row, start)) {
            while start < end && is_look_alike(start) {
                start += 1;
            }
        }
        if is_plain_letter(at(row, end)) {
            while end > start && is_look_alike(end - 1) {
                end -= 1;
            }
        }
        let mut group = Group {
            start,
            end,
            real: 0,
            head: [u8::MAX; 2],
            value: 0,
            is_other: false,
        };
        for (i, (value, real)) in (start..end).filter_map(|i| digit(at(row, i))).enumerate() {
            group.real += usize::from(real);
            if let Some(head) = group.head.get_mut(i) {
                *head = value;
            }
            if i < 4 {
                group.value = group.value * 10 + u32::from(value);
            }
        }
        // Letters alone are a word, except a single one, which may be a check digit.
        if group.len() > 0 && (group.real > 0 || group.len() == 1) {
            groups.push(group);
        }
    }
    groups
}

/// The one character between two groups, when there is exactly one.
fn joint(row: &[Glyph], a: &Group, b: &Group) -> Option<char> {
    (b.start == a.end + 1).then(|| at(row, a.end))
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '\u{2010}'..='\u{2014}' | '\u{2212}')
}

/// Finds the groups that belong to prices, dates, times and percentages.
fn set_apart(row: &[Glyph], groups: &mut [Group]) {
    let mut other = vec![false; groups.len()];
    for (i, pair) in groups.windows(2).enumerate() {
        let [a, b] = pair else { continue };
        let found = match joint(row, a, b) {
            // 1,234 and on.
            Some(',') => a.len() <= 3 && b.len() == 3,
            Some(':') => a.len() <= 2 && b.len() == 2,
            // A decimal number has one dot. More of them are a way of writing a phone number.
            Some('.') => {
                let goes_on = |c: Option<&Group>, d: Option<&Group>| {
                    c.zip(d).is_some_and(|(c, d)| joint(row, c, d) == Some('.'))
                };
                !goes_on(i.checked_sub(1).and_then(|p| groups.get(p)), groups.get(i))
                    && !goes_on(groups.get(i + 1), groups.get(i + 2))
            }
            _ => false,
        };
        if found && let Some(part) = other.get_mut(i..i + 2) {
            part.fill(true);
        }
        // Behind a slash comes the rest of a date or a fraction, but also a second line, as in
        // 02-123-4567/8. So a side that goes on as a number does stays one.
        if joint(row, a, b) == Some('/') && a.len() <= 4 && b.len() <= 4 {
            let before = i.checked_sub(1).and_then(|p| groups.get(p));
            let ends_number = before.is_some_and(|p| {
                joint(row, p, a).is_some_and(is_dash) || (a.len() >= 3 && is_joined(row, p, a))
            });
            let begins_number = groups
                .get(i + 2)
                .is_some_and(|n| joint(row, b, n).is_some_and(is_dash));
            for (place, is_number) in [(i, ends_number), (i + 1, begins_number)] {
                if let Some(part) = other.get_mut(place) {
                    *part |= !is_number;
                }
            }
        }
    }
    for (i, three) in groups.windows(3).enumerate() {
        let [a, b, c] = three else { continue };
        let joints = (joint(row, a, b), joint(row, b, c));
        let same = matches!(joints, (Some(x), Some(y)) if x == y && (matches!(x, '.' | '/') || is_dash(x)));
        let is_year = |g: &Group| g.len() == 4 && (1900..2700).contains(&g.value);
        let is_part = |g: &Group, most: u32| g.len() <= 2 && (1..=most).contains(&g.value);
        let is_date = (is_part(a, 31) && is_part(b, 12) && is_year(c))
            || (is_year(a) && is_part(b, 12) && is_part(c, 31));
        if same
            && is_date
            && let Some(part) = other.get_mut(i..i + 3)
        {
            part.fill(true);
        }
    }
    for (group, found) in groups.iter_mut().zip(other) {
        group.is_other = found || matches!(at(row, group.end), '%' | '\u{FF05}');
    }
}

/// Whether two groups may be parts of one number.
fn is_joined(row: &[Glyph], a: &Group, b: &Group) -> bool {
    let between = a.end..b.start;
    // Up to two, or a dash with a space on each side, as people write numbers on signs.
    let spaced_dash = between.len() == 3
        && at(row, a.end) == ' '
        && is_dash(at(row, a.end + 1))
        && at(row, a.end + 2) == ' ';
    let separators = (between.len() <= 2 || spaced_dash)
        && between.clone().all(|i| {
            let c = at(row, i);
            matches!(c, ' ' | '.' | '(' | ')') || is_dash(c)
        });
    if !separators || between.is_empty() {
        return false;
    }
    let edges = |g: &Group| {
        let left = row.get(g.start).map_or(0.0, |x| x.left);
        let right = row.get(g.end - 1).map_or(0.0, |x| x.right);
        (left, right, (right - left) / g.len() as f32)
    };
    let ((_, end, first), (start, _, second)) = (edges(a), edges(b));
    let width = first.max(second);
    width <= 0.0 || start - end <= FAR * width
}

/// Where the plus of a country code is, when one stands before this place. The reader may put a
/// space or a mark of its own between the two.
fn plus_before(row: &[Glyph], start: usize) -> Option<usize> {
    let mut place = start;
    for _ in 0..3 {
        place = place.checked_sub(1)?;
        match at(row, place) {
            '+' => return Some(place),
            c if c == ' ' || c == '(' || is_dash(c) => {}
            _ => break,
        }
    }
    None
}

/// Whether these joined groups, taken together, look like a private number.
fn is_private(row: &[Glyph], groups: &[Group]) -> bool {
    let (Some(first), Some(last)) = (groups.first(), groups.last()) else {
        return false;
    };
    let digits: usize = groups.iter().map(Group::len).sum();
    let real: usize = groups.iter().map(|g| g.real).sum();
    // Look-alikes are forgiven only among digits.
    if real * 2 <= digits {
        return false;
    }
    let count = groups.len();
    // One long run may be several numbers that the reader saw as one.
    if digits > MOST_DIGITS {
        return count == 1;
    }
    let dashes = groups
        .windows(2)
        .all(|pair| matches!(pair, [a, b] if joint(row, a, b).is_some_and(is_dash)));
    let [one, two] = first.head;

    // A Thai phone number. One digit in front counts only with dashes or a long group after it,
    // so that a row of quantities is not one.
    let starts_well = first.len() >= 2 || dashes || groups.get(1).is_some_and(|g| g.len() >= 4);
    let phone_shape =
        count == 1 || (count <= 5 && groups.iter().any(|g| g.len() >= 3) && starts_well);
    if one == 0 && (9..=10).contains(&digits) && phone_shape {
        return true;
    }
    // With a country code.
    if plus_before(row, first.start).is_some() && (9..=15).contains(&digits) && count <= 6 {
        return true;
    }
    if (one, two) == (6, 6) && first.len() == 2 && (10..=11).contains(&digits) && count <= 5 {
        return true;
    }
    if count == 1 {
        return digits >= 10;
    }
    // Years side by side.
    if groups
        .iter()
        .all(|g| g.len() == 4 && (1900..2700).contains(&g.value))
    {
        return false;
    }
    // Every place where it is cut is one where the written form has a cut.
    let cut_as = |places: &[usize]| {
        let mut so_far = 0;
        groups.iter().take(count - 1).all(|g| {
            so_far += g.len();
            places.contains(&so_far)
        })
    };
    let id = digits == 13 && (cut_as(&[1, 5, 10, 12]) || (first.len() == 1 && last.len() == 1));
    let card = (digits >= 13 && cut_as(&[4, 8, 12, 16]))
        || ((14..=15).contains(&digits) && cut_as(&[4, 10]));
    let account = (digits == 10 && count >= 3 && cut_as(&[3, 4, 9]))
        || (digits == 12 && (cut_as(&[4, 8]) || (count >= 3 && cut_as(&[3, 4, 9]))));
    let coded = dashes && count >= 3 && digits >= 10;
    id || card || account || coded
}

/// Whether a label stands right before this place, with no number in between.
fn is_labelled(row: &[Glyph], start: usize) -> bool {
    let window = row
        .get(start.saturating_sub(LABEL_REACH)..start)
        .unwrap_or_default();
    let from = window
        .iter()
        .rposition(|g| digit(g.character).is_some_and(|(_, real)| real))
        .map_or(0, |last| last + 1);
    let text: Vec<char> = window
        .iter()
        .skip(from)
        .map(|g| g.character.to_ascii_lowercase())
        .collect();
    LABELS.iter().any(|label| {
        let length = label.chars().count();
        text.windows(length).enumerate().any(|(i, part)| {
            let inside_a_word = label.is_ascii()
                && i.checked_sub(1)
                    .and_then(|p| text.get(p))
                    .is_some_and(char::is_ascii_alphabetic);
            !inside_a_word
                && text.len() - (i + length) <= LABEL_GAP
                && part.iter().copied().eq(label.chars())
        })
    })
}

/// How many of the groups after a label belong to its number: enough for `LABELLED_DIGITS`, and
/// then those that go on in the same way.
fn after_label(row: &[Glyph], chain: &[Group]) -> Option<usize> {
    let mut digits = 0;
    let mut taken = 0;
    while digits < LABELLED_DIGITS {
        digits += chain.get(taken)?.len();
        taken += 1;
    }
    let between = |i: usize| {
        let (a, b) = (chain.get(i.checked_sub(1)?)?, chain.get(i)?);
        Some((at(row, a.end), b.start - a.end))
    };
    let way = between(taken - 1);
    while way.is_some()
        && between(taken) == way
        && chain
            .get(taken)
            .is_some_and(|g| digits + g.len() <= MOST_DIGITS)
    {
        digits += chain.get(taken)?.len();
        taken += 1;
    }
    let real: usize = chain.iter().take(taken).map(|g| g.real).sum();
    (digits <= MOST_DIGITS && real * 2 > digits).then_some(taken)
}

/// Marks the groups from the first to the last, with a plus or a bracket that belongs to them.
fn mark_number(row: &[Glyph], groups: &[Group], marked: &mut [bool]) {
    let (Some(first), Some(last)) = (groups.first(), groups.last()) else {
        return;
    };
    let mut start = plus_before(row, first.start).unwrap_or(first.start);
    if before(row, start) == '(' {
        start -= 1;
    }
    let end = last.end + usize::from(at(row, last.end) == ')');
    mark(marked, start..end);
}

fn numbers(row: &[Glyph], marked: &mut [bool]) {
    let mut groups = groups(row);
    set_apart(row, &mut groups);
    let chains = groups.chunk_by(|a, b| !a.is_other && !b.is_other && is_joined(row, a, b));
    for chain in chains {
        let Some(first) = chain.first().filter(|g| !g.is_other) else {
            continue;
        };
        let mut found_at_start = false;
        // From every group, the longest stretch that looks private. A stretch holds no more than
        // `MOST_DIGITS` groups, so this stays linear.
        for from in 0..chain.len() {
            let longest = (from..chain.len().min(from + MOST_DIGITS))
                .rev()
                .find(|to| {
                    chain
                        .get(from..=*to)
                        .is_some_and(|part| is_private(row, part))
                });
            if let Some(part) = longest.and_then(|to| chain.get(from..=to)) {
                found_at_start |= from == 0;
                mark_number(row, part, marked);
            }
        }
        if !found_at_start
            && is_labelled(row, first.start)
            && let Some(part) = after_label(row, chain).and_then(|taken| chain.get(..taken))
        {
            mark_number(row, part, marked);
        }
    }
}

fn is_local(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-'
}

/// Where the part before the `@` starts, from where it ends.
fn local_start(row: &[Glyph], end: usize) -> usize {
    let least = end.saturating_sub(LONGEST_LOCAL);
    let mut start = end;
    loop {
        while start > least && is_local(before(row, start)) {
            start -= 1;
        }
        if start <= least {
            return start;
        }
        // A space the reader put beside a dot.
        if at(row, start) == '.' && before(row, start) == ' ' && start >= 2 {
            if !is_local(at(row, start - 2)) {
                return start;
            }
            start -= 1;
        } else if before(row, start) == ' ' && start >= 2 && at(row, start - 2) == '.' {
            let dot = start - 2;
            if before(row, dot) == ' ' && dot >= 2 && is_local(at(row, dot - 2)) {
                start = dot - 1;
                continue;
            }
            // "name. surname" is joined, "Thanks. John" is two sentences.
            let is_small = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
            if !(is_small(at(row, start)) && is_small(before(row, dot))) {
                return start;
            }
            start = dot;
        } else {
            return start;
        }
    }
}

/// Where the part after the `@` ends, from where it starts, and whether it has an ending such as
/// ".com".
fn domain_end(row: &[Glyph], start: usize) -> Option<(usize, bool)> {
    let most = start + LONGEST_DOMAIN;
    let word = |from: usize| {
        let mut to = from;
        while to < most && is_name(at(row, to)) {
            to += 1;
        }
        to
    };
    let text = |from: usize, to: usize| -> String {
        (from..to.min(from + 8))
            .map(|i| at(row, i).to_ascii_lowercase())
            .collect()
    };
    let mut end = word(start);
    if end == start {
        return None;
    }
    let mut ended = false;
    while end < most {
        let mut next = end + usize::from(at(row, end) == ' ');
        let mut spaced = next != end;
        let dotted = at(row, next) == '.';
        if dotted {
            next += 1;
            if at(row, next) == ' ' {
                next += 1;
                spaced = true;
            }
        } else if !spaced || ended {
            break;
        }
        let to = word(next);
        let part = text(next, to);
        let known = to - next <= 4 && ENDINGS.contains(&part.as_str());
        // With a space in the way only a usual ending is believed, once there is an ending.
        if to == next || (!dotted && !known) || (spaced && ended && !known) {
            break;
        }
        ended |= to - next >= 2 && (next..to).all(|i| at(row, i).is_ascii_alphabetic());
        end = to;
    }
    Some((end, ended))
}

fn is_ending(row: &[Glyph], from: usize, to: usize) -> bool {
    let word: String = (from..to.min(from + 8))
        .map(|i| at(row, i).to_ascii_lowercase())
        .collect();
    to - from <= 4 && ENDINGS.contains(&word.as_str())
}

/// Small letters and digits on both sides of what a reader makes of an `@`.
fn is_misread_at(row: &[Glyph], i: usize) -> bool {
    let is_small = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    matches!(at(row, i), 'Q' | '\u{00A9}' | '\u{00AE}')
        && (is_small(before(row, i)) || matches!(before(row, i), '.' | '_' | '-'))
        && is_small(at(row, i + 1))
}

/// Addresses whose `@` the reader lost: after a label that says one follows, a name that ends like
/// an address is one.
fn labelled_addresses(row: &[Glyph], marked: &mut [bool]) {
    let lower: Vec<char> = row
        .iter()
        .map(|g| g.character.to_ascii_lowercase())
        .collect();
    for label in MAIL_LABELS {
        let length = label.chars().count();
        for (i, part) in lower.windows(length).enumerate() {
            if !part.iter().copied().eq(label.chars()) {
                continue;
            }
            let after = i + length;
            let Some(start) =
                (after..after + LABEL_GAP).find(|j| at(row, *j).is_ascii_alphanumeric())
            else {
                continue;
            };
            let (mut place, mut gaps, mut end) = (start, 0, None);
            while place < start + LONGEST_ADDRESS {
                let c = at(row, place);
                if c == ' ' {
                    // Beside a dot or an `@` a space is the reader's. One more may be a lost mark.
                    let beside = |c: char| matches!(c, '.' | '@');
                    gaps += usize::from(!beside(before(row, place)) && !beside(at(row, place + 1)));
                    if gaps > 1 {
                        break;
                    }
                } else if !(is_local(c) || matches!(c, '@' | '(' | '\u{00A9}' | '\u{00AE}')) {
                    break;
                }
                let dot = before(row, place) == '.'
                    || (before(row, place) == ' ' && place >= 2 && at(row, place - 2) == '.');
                if dot {
                    // One more than an ending has, to see that the word stops.
                    let mut to = place;
                    while to < place + 5 && is_name(at(row, to)) {
                        to += 1;
                    }
                    if is_ending(row, place, to) {
                        end = Some(to);
                    }
                }
                place += 1;
            }
            if let Some(end) = end {
                mark(marked, start..end);
            }
        }
    }
}

fn addresses(row: &[Glyph], marked: &mut [bool]) {
    labelled_addresses(row, marked);
    for (i, glyph) in row.iter().enumerate() {
        let is_at = matches!(glyph.character, '@' | '\u{FF20}');
        if !is_at && !is_misread_at(row, i) {
            continue;
        }
        // A space or a bracket the reader made of the edge of the `@`.
        let local_end = i - usize::from(matches!(before(row, i), ' ' | '('));
        let start = local_start(row, local_end);
        let after = i + 1 + usize::from(at(row, i + 1) == ' ');
        if !(start..local_end).any(|j| at(row, j).is_ascii_alphanumeric()) {
            continue;
        }
        let Some((end, ended)) = domain_end(row, after) else {
            continue;
        };
        // What only may be an `@` needs a usual ending.
        let last = (after..end).rev().find(|j| !is_name(at(row, *j)));
        let believed = if is_at {
            ended || is_labelled(row, start)
        } else {
            last.is_some_and(|dot| is_ending(row, dot + 1, end))
        };
        if believed {
            mark(marked, start..end);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Every character 10 pixels wide, one after another.
    fn row(text: &str) -> Vec<Glyph> {
        text.chars()
            .enumerate()
            .map(|(i, character)| Glyph {
                character,
                left: i as f32 * 10.0,
                right: (i + 1) as f32 * 10.0,
            })
            .collect()
    }

    fn covered_of(row: &[Glyph]) -> Vec<String> {
        private_spans(row)
            .into_iter()
            .map(|span| row[span].iter().map(|g| g.character).collect())
            .collect()
    }

    fn covered(text: &str) -> Vec<String> {
        covered_of(&row(text))
    }

    #[test]
    fn private_rows_are_covered_exactly() {
        let whole = [
            // Phones.
            "081-234-5678",
            "081 234 5678",
            "0812345678",
            "081.234.5678",
            "02-123-4567",
            "02 123 4567",
            "(02) 123-4567",
            "0-2123-4567",
            "053-123456",
            "081 – 2345678",
            "081 - 234 - 5678",
            "+66 81 234 5678",
            "+66812345678",
            "(+66) 81-234-5678",
            "+66 (0) 81-234-5678",
            "66 81 234 5678",
            "66812345678",
            "๐๘๑-๒๓๔-๕๖๗๘",
            "๐๘๑ ๒๓๔ ๕๖๗๘",
            "081\u{2212}234\u{2212}5678",
            "08123456780898765432",
            "O8l-234-S678",
            "o81 2B4 567I",
            // National ID, right or wrong check digit.
            "1-2345-67890-12-3",
            "1 2345 67890 12 3",
            "1234567890123",
            "1 2345 6789012 3",
            "๑ ๒๓๔๕ ๖๗๘๙๐ ๑๒ ๓",
            "l 2345 67890 12 3",
            // Cards.
            "4111 1111 1111 1111",
            "4111-1111-1111-1112",
            "4111111111111111",
            "3782 822463 10005",
            "5500 0000 0000 0004",
            "1234 5678 9012 3456",
            // Accounts.
            "123-4-56789-0",
            "123 4 56789 0",
            "1234567890",
            "123456789012",
            "1234 5678 9012",
            "123-456789-0",
            // Addresses.
            "somchai@example.com",
            "somchai.jaidee+work@mail.example.co.th",
            "somchai @ example.com",
            "somchai@ example . com",
            "somchai@example. co.th",
            "somchai@example.co. th",
            "somchai . jaidee@example.com",
            "somchai. jaidee@example.com",
            "somchai@example com",
            "info(@tiny.co",
            "somchaiQgmail.com",
            "dev.opsQinternal.example. io",
            // A country code with a mark of the reader's own.
            "(+-66) 89-123-4567",
            "0 23456789",
            "0 2345 6789",
        ];
        for text in whole {
            assert_eq!(covered(text), [text], "{text}");
        }
    }

    #[test]
    fn only_the_private_part_of_a_row_is_covered() {
        let parts: &[(&str, &[&str])] = &[
            ("โทร 081 234 5678 ราคา 1,500 บาท", &["081 234 5678"]),
            ("โทร081-234-5678ค่ะ", &["081-234-5678"]),
            ("Tel0812345678", &["0812345678"]),
            ("Tel.081-234-5678", &["081-234-5678"]),
            ("081-234-5678 1,500.00", &["081-234-5678"]),
            ("081-234-5678 500", &["081-234-5678"]),
            ("2 081 234 5678", &["081 234 5678"]),
            ("18/12/2569 081-234-5678", &["081-234-5678"]),
            ("2026-12-18 0812345678 10:30", &["0812345678"]),
            (
                "081-234-5678 089-876-5432",
                &["081-234-5678", "089-876-5432"],
            ),
            (
                "0812345678 1-2345-67890-12-3",
                &["0812345678", "1-2345-67890-12-3"],
            ),
            ("อีเมลjohn@mail.com ครับ", &["john@mail.com"]),
            ("Contact us. John@mail.com. Thanks", &["John@mail.com"]),
            ("เลขบัตร 1 2345 67890 12 3 หมดอายุ", &["1 2345 67890 12 3"]),
            ("บัญชี 123-4-56789-0 สมชาย", &["123-4-56789-0"]),
            // A label lowers the bar.
            ("โทร. 1234567", &["1234567"]),
            ("เบอร์โทรศัพท์ : 555-1234", &["555-1234"]),
            ("Phone: 123 4567 500", &["123 4567 500"]),
            ("Phone: 123-4567 500", &["123-4567"]),
            // A second line, or a second number.
            ("02-123-4567/8", &["02-123-4567"]),
            ("โทร. 02-123-4567/102", &["02-123-4567"]),
            ("081-234-5678/9", &["081-234-5678"]),
            ("081 234 5678/9", &["081 234 5678"]),
            ("๐๘๑-๒๓๔-๕๖๗๘/๙", &["๐๘๑-๒๓๔-๕๖๗๘"]),
            ("123-4-56789-0/2", &["123-4-56789-0"]),
            (
                "081-234-5678/089-876-5432",
                &["081-234-5678", "089-876-5432"],
            ),
            ("4111 1111 1111 1111 12/27", &["4111 1111 1111 1111"]),
            ("เลขบัญชี 123-456-7", &["123-456-7"]),
            ("Email: somchai@localmail", &["somchai@localmail"]),
            // The reader lost the `@`, and part of what was before it.
            (
                "เมล awong 88Qmail-server.net",
                &["awong 88Qmail-server.net"],
            ),
            (
                "\"email\" : \"dev.opsinternal.example. io\",",
                &["dev.opsinternal.example. io"],
            ),
            ("อีเมล somchaigmail.com ครับ", &["somchaigmail.com"]),
        ];
        for (text, expected) in parts {
            assert_eq!(covered(text), *expected, "{text}");
        }
    }

    #[test]
    fn ordinary_rows_are_left_alone() {
        let rows = [
            "",
            " ",
            "1,500",
            "12,500.50 บาท",
            "1,234,567.00",
            "ราคา 1,250,000 บาท",
            "฿1,000 - ฿2,000",
            "10,000-20,000",
            "0.00",
            "1234567.89",
            "3.14159265358979",
            "0.0123456789",
            "18/12/2569",
            "18/12/2569 12345678",
            "01/02/2026 - 03/04/2026",
            "01/02/2026-03/04/2026",
            "2026/12/18-2026/12/20",
            "12/26-01/27",
            "ห้อง 102/45 ชั้น 3",
            "2026-12-18",
            "18-12-2569",
            "18.12.2569",
            "01-12-2026 10:30",
            "2026-12-18 09:15:00",
            "เวลา 09:00 - 18:00 น.",
            "10:30-11:45",
            "จำนวน 100 ชิ้น",
            "x 12",
            "100 200 300 400",
            "0 100 200 300",
            "01 02 03 04 05",
            "QT-0218",
            "INV-2026-001",
            "Order 12345678",
            "เลขที่สั่งซื้อ 240001",
            "Hotel 12345678",
            "ปี 2569",
            "2566 2567 2568 2569",
            "99.99%",
            "100% 0812345%",
            "192.168.100.200",
            "version 10.0.26300",
            "IOS SOS BOO",
            "SOOOOOOOOO",
            "@somchai",
            "meet @ 10.30",
            "a@b",
            "ราคา @ 25.00",
            "ยอดรวม 0 บาท",
            "1920x1080",
            "โทร 18/12/2569",
            "โทร 1,234,567",
            "www.example.com",
            "Visit example.co.th",
            "SQL.server.com",
            "FAQ.org",
            "Email us today",
            "Email us at www.example.com",
            "Gmail settings",
        ];
        for text in rows {
            assert_eq!(covered(text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn numbers_far_apart_are_not_one_number() {
        // Two cells of a table, each too short to matter.
        let mut cells = row("08123 45678");
        assert_eq!(covered_of(&cells), ["08123 45678"]);
        for glyph in cells.iter_mut().skip(5) {
            glyph.left += 200.0;
            glyph.right += 200.0;
        }
        assert_eq!(covered_of(&cells), Vec::<String>::new());
    }

    #[test]
    fn long_rows_are_handled_in_time_that_grows_with_their_length() {
        let odd = [
            "0 ".repeat(5_000),
            "1".repeat(10_000),
            "1-".repeat(5_000),
            "a@".repeat(5_000),
            format!("{}@b.com", "a. ".repeat(3_333)),
            format!("a@b{}", " .com".repeat(2_000)),
            "โทร ".repeat(2_500),
            "1234567 ".repeat(1_250),
            "@ . ".repeat(2_500),
            "O".repeat(10_000),
            // A letter the reader may have made of an `@`, over and over.
            "aQ".repeat(50_000),
            "a.Qa".repeat(10_000),
            "mail.co".repeat(5_000),
            format!("mail a{}", ".a".repeat(5_000)),
        ];
        let since = Instant::now();
        for text in &odd {
            let found = private_spans(&row(text));
            assert!(found.windows(2).all(|p| p[0].end < p[1].start));
        }
        assert!(since.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_glyph_never_shows_its_character_when_printed() {
        let glyph = Glyph {
            character: 'ก',
            left: 1.0,
            right: 2.0,
        };
        assert_eq!(format!("{glyph:?}"), "Glyph(1..2)");
    }
}

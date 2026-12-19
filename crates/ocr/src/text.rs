//! Cleaning of what a reader says, and the small questions the line filter asks about it.
//!
//! The patterns here are short, so they are written by hand. Each one walks the text once, which
//! keeps the work linear however long or odd the text is.

/// One Thai spelling for one look. This is the same cleaning the model was trained with:
/// legacy private-use glyphs mapped back, invisible characters dropped, marks in one order, and
/// sara am composed.
///
/// Unicode "NFC" is part of that cleaning. The readers can only say the characters of their
/// dictionary, and for those NFC does two things: it maps two look-alike symbols to their normal
/// form, and it reorders a few Thai marks. Both are done here without a normalisation table.
pub fn canonical(text: &str) -> String {
    let mapped: Vec<char> = text.chars().filter_map(translate).collect();
    let mapped = normalise_forms(mapped);
    let ordered = order_marks(&mapped);
    let composed = compose_sara_am(&ordered);
    let text: String = composed
        .into_iter()
        .collect::<String>()
        .replace("\u{0E40}\u{0E40}", "\u{0E41}")
        .replace("\u{0E33}\u{0E33}", "\u{0E33}");
    tidy_lines(&text)
}

/// Legacy fonts put shifted marks in the private-use area. These are the standard marks they mean.
const PRIVATE_USE: [u32; 27] = [
    0x0E10, 0x0E34, 0x0E35, 0x0E36, 0x0E37, 0x0E48, 0x0E49, 0x0E4A, 0x0E4B, 0x0E4C, 0x0E48, 0x0E49,
    0x0E4A, 0x0E4B, 0x0E4C, 0x0E0D, 0x0E31, 0x0E4D, 0x0E47, 0x0E48, 0x0E49, 0x0E4A, 0x0E4B, 0x0E4C,
    0x0E38, 0x0E39, 0x0E3A,
];

fn translate(c: char) -> Option<char> {
    match c {
        '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{00AD}' | '\u{FEFF}' => None,
        '\u{00A0}' => Some(' '),
        '\u{F700}'..='\u{F71A}' => {
            let index = (c as u32 - 0xF700) as usize;
            PRIVATE_USE
                .get(index)
                .and_then(|code| char::from_u32(*code))
        }
        _ => Some(c),
    }
}

/// How far a mark may move when Unicode puts marks in canonical order. Zero means it stays put.
fn combining_class(c: char) -> u8 {
    match c {
        '\u{0E3A}' => 9,
        '\u{0E38}' | '\u{0E39}' => 103,
        '\u{0E48}'..='\u{0E4B}' => 107,
        _ => 0,
    }
}

fn normalise_forms(mut chars: Vec<char>) -> Vec<char> {
    for c in &mut chars {
        *c = match *c {
            '\u{212B}' => '\u{00C5}',
            '\u{2126}' => '\u{03A9}',
            other => other,
        };
    }
    // Marks that can move are sorted by their class, keeping the order of equal ones.
    let mut start = 0;
    while start < chars.len() {
        if chars.get(start).is_none_or(|c| combining_class(*c) == 0) {
            start += 1;
            continue;
        }
        let run = chars.get(start..).map_or(0, |rest| {
            rest.iter()
                .take_while(|c| combining_class(**c) != 0)
                .count()
        });
        if let Some(part) = chars.get_mut(start..start + run) {
            part.sort_by_key(|c| combining_class(*c));
        }
        start += run;
    }
    chars
}

/// Vowel marks first, then tone marks, then nikhahit.
fn mark_rank(c: char) -> Option<u8> {
    match c {
        '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}' => Some(0),
        '\u{0E48}'..='\u{0E4C}' | '\u{0E4E}' => Some(1),
        '\u{0E4D}' => Some(2),
        _ => None,
    }
}

/// A run of marks goes in one order, and a mark written twice shows once.
fn order_marks(chars: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(chars.len());
    let mut run: Vec<char> = Vec::new();
    for &c in chars.iter().chain(std::iter::once(&'\0')) {
        if mark_rank(c).is_some() {
            run.push(c);
            continue;
        }
        run.sort_by_key(|m| mark_rank(*m));
        run.dedup();
        out.append(&mut run);
        out.push(c);
    }
    out.pop(); // the end marker
    out
}

fn is_tone(c: char) -> bool {
    ('\u{0E48}'..='\u{0E4B}').contains(&c)
}

/// Nikhahit and "aa" written apart, with a tone mark before or after, become sara am. The tone
/// mark goes first, as it does when sara am is typed.
fn compose_sara_am(chars: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let mut at = i;
        let before = chars.get(at).copied().filter(|c| is_tone(*c));
        if before.is_some() {
            at += 1;
        }
        if chars.get(at) == Some(&'\u{0E4D}') {
            at += 1;
            let after = chars.get(at).copied().filter(|c| is_tone(*c));
            if after.is_some() {
                at += 1;
            }
            if chars.get(at) == Some(&'\u{0E32}') {
                out.extend(before);
                out.extend(after);
                out.push('\u{0E33}');
                i = at + 1;
                continue;
            }
        }
        if let Some(c) = chars.get(i) {
            out.push(*c);
        }
        i += 1;
    }
    out
}

/// One newline style, single spaces inside a line, and nothing at the ends of lines.
fn tidy_lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let mut out = String::with_capacity(line.len());
            let mut after_space = false;
            for c in line.chars() {
                let blank = matches!(c, ' ' | '\t' | '\u{0C}' | '\u{0B}');
                if blank && after_space {
                    continue;
                }
                after_space = blank;
                out.push(if blank { ' ' } else { c });
            }
            out.trim().to_owned()
        })
        .collect();
    lines.join("\n").trim().to_owned()
}

fn is_thai_digit(c: char) -> bool {
    ('\u{0E50}'..='\u{0E59}').contains(&c)
}

/// ASCII, Thai and Devanagari digits: the decimal digits the dictionary holds.
fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || is_thai_digit(c) || ('\u{0966}'..='\u{096F}').contains(&c)
}

fn is_thai_consonant(c: char) -> bool {
    ('\u{0E01}'..='\u{0E2E}').contains(&c)
}

fn is_leading_vowel(c: char) -> bool {
    ('\u{0E40}'..='\u{0E44}').contains(&c)
}

/// Two mistakes that look alike in print. A lone "W" before a Thai letter is a "พ", and an "O" or
/// "0" next to a Thai digit is a Thai zero.
pub(crate) fn fix_scripts(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        let previous = i.checked_sub(1).and_then(|p| chars.get(p)).copied();
        let next = chars.get(i + 1).copied();
        let fixed = if matches!(c, 'W' | 'w')
            && !previous.is_some_and(|p| p.is_ascii_alphabetic())
            && starts_thai_word(&chars, i + 1)
        {
            '\u{0E1E}'
        } else if matches!(c, 'O' | 'o' | '0')
            && (previous.is_some_and(is_thai_digit) || next.is_some_and(is_thai_digit))
        {
            '\u{0E50}'
        } else {
            c
        };
        out.push(fixed);
    }
    out
}

/// A Thai consonant or leading vowel, after an optional full stop.
fn starts_thai_word(chars: &[char], from: usize) -> bool {
    let mut at = from;
    if chars.get(at) == Some(&'.') {
        at += 1;
    }
    chars
        .get(at)
        .is_some_and(|c| is_thai_consonant(*c) || is_leading_vowel(*c))
}

/// "1,234,56" is a price written with a decimal comma. It becomes "1,234.56". Only a whole run of
/// digits, commas and full stops that has exactly that shape is changed.
pub(crate) fn decimal_comma(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let run = chars.get(i..).map_or(0, |rest| {
            rest.iter()
                .take_while(|c| is_digit(**c) || matches!(**c, '.' | ','))
                .count()
        });
        if run == 0 {
            if let Some(c) = chars.get(i) {
                out.push(*c);
            }
            i += 1;
            continue;
        }
        let part = chars.get(i..i + run).unwrap_or(&[]);
        let last_comma = part.iter().rposition(|c| *c == ',');
        let shaped = is_decimal_comma_number(part);
        for (at, c) in part.iter().enumerate() {
            out.push(if shaped && Some(at) == last_comma {
                '.'
            } else {
                *c
            });
        }
        i += run;
    }
    out
}

/// One to three digits, then groups of a comma and three digits, then a comma and two digits.
fn is_decimal_comma_number(part: &[char]) -> bool {
    let groups: Vec<&[char]> = part.split(|c| *c == ',').collect();
    let [first, middle @ .., last] = groups.as_slice() else {
        return false;
    };
    let digits = |group: &[char], count: std::ops::RangeInclusive<usize>| {
        count.contains(&group.len()) && group.iter().all(|c| is_digit(*c))
    };
    digits(first, 1..=3) && middle.iter().all(|group| digits(group, 3..=3)) && digits(last, 2..=2)
}

/// Full cleaning of one reading: canonical form, then the two script fixes, then decimal commas.
pub(crate) fn clean(text: &str) -> String {
    decimal_comma(&fix_scripts(&canonical(text)))
}

/// How many Latin letters sit inside words that also hold Thai. Real text rarely does that, so a
/// high number means the reader mistook Thai letters for look-alikes.
pub(crate) fn mixed(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(|c| ('\u{0E01}'..='\u{0E4E}').contains(&c)))
        .map(|word| word.chars().filter(char::is_ascii_alphabetic).count())
        .sum()
}

/// The share of Thai characters that cannot be right: a mark with no letter under it, or a
/// leading vowel with no letter after it.
pub(crate) fn invalid_share(text: &str) -> f32 {
    let chars: Vec<char> = text.chars().collect();
    let is_mark =
        |c: char| matches!(c, '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}');
    let mut thai = 0usize;
    let mut bad = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        if !('\u{0E00}'..='\u{0E7F}').contains(&c) {
            continue;
        }
        thai += 1;
        let previous = if i == 0 {
            ' '
        } else {
            chars.get(i - 1).copied().unwrap_or(' ')
        };
        let before_previous = i.checked_sub(2).and_then(|p| chars.get(p)).copied();
        let supported = is_thai_consonant(previous)
            || (is_mark(previous) && before_previous.is_some_and(is_thai_consonant));
        let followed = chars.get(i + 1).is_some_and(|n| is_thai_consonant(*n));
        if (is_mark(c) && !supported) || (is_leading_vowel(c) && !followed) {
            bad += 1;
        }
    }
    if thai == 0 {
        0.0
    } else {
        bad as f32 / thai as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_use_marks_and_invisible_characters_are_mapped_or_dropped() {
        assert_eq!(canonical("ก\u{F705}"), "ก\u{0E48}");
        assert_eq!(canonical("\u{F700}"), "\u{0E10}");
        assert_eq!(canonical("a\u{200B}b\u{FEFF}c\u{00AD}d\u{2060}e"), "abcde");
        assert_eq!(canonical("a\u{00A0}b"), "a b");
    }

    #[test]
    fn marks_come_in_one_order_and_doubles_collapse() {
        // Tone mark typed before the vowel mark.
        assert_eq!(canonical("ก\u{0E49}\u{0E34}"), "ก\u{0E34}\u{0E49}");
        assert_eq!(canonical("ก\u{0E48}\u{0E48}"), "ก\u{0E48}");
        // Nikhahit goes last, tone before it.
        assert_eq!(canonical("ก\u{0E4D}\u{0E49}"), "ก\u{0E49}\u{0E4D}");
    }

    #[test]
    fn sara_am_is_composed_in_either_typed_order() {
        assert_eq!(canonical("น\u{0E4D}\u{0E49}\u{0E32}"), "น\u{0E49}\u{0E33}");
        assert_eq!(canonical("น\u{0E49}\u{0E4D}\u{0E32}"), "น\u{0E49}\u{0E33}");
        assert_eq!(canonical("ก\u{0E4D}\u{0E32}"), "ก\u{0E33}");
        // A lone nikhahit stays.
        assert_eq!(canonical("ก\u{0E4D}ข"), "ก\u{0E4D}ข");
    }

    #[test]
    fn double_sara_e_and_double_sara_am_are_single() {
        assert_eq!(canonical("\u{0E40}\u{0E40}ก"), "\u{0E41}ก");
        assert_eq!(canonical("ก\u{0E33}\u{0E33}"), "ก\u{0E33}");
    }

    #[test]
    fn nfc_maps_look_alike_symbols_and_orders_the_marks_that_can_move() {
        assert_eq!(canonical("\u{212B}"), "\u{00C5}");
        assert_eq!(canonical("\u{2126}"), "\u{03A9}");
        // Phinthu has a lower class than sara u, so it moves in front of it.
        assert_eq!(canonical("ก\u{0E38}\u{0E3A}"), "ก\u{0E3A}\u{0E38}");
    }

    #[test]
    fn spaces_lines_and_ends_are_tidied() {
        assert_eq!(canonical("  a \t  b  \r\n  c   "), "a b\nc");
        assert_eq!(canonical(""), "");
        assert_eq!(canonical("   "), "");
    }

    #[test]
    fn a_lone_w_before_a_thai_letter_becomes_pho_phan() {
        assert_eq!(fix_scripts("Wก"), "พก");
        assert_eq!(fix_scripts("w.ก"), "พ.ก");
        assert_eq!(fix_scripts("Wเก"), "พเก");
        // Inside a Latin word or before something that is not Thai, it stays.
        assert_eq!(fix_scripts("Wow ก"), "Wow ก");
        assert_eq!(fix_scripts("aWก"), "aWก");
        assert_eq!(fix_scripts("W1"), "W1");
    }

    #[test]
    fn an_o_or_zero_next_to_a_thai_digit_becomes_a_thai_zero() {
        assert_eq!(fix_scripts("๑O"), "๑๐");
        assert_eq!(fix_scripts("o๒"), "๐๒");
        assert_eq!(fix_scripts("๑0๒"), "๑๐๒");
        assert_eq!(fix_scripts("10 O"), "10 O");
    }

    #[test]
    fn a_decimal_comma_price_gets_a_point() {
        assert_eq!(decimal_comma("95,50"), "95.50");
        assert_eq!(decimal_comma("฿1,234,56 และ 7,80"), "฿1,234.56 และ 7.80");
        assert_eq!(decimal_comma("1,234,567,89"), "1,234,567.89");
    }

    #[test]
    fn other_numbers_with_commas_are_left_alone() {
        for text in [
            "1,234",
            "1,234.50",
            "12,345,678",
            "1,2",
            "1234,56",
            "95,500",
            "a,12",
            "1,23,",
            ",12",
            "1.2,34",
            "10,50.1",
        ] {
            assert_eq!(decimal_comma(text), text, "{text}");
        }
    }

    #[test]
    fn mixed_counts_latin_letters_inside_words_that_hold_thai() {
        assert_eq!(mixed("Hello world"), 0);
        assert_eq!(mixed("กุUnn ok"), 3);
        assert_eq!(mixed("ก ก"), 0);
        assert_eq!(mixed("Share ลบ"), 0);
        assert_eq!(mixed("ก1a"), 1);
    }

    #[test]
    fn invalid_share_counts_marks_with_no_letter_and_leading_vowels_with_no_letter() {
        assert_eq!(invalid_share("Hello"), 0.0);
        assert_eq!(invalid_share("กิน"), 0.0);
        // A tone mark after a vowel mark after a letter is fine.
        assert_eq!(invalid_share("ที่"), 0.0);
        assert!((invalid_share("\u{0E34}ก") - 0.5).abs() < 1e-6);
        assert!((invalid_share("ก เ") - 0.5).abs() < 1e-6);
        assert_eq!(invalid_share("เก"), 0.0);
    }

    #[test]
    fn clean_applies_every_step() {
        assert_eq!(clean("W.ก  95,50 ๑O"), "พ.ก 95.50 ๑๐");
    }

    #[test]
    fn long_odd_text_is_handled_in_one_pass() {
        let text = "1,".repeat(100_000) + &"\u{0E48}".repeat(100_000);
        assert!(!clean(&text).is_empty());
    }
}

//! One line of text while people type it: the words, the caret and what is selected.
//!
//! Places are byte offsets, always between two whole letters. A letter here is what people see as
//! one: a Thai consonant with the vowel and the tone mark above it, or an emoji made of several parts.

use std::ops::Range;

#[derive(Clone, PartialEq, Eq)]
pub struct Line {
    text: String,
    caret: usize,
    /// Where the selection began. The same as the caret when nothing is selected.
    anchor: usize,
    /// Most characters it takes.
    most: usize,
}

impl std::fmt::Debug for Line {
    /// Never prints the words: they are private.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Line({} characters)", self.text.chars().count())
    }
}

impl Line {
    /// Starts with the caret behind the last letter.
    pub fn new(words: &str, most: usize) -> Self {
        let mut line = Self {
            text: String::new(),
            caret: 0,
            anchor: 0,
            most,
        };
        line.insert(words);
        line
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Empty when nothing is selected.
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        self.text.get(self.selection()).unwrap_or_default()
    }

    /// Puts words in place of what is selected. Line breaks become blanks, and what is not wanted or
    /// does not fit is left out.
    pub fn insert(&mut self, words: &str) {
        self.cut();
        let room = self.most.saturating_sub(self.text.chars().count());
        let words: String = words
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .filter(|c| !is_unwanted(*c))
            .take(room)
            .collect();
        self.text.insert_str(self.caret, &words);
        self.put(self.caret + words.len(), false);
    }

    /// Takes out what is selected. Answers whether there was anything.
    pub fn cut(&mut self) -> bool {
        let gone = self.selection();
        if gone.is_empty() {
            return false;
        }
        self.text.replace_range(gone.clone(), "");
        self.put(gone.start, false);
        true
    }

    /// The Backspace key. A vowel or tone mark typed by mistake goes alone; anything else goes as a
    /// whole letter.
    pub fn erase_before(&mut self) {
        if self.cut() {
            return;
        }
        let before = self.text.get(..self.caret).unwrap_or_default();
        let from = match before.char_indices().next_back() {
            Some((at, c)) if is_thai_mark(c) => at,
            _ => self.before(self.caret),
        };
        self.anchor = from;
        self.cut();
    }

    /// The Delete key.
    pub fn erase_after(&mut self) {
        if !self.cut() {
            self.anchor = self.after(self.caret);
            self.cut();
        }
    }

    /// An arrow key. Without `select` it first steps out of a selection.
    pub fn step(&mut self, forward: bool, select: bool) {
        let selection = self.selection();
        let to = match (select || selection.is_empty(), forward) {
            (true, true) => self.after(self.caret),
            (true, false) => self.before(self.caret),
            (false, true) => selection.end,
            (false, false) => selection.start,
        };
        self.put(to, select);
    }

    /// As `step`, to the next of `stops`, which are where words begin or end.
    pub fn step_to(&mut self, stops: &[usize], forward: bool, select: bool) {
        let caret = self.caret;
        let to = if forward {
            stops.iter().copied().filter(|s| *s > caret).min()
        } else {
            stops.iter().copied().filter(|s| *s < caret).max()
        };
        self.go_to(
            to.unwrap_or(if forward { self.text.len() } else { 0 }),
            select,
        );
    }

    /// To a place someone pointed at. A place inside a letter counts as the one before it.
    pub fn go_to(&mut self, place: usize, select: bool) {
        let to = self.places().take_while(|p| *p <= place).last();
        self.put(to.unwrap_or(0), select);
    }

    pub fn go_to_start(&mut self, select: bool) {
        self.put(0, select);
    }

    pub fn go_to_end(&mut self, select: bool) {
        self.put(self.text.len(), select);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }

    fn put(&mut self, caret: usize, select: bool) {
        self.caret = caret;
        if !select {
            self.anchor = caret;
        }
    }

    fn before(&self, place: usize) -> usize {
        let before = self.places().take_while(|p| *p < place).last();
        before.unwrap_or(0)
    }

    fn after(&self, place: usize) -> usize {
        let after = self.places().find(|p| *p > place);
        after.unwrap_or(self.text.len())
    }

    fn places(&self) -> impl Iterator<Item = usize> {
        places(&self.text)
    }
}

/// Every place in a line where the caret can stand, from the first to the last.
pub fn places(text: &str) -> impl Iterator<Item = usize> {
    let mut joined = true;
    let inner = text.char_indices().filter_map(move |(at, c)| {
        let starts = !joined && !hangs_on(c);
        // What nobody sees at the start of a line belongs to the first letter.
        joined = c == JOINER || (joined && is_unseen(c));
        starts.then_some(at)
    });
    let end = (!text.is_empty()).then_some(text.len());
    std::iter::once(0).chain(inner).chain(end)
}

/// Glues the emoji before it and the one behind it into one.
const JOINER: char = '\u{200D}';

/// Signs that are drawn above or below the letter before them.
fn is_thai_mark(c: char) -> bool {
    matches!(c, '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}')
}

/// Never gets into a text. Control signs do nothing good there, and the signs that turn the writing
/// direction around let people read something else than what is there.
pub(crate) fn is_unwanted(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// Signs that show nothing themselves, such as the joiner in an emoji and the breaks between Thai
/// words. Unicode has a list of them ("default ignorable").
pub(crate) fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

/// Belongs to the character before it.
pub(crate) fn hangs_on(c: char) -> bool {
    is_thai_mark(c)
        || is_unseen(c)
        || matches!(
            c,
            '\u{0300}'..='\u{036F}'
                | '\u{1AB0}'..='\u{1AFF}'
                | '\u{1DC0}'..='\u{1DFF}'
                | '\u{20D0}'..='\u{20FF}'
                | '\u{FE20}'..='\u{FE2F}'
                | '\u{1F3FB}'..='\u{1F3FF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &str) -> Line {
        Line::new(words, 100)
    }

    fn stops(words: &str) -> Vec<&str> {
        let line = line(words);
        let places: Vec<usize> = line.places().collect();
        places
            .windows(2)
            .map(|p| words.get(p[0]..p[1]).unwrap())
            .collect()
    }

    #[test]
    fn the_caret_never_stops_inside_a_thai_letter() {
        assert_eq!(stops("ที่นี่"), ["ที่", "นี่"]);
        assert_eq!(stops("เก็บน้ำ"), ["เ", "ก็", "บ", "น้", "ำ"]);
        assert_eq!(stops("ab ค"), ["a", "b", " ", "ค"]);
        assert!(stops("").is_empty());
    }

    #[test]
    fn emoji_made_of_parts_are_one_letter() {
        assert_eq!(
            stops("a👨\u{200D}👩\u{200D}👧b"),
            ["a", "👨\u{200D}👩\u{200D}👧", "b"]
        );
        assert_eq!(stops("👍🏽x"), ["👍🏽", "x"]);
        assert_eq!(stops("e\u{301}!"), ["e\u{301}", "!"]);
    }

    #[test]
    fn backspace_takes_a_tone_mark_first_and_delete_the_whole_letter() {
        let mut l = line("ที่");
        l.erase_before();
        assert_eq!(l.text(), "ที");
        l.erase_before();
        l.erase_before();
        assert_eq!((l.text(), l.caret()), ("", 0));
        l.erase_before();
        l.erase_after();
        assert_eq!(l.text(), "");

        let mut l = line("ที่นี่");
        l.go_to_start(false);
        l.erase_after();
        assert_eq!(l.text(), "นี่");
    }

    #[test]
    fn typing_replaces_what_is_selected() {
        let mut l = line("หนึ่ง สอง");
        l.step(false, true);
        l.step(false, true);
        assert_eq!(l.selected(), "อง");
        l.insert("าม");
        assert_eq!(l.text(), "หนึ่ง สาม");
        assert!(l.selection().is_empty());
        l.select_all();
        l.insert("x");
        assert_eq!((l.text(), l.caret()), ("x", 1));
    }

    #[test]
    fn arrows_leave_a_selection_at_the_side_they_point_to() {
        let mut l = line("abcd");
        l.go_to(1, false);
        l.go_to(3, true);
        let held = l.clone();
        l.step(false, false);
        assert_eq!(l.caret(), 1);
        l = held;
        l.step(true, false);
        assert_eq!((l.caret(), l.selected()), (3, ""));
    }

    #[test]
    fn line_breaks_and_control_signs_never_get_in() {
        let l = line("one\r\ntwo\tthree\u{7}");
        assert_eq!(l.text(), "one  two three");
    }

    #[test]
    fn signs_that_turn_the_direction_around_never_get_in() {
        let l = line("\u{FEFF}a\u{202E}b\u{2066}c\u{2069}\u{200F}\u{061C}d");
        assert_eq!(l.text(), "abcd");
        // They do not use up the room either.
        let l = Line::new("\u{202E}\u{202E}\u{202E}กขค", 3);
        assert_eq!(l.text(), "กขค");
        // These are part of how words and emoji are written.
        for kept in ["กด\u{200B}ปุ่ม", "👩\u{200D}👧"] {
            assert_eq!(line(kept).text(), kept);
        }
    }

    #[test]
    fn the_caret_never_stops_twice_at_one_spot() {
        assert_eq!(stops("กด\u{200B}ปุ่ม"), ["ก", "ด\u{200B}", "ปุ่", "ม"]);
        assert_eq!(stops("\u{200B}กด"), ["\u{200B}ก", "ด"]);
        assert_eq!(stops("a\u{AD}b"), ["a\u{AD}", "b"]);
        let mut l = line("กด\u{200B}");
        l.erase_before();
        assert_eq!(l.text(), "ก");
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let mut l = Line::new("กขคง", 3);
        assert_eq!(l.text(), "กขค");
        l.insert("จ");
        assert_eq!(l.text(), "กขค");
        l.select_all();
        l.insert("กขคง");
        assert_eq!(l.text(), "กขค");
    }

    #[test]
    fn pointing_into_a_letter_lands_before_it() {
        let mut l = line("ที่นี่");
        l.go_to(4, false);
        assert_eq!(l.caret(), 0);
        l.go_to(999, false);
        assert_eq!(l.caret(), l.text().len());
    }

    #[test]
    fn steps_by_word_use_the_stops_and_then_the_ends() {
        let mut l = line("one two");
        l.step_to(&[4], false, false);
        assert_eq!(l.caret(), 4);
        l.step_to(&[4], false, false);
        assert_eq!(l.caret(), 0);
        l.step_to(&[4], true, true);
        assert_eq!(l.selected(), "one ");
        l.step_to(&[4], true, false);
        assert_eq!(l.caret(), 7);
    }
}

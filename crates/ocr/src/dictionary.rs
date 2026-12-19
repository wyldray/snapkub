//! The characters a reader can say, and the class numbers it says them with.

use crate::models;

/// How many classes a reader answers with: nothing, the 528 characters and the space.
pub const CLASS_COUNT: usize = 530;

/// Class 0 means "nothing here". Classes 1 to 528 are the dictionary lines in order. The last
/// class is the space, which the dictionary file leaves out.
pub struct Dictionary {
    characters: Vec<char>,
}

impl Dictionary {
    pub fn new() -> Self {
        Self::from_text(models::DICTIONARY)
    }

    fn from_text(text: &str) -> Self {
        let mut characters = vec!['\0'];
        // Only the first character of a line counts, so a damaged line cannot shift the classes.
        characters.extend(
            text.lines()
                .filter(|line| !line.is_empty())
                .filter_map(|line| line.chars().next()),
        );
        characters.push(' ');
        Self { characters }
    }

    /// The character of a class. The "nothing" class and classes past the end say nothing.
    pub fn character(&self, class: usize) -> Option<char> {
        if class == 0 {
            return None;
        }
        self.characters.get(class).copied()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.characters.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dictionary_has_528_characters_plus_nothing_and_space() {
        let dictionary = Dictionary::new();
        assert_eq!(dictionary.len(), CLASS_COUNT);
        assert_eq!(
            models::DICTIONARY.lines().filter(|l| !l.is_empty()).count(),
            528
        );
        assert!(models::DICTIONARY.lines().all(|l| l.chars().count() == 1));
    }

    #[test]
    fn known_classes_name_the_characters_the_report_checked() {
        let dictionary = Dictionary::new();
        for (class, expected) in [
            (1, '!'),
            (16, '0'),
            (32, 'A'),
            (62, 'a'),
            (442, 'ก'),
            (491, 'ำ'),
            (499, '฿'),
            (519, '๕'),
            (529, ' '),
        ] {
            assert_eq!(dictionary.character(class), Some(expected), "class {class}");
        }
    }

    #[test]
    fn nothing_and_classes_past_the_end_say_nothing() {
        let dictionary = Dictionary::new();
        assert_eq!(dictionary.character(0), None);
        assert_eq!(dictionary.character(CLASS_COUNT), None);
        assert_eq!(dictionary.character(usize::MAX), None);
    }

    #[test]
    fn a_line_with_two_characters_does_not_shift_the_classes() {
        let dictionary = Dictionary::from_text("ab\n\nc\n");
        assert_eq!(dictionary.character(1), Some('a'));
        assert_eq!(dictionary.character(2), Some('c'));
        assert_eq!(dictionary.character(3), Some(' '));
    }
}

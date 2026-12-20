//! What a person can put on a picture, and the look the design gives each kind.

use std::sync::Arc;

use super::badge::Badge;
use super::course::Course;
use super::figure::Figure;
use super::geom::PicPoint;
use super::geom::PicRect;
use super::head::Head;
use super::icon::Icon;
use super::line::Line;
use super::stroke::Stroke;
use crate::picture::Picture;
use crate::typing::{is_unseen, is_unwanted};

/// The highlighter lets the picture show through its box at this strength.
pub const HIGHLIGHTER_ALPHA: f32 = 0.38;
/// A step number sits in a disc of this size with a label of this size.
pub const BADGE_RADIUS: f32 = 17.0;
pub const BADGE_FONT_SIZE: f32 = 19.0;

/// Longest text in one mark, counted in characters. A paragraph fits; a pasted page does not.
pub const MAX_TEXT_CHARS: usize = 3_000;
/// Longest name of a font. Windows itself allows 32 characters in most places.
pub const MAX_FONT_NAME_CHARS: usize = 100;
/// Lettering of other fonts grow until they look as large as those of our own, but not more than this.
pub const MAX_FONT_GROWTH: f32 = 1.45;

/// The six colours the design offers, in its order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Swatch {
    #[default]
    Orange,
    White,
    Yellow,
    Green,
    Blue,
    Black,
}

/// How large the letters of a text are. People know these sizes from other programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSize(u8);

/// What the letters of a text look like.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lettering {
    /// `None` is the app's own font.
    pub font: Option<FontName>,
    pub size: TextSize,
}

/// Names a mark for as long as it lives in a document and its undo line. A number is never reused inside one document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MarkId(pub(super) u32);

/// Plain text as people typed it, minus anything that is not meant to be seen.
#[derive(Clone, PartialEq, Eq)]
pub struct Text(Arc<str>);

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Pen {
        stroke: Stroke,
        colour: Swatch,
        line: Line,
    },
    Highlighter {
        rect: PicRect,
        colour: Swatch,
    },
    Arrow {
        from: PicPoint,
        to: PicPoint,
        course: Course,
        colour: Swatch,
        line: Line,
        head: Head,
    },
    Figure {
        rect: PicRect,
        colour: Swatch,
        /// Of no use while it is filled.
        line: Line,
        figure: Figure,
        /// Full of colour, or only a line.
        is_filled: bool,
    },
    /// Always square.
    Icon {
        rect: PicRect,
        colour: Swatch,
        /// Icons have no gaps in their lines: they are too small to be known with them.
        line: Line,
        icon: Icon,
    },
    /// Another picture, whose colours are `Picture::weakened`.
    Picture {
        rect: PicRect,
        picture: Picture,
    },
    /// `at` is where the first line's baseline starts, as the design places it.
    Text {
        at: PicPoint,
        text: Text,
        colour: Swatch,
        letters: Lettering,
    },
    /// The number is not stored: it is the place among the step numbers, so deleting one closes the gap.
    Step {
        /// The middle of the number.
        at: PicPoint,
        colour: Swatch,
        badge: Badge,
        /// The direction of the tip, as an angle that grows from the right towards the bottom. Badges
        /// without a tip keep it for the next one.
        aim: f32,
    },
    /// Solid bar over private data. Its colour is not a choice: it must always hide.
    Cover {
        rect: PicRect,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: MarkId,
    pub shape: Shape,
}

impl Swatch {
    pub const ALL: [Self; 6] = [
        Self::Orange,
        Self::White,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Black,
    ];

    /// Ink colour of the design, which text and covers also use.
    pub const INK_ARGB: u32 = 0xFF23_1F1D;

    pub const fn argb(self) -> u32 {
        match self {
            Self::Orange => 0xFFFF_6413,
            Self::White => 0xFFFF_FFFF,
            Self::Yellow => 0xFFFF_C700,
            Self::Green => 0xFF12_805C,
            Self::Blue => 0xFF24_60D8,
            Self::Black => Self::INK_ARGB,
        }
    }

    /// For settings.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Orange => "orange",
            Self::White => "white",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Black => "black",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|swatch| swatch.key() == key)
    }

    /// White on white or yellow cannot be read, so those two get dark digits.
    pub const fn badge_label_argb(self) -> u32 {
        match self {
            Self::White | Self::Yellow => Self::INK_ARGB,
            _ => 0xFFFF_FFFF,
        }
    }
}

impl Default for TextSize {
    /// Reads well next to the interface in most pictures.
    fn default() -> Self {
        Self(24)
    }
}

impl TextSize {
    pub const ALL: [Self; 16] = [
        Self(12),
        Self(14),
        Self(16),
        Self(18),
        Self(20),
        Self(24),
        Self(28),
        Self(32),
        Self(36),
        Self(42),
        Self(48),
        Self(56),
        Self(64),
        Self(72),
        Self(96),
        Self(120),
    ];

    /// In design units.
    pub fn units(self) -> f32 {
        f32::from(self.0)
    }

    /// Between the places where two lines stand.
    pub fn line_height(self) -> f32 {
        1.5 * self.units()
    }

    pub fn larger(self) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.0 > self.0)
    }

    pub fn smaller(self) -> Option<Self> {
        Self::ALL.into_iter().rev().find(|size| size.0 < self.0)
    }

    /// For people and for settings.
    pub fn number(self) -> u8 {
        self.0
    }

    pub fn from_number(number: u64) -> Option<Self> {
        let is_it = |size: &Self| u64::from(size.0) == number;
        Self::ALL.into_iter().find(is_it)
    }
}

impl Text {
    /// Removes what does not belong into a text, keeps its lines and cuts to `MAX_TEXT_CHARS`.
    /// `None` when nothing is left that can be seen, because nobody could find or pick such a mark.
    pub fn new(raw: &str) -> Option<Self> {
        let cleaned: String = raw
            .chars()
            .filter(|c| *c == '\n' || !is_unwanted(*c))
            .take(MAX_TEXT_CHARS)
            .collect();
        let shows = cleaned.chars().any(|c| !c.is_whitespace() && !is_unseen(c));
        shows.then(|| Self(Arc::from(cleaned.trim())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of a font on this machine. The font may be gone by the time something is drawn with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontName(Arc<str>);

impl FontName {
    /// `None` for what cannot be the name of a font.
    pub fn new(raw: &str) -> Option<Self> {
        let name = raw.trim();
        let fits = name.chars().nth(MAX_FONT_NAME_CHARS).is_none();
        (!name.is_empty() && fits && !name.chars().any(is_unwanted)).then(|| Self(Arc::from(name)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Text {
    /// Never prints the words: a note on a picture can be private.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Text({} chars)", self.0.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_loses_control_characters_but_keeps_lines_and_thai() {
        let t = Text::new("  สวัสดี\r\n\tworld\u{7}\u{0} ").unwrap();
        assert_eq!(t.as_str(), "สวัสดี\nworld");
    }

    #[test]
    fn text_is_cut_by_characters_not_bytes() {
        let long = "ก".repeat(MAX_TEXT_CHARS + 50);
        let t = Text::new(&long).unwrap();
        assert_eq!(t.as_str().chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn blank_text_is_nothing() {
        assert!(Text::new(" \n\t\u{1} ").is_none());
        assert!(Text::new("").is_none());
    }

    #[test]
    fn text_that_nobody_can_see_is_nothing() {
        for raw in [
            "\u{200B}",
            "\u{202E}",
            "\u{FEFF}\u{200D}",
            " \u{200B}\n\u{2060} ",
            "\u{3164}",
            "\u{FE0F}",
        ] {
            assert!(Text::new(raw).is_none(), "{}", raw.escape_unicode());
        }
    }

    #[test]
    fn text_cannot_be_turned_around_but_keeps_emoji_and_word_breaks() {
        let t = Text::new("\u{FEFF}exe.\u{202E}gpj\u{2069}").unwrap();
        assert_eq!(t.as_str(), "exe.gpj");
        for kept in ["กด\u{200B}ปุ่ม", "👨\u{200D}👩\u{200D}👧", "❤\u{FE0F}"] {
            assert_eq!(Text::new(kept).unwrap().as_str(), kept);
        }
    }

    #[test]
    fn only_what_can_be_the_name_of_a_font_is_one() {
        assert_eq!(
            FontName::new(" TH Sarabun New ").unwrap().as_str(),
            "TH Sarabun New"
        );
        let longest = "ก".repeat(MAX_FONT_NAME_CHARS);
        assert!(FontName::new(&longest).is_some());
        for raw in [
            "",
            "  ",
            "Ari\u{0}al",
            "\u{202E}lairA",
            &format!("{longest}ก"),
        ] {
            assert!(FontName::new(raw).is_none(), "{}", raw.escape_unicode());
        }
    }

    #[test]
    fn letters_grow_and_shrink_step_by_step_and_stop_at_both_ends() {
        let usual = TextSize::default();
        assert_eq!(usual.larger().and_then(TextSize::smaller), Some(usual));
        let [smallest, .., largest] = TextSize::ALL;
        assert_eq!((smallest.smaller(), largest.larger()), (None, None));
        assert!(TextSize::ALL.is_sorted_by_key(|size| size.number()));
        for size in TextSize::ALL {
            assert_eq!(TextSize::from_number(size.number().into()), Some(size));
        }
        assert_eq!(TextSize::from_number(25), None);
    }

    #[test]
    fn debug_never_shows_the_words() {
        let shown = format!("{:?}", Text::new("secret plan").unwrap());
        assert!(!shown.contains("secret"));
    }

    #[test]
    fn the_design_palette_and_label_colours() {
        assert_eq!(Swatch::default().argb(), 0xFFFF_6413);
        assert_eq!(Swatch::ALL.len(), 6);
        assert_eq!(Swatch::Yellow.badge_label_argb(), Swatch::INK_ARGB);
        assert_eq!(Swatch::Green.badge_label_argb(), 0xFFFF_FFFF);
    }
}

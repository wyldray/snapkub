//! The fonts that are installed on this machine. Anyone can make a font, so nothing that one says
//! about itself is taken for granted, and one that cannot be read only leaves itself out.

use std::{
    ops::RangeInclusive,
    sync::{Mutex, PoisonError},
};

use domain::document::{FontName, MAX_FONT_GROWTH, MAX_FONT_NAME_CHARS};
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FONT_METRICS, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_WEIGHT_NORMAL, DWRITE_GLYPH_METRICS, IDWriteFont, IDWriteFontCollection1,
        IDWriteLocalizedStrings,
    },
    core::{BOOL, HSTRING, w},
};

/// More than this nobody looks through.
const MOST_FONTS: usize = 2_000;
/// The first letter of the Thai alphabet. Whoever drew it drew the others, too.
const THAI_LETTER: u32 = 0x0E01;

/// Letters of other fonts are at most this much smaller or larger than their makers meant them.
const GROWTH: RangeInclusive<f32> = 0.8..=MAX_FONT_GROWTH;

/// What letters are drawn with: the app's own font, or one of this machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct Face(Option<&'static Known>);

/// A font that something was drawn with.
#[derive(Debug)]
struct Known {
    name: Box<str>,
    growth: f32,
}

impl Face {
    pub const OWN: Self = Self(None);

    /// Styles are copied all the time and are compared by their face. So every name that was ever
    /// drawn is kept once, until the app ends: a few bytes for each font that people looked at.
    ///
    /// `growth` tells by how much its letters have to grow to look as large as ours.
    pub(crate) fn named(name: &FontName, growth: impl FnOnce() -> f32) -> Self {
        static ALL: Mutex<Vec<&Known>> = Mutex::new(Vec::new());
        let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
        let name = name.as_str();
        if let Some(known) = all.iter().find(|known| &*known.name == name) {
            return Self(Some(known));
        }
        if all.len() >= MOST_FONTS {
            return Self::OWN;
        }
        let known: &Known = Box::leak(Box::new(Known {
            name: Box::from(name),
            growth: growth().clamp(*GROWTH.start(), *GROWTH.end()),
        }));
        all.push(known);
        Self(Some(known))
    }

    pub(crate) fn name(self) -> Option<&'static str> {
        self.0.map(|known| &*known.name)
    }

    /// The size at which letters look as large as ours do at `size`. Thai fonts are often drawn so
    /// small that nobody could read them next to others.
    pub fn grown(self, size: f32) -> f32 {
        size * self.0.map_or(1.0, |known| known.growth)
    }
}

impl PartialEq for Face {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
}

impl Eq for Face {}

/// How high letters of this font are, as a share of its size: the first Thai one, or else a small x.
pub(crate) fn letter_height(all: &IDWriteFontCollection1, name: &str, thai: bool) -> Option<f32> {
    let letter = if thai { THAI_LETTER } else { u32::from('x') };
    let (mut index, mut exists) = (0, BOOL::default());
    let (mut glyph, mut shape) = (0, DWRITE_GLYPH_METRICS::default());
    let mut design = DWRITE_FONT_METRICS::default();
    // SAFETY: ordinary COM calls on live objects. Everything pointed at outlives its call, and one
    // letter asks for one glyph.
    unsafe {
        all.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists)
            .ok()?;
        let font = regular(all, exists.as_bool().then_some(index)?)?;
        if !font.HasCharacter(letter).ok()?.as_bool() {
            return None;
        }
        let face = font.CreateFontFace().ok()?;
        face.GetGlyphIndices(&letter, 1, &mut glyph).ok()?;
        face.GetDesignGlyphMetrics(&glyph, 1, &mut shape, false)
            .ok()?;
        face.GetMetrics(&mut design);
    }
    let around = shape.topSideBearing.checked_add(shape.bottomSideBearing)?;
    let high = i64::from(shape.advanceHeight) - i64::from(around);
    (high > 0 && design.designUnitsPerEm > 0)
        .then(|| high as f32 / f32::from(design.designUnitsPerEm))
}

fn regular(all: &IDWriteFontCollection1, index: u32) -> Option<IDWriteFont> {
    // SAFETY: ordinary COM calls on live objects.
    unsafe {
        let family = all.GetFontFamily(index).ok()?;
        family
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .ok()
    }
}

/// A font that people can choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: FontName,
    pub has_thai: bool,
    /// It has the letters of its own name. Fonts made of signs do not.
    pub writes_its_name: bool,
}

/// All fonts that can be chosen, by name.
pub(crate) fn installed(all: &IDWriteFontCollection1) -> Vec<Installed> {
    // SAFETY: an ordinary COM call.
    let count = unsafe { all.GetFontFamilyCount() };
    let mut fonts: Vec<Installed> = (0..count)
        .filter_map(|i| read(all, i))
        .take(MOST_FONTS)
        .collect();
    fonts.sort_by_cached_key(|font| font.name.as_str().to_lowercase());
    fonts.dedup_by(|a, b| a.name == b.name);
    fonts
}

fn read(all: &IDWriteFontCollection1, index: u32) -> Option<Installed> {
    // SAFETY: ordinary COM calls on live objects.
    unsafe {
        let family = all.GetFontFamily(index).ok()?;
        let name = FontName::new(&name_in(&family.GetFamilyNames().ok()?)?)?;
        let font = regular(all, index)?;
        let has = |letter: u32| font.HasCharacter(letter).is_ok_and(BOOL::as_bool);
        let letters = name.as_str().chars().filter(|c| !c.is_whitespace());
        Some(Installed {
            has_thai: has(THAI_LETTER),
            writes_its_name: !font.IsSymbolFont().as_bool()
                && letters.clone().all(|letter| has(u32::from(letter))),
            name,
        })
    }
}

/// The name that programs know it by, which is the English one if there is one.
fn name_in(names: &IDWriteLocalizedStrings) -> Option<String> {
    let (mut index, mut exists) = (0, BOOL::default());
    // SAFETY: everything pointed at outlives its call, and the buffer has room for the end mark.
    unsafe {
        let found = names.FindLocaleName(w!("en-us"), &mut index, &mut exists);
        if found.is_err() || !exists.as_bool() {
            index = 0;
        }
        let length = names.GetStringLength(index).ok()? as usize;
        // A letter takes at most two units.
        if length > 2 * MAX_FONT_NAME_CHARS {
            return None;
        }
        let mut name = vec![0; length + 1];
        names.GetString(index, &mut name).ok()?;
        String::from_utf16(name.get(..length)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::painter::{Studio, Type};

    fn name(name: &str) -> FontName {
        FontName::new(name).unwrap()
    }

    #[test]
    fn a_name_is_the_same_face_every_time() {
        // Names that no font has: the faces are known to all tests.
        let face = |named: &str| Face::named(&name(named), || 50.0);
        let vast = face("Vast");
        assert_eq!(vast, face("Vast"));
        assert_ne!(vast, face("Vaster"));
        // Whatever a font says about itself, its letters stay in bounds.
        assert_eq!(vast.grown(1.0), MAX_FONT_GROWTH);
        assert_ne!(vast, Face::OWN);
    }

    #[test]
    fn the_list_has_the_fonts_of_windows_in_order_and_knows_thai() {
        let fonts = Studio::new().unwrap().installed_fonts();
        let find = |wanted: &str| fonts.iter().find(|f| f.name.as_str() == wanted);
        assert!(find("Leelawadee UI").is_some_and(|f| f.has_thai && f.writes_its_name));
        assert!(find("Arial").is_some_and(|f| !f.has_thai && f.writes_its_name));
        assert!(find("Wingdings").is_some_and(|f| !f.writes_its_name));
        let names: Vec<_> = fonts
            .iter()
            .map(|f| f.name.as_str().to_lowercase())
            .collect();
        assert!(names.is_sorted());
    }

    #[test]
    fn letters_come_from_the_font_and_a_missing_one_is_replaced_by_our_own() {
        let studio = Studio::new().unwrap();
        let wide = |font: Option<&str>| {
            let face = studio.face(font.map(name).as_ref());
            let style = Type {
                face,
                ..Type::medium(40.0)
            };
            studio.measure("illicit", style)
        };
        assert!(wide(Some("Courier New")) > 1.3 * wide(Some("Arial")));
        assert_eq!(studio.face(Some(&name("No Such Font 123"))), Face::OWN);
        assert_eq!(wide(Some("No Such Font 123")), wide(None));
    }

    #[test]
    fn small_letters_grow_until_they_look_as_large_as_ours() {
        let studio = Studio::new().unwrap();
        let grown = |font: &str| studio.face(Some(&name(font))).grown(1.0);
        assert!((0.8..1.3).contains(&grown("Leelawadee UI")));
        assert!((0.8..1.3).contains(&grown("Arial")));
        // Comes with Windows only where somebody asked for it.
        let has = |f: &Installed| f.name.as_str() == "Angsana New";
        if studio.installed_fonts().iter().any(has) {
            assert!((1.2..1.5).contains(&grown("Angsana New")));
        }
    }
}

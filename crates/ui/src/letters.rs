//! Where the letters of a line of text are. DirectWrite knows; this asks it and turns its counting in
//! UTF-16 units into places in a Rust string.

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_CLUSTER_METRICS, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_WRAP, IDWriteTextLayout,
};

/// One line of text, laid out.
pub struct Letters {
    layout: IDWriteTextLayout,
    /// For every UTF-16 unit, and for the end: which byte of the text it belongs to.
    bytes: Vec<usize>,
    width: f32,
    baseline: f32,
}

impl Letters {
    pub(crate) fn new(text: &str, layout: IDWriteTextLayout) -> windows::core::Result<Self> {
        let mut all = DWRITE_TEXT_METRICS::default();
        // SAFETY: `all` outlives the call.
        unsafe { layout.GetMetrics(&mut all)? };
        let first = lines(&layout)?.first().copied().unwrap_or_default();
        Ok(Self {
            bytes: units(text),
            width: all.widthIncludingTrailingWhitespace,
            baseline: first.baseline,
            layout,
        })
    }

    pub(crate) fn layout(&self) -> &IDWriteTextLayout {
        &self.layout
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    /// From the top of the line down to where the letters stand.
    pub fn baseline(&self) -> f32 {
        self.baseline
    }

    /// How far from the start of the line a place in the text is.
    pub fn x_of(&self, byte: usize) -> f32 {
        let unit = self.bytes.partition_point(|b| *b < byte);
        let (mut x, mut y) = (0.0, 0.0);
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: everything pointed at outlives the call.
        let done = unsafe {
            self.layout
                .HitTestTextPosition(unit as u32, false, &mut x, &mut y, &mut hit)
        };
        if done.is_ok() { x } else { 0.0 }
    }

    /// The place between two letters that is nearest to `x`.
    pub fn place_at(&self, x: f32) -> usize {
        let mut trailing = windows::core::BOOL(0);
        let mut inside = windows::core::BOOL(0);
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: everything pointed at outlives the call.
        let done = unsafe {
            self.layout
                .HitTestPoint(x, 0.0, &mut trailing, &mut inside, &mut hit)
        };
        if done.is_err() {
            return 0;
        }
        let behind = if trailing.as_bool() { hit.length } else { 0 };
        self.byte((hit.textPosition + behind) as usize)
    }

    /// Where a new word can begin. Windows finds these in Thai as well, which has no blanks between
    /// words.
    pub fn word_stops(&self) -> Vec<usize> {
        /// The lowest bit of the field: a line may break behind this cluster.
        const CAN_BREAK_AFTER: u16 = 1;
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); self.bytes.len()];
        let mut count = 0;
        // SAFETY: there is room for one cluster per unit, and there are never more.
        let done = unsafe {
            self.layout
                .GetClusterMetrics(Some(&mut clusters), &mut count)
        };
        if done.is_err() {
            return Vec::new();
        }
        let mut unit = 0;
        clusters
            .iter()
            .take(count as usize)
            .filter_map(|c| {
                unit += usize::from(c.length);
                (c._bitfield & CAN_BREAK_AFTER != 0).then(|| self.byte(unit))
            })
            .collect()
    }

    fn byte(&self, unit: usize) -> usize {
        let last = self.bytes.last().copied().unwrap_or(0);
        self.bytes.get(unit).copied().unwrap_or(last)
    }
}

/// `text` with a line break wherever the layout has to begin a new line to stay within `width`.
pub(crate) fn wrapped(
    text: &str,
    layout: &IDWriteTextLayout,
    width: f32,
) -> windows::core::Result<String> {
    // SAFETY: ordinary COM calls.
    unsafe {
        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        layout.SetMaxWidth(width.max(1.0))?;
    }
    let bytes = units(text);
    let mut unit = 0;
    let mut out = String::with_capacity(text.len() + 8);
    let mut from = 0;
    for line in lines(layout)? {
        unit += line.length as usize;
        let to = bytes.get(unit).copied().unwrap_or(text.len());
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(text.get(from..to).unwrap_or_default());
        from = to;
    }
    Ok(out)
}

fn lines(layout: &IDWriteTextLayout) -> windows::core::Result<Vec<DWRITE_LINE_METRICS>> {
    let mut count = 0;
    // SAFETY: the first call only counts, and the second gets exactly that much room.
    unsafe {
        // Without room it reports failure, but it fills in the count.
        let _ = layout.GetLineMetrics(None, &mut count);
        let mut lines = vec![DWRITE_LINE_METRICS::default(); count as usize];
        layout.GetLineMetrics(Some(&mut lines), &mut count)?;
        Ok(lines)
    }
}

fn units(text: &str) -> Vec<usize> {
    text.char_indices()
        .flat_map(|(at, c)| std::iter::repeat_n(at, c.len_utf16()))
        .chain(std::iter::once(text.len()))
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::painter::{Studio, Type};

    const STYLE: Type = Type::medium(18.0);

    #[test]
    fn places_and_distances_agree() {
        let studio = Studio::new().unwrap();
        let text = "ที่นี่ ok";
        let letters = studio.letters(text, STYLE).unwrap();
        let second = "ที่".len();
        assert_eq!(letters.x_of(0), 0.0);
        assert!(letters.x_of(second) > 5.0);
        assert!((letters.x_of(text.len()) - letters.width()).abs() < 0.01);
        assert_eq!(letters.place_at(letters.x_of(second) + 0.5), second);
        assert_eq!(letters.place_at(-50.0), 0);
        assert_eq!(letters.place_at(9999.0), text.len());
        assert!(letters.baseline() > STYLE.size * 0.5);
    }

    #[test]
    fn emoji_take_two_units_but_one_place() {
        let studio = Studio::new().unwrap();
        let letters = studio.letters("a👍b", STYLE).unwrap();
        assert_eq!(letters.place_at(letters.x_of(5) + 0.5), 5);
        assert!(letters.x_of(5) > letters.x_of(1));
    }

    #[test]
    fn thai_words_are_found_without_blanks() {
        let studio = Studio::new().unwrap();
        let letters = studio.letters("กดปุ่มบันทึก now", STYLE).unwrap();
        let stops = letters.word_stops();
        assert!(stops.contains(&"กดปุ่ม".len()), "{stops:?}");
        assert!(stops.contains(&"กดปุ่มบันทึก ".len()), "{stops:?}");
    }

    #[test]
    fn an_empty_line_has_a_place_for_the_caret() {
        let studio = Studio::new().unwrap();
        let letters = studio.letters("", STYLE).unwrap();
        assert_eq!((letters.x_of(0), letters.place_at(40.0)), (0.0, 0));
        assert!(letters.word_stops().iter().all(|s| *s == 0));
    }

    #[test]
    fn wrapping_breaks_between_words_and_loses_nothing() {
        let studio = Studio::new().unwrap();
        let text = "กดปุ่มบันทึกเพื่อเก็บภาพนี้ไว้ในเครื่อง";
        let whole = studio.measure(text, STYLE);
        assert_eq!(studio.wrapped(text, STYLE, whole + 1.0).unwrap(), text);
        let narrow = studio.wrapped(text, STYLE, whole * 0.4).unwrap();
        assert!(narrow.lines().count() >= 3);
        assert_eq!(narrow.replace('\n', ""), text);
        for line in narrow.lines() {
            assert!(studio.measure(line.trim_end(), STYLE) <= whole * 0.4 + 0.5);
        }
    }
}

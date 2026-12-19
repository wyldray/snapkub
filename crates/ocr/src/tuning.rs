//! The numbers that decide how the reader looks at a picture. The defaults are the measured ones:
//! on the ten test pictures, the same pictures on three screen sizes and a sweep of sixty
//! pictures over three fonts, two themes and ten sizes. Changing them is for experiments; the
//! reader keeps every bound whatever they say.

/// How the reader finds and reads lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// Detector pixels per picture pixel for pictures too big to enlarge.
    pub scale: f32,
    /// How far a small picture may be enlarged. The aim is a long side of 1280 detector pixels.
    pub enlarge_limit: f32,
    /// The size of one tile, in detector pixels. Memory depends on this and not on the picture.
    pub tile_width: usize,
    pub tile_height: usize,
    /// How far neighbouring tiles overlap, in detector pixels.
    pub overlap: usize,
    /// A detector pixel counts as text above this chance.
    pub threshold: f32,
    /// A blob counts as a line when its pixels have at least this much chance on average.
    pub box_threshold: f32,
    /// How far a box grows to take in a line's edges, as a multiple of area over perimeter.
    pub unclip: f32,
    /// The shortest side of a blob, in detector pixels, before it is thrown away.
    pub min_side: f32,
    /// Extra height for a box, as a share of its height, because Thai marks stand above and below.
    pub vertical_padding: f32,
    /// A line is cut out this many times larger than the picture shows it, then resized to 48
    /// rows. Zero cuts it at 48 rows straight away.
    pub crop_enlarge: f32,
    /// Lines the reader is less sure of than this are dropped.
    pub drop_below: f32,
    /// Whether lines with Latin letters inside Thai words are read again by the second reader.
    pub second_reader: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            scale: 1.0,
            enlarge_limit: 1.0,
            tile_width: 640,
            tile_height: 640,
            overlap: 96,
            threshold: 0.2,
            box_threshold: 0.4,
            unclip: 2.0,
            min_side: 3.0,
            vertical_padding: 0.0,
            crop_enlarge: 2.0,
            drop_below: 0.5,
            second_reader: true,
        }
    }
}

impl Tuning {
    /// The same numbers with anything that would break the reader put back in range.
    pub(crate) fn sanitised(&self) -> Self {
        let finite = |value: f32, least: f32, most: f32, fallback: f32| {
            if value.is_finite() {
                value.clamp(least, most)
            } else {
                fallback
            }
        };
        let defaults = Self::default();
        Self {
            scale: finite(self.scale, 0.1, 4.0, defaults.scale),
            enlarge_limit: finite(self.enlarge_limit, 0.1, 4.0, defaults.enlarge_limit),
            tile_width: self.tile_width.clamp(64, 2048),
            tile_height: self.tile_height.clamp(64, 2048),
            overlap: self.overlap.min(512),
            threshold: finite(self.threshold, 0.0, 1.0, defaults.threshold),
            box_threshold: finite(self.box_threshold, 0.0, 1.0, defaults.box_threshold),
            unclip: finite(self.unclip, 0.0, 8.0, defaults.unclip),
            min_side: finite(self.min_side, 1.0, 64.0, defaults.min_side),
            vertical_padding: finite(self.vertical_padding, 0.0, 2.0, defaults.vertical_padding),
            crop_enlarge: finite(self.crop_enlarge, 0.0, 4.0, defaults.crop_enlarge),
            drop_below: finite(self.drop_below, 0.0, 1.0, defaults.drop_below),
            second_reader: self.second_reader,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_numbers_are_put_back_in_range() {
        let odd = Tuning {
            scale: f32::NAN,
            enlarge_limit: f32::INFINITY,
            tile_width: 0,
            tile_height: usize::MAX,
            overlap: usize::MAX,
            threshold: -3.0,
            box_threshold: f32::NEG_INFINITY,
            unclip: 1e30,
            min_side: 0.0,
            vertical_padding: f32::NAN,
            crop_enlarge: 0.0,
            drop_below: 7.0,
            second_reader: false,
        };
        let fixed = odd.sanitised();
        assert_eq!(fixed.scale, Tuning::default().scale);
        assert_eq!(fixed.enlarge_limit, Tuning::default().enlarge_limit);
        assert_eq!(
            (fixed.tile_width, fixed.tile_height, fixed.overlap),
            (64, 2048, 512)
        );
        assert_eq!(
            (fixed.threshold, fixed.drop_below, fixed.unclip),
            (0.0, 1.0, 8.0)
        );
        assert_eq!(fixed.box_threshold, Tuning::default().box_threshold);
        assert_eq!((fixed.min_side, fixed.crop_enlarge), (1.0, 0.0));
        assert!(!fixed.second_reader);
        assert_eq!(Tuning::default().sanitised(), Tuning::default());
    }
}

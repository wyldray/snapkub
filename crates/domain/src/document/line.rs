//! How the lines of marks look: how thick they are, and what runs along them.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub width: LineWidth,
    pub style: LineStyle,
}

/// In design units, from hair-thin to as thick as a thumb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LineWidth(u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    LongDashed,
    Dotted,
    DashDot,
    DashDotDot,
    /// Two thinner lines side by side.
    Double,
    Wave,
}

/// Each of the two lines of `LineStyle::Double`, measured in widths of a plain line.
pub const DOUBLE_WIDTH: f32 = 0.45;
/// Between the middles of those two, measured the same way.
pub const DOUBLE_APART: f32 = 1.5;
/// How far a wave swings to each side, measured the same way.
pub const WAVE_HEIGHT: f32 = 0.9;
/// From one crest of a wave to the next, measured the same way.
pub const WAVE_LENGTH: f32 = 6.0;

impl Default for LineWidth {
    /// As the design draws every mark.
    fn default() -> Self {
        Self(4)
    }
}

impl LineWidth {
    pub const THINNEST: Self = Self(1);
    pub const THICKEST: Self = Self(40);

    /// The nearest one there is.
    pub fn nearest(units: f32) -> Self {
        let (least, most) = (Self::THINNEST.units(), Self::THICKEST.units());
        // A cast of something that is no number gives 0.
        Self((units.round().clamp(least, most) as u8).max(Self::THINNEST.0))
    }

    /// Thicker by so many steps, or thinner.
    pub fn changed(self, steps: f32) -> Self {
        Self::nearest(self.units() + steps)
    }

    pub fn units(self) -> f32 {
        f32::from(self.0)
    }

    /// How many times as thick as usual.
    fn times(self) -> f32 {
        self.units() / Self::default().units()
    }

    /// How many times as thick as usual the lines of an icon are. They run close to each other and would
    /// soon be one blot, so the thicker they are, the slower they grow.
    pub fn times_in_icon(self) -> f32 {
        const MOST: f32 = 2.6;
        MOST * self.times() / (self.times() + MOST - 1.0)
    }

    /// The head of an arrow grows with its line, but not as fast.
    pub(super) fn times_in_head(self) -> f32 {
        0.4 + 0.6 * self.times()
    }

    /// The number that the settings keep.
    pub fn number(self) -> u8 {
        self.0
    }

    /// `None` for a width that there is not.
    pub fn from_number(number: u64) -> Option<Self> {
        let width = u8::try_from(number).map(Self).ok()?;
        (Self::THINNEST..=Self::THICKEST)
            .contains(&width)
            .then_some(width)
    }
}

impl LineStyle {
    /// In the order in which people see them.
    pub const ALL: [Self; 8] = [
        Self::Solid,
        Self::Dashed,
        Self::LongDashed,
        Self::Dotted,
        Self::DashDot,
        Self::DashDotDot,
        Self::Double,
        Self::Wave,
    ];

    /// How far a line reaches to each side of where it runs, measured in widths of a plain line.
    pub(super) const fn reach(self) -> f32 {
        match self {
            Self::Solid
            | Self::Dashed
            | Self::LongDashed
            | Self::Dotted
            | Self::DashDot
            | Self::DashDotDot => 0.5,
            Self::Double => (DOUBLE_APART + DOUBLE_WIDTH) / 2.0,
            Self::Wave => WAVE_HEIGHT + 0.5,
        }
    }

    /// How much of the end of a line can look different once the line goes on, measured the same way. A
    /// wave and two lines side by side follow the way that the line takes a little further on.
    pub(super) const fn unsettled(self) -> f32 {
        match self {
            Self::Double | Self::Wave => WAVE_LENGTH,
            _ => 0.0,
        }
    }

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::LongDashed => "longDashed",
            Self::Dotted => "dotted",
            Self::DashDot => "dashDot",
            Self::DashDotDot => "dashDotDot",
            Self::Double => "double",
            Self::Wave => "wave",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_leads_back_to_its_style() {
        for style in LineStyle::ALL {
            assert_eq!(LineStyle::from_key(style.key()), Some(style));
        }
        assert_eq!(LineStyle::from_key(""), None);
    }

    #[test]
    fn widths_stay_between_the_thinnest_and_the_thickest() {
        let usual = LineWidth::default();
        assert_eq!(LineWidth::nearest(-3.0), LineWidth::THINNEST);
        assert_eq!(LineWidth::nearest(1e9), LineWidth::THICKEST);
        assert_eq!(LineWidth::nearest(f32::NAN), LineWidth::THINNEST);
        assert_eq!(LineWidth::nearest(4.4), usual);
        assert_eq!(usual.changed(2.0).units(), 6.0);
        assert_eq!(usual.changed(-9.0), LineWidth::THINNEST);
        let number = u64::from(usual.number());
        assert_eq!(LineWidth::from_number(number), Some(usual));
        for no_width in [0, 41, 256 + 4, u64::MAX] {
            assert_eq!(LineWidth::from_number(no_width), None);
        }
    }

    #[test]
    fn everything_grows_with_the_width_and_is_as_designed_at_the_usual_one() {
        let usual = LineWidth::default();
        assert!((usual.times_in_icon() - 1.0).abs() < 1e-6);
        assert!((usual.times_in_head() - 1.0).abs() < 1e-6);
        let mut width = LineWidth::THINNEST;
        while width < LineWidth::THICKEST {
            let next = width.changed(1.0);
            assert!(next > width);
            assert!(next.times_in_icon() > width.times_in_icon());
            assert!(next.times_in_head() > width.times_in_head());
            width = next;
        }
        assert!(width.times_in_icon() < 2.6);
    }
}

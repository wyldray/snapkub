//! How the lines of marks look: how thick they are, and whether they have gaps.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub width: LineWidth,
    pub dash: Dash,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineWidth {
    Thin,
    /// As the design draws each kind of mark.
    #[default]
    Normal,
    Thick,
    Heavy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl LineWidth {
    /// From thin to thick.
    pub const ALL: [Self; 4] = [Self::Thin, Self::Normal, Self::Thick, Self::Heavy];

    /// How many times as thick as usual a line is.
    pub const fn times(self) -> f32 {
        match self {
            Self::Thin => 0.5,
            Self::Normal => 1.0,
            Self::Thick => 1.75,
            Self::Heavy => 2.75,
        }
    }

    /// The same for the lines of an icon, which run close to each other and would soon be one blot.
    pub const fn times_in_icon(self) -> f32 {
        match self {
            Self::Thin => 0.65,
            Self::Normal => 1.0,
            Self::Thick => 1.35,
            Self::Heavy => 1.75,
        }
    }

    /// The head of an arrow grows with its line, but not as fast.
    pub(super) const fn times_in_head(self) -> f32 {
        0.4 + 0.6 * self.times()
    }

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Thin => "thin",
            Self::Normal => "normal",
            Self::Thick => "thick",
            Self::Heavy => "heavy",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|width| width.key() == key)
    }
}

impl Dash {
    /// In the order in which people see them.
    pub const ALL: [Self; 3] = [Self::Solid, Self::Dashed, Self::Dotted];

    /// The name that the settings keep.
    pub fn key(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::Dotted => "dotted",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dash| dash.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_leads_back_to_its_line() {
        for width in LineWidth::ALL {
            assert_eq!(LineWidth::from_key(width.key()), Some(width));
        }
        for dash in Dash::ALL {
            assert_eq!(Dash::from_key(dash.key()), Some(dash));
        }
        assert_eq!(LineWidth::from_key("wide"), None);
        assert_eq!(Dash::from_key(""), None);
    }

    #[test]
    fn each_width_is_thicker_than_the_one_before() {
        for pair in LineWidth::ALL.windows(2) {
            assert!(pair[0].times() < pair[1].times());
            assert!(pair[0].times_in_icon() < pair[1].times_in_icon());
            assert!(pair[0].times_in_head() < pair[1].times_in_head());
        }
        let usual = LineWidth::default();
        assert_eq!((usual.times(), usual.times_in_icon()), (1.0, 1.0));
        assert!((usual.times_in_head() - 1.0).abs() < 1e-6);
    }
}

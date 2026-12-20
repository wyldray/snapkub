//! Colours, corners and the look of glass. The design's token table, as code.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Colour {
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

pub const SNAP: Colour = Colour::rgb(0xFF6413);
pub const WHITE: Colour = Colour::rgb(0xFFFFFF);
/// Text and outlines that always sit on something light.
pub const DARK_INK: Colour = Colour::rgb(0x231F1D);
/// The soft line around the capture frame.
pub const FRAME_HALO: Colour = Colour::rgb(0x1E0E06).alpha(0.35);
pub const SHADOW: Colour = Colour::rgb(0x3C1804);

/// How dark the screen gets outside the chosen area.
pub const DIM: f32 = 0.48;

pub mod corner {
    pub const WINDOW: f32 = 12.0;
    pub const BUTTON: f32 = 8.0;
    pub const SMALL: f32 = 5.0;
    pub const LENS: f32 = 14.0;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Orange that is readable as text.
    pub snap_text: Colour,
    pub ink: Colour,
    pub muted: Colour,
    /// Solid surface, used for chips and when Windows asks for high contrast.
    pub surface: Colour,
    pub line: Colour,
    /// What pictures lie on, and the grid on it.
    pub mat: Colour,
    pub grid: Colour,
    /// Between the lines of the grid, where there is room for more.
    pub fine_grid: Colour,
    /// The edge of a sheet of paper.
    pub sheet_edge: Colour,
    pub panel: Skin,
    /// For small panes on the app's own paper, which shows through more.
    pub clear: Skin,
    /// Windows is in high contrast: no glass.
    pub solid: bool,
}

/// What a piece of glass is tinted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    /// The readable middle.
    pub fill: Colour,
    /// The whole pane, rim included.
    pub veil: Colour,
    pub rim: Colour,
    pub glow: Colour,
    pub edge: Colour,
    pub far_shadow: Colour,
    pub near_shadow: Colour,
}

const LIGHT_SKIN: Skin = Skin {
    fill: WHITE.alpha(0.75),
    veil: WHITE.alpha(0.2),
    rim: WHITE.alpha(0.95),
    glow: WHITE.alpha(0.6),
    edge: SHADOW.alpha(0.16),
    far_shadow: SHADOW.alpha(0.22),
    near_shadow: SHADOW.alpha(0.12),
};

const DARK_SKIN: Skin = Skin {
    fill: Colour::rgb(0x201A17).alpha(0.78),
    veil: Colour::rgb(0x201A17).alpha(0.5),
    rim: WHITE.alpha(0.55),
    glow: WHITE.alpha(0.1),
    edge: Colour::rgb(0x000000).alpha(0.4),
    ..LIGHT_SKIN
};

const LIGHT_CLEAR: Skin = Skin {
    fill: WHITE.alpha(0.5),
    ..LIGHT_SKIN
};

const DARK_CLEAR: Skin = Skin {
    fill: Colour::rgb(0x2C2420).alpha(0.6),
    ..DARK_SKIN
};

/// The key cap in settings: clearer than a panel, and light in both themes.
pub const KEY_SKIN: Skin = Skin {
    fill: WHITE.alpha(0.46),
    veil: WHITE.alpha(0.14),
    ..LIGHT_SKIN
};

/// The magnifier: nothing may tint the colours people are reading.
pub const LENS_SKIN: Skin = Skin {
    fill: WHITE.alpha(0.0),
    veil: WHITE.alpha(0.0),
    far_shadow: SHADOW.alpha(0.34),
    near_shadow: SHADOW.alpha(0.0),
    ..LIGHT_SKIN
};

impl Theme {
    pub const LIGHT: Self = Self {
        snap_text: Colour::rgb(0xB84300),
        ink: DARK_INK,
        muted: Colour::rgb(0x5A504A),
        surface: WHITE,
        line: SHADOW.alpha(0.16),
        mat: WHITE,
        grid: Colour::rgb(0xFFD3BB),
        fine_grid: Colour::rgb(0xFFEDE3),
        sheet_edge: Colour::rgb(0xE6DFDA),
        panel: LIGHT_SKIN,
        clear: LIGHT_CLEAR,
        solid: false,
    };

    pub const DARK: Self = Self {
        snap_text: Colour::rgb(0xFF9A66),
        ink: WHITE,
        muted: Colour::rgb(0xD2C8C2),
        surface: Colour::rgb(0x2A2522),
        line: WHITE.alpha(0.2),
        mat: Colour::rgb(0x1A1715),
        grid: Colour::rgb(0x4B3123),
        fine_grid: Colour::rgb(0x2A201B),
        sheet_edge: Colour::rgb(0x4A423D),
        panel: DARK_SKIN,
        clear: DARK_CLEAR,
        solid: false,
    };

    pub fn pick(dark: bool, high_contrast: bool) -> Self {
        let base = if dark { Self::DARK } else { Self::LIGHT };
        if !high_contrast {
            return base;
        }
        let plain = Skin {
            fill: base.surface,
            veil: base.surface,
            rim: base.ink,
            edge: base.ink,
            ..base.panel
        };
        Self {
            solid: true,
            panel: plain,
            clear: plain,
            ..base
        }
    }
}

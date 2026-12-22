//! The bar at the top of the frozen screen: what to do there, and buttons for all that keys do.

use std::borrow::Cow;

use application::ports::PortError;
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, Scale},
    settings::Delay,
};

use super::{
    Take,
    sprites::{Sprite, THEME},
};
use crate::{
    glass::Glass,
    icons,
    painter::{Align, Painter, Studio, Type},
    strings::overlay as words,
    theme::{DARK_INK, SNAP, WHITE, corner},
};

const TOP: f32 = 18.0;
const EDGE: f32 = 6.0;
const BUTTON: f32 = 36.0;
const HEIGHT: f32 = BUTTON + 2.0 * EDGE;
/// Between buttons that belong together.
const NEXT: f32 = 4.0;
/// Between groups, with a line in the middle.
const APART: f32 = 25.0;
/// Inside a button, left and right of what is on it.
const PAD: f32 = 12.0;
const ICON: f32 = 20.0;
const ICON_GAP: f32 = 8.0;
const KEY_HEIGHT: f32 = 24.0;
const KEY_PAD: f32 = 8.0;
const LABEL: Type = Type::medium(15.0);
const WORDS: Type = Type::regular(15.0);
const KEY: Type = Type::regular(14.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Take(Take),
    /// Lets the screen go on for a while and freezes it then.
    Later(Delay),
    Whole,
    Cancel,
}

impl Button {
    fn label(self) -> Cow<'static, str> {
        match self {
            Self::Take(Take::Seen) => words::SEEN.into(),
            Self::Take(Take::Long) => words::LONG.into(),
            Self::Take(Take::Video) => words::VIDEO.into(),
            Self::Later(delay) => words::later(delay.seconds()).into(),
            Self::Whole => words::WHOLE.into(),
            Self::Cancel => words::CANCEL.into(),
        }
    }

    /// The key that does the same. The ways to take a picture share one, which stands next to
    /// them.
    fn key(self) -> Option<&'static str> {
        match self {
            Self::Take(_) | Self::Later(_) => None,
            Self::Whole => Some(words::ENTER),
            Self::Cancel => Some(words::ESC),
        }
    }
}

/// What the bar looks like now.
#[derive(Clone, Copy, PartialEq)]
pub struct Shows {
    pub take: Take,
    pub pointed: Option<Button>,
    /// The button under the pointer is held down.
    pub is_down: bool,
}

/// What there is room for. Each has what the ones before it have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Room {
    /// The buttons that every capture needs, with nothing but their names.
    Least,
    Icons,
    Waiting,
    Keys,
    Words,
}

/// Where everything stands on the bar. It is the same for all ways to take a picture, so nothing
/// moves away from under the pointer.
#[derive(Clone, Debug)]
pub struct Layout {
    pub size: DipSize,
    buttons: Vec<(Button, DipRect)>,
    /// The ways to take a picture have one each.
    has_icons: bool,
    /// In front of the waits.
    clock: Option<DipRect>,
    tab: Option<DipRect>,
    words: Option<DipRect>,
    /// Where a new group begins.
    groups: Vec<f32>,
}

impl Layout {
    /// The words go first where the screen is too narrow, then the keys. Then go the waits, because the
    /// menu next to the clock has one too, and the icons last.
    pub fn new(studio: &Studio, screen: PxRect, scale: Scale) -> Self {
        let free = scale.dip(screen.w) - 2.0 * TOP;
        [Room::Words, Room::Keys, Room::Waiting, Room::Icons]
            .into_iter()
            .map(|room| Self::with(studio, room))
            .find(|layout| layout.size.w <= free)
            .unwrap_or_else(|| Self::with(studio, Room::Least))
    }

    fn with(studio: &Studio, room: Room) -> Self {
        let has_icons = room >= Room::Icons;
        let has_keys = room >= Room::Keys;
        let measure = |text: &str, style| studio.measure(text, style).ceil();
        let key_width = |key| measure(key, KEY) + 2.0 * KEY_PAD;
        let mut x = EDGE;
        let mut put = |gap: f32, w: f32| {
            let r = DipRect::new(x + gap, EDGE, w, BUTTON);
            x = r.right();
            r
        };
        let button = |b: Button| {
            let icon = if has_icons && matches!(b, Button::Take(_)) {
                ICON + ICON_GAP
            } else {
                0.0
            };
            let key = b.key().filter(|_| has_keys);
            let key = key.map_or(0.0, |key| key_width(key) + ICON_GAP);
            2.0 * PAD + icon + measure(&b.label(), LABEL) + key
        };
        let mut buttons = Vec::new();
        for (take, gap) in Take::ALL.into_iter().zip([0.0, NEXT, NEXT]) {
            let b = Button::Take(take);
            buttons.push((b, put(gap, button(b))));
        }
        let tab = has_keys.then(|| put(ICON_GAP, key_width(words::TAB)));
        let mut groups = Vec::new();
        let words = (room >= Room::Words).then(|| {
            let hints = Delay::ALL.map(|d| measure(&words::later_hint(d.seconds()), WORDS));
            let widest = Take::ALL.map(|t| measure(t.drag(), WORDS));
            let r = put(APART, hints.into_iter().chain(widest).fold(0.0, f32::max));
            groups.push(r.x);
            r
        });
        let clock = (room >= Room::Waiting).then(|| {
            let r = put(APART, ICON);
            groups.push(r.x);
            for delay in Delay::ALL {
                let b = Button::Later(delay);
                buttons.push((b, put(NEXT, button(b))));
            }
            r
        });
        let whole = put(APART, button(Button::Whole));
        groups.push(whole.x);
        let cancel = put(NEXT, button(Button::Cancel));
        buttons.extend([(Button::Whole, whole), (Button::Cancel, cancel)]);
        Self {
            size: DipSize {
                w: cancel.right() + EDGE,
                h: HEIGHT,
            },
            buttons,
            has_icons,
            clock,
            tab,
            words,
            groups,
        }
    }

    pub fn sprite(&self, scale: Scale) -> Result<Sprite, PortError> {
        Sprite::new(Glass::STRIP, THEME.panel, self.size, scale)
    }

    pub fn place(&self, screen: PxRect, scale: Scale) -> PxPoint {
        PxPoint::new(
            screen.x + (screen.w - scale.px(self.size.w)) / 2,
            screen.y + scale.px(TOP),
        )
    }

    /// Tab looks like a button, so it is one: for the way that comes after the one chosen now.
    pub fn button_at(&self, p: DipPoint, take: Take) -> Option<Button> {
        let tab = self.tab.map(|r| (Button::Take(take.next()), r));
        self.buttons()
            .chain(tab)
            .find(|(_, r)| r.contains(p))
            .map(|(b, _)| b)
    }

    pub fn buttons(&self) -> impl Iterator<Item = (Button, DipRect)> {
        self.buttons.iter().copied()
    }

    pub fn write(&self, p: &Painter, shows: Shows) {
        for (button, r) in self.buttons() {
            self.write_button(p, button, r, shows);
        }
        if let Some(r) = self.tab {
            write_key(p, words::TAB, r.x);
        }
        for x in &self.groups {
            let line = DipRect::new(x - APART / 2.0 - 0.5, EDGE + 8.0, 1.0, BUTTON - 16.0);
            p.fill(line, 0.0, THEME.line);
        }
        if let Some(r) = self.clock {
            let icon = DipRect::new(r.x, r.centre().y - ICON / 2.0, ICON, ICON);
            p.icon(icons::LATER, icons::VIEW, icon, 2.2, THEME.ink);
        }
        if let Some(r) = self.words {
            let text: Cow<'_, str> = match shows.pointed {
                Some(Button::Later(delay)) => words::later_hint(delay.seconds()).into(),
                _ => shows.take.drag().into(),
            };
            p.text(&text, r, WORDS, Align::Centre, THEME.ink);
        }
    }

    fn write_button(&self, p: &Painter, button: Button, r: DipRect, shows: Shows) {
        let is_on = button == Button::Take(shows.take);
        let is_pointed = shows.pointed == Some(button);
        if is_on {
            p.fill(r, corner::SMALL, SNAP);
        } else if is_pointed {
            let depth = if shows.is_down { 0.16 } else { 0.08 };
            p.fill(r, corner::SMALL, THEME.ink.alpha(depth));
        }
        let ink = if is_on { WHITE } else { THEME.ink };
        let mut x = r.x + PAD;
        if let Button::Take(take) = button
            && self.has_icons
        {
            let icon = DipRect::new(x, r.centre().y - ICON / 2.0, ICON, ICON);
            match take {
                Take::Seen => icons::scissors(p, icon, 2.2, 0.0, ink),
                Take::Long => p.icon(icons::LONG, icons::VIEW, icon, 2.2, ink),
                Take::Video => p.icon(icons::VIDEO, icons::VIEW, icon, 2.2, ink),
            }
            x = icon.right() + ICON_GAP;
        }
        let place = DipRect::new(x, r.y, r.right() - x, r.h);
        let label = button.label();
        p.text(&label, place, LABEL, Align::Left, ink);
        if self.tab.is_some()
            && let Some(key) = button.key()
        {
            write_key(p, key, x + p.measure(&label, LABEL).ceil() + ICON_GAP);
        }
    }
}

/// A key as it looks on the keyboard, with its left side at `x`.
fn write_key(p: &Painter, key: &str, x: f32) {
    let w = p.measure(key, KEY).ceil() + 2.0 * KEY_PAD;
    let cap = DipRect::new(x, (HEIGHT - KEY_HEIGHT) / 2.0, w, KEY_HEIGHT);
    p.fill(cap, corner::SMALL, WHITE);
    p.outline(cap.inset(0.5), corner::SMALL - 0.5, 1.0, THEME.line);
    p.text(key, cap, KEY, Align::Centre, DARK_INK);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_stays_on_the_screen_and_apart_from_the_others() {
        let studio = Studio::new().unwrap();
        for (w, dpi) in [
            (3840, 96),
            (1920, 96),
            (1920, 144),
            (1366, 120),
            (1024, 96),
            (1024, 192),
            (800, 144),
        ] {
            let scale = Scale::from_dpi(dpi);
            let screen = PxRect::new(-300, 40, w, 600);
            let layout = Layout::new(&studio, screen, scale);
            let at = layout.place(screen, scale);
            let size = scale.size_px(layout.size);
            let glass = PxRect::new(at.x, at.y, size.w, size.h);
            assert_eq!(glass.intersect(screen), Some(glass), "{w} at {dpi}");
            let mut left = 0.0;
            for (button, r) in layout.buttons() {
                assert!(r.x > left && r.right() < layout.size.w, "{button:?}");
                assert_eq!(layout.button_at(r.centre(), Take::Seen), Some(button));
                left = r.right();
            }
            for take in Take::ALL.into_iter().filter(|_| layout.tab.is_some()) {
                let tab = layout.tab.unwrap().centre();
                let next = Button::Take(take.next());
                assert_eq!(layout.button_at(tab, take), Some(next));
            }
        }
    }

    #[test]
    fn a_narrow_screen_loses_the_words_first_and_the_keys_after_them() {
        let studio = Studio::new().unwrap();
        let on = |w| Layout::new(&studio, PxRect::new(0, 0, w, 600), Scale::ONE);
        let what = |l: Layout| (l.words.is_some(), l.tab.is_some());
        let waits = |l: &Layout| l.clock.is_some();
        assert_eq!(what(on(1920)), (true, true));
        assert_eq!(what(on(1000)), (false, true));
        assert_eq!(what(on(800)), (false, false));
        assert!(waits(&on(1000)) && waits(&on(800)));
        assert!(!waits(&on(512)));
        assert_eq!(on(512).buttons().count(), 5);
    }
}

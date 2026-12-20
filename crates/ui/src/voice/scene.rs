//! What a panel is like for people who hear it: the names, states and places of everything on it at
//! one moment. It is a copy, so whoever reads it touches nothing of the panel.
//!
//! The words may be what somebody captured. Nothing here prints them.

use domain::geometry::{DipRect, PxPoint, PxRect, Scale};

use crate::panel::{Kind, View};

/// What people can do with a thing on a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    /// On or off.
    Switch(bool),
    /// One of a few, and whether it is the one that is picked.
    Choice(bool),
    /// Holds the lines of a text.
    Lines,
    /// Only to be read.
    Words,
}

/// A button in words.
pub struct Spoken {
    name: String,
    hint: String,
    key: String,
    role: Role,
}

impl Spoken {
    /// `words` are those on the button or in its tip. A key in brackets behind them is not a part of
    /// the name.
    pub fn new(words: &str) -> Self {
        let bracket = words.strip_suffix(')').and_then(|w| w.rsplit_once(" ("));
        let (name, key) = bracket.unwrap_or((words, ""));
        Self {
            name: name.to_owned(),
            hint: String::new(),
            key: key.to_owned(),
            role: Role::Button,
        }
    }

    /// A button that is called exactly this, brackets and all.
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            hint: String::new(),
            key: String::new(),
            role: Role::Button,
        }
    }

    /// What else there is to know, for people who wait for it.
    pub fn hint(self, words: &str) -> Self {
        Self {
            hint: words.to_owned(),
            ..self
        }
    }

    /// The key that does the same.
    pub fn key(self, key: &str) -> Self {
        Self {
            key: key.to_owned(),
            ..self
        }
    }

    pub fn role(self, role: Role) -> Self {
        Self { role, ..self }
    }

    pub fn holds_lines(&self) -> bool {
        self.role == Role::Lines
    }
}

/// Words on a panel that are not on a button.
pub struct Note {
    key: Key,
    words: String,
    place: DipRect,
    /// The part of the panel it can be seen in, when that is not all of it.
    within: Option<DipRect>,
    line: Option<(usize, usize)>,
    has_caret: bool,
}

impl Note {
    /// `number` tells it from the other notes of the panel.
    pub fn new(number: u32, words: impl Into<String>, place: DipRect) -> Self {
        Self {
            key: Key::Note(number),
            words: words.into(),
            place,
            within: None,
            line: None,
            has_caret: false,
        }
    }

    /// The line at `index` of so many. `list` is where people see the lines.
    pub fn line(index: usize, of: usize, words: &str, place: DipRect, list: DipRect) -> Self {
        Self {
            key: Key::Line(count(index)),
            within: Some(list),
            line: Some((index + 1, of)),
            ..Self::new(0, words, place)
        }
    }

    /// People are typing in it, or not.
    pub fn caret(self, has_caret: bool) -> Self {
        Self { has_caret, ..self }
    }
}

/// Tells the things on a panel apart. It stays with a thing as long as the panel is open, wherever
/// the thing goes, and no other thing ever gets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// By its number in `Numbers`.
    Button(u32),
    Note(u32),
    Line(u32),
}

/// Gives every command of a panel a number. A screen reader can come back with one long after the
/// buttons have changed, so a number is never given out twice.
pub struct Numbers<C>(Vec<C>);

impl<C> Default for Numbers<C> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<C: Copy + PartialEq> Numbers<C> {
    pub fn of(&mut self, command: C) -> u32 {
        let known = self.0.iter().position(|c| *c == command);
        count(known.unwrap_or_else(|| {
            self.0.push(command);
            self.0.len() - 1
        }))
    }

    pub fn command(&self, number: u32) -> Option<C> {
        self.0.get(usize::try_from(number).ok()?).copied()
    }
}

/// Where a panel stands and what people do with it right now.
pub struct Ground<C> {
    /// On the desk, in pixels.
    pub place: PxRect,
    pub scale: Scale,
    /// The keyboard can come to the panel at all.
    pub takes_keyboard: bool,
    /// People are working in the panel.
    pub is_active: bool,
    /// The button that has the keyboard then.
    pub focused: Option<C>,
}

#[derive(Default)]
pub struct Scene {
    /// What the panel is called.
    pub title: String,
    /// On the desk, in pixels, as all places here.
    pub place: PxRect,
    /// In the order they are read.
    pub things: Vec<Thing>,
    /// What has the keyboard, if it is not the panel as a whole.
    pub focus: Option<Key>,
    pub is_active: bool,
}

pub struct Thing {
    pub key: Key,
    /// What it is a part of, if that is not the panel itself.
    pub inside: Option<Key>,
    pub role: Role,
    pub name: String,
    pub hint: String,
    /// The key that does the same.
    pub shortcut: String,
    pub place: PxRect,
    /// Not scrolled out of sight.
    pub is_seen: bool,
    /// There is something to do with it right now.
    pub works: bool,
    pub takes_keyboard: bool,
    /// Which line of the text it is, counted from 1, and how many there are.
    pub line: Option<(usize, usize)>,
}

impl Scene {
    /// A panel with nothing on it, such as one that is going away.
    pub fn bare(title: &str, place: PxRect) -> Self {
        Self {
            title: title.to_owned(),
            place,
            ..Self::default()
        }
    }

    /// Nothing but these, without words and with nothing to do.
    pub fn of_shadows(keys: impl Iterator<Item = Key>) -> Self {
        let things = keys.map(|key| Thing {
            key,
            inside: None,
            role: Role::Words,
            name: String::new(),
            hint: String::new(),
            shortcut: String::new(),
            place: PxRect::default(),
            is_seen: false,
            works: false,
            takes_keyboard: false,
            line: None,
        });
        Self {
            things: things.collect(),
            ..Self::default()
        }
    }

    pub fn new<V: View>(
        view: &V,
        numbers: &mut Numbers<V::Command>,
        ground: &Ground<V::Command>,
    ) -> Self {
        let on_desk = |r: DipRect| {
            ground
                .scale
                .rect_px(r)
                .offset(ground.place.x, ground.place.y)
        };
        let see = |place: DipRect, within: Option<DipRect>| {
            let place = on_desk(place);
            let seen = within.map_or(Some(place), |w| place.intersect(on_desk(w)));
            (seen.unwrap_or(place), seen.is_some())
        };
        let mut lines_of = None;
        let mut focus = None;
        let controls: Vec<Thing> = view
            .controls()
            .iter()
            .map(|c| {
                let said = view.spoken(c);
                let key = Key::Button(numbers.of(c.command));
                let is_list = said.holds_lines();
                if is_list {
                    lines_of = Some(key);
                }
                if ground.focused == Some(c.command) {
                    focus = Some(key);
                }
                // What holds lines is not for the pointer, so nothing says where it can be seen.
                let (place, is_seen) = see(c.place, c.within.filter(|_| !is_list));
                Thing {
                    key,
                    inside: None,
                    role: said.role,
                    name: said.name,
                    hint: said.hint,
                    shortcut: said.key,
                    place,
                    is_seen,
                    works: c.kind != Kind::Off,
                    takes_keyboard: ground.takes_keyboard && !c.mouse_only,
                    line: None,
                }
            })
            .collect();
        let notes = view.notes().into_iter().map(|note| {
            if note.has_caret {
                focus = Some(note.key);
            }
            let (place, is_seen) = see(note.place, note.within);
            Thing {
                key: note.key,
                inside: lines_of.filter(|_| note.line.is_some()),
                role: Role::Words,
                name: note.words,
                hint: String::new(),
                shortcut: String::new(),
                place,
                is_seen,
                works: true,
                takes_keyboard: ground.takes_keyboard && note.line.is_some(),
                line: note.line,
            }
        });
        // What is on no button explains the buttons, so it comes first. Lines follow what holds them.
        let (lines, mut things): (Vec<_>, Vec<_>) = notes.partition(|t| t.line.is_some());
        things.extend(controls);
        things.extend(lines);
        Self {
            title: view.title().into_owned(),
            place: ground.place,
            things,
            focus: focus.filter(|_| ground.is_active),
            is_active: ground.is_active,
        }
    }

    pub fn find(&self, key: Key) -> Option<&Thing> {
        self.things.iter().find(|thing| thing.key == key)
    }

    /// What is right inside `key`, or on the panel itself.
    pub fn inside(&self, key: Option<Key>) -> impl DoubleEndedIterator<Item = &Thing> {
        self.things.iter().filter(move |thing| thing.inside == key)
    }

    /// What people see at a spot on the desk. What comes last lies on top.
    pub fn at(&self, spot: PxPoint) -> Option<&Thing> {
        let seen = self.things.iter().rev().filter(|thing| thing.is_seen);
        seen.into_iter().find(|thing| thing.place.contains(spot))
    }
}

fn count(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

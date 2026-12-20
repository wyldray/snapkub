//! The icons that people can put on a picture. What they look like is in the `ui` crate.

/// How large an icon is after a click, in design units.
pub const ICON_SIZE: f32 = 48.0;
/// How thick the usual line of an icon is, if the icon is 1 wide. A little stronger than on a button,
/// because it has to stand out on a picture.
pub const ICON_LINE: f32 = 0.1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Icon {
    #[default]
    Tick,
    Cross,
    Warning,
    Info,
    Question,
    Bulb,
    Heart,
    Cursor,
    Press,
    Like,
    Dislike,
    Eye,
    Search,
    Smile,
    Lock,
    Key,
    Bell,
    Clock,
    Calendar,
    Flag,
    Place,
    Phone,
    Mail,
    Chat,
    Person,
    Home,
    Gear,
    Bin,
    File,
    Folder,
    Link,
    Download,
    Upload,
    Baht,
    Cart,
}

/// In the order in which people see them, with the names that the settings keep.
const ICONS: [(Icon, &str); 35] = [
    (Icon::Tick, "tick"),
    (Icon::Cross, "cross"),
    (Icon::Warning, "warning"),
    (Icon::Info, "info"),
    (Icon::Question, "question"),
    (Icon::Bulb, "bulb"),
    (Icon::Heart, "heart"),
    (Icon::Cursor, "cursor"),
    (Icon::Press, "press"),
    (Icon::Like, "like"),
    (Icon::Dislike, "dislike"),
    (Icon::Eye, "eye"),
    (Icon::Search, "search"),
    (Icon::Smile, "smile"),
    (Icon::Lock, "lock"),
    (Icon::Key, "key"),
    (Icon::Bell, "bell"),
    (Icon::Clock, "clock"),
    (Icon::Calendar, "calendar"),
    (Icon::Flag, "flag"),
    (Icon::Place, "place"),
    (Icon::Phone, "phone"),
    (Icon::Mail, "mail"),
    (Icon::Chat, "chat"),
    (Icon::Person, "person"),
    (Icon::Home, "home"),
    (Icon::Gear, "gear"),
    (Icon::Bin, "bin"),
    (Icon::File, "file"),
    (Icon::Folder, "folder"),
    (Icon::Link, "link"),
    (Icon::Download, "download"),
    (Icon::Upload, "upload"),
    (Icon::Baht, "baht"),
    (Icon::Cart, "cart"),
];

impl Icon {
    pub const COUNT: usize = ICONS.len();

    pub fn all() -> impl Iterator<Item = Self> {
        ICONS.into_iter().map(|(icon, _)| icon)
    }

    pub fn key(self) -> &'static str {
        let known = ICONS.iter().find(|(icon, _)| *icon == self);
        known.map_or("", |(_, key)| key)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let known = ICONS.iter().find(|(_, name)| *name == key);
        known.map(|(icon, _)| *icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_found_again_by_its_key() {
        for icon in Icon::all() {
            assert_eq!(Icon::from_key(icon.key()), Some(icon));
        }
        assert_eq!(Icon::from_key(""), None);
    }
}

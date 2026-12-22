//! Everything the use cases need from the outside world.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use domain::{
    geometry::{PxPoint, PxRect, PxSize, Scale},
    hotkey::Hotkey,
    picture::{Picture, PictureError},
    picture_set::PictureId,
    settings::Settings,
    stack::StackError,
};

use crate::paste::PasteError;

/// One monitor: where it sits on the desk and how large it draws things.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub place: PxRect,
    pub scale: Scale,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    /// `what` names the step that failed. It must never hold a person's data.
    #[error("{what} failed ({code:#010x})")]
    System { what: &'static str, code: i32 },
    #[error(transparent)]
    Picture(#[from] PictureError),
    #[error("the picture data cannot be read")]
    BadPicture,
    #[error("this format is not offered")]
    NotOffered,
    #[error("another program has copied something since")]
    ClipboardTaken,
    #[error(transparent)]
    Paste(#[from] PasteError),
    #[error(transparent)]
    Stack(#[from] StackError),
}

pub trait ScreenSource: Send + Sync {
    fn screens(&self) -> Result<Vec<Screen>, PortError>;
    /// Freezes what is on one part of the desk right now.
    fn grab(&self, place: PxRect) -> Result<Picture, PortError>;
}

pub trait WindowFinder {
    /// Visible windows of other programs, front to back.
    fn windows(&self) -> Vec<PxRect>;
}

/// The wheel of the mouse, turned in the place of people.
pub trait Wheel {
    fn pointer(&self) -> PxPoint;
    fn put_pointer(&self, at: PxPoint);
    /// Which window lies under the pointer. The number only tells one window from another.
    fn window_under(&self) -> usize;
    /// Turns it where the pointer is. `WHEEL_NOTCH` is one notch, and less than zero goes down. `false`
    /// when nothing was turned, because what lies there is not for scrolling.
    fn turn(&self, by: i32) -> bool;
}

/// What programs get to hear for one notch.
pub const WHEEL_NOTCH: i32 = 120;

pub trait PictureCodec {
    fn encode(&self, picture: &Picture) -> Result<Arc<[u8]>, PortError>;
    fn decode(&self, png: &[u8]) -> Result<Picture, PortError>;
}

/// One visual row of text found in a picture.
#[derive(Clone, PartialEq, Eq)]
pub struct TextLine {
    /// Where the row sits in the picture, in the picture's own pixels.
    pub place: PxRect,
    pub text: String,
}

impl std::fmt::Debug for TextLine {
    /// Never prints the text: it is what the person captured.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "TextLine({:?}, {} characters)",
            self.place,
            self.text.chars().count()
        )
    }
}

/// What a reader made of one picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextReading {
    /// In reading order. Each is one visual row, so cells that sit side by side are joined by
    /// one space.
    pub lines: Vec<TextLine>,
    /// True when the reader knows that text is missing: the picture held more than it reads in
    /// one go, or some part of it could not be read.
    pub is_partial: bool,
}

impl TextReading {
    /// A reader stops at this many lines and at this many characters. More than these did not come
    /// from one.
    pub const MOST_LINES: usize = 3_000;
    pub const MOST_CHARACTERS: usize = 200_000;
}

/// Where a picture shows things to cover: phone numbers, e-mail addresses, Thai national ID
/// numbers, payment card numbers and bank account numbers.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PrivateSpots {
    /// Inside the picture, from top to bottom.
    pub places: Vec<PxRect>,
    /// True when something may have been missed: a part of the picture could not be read, or
    /// there were more places than `MOST`.
    pub is_partial: bool,
}

impl PrivateSpots {
    pub const MOST: usize = 100;
}

impl std::fmt::Debug for PrivateSpots {
    /// Never prints the places: they say where the secrets are.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "PrivateSpots({} places, is_partial: {})",
            self.places.len(),
            self.is_partial
        )
    }
}

pub trait TextReader {
    /// Reads the Thai and English text in a picture. A picture without text gives no lines.
    fn read(&self, picture: &Picture) -> Result<TextReading, PortError>;
    /// Finds what is private in a picture. It errs towards too much, and can still miss what it
    /// cannot read, so people have to look before they share.
    fn find_private(&self, picture: &Picture) -> Result<PrivateSpots, PortError>;
}

/// One way of putting a picture, or a set of them, on the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Rich text with the pictures in it, for word processors.
    Rich,
    /// A web page with the pictures in it, for web editors and mail.
    Html,
    /// A list of picture files, for chats and folders.
    Files,
    Png,
    /// The plain bitmap that every program understands.
    Bitmap,
}

/// What one format comes to when a program asks for it. It holds people's pictures, so it never
/// prints them.
pub enum Rendered {
    /// Bytes that others hold too, such as a PNG that is kept anyway, so nothing is copied.
    Bytes(Arc<[u8]>),
    /// Bytes made just for this request. They are handed over whole and not copied again.
    Built(Vec<u8>),
    /// Bytes that do not exist yet. They are made in the very place they are wanted.
    InPlace(Box<dyn WriteInto>),
    Picture(Picture),
    Files(Vec<PathBuf>),
}

/// Something so large that it must not exist a second time on its way to where it is wanted.
pub trait WriteInto {
    /// The most bytes it can take, known before anything is made.
    fn room(&self) -> usize;
    /// Fills the start of `out`, which is as long as `room` says, and answers how many bytes that
    /// took. Fewer are fine; what comes after them stays as it was.
    fn write_into(&self, out: &mut [u8]) -> Result<usize, PortError>;
}

impl Rendered {
    /// The bytes, for what is plain bytes already.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Built(bytes) => Some(bytes),
            Self::InPlace(_) | Self::Picture(_) | Self::Files(_) => None,
        }
    }
}

impl std::fmt::Debug for Rendered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bytes(bytes) => write!(f, "Bytes({})", bytes.len()),
            Self::Built(bytes) => write!(f, "Built({})", bytes.len()),
            Self::InPlace(content) => write!(f, "InPlace({})", content.room()),
            Self::Picture(picture) => write!(f, "{picture:?}"),
            Self::Files(files) => write!(f, "Files({})", files.len()),
        }
    }
}

/// Something waiting on the clipboard. Nothing is built until a program asks for it.
pub trait Offered {
    /// Best first: a program takes the first one it understands. The list never changes.
    fn formats(&self) -> &[Format];
    /// Builds one of the formats. A failure leaves that format empty and nothing else.
    fn render(&self, format: Format) -> Result<Rendered, PortError>;
    /// About how many bytes a format takes once it is built. Nothing is built to find out.
    fn weight(&self, format: Format) -> usize;
    /// Whether Win+V and the cloud may keep it. Only what people copied on purpose may stay there,
    /// because everything else can show things they have not covered yet.
    fn may_be_remembered(&self) -> bool {
        false
    }
}

/// About how many bytes a picture takes as a plain bitmap, at three to a pixel.
pub(crate) fn bitmap_weight(size: PxSize) -> usize {
    size.area().unwrap_or(0).saturating_mul(3)
}

/// Draws the round, numbered badge that stands in front of a step in the joined picture.
pub trait Badge {
    /// A square picture `side` pixels across. Its corners may be see-through.
    fn badge(&self, step: usize, side: i32) -> Result<Picture, PortError>;
}

/// Grows with everything that any program copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyCount(pub u32);

pub trait ClipboardWriter {
    /// Puts `what` on the clipboard, whatever is there now. This is for when people copy.
    fn offer(&self, what: Rc<dyn Offered>) -> Result<(), PortError>;
    /// As `offer`, for a copy that did not work at first. What another program copied since `then`
    /// stays, and then the answer is `ClipboardTaken`.
    fn offer_late(&self, what: Rc<dyn Offered>, then: CopyCount) -> Result<(), PortError>;
    fn count(&self) -> CopyCount;
    /// Puts `what` in the place of our last offer, which has changed. What another program copied
    /// since stays, and then the answer is `ClipboardTaken`.
    fn replace(&self, what: Rc<dyn Offered>) -> Result<(), PortError>;
    /// Whether what we offered last is still what people would paste.
    fn is_ours(&self) -> bool;
    /// Takes our offer back. What another program copied since stays, and then the answer is
    /// `ClipboardTaken`.
    fn withdraw(&self) -> Result<(), PortError>;
}

/// Keeps the PNG of every picture in the current set outside the heap, so thirty pictures cost
/// a little memory and not thirty screenfuls. Only the app's own files are ever touched.
pub trait SetStore {
    /// Keeps `png` for `id`. A failure leaves whatever was kept for `id` before as it was. After
    /// an edit no file made by `export` may go on showing the picture before it, as far as that can
    /// be helped.
    fn keep(&self, id: PictureId, png: &[u8]) -> Result<(), PortError>;
    /// Refuses a file of more than `most` bytes without reading it into memory.
    fn read(&self, id: PictureId, most: usize) -> Result<Vec<u8>, PortError>;
    /// How many bytes `read` would give, without reading them.
    fn png_len(&self, id: PictureId) -> Result<usize, PortError>;
    /// Tries again to renew or delete files that a program had open when `keep`, `export` or
    /// `clear` came to them. Answers whether some are still left. Costs nothing when there are none.
    fn mend(&self) -> bool;
    /// Forgetting a picture that is not there is not an error.
    fn remove(&self, id: PictureId) -> Result<(), PortError>;
    /// Forgets every picture of every set. The files that `export` made last may stay for a while,
    /// because the program that pasted them may not have read them yet.
    fn clear(&self) -> Result<(), PortError>;
    /// Makes one file per picture, in the order given, for pasting as files. `number` is the step
    /// the file is named after: `SnapKub 3.png`. Every call makes its files in a place of its own,
    /// because the program that pasted last time may still be using the files of that paste.
    /// Answers once per picture, in order: its file, or `None` when it could not be made.
    fn export(&self, pictures: &[(usize, PictureId)]) -> Result<Vec<Option<PathBuf>>, PortError>;
}

pub trait SettingsStore {
    /// Always answers: a missing or damaged value falls back to its default.
    fn load(&self) -> Settings;
    fn save(&self, settings: &Settings) -> Result<(), PortError>;
}

pub trait Autostart {
    fn is_on(&self) -> bool;
    fn set(&self, on: bool) -> Result<(), PortError>;
}

/// Whether Windows opens Snipping Tool with the Print Screen key.
pub trait SnippingToolSwitch {
    fn is_on(&self) -> bool;
    fn set(&self, on: bool) -> Result<(), PortError>;
}

pub trait HotkeyRegistrar {
    /// Replaces the key in use. On an error the old one is gone as well. A key that Windows goes on
    /// giving to another program is an error too.
    fn register(&self, hotkey: Hotkey) -> Result<(), PortError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_line_never_shows_its_text_when_printed() {
        let line = TextLine {
            place: PxRect::new(1, 2, 30, 4),
            text: "secret ลับ".to_owned(),
        };
        let shown = format!("{line:?}");
        assert!(shown.contains("10 characters"), "{shown}");
        assert!(!shown.contains("secret") && !shown.contains("ลับ"));
        let reading = TextReading {
            lines: vec![line],
            is_partial: true,
        };
        let shown = format!("{reading:?}");
        assert!(shown.contains("is_partial: true"), "{shown}");
        assert!(!shown.contains("secret") && !shown.contains("ลับ"));
    }

    #[test]
    fn private_spots_never_show_where_they_are_when_printed() {
        let spots = PrivateSpots {
            places: vec![PxRect::new(123, 456, 78, 9)],
            is_partial: false,
        };
        assert_eq!(
            format!("{spots:?}"),
            "PrivateSpots(1 places, is_partial: false)"
        );
    }
}

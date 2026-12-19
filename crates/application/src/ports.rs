//! Everything the use cases need from the outside world.

use std::{rc::Rc, sync::Arc};

use domain::{
    geometry::{PxRect, Scale},
    hotkey::Hotkey,
    picture::{Picture, PictureError},
    picture_set::PictureId,
    settings::Settings,
};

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

pub trait TextReader {
    /// Reads the Thai and English text in a picture. Lines come in reading order, and each is
    /// one visual row, so cells that sit side by side are joined by one space.
    fn read(&self, picture: &Picture) -> Result<Vec<TextLine>, PortError>;
}

/// A picture waiting on the clipboard. Nothing is built until a program asks for it.
pub trait Offered {
    fn picture(&self) -> Result<Picture, PortError>;
    fn png(&self) -> Result<Arc<[u8]>, PortError>;
}

pub trait ClipboardWriter {
    fn offer(&self, what: Rc<dyn Offered>) -> Result<(), PortError>;
}

/// Keeps the PNG of every picture in the current set outside the heap, so thirty pictures cost
/// a little memory and not thirty screenfuls. Only the app's own files are ever touched.
pub trait SetStore {
    /// Keeps `png` for `id`. A failure leaves whatever was kept for `id` before as it was.
    fn keep(&self, id: PictureId, png: &[u8]) -> Result<(), PortError>;
    fn read(&self, id: PictureId) -> Result<Vec<u8>, PortError>;
    /// Forgetting a picture that is not there is not an error.
    fn remove(&self, id: PictureId) -> Result<(), PortError>;
    /// Forgets every picture of every set.
    fn clear(&self) -> Result<(), PortError>;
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

pub trait HotkeyRegistrar {
    /// Replaces the key in use. On an error the old one is gone as well.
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
    }
}

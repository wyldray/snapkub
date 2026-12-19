//! Everything the use cases need from the outside world.

use std::{path::PathBuf, rc::Rc, sync::Arc};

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
    /// Forgets every picture of every set, and the files made by `export`.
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

pub trait HotkeyRegistrar {
    /// Replaces the key in use. On an error the old one is gone as well.
    fn register(&self, hotkey: Hotkey) -> Result<(), PortError>;
}

//! Records a part of one screen as a video, with the pointer and, if people want it, with sound.
//!
//! The recording runs in a process of its own, which is this same program started with `FLAG`. The
//! encoder and all the memory it needs are gone the moment it ends. Unlike the reader of text, that
//! process does not end together with the app: when the app is gone it finishes the file first, so that
//! nobody loses what is recorded so far.

mod child;
mod foundation;
mod message;
mod mix;
mod parent;
mod reel;
#[cfg(any(test, feature = "stage"))]
pub mod rehearsal;
mod screen;
mod sheets;
mod sound;
mod studio;
mod writer;

#[cfg(test)]
mod tests;

use std::{fmt, path::PathBuf, time::Duration};

use domain::geometry::PxRect;

pub use self::{
    child::run,
    parent::{Recorder, Recording},
};

/// Starts the program as the recorder. What to record comes in through the standard input, and the
/// news goes out through the standard output.
pub const FLAG: &str = "--record";

/// What to record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    /// In the pixels of the screens. It lies on one screen, and is at least 48 pixels wide and high.
    pub area: PxRect,
    /// Everything that the computer plays.
    pub computer_sound: bool,
    pub microphone: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// The first picture is in the video. Whatever people do from now on is recorded.
    Started,
    /// The last news of a recording.
    Ended(Result<Recorded, Trouble>),
    /// The last news of one that nobody wanted any more. There is no file.
    GivenUp,
}

/// A finished video.
#[derive(Clone, PartialEq, Eq)]
pub struct Recorded {
    pub file: PathBuf,
    pub length: Duration,
    pub why: Why,
    /// A device went away, or the computer has nothing to play sound with. That sound is missing from
    /// then on.
    pub lost_sound: bool,
}

impl fmt::Debug for Recorded {
    /// Never prints the path: it may hold the person's name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorded")
            .field("length", &self.length)
            .field("why", &self.why)
            .field("lost_sound", &self.lost_sound)
            .finish_non_exhaustive()
    }
}

/// Declares an enum whose values travel as the numbers from zero on.
macro_rules! numbered {
    ($(#[$about:meta])* $name:ident { $($(#[$note:meta])* $value:ident,)* }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[$note])* $value,)*
        }

        impl $name {
            const ALL: &[Self] = &[$(Self::$value,)*];

            fn number(self) -> u8 {
                self as u8
            }

            fn from_number(number: u8) -> Option<Self> {
                Self::ALL.get(usize::from(number)).copied()
            }
        }
    };
}

numbered! {
    /// Why a recording ended. The video is whole in every case.
    Why {
        /// People stopped it, or the app or the session ended.
        Stopped,
        /// It was an hour long.
        TooLong,
        /// The file came close to 4 GB.
        TooLarge,
        /// Less than 500 MB were left on the disk.
        DiskFull,
        /// The screen changed its size or its place or is gone, the computer was locked or went to sleep,
        /// or something else covered the screen for long.
        ScreenChanged,
        /// The encoder took no more pictures.
        Faltered,
    }
}

numbered! {
    /// Why there is no video.
    Trouble {
        /// This Windows has no encoder for videos.
        NoEncoder,
        /// There is no microphone, or Windows does not let programs use it.
        NoMicrophone,
        /// Less than 1 GB is free on the disk with the folder for videos.
        NoRoom,
        /// The folder for videos takes no files, or the file could not be finished.
        CannotWrite,
        /// The area does not lie on one screen, or nothing could be seen there.
        ScreenGone,
        Other,
    }
}

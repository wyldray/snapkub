//! Small helpers shared by the tests of this crate.

use domain::picture::Picture;

use crate::ports::Rendered;

impl Rendered {
    pub(crate) fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Some(bytes.to_vec()),
            Self::Built(bytes) => Some(bytes),
            Self::Picture(_) | Self::Files(_) => None,
        }
    }

    pub(crate) fn into_picture(self) -> Option<Picture> {
        match self {
            Self::Picture(picture) => Some(picture),
            _ => None,
        }
    }
}

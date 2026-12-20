//! Small helpers shared by the tests of this crate.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use domain::{
    geometry::PxSize,
    picture::{Picture, Pixels},
    picture_set::PictureId,
};

use crate::{
    collect::PNG_SIGNATURE,
    ports::{Badge, PictureCodec, PortError, Rendered, SetStore},
};

impl Rendered {
    pub(crate) fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Some(bytes.to_vec()),
            Self::Built(bytes) => Some(bytes),
            Self::InPlace(content) => {
                let mut out = vec![0; content.room()];
                let len = content.write_into(&mut out).ok()?;
                out.truncate(len);
                Some(out)
            }
            Self::Picture(_) | Self::Files(_) => None,
        }
    }

    pub(crate) fn into_picture(self) -> Option<Picture> {
        match self {
            Self::Picture(picture) => Some(picture),
            _ => None,
        }
    }

    pub(crate) fn into_files(self) -> Option<Vec<PathBuf>> {
        match self {
            Self::Files(files) => Some(files),
            _ => None,
        }
    }
}

pub(crate) const WRONG: PortError = PortError::System {
    what: "test store",
    code: 5,
};

/// Keeps files in memory and fails on request.
#[derive(Default)]
pub(crate) struct Memory {
    pub(crate) files: RefCell<HashMap<u64, Vec<u8>>>,
    pub(crate) fail_keep: RefCell<bool>,
    pub(crate) fail_read: RefCell<Vec<u64>>,
    pub(crate) fail_clear: RefCell<bool>,
    /// How many times a picture was read, so a test can tell nothing was read early.
    pub(crate) reads: Cell<usize>,
}

impl Memory {
    pub(crate) fn count(&self) -> usize {
        self.files.borrow().len()
    }

    pub(crate) fn has(&self, id: PictureId) -> bool {
        self.files.borrow().contains_key(&id.get())
    }
}

impl SetStore for Memory {
    fn keep(&self, id: PictureId, png: &[u8]) -> Result<(), PortError> {
        if *self.fail_keep.borrow() {
            return Err(WRONG);
        }
        self.files.borrow_mut().insert(id.get(), png.to_vec());
        Ok(())
    }

    fn read(&self, id: PictureId, most: usize) -> Result<Vec<u8>, PortError> {
        self.reads.set(self.reads.get() + 1);
        if self.fail_read.borrow().contains(&id.get()) {
            return Err(WRONG);
        }
        let files = self.files.borrow();
        let file = files.get(&id.get()).filter(|png| png.len() <= most);
        file.cloned().ok_or(WRONG)
    }

    fn png_len(&self, id: PictureId) -> Result<usize, PortError> {
        if self.fail_read.borrow().contains(&id.get()) {
            return Err(WRONG);
        }
        self.files
            .borrow()
            .get(&id.get())
            .map(Vec::len)
            .ok_or(WRONG)
    }

    fn mend(&self) -> bool {
        false
    }

    fn remove(&self, id: PictureId) -> Result<(), PortError> {
        self.files.borrow_mut().remove(&id.get());
        Ok(())
    }

    fn clear(&self) -> Result<(), PortError> {
        self.files.borrow_mut().clear();
        if *self.fail_clear.borrow() {
            return Err(WRONG);
        }
        Ok(())
    }

    fn export(&self, pictures: &[(usize, PictureId)]) -> Result<Vec<Option<PathBuf>>, PortError> {
        let files = self.files.borrow();
        Ok(pictures
            .iter()
            .map(|(number, id)| {
                files
                    .contains_key(&id.get())
                    .then(|| format!("SnapKub {number}.png").into())
            })
            .collect())
    }
}

/// A codec that needs no PNG library: the PNG signature, the size, then every pixel as four bytes.
/// It also counts the pictures it decoded that are still alive, to see how many exist at once.
#[derive(Default)]
pub(crate) struct Plain {
    pub(crate) live: Arc<AtomicUsize>,
    pub(crate) most: Arc<AtomicUsize>,
}

struct Counted {
    size: PxSize,
    argb: Vec<u32>,
    live: Arc<AtomicUsize>,
}

impl Pixels for Counted {
    fn size(&self) -> PxSize {
        self.size
    }

    fn argb(&self) -> &[u32] {
        &self.argb
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What `Plain` makes of a picture.
pub(crate) fn plain_png(picture: &Picture) -> Vec<u8> {
    let mut png = PNG_SIGNATURE.to_vec();
    png.extend(picture.size().w.to_le_bytes());
    png.extend(picture.size().h.to_le_bytes());
    png.extend(picture.argb().iter().flat_map(|p| p.to_le_bytes()));
    png
}

impl PictureCodec for Plain {
    fn encode(&self, picture: &Picture) -> Result<Arc<[u8]>, PortError> {
        Ok(plain_png(picture).into())
    }

    fn decode(&self, png: &[u8]) -> Result<Picture, PortError> {
        let body = png
            .strip_prefix(&PNG_SIGNATURE)
            .ok_or(PortError::BadPicture)?;
        let number = |at: usize| -> Option<i32> {
            Some(i32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?))
        };
        let size = PxSize::new(
            number(0).ok_or(PortError::BadPicture)?,
            number(4).ok_or(PortError::BadPicture)?,
        );
        let argb: Vec<u32> = body
            .get(8..)
            .ok_or(PortError::BadPicture)?
            .chunks_exact(4)
            .map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
            .collect();
        let live = self.live.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(live, Ordering::SeqCst);
        Ok(Picture::share(Arc::new(Counted {
            size,
            argb,
            live: self.live.clone(),
        }))?)
    }
}

/// A badge that is a solid green square with one see-through corner. Its low byte is the step.
#[derive(Default)]
pub(crate) struct Stamps {
    pub(crate) asked: RefCell<Vec<(usize, i32)>>,
    pub(crate) fail_for: RefCell<Vec<usize>>,
    pub(crate) wrong_size: Cell<bool>,
}

/// The colour `Stamps` gives the badge of a step.
pub(crate) fn badge_colour(step: usize) -> u32 {
    0xFF00_FF00 | (step as u32 & 0xFF)
}

impl Badge for Stamps {
    fn badge(&self, step: usize, side: i32) -> Result<Picture, PortError> {
        self.asked.borrow_mut().push((step, side));
        if self.fail_for.borrow().contains(&step) {
            return Err(WRONG);
        }
        let side = if self.wrong_size.get() {
            side + 1
        } else {
            side
        };
        let mut argb = vec![badge_colour(step); (side * side) as usize];
        argb[0] = 0;
        Ok(Picture::new(PxSize::new(side, side), argb)?)
    }
}

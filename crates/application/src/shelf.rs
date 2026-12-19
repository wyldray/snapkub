//! Keeps the last picture. It starts as raw pixels and shrinks to a PNG once nobody is looking.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use domain::{geometry::PxSize, picture::Picture};

use crate::ports::{Format, Offered, PictureCodec, PortError, Rendered, bitmap_weight};

pub struct Shelf {
    codec: Rc<dyn PictureCodec>,
    size: PxSize,
    kept: RefCell<Kept>,
}

#[derive(Clone)]
enum Kept {
    Raw(Picture),
    Packed(Arc<[u8]>),
}

impl Shelf {
    pub fn new(codec: Rc<dyn PictureCodec>, picture: Picture) -> Rc<Self> {
        Rc::new(Self {
            codec,
            size: picture.size(),
            kept: RefCell::new(Kept::Raw(picture)),
        })
    }

    /// A picture that is a PNG already.
    pub fn packed(codec: Rc<dyn PictureCodec>, size: PxSize, png: Arc<[u8]>) -> Rc<Self> {
        Rc::new(Self {
            codec,
            size,
            kept: RefCell::new(Kept::Packed(png)),
        })
    }

    pub fn size(&self) -> PxSize {
        self.size
    }

    /// Frees the raw pixels. If packing fails the picture simply stays as it is.
    pub fn pack(&self) -> Result<(), PortError> {
        let png = self.png()?;
        self.kept.replace(Kept::Packed(png));
        Ok(())
    }

    pub fn is_packed(&self) -> bool {
        matches!(*self.kept.borrow(), Kept::Packed(_))
    }

    pub fn picture(&self) -> Result<Picture, PortError> {
        let kept = self.kept.borrow().clone();
        match kept {
            Kept::Raw(picture) => Ok(picture),
            Kept::Packed(png) => self.codec.decode(&png),
        }
    }

    pub fn png(&self) -> Result<Arc<[u8]>, PortError> {
        let kept = self.kept.borrow().clone();
        match kept {
            Kept::Raw(picture) => self.codec.encode(&picture),
            Kept::Packed(png) => Ok(png),
        }
    }
}

impl Offered for Shelf {
    fn formats(&self) -> &[Format] {
        &[Format::Png, Format::Bitmap]
    }

    fn render(&self, format: Format) -> Result<Rendered, PortError> {
        match format {
            Format::Png => self.png().map(Rendered::Bytes),
            Format::Bitmap => self.picture().map(Rendered::Picture),
            Format::Rich | Format::Html | Format::Files => Err(PortError::NotOffered),
        }
    }

    fn weight(&self, format: Format) -> usize {
        match (format, &*self.kept.borrow()) {
            (Format::Png, Kept::Packed(png)) => png.len(),
            // A PNG that is not made yet counts for the most it can be.
            (Format::Png | Format::Bitmap, _) => bitmap_weight(self.size),
            (Format::Rich | Format::Html | Format::Files, _) => 0,
        }
    }
}

/// A picture that people finished in the editor and copied themselves. It pastes like any other,
/// but Win+V may remember it.
pub struct Chosen(pub Rc<Shelf>);

impl Offered for Chosen {
    fn formats(&self) -> &[Format] {
        self.0.formats()
    }

    fn render(&self, format: Format) -> Result<Rendered, PortError> {
        self.0.render(format)
    }

    fn weight(&self, format: Format) -> usize {
        self.0.weight(format)
    }

    fn may_be_remembered(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stores each pixel's lowest byte; enough to see what went in and out.
    struct Bytes;

    impl PictureCodec for Bytes {
        fn encode(&self, p: &Picture) -> Result<Arc<[u8]>, PortError> {
            Ok(p.argb().iter().map(|v| *v as u8).collect())
        }

        fn decode(&self, png: &[u8]) -> Result<Picture, PortError> {
            let argb: Vec<u32> = png.iter().map(|b| u32::from(*b)).collect();
            Ok(Picture::new(PxSize::new(argb.len() as i32, 1), argb)?)
        }
    }

    #[test]
    fn packing_keeps_the_picture_readable() {
        let p = Picture::new(PxSize::new(3, 1), vec![7, 8, 9]).unwrap();
        let shelf = Shelf::new(Rc::new(Bytes), p);
        assert!(!shelf.is_packed());
        shelf.pack().unwrap();
        assert!(shelf.is_packed());
        assert_eq!(shelf.picture().unwrap().argb(), [7, 8, 9]);
        assert_eq!(*shelf.png().unwrap(), [7, 8, 9]);
    }

    #[test]
    fn it_offers_the_png_and_the_bitmap_and_nothing_else() {
        let p = Picture::new(PxSize::new(3, 1), vec![7, 8, 9]).unwrap();
        let shelf = Shelf::new(Rc::new(Bytes), p);
        assert_eq!(shelf.formats(), [Format::Png, Format::Bitmap]);
        let png = shelf.render(Format::Png).unwrap().into_bytes().unwrap();
        assert_eq!(png, [7, 8, 9]);
        let picture = shelf
            .render(Format::Bitmap)
            .unwrap()
            .into_picture()
            .unwrap();
        assert_eq!(picture.argb(), [7, 8, 9]);
        for other in [Format::Rich, Format::Html, Format::Files] {
            assert_eq!(shelf.render(other).unwrap_err(), PortError::NotOffered);
        }
    }

    #[test]
    fn its_weight_is_that_of_the_bitmap_until_the_png_is_there() {
        let p = Picture::new(PxSize::new(3, 1), vec![7, 8, 9]).unwrap();
        let shelf = Shelf::new(Rc::new(Bytes), p);
        let weights = || [Format::Png, Format::Bitmap].map(|f| shelf.weight(f));
        assert_eq!(weights(), [9, 9]);
        shelf.pack().unwrap();
        assert_eq!(weights(), [3, 9]);
    }
}

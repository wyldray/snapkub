//! PNG in and out.

use std::{io::Cursor, sync::Arc};

use application::ports::{PictureCodec, PortError};
use domain::{
    geometry::PxSize,
    picture::{Picture, checked_area},
};
use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Transformations};

pub struct PngCodec;

impl PictureCodec for PngCodec {
    fn encode(&self, picture: &Picture) -> Result<Arc<[u8]>, PortError> {
        let size = picture.size();
        let opaque = picture.argb().iter().all(|p| p >> 24 == 0xff);
        let step = if opaque { 3 } else { 4 };
        let mut out = Vec::new();
        let mut encoder = Encoder::new(&mut out, size.w as u32, size.h as u32);
        encoder.set_color(if opaque {
            ColorType::Rgb
        } else {
            ColorType::Rgba
        });
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::Fast);
        let bad = |_| PortError::BadPicture;
        let mut writer = encoder.write_header().map_err(bad)?;
        // One row at a time, so a big picture never exists twice.
        let mut stream = writer.stream_writer().map_err(bad)?;
        let mut line = vec![0u8; size.w as usize * step];
        for y in 0..size.h {
            for (to, p) in line.chunks_exact_mut(step).zip(picture.row(y)) {
                let [b, g, r, a] = p.to_le_bytes();
                to.copy_from_slice(&[r, g, b, a][..step]);
            }
            std::io::Write::write_all(&mut stream, &line).map_err(|_| PortError::BadPicture)?;
        }
        stream.finish().map_err(bad)?;
        drop(writer);
        Ok(out.into())
    }

    fn decode(&self, png: &[u8]) -> Result<Picture, PortError> {
        let bad = |_| PortError::BadPicture;
        let mut decoder = Decoder::new(Cursor::new(png));
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(bad)?;
        let (w, h) = (reader.info().width, reader.info().height);
        let size = PxSize::new(
            i32::try_from(w).map_err(|_| PortError::BadPicture)?,
            i32::try_from(h).map_err(|_| PortError::BadPicture)?,
        );
        let mut argb = Vec::with_capacity(checked_area(size)?);
        let step = match reader.output_color_type().0 {
            ColorType::Rgb => 3,
            ColorType::Rgba => 4,
            _ => return Err(PortError::BadPicture),
        };
        while let Some(row) = reader.next_row().map_err(bad)? {
            argb.extend(row.data().chunks_exact(step).map(|p| {
                let a = p.get(3).copied().unwrap_or(0xff);
                u32::from_le_bytes([p[2], p[1], p[0], a])
            }));
        }
        Ok(Picture::new(size, argb)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(argb: Vec<u32>) -> Vec<u32> {
        let p = Picture::new(PxSize::new(argb.len() as i32 / 2, 2), argb).unwrap();
        let png = PngCodec.encode(&p).unwrap();
        PngCodec.decode(&png).unwrap().argb().to_vec()
    }

    #[test]
    fn every_pixel_survives_with_and_without_transparency() {
        let solid = vec![0xff00_0001, 0xff12_3456, 0xffff_ffff, 0xffab_cdef];
        assert_eq!(round_trip(solid.clone()), solid);
        let clear = vec![0x0000_0000, 0x8012_3456, 0xffff_ffff, 0xffab_cdef];
        assert_eq!(round_trip(clear.clone()), clear);
    }

    #[test]
    fn damaged_data_is_an_error_and_never_a_crash() {
        let p = Picture::new(PxSize::new(64, 64), vec![0xff33_6699; 4096]).unwrap();
        let png = PngCodec.encode(&p).unwrap();
        for cut in [0, 7, 20, 40, png.len() / 2] {
            assert!(PngCodec.decode(&png[..cut]).is_err(), "cut at {cut}");
        }
    }

    #[test]
    fn a_header_that_claims_a_huge_picture_is_refused_before_reserving_memory() {
        let p = Picture::new(PxSize::new(1, 1), vec![0xff00_0000]).unwrap();
        let mut png = PngCodec.encode(&p).unwrap().to_vec();
        png[16..24].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0x00, 0xff, 0xff, 0xff]);
        assert!(PngCodec.decode(&png).is_err());
    }
}

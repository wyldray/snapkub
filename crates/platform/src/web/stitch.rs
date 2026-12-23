//! Makes one picture out of the strips of a page. It goes from PNG to PNG row by row, so that however long
//! the page is, its raw pixels are never in memory together.

use std::io::{Cursor, Write};

use domain::geometry::PxSize;
use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Limits, Transformations};

/// A strip is damaged or of another size, or there are too few or too many.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Mismatch;

const DOT: usize = 3;
/// What unpacking a strip may take besides its rows.
const ROOM: Limits = Limits {
    bytes: 64 * 1024 * 1024,
};

/// `strips` come from the top to the bottom, each with the height that it has to have.
pub(super) fn stitched<E: From<Mismatch>>(
    size: PxSize,
    strips: impl Iterator<Item = Result<(i32, Vec<u8>), E>>,
) -> Result<Vec<u8>, E> {
    let no = |_| Mismatch;
    let side = |side: i32| u32::try_from(side).map_err(|_| Mismatch);
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, side(size.w)?, side(size.h)?);
    encoder.set_color(ColorType::Rgb);
    encoder.set_depth(BitDepth::Eight);
    encoder.set_compression(Compression::Fast);
    let mut writer = encoder.write_header().map_err(no)?;
    let mut to = writer.stream_writer().map_err(no)?;
    let mut left = size.h;
    for strip in strips {
        let (rows, png) = strip?;
        left -= rows;
        if rows <= 0 || left < 0 {
            return Err(Mismatch.into());
        }
        copy(&png, PxSize::new(size.w, rows), &mut to)?;
    }
    if left != 0 {
        return Err(Mismatch.into());
    }
    to.finish().map_err(no)?;
    writer.finish().map_err(no)?;
    Ok(out)
}

fn copy(png: &[u8], size: PxSize, to: &mut impl Write) -> Result<(), Mismatch> {
    let no = |_| Mismatch;
    let mut decoder = Decoder::new_with_limits(Cursor::new(png), ROOM);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(no)?;
    let info = reader.info();
    let is_right = |is: u32, has: i32| i32::try_from(is) == Ok(has);
    if !is_right(info.width, size.w) || !is_right(info.height, size.h) || info.interlaced {
        return Err(Mismatch);
    }
    let step = match reader.output_color_type().0 {
        ColorType::Rgb => DOT,
        // Pages are never transparent.
        ColorType::Rgba => DOT + 1,
        _ => return Err(Mismatch),
    };
    let mut line = vec![0; size.w as usize * DOT];
    for _ in 0..size.h {
        let row = reader.next_row().map_err(no)?.ok_or(Mismatch)?;
        for (to, from) in line
            .chunks_exact_mut(DOT)
            .zip(row.data().chunks_exact(step))
        {
            to.copy_from_slice(from.get(..DOT).ok_or(Mismatch)?);
        }
        to.write_all(&line).map_err(|_| Mismatch)?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use application::ports::PictureCodec;
    use domain::picture::Picture;

    use super::*;
    use crate::codec::PngCodec;

    /// Every row has a colour of its own.
    pub fn strip(w: i32, rows: std::ops::Range<i32>, alpha: u32) -> Vec<u8> {
        let size = PxSize::new(w, rows.len() as i32);
        let argb = rows
            .flat_map(|y| (0..w).map(move |x| alpha << 24 | (y as u32) << 8 | x as u32))
            .collect();
        let picture = Picture::new(size, argb).unwrap();
        PngCodec.encode(&picture).unwrap().to_vec()
    }

    fn stitch(size: PxSize, strips: Vec<(i32, Vec<u8>)>) -> Result<Vec<u8>, Mismatch> {
        stitched(size, strips.into_iter().map(Ok))
    }

    #[test]
    fn strips_become_one_picture_without_a_seam() {
        // One comes with transparency and one without.
        let strips = vec![
            (3, strip(5, 0..3, 0xff)),
            (1, strip(5, 3..4, 0x80)),
            (6, strip(5, 4..10, 0xff)),
        ];
        let png = stitch(PxSize::new(5, 10), strips).unwrap();
        let picture = PngCodec.decode(&png).unwrap();
        assert_eq!(picture.size(), PxSize::new(5, 10));
        for y in 0..10 {
            for (x, dot) in picture.row(y).iter().enumerate() {
                assert_eq!(*dot, 0xff00_0000 | (y as u32) << 8 | x as u32);
            }
        }
    }

    #[test]
    fn strips_that_do_not_make_up_the_picture_are_refused() {
        let size = PxSize::new(5, 4);
        let good = strip(5, 0..4, 0xff);
        let broken = good[..good.len() / 2].to_vec();
        for strips in [
            vec![],
            vec![(4, strip(4, 0..4, 0xff))],
            vec![(4, strip(5, 0..3, 0xff))],
            vec![(3, strip(5, 0..3, 0xff))],
            vec![(4, good.clone()), (4, good.clone())],
            vec![(0, good.clone())],
            vec![(-1, good.clone()), (5, good.clone())],
            vec![(4, broken)],
            vec![(4, b"not a picture".to_vec())],
        ] {
            assert_eq!(stitch(size, strips), Err(Mismatch));
        }
        assert!(stitch(size, vec![(4, good)]).is_ok());
        assert!(stitch(PxSize::new(0, 0), vec![]).is_err());
    }

    #[test]
    fn a_strip_that_says_it_is_huge_takes_no_memory() {
        let mut png = strip(5, 0..4, 0xff);
        png[16..24].copy_from_slice(&[0x7f, 0xff, 0xff, 0xff, 0x7f, 0xff, 0xff, 0xff]);
        assert!(stitch(PxSize::new(5, 4), vec![(4, png)]).is_err());
    }
}

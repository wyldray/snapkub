//! How a picture gets from the app to a process that it started: its length in eight bytes, lowest
//! first, and then the PNG.

use std::io::{self, Read, Write};

/// No picture the app can make is this large. More than this did not come from us.
const LARGEST_PNG: u64 = 512 * 1024 * 1024;
const LENGTH_BYTES: usize = size_of::<u64>();

pub fn send_png(mut to: impl Write, png: &[u8]) -> io::Result<()> {
    to.write_all(&(png.len() as u64).to_le_bytes())?;
    to.write_all(png)
}

/// The picture, only if exactly as much arrives as was announced. Half a picture must never
/// be taken for a whole one.
pub fn receive_png(mut from: impl Read) -> io::Result<Vec<u8>> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let refused = || io::Error::from(io::ErrorKind::InvalidData);
    let mut length = [0; LENGTH_BYTES];
    from.read_exact(&mut length)?;
    let length = u64::from_le_bytes(length);
    if length > LARGEST_PNG {
        return Err(refused());
    }
    let room = usize::try_from(length).map_err(|_| refused())?;
    let mut png = Vec::new();
    png.try_reserve_exact(room).map_err(|_| refused())?;
    from.by_ref().take(length).read_to_end(&mut png)?;
    // Waits for the pipe to close, so anything that follows the picture is noticed.
    let more = from.take(1).read(&mut [0])?;
    if png.len() != room || more > 0 || !png.starts_with(&SIGNATURE) {
        return Err(refused());
    }
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: [u8; 10] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2];

    fn sent(png: &[u8]) -> Vec<u8> {
        let mut pipe = Vec::new();
        send_png(&mut pipe, png).unwrap();
        pipe
    }

    #[test]
    fn a_picture_arrives_as_it_was_sent_and_only_a_png_is_taken() {
        assert_eq!(receive_png(&sent(&PNG)[..]).unwrap(), PNG);
        assert!(receive_png(&sent(b"MZ")[..]).is_err());
        assert!(receive_png(&sent(b"")[..]).is_err());
    }

    #[test]
    fn a_picture_that_stops_halfway_is_refused_wherever_it_stops() {
        let whole = sent(&PNG);
        for end in 0..whole.len() {
            assert!(receive_png(&whole[..end]).is_err(), "cut off after {end}");
        }
    }

    #[test]
    fn more_bytes_than_announced_are_refused() {
        let mut longer = sent(&PNG);
        longer.push(3);
        assert!(receive_png(&longer[..]).is_err());
    }

    #[test]
    fn a_length_beyond_the_limit_is_refused_before_anything_is_read() {
        struct Untouched;
        impl Read for Untouched {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::Other.into())
            }
        }
        for length in [LARGEST_PNG + 1, u64::MAX] {
            let refused = receive_png(length.to_le_bytes().chain(Untouched)).unwrap_err();
            assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        }
    }
}

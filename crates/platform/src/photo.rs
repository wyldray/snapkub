//! Reads the picture files that other programs made. Nothing in them can be trusted, so this runs only
//! in the process of the file dialog, which ends right after it.

use std::{fs::OpenOptions, io::Read, os::windows::fs::OpenOptionsExt, path::Path};

use domain::{
    geometry::PxSize,
    picture::{MAX_PIXELS, Picture, checked_area},
    scaling::fit,
};
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatBmp, GUID_ContainerFormatGif,
            GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_ContainerFormatTiff,
            GUID_ContainerFormatWebp, GUID_VendorMicrosoft, GUID_WICPixelFormat32bppBGRA,
            GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode, IWICBitmapSource,
            IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
            WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
            WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
            WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate90,
            WICBitmapTransformRotate180, WICBitmapTransformRotate270,
            WICDecodeMetadataCacheOnDemand,
        },
        Storage::FileSystem::FILE_SHARE_READ,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, StructuredStorage::PROPVARIANT},
            Variant::VT_UI2,
        },
    },
    core::{GUID, HSTRING, Interface, w},
};

/// No picture that fits in `MAX_PIXELS` needs a file like this.
const LARGEST_FILE: u64 = 256 * 1024 * 1024;

/// What the file dialog offers.
pub(crate) const KINDS: &str = "*.png;*.jpg;*.jpeg;*.jfif;*.bmp;*.gif;*.tif;*.tiff;*.webp";

/// From this orientation to the last one the picture lies on its side.
const LYING: u16 = 5;
const LAST: u16 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    TooLarge,
    /// Damaged, no picture at all, or of a kind that we do not read.
    Unreadable,
}

impl From<windows::core::Error> for Refused {
    fn from(_: windows::core::Error) -> Self {
        Self::Unreadable
    }
}

impl From<std::io::Error> for Refused {
    fn from(_: std::io::Error) -> Self {
        Self::Unreadable
    }
}

/// The picture in this file, upright and no larger than `room`. COM has to run on this thread.
pub(crate) fn read(path: &Path, room: PxSize) -> Result<Picture, Refused> {
    // While it is open nobody can change it or put another one in its place.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)?;
    let about = file.metadata()?;
    if !about.is_file() {
        return Err(Refused::Unreadable);
    }
    if about.len() > LARGEST_FILE {
        return Err(Refused::TooLarge);
    }
    let mut start = Vec::new();
    (&file).take(12).read_to_end(&mut start)?;
    let kind = kind_of(&start).ok_or(Refused::Unreadable)?;
    // SAFETY: COM runs on this thread, says the caller. All texts and sizes outlive the calls that
    // read them.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_READ.0)?;
        let decoder = wic.CreateDecoder(&kind, &GUID_VendorMicrosoft)?;
        decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        picture(&wic, &frame, room)
    }
}

/// Goes by what is in the file, because its name can say anything.
fn kind_of(start: &[u8]) -> Option<GUID> {
    Some(match start {
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => GUID_ContainerFormatPng,
        [0xFF, 0xD8, 0xFF, ..] => GUID_ContainerFormatJpeg,
        [b'B', b'M', ..] => GUID_ContainerFormatBmp,
        [b'G', b'I', b'F', b'8', ..] => GUID_ContainerFormatGif,
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => GUID_ContainerFormatTiff,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => GUID_ContainerFormatWebp,
        _ => return None,
    })
}

/// Every step asks the one before it for its pixels, so the whole picture never exists at its own size
/// unless the decoder needs that.
///
/// # Safety
/// COM runs on this thread.
unsafe fn picture(
    wic: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    room: PxSize,
) -> Result<Picture, Refused> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: as the caller says, and everything that is pointed at outlives its call.
    unsafe {
        frame.GetSize(&mut w, &mut h)?;
        let side = |v: u32| i32::try_from(v).map_err(|_| Refused::TooLarge);
        let size = PxSize::new(side(w)?, side(h)?);
        if size.area().ok_or(Refused::Unreadable)? > MAX_PIXELS {
            return Err(Refused::TooLarge);
        }
        let held = orientation(frame);
        let turn = upright(held);
        let room = match held {
            LYING..=LAST => PxSize::new(room.h, room.w),
            _ => room,
        };
        let small = fit(size, room);
        // Colours at their share, or pixels that nobody sees would shine through at soft edges.
        let mut source = converted(wic, frame, &GUID_WICPixelFormat32bppPBGRA)?;
        if small != size {
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(
                &source,
                small.w as u32,
                small.h as u32,
                WICBitmapInterpolationModeFant,
            )?;
            source = scaler.cast()?;
        }
        if turn != WICBitmapTransformRotate0 {
            // Turning reads from top to bottom, which decoders cannot do.
            let still = wic.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
            let turned = wic.CreateBitmapFlipRotator()?;
            turned.Initialize(&still, turn)?;
            source = turned.cast()?;
        }
        let source = converted(wic, &source, &GUID_WICPixelFormat32bppBGRA)?;
        source.GetSize(&mut w, &mut h)?;
        let size = PxSize::new(side(w)?, side(h)?);
        let mut pixels = vec![0u32; checked_area(size).map_err(|_| Refused::TooLarge)?];
        let bytes =
            std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), size_of_val(&*pixels));
        source.CopyPixels(std::ptr::null(), 4 * w, bytes)?;
        Picture::new(size, pixels).map_err(|_| Refused::Unreadable)
    }
}

/// # Safety
/// COM runs on this thread.
unsafe fn converted(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    format: &GUID,
) -> windows::core::Result<IWICBitmapSource> {
    // SAFETY: as the caller says.
    unsafe {
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            source,
            format,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.cast()
    }
}

/// How the camera was held, as a number from 1 to 8. Upright if the file does not say.
///
/// # Safety
/// COM runs on this thread.
unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    let mut value = PROPVARIANT::default();
    // SAFETY: as the caller says, and `value` outlives the call. Which part of it is read goes by what
    // it says it holds.
    unsafe {
        let read = frame
            .GetMetadataQueryReader()
            .and_then(|about| about.GetMetadataByName(w!("System.Photo.Orientation"), &mut value));
        let value = &value.Anonymous.Anonymous;
        if read.is_ok() && value.vt == VT_UI2 {
            value.Anonymous.uiVal
        } else {
            1
        }
    }
}

/// What puts the picture upright. First it is flipped and then turned.
fn upright(orientation: u16) -> WICBitmapTransformOptions {
    let both = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| {
        WICBitmapTransformOptions(a.0 | b.0)
    };
    match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => both(
            WICBitmapTransformFlipHorizontal,
            WICBitmapTransformRotate270,
        ),
        6 => WICBitmapTransformRotate90,
        7 => both(WICBitmapTransformFlipHorizontal, WICBitmapTransformRotate90),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use application::ports::PictureCodec;
    use windows::Win32::{
        Foundation::GENERIC_WRITE,
        Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, WICBitmapEncoderNoCache},
    };

    use super::*;
    use crate::{codec::PngCodec, com::Com};

    const ROOM: PxSize = PxSize { w: 4_000, h: 4_000 };

    /// A folder of its own for each test, which is gone after it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("snapkub-photo-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir(&folder).unwrap();
            Self(folder)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Sixty by forty, red on the left, blue on the right, and black in the corner at the top left.
    fn flag(x: i32, y: i32) -> u32 {
        match (x, y) {
            (0..15, 0..10) => 0xFF00_0000,
            (..30, _) => 0xFFFF_0000,
            _ => 0xFF00_00FF,
        }
    }

    fn painted(size: PxSize, colour: impl Fn(i32, i32) -> u32) -> Picture {
        let all = (0..size.h).flat_map(|y| (0..size.w).map(move |x| (x, y)));
        let pixels = all.map(|(x, y)| colour(x, y)).collect();
        Picture::new(size, pixels).unwrap()
    }

    fn png(picture: &Picture) -> Vec<u8> {
        PngCodec.encode(picture).unwrap().to_vec()
    }

    /// The flag in a file of this kind, as a camera writes it that was held like `held`.
    fn write(path: &Path, kind: &GUID, held: Option<u16>) {
        let bytes: Vec<u8> = (0..40)
            .flat_map(|y| (0..60).flat_map(move |x| flag(x, y).to_le_bytes().into_iter().take(3)))
            .collect();
        // SAFETY: COM runs on this thread, and everything pointed at outlives its call.
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let file = wic.CreateStream().unwrap();
            file.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)
                .unwrap();
            let encoder = wic.CreateEncoder(kind, std::ptr::null()).unwrap();
            encoder.Initialize(&file, WICBitmapEncoderNoCache).unwrap();
            let (mut frame, mut options) = (None, None);
            encoder.CreateNewFrame(&mut frame, &mut options).unwrap();
            let frame = frame.unwrap();
            frame.Initialize(options.as_ref()).unwrap();
            frame.SetSize(60, 40).unwrap();
            let mut format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut format).unwrap();
            assert_eq!(format, GUID_WICPixelFormat24bppBGR);
            if let Some(held) = held {
                let about = frame.GetMetadataQueryWriter().unwrap();
                let held = PROPVARIANT::from(held);
                about
                    .SetMetadataByName(w!("System.Photo.Orientation"), &held)
                    .unwrap();
            }
            frame.WritePixels(40, 180, &bytes).unwrap();
            frame.Commit().unwrap();
            encoder.Commit().unwrap();
        }
    }

    fn is_close(pixel: u32, wanted: u32) -> bool {
        let parts = pixel.to_le_bytes().into_iter().zip(wanted.to_le_bytes());
        parts.into_iter().all(|(a, b)| a.abs_diff(b) < 24)
    }

    #[test]
    fn pictures_of_every_kind_come_in_whatever_their_files_are_called() {
        let _com = Com::start().unwrap();
        let folder = Folder::new("kinds");
        let size = PxSize::new(60, 40);
        let file = folder.file("a.jpg", &png(&painted(size, flag)));
        assert_eq!(
            read(&file, ROOM).unwrap().argb(),
            painted(size, flag).argb()
        );
        for kind in [
            GUID_ContainerFormatJpeg,
            GUID_ContainerFormatBmp,
            GUID_ContainerFormatTiff,
        ] {
            let path = folder.0.join(format!("{kind:?}.png"));
            write(&path, &kind, None);
            let picture = read(&path, ROOM).unwrap();
            assert_eq!(picture.size(), size, "{kind:?}");
            for (x, y) in [(4, 4), (10, 30), (50, 20)] {
                let pixel = picture.argb()[(y * 60 + x) as usize];
                assert!(is_close(pixel, flag(x, y)), "{kind:?} {pixel:08x}");
            }
        }
        // The smallest GIF there is: one pixel that can be seen through.
        let gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
        let picture = read(&folder.file("b.gif", gif), ROOM).unwrap();
        assert_eq!(
            (picture.size(), picture.argb()),
            (PxSize::new(1, 1), &[0][..])
        );
    }

    #[test]
    fn photos_stand_upright_however_the_camera_was_held() {
        let _com = Com::start().unwrap();
        let folder = Folder::new("held");
        // Where the black corner is in the upright picture, and whether that one stands on end.
        for (held, right, below, on_end) in [
            (1, false, false, false),
            (2, true, false, false),
            (3, true, true, false),
            (4, false, true, false),
            (5, false, false, true),
            (6, true, false, true),
            (7, true, true, true),
            (8, false, true, true),
        ] {
            let path = folder.0.join(format!("{held}.jpg"));
            write(&path, &GUID_ContainerFormatJpeg, Some(held));
            // Half as large, so that it is scaled on the way too.
            let room = if on_end { (40, 30) } else { (30, 40) };
            let picture = read(&path, PxSize::new(room.0, room.1)).unwrap();
            let size = if on_end { (20, 30) } else { (30, 20) };
            assert_eq!(picture.size(), PxSize::new(size.0, size.1), "{held}");
            let x = if right { size.0 - 3 } else { 2 };
            let y = if below { size.1 - 3 } else { 2 };
            let pixel = picture.argb()[(y * size.0 + x) as usize];
            assert!(is_close(pixel, 0xFF00_0000), "{held} {pixel:08x}");
        }
    }

    #[test]
    fn large_pictures_shrink_to_the_room_and_their_hidden_colours_stay_hidden() {
        let _com = Com::start().unwrap();
        let folder = Folder::new("large");
        let size = PxSize::new(900, 600);
        // White that nobody sees, next to a black that everybody does.
        let half = painted(
            size,
            |x, _| if x % 2 == 0 { 0xFF00_0000 } else { 0x00FF_FFFF },
        );
        let file = folder.file("a.png", &png(&half));
        let picture = read(&file, PxSize::new(300, 300)).unwrap();
        assert_eq!(picture.size(), PxSize::new(300, 200));
        for pixel in picture.argb() {
            let [b, g, r, a] = pixel.to_le_bytes();
            assert!((80..=176).contains(&a), "{pixel:08x}");
            assert!(b.max(g).max(r) < 4, "{pixel:08x}");
        }
        // Small ones stay as they are.
        let small = folder.file("b.png", &png(&painted(PxSize::new(60, 40), flag)));
        assert_eq!(read(&small, ROOM).unwrap().size(), PxSize::new(60, 40));
    }

    #[test]
    fn files_that_lie_or_are_broken_are_refused_and_never_bring_anything_down() {
        let _com = Com::start().unwrap();
        let folder = Folder::new("bad");
        let good = png(&painted(PxSize::new(60, 40), flag));
        let refused = |name: &str, bytes: &[u8]| read(&folder.file(name, bytes), ROOM).unwrap_err();
        assert_eq!(
            refused("words.png", b"this is no picture"),
            Refused::Unreadable
        );
        assert_eq!(refused("empty.png", b""), Refused::Unreadable);
        for end in [8, 20, 40, good.len() / 2] {
            let _ = read(&folder.file("cut.png", &good[..end]), ROOM);
        }
        assert_eq!(refused("cut.png", &good[..30]), Refused::Unreadable);
        // A few bytes that say they are four hundred million pixels.
        let mut lie = Vec::new();
        let mut encoder = png::Encoder::new(&mut lie, 20_000, 20_000);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[])
            .unwrap_err();
        // Only the start of the file, up to the size. The pixels are those of a small picture.
        lie.truncate(33);
        lie.extend(&good[33..]);
        assert_eq!(refused("wide.png", &lie), Refused::TooLarge);
        // Nothing of a file that is too large is read.
        let path = folder.0.join("huge.png");
        fs::File::create(&path)
            .unwrap()
            .set_len(LARGEST_FILE + 1)
            .unwrap();
        assert_eq!(read(&path, ROOM).unwrap_err(), Refused::TooLarge);
        assert_eq!(read(&folder.0, ROOM).unwrap_err(), Refused::Unreadable);
        let gone = folder.0.join("gone.png");
        assert_eq!(read(&gone, ROOM).unwrap_err(), Refused::Unreadable);
    }
}

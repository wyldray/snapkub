//! Makes an MP4 file out of pictures and sound, with the encoders of Windows.

use domain::{
    film::{FRAMES_PER_SECOND, bit_rate, develop, film_bytes},
    geometry::PxSize,
};
use windows::{
    Win32::{
        Foundation::E_OUTOFMEMORY,
        Media::MediaFoundation::{
            CODECAPI_AVEncCommonMaxBitRate, CODECAPI_AVEncCommonMeanBitRate,
            CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
            CODECAPI_AVEncMPVGOPSize, CODECAPI_AVLowLatencyMode, IMFMediaBuffer, IMFMediaType,
            IMFSinkWriter, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_ALL_SAMPLES_INDEPENDENT,
            MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
            MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
            MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
            MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO,
            MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE,
            MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
            MF_SINK_WRITER_DISABLE_THROTTLING, MF_TRANSCODE_CONTAINERTYPE, MFAudioFormat_AAC,
            MFAudioFormat_PCM, MFMediaType_Audio, MFMediaType_Video, MFNominalRange_16_235,
            MFTranscodeContainerType_MPEG4, MFVideoFormat_H264, MFVideoFormat_NV12,
            MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoTransFunc_709,
            MFVideoTransferMatrix_BT709, eAVEncCommonRateControlMode_PeakConstrainedVBR,
            eAVEncH264VProfile_High,
        },
    },
    core::Result,
};

use super::{
    foundation::Foundation,
    mix::{CHANNELS, SAMPLES_PER_SECOND},
    reel::Reel,
    sheets::Shelf,
};

/// Times are counted in steps of 100 nanoseconds.
pub(super) const SECOND: i64 = 10_000_000;
/// One is being filled, one is being encoded, and the others smooth out what comes in between.
const SHEETS: usize = 6;
/// Every so many pictures one is written whole, for players to jump to. On a screen with much text these
/// take most of the room: once a second, as the encoder would do it, makes a file three times as large.
const WHOLE_EVERY: u32 = 150;
/// 160 kbit/s, one of the four rates that the encoder of Windows knows.
const SOUND_BYTES_PER_SECOND: u32 = 20_000;
const BITS_PER_SAMPLE: u32 = 16;

pub(super) struct Writer {
    size: PxSize,
    sink: IMFSinkWriter,
    picture: u32,
    sound: Option<u32>,
    shelf: Shelf,
}

/// What the file is to hold.
#[derive(Clone, Copy)]
pub(super) struct Wish {
    pub(super) size: PxSize,
    pub(super) has_sound: bool,
}

impl Writer {
    pub(super) fn new(foundation: &Foundation, reel: &Reel, wish: Wish) -> Result<Self> {
        let Wish { size, .. } = wish;
        let shelf = Shelf::new(SHEETS, film_bytes(size)).ok_or(E_OUTOFMEMORY)?;
        // SAFETY: every object is alive for as long as it is used, and all texts are constants.
        unsafe {
            let how = foundation.attributes()?;
            how.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            // The number of sheets is the limit. Waiting in here would only make the next picture late.
            how.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            // The encoder of the graphics card is not used. On the first try it took up to 15 seconds to
            // start, and later it stopped for a second now and then.
            how.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 0)?;
            let sink = foundation.sink_writer(&foundation.byte_stream(&reel.stream())?, &how)?;

            let picture = sink.AddStream(&coded_picture(foundation, size)?)?;
            let rate = bit_rate(size);
            let encoder = foundation.attributes()?;
            let shape = [
                (
                    CODECAPI_AVEncCommonRateControlMode,
                    eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
                ),
                (CODECAPI_AVEncCommonMeanBitRate, rate),
                (CODECAPI_AVEncCommonMaxBitRate, rate * 2),
                (CODECAPI_AVEncMPVGOPSize, WHOLE_EVERY),
                // Pictures that are built from later ones would begin a picture later than the sound.
                (CODECAPI_AVEncMPVDefaultBPictureCount, 0),
                // Otherwise the encoder keeps so many pictures that 2560x1440 needs more than 1 GB.
                (CODECAPI_AVLowLatencyMode, 1),
            ];
            for (what, much) in &shape {
                encoder.SetUINT32(what, *much)?;
            }
            sink.SetInputMediaType(picture, &plain_picture(foundation, size)?, &encoder)?;

            let sound = if wish.has_sound {
                let sound = sink.AddStream(&coded_sound(foundation)?)?;
                sink.SetInputMediaType(sound, &plain_sound(foundation)?, None)?;
                Some(sound)
            } else {
                None
            };
            sink.BeginWriting()?;
            Ok(Self {
                size,
                sink,
                picture,
                sound,
                shelf,
            })
        }
    }

    /// Answers whether the encoder had room for the picture.
    pub(super) fn picture(
        &mut self,
        foundation: &Foundation,
        argb: &[u32],
        at: i64,
    ) -> Result<bool> {
        let Some(mut sheet) = self.shelf.take() else {
            return Ok(false);
        };
        develop(argb, self.size, sheet.bytes());
        let length = SECOND / i64::from(FRAMES_PER_SECOND);
        self.write(foundation, self.picture, &sheet.hand_over(), at, length)?;
        Ok(true)
    }

    pub(super) fn sound(
        &mut self,
        foundation: &Foundation,
        samples: &[i16],
        at: i64,
    ) -> Result<()> {
        let Some(sound) = self.sound else {
            return Ok(());
        };
        let bytes = size_of_val(samples) as u32;
        // SAFETY: the buffer has room for all samples, and nobody else knows it yet.
        let buffer = unsafe {
            let buffer = foundation.buffer(bytes)?;
            let mut start = std::ptr::null_mut();
            buffer.Lock(&mut start, None, None)?;
            start.copy_from_nonoverlapping(samples.as_ptr().cast(), bytes as usize);
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes)?;
            buffer
        };
        let count = (samples.len() / CHANNELS) as i64;
        let length = count * SECOND / i64::from(SAMPLES_PER_SECOND);
        self.write(foundation, sound, &buffer, at, length)
    }

    fn write(
        &self,
        foundation: &Foundation,
        stream: u32,
        buffer: &IMFMediaBuffer,
        at: i64,
        length: i64,
    ) -> Result<()> {
        let sample = foundation.sample()?;
        // SAFETY: all objects are alive, and the writer holds on to what it needs.
        unsafe {
            sample.AddBuffer(buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(length)?;
            self.sink.WriteSample(stream, &sample)
        }
    }

    /// Waits until everything is in the file.
    pub(super) fn finish(self) -> Result<()> {
        // SAFETY: nothing is written after this.
        unsafe { self.sink.Finalize() }
    }
}

const fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

fn picture_type(foundation: &Foundation, size: PxSize) -> Result<IMFMediaType> {
    let kind = foundation.media_type()?;
    // SAFETY: the object is ours, and the values have the types that Windows documents for them.
    unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.w as u32, size.h as u32))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(FRAMES_PER_SECOND, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // What `develop` does to the colours. Players have to know it to undo it.
        kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    }
    Ok(kind)
}

fn coded_picture(foundation: &Foundation, size: PxSize) -> Result<IMFMediaType> {
    let kind = picture_type(foundation, size)?;
    // SAFETY: as above.
    unsafe {
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        kind.SetUINT32(&MF_MT_AVG_BITRATE, bit_rate(size))?;
        kind.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
    }
    Ok(kind)
}

fn plain_picture(foundation: &Foundation, size: PxSize) -> Result<IMFMediaType> {
    let kind = picture_type(foundation, size)?;
    // SAFETY: as above.
    unsafe {
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        // Positive: the first row is the top one.
        kind.SetUINT32(&MF_MT_DEFAULT_STRIDE, size.w as u32)?;
        kind.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    }
    Ok(kind)
}

fn sound_type(foundation: &Foundation) -> Result<IMFMediaType> {
    let kind = foundation.media_type()?;
    // SAFETY: as above.
    unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLES_PER_SECOND)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, BITS_PER_SAMPLE)?;
    }
    Ok(kind)
}

fn coded_sound(foundation: &Foundation) -> Result<IMFMediaType> {
    let kind = sound_type(foundation)?;
    // SAFETY: as above.
    unsafe {
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, SOUND_BYTES_PER_SECOND)?;
        // The sound alone, as MP4 wants it.
        kind.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
    }
    Ok(kind)
}

fn plain_sound(foundation: &Foundation) -> Result<IMFMediaType> {
    let kind = sound_type(foundation)?;
    let block = CHANNELS as u32 * BITS_PER_SAMPLE / 8;
    // SAFETY: as above.
    unsafe {
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block)?;
        kind.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            block * SAMPLES_PER_SECOND,
        )?;
        kind.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    }
    Ok(kind)
}

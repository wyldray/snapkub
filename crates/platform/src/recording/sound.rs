//! What the computer plays and what the microphone hears.
//!
//! Windows turns every device's sound into the one kind that the mixer knows.

use std::ptr::null_mut;

use application::ports::PortError;
use windows::Win32::{
    Media::{
        Audio::{
            AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
            AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient,
            IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eConsole, eRender,
        },
        Multimedia::WAVE_FORMAT_IEEE_FLOAT,
    },
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

use super::{
    mix::{CHANNELS, Heard, Piece, SAMPLES_PER_SECOND},
    writer::SECOND,
};
use crate::error::Step;

/// The device did not answer, this time or for good.
pub(super) struct Deaf;

pub(super) trait Sound {
    /// Hands over everything that was heard since the last time.
    fn listen(&mut self, take: &mut dyn FnMut(&Piece)) -> Result<(), Deaf>;
}

/// A device that listens until this is dropped.
pub(super) struct Device {
    client: IAudioClient,
    ears: IAudioCaptureClient,
}

impl Device {
    /// What plays on the computer, from every program. COM runs on this thread.
    pub(super) fn computer() -> Result<Self, PortError> {
        Self::open(true)
    }

    /// Windows shows people that the microphone is in use from here on.
    pub(super) fn microphone() -> Result<Self, PortError> {
        Self::open(false)
    }

    fn open(computer: bool) -> Result<Self, PortError> {
        let block = (CHANNELS * size_of::<f32>()) as u16;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: SAMPLES_PER_SECOND,
            nAvgBytesPerSec: SAMPLES_PER_SECOND * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let (flow, more) = if computer {
            (eRender, AUDCLNT_STREAMFLAGS_LOOPBACK)
        } else {
            (eCapture, 0)
        };
        let flags =
            more | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: COM runs on this thread, every object is alive while it is used, and the format
        // outlives the call that reads it.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).step("list devices")?;
            let device = devices
                .GetDefaultAudioEndpoint(flow, eConsole)
                .step("find a sound device")?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .step("open a sound device")?;
            // A second of room, because we look only between two pictures.
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND, 0, &format, None)
                .step("listen to a sound device")?;
            let ears = client.GetService().step("listen to a sound device")?;
            client.Start().step("listen to a sound device")?;
            Ok(Self { client, ears })
        }
    }
}

impl Sound for Device {
    fn listen(&mut self, take: &mut dyn FnMut(&Piece)) -> Result<(), Deaf> {
        // A second holds a hundred pieces. A device that never comes to an end has to wait.
        const MOST_PIECES: usize = 1000;
        for _ in 0..MOST_PIECES {
            let (mut start, mut count, mut flags, mut at) = (null_mut(), 0, 0, 0);
            // SAFETY: all places outlive the call. The memory stays ours until `ReleaseBuffer`, and
            // holds this many moments of the format that was agreed on.
            unsafe {
                if self.ears.GetNextPacketSize().map_err(|_| Deaf)? == 0 {
                    return Ok(());
                }
                self.ears
                    .GetBuffer(&mut start, &mut count, &mut flags, None, Some(&mut at))
                    .map_err(|_| Deaf)?;
                let says = |flag: i32| flags & flag as u32 != 0;
                let sound = start.cast::<f32>();
                let is_silent = says(AUDCLNT_BUFFERFLAGS_SILENT.0);
                let sound = if is_silent || sound.is_null() || !sound.is_aligned() {
                    Heard::Nothing(count as usize)
                } else {
                    Heard::Sound(std::slice::from_raw_parts(sound, count as usize * CHANNELS))
                };
                take(&Piece {
                    at: (!says(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0))
                        .then(|| i64::try_from(at).ok())
                        .flatten(),
                    sound,
                    follows_gap: says(AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0),
                });
                self.ears.ReleaseBuffer(count).map_err(|_| Deaf)?;
            }
        }
        Ok(())
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the client is ours. One whose device is gone only reports an error.
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    use windows::Win32::Media::Audio::IAudioRenderClient;

    use super::*;
    use crate::com::Com;

    /// Plays silence, so that the computer has something to say.
    fn play_nothing() -> IAudioClient {
        // SAFETY: COM runs on this thread, and the format that Windows hands out is freed once.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
            let format = client.GetMixFormat().unwrap();
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2 * SECOND, 0, format, None)
                .unwrap();
            windows::Win32::System::Com::CoTaskMemFree(Some(format.cast()));
            let room = client.GetBufferSize().unwrap();
            let mouth: IAudioRenderClient = client.GetService().unwrap();
            mouth.GetBuffer(room).unwrap();
            let silent = AUDCLNT_BUFFERFLAGS_SILENT.0 as u32;
            mouth.ReleaseBuffer(room, silent).unwrap();
            client.Start().unwrap();
            client
        }
    }

    /// Listens for a second and only counts. Nothing that it hears is kept.
    #[test]
    #[ignore = "opens the real speakers"]
    fn the_real_computer_is_heard_in_time() {
        let _com = Com::start_shared().unwrap();
        let client = play_nothing();
        let mut computer = Device::computer().ok().unwrap();
        let since = Instant::now();
        let (mut moments, mut times) = (0, Vec::new());
        while since.elapsed() < Duration::from_secs(1) {
            sleep(Duration::from_millis(33));
            let heard = computer.listen(&mut |piece| {
                moments += match piece.sound {
                    Heard::Nothing(count) => count,
                    Heard::Sound(sound) => sound.len() / CHANNELS,
                };
                times.push(piece.at);
            });
            assert!(heard.is_ok());
        }
        // SAFETY: the client is ours.
        unsafe { client.Stop().unwrap() };
        println!("{moments} moments in {} pieces", times.len());
        assert!((40_000..=52_000).contains(&moments));
        let times: Vec<i64> = times.into_iter().map(Option::unwrap).collect();
        assert!(times.is_sorted());
        let whole = times.last().unwrap() - times[0];
        assert!((SECOND * 8 / 10..SECOND * 11 / 10).contains(&whole));
    }
}

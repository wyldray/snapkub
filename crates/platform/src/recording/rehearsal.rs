//! For tests only: recordings of made-up pictures and tones, and a look at what came of them. Nothing of
//! the person at the computer is seen, heard or written.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    thread::sleep,
    time::Duration,
};

use application::ports::PortError;
use domain::{
    film::FRAMES_PER_SECOND,
    geometry::{PxRect, PxSize},
};
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        Media::MediaFoundation::{
            IMFMediaType, IMFSourceReader, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
            MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
            MF_PD_DURATION, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
            MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
            MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFAudioFormat_PCM, MFCreateMediaType,
            MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video, MFSTARTUP_NOSOCKET,
            MFShutdown, MFStartup, MFVideoFormat_NV12,
        },
    },
    core::{GUID, HSTRING},
};

use super::{
    child::{Set, SystemClock, run_on},
    mix::{CHANNELS, Heard, Piece, SAMPLES_PER_SECOND},
    reel::room_in,
    screen::{Look, Pictures, Screen},
    sound::{Deaf, Sound},
    studio::Clock,
    writer::SECOND,
};
use crate::com::Com;

/// What there is to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Bars of colour, a number that counts pictures, and a light that goes on with the tone.
    Test,
    /// A page of text with a pointer that moves now and then.
    Page,
    /// The page scrolls all the time.
    Scroll,
    /// Every picture is another one than the last.
    Storm,
    /// Like `Test`, but the process crashes after a second.
    Crash,
    /// Like `Test`, but after a second it does nothing any more.
    Hang,
    /// What is really on the screen. Only for an area that a window of the test covers.
    Real,
}

/// What the sound devices do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tones {
    /// A tone in the first tenth of every second.
    Play,
    /// The computer's sound goes away after a second.
    Leave,
    /// Windows lets nobody use them.
    Refuse,
}

#[derive(Clone, Debug)]
pub struct Play {
    pub folder: PathBuf,
    pub show: Show,
    pub tones: Tones,
}

/// The recorder with made-up pictures and sound.
pub fn run(play: Play) -> ExitCode {
    run_on(set(play))
}

pub(super) fn set(play: Play) -> Set {
    let Play {
        folder,
        show,
        tones,
    } = play;
    let device = move |leaves| -> Result<Box<dyn Sound>, PortError> {
        if tones == Tones::Refuse {
            return Err(PortError::System {
                what: "listen to a made-up device",
                code: E_ACCESSDENIED.0,
            });
        }
        Ok(Box::new(Tone::new(leaves && tones == Tones::Leave)))
    };
    Set {
        folder: Box::new(move || Ok(folder.clone())),
        room: Box::new(room_in),
        pictures: Box::new(move |area, film| {
            Ok(match show {
                Show::Real => {
                    Screen::new(area, film)?.map(|screen| Box::new(screen) as Box<dyn Pictures>)
                }
                Show::Page | Show::Scroll | Show::Storm => Some(Box::new(Pages::new(film, show))),
                _ => Some(Box::new(Chart::new(film, show))),
            })
        }),
        computer: Box::new(move || device(true)),
        microphone: Box::new(move || device(false)),
    }
}

fn is_lit(time: i64) -> bool {
    time % SECOND < SECOND / 10
}

/// The colours of the bars, from left to right.
pub const BARS: [u32; 8] = [
    0xff_ffff, 0xff_ff00, 0x00_ffff, 0x00_ff00, 0xff_00ff, 0xff_0000, 0x00_00ff, 0xff_6413,
];
const BLOCK: i32 = 16;
const BITS: i32 = 12;
const LIGHT: PxRect = PxRect::new(16, 100, 48, 48);
const COUNTER: PxRect = PxRect::new(16, 64, BLOCK * BITS, BLOCK);

struct Chart {
    size: PxSize,
    argb: Vec<u32>,
    clock: SystemClock,
    /// When somebody looked for the first time.
    start: Option<i64>,
    show: Show,
}

impl Chart {
    fn new(size: PxSize, show: Show) -> Self {
        Self {
            size,
            argb: vec![0; size.area().unwrap()],
            start: None,
            clock: SystemClock::new(),
            show,
        }
    }

    fn fill(&mut self, r: PxRect, colour: u32) {
        let w = self.size.w as usize;
        for row in self
            .argb
            .chunks_exact_mut(w)
            .skip(r.y as usize)
            .take(r.h as usize)
        {
            row.iter_mut()
                .skip(r.x as usize)
                .take(r.w as usize)
                .for_each(|p| *p = colour);
        }
    }
}

impl Pictures for Chart {
    fn look(&mut self) -> Look {
        let now = self.clock.now();
        let start = *self.start.get_or_insert(now);
        let count = ((now - start) * i64::from(FRAMES_PER_SECOND) / SECOND) as i32;
        if count > 30 {
            match self.show {
                Show::Crash => panic!("as the test wants it"),
                Show::Hang => sleep(Duration::from_secs(3600)),
                _ => {}
            }
        }
        let PxSize { w, h } = self.size;
        self.fill(PxRect::new(0, 0, w, h), 0x40_4040);
        let bar = w / BARS.len() as i32;
        for (i, colour) in (0..).zip(BARS) {
            self.fill(PxRect::new(i * bar, 0, bar, 48), colour);
        }
        for bit in 0..BITS {
            let colour = if count >> bit & 1 == 1 { 0xff_ffff } else { 0 };
            let x = COUNTER.x + bit * BLOCK;
            self.fill(PxRect::new(x, COUNTER.y, BLOCK, BLOCK), colour);
        }
        self.fill(LIGHT, if is_lit(now) { 0xff_ffff } else { 0 });
        self.fill(PxRect::new(count * 4 % (w - 20), h - 24, 20, 20), 0xf0_f0f0);
        Look::Seen
    }

    fn argb(&self) -> &[u32] {
        &self.argb
    }
}

/// Higher than the screen, so that scrolling costs nothing here.
const SPARE_ROWS: i32 = 240;

struct Pages {
    size: PxSize,
    argb: Vec<u32>,
    show: Show,
    count: i32,
    /// The top row of what is seen.
    top: i32,
    pointer: Vec<(usize, u32)>,
}

impl Pages {
    fn new(size: PxSize, show: Show) -> Self {
        let mut argb = Vec::with_capacity((size.w * (size.h + SPARE_ROWS)) as usize);
        for y in 0..size.h + SPARE_ROWS {
            for x in 0..size.w {
                argb.push(if show == Show::Storm {
                    let (x, y) = (x as f32, y as f32);
                    let v = |k: f32| (128.0 + 110.0 * (x / k).sin() * (y / (k * 0.7)).cos()) as u32;
                    v(23.0) << 16 | v(41.0) << 8 | v(67.0)
                } else {
                    ink(x, y)
                });
            }
        }
        Self {
            size,
            argb,
            show,
            count: 0,
            top: 0,
            pointer: Vec::new(),
        }
    }
}

/// Lines of small strokes about as dense as text. A third of each line and some lines are empty.
fn ink(x: i32, y: i32) -> u32 {
    const PAPER: u32 = 0xf6_f6f6;
    let (line, row, letter, column) = (y / 20, y % 20, x / 8, x % 8);
    let shape = ((letter * 7919) ^ (line * 104_729)).wrapping_mul(31) >> 3;
    let is_text = (4..15).contains(&row) && column < 6 && line % 5 != 4 && x % 960 < 640;
    let is_ink = shape >> ((column / 2 + row / 3 * 3) % 13) & 1 == 1 && letter % 7 != 6;
    if is_text && is_ink { 0x20_2020 } else { PAPER }
}

impl Pictures for Pages {
    fn look(&mut self) -> Look {
        self.count += 1;
        let there_and_back = |n: i32| (n % (2 * SPARE_ROWS) - SPARE_ROWS).abs();
        match self.show {
            Show::Scroll => self.top = there_and_back(self.count * 6),
            Show::Storm => self.top = self.count * 97 % SPARE_ROWS,
            // Moves for one second of every three.
            _ if self.count % 90 < 30 => {
                for (at, before) in self.pointer.drain(..) {
                    self.argb[at] = before;
                }
                let x = self.count * 9 % (self.size.w - 16);
                let y = self.count * 5 % (self.size.h - 20);
                for (dx, dy) in (0..20).flat_map(|dy| (0..=dy / 2).map(move |dx| (dx, dy))) {
                    let at = ((y + dy) * self.size.w + x + dx) as usize;
                    self.pointer.push((at, self.argb[at]));
                    self.argb[at] = 0;
                }
            }
            _ => {}
        }
        Look::Seen
    }

    fn argb(&self) -> &[u32] {
        let start = (self.top * self.size.w) as usize;
        &self.argb[start..start + self.size.area().unwrap()]
    }
}

/// How high the tone is.
pub const PITCH: f32 = 1000.0;

/// Gives its sound in pieces of ten milliseconds, like a real device.
struct Tone {
    clock: SystemClock,
    start: i64,
    given: i64,
    leaves: bool,
}

impl Tone {
    fn new(leaves: bool) -> Self {
        let clock = SystemClock::new();
        Self {
            start: clock.now(),
            clock,
            given: 0,
            leaves,
        }
    }
}

impl Sound for Tone {
    fn listen(&mut self, take: &mut dyn FnMut(&Piece)) -> Result<(), Deaf> {
        const PIECE: i64 = SECOND / 100;
        let moments = SAMPLES_PER_SECOND as i64 / 100;
        while self.start + (self.given + 1) * PIECE < self.clock.now() {
            if self.leaves && self.given > 100 {
                return Err(Deaf);
            }
            let at = self.start + self.given * PIECE;
            let mut sound = Vec::with_capacity(moments as usize * CHANNELS);
            for i in 0..moments {
                let time = at + i * SECOND / i64::from(SAMPLES_PER_SECOND);
                let turn = (time % SECOND) as f32 / SECOND as f32 * PITCH * std::f32::consts::TAU;
                let v = if is_lit(time) { turn.sin() * 0.4 } else { 0.0 };
                sound.extend([v; CHANNELS]);
            }
            take(&Piece {
                at: Some(at),
                sound: Heard::Sound(&sound),
                follows_gap: false,
            });
            self.given += 1;
        }
        Ok(())
    }
}

/// One picture of a finished video.
#[derive(Clone, Debug)]
pub struct Still {
    pub at: Duration,
    /// The number that `Show::Test` wrote on it.
    pub count: i32,
    pub is_lit: bool,
    /// The bars as a player shows them.
    pub bars: [u32; 8],
}

/// What a player finds in a video.
#[derive(Debug, Default)]
pub struct Seen {
    pub size: PxSize,
    pub length: Duration,
    pub stills: Vec<Still>,
    /// The left side, 48000 values per second from the beginning on. `None` without any sound.
    pub sound: Option<Vec<i16>>,
}

/// Plays the whole file. Panics when that does not work.
pub fn watch(file: &Path) -> Seen {
    let _com = Com::start_shared().unwrap();
    // SAFETY: COM runs on this thread, every object is released before the end, and all places for answers
    // outlive the calls.
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).unwrap();
        let seen = play(file);
        MFShutdown().unwrap();
        seen
    }
}

/// # Safety
/// Media Foundation runs.
unsafe fn play(file: &Path) -> Seen {
    let picture = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let sound = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let mut seen = Seen::default();
    // SAFETY: the caller promises it. The rest is as in `watch`.
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None).unwrap();
        let length = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .unwrap();
        let length = u64::try_from(&length).unwrap();
        seen.length = Duration::from_nanos(length * 100);
        let as_plain = |major: &GUID, kind: &GUID| -> IMFMediaType {
            let plain = MFCreateMediaType().unwrap();
            plain.SetGUID(&MF_MT_MAJOR_TYPE, major).unwrap();
            plain.SetGUID(&MF_MT_SUBTYPE, kind).unwrap();
            plain
        };
        let plain = as_plain(&MFMediaType_Video, &MFVideoFormat_NV12);
        let size = reader.GetNativeMediaType(picture, 0).unwrap();
        let size = size.GetUINT64(&MF_MT_FRAME_SIZE).unwrap();
        seen.size = PxSize::new((size >> 32) as i32, size as u32 as i32);
        reader.SetCurrentMediaType(picture, None, &plain).unwrap();
        each_sample(&reader, picture, |at, bytes| {
            let coded = reader.GetCurrentMediaType(picture).unwrap();
            let coded = coded.GetUINT64(&MF_MT_FRAME_SIZE).unwrap();
            let (w, h) = ((coded >> 32) as usize, coded as u32 as usize);
            seen.stills.push(still(at, bytes, seen.size, w, h));
        });
        let plain = as_plain(&MFMediaType_Audio, &MFAudioFormat_PCM);
        plain.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).unwrap();
        if reader.SetCurrentMediaType(sound, None, &plain).is_ok() {
            let kind = reader.GetCurrentMediaType(sound).unwrap();
            let rate = kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap();
            let sides = kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap();
            assert_eq!((rate, sides), (SAMPLES_PER_SECOND, CHANNELS as u32));
            let mut line = Vec::new();
            each_sample(&reader, sound, |at, bytes| {
                let place = at.as_micros() as usize * 48 / 1000;
                // The times are rounded, so a value or two may be missing or too many.
                assert!(line.len().abs_diff(place) < 3, "a gap in the sound");
                line.resize(place, 0);
                let left = bytes
                    .chunks_exact(4)
                    .map(|m| i16::from_le_bytes([m[0], m[1]]));
                line.extend(left);
            });
            seen.sound = Some(line);
        }
    }
    seen
}

/// # Safety
/// The reader is alive, and Media Foundation runs.
unsafe fn each_sample(reader: &IMFSourceReader, stream: u32, mut act: impl FnMut(Duration, &[u8])) {
    loop {
        let (mut flags, mut at, mut sample) = (0, 0, None);
        // SAFETY: as above. The bytes are only looked at between `Lock` and `Unlock`.
        unsafe {
            reader
                .ReadSample(
                    stream,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut at),
                    Some(&mut sample),
                )
                .unwrap();
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer().unwrap();
                let (mut start, mut used) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut start, None, Some(&mut used)).unwrap();
                let at = Duration::from_nanos(at as u64 * 100);
                act(at, std::slice::from_raw_parts(start, used as usize));
                buffer.Unlock().unwrap();
            }
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return;
        }
    }
}

/// `w` and `h` are what the decoder uses, which may be more than the video shows.
fn still(at: Duration, nv12: &[u8], size: PxSize, w: usize, h: usize) -> Still {
    // The smallest videos have no room for all of the test picture.
    let byte = |at: usize| f64::from(nv12.get(at).copied().unwrap_or(0));
    let bright = |x: i32, y: i32| byte(y as usize * w + x as usize);
    let shown = |x: i32, y: i32| {
        let colours = (h + y as usize / 2) * w + (x as usize & !1);
        let y = (bright(x, y) - 16.0) / 219.0;
        let u = (byte(colours) - 128.0) / 224.0;
        let v = (byte(colours + 1) - 128.0) / 224.0;
        let (r, b) = (y + 1.5748 * v, y + 1.8556 * u);
        let g = (y - 0.2126 * r - 0.0722 * b) / 0.7152;
        let [r, g, b] = [r, g, b].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u32);
        r << 16 | g << 8 | b
    };
    let bar = size.w / BARS.len() as i32;
    let bit = |i: i32| {
        let x = COUNTER.x + i * BLOCK + BLOCK / 2;
        i32::from(bright(x, COUNTER.y + BLOCK / 2) > 128.0) << i
    };
    Still {
        at,
        count: (0..BITS).map(bit).sum(),
        is_lit: bright(LIGHT.x + LIGHT.w / 2, LIGHT.y + LIGHT.h / 2) > 128.0,
        bars: std::array::from_fn(|i| shown(i as i32 * bar + bar / 2, 24)),
    }
}

impl Seen {
    /// How much later than the picture the sound comes, for every second in which both begin.
    pub fn sound_is_late(&self) -> Vec<f64> {
        let sound = self.sound.as_deref().unwrap_or_default();
        let mut late = Vec::new();
        for pair in self.stills.windows(2) {
            if let [before, now] = pair
                && now.is_lit
                && !before.is_lit
            {
                let near = |ms: i64| ((now.at.as_millis() as i64 + ms).max(0) * 48) as usize;
                let from = near(-300).min(sound.len());
                let to = near(300).min(sound.len());
                let is_loud = |v: &i16| v.unsigned_abs() > 3000;
                if let Some(at) = sound[from..to].iter().position(is_loud) {
                    late.push((from + at) as f64 / 48_000.0 - now.at.as_secs_f64());
                }
            }
        }
        late
    }
}

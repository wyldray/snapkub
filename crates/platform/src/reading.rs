//! Reads the text in a picture, or finds what is private in it.
//!
//! The reading runs in a process of its own, which is this same program started with `FLAG` or
//! `PRIVATE_FLAG`. The second kind sends back only places, never text. The
//! models and all the memory they work in are gone the moment it ends, and whatever a picture may
//! do to the reader, it cannot do to the app. Windows holds that process to the limits below.

use std::{
    ffi::OsStr,
    io::{self, Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::PathBuf,
    process::{Child, Command, ExitCode, Stdio},
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::Duration,
};

use application::ports::{
    PictureCodec, PortError, PrivateSpots, TextLine, TextReader, TextReading,
};
use domain::{
    geometry::{PxRect, PxSize},
    picture::Picture,
};
use windows::Win32::{
    Foundation::HANDLE,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
            JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_LIMIT_PROCESS_TIME,
            JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Threading::BELOW_NORMAL_PRIORITY_CLASS,
    },
};

use crate::{
    codec::PngCodec,
    error::{Step, told},
    host::Waker,
    pipe::{receive_png, send_png},
};

/// Starts the program as the reader. The picture comes in through the standard input, and the text
/// goes out through the standard output.
pub const FLAG: &str = "--read-text";
/// Starts the program as the finder of private places. The picture comes in the same way, and only
/// the places go out.
pub const PRIVATE_FLAG: &str = "--find-private";

/// The largest picture needs 400 MB for itself and the reader some 60 MB more.
const MOST_MEMORY: usize = 1024 * 1024 * 1024;
/// Time on the processor. A large screen full of text takes ten seconds. Whoever does not want to
/// wait closes the panel, which ends the reading at once.
const MOST_WORK: Duration = Duration::from_secs(120);
/// No answer is longer: every character takes four bytes at most, and a line twenty more.
const LONGEST_ANSWER: usize = 1024 * 1024;
/// Two numbers, and four for each place.
const LONGEST_SPOTS: usize = 8 + PrivateSpots::MOST * 16;
/// The network library takes settings from the environment under such names. Nobody who starts the
/// app should be able to change how it reads.
const LIBRARY_SETTINGS: &str = "TRACT_";

/// Reads one picture at a time, without holding anything up.
pub struct Reader {
    waker: Waker,
    /// This program, unless a test wants another one.
    program: Option<PathBuf>,
    running: Option<Running>,
}

struct Running {
    answer: Answer,
    /// The process ends with it.
    _job: Job,
}

/// What the process was asked for.
enum Answer {
    Text(Receiver<Option<TextReading>>),
    Spots(Receiver<Option<PrivateSpots>>),
}

impl Reader {
    /// `waker` is told when there is an answer.
    pub fn new(waker: Waker) -> Self {
        Self {
            waker,
            program: None,
            running: None,
        }
    }

    pub fn with_program(self, program: PathBuf) -> Self {
        Self {
            program: Some(program),
            ..self
        }
    }

    pub fn is_reading(&self) -> bool {
        self.running.is_some()
    }

    /// Whatever is being read at the moment is given up.
    pub fn read(&mut self, png: Arc<[u8]>) -> Result<(), PortError> {
        self.stop();
        let command = self.command(FLAG)?;
        let (answer, job) = start(command, png, self.waker, LONGEST_ANSWER, unpacked)?;
        self.running = Some(Running {
            answer: Answer::Text(answer),
            _job: job,
        });
        Ok(())
    }

    /// Looks for what is private instead. Whatever is being read at the moment is given up.
    pub fn find_private(&mut self, png: Arc<[u8]>) -> Result<(), PortError> {
        self.stop();
        // The answer is held against the size of the picture that was asked about.
        let size = size_of_png(&png).ok_or(PortError::BadPicture)?;
        let command = self.command(PRIVATE_FLAG)?;
        let unpack = move |answer: &[u8]| unpacked_spots(answer, size);
        let (answer, job) = start(command, png, self.waker, LONGEST_SPOTS, unpack)?;
        self.running = Some(Running {
            answer: Answer::Spots(answer),
            _job: job,
        });
        Ok(())
    }

    fn command(&self, flag: &str) -> Result<Command, PortError> {
        let program = match &self.program {
            Some(program) => program.clone(),
            None => told("find the program", std::env::current_exe())?,
        };
        let mut command = Command::new(program);
        command.arg(flag);
        Ok(command)
    }

    /// Nobody wants to know any more.
    pub fn stop(&mut self) {
        self.running = None;
    }

    /// What the picture says, once, after `read`. `None` inside means that it could not be read.
    pub fn answer(&mut self) -> Option<Option<TextReading>> {
        let Answer::Text(answer) = &self.running.as_ref()?.answer else {
            return None;
        };
        let answer = arrived(answer)?;
        self.running = None;
        Some(answer)
    }

    /// The private places, once, after `find_private`. `None` inside means that the picture could
    /// not be read, which is not the same as holding nothing private.
    pub fn spots(&mut self) -> Option<Option<PrivateSpots>> {
        let Answer::Spots(answer) = &self.running.as_ref()?.answer else {
            return None;
        };
        let answer = arrived(answer)?;
        self.running = None;
        Some(answer)
    }
}

fn arrived<T>(answer: &Receiver<Option<T>>) -> Option<Option<T>> {
    match answer.try_recv() {
        Ok(answer) => Some(answer),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(None),
    }
}

/// How large a PNG says it is, from its first 24 bytes.
fn size_of_png(png: &[u8]) -> Option<PxSize> {
    let rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?.get(4..)?;
    let (width, rest) = rest.strip_prefix(b"IHDR")?.split_first_chunk()?;
    let (height, _) = rest.split_first_chunk()?;
    let side = |bytes: &[u8; 4]| {
        i32::try_from(u32::from_be_bytes(*bytes))
            .ok()
            .filter(|side| *side > 0)
    };
    Some(PxSize::new(side(width)?, side(height)?))
}

/// Starts the process, and a thread that hands it the picture and waits for its answer of at most
/// `longest` bytes.
fn start<T: Send + 'static>(
    mut command: Command,
    png: Arc<[u8]>,
    waker: Waker,
    longest: usize,
    unpack: impl FnOnce(&[u8]) -> Option<T> + Send + 'static,
) -> Result<(Receiver<Option<T>>, Job), PortError> {
    for (name, _) in std::env::vars_os() {
        if is_library_setting(&name) {
            command.env_remove(name);
        }
    }
    let job = Job::new()?;
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // People go on working while it reads.
        .creation_flags(BELOW_NORMAL_PRIORITY_CLASS.0)
        .spawn();
    let mut child = told("start the reader", child)?;
    // It waits for its picture, so it has done nothing yet when the limits begin to hold.
    if let Err(e) = job.take_in(&child) {
        let _ = child.kill();
        return Err(e);
    }
    let (send, answer) = channel();
    let worker = thread::Builder::new()
        .name("read".to_owned())
        .spawn(move || {
            let answer = wait_for(child, png, longest);
            let _ = send.send(answer.and_then(|answer| unpack(&answer)));
            waker.wake();
        });
    told("wait for the reader", worker)?;
    Ok((answer, job))
}

fn is_library_setting(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.get(..LIBRARY_SETTINGS.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(LIBRARY_SETTINGS))
}

fn wait_for(mut child: Child, png: Arc<[u8]>, longest: usize) -> Option<Vec<u8>> {
    // The pipe closes after this whether the writing worked or not. A reader that did not get all
    // of the picture ends without an answer.
    if let Some(pipe) = child.stdin.take() {
        let _ = send_png(pipe, &png);
    }
    drop(png);
    let mut answer = Vec::new();
    let most = longest as u64 + 1;
    let arrived = child
        .stdout
        .take()
        .map(|pipe| pipe.take(most).read_to_end(&mut answer));
    let too_long = answer.len() > longest;
    if too_long {
        let _ = child.kill();
    }
    let ended = child.wait().is_ok_and(|status| status.success());
    (ended && !too_long && matches!(arrived, Some(Ok(_)))).then_some(answer)
}

/// The whole life of the process that `FLAG` starts.
pub fn run(reader: &impl TextReader) -> ExitCode {
    match read_one(reader) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// The whole life of the process that `PRIVATE_FLAG` starts.
pub fn run_find_private(reader: &impl TextReader) -> ExitCode {
    match find_one(reader) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn read_one(reader: &impl TextReader) -> Result<(), PortError> {
    let reading = reader.read(&picture_in()?)?;
    hand_over(&packed(&reading))
}

fn find_one(reader: &impl TextReader) -> Result<(), PortError> {
    let spots = reader.find_private(&picture_in()?)?;
    hand_over(&packed_spots(&spots))
}

fn picture_in() -> Result<Picture, PortError> {
    let png = told("receive the picture", receive_png(io::stdin().lock()))?;
    // The bytes go before the reading starts, which needs the room.
    PngCodec.decode(&png)
}

fn hand_over(answer: &[u8]) -> Result<(), PortError> {
    let mut out = io::stdout().lock();
    let sent = out.write_all(answer).and_then(|()| out.flush());
    told("hand over the answer", sent)
}

/// A process in it ends with it, and never takes more than the limits allow.
struct Job(OwnedHandle);

impl Job {
    fn new() -> Result<Self, PortError> {
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                // In steps of 100 nanoseconds.
                PerProcessUserTimeLimit: MOST_WORK.as_millis() as i64 * 10_000,
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                    | JOB_OBJECT_LIMIT_PROCESS_TIME
                    | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                    // It has no reason to start anything.
                    | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                    // After a crash nobody asks people about it.
                    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
                ActiveProcessLimit: 1,
                ..Default::default()
            },
            ProcessMemoryLimit: MOST_MEMORY,
            ..Default::default()
        };
        // SAFETY: the new handle has no other owner, and the limits outlive the call that reads
        // them and have the size that is given.
        unsafe {
            let job = CreateJobObjectW(None, None).step("make a job")?;
            let job = OwnedHandle::from_raw_handle(job.0);
            SetInformationJobObject(
                HANDLE(job.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
            .step("set the limits of a job")?;
            Ok(Self(job))
        }
    }

    fn take_in(&self, child: &Child) -> Result<(), PortError> {
        // SAFETY: both handles are open for as long as they are borrowed.
        unsafe {
            AssignProcessToJobObject(
                HANDLE(self.0.as_raw_handle()),
                HANDLE(child.as_raw_handle()),
            )
        }
        .step("put the reader into its job")
    }
}

// What goes through the pipe, all numbers in four bytes, lowest first: whether something is missing,
// how many lines there are, and for each its place, the length of its text, and the text.

fn packed(reading: &TextReading) -> Vec<u8> {
    let mut out = Vec::new();
    let head = [i32::from(reading.is_partial), reading.lines.len() as i32];
    out.extend(head.iter().flat_map(|n| n.to_le_bytes()));
    for TextLine { place, text } in &reading.lines {
        let head = [place.x, place.y, place.w, place.h, text.len() as i32];
        out.extend(head.iter().flat_map(|n| n.to_le_bytes()));
        out.extend(text.as_bytes());
    }
    out
}

/// Nothing at all if this is not exactly one answer within the limits.
fn unpacked(answer: &[u8]) -> Option<TextReading> {
    let mut rest = Rest(answer);
    let is_partial = rest.number()? != 0;
    let count = rest.length()?;
    if count > TextReading::MOST_LINES {
        return None;
    }
    let mut left = TextReading::MOST_CHARACTERS;
    let mut lines = Vec::new();
    for _ in 0..count {
        let [x, y, w, h] = [
            rest.number()?,
            rest.number()?,
            rest.number()?,
            rest.number()?,
        ];
        if w < 0 || h < 0 || x.checked_add(w).is_none() || y.checked_add(h).is_none() {
            return None;
        }
        let length = rest.length()?;
        let text = str::from_utf8(rest.bytes(length)?).ok()?;
        left = left.checked_sub(text.chars().count())?;
        lines.push(TextLine {
            place: PxRect::new(x, y, w, h),
            text: text.to_owned(),
        });
    }
    rest.0
        .is_empty()
        .then_some(TextReading { lines, is_partial })
}

// The places go the same way: whether something may be missing, how many there are, and for each
// its x, y, width and height.

fn packed_spots(spots: &PrivateSpots) -> Vec<u8> {
    let head = [i32::from(spots.is_partial), spots.places.len() as i32];
    let places = spots.places.iter().flat_map(|p| [p.x, p.y, p.w, p.h]);
    head.into_iter()
        .chain(places)
        .flat_map(i32::to_le_bytes)
        .collect()
}

/// Nothing at all if this is not exactly one answer about a picture of this size.
fn unpacked_spots(answer: &[u8], size: PxSize) -> Option<PrivateSpots> {
    let mut rest = Rest(answer);
    let is_partial = rest.number()? != 0;
    let count = rest.length()?;
    if count > PrivateSpots::MOST {
        return None;
    }
    let mut places = Vec::new();
    for _ in 0..count {
        let [x, y, w, h] = [
            rest.number()?,
            rest.number()?,
            rest.number()?,
            rest.number()?,
        ];
        let inside = x >= 0
            && y >= 0
            && w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|right| right <= size.w)
            && y.checked_add(h).is_some_and(|bottom| bottom <= size.h);
        if !inside {
            return None;
        }
        places.push(PxRect::new(x, y, w, h));
    }
    rest.0
        .is_empty()
        .then_some(PrivateSpots { places, is_partial })
}

/// What has not been looked at yet.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(bytes)
    }

    fn number(&mut self) -> Option<i32> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(i32::from_le_bytes(*bytes))
    }

    fn length(&mut self) -> Option<usize> {
        usize::try_from(self.number()?).ok()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::host::Host;

    fn line(place: PxRect, text: &str) -> TextLine {
        TextLine {
            place,
            text: text.to_owned(),
        }
    }

    fn reading() -> TextReading {
        TextReading {
            lines: vec![
                line(PxRect::new(1, 2, 300, 40), "ยอดขาย 12,500 บาท"),
                line(PxRect::new(0, 0, 0, 0), ""),
                line(PxRect::new(-5, 60, 7, 8), "👨\u{200D}👩\u{200D}👧 ok"),
            ],
            is_partial: true,
        }
    }

    #[test]
    fn an_answer_arrives_as_it_was_given() {
        for reading in [reading(), TextReading::default()] {
            assert!(unpacked(&packed(&reading)) == Some(reading));
        }
    }

    #[test]
    fn an_answer_that_stops_halfway_or_goes_on_is_refused() {
        let whole = packed(&reading());
        for end in 0..whole.len() {
            assert!(unpacked(&whole[..end]).is_none(), "cut off after {end}");
        }
        let longer = [whole.as_slice(), &[0]].concat();
        assert!(unpacked(&longer).is_none());
    }

    #[test]
    fn counts_and_lengths_that_cannot_be_true_are_refused() {
        let numbers = |n: &[i32]| -> Vec<u8> { n.iter().flat_map(|n| n.to_le_bytes()).collect() };
        for count in [
            -1,
            1,
            TextReading::MOST_LINES as i32 + 1,
            i32::MAX,
            i32::MIN,
        ] {
            assert!(unpacked(&numbers(&[0, count])).is_none(), "{count} lines");
        }
        for length in [-1, 5, i32::MAX, i32::MIN] {
            let answer = [numbers(&[0, 1, 0, 0, 1, 1, length]), b"four".to_vec()].concat();
            assert!(unpacked(&answer).is_none(), "{length} bytes");
        }
        let not_text = [numbers(&[0, 1, 0, 0, 1, 1, 2]), vec![0xC3, 0x28]].concat();
        assert!(unpacked(&not_text).is_none());
    }

    #[test]
    fn the_longest_answer_fits_and_a_longer_one_is_refused() {
        // The most bytes for a character, spread over as many lines as there can be.
        let each = TextReading::MOST_CHARACTERS / TextReading::MOST_LINES;
        let text = "😀".repeat(each);
        let mut most = TextReading {
            lines: vec![line(PxRect::default(), &text); TextReading::MOST_LINES],
            is_partial: false,
        };
        let packed_most = packed(&most);
        assert!(packed_most.len() <= LONGEST_ANSWER);
        assert!(unpacked(&packed_most).is_some());
        most.lines[0].text = "a".repeat(each + TextReading::MOST_CHARACTERS % each + 2000);
        assert!(unpacked(&packed(&most)).is_none());
        most.lines = vec![line(PxRect::default(), ""); TextReading::MOST_LINES + 1];
        assert!(unpacked(&packed(&most)).is_none());
    }

    fn spots() -> PrivateSpots {
        PrivateSpots {
            places: vec![PxRect::new(0, 0, 100, 50), PxRect::new(99, 49, 1, 1)],
            is_partial: true,
        }
    }

    const SIZE: PxSize = PxSize::new(100, 50);

    #[test]
    fn places_arrive_as_they_were_found() {
        for spots in [spots(), PrivateSpots::default()] {
            assert!(unpacked_spots(&packed_spots(&spots), SIZE) == Some(spots));
        }
        let most = PrivateSpots {
            places: vec![PxRect::new(1, 1, 1, 1); PrivateSpots::MOST],
            is_partial: false,
        };
        assert_eq!(packed_spots(&most).len(), LONGEST_SPOTS);
        assert!(unpacked_spots(&packed_spots(&most), SIZE) == Some(most));
    }

    #[test]
    fn places_that_cannot_be_true_are_refused() {
        let whole = packed_spots(&spots());
        for end in 0..whole.len() {
            assert!(
                unpacked_spots(&whole[..end], SIZE).is_none(),
                "cut off after {end}"
            );
        }
        let longer = [whole.as_slice(), &[0]].concat();
        assert!(unpacked_spots(&longer, SIZE).is_none());
        let numbers = |n: &[i32]| -> Vec<u8> { n.iter().flat_map(|n| n.to_le_bytes()).collect() };
        for count in [-1, PrivateSpots::MOST as i32 + 1, i32::MAX, i32::MIN] {
            assert!(
                unpacked_spots(&numbers(&[0, count]), SIZE).is_none(),
                "{count}"
            );
        }
        for place in [
            [-1, 0, 5, 5],
            [0, -1, 5, 5],
            [0, 0, 0, 5],
            [0, 0, 5, 0],
            [0, 0, -5, 5],
            [0, 0, 101, 5],
            [0, 0, 5, 51],
            [96, 0, 5, 5],
            [i32::MAX, 0, 1, 1],
            [1, 0, i32::MAX, 1],
            [0, 1, 1, i32::MAX],
        ] {
            let answer = numbers(&[&[0, 1], place.as_slice()].concat());
            assert!(unpacked_spots(&answer, SIZE).is_none(), "{place:?}");
        }
        let too_many = PrivateSpots {
            places: vec![PxRect::new(1, 1, 1, 1); PrivateSpots::MOST + 1],
            is_partial: false,
        };
        assert!(unpacked_spots(&packed_spots(&too_many), SIZE).is_none());
    }

    #[test]
    fn the_size_of_a_png_is_read_from_its_start() {
        let picture = Picture::new(PxSize::new(3, 2), vec![0xFFFF_FFFF; 6]).unwrap();
        let png = PngCodec.encode(&picture).unwrap();
        assert_eq!(size_of_png(&png), Some(PxSize::new(3, 2)));
        for end in 0..24 {
            assert_eq!(size_of_png(&png[..end]), None, "{end}");
        }
        assert_eq!(size_of_png(b"not a picture at all, but long"), None);
        let mut huge = png.to_vec();
        huge[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(size_of_png(&huge), None);
    }

    #[test]
    fn a_finder_that_fails_or_talks_nonsense_gives_no_places() {
        let host = Host::new().unwrap();
        for does in ["exit 1", "exit 0", "echo hello", "echo hello& exit 3"] {
            let mut command = Command::new("cmd.exe");
            command.args(["/d", "/c", does]);
            let unpack = |answer: &[u8]| unpacked_spots(answer, SIZE);
            let (answer, job) = start(
                command,
                Arc::from(*b"png"),
                host.waker(),
                LONGEST_SPOTS,
                unpack,
            )
            .unwrap();
            let mut reader = Reader::new(host.waker());
            reader.running = Some(Running {
                answer: Answer::Spots(answer),
                _job: job,
            });
            let since = Instant::now();
            let found = loop {
                // Nobody who asked for places is given text.
                assert!(reader.answer().is_none());
                if let Some(found) = reader.spots() {
                    break found;
                }
                assert!(since.elapsed() < Duration::from_secs(60), "no answer");
                thread::sleep(Duration::from_millis(5));
            };
            assert!(found.is_none(), "{does}");
            assert!(!reader.is_reading());
        }
    }

    #[test]
    fn only_settings_of_the_library_are_kept_from_the_reader() {
        for name in ["TRACT_X", "tract_linalg"] {
            assert!(is_library_setting(OsStr::new(name)), "{name}");
        }
        for name in ["PATH", "TRACT", "ก", "TRAกT_"] {
            assert!(!is_library_setting(OsStr::new(name)), "{name}");
        }
    }

    /// A program of Windows in place of the reader.
    fn reader_that(does: &str) -> Reader {
        let host = Host::new().unwrap();
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/c", does]);
        let mut reader = Reader::new(host.waker());
        let (answer, job) = start(
            command,
            Arc::from(*b"png"),
            host.waker(),
            LONGEST_ANSWER,
            unpacked,
        )
        .unwrap();
        reader.running = Some(Running {
            answer: Answer::Text(answer),
            _job: job,
        });
        reader
    }

    fn answer_of(reader: &mut Reader) -> Option<TextReading> {
        let since = Instant::now();
        loop {
            if let Some(answer) = reader.answer() {
                return answer;
            }
            // The program runs behind everything else, which may take long on a busy computer.
            assert!(since.elapsed() < Duration::from_secs(60), "no answer");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_reader_that_fails_or_talks_nonsense_gives_no_text() {
        for does in ["exit 1", "exit 0", "echo hello", "echo hello& exit 3"] {
            let mut reader = reader_that(does);
            assert!(answer_of(&mut reader).is_none(), "{does}");
            assert!(!reader.is_reading());
            // An answer comes only once.
            assert!(reader.answer().is_none());
        }
    }

    #[test]
    fn a_reader_that_never_stops_talking_is_not_listened_to_for_ever() {
        let mut reader =
            reader_that("for /l %i in (0,0,1) do @echo on and on and on and on and on");
        assert!(answer_of(&mut reader).is_none());
    }

    #[test]
    fn giving_up_ends_the_process_at_once() {
        let job = Job::new().unwrap();
        // It waits for a word that never comes.
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/c", "set /p word="])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        job.take_in(&child).unwrap();
        thread::sleep(Duration::from_millis(50));
        assert!(child.try_wait().unwrap().is_none());
        let since = Instant::now();
        drop(job);
        child.wait().unwrap();
        assert!(since.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn the_reader_cannot_start_anything() {
        let job = Job::new().unwrap();
        // It starts the second one only after a word, so that the job holds by then.
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/c", "set /p word=& cmd.exe /d /c exit 0"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        job.take_in(&child).unwrap();
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(b"go\r\n").unwrap();
        drop(pipe);
        assert!(!child.wait().unwrap().success());
    }
}

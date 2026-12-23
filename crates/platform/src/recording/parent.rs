//! The side of the app: starts the process that records and hears from it.

use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    thread,
    time::{Duration, Instant},
};

use application::ports::PortError;
use windows::Win32::Foundation::E_INVALIDARG;

use super::{
    Ask, FLAG, News, Trouble,
    child::PATIENCE,
    message::{End, GIVE_UP, STOP, follow},
};
use crate::{
    error::told,
    host::Waker,
    job::{Job, Limits},
    programs,
};

/// When the app is gone, the file still has to be finished.
const LIMITS: Limits = Limits {
    memory: Some(1024 * 1024 * 1024),
    work: None,
    ends_with_us: false,
};
/// Until the first picture. Some sound devices take seconds to wake up.
const START: Duration = Duration::from_secs(30);
/// Whoever gives up does not wait for a process that does not answer.
const GIVING_UP: Duration = Duration::from_secs(5);

/// Starts recordings.
pub struct Recorder {
    waker: Waker,
    /// This program, unless a test wants another one.
    program: Option<PathBuf>,
}

/// One recording. When this is dropped the file is still finished, but nobody hears of it.
pub struct Recording {
    news: Receiver<News>,
    /// Orders go in here. It stays open until the end, because its end is an order as well.
    pipe: Option<ChildStdin>,
    watch: Sender<Watch>,
    is_wanted: bool,
}

/// What the thread that keeps the time has to know.
enum Watch {
    HasStarted,
    /// It has to be over after this long.
    EndsWithin(Duration),
    IsOver,
}

impl Recorder {
    /// `waker` is told when there is news.
    pub fn new(waker: Waker) -> Self {
        Self {
            waker,
            program: None,
        }
    }

    pub fn with_program(self, program: PathBuf) -> Self {
        Self {
            program: Some(program),
            ..self
        }
    }

    /// Returns at once. The first news tells whether it works.
    pub fn start(&self, ask: Ask) -> Result<Recording, PortError> {
        if ask.film().is_none() {
            return Err(PortError::System {
                what: "record such an area",
                code: E_INVALIDARG.0,
            });
        }
        let program = match &self.program {
            Some(program) => program.clone(),
            None => told("find the program", std::env::current_exe())?,
        };
        let mut command = Command::new(program);
        command.arg(FLAG);
        start(command, &ask, self.waker)
    }
}

impl Recording {
    /// What has happened since the last time.
    pub fn news(&mut self) -> Option<News> {
        let news = match self.news.try_recv() {
            Ok(news) => news,
            Err(TryRecvError::Empty) => return None,
            // After the last news there is no pipe. Otherwise a thread ended without any.
            Err(TryRecvError::Disconnected) => {
                self.pipe.as_ref()?;
                News::Ended(Err(Trouble::Other))
            }
        };
        if news == News::Started {
            return Some(news);
        }
        self.pipe = None;
        if self.is_wanted {
            return Some(news);
        }
        // It was finished just before the other side heard that nobody wants it.
        if let News::Ended(Ok(recorded)) = news {
            let _ = fs::remove_file(recorded.file);
        }
        Some(News::GivenUp)
    }

    /// Ends the recording and finishes the file. The last news tells where it is.
    pub fn stop(&mut self) {
        self.order(STOP);
        self.ends_by_itself();
    }

    /// Ends the recording and leaves no file behind. This works after `stop` as well, until the last news.
    pub fn give_up(&mut self) {
        self.is_wanted = false;
        self.order(GIVE_UP);
        let _ = self.watch.send(Watch::EndsWithin(GIVING_UP));
    }

    fn order(&mut self, order: u8) {
        if let Some(pipe) = &mut self.pipe {
            // Fails only when the other side has ended, and then there is news soon. A few bytes
            // always fit, so this never waits.
            let _ = pipe.write_all(&[order]);
        }
    }

    /// The other side knows how long it may take. This is for one that does nothing at all any more.
    fn ends_by_itself(&self) {
        let _ = self.watch.send(Watch::EndsWithin(PATIENCE + GIVING_UP));
    }
}

impl Drop for Recording {
    /// The pipe closes with it.
    fn drop(&mut self) {
        self.ends_by_itself();
    }
}

pub(super) fn start(mut command: Command, ask: &Ask, waker: Waker) -> Result<Recording, PortError> {
    let job = Job::new(LIMITS)?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = told("start the recorder", programs::spawn(&mut command))?;
    // It waits to be told what to do, so it has done nothing yet when the limits begin to hold.
    if let Err(e) = job.take_in(&child) {
        let _ = child.kill();
        return Err(e);
    }
    let mut pipe = child.stdin.take();
    if let Some(pipe) = &mut pipe {
        // One that has ended by now is heard of like any other that ends too soon.
        let _ = pipe.write_all(&ask.packed());
    }
    let (tell, news) = channel();
    let (watch, watched) = channel();
    let keep_time = watch.clone();
    let listener = thread::Builder::new()
        .name("recording".to_owned())
        .spawn(move || {
            let last = listen(child, || {
                let _ = keep_time.send(Watch::HasStarted);
                let _ = tell.send(News::Started);
                waker.wake();
            });
            let _ = keep_time.send(Watch::IsOver);
            let _ = tell.send(last);
            waker.wake();
        });
    told("listen to the recorder", listener)?;
    let keeper = thread::Builder::new()
        .name("recording time".to_owned())
        .spawn(move || {
            if !ends_in_time(&watched, START) {
                // Windows deletes the unfinished file together with the process.
                job.end();
            }
        });
    told("watch the recorder", keeper)?;
    Ok(Recording {
        news,
        pipe,
        watch,
        is_wanted: true,
    })
}

/// Hears everything the other side has to say, and what came of it at the end.
fn listen(mut child: Child, has_started: impl FnOnce()) -> News {
    let end = child
        .stdout
        .take()
        .and_then(|pipe| follow(pipe, has_started));
    // One that talks nonsense must not go on. If it has ended already this does nothing.
    if end.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    match end {
        Some(End::Done(recorded)) => News::Ended(Ok(recorded)),
        Some(End::Failed(trouble)) => News::Ended(Err(trouble)),
        Some(End::GivenUp) => News::GivenUp,
        None => News::Ended(Err(Trouble::Other)),
    }
}

/// Waits until the recording is over, but not for longer than it may take. Answers whether it was in time.
fn ends_in_time(watched: &Receiver<Watch>, start: Duration) -> bool {
    let mut starts_by = Some(Instant::now() + start);
    let mut ends_by: Option<Instant> = None;
    loop {
        let next = match starts_by.into_iter().chain(ends_by).min() {
            Some(by) => watched.recv_timeout(by.saturating_duration_since(Instant::now())),
            None => watched.recv().map_err(RecvTimeoutError::from),
        };
        match next {
            Ok(Watch::HasStarted) => starts_by = None,
            // The more urgent word counts.
            Ok(Watch::EndsWithin(time)) => {
                let by = Instant::now() + time;
                ends_by = Some(ends_by.map_or(by, |ends_by| ends_by.min(by)));
            }
            Ok(Watch::IsOver) | Err(RecvTimeoutError::Disconnected) => return true,
            Err(RecvTimeoutError::Timeout) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use domain::geometry::PxRect;

    use super::*;
    use crate::host::Host;

    const ASK: Ask = Ask {
        area: PxRect::new(0, 0, 100, 100),
        computer_sound: false,
        microphone: false,
    };

    /// A program of Windows in place of the recorder.
    fn recorder_that(does: &str) -> Recording {
        let host = Host::new().unwrap();
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/c", does]);
        start(command, &ASK, host.waker()).unwrap()
    }

    fn next(recording: &mut Recording) -> News {
        let since = Instant::now();
        loop {
            if let Some(news) = recording.news() {
                return news;
            }
            assert!(since.elapsed() < Duration::from_secs(60), "no news");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_recorder_that_ends_or_talks_nonsense_is_trouble() {
        for does in ["exit 0", "exit 1", "echo hello", "echo hello& exit 3"] {
            let mut recording = recorder_that(does);
            assert_eq!(next(&mut recording), News::Ended(Err(Trouble::Other)));
            // The last news comes only once.
            assert_eq!(recording.news(), None);
        }
    }

    #[test]
    fn a_recorder_that_never_stops_talking_is_ended() {
        let mut recording = recorder_that("for /l %i in (0,0,1) do @echo on and on and on");
        assert_eq!(next(&mut recording), News::Ended(Err(Trouble::Other)));
    }

    #[test]
    fn one_that_does_not_listen_ends_soon_after_giving_up() {
        // It waits for the end of a line that never comes.
        let host = Host::new().unwrap();
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/q", "/k", "rem"]);
        let mut recording = start(command, &ASK, host.waker()).unwrap();
        let since = Instant::now();
        recording.give_up();
        assert_eq!(next(&mut recording), News::GivenUp);
        let took = since.elapsed();
        assert!(took >= GIVING_UP && took < GIVING_UP + Duration::from_secs(5));
    }

    #[test]
    fn time_is_kept_until_it_is_over() {
        const SOON: Duration = Duration::from_millis(50);
        const LONG: Duration = Duration::from_secs(60);
        let ends = |start, words: Vec<Watch>, stays: bool| {
            let (say, hear) = channel();
            words.into_iter().for_each(|word| say.send(word).unwrap());
            let _say = stays.then_some(say);
            ends_in_time(&hear, start)
        };
        assert!(!ends(SOON, vec![], true), "it never started");
        assert!(ends(SOON, vec![Watch::HasStarted, Watch::IsOver], true));
        assert!(!ends(
            LONG,
            vec![Watch::HasStarted, Watch::EndsWithin(SOON)],
            true
        ));
        // Starting does not take back the wish to stop, and stopping none to give up.
        assert!(!ends(
            LONG,
            vec![Watch::EndsWithin(SOON), Watch::HasStarted],
            true
        ));
        let words = vec![Watch::EndsWithin(SOON), Watch::EndsWithin(LONG)];
        assert!(!ends(LONG, words, true));
        assert!(ends(LONG, vec![Watch::HasStarted], false));
    }

    #[test]
    fn a_wish_that_cannot_be_is_refused_before_anything_starts() {
        let host = Host::new().unwrap();
        let area = PxRect::new(0, 0, 47, 47);
        let recorder = Recorder::new(host.waker()).with_program("no such program".into());
        assert!(recorder.start(Ask { area, ..ASK }).is_err());
        assert!(recorder.start(ASK).is_err());
    }
}

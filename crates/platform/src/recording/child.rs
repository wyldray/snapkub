//! The side that records: the whole life of the process that `FLAG` starts.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    rc::Rc,
    sync::{
        Arc, Condvar, Mutex, OnceLock, PoisonError,
        atomic::{AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use application::ports::PortError;
use domain::geometry::{PxRect, PxSize};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Power::{
                ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            },
            RemoteDesktop::NOTIFY_FOR_THIS_SESSION,
            SystemInformation::GetLocalTime,
            Threading::{GetCurrentProcess, TerminateProcess},
        },
        UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND, PostMessageW, PostQuitMessage,
            SetTimer, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_ENDSESSION, WM_POWERBROADCAST, WM_TIMER,
            WM_WTSSESSION_CHANGE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
        },
    },
    core::{BOOL, s, w},
};

use super::{
    Ask, Recorded, Trouble, Why,
    foundation::Foundation,
    message::{End, GIVE_UP, STOP, started},
    reel::{Reel, room_in, videos},
    screen::{Pictures, Screen, TruePixels},
    sound::{Device, Sound},
    studio::{Clock, Failed, Film, Order, ROOM_TO_BEGIN, Studio, record},
    writer::{SECOND, Wish, Writer},
};
use crate::{
    com::Com,
    save::name_by_time,
    window::{Handler, Window},
};

/// How long it may take from the last picture to the finished file. Whatever takes longer than this will
/// never end.
pub(super) const PATIENCE: Duration = Duration::from_secs(60);
/// Windows ends every program itself when it has waited for about this long.
const SESSION_WAITS: Duration = Duration::from_secs(20);
/// And puts the computer to sleep after this long.
const SLEEP_WAITS: Duration = Duration::from_millis(1800);

/// The recording is over, and the process can end.
const OVER: u32 = WM_APP + 1;

type Opened<T> = Result<Box<T>, PortError>;
/// How much room there is in a folder, where Windows can say it.
type Room = Box<dyn Fn(&Path) -> Option<u64> + Send>;
/// `None` when the area does not lie on one screen.
type Looks = Result<Option<Box<dyn Pictures>>, PortError>;

/// Where everything comes from and goes to. Tests bring their own.
pub(super) struct Set {
    pub(super) folder: Box<dyn Fn() -> Result<PathBuf, PortError> + Send>,
    pub(super) room: Room,
    pub(super) pictures: Box<dyn Fn(PxRect, PxSize) -> Looks + Send>,
    pub(super) computer: Box<dyn Fn() -> Opened<dyn Sound> + Send>,
    pub(super) microphone: Box<dyn Fn() -> Opened<dyn Sound> + Send>,
}

impl Set {
    fn real() -> Self {
        Self {
            folder: Box::new(videos),
            room: Box::new(room_in),
            pictures: Box::new(|area, film| {
                Ok(Screen::new(area, film)?.map(|screen| Box::new(screen) as Box<dyn Pictures>))
            }),
            computer: Box::new(|| Ok(Box::new(Device::computer()?))),
            microphone: Box::new(|| Ok(Box::new(Device::microphone()?))),
        }
    }
}

/// The whole life of the process that `FLAG` starts.
pub fn run() -> ExitCode {
    run_on(Set::real())
}

pub(super) fn run_on(set: Set) -> ExitCode {
    let Ok(ask) = Ask::receive(io::stdin().lock()) else {
        return ExitCode::FAILURE;
    };
    let orders = Arc::new(Orders::default());
    let heard = orders.clone();
    // It waits for the app until the process ends, so nobody waits for it.
    let listener = thread::Builder::new()
        .name("orders".to_owned())
        .spawn(move || hear(io::stdin().lock(), &heard));
    let end = match (listener, Lookout::new(&orders)) {
        (Ok(_), Ok(lookout)) => lookout.stand_by(move |orders| perform(&set, &ask, orders)),
        _ => End::Failed(Trouble::Other),
    };
    // Fails only when the app is gone, and the file is there all the same.
    let _ = say(&end.packed());
    ExitCode::SUCCESS
}

fn say(answer: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(answer)?;
    out.flush()
}

/// Passes on what the app says until its pipe ends, which it does as well when the app is gone.
fn hear(mut from: impl Read, orders: &Orders) {
    let mut word = [0];
    loop {
        match from.read(&mut word) {
            Ok(1..) if word == [GIVE_UP] => orders.give_up(),
            Ok(1..) if word == [STOP] => orders.end(Why::Stopped),
            Ok(1..) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Ok(0) | Err(_) => return orders.end(Why::Stopped),
        }
    }
}

/// What the recording has to do, from whoever says it first.
#[derive(Default)]
pub(super) struct Orders {
    order: AtomicU8,
    /// When the end began.
    ends_since: OnceLock<Instant>,
    is_over: Mutex<bool>,
    over: Condvar,
}

const GO_ON: u8 = 0;
const UNWANTED: u8 = 1;
/// The reasons to end come after these.
const REASONS: u8 = 2;

impl Orders {
    pub(super) fn now(&self) -> Order {
        match self.order.load(Ordering::Relaxed) {
            GO_ON => Order::GoOn,
            UNWANTED => Order::GiveUp,
            why => Order::End(Why::from_number(why - REASONS).unwrap_or(Why::Stopped)),
        }
    }

    /// Only the first reason counts, and none counts after `give_up`.
    pub(super) fn end(&self, why: Why) {
        let order = why.number() + REASONS;
        let _ = self
            .order
            .compare_exchange(GO_ON, order, Ordering::Relaxed, Ordering::Relaxed);
        self.begins_to_end();
    }

    pub(super) fn give_up(&self) {
        self.order.store(UNWANTED, Ordering::Relaxed);
        self.begins_to_end();
    }

    fn begins_to_end(&self) {
        self.ends_since.get_or_init(Instant::now);
    }

    fn takes_too_long(&self) -> bool {
        let since = self.ends_since.get();
        since.is_some_and(|since| since.elapsed() > PATIENCE)
    }

    fn is_over(&self) {
        *self.is_over.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.over.notify_all();
    }

    fn wait_until_over(&self, at_most: Duration) {
        let is_over = self.is_over.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self
            .over
            .wait_timeout_while(is_over, at_most, |is_over| !*is_over);
    }
}

/// An invisible window that hears when people sign out, lock the computer or let it sleep.
struct Lookout {
    window: Window,
    orders: Arc<Orders>,
}

impl Lookout {
    fn new(orders: &Arc<Orders>) -> Result<Self, PortError> {
        let window = Window::new(
            w!("SnapKub.Recorder"),
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WINDOW_STYLE(WS_POPUP.0),
            PxRect::default(),
            None,
            Rc::new(Ears(orders.clone())),
        )?;
        hear_of_the_lock(window.handle());
        // SAFETY: the window is ours, and the timer goes with it.
        unsafe { SetTimer(Some(window.handle()), 1, 1000, None) };
        Ok(Self {
            window,
            orders: orders.clone(),
        })
    }

    /// Lets `act` do its work on another thread, and listens for as long as that takes.
    fn stand_by(self, act: impl FnOnce(&Orders) -> End + Send + 'static) -> End {
        let window = self.window.handle().0 as isize;
        let orders = self.orders.clone();
        let worker = thread::Builder::new()
            .name("record".to_owned())
            .spawn(move || {
                let end = act(&orders);
                orders.is_over();
                // SAFETY: posting to a window that is gone only reports an error.
                unsafe {
                    let window = Some(HWND(window as *mut _));
                    let _ = PostMessageW(window, OVER, WPARAM(0), LPARAM(0));
                }
                end
            });
        let Ok(worker) = worker else {
            return End::Failed(Trouble::Other);
        };
        let mut message = MSG::default();
        // SAFETY: `message` outlives the calls.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
        worker.join().unwrap_or(End::Failed(Trouble::Other))
    }
}

struct Ears(Arc<Orders>);

impl Handler for Ears {
    fn handle(&self, _: HWND, message: u32, w: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match message {
            // Without its window nothing here would hear or end any more, so it stays.
            WM_CLOSE => self.0.end(Why::Stopped),
            // Windows ends the process as soon as this returns, so it returns when the file is there.
            WM_ENDSESSION if w.0 != 0 => {
                self.0.end(Why::Stopped);
                self.0.wait_until_over(SESSION_WAITS);
            }
            WM_POWERBROADCAST if w.0 == PBT_APMSUSPEND as usize => {
                self.0.end(Why::ScreenChanged);
                self.0.wait_until_over(SLEEP_WAITS);
                return Some(LRESULT(1));
            }
            WM_WTSSESSION_CHANGE => {
                let away = [
                    WTS_SESSION_LOCK,
                    WTS_SESSION_LOGOFF,
                    WTS_CONSOLE_DISCONNECT,
                    WTS_REMOTE_DISCONNECT,
                ];
                if away.iter().any(|away| *away as usize == w.0) {
                    self.0.end(Why::ScreenChanged);
                }
            }
            WM_TIMER if self.0.takes_too_long() => {
                // Something hangs, and an orderly end would hang as well. Windows deletes the unfinished
                // file together with the process.
                // SAFETY: ends this process at once. Nothing runs after it.
                unsafe {
                    let _ = TerminateProcess(GetCurrentProcess(), 1);
                }
            }
            // SAFETY: only ends the loop of this thread.
            OVER => unsafe { PostQuitMessage(0) },
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// The library is loaded only here, so the app itself does without it. When this fails, the recording
/// still ends a little after the screen has gone.
fn hear_of_the_lock(window: HWND) {
    // SAFETY: the library comes from the Windows folder only, and is never unloaded. The type is the one
    // that Windows' own header gives this function.
    unsafe {
        let library = LoadLibraryExW(w!("wtsapi32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32);
        let register = library
            .ok()
            .and_then(|library| GetProcAddress(library, s!("WTSRegisterSessionNotification")));
        if let Some(register) = register {
            let register: unsafe extern "system" fn(HWND, u32) -> BOOL =
                std::mem::transmute(register);
            let _ = register(window, NOTIFY_FOR_THIS_SESSION);
        }
    }
}

/// The clock that Windows gives sound its times by.
pub(super) struct SystemClock {
    ticks_per_second: i64,
}

impl SystemClock {
    pub(super) fn new() -> Self {
        let mut ticks_per_second = 0;
        // SAFETY: the number outlives the call, which cannot fail on this Windows.
        unsafe {
            let _ = QueryPerformanceFrequency(&mut ticks_per_second);
        }
        Self {
            ticks_per_second: ticks_per_second.max(1),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        let mut ticks = 0;
        // SAFETY: as above.
        unsafe {
            let _ = QueryPerformanceCounter(&mut ticks);
        }
        // In two parts, because the product of the whole would not fit after some weeks.
        let (seconds, rest) = (ticks / self.ticks_per_second, ticks % self.ticks_per_second);
        seconds * SECOND + rest * SECOND / self.ticks_per_second
    }

    fn wait_until(&self, time: i64) {
        let left = u64::try_from(time - self.now()).unwrap_or(0);
        if left > 0 {
            thread::sleep(Duration::from_nanos(left * 100));
        }
    }
}

/// The computer and its screen stay awake while this lives, on the thread that made it.
struct Awake;

impl Awake {
    fn new() -> Self {
        // SAFETY: takes plain values.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        }
        Self
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: takes the wish back.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

/// The file in the making, as the recording sees it.
struct Take<'a> {
    foundation: &'a Foundation,
    reel: &'a Reel,
    writer: Writer,
}

impl Film for Take<'_> {
    fn picture(&mut self, argb: &[u32], at: i64) -> Result<bool, Failed> {
        let shown = self.writer.picture(self.foundation, argb, at);
        shown.map_err(|_| Failed)
    }

    fn sound(&mut self, samples: &[i16], at: i64) -> Result<(), Failed> {
        let heard = self.writer.sound(self.foundation, samples, at);
        heard.map_err(|_| Failed)
    }

    fn bytes(&self) -> u64 {
        self.reel.bytes()
    }

    fn is_broken(&self) -> bool {
        self.reel.is_broken()
    }
}

fn perform(set: &Set, ask: &Ask, orders: &Orders) -> End {
    let mut began = || drop(say(&started()));
    match shoot(set, ask, orders, &mut began) {
        Ok(Some(recorded)) => End::Done(recorded),
        Ok(None) => End::GivenUp,
        Err(trouble) => End::Failed(trouble),
    }
}

/// `Ok(None)` when nobody wants it any more. Whatever comes out, only a finished file stays. `began` hears
/// when the first picture is in it.
pub(super) fn shoot(
    set: &Set,
    ask: &Ask,
    orders: &Orders,
    began: &mut dyn FnMut(),
) -> Result<Option<Recorded>, Trouble> {
    let _com = Com::start_shared().map_err(|_| Trouble::Other)?;
    let _pixels = TruePixels::on_this_thread();
    let size = ask.film().ok_or(Trouble::ScreenGone)?;
    let pictures = (set.pictures)(ask.area, size).map_err(|_| Trouble::Other)?;
    let mut pictures = pictures.ok_or(Trouble::ScreenGone)?;
    let foundation = Foundation::start().map_err(|_| Trouble::NoEncoder)?;

    let folder = (set.folder)().map_err(|_| Trouble::CannotWrite)?;
    fs::create_dir_all(&folder).map_err(|_| Trouble::CannotWrite)?;
    // Some network drives do not say how much room they have. They tell when they are full.
    if (set.room)(&folder).is_some_and(|room| room < ROOM_TO_BEGIN) {
        return Err(Trouble::NoRoom);
    }
    // SAFETY: takes no arguments.
    let name = name_by_time(&unsafe { GetLocalTime() });
    let reel = Reel::new(&folder, &name).map_err(|_| Trouble::CannotWrite)?;
    let blame = |otherwise| {
        if reel.is_broken() {
            Trouble::CannotWrite
        } else {
            otherwise
        }
    };

    let mut sounds = Vec::new();
    if ask.computer_sound {
        // A computer without any loudspeaker plays nothing that could be recorded.
        sounds.extend((set.computer)());
    }
    let is_silent = ask.computer_sound && sounds.is_empty();
    let wish = Wish {
        size,
        has_sound: ask.microphone || !sounds.is_empty(),
    };
    let writer = Writer::new(&foundation, &reel, wish).map_err(|_| blame(Trouble::NoEncoder))?;
    // The microphone comes last, so that it is never open for nothing.
    if ask.microphone {
        sounds.push((set.microphone)().map_err(|_| Trouble::NoMicrophone)?);
    }

    let mut take = Take {
        foundation: &foundation,
        reel: &reel,
        writer,
    };
    let awake = Awake::new();
    let taken = record(
        Studio {
            clock: &SystemClock::new(),
            pictures: &mut *pictures,
            sounds,
            film: &mut take,
            room: &|| (set.room)(&folder),
            order: &|| orders.now(),
        },
        began,
    )?;
    drop(awake);
    let Some(taken) = taken else {
        return Ok(None);
    };
    orders.begins_to_end();
    take.writer.finish().map_err(|_| blame(Trouble::Other))?;
    if orders.now() == Order::GiveUp {
        return Ok(None);
    }
    let file = reel.keep().map_err(|_| Trouble::CannotWrite)?;
    Ok(Some(Recorded {
        file,
        length: taken.length,
        why: taken.why,
        lost_sound: taken.lost_sound || is_silent,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_reason_counts_and_giving_up_counts_most() {
        let orders = Orders::default();
        assert_eq!(orders.now(), Order::GoOn);
        for why in Why::ALL {
            let orders = Orders::default();
            orders.end(*why);
            orders.end(Why::Stopped);
            assert_eq!(orders.now(), Order::End(*why));
        }
        orders.end(Why::DiskFull);
        orders.give_up();
        orders.end(Why::Stopped);
        assert_eq!(orders.now(), Order::GiveUp);
        assert!(!orders.takes_too_long());
    }

    #[test]
    fn the_end_of_the_pipe_is_the_end_of_the_recording() {
        let after = |words: &[u8]| {
            let orders = Orders::default();
            hear(words, &orders);
            orders.now()
        };
        assert_eq!(after(b""), Order::End(Why::Stopped));
        assert_eq!(after(b"?s"), Order::End(Why::Stopped));
        assert_eq!(after(&[GIVE_UP]), Order::GiveUp);
        assert_eq!(after(&[STOP, GIVE_UP]), Order::GiveUp);
    }

    #[test]
    fn the_clock_runs_with_the_real_one() {
        let clock = SystemClock::new();
        let (from, since) = (clock.now(), Instant::now());
        clock.wait_until(from + SECOND / 20);
        clock.wait_until(from);
        let (took, real) = (clock.now() - from, since.elapsed().as_nanos() as i64 / 100);
        assert!(took >= SECOND / 20 && (took - real).abs() < SECOND / 100);
    }
}

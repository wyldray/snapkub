//! The recorder as a process of its own, with made-up pictures and tones. This program is the app, the
//! recorder, and an app that somebody ends, one after the other.
//!
//! `measure 1920x1080 page` says how much a recording costs. `window` records two small windows of its own
//! from the real screen for two seconds. It has to be asked for, because people see them. `window
//! SnapKub.exe` lets the real app record them, without sound and into the real folder.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use application::ports::ScreenSource;
use domain::geometry::{PxPoint, PxRect, PxSize};
use platform::{
    host::Host,
    instance::{make_no_crash_reports, trust_only_windows_libraries},
    memory,
    recording::{
        Ask, FLAG, News, Recorded, Recorder, Recording, Trouble, Why,
        rehearsal::{self, Play, Show, Tones, watch},
    },
    screens::Desk,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, CloseHandle, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC},
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{
                GetCurrentProcess, GetProcessHandleCount, GetProcessTimes, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
                GetWindowThreadProcessId, LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW,
                SW_SHOWNOACTIVATE, SendMessageW, SetLayeredWindowAttributes,
                SetWindowDisplayAffinity, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WM_CLOSE,
                WM_ENDSESSION, WM_WTSSESSION_CHANGE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WTS_SESSION_LOCK,
            },
        },
    },
    core::w,
};

const PLAY: &str = "SNAPKUB_TEST_PLAY";
const AS_APP: &str = "--as-app";
const PATIENCE: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    let words: Vec<String> = env::args().skip(1).collect();
    match words.first().map(String::as_str) {
        Some(FLAG) => {
            trust_only_windows_libraries();
            make_no_crash_reports();
            return rehearsal::run(told_play());
        }
        Some(AS_APP) => {
            be_an_app();
            return ExitCode::SUCCESS;
        }
        Some("measure") => {
            measure(&words[1], &words[2]);
            return ExitCode::SUCCESS;
        }
        Some("window") => {
            the_real_screen_is_recorded(words.get(1).map(PathBuf::from));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let tests: [(&str, fn()); 10] = [
        ("a_recording_arrives", a_recording_arrives),
        (
            "nothing_stays_of_what_nobody_wants",
            nothing_stays_of_what_nobody_wants,
        ),
        (
            "the_file_is_finished_when_the_app_dies",
            the_file_is_finished_when_the_app_dies,
        ),
        ("a_crash_leaves_nothing", a_crash_leaves_nothing),
        (
            "one_that_hangs_can_be_given_up",
            one_that_hangs_can_be_given_up,
        ),
        (
            "signing_out_waits_for_the_file",
            signing_out_waits_for_the_file,
        ),
        (
            "a_close_message_ends_it_in_order",
            a_close_message_ends_it_in_order,
        ),
        (
            "a_locked_computer_is_not_recorded",
            a_locked_computer_is_not_recorded,
        ),
        ("trouble_is_told", trouble_is_told),
        ("nothing_leaks", nothing_leaks),
    ];
    let wanted = words.iter().find(|word| !word.starts_with('-'));
    for (name, test) in tests {
        if wanted.is_none_or(|wanted| name.contains(wanted.as_str())) {
            let since = Instant::now();
            test();
            println!(
                "test {name} ... ok ({:.1} s)",
                since.elapsed().as_secs_f32()
            );
        }
    }
    ExitCode::SUCCESS
}

/// A folder that goes with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let name = format!("snapkub-recorder-{}", std::process::id());
        let folder = env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        Self(folder)
    }

    fn files(&self) -> Vec<PathBuf> {
        fs::read_dir(&self.0)
            .map(|files| files.map(|file| file.unwrap().path()).collect())
            .unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tell_play(folder: &Folder, show: &str, tones: &str) {
    let folder = folder.0.to_str().unwrap();
    // SAFETY: Windows guards its list of variables itself, and only this program reads this one.
    unsafe { env::set_var(PLAY, format!("{show}|{tones}|{folder}")) };
}

fn told_play() -> Play {
    let play = env::var(PLAY).unwrap();
    let mut words = play.splitn(3, '|');
    let show = match words.next().unwrap() {
        "test" => Show::Test,
        "page" => Show::Page,
        "scroll" => Show::Scroll,
        "storm" => Show::Storm,
        "crash" => Show::Crash,
        "hang" => Show::Hang,
        "real" => Show::Real,
        other => panic!("no such show: {other}"),
    };
    let tones = match words.next().unwrap() {
        "play" => Tones::Play,
        "leave" => Tones::Leave,
        "refuse" => Tones::Refuse,
        other => panic!("no such tones: {other}"),
    };
    Play {
        folder: words.next().unwrap().into(),
        show,
        tones,
    }
}

fn ask(w: i32, h: i32) -> Ask {
    Ask {
        area: PxRect::new(0, 0, w, h),
        computer_sound: true,
        microphone: true,
    }
}

fn begin(ask: Ask) -> Recording {
    let host = Host::new().unwrap();
    Recorder::new(host.waker()).start(ask).unwrap()
}

fn next(recording: &mut Recording) -> News {
    let since = Instant::now();
    loop {
        if let Some(news) = recording.news() {
            return news;
        }
        assert!(since.elapsed() < PATIENCE, "no news");
        sleep(Duration::from_millis(2));
    }
}

fn end_of(recording: &mut Recording) -> Result<Recorded, Trouble> {
    match next(recording) {
        News::Ended(end) => end,
        other => panic!("{other:?}"),
    }
}

fn a_recording_arrives() {
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let since = Instant::now();
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    println!("  started after {:?}", since.elapsed());
    sleep(Duration::from_secs(2));
    let since = Instant::now();
    recording.stop();
    let recorded = end_of(&mut recording).unwrap();
    println!("  finished after {:?}", since.elapsed());
    assert_eq!((recorded.why, recorded.lost_sound), (Why::Stopped, false));
    assert_eq!(folder.files(), std::slice::from_ref(&recorded.file));
    assert!(recorded.length > Duration::from_millis(1900));
    let seen = watch(&recorded.file);
    assert!(seen.length.abs_diff(recorded.length) < Duration::from_millis(67));
    // There is nothing more to say.
    assert_eq!(recording.news(), None);
    recording.stop();
    recording.give_up();
    assert_eq!(recording.news(), None);
    assert!(recorded.file.exists());
}

fn nothing_stays_of_what_nobody_wants() {
    for stops_first in [false, true] {
        let folder = Folder::new();
        tell_play(&folder, "test", "play");
        let mut recording = begin(ask(640, 360));
        assert_eq!(next(&mut recording), News::Started);
        sleep(Duration::from_millis(700));
        if stops_first {
            recording.stop();
        }
        recording.give_up();
        assert_eq!(next(&mut recording), News::GivenUp);
        assert!(folder.files().is_empty());
    }
    // It was finished before the other side heard of it, and nobody has read the news yet.
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    recording.stop();
    sleep(Duration::from_secs(3));
    assert_eq!(folder.files().len(), 1);
    recording.give_up();
    assert_eq!(next(&mut recording), News::GivenUp);
    assert!(folder.files().is_empty());
}

/// Records until somebody ends it.
fn be_an_app() {
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    println!("started");
    sleep(PATIENCE);
}

fn the_file_is_finished_when_the_app_dies() {
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let mut app: Child = Command::new(env::current_exe().unwrap())
        .arg(AS_APP)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut words = [0; 7];
    std::io::Read::read_exact(app.stdout.as_mut().unwrap(), &mut words).unwrap();
    sleep(Duration::from_secs(1));
    app.kill().unwrap();
    app.wait().unwrap();
    let since = Instant::now();
    let file = loop {
        let files = folder.files();
        if let [file] = &files[..]
            && file.extension().is_some_and(|kind| kind == "mp4")
        {
            break file.clone();
        }
        assert!(since.elapsed() < PATIENCE, "{} files", files.len());
        sleep(Duration::from_millis(20));
    };
    println!("  finished after {:?}", since.elapsed());
    let seen = watch(&file);
    assert!(seen.length > Duration::from_millis(900) && seen.stills.len() > 5);
    assert!(seen.length < Duration::from_secs(4));
}

fn a_crash_leaves_nothing() {
    let folder = Folder::new();
    tell_play(&folder, "crash", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    assert_eq!(end_of(&mut recording), Err(Trouble::Other));
    assert!(folder.files().is_empty());
}

fn one_that_hangs_can_be_given_up() {
    let folder = Folder::new();
    tell_play(&folder, "hang", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    sleep(Duration::from_millis(1500));
    let since = Instant::now();
    recording.stop();
    recording.give_up();
    assert_eq!(next(&mut recording), News::GivenUp);
    assert!(since.elapsed() < Duration::from_secs(8));
    assert!(folder.files().is_empty());
}

/// The window of the recorder that this process started just now.
fn lookout() -> HWND {
    // SAFETY: the names are constants, and `process` outlives the call.
    unsafe {
        let window = FindWindowW(w!("SnapKub"), w!("SnapKub.Recorder")).unwrap();
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        assert_eq!(program_of(process), env::current_exe().unwrap());
        window
    }
}

fn program_of(process: u32) -> PathBuf {
    use windows::Win32::System::Threading::{PROCESS_NAME_WIN32, QueryFullProcessImageNameW};
    let mut name = [0; 1024];
    let mut length = name.len() as u32;
    // SAFETY: the name and its length outlive the call, and the handle is closed once.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).unwrap();
        let name = windows::core::PWSTR(name.as_mut_ptr());
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, name, &mut length).unwrap();
        CloseHandle(process).unwrap();
    }
    String::from_utf16(&name[..length as usize]).unwrap().into()
}

fn signing_out_waits_for_the_file() {
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    let window = lookout();
    sleep(Duration::from_millis(500));
    // SAFETY: the window belongs to the recorder of this test.
    unsafe { SendMessageW(window, WM_ENDSESSION, Some(WPARAM(1)), Some(LPARAM(0))) };
    // Windows would end the process now.
    let files = folder.files();
    assert!(files.len() == 1 && files[0].extension().unwrap() == "mp4");
    watch(&end_of(&mut recording).unwrap().file);
}

/// As `taskkill` sends it. The window has to outlive it, because everything else is heard through it.
fn a_close_message_ends_it_in_order() {
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    let window = lookout();
    sleep(Duration::from_millis(500));
    // SAFETY: as above.
    unsafe { SendMessageW(window, WM_CLOSE, Some(WPARAM(0)), Some(LPARAM(0))) };
    let recorded = end_of(&mut recording).unwrap();
    assert_eq!(recorded.why, Why::Stopped);
    watch(&recorded.file);
}

fn a_locked_computer_is_not_recorded() {
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(next(&mut recording), News::Started);
    let window = lookout();
    let lock = WPARAM(WTS_SESSION_LOCK as usize);
    // SAFETY: as above.
    unsafe { SendMessageW(window, WM_WTSSESSION_CHANGE, Some(lock), Some(LPARAM(0))) };
    assert_eq!(end_of(&mut recording).unwrap().why, Why::ScreenChanged);
}

fn trouble_is_told() {
    let folder = Folder::new();
    tell_play(&folder, "test", "refuse");
    let mut recording = begin(ask(640, 360));
    assert_eq!(end_of(&mut recording), Err(Trouble::NoMicrophone));
    assert!(folder.files().is_empty());
    // A file lies where the folder should be.
    let blocked = Folder(folder.0.join("a file"));
    fs::write(&blocked.0, b"").unwrap();
    tell_play(&blocked, "test", "play");
    let mut recording = begin(ask(640, 360));
    assert_eq!(end_of(&mut recording), Err(Trouble::CannotWrite));
    let host = Host::new().unwrap();
    for area in [PxRect::new(0, 0, 47, 48), PxRect::new(i32::MAX, 0, 48, 48)] {
        let ask = Ask {
            area,
            ..ask(48, 48)
        };
        assert!(Recorder::new(host.waker()).start(ask).is_err());
    }
}

/// A window that lies over everything and that clicks go through.
struct Pane(HWND);

impl Pane {
    fn open(place: PxRect) -> Self {
        let style =
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        // SAFETY: `STATIC` is a class of Windows. The window is ours and is closed once.
        unsafe {
            let window = CreateWindowExW(
                style,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                place.x,
                place.y,
                place.w,
                place.h,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA).unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            Self(window)
        }
    }

    fn fill(&self, r: PxRect, rgb: u32) {
        let [_, red, green, blue] = rgb.to_be_bytes().map(u32::from);
        let r = RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        };
        // SAFETY: the window is ours. The brush and the context are given back once.
        unsafe {
            let dc = GetDC(Some(self.0));
            let brush = CreateSolidBrush(COLORREF(blue << 16 | green << 8 | red));
            FillRect(dc, &r, brush);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(self.0), dc);
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { DestroyWindow(self.0) }.unwrap();
    }
}

fn let_windows_work() {
    let mut message = MSG::default();
    // SAFETY: `message` outlives the calls.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

/// The chart of `Show::Test` in a window on the real screen, below the pointer. A second window lies on it
/// and is kept out of captures, as those of the app are.
fn the_real_screen_is_recorded(app: Option<PathBuf>) {
    const SIZE: PxSize = PxSize::new(640, 360);
    const BAR: i32 = SIZE.w / 8;
    let mut pointer = POINT::default();
    // SAFETY: `pointer` outlives the call, and the rest takes constants.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap();
        GetCursorPos(&mut pointer).unwrap();
    }
    let at = PxPoint::new(pointer.x, pointer.y);
    let screens = Desk.screens().unwrap();
    let screen = screens.iter().find(|s| s.place.contains(at)).unwrap().place;
    // The arrow covers the middle of the third bar, where the test looks for its colour.
    let area = PxRect::new(at.x - 2 * BAR - BAR / 2 + 3, at.y - 24 + 8, SIZE.w, SIZE.h);
    let fits = area.intersect(screen) == Some(area);
    let area = area.kept_in(screen);
    let chart = Pane::open(area);
    let cover = Pane::open(PxRect::new(area.x + 5 * BAR, area.y, BAR, 48));
    // SAFETY: the window is ours.
    unsafe { SetWindowDisplayAffinity(cover.0, WDA_EXCLUDEFROMCAPTURE) }.unwrap();
    let folder = Folder::new();
    tell_play(&folder, "real", "play");
    let mut recording = match &app {
        None => begin(Ask { area, ..ask(0, 0) }),
        Some(app) => {
            let host = Host::new().unwrap();
            let recorder = Recorder::new(host.waker()).with_program(app.clone());
            let ask = Ask {
                area,
                computer_sound: false,
                microphone: false,
            };
            recorder.start(ask).unwrap()
        }
    };
    let since = Instant::now();
    let mut started = None;
    loop {
        let count = (since.elapsed().as_millis() / 33) as i32;
        chart.fill(PxRect::new(0, 180, SIZE.w, 180), 0x40_4040);
        for (i, colour) in (0..).zip(rehearsal::BARS) {
            chart.fill(PxRect::new(i * BAR, 0, BAR, 48), colour);
        }
        for bit in 0..12 {
            let colour = if count >> bit & 1 == 1 { 0xff_ffff } else { 0 };
            chart.fill(PxRect::new(16 + bit * 16, 64, 16, 16), colour);
        }
        cover.fill(PxRect::new(0, 0, BAR, 48), 0);
        let_windows_work();
        sleep(Duration::from_millis(10));
        match recording.news() {
            Some(News::Started) => started = Some(Instant::now()),
            Some(other) => panic!("{other:?}"),
            None => {}
        }
        if started.is_some_and(|started| started.elapsed() > Duration::from_secs(2)) {
            break;
        }
        assert!(since.elapsed() < PATIENCE);
    }
    recording.stop();
    let recorded = end_of(&mut recording).unwrap();
    drop((chart, cover));
    let seen = watch(&recorded.file);
    if app.is_some() {
        fs::remove_file(&recorded.file).unwrap();
        assert!(seen.sound.is_none());
    }
    assert_eq!(seen.size, SIZE);
    let counts: Vec<i32> = seen.stills.iter().map(|still| still.count).collect();
    println!("{} pictures, {counts:?}", counts.len());
    assert!(counts.len() > 40 && counts.is_sorted());
    assert!(counts.last().unwrap() - counts[0] > 45);
    let last = seen.stills.last().unwrap();
    println!("the pointer is on the third bar: {fits}");
    let far = |a: u32, b: u32| {
        let pairs = a.to_be_bytes().into_iter().zip(b.to_be_bytes());
        pairs.map(|(a, b)| a.abs_diff(b)).max().unwrap()
    };
    for (i, (found, wanted)) in last.bars.into_iter().zip(rehearsal::BARS).enumerate() {
        println!("bar {i}: {found:06x} {wanted:06x}");
        // The covered one is number five. People may have moved the pointer away from number two.
        assert!(i == 2 || far(found, wanted) < 16, "bar {i}");
    }
}

fn handles() -> u32 {
    let mut count = 0;
    // SAFETY: the number outlives the call.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }.unwrap();
    count
}

fn nothing_leaks() {
    let folder = Folder::new();
    tell_play(&folder, "test", "play");
    let mut before = None;
    for round in 0..6 {
        let mut recording = begin(ask(320, 240));
        assert_eq!(next(&mut recording), News::Started);
        recording.stop();
        end_of(&mut recording).unwrap();
        drop(recording);
        sleep(Duration::from_millis(100));
        // Windows itself opens a few things the first time.
        if round == 1 {
            before = Some((handles(), memory::promised()));
        }
    }
    assert_eq!(folder.files().len(), 6, "a file was replaced");
    let (handles_before, memory_before) = before.unwrap();
    println!("  {} handles before, {} after", handles_before, handles());
    assert!(handles() <= handles_before + 2);
    assert!(memory::promised() < memory_before + 512 * 1024);
}

struct Costs {
    work: Duration,
    memory: usize,
}

fn costs(process: HANDLE) -> Costs {
    let mut times = [FILETIME::default(); 4];
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&counters) as u32;
    // SAFETY: all places outlive the calls and have the sizes that are given.
    unsafe {
        let [a, b, c, d] = &mut times;
        GetProcessTimes(process, a, b, c, d).unwrap();
        K32GetProcessMemoryInfo(process, (&raw mut counters).cast(), size).unwrap();
    }
    let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Costs {
        work: Duration::from_nanos((ticks(&times[2]) + ticks(&times[3])) * 100),
        memory: counters.PrivateUsage,
    }
}

const MB: f64 = 1024.0 * 1024.0;

fn measure(size: &str, show: &str) {
    const LENGTH: Duration = Duration::from_secs(12);
    let (w, h) = size.split_once('x').unwrap();
    let folder = Folder::new();
    tell_play(&folder, show, "play");
    let parent_before = memory::promised();
    let since = Instant::now();
    let mut recording = begin(ask(w.parse().unwrap(), h.parse().unwrap()));
    assert_eq!(next(&mut recording), News::Started);
    let start = since.elapsed();
    let mut process = 0;
    // SAFETY: the window belongs to our recorder. The handle is closed below.
    let child = unsafe {
        GetWindowThreadProcessId(lookout(), Some(&mut process));
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
            false,
            process,
        )
        .unwrap()
    };
    let (since, before) = (Instant::now(), costs(child));
    let mut most = 0;
    while since.elapsed() < LENGTH {
        sleep(Duration::from_millis(100));
        most = most.max(costs(child).memory);
    }
    let (work, time) = (costs(child).work - before.work, since.elapsed());
    let parent_during = memory::promised();
    let since = Instant::now();
    recording.stop();
    let recorded = end_of(&mut recording).unwrap();
    let finish = since.elapsed();
    drop(recording);
    // SAFETY: the handle is ours, and this is its only end.
    unsafe { CloseHandle(child) }.unwrap();
    let bytes = fs::metadata(&recorded.file).unwrap().len() as f64;
    let length = recorded.length.as_secs_f64();
    let written = pictures_in(&recorded.file);
    println!(
        "{size} {show}: {:.1} pictures/s, {:.0} % of one core, {:.0} MB private, {:.1} MB per minute, \
         start {:.2} s, finish {:.2} s, app {:.1} / {:.1} / {:.1} MB",
        written as f64 / length,
        work.as_secs_f64() / time.as_secs_f64() * 100.0,
        most as f64 / MB,
        bytes / length * 60.0 / 1e6,
        start.as_secs_f64(),
        finish.as_secs_f64(),
        parent_before as f64 / MB,
        parent_during as f64 / MB,
        memory::promised() as f64 / MB,
    );
}

fn pictures_in(file: &Path) -> usize {
    watch(file).stills.len()
}

//! The browser that comes with Windows, steered for real. It runs on a desktop that nobody sees, and gets
//! its pages from a small server in here.
//!
//! `look <folder>` also saves how the window looks and the captures, for people to see.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use application::ports::PictureCodec;
use domain::{
    geometry::{PxPoint, PxRect, PxSize},
    picture::Picture,
    web::{Address, Device, Frame, Trouble, View, view},
};
use platform::{
    codec::PngCodec,
    event_loop::{self, Next},
    host::Host,
    order,
    screens::work_area,
    web::{Browser, News, Pane, Shot, Visit},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, HDC, SelectObject,
        },
        System::{
            StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS},
            Threading::{
                CreateProcessW, GetExitCodeProcess, OpenProcess, PROCESS_CREATION_FLAGS,
                PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOW, WaitForSingleObject,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CreateWindowExW, PostMessageW, WINDOW_EX_STYLE, WM_CLOSE, WS_EX_NOACTIVATE,
                WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
            },
        },
    },
    core::{HSTRING, PWSTR, w},
};

const ON_STAGE: &str = "--on-stage";
const PATIENCE: Duration = Duration::from_secs(40);
/// Below the window there has to be room for a panel.
const PANEL: i32 = 100;

fn main() -> ExitCode {
    let words: Vec<String> = env::args().skip(1).collect();
    if words.first().map(String::as_str) == Some(ON_STAGE) {
        play(&words[1..]);
        return ExitCode::SUCCESS;
    }
    go_on_stage(&words)
}

/// Starts this program once more, on a desktop of its own.
fn go_on_stage(words: &[String]) -> ExitCode {
    let program = env::current_exe().unwrap();
    let words: Vec<String> = words.iter().map(|word| format!("\"{word}\"")).collect();
    let line = format!("\"{}\" {ON_STAGE} {}", program.display(), words.join(" "));
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let name = format!("SnapKubWebTest{}", std::process::id());
    let mut desktop: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the texts end in zero, and everything that is pointed to outlives the calls. The desktop goes
    // when the last program on it has ended.
    unsafe {
        let all = 0x1ff;
        let made = CreateDesktopW(
            &HSTRING::from(name.as_str()),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            all,
            None,
        );
        made.unwrap();
        let info = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        CreateProcessW(
            &HSTRING::from(program.as_os_str()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            PROCESS_CREATION_FLAGS(0),
            None,
            None,
            &info,
            &mut process,
        )
        .unwrap();
        let _ = CloseHandle(process.hThread);
        WaitForSingleObject(process.hProcess, 400_000);
        let mut code = 1;
        GetExitCodeProcess(process.hProcess, &mut code).unwrap();
        ExitCode::from(u8::try_from(code).unwrap_or(1))
    }
}

fn play(words: &[String]) {
    // SAFETY: nothing has asked for the size of anything yet.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.unwrap();
    if words.first().map(String::as_str) == Some("look") {
        look(Path::new(&words[1]));
        return;
    }
    let tests: [(&str, fn()); 9] = [
        (
            "a_page_is_laid_out_as_on_each_device",
            a_page_is_laid_out_as_on_each_device,
        ),
        (
            "a_whole_page_is_captured_in_every_size",
            a_whole_page_is_captured_in_every_size,
        ),
        (
            "trouble_is_told_and_the_next_address_works",
            trouble_is_told_and_the_next_address_works,
        ),
        (
            "people_can_stop_it_and_close_it",
            people_can_stop_it_and_close_it,
        ),
        (
            "a_page_is_as_it_was_whenever_people_stop",
            a_page_is_as_it_was_whenever_people_stop,
        ),
        (
            "sign_ins_stay_until_people_forget_them",
            sign_ins_stay_until_people_forget_them,
        ),
        (
            "the_window_never_comes_above_everything",
            the_window_never_comes_above_everything,
        ),
        (
            "nobody_finds_out_later_where_people_were",
            nobody_finds_out_later_where_people_were,
        ),
        ("odd_pages_are_captured_too", odd_pages_are_captured_too),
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
}

// The pages

const FACTS: &str = "<script>
const tell = () => fetch('/facts?' + [innerWidth, innerHeight, Math.round(devicePixelRatio * 100) / 100, matchMedia('(pointer:coarse)').matches,
navigator.userAgentData?.mobile, /Android/.test(navigator.userAgent), screen.width, document.documentElement.clientWidth].join());
addEventListener('resize', tell); tell();</script>";

/// Has a bar that stays at the top, a first screen of full height, a picture that loads late, and an end.
fn shop() -> String {
    format!(
        "<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content='width=device-width,initial-scale=1'><title>Shop</title><style>
html{{scroll-behavior:smooth}} body{{margin:0}}
#bar{{position:fixed;left:0;right:0;top:0;height:50px;background:#f00}}
#hero{{height:100vh;background:#00f}} #long{{height:6000px;background:#0a0}}
img{{display:block;width:100%;height:200px}} #end{{height:100px;background:#ff0}}
@media(min-width:1000px){{#bar{{background:#f0f}}}}</style></head><body>
<div id=bar></div><div id=hero></div><div id=long></div><img loading=lazy src=/late.svg><div id=end></div>
{FACTS}</body></html>"
    )
}

/// The page of a phone in the sketch, for people to look at.
const NICE: &str = include_str!("web/shop.html");

#[derive(Default)]
struct Heard {
    facts: Vec<String>,
    /// Whether people were known when they asked for the page, each time. What the page itself asks for later
    /// comes with the sign-in that it has just given them.
    known: Vec<bool>,
}

struct Server {
    port: u16,
    heard: Arc<Mutex<Heard>>,
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(Mutex::new(Heard::default()));
        let shared = heard.clone();
        thread::spawn(move || {
            for guest in listener.incoming().flatten() {
                let heard = shared.clone();
                thread::spawn(move || serve(guest, &heard));
            }
        });
        Self { port, heard }
    }

    fn address(&self, path: &str) -> Address {
        Address::parse(&format!("127.0.0.1:{}{path}", self.port)).unwrap()
    }

    fn facts(&self) -> Vec<String> {
        self.heard.lock().unwrap().facts.clone()
    }
}

fn serve(mut guest: TcpStream, heard: &Mutex<Heard>) {
    let mut lines = BufReader::new(guest.try_clone().unwrap()).lines();
    let Some(Ok(first)) = lines.next() else {
        return;
    };
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    let mut is_known = false;
    for line in lines
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
    {
        is_known |= line.starts_with("Cookie: ");
    }
    if path == "/shop" {
        heard.lock().unwrap().known.push(is_known);
    }
    let (kind, body) = match path.split('?').next().unwrap_or_default() {
        "/shop" => ("text/html", shop()),
        "/nice" => ("text/html; charset=utf-8", NICE.to_owned()),
        "/late.svg" => {
            thread::sleep(Duration::from_millis(300));
            let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='#123456'/></svg>";
            ("image/svg+xml", svg.to_owned())
        }
        "/facts" => {
            let facts = path.split_once('?').unwrap().1.to_owned();
            heard.lock().unwrap().facts.push(facts);
            ("text/plain", String::new())
        }
        // Made for a desktop only.
        "/old" => (
            "text/html",
            "<!doctype html><title>Old</title><body style='margin:0'><div style='width:1200px;height:300px;background:#f00'></div><div style='width:1200px;height:2000px;background:#00f'></div>".to_owned(),
        ),
        // Something sticks out at the side.
        "/wide" => (
            "text/html",
            "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><body style='margin:0'><div style='width:500px;height:300px;background:#f00'></div><div style='height:2000px;background:#00f'></div>".to_owned(),
        ),
        "/endless" => (
            "text/html",
            "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><body style='margin:0'><div style='height:70000px;background:#00f'></div>".to_owned(),
        ),
        "/busy" => (
            "text/html",
            "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><body style='margin:0;height:40000px;background:#0a0'><script>Array.prototype.map=()=>{throw 1};window.scrollTo=()=>{throw 1};window.Promise=null;alert</script>".to_owned(),
        ),
        "/file" => ("application/zip", "PK".to_owned()),
        _ => ("text/html", "<!doctype html>".to_owned()),
    };
    let cookie = "Set-Cookie: signed=in; Max-Age=100000";
    let _ = write!(
        guest,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{cookie}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

// The app

struct App {
    host: Host,
    browser: Browser,
    folder: PathBuf,
}

struct Window {
    visit: Visit,
    pane: Pane,
    frame: Frame,
    process: u32,
}

impl App {
    fn new() -> Self {
        let host = Host::new().unwrap();
        let since = Instant::now().elapsed().as_nanos();
        let name = format!("snapkub web test {} {since}", std::process::id());
        let folder = env::temp_dir().join(name).join("Web");
        Self {
            browser: Browser::keeping_in(host.waker(), folder.clone()),
            host,
            folder,
        }
    }

    fn open(&self) -> Window {
        let visit = self.browser.open(PxRect::new(100, 0, 406, 880)).unwrap();
        let mut visit = visit;
        let News::Ready { process } = self.next(&mut visit) else {
            panic!("the browser did not come up");
        };
        let pane = Pane::of(process).unwrap();
        let (_, scale) = work_area(PxPoint::new(0, 0)).unwrap();
        let (place, page) = (pane.place().unwrap(), self.until(|| pane.page()));
        Window {
            visit,
            pane,
            frame: Frame::between(place, page, scale),
            process,
        }
    }

    /// Lets messages through until there is something.
    fn until<T>(&self, mut there: impl FnMut() -> Option<T>) -> T {
        let since = Instant::now();
        let mut found = None;
        event_loop::run(|| {
            while self.host.next_event().is_some() {}
            found = there();
            assert!(since.elapsed() < PATIENCE, "nothing came");
            if found.is_some() {
                Next::Quit
            } else {
                Next::WaitFor(Duration::from_millis(20))
            }
        });
        found.unwrap()
    }

    fn next(&self, visit: &mut Visit) -> News {
        self.until(|| visit.news())
    }

    /// Passes over how far a capture is.
    fn result(&self, visit: &mut Visit) -> News {
        loop {
            let news = self.next(visit);
            if !matches!(news, News::Capturing { .. }) {
                return news;
            }
        }
    }

    /// Puts the window in its place, as the app does.
    fn show(&self, window: &Window, device: Device) -> View {
        let (work, scale) = work_area(PxPoint::new(0, 0)).unwrap();
        let around = scale.px(window.frame.size().h);
        let room = PxRect::new(work.x, work.y, work.w, work.h - PANEL - around);
        let view = view(device, scale.rect_dip(room).size(), 300.0);
        window
            .pane
            .move_to(window.frame.around(view.room, room, scale));
        window.visit.show(device, view);
        view
    }

    fn capture(&self, window: &mut Window, devices: &[Device]) -> Vec<Shot> {
        window.visit.capture(devices);
        match self.result(&mut window.visit) {
            News::Captured(shots) => shots,
            other => panic!("{other:?}"),
        }
    }

    fn wait_for_end(&self, mut window: Window) {
        assert_eq!(self.next(&mut window.visit), News::Closed(None));
        assert_eq!(window.visit.news(), None);
        assert!(has_ended(window.process));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Some processes of the browser end after its window, and hold files until then.
        let folder = self.folder.parent().unwrap();
        for _ in 0..50 {
            if fs::remove_dir_all(folder).is_ok() || !folder.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Whether a process is gone, or goes very soon.
fn has_ended(process: u32) -> bool {
    // SAFETY: the handle is closed once.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) else {
            return true;
        };
        let ended = WaitForSingleObject(process, 10_000) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        ended
    }
}

fn picture(shot: &Shot) -> Picture {
    let picture = PngCodec.decode(&shot.png).unwrap();
    assert_eq!(picture.size(), shot.size);
    picture
}

fn dot(picture: &Picture, x: i32, y: i32) -> u32 {
    picture.pixel(PxPoint::new(x, y)).unwrap() & 0x00ff_ffff
}

// The tests

fn a_page_is_laid_out_as_on_each_device() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Phone);
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    for (device, facts) in [
        (Device::Phone, "2,true,true,true,390,390"),
        (Device::Tablet, "2,true,false,true,820,820"),
        (Device::Desktop, "1,false,false,false,1440,1440"),
        (Device::Phone, "2,true,true,true,390,390"),
    ] {
        let view = app.show(&window, device);
        let expected = format!("{},{},{facts}", view.screen.w, view.screen.h);
        window.visit.reload();
        app.until(|| (server.facts().last()? == &expected).then_some(()));
        // The page takes just the room that it needs.
        let (_, scale) = work_area(PxPoint::new(0, 0)).unwrap();
        let wanted = scale.size_px(view.room);
        app.until(|| {
            let page = window.frame.inside(window.pane.place()?, scale);
            let off = (page.w - wanted.w).abs().max((page.h - wanted.h).abs());
            (off <= 1).then_some(())
        });
    }
    window.visit.close();
    app.wait_for_end(window);
}

fn a_whole_page_is_captured_in_every_size() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Tablet);
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    window.visit.capture(&Device::ALL);
    for (index, device) in Device::ALL.into_iter().enumerate() {
        let (number, of) = (index + 1, 3);
        let news = app.next(&mut window.visit);
        assert_eq!(news, News::Capturing { device, number, of });
    }
    let News::Captured(shots) = app.next(&mut window.visit) else {
        panic!("no pictures");
    };
    assert_eq!(shots.len(), 3);
    for (shot, device) in shots.iter().zip(Device::ALL) {
        let size = device.size();
        let high = size.h + 6000 + 200 + 100;
        assert_eq!((shot.device, shot.dpi, shot.is_cut), (device, 192, false));
        assert_eq!(shot.size, PxSize::new(2 * size.w, 2 * high));
        let picture = picture(shot);
        let bar = if device == Device::Desktop {
            0xff_00ff
        } else {
            0xff_0000
        };
        for x in [0, 2 * size.w - 1] {
            assert_eq!(dot(&picture, x, 0), bar);
            assert_eq!(dot(&picture, x, 99), bar);
            assert_eq!(dot(&picture, x, 100), 0x00_00ff);
            assert_eq!(dot(&picture, x, 2 * size.h - 1), 0x00_00ff);
            // The bar is nowhere else.
            for y in ((2 * size.h)..2 * (size.h + 6000)).step_by(50) {
                assert_eq!(dot(&picture, x, y), 0x00_aa00, "{device:?} at {y}");
            }
            assert_eq!(dot(&picture, x, 2 * (high - 100) - 10), 0x12_3456);
            assert_eq!(dot(&picture, x, 2 * high - 1), 0xff_ff00);
        }
    }
    // Everything is as before.
    let facts = server.facts();
    assert!(facts.last().unwrap().starts_with("820,"), "{facts:?}");
    window.visit.close();
    app.wait_for_end(window);
}

fn trouble_is_told_and_the_next_address_works() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Phone);
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    for (words, trouble) in [
        (format!("localhost:{closed}"), Trouble::NoAnswer),
        (
            "http://no-such-name.invalid/".to_owned(),
            Trouble::NoSuchName,
        ),
        ("http://127.0.0.1:1/".to_owned(), Trouble::NoPage),
        (format!("127.0.0.1:{}/file", server.port), Trouble::NoPage),
        // Whatever makes no sense to the browser.
        ("http://1.2.3.4.5.6:80/".to_owned(), Trouble::NoPage),
    ] {
        window.visit.go(Address::parse(&words).unwrap());
        assert_eq!(
            app.next(&mut window.visit),
            News::Failed(trouble),
            "{words}"
        );
    }
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    window.visit.close();
    app.wait_for_end(window);
}

fn people_can_stop_it_and_close_it() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Phone);
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    window.visit.capture(&Device::ALL);
    assert!(matches!(
        app.next(&mut window.visit),
        News::Capturing { .. }
    ));
    window.visit.cancel();
    assert_eq!(app.result(&mut window.visit), News::Cancelled);
    // It works again at once.
    let shots = app.capture(&mut window, &[Device::Phone]);
    assert_eq!(shots.len(), 1);
    // The button of the window itself.
    let handle: HWND = window.pane.window();
    // SAFETY: posting to a window that is gone only reports an error.
    unsafe { PostMessageW(Some(handle), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
    app.wait_for_end(window);
    // In the middle of a capture.
    let mut window = app.open();
    app.show(&window, Device::Phone);
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    window.visit.capture(&Device::ALL);
    assert!(matches!(
        app.next(&mut window.visit),
        News::Capturing { .. }
    ));
    let process = window.process;
    let since = Instant::now();
    drop(window);
    assert!(since.elapsed() < Duration::from_millis(600));
    assert!(has_ended(process));
}

/// The browser goes on drawing for a while after people have stopped a capture, and then puts the page back
/// itself, into the size that it had for the capture.
fn a_page_is_as_it_was_whenever_people_stop() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Phone);
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    let pause = |ms| {
        let since = Instant::now();
        app.until(|| (since.elapsed() > Duration::from_millis(ms)).then_some(()));
    };
    // The page tells its size whenever that changes.
    let is_phone = || {
        server
            .facts()
            .last()
            .is_some_and(|facts| facts.contains(",390,390"))
    };
    for after in [100, 400, 700, 900, 1200] {
        window.visit.capture(&[Device::Desktop]);
        pause(after);
        window.visit.cancel();
        let news = app.result(&mut window.visit);
        let is_over = matches!(news, News::Cancelled | News::Captured(_));
        assert!(is_over, "{news:?}");
        // The browser may be at it for two seconds more.
        pause(600);
        app.until(|| is_phone().then_some(()));
        pause(900);
        assert!(is_phone(), "{after} ms: {:?}", server.facts());
    }
    window.visit.close();
    app.wait_for_end(window);
}

fn sign_ins_stay_until_people_forget_them() {
    let (app, server) = (App::new(), Server::new());
    let visit = |app: &App| {
        let mut window = app.open();
        app.show(&window, Device::Phone);
        window.visit.go(server.address("/shop"));
        assert_eq!(app.next(&mut window.visit), News::Opened);
        window.visit.close();
        app.wait_for_end(window);
    };
    assert!(!app.browser.keeps_something());
    visit(&app);
    visit(&app);
    assert!(app.browser.keeps_something());
    let since = Instant::now();
    let answer = app.browser.forget();
    assert!(app.until(|| answer.try_recv().ok()));
    println!("  forgetting took {:.1} s", since.elapsed().as_secs_f32());
    assert!(!app.browser.keeps_something());
    visit(&app);
    assert_eq!(server.heard.lock().unwrap().known, [false, true, false]);
}

fn the_window_never_comes_above_everything() {
    let app = App::new();
    let window = app.open();
    let pane = &window.pane;
    let made = |style| {
        // SAFETY: plain values. The window goes with the program.
        let made = unsafe {
            let class = w!("STATIC");
            let style = WS_EX_NOACTIVATE | style;
            CreateWindowExW(
                style,
                class,
                None,
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                9,
                9,
                None,
                None,
                None,
                None,
            )
        };
        made.unwrap()
    };
    let is_on_top = || order::is_on_top(pane.window());
    // The taskbar is such a window, and lies below a panel that is above everything.
    let (_taskbar, panel) = (made(WS_EX_TOPMOST), made(WS_EX_TOPMOST));
    let since = Instant::now();
    pane.lie_behind(panel);
    app.until(|| (since.elapsed() > Duration::from_millis(300)).then_some(()));
    assert!(!is_on_top());
    let ordinary = made(WINDOW_EX_STYLE::default());
    pane.lie_behind(ordinary);
    // Windows puts some that nobody sees between the two.
    app.until(|| order::above(pane.window()).filter(|above| *above == ordinary));
    assert!(!is_on_top());
}

/// The browser keeps no list of the pages that people were on.
fn nobody_finds_out_later_where_people_were() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Phone);
    window.visit.go(server.address("/shop"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    window.visit.close();
    app.wait_for_end(window);
    let file = app.folder.join("Default").join("History");
    let list = std::fs::read(file).unwrap();
    let word = format!("{}/shop", server.port).into_bytes();
    assert!(!list.windows(word.len()).any(|part| part == word));
}

fn odd_pages_are_captured_too() {
    let (app, server) = (App::new(), Server::new());
    let mut window = app.open();
    app.show(&window, Device::Phone);
    for path in ["/old", "/wide", "/endless", "/busy"] {
        window.visit.go(server.address(path));
        assert_eq!(app.next(&mut window.visit), News::Opened);
        let shots = app.capture(&mut window, &[Device::Phone]);
        let picture = picture(&shots[0]);
        let size = picture.size();
        println!(
            "  {path}: {} x {}, {} dpi, cut {}",
            size.w, size.h, shots[0].dpi, shots[0].is_cut
        );
        let corners = [
            (0, 0),
            (size.w - 1, 0),
            (0, size.h - 1),
            (size.w - 1, size.h - 1),
        ];
        println!("  {:06x?}", corners.map(|(x, y)| dot(&picture, x, y)));
    }
    window.visit.close();
    app.wait_for_end(window);
}

// Looking

fn look(out: &Path) {
    fs::create_dir_all(out).unwrap();
    let (app, server) = (App::new(), Server::new());
    let since = Instant::now();
    let mut window = app.open();
    println!("ready after {:.2} s", since.elapsed().as_secs_f32());
    app.show(&window, Device::Phone);
    window.visit.go(server.address("/nice"));
    assert_eq!(app.next(&mut window.visit), News::Opened);
    println!("open after {:.2} s", since.elapsed().as_secs_f32());
    for device in Device::ALL {
        let view = app.show(&window, device);
        thread::sleep(Duration::from_millis(1200));
        let (place, page) = (window.pane.place().unwrap(), window.pane.page().unwrap());
        println!("{device:?}: {view:?}\n  {place:?}\n  {page:?}");
        let file = out.join(format!("window-{device:?}.png"));
        save(&file, window.pane.window(), place.size());
    }
    let since = Instant::now();
    for shot in app.capture(&mut window, &Device::ALL) {
        println!("{:?} {:?} {} bytes", shot.device, shot.size, shot.png.len());
        fs::write(out.join(format!("page-{:?}.png", shot.device)), &shot.png).unwrap();
    }
    println!("captured in {:.2} s", since.elapsed().as_secs_f32());
    window.visit.close();
    let since = Instant::now();
    app.wait_for_end(window);
    println!("closed in {:.2} s", since.elapsed().as_secs_f32());
}

/// What the window shows, although nobody sees its desktop.
fn save(file: &Path, window: HWND, size: PxSize) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PrintWindow(window: HWND, to: HDC, flags: u32) -> i32;
    }
    /// With what the graphics card draws.
    const ALL: u32 = 2;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.w,
            biHeight: -size.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: the bitmap has room for `size`, and everything is given back once.
    let argb = unsafe {
        let dc = CreateCompatibleDC(None);
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let before = SelectObject(dc, bitmap.into());
        PrintWindow(window, dc, ALL);
        let dots = std::slice::from_raw_parts(bits.cast::<u32>(), size.area().unwrap());
        let argb = dots.iter().map(|dot| dot | 0xff00_0000).collect();
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        argb
    };
    let picture = Picture::new(size, argb).unwrap();
    fs::write(file, PngCodec.encode(&picture).unwrap()).unwrap();
}

//! Checks the capture on the real desk: exact pixels on every monitor, speed and memory.
//!
//! `cargo run --release -p ui --example live -- look <folder>` covers the screens for a few seconds
//! and leaves screenshots of what people see.
//! `cargo run --release -p ui --example live -- again <times>` captures many times on a hidden
//! desktop, where nobody is disturbed, and watches the memory.
//!
//! Neither touches the clipboard.
#![allow(clippy::unwrap_used, clippy::undocumented_unsafe_blocks)]

use std::{
    env, fs,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use application::{
    ports::{PictureCodec, PortError, Screen, ScreenSource},
    shelf::Shelf,
};
use domain::{
    geometry::{PxPoint, PxRect, PxSize},
    picture::Picture,
};
use platform::{
    codec::PngCodec,
    dib::Dib,
    event_loop::{self, Next},
    host::Host,
    memory,
    preferences::Preferences,
    screens::Desk,
    window::{Handler, Window},
    windows_finder::Desktop,
};
use ui::{
    menu::Menu,
    overlay::{OverlayEvent, Session, Take},
    panel::{Kit, Panel, Stand, View},
    settings_page::{KeyState, SettingsPage},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC,
            SetDIBitsToDevice,
        },
        System::StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS, SetThreadDesktop},
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        UI::WindowsAndMessaging::{
            EnumThreadWindows, GetWindowRect, PostMessageW, SW_SHOWNOACTIVATE,
            SetWindowDisplayAffinity, ShowWindow, WDA_NONE, WM_CAPTURECHANGED, WM_LBUTTONDOWN,
            WM_LBUTTONUP, WM_MOUSEMOVE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_POPUP, WindowFromPoint,
        },
    },
    core::{BOOL, w},
};

fn main() {
    // The app says this in its manifest; an example has none.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap();
    }
    let args: Vec<String> = env::args().collect();
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("look"), Some(folder)) => look(Path::new(folder)),
        (Some("again"), Some(times)) => again(times.parse().unwrap()),
        _ => println!("look <folder> | again <times>"),
    }
}

fn mb() -> f32 {
    memory::in_use() as f32 / 1_048_576.0
}

fn promised() -> f32 {
    memory::promised() as f32 / 1_048_576.0
}

fn kit() -> Kit {
    Kit {
        workshop: Rc::default(),
        source: Arc::new(Desk),
        preferences: Preferences::read(),
    }
}

/// Something with pixels nobody else has, so a capture of it can be compared exactly.
struct Pattern {
    window: Window,
    place: PxRect,
    pixels: Vec<u32>,
}

struct Mute;

impl Handler for Mute {
    fn handle(&self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

impl Pattern {
    fn show(place: PxRect) -> Self {
        let mut seed = 0x1234_5678u32;
        let pixels = (0..place.w * place.h)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                0xff00_0000 | seed
            })
            .collect();
        let window = Window::new(
            w!("SnapKub pattern"),
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WS_POPUP,
            place,
            None,
            Rc::new(Mute),
        )
        .unwrap();
        unsafe {
            let _ = ShowWindow(window.handle(), SW_SHOWNOACTIVATE);
        }
        let pattern = Self {
            window,
            place,
            pixels,
        };
        pattern.paint();
        pattern
    }

    fn paint(&self) {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.place.w,
                biHeight: -self.place.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = GetDC(Some(self.window.handle()));
            SetDIBitsToDevice(
                dc,
                0,
                0,
                self.place.w as u32,
                self.place.h as u32,
                0,
                0,
                0,
                self.place.h as u32,
                self.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
            ReleaseDC(Some(self.window.handle()), dc);
        }
    }
}

/// Runs the loop until `done` says so, or for at most `limit`.
fn run_for(limit: Duration, mut turn: impl FnMut(Instant) -> (bool, Next)) {
    let start = Instant::now();
    event_loop::run(|| {
        let now = Instant::now();
        let (done, next) = turn(now);
        if done || start.elapsed() >= limit {
            Next::Quit
        } else {
            next.sooner(Next::WaitFor(limit - start.elapsed()))
        }
    });
}

/// The overlay's window that lies over `p`.
fn overlay_at(p: PxPoint) -> (HWND, PxPoint) {
    let mut r = Default::default();
    unsafe {
        let window = WindowFromPoint(POINT { x: p.x, y: p.y });
        GetWindowRect(window, &mut r).unwrap();
        (window, PxPoint::new(r.left, r.top))
    }
}

fn send(window: HWND, message: u32, at: PxPoint, origin: PxPoint) {
    let (x, y) = ((at.x - origin.x) as i16, (at.y - origin.y) as i16);
    let l = (u32::from(y as u16) << 16 | u32::from(x as u16)) as isize;
    unsafe { PostMessageW(Some(window), message, WPARAM(1), LPARAM(l)).unwrap() };
}

/// Drags over `r` the way a mouse would, all messages to the window where the drag began.
fn drag(r: PxRect) {
    let (from, to) = (r.origin(), PxPoint::new(r.right() - 1, r.bottom() - 1));
    let (window, origin) = overlay_at(from);
    send(window, WM_MOUSEMOVE, from, origin);
    send(window, WM_LBUTTONDOWN, from, origin);
    for i in 1..=8 {
        let at = PxPoint::new(
            from.x + (to.x - from.x) * i / 8,
            from.y + (to.y - from.y) * i / 8,
        );
        send(window, WM_MOUSEMOVE, at, origin);
    }
    send(window, WM_LBUTTONUP, to, origin);
}

fn settle(session: &mut Session, time: Duration) {
    run_for(time, |now| {
        let (event, next) = session.turn(now).unwrap();
        if let Some(event) = event {
            println!("  unexpected {event:?}");
        }
        (false, next)
    });
}

/// How long one step takes while the mouse draws a large area: the middle and the worst of many.
fn speed(session: &mut Session, r: PxRect) -> (Duration, Duration) {
    let (window, origin) = overlay_at(r.origin());
    send(window, WM_MOUSEMOVE, r.origin(), origin);
    send(window, WM_LBUTTONDOWN, r.origin(), origin);
    let mut times = Vec::new();
    for i in 0..120 {
        let at = PxPoint::new(r.x + r.w / 2 + i * 5, r.y + r.h / 2 + i * 3);
        send(window, WM_MOUSEMOVE, at, origin);
        run_for(Duration::from_millis(1), |now| {
            let start = Instant::now();
            session.turn(now).unwrap();
            times.push(start.elapsed());
            (true, Next::Wait)
        });
    }
    // Escape would end the capture; taking the mouse away only drops the press.
    send(window, WM_CAPTURECHANGED, r.origin(), origin);
    settle(session, Duration::from_millis(30));
    times.sort();
    (times[times.len() / 2], times[times.len() - 1])
}

fn wait_for_choice(session: &mut Session) -> Option<PxRect> {
    let mut area = None;
    run_for(Duration::from_secs(2), |now| {
        let (event, next) = session.turn(now).unwrap();
        if let Some(OverlayEvent::Chosen(r)) = event {
            area = Some(r);
        }
        (event.is_some(), next)
    });
    area
}

fn save(picture: &Picture, dir: &Path, name: &str) {
    fs::write(dir.join(name), PngCodec.encode(picture).unwrap()).unwrap();
}

/// The places worth testing: one inside every monitor, and one across each pair that touch.
fn places(screens: &[Screen]) -> Vec<(String, PxRect)> {
    let mut all: Vec<_> = screens
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let p = s.place;
            let r = PxRect::new(p.x + p.w / 2 - 150, p.y + p.h / 2 - 100, 301, 203);
            (
                format!("monitor {i} at {:.0}%", s.scale.factor() * 100.0),
                r,
            )
        })
        .collect();
    for (i, a) in screens.iter().enumerate() {
        for (j, b) in screens.iter().enumerate() {
            if a.place.right() == b.place.x {
                let top = a.place.y.max(b.place.y);
                let r = PxRect::new(b.place.x - 120, top + 500, 260, 180);
                all.push((format!("across {i} and {j}, side by side"), r));
            }
            if a.place.bottom() == b.place.y {
                let left = a.place.x.max(b.place.x);
                let r = PxRect::new(left + 500, b.place.y - 90, 260, 180);
                all.push((format!("across {i} and {j}, one above the other"), r));
            }
        }
    }
    all
}

fn look(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    println!("start {:.1} MB", mb());
    let host = Host::new().unwrap();
    let kit = kit();
    println!("drawing tools {:.1} MB", mb());
    let screens = Desk.screens().unwrap();

    for (n, (name, place)) in places(&screens).into_iter().enumerate() {
        let pattern = Pattern::show(place);
        std::thread::sleep(Duration::from_millis(60));
        let start = Instant::now();
        let mut session = Session::start(kit.clone(), &Desktop, host.waker(), Take::Seen).unwrap();
        let frozen = start.elapsed();
        session.turn(Instant::now()).unwrap();
        let shown = start.elapsed();
        settle(&mut session, Duration::from_millis(350));
        let showing = mb();
        if n == 0 || n + 1 == screens.len() {
            let all = screens
                .iter()
                .fold(PxRect::default(), |all, s| all.union(s.place));
            save(&Desk.grab(all).unwrap(), dir, &format!("overlay-{n}.png"));
        }
        drag(place);
        let area = wait_for_choice(&mut session);
        let start = Instant::now();
        let picture = session
            .overlay
            .capture
            .finish(&Desk, area.unwrap())
            .unwrap();
        let cut = start.elapsed();
        let same = area == Some(place)
            && picture.size() == PxSize::new(place.w, place.h)
            && picture.argb() == pattern.pixels;
        session.overlay.snip(area.unwrap());
        run_for(Duration::from_secs(1), |now| {
            let (_, next) = session.turn(now).unwrap();
            (session.overlay.is_over(), next)
        });
        drop(session);
        println!(
            "{name}: {} | frozen {frozen:.0?}, first paint {shown:.0?}, cut {cut:.1?}, {showing:.1} MB showing",
            if same {
                "every pixel equal"
            } else {
                "DIFFERENT"
            },
        );
        if !same {
            println!("  wanted {place:?}, got {area:?}");
            save(&picture, dir, &format!("wrong-{n}.png"));
        }
    }

    panels(&kit, &screens, dir);
    drop(kit);
    memory::give_back();
    println!("all closed {:.1} MB", mb());
}

/// Opens the menu and the settings over whatever is on the desk.
fn panels(kit: &Kit, screens: &[Screen], dir: &Path) {
    for (i, s) in screens.iter().enumerate() {
        let menu = Menu {
            delay: Default::default(),
            hotkey: "PrtScn".to_owned(),
            has_latest: false,
            is_recording: false,
        };
        let page = SettingsPage {
            hotkey: Default::default(),
            key_state: KeyState::Taken(Default::default()),
            snipping_tool: true,
            autostart: ui::switch::Switch::new(true),
            welcome: false,
            room: f32::INFINITY,
        };
        let stand = |dx: i32| Stand {
            on_top: true,
            ..Stand::new(
                PxPoint::new(s.place.x + s.place.w / 2 + dx, s.place.y + 300),
                s.scale,
            )
        };
        let a = show_panel(menu, kit, stand(-600));
        let b = show_panel(page, kit, stand(0));
        println!(
            "panels on monitor {i}: open {:.0?} and {:.0?}, {:.1} MB",
            a.1,
            b.1,
            mb()
        );
        // Only our own process may lift the rule that keeps these windows out of pictures.
        unsafe extern "system" fn lift(window: HWND, _: LPARAM) -> BOOL {
            unsafe {
                let _ = SetWindowDisplayAffinity(window, WDA_NONE);
            }
            true.into()
        }
        unsafe {
            let thread = windows::Win32::System::Threading::GetCurrentThreadId();
            let _ = EnumThreadWindows(thread, Some(lift), LPARAM(0));
        }
        std::thread::sleep(Duration::from_millis(80));
        let area = PxRect::new(s.place.x + s.place.w / 2 - 700, s.place.y + 200, 1500, 900);
        let area = area.intersect(s.place).unwrap();
        save(&Desk.grab(area).unwrap(), dir, &format!("panels-{i}.png"));
    }
}

fn show_panel<V: View>(view: V, kit: &Kit, stand: Stand) -> (Panel<V>, Duration) {
    let start = Instant::now();
    let mut panel = Panel::open(view, kit.clone(), stand).unwrap();
    let opened = start.elapsed();
    run_for(Duration::from_millis(400), |now| (false, panel.tick(now)));
    (panel, opened)
}

/// The real monitors with made-up pictures, because Windows draws nothing on a hidden desktop.
struct Hidden;

impl ScreenSource for Hidden {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let mut dib = Dib::new(place.size())?;
        for (i, p) in dib.argb_mut().iter_mut().enumerate() {
            *p = 0xff00_0000 | (i as u32).wrapping_mul(2_654_435) >> 9;
        }
        Ok(Picture::share(Arc::new(dib.freeze().unwrap()))?)
    }
}

/// What the app does while it waits: hand memory back, then go on answering messages.
fn rest() {
    memory::give_back();
    run_for(Duration::from_millis(50), |_| {
        (false, Next::WaitFor(Duration::from_millis(5)))
    });
}

fn again(times: u32) {
    unsafe {
        let desktop = CreateDesktopW(
            w!("SnapKubCheck"),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x1000_0000, // GENERIC_ALL
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
    }
    let host = Host::new().unwrap();
    rest();
    println!("waiting {:.2} MB, promised {:.2}", mb(), promised());
    let codec: Rc<dyn PictureCodec> = Rc::new(PngCodec);
    let mut latest = None;
    let mut most = 0.0f32;
    for n in 1..=times {
        let kit = Kit {
            source: Arc::new(Hidden),
            ..kit()
        };
        let screens = Desk.screens().unwrap();
        let home = screens[n as usize % screens.len()].place;
        let mut session = Session::start(kit.clone(), &Desktop, host.waker(), Take::Seen).unwrap();
        settle(&mut session, Duration::from_millis(200));
        most = most.max(mb());
        if n == 1 {
            let (middle, worst) = speed(&mut session, home);
            println!("one step of a drag: {middle:.1?}, worst {worst:.1?}");
        }
        drag(PxRect::new(home.x + 100, home.y + 100, 1200, 800));
        let area = wait_for_choice(&mut session).unwrap_or(home);
        let picture = session.overlay.capture.finish(&Hidden, area).unwrap();
        session.overlay.snip(area);
        run_for(Duration::from_secs(1), |now| {
            let (_, next) = session.turn(now).unwrap();
            (session.overlay.is_over(), next)
        });
        let shelf = Shelf::new(codec.clone(), picture);
        drop(session);
        drop(kit);
        let start = Instant::now();
        shelf.pack().unwrap();
        latest = Some(shelf);
        memory::give_back();
        let tidied = start.elapsed();
        rest();
        if n <= 3 || n % 10 == 0 {
            println!(
                "after {n}: {:.2} MB, promised {:.2} (tidied in {tidied:.0?}, {most:.1} MB at most while showing)",
                mb(),
                promised()
            );
        }
    }
    drop(latest);
}

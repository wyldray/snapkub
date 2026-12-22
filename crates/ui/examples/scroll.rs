//! Checks long pictures on the real desk: a window of another process scrolls under the real wheel, and
//! the picture of it is compared with the page that it shows.
//!
//! `cargo run --release -p ui --example scroll -- take <folder>` needs the pointer for some seconds, so
//! it only starts once nobody has touched the computer for two minutes.
#![allow(clippy::unwrap_used, clippy::undocumented_unsafe_blocks)]

use std::{
    cell::Cell,
    env, fs,
    mem::size_of,
    path::Path,
    process::Command,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use application::{
    ports::{PictureCodec, ScreenSource, Wheel},
    scroll_capture::{Mode, ScrollCapture},
};
use domain::{
    geometry::{DipRect, PxPoint, PxRect, PxSize, Scale},
    picture::Picture,
};
use platform::{
    codec::PngCodec,
    dib::Dib,
    event_loop::{self, Next},
    preferences::Preferences,
    screens::Desk,
    wheel::Mouse,
    window::{Handler, Window},
    windows_finder,
};
use ui::{
    area_ring::AreaRing,
    long_panel::{self, LongPanel},
    painter::{Align, Painter, Studio, Type},
    panel::{Keyboard, Kit, Panel, Stand},
    theme::{Colour, DARK_INK, SNAP, WHITE},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC,
            SetDIBitsToDevice,
        },
        System::{SystemInformation::GetTickCount, Threading::GetCurrentThreadId},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::{
                EnumThreadWindows, GetForegroundWindow, SW_SHOWNOACTIVATE, SetForegroundWindow,
                SetWindowDisplayAffinity, ShowWindow, WDA_NONE, WM_MOUSEWHEEL, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{BOOL, w},
};

const AREA: PxRect = PxRect::new(420, 240, 900, 640);
const PAGE: i32 = 3200;
const HEAD: i32 = 56;
const FOOT: i32 = 28;
const BODY: i32 = AREA.h - HEAD - FOOT;
/// The page ends here, and its scroll bar begins.
const BAR: i32 = AREA.w - 16;
const QUIET: u32 = 120_000;

fn main() {
    // The app says this in its manifest; an example has none.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap();
    }
    let args: Vec<String> = env::args().collect();
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("page"), _) => show_page(),
        (Some("take"), Some(folder)) => take(Path::new(folder)),
        _ => println!("take <folder>"),
    }
}

fn painted(size: PxSize, draw: impl FnOnce(&Painter)) -> Picture {
    let mut dib = Dib::new(size).unwrap();
    let studio = Studio::new().unwrap();
    studio
        .paint(&mut dib, Scale::ONE, PxPoint::default(), draw)
        .unwrap();
    Picture::new(size, dib.argb().to_vec()).unwrap()
}

/// Head, page and foot under each other, as the long picture should have them.
fn whole() -> Picture {
    let size = PxSize::new(AREA.w, HEAD + PAGE + FOOT);
    painted(size, |p| {
        let all = DipRect::new(0.0, 0.0, size.w as f32, size.h as f32);
        p.fill(all, 0.0, WHITE);
        let head = DipRect::new(0.0, 0.0, size.w as f32, HEAD as f32);
        p.fill(head, 0.0, SNAP);
        let text = DipRect::new(24.0, 0.0, 500.0, HEAD as f32);
        p.text(
            "หัวเรื่องที่ไม่เลื่อน",
            text,
            Type::medium(20.0),
            Align::Left,
            WHITE,
        );
        for i in 0..PAGE / 40 {
            let y = (HEAD + i * 40) as f32;
            let line = DipRect::new(24.0, y, 780.0, 40.0);
            if i % 9 == 4 {
                p.fill(line.inset(4.0), 6.0, Colour::rgb(0xFFEDE3));
            }
            let words = format!(
                "บรรทัดที่ {i} ราคา {} บาท สั่งแล้ว {} ชิ้น",
                i * 37 % 901,
                i * 7 % 13
            );
            p.text(&words, line, Type::regular(16.0), Align::Left, DARK_INK);
        }
        let foot = DipRect::new(0.0, (HEAD + PAGE) as f32, size.w as f32, FOOT as f32);
        p.fill(foot, 0.0, Colour::rgb(0x444444));
        p.text("พร้อม", foot, Type::regular(13.0), Align::Centre, WHITE);
    })
}

struct Turned(Cell<i32>);

impl Handler for Turned {
    fn handle(&self, _: HWND, message: u32, w: WPARAM, _: LPARAM) -> Option<LRESULT> {
        (message == WM_MOUSEWHEEL).then(|| {
            let by = i32::from((w.0 >> 16) as u16 as i16);
            self.0.set(self.0.get() - by * 100 / 120);
            LRESULT(0)
        })
    }
}

/// Glides after the wheel, as browsers do, and ends by itself.
fn show_page() {
    let whole = whole();
    let turned = Rc::new(Turned(Cell::new(0)));
    let window = Window::new(
        w!("SnapKub test page"),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        WS_POPUP,
        AREA,
        None,
        turned.clone(),
    )
    .unwrap();
    unsafe {
        let _ = ShowWindow(window.handle(), SW_SHOWNOACTIVATE);
    }
    let (mut at, mut to) = (0, 0);
    let end = Instant::now() + Duration::from_secs(60);
    event_loop::run(|| {
        to = (to + turned.0.take()).clamp(0, PAGE - BODY);
        let left: i32 = to - at;
        at += if left.abs() < 5 { left } else { left / 4 };
        paint(window.handle(), &view(&whole, at));
        if Instant::now() > end {
            return Next::Quit;
        }
        Next::WaitFor(Duration::from_millis(15))
    });
}

fn view(whole: &Picture, at: i32) -> Vec<u32> {
    let thumb = (BODY * at / PAGE)..(BODY * (at + BODY) / PAGE);
    let rows = (0..AREA.h).flat_map(|y| {
        let is_body = (HEAD..HEAD + BODY).contains(&y);
        let from = match y {
            y if y < HEAD => y,
            y if is_body => y + at,
            y => y - BODY + PAGE,
        };
        let mut row = whole.row(from).to_vec();
        if is_body {
            let ink = if thumb.contains(&(y - HEAD)) {
                0xFF88_8888
            } else {
                0xFFEE_EEEE
            };
            row[BAR as usize..].fill(ink);
        }
        row
    });
    rows.collect()
}

fn paint(window: HWND, pixels: &[u32]) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: AREA.w,
            biHeight: -AREA.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let (w, h) = (AREA.w as u32, AREA.h as u32);
    unsafe {
        let dc = GetDC(Some(window));
        SetDIBitsToDevice(
            dc,
            0,
            0,
            w,
            h,
            0,
            0,
            0,
            h,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(Some(window), dc);
    }
}

/// Milliseconds since anybody touched the mouse or a key.
fn idle() -> u32 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetLastInputInfo(&mut last);
        GetTickCount().wrapping_sub(last.dwTime)
    }
}

fn take(folder: &Path) {
    if idle() < QUIET {
        println!(
            "somebody is at the computer: last touched {} ms ago",
            idle()
        );
        return;
    }
    let (before, pointer) = unsafe { (GetForegroundWindow(), Mouse.pointer()) };
    let mut page = Command::new(env::current_exe().unwrap())
        .arg("page")
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(700));
    let kit = Kit {
        workshop: Rc::default(),
        source: Arc::new(Desk),
        preferences: Preferences::read(),
    };
    let screens = Desk.screens().unwrap();
    let screen = screens.iter().find(|s| s.place.contains(AREA.middle()));
    let screen = screen.unwrap().place;
    windows_finder::bring_forward(AREA.middle());
    let ring = AreaRing::around(AREA, screen, Scale::ONE).unwrap();
    let view = LongPanel {
        mode: Mode::Rolling,
        screens: 1,
        is_asking: false,
    };
    let stand = Stand {
        on_top: true,
        keyboard: Keyboard::Never,
        ..Stand::new(PxPoint::new(AREA.x + 240, AREA.bottom() + 14), Scale::ONE)
    };
    let mut panel = Panel::open(view, kit, stand).unwrap();
    let start = Instant::now();
    let mut capture = ScrollCapture::new(AREA, start);
    capture.roll(true, start, &Mouse);
    let mut ended = None;
    let (mut looks, mut longest) = (0, Duration::ZERO);
    let mut at = start;
    event_loop::run(|| {
        let now = Instant::now();
        if now >= at {
            ended = capture.look(now, &Desk, &Mouse).unwrap();
            longest = longest.max(now.elapsed());
            looks += 1;
            at = now + capture.pause();
            panel.view = LongPanel {
                mode: capture.mode(),
                screens: long_panel::screens(capture.height(), AREA.h),
                is_asking: false,
            };
            panel.refresh().unwrap();
        }
        if ended.is_some() || start.elapsed() > Duration::from_secs(40) {
            return Next::Quit;
        }
        panel
            .tick(now)
            .sooner(Next::WaitFor(at.saturating_duration_since(now)))
    });
    println!(
        "{ended:?} after {:.1?}, {looks} looks, the longest {longest:.1?}, {:?}, {} high",
        start.elapsed(),
        capture.mode(),
        capture.height()
    );
    // Now they may show up in a picture, to see what people saw.
    unsafe extern "system" fn lift(window: HWND, _: LPARAM) -> BOOL {
        unsafe {
            let _ = SetWindowDisplayAffinity(window, WDA_NONE);
        }
        true.into()
    }
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(lift), LPARAM(0));
    }
    std::thread::sleep(Duration::from_millis(100));
    let around = AREA.grow(110).intersect(screen).unwrap();
    save(&Desk.grab(around).unwrap(), folder, "scroll-seen.png");
    drop((panel, ring));
    let _ = page.kill();
    let _ = page.wait();
    unsafe {
        let _ = SetForegroundWindow(before);
    }
    Mouse.put_pointer(pointer);

    let picture = capture.finish().unwrap().unwrap();
    save(&picture, folder, "scroll-taken.png");
    let whole = whole();
    println!("wanted {:?}, got {:?}", whole.size(), picture.size());
    let rows = whole.size().h.min(picture.size().h);
    let part = |p: &Picture, y: i32| p.row(y)[..BAR as usize].to_vec();
    let wrong = (0..rows).filter(|y| part(&whole, *y) != part(&picture, *y));
    let wrong: Vec<_> = wrong.collect();
    println!("{} rows differ, such as {:?}", wrong.len(), wrong.first());
}

fn save(picture: &Picture, folder: &Path, name: &str) {
    fs::write(folder.join(name), PngCodec.encode(picture).unwrap()).unwrap();
}

//! Draws every screen into PNG files, to compare with the design without opening a window.
//! `cargo run --release -p ui --example shots -- <folder>`, with `contrast` after it for the look
//! that people get who switched high contrast on in Windows.
#![allow(clippy::unwrap_used)]

mod editors;
mod texts;
mod webs;

use std::{
    fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use application::scroll_capture::Mode;
use application::{ports::PictureCodec, shelf::Shelf};
use domain::{
    geometry::{DipPoint, DipRect, PxPoint, PxRect, PxSize, Scale},
    hotkey::Hotkey,
    picture::Picture,
    picture_set::PictureSet,
    scaling::{fit, scaled},
};
use platform::{codec::PngCodec, dib::Dib};
use ui::{
    card::{Card, Contents, Copied},
    countdown::CountdownPanel,
    farewell::Farewell,
    long_panel::LongPanel,
    menu::Menu,
    overlay::{Take, still},
    painter::{Align, Painter, Studio, Type},
    panel::{Face, Touch, View},
    pin::{Pinned, Strip},
    record_panel::{RecordPanel, Stage},
    set_bar::SetBar,
    set_board::SetBoard,
    settings_page::{KeyState, SettingsPage},
    setup_page::{Reason, SetupPage, Standing, Step, Work},
    strings::{notice, record},
    surface::Surface,
    switch::Switch,
    theme::{Colour, Theme},
};

const WAVES: [(&str, u32, u32); 4] = [
    (
        "M-9 300L0 300C240 210 430 330 690 260S1090 120 1280 190L1289 190V729H-9Z",
        0xFFDCC8,
        0x38221A,
    ),
    (
        "M-9 430L0 430C250 340 440 500 720 420S1110 300 1280 370L1289 370V729H-9Z",
        0xFFB994,
        0x6B3217,
    ),
    (
        "M-9 560L0 560C220 470 420 620 730 540S1120 430 1280 510L1289 510V729H-9Z",
        0xFF8D52,
        0xB34A14,
    ),
    (
        "M-9 650L0 650C300 570 520 700 800 640S1140 560 1280 610L1289 610V729H-9Z",
        0xFF6413,
        0xFF6413,
    ),
];

/// The design's wallpaper, cropped the way its boards crop it.
fn wallpaper(p: &Painter, w: f32, h: f32, dark: bool) {
    let ground = if dark { 0x1E1512 } else { 0xFFF1E8 };
    p.fill(DipRect::new(0.0, 0.0, w, h), 0.0, Colour::rgb(ground));
    let k = (w / 1280.0).max(h / 590.0);
    let r = DipRect::new(
        (w - 1280.0 * k) / 2.0,
        (h - 590.0 * k) / 2.0 - 130.0 * k,
        1280.0 * k,
        1280.0 * k,
    );
    for (path, light, night) in WAVES {
        p.shape(
            path,
            1280.0,
            r,
            Colour::rgb(if dark { night } else { light }),
        );
        p.icon(path, 1280.0, r, 3.0, Colour::rgb(0xFFFFFF).alpha(0.55));
    }
}

fn shot<V: View>(
    studio: &Studio,
    dir: &Path,
    name: &str,
    view: &V,
    dark: bool,
    dpi: u32,
    touch: Touch,
) {
    const ROOM: f32 = 36.0;
    let scale = Scale::from_dpi(dpi);
    let s = view.size();
    let full = PxSize::new(scale.px(s.w + 2.0 * ROOM), scale.px(s.h + 2.0 * ROOM));
    let mut wall = Dib::new(full).unwrap();
    studio
        .paint(&mut wall, scale, PxPoint::default(), |p| {
            wallpaper(p, s.w + 2.0 * ROOM, s.h + 2.0 * ROOM, dark)
        })
        .unwrap();
    let size = scale.size_px(s);
    let at = PxPoint::new(scale.px(ROOM), scale.px(ROOM));
    let all = PxRect::new(0, 0, full.w, full.h);
    let mut surface = Surface {
        pixels: wall.argb_mut(),
        size: full,
    };
    let behind = surface.copy(PxRect::new(at.x, at.y, size.w, size.h));
    let start = Instant::now();
    let mut face = Face::new(
        studio,
        view,
        Theme::pick(dark, wants_contrast()),
        scale,
        &behind,
    )
    .unwrap();
    let made = start.elapsed();
    let start = Instant::now();
    face.pour(studio, view, &behind).unwrap();
    let poured = start.elapsed();
    let start = Instant::now();
    face.draw(studio, view, touch).unwrap();
    println!(
        "{name}: made {made:.1?}, poured again {poured:.1?}, draw {:.1?}",
        start.elapsed()
    );
    let shadow = face.shadow().unwrap();
    let under = face.outer().offset(at.x, at.y).origin();
    surface.lay(shadow.argb(), shadow.size(), under, all, 1.0);
    let front = face.front().unwrap();
    surface.lay(front.argb(), size, at, all, 1.0);
    if name.starts_with("pin") {
        strip_on_pin(studio, &mut surface, size, at, dark, scale);
    }
    let picture =
        Picture::new(full, wall.argb().iter().map(|p| p | 0xff00_0000).collect()).unwrap();
    fs::write(
        dir.join(format!("{name}.png")),
        PngCodec.encode(&picture).unwrap(),
    )
    .unwrap();
}

/// The buttons of a pin, on the pin.
fn strip_on_pin(
    studio: &Studio,
    surface: &mut Surface,
    pin: PxSize,
    at: PxPoint,
    dark: bool,
    scale: Scale,
) {
    let view = Strip {
        percent: 100,
        can_shrink: true,
        can_grow: true,
        copied: dark,
    };
    let all = PxRect::new(0, 0, surface.size.w, surface.size.h);
    let place = Strip::place(PxRect::new(at.x, at.y, pin.w, pin.h), scale, all);
    let behind = surface.copy(place);
    let mut face = Face::new(
        studio,
        &view,
        Theme::pick(dark, wants_contrast()),
        scale,
        &behind,
    )
    .unwrap();
    let hover = Touch {
        hover: Some(1),
        ..Touch::default()
    };
    face.draw(studio, &view, hover).unwrap();
    let shadow = face.shadow().unwrap();
    let under = face.outer().offset(place.x, place.y).origin();
    surface.lay(shadow.argb(), shadow.size(), under, all, 1.0);
    let front = face.front().unwrap();
    surface.lay(front.argb(), place.size(), place.origin(), all, 1.0);
}

fn pins(studio: &Studio, dir: &Path) {
    let rest = Touch::default();
    for (name, dark, dpi, k) in [
        ("pin", false, 144, 1.0),
        ("pin-dark", true, 144, 1.0),
        ("pin-125", false, 120, 0.8),
        ("pin-small", false, 144, 0.3),
    ] {
        let scale = Scale::from_dpi(dpi);
        let picture = report(studio, scale, 616.0, 368.0);
        let size = picture.size();
        let part = |v: i32| (v as f32 * k) as i32;
        let shelf = Shelf::new(Rc::new(PngCodec), picture);
        let view = Pinned::new(shelf, PxSize::new(part(size.w), part(size.h)), scale);
        shot(studio, dir, name, &view, dark, dpi, rest);
    }
}

/// An open set: small, and with all of its pictures.
fn sets(studio: &Studio, dir: &Path) {
    let scale = Scale::from_dpi(144);
    let mut set = PictureSet::new();
    let shapes = [
        (400.0, 270.0),
        (616.0, 368.0),
        (616.0, 176.0),
        (320.0, 92.0),
    ];
    let pictures: Vec<_> = (0..9)
        .map(|i| {
            let (w, h) = shapes[i % shapes.len()];
            let picture = report(studio, scale, w, h);
            let size = fit(picture.size(), PxSize::new(284, 168));
            let thumb = Shelf::new(Rc::new(PngCodec), scaled(&picture, size).unwrap());
            (set.add(picture.size()).unwrap(), Some(thumb), None)
        })
        .collect();
    let touch = |hover| Touch {
        hover: Some(hover),
        ..Touch::default()
    };
    for (name, count, dark, dpi, copied) in [
        ("set-board", 4, false, 144, true),
        ("set-board-dark", 4, true, 144, true),
        ("set-board-125", 9, false, 120, true),
        ("set-board-again", 3, false, 144, false),
        ("set-board-one", 1, false, 144, true),
        ("set-board-empty", 0, false, 144, false),
    ] {
        let mut board = SetBoard::new("PrtScn".into());
        board.show(pictures.iter().take(count).cloned());
        board.is_copied = copied;
        board.steps = Switch::new(true);
        board.taken_out = (!copied).then_some(2);
        shot(studio, dir, name, &board, dark, dpi, touch(8));
        let top = pictures
            .get(count.max(1) - 1)
            .and_then(|(_, t, _)| t.clone());
        let bar = SetBar::new(top, count, copied, studio);
        let name = name.replace("board", "bar");
        shot(studio, dir, &name, &bar, dark, dpi, Touch::default());
    }
    // A low screen: the pictures give way and the main button stays on it.
    let mut board = SetBoard::new("PrtScn".into());
    board.show(pictures.iter().cloned());
    board.is_copied = true;
    board.set_room(460.0);
    shot(
        studio,
        dir,
        "set-board-low",
        &board,
        false,
        144,
        Touch::default(),
    );
    let mut board = SetBoard::new("Ctrl + Shift + S".into());
    board.show(pictures.iter().cloned());
    board.is_copied = true;
    board.joined = Switch::new(true);
    let by = DipPoint { x: 120.0, y: 60.0 };
    board.carry(pictures[0].0, by, DipPoint { x: 210.0, y: 210.0 });
    board.step(Instant::now() + Duration::from_secs(1), true);
    shot(
        studio,
        dir,
        "set-board-carry",
        &board,
        false,
        144,
        Touch::default(),
    );
}

/// The overlay over a wallpaper with two plain windows on it.
fn overlay_shots(studio: &Studio, dir: &Path) {
    let scale = Scale::from_dpi(144);
    let size = PxSize::new(1920, 1080);
    let mut desk = Dib::new(size).unwrap();
    studio
        .paint(&mut desk, scale, PxPoint::default(), |p| {
            wallpaper(p, 1280.0, 720.0, false);
            for r in [
                DipRect::new(72.0, 52.0, 640.0, 420.0),
                DipRect::new(792.0, 132.0, 400.0, 270.0),
            ] {
                p.fill(r, 8.0, Colour::rgb(0xFFFFFF));
                let line = DipRect::new(r.x + 32.0, r.y + 40.0, r.w - 64.0, 30.0);
                p.text(
                    "รายงานประจำเดือน",
                    line,
                    Type::medium(22.0),
                    Align::Left,
                    Colour::rgb(0x231F1D),
                );
                p.fill(line.offset(0.0, 60.0), 4.0, Colour::rgb(0xFFEDE3));
            }
        })
        .unwrap();
    let picture =
        Picture::new(size, desk.argb().iter().map(|p| p | 0xff00_0000).collect()).unwrap();
    let hole = PxRect::new(126, 144, 924, 552);
    let stills = [
        ("overlay", hole, Some(PxPoint::new(1049, 695)), Take::Seen),
        (
            "overlay-long",
            hole,
            Some(PxPoint::new(1049, 695)),
            Take::Long,
        ),
        (
            "overlay-button",
            hole,
            Some(PxPoint::new(640, 60)),
            Take::Seen,
        ),
        (
            "overlay-later",
            hole,
            Some(PxPoint::new(1193, 60)),
            Take::Seen,
        ),
        (
            "overlay-full",
            PxRect::new(0, 0, 1920, 1080),
            Some(PxPoint::new(1800, 1000)),
            Take::Seen,
        ),
        ("overlay-snip", hole, None, Take::Seen),
        (
            "overlay-video",
            hole,
            Some(PxPoint::new(1049, 695)),
            Take::Video,
        ),
    ];
    for (name, hole, pointer, take) in stills {
        let out = still(studio, &picture, hole, pointer, scale, take).unwrap();
        let out = Picture::new(size, out).unwrap();
        fs::write(
            dir.join(format!("{name}.png")),
            PngCodec.encode(&out).unwrap(),
        )
        .unwrap();
    }
    // Screens with little room keep the buttons and lose the rest.
    for (w, name) in [(1200, "overlay-narrow"), (840, "overlay-narrowest")] {
        let size = PxSize::new(w, 800);
        let white = Picture::new(size, vec![0xffff_ffff; size.area().unwrap()]).unwrap();
        let hole = PxRect::new(60, 150, 500, 250);
        let pointer = Some(PxPoint::new(300, 300));
        let out = still(studio, &white, hole, pointer, scale, Take::Long).unwrap();
        let out = Picture::new(size, out).unwrap();
        fs::write(
            dir.join(format!("{name}.png")),
            PngCodec.encode(&out).unwrap(),
        )
        .unwrap();
    }
}

/// A made-up report, as a picture.
fn setups(studio: &Studio, dir: &Path) {
    let page = |work, step, standing| SetupPage {
        work,
        step,
        version: "0.2.0",
        standing,
        folder: r"C:\Users\somebody\AppData\Local\Programs\SnapKub".to_owned(),
        desktop_icon: Switch::new(true),
        autostart: Switch::new(false),
        forgets: Switch::new(false),
    };
    let (put, take) = (Work::Install, Work::Uninstall);
    let nothing = || Standing::Nothing;
    for (name, page, dark) in [
        ("setup", page(put, Step::Ready, nothing()), false),
        ("setup-dark", page(put, Step::Ready, nothing()), true),
        ("setup-busy", page(put, Step::Busy, nothing()), false),
        (
            "setup-update",
            page(put, Step::Ready, Standing::Older("0.1.0".to_owned())),
            false,
        ),
        ("setup-waiting", page(put, Step::Waiting, nothing()), false),
        ("setup-done", page(put, Step::Done, nothing()), false),
        ("setup-done-dark", page(put, Step::Done, nothing()), true),
        (
            "setup-failed",
            page(put, Step::Failed(Reason::Refused), nothing()),
            false,
        ),
        ("remove", page(take, Step::Ready, nothing()), false),
        ("remove-done", page(take, Step::Done, nothing()), false),
        (
            "remove-left",
            page(take, Step::Failed(Reason::LeftOver), nothing()),
            false,
        ),
    ] {
        shot(studio, dir, name, &page, dark, 144, Touch::default());
    }
}

fn report(studio: &Studio, scale: Scale, w: f32, h: f32) -> Picture {
    let size = PxSize::new(scale.px(w), scale.px(h));
    let mut dib = Dib::new(size).unwrap();
    let ink = Colour::rgb(0x231F1D);
    studio
        .paint(&mut dib, scale, PxPoint::default(), |p| {
            p.fill(DipRect::new(0.0, 0.0, w, h), 0.0, Colour::rgb(0xFFFFFF));
            let line = |y: f32| DipRect::new(32.0, y, w - 64.0, 30.0);
            p.text(
                "รายงานประจำเดือน",
                line(30.0),
                Type::medium(22.0),
                Align::Left,
                ink,
            );
            for i in 0..6 {
                let y = 80.0 + i as f32 * 44.0;
                p.fill(line(y + 34.0).inset(14.6), 0.0, Colour::rgb(0xE6DFDA));
                let text = format!("สาขาที่ {} ยอดขาย {} บาท", i + 1, 12_500 + i * 870);
                p.text(&text, line(y), Type::regular(16.0), Align::Left, ink);
            }
        })
        .unwrap();
    Picture::new(size, dib.argb().iter().map(|p| p | 0xff00_0000).collect()).unwrap()
}

fn cards(studio: &Studio, dir: &Path) {
    for (tail, dark, dpi) in [("", false, 144), ("-dark", true, 144), ("-125", false, 120)] {
        let scale = Scale::from_dpi(dpi);
        let card = |picture: &Picture, screens, step, copied| {
            let what = Contents {
                picture,
                screens,
                step,
                copied,
            };
            Card::new(what, scale, studio).unwrap()
        };
        let long = report(studio, scale, 616.0, 2944.0);
        let mut first = card(&long, 8, None, Copied::Picture);
        first.left = 0.7;
        let rest = Touch::default();
        shot(
            studio,
            dir,
            &format!("card-long{tail}"),
            &first,
            dark,
            dpi,
            rest,
        );
        let mut later = card(&long, 8, Some(2), Copied::Set(2));
        shot(
            studio,
            dir,
            &format!("card-long-set{tail}"),
            &later,
            dark,
            dpi,
            rest,
        );
        later.warn(notice::SET_FULL, studio);
        shot(
            studio,
            dir,
            &format!("card-warning{tail}"),
            &later,
            dark,
            dpi,
            rest,
        );
        let picture = report(studio, scale, 616.0, 368.0);
        let mut alone = card(&picture, 1, None, Copied::Picture);
        alone.left = 0.7;
        let rest = Touch::default();
        shot(studio, dir, &format!("card{tail}"), &alone, dark, dpi, rest);
        let third = card(&picture, 1, Some(3), Copied::Set(3));
        shot(
            studio,
            dir,
            &format!("card-set{tail}"),
            &third,
            dark,
            dpi,
            rest,
        );
    }
    let scale = Scale::from_dpi(144);
    let card = |picture: &Picture, screens, step, copied| {
        let what = Contents {
            picture,
            screens,
            step,
            copied,
        };
        Card::new(what, scale, studio).unwrap()
    };
    let wide = report(studio, scale, 900.0, 60.0);
    let mut saved = card(&wide, 1, None, Copied::Picture);
    (saved.saved, saved.left) = (Some(1.0), 0.2);
    let hover = |i| Touch {
        hover: Some(i),
        ..Touch::default()
    };
    shot(studio, dir, "card-saved", &saved, false, 144, hover(2));
    let lost = card(&wide, 1, Some(2), Copied::No);
    shot(studio, dir, "card-lost", &lost, false, 144, hover(6));
    let touched = card(
        &report(studio, scale, 616.0, 368.0),
        1,
        None,
        Copied::Picture,
    );
    shot(studio, dir, "card-picture", &touched, false, 144, hover(5));
}

fn wants_contrast() -> bool {
    std::env::args()
        .nth(2)
        .is_some_and(|word| word == "contrast")
}

/// Draws some of the screens into a folder.
type Part = fn(&Studio, &Path);

fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let dir = Path::new(&dir);
    // One part is enough while only that is being worked on.
    let only = std::env::args().nth(2);
    let wants = |part: &str| only.as_deref().is_none_or(|only| only == part);
    fs::create_dir_all(dir).unwrap();
    let studio = Studio::new().unwrap();
    let menu = Menu {
        delay: Default::default(),
        hotkey: "PrtScn".into(),
        has_latest: true,
        is_recording: false,
    };
    let page = |snipping_tool, welcome| SettingsPage {
        hotkey: Hotkey::PRINT_SCREEN,
        key_state: if snipping_tool {
            KeyState::Taken(Hotkey::PRINT_SCREEN)
        } else {
            KeyState::Resting
        },
        snipping_tool,
        autostart: Switch::new(welcome),
        welcome,
        room: f32::INFINITY,
    };
    let rest = Touch::default();
    let busy = Touch {
        hover: Some(2),
        focus: Some(1),
        ..rest
    };
    for (tail, dark) in [("", false), ("-dark", true)] {
        shot(&studio, dir, &format!("menu{tail}"), &menu, dark, 144, rest);
        let recording = Menu {
            hotkey: menu.hotkey.clone(),
            is_recording: true,
            ..menu
        };
        let name = format!("menu-recording{tail}");
        shot(&studio, dir, &name, &recording, dark, 144, rest);
        for (name, mode, is_asking) in [
            ("start", Mode::ByHand, false),
            ("rolling", Mode::Rolling, false),
            ("stuck", Mode::Stuck, false),
            ("paused", Mode::Paused, false),
            ("by-hand", Mode::ByHand, false),
            ("behind", Mode::Behind, false),
            ("ask", Mode::Paused, true),
        ] {
            let panel = LongPanel {
                mode,
                screens: if name == "start" { 1 } else { 4 },
                is_asking,
            };
            let name = format!("long-{name}{tail}");
            shot(&studio, dir, &name, &panel, dark, 144, rest);
        }
        for (name, hotkey) in [("", "PrtScn"), ("-key", "Ctrl + Alt + Shift + ScrLk")] {
            let panel = CountdownPanel {
                all: 10,
                left: 10,
                hotkey: Some(hotkey.into()),
            };
            let name = format!("countdown{name}{tail}");
            shot(&studio, dir, &name, &panel, dark, 144, rest);
        }
        for (name, stage) in [
            ("ready", Stage::Ready(None)),
            ("trouble", Stage::Ready(Some(record::NO_MICROPHONE))),
            ("counting", Stage::Counting(3)),
            ("rolling", Stage::Rolling(83)),
            ("saving", Stage::Saving),
            (
                "done",
                Stage::Done {
                    seconds: 83,
                    note: None,
                    is_copied: true,
                },
            ),
            ("deleted", Stage::Deleted),
        ] {
            let panel = RecordPanel {
                stage,
                computer_sound: Switch::new(true),
                microphone: Switch::new(false),
                hotkey: Some("PrtScn".into()),
            };
            let name = format!("record-{name}{tail}");
            shot(&studio, dir, &name, &panel, dark, 144, rest);
        }
        shot(
            &studio,
            dir,
            &format!("settings{tail}"),
            &page(true, false),
            dark,
            144,
            rest,
        );
    }
    let farewell = Farewell { pins: 3 };
    shot(&studio, dir, "farewell", &farewell, false, 144, rest);
    shot(&studio, dir, "farewell-dark", &farewell, true, 144, rest);
    let parts: [(&str, Part); 8] = [
        ("setup", setups),
        ("overlay", overlay_shots),
        ("cards", cards),
        ("pins", pins),
        ("sets", sets),
        ("editors", editors::editors),
        ("texts", texts::texts),
        ("webs", webs::webs),
    ];
    for (part, draw) in parts {
        if wants(part) {
            draw(&studio, dir);
        }
    }
    // The longest words that the line next to the key has to hold.
    let mut taken = page(false, false);
    taken.key_state = KeyState::Taken("Ctrl + Alt + Shift + ScrLk".parse().unwrap());
    shot(&studio, dir, "settings-taken", &taken, false, 144, rest);
    for (name, state) in [
        ("settings-coming", KeyState::Coming),
        ("settings-came", KeyState::Came),
    ] {
        let mut page = page(true, false);
        page.key_state = state;
        shot(&studio, dir, name, &page, false, 144, rest);
    }
    let mut held = page(false, false);
    held.key_state = KeyState::StillHeld;
    shot(&studio, dir, "settings-held", &held, false, 144, rest);
    shot(&studio, dir, "menu-touched", &menu, false, 144, busy);
    shot(&studio, dir, "welcome", &page(true, true), false, 120, rest);
    let low = SettingsPage {
        room: 480.0,
        ..page(true, true)
    };
    shot(&studio, dir, "welcome-low", &low, false, 192, rest);
}

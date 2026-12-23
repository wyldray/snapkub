//! The panels for looking at a web page in several sizes, and a set of the pictures it gives.

use std::{
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use application::shelf::Shelf;
use domain::{
    geometry::{DipRect, PxPoint, PxSize, Scale},
    picture::Picture,
    picture_set::PictureSet,
    scaling::{fit, scaled},
    web::{Device, Lack, NoAddress, Trouble},
};
use platform::{codec::PngCodec, dib::Dib};
use ui::{
    address_panel::{AddressCommand, AddressPanel, AddressStage},
    inbox::KeyPress,
    painter::{Align, Studio, Type},
    panel::{Touch, View},
    set_board::SetBoard,
    sizes_panel::{SizesCommand, SizesPanel, SizesStage},
    theme::Colour,
};

use crate::shot;

const LOOKS: [(&str, bool, u32); 4] = [
    ("", false, 144),
    ("-dark", true, 144),
    ("-125", false, 120),
    ("-125-dark", true, 120),
];

pub fn webs(studio: &Studio, dir: &Path) {
    for look in LOOKS {
        addresses(studio, dir, look);
        sizes(studio, dir, look);
        board(studio, dir, look);
    }
}

/// The pointer or the keyboard on the button that does `command`.
fn on<V: View>(view: &V, command: V::Command) -> Option<usize> {
    view.controls().iter().position(|c| c.command == command)
}

fn addresses(studio: &Studio, dir: &Path, (tail, dark, dpi): (&str, bool, u32)) {
    const END: u16 = 0x23;
    const TAB: u16 = 0x09;
    let long = format!("https://example.com/{}?page=end", "shop/coffee/".repeat(12));
    let panel = |words: &str| AddressPanel::new(words, studio, Scale::from_dpi(dpi));
    let shot = |name: &str, panel: &AddressPanel, touch| {
        let name = format!("web-address-{name}{tail}");
        shot(studio, dir, &name, panel, dark, dpi, touch);
    };
    let key = |code| KeyPress {
        code,
        ..KeyPress::default()
    };
    let rest = Touch::default();
    shot("empty", &panel(""), rest);
    let mut typing = panel("localhost:3000");
    shot("selected", &typing, rest);
    typing.key(key(END), studio);
    shot("typed", &typing, rest);
    let mut scrolled = panel(&long);
    shot("long-selected", &scrolled, rest);
    scrolled.key(key(END), studio);
    shot("long", &scrolled, rest);

    typing.set_can_forget(true);
    let hover = Touch {
        hover: on(&typing, AddressCommand::Forget),
        ..rest
    };
    shot("forget", &typing, hover);
    typing.set_stage(AddressStage::Opening);
    shot("opening", &typing, rest);
    typing.set_can_forget(false);
    typing.set_stage(AddressStage::Forgotten);
    shot("forgotten", &typing, rest);
    for (name, why) in [
        ("empty", NoAddress::Empty),
        ("too-long", NoAddress::TooLong),
        ("not-web", NoAddress::NotWeb),
        ("unclear", NoAddress::Unclear),
    ] {
        typing.set_stage(AddressStage::Refused(why));
        shot(&format!("refused-{name}"), &typing, rest);
    }
    for trouble in [
        Trouble::NoBrowser,
        Trouble::Forbidden,
        Trouble::TooManyRights,
        Trouble::Offline,
        Trouble::NoSuchName,
        Trouble::NoAnswer,
        Trouble::NoSafeWay,
        Trouble::NoPage,
        Trouble::NoPicture,
        Trouble::Other,
    ] {
        typing.set_stage(AddressStage::Failed(trouble));
        shot(&format!("failed-{trouble:?}"), &typing, rest);
    }
    typing.key(key(TAB), studio);
    let focus = Touch {
        focus: on(&typing, AddressCommand::Open),
        ..rest
    };
    shot("focus", &typing, focus);
}

fn sizes(studio: &Studio, dir: &Path, (tail, dark, dpi): (&str, bool, u32)) {
    let shot = |name: &str, panel: &SizesPanel, touch| {
        let name = format!("web-sizes-{name}{tail}");
        shot(studio, dir, &name, panel, dark, dpi, touch);
    };
    let rest = Touch::default();
    let mut panel = SizesPanel::new(Device::Phone, Scale::from_dpi(dpi));
    shot("phone", &panel, rest);
    for (name, device, zoom) in [
        ("tablet", Device::Tablet, 1.0),
        ("tablet-shrunk", Device::Tablet, 0.7),
        ("desktop", Device::Desktop, 1.0),
        ("desktop-shrunk", Device::Desktop, 0.8),
    ] {
        panel.set_view(device, zoom);
        let touch = Touch {
            hover: on(&panel, SizesCommand::Show(Device::Phone)),
            focus: on(&panel, SizesCommand::Show(device)),
            ..rest
        };
        shot(name, &panel, touch);
    }
    panel.set_stage(SizesStage::Opening);
    shot("opening", &panel, rest);
    for (name, device, number, of, calm) in [
        ("capturing-one", Device::Phone, 1, 1, false),
        ("capturing", Device::Tablet, 2, 3, false),
        ("capturing-calm", Device::Desktop, 3, 3, true),
    ] {
        panel.set_stage(SizesStage::Looking);
        panel.set_stage(SizesStage::Capturing { device, number, of });
        panel.step(Instant::now() + Duration::from_millis(700), calm);
        shot(name, &panel, rest);
    }
    panel.set_stage(SizesStage::Failed(Trouble::NoAnswer));
    shot("failed", &panel, rest);
    let cut = SizesStage::Captured(Lack::new([], true));
    panel.set_stage(cut);
    shot("cut-short", &panel, rest);
    panel.set_unsafe(true);
    shot("cut-short-unsafe", &panel, rest);
    panel.set_stage(SizesStage::Looking);
    shot("unsafe", &panel, rest);
    panel.set_stage(SizesStage::Captured(Lack::new([Device::Tablet], true)));
    shot("missing-cut-unsafe", &panel, rest);
    panel.set_unsafe(false);
    let two = [Device::Tablet, Device::Desktop];
    panel.set_stage(SizesStage::Captured(Lack::new(two, false)));
    shot("two-missing", &panel, rest);
}

/// A made-up shop, `w` units wide and `h` high.
fn page(studio: &Studio, w: f32, h: f32) -> Picture {
    let size = PxSize::new(w as i32, h as i32);
    let mut dib = Dib::new(size).unwrap();
    let columns = (w / 300.0).max(1.0) as i32;
    studio
        .paint(&mut dib, Scale::ONE, PxPoint::default(), |p| {
            let part = |x, y, w, h, colour| {
                p.fill(DipRect::new(x, y, w, h), 0.0, Colour::rgb(colour));
            };
            part(0.0, 0.0, w, h, 0xFBFAF7);
            part(0.0, 60.0, w, 260.0, 0x1F5C4A);
            let title = DipRect::new(24.0, 110.0, w - 48.0, 60.0);
            let white = Colour::rgb(0xFFFFFF);
            p.text("กาแฟคั่วเอง", title, Type::medium(40.0), Align::Left, white);
            let step = (w - 24.0) / columns as f32;
            for i in 0..6 {
                let (x, y) = ((i % columns) as f32 * step, (i / columns) as f32 * 220.0);
                part(24.0 + x, 350.0 + y, step - 24.0, 190.0, 0xC9A178);
            }
        })
        .unwrap();
    Picture::new(size, dib.argb().iter().map(|p| p | 0xff00_0000).collect()).unwrap()
}

/// The set that a page in all sizes gives, and one with other pictures in it.
fn board(studio: &Studio, dir: &Path, (tail, dark, dpi): (&str, bool, u32)) {
    let mut set = PictureSet::new();
    let pages = [
        (page(studio, 390.0, 1700.0), Some(Device::Phone)),
        (page(studio, 820.0, 1180.0), Some(Device::Tablet)),
        (page(studio, 1440.0, 900.0), Some(Device::Desktop)),
        (page(studio, 900.0, 600.0), None),
    ];
    let pictures: Vec<_> = pages
        .into_iter()
        .map(|(picture, device)| {
            let size = fit(picture.size(), PxSize::new(284, 168));
            let thumb = Shelf::new(Rc::new(PngCodec), scaled(&picture, size).unwrap());
            (set.add(picture.size()).unwrap(), Some(thumb), device)
        })
        .collect();
    for (name, count) in [("three", 3), ("mixed", 4)] {
        let mut board = SetBoard::new("PrtScn".into());
        board.show(pictures.iter().take(count).cloned());
        board.is_copied = true;
        let name = format!("web-board-{name}{tail}");
        shot(studio, dir, &name, &board, dark, dpi, Touch::default());
    }
}

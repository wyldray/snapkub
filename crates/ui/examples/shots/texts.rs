//! The panel with the text of a picture, in every state, and how long its preview takes.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use application::ports::{TextLine, TextReading};
use domain::{
    geometry::{DipRect, PxPoint, PxRect, PxSize, Scale},
    motion,
    picture::Picture,
};
use platform::dib::Dib;
use ui::{
    inbox::KeyPress,
    painter::{Align, Studio, Type},
    panel::{Face, Hand, Touch, View},
    text_panel::{TextCommand as Command, TextPanel},
    theme::{Colour, Theme},
};

use crate::shot;

const REST: Touch = Touch {
    hover: None,
    pressed: None,
    down: 0.0,
    focus: None,
};
/// The bill of the design: words, where they are, how large, and what else is on that line.
const BILL: [(&str, &str, f32, f32); 6] = [
    ("เบเกอรี่บ้านสวน", "", 22.0, 26.0),
    ("ติดต่อคุณมะลิ", "", 70.0, 15.0),
    ("ครัวซองต์เนยสด 12 ชิ้น", "540 บาท", 124.0, 17.0),
    ("เค้กส้มหน้านิ่ม 2 ปอนด์", "780 บาท", 181.0, 17.0),
    ("ค่าจัดส่งในเมือง", "80 บาท", 238.0, 17.0),
    ("รวมทั้งหมด", "1,400 บาท", 298.0, 21.0),
];

struct Found {
    scale: Scale,
    picture: Picture,
    reading: TextReading,
}

/// Draws lines of text on a sheet and says where they are, as a reader would.
fn sheet(
    studio: &Studio,
    scale: Scale,
    (w, h): (f32, f32),
    lines: &[(String, DipRect, f32)],
) -> Found {
    let size = PxSize::new(scale.px(w), scale.px(h));
    let mut dib = Dib::new(size).unwrap();
    studio
        .paint(&mut dib, scale, PxPoint::default(), |p| {
            let all = DipRect::new(0.0, 0.0, w, h);
            p.fill(all, 0.0, Colour::rgb(0xFFFFFF));
            for (text, r, size) in lines {
                let ink = Colour::rgb(0x231F1D);
                p.text(text, *r, Type::regular(*size), Align::Left, ink);
            }
        })
        .unwrap();
    let pixels = dib.argb().iter().map(|p| p | 0xff00_0000).collect();
    let lines = lines.iter().map(|(text, r, _)| TextLine {
        place: scale.rect_px(*r),
        text: text.clone(),
    });
    Found {
        scale,
        picture: Picture::new(size, pixels).unwrap(),
        reading: TextReading {
            lines: lines.collect(),
            is_partial: false,
        },
    }
}

fn bill(studio: &Studio, scale: Scale) -> Found {
    let mut lines = Vec::new();
    for (left, right, y, size) in BILL {
        let style = Type::regular(size);
        let h = size * 1.4;
        let w = studio.measure(left, style);
        lines.push((left.to_owned(), DipRect::new(20.0, y, w, h), size));
        if !right.is_empty() {
            let w = studio.measure(right, style);
            let place = DipRect::new(596.0 - w, y, w, h);
            lines.push((right.to_owned(), place, size));
        }
    }
    sheet(studio, scale, (616.0, 368.0), &lines)
}

/// A whole screen full of small words, as a capture of a web page is.
fn crowded(studio: &Studio, scale: Scale) -> Found {
    const WORDS: [&str; 7] = [
        "สรุปยอดขายรายวัน",
        "ของทุกสาขา",
        "total 12,500 บาท",
        "ดูรายละเอียดได้ที่",
        "https://example.com",
        "ส่งภายในวันศุกร์",
        "ขอบคุณครับ",
    ];
    let lines: Vec<_> = (0..38)
        .map(|i| {
            let words = WORDS.iter().cycle().skip(i * 3).take(3 + i * 5 % 9);
            let text = words.copied().collect::<Vec<_>>().join(" ");
            let w = studio.measure(&text, Type::regular(14.0)).min(1180.0);
            let y = 20.0 + i as f32 * 18.0;
            (text, DipRect::new(30.0, y, w, 17.0), 14.0)
        })
        .collect();
    sheet(studio, scale, (1280.0, 720.0), &lines)
}

impl Found {
    fn panel(&self) -> TextPanel {
        TextPanel::new(&self.picture, self.scale)
    }

    fn read(&self, is_partial: bool) -> TextPanel {
        let mut panel = self.panel();
        panel.show(&TextReading {
            is_partial,
            ..self.reading.clone()
        });
        settle(&mut panel);
        panel
    }
}

fn after(time: Duration) -> Instant {
    Instant::now() + time
}

/// Everything that moves is where it belongs.
fn settle(panel: &mut TextPanel) {
    panel.step(after(Duration::from_secs(1)), true, true);
}

/// A spot on a line that is in sight.
fn on_line(panel: &TextPanel, line: i32, x: f32, scale: Scale) -> PxPoint {
    let list = panel.canvas().unwrap();
    PxPoint::new(
        list.x + scale.px(x),
        list.y + scale.px(38.0 * line as f32 + 19.0),
    )
}

fn key(code: u16, ctrl: bool, shift: bool) -> KeyPress {
    KeyPress {
        code,
        ctrl,
        shift,
        ..KeyPress::default()
    }
}

pub fn texts(studio: &Studio, dir: &Path) {
    const END: u16 = 0x23;
    for (tail, dark, dpi) in [
        ("-125", false, 120),
        ("-125-dark", true, 120),
        ("", false, 144),
        ("-dark", true, 144),
    ] {
        let scale = Scale::from_dpi(dpi);
        let shot = |name: &str, panel: &TextPanel, touch| {
            shot(
                studio,
                dir,
                &format!("text-{name}{tail}"),
                panel,
                dark,
                dpi,
                touch,
            );
        };
        let (bill, crowded) = (bill(studio, scale), crowded(studio, scale));

        let mut panel = bill.panel();
        panel.step(after(motion::SCAN.duration().mul_f32(0.45)), false, true);
        shot("reading", &panel, REST);
        panel.step(Instant::now(), true, true);
        shot("reading-calm", &panel, REST);

        let mut panel = bill.panel();
        panel.show(&bill.reading);
        panel.step(after(Duration::from_millis(110)), false, true);
        shot("arriving", &panel, REST);
        settle(&mut panel);
        shot("read", &panel, REST);
        let hand = on_line(&panel, 2, 90.0, scale);
        panel.hand(Hand::Over, hand, false, studio);
        panel.set_copied(true);
        shot("copied", &panel, REST);

        // One line has the caret and a selection, and the pointer is on another.
        panel.hand(Hand::Down, hand, false, studio);
        panel.hand(Hand::Up, hand, false, studio);
        panel.key(key(0x27, true, true), studio);
        panel.hand(Hand::Over, on_line(&panel, 4, 90.0, scale), false, studio);
        shot("typing", &panel, REST);

        shot("partial", &bill.read(true), REST);
        shot("crowded", &crowded.read(false), REST);
        let mut panel = crowded.read(true);
        panel.choose(Command::Lines, studio);
        panel.key(key(END, true, false), studio);
        settle(&mut panel);
        shot("crowded-end", &panel, REST);

        let mut panel = bill.panel();
        panel.show(&TextReading::default());
        shot("nothing", &panel, REST);
        panel.fail();
        shot("failed", &panel, REST);
        let focus = Touch {
            focus: Some(0),
            ..REST
        };
        shot("failed-focus", &panel, focus);
    }
    odd_ones(studio, dir);
    crowds(studio, dir);
}

/// Lines that nobody would write, and a picture of a strange shape.
fn odd_ones(studio: &Studio, dir: &Path) {
    let scale = Scale::from_dpi(144);
    let piled = format!("ก{}ข", "\u{E49}\u{E34}".repeat(60));
    let odd = [
        "กี่ ฎุ ฐู ญฺ ปี่ ฝึ้ ที่นี่ น้ำ".to_owned(),
        piled,
        "\u{202E}กลับด้าน abc\u{7}\r\nline two\ttab".to_owned(),
        "שלום עולם مرحبا بالعالم 12".to_owned(),
        "漢字とカナ 한국어 👨\u{200D}👩\u{200D}👧 👍🏽 fi ffi".to_owned(),
        "W".repeat(5_000),
    ];
    let lines = odd.iter().enumerate().map(|(i, text)| TextLine {
        place: PxRect::new(40, 30 + i as i32 * 330, 110, 60),
        text: text.clone(),
    });
    let tall = PxSize::new(200, 2000);
    let picture = Picture::new(tall, vec![0xfff4_f4f4; 400_000]).unwrap();
    let mut panel = TextPanel::new(&picture, scale);
    panel.show(&TextReading {
        lines: lines.collect(),
        is_partial: false,
    });
    settle(&mut panel);
    shot(studio, dir, "text-odd", &panel, false, 144, REST);
    panel.set_room(400.0);
    panel.hand(Hand::Down, on_line(&panel, 1, 40.0, scale), false, studio);
    shot(studio, dir, "text-low", &panel, true, 144, REST);
    panel.key(key(0x24, true, false), studio);
    for _ in 0..8 {
        panel.key(key(0x41, true, false), studio);
        panel.type_words("", studio);
        panel.key(key(0x28, false, false), studio);
    }
    settle(&mut panel);
    shot(studio, dir, "text-emptied", &panel, false, 144, REST);
}

/// As many lines as there can be, and how long it takes to draw the boxes around them.
fn crowds(studio: &Studio, dir: &Path) {
    const SIZE: PxSize = PxSize::new(3840, 2160);
    let pixels = vec![0xffff_ffff; SIZE.area().unwrap()];
    let picture = Picture::new(SIZE, pixels).unwrap();
    let text = "ยอดขาย 12,500 บาท และข้อความที่ยาวเกินกว่าช่องนี้จะใส่พอ";
    let columns = |count: i32| {
        let step = SIZE.h * 3 / count;
        let place = move |i| PxRect::new(60 + i % 3 * 1240, i / 3 * step, 1100, step.min(60));
        (0..count).map(place).collect::<Vec<_>>()
    };
    let piled = vec![PxRect::new(0, 0, 9_000, 9_000); 3_000];
    let tall = (0..3_000).map(|i| PxRect::new(i, 0, 60, 2_000)).collect();
    for (name, places) in [
        ("none", Vec::new()),
        ("200", columns(200)),
        ("500", columns(500)),
        ("501", columns(501)),
        ("3000", columns(3_000)),
        ("piled", piled),
        ("tall", tall),
    ] {
        let lines = places.iter().enumerate().map(|(i, place)| TextLine {
            place: *place,
            text: format!("{i} {text}"),
        });
        let reading = TextReading {
            lines: lines.collect(),
            is_partial: false,
        };
        for dpi in [120, 144, 288] {
            let mut panel = TextPanel::new(&picture, Scale::from_dpi(dpi));
            let start = Instant::now();
            panel.show(&reading);
            let shown = start.elapsed();
            settle(&mut panel);
            let dressed = time_to_dress(studio, &panel, dpi);
            println!("{name} lines at {dpi}: shown after {shown:.1?}, dressed in {dressed:.1?}");
            if dpi == 144 {
                let name = format!("text-crowd-{name}");
                shot(studio, dir, &name, &panel, false, dpi, REST);
            }
        }
    }
}

/// The preview with its boxes, the best of a few times.
fn time_to_dress(studio: &Studio, panel: &TextPanel, dpi: u32) -> Duration {
    let scale = Scale::from_dpi(dpi);
    let behind = vec![0xffff_ffff; scale.size_px(panel.size()).area().unwrap()];
    let mut face = Face::new(studio, panel, Theme::LIGHT, scale, &behind).unwrap();
    let times = (0..7).map(|_| {
        let start = Instant::now();
        face.dress(studio, panel);
        start.elapsed()
    });
    times.min().unwrap()
}

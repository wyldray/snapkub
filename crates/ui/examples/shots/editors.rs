//! The editor, as people use it: every state comes from presses and keys, as in the window.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use application::edit::{Editing, Tool};
use domain::{
    document::{Badge, Bend, Figure, Head, Icon, LineStyle, LineWidth, Swatch},
    geometry::{DipPoint, DipRect, PxPoint, PxSize, Scale},
    picture::Picture,
};
use platform::dib::Dib;
use ui::{
    editor::{Done, Editor, EditorCommand as Command, Home},
    face::Face,
    painter::{Align, Studio, Type},
    panel::{Hand, Touch, View},
    strings::notice,
    theme::{Colour, Theme},
};

use crate::{report, shot};

/// How large the picture is that people draw on, in design units.
const PIECE: (f32, f32) = (616.0, 368.0);

struct Desk<'a> {
    studio: &'a Studio,
    editor: Editor,
    scale: Scale,
}

impl<'a> Desk<'a> {
    fn new(studio: &'a Studio, (w, h): (f32, f32), home: Home, dpi: u32, free: PxSize) -> Self {
        let picture = report(studio, Scale::from_dpi(dpi), w, h);
        Self::with(studio, picture, home, dpi, free)
    }

    fn with(studio: &'a Studio, picture: Picture, home: Home, dpi: u32, free: PxSize) -> Self {
        let scale = Scale::from_dpi(dpi);
        let editing = Editing::new(picture, scale.factor());
        Self {
            studio,
            editor: Editor::new(editing, home, scale, free),
            scale,
        }
    }

    /// Turns the wheel down by so many notches and waits until the picture rests.
    fn scroll(&mut self, notches: f32) {
        self.editor.turn_wheel(-notches);
        self.settle();
    }

    fn settle(&mut self) {
        let late = Instant::now() + Duration::from_secs(1);
        self.editor.step(late, false, true);
    }

    fn choose(&mut self, command: Command) {
        self.editor.choose(command, self.studio);
    }

    /// A spot on the picture, in design units from its corner.
    fn at(&self, (x, y): (f32, f32)) -> PxPoint {
        let sheet = self.editor.sheet_place();
        PxPoint::new(sheet.x + self.scale.px(x), sheet.y + self.scale.px(y))
    }

    fn hand(&mut self, what: Hand, at: (f32, f32)) {
        let at = self.at(at);
        self.editor.hand(what, at, false, self.studio);
    }

    fn drag(&mut self, tool: Tool, colour: Swatch, stops: &[(f32, f32)]) {
        self.hold(tool, colour, stops);
        self.hand(Hand::Up, *stops.last().unwrap());
    }

    fn hold(&mut self, tool: Tool, colour: Swatch, stops: &[(f32, f32)]) {
        self.choose(Command::Tool(tool));
        self.choose(Command::Colour(colour));
        self.hand(Hand::Down, stops[0]);
        for stop in stops {
            self.hand(Hand::Drag, *stop);
        }
    }

    /// Everything that can be put on a picture.
    fn fill(&mut self) {
        let ring: Vec<_> = (0..=24)
            .map(|i| {
                let turn = i as f32 / 24.0 * std::f32::consts::TAU;
                (150.0 + 58.0 * turn.cos(), 262.0 + 30.0 * turn.sin())
            })
            .collect();
        self.drag(Tool::Pen, Swatch::Orange, &ring);
        let heading = [(26.0, 26.0), (218.0, 64.0)];
        self.drag(Tool::Highlighter, Swatch::Yellow, &heading);
        self.drag(
            Tool::Arrow,
            Swatch::Orange,
            &[(430.0, 300.0), (330.0, 180.0)],
        );
        self.drag(
            Tool::Figure,
            Swatch::Black,
            &[(360.0, 100.0), (560.0, 160.0)],
        );
        self.drag(Tool::Cover, Swatch::Black, &[(60.0, 120.0), (220.0, 150.0)]);
        self.drag(Tool::Step, Swatch::Orange, &[(380.0, 230.0)]);
        self.drag(Tool::Step, Swatch::Blue, &[(420.0, 230.0)]);
        self.write((400.0, 320.0), "กดตรงนี้ก่อน", Swatch::Black);
        self.editor.finish_writing(self.studio);
    }

    fn write(&mut self, at: (f32, f32), words: &str, colour: Swatch) {
        self.drag(Tool::Text, colour, &[at]);
        self.editor.type_words(words, self.studio);
    }
}

/// Letters of every size, a warning, and what the small buttons look like on a small screen.
fn letter_shots(studio: &Studio, dir: &Path, free: PxSize, rest: Touch) {
    let mut desk = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    for (i, steps) in [0, 3, 6].into_iter().enumerate() {
        desk.write((40.0, 60.0 + 100.0 * i as f32), "กดตรงนี้", Swatch::Blue);
        for _ in 0..steps {
            desk.choose(Command::Larger);
        }
        desk.editor.finish_writing(studio);
        for _ in 0..steps {
            desk.editor.escape();
            desk.choose(Command::Smaller);
        }
    }
    desk.hand(Hand::Down, (80.0, 250.0));
    desk.hand(Hand::Drag, (200.0, 270.0));
    desk.hand(Hand::Up, (200.0, 270.0));
    shot(
        studio,
        dir,
        "editor-letters",
        &desk.editor,
        false,
        144,
        rest,
    );
    desk.editor.warn(notice::TOO_MANY_PICTURES);
    for (name, dark) in [("editor-warning", false), ("editor-warning-dark", true)] {
        shot(studio, dir, name, &desk.editor, dark, 144, rest);
    }
    let small = PxSize::new(1920, 984);
    for (name, tool) in [
        ("editor-small-text", Tool::Text),
        ("editor-small-steps", Tool::Step),
    ] {
        let mut desk = Desk::new(studio, PIECE, Home::Clipboard, 192, small);
        desk.choose(Command::Tool(tool));
        desk.choose(Command::Filled);
        shot(studio, dir, name, &desk.editor, false, 192, rest);
    }
}

/// A photo that people put on their picture.
fn landscape(studio: &Studio, scale: Scale) -> Picture {
    let (w, h) = (420.0, 280.0);
    let mut dib = Dib::new(PxSize::new(scale.px(w), scale.px(h))).unwrap();
    studio
        .paint(&mut dib, scale, PxPoint::default(), |p| {
            p.fill(DipRect::new(0.0, 0.0, w, h), 0.0, Colour::rgb(0x9FD3F0));
            p.fill(
                DipRect::new(300.0, 34.0, 60.0, 60.0),
                30.0,
                Colour::rgb(0xFFD75E),
            );
            let hill = |x: f32, y: f32, colour| {
                let corners = [(x - 210.0, h), (x, y), (x + 210.0, h)];
                let corners = corners.map(|(x, y)| DipPoint { x, y });
                p.polygon(&corners, None, Colour::rgb(colour));
            };
            hill(130.0, 90.0, 0x6FA67A);
            hill(290.0, 130.0, 0x4C8A63);
            p.fill(
                DipRect::new(0.0, 236.0, w, 44.0),
                0.0,
                Colour::rgb(0x2F6B4F),
            );
        })
        .unwrap();
    Picture::new(dib.size(), dib.argb().to_vec()).unwrap()
}

pub fn editors(studio: &Studio, dir: &Path) {
    let free = PxSize::new(2560, 1368);
    let rest = Touch::default();
    for (name, dark, dpi) in [
        ("editor", false, 144),
        ("editor-dark", true, 144),
        ("editor-125", false, 120),
    ] {
        let mut desk = Desk::new(studio, PIECE, Home::Clipboard, dpi, free);
        desk.fill();
        desk.choose(Command::Tool(Tool::Arrow));
        shot(studio, dir, name, &desk.editor, dark, dpi, rest);
    }

    let mut desk = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    desk.fill();
    desk.choose(Command::Tool(Tool::Cover));
    shot(studio, dir, "editor-find", &desk.editor, false, 144, rest);
    desk.editor.show_finding(true);
    shot(studio, dir, "editor-finding", &desk.editor, true, 144, rest);
    desk.editor.show_finding(false);
    desk.editor.warn(notice::covered(3));
    shot(studio, dir, "editor-found", &desk.editor, false, 144, rest);

    let mut desk = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    desk.fill();
    desk.choose(Command::Backdrop);
    desk.settle();
    shot(
        studio,
        dir,
        "editor-backdrop",
        &desk.editor,
        false,
        144,
        rest,
    );
    desk.choose(Command::Close);
    let keep = Touch {
        focus: desk.editor.controls().len().checked_sub(1),
        ..rest
    };
    shot(studio, dir, "editor-ask", &desk.editor, false, 144, keep);
    desk.editor.expect(Home::Clipboard, true);
    shot(
        studio,
        dir,
        "editor-ask-ends",
        &desk.editor,
        false,
        144,
        keep,
    );
    desk.editor.expect(Home::Clipboard, false);
    shot(
        studio,
        dir,
        "editor-ask-dark",
        &desk.editor,
        true,
        144,
        rest,
    );

    let mut desk = Desk::new(studio, PIECE, Home::Set, 144, free);
    desk.drag(
        Tool::Arrow,
        Swatch::Orange,
        &[(430.0, 300.0), (330.0, 180.0)],
    );
    desk.hand(Hand::Over, (330.0, 180.0));
    shot(studio, dir, "editor-grips", &desk.editor, false, 144, rest);
    desk.write((60.0, 200.0), "", Swatch::Orange);
    shot(studio, dir, "editor-type", &desk.editor, false, 144, rest);
    desk.editor.type_words("กดตรงนี้ก่อน", studio);
    desk.choose(Command::Fonts);
    let mut badges = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    let pulls = [(0.0, 0.0), (-40.0, -40.0), (40.0, -40.0), (40.0, 0.0)];
    for (i, badge) in Badge::ALL.into_iter().chain(Badge::ALL).enumerate() {
        badges.choose(Command::Tool(Tool::Step));
        badges.choose(Command::Badge(badge));
        let at = (60.0 + 68.0 * (i % 8) as f32, 120.0 + 110.0 * (i / 8) as f32);
        let (dx, dy) = pulls[if i < 8 { 0 } else { i % 4 }];
        let colour = Swatch::ALL[i % 6];
        badges.drag(Tool::Step, colour, &[at, (at.0 + dx, at.1 + dy)]);
    }
    badges.choose(Command::Badge(Badge::Drop));
    for (name, dark) in [("editor-badges", false), ("editor-badges-dark", true)] {
        shot(studio, dir, name, &badges.editor, dark, 144, rest);
    }

    let mut figures = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    for (i, figure) in Figure::ALL.into_iter().chain(Figure::ALL).enumerate() {
        figures.choose(Command::Tool(Tool::Figure));
        if i == 8 {
            figures.choose(Command::Filled);
        }
        figures.choose(Command::Figure(figure));
        let (x, y) = (30.0 + 70.0 * (i % 8) as f32, 110.0 + 110.0 * (i / 8) as f32);
        let colour = Swatch::ALL[[0, 2, 3, 4, 5][i % 5]];
        figures.drag(Tool::Figure, colour, &[(x, y), (x + 54.0, y + 54.0)]);
    }
    for (name, dark) in [("editor-figures", false), ("editor-figures-dark", true)] {
        shot(studio, dir, name, &figures.editor, dark, 144, rest);
    }

    line_shots(studio, dir, free, rest);
    letter_shots(studio, dir, free, rest);

    let mut icons = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    for (i, icon) in Icon::all().enumerate() {
        icons.choose(Command::Tool(Tool::Icon));
        icons.choose(Command::Icon(icon));
        let at = (70.0 + 80.0 * (i % 7) as f32, 40.0 + 68.0 * (i / 7) as f32);
        let colour = Swatch::ALL[[0, 3, 4, 5][i % 4]];
        icons.drag(Tool::Icon, colour, &[at]);
    }
    shot(studio, dir, "editor-icons", &icons.editor, false, 144, rest);
    icons.choose(Command::Icons);
    for (name, dark) in [("editor-icon-grid", false), ("editor-icon-grid-dark", true)] {
        shot(studio, dir, name, &icons.editor, dark, 144, rest);
    }

    let mut placed = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    placed.choose(Command::Tool(Tool::Picture));
    shot(
        studio,
        dir,
        "editor-no-picture",
        &placed.editor,
        false,
        144,
        rest,
    );
    let scale = placed.scale;
    placed.editor.place(landscape(studio, scale), studio);
    for (name, dark) in [("editor-picture", false), ("editor-picture-dark", true)] {
        shot(studio, dir, name, &placed.editor, dark, 144, rest);
    }
    placed.choose(Command::Tool(Tool::Picture));
    shot(
        studio,
        dir,
        "editor-pictures",
        &placed.editor,
        false,
        144,
        rest,
    );

    for (name, dark) in [("editor-fonts", false), ("editor-fonts-dark", true)] {
        shot(studio, dir, name, &desk.editor, dark, 144, rest);
    }
    desk.editor.type_words("เลือกชื่อไฟล์ก่อนบันทึก", studio);
    desk.choose(Command::Colour(Swatch::White));
    shot(studio, dir, "editor-typed", &desk.editor, false, 144, rest);
    let _ = desk.editor.finish_writing(studio);
    desk.hand(Hand::Over, (90.0, 195.0));
    shot(studio, dir, "editor-words", &desk.editor, false, 144, rest);

    let mut desk = Desk::new(studio, PIECE, Home::Pin, 144, free);
    desk.fill();
    desk.hold(Tool::Crop, Swatch::Orange, &[(30.0, 40.0), (500.0, 280.0)]);
    shot(studio, dir, "editor-crop", &desk.editor, false, 144, rest);
    desk.hand(Hand::Up, (500.0, 280.0));
    desk.settle();
    desk.editor.show_done(Done::Saved, desk.editor.revision());
    shot(studio, dir, "editor-cropped", &desk.editor, true, 144, rest);

    // A whole screen, and a small one.
    let mut desk = Desk::new(studio, (1706.0, 960.0), Home::Clipboard, 144, free);
    desk.fill();
    shot(studio, dir, "editor-full", &desk.editor, false, 144, rest);
    let small = PxSize::new(1366, 708);
    let mut desk = Desk::new(studio, (900.0, 500.0), Home::Clipboard, 120, small);
    desk.fill();
    shot(studio, dir, "editor-small", &desk.editor, false, 120, rest);
    // A small capture in a window that fills the screen, and back.
    for (name, dark) in [("editor-fills", false), ("editor-fills-dark", true)] {
        let mut desk = Desk::new(studio, (300.0, 180.0), Home::Clipboard, 144, free);
        desk.choose(Command::FillScreen);
        desk.drag(Tool::Arrow, Swatch::Orange, &[(40.0, 130.0), (190.0, 60.0)]);
        desk.settle();
        shot(studio, dir, name, &desk.editor, dark, 144, rest);
    }
    let dense = PxSize::new(1920, 984);
    let mut desk = Desk::new(studio, (40.0, 16.0), Home::Clipboard, 192, dense);
    desk.choose(Command::Tool(Tool::Figure));
    shot(studio, dir, "editor-tiny", &desk.editor, true, 192, rest);

    long_shots(studio, dir, free, rest);
}

/// A page that was captured while it scrolled by: a row every so often, with its number.
fn long_page(studio: &Studio, size: PxSize) -> Picture {
    const ROW: i32 = 60;
    let mut dib = Dib::new(size).unwrap();
    let w = size.w as f32;
    studio
        .paint(&mut dib, Scale::ONE, PxPoint::default(), |p| {
            let all = DipRect::new(0.0, 0.0, w, size.h as f32);
            p.fill(all, 0.0, Colour::rgb(0xFFFFFF));
            for row in 0..size.h / ROW {
                let y = (row * ROW) as f32;
                if row % 10 == 0 {
                    let heading = DipRect::new(0.0, y, w, ROW as f32);
                    p.fill(heading, 0.0, Colour::rgb(0xDCE9F5));
                }
                let dot = DipPoint {
                    x: 52.0,
                    y: y + 30.0,
                };
                p.dot(dot, 14.0, Colour::rgb(0x2F6B4F));
                let line = DipRect::new(90.0, y, w - 120.0, ROW as f32);
                let text = format!("แถวที่ {} ยอดขาย {} บาท", row + 1, 12_500 + row * 87);
                let ink = Colour::rgb(0x231F1D);
                p.text(&text, line, Type::regular(26.0), Align::Left, ink);
            }
        })
        .unwrap();
    Picture::new(size, dib.argb().iter().map(|p| p | 0xff00_0000).collect()).unwrap()
}

fn long_shots(studio: &Studio, dir: &Path, free: PxSize, rest: Touch) {
    let page = long_page(studio, PxSize::new(1200, 20_000));
    let mut desk = Desk::with(studio, page.clone(), Home::Clipboard, 144, free);
    for (name, notches) in [("top", 0.0), ("middle", 40.0), ("end", 999.0)] {
        desk.scroll(notches);
        for (tail, dark) in [("", false), ("-dark", true)] {
            let name = format!("editor-long-{name}{tail}");
            shot(studio, dir, &name, &desk.editor, dark, 144, rest);
        }
    }

    // Marks that go out of sight at both edges, and one that begins where it was scrolled away.
    let mut desk = Desk::with(studio, page.clone(), Home::Clipboard, 144, free);
    desk.scroll(30.0);
    let h = desk.editor.sheet_place().h as f32 / desk.scale.factor();
    desk.drag(
        Tool::Highlighter,
        Swatch::Yellow,
        &[(60.0, 1.0), (420.0, 60.0)],
    );
    let wave = (0..50).map(|i| {
        let x = i as f32 * 5.0;
        (500.0 + x, h - 30.0 + 26.0 * (x / 20.0).sin())
    });
    desk.drag(Tool::Pen, Swatch::Orange, &wave.collect::<Vec<_>>());
    desk.drag(Tool::Step, Swatch::Blue, &[(60.0, h - 10.0)]);
    desk.drag(Tool::Cover, Swatch::Black, &[(60.0, 200.0), (300.0, 240.0)]);
    desk.write((200.0, h - 60.0), "แถวนี้ผิด", Swatch::Black);
    desk.editor.finish_writing(studio);
    desk.hold(
        Tool::Figure,
        Swatch::Orange,
        &[(420.0, 300.0), (700.0, h - 5.0)],
    );
    desk.scroll(1.5);
    desk.hand(Hand::Up, (700.0, h - 5.0));
    desk.choose(Command::Tool(Tool::Arrow));
    desk.drag(
        Tool::Arrow,
        Swatch::Orange,
        &[(330.0, 420.0), (170.0, -60.0)],
    );
    for (name, dark) in [
        ("editor-long-marks", false),
        ("editor-long-marks-dark", true),
    ] {
        shot(studio, dir, name, &desk.editor, dark, 144, rest);
    }
    desk.scroll(2.0);
    shot(
        studio,
        dir,
        "editor-long-marks-on",
        &desk.editor,
        false,
        144,
        rest,
    );

    desk.write((240.0, 300.0), "ตรวจยอดของแถวนี้", Swatch::Orange);
    shot(
        studio,
        dir,
        "editor-long-type",
        &desk.editor,
        false,
        144,
        rest,
    );
    desk.scroll(2.3);
    shot(
        studio,
        dir,
        "editor-long-type-edge",
        &desk.editor,
        true,
        144,
        rest,
    );
    desk.editor.finish_writing(studio);

    desk.hold(
        Tool::Crop,
        Swatch::Orange,
        &[(60.0, 400.0), (700.0, h - 100.0)],
    );
    desk.scroll(4.0);
    shot(
        studio,
        dir,
        "editor-long-crop",
        &desk.editor,
        false,
        144,
        rest,
    );
    desk.hand(Hand::Lost, (0.0, 0.0));
    // One end of the arrow is out of sight, and the other can be taken hold of.
    desk.scroll(-999.0);
    desk.drag(
        Tool::Arrow,
        Swatch::Blue,
        &[(120.0, 40.0), (560.0, h - 90.0)],
    );
    desk.scroll(0.6);
    desk.hand(Hand::Over, (560.0, h - 162.0));
    shot(
        studio,
        dir,
        "editor-long-grips",
        &desk.editor,
        false,
        144,
        rest,
    );
    desk.scroll(999.0);
    desk.choose(Command::Backdrop);
    shot(
        studio,
        dir,
        "editor-long-backdrop",
        &desk.editor,
        true,
        144,
        rest,
    );

    // One that is wider than the window, so that every row of it is scaled.
    let wide = long_page(studio, PxSize::new(2500, 20_000));
    let small = PxSize::new(1920, 1040);
    let mut desk = Desk::with(studio, wide.clone(), Home::Clipboard, 96, small);
    desk.scroll(20.0);
    shot(
        studio,
        dir,
        "editor-long-wide",
        &desk.editor,
        false,
        96,
        rest,
    );

    let sizes = [
        ("1200 x 20000", page, free, 144),
        ("2500 x 20000, scaled", wide, small, 96),
    ];
    for (name, page, free, dpi) in sizes {
        let mut desk = Desk::with(studio, page, Home::Clipboard, dpi, free);
        scroll_times(studio, &mut desk, name, dpi);
        // Three marks on every view.
        for _ in 0..30 {
            desk.scroll(4.0);
            desk.drag(Tool::Step, Swatch::Blue, &[(60.0, 200.0)]);
            let pull = [(400.0, 300.0), (200.0, 120.0)];
            desk.drag(Tool::Arrow, Swatch::Orange, &pull);
            desk.write((200.0, 400.0), "แถวนี้ผิด", Swatch::Black);
            desk.editor.finish_writing(studio);
        }
        scroll_times(studio, &mut desk, &format!("{name}, with 90 marks"), dpi);
        desk.choose(Command::Backdrop);
        let name = format!("{name}, with 90 marks and a backdrop");
        scroll_times(studio, &mut desk, &name, dpi);
    }
}

/// How long it takes from a turn of the wheel until the new look is there, as the window does it.
fn scroll_times(studio: &Studio, desk: &mut Desk, name: &str, dpi: u32) {
    let (scale, rest) = (Scale::from_dpi(dpi), Touch::default());
    desk.scroll(-999.0);
    let mut face = Face::new(studio, &desk.editor, Theme::LIGHT, scale, &[]).unwrap();
    face.draw(studio, &desk.editor, rest).unwrap();
    let mut times: Vec<Duration> = (0..100)
        .map(|_| {
            let start = Instant::now();
            desk.scroll(1.0);
            if desk.editor.needs_dress() {
                face.dress(studio, &desk.editor);
            }
            face.draw(studio, &desk.editor, rest).unwrap();
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "scroll step of {name}: {:.1?} as a rule, {:.1?} at most",
        times[times.len() / 2],
        times[times.len() - 1]
    );
}

/// Every style, every head on every way, and widths from one end to the other.
fn line_shots(studio: &Studio, dir: &Path, free: PxSize, rest: Touch) {
    let colours = [Swatch::Orange, Swatch::Blue, Swatch::Green, Swatch::Black];
    let colour = |i: usize| colours[i % colours.len()];
    let mut styles = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    for (i, style) in LineStyle::ALL.into_iter().enumerate() {
        let y = 26.0 + 46.0 * i as f32;
        styles.choose(Command::Style(style));
        let wave = |step: u8| {
            let x = f32::from(step) * 4.0;
            (470.0 + x, y + 10.0 * (x / 18.0).sin())
        };
        let scribble: Vec<(f32, f32)> = (0..30).map(wave).collect();
        styles.drag(Tool::Pen, colour(i), &scribble);
        styles.drag(Tool::Arrow, colour(i), &[(20.0, y), (190.0, y)]);
        let figures = [Figure::Round, Figure::Ellipse, Figure::Star];
        for (figure, x) in figures.into_iter().zip([220.0, 310.0, 395.0]) {
            styles.choose(Command::Tool(Tool::Figure));
            styles.choose(Command::Figure(figure));
            let corners = [(x, y - 17.0), (x + 66.0, y + 17.0)];
            styles.drag(Tool::Figure, colour(i), &corners);
        }
    }
    styles.choose(Command::Tool(Tool::Pen));
    styles.choose(Command::Style(LineStyle::DashDot));
    styles.choose(Command::Lines);

    let mut arrows = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    for (row, bend) in Bend::ALL.into_iter().enumerate() {
        for (column, head) in Head::ALL.into_iter().enumerate() {
            arrows.choose(Command::Bend(bend));
            arrows.choose(Command::Head(head));
            let (x, y) = (18.0 + 74.0 * column as f32, 70.0 + 92.0 * row as f32);
            let ends = [(x, y), (x + 50.0, y - 46.0)];
            arrows.drag(Tool::Arrow, colour(column), &ends);
        }
    }
    let mut widths = Desk::new(studio, PIECE, Home::Clipboard, 144, free);
    widths.choose(Command::Head(Head::Solid));
    let mut y = 12.0;
    for units in [1.0, 2.0, 3.0, 4.0, 6.0, 9.0, 14.0, 22.0] {
        widths.choose(Command::Width(LineWidth::nearest(units)));
        y += 14.0 + 1.5 * units;
        widths.drag(Tool::Arrow, Swatch::Blue, &[(30.0, y), (330.0, y)]);
        widths.choose(Command::Tool(Tool::Icon));
        widths.choose(Command::Icon(Icon::Warning));
        widths.drag(Tool::Icon, Swatch::Orange, &[(400.0, y)]);
        y += 14.0 + 1.5 * units;
    }
    for desk in [&mut arrows, &mut widths] {
        desk.choose(Command::Tool(Tool::Arrow));
        desk.choose(Command::Lines);
    }
    for (name, desk) in [
        ("editor-lines", &styles),
        ("editor-arrows", &arrows),
        ("editor-widths", &widths),
    ] {
        shot(studio, dir, name, &desk.editor, false, 144, rest);
        shot(
            studio,
            dir,
            &format!("{name}-dark"),
            &desk.editor,
            true,
            144,
            rest,
        );
    }
}

use application::ports::TextLine;

use super::*;
use crate::{
    face::{Face, Touch},
    heard::{assert_named, named, names, scene_of},
    text_field::PAD,
    voice::{Key, Scene},
};

const TAB: u16 = 0x09;
const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;
const PAGE_DOWN: u16 = 0x22;
const END: u16 = 0x23;
const HOME: u16 = 0x24;
const LEFT: u16 = 0x25;
const UP: u16 = 0x26;
const RIGHT: u16 = 0x27;
const DOWN: u16 = 0x28;
const A: u16 = 0x41;
const C: u16 = 0x43;
const V: u16 = 0x56;
const X: u16 = 0x58;

const SCALE: f32 = 1.5;
const PICTURE: PxSize = PxSize::new(600, 400);

struct Desk {
    studio: Studio,
    panel: TextPanel,
}

fn line(text: &str, place: PxRect) -> TextLine {
    TextLine {
        place,
        text: text.to_owned(),
    }
}

fn read(lines: Vec<TextLine>, is_partial: bool) -> TextReading {
    TextReading { lines, is_partial }
}

impl Desk {
    /// Still reading.
    fn new() -> Self {
        let pixels = vec![0xFFFF_FFFF; PICTURE.area().unwrap()];
        let picture = Picture::new(PICTURE, pixels).unwrap();
        Self {
            studio: Studio::new().unwrap(),
            panel: TextPanel::new(&picture, Scale::from_dpi(144)),
        }
    }

    /// With these lines one below the other, and nothing moves any more.
    fn with(texts: &[&str]) -> Self {
        let mut desk = Self::new();
        let place = |i: usize| PxRect::new(20, 10 + 30 * i as i32, 200, 20);
        let lines = texts.iter().enumerate();
        let lines = lines.map(|(i, text)| line(text, place(i))).collect();
        desk.panel.show(&read(lines, false));
        desk.settle();
        desk
    }

    fn many(count: usize) -> Self {
        let texts: Vec<String> = (0..count).map(|i| format!("line {i}")).collect();
        Self::with(&texts.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Long enough for everything to arrive.
    fn settle(&mut self) {
        let late = Instant::now() + Duration::from_secs(1);
        self.panel.step(late, false, false);
    }

    /// In pixels, `x` design units into a line that is in sight.
    fn spot(&self, row: usize, x: f32) -> PxPoint {
        let list = self.panel.list();
        let y = list.y + (row as f32 + 0.5) * ROW;
        PxPoint::new(((list.x + x) * SCALE) as i32, (y * SCALE) as i32)
    }

    fn hand(&mut self, what: Hand, (row, x): (usize, f32)) -> Change {
        let at = self.spot(row, x);
        self.panel.hand(what, at, false, &self.studio)
    }

    fn click(&mut self, at: (usize, f32)) {
        self.hand(Hand::Over, at);
        self.hand(Hand::Down, at);
        self.hand(Hand::Up, at);
    }

    fn press(&mut self, code: u16) -> Option<Want> {
        self.press_with(code, false, false)
    }

    fn ctrl(&mut self, code: u16) -> Option<Want> {
        self.press_with(code, true, false)
    }

    fn press_with(&mut self, code: u16, ctrl: bool, shift: bool) -> Option<Want> {
        let key = KeyPress {
            code,
            ctrl,
            shift,
            ..KeyPress::default()
        };
        let want = self.panel.key(key, &self.studio);
        self.settle();
        want
    }

    fn write(&mut self, words: &str) {
        self.panel.type_words(words, &self.studio);
    }

    fn texts(&self) -> Vec<String> {
        let all = self.panel.all_text();
        all.split("\r\n").map(str::to_owned).collect()
    }

    fn page(&self) -> &Page {
        self.panel.page().unwrap()
    }

    fn caret_row(&self) -> Option<usize> {
        self.page().touched()[1]
    }

    /// The line that is the first one people see.
    fn first_row(&mut self) -> usize {
        self.hand(Hand::Over, (0, 5.0));
        let [hovered, caret] = self.page().touched();
        self.hand(Hand::Away, (0, 5.0));
        hovered.or(caret).unwrap()
    }

    fn commands(&self) -> Vec<(TextCommand, Kind)> {
        let controls = self.panel.controls();
        controls.iter().map(|c| (c.command, c.kind)).collect()
    }

    /// The whole panel, drawn without a window.
    fn draw(&self) -> Picture {
        let scale = Scale::from_dpi(144);
        let size = scale.size_px(self.panel.size());
        let behind = vec![0xFFFF_FFFF; size.area().unwrap()];
        let (studio, view) = (&self.studio, &self.panel);
        let mut face = Face::new(studio, view, Theme::LIGHT, scale, &behind).unwrap();
        face.draw(studio, view, Touch::default()).unwrap();
        let front = face.front().unwrap();
        Picture::new(front.size(), front.argb().to_vec()).unwrap()
    }
}

// What the panel shows

#[test]
fn heights_match_the_design() {
    for (count, height) in [(1, 330.0), (3, 406.0), (6, 520.0), (7, 520.0), (90, 520.0)] {
        assert_eq!(Desk::many(count).panel.size().h, height, "{count} lines");
    }
    let mut desk = Desk::new();
    desk.panel.show(&TextReading::default());
    assert_eq!(desk.panel.size(), DipSize::new(420.0, 296.0));
}

#[test]
fn the_panel_never_grows_when_the_lines_come() {
    let waiting = Desk::new().panel.size().h;
    assert_eq!(waiting, 520.0);
    for (count, is_partial) in [(0, false), (1, true), (6, false), (6, true), (90, true)] {
        let mut desk = Desk::new();
        let lines = vec![line("x", PxRect::new(0, 0, 9, 9)); count];
        desk.panel.show(&read(lines, is_partial));
        assert!(desk.panel.size().h <= waiting, "{count} lines");
        desk.panel.fail();
        assert!(desk.panel.size().h <= waiting);
        desk.panel.read_again();
        assert_eq!(desk.panel.size().h, waiting);
    }
}

#[test]
fn the_list_gives_way_to_the_height_the_screen_leaves() {
    let mut desk = Desk::many(90);
    // 1080p at 200%, 768 lines at 125%, and a screen far too low.
    for (room, rows) in [(492.0, 5.0), (566.0, 6.0), (340.0, 1.0), (100.0, 1.0)] {
        desk.panel.set_room(room);
        assert_eq!(desk.page().list().h, rows * ROW, "room {room}");
        let main = desk.panel.main_place();
        assert_eq!(main.bottom() + SIDE, desk.panel.size().h);
    }
    // The last line is still within reach, and a taller list goes back to where it belongs.
    desk.click((0, 20.0));
    desk.ctrl(END);
    assert_eq!(desk.first_row(), 89);
    desk.panel.set_room(f32::NAN);
    desk.panel.set_room(f32::INFINITY);
    desk.settle();
    assert_eq!(desk.first_row(), 84);
}

#[test]
fn every_state_has_the_buttons_it_needs() {
    use TextCommand::{Close, CopyAll, Lines, TryAgain};
    let mut desk = Desk::new();
    assert_eq!(desk.commands(), [(Close, Kind::Plain)]);
    desk.panel.fail();
    let failed = [(TryAgain, Kind::Main), (Close, Kind::Plain)];
    assert_eq!(desk.commands(), failed);
    assert_eq!(
        desk.panel.choose(TryAgain, &desk.studio),
        Some(Want::TryAgain)
    );
    desk.panel.read_again();
    assert_eq!(desk.commands(), [(Close, Kind::Plain)]);
    desk.panel.show(&TextReading::default());
    assert_eq!(desk.commands(), [(Close, Kind::Plain)]);
    assert_eq!(desk.panel.choose(Close, &desk.studio), Some(Want::Close));
    let mut desk = Desk::with(&["one"]);
    let mut all = [
        (Lines, Kind::Bare),
        (CopyAll, Kind::Main),
        (Close, Kind::Plain),
    ];
    assert_eq!(desk.commands(), all);
    // With nothing left there is nothing to copy, and the clipboard keeps what it has.
    desk.click((0, 20.0));
    desk.ctrl(A);
    desk.write("");
    all[1].1 = Kind::Off;
    assert_eq!(desk.commands(), all);
    assert_eq!(desk.panel.choose(CopyAll, &desk.studio), None);
    assert_eq!(desk.ctrl(C), None);
}

#[test]
fn nothing_found_is_not_the_same_as_a_part_that_could_not_be_read() {
    let mut desk = Desk::new();
    let blank = || vec![line(" \u{202E}\u{7}\n", PxRect::new(0, 0, 9, 9))];
    desk.panel.show(&read(blank(), false));
    assert!(matches!(desk.panel.state, State::Nothing));
    desk.panel.show(&read(blank(), true));
    assert!(matches!(desk.panel.state, State::Failed));
}

// The text

#[test]
fn all_lines_are_copied_except_the_ones_people_emptied() {
    let mut desk = Desk::with(&["หนึ่ง", "สอง", "สาม"]);
    assert_eq!(desk.panel.all_text(), "หนึ่ง\r\nสอง\r\nสาม");
    desk.click((1, 20.0));
    desk.ctrl(A);
    desk.write(" ");
    assert_eq!(desk.panel.all_text(), "หนึ่ง\r\nสาม");
    assert!(Desk::new().panel.all_text().is_empty());
}

#[test]
fn text_from_a_picture_is_cleaned_like_typed_text() {
    let desk = Desk::with(&["a\u{202E}b\u{7}c\r\nd", "\u{FEFF}", "กด\u{200B}ปุ่ม"]);
    assert_eq!(desk.texts(), ["abc  d", "กด\u{200B}ปุ่ม"]);
}

#[test]
fn a_very_long_line_goes_on_in_the_next_one_and_loses_nothing() {
    let long = "ที่นี่ ".repeat(1_000);
    let desk = Desk::with(&[&long, "end"]);
    let texts = desk.texts();
    assert_eq!(texts.len(), 5);
    assert_eq!(texts[..4].concat(), long);
    assert!(texts.iter().all(|t| t.chars().count() <= MOST_TYPED));
    // No letter was cut apart.
    assert!(texts[..4].iter().all(|t| t.starts_with(['ท', 'น', ' '])));
    // One letter with far too many marks.
    let piled = format!("ก{}", "\u{E49}".repeat(5_000));
    let desk = Desk::with(&[&piled]);
    assert_eq!(desk.texts().concat(), piled);
}

#[test]
fn more_text_than_anyone_can_use_is_left_out_and_people_are_told() {
    let place = PxRect::new(0, 0, 9, 9);
    let mut desk = Desk::new();
    desk.panel.show(&read(vec![line("x", place); 3_000], false));
    assert_eq!((desk.page().len(), desk.page().is_partial), (3_000, false));
    desk.panel.show(&read(vec![line("x", place); 3_001], false));
    assert_eq!((desk.page().len(), desk.page().is_partial), (3_000, true));
    let long = line(&"x".repeat(150_000), place);
    desk.panel.show(&read(vec![long.clone(), long], false));
    let kept = desk.panel.all_text().replace("\r\n", "");
    assert_eq!((kept.len(), desk.page().is_partial), (200_000, true));
}

#[test]
fn the_button_says_copied_until_the_text_or_the_clipboard_changes() {
    let mut desk = Desk::with(&["one two", "three"]);
    let is_copied = |desk: &Desk| desk.page().is_copied;
    assert_eq!(
        desk.panel.choose(TextCommand::CopyAll, &desk.studio),
        Some(Want::CopyAll)
    );
    assert!(!is_copied(&desk));
    desk.panel.set_copied(true);
    // Looking around changes nothing.
    desk.click((0, 20.0));
    desk.press(DOWN);
    desk.ctrl(A);
    assert!(is_copied(&desk));
    desk.write("3");
    assert!(!is_copied(&desk));
    desk.panel.set_copied(true);
    desk.press(0x08);
    assert!(!is_copied(&desk));
    // A part of the text takes the place of all of it on the clipboard.
    desk.write("3");
    desk.panel.set_copied(true);
    desk.ctrl(A);
    desk.ctrl(C);
    assert!(!is_copied(&desk));
}

// Keys

#[test]
fn a_click_puts_the_caret_there_and_only_then_people_type() {
    let mut desk = Desk::with(&["one", "two", "three"]);
    assert!(!desk.panel.is_typing());
    desk.write("lost");
    desk.click((1, PAD));
    assert!(desk.panel.is_typing());
    desk.write("ก");
    assert_eq!(desk.texts(), ["one", "กtwo", "three"]);
    desk.click((2, 300.0));
    desk.write("!");
    assert_eq!(desk.texts(), ["one", "กtwo", "three!"]);
    assert_eq!(
        desk.press(TAB),
        Some(Want::Focus(TextCommand::CopyAll)),
        "the keyboard goes on to the button"
    );
    assert!(!desk.panel.is_typing());
    // Back with Tab it is where it was.
    desk.panel.choose(TextCommand::Lines, &desk.studio);
    assert_eq!(desk.caret_row(), Some(2));
    let back = desk.press_with(TAB, false, true);
    assert_eq!(back, Some(Want::Focus(TextCommand::Close)));
}

#[test]
fn up_and_down_keep_to_the_column() {
    let mut desk = Desk::with(&["aaaaaaaaaa", "a", "aaaaaaaaaa"]);
    desk.click((0, PAD));
    for _ in 0..5 {
        desk.press(RIGHT);
    }
    desk.press(DOWN);
    desk.press(ENTER);
    desk.write("|");
    assert_eq!(desk.texts()[2], "aaaaa|aaaaa");
    // At the last line there is nowhere to go.
    desk.press(DOWN);
    assert_eq!(desk.caret_row(), Some(2));
    desk.press(UP);
    desk.press(UP);
    desk.press(UP);
    assert_eq!(desk.caret_row(), Some(0));
    // The caret stood behind the thin "|", which is nearer to five letters than to six.
    let width = |text| desk.studio.measure(text, Type::regular(16.0));
    assert!(width("|") < width("a") / 2.0);
    desk.write("|");
    assert_eq!(desk.texts()[0], "aaaaa|aaaaa");
}

#[test]
fn far_away_lines_are_one_key_away() {
    let mut desk = Desk::many(3_000);
    desk.panel.choose(TextCommand::Lines, &desk.studio);
    assert_eq!(desk.caret_row(), Some(0));
    desk.press(PAGE_DOWN);
    assert_eq!(desk.caret_row(), Some(6));
    desk.ctrl(END);
    desk.write("!");
    assert_eq!(desk.texts()[2_999], "line 2999!");
    assert_eq!(desk.first_row(), 2_994);
    desk.ctrl(HOME);
    desk.write("!");
    assert_eq!(desk.texts()[0], "!line 0");
    assert_eq!(desk.first_row(), 0);
}

#[test]
fn copying_takes_what_is_selected_or_else_everything() {
    let mut desk = Desk::with(&["one two"]);
    assert_eq!(desk.ctrl(C), Some(Want::CopyAll));
    desk.click((0, 300.0));
    assert_eq!(desk.ctrl(C), Some(Want::CopyAll));
    desk.press_with(LEFT, true, true);
    let words = |cut| Want::CopyWords {
        words: "two".to_owned(),
        cut,
    };
    assert_eq!(desk.ctrl(C), Some(words(false)));
    assert_eq!(desk.ctrl(X), Some(words(true)));
    // They go once they are on the clipboard.
    assert_eq!(desk.texts(), ["one two"]);
    desk.write("");
    assert_eq!(desk.texts(), ["one "]);
    assert_eq!(desk.ctrl(V), Some(Want::PasteWords));
    desk.write("a\r\nb");
    assert_eq!(desk.texts(), ["one a  b"]);
    // A key that is held down copies once.
    let held = KeyPress {
        code: C,
        ctrl: true,
        repeat: true,
        ..KeyPress::default()
    };
    assert_eq!(desk.panel.key(held, &desk.studio), None);
    // Out of the line first, so that nobody loses what they corrected with one key.
    assert_eq!(desk.press(ESC), None);
    assert_eq!(desk.texts(), ["one a  b"]);
    assert_eq!(desk.press(ESC), Some(Want::Close));
}

#[test]
fn a_drag_selects_and_shift_selects_up_to_the_click() {
    let mut desk = Desk::with(&["one two", "three"]);
    desk.hand(Hand::Down, (0, PAD));
    desk.hand(Hand::Drag, (1, 380.0));
    desk.hand(Hand::Up, (1, 380.0));
    // Only within the line where it began.
    let all = |words: &str| Want::CopyWords {
        words: words.to_owned(),
        cut: false,
    };
    assert_eq!(desk.ctrl(C), Some(all("one two")));
    desk.click((1, PAD));
    let end = desk.spot(1, 380.0);
    desk.panel.hand(Hand::Down, end, true, &desk.studio);
    desk.panel.hand(Hand::Lost, end, false, &desk.studio);
    assert_eq!(desk.ctrl(C), Some(all("three")));
}

// Scrolling and the pointer

#[test]
fn the_wheel_stops_at_both_ends() {
    let mut desk = Desk::many(20);
    let turn = |desk: &mut Desk, notches| {
        desk.panel.turn_wheel(notches);
        desk.settle();
        desk.first_row()
    };
    assert_eq!(turn(&mut desk, -1.0), 3);
    assert_eq!(turn(&mut desk, -90.0), 14);
    assert_eq!(turn(&mut desk, 1.0), 11);
    assert_eq!(turn(&mut desk, 90.0), 0);
    assert_eq!(turn(&mut Desk::many(4), -5.0), 0);
}

#[test]
fn the_line_with_the_caret_comes_back_into_sight() {
    let mut desk = Desk::many(50);
    desk.click((0, 20.0));
    for _ in 0..6 {
        desk.press(DOWN);
    }
    assert_eq!((desk.caret_row(), desk.first_row()), (Some(6), 1));
    desk.panel.turn_wheel(-9.0);
    desk.settle();
    assert_eq!(desk.first_row(), 28);
    desk.write("x");
    desk.settle();
    assert_eq!(desk.first_row(), 6);
}

#[test]
fn another_line_lights_up_when_the_list_moves_under_the_pointer() {
    let mut desk = Desk::many(50);
    let list = desk.panel.lines_part();
    let both = || Change::Parts(vec![list, desk.panel.scale.rect_px(MAT)]);
    let both = both();
    assert_eq!(desk.hand(Hand::Over, (2, 40.0)), both);
    assert_eq!(desk.hand(Hand::Over, (2, 41.0)), Change::Nothing);
    assert_eq!(desk.page().touched(), [Some(2), None]);
    desk.panel.turn_wheel(-1.0);
    let late = Instant::now() + Duration::from_secs(1);
    assert_eq!(desk.panel.step(late, false, true), (both, Next::Wait));
    assert_eq!(desk.page().touched(), [Some(5), None]);
    let spot = desk.spot(2, 40.0);
    assert_eq!(desk.panel.cursor(spot), Cursor::Text);
    assert_eq!(desk.panel.cursor(PxPoint::new(60, 60)), Cursor::Arrow);
    desk.hand(Hand::Away, (2, 40.0));
    assert_eq!(desk.page().touched(), [None, None]);
}

// The preview

#[test]
fn boxes_lie_on_the_words_whatever_the_reader_says() {
    const FAR: i32 = i32::MAX;
    let desk = Desk::new();
    let sheet = desk.panel.scale.rect_dip(desk.panel.sheet());
    // In the middle, as far as whole pixels allow.
    assert!((sheet.centre().x - MAT.centre().x).abs() <= 1.0 / SCALE);
    let on = |x, y, w, h| desk.panel.on_preview(PxRect::new(x, y, w, h));
    // A quarter of the picture, also when it is given from its other corner.
    let quarter = on(300, 200, 300, 200).unwrap();
    assert!((quarter.x - sheet.centre().x).abs() < 0.01);
    assert!((quarter.bottom() - sheet.bottom()).abs() < 0.01);
    assert_eq!(on(600, 400, -300, -200), Some(quarter));
    // What sticks out is cut off.
    for all in [
        on(0, 0, FAR, FAR),
        on(-FAR, -FAR, FAR, FAR).or(on(-9, -9, FAR, FAR)),
        on(FAR, FAR, i32::MIN, i32::MIN),
    ] {
        let all = all.unwrap();
        assert!((all.w - sheet.w).abs() < 0.01 && (all.h - sheet.h).abs() < 0.01);
    }
    for nowhere in [
        on(10, 10, 0, 5),
        on(10, 10, 5, 0),
        on(600, 0, 50, 50),
        on(FAR, FAR, FAR, FAR),
        on(i32::MIN, i32::MIN, -1, -1),
        on(i32::MIN, 0, i32::MIN, 10),
    ] {
        assert_eq!(nowhere, None);
    }
}

#[test]
fn every_state_can_be_drawn_with_any_places_and_texts() {
    const FAR: i32 = i32::MAX;
    let mut desk = Desk::new();
    desk.panel.step(Instant::now(), false, true);
    desk.draw();
    let lines: Vec<TextLine> = [
        PxRect::new(-FAR, -FAR, FAR, FAR),
        PxRect::new(FAR, FAR, FAR, FAR),
        PxRect::new(i32::MIN, 0, i32::MIN, i32::MIN),
        PxRect::new(590, 390, -50, -50),
        PxRect::default(),
        PxRect::new(0, 0, 1, 1),
        PxRect::new(0, 0, FAR, FAR),
    ]
    .iter()
    .map(|place| line("שלום 👨\u{200D}👩\u{200D}👧 ﷽ ก\u{E49}\u{E49}", *place))
    .collect();
    for count in [1, 6, 3_000] {
        let lines = lines.iter().cloned().cycle().take(count).collect();
        desk.panel.show(&read(lines, true));
        desk.draw();
        desk.click((0, 60.0));
        desk.settle();
        desk.draw();
    }
    desk.panel.fail();
    desk.draw();
    // The least picture there is.
    let dot = Picture::new(PxSize::new(1, 1), vec![0xFF00_0000]).unwrap();
    desk.panel = TextPanel::new(&dot, Scale::from_dpi(480));
    desk.draw();
}

#[test]
fn no_text_leaves_its_row() {
    let piled = format!("ก{}", "\u{E49}\u{E34}".repeat(300));
    let around = |text: &str| {
        let desk = Desk::with(&["above", text, "below"]);
        let row = desk
            .panel
            .scale
            .rect_px(DipRect::new(SIDE, LIST_TOP + ROW, INNER, ROW));
        let picture = desk.draw();
        let is_outside = |(i, _): &(usize, &u32)| {
            let (x, y) = (*i as i32 % picture.size().w, *i as i32 / picture.size().w);
            !row.contains(PxPoint::new(x, y))
        };
        let pixels = picture.argb().iter().enumerate().filter(is_outside);
        pixels.map(|(_, p)| *p).collect::<Vec<u32>>()
    };
    let plain = around("ก");
    for text in [piled, "W".repeat(1_900), "กลับ ".repeat(300)] {
        assert!(
            around(&text) == plain,
            "{} characters",
            text.chars().count()
        );
    }
}

#[test]
fn the_preview_is_drawn_again_only_when_it_changes() {
    let mut desk = Desk::with(&["one", "two"]);
    assert!(desk.panel.needs_dress());
    desk.draw();
    assert!(!desk.panel.needs_dress());
    desk.click((0, 20.0));
    desk.write("x");
    desk.panel.set_copied(true);
    assert!(!desk.panel.needs_dress());
    desk.panel.rescale(Scale::ONE);
    assert!(desk.panel.needs_dress());
    desk.panel.read_again();
    desk.draw();
    desk.panel.fail();
    assert!(desk.panel.needs_dress());
}

// Motion

#[test]
fn the_line_passes_over_the_picture_and_back_until_the_text_is_there() {
    let ms = Duration::from_millis;
    assert_eq!(scan_at(ms(0)), 0.0);
    assert!((scan_at(ms(350)) - 0.5).abs() < 0.01);
    assert!(scan_at(ms(60)) < 0.05 && scan_at(ms(640)) > 0.95);
    assert!(scan_at(ms(699)) > 0.99 && scan_at(ms(701)) > 0.99);
    assert!((scan_at(ms(900)) - scan_at(ms(500))).abs() < 0.001);
    assert!(scan_at(ms(1_399)) < 0.01);
    let mut desk = Desk::new();
    let now = Instant::now() + ms(300);
    let mat = vec![desk.panel.scale.rect_px(MAT)];
    let (change, next) = desk.panel.step(now, false, true);
    assert_eq!((change, next), (Change::Parts(mat.clone()), Next::Frame));
    // It goes when people turn animations off, and then nothing moves.
    let (change, next) = desk.panel.step(now, true, true);
    assert_eq!((change, next), (Change::Parts(mat), Next::Wait));
    let (change, next) = desk.panel.step(now + ms(100), true, true);
    assert_eq!((change, next), (Change::Nothing, Next::Wait));
}

#[test]
fn lines_come_in_one_after_another_and_are_soon_there() {
    let mut desk = Desk::new();
    let lines = vec![line("x", PxRect::new(0, 0, 9, 9)); 20];
    desk.panel.show(&read(lines, false));
    let start = Instant::now();
    let parts = Change::Parts(vec![desk.panel.lines_part()]);
    let (change, next) = desk
        .panel
        .step(start + Duration::from_millis(60), false, true);
    assert_eq!((change, next), (parts.clone(), Next::Frame));
    let (change, next) = desk.panel.step(start + motion::LINES_ARRIVE, false, true);
    assert_eq!((change, next), (parts, Next::Wait));
    let (change, next) = desk.panel.step(start + motion::LINES_ARRIVE, false, true);
    assert_eq!((change, next), (Change::Nothing, Next::Wait));
}

#[test]
fn nothing_wakes_the_app_while_nothing_moves() {
    let now = Instant::now() + Duration::from_secs(3);
    let mut desk = Desk::many(50);
    let still = (Change::Nothing, Next::Wait);
    assert_eq!(desk.panel.step(now, false, true), still);
    desk.click((0, 20.0));
    // Only the caret blinks, and only while the window has the keyboard.
    let (_, next) = desk.panel.step(now, false, true);
    assert!(matches!(next, Next::WaitFor(wait) if wait <= motion::CARET));
    desk.panel.step(now, false, false);
    assert_eq!(desk.panel.step(now, false, false), still);
    desk.panel.show(&TextReading::default());
    assert_eq!(desk.panel.step(now, false, true), still);
    desk.panel.fail();
    assert_eq!(desk.panel.step(now, false, true), still);
}

#[test]
fn what_is_printed_never_shows_the_words() {
    let want = Want::CopyWords {
        words: "ลับ secret".to_owned(),
        cut: true,
    };
    let wish = crate::text_field::Wish::Copy {
        words: "ลับ secret".to_owned(),
        cut: true,
    };
    let from_editor = crate::editor::Want::CopyWords {
        words: "ลับ secret".to_owned(),
        cut: true,
    };
    let line = domain::typing::Line::new("ลับ secret", 100);
    for shown in [
        format!("{want:?}"),
        format!("{wish:?}"),
        format!("{from_editor:?}"),
        format!("{line:?}"),
    ] {
        assert!(shown.contains("10 characters"), "{shown}");
        assert!(!shown.contains("secret") && !shown.contains("ลับ"));
    }
}

// For people who hear the panel

/// The things of a scene that are lines, with the number of the line and of all lines.
fn told_lines(scene: &Scene) -> Vec<(usize, usize)> {
    scene.things.iter().filter_map(|t| t.line).collect()
}

#[test]
fn every_state_of_the_panel_names_what_it_shows_and_tells_how_the_reading_ended() {
    let place = PxRect::new(0, 0, 9, 9);
    let ready = |lines: usize| vec![words::ready(lines)];

    let mut desk = Desk::new();
    let scene = assert_named(&desk.panel, "reading");
    assert_eq!(names(&scene), [words::READING, "ปิด"]);
    assert!(desk.panel.news().is_empty());

    desk.panel.show(&read(vec![line(" ", place)], false));
    let scene = assert_named(&desk.panel, "nothing found");
    assert_eq!(names(&scene), [words::NOTHING, words::NOTHING_HINT, "ปิด"]);
    assert_eq!(desk.panel.news(), [words::NOTHING]);

    desk.panel.fail();
    let scene = assert_named(&desk.panel, "failed");
    let said = names(&scene);
    assert_eq!(
        said,
        [words::FAILED, words::FAILED_HINT, words::TRY_AGAIN, "ปิด"]
    );
    assert_eq!(desk.panel.news(), [words::FAILED]);
    desk.panel.read_again();
    assert!(desk.panel.news().is_empty());

    let mut desk = Desk::with(&["หนึ่ง", "สอง", "สาม"]);
    let scene = assert_named(&desk.panel, "read");
    assert_eq!(names(&scene), [words::LINES, "คัดลอกทั้งหมด", "ปิด"]);
    assert_eq!(named(&scene, words::LINES).role, Role::Lines);
    assert_eq!(named(&scene, "คัดลอกทั้งหมด").shortcut, "Ctrl+C");
    assert_eq!(told_lines(&scene), [(1, 3), (2, 3), (3, 3)]);
    // Each line says which control holds it, and in what order they come.
    let holder = named(&scene, words::LINES).key;
    let inside = scene.inside(Some(holder));
    assert_eq!(
        inside.map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["หนึ่ง", "สอง", "สาม"]
    );
    assert_eq!(desk.panel.news(), ready(3));

    desk.panel.set_copied(true);
    let scene = assert_named(&desk.panel, "copied");
    assert!(names(&scene).contains(&words::COPIED));
    assert_eq!(
        desk.panel.news(),
        [words::ready(3), words::COPIED.to_owned()]
    );

    // A screen reader brings the keyboard to a line, or to one that is not there any more.
    desk.panel.enter_line(2, &desk.studio);
    assert_eq!(
        assert_named(&desk.panel, "entered").focus,
        Some(Key::Line(2))
    );
    desk.panel.enter_line(3, &desk.studio);
    assert_eq!(
        assert_named(&desk.panel, "entered").focus,
        Some(Key::Line(2))
    );

    // The caret is in a line, and what people type is what is told.
    desk.click((1, 20.0));
    desk.ctrl(A);
    desk.write("ใหม่");
    let scene = assert_named(&desk.panel, "typing");
    assert_eq!(scene.focus, Some(Key::Line(1)));
    assert!(scene.things.iter().any(|t| t.name == "ใหม่"));
    assert!(scene.things.iter().all(|t| t.name != "สอง"));
    assert_eq!(desk.panel.news(), ready(3));

    // Nothing is left to copy: the button is still named, and says that it does nothing.
    desk.ctrl(A);
    desk.write("");
    desk.click((0, 20.0));
    desk.ctrl(A);
    desk.write("");
    desk.click((2, 20.0));
    desk.ctrl(A);
    desk.write("");
    let scene = assert_named(&desk.panel, "all emptied");
    assert!(!named(&scene, "คัดลอกทั้งหมด").works);

    let mut desk = Desk::new();
    desk.panel.show(&read(vec![line("x", place); 3_001], false));
    let scene = assert_named(&desk.panel, "partial");
    assert!(names(&scene).contains(&words::PARTIAL));
    assert_eq!(
        desk.panel.news(),
        [words::ready(3_000), words::PARTIAL.to_owned()]
    );
}

#[test]
fn a_scene_tells_at_most_256_lines_and_96_kb_around_the_caret_or_the_first_line_in_sight() {
    const MOST_LINES: usize = 256;
    const MOST_BYTES: usize = 96 * 1024;
    let thai = |i: usize| format!("{i:04} {}", "กขค".repeat(50));
    for (count, text) in [
        (
            3_000,
            Box::new(|i| format!("line {i}")) as Box<dyn Fn(usize) -> String>,
        ),
        (1_000, Box::new(thai)),
    ] {
        let texts: Vec<String> = (0..count).map(&text).collect();
        let mut desk = Desk::with(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        let told = |desk: &Desk| {
            let scene = scene_of(&desk.panel);
            let lines: Vec<_> = scene.things.iter().filter(|t| t.line.is_some()).collect();
            assert!(lines.len() <= MOST_LINES, "{count}: {} lines", lines.len());
            let bytes: usize = lines.iter().map(|t| t.name.len()).sum();
            assert!(bytes <= MOST_BYTES, "{count}: {bytes} bytes");
            assert!(
                lines
                    .iter()
                    .all(|t| t.line.map(|(_, of)| of) == Some(count))
            );
            // They follow each other.
            let numbers: Vec<_> = told_lines(&scene).iter().map(|(n, _)| *n).collect();
            assert!(numbers.windows(2).all(|w| w[1] == w[0] + 1), "{count}");
            (scene, numbers)
        };

        // Nobody is typing: the lines around the first one in sight.
        let (_, numbers) = told(&desk);
        assert_eq!(numbers.first(), Some(&1), "{count}");
        desk.panel.turn_wheel(-(count as f32) / 6.0);
        desk.settle();
        let first = desk.first_row();
        let (_, numbers) = told(&desk);
        assert!(
            numbers.contains(&(first + 1)),
            "{count}: first line in sight {first}"
        );

        // People type in the line: it is told, and has the caret.
        desk.click((0, 20.0));
        let row = desk.caret_row().unwrap();
        let (scene, numbers) = told(&desk);
        assert!(numbers.contains(&(row + 1)), "{count}: caret line {row}");
        assert_eq!(scene.focus, Some(Key::Line(row as u32)), "{count}");
        // Not at one end: about as many lines come before it as after it.
        let before = numbers.iter().filter(|n| **n <= row).count();
        assert!(before.abs_diff(numbers.len() - before) <= 2, "{count}");

        // At either end the window does not leave the lines.
        desk.ctrl(END);
        let (scene, numbers) = told(&desk);
        assert_eq!(numbers.last(), Some(&count), "{count}");
        assert_eq!(scene.focus, Some(Key::Line(count as u32 - 1)), "{count}");
        desk.ctrl(HOME);
        let (_, numbers) = told(&desk);
        assert_eq!(numbers.first(), Some(&1), "{count}");
    }
}

#[test]
fn a_scene_of_3000_lines_costs_no_more_than_one_of_256() {
    use std::time::Instant;
    let best = |count: usize| {
        let desk = Desk::many(count);
        let build = || {
            let start = Instant::now();
            let scene = scene_of(&desk.panel);
            let took = start.elapsed();
            assert!(scene.things.len() <= 256 + 3, "{count}");
            took
        };
        (0..20).map(|_| build()).min().unwrap_or_default()
    };
    let (few, many) = (best(256), best(3_000));
    // Twice as long and a little more for the noise of the machine would still be a build that
    // does not grow with the lines. Counting them all would take ten times as long.
    assert!(
        many <= few * 2 + std::time::Duration::from_micros(100),
        "{few:?} for 256, {many:?} for 3000"
    );
}

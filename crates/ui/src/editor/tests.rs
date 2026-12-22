mod long;

use std::time::Duration;

use domain::{
    document::{Badge, Figure, Icon, Line, MAX_MARKS, PicPoint, Shape},
    picture::Picture,
};

use super::*;
use crate::{
    face::{Face, Touch},
    heard::{assert_named, named, names},
    panel::{Kind, View},
    theme::Theme,
    voice::Role,
};

const DPI: u32 = 144;
const FREE: PxSize = PxSize::new(2560, 1368);

struct Desk {
    studio: Studio,
    editor: Editor,
}

impl Desk {
    fn new(home: Home) -> Self {
        Self::with(home, PxSize::new(600, 400))
    }

    fn with(home: Home, size: PxSize) -> Self {
        let pixels = vec![0xFFFF_FFFF; (size.w * size.h) as usize];
        Self::showing(home, Picture::new(size, pixels).unwrap())
    }

    fn showing(home: Home, picture: Picture) -> Self {
        let scale = Scale::from_dpi(DPI);
        let editing = Editing::new(picture, scale.factor());
        Self {
            studio: Studio::new().unwrap(),
            editor: Editor::new(editing, home, scale, FREE),
        }
    }

    fn choose(&mut self, command: EditorCommand) -> Option<Want> {
        self.editor.choose(command, &self.studio)
    }

    fn tool(&mut self, tool: Tool) {
        assert_eq!(self.choose(EditorCommand::Tool(tool)), None);
    }

    /// A press without keys, `x` and `y` pixels from the picture's corner.
    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        let sheet = self.editor.sheet_place();
        let at = |(x, y)| PxPoint::new(sheet.x + x, sheet.y + y);
        for (what, at) in [
            (Hand::Over, at(from)),
            (Hand::Down, at(from)),
            (Hand::Drag, at(to)),
            (Hand::Up, at(to)),
        ] {
            self.editor.hand(what, at, false, &self.studio);
        }
    }

    fn click(&mut self, at: (i32, i32)) {
        self.drag(at, at);
    }

    fn key(&mut self, code: u16, ctrl: bool) -> Option<Want> {
        let key = KeyPress {
            code,
            ctrl,
            ..KeyPress::default()
        };
        self.editor.key(key, &self.studio)
    }

    fn escape(&mut self) -> Option<Want> {
        self.editor.escape()
    }

    fn write(&mut self, words: &str) {
        self.editor.type_words(words, &self.studio);
    }

    fn marks(&self) -> usize {
        self.editor.document().marks().len()
    }

    fn texts(&self) -> Vec<String> {
        let marks = self.editor.document().marks().iter();
        marks
            .filter_map(|m| match &m.shape {
                Shape::Text { text, .. } => Some(text.as_str().to_owned()),
                _ => None,
            })
            .collect()
    }
}

const ENTER: u16 = 0x0D;
const ESCAPE: u16 = 0x1B;
const F11: u16 = keys::F11;

#[test]
fn the_window_fills_the_screen_and_goes_back_while_the_work_in_it_stays() {
    let mut desk = Desk::with(Home::Clipboard, PxSize::new(300, 200));
    let (usual, corner) = (desk.editor.plan.size, desk.editor.sheet_place());
    assert_eq!(desk.editor.fit().zoom(), 2.0);
    desk.tool(Tool::Text);
    desk.click((20, 20));
    desk.write("กด");
    // F11 belongs to the window, also while people type.
    assert_eq!(desk.key(F11, false), Some(Want::Reshape));
    assert!(desk.editor.fills_screen() && desk.editor.is_writing());
    let full = desk.editor.plan.size;
    assert!(full.w > usual.w && full.h > usual.h);
    // Larger and still sharp, and what comes out is as large as before.
    assert_eq!(desk.editor.fit().zoom(), 4.0);
    assert_eq!(
        desk.editor.finished(&desk.studio).unwrap().size(),
        PxSize::new(300, 200)
    );
    let scene = assert_named(&desk.editor, "filling the screen");
    // The key is said apart from the name.
    let name = words::USUAL_SIZE.split(" (").next().unwrap();
    assert!(named(&scene, name).role == Role::Button);
    named(&scene, words::MINIMISE);
    // A drag lands where it is on the picture, however large that is shown.
    desk.tool(Tool::Highlighter);
    desk.drag((40, 40), (120, 80));
    let mark = desk
        .editor
        .document()
        .marks()
        .last()
        .map(|m| m.shape.extent());
    // In the pixel of the picture under the middle of the pixel on the screen.
    let place = mark.map(|r| [r.left, r.top, r.right, r.bottom].map(f32::floor));
    assert_eq!(place, Some([10.0, 10.0, 30.0, 20.0]));
    assert_eq!(desk.choose(EditorCommand::FillScreen), Some(Want::Reshape));
    assert_eq!(
        (desk.editor.plan.size, desk.editor.sheet_place()),
        (usual, corner)
    );
    assert_eq!(desk.marks(), 2);
}

#[test]
fn a_picture_as_large_as_the_screen_has_no_screen_left_to_fill() {
    let mut desk = Desk::with(Home::Clipboard, FREE);
    let controls = desk.editor.controls();
    let fill = controls
        .iter()
        .find(|c| c.command == EditorCommand::FillScreen);
    assert_eq!(
        fill.map(|c| (c.kind, c.tip)),
        Some((Kind::Off, Some(words::FILLS_ALREADY)))
    );
    // Nothing that was open goes away for nothing.
    desk.choose(EditorCommand::Fonts);
    assert_eq!(desk.key(F11, false), None);
    assert!(!desk.editor.fills_screen() && desk.editor.popup.is_some());
}

#[test]
fn f11_fills_the_screen_also_while_the_list_of_fonts_is_open() {
    let mut desk = Desk::with(Home::Clipboard, PxSize::new(300, 200));
    desk.tool(Tool::Text);
    desk.choose(EditorCommand::Fonts);
    assert!(desk.editor.popup.is_some());
    assert_eq!(desk.key(F11, false), Some(Want::Reshape));
    assert!(desk.editor.fills_screen());
}

#[test]
fn going_down_to_the_taskbar_leaves_the_question_and_the_words_as_they_are() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Arrow);
    desk.drag((50, 50), (200, 200));
    assert_eq!(desk.choose(EditorCommand::Close), None);
    assert_eq!(desk.choose(EditorCommand::Minimise), Some(Want::Minimise));
    assert!(desk.editor.is_asking());
    desk.escape();
    desk.tool(Tool::Text);
    desk.click((20, 20));
    desk.write("กด");
    assert_eq!(desk.choose(EditorCommand::Minimise), Some(Want::Minimise));
    assert!(desk.editor.is_writing());
    assert_eq!(desk.texts(), Vec::<String>::new());
}

#[test]
fn the_main_button_does_what_the_picture_needs() {
    assert_eq!(
        Desk::new(Home::Clipboard).choose(EditorCommand::Main),
        Some(Want::Copy)
    );
    for home in [Home::Set, Home::Pin] {
        let want = Desk::new(home).choose(EditorCommand::Main);
        assert_eq!(want, Some(Want::Finish));
    }
    // A pin cannot be pinned again.
    let commands = |home| -> Vec<_> {
        let controls = Desk::new(home).editor.controls();
        controls.iter().map(|c| c.command).collect()
    };
    assert!(commands(Home::Set).contains(&EditorCommand::Pin));
    assert!(!commands(Home::Pin).contains(&EditorCommand::Pin));
}

#[test]
fn closing_asks_only_when_something_would_be_lost() {
    let mut desk = Desk::new(Home::Clipboard);
    assert_eq!(desk.escape(), Some(Want::Close));
    desk.tool(Tool::Arrow);
    desk.drag((50, 50), (200, 200));
    assert_eq!(desk.choose(EditorCommand::Close), None);
    assert!(desk.editor.is_asking());
    // Esc takes the question back, and the work is still there.
    assert_eq!(desk.escape(), None);
    assert!(!desk.editor.is_asking());
    assert_eq!(desk.marks(), 1);
    desk.escape();
    assert_eq!(desk.choose(EditorCommand::Keep), Some(Want::Finish));
    desk.escape();
    assert_eq!(desk.choose(EditorCommand::Lose), Some(Want::Close));
}

#[test]
fn only_what_was_saved_is_safe() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Arrow);
    desk.drag((50, 50), (200, 200));
    let saved = desk.editor.revision();
    // People go on drawing while the file is written.
    desk.drag((300, 50), (400, 200));
    desk.editor.show_done(Done::Saved, saved);
    assert!(desk.editor.is_dirty());
    desk.editor.show_done(Done::Saved, desk.editor.revision());
    assert!(!desk.editor.is_dirty());
    // First Esc lets go of what was just drawn.
    assert_eq!(desk.escape(), None);
    assert_eq!(desk.escape(), Some(Want::Close));
    // A file is no reason to forget that the set still has the old picture.
    let mut desk = Desk::new(Home::Set);
    desk.tool(Tool::Arrow);
    desk.drag((50, 50), (200, 200));
    desk.editor.show_done(Done::Saved, desk.editor.revision());
    assert!(desk.editor.is_dirty());
}

#[test]
fn a_click_beside_the_words_ends_them_and_starts_nothing() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((100, 100));
    assert!(desk.editor.is_writing());
    desk.write("กดปุ่มนี้");
    desk.click((300, 300));
    assert!(!desk.editor.is_writing());
    assert_eq!(desk.texts(), ["กดปุ่มนี้"]);
    // The same words again: changed, not added.
    let document = desk.editor.document();
    let words = document.marks()[0].shape.outer_bounds(document.density());
    let at = (
        (words.left + words.right) / 2.0,
        (words.top + words.bottom) / 2.0,
    );
    desk.click((at.0 as i32, at.1 as i32));
    assert!(desk.editor.is_writing());
    desk.write(" ก่อน");
    assert_eq!(desk.key(ENTER, false), None);
    assert_eq!(desk.texts(), ["กดปุ่มนี้ ก่อน"]);
}

#[test]
fn words_that_are_given_up_leave_nothing() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("ไม่เอา");
    assert!(desk.editor.is_dirty());
    assert_eq!(desk.key(ESCAPE, false), None);
    assert!(!desk.editor.is_dirty());
    desk.click((100, 100));
    desk.write("   ");
    desk.key(ENTER, false);
    assert_eq!(desk.marks(), 0);
}

#[test]
fn words_stay_in_the_field_while_the_picture_is_full() {
    let mut desk = Desk::with(Home::Clipboard, PxSize::new(2000, 1000));
    let editing = &mut desk.editor.editing;
    editing.choose_badge(Badge::Disc);
    editing.take(Tool::Step);
    for i in 0..MAX_MARKS {
        let (column, row) = (i % 36, i / 36);
        let at = PicPoint::new(30.0 + 54.0 * column as f32, 30.0 + 54.0 * row as f32);
        editing.press(at, 0.0);
        editing.release();
    }
    assert_eq!(desk.marks(), MAX_MARKS);
    desk.tool(Tool::Text);
    desk.click((100, 900));
    desk.write("เรื่องยาว");
    assert_eq!(desk.key(ENTER, false), Some(Want::TooMany));
    // No picture leaves without the words, and no other tool takes their place.
    for command in [EditorCommand::Main, EditorCommand::Tool(Tool::Pen)] {
        assert_eq!(desk.choose(command), Some(Want::TooMany));
    }
    desk.click((1500, 900));
    assert!(desk.editor.is_writing());
    // People can still leave, and are asked first.
    assert_eq!(desk.choose(EditorCommand::Close), None);
    assert!(desk.editor.is_asking());
    assert_eq!(desk.choose(EditorCommand::Lose), Some(Want::Close));
    // Or they make room.
    assert_eq!(desk.choose(EditorCommand::Undo), None);
    assert_eq!(desk.key(ENTER, false), None);
    assert!(!desk.editor.is_writing());
    assert_eq!(desk.texts(), ["เรื่องยาว"]);
}

#[test]
fn a_colour_is_for_the_words_that_are_being_typed() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("เขียว");
    desk.choose(EditorCommand::Colour(Swatch::Green));
    assert!(desk.editor.is_writing());
    // Any other button ends the typing first, so that nothing is missing in the saved picture.
    assert_eq!(desk.choose(EditorCommand::Save), Some(Want::Save));
    let shape = &desk.editor.document().marks()[0].shape;
    assert!(
        matches!(
            shape,
            Shape::Text {
                colour: Swatch::Green,
                ..
            }
        ),
        "{shape:?}"
    );
}

#[test]
fn the_field_stays_in_the_window() {
    for size in [PxSize::new(600, 400), PxSize::new(30, 20)] {
        let mut desk = Desk::with(Home::Clipboard, size);
        for at in [(1, 1), (size.w - 2, size.h - 2)] {
            desk.tool(Tool::Text);
            desk.click(at);
            for _ in 0..8 {
                desk.write("ข้อความยาวมาก ");
                let place = desk.editor.writing.as_ref().unwrap().place;
                let room = desk.editor.plan.canvas();
                assert!(place.x >= room.x && place.right() <= room.right());
                assert!(place.y >= room.y && place.bottom() <= room.bottom());
            }
            desk.key(ESCAPE, false);
        }
    }
}

#[test]
fn tools_have_keys_that_do_not_get_in_the_way() {
    let mut desk = Desk::new(Home::Clipboard);
    for (code, command) in TOOL_KEYS {
        desk.key(code, false);
        match command {
            EditorCommand::Tool(tool) => assert_eq!(desk.editor.editing.tool(), tool),
            _ => assert!(desk.editor.document().background().is_some()),
        }
    }
    let tool = desk.editor.editing.tool();
    // Copies; it does not take the crop tool.
    assert_eq!(desk.key(C, true), Some(Want::Copy));
    assert_eq!(desk.key(S, true), Some(Want::Save));
    assert_eq!(desk.key(0x50, true), None);
    assert_eq!(desk.editor.editing.tool(), tool);
}

#[test]
fn bars_take_the_presses_that_fall_on_them() {
    let mut desk = Desk::with(Home::Clipboard, PxSize::new(2560, 1440));
    desk.tool(Tool::Pen);
    let bar = desk
        .editor
        .scale
        .rect_px(desk.editor.plan.bar(Tray::Nothing));
    let sheet = desk.editor.sheet_place();
    let at = |x, y| (x - sheet.x, y - sheet.y);
    desk.drag(at(bar.x + 3, bar.y + 3), at(bar.x + 60, bar.y + 3));
    assert_eq!(desk.marks(), 0);
    // Numbers appear only where people point at the picture, lines may begin beside it.
    desk.tool(Tool::Step);
    desk.click((-10, 100));
    assert_eq!(desk.marks(), 0);
    desk.tool(Tool::Arrow);
    desk.drag((-10, 100), (100, 100));
    assert_eq!(desk.marks(), 1);
}

#[test]
fn the_icons_open_by_themselves_only_until_people_have_chosen_one() {
    let mut desk = Desk::new(Home::Clipboard);
    let is_open = |desk: &Desk| desk.editor.popup.is_some();
    desk.tool(Tool::Icon);
    assert!(is_open(&desk));
    assert!(named(&assert_named(&desk.editor, "icons"), "ระวัง").role == Role::Choice(false));
    // The keys of the tools still work, and Esc closes nothing but the icons.
    assert_eq!(desk.key(0x41, false), None);
    assert!(!is_open(&desk));
    assert_eq!(desk.editor.editing.tool(), Tool::Arrow);
    desk.tool(Tool::Icon);
    assert_eq!(desk.key(0x1B, false), None);
    assert!(!is_open(&desk));
    desk.choose(EditorCommand::Icons);
    desk.choose(EditorCommand::Icon(Icon::Heart));
    assert!(!is_open(&desk));
    desk.click((200, 200));
    desk.tool(Tool::Icon);
    assert!(!is_open(&desk));
    // Another icon goes to the one that was touched last.
    desk.click((200, 200));
    desk.choose(EditorCommand::Icon(Icon::Bell));
    let marks = desk.editor.document().marks();
    let icons: Vec<Icon> = marks
        .iter()
        .filter_map(|mark| match mark.shape {
            Shape::Icon { icon, .. } => Some(icon),
            _ => None,
        })
        .collect();
    assert_eq!(icons, [Icon::Bell]);
}

#[test]
fn figures_are_filled_and_emptied_where_they_are() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Figure);
    desk.choose(EditorCommand::Figure(Figure::Star));
    desk.drag((100, 100), (200, 200));
    let last = |desk: &Desk| match desk
        .editor
        .document()
        .marks()
        .last()
        .map(|m| m.shape.clone())
    {
        Some(Shape::Figure {
            figure, is_filled, ..
        }) => Some((figure, is_filled)),
        _ => None,
    };
    assert_eq!(last(&desk), Some((Figure::Star, false)));
    // With nothing picked, this is for the next one.
    desk.escape();
    desk.choose(EditorCommand::Filled);
    assert_eq!(last(&desk), Some((Figure::Star, false)));
    // The top of the star.
    desk.click((150, 100));
    assert!(!desk.editor.choices().is_filled);
    desk.choose(EditorCommand::Filled);
    desk.choose(EditorCommand::Figure(Figure::Diamond));
    assert_eq!(last(&desk), Some((Figure::Diamond, true)));
    desk.choose(EditorCommand::Undo);
    assert_eq!(last(&desk), Some((Figure::Star, true)));
}

/// The row of the list in which this font is.
fn row(desk: &Desk, name: &str) -> usize {
    let Some(Popup::Fonts(list)) = &desk.editor.popup else {
        return 0;
    };
    let found = (0..).find(|row| match list.font(*row) {
        Some(font) => font.is_some_and(|font| font.as_str() == name),
        None => *row > 2_000,
    });
    found.unwrap_or_default()
}

#[test]
fn the_lines_stay_open_while_people_choose_and_change_what_was_touched_last() {
    let mut desk = Desk::new(Home::Clipboard);
    let kind = |desk: &Desk, command| {
        let controls = desk.editor.controls();
        controls
            .iter()
            .find(|c| c.command == command)
            .map(|c| c.kind)
    };
    let line = |desk: &Desk| {
        let last = desk.editor.document().marks().last();
        last.and_then(|mark| mark.shape.line())
    };
    desk.tool(Tool::Arrow);
    desk.drag((100, 100), (200, 100));
    desk.drag((150, 100), (150, 140));
    desk.choose(EditorCommand::Lines);
    assert_named(&desk.editor, "lines");
    desk.choose(EditorCommand::Width(LineWidth::nearest(11.0)));
    desk.choose(EditorCommand::Thicker);
    desk.choose(EditorCommand::Style(LineStyle::Dashed));
    desk.choose(EditorCommand::Head(Head::Solid));
    let wanted = Line {
        width: LineWidth::nearest(12.0),
        style: LineStyle::Dashed,
    };
    assert_eq!(line(&desk), Some(wanted));
    assert_eq!(
        kind(&desk, EditorCommand::Style(LineStyle::Dashed)),
        Some(Kind::Main)
    );
    assert!(desk.editor.popup.is_some());
    assert_eq!(desk.key(ESCAPE, false), None);
    assert!(desk.editor.popup.is_none());
    desk.choose(EditorCommand::Lines);
    desk.choose(EditorCommand::Lines);
    assert!(desk.editor.popup.is_none());

    // Icons have widths only, and what is full of colour has no line at all.
    desk.tool(Tool::Icon);
    desk.choose(EditorCommand::Lines);
    assert!(kind(&desk, EditorCommand::Thinner).is_some());
    assert!(kind(&desk, EditorCommand::Style(LineStyle::Solid)).is_none());
    desk.tool(Tool::Figure);
    desk.choose(EditorCommand::Lines);
    assert!(kind(&desk, EditorCommand::Style(LineStyle::Solid)).is_some());
    assert!(kind(&desk, EditorCommand::Head(Head::Open)).is_none());
    assert_eq!(kind(&desk, EditorCommand::Lines), Some(Kind::Plain));
    desk.choose(EditorCommand::Filled);
    assert_eq!(kind(&desk, EditorCommand::Lines), Some(Kind::Off));
    desk.tool(Tool::Highlighter);
    assert_eq!(kind(&desk, EditorCommand::Lines), None);
}

fn fonts(desk: &Desk) -> Vec<Option<String>> {
    let marks = desk.editor.document().marks().iter();
    marks
        .filter_map(|mark| match &mark.shape {
            Shape::Text { letters, .. } => {
                Some(letters.font.as_ref().map(|f| f.as_str().to_owned()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_font_is_for_the_words_being_typed_and_for_text_that_is_there() {
    let mut desk = Desk::new(Home::Clipboard);
    let commands = |desk: &Desk| -> Vec<_> {
        let controls = desk.editor.controls();
        controls.iter().map(|c| c.command).collect()
    };
    desk.tool(Tool::Arrow);
    assert!(!commands(&desk).contains(&EditorCommand::Fonts));
    desk.tool(Tool::Text);
    assert!(commands(&desk).contains(&EditorCommand::Fonts));

    desk.click((100, 100));
    desk.write("สวัสดี");
    desk.choose(EditorCommand::Fonts);
    let arial = row(&desk, "Arial");
    assert_eq!(desk.choose(EditorCommand::Font(arial)), None);
    // The list has done its part, and people go on typing.
    assert!(desk.editor.popup.is_none() && desk.editor.is_writing());
    desk.write("!");
    desk.key(ENTER, false);
    assert_eq!(desk.texts(), ["สวัสดี!"]);
    assert_eq!(fonts(&desk), [Some("Arial".to_owned())]);

    // Picked again, it changes in one step.
    desk.drag((110, 95), (150, 130));
    desk.choose(EditorCommand::Fonts);
    desk.choose(EditorCommand::Font(1));
    assert_eq!(fonts(&desk), [None]);
    desk.choose(EditorCommand::Undo);
    assert_eq!(fonts(&desk), [Some("Arial".to_owned())]);
}

#[test]
fn the_list_of_fonts_has_the_keys_the_wheel_and_the_pointer_while_it_is_open() {
    let mut desk = Desk::new(Home::Clipboard);
    assert_eq!(desk.editor.turn_wheel(-1.0), Change::Nothing);
    desk.tool(Tool::Text);
    desk.choose(EditorCommand::Fonts);
    assert!(desk.editor.is_typing());
    assert_eq!(desk.editor.turn_wheel(-1.0), Change::Anything);
    let later = Instant::now() + Duration::from_secs(1);
    assert!(desk.editor.step(later, false, true).0);
    assert_named(&desk.editor, "fonts");
    // A letter is for the list: no tool is taken, and nothing is written.
    desk.key(0x50, false);
    desk.write("p");
    assert_eq!(desk.editor.editing.tool(), Tool::Text);
    assert_eq!(desk.key(ESCAPE, false), None);
    assert!(desk.editor.popup.is_none());

    // A click beside it only closes it.
    desk.choose(EditorCommand::Fonts);
    desk.click((20, 20));
    assert!(desk.editor.popup.is_none() && !desk.editor.is_writing());
    // So does its own button, and every other one.
    desk.choose(EditorCommand::Fonts);
    desk.choose(EditorCommand::Fonts);
    assert!(desk.editor.popup.is_none());
    desk.choose(EditorCommand::Fonts);
    desk.tool(Tool::Pen);
    assert!(desk.editor.popup.is_none());
}

#[test]
fn a_crop_settles_and_comes_to_rest() {
    let mut desk = Desk::new(Home::Clipboard);
    let start = Instant::now();
    desk.editor.dressed.set(Some(desk.editor.look_of_dress()));
    assert!(!desk.editor.needs_dress());
    desk.tool(Tool::Crop);
    desk.drag((100, 100), (300, 250));
    // The pixels under both ends of the drag are kept.
    assert_eq!(desk.editor.document().crop().size(), PxSize::new(201, 151));
    assert!(desk.editor.needs_dress());
    assert!(desk.editor.grown > 1.0);
    let (changed, next) = desk.editor.step(start, false, true);
    assert!(changed && next == Next::Frame);
    desk.editor
        .step(start + Duration::from_secs(1), false, true);
    assert_eq!(desk.editor.grown, 1.0);
    let (changed, next) = desk
        .editor
        .step(start + Duration::from_secs(1), false, true);
    assert!(!changed && next == Next::Wait);
}

#[test]
fn the_pointer_tells_what_a_press_would_do() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Arrow);
    desk.drag((100, 100), (300, 200));
    let sheet = desk.editor.sheet_place();
    let mut over = |x, y| {
        let at = PxPoint::new(sheet.x + x, sheet.y + y);
        let changed = desk.editor.hand(Hand::Over, at, false, &desk.studio);
        (desk.editor.cursor(at), changed)
    };
    assert_eq!(over(500, 50).0, Cursor::Cross);
    assert_eq!(over(501, 50), (Cursor::Cross, Change::Nothing));
    assert_eq!(over(200, 150).0, Cursor::Move);
    assert_eq!(over(-300, 50).0, Cursor::Arrow);
}

/// Drags over many steps and draws only what the editor says has changed. After each step the window
/// has to look as if all of it had been drawn again.
fn follow_a_drag(desk: &mut Desk, face: &mut Face, stops: &[(i32, i32)]) {
    let sheet = desk.editor.sheet_place();
    let at = |(x, y): (i32, i32)| PxPoint::new(sheet.x + x, sheet.y + y);
    let touch = Touch::default();
    let (first, rest) = stops.split_first().unwrap();
    desk.editor
        .hand(Hand::Over, at(*first), false, &desk.studio);
    desk.editor
        .hand(Hand::Down, at(*first), false, &desk.studio);
    if desk.editor.needs_dress() {
        face.dress(&desk.studio, &desk.editor);
    }
    face.draw(&desk.studio, &desk.editor, touch).unwrap();
    let mut steps_in_parts = 0;
    for stop in rest {
        let change = desk.editor.hand(Hand::Drag, at(*stop), false, &desk.studio);
        if desk.editor.needs_dress() {
            face.dress(&desk.studio, &desk.editor);
        }
        match change {
            Change::Parts(parts) => {
                steps_in_parts += 1;
                for part in parts {
                    face.draw_part(&desk.studio, &desk.editor, touch, part)
                        .unwrap();
                }
            }
            _ => face.draw(&desk.studio, &desk.editor, touch).unwrap(),
        }
        let in_parts = face.front().unwrap().argb().to_vec();
        face.draw(&desk.studio, &desk.editor, touch).unwrap();
        let whole = face.front().unwrap().argb();
        // The renderer rounds soft edges a little differently when its canvas begins elsewhere.
        let far = |(a, b): (&u32, &u32)| {
            let apart = a.to_le_bytes().into_iter().zip(b.to_le_bytes());
            apart.map(|(a, b)| a.abs_diff(b)).max() > Some(32)
        };
        let tool = desk.editor.editing.tool();
        assert!(!in_parts.iter().zip(whole).any(far), "{stop:?} {tool:?}");
    }
    // The first step may change buttons too, and then it takes everything.
    assert!(steps_in_parts + 1 >= rest.len());
    desk.editor
        .hand(Hand::Up, at(*rest.last().unwrap()), false, &desk.studio);
    face.draw(&desk.studio, &desk.editor, touch).unwrap();
}

/// Stripes, so that a picture in the wrong place shows.
fn striped(w: i32, h: i32) -> Picture {
    let colour = |i| {
        if i / 7 % 2 == 0 {
            0xFF20_A040
        } else {
            0xFFC0_2080
        }
    };
    Picture::new(PxSize::new(w, h), (0..w * h).map(colour).collect()).unwrap()
}

#[test]
fn a_placed_picture_moves_and_grows_without_leaving_a_trace() {
    let mut desk = Desk::with(Home::Clipboard, PxSize::new(3_000, 2_000));
    let scale = Scale::from_dpi(DPI);
    let mut face = Face::new(&desk.studio, &desk.editor, Theme::LIGHT, scale, &[]).unwrap();
    assert_eq!(desk.editor.place(striped(900, 600), &desk.studio), None);
    let sheet = desk.editor.sheet_place();
    let (x, y) = (sheet.w / 2, sheet.h / 2);
    let there = [(x, y), (x + 13, y - 7), (x + 60, y + 41), (x - 80, y + 5)];
    follow_a_drag(&mut desk, &mut face, &there);
    let rect = desk.editor.document().marks()[0].shape.extent();
    let fit = desk.editor.fit();
    let corner = fit.to_screen(PicPoint::new(rect.right, rect.bottom));
    let corner = (corner.x as i32 - sheet.x, corner.y as i32 - sheet.y);
    let there = [(0, 0), (9, 4), (31, 30), (-50, -20)].map(|(x, y)| (corner.0 + x, corner.1 + y));
    follow_a_drag(&mut desk, &mut face, &there);
    let now = desk.editor.document().marks()[0].shape.extent();
    assert_ne!(now.width(), rect.width());
    assert!((now.width() / now.height() - 1.5).abs() < 0.01);
}

#[test]
fn what_was_found_is_covered_where_it_shows() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Cover);
    assert_eq!(
        desk.choose(EditorCommand::FindPrivate),
        Some(Want::FindPrivate)
    );
    desk.editor.show_finding(true);
    // People see that it goes on whatever they do meanwhile, but for a question.
    for tool in [Tool::Pen, Tool::Crop, Tool::Cover] {
        desk.tool(tool);
        let scene = assert_named(&desk.editor, "finding");
        assert!(names(&scene).contains(&words::FINDING), "{tool:?}");
        assert!(!names(&scene).contains(&words::FIND), "{tool:?}");
    }
    assert_eq!(
        desk.choose(EditorCommand::StopFinding),
        Some(Want::StopFinding)
    );
    desk.editor.show_finding(false);

    desk.choose(EditorCommand::Backdrop);
    let pad = desk.editor.document().padding();
    assert!(pad > 0 && !desk.editor.has_covers());
    let place = PxRect::new(pad + 20, pad + 30, 80, 16);
    // The other one is on the backdrop, where nothing of the picture is.
    desk.editor
        .cover(&[place, PxRect::new(0, 0, 9, 9)])
        .unwrap();
    let marks = desk.editor.document().marks();
    let covers: Vec<_> = marks.iter().map(|m| m.shape.clone()).collect();
    let rect = PicRect::new(20.0, 30.0, 100.0, 46.0);
    assert_eq!(covers, [Shape::Cover { rect }]);
    assert!(desk.editor.has_covers());
    desk.choose(EditorCommand::Undo);
    assert!(!desk.editor.has_covers());
}

#[test]
fn nothing_else_changes_the_picture_while_people_type_or_draw() {
    let mut desk = Desk::new(Home::Clipboard);
    assert!(!desk.editor.is_in_use());
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("abc");
    assert!(desk.editor.is_in_use());
    desk.tool(Tool::Cover);
    assert!(!desk.editor.is_in_use());
}

#[test]
fn the_tool_for_pictures_asks_for_the_first_one_and_then_holds_them() {
    let mut desk = Desk::new(Home::Clipboard);
    assert_eq!(desk.key(0x49, false), Some(Want::Browse));
    let names_now = |desk: &Desk| assert_named(&desk.editor, "pictures");
    assert!(names(&names_now(&desk)).contains(&words::BROWSE[0]));
    assert_eq!(desk.choose(EditorCommand::Browse), Some(Want::Browse));

    // What was being typed is kept, and so is the question's answer: people went on.
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("abc");
    assert_eq!(desk.editor.place(striped(60, 40), &desk.studio), None);
    assert_eq!((desk.marks(), desk.texts()), (2, vec!["abc".to_owned()]));
    assert_eq!(desk.editor.editing.tool(), Tool::Picture);
    assert!(matches!(desk.editor.editing.picked(), Picked::Mark(_)));
    assert!(names(&names_now(&desk)).contains(&words::BROWSE[1]));
    desk.choose(EditorCommand::Close);
    assert!(desk.editor.is_asking());
    assert_eq!(desk.editor.place(striped(60, 40), &desk.studio), None);
    assert!(!desk.editor.is_asking());

    // From now on the button only takes the tool, and a click takes hold of a picture.
    desk.tool(Tool::Pen);
    desk.tool(Tool::Picture);
    assert_eq!(desk.editor.editing.picked(), Picked::Nothing);
    assert_eq!(desk.editor.hint(), [words::PICTURE[0], words::PICTURE[2]]);
    desk.click((300, 200));
    assert!(matches!(desk.editor.editing.picked(), Picked::Mark(_)));
    // A click beside them does nothing.
    let marks = desk.marks();
    desk.click((20, 300));
    assert_eq!(desk.marks(), marks);
}

#[test]
fn drawing_only_what_changed_looks_like_drawing_everything() {
    let mut desk = Desk::new(Home::Clipboard);
    let scale = Scale::from_dpi(DPI);
    let mut face = Face::new(&desk.studio, &desk.editor, Theme::LIGHT, scale, &[]).unwrap();
    let there = [
        (60, 60),
        (200, 90),
        (330, 250),
        (300, 70),
        (120, 180),
        (90, 301),
    ];
    for backdrop in [false, true] {
        if backdrop {
            desk.choose(EditorCommand::Backdrop);
        }
        for tool in [
            Tool::Pen,
            Tool::Highlighter,
            Tool::Arrow,
            Tool::Figure,
            Tool::Cover,
        ] {
            desk.tool(tool);
            follow_a_drag(&mut desk, &mut face, &there);
        }
        // Carry the cover, then draw one that flips over to the other side.
        follow_a_drag(&mut desk, &mut face, &[(80, 200), (140, 190), (210, 160)]);
        follow_a_drag(&mut desk, &mut face, &[(450, 90), (490, 160), (400, 60)]);
        desk.tool(Tool::Crop);
        follow_a_drag(&mut desk, &mut face, &there);
        // What is left is too narrow for the next round.
        desk.choose(EditorCommand::Undo);
    }
}

#[test]
fn the_knob_makes_lines_thicker_while_it_is_dragged_and_that_is_one_step() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Arrow);
    desk.drag((100, 100), (300, 100));
    desk.drag((150, 100), (150, 140));
    let width = |desk: &Desk| {
        let last = desk.editor.document().marks().last();
        let line = last.and_then(|mark| mark.shape.line());
        line.map(|line| line.width.units())
    };
    desk.choose(EditorCommand::Lines);
    let places: Vec<DipRect> = [EditorCommand::Thinner, EditorCommand::Thicker]
        .into_iter()
        .filter_map(|command| {
            let controls = desk.editor.controls();
            controls
                .iter()
                .find(|c| c.command == command)
                .map(|c| c.place)
        })
        .collect();
    let middle = (places[0].right() + places[1].x) / 2.0;
    let mut hand = |what, x: f32| {
        let scale = desk.editor.scale;
        let at = PxPoint::new(scale.px(x), scale.px(places[0].centre().y));
        desk.editor.hand(what, at, false, &desk.studio)
    };
    assert_eq!(hand(Hand::Down, middle), Change::Anything);
    for more in [5.0, 10.0, 400.0, -30.0] {
        hand(Hand::Drag, middle + more);
    }
    hand(Hand::Up, middle - 30.0);
    // The knob is free again.
    hand(Hand::Over, middle + 50.0);
    let thin = width(&desk).unwrap();
    assert!(thin > 1.0 && thin < 11.0, "{thin}");
    assert!(desk.editor.popup.is_some());
    assert_eq!(desk.editor.turn_wheel(1.0), Change::Anything);
    assert_eq!(width(&desk), Some(thin + 1.0));
    assert_eq!(desk.key(ESCAPE, false), None);
    assert_eq!(desk.key(Z, true), None);
    assert_eq!(width(&desk), Some(LineWidth::default().units()));
}

#[test]
fn an_arrow_is_bent_by_its_middle_and_the_hint_says_so() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Arrow);
    desk.choose(EditorCommand::Bend(Bend::Curve));
    desk.drag((100, 200), (300, 200));
    let middle = |desk: &Desk| {
        let mark = desk.editor.document().marks().last()?;
        let Shape::Arrow {
            from, to, course, ..
        } = &mark.shape
        else {
            return None;
        };
        let way = course.points(*from, *to);
        way.get(way.len() / 2).map(|p| (p.x.round(), p.y.round()))
    };
    let (x, y) = middle(&desk).unwrap();
    assert!(y < 200.0);
    desk.drag((x as i32, y as i32), (220, 260));
    let (x, y) = middle(&desk).unwrap();
    assert!(
        (x - 220.0).abs() < 2.0 && (y - 260.0).abs() < 2.0,
        "{x} {y}"
    );
    assert_eq!(desk.editor.hint()[1], words::PICKED_BEND);
    desk.choose(EditorCommand::Bend(Bend::Straight));
    let (_, y) = middle(&desk).unwrap();
    assert!((y - 200.0).abs() < 2.0, "{y}");
    assert_eq!(desk.editor.hint()[1], words::PICKED_ARROW);
}

fn size(desk: &Desk) -> Option<u8> {
    let marks = desk.editor.document().marks();
    marks.iter().find_map(|mark| match &mark.shape {
        Shape::Text { letters, .. } => Some(letters.size.number()),
        _ => None,
    })
}

#[test]
fn letters_grow_and_shrink_while_people_type_and_later() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("สวัสดี");
    let before = desk.editor.writing.as_ref().unwrap().place;
    desk.choose(EditorCommand::Larger);
    desk.choose(EditorCommand::Larger);
    let after = desk.editor.writing.as_ref().unwrap().place;
    assert!(after.h > before.h && after.w > before.w);
    desk.key(ENTER, false);
    assert_eq!(size(&desk), Some(32));
    // The new words are picked, so people can go on.
    desk.choose(EditorCommand::Smaller);
    assert_eq!(size(&desk), Some(28));
    for _ in 0..30 {
        desk.choose(EditorCommand::Larger);
    }
    assert_eq!(size(&desk), Some(120));
    let scene = assert_named(&desk.editor, "as large as they get");
    assert!(names(&scene).contains(&words::letters_of("120").as_str()));
    let larger = desk.editor.controls();
    let larger = larger.iter().find(|c| c.command == EditorCommand::Larger);
    assert_eq!(larger.map(|c| c.kind), Some(Kind::Off));
}

#[test]
fn words_that_wrap_keep_their_place_and_get_no_empty_lines_in_other_sizes() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((300, 100));
    desk.write(
        "กดปุ่มนี้ก่อน แล้วรอจนกว่าหน้าจอจะขึ้นว่าเสร็จ แล้วค่อยปิดเครื่อง "
            .repeat(3)
            .trim(),
    );
    desk.key(ENTER, false);
    let written = |desk: &Desk| match &desk.editor.document().marks()[0].shape {
        // Tenths of a pixel, because every way there is worked out a little differently.
        Shape::Text { text, at, .. } => (
            text.as_str().to_owned(),
            [at.x, at.y].map(|v| (v * 10.0).round()),
        ),
        _ => unreachable!(),
    };
    let before = written(&desk);
    for _ in 0..4 {
        desk.choose(EditorCommand::Larger);
        let (text, _) = written(&desk);
        assert!(text.contains('\n') && !text.contains("\n\n"));
    }
    for _ in 0..4 {
        desk.choose(EditorCommand::Smaller);
    }
    assert_eq!(written(&desk), before);
}

#[test]
fn esc_takes_back_what_people_chose_while_they_typed() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("กด");
    desk.key(ENTER, false);
    desk.click((105, 105));
    assert!(desk.editor.is_writing());
    desk.choose(EditorCommand::Larger);
    desk.choose(EditorCommand::Colour(Swatch::Blue));
    assert_eq!(size(&desk), Some(28));
    desk.key(ESCAPE, false);
    assert!(!desk.editor.is_writing());
    assert_eq!(size(&desk), Some(24));
    let mark = &desk.editor.document().marks()[0];
    assert_eq!(mark.shape.colour(), Some(Swatch::Orange));
    assert_eq!(desk.editor.choices().letters.size.number(), 24);
}

#[test]
fn step_numbers_begin_where_the_tray_says() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Step);
    let is_off = |desk: &Desk, command| {
        let controls = desk.editor.controls();
        controls.iter().find(|c| c.command == command).unwrap().kind == Kind::Off
    };
    assert!(is_off(&desk, EditorCommand::CountDown));
    desk.choose(EditorCommand::CountUp);
    desk.choose(EditorCommand::CountUp);
    assert!(!is_off(&desk, EditorCommand::CountDown));
    desk.click((100, 100));
    let first = |desk: &Desk| {
        let document = desk.editor.document();
        document.step_number(document.marks()[0].id)
    };
    assert_eq!(first(&desk), Some(3));
    let scene = assert_named(&desk.editor, "from three");
    assert!(names(&scene).contains(&words::counts_from("3").as_str()));
    desk.choose(EditorCommand::CountDown);
    assert_eq!(first(&desk), Some(2));
}

#[test]
fn what_was_just_drawn_can_be_deleted_and_moved_with_the_arrow_keys() {
    let mut desk = Desk::new(Home::Clipboard);
    let is_off = |desk: &Desk| {
        let controls = desk.editor.controls();
        let delete = controls.iter().find(|c| c.command == EditorCommand::Delete);
        delete.unwrap().kind == Kind::Off
    };
    assert!(is_off(&desk));
    desk.tool(Tool::Cover);
    desk.drag((100, 100), (200, 200));
    assert!(!is_off(&desk));
    let left = |desk: &Desk| desk.editor.document().marks()[0].shape.extent().left;
    let before = left(&desk);
    desk.key(keys::RIGHT, false);
    let far = KeyPress {
        code: keys::RIGHT,
        shift: true,
        ..KeyPress::default()
    };
    desk.editor.key(far, &desk.studio);
    assert_eq!(left(&desk), before + 11.0);
    desk.choose(EditorCommand::Undo);
    assert_eq!(left(&desk), before);
    desk.choose(EditorCommand::Delete);
    assert_eq!(desk.marks(), 0);
    assert!(is_off(&desk));
}

#[test]
fn enter_is_for_the_words_first_and_then_for_the_whole_picture() {
    let mut desk = Desk::new(Home::Clipboard);
    assert_eq!(desk.key(ENTER, false), Some(Want::Finish));
    desk.tool(Tool::Text);
    desk.click((100, 100));
    desk.write("กด");
    assert_eq!(desk.key(ENTER, false), None);
    // People press it twice without meaning to leave.
    assert_eq!(desk.key(ENTER, false), None);
    desk.editor.wrote = desk.editor.wrote.and_then(|at| at.checked_sub(SOON));
    assert_eq!(desk.key(ENTER, false), Some(Want::Finish));
}

#[test]
fn the_press_that_closes_a_menu_already_draws_but_puts_nothing_there() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Arrow);
    desk.choose(EditorCommand::Lines);
    assert!(desk.editor.popup.is_some());
    desk.drag((40, 40), (120, 60));
    assert!(desk.editor.popup.is_none());
    assert_eq!(desk.marks(), 1);
    desk.tool(Tool::Icon);
    if desk.editor.popup.is_none() {
        desk.choose(EditorCommand::Icons);
    }
    desk.click((40, 40));
    assert!(desk.editor.popup.is_none());
    assert_eq!(desk.marks(), 1);
}

#[test]
fn a_warning_stays_until_people_go_on_or_have_read_it() {
    const WORDS: &str = "ลองอีกครั้ง";
    let mut desk = Desk::new(Home::Clipboard);
    let now = Instant::now();
    desk.editor.warn(WORDS);
    assert_eq!(desk.editor.news(), [WORDS]);
    assert!(names(&assert_named(&desk.editor, "warned")).contains(&WORDS));
    let (_, next) = desk.editor.step(now, true, true);
    assert!(matches!(next, Next::WaitFor(left) if left <= WARNING_STAYS));
    let (changed, _) = desk.editor.step(now + 2 * WARNING_STAYS, true, true);
    assert!(changed && desk.editor.news().is_empty());
    desk.editor.warn(WORDS);
    desk.click((100, 100));
    assert!(desk.editor.warning.is_none());
    desk.editor.warn(WORDS);
    desk.choose(EditorCommand::Undo);
    assert!(desk.editor.warning.is_none());
}

#[test]
fn the_hint_says_what_can_be_done_next() {
    let mut desk = Desk::new(Home::Clipboard);
    let said = |desk: &Desk| desk.editor.hint()[1];
    desk.tool(Tool::Figure);
    assert_eq!(said(&desk), words::FIGURE[1]);
    desk.drag((100, 100), (200, 200));
    assert_eq!(said(&desk), words::PICKED_BOX);
    desk.escape();
    assert_eq!(said(&desk), words::FIGURE[2]);
    desk.tool(Tool::Crop);
    assert_eq!(said(&desk), words::CROP[1]);
    desk.drag((100, 100), (300, 200));
    assert_eq!(said(&desk), words::CROP[2]);
    desk.choose(EditorCommand::Undo);
    assert_eq!(said(&desk), words::CROP[1]);
    assert_eq!(desk.editor.news(), [words::STEPPED[0]]);
}

#[test]
fn every_hint_has_room_in_a_window_of_the_usual_size() {
    let desk = Desk::new(Home::Clipboard);
    let wide = [Tray::Figures, Tray::Badges].map(|tray| desk.editor.plan.hint(tray)[1].w);
    let room = wide.into_iter().fold(f32::INFINITY, f32::min);
    let of_tools = [
        words::PEN,
        words::HIGHLIGHTER,
        words::ARROW,
        words::FIGURE,
        words::TEXT,
        words::STEP,
        words::ICON,
        words::PICTURE,
        words::COVER,
        words::CROP,
        words::BACKDROP,
    ];
    let others = [
        words::SCROLL_TIP,
        words::PICKED,
        words::PICKED_BOX,
        words::PICKED_TEXT,
        words::PICKED_ARROW,
        words::PICKED_BEND,
        words::PICKED_TIP,
        words::STEP_TIP,
    ];
    let hints = of_tools.iter().flat_map(|words| &words[1..]).chain(&others);
    for hint in hints {
        let w = desk.studio.measure(hint, Type::regular(15.0));
        assert!(w <= room, "{hint}: {w} of {room}");
    }
}

#[test]
fn a_growing_line_is_redrawn_only_at_its_end() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Pen);
    let sheet = desk.editor.sheet_place();
    let mut last = Change::Nothing;
    for (what, x) in [(Hand::Down, 10), (Hand::Drag, 300), (Hand::Drag, 310)] {
        // Not straight on, or the line would be one longer piece.
        let at = PxPoint::new(sheet.x + x, sheet.y + 100 + x % 100);
        last = desk.editor.hand(what, at, false, &desk.studio);
    }
    let is_small = |r: &PxRect| r.w < 100 && r.h < 100;
    assert!(
        matches!(&last, Change::Parts(parts) if parts.iter().all(is_small)),
        "{last:?}"
    );
}

#[test]
fn keys_that_the_words_have_no_use_for_go_to_the_picture() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((60, 60));
    desk.write("กด");
    // Nothing is selected, so people mean the picture, with the words on it.
    assert_eq!(desk.key(C, true), Some(Want::Copy));
    assert!(!desk.editor.is_writing());
    assert_eq!(desk.texts(), ["กด"]);
    desk.tool(Tool::Text);
    desk.click((60, 300));
    desk.write("ok");
    assert_eq!(desk.key(Z, true), None);
    assert!(!desk.editor.is_writing());
    assert_eq!(desk.texts(), ["กด"]);
    desk.click((60, 300));
    desk.write("ok");
    desk.key(0x41, true);
    let words = "ok".to_owned();
    assert_eq!(
        desk.key(C, true),
        Some(Want::CopyWords { words, cut: false })
    );
    assert!(desk.editor.is_writing());
}

#[test]
fn only_an_active_window_has_a_caret_and_wakes_up_for_it() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((60, 60));
    let later = Instant::now() + Duration::from_secs(1);
    assert!(matches!(
        desk.editor.step(later, true, true).1,
        Next::WaitFor(_)
    ));
    desk.editor.step(later, true, false);
    assert_eq!(desk.editor.step(later, true, false), (false, Next::Wait));
}

#[test]
fn closing_from_outside_takes_the_words_along_and_asks() {
    let mut desk = Desk::new(Home::Clipboard);
    desk.tool(Tool::Text);
    desk.click((60, 60));
    desk.write("กด");
    assert_eq!(desk.choose(EditorCommand::Close), None);
    assert!(desk.editor.is_asking() && !desk.editor.is_writing());
    assert_eq!(desk.texts(), ["กด"]);
    // The question does not blink away while the window closes after the answer.
    assert_eq!(desk.choose(EditorCommand::Lose), Some(Want::Close));
    assert!(desk.editor.is_asking());
}

/// What a tool is called, without its key.
fn called(words: [&str; 3]) -> &str {
    words[0].split(" (").next().unwrap_or_default()
}

#[test]
fn every_tool_in_every_state_of_the_editor_has_names_for_all_that_is_shown() {
    type Setup = fn(&mut Desk, Tool);
    /// An arrow was drawn, and now people have this tool in hand.
    fn drew(desk: &mut Desk, tool: Tool) {
        desk.tool(Tool::Arrow);
        desk.drag((50, 50), (200, 200));
        desk.choose(EditorCommand::Tool(tool));
    }
    let states: [(&str, Setup); 9] = [
        ("fresh", |_, _| {}),
        ("drew", drew),
        // Another tool would draw there instead of taking hold of the arrow.
        ("picked", |desk, _| {
            drew(desk, Tool::Arrow);
            desk.click((125, 125));
        }),
        ("writing", |desk, _| {
            desk.tool(Tool::Text);
            desk.click((100, 100));
            desk.write("abc");
        }),
        ("asking", |desk, tool| {
            drew(desk, tool);
            desk.choose(EditorCommand::Close);
        }),
        ("asking before the app ends", |desk, tool| {
            drew(desk, tool);
            desk.editor.expect(desk.editor.home, true);
            desk.choose(EditorCommand::Close);
        }),
        ("copied", |desk, _| {
            desk.editor.show_done(Done::Copied, desk.editor.revision());
        }),
        ("saved", |desk, _| {
            desk.editor.show_done(Done::Saved, desk.editor.revision());
        }),
        ("with a backdrop", |desk, _| {
            desk.choose(EditorCommand::Backdrop);
        }),
    ];
    let tools = [
        (Tool::Pen, words::PEN),
        (Tool::Highlighter, words::HIGHLIGHTER),
        (Tool::Arrow, words::ARROW),
        (Tool::Figure, words::FIGURE),
        (Tool::Text, words::TEXT),
        (Tool::Step, words::STEP),
        (Tool::Icon, words::ICON),
        (Tool::Picture, words::PICTURE),
        (Tool::Cover, words::COVER),
        (Tool::Crop, words::CROP),
    ];
    for home in [Home::Clipboard, Home::Set, Home::Pin] {
        let [question, lose, keep] = match home {
            Home::Clipboard => words::ASK_COPY,
            Home::Set => words::ASK_SET,
            Home::Pin => words::ASK_PIN,
        };
        for (tool, _) in tools {
            for (what, setup) in &states {
                let mut desk = Desk::new(home);
                // So that the icons do not open.
                desk.choose(EditorCommand::Icon(Icon::Tick));
                desk.choose(EditorCommand::Tool(tool));
                setup(&mut desk, tool);
                let label = format!("{home:?}, {tool:?}, {what}");
                let scene = assert_named(&desk.editor, &label);
                assert_eq!(scene.title, words::TITLE, "{label}");
                let said = names(&scene);
                let is = |name: &str| said.contains(&name);
                for (_, tool_words) in tools.iter().chain(&[(Tool::Pen, words::BACKDROP)]) {
                    assert!(is(called(*tool_words)), "{label}: {tool_words:?}");
                }
                // The tool in the hand is the one that is picked, and the backdrop is a switch.
                let in_hand = desk.editor.editing.tool();
                let (_, hand_words) = tools.iter().find(|(t, _)| *t == in_hand).unwrap();
                let picked = named(&scene, called(*hand_words));
                assert_eq!(picked.role, Role::Choice(true), "{label}");
                let has_backdrop = desk.editor.document().background().is_some();
                let backdrop = named(&scene, called(words::BACKDROP));
                assert_eq!(backdrop.role, Role::Switch(has_backdrop), "{label}");
                // Below the picture there are the colours, the question, or nothing.
                let is_asking = desk.editor.is_asking();
                assert_eq!(is(lose) && is(keep), is_asking, "{label}");
                let asked = if desk.editor.ends_app {
                    words::ASK_ENDS
                } else {
                    question
                };
                assert_eq!(is(asked), is_asking, "{label}");
                let colours = words::COLOURS.iter().filter(|c| is(c)).count();
                let is_on_marks = desk.editor.editing.picked() != Picked::Backdrop;
                let chooses = in_hand == Tool::Picture && is_on_marks && !is_asking;
                assert_eq!(is(words::BROWSE[0]), chooses, "{label}");
                let has_no_use =
                    matches!(in_hand, Tool::Picture | Tool::Cover | Tool::Crop) && is_on_marks;
                let wanted = if is_asking || has_no_use { 0 } else { 6 };
                assert_eq!(colours, wanted, "{label}");
                if colours > 0 {
                    let ring = words::COLOURS
                        .iter()
                        .filter(|c| named(&scene, c).role == Role::Choice(true));
                    assert_eq!(ring.count(), 1, "{label}");
                }
                // What the main button says now.
                let main = match (home, *what) {
                    (_, "copied") => words::COPIED,
                    (Home::Clipboard, _) => words::COPY,
                    (_, _) => words::DONE,
                };
                assert!(is(main), "{label}: {main}");
                // The words that replace what the tool does.
                assert_eq!(is(words::WRITING), *what == "writing", "{label}");
                assert_eq!(is(words::PICKED_ARROW), *what == "picked", "{label}");
                let news = desk.editor.news();
                let is_news = is_asking || matches!(*what, "copied" | "saved");
                assert_eq!(news.len(), usize::from(is_news), "{label}");
                assert!(news.iter().all(|words| is(words)), "{label}: {news:?}");
            }
        }
    }
}

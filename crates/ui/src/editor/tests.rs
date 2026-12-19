use std::time::Duration;

use domain::{document::Shape, picture::Picture};

use super::*;
use crate::panel::View;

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
        let scale = Scale::from_dpi(DPI);
        let pixels = vec![0xFFFF_FFFF; (size.w * size.h) as usize];
        let editing = Editing::new(Picture::new(size, pixels).unwrap(), scale.factor());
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
    assert_eq!(desk.editor.escape(), Some(Want::Close));
    desk.tool(Tool::Arrow);
    desk.drag((50, 50), (200, 200));
    assert_eq!(desk.choose(EditorCommand::Close), None);
    assert!(desk.editor.is_asking());
    // Esc takes the question back, and the work is still there.
    assert_eq!(desk.editor.escape(), None);
    assert!(!desk.editor.is_asking());
    assert_eq!(desk.marks(), 1);
    desk.editor.escape();
    assert_eq!(desk.choose(EditorCommand::Keep), Some(Want::Finish));
    desk.editor.escape();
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
    assert_eq!(desk.editor.escape(), Some(Want::Close));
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
    let bar = desk.editor.scale.rect_px(desk.editor.plan.colours());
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
    let (changed, next) = desk.editor.step(start, false);
    assert!(changed && next == Next::Frame);
    desk.editor.step(start + Duration::from_secs(1), false);
    assert_eq!(desk.editor.grown, 1.0);
    let (changed, next) = desk.editor.step(start + Duration::from_secs(1), false);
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
    assert_eq!(over(501, 50), (Cursor::Cross, false));
    assert_eq!(over(200, 150).0, Cursor::Move);
    assert_eq!(over(-300, 50).0, Cursor::Arrow);
}

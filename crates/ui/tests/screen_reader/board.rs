//! A small panel whose buttons, words and news a test can change.

use std::{borrow::Cow, cell::Cell};

use domain::geometry::{DipRect, DipSize};
use ui::{
    painter::Painter,
    panel::{Control, Kind, View},
    theme::Theme,
    voice::{Note, Role, Spoken},
};

/// What the buttons of `Board::new` are for.
pub const OPEN: u32 = 70;
pub const SOUND: u32 = 71;
pub const SMALL: u32 = 72;
pub const LARGE: u32 = 73;
pub const ERASE: u32 = 74;
pub const PARTLY: u32 = 75;
pub const HIDDEN: u32 = 76;
pub const CLOSE: u32 = 77;
pub const TEXT: u32 = 78;

const SIZE: DipSize = DipSize::new(400.0, 300.0);
/// Where people see the buttons that can be scrolled.
const SHELF: DipRect = DipRect::new(210.0, 50.0, 180.0, 40.0);
/// Where people see the lines.
const PAGE: DipRect = DipRect::new(10.0, 130.0, 380.0, 60.0);

#[derive(Clone)]
pub struct Button {
    pub command: u32,
    pub words: String,
    pub hint: &'static str,
    pub role: Role,
    pub place: DipRect,
    pub within: Option<DipRect>,
    pub is_off: bool,
    pub mouse_only: bool,
}

pub struct Board {
    pub title: String,
    pub buttons: Vec<Button>,
    pub notes: Vec<(u32, &'static str, DipRect)>,
    pub lines: Vec<String>,
    pub news: Vec<String>,
    /// How often somebody wanted to know what a button says.
    pub asked: Cell<usize>,
}

pub fn button(command: u32, words: &str, place: DipRect) -> Button {
    Button {
        command,
        words: words.to_owned(),
        hint: "",
        role: Role::Button,
        place,
        within: None,
        is_off: false,
        mouse_only: false,
    }
}

fn row(y: f32, column: u8) -> DipRect {
    DipRect::new(10.0 + 100.0 * f32::from(column), y, 90.0, 30.0)
}

impl Board {
    /// One of everything that a panel can have on it.
    pub fn new() -> Self {
        let on_shelf = |command, words, place| Button {
            within: Some(SHELF),
            ..button(command, words, place)
        };
        Self {
            title: "กระดาน".to_owned(),
            buttons: vec![
                Button {
                    hint: "หน้าต่างใหม่",
                    ..button(OPEN, "เปิด (Ctrl+O)", row(10.0, 0))
                },
                Button {
                    role: Role::Switch(false),
                    ..button(SOUND, "เสียง", row(10.0, 1))
                },
                Button {
                    role: Role::Choice(true),
                    ..button(SMALL, "เล็ก", row(10.0, 2))
                },
                Button {
                    role: Role::Choice(false),
                    ..button(LARGE, "ใหญ่", row(10.0, 3))
                },
                Button {
                    is_off: true,
                    ..button(ERASE, "ลบ", row(50.0, 0))
                },
                // Half of it lies outside the shelf, and all of the next one.
                on_shelf(PARTLY, "ภาพ 1", DipRect::new(210.0, 70.0, 90.0, 40.0)),
                on_shelf(HIDDEN, "ภาพ 2", DipRect::new(310.0, 90.0, 80.0, 30.0)),
                Button {
                    mouse_only: true,
                    ..button(CLOSE, "ปิด", row(50.0, 1))
                },
                Button {
                    role: Role::Lines,
                    ..button(TEXT, "ข้อความ", PAGE)
                },
            ],
            notes: vec![(4, "วันนี้", DipRect::new(10.0, 100.0, 200.0, 20.0))],
            lines: ["หนึ่ง", "สอง", "สาม"].map(str::to_owned).into(),
            news: Vec::new(),
            asked: Cell::default(),
        }
    }

    /// As many things as on the largest panels of the app: a full set of pictures and a long text.
    pub fn large() -> Self {
        let mut board = Self::new();
        let spot =
            |i: u32| DipRect::new((i % 20) as f32 * 20.0, (i / 20) as f32 * 20.0, 18.0, 18.0);
        let more = (0..60).map(|i| button(1000 + i, "ภาพในชุด (Delete)", spot(i)));
        board.buttons.extend(more);
        board.lines = vec![
            "ข้อความหนึ่งบรรทัดที่อ่านได้จากภาพ".to_owned();
            100
        ];
        board
    }

    pub fn empty(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            buttons: Vec::new(),
            notes: Vec::new(),
            lines: Vec::new(),
            news: Vec::new(),
            asked: Cell::default(),
        }
    }

    pub fn button(&mut self, command: u32) -> Option<&mut Button> {
        self.buttons.iter_mut().find(|b| b.command == command)
    }

    pub fn turn_off(&mut self, command: u32) {
        if let Some(button) = self.button(command) {
            button.is_off = true;
        }
    }

    pub fn set_role(&mut self, command: u32, role: Role) {
        if let Some(button) = self.button(command) {
            button.role = role;
        }
    }

    /// Picks this one, and none of the others any more.
    pub fn choose(&mut self, command: u32) {
        for button in &mut self.buttons {
            if matches!(button.role, Role::Choice(_)) {
                button.role = Role::Choice(button.command == command);
            }
        }
    }
}

impl View for Board {
    type Command = u32;

    fn size(&self) -> DipSize {
        SIZE
    }

    fn controls(&self) -> Vec<Control<u32>> {
        let control = |b: &Button| Control {
            kind: if b.is_off { Kind::Off } else { Kind::Plain },
            within: b.within,
            mouse_only: b.mouse_only,
            ..Control::plain(b.command, b.place)
        };
        self.buttons.iter().map(control).collect()
    }

    fn paint(&self, _: &Painter, _: &Theme) {}

    fn paint_control(&self, _: &Control<u32>, _: bool, _: &Painter, _: &Theme) {}

    fn title(&self) -> Cow<'_, str> {
        self.title.as_str().into()
    }

    fn spoken(&self, c: &Control<u32>) -> Spoken {
        self.asked.set(self.asked.get() + 1);
        let button = self.buttons.iter().find(|b| b.command == c.command);
        button.map_or(Spoken::new(""), |b| {
            Spoken::new(&b.words).hint(b.hint).role(b.role)
        })
    }

    fn notes(&self) -> Vec<Note> {
        let notes = self.notes.iter();
        let mut all: Vec<Note> = notes
            .map(|(n, words, at)| Note::new(*n, *words, *at))
            .collect();
        all.extend(self.lines.iter().enumerate().map(|(i, words)| {
            let place = DipRect::new(PAGE.x, PAGE.y + 25.0 * i as f32, PAGE.w, 25.0);
            Note::line(i, self.lines.len(), words, place, PAGE)
        }));
        all
    }

    fn news(&self) -> Vec<String> {
        self.news.clone()
    }
}

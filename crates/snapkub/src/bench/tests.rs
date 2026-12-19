//! The windows of a capture working together, on a stage where nobody sees them.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use application::{
    edit::Tool,
    pictures::{Copied, Tools},
    ports::{PortError, Screen, ScreenSource, TextLine, TextReading},
};
use domain::geometry::{PxPoint, PxSize};
use platform::{
    codec::PngCodec,
    event_loop,
    host::Host,
    screens::Desk,
    set_store::SetFolder,
    stage::{Actor, Stage},
};
use ui::{
    badge::Disc,
    card,
    editor::EditorCommand,
    painter::Workshop,
    panel::{Panel, View},
    text_panel::{TextCommand, TextPanel},
};

use super::*;
use crate::{editor_window::EditorWindow, placing};

const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;
const A: u16 = 0x41;
const C: u16 = 0x43;
const X: u16 = 0x58;

const SIZE: PxSize = PxSize::new(300, 200);
const GREY: u32 = 0xff80_8080;

struct Plain;

impl ScreenSource for Plain {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let count = (place.w * place.h) as usize;
        Ok(Picture::new(place.size(), vec![0xffe0_e0e0; count])?)
    }
}

/// The app without its tray and its frozen screens. Dropped from top to bottom.
struct Rig {
    bench: Bench,
    asks: Vec<Ask>,
    is_choosing: bool,
    next: Next,
    _host: Host,
    home: PathBuf,
    stage: Stage,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
        let _ = std::fs::remove_file(self.home.with_extension("cmd"));
    }
}

impl Rig {
    fn new() -> Self {
        let stage = Stage::enter().unwrap();
        let host = Host::new().unwrap();
        let workshop = Rc::new(Workshop::default());
        let kit = Kit {
            workshop: workshop.clone(),
            source: Arc::new(Plain),
            preferences: Preferences {
                dark: false,
                calm: true,
                high_contrast: false,
            },
        };
        let name = format!("snapkub-bench-{}", std::process::id());
        let home = std::env::temp_dir().join(name);
        let slow_reader = home.with_extension("cmd");
        std::fs::write(&slow_reader, "@echo off\r\n:on\r\ngoto on\r\n").unwrap();
        let pictures = Pictures::new(Tools {
            codec: Rc::new(PngCodec),
            store: Rc::new(SetFolder::under(home.clone())),
            clipboard: host.clipboard().unwrap(),
            badge: Rc::new(Disc::new(workshop)),
            heading: |n| format!("{n}"),
        });
        Self {
            bench: Bench::new(
                pictures,
                Saver::new(host.waker()),
                // Reads until a test says what the picture holds, or that it cannot be read.
                Reader::new(host.waker()).with_program(slow_reader),
                kit,
            ),
            asks: Vec::new(),
            is_choosing: false,
            next: Next::Wait,
            _host: host,
            home,
            stage,
        }
    }

    /// Lets the app run for a while, as the app's own loop does.
    fn run(&mut self, millis: u64) {
        let end = Instant::now() + Duration::from_millis(millis);
        event_loop::run(|| {
            let (asks, next) = self.bench.turn(Instant::now(), self.is_choosing);
            self.asks.extend(asks);
            self.next = next;
            if Instant::now() < end {
                next.sooner(Next::WaitFor(Duration::from_millis(5)))
            } else {
                Next::Quit
            }
        });
    }

    /// Long enough for a window to close.
    fn settle(&mut self) {
        self.run(250);
    }

    fn capture(&mut self) {
        let count = (SIZE.w * SIZE.h) as usize;
        self.bench.receive(Cut {
            picture: Picture::new(SIZE, vec![GREY; count]).unwrap(),
            area: PxRect::new(40, 40, SIZE.w, SIZE.h),
            is_seen: false,
            dpi: 96,
            card: placing::in_the_corner(card::SIZE, self.bench.text_place())
                .map(|stand| (stand, None)),
        });
        self.run(20);
    }

    fn capture_and_edit(&mut self) {
        self.capture();
        self.bench.edit_latest();
        self.run(20);
    }

    fn actor(&self) -> Actor {
        self.stage.listed().unwrap()
    }

    fn editor(&self) -> &EditorWindow {
        self.bench.easel.window().unwrap()
    }

    fn is_editing(&self) -> bool {
        self.bench.easel.window().is_some()
    }

    fn choose(&mut self, command: EditorCommand) {
        let at = self.editor().button(command).unwrap();
        self.actor().click(at);
        self.run(20);
    }

    fn on_picture(&self, x: i32, y: i32) -> PxPoint {
        let corner = self.editor().picture_corner();
        PxPoint::new(corner.x + x, corner.y + y)
    }

    /// Covers the first corner of the picture.
    fn cover(&mut self) {
        self.choose(EditorCommand::Tool(Tool::Cover));
        let (from, to) = (self.on_picture(20, 20), self.on_picture(200, 200));
        self.actor().drag(from, to);
        self.run(20);
        assert!(self.editor().is_dirty());
    }

    fn type_on_picture(&mut self, words: &str) {
        self.choose(EditorCommand::Tool(Tool::Text));
        let at = self.on_picture(60, 60);
        self.actor().click(at);
        // At once, as a quick hand does.
        self.actor().letters(words);
        self.run(20);
    }

    fn read_from_card(&mut self) {
        self.capture();
        self.bench.follow_card(CardCommand::Read);
        self.run(20);
    }

    /// The reader found these words, one line below the other.
    fn found(&mut self, lines: &[&str]) {
        let lines = lines.iter().enumerate().map(|(i, text)| TextLine {
            place: PxRect::new(10, 10 + 30 * i as i32, 120, 20),
            text: (*text).to_owned(),
        });
        self.bench.texts.pretend_to_read(&TextReading {
            lines: lines.collect(),
            is_partial: false,
        });
        self.run(20);
    }

    fn text_panel(&self) -> &Panel<TextPanel> {
        self.bench.texts.panel().unwrap()
    }

    fn reader(&self) -> Actor {
        self.stage.standing_at(self.text_panel().place()).unwrap()
    }

    fn copied_words(&self) -> Option<String> {
        self.text_panel().copied_words(100)
    }

    fn pins(&self) -> usize {
        self.bench.pins.count()
    }

    fn latest(&self) -> Picture {
        self.bench.pictures.latest().unwrap().picture().unwrap()
    }

    fn first_of_set(&self) -> Picture {
        let set = self.bench.pictures.open_set().unwrap();
        let shelf = self.bench.pictures.shelf_of(set.items()[0].id);
        shelf.unwrap().picture().unwrap()
    }
}

fn is_covered(picture: &Picture) -> bool {
    // Small pictures look larger in the editor than they are.
    picture.argb()[(40 * SIZE.w + 40) as usize] != GREY
}

#[test]
fn pinning_answers_the_question_before_the_end_and_the_app_stays_for_the_pin() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.cover();
    assert!(!rig.bench.may_quit());
    rig.run(20);
    assert!(rig.editor().is_asking());
    rig.choose(EditorCommand::Pin);
    rig.settle();
    assert!(!rig.is_editing() && rig.pins() == 1);
    assert!(!rig.asks.contains(&Ask::Quit));
    // What was covered on the pin is not ready to paste either.
    assert!(is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
}

#[test]
fn the_app_ends_once_the_file_is_there_and_not_before() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.cover();
    rig.bench.easel.pretend_to_save(&rig.bench.pictures);
    assert!(!rig.bench.may_quit());
    rig.settle();
    assert!(rig.is_editing() && rig.asks.is_empty());
    rig.bench.easel.saved(&mut rig.bench.pictures);
    rig.settle();
    assert!(!rig.is_editing());
    assert_eq!(rig.asks, [Ask::Quit]);
    assert!(is_covered(&rig.latest()));
}

#[test]
fn a_new_capture_means_that_the_app_does_not_end() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.cover();
    assert!(!rig.bench.may_quit());
    rig.run(20);
    rig.bench.make_room();
    rig.run(20);
    // The question is still there, and its answer only closes the editor.
    assert!(rig.editor().is_asking());
    rig.actor().key(ENTER);
    rig.settle();
    assert!(!rig.is_editing() && rig.asks.is_empty());
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
}

#[test]
fn a_picture_that_joins_a_set_while_people_edit_it_is_edited_there() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.bench.follow_card(CardCommand::More);
    rig.run(20);
    rig.cover();
    rig.choose(EditorCommand::Main);
    rig.settle();
    assert!(!rig.is_editing());
    assert!(is_covered(&rig.first_of_set()) && is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(1));
}

#[test]
fn a_picture_that_leaves_its_set_while_people_edit_it_is_copied_instead() {
    let mut rig = Rig::new();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture();
    rig.bench.edit_latest();
    rig.run(20);
    rig.cover();
    rig.bench.follow_card(CardCommand::Alone);
    rig.run(20);
    rig.choose(EditorCommand::Main);
    assert!(!rig.editor().is_dirty());
    assert!(is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
}

#[test]
fn an_edited_pin_comes_back_and_what_it_hid_cannot_be_pasted() {
    let mut rig = Rig::new();
    rig.capture();
    rig.bench.follow_card(CardCommand::Pin);
    rig.run(20);
    assert_eq!(rig.pins(), 1);
    rig.bench.pins.pick_first();
    rig.settle();
    assert_eq!(rig.pins(), 0);
    rig.cover();
    // The frozen screens of a capture are up when the editor closes.
    rig.is_choosing = true;
    rig.choose(EditorCommand::Main);
    rig.settle();
    assert_eq!(rig.pins(), 0);
    rig.is_choosing = false;
    rig.settle();
    assert_eq!(rig.pins(), 1);
    assert!(is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
}

#[test]
fn the_next_editor_waits_until_the_frozen_screens_are_gone() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.capture();
    rig.is_choosing = true;
    rig.bench.edit_latest();
    rig.settle();
    assert!(rig.stage.listed().is_none());
    rig.is_choosing = false;
    rig.settle();
    assert!(rig.stage.listed().is_some());
}

#[test]
fn a_minimised_editor_comes_back_where_it_was() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    let before = rig.actor().place();
    rig.actor().minimise();
    rig.settle();
    assert_ne!(rig.actor().place(), before);
    // It may be drawn anew meanwhile.
    rig.bench.set_preferences(Preferences {
        dark: true,
        calm: true,
        high_contrast: false,
    });
    rig.run(20);
    rig.bench
        .show_latest(placing::in_the_corner(card::SIZE, None));
    rig.run(20);
    rig.bench.edit_latest();
    rig.settle();
    assert_eq!(rig.actor().place(), before);
}

#[test]
fn letters_right_after_the_click_are_not_lost() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.type_on_picture("กด");
    assert!(rig.editor().is_dirty());
    // The copy takes the words along, although the text box is still open.
    rig.actor().ctrl(C);
    rig.run(20);
    assert!(!rig.editor().is_dirty());
    assert!(rig.latest().argb().iter().any(|pixel| *pixel != GREY));
}

#[test]
fn closing_while_people_type_asks_about_the_words() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.type_on_picture("กด");
    rig.actor().close();
    rig.run(20);
    assert!(rig.editor().is_asking());
    // Esc goes back to the picture with the words on it.
    rig.actor().key(ESC);
    rig.run(20);
    assert!(!rig.editor().is_asking() && rig.editor().is_dirty());
}

#[test]
fn words_that_could_not_be_copied_are_not_cut_out() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.type_on_picture("กด");
    rig.actor().ctrl(A);
    rig.actor().ctrl(X);
    Stage::while_clipboard_is_held(|| rig.run(400)).unwrap();
    assert!(rig.editor().is_dirty());
    assert_eq!(rig.asks, [Ask::Tell(notice::COPY_FAILED.to_owned())]);
}

#[test]
fn an_open_text_box_does_not_keep_the_app_awake() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.type_on_picture("กด");
    rig.settle();
    assert_eq!(rig.next, Next::Wait);
    assert!(rig.bench.easel.is_still() || rig.editor().is_active());
}

#[test]
fn an_edit_is_copied_as_soon_as_the_other_program_lets_go_of_the_clipboard() {
    let mut rig = Rig::new();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture_and_edit();
    rig.cover();
    Stage::while_clipboard_is_held(|| {
        rig.choose(EditorCommand::Main);
        rig.settle();
        // The set has the edit. It just cannot be pasted yet, and nothing says so.
        assert!(!rig.is_editing());
        assert_eq!(rig.bench.pictures.copied(), Copied::No);
    })
    .unwrap();
    rig.run(800);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(2));
    // Nobody has to hear about it.
    assert_eq!(rig.asks, [Ask::Capture]);
}

#[test]
fn the_text_of_the_latest_picture_comes_up_where_its_card_was() {
    let mut rig = Rig::new();
    rig.capture();
    let card = rig.bench.card.as_ref().unwrap().place();
    rig.bench.follow_card(CardCommand::Read);
    rig.run(20);
    assert_eq!(lower_right(rig.text_panel().place()), lower_right(card));
    assert!(rig.bench.texts.is_reading());
    rig.settle();
    assert!(rig.bench.card.is_none());
}

#[test]
fn ctrl_c_copies_all_of_the_text_as_people_left_it() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["รวม 1,400 บาท", "Total"]);
    rig.reader().ctrl(C);
    rig.run(20);
    let all = rig.copied_words();
    assert_eq!(all.as_deref(), Some("รวม 1,400 บาท\r\nTotal"));
    // The first line is corrected, and the keyboard stays in it.
    let lines = rig.text_panel().view.controls();
    let lines = lines.iter().find(|c| c.command == TextCommand::Lines);
    let first = lines.unwrap().place;
    let at = rig.text_panel().scale().px(1.0);
    let corner = rig.text_panel().scale().rect_px(first).origin();
    rig.reader()
        .click(PxPoint::new(corner.x + at, corner.y + 10 * at));
    rig.reader().letters("ยอด");
    rig.run(20);
    rig.reader().ctrl(C);
    rig.run(20);
    let all = rig.copied_words();
    assert_eq!(all.as_deref(), Some("ยอดรวม 1,400 บาท\r\nTotal"));
    assert!(rig.asks.is_empty());
}

#[test]
fn a_picture_that_cannot_be_read_says_so_and_can_be_tried_again() {
    let mut rig = Rig::new();
    rig.read_from_card();
    let edge = rig.text_panel().place().bottom();
    rig.bench.texts.pretend_to_fail();
    rig.run(20);
    // The panel is lower now, and stands where it stood.
    assert_eq!(rig.text_panel().place().bottom(), edge);
    assert!(!rig.bench.texts.is_reading());
    assert_eq!(rig.next, Next::Wait);
    let again = rig.text_panel().view.controls();
    let again = again.iter().find(|c| c.command == TextCommand::TryAgain);
    let at = rig.text_panel().scale().rect_px(again.unwrap().place);
    rig.reader().click(at.middle());
    rig.run(20);
    assert!(rig.bench.texts.is_reading());
    assert!(rig.asks.is_empty());
}

#[test]
fn closing_the_panel_ends_the_reading() {
    let mut rig = Rig::new();
    rig.read_from_card();
    assert!(rig.bench.texts.is_reading());
    rig.reader().key(ESC);
    rig.run(0);
    assert!(!rig.bench.texts.is_reading());
    rig.settle();
    assert!(rig.bench.texts.panel().is_none());
    assert!(rig.bench.is_resting());
}

#[test]
fn the_reader_gets_the_picture_as_people_see_it_in_the_editor() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.cover();
    rig.choose(EditorCommand::Read);
    let shelf = rig.bench.texts.shelf().unwrap().clone();
    assert!(is_covered(&shelf.picture().unwrap()));
    assert!(shelf.is_packed());
    // The editor stays as it was, with work in it that is not copied yet.
    assert!(rig.is_editing() && rig.editor().is_dirty());
    assert!(!is_covered(&rig.latest()));
}

#[test]
fn another_picture_takes_the_place_of_the_one_in_the_panel() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["one"]);
    let before = lower_right(rig.text_panel().place());
    rig.capture();
    let card = rig.bench.card.as_ref().unwrap().place();
    // The card does not lie on the text.
    assert!(card.intersect(rig.text_panel().place()).is_none());
    rig.bench.follow_card(CardCommand::Read);
    rig.run(20);
    assert!(rig.bench.texts.is_reading());
    assert_eq!(rig.text_panel().view.all_text(), "");
    assert_eq!(lower_right(rig.text_panel().place()), before);
}

#[test]
fn the_text_and_the_bar_of_the_set_stand_side_by_side() {
    let mut rig = Rig::new();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture();
    rig.bench.follow_card(CardCommand::Read);
    rig.settle();
    let (bar, text) = (rig.bench.set.place(), rig.bench.texts.place());
    assert!(bar.unwrap().intersect(text.unwrap()).is_none());
}

#[test]
fn text_that_cannot_be_copied_is_not_called_copied() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["one"]);
    rig.reader().ctrl(C);
    Stage::while_clipboard_is_held(|| rig.run(400)).unwrap();
    assert_eq!(rig.asks, [Ask::Tell(notice::COPY_FAILED.to_owned())]);
    assert_eq!(rig.text_panel().view.all_text(), "one");
}

//! The windows of a capture working together, on a stage where nobody sees them.

mod keyboard;
mod pages;
mod texts;

use std::{
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use application::{
    edit::Tool,
    pictures::{Copied, Tools},
    ports::{PictureCodec, PortError, PrivateSpots, Screen, ScreenSource, TextLine, TextReading},
};
use domain::geometry::{PxPoint, PxSize, Scale};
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
/// Something private.
const SPOT: PxRect = PxRect::new(20, 20, 180, 40);

/// Stands in for the file dialog. It hands over the file next to it as soon as there is one.
const DIALOG: &str =
    "@echo off\r\n:on\r\nif not exist \"%~dpn0.bin\" goto on\r\ntype \"%~dpn0.bin\"\r\n";

#[derive(Default)]
struct Plain {
    /// Nobody may look at the screen, as while the PC is locked.
    is_locked: AtomicBool,
    /// People chose another scale for their screens.
    scale: Mutex<Option<Scale>>,
}

impl ScreenSource for Plain {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        let mut screens = Desk.screens()?;
        if let Some(scale) = *self.scale.lock().unwrap_or_else(PoisonError::into_inner) {
            screens.iter_mut().for_each(|screen| screen.scale = scale);
        }
        Ok(screens)
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        if self.is_locked.load(Relaxed) {
            return Err(PortError::BadPicture);
        }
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
    screen: Arc<Plain>,
    _host: Host,
    home: PathBuf,
    stage: Stage,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
        for end in ["cmd", "open.cmd", "open.bin"] {
            let _ = std::fs::remove_file(self.home.with_extension(end));
        }
    }
}

impl Rig {
    fn new() -> Self {
        let stage = Stage::enter().unwrap();
        let host = Host::new().unwrap();
        let workshop = Rc::new(Workshop::default());
        let screen = Arc::new(Plain::default());
        let kit = Kit {
            workshop: workshop.clone(),
            source: screen.clone(),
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
        let dialog = home.with_extension("open.cmd");
        std::fs::write(&dialog, DIALOG).unwrap();
        let pictures = Pictures::new(Tools {
            codec: Rc::new(PngCodec),
            store: Rc::new(SetFolder::under(home.clone())),
            clipboard: host.clipboard().unwrap(),
            badge: Rc::new(Disc::new(workshop)),
            heading: |step, _| format!("{step:?}"),
        });
        Self {
            bench: Bench::new(
                pictures,
                Saver::new(host.waker()),
                // Open until a test chooses a picture.
                Opener::new(host.waker()).with_program(dialog),
                // Reads until a test says what the picture holds, or that it cannot be read.
                Reader::new(host.waker()).with_program(slow_reader.clone()),
                // The same for what is private in it.
                Reader::new(host.waker()).with_program(slow_reader),
                kit,
            ),
            asks: Vec::new(),
            is_choosing: false,
            next: Next::Wait,
            screen,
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

    /// People choose this picture in the file dialog.
    fn choose_file(&mut self, picture: &Picture) {
        let png = PngCodec.encode(picture).unwrap();
        let mut sent = (png.len() as u64).to_le_bytes().to_vec();
        sent.extend_from_slice(&png);
        // Whole from the first moment at which it can be seen.
        let made = self.home.with_extension("open.new");
        std::fs::write(&made, sent).unwrap();
        std::fs::rename(&made, self.home.with_extension("open.bin")).unwrap();
        let since = Instant::now();
        while self.bench.opener.is_asking() {
            assert!(since.elapsed() < Duration::from_secs(20), "no answer");
            self.run(20);
        }
    }

    fn on_picture(&self, x: i32, y: i32) -> PxPoint {
        let corner = self.editor().picture_corner();
        PxPoint::new(corner.x + x, corner.y + y)
    }

    /// The finder found these places, and nothing else.
    fn find(&mut self, places: &[PxRect], is_partial: bool) {
        let places = places.to_vec();
        let (easel, mut around) = self.bench.easel();
        easel.pretend_to_find(Some(PrivateSpots { places, is_partial }), &mut around);
        self.run(20);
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

    /// Puts the caret into the first line of the text.
    fn click_first_line(&mut self) {
        let panel = self.text_panel();
        let controls = panel.view.controls();
        let lines = controls.iter().find(|c| c.command == TextCommand::Lines);
        let lines = panel.scale().rect_px(lines.unwrap().place);
        let first = PxPoint::new(lines.middle().x, lines.y + panel.scale().px(10.0));
        self.reader().click(first);
        self.run(20);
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
    assert!(rig.actor().is_minimised());
    rig.bench
        .show_latest(placing::in_the_corner(card::SIZE, None));
    rig.run(20);
    rig.bench.edit_latest();
    rig.settle();
    assert_eq!(rig.actor().place(), before);
}

#[test]
fn the_minimise_button_takes_the_shadow_along_and_both_come_back() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.settle();
    let (before, seen) = (rig.actor().place(), rig.stage.shown().len());
    rig.choose(EditorCommand::Minimise);
    // Drawing it anew while it is down leaves it there.
    rig.settle();
    assert!(rig.actor().is_minimised());
    assert_ne!(rig.actor().place(), before);
    assert_eq!(rig.stage.shown().len(), seen - 1);
    rig.bench
        .show_latest(placing::in_the_corner(card::SIZE, None));
    rig.run(20);
    rig.bench.edit_latest();
    rig.settle();
    assert!(!rig.actor().is_minimised());
    assert_eq!(rig.actor().place(), before);
    assert_eq!(rig.stage.shown().len(), seen);
}

#[test]
fn a_double_click_on_the_top_fills_the_screen_and_the_next_editor_does_too() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.settle();
    let usual = rig.actor().place();
    // Beside the buttons, where the window can be held.
    let undo = rig.editor().button(EditorCommand::Undo).unwrap();
    let top = PxPoint::new(undo.x - 80, undo.y);
    rig.actor().click_in_turn(top);
    rig.run(20);
    assert!(!rig.editor().fills_screen());
    rig.actor().click_in_turn(top);
    rig.settle();
    assert!(rig.editor().fills_screen());
    let full = rig.actor().place();
    assert!(full.w > usual.w && full.h > usual.h, "{full:?}");
    assert_eq!(rig.asks, [Ask::FillScreen(true)]);
    rig.actor().key(ESC);
    rig.settle();
    assert!(!rig.is_editing());
    rig.capture_and_edit();
    rig.settle();
    assert!(rig.editor().fills_screen());
    assert_eq!(rig.actor().place(), full);
    // A drag there only moves the window, and the click after it is a first one.
    let undo = rig.editor().button(EditorCommand::Undo).unwrap();
    let top = PxPoint::new(undo.x - 80, undo.y);
    let moved = PxPoint::new(top.x + 30, top.y);
    rig.actor().drag(top, moved);
    rig.settle();
    rig.actor().click_in_turn(top);
    rig.run(20);
    assert!(rig.editor().fills_screen());
    // Going back takes it to where it stood before.
    rig.actor().key(0x7A);
    rig.settle();
    assert_eq!(rig.actor().place(), usual);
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
    assert_eq!(rig.editor().warning(), Some(notice::COPY_FAILED));
    assert_eq!(rig.asks, []);
}

#[test]
fn what_did_not_work_is_said_on_the_card_while_there_is_one() {
    let mut rig = Rig::new();
    for _ in 0..20 {
        rig.capture();
        rig.bench.follow_card(CardCommand::Pin);
    }
    rig.capture();
    rig.bench.follow_card(CardCommand::Pin);
    assert_eq!(rig.asks, []);
    rig.bench.drop_card();
    rig.bench.follow_card(CardCommand::Pin);
    rig.run(20);
    assert_eq!(rig.asks, [Ask::Tell(notice::TOO_MANY_PINS.to_owned())]);
}

#[test]
fn a_click_on_the_picture_of_the_card_opens_the_editor() {
    let mut rig = Rig::new();
    rig.capture();
    let card = rig.bench.card.as_ref().unwrap();
    let (place, picture) = (card.place(), card.landing().middle());
    let at = PxPoint::new(picture.x - place.x, picture.y - place.y);
    rig.stage.standing_at(place).unwrap().click(at);
    rig.run(40);
    assert!(rig.is_editing());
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
fn what_is_private_is_covered_at_the_push_of_a_button() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    rig.choose(EditorCommand::FindPrivate);
    assert!(rig.bench.finder.is_reading());
    // Nothing goes out before that is done, or people would send what they asked to cover.
    for command in [EditorCommand::Main, EditorCommand::Save, EditorCommand::Pin] {
        rig.choose(command);
        assert_eq!(rig.editor().warning(), Some(notice::STILL_FINDING));
        assert!(rig.is_editing() && !rig.bench.saver.is_asking());
    }
    rig.find(&[SPOT, PxRect::new(20, 120, 200, 20)], false);
    let words = notice::covered(2);
    assert_eq!(rig.editor().warning(), Some(&*words));
    assert!(is_covered(&rig.editor().finished().unwrap()));
    rig.choose(EditorCommand::Undo);
    assert!(!rig.editor().has_covers());
    rig.choose(EditorCommand::Redo);
    rig.choose(EditorCommand::Main);
    assert!(is_covered(&rig.latest()));
}

#[test]
fn the_app_never_says_that_a_picture_is_safe() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    let mut said = |places: &[PxRect], is_partial| {
        rig.choose(EditorCommand::FindPrivate);
        rig.find(places, is_partial);
        rig.editor().warning().map(str::to_owned)
    };
    assert_eq!(said(&[], false).as_deref(), Some(notice::FOUND_NOTHING));
    let partly = Some(notice::FOUND_NOTHING_THERE);
    assert_eq!(said(&[], true).as_deref(), partly);
    assert_eq!(said(&[SPOT], true), Some(notice::covered_partly(1)));
    assert_eq!(said(&[], false).as_deref(), Some(notice::FOUND_NO_MORE));
    rig.choose(EditorCommand::FindPrivate);
    let (easel, mut around) = rig.bench.easel();
    easel.pretend_to_find(None, &mut around);
    assert_eq!(rig.editor().warning(), Some(notice::FIND_FAILED));
}

#[test]
fn a_picture_that_changed_meanwhile_is_looked_through_again() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.cover();
    rig.choose(EditorCommand::FindPrivate);
    rig.choose(EditorCommand::Undo);
    rig.find(&[SPOT], false);
    assert!(rig.bench.finder.is_reading() && !rig.editor().has_covers());
    // It can be stopped, but not by the second half of a double click.
    rig.choose(EditorCommand::StopFinding);
    assert!(rig.bench.finder.is_reading());
    rig.run(u64::from(double_click_time().subsec_millis()) + 50);
    rig.choose(EditorCommand::StopFinding);
    assert!(!rig.bench.finder.is_reading());
    rig.choose(EditorCommand::FindPrivate);
    rig.find(&[SPOT], false);
    assert!(rig.editor().has_covers() && is_covered(&rig.latest()));
    // It goes with the editor, which does not ask, because the covered picture is on the clipboard.
    rig.choose(EditorCommand::FindPrivate);
    rig.choose(EditorCommand::Close);
    rig.settle();
    assert!(!rig.is_editing() && !rig.bench.finder.is_reading());
}

#[test]
fn a_picture_from_a_file_lands_on_the_picture_that_is_being_edited() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Picture));
    assert!(rig.bench.opener.is_asking());
    // One dialog at a time. The second half of a double click is no new wish.
    rig.choose(EditorCommand::Browse);
    assert_eq!(rig.editor().warning(), None);
    rig.run(u64::from(double_click_time().subsec_millis()) + 50);
    rig.choose(EditorCommand::Browse);
    assert_eq!(rig.editor().warning(), Some(notice::BROWSE_OPEN));
    // Work goes on while it is open.
    rig.cover();
    let red = Picture::new(PxSize::new(40, 20), vec![0xFFFF_0000; 800]).unwrap();
    rig.choose_file(&red);
    let out = rig.editor().finished().unwrap();
    assert_eq!(out.pixel(PxPoint::new(150, 100)), Some(0xFFFF_0000));
    assert!(is_covered(&out));
    assert_eq!(out.pixel(PxPoint::new(250, 100)), Some(GREY));
    assert_eq!(rig.asks, []);
}

#[test]
fn the_file_dialog_goes_when_the_editor_goes() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Picture));
    assert!(rig.bench.opener.is_asking());
    rig.choose(EditorCommand::Close);
    rig.settle();
    assert!(!rig.is_editing() && !rig.bench.opener.is_asking());
    assert_eq!(rig.asks, []);
}

#[test]
fn the_next_editor_begins_with_the_font_that_people_chose() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Text));
    rig.choose(EditorCommand::Fonts);
    // The first one after ours.
    rig.choose(EditorCommand::Font(2));
    let choices = rig.editor().choices().clone();
    assert!(choices.letters.font.is_some());
    assert_eq!(rig.asks, [Ask::Keep(choices.clone())]);
    rig.actor().key(ESC);
    rig.settle();
    assert!(!rig.is_editing());
    rig.capture_and_edit();
    assert_eq!(*rig.editor().choices(), choices);
    assert_eq!(rig.editor().tool(), Tool::Text);
    assert_eq!(rig.asks.len(), 1);
}

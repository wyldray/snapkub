//! Web pages that arrive while people do something else.

use application::pictures::{Copies, Page};
use domain::{
    picture_set::MAX_PICTURES,
    web::{Device, Look},
};

use super::*;

fn page(device: Device) -> Page {
    let screen = device.size();
    let size = PxSize::new(screen.w / 4, screen.h / 4);
    let count = (size.w * size.h) as usize;
    let picture = Picture::new(size, vec![0xff20_60a0; count]).unwrap();
    Page {
        png: PngCodec.encode(&picture).unwrap(),
        size,
        look: Look { device, dpi: 96 },
    }
}

impl Rig {
    /// The pages are there that people asked for when they had copied `since`.
    fn receive(&mut self, devices: &[Device], since: Copies) {
        let quietly = self.bench.has_newer(since);
        let mut pages: Vec<_> = devices.iter().map(|device| page(*device)).collect();
        if pages.len() > 1 {
            self.bench
                .receive_pages(pages, quietly, Keyboard::WhenClicked);
        } else {
            let stand = placing::in_the_corner(card::SIZE, None);
            self.bench.receive_page(pages.remove(0), quietly, stand);
        }
        self.run(20);
    }

    fn fill_set(&mut self, count: usize) {
        while self.set() < count {
            let picture = Picture::new(PxSize::new(8, 8), vec![GREY; 64]).unwrap();
            self.bench.pictures.take(picture, 96);
        }
    }

    fn last_of_set(&self) -> Picture {
        let id = self.bench.pictures.latest_step().unwrap();
        let shelf = self.bench.pictures.shelf_of(id).unwrap();
        shelf.picture().unwrap()
    }

    fn set(&self) -> usize {
        self.bench.pictures.open_set().map_or(0, |set| set.len())
    }

    /// Whether the board of the set is there, and whether its bar is.
    fn shows(&self) -> (bool, bool) {
        self.bench.set.shows()
    }
}

/// People cover something in a picture of their own while the pages come in, and then go to paste it.
fn cover_while_receiving(devices: &[Device]) {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    let since = rig.bench.copies();
    rig.capture_and_edit();
    rig.cover();
    let bare = rig.bench.pictures.latest().unwrap().clone();
    assert!(rig.bench.pictures.offers_alone(&bare));
    rig.receive(devices, since);
    // They would still paste their own picture.
    assert!(rig.bench.pictures.offers_alone(&bare));
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!rig.bench.pictures.offers_alone(&bare));
    assert!(rig.stage.has_picture_to_paste());
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
}

#[test]
fn what_people_cover_is_not_pasted_uncovered_because_a_page_arrives() {
    cover_while_receiving(&[Device::Phone]);
}

#[test]
fn what_people_cover_is_not_pasted_uncovered_because_three_pages_arrive() {
    cover_while_receiving(&Device::ALL);
}

/// A set of one picture, in which people cover something in the editor. They copy it alone, and go to paste it.
fn cover_in_set() -> Rig {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture();
    rig.bench.edit_latest();
    rig.run(20);
    rig.cover();
    rig.actor().ctrl(C);
    rig.run(20);
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!is_covered(&rig.last_of_set()));
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
    rig
}

/// The set is copied with this many pictures more, and nobody can paste what was covered.
fn paste_set_after(mut rig: Rig, more: usize, arrive: impl FnOnce(&mut Rig)) {
    let covered = rig.bench.pictures.latest_step().unwrap();
    arrive(&mut rig);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(2 + more));
    let shelf = rig.bench.pictures.shelf_of(covered).unwrap();
    assert!(is_covered(&shelf.picture().unwrap()));
    assert!(!rig.editor().is_dirty());
}

#[test]
fn a_page_does_not_copy_a_set_that_still_shows_what_people_covered() {
    paste_set_after(cover_in_set(), 1, |rig| {
        let since = rig.bench.copies();
        rig.receive(&[Device::Phone], since);
    });
}

#[test]
fn three_pages_do_not_copy_a_set_that_still_shows_what_people_covered() {
    paste_set_after(cover_in_set(), 3, |rig| {
        let since = rig.bench.copies();
        rig.receive(&Device::ALL, since);
    });
}

#[test]
fn a_capture_does_not_copy_a_set_that_still_shows_what_people_covered() {
    paste_set_after(cover_in_set(), 1, Rig::capture);
}

#[test]
fn a_set_that_people_copy_themselves_does_not_show_what_they_covered() {
    paste_set_after(cover_in_set(), 0, |rig| {
        rig.bench.pictures.copy_set();
        rig.run(20);
    });
}

#[test]
fn a_picture_that_people_copied_in_the_editor_stays_ready_to_paste_when_a_page_arrives() {
    let mut rig = cover_in_set();
    rig.receive(&[Device::Phone], Copies::default());
    assert_eq!((rig.set(), rig.bench.pictures.copied()), (3, Copied::No));
    assert!(rig.stage.has_picture_to_paste());
}

#[test]
fn a_picture_that_people_copied_in_the_editor_stays_ready_to_paste_when_three_pages_arrive() {
    let mut rig = cover_in_set();
    rig.receive(&Device::ALL, Copies::default());
    assert_eq!((rig.set(), rig.bench.pictures.copied()), (5, Copied::No));
    assert!(rig.stage.has_picture_to_paste());
}

/// Pages arrive while the app still looks for what is private in a picture of the set.
fn find_while_receiving(devices: &[Device]) {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    rig.choose(EditorCommand::FindPrivate);
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!rig.stage.has_picture_to_paste());
    let since = rig.bench.copies();
    rig.receive(devices, since);
    assert!(!rig.stage.has_picture_to_paste());
    rig.find(&[SPOT], false);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(2 + devices.len()));
}

#[test]
fn a_page_does_not_bring_back_a_picture_that_may_still_show_something() {
    find_while_receiving(&[Device::Phone]);
}

#[test]
fn a_capture_does_not_bring_back_a_picture_that_may_still_show_something() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    rig.choose(EditorCommand::FindPrivate);
    rig.stage.type_in(chat);
    rig.run(20);
    // Not even until the editor has its next turn.
    let count = (SIZE.w * SIZE.h) as usize;
    rig.bench.receive(Cut {
        picture: Picture::new(SIZE, vec![GREY; count]).unwrap(),
        area: PxRect::new(40, 40, SIZE.w, SIZE.h),
        is_seen: false,
        dpi: 96,
        card: None,
    });
    assert!(!rig.stage.has_picture_to_paste());
    rig.bench.pictures.copy_set();
    assert!(!rig.stage.has_picture_to_paste());
    rig.find(&[SPOT], false);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(3));
}

#[test]
fn a_set_can_be_pasted_once_the_picture_that_may_still_show_something_is_out_of_it() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture_and_edit();
    let id = rig.bench.pictures.latest_step().unwrap();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    rig.choose(EditorCommand::FindPrivate);
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!rig.stage.has_picture_to_paste());
    rig.bench.pictures.remove(id, Instant::now());
    rig.run(20);
    assert!(rig.stage.has_picture_to_paste());
    rig.bench.pictures.put_back().unwrap();
    assert!(!rig.stage.has_picture_to_paste());
    rig.run(20);
    assert!(!rig.stage.has_picture_to_paste());
    // The app cannot say that there is nothing in it.
    rig.find(&[], false);
    assert!(!rig.stage.has_picture_to_paste());
    rig.bench.pictures.remove(id, Instant::now());
    rig.capture();
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(2));
}

/// People changed a picture of a set that they have ended since, and went on elsewhere.
fn change_in_ended_set() -> Rig {
    let mut rig = cover_in_set();
    rig.bench.pictures.end_set();
    rig
}

/// Nobody can get at what is kept in a set that was ended, so the editor still asks.
fn ask_after(arrive: impl FnOnce(&mut Rig)) {
    let mut rig = change_in_ended_set();
    arrive(&mut rig);
    rig.run(20);
    assert!(rig.editor().is_dirty());
    rig.choose(EditorCommand::Close);
    rig.run(20);
    assert!(rig.editor().is_asking());
}

#[test]
fn a_capture_after_the_end_of_a_set_does_not_make_unsaved_work_count_as_kept() {
    ask_after(Rig::capture);
}

#[test]
fn a_page_after_the_end_of_a_set_does_not_make_unsaved_work_count_as_kept() {
    ask_after(|rig| rig.receive(&[Device::Phone], rig.bench.copies()));
}

#[test]
fn three_pages_after_the_end_of_a_set_do_not_make_unsaved_work_count_as_kept() {
    ask_after(|rig| rig.receive(&Device::ALL, rig.bench.copies()));
}

#[test]
fn pages_do_not_answer_the_question_before_the_end() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture_and_edit();
    rig.cover();
    assert!(!rig.bench.may_quit());
    rig.run(20);
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(rig.editor().is_asking());
    rig.receive(&[Device::Phone], rig.bench.copies());
    rig.receive(&Device::ALL, rig.bench.copies());
    rig.run(20);
    assert!(rig.editor().is_asking());
    rig.asks.clear();
    rig.actor().key(ENTER);
    rig.settle();
    assert!(!rig.is_editing());
    assert_eq!(rig.asks, [Ask::Quit]);
}

#[test]
fn what_people_only_try_out_does_not_go_into_a_set_with_a_page_that_comes_quietly() {
    let mut rig = cover_in_set();
    let id = rig.bench.pictures.latest_step().unwrap();
    rig.receive(&[Device::Phone], Copies::default());
    let shelf = rig.bench.pictures.shelf_of(id).unwrap();
    assert!(!is_covered(&shelf.picture().unwrap()));
    assert!(rig.editor().is_dirty());
}

#[test]
fn words_that_people_copied_meanwhile_stay_ready_to_paste() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["one", "two"]);
    let since = rig.bench.copies();
    rig.click_first_line();
    rig.reader().ctrl(A);
    rig.reader().ctrl(C);
    rig.run(20);
    assert!(rig.bench.has_newer(since));
    let words = rig.copied_words();
    assert!(words.is_some());
    rig.receive(&[Device::Phone], since);
    assert_eq!(rig.copied_words(), words);
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
    // The next page that they ask for is what they want.
    rig.receive(&[Device::Phone], rig.bench.copies());
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
}

#[test]
fn three_pages_do_not_bring_back_a_picture_that_may_still_show_something() {
    find_while_receiving(&Device::ALL);
}

#[test]
fn the_card_says_that_a_page_is_not_copied_even_if_the_set_is_full() {
    let mut rig = Rig::new();
    let since = rig.bench.copies();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.fill_set(MAX_PICTURES);
    rig.run(20);
    rig.asks.clear();
    assert!(rig.bench.has_newer(since));
    rig.receive(&[Device::Phone], since);
    assert_eq!(rig.set(), MAX_PICTURES);
    assert_eq!(rig.asks, [Ask::Tell(notice::SET_FULL.to_owned())]);
    rig.bench.follow_card(CardCommand::CopyAgain);
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
}

#[test]
fn pages_that_arrive_do_not_keep_the_app_from_ending() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    rig.cover();
    assert!(!rig.bench.may_quit());
    rig.run(20);
    rig.receive(&Device::ALL, Copies::default());
    assert!(rig.editor().is_asking());
    rig.actor().key(ENTER);
    rig.settle();
    assert!(!rig.is_editing());
    assert_eq!(rig.asks, [Ask::Quit]);
}

#[test]
fn a_page_is_copied_unless_people_would_paste_something_newer() {
    let mut rig = Rig::new();
    rig.capture();
    let since = rig.bench.copies();
    rig.receive(&[Device::Phone], since);
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);

    let since = rig.bench.copies();
    rig.capture();
    rig.receive(&[Device::Phone], since);
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
    // The card says so, and one push copies it.
    rig.bench.follow_card(CardCommand::CopyAgain);
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);

    // What another program copied since is not ours to keep.
    let since = rig.bench.copies();
    rig.capture();
    Stage::copy_elsewhere().unwrap();
    rig.run(20);
    rig.receive(&Device::ALL, since);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(3));
}

#[test]
fn a_picture_that_people_took_out_does_not_come_back_with_the_pages() {
    let mut rig = Rig::new();
    let since = rig.bench.copies();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    let id = rig.bench.pictures.latest_step().unwrap();
    rig.bench.pictures.remove(id, Instant::now());
    rig.bench.pictures.end_set();
    rig.receive(&Device::ALL, since);
    assert_eq!(rig.set(), 3);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(3));
}

#[test]
fn a_set_that_people_ended_meanwhile_goes_on_with_the_pages() {
    let mut rig = Rig::new();
    let since = rig.bench.copies();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture();
    rig.bench.pictures.end_set();
    rig.receive(&Device::ALL, since);
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(5));
}

#[test]
fn pages_that_find_no_room_are_told_apart_from_a_full_disk() {
    let mut rig = Rig::new();
    let since = rig.bench.copies();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.fill_set(MAX_PICTURES - 1);
    rig.run(20);
    rig.asks.clear();
    rig.receive(&Device::ALL, since);
    assert_eq!(rig.set(), MAX_PICTURES);
    assert_eq!(rig.asks, [Ask::Tell(notice::NO_ROOM_FOR_PAGES.to_owned())]);
}

#[test]
fn the_board_does_not_take_the_letters_that_people_type_in_the_editor() {
    let mut rig = Rig::new();
    let document = rig.stage.other_program().unwrap();
    rig.stage.type_in(document);
    let since = rig.bench.copies();
    rig.capture_and_edit();
    rig.receive(&Device::ALL, since);
    assert!(rig.bench.easel.in_use().is_some());
    assert_eq!(rig.shows(), (false, false));
    // The set is there as soon as they are done.
    rig.actor().key(ESC);
    rig.settle();
    assert!(!rig.is_editing());
    assert_eq!(rig.set(), 3);
    assert_eq!(rig.shows(), (false, true));
}

#[test]
fn the_board_comes_up_with_the_pages_where_nobody_edits_anything() {
    let mut rig = Rig::new();
    rig.receive(&Device::ALL, Copies::default());
    assert_eq!(rig.shows(), (true, false));
}

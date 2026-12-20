//! The text of a picture next to everything else that a capture brings up.

use super::*;

const V: u16 = 0x56;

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

#[test]
fn a_copy_that_fails_after_one_that_worked_is_not_called_copied() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["one"]);
    rig.reader().ctrl(C);
    rig.run(20);
    assert!(rig.text_panel().view.is_copied());
    rig.reader().ctrl(C);
    Stage::while_clipboard_is_held(|| rig.run(400)).unwrap();
    assert!(!rig.text_panel().view.is_copied());
}

#[test]
fn a_letter_right_after_pasted_words_comes_behind_them() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["x", "AB"]);
    rig.click_first_line();
    rig.reader().ctrl(A);
    rig.reader().ctrl(X);
    rig.run(20);
    assert_eq!(rig.text_panel().view.all_text(), "AB");
    // Both are there before the app looks.
    rig.reader().ctrl(V);
    rig.reader().letters("2");
    rig.run(20);
    assert_eq!(rig.text_panel().view.all_text(), "x2\r\nAB");
}

#[test]
fn a_panel_that_could_not_be_drawn_is_drawn_once_that_works_again() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.screen.is_locked.store(true, Relaxed);
    rig.found(&["one"]);
    rig.run(600);
    let place = rig.text_panel().place();
    // People still see the taller panel from before.
    assert!(rig.stage.standing_at(place).is_none());
    rig.screen.is_locked.store(false, Relaxed);
    rig.run(600);
    assert!(rig.stage.standing_at(place).is_some());
    assert!(rig.bench.is_resting() || rig.text_panel().is_active());
}

#[test]
fn the_panel_stays_on_the_screen_when_everything_gets_larger() {
    let mut rig = Rig::new();
    rig.read_from_card();
    rig.found(&["1", "2", "3", "4", "5", "6", "7"]);
    let before = rig.text_panel().place();
    let larger = Scale::from_dpi(240);
    *rig.screen.scale.lock().unwrap() = Some(larger);
    rig.bench.screens_changed();
    rig.run(20);
    let place = rig.text_panel().place();
    assert!(place.w > before.w);
    let (free, _) = platform::screens::work_area(place.middle()).unwrap();
    assert_eq!(place.kept_in(free), place);
}

#[test]
fn the_app_does_not_rest_while_the_line_passes_over_the_picture() {
    let mut rig = Rig::new();
    rig.bench.set_preferences(Preferences {
        dark: false,
        calm: false,
        high_contrast: false,
    });
    rig.read_from_card();
    for _ in 0..40 {
        rig.run(10);
        assert!(!rig.bench.is_resting());
    }
}

#[test]
fn a_bar_that_people_moved_steps_aside_for_the_text() {
    let mut rig = Rig::new();
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture();
    rig.bench.card = None;
    rig.settle();
    let bar = rig.bench.set.place().unwrap();
    let actor = rig.stage.standing_at(bar).unwrap();
    // Its upper edge belongs to no button.
    let from = PxPoint::new(bar.w / 2, 2);
    actor.drag(from, PxPoint::new(from.x - 10, from.y));
    rig.run(20);
    assert_eq!(rig.bench.set.place(), Some(bar.offset(-10, 0)));
    rig.capture();
    rig.bench.follow_card(CardCommand::Read);
    rig.settle();
    let (bar, text) = (rig.bench.set.place(), rig.bench.texts.place());
    assert!(bar.unwrap().intersect(text.unwrap()).is_none());
}

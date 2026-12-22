//! Where the keyboard goes when a window of the app closes, and what happens when people sign out.

use super::*;

#[test]
fn the_keyboard_goes_back_to_the_program_that_people_used_last() {
    let mut rig = Rig::new();
    let document = rig.stage.other_program().unwrap();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(document);
    rig.read_from_card();
    rig.found(&["one"]);
    assert!(rig.text_panel().is_active());
    rig.stage.type_in(document);
    rig.run(20);
    // The panel does not hear about this step.
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::Read);
    rig.run(20);
    assert!(rig.text_panel().is_active());
    rig.reader().key(ESC);
    rig.settle();
    assert!(rig.bench.texts.panel().is_none());
    assert!(rig.stage.is_typing_in(chat));
}

#[test]
fn the_keyboard_goes_from_the_text_to_the_editor_and_then_to_the_document() {
    let mut rig = Rig::new();
    let document = rig.stage.other_program().unwrap();
    rig.stage.type_in(document);
    rig.capture_and_edit();
    let editor = rig.actor();
    rig.choose(EditorCommand::Read);
    assert!(rig.text_panel().is_active());
    rig.reader().key(ESC);
    rig.settle();
    assert!(rig.stage.is_typing_in(editor));
    editor.key(ESC);
    rig.settle();
    assert!(!rig.is_editing() && rig.stage.is_typing_in(document));
}

#[test]
fn one_editor_after_the_other_does_not_lose_the_way_back() {
    let mut rig = Rig::new();
    let document = rig.stage.other_program().unwrap();
    rig.stage.type_in(document);
    rig.capture();
    rig.bench.follow_card(CardCommand::Pin);
    rig.capture_and_edit();
    let first = rig.actor();
    rig.bench.pins.pick_first();
    // The next one takes the keyboard from the first, and nothing else gets it in between.
    for _ in 0..40 {
        rig.run(10);
        assert!(!rig.stage.is_typing_in(document));
    }
    assert!(rig.is_editing() && rig.editor().is_active());
    assert_ne!(rig.actor(), first);
    rig.actor().key(ESC);
    rig.settle();
    assert!(!rig.is_editing() && rig.stage.is_typing_in(document));
}

#[test]
fn whoever_goes_to_another_program_to_paste_gets_the_picture_as_the_editor_shows_it() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    let editor = rig.actor();
    rig.cover();
    assert!(!is_covered(&rig.latest()));
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
    // It is all there, so nothing asks when the editor goes, and people can still change it.
    assert!(rig.is_editing() && !rig.editor().is_dirty());
    rig.stage.type_in(editor);
    rig.run(20);
    rig.choose(EditorCommand::Undo);
    assert!(rig.editor().is_dirty());
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!is_covered(&rig.latest()));
}

#[test]
fn nobody_can_paste_a_picture_while_something_in_it_is_still_to_be_covered() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    let editor = rig.actor();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    rig.choose(EditorCommand::FindPrivate);
    assert!(rig.stage.has_picture_to_paste());
    Stage::while_clipboard_is_held(|| {
        rig.stage.type_in(chat);
        rig.run(20);
    })
    .unwrap();
    rig.run(100);
    assert!(!rig.stage.has_picture_to_paste());
    // They look at the editor again, but it goes on looking.
    rig.stage.type_in(editor);
    rig.run(20);
    assert!(rig.bench.finder.is_reading() && !rig.stage.has_picture_to_paste());
    rig.stage.type_in(chat);
    rig.find(&[SPOT], false);
    assert!(rig.stage.has_picture_to_paste() && is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
    assert!(!rig.editor().is_dirty());
}

#[test]
fn a_picture_that_may_still_show_something_waits_until_people_have_read_that() {
    let found = |places: &[PxRect], is_partial| {
        let places = places.to_vec();
        Some(PrivateSpots { places, is_partial })
    };
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    for (found, words) in [
        (None, notice::FIND_FAILED.to_owned()),
        (found(&[], false), notice::FOUND_NOTHING.to_owned()),
        (found(&[], true), notice::FOUND_NOTHING_THERE.to_owned()),
        (found(&[SPOT], true), notice::covered_partly(1).to_string()),
    ] {
        let finds_some = found.as_ref().is_some_and(|spots| !spots.places.is_empty());
        rig.stage.type_in(chat);
        rig.capture_and_edit();
        let editor = rig.actor();
        rig.choose(EditorCommand::Tool(Tool::Cover));
        rig.choose(EditorCommand::FindPrivate);
        rig.stage.type_in(chat);
        rig.run(20);
        let (easel, mut around) = rig.bench.easel();
        easel.pretend_to_find(found, &mut around);
        rig.run(100);
        assert!(!rig.stage.has_picture_to_paste(), "{words}");
        rig.stage.type_in(editor);
        rig.run(20);
        assert_eq!(rig.editor().warning(), Some(words.as_str()));
        rig.stage.type_in(chat);
        rig.run(20);
        assert!(rig.stage.has_picture_to_paste(), "{words}");
        assert_eq!(is_covered(&rig.latest()), finds_some, "{words}");
        rig.stage.type_in(editor);
        rig.choose(EditorCommand::Close);
        rig.settle();
        assert!(!rig.is_editing());
    }
}

#[test]
fn what_people_copied_while_the_app_was_looking_stays() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    rig.choose(EditorCommand::Tool(Tool::Cover));
    rig.choose(EditorCommand::FindPrivate);
    rig.stage.type_in(chat);
    rig.run(20);
    Stage::copy_elsewhere().unwrap();
    rig.find(&[SPOT], false);
    assert!(!rig.stage.has_picture_to_paste());
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
    assert!(is_covered(&rig.latest()) && rig.editor().is_dirty());
}

#[test]
fn a_set_that_is_ready_to_paste_gets_what_was_covered_at_once() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::More);
    rig.capture_and_edit();
    rig.cover();
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!rig.editor().is_dirty());
    assert!(is_covered(&rig.latest()));
    assert!(!is_covered(&rig.first_of_set()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Set(2));
}

#[test]
fn a_pin_that_was_copied_is_pasted_as_the_editor_shows_it_and_is_still_to_be_kept() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture();
    rig.bench.follow_card(CardCommand::Pin);
    rig.run(20);
    rig.bench.pins.pick_first();
    rig.run(400);
    rig.cover();
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(is_covered(&rig.latest()));
    assert_eq!(rig.bench.pictures.copied(), Copied::Picture);
    assert!(rig.editor().is_dirty());
}

#[test]
fn what_people_copied_elsewhere_stays_when_they_leave_the_editor() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    rig.cover();
    Stage::copy_elsewhere().unwrap();
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(rig.editor().is_dirty());
    assert_eq!(rig.bench.pictures.copied(), Copied::No);
    // But the card and the tray no longer have the picture from before.
    assert!(is_covered(&rig.latest()));
}

#[test]
fn an_edit_that_was_only_on_the_clipboard_is_asked_about_once_the_next_capture_is_there() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    rig.cover();
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(!rig.editor().is_dirty());
    rig.capture();
    rig.run(20);
    assert!(rig.editor().is_dirty());
    rig.bench.follow_card(CardCommand::Edit);
    rig.run(20);
    assert!(rig.is_editing() && rig.editor().is_asking());
}

#[test]
fn the_app_does_not_end_without_a_question_once_an_edit_is_gone_from_the_clipboard() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    rig.cover();
    rig.stage.type_in(chat);
    rig.run(20);
    assert!(rig.bench.may_quit());
    Stage::copy_elsewhere().unwrap();
    rig.run(20);
    // It can still be opened from the tray, but not after the end.
    assert!(!rig.editor().is_dirty());
    assert!(!rig.bench.may_quit());
}

#[test]
fn a_click_somewhere_else_is_no_answer_to_the_question() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    let editor = rig.actor();
    rig.cover();
    assert!(!rig.bench.may_quit());
    rig.run(20);
    rig.stage.type_in(chat);
    rig.settle();
    assert!(rig.is_editing() && rig.editor().is_asking() && rig.asks.is_empty());
    // People who paste now get the cover all the same.
    assert!(is_covered(&rig.latest()));
    rig.stage.type_in(editor);
    rig.actor().key(ENTER);
    rig.settle();
    assert_eq!(rig.asks, [Ask::Quit]);
}

#[test]
fn the_keyboard_goes_back_if_the_next_picture_was_not_edited_after_all() {
    let mut rig = Rig::new();
    let chat = rig.stage.other_program().unwrap();
    rig.stage.type_in(chat);
    rig.capture_and_edit();
    rig.cover();
    rig.capture();
    rig.bench.follow_card(CardCommand::Edit);
    rig.run(20);
    assert!(rig.editor().is_asking());
    rig.actor().key(ESC);
    rig.run(20);
    rig.actor().ctrl(C);
    rig.run(20);
    // The first one lets go of what was drawn last.
    rig.actor().key(ESC);
    rig.actor().key(ESC);
    rig.settle();
    assert!(!rig.is_editing());
    assert!(rig.stage.is_typing_in(chat));
}

#[test]
fn people_do_not_lose_an_edit_when_they_sign_out() {
    let mut rig = Rig::new();
    rig.capture_and_edit();
    assert!(rig.actor().may_end_session());
    rig.cover();
    assert!(!rig.actor().may_end_session());
    rig.run(20);
    assert!(rig.editor().is_asking());
    // Asked again it still asks.
    assert!(!rig.actor().may_end_session());
    rig.run(20);
    assert!(rig.editor().is_asking());
    rig.actor().key(ESC);
    rig.actor().ctrl(C);
    rig.run(20);
    assert!(!rig.editor().is_dirty() && rig.actor().may_end_session());
}

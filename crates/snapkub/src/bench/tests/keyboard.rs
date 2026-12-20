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

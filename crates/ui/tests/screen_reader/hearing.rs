//! What a panel tells people without being asked. The panel is in a process of its own that never
//! started COM, as the app is, so this also shows that the app does not have to. A client in the same
//! process would not do: Windows tells it most things twice.

use domain::geometry::Scale;

use crate::{
    Answer,
    apart::Apart,
    board::{LARGE, OPEN, SMALL, SOUND},
    lasting::visit,
    listener::{Heard, Listener},
    rig::{Bare, Rig},
};

/// Something of every sort that happens last, so that everything before it has arrived too.
fn end(panel: &mut Apart) -> Answer<[Heard; 3]> {
    panel.ask(&format!("switch {SOUND} off"))?;
    panel.ask(&format!("choose {SMALL}"))?;
    panel.ask("news end")?;
    Ok([
        Heard::Switched("เสียง".to_owned(), false),
        Heard::Picked("เล็ก".to_owned()),
        Heard::News("end".to_owned()),
    ])
}

#[test]
fn every_change_is_told_once() {
    visit(|client, panel| {
        // 0x800401f0 is `CO_E_NOTINITIALIZED`.
        assert_eq!(panel.ask("apartment")?, "800401f0");
        let window = panel.ask("open small")?.parse()?;
        let listener = Listener::new(client, &client.window(window)?)?;

        panel.ask(&format!("switch {SOUND} on"))?;
        panel.ask(&format!("switch {SOUND} on"))?;
        panel.ask(&format!("choose {LARGE}"))?;
        panel.ask(&format!("choose {LARGE}"))?;
        panel.ask("news one")?;
        panel.ask("news one two three")?;
        panel.ask("news three")?;
        // It was not true for a while, so it is news again.
        panel.ask("news one three")?;
        // The keyboard is somewhere else, so this can wait until people get there.
        panel.ask(&format!("call {OPEN} other"))?;

        let end = end(panel)?;
        let mut heard = listener.until(&end)?;
        heard.sort();
        let news = |words: &str| Heard::News(words.to_owned());
        let expected = [
            Heard::Switched("เสียง".to_owned(), true),
            Heard::Picked("ใหญ่".to_owned()),
            news("one"),
            news("one"),
            news("two three"),
        ];
        assert_eq!(heard, expected);
        Ok(())
    })
    .unwrap();
}

#[test]
fn who_comes_late_still_hears_what_is_true() {
    visit(|client, panel| {
        let window = client.window(panel.ask("open small")?.parse()?)?;
        let news = |words: &str| [Heard::News(words.to_owned())];
        let first = Listener::new(client, &window)?;
        panel.ask("news one")?;
        assert_eq!(first.until(&news("one"))?, []);
        let late = Listener::new(client, &window)?;
        assert_eq!(late.until(&news("one"))?, []);
        panel.ask("news one two")?;
        assert_eq!(late.until(&news("two"))?, []);
        Ok(())
    })
    .unwrap();
}

#[test]
fn nobody_hears_of_things_that_only_move() {
    visit(|client, panel| {
        let window = panel.ask("open small")?.parse()?;
        panel.ask(&format!("switch {SOUND} on"))?;
        panel.ask(&format!("choose {LARGE}"))?;
        let listener = Listener::new(client, &client.window(window)?)?;
        panel.ask("move 60")?;
        let end = end(panel)?;
        assert_eq!(listener.until(&end)?, []);
        Ok(())
    })
    .unwrap();
}

#[test]
fn another_name_is_told_only_where_the_keyboard_is() {
    visit(|client, panel| {
        let window = panel.ask("bare")?.parse()?;
        let listener = Listener::new(client, &client.window(window)?)?;
        // In the last but one the keyboard comes to what is called another way now.
        for scene in ["a b 0", "a c 0", "d c 0", "d e 0", "f g 1", "f h 1"] {
            panel.ask(&format!("scene {scene}"))?;
        }
        let renamed = |name: &str| Heard::Renamed(name.to_owned());
        let heard = listener.until(&[renamed("h")])?;
        assert_eq!(heard, [renamed("d")]);
        Ok(())
    })
    .unwrap();
}

/// Between two processes Windows does not pass these on here, because no window of the hidden stage
/// is ever the active one. So the client is in the same process this time.
#[test]
fn the_keyboard_is_followed_wherever_it_goes() {
    let mut rig = Rig::new(Scale::ONE).unwrap();
    let bare = Bare::new().unwrap();
    let window = bare.window();
    rig.bare = Some(bare);
    rig.meet(|client, remote| {
        let listener = Listener::new(client, &client.window(window)?)?;
        let names = ["a", "b", "c"].map(str::to_owned);
        // The first is asleep, and then nothing new happens, or another window gets the keyboard.
        for (focus, heard) in [
            (None, None),
            (Some(0), Some("a")),
            (Some(0), None),
            (Some(1), Some("b")),
            (None, None),
            (Some(1), Some("b")),
            (Some(1), None),
            (Some(2), Some("c")),
        ] {
            let names = names.clone();
            let show = move |rig: &mut Rig| rig.bare.as_ref().map(|b| b.show(&names, focus));
            remote.on_rig(show)?.ok_or("there is no bare window")?;
            if let Some(name) = heard {
                let keyboard = Heard::Keyboard(name.to_owned());
                assert_eq!(listener.until(&[keyboard])?, [], "{focus:?}");
            }
        }
        Ok(())
    })
    .unwrap();
}

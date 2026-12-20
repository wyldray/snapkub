//! What there is to know of a panel, for whoever looks.

use domain::geometry::{PxRect, Scale};
use ui::voice::Role;
use windows::Win32::UI::Accessibility::{
    UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
    UIA_RadioButtonControlTypeId, UIA_TextControlTypeId, UIA_WindowControlTypeId,
};

use crate::{
    Answer,
    board::{self, Board},
    client::{Client, Element, Seen},
    rig::Rig,
};

fn look_at(all: &[Element]) -> Answer<Vec<Seen>> {
    Ok(all.iter().map(Element::look).collect::<Result<_, _>>()?)
}

fn names(all: &[Element]) -> Answer<Vec<String>> {
    Ok(all.iter().map(Element::name).collect::<Result<_, _>>()?)
}

fn list_of(client: &Client, window: usize) -> Answer<Element> {
    client.called("ข้อความ", window)
}

/// The same on a panel without the keyboard.
fn seen(name: &str, kind: UIA_CONTROLTYPE_ID, role: Option<Role>, place: [i32; 4]) -> Seen {
    let [x, y, w, h] = place;
    Seen {
        name: name.to_owned(),
        hint: String::new(),
        key: String::new(),
        kind,
        role,
        place: PxRect::new(x, y, w, h),
        works: true,
        is_seen: true,
        takes_keyboard: true,
        has_keyboard: false,
        line: (0, 0),
    }
}

#[test]
fn a_client_finds_everything_on_a_panel_in_the_order_it_is_read() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    let (root, things, lines) = rig
        .meet(|client, _| {
            let root = client.window(window)?;
            let things = look_at(&client.inside(&root)?)?;
            let lines = client.inside(&list_of(client, window)?)?;
            Ok((root.look()?, things, look_at(&lines)?))
        })
        .unwrap();

    let button = |name, place| seen(name, UIA_ButtonControlTypeId, Some(Role::Button), place);
    let choice = |name, is_picked, place| {
        let role = Some(Role::Choice(is_picked));
        seen(name, UIA_RadioButtonControlTypeId, role, place)
    };
    let words = |name, place| Seen {
        takes_keyboard: false,
        ..seen(name, UIA_TextControlTypeId, None, place)
    };
    let expected = [
        words("วันนี้", [50, 130, 200, 20]),
        Seen {
            hint: "หน้าต่างใหม่".to_owned(),
            key: "Ctrl+O".to_owned(),
            ..button("เปิด", [50, 40, 90, 30])
        },
        Seen {
            role: Some(Role::Switch(false)),
            ..button("เสียง", [150, 40, 90, 30])
        },
        choice("เล็ก", true, [250, 40, 90, 30]),
        choice("ใหญ่", false, [350, 40, 90, 30]),
        Seen {
            works: false,
            takes_keyboard: false,
            ..button("ลบ", [50, 80, 90, 30])
        },
        // Only what can be seen of it.
        button("ภาพ 1", [250, 100, 90, 20]),
        Seen {
            is_seen: false,
            ..button("ภาพ 2", [350, 120, 80, 30])
        },
        Seen {
            takes_keyboard: false,
            ..button("ปิด", [150, 80, 90, 30])
        },
        seen("ข้อความ", UIA_ListControlTypeId, None, [50, 160, 380, 60]),
    ];
    assert_eq!(things, expected);

    let line = |n, name, place| Seen {
        line: (n, 3),
        ..seen(name, UIA_ListItemControlTypeId, None, place)
    };
    let expected = [
        line(1, "หนึ่ง", [50, 160, 380, 25]),
        line(2, "สอง", [50, 185, 380, 25]),
        line(3, "สาม", [50, 210, 380, 10]),
    ];
    assert_eq!(lines, expected);

    let expected = Seen {
        takes_keyboard: false,
        ..seen("กระดาน", UIA_WindowControlTypeId, None, [40, 30, 400, 300])
    };
    assert_eq!(root, expected);
}

#[test]
fn places_are_real_pixels_on_a_screen_with_another_scale() {
    let mut rig = Rig::open(Scale::from_dpi(144)).unwrap();
    let window = rig.window;
    let (root, things) = rig
        .meet(|client, _| {
            let root = client.window(window)?;
            Ok((root.look()?, look_at(&client.inside(&root)?)?))
        })
        .unwrap();
    assert_eq!(root.place, PxRect::new(40, 30, 600, 450));
    assert_eq!(things[0].place, PxRect::new(55, 180, 300, 30));
    assert_eq!(things[1].place, PxRect::new(55, 45, 135, 45));
}

#[test]
fn every_way_through_a_panel_leads_to_the_same_things() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    rig.meet(|client, _| {
        let root = client.window(window)?;
        let list = list_of(client, window)?;
        for (outer, count) in [(&root, 10), (&list, 3)] {
            let forward = client.inside(outer)?;
            let back = client.inside_from_behind(outer)?;
            assert_eq!(forward.len(), count);
            assert_eq!(names(&forward)?, names(&back)?);
            for (one, other) in forward.iter().zip(&back) {
                assert!(client.is_same(one, other)?);
                let parent = client.parent(one)?.ok_or("a thing without a parent")?;
                assert!(client.is_same(&parent, outer)?);
            }
            let (first, last) = (&forward[0], &forward[count - 1]);
            assert!(client.previous(first)?.is_none() && client.next(last)?.is_none());
            // Nothing is inside a button or a line.
            assert!(client.first(first)?.is_none() && client.last(first)?.is_none());
        }
        // What is around the window is up to Windows.
        let desk = client.parent(&root)?.ok_or("a window without a desk")?;
        assert!(client.parent(&desk)?.is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_thing_keeps_its_number_wherever_it_goes_and_shares_it_with_nothing() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    rig.meet(|client, remote| {
        let numbers = || -> Answer<Vec<(String, Vec<i32>)>> {
            let root = client.window(window)?;
            let mut all = client.inside(&root)?;
            all.extend(client.inside(&list_of(client, window)?)?);
            all.push(root);
            let numbers = all.iter().map(|e| Ok((e.name()?, e.runtime_id()?)));
            let mut numbers = numbers.collect::<windows::core::Result<Vec<_>>>()?;
            numbers.sort();
            Ok(numbers)
        };
        let before = numbers()?;
        let mut unique: Vec<_> = before.iter().map(|(_, number)| number).collect();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 14);

        // The other way round, with one that is new and one that went away and came back.
        remote.on_board(|board| {
            board.buttons.reverse();
            board.buttons.retain(|b| b.command != board::OPEN);
        })?;
        assert_eq!(numbers()?.len(), 13);
        remote.on_board(|board| {
            let mut fresh = Board::new().buttons;
            fresh.truncate(1);
            fresh.append(&mut board.buttons);
            board.buttons = fresh;
        })?;
        assert_eq!(numbers()?, before);
        Ok(())
    })
    .unwrap();
}

#[test]
fn what_a_client_holds_shows_what_the_thing_is_like_now() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    let (before, after) = rig
        .meet(|client, remote| {
            let sound = client.called("เสียง", window)?;
            let before = sound.look()?;
            remote.on_board(|board| {
                board.set_role(board::SOUND, Role::Switch(true));
                if let Some(button) = board.button(board::SOUND) {
                    button.words = "เงียบ (M)".to_owned();
                    button.place.x += 5.0;
                }
            })?;
            Ok((before, sound.look()?))
        })
        .unwrap();
    let expected = Seen {
        name: "เงียบ".to_owned(),
        key: "M".to_owned(),
        role: Some(Role::Switch(true)),
        place: before.place.offset(5, 0),
        ..before
    };
    assert_eq!(after, expected);
}

#[test]
fn a_panel_with_nothing_on_it_is_still_a_window_with_a_name() {
    let mut rig = Rig::new(Scale::ONE).unwrap();
    rig.show(Board::empty("ว่าง")).unwrap();
    let window = rig.window;
    rig.meet(|client, _| {
        let root = client.window(window)?;
        assert_eq!(root.name()?, "ว่าง");
        assert!(client.first(&root)?.is_none() && client.last(&root)?.is_none());
        Ok(())
    })
    .unwrap();
}

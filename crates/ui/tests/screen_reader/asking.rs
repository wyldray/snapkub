//! What people do to a panel through a screen reader.

use std::sync::mpsc::channel;

use domain::geometry::Scale;
use ui::panel::PanelEvent;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{
            Accessibility::{
                IUIAutomationInvokePattern, UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED,
            },
            WindowsAndMessaging::{RegisterWindowMessageW, SendMessageW, WM_APP},
        },
    },
    core::{HRESULT, Result, w},
};

use crate::{
    Answer,
    board::{self, Board},
    client::Client,
    rig::{Remote, Rig},
};

const GONE: HRESULT = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
const OFF: HRESULT = HRESULT(UIA_E_ELEMENTNOTENABLED as i32);

fn code<T>(answer: Result<T>) -> HRESULT {
    answer.map_or_else(|e| e.code(), |_| HRESULT(0))
}

fn press(button: &IUIAutomationInvokePattern) -> Result<()> {
    // SAFETY: the button is alive during the call.
    unsafe { button.Invoke() }
}

fn find(client: &Client, name: &str, window: usize) -> Answer<IUIAutomationInvokePattern> {
    let button = client.called(name, window)?.invoker()?;
    Ok(button.ok_or("there is nothing to press")?)
}

/// What was pressed. Windows moves the keyboard to a thing before it presses it, unless a client says
/// otherwise, and that is not what most of these tests are about.
fn presses(remote: &Remote) -> Answer<Vec<PanelEvent<u32>>> {
    let mut events = remote.events()?;
    events.retain(|event| !matches!(event, PanelEvent::Focused(_)));
    Ok(events)
}

#[test]
fn what_a_client_does_arrives_as_if_people_had_done_it() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    rig.meet(|client, remote| {
        let thing = |name| client.called(name, window);
        press(&find(client, "เปิด", window)?)?;
        assert_eq!(presses(remote)?, [PanelEvent::Chosen(board::OPEN)]);

        let switch = thing("เสียง")?.switch()?.ok_or("no switch")?;
        // SAFETY: the switch is alive during the call, as is the choice below.
        unsafe { switch.Toggle() }?;
        assert_eq!(presses(remote)?, [PanelEvent::Chosen(board::SOUND)]);

        let choice = thing("ใหญ่")?.choice()?.ok_or("no choice")?;
        // SAFETY: as above.
        unsafe { choice.Select() }?;
        assert_eq!(presses(remote)?, [PanelEvent::Chosen(board::LARGE)]);

        thing("เปิด")?.set_focus()?;
        assert_eq!(remote.events()?, [PanelEvent::Focused(board::OPEN)]);

        // The keyboard goes to the lines as a whole.
        let lines = client.inside(&thing("ข้อความ")?)?;
        lines[1].set_focus()?;
        assert_eq!(remote.events()?, [PanelEvent::Focused(board::TEXT)]);

        // Out of sight, but the keyboard can get there too.
        press(&find(client, "ภาพ 2", window)?)?;
        assert_eq!(presses(remote)?, [PanelEvent::Chosen(board::HIDDEN)]);
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_button_that_is_off_says_so() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    rig.meet(|client, remote| {
        let erase = client.called("ลบ", window)?;
        assert_eq!(code(press(&find(client, "ลบ", window)?)), OFF);
        assert_eq!(code(erase.set_focus()), OFF);
        // Off since the client looked at it.
        let sound = client.called("เสียง", window)?;
        let switch = sound.switch()?.ok_or("no switch")?;
        remote.on_board(|board| board.turn_off(board::SOUND))?;
        // SAFETY: the switch is alive during the call.
        assert_eq!(code(unsafe { switch.Toggle() }), OFF);
        assert_eq!(remote.events()?, []);
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_keyboard_does_not_go_where_the_tab_key_does_not() {
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    rig.meet(|client, remote| {
        for name in ["ปิด", "วันนี้"] {
            assert!(client.called(name, window)?.set_focus().is_err());
        }
        assert_eq!(remote.events()?, []);
        Ok(())
    })
    .unwrap();
}

/// What comes of a press on the button called `name` if the panel changes before it gets there. Also
/// answers what the client hears when it tries again.
fn press_too_late(
    name: &str,
    change: impl FnOnce(&mut Rig) + Send + 'static,
) -> Answer<(Vec<PanelEvent<u32>>, HRESULT)> {
    let mut rig = Rig::open(Scale::ONE)?;
    let window = rig.window;
    rig.meet(|client: &Client, remote: &Remote| {
        let button = find(client, name, window)?;
        let (tell, is_busy) = channel();
        let (go_on, may_go_on) = channel();
        // The window sees nothing of what was asked while its thread does this.
        let changed = remote.start(move |rig| {
            let _ = tell.send(());
            let _ = may_go_on.recv();
            change(rig);
        })?;
        is_busy.recv()?;
        press(&button)?;
        go_on.send(())?;
        changed.recv()?;
        Ok((presses(remote)?, code(press(&button))))
    })
}

/// Changes the board as the app would.
fn with_board(act: fn(&mut Board)) -> impl FnOnce(&mut Rig) + Send {
    move |rig| {
        if let Some(panel) = &mut rig.panel {
            act(&mut panel.view);
            let _ = panel.refresh();
        }
    }
}

#[test]
fn a_press_that_comes_too_late_does_nothing() {
    let remove = with_board(|board| board.buttons.retain(|b| b.command != board::OPEN));
    let gone = press_too_late("เปิด", remove).unwrap();
    assert_eq!(gone, (vec![], GONE));

    let turn_off = with_board(|board| board.turn_off(board::OPEN));
    let off = press_too_late("เปิด", turn_off).unwrap();
    assert_eq!(off, (vec![], OFF));

    let close = |rig: &mut Rig| {
        if let Some(panel) = &mut rig.panel {
            panel.close();
        }
    };
    assert_eq!(press_too_late("เปิด", close).unwrap(), (vec![], GONE));

    let drop = |rig: &mut Rig| rig.panel = None;
    assert_eq!(press_too_late("เปิด", drop).unwrap(), (vec![], GONE));
}

#[test]
fn a_button_that_took_the_place_of_another_is_not_pressed_for_it() {
    // It has the same words and the same place.
    let replace = with_board(|board| {
        if let Some(button) = board.button(board::OPEN) {
            button.command = 99;
        }
    });
    let pressed = press_too_late("เปิด", replace).unwrap();
    assert_eq!(pressed, (vec![], GONE));
}

#[test]
fn a_button_that_moved_is_still_the_one_that_was_meant() {
    let turn = with_board(|board| board.buttons.reverse());
    let pressed = press_too_late("เปิด", turn).unwrap();
    assert_eq!(pressed, (vec![PanelEvent::Chosen(board::OPEN)], HRESULT(0)));
}

#[test]
fn another_program_cannot_make_a_request_up() {
    const ANYTHING: [isize; 8] = [0, 1, 2, 3, -1, 1 << 33, isize::MIN, isize::MAX];
    let mut rig = Rig::open(Scale::ONE).unwrap();
    let window = rig.window;
    rig.meet(|client, remote| {
        // The panel knows what a request looks like from now on.
        client.called("เปิด", window)?;
        // SAFETY: the name is a constant.
        let asked = unsafe { RegisterWindowMessageW(w!("SnapKub.Asked")) };
        for (message, w) in [0, asked, WM_APP, WM_APP + 0x51]
            .into_iter()
            .flat_map(|m| ANYTHING.map(|w| (m, w)))
        {
            for l in ANYTHING {
                let to = HWND(window as *mut _);
                // SAFETY: the window reads these as numbers, whatever they are.
                unsafe { SendMessageW(to, message, Some(WPARAM(w as usize)), Some(LPARAM(l))) };
            }
        }
        assert_eq!(remote.events()?, []);
        press(&find(client, "เปิด", window)?)?;
        assert_eq!(presses(remote)?, [PanelEvent::Chosen(board::OPEN)]);
        Ok(())
    })
    .unwrap();
}

//! What this program does as a process of its own.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use domain::geometry::{PxPoint, Scale};
use platform::stage::Stage;
use ui::voice::Role;

use crate::{
    Answer,
    apart::{follow_orders, part},
    board::{self, Board},
    client::Client,
    counts::{Counts, apartment, is_anybody_listening, is_library_here},
    listener::Listener,
    rig::{Bare, CORNER, Remote, Rig, see_real_pixels},
};

#[test]
fn plays_a_part_for_another_test() {
    match part().as_deref() {
        Some("panel") => be_a_panel().unwrap(),
        Some("listener") => be_a_listener().unwrap(),
        other => assert_eq!(other, None, "nobody knows how to play that"),
    }
}

/// A screen reader that hears everything and looks at whatever it is told to.
fn be_a_listener() -> Answer<()> {
    Stage::visit()?;
    see_real_pixels();
    let client = Client::new()?;
    let listener = RefCell::new(None);
    // A screen reader remembers what it has seen.
    let mut held = Vec::new();
    follow_orders(|order| match order {
        ["listen", window] => {
            let root = client.window(window.parse()?)?;
            listener.replace(Some(Listener::new(&client, &root)?));
            Ok(String::new())
        }
        ["walk", window] => {
            held.extend(client.walk(window.parse()?)?);
            Ok(held.len().to_string())
        }
        other => Err(format!("nobody knows how to {other:?}").into()),
    })
}

/// A program with a panel, as the app is one. Nothing here starts COM or asks UI Automation for
/// anything, so whatever comes of it is the panel's own doing.
fn be_a_panel() -> Answer<()> {
    let mut rig = Rig::new(Scale::ONE)?;
    rig.run_beside(|remote| follow_orders(|order| act(remote, order)))
}

fn act(remote: &Remote, order: &[&str]) -> Answer<String> {
    let done = |()| String::new();
    match order {
        ["open", size] => {
            let is_large = *size == "large";
            let show = move |rig: &mut Rig| {
                let board = if is_large {
                    Board::large()
                } else {
                    Board::new()
                };
                rig.show(board).is_ok().then_some(rig.window)
            };
            let window = remote.on_rig(show)?.ok_or("no panel came up")?;
            Ok(window.to_string())
        }
        ["close"] => remote.close().map(done),
        ["switch", command, state] => {
            let (command, role) = (command.parse()?, Role::Switch(*state == "on"));
            remote
                .on_board(move |board| board.set_role(command, role))
                .map(done)
        }
        ["choose", command] => {
            let command = command.parse()?;
            remote
                .on_board(move |board| board.choose(command))
                .map(done)
        }
        ["call", command, name] => {
            let (command, name) = (command.parse()?, (*name).to_owned());
            let call = move |board: &mut Board| {
                if let Some(button) = board.button(command) {
                    button.words = name;
                }
            };
            remote.on_board(call).map(done)
        }
        ["news", news @ ..] => {
            let news = news.iter().map(|n| (*n).to_owned()).collect();
            remote.on_board(move |board| board.news = news).map(done)
        }
        // Everything on the panel and the panel itself are somewhere else with every frame.
        ["move", frames] => {
            for i in 1..=frames.parse()? {
                let step = move |rig: &mut Rig| {
                    let panel = rig.panel.as_mut()?;
                    panel.move_to(PxPoint::new(CORNER.x + i, CORNER.y));
                    for button in &mut panel.view.buttons {
                        button.place.x += 1.0;
                    }
                    panel.refresh().ok()
                };
                remote.on_rig(step)?.ok_or("nothing to move")?;
            }
            Ok(String::new())
        }
        // As fast as it can, with something to hear every time.
        ["flip", times] => {
            for i in 0..times.parse::<u32>()? {
                let role = Role::Switch(i % 2 == 0);
                remote.on_board(move |board| board.set_role(board::SOUND, role))?;
            }
            Ok(String::new())
        }
        ["bare"] => {
            let open = |rig: &mut Rig| {
                rig.bare = Bare::new().ok();
                rig.bare.as_ref().map(Bare::window)
            };
            Ok(remote.on_rig(open)?.ok_or("no window came up")?.to_string())
        }
        ["scene", names @ .., focus] => {
            let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
            let focus = focus.parse().ok();
            let show = move |rig: &mut Rig| rig.bare.as_ref().map(|b| b.show(&names, focus));
            Ok(done(remote.on_rig(show)?.ok_or("there is no bare window")?))
        }
        ["asked"] => {
            let asked = remote.on_rig(|rig| rig.panel.as_ref().map(|p| p.view.asked.take()))?;
            Ok(asked.ok_or("there is no panel")?.to_string())
        }
        ["frames", count] => {
            let count = count.parse()?;
            let times = remote.on_rig(move |rig| time_frames(rig, count))?;
            let (still, drawn) = times.ok_or("nothing to draw")?;
            Ok(format!("{} {}", still.as_nanos(), drawn.as_nanos()))
        }
        ["counts"] => Ok(remote.on_rig(|_| Counts::now())??.print()),
        ["library"] => Ok(is_library_here().to_string()),
        ["listened"] => Ok(format!("{:?}", is_anybody_listening())),
        ["apartment"] => remote.on_rig(|_| apartment()),
        other => Err(format!("nobody knows how to {other:?}").into()),
    }
}

/// How long a frame takes in the middle of all: one where nothing changed, and one that is drawn.
fn time_frames(rig: &mut Rig, count: usize) -> Option<(Duration, Duration)> {
    let panel = rig.panel.as_mut()?;
    let mut time = |is_drawn: bool| {
        let mut times = Vec::with_capacity(count);
        for _ in 0..count {
            if is_drawn {
                panel.refresh().ok()?;
            }
            let began = Instant::now();
            panel.tick(began).ok()?;
            times.push(began.elapsed());
        }
        times.sort();
        times.get(count / 2).copied()
    };
    Some((time(false)?, time(true)?))
}

//! Windows come and go while somebody looks at them or listens, and clients do not always behave.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use platform::stage::Stage;
use windows::{
    Win32::{Foundation::E_UNEXPECTED, UI::Accessibility::UIA_E_ELEMENTNOTAVAILABLE},
    core::HRESULT,
};

use crate::{
    Answer,
    apart::Apart,
    client::{Client, Element},
    counts::{Counts, is_screen_reader_on},
    rig::see_real_pixels,
};

const GONE: HRESULT = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);

/// Runs a client against a process that shows panels.
pub fn visit<T: Send>(act: impl FnOnce(&Client, &mut Apart) -> Answer<T> + Send) -> Answer<T> {
    stay_away(|panel| act(&Client::new()?, panel))
}

/// As `visit`, but nobody looks at the panels unless `act` does.
pub fn stay_away<T: Send>(act: impl FnOnce(&mut Apart) -> Answer<T> + Send) -> Answer<T> {
    let _stage = Stage::enter()?;
    see_real_pixels();
    std::thread::scope(|scope| {
        let client = scope.spawn(|| {
            Stage::visit()?;
            let mut panel = Apart::start("panel")?;
            let answer = act(&mut panel)?;
            panel.finish()?;
            Ok(answer)
        });
        let gone = |_| Err("the client panicked".into());
        client.join().unwrap_or_else(gone)
    })
}

/// Goes to another thread of the client with what it holds.
struct Held(Vec<Element>);

// SAFETY: every thread that gets one is in the multithreaded apartment, as the one that made it.
unsafe impl Send for Held {}

#[test]
fn what_a_client_holds_of_a_closed_window_is_gone_on_every_thread() {
    visit(|client, panel| {
        let window = panel.ask("open small")?.parse()?;
        let held = Held(client.walk(window)?);
        let patterns = (
            client
                .called("เปิด", window)?
                .invoker()?
                .ok_or("no button")?,
            client
                .called("เสียง", window)?
                .switch()?
                .ok_or("no switch")?,
            client.called("เล็ก", window)?.choice()?.ok_or("no choice")?,
        );
        panel.ask("close")?;
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let held = Held(held.0.clone());
                scope.spawn(move || {
                    let held = held;
                    let client = Client::new().unwrap();
                    for (i, element) in held.0.iter().enumerate().cycle().take(100) {
                        assert_eq!(element.name().unwrap_err().code(), GONE);
                        assert_eq!(element.look().unwrap_err().code(), GONE);
                        // Once in many thousand times, on a busy computer, Windows gives an error
                        // of its own here. The panel never does.
                        let walk = client.inside(element).map(drop).unwrap_err().code();
                        assert!([GONE, E_UNEXPECTED].contains(&walk), "{walk:?}");
                        // The last is the window itself, and Windows does not say that it is gone.
                        if i + 1 < held.0.len() {
                            assert_eq!(element.set_focus().unwrap_err().code(), GONE);
                        }
                    }
                });
            }
        });
        // SAFETY: the patterns are alive during the calls.
        let answers = unsafe {
            [
                patterns.0.Invoke(),
                patterns.1.Toggle(),
                patterns.2.Select(),
            ]
        };
        assert!(answers.into_iter().all(|a| a.unwrap_err().code() == GONE));
        Ok(())
    })
    .unwrap();
}

#[test]
fn panels_can_close_while_clients_walk_through_them() {
    let walks = visit(|client, panel| {
        let (window, is_over) = (AtomicUsize::new(0), AtomicBool::new(false));
        let walks = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    let client = Client::new().unwrap();
                    while !is_over.load(SeqCst) {
                        // Whatever goes wrong on the way is fine, as long as everybody goes on.
                        if let Ok(all) = client.walk(window.load(SeqCst)) {
                            walks.fetch_add(1, SeqCst);
                            let _ = all.iter().map(Element::look).filter(Result::is_ok).count();
                        }
                    }
                });
            }
            let mut churn = || -> Answer<()> {
                for _ in 0..40 {
                    window.store(panel.ask("open small")?.parse()?, SeqCst);
                    // Not before somebody is on it, or nobody would be there when it goes.
                    let before = walks.load(SeqCst);
                    while walks.load(SeqCst) < before + 2 {
                        std::thread::yield_now();
                    }
                    panel.ask("close")?;
                }
                Ok(())
            };
            let churned = churn();
            is_over.store(true, SeqCst);
            churned
        })?;
        let window = panel.ask("open small")?.parse()?;
        assert_eq!(client.walk(window)?.len(), 14);
        Ok(walks.into_inner())
    });
    assert!(walks.unwrap() >= 80);
}

#[test]
fn nothing_stays_behind_of_windows_that_a_client_still_remembers() {
    visit(|client, panel| {
        let mut held = Vec::new();
        let mut show = |panel: &mut Apart, count: usize| -> Answer<Counts> {
            for _ in 0..count {
                let window = panel.ask("open large")?.parse()?;
                held.extend(client.walk(window)?);
            }
            panel.ask("close")?;
            Counts::read(&panel.ask("counts")?)
        };
        // Whatever is only made once is there after these.
        let before = show(panel, 10)?;
        let after = show(panel, 40)?;
        let more = |after: u32, before: u32| after.saturating_sub(before);
        assert!(
            more(after.handles, before.handles) < 20,
            "{before:?} {after:?}"
        );
        assert!(
            more(after.drawing, before.drawing) < 5,
            "{before:?} {after:?}"
        );
        assert!(
            more(after.windows, before.windows) < 5,
            "{before:?} {after:?}"
        );
        // Windows keeps about 3 MB of objects for them if the panel does not take them back.
        let bytes = after.private.saturating_sub(before.private);
        assert!(bytes < 3 << 19, "{before:?} {after:?}");
        assert_eq!(held.len(), 50 * 71);
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_client_that_hangs_does_not_hold_up_the_panel() {
    visit(|client, panel| {
        let window = panel.ask("open small")?;
        let mut hung = Apart::start("listener")?;
        hung.ask(&format!("walk {window}"))?;
        hung.ask(&format!("listen {window}"))?;
        hung.freeze()?;
        // Waiting for it would take two seconds each time.
        panel.ask("flip 100")?;
        // Others still get their answers.
        assert_eq!(client.walk(window.parse()?)?.len(), 14);
        panel.ask("close")?;
        let window = panel.ask("open small")?.parse()?;
        assert_eq!(client.walk(window)?.len(), 14);
        // And the program can still come to its end, which `visit` sees to.
        Ok(())
    })
    .unwrap();
}

#[test]
fn nothing_happens_before_somebody_listens() {
    if is_screen_reader_on() {
        return;
    }
    stay_away(|panel| {
        panel.ask("open small")?;
        panel.ask("flip 5")?;
        panel.ask("news something")?;
        assert_eq!(panel.ask("library")?, "false");
        assert_eq!(panel.ask("asked")?, "0");
        panel.ask("close")?;
        let window = panel.ask("open small")?.parse()?;
        assert_eq!(panel.ask("library")?, "false");
        assert_eq!(panel.ask("asked")?, "0");

        assert_eq!(Client::new()?.walk(window)?.len(), 14);
        assert_eq!(panel.ask("library")?, "true");
        assert_ne!(panel.ask("asked")?, "0");
        Ok(())
    })
    .unwrap();
}

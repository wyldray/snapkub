//! What all this costs, for people who need it and for everybody else. To be looked at, not to be
//! judged by a machine: `cargo test --release -p ui --test screen_reader -- --ignored --nocapture`.

use crate::{Answer, apart::Apart, lasting::stay_away};

#[test]
#[ignore = "only prints numbers, and they mean nothing without `--release`"]
fn what_a_panel_costs_before_during_and_after_a_visit() {
    for size in ["small", "large"] {
        stay_away(|panel| {
            let window = panel.ask(&format!("open {size}"))?;
            println!("{size} panel");
            show(panel, "nobody ever asked")?;
            let mut reader = Apart::start("listener")?;
            reader.ask(&format!("walk {window}"))?;
            show(panel, "somebody asked once")?;
            reader.ask(&format!("listen {window}"))?;
            show(panel, "somebody listens")?;
            reader.finish()?;
            // Windows takes a moment to notice.
            std::thread::sleep(std::time::Duration::from_secs(3));
            show(panel, "nobody is there any more")?;
            panel.ask("close")?;
            panel.ask(&format!("open {size}"))?;
            show(panel, "a new panel after that")
        })
        .unwrap();
    }
}

fn show(panel: &mut Apart, when: &str) -> Answer<()> {
    // The first frames after a change are not like the others.
    panel.ask("frames 200")?;
    let frames = panel.ask("frames 1000")?;
    let (still, drawn) = frames.split_once(' ').ok_or("no times")?;
    let time = |nanos: &str| Ok::<f64, std::num::ParseFloatError>(nanos.parse::<f64>()? / 1000.0);
    panel.ask("asked")?;
    panel.ask("frames 1")?;
    let asked = panel.ask("asked")?;
    let counts = crate::counts::Counts::read(&panel.ask("counts")?)?;
    println!(
        "  {when}: {:.1} µs a frame, {:.1} µs a drawn one, {} KB, {} modules, {} handles, \
         library {}, events {}, scenes {}",
        time(still)?,
        time(drawn)?,
        counts.private / 1024,
        counts.modules,
        counts.handles,
        panel.ask("library")?,
        panel.ask("listened")?,
        if asked == "0" { "no" } else { "yes" },
    );
    Ok(())
}

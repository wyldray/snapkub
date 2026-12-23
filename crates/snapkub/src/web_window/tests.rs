//! The panel under a web page, on a stage where nobody sees it.

use std::sync::Arc;

use application::ports::{Screen, ScreenSource};
use domain::{picture::Picture, web::Lack};
use platform::{host::Host, screens::Desk, stage::Stage};
use ui::painter::Workshop;

use super::*;

const TAB: u16 = 0x09;
const ENTER: u16 = 0x0D;

struct Plain;

impl ScreenSource for Plain {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let count = (place.w * place.h) as usize;
        Ok(Picture::new(place.size(), vec![0xffe0_e0e0; count])?)
    }
}

fn panel() -> Panel<SizesPanel> {
    let home = work_area(PxPoint::new(0, 0)).unwrap();
    let kit = Kit {
        workshop: Rc::new(Workshop::default()),
        source: Arc::new(Plain),
        preferences: Preferences {
            dark: false,
            calm: true,
            high_contrast: false,
        },
    };
    let view = SizesPanel::new(Device::Phone, home.1);
    let stand = Stand {
        keyboard: Keyboard::AtOnce,
        ..stand(view.size(), home)
    };
    let mut panel = Panel::open(view, kit, stand).unwrap();
    settle(&mut panel);
    panel
}

fn settle(panel: &mut Panel<SizesPanel>) {
    for _ in 0..3 {
        panel.tick(Instant::now());
    }
}

fn capturing() -> SizesStage {
    SizesStage::Capturing {
        device: Device::Phone,
        number: 1,
        of: 3,
    }
}

#[test]
fn the_keyboard_stays_with_its_button_when_a_capture_ends_and_the_panel_grows() {
    let stage = Stage::enter().unwrap();
    let _host = Host::new().unwrap();
    let mut panel = panel();
    change(&mut panel, |view| view.set_stage(capturing()));
    panel.focus_on(SizesCommand::Close);
    let before = panel.place();
    let lack = Lack::new([Device::Tablet], true);
    change(&mut panel, |view| {
        view.set_stage(SizesStage::Captured(lack))
    });
    settle(&mut panel);
    // It grows upwards.
    assert!(panel.place().h > before.h);
    assert_eq!(panel.place().bottom(), before.bottom());
    let actor = stage.standing_at(panel.place()).unwrap();
    actor.key(ENTER);
    let is_close =
        |event: &PanelEvent<SizesCommand>| matches!(event, PanelEvent::Chosen(SizesCommand::Close));
    let events = panel.events();
    assert!(events.iter().any(is_close), "{events:?}");

    // Enter does nothing where the button itself is gone.
    change(&mut panel, |view| view.set_stage(capturing()));
    panel.focus_on(SizesCommand::Cancel);
    change(&mut panel, |view| {
        view.set_stage(SizesStage::Captured(lack))
    });
    settle(&mut panel);
    actor.key(ENTER);
    let events = panel.events();
    let is_chosen = |event| matches!(event, &PanelEvent::Chosen(_));
    assert!(!events.iter().any(is_chosen), "{events:?}");
    actor.key(TAB);
    panel.events();
    assert!(panel.focused().is_some());
}

#[test]
fn a_panel_that_nobody_sees_does_not_keep_the_app_awake() {
    let _stage = Stage::enter().unwrap();
    let _host = Host::new().unwrap();
    let mut panel = panel();
    panel.set_hidden(true);
    change(&mut panel, |view| view.set_unsafe(true));
    settle(&mut panel);
    assert!(panel.is_still());
    // It is drawn as it is now when it comes back.
    panel.set_hidden(false);
    assert!(!panel.is_still());
    settle(&mut panel);
    assert!(panel.is_still());
}

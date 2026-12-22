//! The menu behind the scissors next to the clock.

use std::borrow::Cow;

use domain::{
    geometry::{DipRect, DipSize},
    settings::Delay,
};

use crate::{
    icons,
    painter::{Align, Painter, Type},
    panel::{Control, Kind, View},
    strings::menu as words,
    theme::{DARK_INK, Theme, WHITE, corner},
    voice::Spoken,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    Capture,
    Long,
    /// A capture after the wait that the menu shows.
    Later(Delay),
    Latest,
    Settings,
    Quit,
}

pub struct Menu {
    /// The capture key, as people read it.
    pub hotkey: String,
    /// The wait that people chose last.
    pub delay: Delay,
    pub has_latest: bool,
}

const WIDTH: f32 = 288.0;
const PAD: f32 = 10.0;
const MAIN_ROW: f32 = 54.0;
const ROW: f32 = 46.0;
const TEXT_LEFT: f32 = 18.0;
const ICON: f32 = 22.0;
const GAP: f32 = 14.0;

impl View for Menu {
    type Command = MenuCommand;

    fn size(&self) -> DipSize {
        DipSize {
            w: WIDTH,
            h: 3.0 * PAD + MAIN_ROW + 5.0 * ROW,
        }
    }

    fn controls(&self) -> Vec<Control<MenuCommand>> {
        let w = WIDTH - 2.0 * PAD;
        let row = |i: f32| DipRect::new(PAD, 2.0 * PAD + MAIN_ROW + i * ROW, w, ROW);
        let latest = Control {
            kind: if self.has_latest {
                Kind::Plain
            } else {
                Kind::Off
            },
            ..Control::plain(MenuCommand::Latest, row(2.0))
        };
        vec![
            Control::main(MenuCommand::Capture, DipRect::new(PAD, PAD, w, MAIN_ROW)),
            Control::plain(MenuCommand::Long, row(0.0)),
            Control::plain(MenuCommand::Later(self.delay), row(1.0)),
            latest,
            Control::plain(MenuCommand::Settings, row(3.0)),
            Control::plain(MenuCommand::Quit, row(4.0)),
        ]
    }

    fn paint(&self, _: &Painter, _: &Theme) {}

    fn paint_control(&self, c: &Control<MenuCommand>, _: bool, p: &Painter, theme: &Theme) {
        let (icon, label): (_, Cow<'_, str>) = match c.command {
            MenuCommand::Capture => return self.paint_capture(c.place, p),
            MenuCommand::Long => (icons::LONG, words::LONG.into()),
            MenuCommand::Later(delay) => (icons::LATER, words::later(delay.seconds()).into()),
            MenuCommand::Latest => (icons::PICTURE, words::LATEST.into()),
            MenuCommand::Settings => (icons::SLIDERS, words::SETTINGS.into()),
            MenuCommand::Quit => (icons::POWER, words::QUIT.into()),
        };
        let colour = if c.kind == Kind::Off {
            theme.ink.alpha(0.4)
        } else {
            theme.ink
        };
        let square = icons::leading(c.place, TEXT_LEFT, ICON);
        p.icon(icon, icons::VIEW, square, icons::STROKE, colour);
        let text = rest_of(c.place, square.right() + GAP);
        p.text(&label, text, Type::regular(16.0), Align::Left, colour);
    }

    fn spoken(&self, c: &Control<MenuCommand>) -> Spoken {
        match c.command {
            MenuCommand::Capture => Spoken::new(words::CAPTURE).key(&self.hotkey),
            MenuCommand::Long => Spoken::new(words::LONG),
            MenuCommand::Later(delay) => Spoken::new(&words::later(delay.seconds())),
            MenuCommand::Latest => Spoken::new(words::LATEST),
            MenuCommand::Settings => Spoken::new(words::SETTINGS),
            MenuCommand::Quit => Spoken::new(words::QUIT),
        }
    }
}

impl Menu {
    fn paint_capture(&self, r: DipRect, p: &Painter) {
        let square = icons::leading(r, TEXT_LEFT, 24.0);
        icons::scissors(p, square, 2.4, 0.0, WHITE);
        let text = rest_of(r, square.right() + GAP);
        p.text(words::CAPTURE, text, Type::medium(19.0), Align::Left, WHITE);
        paint_key(p, r, &self.hotkey, 14.0);
    }
}

/// The capture key at the right end of a main button, in letters of `size`.
pub fn paint_key(p: &Painter, button: DipRect, key: &str, size: f32) {
    let style = Type::regular(size);
    let (w, h) = (p.measure(key, style) + 24.0, size + 11.0);
    let chip = DipRect::new(button.right() - 12.0 - w, button.centre().y - h / 2.0, w, h);
    p.fill(chip, corner::SMALL, WHITE);
    p.text(key, chip, style, Align::Centre, DARK_INK);
}

fn rest_of(r: DipRect, from: f32) -> DipRect {
    DipRect::new(from, r.y, r.right() - from, r.h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heard::{assert_named, named, names};

    #[test]
    fn every_button_of_the_menu_has_a_name() {
        for has_latest in [false, true] {
            let menu = Menu {
                hotkey: "PrtScn".into(),
                delay: Delay::Five,
                has_latest,
            };
            let scene = assert_named(&menu, &format!("latest: {has_latest}"));
            assert_eq!(
                names(&scene),
                [
                    "แคปจอ",
                    "แคปแบบเลื่อน",
                    "แคปในอีก 5 วินาที",
                    "เปิดภาพล่าสุด",
                    "ตั้งค่า",
                    "ปิด SnapKub"
                ]
            );
            assert_eq!(named(&scene, "แคปจอ").shortcut, "PrtScn");
            // A button that is off still has its name, and says that nothing can be done with it.
            assert_eq!(named(&scene, "เปิดภาพล่าสุด").works, has_latest);
        }
    }
}

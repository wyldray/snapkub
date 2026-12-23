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
    /// A part of the screen as a video.
    Video,
    /// A web page in the sizes of a phone, a tablet and a desktop.
    Web,
    /// Ends the one that is being recorded.
    StopVideo,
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
    /// A video is being recorded now, and the capture key ends it.
    pub is_recording: bool,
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
            h: 3.0 * PAD + MAIN_ROW + 7.0 * ROW,
        }
    }

    fn controls(&self) -> Vec<Control<MenuCommand>> {
        let w = WIDTH - 2.0 * PAD;
        let row = |i: f32| DipRect::new(PAD, 2.0 * PAD + MAIN_ROW + i * ROW, w, ROW);
        let only_if = |works, command, place| Control {
            kind: if works { Kind::Plain } else { Kind::Off },
            ..Control::plain(command, place)
        };
        let is_free = !self.is_recording;
        let main = if is_free {
            MenuCommand::Capture
        } else {
            MenuCommand::StopVideo
        };
        vec![
            Control::main(main, DipRect::new(PAD, PAD, w, MAIN_ROW)),
            only_if(is_free, MenuCommand::Long, row(0.0)),
            only_if(is_free, MenuCommand::Video, row(1.0)),
            only_if(is_free, MenuCommand::Web, row(2.0)),
            only_if(is_free, MenuCommand::Later(self.delay), row(3.0)),
            only_if(self.has_latest, MenuCommand::Latest, row(4.0)),
            Control::plain(MenuCommand::Settings, row(5.0)),
            Control::plain(MenuCommand::Quit, row(6.0)),
        ]
    }

    fn paint(&self, _: &Painter, _: &Theme) {}

    fn paint_control(&self, c: &Control<MenuCommand>, _: bool, p: &Painter, theme: &Theme) {
        let (icon, label): (_, Cow<'_, str>) = match c.command {
            MenuCommand::Capture | MenuCommand::StopVideo => return self.paint_main(c.place, p),
            MenuCommand::Long => (icons::LONG, words::LONG.into()),
            MenuCommand::Video => (icons::VIDEO, words::VIDEO.into()),
            MenuCommand::Web => (icons::DEVICES, words::WEB.into()),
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
            MenuCommand::Capture | MenuCommand::StopVideo => {
                Spoken::new(self.main_label()).key(&self.hotkey)
            }
            MenuCommand::Long => Spoken::new(words::LONG),
            MenuCommand::Video => Spoken::new(words::VIDEO),
            MenuCommand::Web => Spoken::new(words::WEB),
            MenuCommand::Later(delay) => Spoken::new(&words::later(delay.seconds())),
            MenuCommand::Latest => Spoken::new(words::LATEST),
            MenuCommand::Settings => Spoken::new(words::SETTINGS),
            MenuCommand::Quit => Spoken::new(words::QUIT),
        }
    }
}

impl Menu {
    fn main_label(&self) -> &'static str {
        if self.is_recording {
            words::STOP_VIDEO
        } else {
            words::CAPTURE
        }
    }

    fn paint_main(&self, r: DipRect, p: &Painter) {
        let square = icons::leading(r, TEXT_LEFT, 24.0);
        if self.is_recording {
            p.icon(icons::VIDEO, icons::VIEW, square, 2.4, WHITE);
        } else {
            icons::scissors(p, square, 2.4, 0.0, WHITE);
        }
        let text = rest_of(r, square.right() + GAP);
        p.text(
            self.main_label(),
            text,
            Type::medium(19.0),
            Align::Left,
            WHITE,
        );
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
        for (has_latest, is_recording) in [(false, false), (true, false), (true, true)] {
            let menu = Menu {
                hotkey: "PrtScn".into(),
                delay: Delay::Five,
                has_latest,
                is_recording,
            };
            let scene = assert_named(&menu, &format!("latest: {has_latest}"));
            let main = if is_recording {
                "หยุดอัดวิดีโอ"
            } else {
                "แคปจอ"
            };
            assert_eq!(
                names(&scene),
                [
                    main,
                    "แคปแบบเลื่อน",
                    "อัดวิดีโอ",
                    "ลองเว็บหลายขนาด",
                    "แคปในอีก 5 วินาที",
                    "เปิดภาพล่าสุด",
                    "ตั้งค่า",
                    "ปิด SnapKub"
                ]
            );
            assert_eq!(named(&scene, main).shortcut, "PrtScn");
            // Only one thing is taken at a time.
            assert_eq!(named(&scene, "แคปแบบเลื่อน").works, !is_recording);
            assert_eq!(named(&scene, "อัดวิดีโอ").works, !is_recording);
            assert_eq!(named(&scene, "ลองเว็บหลายขนาด").works, !is_recording);
            // A button that is off still has its name, and says that nothing can be done with it.
            assert_eq!(named(&scene, "เปิดภาพล่าสุด").works, has_latest);
        }
    }
}

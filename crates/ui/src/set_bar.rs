//! What an open set looks like while people work on something else: how many pictures there are,
//! that they can be pasted, and the way to the next one.

use std::{borrow::Cow, rc::Rc};

use application::shelf::Shelf;
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect},
    scaling,
};

use crate::{
    card::pile,
    icons,
    painter::{Align, Painter, Studio, Type},
    panel::{Control, Stage, View},
    strings::set as words,
    theme::{Theme, WHITE},
    voice::Spoken,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarCommand {
    /// Opens the board, or copies the pictures again if they cannot be pasted right now.
    All,
    More,
    End,
}

pub struct SetBar {
    /// The picture that was added last.
    top: Option<Rc<Shelf>>,
    count: usize,
    more_width: f32,
    pub is_copied: bool,
}

const SIZE: DipSize = DipSize { w: 364.0, h: 76.0 };
const LEFT: f32 = 10.0;
const RIGHT: f32 = 12.0;
const GAP: f32 = 6.0;
const ALL_HEIGHT: f32 = 60.0;
const BUTTON: f32 = 44.0;
const MORE_STYLE: Type = Type::medium(17.0);
/// Where the pile of pictures is.
const PILE: DipRect = DipRect {
    x: LEFT + GAP,
    y: 8.0,
    w: 68.0,
    h: ALL_HEIGHT,
};
/// The top picture lies a little lower, to make room for the sheets behind it.
const DROP: f32 = 4.0;
const THUMB: DipSize = DipSize { w: 58.0, h: 40.0 };
const TEXT_LEFT: f32 = PILE.x + PILE.w + 14.0;

impl SetBar {
    /// Both lines of the big button.
    fn state(&self) -> String {
        format!("{} {}", words::count(self.count), self.ready())
    }

    /// What the second line says: whether the pictures can be pasted.
    fn ready(&self) -> &'static str {
        match self.count {
            _ if !self.is_copied => words::AGAIN,
            0 | 1 => words::READY_ONE,
            _ => words::READY,
        }
    }

    pub fn new(top: Option<Rc<Shelf>>, count: usize, is_copied: bool, studio: &Studio) -> Self {
        Self {
            top,
            count,
            more_width: studio.measure(words::MORE, MORE_STYLE) + 28.0,
            is_copied,
        }
    }
}

impl View for SetBar {
    type Command = BarCommand;

    fn size(&self) -> DipSize {
        SIZE
    }

    fn controls(&self) -> Vec<Control<BarCommand>> {
        let top = (SIZE.h - BUTTON) / 2.0;
        let end = DipRect::new(SIZE.w - RIGHT - BUTTON, top, BUTTON, BUTTON);
        let w = self.more_width;
        let more = DipRect::new(end.x - GAP - w, top, w, BUTTON);
        let all = DipRect::new(LEFT, PILE.y, more.x - GAP - LEFT, ALL_HEIGHT);
        let what = if self.is_copied {
            words::SEE_ALL
        } else {
            words::AGAIN
        };
        vec![
            Control::plain(BarCommand::All, all).tip(what),
            Control::main(BarCommand::More, more),
            Control::plain(BarCommand::End, end).tip(words::END),
        ]
    }

    fn can_drag(&self, _: DipPoint) -> bool {
        true
    }

    /// A picture that cannot be shown is no reason to hide that the set is there.
    fn dress(&self, stage: &mut Stage) {
        let scale = stage.scale();
        let room = scale.size_px(THUMB);
        let picture = self
            .top
            .as_ref()
            .and_then(|top| top.picture().ok())
            .and_then(|p| scaling::scaled(&p, scaling::fit(p.size(), room)).ok());
        let Some(picture) = picture else {
            return;
        };
        let (c, size) = (PILE.centre(), picture.size());
        let at = PxPoint::new(
            scale.px(c.x) - size.w / 2,
            scale.px(c.y + DROP) - size.h / 2,
        );
        let sheet = scale.rect_dip(PxRect::new(at.x, at.y, size.w, size.h));
        let theme = stage.theme();
        let _ = stage.paint(|p| pile(p, sheet, 4.0, &theme));
        stage.picture(&picture, at, DipRect::new(0.0, 0.0, SIZE.w, SIZE.h));
    }

    fn paint(&self, _: &Painter, _: &Theme) {}

    fn paint_control(&self, c: &Control<BarCommand>, _: bool, p: &Painter, theme: &Theme) {
        match c.command {
            BarCommand::All => {
                let line = |y, h| DipRect::new(TEXT_LEFT, y, c.place.right() - TEXT_LEFT, h);
                let count = words::count(self.count);
                let style = Type::medium(18.0);
                p.text(&count, line(16.4, 24.3), style, Align::Left, theme.ink);
                let ink = if self.is_copied {
                    theme.muted
                } else {
                    theme.snap_text
                };
                let style = Type::regular(14.0);
                p.text(self.ready(), line(40.7, 18.9), style, Align::Left, ink);
            }
            BarCommand::More => p.text(words::MORE, c.place, MORE_STYLE, Align::Centre, WHITE),
            BarCommand::End => {
                let icon = c.place.inset(11.0);
                p.icon(icons::CLOSE, icons::VIEW, icon, icons::STROKE, theme.ink);
            }
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    /// The two lines on the big button are what it tells about the set, not what it is called.
    fn spoken(&self, c: &Control<BarCommand>) -> Spoken {
        match c.command {
            BarCommand::All => {
                let what = if self.is_copied {
                    words::SEE_ALL
                } else {
                    words::AGAIN
                };
                Spoken::new(what).hint(&self.state())
            }
            BarCommand::More => Spoken::new(words::MORE),
            BarCommand::End => Spoken::new(words::END),
        }
    }

    fn news(&self) -> Vec<String> {
        if self.count == 0 {
            return Vec::new();
        }
        vec![self.state()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heard::{assert_named, named, names};

    #[test]
    fn every_state_of_the_bar_has_names_and_says_whether_the_set_can_be_pasted() {
        let studio = Studio::new().unwrap();
        for count in [0, 1, 3] {
            for is_copied in [true, false] {
                let bar = SetBar::new(None, count, is_copied, &studio);
                let state = format!("{count} pictures, copied: {is_copied}");
                let scene = assert_named(&bar, &state);
                assert_eq!(scene.title, words::TITLE);
                let all = if is_copied {
                    words::SEE_ALL
                } else {
                    words::AGAIN
                };
                assert_eq!(names(&scene), [all, words::MORE, words::END], "{state}");
                // The two lines on the big button are told as they are.
                let lines = words::count(count);
                assert!(named(&scene, all).hint.starts_with(&lines), "{state}");
                assert_eq!(bar.news().len(), usize::from(count > 0), "{state}");
            }
        }
    }
}

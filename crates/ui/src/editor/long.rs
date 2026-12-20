//! Scrolling through a picture that is too long to be read as a whole: with the wheel, the keys and the bar
//! at its side. What people are doing on the picture goes on while it moves.

use std::time::Instant;

use application::edit::Picked;
use domain::geometry::{DipPoint, DipRect, PxPoint};

use super::{Change, Editor, popup::keys};
use crate::{
    painter::Painter,
    panel::Hand,
    scroll::{self, Scroll},
    theme::Theme,
};

/// Design units for each notch of the wheel.
const NOTCH: f32 = 120.0;
/// What people read last stays in sight when they go on by a page.
const STAYS: f32 = 60.0;
/// The field is in sight if no more of it than this is hidden.
const NOTHING_MUCH: f32 = 1.0;

/// How far down the picture is scrolled, in design units.
#[derive(Debug, Default)]
pub(super) struct Travel {
    scroll: Scroll,
    /// How far below the upper end of the bar people hold it.
    held: Option<f32>,
    /// People know that there is more to see.
    is_known: bool,
}

impl Travel {
    pub fn at(&self) -> f32 {
        self.scroll.at()
    }

    pub fn is_moving(&self) -> bool {
        self.scroll.is_moving()
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn let_go(&mut self) {
        self.held = None;
    }

    pub fn is_known(&self) -> bool {
        self.is_known
    }
}

impl Editor {
    /// Where everything that belongs to the picture can be seen: anywhere, or between the header and the
    /// bars if the picture goes on behind them.
    pub(super) fn lane(&self) -> DipRect {
        let fit = self.fit();
        if !fit.is_long() {
            return self.plan.all();
        }
        let (seen, canvas) = (self.scale.rect_dip(fit.seen()), self.plan.canvas());
        DipRect::new(canvas.x, seen.y, canvas.w, seen.h)
    }

    fn scroll_most(&self) -> f32 {
        self.scale.dip(self.fit().scroll_most())
    }

    fn scroll_to(&mut self, y: f32) {
        self.travel.is_known = true;
        self.travel.scroll.send(y.clamp(0.0, self.scroll_most()));
    }

    /// Goes there at once.
    fn jump_to(&mut self, y: f32) {
        self.travel.is_known = true;
        self.travel.scroll.jump(y.clamp(0.0, self.scroll_most()));
        self.follow_scroll();
    }

    pub(super) fn scroll_by_wheel(&mut self, notches: f32) -> Change {
        self.scroll_to(self.travel.scroll.to() - notches * NOTCH);
        if self.travel.is_moving() {
            Change::Anything
        } else {
            Change::Nothing
        }
    }

    /// Answers whether this key goes through the picture.
    pub(super) fn scroll_by_key(&mut self, code: u16) -> bool {
        let page = self.scale.dip(self.fit().seen().h) - STAYS;
        let to = self.travel.scroll.to();
        let to = match code {
            keys::PAGE_UP => to - page,
            keys::PAGE_DOWN => to + page,
            keys::HOME => 0.0,
            keys::END => self.scroll_most(),
            keys::UP => to - NOTCH,
            keys::DOWN => to + NOTCH,
            _ => return false,
        };
        self.scroll_to(to);
        self.fit().is_long()
    }

    /// Answers whether the picture moved.
    pub(super) fn step_scroll(&mut self, now: Instant, calm: bool) -> bool {
        let moved = self.travel.scroll.step(now, calm);
        if moved {
            self.follow_scroll();
        }
        moved
    }

    /// Another spot of the picture is under the pointer now, and the field is at another place.
    fn follow_scroll(&mut self) {
        self.seat_field();
        match self.last_hand {
            _ if self.travel.is_held() => {}
            (Hand::Down | Hand::Drag, at, constrain) => {
                let spot = self.fit().to_picture(at);
                self.editing.drag(spot, constrain);
            }
            (Hand::Over | Hand::Up, at, _) => self.under = self.look_under(at),
            (Hand::Away | Hand::Lost, ..) => {}
        }
    }

    /// Does what may give the picture another shape or another place on the window. What people look at
    /// stays in sight, as far as it is still there.
    pub(super) fn reshaped<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let (before, crop) = (self.fit(), self.document().crop());
        let done = change(self);
        let after = self.fit();
        if after == before {
            return done;
        }
        let most = after.scroll_most();
        let down = if self.document().crop() == crop {
            // Both ends stay ends when a backdrop comes or goes.
            let share = before.scroll() as f32 / before.scroll_most().max(1) as f32;
            share * most as f32
        } else {
            let row = before.to_picture(before.seen().middle());
            let is_at = after.to_screen(row).y + after.scroll() as f32;
            is_at - after.seen().middle().y as f32
        };
        let down = (down.round() as i32).clamp(0, most);
        self.travel.scroll.jump(self.scale.dip(down));
        if after.is_long() {
            // It rests at once: to let all of it settle, all of it would have to be drawn.
            self.pop = None;
            self.grown = 1.0;
        }
        done
    }

    /// People see what they type, wherever they scrolled before.
    pub(super) fn reveal_field(&mut self) {
        let fit = self.fit();
        let Some(writing) = self.writing.as_ref().filter(|_| fit.is_long()) else {
            return;
        };
        let (seen, to) = (self.scale.rect_dip(fit.seen()), self.travel.scroll.to());
        let place = writing.place;
        let y = place.y - (to - self.travel.at());
        let hidden = (y - seen.y).min(0.0) + (y + place.h - seen.bottom()).max(0.0);
        if hidden.abs() > NOTHING_MUCH {
            self.scroll_to(to + hidden);
        }
    }

    /// What people did not move by hand can be out of sight.
    pub(super) fn reveal_picked(&mut self) {
        let Picked::Mark(id) = self.editing.picked() else {
            return;
        };
        let document = self.document();
        if let Some(mark) = document.mark(id) {
            let place = self.box_on_window(mark.shape.outer_bounds(document.density()));
            let seen = self.scale.rect_dip(self.fit().seen());
            if place.y < seen.y || place.bottom() > seen.bottom() {
                self.scroll_to(self.travel.at() + place.centre().y - seen.centre().y);
            }
        }
    }

    // The bar

    /// What people see of the picture, up to where the bar begins, and how high all of it is.
    fn list(&self) -> (DipRect, f32) {
        let (fit, way) = (self.fit(), self.plan.scroll_way());
        let seen = self.scale.rect_dip(fit.seen());
        // In the middle of what can be taken hold of.
        let right = way.centre().x - scroll::BAR_AWAY - scroll::BAR / 2.0;
        let list = DipRect::new(seen.x, seen.y, right - seen.x, seen.h);
        (list, self.scale.dip(fit.sheet().h))
    }

    pub(super) fn is_on_scroll_way(&self, at: DipPoint) -> bool {
        self.fit().is_long() && self.plan.scroll_way().contains(at)
    }

    /// Takes hold of the bar. A press beside it brings it there first.
    pub(super) fn press_scroll_way(&mut self, at: DipPoint) {
        let (list, all) = self.list();
        let Some(bar) = self.travel.scroll.bar(list, all) else {
            return;
        };
        let is_on = (bar.y..bar.bottom()).contains(&at.y);
        let held = if is_on { at.y - bar.y } else { bar.h / 2.0 };
        self.travel.held = Some(held);
        if !is_on {
            self.scroll_to(scroll::at_bar(list, all, at.y - held));
        }
    }

    pub(super) fn drag_bar(&mut self, at: PxPoint) {
        let (list, all) = self.list();
        if let Some(held) = self.travel.held {
            self.jump_to(scroll::at_bar(list, all, self.scale.dip(at.y) - held));
        }
    }

    pub(super) fn paint_scroll_bar(&self, p: &Painter, theme: &Theme) {
        let (list, all) = self.list();
        self.travel.scroll.paint_bar(list, all, p, theme);
    }
}

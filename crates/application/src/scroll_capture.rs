//! Scrolls through something and takes all of it as one picture.
//!
//! It looks at the screen many times a second. Once nothing moves any more, it joins what is new to the
//! picture and turns the wheel again. Where turning the wheel does nothing, people scroll themselves, and
//! it goes on joining.

use std::{
    mem,
    time::{Duration, Instant},
};

use domain::{
    geometry::{PxPoint, PxRect},
    long_picture::{Frame, LongPicture, Step},
    picture::Picture,
};

use crate::ports::{PortError, ScreenSource, WHEEL_NOTCH, Wheel};

/// From one look to the next.
const LOOK_AGAIN: Duration = Duration::from_millis(40);
/// The same while nothing moves and nothing is expected to.
const LOOK_IDLY: Duration = Duration::from_millis(100);
/// Nothing that people scroll has come to rest earlier than this, and pictures in it take a moment to
/// come in.
const SOONEST: Duration = Duration::from_millis(150);
/// Busy programs need this long to begin.
const SLOW: Duration = Duration::from_millis(400);
/// Something that plays never stands still. After this long it has to do.
const PATIENCE: Duration = Duration::from_secs(1);
/// The same once it has played on for so many steps.
const LESS_PATIENCE: Duration = Duration::from_millis(350);
const PLAYS_ON: u8 = 2;
/// Some windows glide on for longer than others, so it may take more than one turn back to find the place.
const MOST_BACKS: u8 = 4;
/// So much of the view may go by in one step. The rest is what the next view is recognized by.
const STRIDE: f32 = 0.6;
const LEAST_TURN: i32 = 30;
const MOST_TURN: i32 = 10 * WHEEL_NOTCH;
/// When turning it this far changes nothing, this is the end.
const FRUITLESS: i32 = 2 * WHEEL_NOTCH;
/// Where else to try the wheel, as shares of the area. People may have the pointer on something that does
/// not scroll, such as a toolbar, or a window of ours may lie there.
const SPOTS: [(f32, f32); 3] = [(0.5, 0.5), (0.5, 0.75), (0.75, 0.5)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Rolling,
    /// The pointer is somewhere else, such as on its way to a button.
    Paused,
    /// The wheel does nothing here, so people have to scroll.
    ByHand,
    /// They scrolled so far that what is there does not join what was there.
    Behind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Bottom,
    /// It is as long as a picture may get.
    Full,
}

/// What the last turn of the wheel has led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turned {
    /// It is not known yet.
    Down,
    /// That was too far, so this went back, so many times by now.
    Back(u8),
    Answered,
}

pub struct ScrollCapture {
    area: PxRect,
    /// The first view, until it stands still.
    first: Option<Frame>,
    long: Option<LongPicture>,
    mode: Mode,
    /// What the look before this one said.
    seen: Option<Step>,
    /// What the screen looked like then.
    print: u64,
    /// In how many steps, one after the other, something went on playing.
    restless: u8,
    turned: Turned,
    /// How far the wheel turned last, and when.
    turn: i32,
    since: Instant,
    /// The most rows that went by for one unit of the wheel.
    rate: f32,
    /// No turn goes further than this. It shrinks when one went too far, and grows again after that.
    limit: i32,
    /// How far it has turned since anything moved.
    fruitless: i32,
    has_moved: bool,
    /// How many of the spots were tried.
    tried: usize,
    /// The window that the wheel turned in first. Nothing else is for scrolling.
    window: Option<usize>,
    /// The pointer is where people want it to scroll, and not only where a button was.
    is_pointed: bool,
}

impl ScrollCapture {
    pub fn new(area: PxRect, now: Instant) -> Self {
        Self {
            area,
            first: None,
            long: None,
            mode: Mode::Rolling,
            seen: None,
            print: 0,
            restless: 0,
            turned: Turned::Answered,
            turn: WHEEL_NOTCH,
            since: now,
            rate: 0.0,
            limit: MOST_TURN,
            fruitless: 0,
            has_moved: false,
            tried: 0,
            window: None,
            is_pointed: true,
        }
    }

    /// The pointer says nothing about what to scroll, so it starts in the middle.
    pub fn from_the_middle(self) -> Self {
        Self {
            is_pointed: false,
            ..self
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn area(&self) -> PxRect {
        self.area
    }

    /// How long to wait for the next look.
    pub fn pause(&self) -> Duration {
        let is_idle = self.mode != Mode::Rolling && self.seen == Some(Step::Same);
        if is_idle { LOOK_IDLY } else { LOOK_AGAIN }
    }

    /// How high the picture is by now.
    pub fn height(&self) -> i32 {
        let long = self.long.as_ref().map(LongPicture::height);
        long.unwrap_or(self.area.h)
    }

    /// Nothing, if it ended before anything was there to take.
    pub fn finish(self) -> Option<Result<Picture, PortError>> {
        match (self.long, self.first) {
            (Some(long), _) => Some(long.finish().map_err(PortError::from)),
            (None, first) => first.map(|frame| Ok(frame.picture().clone())),
        }
    }

    /// Looks at the screen and does what is next. Answers when there is no more to come.
    pub fn look(
        &mut self,
        now: Instant,
        source: &dyn ScreenSource,
        wheel: &dyn Wheel,
    ) -> Result<Option<End>, PortError> {
        let frame = Frame::new(source.grab(self.area)?);
        let Some(long) = &self.long else {
            self.begin(frame, now, wheel);
            return Ok(None);
        };
        let step = long.look(&frame);
        let is_still = self.seen.replace(step) == Some(step);
        let is_calm = mem::replace(&mut self.print, frame.print()) == frame.print();
        let end = match self.mode {
            Mode::Rolling | Mode::Paused => self.roll(frame, step, is_still && is_calm, now, wheel),
            Mode::ByHand | Mode::Behind => {
                self.follow(frame, step, is_still);
                None
            }
        };
        let is_full = self.long.as_ref().is_some_and(LongPicture::is_full);
        Ok(if is_full { Some(End::Full) } else { end })
    }

    /// The window under the area may still be taking on the look of an active one.
    fn begin(&mut self, frame: Frame, now: Instant, wheel: &dyn Wheel) {
        let before = self.first.replace(frame);
        let has_waited = now.saturating_duration_since(self.since) >= SLOW;
        let Some(frame) = self.first.take_if(|frame| {
            has_waited || before.is_some_and(|b| b.picture().argb() == frame.picture().argb())
        }) else {
            return;
        };
        self.long = Some(LongPicture::new(frame));
        // People who clicked on a window did so on the part that they mean.
        if !self.is_pointed || !self.is_well_inside(wheel.pointer()) {
            self.try_elsewhere(wheel);
        }
        self.turn_on(now, wheel);
        while self.mode == Mode::Paused && self.try_elsewhere(wheel) {
            self.turn_on(now, wheel);
        }
    }

    /// Takes the pointer to the next spot. `false` when there is none left.
    fn try_elsewhere(&mut self, wheel: &dyn Wheel) -> bool {
        let Some((x, y)) = SPOTS.get(self.tried) else {
            return false;
        };
        self.tried += 1;
        let along = |from: i32, length: i32, share: f32| from + (length as f32 * share) as i32;
        let area = self.area;
        wheel.put_pointer(PxPoint::new(
            along(area.x, area.w, *x),
            along(area.y, area.h, *y),
        ));
        true
    }

    fn is_well_inside(&self, at: PxPoint) -> bool {
        let edge = (self.area.w.min(self.area.h) / 8).min(24);
        self.area.grow(-edge).contains(at)
    }

    fn roll(
        &mut self,
        frame: Frame,
        step: Step,
        is_still: bool,
        now: Instant,
        wheel: &dyn Wheel,
    ) -> Option<End> {
        let waited = now.saturating_duration_since(self.since);
        let is_slow = matches!(step, Step::Same | Step::Up(_)) && self.turned != Turned::Answered;
        let least = if is_slow { SLOW } else { SOONEST };
        let patience = if self.restless < PLAYS_ON {
            PATIENCE
        } else {
            LESS_PATIENCE
        };
        if waited < least || !(is_still || waited >= patience) {
            return None;
        }
        self.restless = if is_still {
            0
        } else {
            self.restless.saturating_add(1)
        };
        let turned = mem::replace(&mut self.turned, Turned::Answered);
        match step {
            Step::Up(_) if turned == Turned::Back(1) => return Some(End::Bottom),
            // Pages get shorter at their end, when what said that more was coming goes away.
            Step::Same | Step::Up(_) if turned == Turned::Down => {
                self.fruitless += self.turn;
                if self.fruitless >= FRUITLESS {
                    if self.has_moved {
                        return Some(End::Bottom);
                    }
                    if self.try_elsewhere(wheel) {
                        self.fruitless = 0;
                        self.turn_on(now, wheel);
                        return None;
                    }
                    self.mode = Mode::ByHand;
                    return None;
                }
            }
            Step::Lost => {
                // Either that was too far, or this is the end and something plays there. Going back the same
                // way tells.
                let backs = match turned {
                    Turned::Down if self.turn > LEAST_TURN => 1,
                    Turned::Back(backs) if backs < MOST_BACKS => backs + 1,
                    _ => {
                        self.mode = Mode::Behind;
                        return None;
                    }
                };
                if self.turn_wheel(self.turn, wheel) {
                    self.mode = Mode::Rolling;
                    self.turned = Turned::Back(backs);
                    self.since = now;
                    self.seen = None;
                } else {
                    // The way back has to wait until the pointer is there again.
                    self.mode = Mode::Paused;
                    self.turned = turned;
                }
                return None;
            }
            Step::Down(by) => {
                if turned == Turned::Down {
                    self.rate = self.rate.max(by as f32 / self.turn as f32);
                    self.limit = (self.limit * 3 / 2).min(MOST_TURN);
                }
                self.fruitless = 0;
                self.has_moved = true;
            }
            Step::Same | Step::Up(_) => {}
        }
        if matches!(turned, Turned::Back(_)) {
            self.limit = self.turn / 2;
        }
        if let Some(long) = &mut self.long {
            long.add(frame);
        }
        self.turn_on(now, wheel);
        None
    }

    fn view(&self) -> i32 {
        self.long.as_ref().map_or(self.area.h, LongPicture::view)
    }

    /// The wheel only turns while the pointer is where it should scroll. So people can go to a button, or
    /// to another window, and nothing else moves.
    fn turn_wheel(&mut self, by: i32, wheel: &dyn Wheel) -> bool {
        let window = wheel.window_under();
        let is_there =
            self.area.contains(wheel.pointer()) && self.window.is_none_or(|first| first == window);
        let has_turned = is_there && wheel.turn(by);
        if has_turned {
            self.window = Some(window);
        }
        has_turned
    }

    fn turn_on(&mut self, now: Instant, wheel: &dyn Wheel) {
        let most = if self.rate > 0.0 {
            (self.view() as f32 * STRIDE / self.rate) as i32
        } else {
            WHEEL_NOTCH
        };
        let most = most.min(self.limit);
        // Some programs hear only whole notches.
        let whole = most / WHEEL_NOTCH * WHEEL_NOTCH;
        self.turn = if whole > 0 { whole } else { most }.clamp(LEAST_TURN, MOST_TURN);
        self.since = now;
        self.seen = None;
        if self.turn_wheel(-self.turn, wheel) {
            self.mode = Mode::Rolling;
            self.turned = Turned::Down;
        } else {
            self.mode = Mode::Paused;
        }
    }

    /// People scroll, and this only looks.
    fn follow(&mut self, frame: Frame, step: Step, is_still: bool) {
        let quarter = self.view() / 4;
        let Some(long) = &mut self.long else {
            return;
        };
        let is_far = matches!(step, Step::Down(by) if by >= quarter);
        match step {
            Step::Down(_) if is_far || is_still => {
                long.add(frame);
                // The next look starts from here.
                self.seen = None;
            }
            Step::Same => {
                long.add(frame);
            }
            _ => {}
        }
        if step != Step::Lost {
            self.mode = Mode::ByHand;
        } else if is_still {
            self.mode = Mode::Behind;
        }
    }
}

#[cfg(test)]
mod tests;

//! Scrolls through something and takes all of it as one picture.
//!
//! It looks at the screen many times a second. People scroll as they like, and it joins what is new to the
//! picture. On request it scrolls to the end by itself: once nothing moves any more, it turns the wheel
//! again. Where that does nothing, it is up to people again.

use std::{
    mem,
    time::{Duration, Instant},
};

use domain::{
    geometry::{PxPoint, PxRect},
    long_picture::{Frame, Link, LongPicture, Step},
    picture::Picture,
};

use crate::ports::{PortError, ScreenSource, WHEEL_NOTCH, Wheel};

/// From one look to the next.
const LOOK_AGAIN: Duration = Duration::from_millis(40);
/// The same while people scroll. Dragging a scroll bar moves a long page by a whole view in no time.
const LOOK_CLOSELY: Duration = Duration::from_millis(15);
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
/// A hand that rests on the mouse moves the pointer no further than this. Whoever moves it further may be
/// scrolling with it.
const AT_REST: i32 = 8;
/// Where else to try the wheel, as shares of the area. People may have the pointer on something that does
/// not scroll, such as a toolbar, or a window of ours may lie there.
const SPOTS: [(f32, f32); 3] = [(0.5, 0.5), (0.5, 0.75), (0.75, 0.5)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// People scroll.
    ByHand,
    /// They scrolled so far that what is there does not join what was there.
    Behind,
    /// It scrolls by itself.
    Rolling,
    /// It would, but the pointer is somewhere else, such as on its way to a button.
    Paused,
    /// It was to scroll by itself and could not, so people have to go on.
    Stuck,
}

impl Mode {
    pub fn is_by_itself(self) -> bool {
        matches!(self, Self::Rolling | Self::Paused)
    }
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
    /// The one before that said the same.
    is_still: bool,
    /// Since when nothing joins the picture.
    lost: Option<Instant>,
    /// Something new that has not moved far enough yet to be worth joining.
    near: Option<(Frame, Link)>,
    /// Where the pointer was at the last look, and whether it was there before.
    pointer: PxPoint,
    is_resting: bool,
    /// Where the pointer was when people scrolled last, and the window there.
    spot: Option<(PxPoint, usize)>,
    /// So many rows the last view was above the end of the picture.
    above: i32,
    /// What the screen looked like then.
    print: u64,
    /// In how many steps, one after the other, something went on playing.
    restless: u8,
    turned: Turned,
    /// How far the wheel turned last, and when.
    turn: i32,
    /// Where the pointer was then.
    turned_at: PxPoint,
    since: Instant,
    /// The most rows that went by for one unit of the wheel.
    rate: f32,
    /// No turn goes further than this. It shrinks when one went too far, and grows again after that.
    limit: i32,
    /// How far it has turned since anything moved.
    fruitless: i32,
    /// The wheel has moved something.
    has_moved: bool,
    /// How many of the spots were tried.
    tried: usize,
    /// The window that the wheel turned in first. Nothing else is for scrolling.
    window: Option<usize>,
}

impl ScrollCapture {
    /// Follows people who scroll, until `roll` says otherwise.
    pub fn new(area: PxRect, now: Instant) -> Self {
        Self {
            area,
            first: None,
            long: None,
            mode: Mode::ByHand,
            seen: None,
            is_still: false,
            lost: None,
            near: None,
            pointer: PxPoint::default(),
            is_resting: false,
            spot: None,
            above: 0,
            print: 0,
            restless: 0,
            turned: Turned::Answered,
            turn: WHEEL_NOTCH,
            turned_at: PxPoint::default(),
            since: now,
            rate: 0.0,
            limit: MOST_TURN,
            fruitless: 0,
            has_moved: false,
            tried: 0,
            window: None,
        }
    }

    /// Scrolls to the end by itself from now on, or leaves that to people again.
    pub fn roll(&mut self, on: bool, now: Instant, wheel: &dyn Wheel) {
        if on == self.mode.is_by_itself() {
            return;
        }
        self.mode = match (on, self.seen) {
            (false, _) => Mode::ByHand,
            // What is there does not join the picture. Only people know the way back.
            (true, Some(Step::Lost)) => Mode::Behind,
            (true, _) => Mode::Rolling,
        };
        // Before the first view stands still there is nothing to go on from.
        if self.mode == Mode::Rolling && self.long.is_some() {
            self.start(now, wheel);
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
        match self.mode {
            _ if self.long.is_none() => LOOK_AGAIN,
            Mode::Paused if self.seen == Some(Step::Same) => LOOK_IDLY,
            Mode::ByHand | Mode::Stuck if !self.is_still => LOOK_CLOSELY,
            // Whoever drags a scroll bar moves the pointer first. The wheel and the keys do not go as far.
            Mode::ByHand | Mode::Stuck if self.is_resting => LOOK_IDLY,
            _ => LOOK_AGAIN,
        }
    }

    /// How high the picture is by now.
    pub fn height(&self) -> i32 {
        let long = self.long.as_ref().map(LongPicture::height);
        long.unwrap_or(self.area.h)
    }

    /// Nothing, if it ended before anything was there to take.
    pub fn finish(mut self) -> Option<Result<Picture, PortError>> {
        self.join_near();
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
        let print = frame.print();
        let is_calm = mem::replace(&mut self.print, print) == print;
        let (step, link) = match self.seen {
            // Comparing takes far longer than looking, and nothing has changed.
            Some(step) if is_calm => (step, None),
            _ => {
                let link = long.link(&frame);
                (link.step(), Some(link))
            }
        };
        self.is_still = self.seen.replace(step) == Some(step);
        let pointer = wheel.pointer();
        self.is_resting = mem::replace(&mut self.pointer, pointer) == pointer;
        let end = if self.mode.is_by_itself() {
            self.go_on(frame, step, self.is_still && is_calm, now, wheel)
        } else {
            self.follow(frame, step, link, now, wheel);
            None
        };
        let is_full = self.long.as_ref().is_some_and(LongPicture::is_full);
        Ok(if is_full { Some(End::Full) } else { end })
    }

    /// The window under the area may still be taking on the look of an active one.
    fn begin(&mut self, frame: Frame, now: Instant, wheel: &dyn Wheel) {
        let Some(before) = self.first.take() else {
            self.first = Some(frame);
            return;
        };
        let is_still = before.picture().argb() == frame.picture().argb();
        let before = LongPicture::new(before);
        // People who scroll already want what was there before.
        if !is_still && matches!(before.look(&frame), Step::Down(_)) {
            self.long = Some(before);
        } else if is_still || now.saturating_duration_since(self.since) >= SLOW {
            self.long = Some(LongPicture::new(frame));
        } else {
            self.first = Some(frame);
            return;
        }
        if self.mode == Mode::Rolling {
            self.start(now, wheel);
        }
    }

    /// Begins to scroll by itself, wherever people have scrolled to.
    fn start(&mut self, now: Instant, wheel: &dyn Wheel) {
        self.join_near();
        self.above = match self.seen {
            Some(Step::Up(by)) => by,
            _ => 0,
        };
        self.turned = Turned::Answered;
        self.restless = 0;
        self.limit = MOST_TURN;
        self.fruitless = 0;
        self.has_moved = false;
        self.tried = 0;
        self.window = None;
        // The pointer is on a button now. What people scrolled is where it was before.
        let is_there = self.spot.is_some_and(|(spot, window)| {
            wheel.put_pointer(spot);
            // Something else may have come over it since.
            wheel.window_under() == window
        });
        if !is_there {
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

    fn go_on(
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
        // People may scroll at the same time. What they do says nothing about the wheel.
        let has_worked = turned != Turned::Answered && is_near(wheel.pointer(), self.turned_at);
        let before = self.above;
        self.above = match step {
            Step::Up(by) => by,
            Step::Lost => before,
            Step::Same | Step::Down(_) => 0,
        };
        // They had gone back up, and it comes down again to where the picture ends.
        let is_coming = turned == Turned::Down && self.above < before;
        match step {
            Step::Same | Step::Up(_) if is_coming => self.has_moved |= has_worked,
            Step::Up(by) if turned == Turned::Back(1) && by > before => return Some(End::Bottom),
            // Pages get shorter at their end, when what said that more was coming goes away.
            Step::Same | Step::Up(_) if turned == Turned::Down => {
                self.fruitless += match step {
                    Step::Same => self.turn,
                    // Once may have been people.
                    _ => self.turn.min(FRUITLESS / 2),
                };
                if self.fruitless >= FRUITLESS {
                    if self.has_moved {
                        return Some(End::Bottom);
                    }
                    if self.try_elsewhere(wheel) {
                        self.fruitless = 0;
                        // What did not scroll says nothing about where to go on.
                        self.window = None;
                        self.turn_on(now, wheel);
                        return None;
                    }
                    self.mode = Mode::Stuck;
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
                if turned == Turned::Down && has_worked {
                    self.rate = self.rate.max(by as f32 / self.turn as f32);
                    self.limit = (self.limit * 3 / 2).min(MOST_TURN);
                }
                self.fruitless = 0;
                self.has_moved |= has_worked;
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
            self.turned_at = wheel.pointer();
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
    fn follow(
        &mut self,
        frame: Frame,
        mut step: Step,
        mut link: Option<Link>,
        now: Instant,
        wheel: &dyn Wheel,
    ) {
        let quarter = self.view() / 4;
        // They scroll fast. What was there a moment ago may be what holds it together.
        let has_near = step == Step::Lost && self.join_near();
        let is_well_inside = self.is_well_inside(self.pointer);
        let Some(long) = &mut self.long else {
            return;
        };
        if has_near {
            let found = long.link(&frame);
            step = found.step();
            link = Some(found);
            self.seen = Some(step);
        }
        if step != Step::Lost {
            self.lost = None;
        }
        match step {
            Step::Down(by) => {
                let link = link.unwrap_or_else(|| long.link(&frame));
                if is_well_inside {
                    self.spot = Some((self.pointer, wheel.window_under()));
                }
                if by >= quarter || self.is_still {
                    long.join(frame, link);
                    self.near = None;
                    // The next look starts from here.
                    self.seen = None;
                } else {
                    self.near = Some((frame, link));
                }
                self.mode = Mode::ByHand;
            }
            Step::Same => {
                // Without a link this is the very view that is there already.
                if let Some(link) = link {
                    long.join(frame, link);
                }
                self.near = None;
                if self.mode == Mode::Behind {
                    self.mode = Mode::ByHand;
                }
            }
            Step::Up(_) => {
                self.near = None;
                self.mode = Mode::ByHand;
            }
            Step::Lost => {
                // On their way past they need not hear about it.
                let since = *self.lost.get_or_insert(now);
                if now.saturating_duration_since(since) >= SOONEST {
                    self.mode = Mode::Behind;
                }
            }
        }
    }

    /// Says whether there was anything to join.
    fn join_near(&mut self) -> bool {
        let (Some(long), Some((frame, link))) = (&mut self.long, self.near.take()) else {
            return false;
        };
        long.join(frame, link);
        true
    }
}

fn is_near(a: PxPoint, b: PxPoint) -> bool {
    (a.x - b.x).abs() <= AT_REST && (a.y - b.y).abs() <= AT_REST
}

#[cfg(test)]
mod tests;

//! The moment of choosing: every screen freezes, and people point or drag on it.
//!
//! One plain window per monitor. Nothing is kept in memory but the frozen pictures themselves:
//! each repaint builds only the changed places, a band of rows at a time.

mod base;
mod session;
mod sheet;
mod sprites;
mod still;

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use application::{capture::Capture, ports::PortError};
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    motion::{self, mix},
    picture::Picture,
};
use platform::{event_loop::Next, focus, hotkey::BorrowedKeys, preferences::double_click_time};

use self::{
    base::{Dash, Look, Ring, changes},
    sheet::Sheet,
    sprites::{Sign, Sprite, hint, lens, tag},
};
pub use self::{session::Session, still::still};
use crate::{
    icons::blade_angle,
    inbox::{Input, Queue},
    panel::Kit,
    strings::overlay as words,
};

const LINE: f32 = 3.0;
const SNIPPED_LINE: f32 = 4.0;
/// Dash, then dash and gap together.
const DASH: (f32, f32) = (12.0, 22.0);
/// How far the dashes run in one turn of their loop.
const DASH_RUN: f32 = 44.0;
/// Once people know the app, hints wait until the pointer has rested this long.
const REST: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayEvent {
    Chosen(PxRect),
    Cancelled,
}

/// What happens with the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// What is seen there.
    Seen,
    /// All that can be scrolled to.
    Long,
}

impl Take {
    fn title(self) -> &'static str {
        match self {
            Self::Seen => words::TITLE,
            Self::Long => words::LONG_TITLE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Choosing,
    /// The cut is made and only the small show is left.
    Snipping(PxRect, Instant),
    Over,
}

/// A piece of glass that belongs to one monitor and is made again when it moves to another.
struct Piece<K> {
    sprite: Sprite,
    home: usize,
    /// What it shows now; when this stays the same there is nothing to draw.
    shows: Option<K>,
}

#[derive(Clone, PartialEq)]
struct TagShows {
    text: String,
    sign: Sign,
    hole: PxRect,
}

struct Lens {
    glass: Piece<(PxPoint, PxRect)>,
    label: Sprite,
}

/// The frame on its way from one window to the next.
#[derive(Clone, Copy)]
struct Hop {
    from: PxRect,
    to: PxRect,
    since: Instant,
}

pub struct Overlay {
    /// Held when Windows would not give us the keyboard. Goes before the windows it belongs to.
    borrowed: Option<BorrowedKeys>,
    kit: Kit,
    pub capture: Capture,
    take: Take,
    /// In the order of the capture's screens. Empty until that screen is frozen.
    sheets: Vec<Option<Sheet>>,
    /// What people did on any of the sheets, in order, in desk coordinates.
    inputs: Rc<Queue>,
    phase: Phase,
    opened: Instant,
    hole: PxRect,
    hop: Option<Hop>,
    painted: Option<Look>,
    tag: Option<Piece<TagShows>>,
    lens: Option<Lens>,
    hint: Option<Piece<Take>>,
    /// Show the hints from the start.
    eager_hints: bool,
    hint_change: Option<(bool, Instant)>,
    moved_at: Instant,
    band: Vec<u32>,
    /// Until then a press is the second half of a double click on the button that opened this.
    deaf_until: Option<Instant>,
    /// Whether the keyboard still has to go back to where people were typing.
    took_focus: bool,
}

impl Overlay {
    pub fn new(kit: Kit, capture: Capture, eager_hints: bool, take: Take) -> Self {
        let now = Instant::now();
        Self {
            sheets: capture.screens().iter().map(|_| None).collect(),
            hole: capture.selection.rect(),
            inputs: Rc::default(),
            kit,
            capture,
            take,
            phase: Phase::Choosing,
            opened: now,
            hop: None,
            painted: None,
            tag: None,
            lens: None,
            hint: None,
            eager_hints,
            hint_change: None,
            moved_at: now,
            band: Vec::new(),
            deaf_until: None,
            took_focus: false,
            borrowed: None,
        }
    }

    /// People opened this with a click, and some click every button twice.
    pub fn expect_second_click(&mut self) {
        self.deaf_until = Some(self.opened + double_click_time());
    }

    /// Covers one monitor with its frozen picture.
    pub fn add(&mut self, index: usize, picture: Picture) -> Result<(), PortError> {
        let Some(screen) = self.capture.screens().get(index).copied() else {
            return Ok(());
        };
        let sheet = Sheet::new(
            screen,
            picture.clone(),
            self.inputs.clone(),
            self.take.title(),
        )?;
        self.capture.add_shot(index, picture);
        if let Some(slot) = self.sheets.get_mut(index) {
            *slot = Some(sheet);
        }
        Ok(())
    }

    /// Takes the keyboard. Called once every screen is frozen, because other programs may redraw
    /// when they stop being the active one.
    pub fn take_focus(&mut self) {
        focus::remember();
        self.took_focus = true;
        let home = self.home_of(self.capture.selection.pointer());
        self.borrowed = self.sheet(home).and_then(Sheet::take_focus);
    }

    pub fn take(&self) -> Take {
        self.take
    }

    pub fn is_over(&self) -> bool {
        self.phase == Phase::Over
    }

    pub fn is_choosing(&self) -> bool {
        self.phase == Phase::Choosing
    }

    /// Plays the cut on `area`, then ends. The keyboard goes back at once, so people can paste
    /// without waiting for the show.
    pub fn snip(&mut self, area: PxRect) {
        self.phase = Phase::Snipping(area, Instant::now());
        for sheet in self.sheets.iter().flatten() {
            sheet.let_clicks_through();
        }
        self.give_focus_back();
    }

    fn give_focus_back(&mut self) {
        self.borrowed = None;
        if std::mem::take(&mut self.took_focus) {
            focus::go_back();
        }
    }

    fn sheet(&self, index: usize) -> Option<&Sheet> {
        self.sheets.get(index)?.as_ref()
    }

    /// The monitor that holds `p`, or the first one.
    fn home_of(&self, p: PxPoint) -> usize {
        self.capture
            .screens()
            .iter()
            .position(|s| s.place.contains(p))
            .unwrap_or(0)
    }

    /// Handles what people did since the last call.
    pub fn events(&mut self) -> Option<OverlayEvent> {
        for sheet in self.sheets.iter_mut().flatten() {
            sheet.note_uncovered();
        }
        while let Some(input) = self.inputs.next() {
            if self.phase != Phase::Choosing {
                continue;
            }
            if let Some(event) = self.react(input) {
                return Some(event);
            }
        }
        None
    }

    fn react(&mut self, input: Input) -> Option<OverlayEvent> {
        const ENTER: u16 = 0x0D;
        const ESC: u16 = 0x1B;
        const TAB: u16 = 0x09;
        let selection = &mut self.capture.selection;
        match input {
            Input::Move(at) => {
                if selection.pointer() != at {
                    self.moved_at = Instant::now();
                }
                selection.move_to(at);
            }
            Input::Press(_) if self.deaf_until.is_some_and(|until| Instant::now() < until) => {}
            Input::Press(at) => {
                selection.press(at);
                if let Some(sheet) = self.sheet(self.home_of(at)) {
                    sheet.hold_mouse();
                }
            }
            Input::Release(at) => {
                let chosen = selection.release(at);
                for sheet in self.sheets.iter().flatten() {
                    sheet.let_mouse_go();
                }
                return chosen.map(OverlayEvent::Chosen);
            }
            Input::Interrupted => selection.let_go(),
            // A key still held from choosing "capture" is not a choice of what to capture.
            Input::Key(k) if k.code == ENTER && !k.repeat => {
                return Some(OverlayEvent::Chosen(selection.whole_screen()));
            }
            Input::Key(k) if k.code == TAB && !k.repeat => self.take_otherwise(),
            Input::Key(k) if k.code == ESC => return Some(OverlayEvent::Cancelled),
            Input::RightClick | Input::Deactivated | Input::Close | Input::SessionEnds => {
                return Some(OverlayEvent::Cancelled);
            }
            Input::Key(_)
            | Input::Char(_)
            | Input::Leave
            | Input::Wheel(_)
            | Input::Activated
            | Input::Minimised(_)
            | Input::Asked(_) => {}
        }
        None
    }

    fn take_otherwise(&mut self) {
        self.take = match self.take {
            Take::Seen => Take::Long,
            Take::Long => Take::Seen,
        };
        for sheet in self.sheets.iter().flatten() {
            sheet.say(self.take.title());
        }
    }

    /// Moves everything on and paints what changed.
    pub fn tick(&mut self, now: Instant) -> Result<Next, PortError> {
        let calm = self.kit.preferences.calm;
        if let Phase::Snipping(_, since) = self.phase {
            let elapsed = now.saturating_duration_since(since);
            let show = if calm {
                motion::SNIP
            } else {
                motion::OVERLAY_CLOSE
            };
            if show.is_over(elapsed, false) {
                self.phase = Phase::Over;
                self.sheets.clear();
            }
        }
        if self.is_over() {
            return Ok(Next::Wait);
        }
        let moving = self.step_hole(now, calm);
        let look = self.look(now, calm);
        let mut damage = self
            .painted
            .map_or_else(Vec::new, |before| changes(&before, &look));
        self.painted = Some(look);

        let mut next = if moving { Next::Frame } else { Next::Wait };
        next = next.sooner(self.step_hint(&look, now, calm, &mut damage)?);
        self.step_tag(&look, now, &mut damage)?;
        self.step_lens(&look, &mut damage)?;
        self.paint(&look, &damage);
        next = next.sooner(self.fade(now, calm));
        if look.ring.dash.is_some() && !calm {
            next = next.sooner(Next::WaitFor(motion::DASH_FRAME));
        }
        Ok(next)
    }

    /// Brings the frame closer to where it belongs. `true` while it is on its way.
    fn step_hole(&mut self, now: Instant, calm: bool) -> bool {
        if let Phase::Snipping(area, _) = self.phase {
            self.hole = area;
            return true;
        }
        let target = self.capture.selection.rect();
        if self.capture.selection.is_dragging() || calm || self.painted.is_none() {
            self.hop = None;
            self.hole = target;
            return false;
        }
        if self.hop.map_or(self.hole, |h| h.to) != target {
            self.hop = Some(Hop {
                from: self.hole,
                to: target,
                since: now,
            });
        }
        let Some(hop) = self.hop else {
            return false;
        };
        let elapsed = now.saturating_duration_since(hop.since);
        if motion::FRAME_HOP.is_over(elapsed, calm) {
            self.hop = None;
            self.hole = hop.to;
            return false;
        }
        self.hole = between(hop.from, hop.to, motion::FRAME_HOP.progress(elapsed, calm));
        true
    }

    fn look(&self, now: Instant, calm: bool) -> Look {
        let hole = self.hole;
        let screens = self.capture.screens();
        let bounds = screens
            .iter()
            .filter(|s| s.place.intersect(hole).is_some())
            .fold(PxRect::default(), |all, s| all.union(s.place));
        let scale = screens
            .get(self.home_of(hole.origin()))
            .map_or(Scale::ONE, |s| s.scale);
        if let Phase::Snipping(_, since) = self.phase {
            let mut ring = Ring::around(hole, bounds, SNIPPED_LINE, scale, None);
            let t = motion::SNIP.progress(now.saturating_duration_since(since), calm);
            ring.outer = grown(ring.outer, mix(motion::SNIP_FROM_SCALE, 1.0, t));
            return Look { hole, ring };
        }
        let turns = now.saturating_duration_since(self.opened).as_secs_f32()
            / motion::DASH_LOOP.duration().as_secs_f32();
        let dash = dash(scale, if calm { 0.0 } else { turns.fract() });
        Look {
            hole,
            ring: Ring::around(hole, bounds, LINE, scale, Some(dash)),
        }
    }

    fn step_tag(
        &mut self,
        look: &Look,
        now: Instant,
        damage: &mut Vec<PxRect>,
    ) -> Result<(), PortError> {
        let hole = look.hole;
        let home = self.home_of(hole.origin());
        let Some(sheet) = self.sheets.get(home).and_then(Option::as_ref) else {
            return Ok(());
        };
        let shows = match self.phase {
            Phase::Snipping(_, since) => {
                let t = now.saturating_duration_since(since).as_secs_f32()
                    / motion::SNIP.duration().as_secs_f32();
                let still = self.kit.preferences.calm;
                TagShows {
                    text: words::SNIPPED.to_owned(),
                    sign: Sign::Scissors(if still { 0.0 } else { blade_angle(t.min(1.0)) }),
                    hole,
                }
            }
            _ => TagShows {
                text: tag::size_text(hole),
                sign: Sign::of(self.take),
                hole,
            },
        };
        let piece = fit(&mut self.tag, home, sheet.scale, damage, tag::new)?;
        if piece.shows.as_ref() == Some(&shows) {
            return Ok(());
        }
        let before = piece.sprite.cover();
        let at = tag::place(hole, sheet.place, sheet.scale);
        let behind = sheet.behind(look, piece.sprite.glass_at(at));
        piece.sprite.renew(&*self.kit.studio()?, &behind, |p| {
            tag::write(p, &shows.text, shows.sign);
        })?;
        piece.sprite.at = Some(at);
        piece.shows = Some(shows);
        both(before, piece.sprite.cover(), damage);
        Ok(())
    }

    fn step_lens(&mut self, look: &Look, damage: &mut Vec<PxRect>) -> Result<(), PortError> {
        let pointer = self.capture.selection.pointer();
        let home = self.home_of(pointer);
        let sheet = self
            .sheets
            .get(home)
            .and_then(Option::as_ref)
            .filter(|_| self.phase == Phase::Choosing);
        if let Some(old) = self
            .lens
            .take_if(|l| sheet.is_none() || l.glass.home != home)
        {
            damage.extend([old.glass.sprite.cover(), old.label.cover()]);
        }
        let Some(sheet) = sheet else {
            return Ok(());
        };
        let mut lens = match self.lens.take() {
            Some(lens) => lens,
            None => Lens::new(sheet, home)?,
        };
        if lens.glass.shows != Some((pointer, look.hole)) {
            lens.renew(&self.kit, sheet, look, pointer, damage)?;
        }
        self.lens = Some(lens);
        Ok(())
    }

    fn step_hint(
        &mut self,
        look: &Look,
        now: Instant,
        calm: bool,
        damage: &mut Vec<PxRect>,
    ) -> Result<Next, PortError> {
        let selection = &self.capture.selection;
        let home = self.home_of(selection.pointer());
        let Some(sheet) = self.sheets.get(home).and_then(Option::as_ref) else {
            return Ok(Next::Wait);
        };
        let rested = now.saturating_duration_since(self.moved_at);
        // Few people take long pictures every day, so they see each time how it goes.
        let patient = self.eager_hints || self.take == Take::Long || rested >= REST;
        let wanted = self.phase == Phase::Choosing
            && !selection.is_dragging()
            && patient
            && !hint::is_near(self.take, selection.pointer(), sheet.place, sheet.scale);
        if !wanted && self.hint.is_none() {
            return Ok(if patient {
                Next::Wait
            } else {
                Next::WaitFor(REST.saturating_sub(rested))
            });
        }
        let take = self.take;
        if let Some(old) = self.hint.take_if(|p| p.shows.is_some_and(|t| t != take)) {
            damage.push(old.sprite.cover());
        }
        let make = |scale| hint::new(take, scale);
        let piece = fit(&mut self.hint, home, sheet.scale, damage, make)?;
        let at = hint::place(take, sheet.place, sheet.scale);
        let glass = piece.sprite.glass_at(at);
        let is_new = piece.shows.is_none();
        if is_new {
            piece.sprite.opacity = 0.0;
            self.hint_change = None;
        }
        if is_new || damage.iter().any(|d| d.intersect(glass).is_some()) {
            let behind = sheet.behind(look, glass);
            piece
                .sprite
                .renew(&*self.kit.studio()?, &behind, |p| hint::write(p, take))?;
            piece.sprite.at = Some(at);
            piece.shows = Some(take);
            damage.push(piece.sprite.cover());
        }
        let (on, since) = match self.hint_change {
            Some((on, since)) if on == wanted => (on, since),
            _ => *self.hint_change.insert((wanted, now)),
        };
        let elapsed = now.saturating_duration_since(since);
        let t = motion::TIP_FADE.progress(elapsed, calm);
        let before = piece.sprite.cover();
        let opacity = if on { t } else { 1.0 - t };
        if piece.sprite.opacity != opacity {
            piece.sprite.opacity = opacity;
            both(before, piece.sprite.cover(), damage);
        }
        if !motion::TIP_FADE.is_over(elapsed, calm) {
            return Ok(Next::Frame);
        }
        if !on {
            self.hint = None;
        }
        Ok(Next::Wait)
    }

    fn paint(&mut self, look: &Look, damage: &[PxRect]) {
        let mut tops: Vec<&Sprite> = Vec::with_capacity(4);
        tops.extend(self.hint.as_ref().map(|p| &p.sprite));
        tops.extend(self.tag.as_ref().map(|p| &p.sprite));
        if let Some(lens) = &self.lens {
            tops.extend([&lens.glass.sprite, &lens.label]);
        }
        for sheet in self.sheets.iter_mut().flatten() {
            if std::mem::take(&mut sheet.untouched) {
                sheet.paint(look, sheet.place, &tops, &mut self.band);
                continue;
            }
            for part in damage.iter().filter_map(|d| d.intersect(sheet.place)) {
                sheet.paint(look, part, &tops, &mut self.band);
            }
        }
    }

    /// In while people choose, and out once they have chosen.
    fn fade(&mut self, now: Instant, calm: bool) -> Next {
        if let Phase::Snipping(_, since) = self.phase {
            let elapsed = now.saturating_duration_since(since);
            let gone = motion::OVERLAY_CLOSE.progress(elapsed, false);
            for sheet in self.sheets.iter_mut().flatten().filter(|_| !calm) {
                sheet.fade_out(gone);
            }
            return Next::Frame;
        }
        let mut next = Next::Wait;
        for sheet in self.sheets.iter_mut().flatten() {
            if sheet.fade_in(now, calm) {
                next = Next::Frame;
            }
        }
        next
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.give_focus_back();
    }
}

impl Lens {
    fn new(sheet: &Sheet, home: usize) -> Result<Self, PortError> {
        let [sprite, label] = lens::new(sheet.scale)?;
        Ok(Self {
            glass: Piece {
                sprite,
                home,
                shows: None,
            },
            label,
        })
    }

    fn renew(
        &mut self,
        kit: &Kit,
        sheet: &Sheet,
        look: &Look,
        pointer: PxPoint,
        damage: &mut Vec<PxRect>,
    ) -> Result<(), PortError> {
        let before = [self.glass.sprite.cover(), self.label.cover()];
        let [at, label_at] = lens::place(pointer, sheet.place, sheet.scale);
        let on_screen = PxPoint::new(pointer.x - sheet.place.x, pointer.y - sheet.place.y);
        let big = lens::enlarge(&sheet.picture, on_screen, sheet.scale);
        let glass = &mut self.glass.sprite;
        glass.renew(&*kit.studio()?, &big, |p| lens::write(p, sheet.scale))?;
        glass.at = Some(at);
        let colour = sheet.picture.pixel(on_screen).unwrap_or(0);
        let behind = sheet.behind(look, self.label.glass_at(label_at));
        self.label.renew(&*kit.studio()?, &behind, |p| {
            lens::write_label(p, on_screen, colour);
        })?;
        self.label.at = Some(label_at);
        self.glass.shows = Some((pointer, look.hole));
        both(before[0], self.glass.sprite.cover(), damage);
        both(before[1], self.label.cover(), damage);
        Ok(())
    }
}

/// The dashes at a share of their loop.
fn dash(scale: Scale, turn: f32) -> Dash {
    let s = scale.factor();
    Dash {
        on: DASH.0 * s,
        period: DASH.1 * s,
        run: turn * DASH_RUN * s,
    }
}

/// The piece for monitor `home`, made new if the old one stood on another.
fn fit<'a, K>(
    slot: &'a mut Option<Piece<K>>,
    home: usize,
    scale: Scale,
    damage: &mut Vec<PxRect>,
    make: impl FnOnce(Scale) -> Result<Sprite, PortError>,
) -> Result<&'a mut Piece<K>, PortError> {
    if let Some(old) = slot.take_if(|p| p.home != home) {
        damage.push(old.sprite.cover());
    }
    let piece = match slot.take() {
        Some(piece) => piece,
        None => Piece {
            sprite: make(scale)?,
            home,
            shows: None,
        },
    };
    Ok(slot.insert(piece))
}

/// Marks the old and the new place of something, as one when they overlap.
fn both(before: PxRect, after: PxRect, damage: &mut Vec<PxRect>) {
    if before.intersect(after).is_some() {
        damage.push(before.union(after));
    } else {
        damage.extend([before, after].into_iter().filter(|r| !r.is_empty()));
    }
}

fn between(a: PxRect, b: PxRect, t: f32) -> PxRect {
    let v = |a: i32, b: i32| mix(a as f32, b as f32, t).round() as i32;
    let (x, y) = (v(a.x, b.x), v(a.y, b.y));
    PxRect::new(
        x,
        y,
        v(a.right(), b.right()) - x,
        v(a.bottom(), b.bottom()) - y,
    )
}

fn grown(r: PxRect, factor: f32) -> PxRect {
    let more = |n: i32| (n as f32 * (factor - 1.0) / 2.0).round() as i32;
    let (dx, dy) = (more(r.w), more(r.h));
    PxRect::new(r.x - dx, r.y - dy, r.w + 2 * dx, r.h + 2 * dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hop_starts_and_ends_exactly() {
        let (a, b) = (PxRect::new(-5, 3, 10, 10), PxRect::new(100, -50, 33, 7));
        assert_eq!((between(a, b, 0.0), between(a, b, 1.0)), (a, b));
    }

    #[test]
    fn growing_keeps_the_middle() {
        let r = PxRect::new(100, 100, 200, 100);
        assert_eq!(grown(r, 1.0), r);
        assert_eq!(grown(r, 1.1), PxRect::new(90, 95, 220, 110));
    }
}

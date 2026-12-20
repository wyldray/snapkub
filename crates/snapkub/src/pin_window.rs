//! A pinned picture at work: it follows the hand, grows and shrinks, and shows its buttons while
//! people point at it. Left alone it holds nothing but the packed picture.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use application::{ports::PortError, shelf::Shelf};
use domain::{
    geometry::{PxPoint, PxRect, PxSize, Scale},
    motion,
    picture::Picture,
    zoom::Zoom,
};
use platform::{
    event_loop::Next,
    preferences::Preferences,
    screens::{pointer, work_area},
};
use ui::{
    inbox::KeyPress,
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand},
    pin::{FRAME, PinCommand, Pinned, Strip},
};

use crate::placing;

/// On the way from the picture to the buttons the pointer may be on neither for a moment.
const GRACE: Duration = Duration::from_millis(250);
/// How long the tick after copying stays.
const TICK_STAYS: Duration = Duration::from_secs(1);
/// How far the arrow keys move a pin, in pixels. With Shift it goes faster.
const NUDGE: i32 = 1;
const FAST_NUDGE: i32 = 20;

pub struct PinWindow {
    /// Lies on the pin, so it has to go first.
    strip: Option<Panel<Strip>>,
    panel: Panel<Pinned>,
    kit: Kit,
    shelf: Rc<Shelf>,
    zoom: Zoom,
    /// Since when the pointer is on neither of the two.
    away: Option<Instant>,
    copied: Option<Instant>,
    /// What the strip covers, so that it comes up at once while the pin rests.
    ground: Option<Picture>,
}

/// What people want with the picture on a pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinWish {
    Copy,
    Edit,
}

/// Where a pin stood, and how large it was.
pub struct Spot {
    middle: PxPoint,
    zoom: Zoom,
}

impl PinWindow {
    /// Right where the picture was taken, if that is known and leaves something of the screen.
    pub fn open(kit: Kit, shelf: Rc<Shelf>, taken: Option<PxRect>) -> Result<Self, PortError> {
        let near = taken.map_or_else(pointer, PxRect::middle);
        let (free, scale) = work_area(near).ok_or(PortError::BadPicture)?;
        let zoom = Zoom::new(shelf.size(), room_in(free, scale));
        let outer = outer_size(&zoom, scale);
        let corner = match taken {
            Some(area) if area.size() == zoom.size() => {
                let frame = scale.px(FRAME);
                PxPoint::new(area.x - frame, area.y - frame)
            }
            _ => {
                let middle = taken.map_or_else(|| free.middle(), PxRect::middle);
                centred(middle, outer).kept_in(free).origin()
            }
        };
        Self::stand(kit, shelf, zoom, Stand::new(corner, scale))
    }

    /// In the spot where another pin was, and as much larger or smaller as that one.
    pub fn open_at(kit: Kit, shelf: Rc<Shelf>, spot: &Spot) -> Result<Self, PortError> {
        let (free, scale) = work_area(spot.middle).ok_or(PortError::BadPicture)?;
        let mut zoom = Zoom::new(shelf.size(), room_in(free, scale));
        zoom.follow(&spot.zoom);
        let place = centred(spot.middle, outer_size(&zoom, scale));
        // People may have hung it over the edge on purpose.
        let place = if free.contains(spot.middle) {
            place
        } else {
            place.kept_in(free)
        };
        Self::stand(kit, shelf, zoom, Stand::new(place.origin(), scale))
    }

    fn stand(kit: Kit, shelf: Rc<Shelf>, zoom: Zoom, stand: Stand) -> Result<Self, PortError> {
        let view = Pinned::new(shelf.clone(), zoom.size(), stand.scale);
        let stand = Stand {
            on_top: true,
            keyboard: Keyboard::WhenClicked,
            arrives: motion::PIN_ARRIVES,
            leaves: motion::PIN_LEAVES,
            ..stand
        };
        Ok(Self {
            strip: None,
            panel: Panel::open(view, kit.clone(), stand)?,
            kit,
            shelf,
            zoom,
            away: None,
            copied: None,
            ground: None,
        })
    }

    pub fn shelf(&self) -> &Rc<Shelf> {
        &self.shelf
    }

    pub fn place(&self) -> PxRect {
        self.panel.place()
    }

    pub fn spot(&self) -> Spot {
        Spot {
            middle: self.middle(),
            zoom: self.zoom,
        }
    }

    pub fn close(&mut self) {
        if let Some(strip) = &mut self.strip {
            strip.close();
        }
        self.panel.close();
    }

    pub fn is_closed(&self) -> bool {
        self.panel.is_closed()
    }

    pub fn is_still(&self) -> bool {
        self.strip.is_none() && self.panel.is_still()
    }

    /// Gives back everything but the packed picture and the little that the strip covers.
    pub fn rest(&mut self) {
        if self.panel.is_resting() {
            return;
        }
        let strip = self.strip_place();
        let lies_on_pin = self.panel.place().intersect(strip) == Some(strip);
        self.ground = if lies_on_pin {
            self.panel.seen_at(strip).ok()
        } else {
            None
        };
        self.panel.view.rest();
        self.panel.rest();
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.kit.preferences = preferences;
        self.drop_strip();
        self.panel.set_preferences(preferences)
    }

    /// Comes back into sight if its monitor is gone.
    pub fn screens_changed(&mut self) {
        self.drop_strip();
        let middle = self.panel.place().middle();
        let screens = self.kit.source.screens().unwrap_or_default();
        // People may have hung it over the edge of a screen that is still there on purpose.
        let is_lost = !screens.iter().any(|s| s.place.contains(middle));
        if is_lost {
            placing::bring_in(&mut self.panel);
        }
        self.panel.settle();
        if is_lost {
            // On a screen with another scale it has another size.
            placing::bring_in(&mut self.panel);
        }
    }

    pub fn show_copied(&mut self) {
        self.copied = Some(Instant::now());
        self.renew_strip();
    }

    /// Handles what people did. Answers what it cannot do itself.
    pub fn events(&mut self) -> Option<PinWish> {
        let mut wish = None;
        let mut turned = 0.0;
        for event in self.panel.events() {
            match event {
                PanelEvent::Wheel(notches) => turned += notches,
                PanelEvent::Moved => self.drop_strip(),
                PanelEvent::Key(key) => wish = self.press(key).or(wish),
                PanelEvent::Dismissed | PanelEvent::Closed => self.close(),
                _ => {}
            }
        }
        if turned != 0.0 {
            self.zoom_at(pointer(), turned);
        }
        let on_strip = self.strip.as_mut().map(Panel::events);
        for event in on_strip.into_iter().flatten() {
            match event {
                PanelEvent::Chosen(PinCommand::Shrink) => self.zoom_under_strip(-1.0),
                PanelEvent::Chosen(PinCommand::Grow) => self.zoom_under_strip(1.0),
                PanelEvent::Chosen(PinCommand::Copy) => wish = Some(PinWish::Copy),
                PanelEvent::Chosen(PinCommand::Edit) => wish = Some(PinWish::Edit),
                PanelEvent::Chosen(PinCommand::Unpin)
                | PanelEvent::Dismissed
                | PanelEvent::Closed => self.close(),
                PanelEvent::Wheel(notches) => self.zoom_under_strip(notches),
                _ => {}
            }
        }
        wish
    }

    fn press(&mut self, key: KeyPress) -> Option<PinWish> {
        const ENTER: u16 = 0x0D;
        const LEFT: u16 = 0x25;
        const UP: u16 = 0x26;
        const RIGHT: u16 = 0x27;
        const DOWN: u16 = 0x28;
        const C: u16 = 0x43;
        const PLUS: [u16; 2] = [0xBB, 0x6B];
        const MINUS: [u16; 2] = [0xBD, 0x6D];
        const ZERO: [u16; 2] = [0x30, 0x60];
        let step = if key.shift { FAST_NUDGE } else { NUDGE };
        match key.code {
            C if key.ctrl && !key.alt => return Some(PinWish::Copy),
            ENTER if !key.repeat => return Some(PinWish::Edit),
            LEFT => self.nudge(-step, 0),
            UP => self.nudge(0, -step),
            RIGHT => self.nudge(step, 0),
            DOWN => self.nudge(0, step),
            code if PLUS.contains(&code) => self.zoom_at(self.middle(), 1.0),
            code if MINUS.contains(&code) => self.zoom_at(self.middle(), -1.0),
            code if ZERO.contains(&code) => {
                let mut zoom = self.zoom;
                zoom.to_full_size();
                self.resize(zoom, self.middle());
            }
            _ => {}
        }
        None
    }

    fn middle(&self) -> PxPoint {
        self.panel.place().middle()
    }

    fn nudge(&mut self, dx: i32, dy: i32) {
        self.drop_strip();
        let to = self.panel.place().offset(dx, dy).origin();
        self.panel.move_to(to);
    }

    // Larger and smaller

    /// What the wheel does: the spot under the pointer stays there.
    fn zoom_at(&mut self, still: PxPoint, notches: f32) {
        let mut zoom = self.zoom;
        zoom.turn(notches);
        let place = self.panel.place();
        let still = if place.contains(still) {
            still
        } else {
            place.middle()
        };
        self.resize(zoom, still);
    }

    /// What the buttons do: they stay under the pointer, and the picture grows away from them.
    fn zoom_under_strip(&mut self, notches: f32) {
        let mut zoom = self.zoom;
        zoom.turn(notches);
        let before = self.strip_place();
        let place = self.panel.place();
        self.resize(zoom, PxPoint::new(place.middle().x, place.bottom()));
        let after = self.strip_place();
        let (dx, dy) = (before.x - after.x, before.y - after.y);
        if (dx, dy) != (0, 0) {
            let to = self.panel.place().offset(dx, dy).origin();
            self.panel.move_to(to);
            self.renew_strip();
        }
    }

    fn resize(&mut self, zoom: Zoom, still: PxPoint) {
        if zoom == self.zoom {
            return;
        }
        let frame = self.panel.scale().px(FRAME);
        let place = self.panel.place();
        let now = self.zoom.size();
        let picture = PxRect::new(place.x + frame, place.y + frame, now.w, now.h);
        let picture = picture.resized_about(still, zoom.size());
        self.zoom = zoom;
        self.ground = None;
        self.panel.view.resize(zoom.size());
        let corner = PxPoint::new(picture.x - frame, picture.y - frame);
        // If it cannot be drawn now, the panel tries again by itself.
        let _ = self.panel.reshape(corner);
        self.renew_strip();
    }

    // The strip

    fn strip_place(&self) -> PxRect {
        let pin = self.panel.place();
        let scale: Scale = self.panel.scale();
        let free = work_area(pin.middle()).map_or(pin, |(free, _)| free);
        Strip::place(pin, scale, free)
    }

    fn strip_view(&self) -> Strip {
        Strip {
            percent: self.zoom.percent(),
            can_shrink: self.zoom.can_shrink(),
            can_grow: self.zoom.can_grow(),
            copied: self.copied.is_some(),
        }
    }

    /// The pin is not what it was when the strip came up.
    fn drop_strip(&mut self) {
        self.strip = None;
        self.ground = None;
    }

    fn open_strip(&mut self) -> Result<Panel<Strip>, PortError> {
        let place = self.strip_place();
        let behind = match self.ground.clone().filter(|g| g.size() == place.size()) {
            Some(ground) => ground,
            None => self.panel.seen_at(place)?,
        };
        let stand = Stand {
            on_top: true,
            keyboard: Keyboard::Never,
            arrives: motion::STRIP_ARRIVES,
            leaves: motion::STRIP_LEAVES,
            ..Stand::new(place.origin(), self.panel.scale())
        };
        Panel::open_on(
            self.strip_view(),
            self.kit.clone(),
            stand,
            &behind,
            &self.panel,
        )
    }

    /// Brings the strip up to date with the pin below it.
    fn renew_strip(&mut self) {
        let place = self.strip_place();
        let view = self.strip_view();
        let Some(strip) = &mut self.strip else {
            return;
        };
        strip.view = view;
        let renewed = match self.panel.seen_at(place) {
            Ok(behind) => strip.stand_on(place.origin(), &behind),
            Err(e) => Err(e),
        };
        if renewed.and_then(|()| strip.refresh()).is_err() {
            self.strip = None;
        }
    }

    /// While `is_choosing` the frozen screens lie on top, and no strip may come up above them.
    pub fn tick(&mut self, now: Instant, is_choosing: bool) -> Next {
        self.forget_copied(now)
            .sooner(self.show_strip(now, is_choosing))
            .sooner(self.run_strip(now))
            .sooner(self.panel.tick(now))
    }

    fn forget_copied(&mut self, now: Instant) -> Next {
        let Some(since) = self.copied else {
            return Next::Wait;
        };
        let shown = now.saturating_duration_since(since);
        if shown < TICK_STAYS {
            return Next::WaitFor(TICK_STAYS - shown);
        }
        self.copied = None;
        self.renew_strip();
        Next::Wait
    }

    /// Decides whether the strip should be there.
    fn show_strip(&mut self, now: Instant, is_choosing: bool) -> Next {
        if self.panel.is_closing() {
            return Next::Wait;
        }
        if self.panel.is_carried() {
            self.strip = None;
            return Next::Wait;
        }
        let pointed = self.panel.is_pointed() || self.strip.as_ref().is_some_and(Panel::is_pointed);
        let wanted = !is_choosing && (pointed || self.copied.is_some());
        if wanted {
            self.away = None;
            if self.strip.is_none() {
                // Everything on it can be done with the keyboard too.
                self.strip = self.open_strip().ok();
            }
            return Next::Wait;
        }
        let Some(strip) = self.strip.as_mut().filter(|s| !s.is_closing()) else {
            return Next::Wait;
        };
        let away = now.saturating_duration_since(*self.away.get_or_insert(now));
        if away < GRACE {
            return Next::WaitFor(GRACE - away);
        }
        strip.close();
        Next::Frame
    }

    fn run_strip(&mut self, now: Instant) -> Next {
        let Some(strip) = &mut self.strip else {
            return Next::Wait;
        };
        let next = strip.tick(now);
        if !strip.is_closed() {
            return next;
        }
        self.strip = None;
        // The pointer may have come back in the meantime.
        if self.panel.is_pointed() {
            Next::Frame
        } else {
            Next::Wait
        }
    }
}

/// How large a picture may start out on this part of a screen.
fn room_in(free: PxRect, scale: Scale) -> PxSize {
    let frame = scale.px(FRAME);
    PxSize::new(free.w - 2 * frame, free.h - 2 * frame)
}

/// The picture and the frame around it.
fn outer_size(zoom: &Zoom, scale: Scale) -> PxSize {
    let (size, frame) = (zoom.size(), scale.px(FRAME));
    PxSize::new(size.w + 2 * frame, size.h + 2 * frame)
}

fn centred(middle: PxPoint, size: PxSize) -> PxRect {
    PxRect::new(middle.x - size.w / 2, middle.y - size.h / 2, size.w, size.h)
}

//! A small floating window made of glass, with buttons that work by mouse and by keyboard.
//! What is on it comes from a `View`.

use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use application::ports::{PortError, ScreenSource};
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, PxSize, Scale},
    motion::{self, mix},
};
use platform::{dib::Dib, event_loop::Next, preferences::Preferences, window::Window};
use windows::{
    Win32::{
        Foundation::{COLORREF, POINT, SIZE},
        Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION},
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::{
                IDC_ARROW, SW_SHOWNOACTIVATE, SetForegroundWindow, SetWindowDisplayAffinity,
                ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE,
                WINDOW_EX_STYLE, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};

use crate::{
    glass::{Glass, Gloss, Pane},
    inbox::{Inbox, Input, KeyPress},
    painter::{Painter, Studio},
    surface::{Surface, resize},
    theme::{Skin, Theme, corner},
};

/// What a panel shows and what can be done on it.
pub trait View {
    type Command: Copy + PartialEq;

    fn size(&self) -> DipSize;
    /// Buttons, in the order the Tab key visits them.
    fn controls(&self) -> Vec<Control<Self::Command>>;
    /// Labels and lines that are not buttons.
    fn paint(&self, p: &Painter, theme: &Theme);
    /// The inside of one button. Its background is already there.
    fn paint_control(&self, c: &Control<Self::Command>, p: &Painter, theme: &Theme);
    /// Things under the buttons that stay the same while the panel is open.
    fn dress(&self, _: &mut Stage) {}
    /// Where the panel can be held to move it.
    fn can_drag(&self, _: DipPoint) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control<C> {
    pub command: C,
    pub place: DipRect,
    pub radius: f32,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// The one thing people most likely came for.
    Main,
    /// Shown, but there is nothing to do with it right now.
    Off,
}

impl<C> Control<C> {
    pub fn plain(command: C, place: DipRect) -> Self {
        Self {
            command,
            place,
            radius: corner::BUTTON,
            kind: Kind::Plain,
        }
    }

    pub fn main(command: C, place: DipRect) -> Self {
        Self {
            kind: Kind::Main,
            ..Self::plain(command, place)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelEvent<C> {
    Chosen(C),
    /// A key the panel has no use for itself.
    Key(KeyPress),
    /// Esc or Alt+F4.
    Dismissed,
    /// Another window became active.
    Left,
}

/// A bitmap in the making, for drawing and glass in turns.
pub struct Stage<'a> {
    studio: &'a Studio,
    dib: &'a mut Dib,
    scale: Scale,
    origin: PxPoint,
}

impl Stage<'_> {
    pub fn paint(&mut self, draw: impl FnOnce(&Painter)) -> Result<(), PortError> {
        self.studio.paint(self.dib, self.scale, self.origin, draw)
    }

    /// Pours a pane over what is already there. Nothing changes outside `clip`.
    pub fn glass(&mut self, r: DipRect, glass: Glass, skin: Skin, clip: DipRect) {
        let place = self.px(r);
        let clip = self.px(clip);
        let size = self.dib.size();
        let pane = Pane::new(glass, skin, self.scale, place.size());
        let outer = pane.outer();
        let mut surface = Surface {
            pixels: self.dib.argb_mut(),
            size,
        };
        let mut top = vec![0; outer.size().area().unwrap_or(0)];
        pane.cast(&mut top);
        pane.pour(&surface.copy(place), &mut top);
        let at = PxPoint::new(place.x + outer.x, place.y + outer.y);
        surface.lay(&top, outer.size(), at, clip, 1.0);
    }

    fn gloss(&mut self, r: DipRect, radius: f32) {
        let place = self.px(r);
        let gloss = Gloss::new(radius, self.scale, place.size());
        let outer = gloss.outer();
        let size = self.dib.size();
        let mut surface = Surface {
            pixels: self.dib.argb_mut(),
            size,
        };
        let all = PxRect::new(0, 0, size.w, size.h);
        let at = PxPoint::new(place.x + outer.x, place.y + outer.y);
        surface.lay(&gloss.render(), outer.size(), at, all, 1.0);
    }

    fn px(&self, r: DipRect) -> PxRect {
        let (x, y) = (self.scale.px(r.x), self.scale.px(r.y));
        PxRect::new(
            x + self.origin.x,
            y + self.origin.y,
            self.scale.px(r.right()) - x,
            self.scale.px(r.bottom()) - y,
        )
    }
}

/// How the buttons look at this moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    /// How far the pressed button has gone down, 0 to 1.
    pub down: f32,
    pub focus: Option<usize>,
}

/// Draws one complete panel. Also used without a window, to compare with the design.
pub struct Face {
    size: PxSize,
    scale: Scale,
    theme: Theme,
    pane: Pane,
    base: Dib,
    pub frame: Dib,
}

impl Face {
    /// `behind` is what the panel covers: exactly the panel's size in pixels.
    pub fn new<V: View>(
        studio: &Studio,
        view: &V,
        theme: Theme,
        scale: Scale,
        behind: &[u32],
    ) -> Result<Self, PortError> {
        let size = scale.size_px(view.size());
        let pane = Pane::new(Glass::PANEL, theme.panel, scale, size);
        let full = pane.outer().size();
        let mut face = Self {
            size,
            scale,
            theme,
            base: Dib::new(full)?,
            frame: Dib::new(full)?,
            pane,
        };
        face.pane.cast(face.base.argb_mut());
        face.pour(studio, view, behind);
        Ok(face)
    }

    /// Shows something new through the glass.
    pub fn pour<V: View>(&mut self, studio: &Studio, view: &V, behind: &[u32]) {
        self.pane.pour(behind, self.base.argb_mut());
        let origin = self.origin();
        view.dress(&mut Stage {
            studio,
            dib: &mut self.base,
            scale: self.scale,
            origin,
        });
    }

    /// Where the panel starts inside the bitmap; the rest is shadow.
    pub fn origin(&self) -> PxPoint {
        PxPoint::new(-self.pane.outer().x, -self.pane.outer().y)
    }

    pub fn draw<V: View>(
        &mut self,
        studio: &Studio,
        view: &V,
        touch: Touch,
    ) -> Result<(), PortError> {
        self.frame.argb_mut().copy_from_slice(self.base.argb());
        let controls = view.controls();
        let size = |i: usize| {
            let down = if touch.pressed == Some(i) {
                touch.down
            } else {
                0.0
            };
            mix(1.0, motion::PRESS_SCALE, down)
        };
        let theme = self.theme;
        let origin = self.origin();
        let mut stage = Stage {
            studio,
            dib: &mut self.frame,
            scale: self.scale,
            origin,
        };
        for (i, c) in controls.iter().enumerate() {
            if c.kind == Kind::Main {
                stage.gloss(shrunk(c.place, size(i)), c.radius);
            }
        }
        stage.paint(|p| {
            view.paint(p, &theme);
            for (i, c) in controls.iter().enumerate() {
                p.turned(c.place.centre(), size(i), 0.0, || {
                    if c.kind == Kind::Plain && touch.hover == Some(i) {
                        p.fill(c.place, c.radius, theme.ink.alpha(0.09));
                    }
                    view.paint_control(c, p, &theme);
                });
                if touch.focus == Some(i) {
                    p.outline(c.place.inset(-3.0), c.radius + 3.0, 2.0, theme.ink);
                }
            }
        })
    }
}

fn shrunk(r: DipRect, factor: f32) -> DipRect {
    let (w, h) = (r.w * factor, r.h * factor);
    DipRect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h)
}

/// What every panel needs from the rest of the app.
#[derive(Clone)]
pub struct Kit {
    pub studio: Rc<Studio>,
    pub source: Arc<dyn ScreenSource>,
    pub preferences: Preferences,
}

impl Kit {
    fn theme(&self) -> Theme {
        Theme::pick(self.preferences.dark, self.preferences.high_contrast)
    }
}

/// Where a panel goes and how it behaves there.
#[derive(Clone, Copy, Debug)]
pub struct Stand {
    pub corner: PxPoint,
    pub scale: Scale,
    /// The point that stays still while the panel grows in, as shares of its size.
    pub anchor: (f32, f32),
    /// Always above other windows.
    pub on_top: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Opening(Instant),
    Open,
    Closing(Instant),
    Closed,
}

pub struct Panel<V: View> {
    pub view: V,
    kit: Kit,
    window: Window,
    inbox: Rc<Inbox>,
    face: Face,
    stand: Stand,
    phase: Phase,
    touch: Touch,
    /// When the press now showing began or ended.
    press: Option<(Instant, bool)>,
    focus: usize,
    drag: Option<PxPoint>,
    stale: bool,
}

impl<V: View> Panel<V> {
    pub fn open(view: V, kit: Kit, stand: Stand) -> Result<Self, PortError> {
        let size = stand.scale.size_px(view.size());
        let place = PxRect::new(stand.corner.x, stand.corner.y, size.w, size.h);
        let behind = kit.source.grab(place)?;
        let face = Face::new(&kit.studio, &view, kit.theme(), stand.scale, behind.argb())?;
        let inbox = Rc::new(Inbox::new(IDC_ARROW, false));
        let top = if stand.on_top {
            WS_EX_TOPMOST
        } else {
            WINDOW_EX_STYLE(0)
        };
        let window = Window::new(
            w!("SnapKub"),
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | top,
            WS_POPUP,
            place,
            inbox.clone(),
        )?;
        let mut panel = Self {
            view,
            kit,
            window,
            inbox,
            face,
            stand,
            phase: Phase::Opening(Instant::now()),
            touch: Touch::default(),
            press: None,
            focus: 0,
            drag: None,
            stale: true,
        };
        panel.tick(Instant::now())?;
        // SAFETY: the window is ours. Being left out of captures is a nicety: if Windows refuses,
        // the panel still works.
        unsafe {
            let _ = SetWindowDisplayAffinity(panel.window.handle(), WDA_EXCLUDEFROMCAPTURE);
            let _ = ShowWindow(panel.window.handle(), SW_SHOWNOACTIVATE);
            let _ = SetForegroundWindow(panel.window.handle());
        }
        Ok(panel)
    }

    pub fn close(&mut self) {
        if !self.is_closing() {
            self.phase = Phase::Closing(Instant::now());
        }
    }

    pub fn is_closing(&self) -> bool {
        matches!(self.phase, Phase::Closing(_) | Phase::Closed)
    }

    pub fn is_closed(&self) -> bool {
        self.phase == Phase::Closed
    }

    /// Draws again after the view changed, and makes room if it wants another size.
    pub fn refresh(&mut self) -> Result<(), PortError> {
        let size = self.stand.scale.size_px(self.view.size());
        if size != self.face.size {
            self.rebuild()?;
        }
        self.focus = self.focus.min(self.view.controls().len().saturating_sub(1));
        self.stale = true;
        Ok(())
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.kit.preferences = preferences;
        self.rebuild()
    }

    fn rebuild(&mut self) -> Result<(), PortError> {
        let behind = self.kit.source.grab(self.place())?;
        self.face = Face::new(
            &self.kit.studio,
            &self.view,
            self.kit.theme(),
            self.stand.scale,
            behind.argb(),
        )?;
        self.stale = true;
        Ok(())
    }

    /// The panel on the desk, without its shadow.
    pub fn place(&self) -> PxRect {
        let size = self.stand.scale.size_px(self.view.size());
        PxRect::new(self.stand.corner.x, self.stand.corner.y, size.w, size.h)
    }

    /// Handles what people did since the last call.
    pub fn events(&mut self) -> Vec<PanelEvent<V::Command>> {
        let mut events = Vec::new();
        while let Some(input) = self.inbox.next() {
            if self.is_closing() {
                continue;
            }
            events.extend(self.react(input));
        }
        events
    }

    fn react(&mut self, input: Input) -> Option<PanelEvent<V::Command>> {
        match input {
            Input::Move(at) => {
                match self.drag {
                    Some(from) => self.move_by(at.x - from.x, at.y - from.y),
                    None => self.set_hover(self.control_at(at)),
                }
                None
            }
            Input::Leave => {
                self.set_hover(None);
                None
            }
            Input::Press(at) => {
                self.touch.focus = None;
                self.hold(at);
                None
            }
            Input::Release(at) => self.let_go(at),
            Input::Interrupted => {
                self.drag = None;
                self.show_press(None);
                None
            }
            Input::Deactivated => Some(PanelEvent::Left),
            Input::Close => Some(PanelEvent::Dismissed),
            Input::Key(key) => self.key(key),
            Input::RightClick | Input::Uncovered => None,
        }
    }

    fn set_hover(&mut self, hover: Option<usize>) {
        self.stale |= self.touch.hover != hover;
        self.touch.hover = hover;
    }

    fn hold(&mut self, at: PxPoint) {
        let on = self.control_at(at);
        let dip = self.dip(at);
        if on.is_none() && !self.view.can_drag(dip) {
            return;
        }
        // SAFETY: the window is ours. The mouse stays with it until the button is let go.
        unsafe { SetCapture(self.window.handle()) };
        match on {
            Some(i) => self.show_press(Some(i)),
            None => self.drag = Some(at),
        }
    }

    fn let_go(&mut self, at: PxPoint) -> Option<PanelEvent<V::Command>> {
        let held = self.touch.pressed.filter(|_| self.is_held());
        if self.drag.take().is_some() {
            self.settle();
        }
        // SAFETY: gives back the mouse taken in `hold`; not having it is fine.
        unsafe {
            let _ = ReleaseCapture();
        }
        self.show_press(None);
        let i = held.filter(|i| self.control_at(at) == Some(*i))?;
        self.focus = i;
        self.chosen(i)
    }

    fn chosen(&self, i: usize) -> Option<PanelEvent<V::Command>> {
        self.view
            .controls()
            .get(i)
            .filter(|c| c.kind != Kind::Off)
            .map(|c| PanelEvent::Chosen(c.command))
    }

    fn key(&mut self, key: KeyPress) -> Option<PanelEvent<V::Command>> {
        const TAB: u16 = 0x09;
        const ENTER: u16 = 0x0D;
        const ESC: u16 = 0x1B;
        const SPACE: u16 = 0x20;
        const UP: u16 = 0x26;
        const DOWN: u16 = 0x28;
        match key.code {
            TAB if !key.alt && !key.ctrl => self.step_focus(!key.shift),
            UP => self.step_focus(false),
            DOWN => self.step_focus(true),
            ENTER | SPACE => return self.chosen(self.touch.focus?),
            ESC => return Some(PanelEvent::Dismissed),
            _ => return Some(PanelEvent::Key(key)),
        }
        None
    }

    /// The first step only shows where the focus is.
    fn step_focus(&mut self, forward: bool) {
        let n = self.view.controls().len();
        if n == 0 {
            return;
        }
        if self.touch.focus.is_some() {
            self.focus = (self.focus + if forward { 1 } else { n - 1 }) % n;
        }
        self.touch.focus = Some(self.focus);
        self.stale = true;
    }

    fn is_held(&self) -> bool {
        self.press.is_some_and(|(_, down)| down)
    }

    fn show_press(&mut self, on: Option<usize>) {
        match on {
            Some(i) => {
                self.touch.pressed = Some(i);
                self.press = Some((Instant::now(), true));
            }
            None if self.is_held() => self.press = Some((Instant::now(), false)),
            None => {}
        }
        self.stale = true;
    }

    fn dip(&self, at: PxPoint) -> DipPoint {
        let o = self.face.origin();
        self.stand
            .scale
            .point_dip(PxPoint::new(at.x - o.x, at.y - o.y))
    }

    fn control_at(&self, at: PxPoint) -> Option<usize> {
        let at = self.dip(at);
        self.view
            .controls()
            .iter()
            .position(|c| c.place.contains(at))
    }

    fn move_by(&mut self, dx: i32, dy: i32) {
        if (dx, dy) == (0, 0) {
            return;
        }
        self.stand.corner.x += dx;
        self.stand.corner.y += dy;
        self.pour_again();
    }

    /// After a move: takes on the scale of the monitor it now stands on.
    fn settle(&mut self) {
        let place = self.place();
        let middle = PxPoint::new(place.x + place.w / 2, place.y + place.h / 2);
        let scale = self.kit.source.screens().ok().and_then(|all| {
            all.iter()
                .find(|s| s.place.contains(middle))
                .map(|s| s.scale)
        });
        if let Some(scale) = scale.filter(|s| *s != self.stand.scale) {
            let before = self.stand.scale;
            self.stand.scale = scale;
            if self.rebuild().is_err() {
                self.stand.scale = before;
            }
        }
        self.pour_again();
    }

    /// Looks again at what is behind. A failed look keeps the old picture.
    fn pour_again(&mut self) {
        if let Ok(behind) = self.kit.source.grab(self.place()) {
            self.face.pour(&self.kit.studio, &self.view, behind.argb());
        }
        self.stale = true;
    }

    /// Moves the animations on and shows the result.
    pub fn tick(&mut self, now: Instant) -> Result<Next, PortError> {
        let calm = self.kit.preferences.calm;
        let pressing = self.step_press(now, calm);
        let (size, opacity, moving) = self.step_phase(now, calm);
        if self.phase == Phase::Closed {
            return Ok(Next::Wait);
        }
        if self.stale || pressing {
            self.face.draw(&self.kit.studio, &self.view, self.touch)?;
        }
        if self.stale || pressing || moving {
            self.present(size, opacity)?;
            self.stale = false;
        }
        Ok(if pressing || moving {
            Next::Frame
        } else {
            Next::Wait
        })
    }

    fn step_press(&mut self, now: Instant, calm: bool) -> bool {
        let Some((since, down)) = self.press else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        let t = motion::PRESS.progress(elapsed, calm);
        self.touch.down = if down { t } else { 1.0 - t };
        let over = motion::PRESS.is_over(elapsed, calm);
        if over && !down {
            self.press = None;
            self.touch.pressed = None;
            self.stale = true;
        }
        !over
    }

    /// Size, opacity and whether there is more to come.
    fn step_phase(&mut self, now: Instant, calm: bool) -> (f32, f32, bool) {
        let since = |start: Instant| -> Duration { now.saturating_duration_since(start) };
        match self.phase {
            Phase::Opening(start) => {
                let t = since(start);
                let over = motion::GLASS_IN.is_over(t, calm);
                if over {
                    self.phase = Phase::Open;
                    self.stale = true;
                    return (1.0, 1.0, false);
                }
                let size = motion::GLASS_IN.progress(t, calm);
                let fade = motion::GLASS_IN_FADE.progress(t, calm);
                (mix(motion::GLASS_IN_FROM_SCALE, 1.0, size), fade, true)
            }
            Phase::Open => (1.0, 1.0, false),
            Phase::Closing(start) => {
                let t = since(start);
                if motion::GLASS_OUT.is_over(t, calm) {
                    self.phase = Phase::Closed;
                    return (1.0, 0.0, false);
                }
                let p = motion::GLASS_OUT.progress(t, calm);
                (mix(1.0, motion::GLASS_OUT_TO_SCALE, p), 1.0 - p, true)
            }
            Phase::Closed => (1.0, 0.0, false),
        }
    }

    fn present(&mut self, factor: f32, opacity: f32) -> Result<(), PortError> {
        let size = self.face.frame.size();
        let mut moved = None;
        if factor != 1.0 {
            let inner = self.place().size();
            let o = self.face.origin();
            let anchor = PxPoint::new(
                o.x + (inner.w as f32 * self.stand.anchor.0) as i32,
                o.y + (inner.h as f32 * self.stand.anchor.1) as i32,
            );
            let mut dib = Dib::new(size)?;
            resize(self.face.frame.argb(), size, anchor, factor, dib.argb_mut());
            moved = Some(dib);
        }
        let o = self.face.origin();
        let corner = POINT {
            x: self.stand.corner.x - o.x,
            y: self.stand.corner.y - o.y,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let picture = moved.as_ref().unwrap_or(&self.face.frame);
        // SAFETY: every pointer is to a local, and the bitmap lives until the call returns.
        unsafe {
            UpdateLayeredWindow(
                self.window.handle(),
                None,
                Some(&corner),
                Some(&SIZE {
                    cx: size.w,
                    cy: size.h,
                }),
                Some(picture.dc()),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
        .map_err(|e| PortError::System {
            what: "show panel",
            code: e.code().0,
        })
    }
}

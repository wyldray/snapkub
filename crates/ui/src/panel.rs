//! A small floating window made of glass, with buttons that work by mouse and by keyboard.
//! What is on it comes from a `View`. Its shadow is a window of its own that clicks fall through,
//! so nothing next to a panel ever becomes hard to reach.

use std::{
    borrow::Cow,
    cell::Cell,
    ops::RangeInclusive,
    rc::Rc,
    time::{Duration, Instant},
};

use application::ports::{CopyCount, PortError};
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, Scale},
    motion::{self, Arrival, Farewell},
    picture::Picture,
};
use platform::{
    clipboard::words,
    dib::Dib,
    event_loop::Next,
    focus,
    hotkey::BorrowedKeys,
    preferences::{self, Preferences},
    session_end::Objection,
};

use windows::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN},
};

pub use crate::{
    face::{Face, Stage, Touch},
    kit::Kit,
};
use crate::{
    glass::Glass,
    inbox::{Cursor, Inbox, Input, KeyPress, is_shift_down},
    layer::{Deaf, Layer, Nature},
    painter::Painter,
    strings,
    surface::Surface,
    theme::{Skin, Theme, corner},
    tip::{self, Tip},
    voice::{self, Ground, Note, Numbers, Request, Scene, Spoken},
};

/// A press on something that can be carried becomes a carry after this many design units.
const CARRY_FROM: f32 = 6.0;

/// While a panel is carried, its glass keeps up as long as a look at what is behind is this quick.
/// The glass of larger ones catches up when they are put down, so that they never lag.
const QUICK_LOOK: Duration = Duration::from_millis(10);

/// When to try again after the panel could not be drawn, for example because the PC is locked and
/// nobody may look at what is behind.
const TRY_AGAIN: Duration = Duration::from_millis(500);

/// What a panel shows and what can be done on it.
pub trait View {
    type Command: Copy + PartialEq;

    fn size(&self) -> DipSize;
    /// Buttons, in the order the Tab key visits them.
    fn controls(&self) -> Vec<Control<Self::Command>>;
    /// Labels and lines that are not buttons.
    fn paint(&self, p: &Painter, theme: &Theme);
    /// The inside of one button. Its background is already there.
    fn paint_control(&self, c: &Control<Self::Command>, hover: bool, p: &Painter, theme: &Theme);
    /// Things under the buttons that stay the same while the panel is open.
    fn dress(&self, _: &mut Stage) {}
    /// Things under the buttons that move or change while the panel is open. Drawn every time.
    fn set_out(&self, _: &mut Stage) {}
    /// Where the panel can be held to move it.
    fn can_drag(&self, _: DipPoint) -> bool {
        false
    }
    /// Where people draw by hand, in pixels. What the pointer does there is told as it happens.
    fn canvas(&self) -> Option<PxRect> {
        None
    }
    /// Somebody is typing on the panel, so every key and letter goes to it.
    fn is_typing(&self) -> bool {
        false
    }
    /// Enter and the arrow keys are for the panel as a whole, as long as no button has the keyboard.
    fn takes_free_keys(&self) -> bool {
        false
    }
    /// The part of the glass that `dress` covers completely, so nobody has to pour it.
    fn covered(&self, _: Scale) -> PxRect {
        PxRect::default()
    }
    /// `dress` draws all of the panel, so nobody has to look at what is behind.
    fn is_solid(&self) -> bool {
        false
    }
    /// There is nothing to draw on top of what `dress` did.
    fn is_finished(&self) -> bool {
        false
    }
    /// The panel now stands on a screen with this scale.
    fn rescale(&mut self, _: Scale) {}
    fn glass(&self) -> Glass {
        Glass::PANEL
    }
    fn skin(&self, theme: &Theme) -> Skin {
        theme.panel
    }

    // For people who hear the panel instead of seeing it

    /// What the panel is called.
    fn title(&self) -> Cow<'_, str> {
        strings::APP.into()
    }
    /// A button in words: what it says, or what its tip says when it shows only an icon.
    fn spoken(&self, c: &Control<Self::Command>) -> Spoken {
        Spoken::new(c.tip.unwrap_or_default())
    }
    /// The words that are on no button.
    fn notes(&self) -> Vec<Note> {
        Vec::new()
    }
    /// What others notice without looking for it. Each is told once, as long as it stays true.
    fn news(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control<C> {
    pub command: C,
    pub place: DipRect,
    pub radius: f32,
    pub kind: Kind,
    /// What it does, in words, for buttons that show only an icon or need a little more.
    pub tip: Option<&'static str>,
    /// The part of the panel it can be seen in, when that is not all of it.
    pub within: Option<DipRect>,
    /// Can be picked up and moved.
    pub carry: bool,
    /// The keyboard passes it by, because a key on another button does the same.
    pub mouse_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// The one thing people most likely came for.
    Main,
    /// Draws its own background.
    Bare,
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
            tip: None,
            within: None,
            carry: false,
            mouse_only: false,
        }
    }

    pub fn main(command: C, place: DipRect) -> Self {
        Self {
            kind: Kind::Main,
            ..Self::plain(command, place)
        }
    }

    pub fn tip(self, words: &'static str) -> Self {
        Self {
            tip: Some(words),
            ..self
        }
    }

    fn is_at(&self, p: DipPoint) -> bool {
        self.place.contains(p) && self.within.is_none_or(|w| w.contains(p))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelEvent<C> {
    Chosen(C),
    /// The keyboard went to this button.
    Focused(C),
    /// The keyboard went to this line of the text on the panel, counted from 0.
    FocusedLine(usize),
    /// This button is being carried; `by` is how far from where it was picked up.
    Carried {
        what: C,
        by: DipPoint,
        at: DipPoint,
    },
    Dropped(C),
    /// What the pointer does on the canvas, in pixels of the panel.
    Hand {
        what: Hand,
        at: PxPoint,
        shift: bool,
    },
    /// A letter, while people type on the panel.
    Typed(char),
    /// The wheel turned by so many notches, away from people being more.
    Wheel(f32),
    /// The panel was moved by hand.
    Moved,
    /// Two quick clicks where the panel can be held to move it.
    ClickedTwice,
    /// A key the panel has no use for itself.
    Key(KeyPress),
    /// Esc.
    Dismissed,
    /// Alt+F4, or a screen reader wants the window to go.
    Closed,
    /// Another window became active.
    Left,
    /// People want to sign out, and Windows waits because of `object_to_session_end`.
    SessionEnds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// Over the canvas with the button up.
    Over,
    /// Somewhere else.
    Away,
    Down,
    Drag,
    Up,
    /// Another window took the mouse in the middle of a drag.
    Lost,
}

/// When a panel gets the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    AtOnce,
    /// It comes up quietly, so people can go on with what they were doing.
    WhenClicked,
    Never,
    /// Never either, but Enter and Esc come here from every program: Enter presses the main button.
    EnterAndEsc,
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
    /// Can be found in the taskbar and with Alt+Tab, as a window that people work in for a while.
    pub listed: bool,
    pub keyboard: Keyboard,
    pub arrives: Arrival,
    pub leaves: Farewell,
}

impl Stand {
    /// An ordinary window that grows out of its middle.
    pub fn new(corner: PxPoint, scale: Scale) -> Self {
        Self {
            corner,
            scale,
            anchor: (0.5, 0.5),
            on_top: false,
            listed: false,
            keyboard: Keyboard::AtOnce,
            arrives: motion::GLASS_ARRIVES,
            leaves: motion::GLASS_LEAVES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Opening(Instant),
    Open,
    Closing(Instant),
    Closed,
}

/// What the panel looks like during its way in or out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    size: f32,
    opacity: f32,
    /// In design units.
    sunk: f32,
}

impl Pose {
    const REST: Self = Self {
        size: 1.0,
        opacity: 1.0,
        sunk: 0.0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip<C> {
    /// The whole panel, held at this spot, whether it has moved, and when the press was, in
    /// Windows' milliseconds.
    Panel {
        at: PxPoint,
        moved: bool,
        pressed: u32,
    },
    /// A button that can be carried, and whether it has left its place.
    Button { what: C, from: PxPoint, left: bool },
    /// A drag that began on the canvas. It goes on outside.
    Canvas,
}

pub struct Panel<V: View> {
    pub view: V,
    kit: Kit,
    tip: Option<Tip>,
    /// Goes before the window it belongs to.
    keys: Option<BorrowedKeys>,
    // Lies on the shadow, so it has to go first.
    layer: Layer,
    shade: Layer,
    inbox: Rc<Inbox>,
    face: Face,
    /// Only until it is shown, and while the panel comes or goes. Windows keeps what stands still.
    shadow: Option<Dib>,
    stand: Stand,
    phase: Phase,
    /// What the window covers at this moment.
    shown: PxRect,
    touch: Touch,
    copied: Cell<Option<CopyCount>>,
    /// When the press now showing began or ended.
    press: Option<(Instant, bool)>,
    focus: usize,
    /// The button that has the keyboard. Its place in the row can change.
    focused: Option<V::Command>,
    pointer: Option<PxPoint>,
    /// Since when the pointer rests on the same button.
    resting: Instant,
    /// How long the last look at what is behind took.
    pouring: Duration,
    grip: Option<Grip<V::Command>>,
    /// When the press was, in Windows' milliseconds, and where on the screen, when people last
    /// clicked where the panel can be held.
    clicked: Option<(u32, PxPoint)>,
    /// Down in the taskbar.
    down: bool,
    stale: bool,
    /// What looks different while not everything is stale. These never overlap.
    stale_parts: Vec<PxRect>,
    /// Names the buttons for screen readers.
    numbers: Numbers<V::Command>,
    /// Why people should not sign out now.
    objection: Option<Objection>,
    /// Another window of ours is about to come up in the place of this one.
    hands_on: bool,
    /// People still see an old look, because the new one could not be drawn. When to try again.
    again_at: Option<Instant>,
}

/// Adds a place. Places that overlap become one, so that nothing is drawn twice.
fn join(places: &mut Vec<PxRect>, mut place: PxRect) {
    while let Some(i) = places.iter().position(|p| p.intersect(place).is_some()) {
        place = place.union(places.swap_remove(i));
    }
    places.push(place);
}

impl<V: View> Drop for Panel<V> {
    fn drop(&mut self) {
        self.give_keyboard_back();
    }
}

impl<V: View> Panel<V> {
    pub fn open(view: V, kit: Kit, stand: Stand) -> Result<Self, PortError> {
        let behind = look_behind(&view, &kit, place_of(&view, &stand))?;
        Self::build(view, kit, stand, pixels(&behind), None)
    }

    /// For when the desk cannot show yet what will be behind: `behind` is what the panel covers.
    pub fn open_over(view: V, kit: Kit, stand: Stand, behind: &Picture) -> Result<Self, PortError> {
        Self::build(view, kit, stand, behind.argb(), None)
    }

    /// A panel that always lies right above `under`, and has to be dropped before it.
    pub fn open_on<W: View>(
        view: V,
        kit: Kit,
        stand: Stand,
        behind: &Picture,
        under: &Panel<W>,
    ) -> Result<Self, PortError> {
        Self::build(view, kit, stand, behind.argb(), Some(&under.layer))
    }

    fn build(
        view: V,
        kit: Kit,
        stand: Stand,
        behind: &[u32],
        owner: Option<&Layer>,
    ) -> Result<Self, PortError> {
        let quiet = matches!(stand.keyboard, Keyboard::Never | Keyboard::EnterAndEsc);
        let place = place_of(&view, &stand);
        let studio = kit.studio()?;
        let face = Face::new(&studio, &view, kit.theme(), stand.scale, behind)?;
        // Ready from the start: a panel that arrives without motion is shown once and still needs it.
        let shadow = face.shadow()?;
        let inbox = Rc::new(Inbox::new(Cursor::Arrow, quiet));
        let nature = Nature {
            on_top: stand.on_top,
            quiet,
            ghost: false,
            listed: stand.listed,
        };
        let ghost = Nature {
            ghost: true,
            listed: false,
            ..nature
        };
        let under = face.outer().offset(place.x, place.y);
        let shade = Layer::new(under, ghost, owner, Rc::new(Deaf))?;
        let layer = Layer::new(place, nature, Some(&shade), inbox.clone())?;
        let mut panel = Self {
            view,
            kit,
            tip: None,
            keys: None,
            layer,
            shade,
            inbox,
            face,
            shadow: Some(shadow),
            stand,
            phase: Phase::Opening(Instant::now()),
            shown: place,
            touch: Touch::default(),
            copied: Cell::new(None),
            press: None,
            focus: 0,
            focused: None,
            pointer: None,
            resting: Instant::now(),
            pouring: Duration::ZERO,
            grip: None,
            clicked: None,
            down: false,
            stale: true,
            stale_parts: Vec::new(),
            numbers: Numbers::default(),
            objection: None,
            hands_on: false,
            again_at: None,
        };
        voice::expect_screen_reader();
        let now = Instant::now();
        let (pose, moving) = panel.step_phase(now, panel.kit.preferences.calm);
        panel.draw(pose, moving)?;
        panel.speak();
        panel.shade.reveal();
        panel.layer.reveal();
        match stand.keyboard {
            Keyboard::AtOnce => panel.raise(),
            Keyboard::EnterAndEsc => panel.borrow_keys(true),
            Keyboard::WhenClicked | Keyboard::Never => {}
        }
        Ok(panel)
    }

    /// Takes Enter and Esc from every program, or gives them back for a while.
    pub fn borrow_keys(&mut self, on: bool) {
        if on != self.keys.is_some() {
            let keys = [VK_RETURN, VK_ESCAPE];
            self.keys = on.then(|| BorrowedKeys::new(self.layer.handle(), &keys));
        }
    }

    /// People are working in this panel right now.
    pub fn is_active(&self) -> bool {
        focus::is_on(self.layer.handle())
    }

    /// Puts the panel in front of everything and gives it the keyboard. That goes back to where it
    /// was when the panel closes.
    pub fn raise(&self) {
        if !self.is_active() {
            focus::remember();
        }
        self.layer.raise();
    }

    fn give_keyboard_back(&self) {
        if !self.hands_on && self.is_active() {
            focus::go_back();
        }
    }

    /// Whether the keyboard stays here when the panel closes. The window that comes up in its place
    /// takes it over then, before this one is dropped.
    pub fn hand_on(&mut self, to_next: bool) {
        self.hands_on = to_next;
    }

    /// Lies behind `front`, which people are working in, even if it was above everything before.
    pub fn give_way<W: View>(&self, front: &Panel<W>) {
        self.layer.lie_behind(&front.shade);
        self.shade.lie_behind(&self.layer);
    }

    /// Lies right above `window`, which may be one of another program, and goes along when that one comes
    /// forward or falls behind.
    pub fn lie_on(&self, window: HWND) {
        if !self.shade.is_right_above(window) {
            self.layer.lie_above(window);
            self.shade.lie_behind(&self.layer);
        }
    }

    /// Lies among the ordinary windows from now on, in front of them.
    pub fn leave_the_top(&self) {
        self.layer.leave_the_top();
        self.shade.lie_behind(&self.layer);
    }

    /// The lowest window of the panel, for one of another program that has to lie right behind it.
    pub fn lowest(&self) -> HWND {
        self.shade.handle()
    }

    /// Out of sight for a while, or back again without the keyboard.
    pub fn set_hidden(&mut self, on: bool) {
        if on == self.down || self.is_closing() {
            return;
        }
        self.go_down(on);
        if on {
            self.layer.hide();
        } else {
            self.layer.reveal();
        }
    }

    /// Goes down to the taskbar, as a click on its button there does.
    pub fn minimise(&mut self) {
        self.layer.minimise();
        self.go_down(true);
    }

    /// The panel went down to the taskbar, or came back from there. Its shadow does not go along on
    /// its own.
    fn go_down(&mut self, down: bool) {
        self.down = down;
        if down {
            self.shade.hide();
            // Nothing is under the pointer any more, so no tip may come up where the panel was.
            self.tip = None;
            self.pointer = None;
            self.touch.hover = None;
        } else {
            self.shade.reveal();
            // Windows puts it back where it was, which may not be where it stands now.
            self.stale = true;
        }
    }

    /// What the window covers at this moment, while it comes and goes too.
    pub fn covers(&self) -> PxRect {
        self.shown
    }

    /// Lies above all ordinary windows again.
    pub fn come_forward(&self) {
        self.shade.go_on_top();
        self.layer.go_on_top();
    }

    /// Puts words that people copied on the panel on the clipboard.
    pub fn copy_words(&self, text: &str) -> Result<(), PortError> {
        let put = words::put(self.layer.handle(), text)?;
        self.copied.set(Some(put));
        Ok(())
    }

    /// Since when words of the panel are on the clipboard, if people have copied some since the last call.
    pub fn newly_copied(&self) -> Option<CopyCount> {
        self.copied.take()
    }

    /// The words on the clipboard, up to `most` characters.
    pub fn copied_words(&self, most: usize) -> Option<String> {
        words::get(self.layer.handle(), most)
    }

    /// While there is a reason `why`, Windows does not end without asking people first, and the
    /// panel hears about it.
    pub fn object_to_session_end(&mut self, why: Option<&str>) {
        if why.is_some() != self.objection.is_some() {
            self.inbox.object(why.is_some());
            self.objection = why.map(|why| Objection::new(self.layer.handle(), why));
        }
    }

    pub fn close(&mut self) {
        if !self.is_closing() {
            self.tip = None;
            self.keys = None;
            self.phase = Phase::Closing(Instant::now());
            // Without animations there is no other frame to say it in.
            self.speak();
        }
    }

    pub fn is_closing(&self) -> bool {
        matches!(self.phase, Phase::Closing(_) | Phase::Closed)
    }

    pub fn is_closed(&self) -> bool {
        self.phase == Phase::Closed
    }

    /// The pointer is on the panel, or holds a part of it.
    pub fn is_pointed(&self) -> bool {
        self.pointer.is_some() || self.grip.is_some()
    }

    /// The whole panel is being carried.
    pub fn is_carried(&self) -> bool {
        matches!(self.grip, Some(Grip::Panel { .. }))
    }

    /// Nothing moves and nobody touches it.
    pub fn is_still(&self) -> bool {
        // What changed is only drawn once people can see it again.
        if self.down && !self.is_closing() {
            return true;
        }
        self.phase == Phase::Open
            && !self.stale
            && self.stale_parts.is_empty()
            && !self.is_pointed()
            && self.press.is_none()
            && self.tip.is_none()
            && self.again_at.is_none()
    }

    /// Frees what is only needed to draw. Windows keeps showing the panel as it is.
    pub fn rest(&mut self) {
        self.face.rest();
    }

    pub fn is_resting(&self) -> bool {
        self.face.is_resting()
    }

    pub fn scale(&self) -> Scale {
        self.stand.scale
    }

    /// Draws again after the view changed, and makes room if it wants another size.
    pub fn refresh(&mut self) -> Result<(), PortError> {
        let size = self.stand.scale.size_px(self.view.size());
        if size != self.face.size() {
            self.rebuild()?;
        }
        self.find_focus();
        self.follow_pointer();
        self.stale = true;
        Ok(())
    }

    /// The focus stays with its button when others come and go. When the button itself is gone,
    /// nothing has the focus, so that Enter cannot do something people did not mean.
    fn find_focus(&mut self) {
        let controls = self.view.controls();
        let at = |command| controls.iter().position(|c| c.command == command);
        self.touch.focus = match self.focused {
            Some(command) if self.touch.focus.is_some() => at(command),
            _ => None,
        };
        self.focus = self
            .touch
            .focus
            .unwrap_or(self.focus)
            .min(controls.len().saturating_sub(1));
    }

    /// As `refresh`, when only `parts` look different and no button does.
    pub fn refresh_parts(&mut self, parts: &[PxRect]) {
        for part in parts {
            join(&mut self.stale_parts, *part);
        }
    }

    /// As `refresh`, after a change to what `dress` draws.
    pub fn redress(&mut self) -> Result<(), PortError> {
        let studio = self.kit.studio()?;
        self.face.dress(&studio, &self.view);
        self.refresh()
    }

    /// What the pointer looks like while it is on the panel.
    pub fn set_cursor(&self, cursor: Cursor) {
        self.inbox.set_cursor(cursor);
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.kit.preferences = preferences;
        self.rebuild()
    }

    /// Makes the panel anew. If that fails, people see the old look until it works.
    fn rebuild(&mut self) -> Result<(), PortError> {
        let done = self.make_face();
        self.again_at = done.is_err().then(|| Instant::now() + TRY_AGAIN);
        done
    }

    fn make_face(&mut self) -> Result<(), PortError> {
        let behind = look_behind(&self.view, &self.kit, self.place())?;
        let studio = self.kit.studio()?;
        self.face = Face::new(
            &studio,
            &self.view,
            self.kit.theme(),
            self.stand.scale,
            pixels(&behind),
        )?;
        self.shadow = Some(self.face.shadow()?);
        self.stale = true;
        Ok(())
    }

    /// The panel on the desk, without its shadow.
    pub fn place(&self) -> PxRect {
        place_of(&self.view, &self.stand)
    }

    /// Moves the panel so that its top left corner is at `corner`.
    pub fn move_to(&mut self, corner: PxPoint) {
        if corner != self.stand.corner {
            self.stand.corner = corner;
            self.pour_again();
        }
    }

    /// As `move_to`, for a view that wants another size at the same time.
    pub fn reshape(&mut self, corner: PxPoint) -> Result<(), PortError> {
        self.stand.corner = corner;
        self.find_focus();
        let done = self.rebuild();
        self.follow_pointer();
        done
    }

    /// Follows the hand.
    fn carry_to(&mut self, corner: PxPoint) {
        let is_quick = self.pouring <= QUICK_LOOK && !self.view.is_solid();
        if is_quick || self.phase != Phase::Open {
            return self.move_to(corner);
        }
        self.stand.corner = corner;
        self.shown = self.place();
        let under = self.face.outer().offset(corner.x, corner.y);
        self.shade.move_to(under.origin());
        self.layer.move_to(corner);
    }

    /// What people see at `place`: the desk with this panel on it.
    pub fn seen_at(&mut self, place: PxRect) -> Result<Picture, PortError> {
        if self.face.is_resting() {
            self.pour_again();
            let studio = self.kit.studio()?;
            self.face.draw(&studio, &self.view, self.touch)?;
        }
        let mut seen = self.kit.source.grab(place)?.argb().to_vec();
        if let Some(front) = self.face.front() {
            let here = self.place();
            let at = PxPoint::new(here.x - place.x, here.y - place.y);
            let all = PxRect::new(0, 0, place.w, place.h);
            Surface {
                pixels: &mut seen,
                size: place.size(),
            }
            .lay(front.argb(), front.size(), at, all, 1.0);
        }
        Ok(Picture::new(place.size(), seen)?)
    }

    /// For a panel that lies on another one: moves it and shows `behind` through its glass.
    pub fn stand_on(&mut self, corner: PxPoint, behind: &Picture) -> Result<(), PortError> {
        self.stand.corner = corner;
        self.look_at(behind.argb())
    }

    fn look_at(&mut self, behind: &[u32]) -> Result<(), PortError> {
        let studio = self.kit.studio()?;
        self.face.pour(&studio, &self.view, behind)?;
        self.stale = true;
        Ok(())
    }

    /// Handles what people did since the last call.
    pub fn events(&mut self) -> Vec<PanelEvent<V::Command>> {
        std::iter::from_fn(|| self.next_event()).collect()
    }

    /// The next thing that people did. For a view that looks at later ones differently once it has
    /// dealt with this one: the letters after a click belong into the text box that it opened.
    pub fn next_event(&mut self) -> Option<PanelEvent<V::Command>> {
        while let Some(input) = self.inbox.next() {
            if self.is_closing() {
                continue;
            }
            if let Some(event) = self.react(input) {
                return Some(event);
            }
        }
        None
    }

    fn react(&mut self, input: Input) -> Option<PanelEvent<V::Command>> {
        match input {
            Input::Move(at) => self.moved(self.unscaled(at)),
            Input::Leave => {
                self.pointer = None;
                self.follow_pointer();
                self.view
                    .canvas()
                    .map(|_| hand(Hand::Away, PxPoint::default()))
            }
            Input::Press(at) => {
                self.touch.focus = None;
                self.tip = None;
                self.hold(self.unscaled(at))
            }
            Input::Release(at) => self.let_go(self.unscaled(at)),
            Input::Interrupted => {
                self.show_press(None);
                if self.grip == Some(Grip::Canvas) {
                    self.grip = None;
                    return Some(hand(Hand::Lost, PxPoint::default()));
                }
                self.drop_grip(false)
            }
            Input::Deactivated => {
                focus::remember();
                Some(PanelEvent::Left)
            }
            Input::Minimised(down) => {
                self.go_down(down);
                None
            }
            Input::Close => Some(PanelEvent::Closed),
            Input::SessionEnds => Some(PanelEvent::SessionEnds),
            Input::Key(key) if self.view.is_typing() => Some(PanelEvent::Key(key)),
            Input::Key(key) => self.key(key),
            Input::Char(letter) => self.view.is_typing().then_some(PanelEvent::Typed(letter)),
            Input::Wheel(notches) => Some(PanelEvent::Wheel(notches)),
            // Only the next `tick` has to come, for what looks different in an active window.
            Input::Activated | Input::RightClick => None,
            Input::Asked(request) => self.grant(request),
        }
    }

    /// Does what a screen reader asked for, as a press of the mouse or the Tab key would. It may have
    /// asked a while ago: if the button is gone or off by now, nothing happens.
    fn grant(&mut self, request: Request) -> Option<PanelEvent<V::Command>> {
        let controls = self.view.controls();
        let find = |is_it: &dyn Fn(&Control<V::Command>) -> bool| {
            controls
                .iter()
                .position(|c| c.kind != Kind::Off && is_it(c))
        };
        let numbered = |number| {
            let command = self.numbers.command(number)?;
            find(&|c| c.command == command)
        };
        match request {
            Request::Press(number) => self.chosen(numbered(number)?),
            Request::Focus(number) => {
                let at = numbered(number)?;
                self.takes_keyboard_at(at).then(|| self.focus_at(at))?
            }
            Request::Line(number) => {
                let at = find(&|c| self.view.spoken(c).holds_lines())?;
                let line = usize::try_from(number).ok()?;
                let goes = self.takes_keyboard_at(at) && self.focus_at(at).is_some();
                goes.then_some(PanelEvent::FocusedLine(line))
            }
            Request::Again => {
                self.inbox.voice()?.repeat_news();
                None
            }
            Request::Close => Some(PanelEvent::Closed),
        }
    }

    /// Whether the Tab key would stop at this button.
    fn takes_keyboard_at(&self, at: usize) -> bool {
        let has_mouse_only = |c: &Control<V::Command>| c.mouse_only;
        let controls = self.view.controls();
        self.stand.keyboard != Keyboard::Never && !controls.get(at).is_none_or(has_mouse_only)
    }

    /// Writes down what is on the panel, for people who hear it. Does nothing while nobody listens.
    fn speak(&mut self) {
        let Some(voice) = self.inbox.voice().filter(|voice| voice.is_wanted()) else {
            return;
        };
        let place = place_of(&self.view, &self.stand);
        let (scene, news) = if self.is_closing() {
            // Nobody can press a button any more.
            (Scene::bare(&self.view.title(), place), Vec::new())
        } else {
            let ground = Ground {
                place,
                scale: self.stand.scale,
                takes_keyboard: self.stand.keyboard != Keyboard::Never,
                is_active: self.is_active(),
                focused: self.focused(),
            };
            let scene = Scene::new(&self.view, &mut self.numbers, &ground);
            (scene, self.view.news())
        };
        voice.show(self.layer.handle(), scene, news);
    }

    /// While the panel grows in, its window is smaller than the panel.
    fn unscaled(&self, at: PxPoint) -> PxPoint {
        let full = self.face.size();
        let part = |v: i32, full: i32, shown: i32| {
            if full == shown {
                v
            } else {
                (v as f32 * full as f32 / shown.max(1) as f32) as i32
            }
        };
        PxPoint::new(
            part(at.x, full.w, self.shown.w),
            part(at.y, full.h, self.shown.h),
        )
    }

    fn moved(&mut self, at: PxPoint) -> Option<PanelEvent<V::Command>> {
        self.pointer = Some(at);
        match self.grip {
            None => {
                self.follow_pointer();
                let canvas = self.view.canvas()?;
                let is_on = self.touch.hover.is_none() && canvas.contains(at);
                Some(hand(if is_on { Hand::Over } else { Hand::Away }, at))
            }
            Some(Grip::Canvas) => Some(hand(Hand::Drag, at)),
            Some(Grip::Panel {
                at: from, pressed, ..
            }) => {
                if at == from {
                    return None;
                }
                let moved = true;
                self.grip = Some(Grip::Panel {
                    at: from,
                    moved,
                    pressed,
                });
                let to = self.stand.corner;
                self.carry_to(PxPoint::new(to.x + at.x - from.x, to.y + at.y - from.y));
                // The window follows the pointer, so the pointer stays where it was on it.
                self.pointer = Some(from);
                Some(PanelEvent::Moved)
            }
            Some(Grip::Button { what, from, left }) => {
                let by = self.dip(PxPoint::new(at.x - from.x, at.y - from.y));
                if !left && by.x.hypot(by.y) < CARRY_FROM {
                    return None;
                }
                if !left {
                    self.show_press(None);
                    self.grip = Some(Grip::Button {
                        what,
                        from,
                        left: true,
                    });
                }
                Some(PanelEvent::Carried {
                    what,
                    by,
                    at: self.dip(at),
                })
            }
        }
    }

    fn follow_pointer(&mut self) {
        let hover = self.pointer.and_then(|at| self.control_at(at));
        if self.touch.hover != hover {
            self.touch.hover = hover;
            self.resting = Instant::now();
            self.tip = None;
            self.stale = true;
        }
    }

    fn hold(&mut self, at: PxPoint) -> Option<PanelEvent<V::Command>> {
        // Only the very next press can be the second of a double click.
        let last = self.clicked.take();
        let on = self.control_at(at);
        let is_canvas = on.is_none() && self.view.canvas().is_some_and(|c| c.contains(at));
        let is_frame = on.is_none() && !is_canvas;
        if is_frame && !self.view.can_drag(self.dip(at)) {
            return None;
        }
        let pressed = self.inbox.press_time();
        if is_frame && self.is_second_press(last, pressed, self.on_screen(at)) {
            return Some(PanelEvent::ClickedTwice);
        }
        self.inbox.hold_mouse(self.layer.handle());
        if is_canvas {
            self.grip = Some(Grip::Canvas);
            return Some(hand(Hand::Down, at));
        }
        match on {
            Some(i) => {
                self.grip = self
                    .view
                    .controls()
                    .get(i)
                    .filter(|c| c.carry)
                    .map(|c| Grip::Button {
                        what: c.command,
                        from: at,
                        left: false,
                    });
                self.show_press(Some(i));
            }
            None => {
                self.grip = Some(Grip::Panel {
                    at,
                    moved: false,
                    pressed,
                });
            }
        }
        None
    }

    fn let_go(&mut self, at: PxPoint) -> Option<PanelEvent<V::Command>> {
        let held = self.touch.pressed.filter(|_| self.is_held());
        self.inbox.let_mouse_go();
        if self.grip == Some(Grip::Canvas) {
            self.grip = None;
            return Some(hand(Hand::Up, at));
        }
        self.show_press(None);
        if let Some(event) = self.drop_grip(true) {
            return Some(event);
        }
        let i = held.filter(|i| self.control_at(at) == Some(*i))?;
        self.focus = i;
        self.chosen(i)
    }

    /// Only a press that was `released` can be the first of a double click.
    fn drop_grip(&mut self, released: bool) -> Option<PanelEvent<V::Command>> {
        self.clicked = None;
        match self.grip.take()? {
            Grip::Panel { moved: true, .. } => {
                self.settle();
                Some(PanelEvent::Moved)
            }
            Grip::Panel { at, pressed, .. } => {
                self.clicked = released.then(|| (pressed, self.on_screen(at)));
                None
            }
            Grip::Button {
                what, left: true, ..
            } => Some(PanelEvent::Dropped(what)),
            Grip::Button { .. } | Grip::Canvas => None,
        }
    }

    /// Whether a press at `spot` on the screen, `pressed` in Windows' milliseconds, comes so soon and
    /// so near after the `last` click where the panel can be held that both are a double click.
    fn is_second_press(&self, last: Option<(u32, PxPoint)>, pressed: u32, spot: PxPoint) -> bool {
        let soon = preferences::double_click_time().as_millis();
        let near = preferences::double_click_box(self.stand.scale.dpi());
        last.is_some_and(|(then, there)| {
            let is_soon = u128::from(pressed.wrapping_sub(then)) <= soon;
            is_soon
                && 2 * (spot.x - there.x).abs() <= near.w
                && 2 * (spot.y - there.y).abs() <= near.h
        })
    }

    /// Where `at` on the panel is on the screen.
    fn on_screen(&self, at: PxPoint) -> PxPoint {
        let corner = self.stand.corner;
        PxPoint::new(corner.x + at.x, corner.y + at.y)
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
        const ARROWS: RangeInclusive<u16> = 0x25..=0x28;
        /// Left, up, right, down.
        const WAYS: [(f32, f32); 4] = [(-1.0, 0.0), (0.0, -1.0), (1.0, 0.0), (0.0, 1.0)];
        if key.code != ESC && self.view.controls().is_empty() {
            return Some(PanelEvent::Key(key));
        }
        let is_free = self.touch.focus.is_none() && self.view.takes_free_keys();
        match key.code {
            code if is_free && (code == ENTER || ARROWS.contains(&code)) => {
                Some(PanelEvent::Key(key))
            }
            TAB if !key.alt && !key.ctrl => self.step_focus(!key.shift),
            arrow if ARROWS.contains(&arrow) && !key.alt && !key.ctrl => {
                let way = WAYS.get(usize::from(arrow - ARROWS.start()))?;
                self.steer_focus(*way)
            }
            // Whoever holds a key down wants it once.
            ENTER | SPACE | ESC if key.repeat => None,
            ENTER if self.keys.is_some() => {
                let controls = self.view.controls();
                self.chosen(controls.iter().position(|c| c.kind == Kind::Main)?)
            }
            ENTER | SPACE => self.chosen(self.touch.focus?),
            ESC => Some(PanelEvent::Dismissed),
            _ => Some(PanelEvent::Key(key)),
        }
    }

    /// Follows the order of the buttons. The first step only shows where the focus is.
    fn step_focus(&mut self, forward: bool) -> Option<PanelEvent<V::Command>> {
        let controls = self.view.controls();
        let n = controls.len().max(1);
        let step = if forward { 1 } else { n - 1 };
        let first = usize::from(self.touch.focus.is_some());
        let to = (first..first + n)
            .map(|steps| (self.focus + steps * step) % n)
            .find(|i| controls.get(*i).is_some_and(|c| !c.mouse_only))?;
        self.focus_at(to)
    }

    /// Goes to the nearest button in that direction, or on in order when there is none.
    fn steer_focus(&mut self, way: (f32, f32)) -> Option<PanelEvent<V::Command>> {
        let controls = self.view.controls();
        let here = controls.get(self.focus).map(|c| c.place.centre());
        let (Some(here), Some(_)) = (here, self.touch.focus) else {
            return self.step_focus(true);
        };
        let spots = controls.iter().map(|c| c.place.centre()).enumerate();
        let spots = spots.filter(|(i, _)| controls.get(*i).is_some_and(|c| !c.mouse_only));
        match nearest(here, way, spots) {
            Some(to) => self.focus_at(to),
            None => self.step_focus(way.0 + way.1 > 0.0),
        }
    }

    /// Moves the keyboard to the button that does `command`.
    pub fn focus_on(&mut self, command: V::Command) {
        let controls = self.view.controls();
        if let Some(i) = controls.iter().position(|c| c.command == command) {
            self.focus_at(i);
        }
    }

    fn focus_at(&mut self, i: usize) -> Option<PanelEvent<V::Command>> {
        let command = self.view.controls().get(i)?.command;
        self.focus = i;
        self.focused = Some(command);
        self.touch.focus = Some(i);
        self.stale = true;
        Some(PanelEvent::Focused(command))
    }

    /// The button that has the keyboard, if people use the keyboard at all.
    pub fn focused(&self) -> Option<V::Command> {
        self.touch.focus.and(self.focused)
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
        self.stand.scale.point_dip(at)
    }

    fn control_at(&self, at: PxPoint) -> Option<usize> {
        let at = self.dip(at);
        // What is drawn last lies on top.
        self.view.controls().iter().rposition(|c| c.is_at(at))
    }

    /// After a move: takes on the scale of the monitor it now stands on.
    pub fn settle(&mut self) {
        let middle = self.place().middle();
        let scale = self.kit.source.screens().ok().and_then(|all| {
            all.iter()
                .find(|s| s.place.contains(middle))
                .map(|s| s.scale)
        });
        if let Some(scale) = scale.filter(|s| *s != self.stand.scale) {
            self.stand.scale = scale;
            self.view.rescale(scale);
            let _ = self.rebuild();
        }
        self.pour_again();
    }

    /// Looks again at what is behind. A failed look keeps the old picture.
    fn pour_again(&mut self) {
        self.stale = true;
        if self.view.is_solid() && !self.face.is_resting() {
            return;
        }
        let started = Instant::now();
        if let Ok(behind) = look_behind(&self.view, &self.kit, self.place()) {
            let _ = self.look_at(pixels(&behind));
        }
        self.pouring = started.elapsed();
    }

    /// Moves the animations on and shows the result. What cannot be drawn now is drawn a little
    /// later: nobody loses a panel, or what is in it, because of that.
    pub fn tick(&mut self, now: Instant) -> Next {
        let calm = self.kit.preferences.calm;
        let pressing = self.step_press(now, calm);
        let (pose, moving) = self.step_phase(now, calm);
        if self.is_closing() {
            // People can go on, such as with pasting, before the panel is gone.
            self.give_keyboard_back();
        }
        if self.phase == Phase::Closed {
            return Next::Wait;
        }
        // Nobody sees it, and a place given now would take it out of the taskbar. It is drawn again
        // when it comes back.
        if self.down && !self.is_closing() {
            return Next::Wait;
        }
        self.stale |= pressing;
        if self.again_at.is_some_and(|at| now >= at) {
            let _ = self.rebuild();
        }
        // What is left of the old look has another size, so nothing new goes on top of it.
        if self.again_at.is_none() && self.draw(pose, moving).is_err() {
            self.again_at = Some(now + TRY_AGAIN);
        }
        self.speak();
        if pressing || moving {
            return Next::Frame;
        }
        match self.again_at {
            Some(at) => Next::WaitFor(at.saturating_duration_since(now)),
            None => self.step_tip(now),
        }
    }

    /// Draws what is stale and shows it.
    fn draw(&mut self, pose: Pose, moving: bool) -> Result<(), PortError> {
        let parts = std::mem::take(&mut self.stale_parts);
        if !parts.is_empty() && (moving || self.face.is_resting()) {
            self.stale = true;
        }
        if self.stale {
            if self.face.is_resting() {
                self.pour_again();
            }
            let studio = self.kit.studio()?;
            self.face.draw(&studio, &self.view, self.touch)?;
        }
        if !self.stale && !moving {
            return self.present_parts(&parts);
        }
        self.present(pose, moving)?;
        self.stale = false;
        Ok(())
    }

    fn present_parts(&mut self, parts: &[PxRect]) -> Result<(), PortError> {
        let Some(all) = parts.iter().copied().reduce(PxRect::union) else {
            return Ok(());
        };
        let studio = self.kit.studio()?;
        for part in parts {
            self.face
                .draw_part(&studio, &self.view, self.touch, *part)?;
        }
        match self.face.front() {
            Some(front) => self.layer.show_part(front, self.shown.origin(), all),
            None => Ok(()),
        }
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

    /// What the panel looks like now, and whether there is more to come.
    fn step_phase(&mut self, now: Instant, calm: bool) -> (Pose, bool) {
        let since = |start: Instant| now.saturating_duration_since(start);
        match self.phase {
            Phase::Opening(start) => {
                if let Some((size, opacity)) = self.stand.arrives.at(since(start), calm) {
                    let pose = Pose {
                        size,
                        opacity,
                        sunk: 0.0,
                    };
                    return (pose, true);
                }
                self.phase = Phase::Open;
                self.stale = true;
            }
            Phase::Closing(start) => {
                if let Some((size, opacity, sunk)) = self.stand.leaves.at(since(start), calm) {
                    let pose = Pose {
                        size,
                        opacity,
                        sunk,
                    };
                    return (pose, true);
                }
                self.phase = Phase::Closed;
            }
            Phase::Open | Phase::Closed => {}
        }
        (Pose::REST, false)
    }

    /// Opens the words for the button under a resting pointer.
    fn step_tip(&mut self, now: Instant) -> Next {
        if self.tip.is_some() || self.grip.is_some() || self.is_closing() {
            return Next::Wait;
        }
        let controls = self.view.controls();
        let hovered = self.touch.hover.and_then(|i| controls.get(i));
        let Some((words, place)) = hovered.and_then(|c| Some((c.tip?, c.place))) else {
            return Next::Wait;
        };
        let rested = now.saturating_duration_since(self.resting);
        if rested < tip::WAIT {
            return Next::WaitFor(tip::WAIT - rested);
        }
        let (corner, scale) = (self.stand.corner, self.stand.scale);
        let button = scale.rect_px(place).offset(corner.x, corner.y);
        // The button works without its words.
        self.tip = Tip::open(words, button, scale, &self.kit, &self.layer).ok();
        Next::Wait
    }

    fn present(&mut self, pose: Pose, moving: bool) -> Result<(), PortError> {
        let place = self.place();
        let (x, y) = self.stand.anchor;
        let still = PxPoint::new(
            place.x + (place.w as f32 * x) as i32,
            place.y + (place.h as f32 * y) as i32,
        );
        let down = self.stand.scale.px(pose.sunk);
        let at = |r: PxRect| r.scaled_about(still, pose.size).offset(0, down);
        let under = self.face.outer().offset(place.x, place.y);
        let before = std::mem::replace(&mut self.shown, at(place));
        if moving || self.shadow.is_some() {
            let shadow = match self.shadow.take() {
                Some(shadow) => shadow,
                None => self.face.shadow()?,
            };
            self.shade.show(&shadow, at(under), pose.opacity)?;
            self.shadow = moving.then_some(shadow);
        } else if before.origin() != place.origin() {
            self.shade.move_to(under.origin());
        }
        match self.face.front() {
            Some(front) => self.layer.show(front, self.shown, pose.opacity),
            None => Ok(()),
        }
    }
}

/// What the panel covers at `place`, if any of it can be seen.
fn look_behind<V: View>(view: &V, kit: &Kit, place: PxRect) -> Result<Option<Picture>, PortError> {
    if view.is_solid() {
        return Ok(None);
    }
    kit.source.grab(place).map(Some)
}

fn pixels(behind: &Option<Picture>) -> &[u32] {
    behind.as_ref().map_or(&[], Picture::argb)
}

fn hand<C>(what: Hand, at: PxPoint) -> PanelEvent<C> {
    PanelEvent::Hand {
        what,
        at,
        shift: is_shift_down(),
    }
}

fn place_of<V: View>(view: &V, stand: &Stand) -> PxRect {
    let size = stand.scale.size_px(view.size());
    PxRect::new(stand.corner.x, stand.corner.y, size.w, size.h)
}

/// Which of `spots` is next when going `way` from `here`. Straight ahead beats sideways.
fn nearest(
    here: DipPoint,
    way: (f32, f32),
    spots: impl Iterator<Item = (usize, DipPoint)>,
) -> Option<usize> {
    const SIDEWAYS_COSTS: f32 = 2.0;
    spots
        .filter_map(|(i, p)| {
            let (dx, dy) = (p.x - here.x, p.y - here.y);
            let ahead = dx * way.0 + dy * way.1;
            let aside = (dx * way.1 - dy * way.0).abs();
            (ahead > 1.0).then_some((i, ahead + SIDEWAYS_COSTS * aside))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_to_the_button_people_would_expect() {
        // Two columns of three, as in the set of pictures.
        let spot = |i: usize| DipPoint {
            x: (i % 2) as f32 * 170.0,
            y: (i / 2) as f32 * 112.0,
        };
        let from = |i, way| nearest(spot(i), way, (0..6).map(spot).enumerate());
        let (left, up, right, down) = ((-1.0, 0.0), (0.0, -1.0), (1.0, 0.0), (0.0, 1.0));
        assert_eq!(from(0, right), Some(1));
        assert_eq!(from(0, down), Some(2));
        assert_eq!(from(3, up), Some(1));
        assert_eq!(from(3, left), Some(2));
        assert_eq!(from(5, down), None);
        assert_eq!(from(0, left), None);
    }
}

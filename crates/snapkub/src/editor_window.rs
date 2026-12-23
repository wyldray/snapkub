//! The editor at work: it grows out of the picture people clicked, follows their hands, and stays
//! within reach on every screen.

use std::{borrow::Cow, time::Instant};

use application::{
    edit::{Editing, Tool},
    ports::{CopyCount, PortError},
};
use domain::{
    document::{Choices, DocumentError},
    geometry::{PxPoint, PxRect, PxSize, Scale},
    motion::{self, Arrival},
    picture::Picture,
};
use platform::{
    event_loop::Next,
    preferences::Preferences,
    screens::{pointer, work_area},
};
use ui::{
    editor::{Change, Done, Editor, EditorCommand, Home, MOST_TYPED, Want},
    painter::Studio,
    panel::{Kit, Panel, PanelEvent, Stand, View},
    strings::editor as words,
};

use crate::placing;

/// The window starts at least this small, so that people see it grow.
const GROWS_FROM: f32 = 0.9;
/// And at least this large, so that it does not shoot across the screen.
const LEAST_START: f32 = 0.2;

pub struct EditorWindow {
    panel: Panel<Editor>,
    kit: Kit,
    /// The screen it is laid out for.
    ground: (Scale, PxSize),
    /// Where the pointer was seen last.
    pointer: PxPoint,
    /// Where the window stood before it filled the screen. It goes back there.
    usual_at: Option<PxPoint>,
}

impl EditorWindow {
    /// `density` is the scale of the screen the picture was taken from, and `from` where people see
    /// the picture now. With `fills` the window takes all of the screen.
    pub fn open(
        kit: Kit,
        picture: Picture,
        density: f32,
        home: Home,
        (tool, choices): (Tool, Choices),
        from: Option<PxRect>,
        fills: bool,
    ) -> Result<Self, PortError> {
        let near = from.map_or_else(pointer, PxRect::middle);
        let (free, scale) = work_area(near).ok_or(PortError::BadPicture)?;
        let editing = Editing::new(picture, density).with_choices(tool, choices);
        let editor = Editor::new(editing, home, scale, free.size()).filling_screen(fills);
        let place = centred(free, scale.size_px(editor.size()));
        let corner = place.origin();
        let mut stand = Stand {
            listed: true,
            ..Stand::new(corner, scale)
        };
        if let Some(from) = from {
            let image = editor.sheet_place().offset(corner.x, corner.y);
            let (start, anchor) = growth(from, image, place);
            stand.anchor = anchor;
            stand.arrives = Arrival {
                from_scale: start,
                ..motion::EDITOR_ARRIVES
            };
        }
        Ok(Self {
            panel: Panel::open(editor, kit.clone(), stand)?,
            kit,
            ground: (scale, free.size()),
            pointer: PxPoint::default(),
            usual_at: None,
        })
    }

    /// Another editor comes up in the place of this one, and takes the keyboard over.
    pub fn hand_on(&mut self, to_next: bool) {
        self.panel.hand_on(to_next);
    }

    /// What people chose last for marks that can look one way or another.
    pub fn choices(&self) -> &Choices {
        self.panel.view.choices()
    }

    /// Where a button of the window is.
    #[cfg(test)]
    pub fn button(&self, command: EditorCommand) -> Option<PxPoint> {
        let controls = self.panel.view.controls();
        let found = controls.iter().find(|c| c.command == command)?;
        Some(self.panel.scale().rect_px(found.place).middle())
    }

    /// Where the corner of the picture is on the window.
    #[cfg(test)]
    pub fn picture_corner(&self) -> PxPoint {
        self.panel.view.sheet_place().origin()
    }

    /// A number that only this state of the picture has.
    pub fn revision(&self) -> u64 {
        self.panel.view.revision()
    }

    /// The tool in the hand.
    pub fn tool(&self) -> Tool {
        self.panel.view.tool()
    }

    /// Whether the window takes all of the screen.
    pub fn fills_screen(&self) -> bool {
        self.panel.view.fills_screen()
    }

    #[cfg(test)]
    pub fn warning(&self) -> Option<&str> {
        self.panel.view.warning()
    }

    /// Says in the window what did not work.
    pub fn warn(&mut self, words: impl Into<Cow<'static, str>>) {
        let was_asking = self.is_asking();
        self.panel.view.warn(words);
        self.show(was_asking);
    }

    /// The picture as people would get it now.
    pub fn finished(&self) -> Result<Picture, PortError> {
        self.panel.view.finished(&*self.kit.studio()?)
    }

    /// How large the picture is that people are working on.
    pub fn picture_size(&self) -> PxSize {
        self.panel.view.picture_size()
    }

    /// Puts a picture from a file on this one. Answers what did not work.
    pub fn place(&mut self, picture: Picture) -> Result<Option<Want>, PortError> {
        let studio = self.kit.studio()?;
        let was_asking = self.is_asking();
        let want = self.panel.view.place(picture, &studio);
        self.show(was_asking);
        self.raise();
        Ok(want)
    }

    /// Somebody looks for what is private in the picture, or no longer does.
    pub fn show_finding(&mut self, is_finding: bool) {
        self.panel.view.show_finding(is_finding);
        self.show(self.is_asking());
    }

    /// People are drawing or typing.
    pub fn is_in_use(&self) -> bool {
        self.panel.view.is_in_use()
    }

    pub fn has_covers(&self) -> bool {
        self.panel.view.has_covers()
    }

    /// Covers these places of the finished picture, in one step.
    pub fn cover(&mut self, places: &[PxRect]) -> Result<(), DocumentError> {
        let done = self.panel.view.cover(places);
        self.show(self.is_asking());
        done
    }

    pub fn close(&mut self) {
        self.panel.close();
    }

    pub fn is_closing(&self) -> bool {
        self.panel.is_closing()
    }

    pub fn is_closed(&self) -> bool {
        self.panel.is_closed()
    }

    pub fn is_asking(&self) -> bool {
        self.panel.view.is_asking()
    }

    pub fn is_active(&self) -> bool {
        self.panel.is_active()
    }

    /// Words that people have copied in it since the last call.
    pub fn newly_copied(&self) -> Option<CopyCount> {
        self.panel.newly_copied()
    }

    pub fn is_dirty(&self) -> bool {
        self.panel.view.is_dirty()
    }

    /// Nobody works in it right now.
    pub fn is_still(&self) -> bool {
        self.panel.is_still() && !self.panel.is_active()
    }

    /// Gives back what is only needed to draw.
    pub fn rest(&mut self) {
        self.panel.rest();
    }

    pub fn raise(&self) {
        self.panel.raise();
    }

    /// Where the picture goes when people are done, and whether the app ends after that.
    pub fn expect(&mut self, home: Home, ends_app: bool) {
        // What people see while the window closes is what they answered to.
        if !self.is_closing() && self.panel.view.expect(home, ends_app) {
            self.show(self.is_asking());
        }
    }

    /// Closes the window, or asks in it first if something would be lost.
    pub fn leave(&mut self) {
        if self.is_closing() {
            return;
        }
        let was_asking = self.is_asking();
        if let Ok(studio) = self.kit.studio() {
            let command = EditorCommand::Close;
            if self.panel.view.choose(command, &studio).is_some() {
                return self.close();
            }
        }
        self.show(was_asking);
        self.raise();
    }

    /// Something worked for the picture as it was at `revision`.
    pub fn show_done(&mut self, done: Done, revision: u64) {
        let was_asking = self.is_asking();
        self.panel.view.show_done(done, revision);
        self.show(was_asking);
    }

    /// The picture as it was at `revision` is where it belongs.
    pub fn show_kept(&mut self, revision: u64) {
        let was_asking = self.is_asking();
        self.panel.view.show_kept(revision);
        self.show(was_asking);
    }

    /// The picture as it was at `revision` is no longer anywhere else.
    pub fn show_lost(&mut self, revision: u64) {
        self.panel.view.show_lost(revision);
    }

    /// Whether there is work that would be lost, but for words that people are still typing.
    pub fn has_unsaved_marks(&self) -> bool {
        self.panel.view.has_unsaved_marks()
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.kit.preferences = preferences;
        self.panel.set_preferences(preferences)
    }

    /// Comes back into sight if its monitor is gone.
    pub fn screens_changed(&mut self) {
        placing::bring_in(&mut self.panel);
        // Only on the screen where it stays does it learn how large everything is there.
        self.panel.settle();
        self.settle();
    }

    /// After a move: takes on the size that fits the screen it now stands on.
    fn settle(&mut self) {
        let place = self.panel.place();
        let Some((free, _)) = work_area(place.middle()) else {
            return;
        };
        let ground = (self.panel.scale(), free.size());
        if ground == self.ground {
            return;
        }
        let Ok(studio) = self.kit.studio() else {
            return;
        };
        self.ground = ground;
        self.panel.view.arrange(ground.0, ground.1, &studio);
        let place = if self.fills_screen() {
            centred(free, self.panel.place().size())
        } else {
            self.panel.place().kept_in(free)
        };
        let _ = self.panel.reshape(place.origin());
    }

    /// Takes the size that the editor wants now: all of the screen it stands on, or its usual size
    /// where it stood before.
    fn reshape(&mut self) {
        // It still covers what it did, so this is the screen it stands on.
        let Some((free, _)) = work_area(self.panel.covers().middle()) else {
            return;
        };
        let here = self.panel.place();
        let place = if self.fills_screen() {
            self.usual_at = Some(here.origin());
            centred(free, here.size())
        } else {
            let back = self
                .usual_at
                .take()
                .map(|at| PxRect::new(at.x, at.y, here.w, here.h));
            back.map_or_else(|| centred(free, here.size()), |back| back.kept_in(free))
        };
        let _ = self.panel.reshape(place.origin());
    }

    /// Handles what people did. Answers what the editor cannot do itself.
    pub fn events(&mut self) -> Vec<Want> {
        // What draws is only made again when something happened.
        let Some(first) = self.panel.next_event() else {
            return Vec::new();
        };
        let Ok(studio) = self.kit.studio() else {
            // Nothing can be drawn either, so nobody sees what their clicks would do.
            self.panel.events().clear();
            return Vec::new();
        };
        let mut next = Some(first);
        let was_asking = self.is_asking();
        let mut change = Change::Nothing;
        let mut wants = Vec::new();
        while let Some(event) = next {
            let (more, want) = self.follow(event, &studio);
            change = change.and(more);
            wants.extend(want.and_then(|want| self.help(want, &studio)));
            next = self.panel.next_event();
        }
        match change {
            Change::Nothing => {}
            Change::Parts(parts) if !self.panel.view.needs_dress() => {
                self.panel.refresh_parts(&parts);
            }
            _ => self.show(was_asking),
        }
        wants
    }

    /// Answers what looks different, and what is left to do.
    fn follow(
        &mut self,
        event: PanelEvent<EditorCommand>,
        studio: &Studio,
    ) -> (Change, Option<Want>) {
        let editor = &mut self.panel.view;
        match event {
            PanelEvent::Chosen(command) => (Change::Anything, editor.choose(command, studio)),
            PanelEvent::Dismissed => (Change::Anything, editor.escape()),
            PanelEvent::Closed => {
                let want = editor.choose(EditorCommand::Close, studio);
                (Change::Anything, want)
            }
            PanelEvent::SessionEnds => {
                self.leave();
                (Change::Nothing, None)
            }
            PanelEvent::Key(key) => (Change::Anything, editor.key(key, studio)),
            PanelEvent::Typed(letter) => {
                editor.type_words(letter.encode_utf8(&mut [0; 4]), studio);
                (Change::Anything, None)
            }
            PanelEvent::Hand { what, at, shift } => {
                let change = editor.hand(what, at, shift, studio);
                self.pointer = at;
                let cursor = self.panel.view.cursor(at);
                self.panel.set_cursor(cursor);
                (change, None)
            }
            PanelEvent::Wheel(notches) => (editor.turn_wheel(notches), None),
            PanelEvent::Moved => {
                if !self.panel.is_carried() {
                    self.settle();
                }
                (Change::Nothing, None)
            }
            // As on the title of other windows.
            PanelEvent::ClickedTwice => {
                let want = editor.choose(EditorCommand::FillScreen, studio);
                (Change::Anything, want)
            }
            _ => (Change::Nothing, None),
        }
    }

    /// Does what only needs the clipboard's words. Answers what is left to do, or did not work.
    fn help(&mut self, want: Want, studio: &Studio) -> Option<Want> {
        match want {
            Want::CopyWords { words, cut } => match self.panel.copy_words(&words) {
                Ok(()) if cut => {
                    self.panel.view.type_words("", studio);
                    None
                }
                Ok(()) => None,
                Err(_) => Some(Want::CopyWords { words, cut }),
            },
            Want::PasteWords => {
                if let Some(words) = self.panel.copied_words(MOST_TYPED) {
                    self.panel.view.type_words(&words, studio);
                }
                None
            }
            Want::Reshape => {
                self.reshape();
                None
            }
            Want::Minimise => {
                self.panel.minimise();
                None
            }
            other => Some(other),
        }
    }

    /// Draws the editor again as it is now.
    fn show(&mut self, was_asking: bool) {
        // A failed redraw leaves the old look, and the panel tries again by itself.
        let _ = if self.panel.view.needs_dress() {
            self.panel.redress()
        } else {
            self.panel.refresh()
        };
        if self.is_asking() && !was_asking {
            self.panel.focus_on(EditorCommand::Keep);
        }
        self.panel.set_cursor(self.panel.view.cursor(self.pointer));
    }

    pub fn tick(&mut self, now: Instant) -> Next {
        let calm = self.kit.preferences.calm;
        let is_active = self.panel.is_active();
        let (looks_new, next) = self.panel.view.step(now, calm, is_active);
        if looks_new {
            self.show(self.is_asking());
        }
        let why = self.is_dirty().then_some(words::WOULD_BE_LOST);
        self.panel.object_to_session_end(why);
        next.sooner(self.panel.tick(now))
    }
}

/// A place of `size` in the middle of `free`.
fn centred(free: PxRect, size: PxSize) -> PxRect {
    let middle = free.middle();
    PxRect::new(middle.x - size.w / 2, middle.y - size.h / 2, size.w, size.h)
}

/// Puts `panel` behind the editor while people work there, and above everything again after that.
pub fn make_way<V: View>(panel: &Panel<V>, editor: Option<&EditorWindow>) {
    match editor {
        Some(editor) => panel.give_way(&editor.panel),
        None => panel.come_forward(),
    }
}

/// How small the window starts, and the spot that stays still, so that the picture in it grows out of
/// `from`. `image` is where the picture is in the window that stands at `place`.
fn growth(from: PxRect, image: PxRect, place: PxRect) -> (f32, (f32, f32)) {
    let start = from.w as f32 / image.w.max(1) as f32;
    let start = start.clamp(LEAST_START, GROWS_FROM);
    let still = |from: i32, image: i32, corner: i32, side: i32| {
        let still = (from as f32 - start * image as f32) / (1.0 - start);
        (still - corner as f32) / side.max(1) as f32
    };
    let (a, b) = (from.middle(), image.middle());
    let anchor = (
        still(a.x, b.x, place.x, place.w),
        still(a.y, b.y, place.y, place.h),
    );
    (start, anchor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_starts_where_people_see_it() {
        let place = PxRect::new(400, 200, 1680, 930);
        let image = PxRect::new(800, 400, 900, 600);
        let from = PxRect::new(2100, 1100, 300, 200);
        let (start, (x, y)) = growth(from, image, place);
        assert!((start - 1.0 / 3.0).abs() < 1e-3);
        // As the panel does it.
        let still = PxPoint::new(
            place.x + (place.w as f32 * x) as i32,
            place.y + (place.h as f32 * y) as i32,
        );
        let shown = image.scaled_about(still, start);
        assert!((shown.x - from.x).abs() <= 2 && (shown.y - from.y).abs() <= 2);
        assert!((shown.w - from.w).abs() <= 2);
    }

    #[test]
    fn even_a_picture_of_the_same_size_lets_the_window_grow() {
        let place = PxRect::new(0, 0, 1000, 600);
        let image = PxRect::new(100, 100, 800, 400);
        let (start, _) = growth(image.offset(50, 0), image, place);
        assert_eq!(start, GROWS_FROM);
        let (start, (x, y)) = growth(PxRect::new(5, 5, 4, 2), image, place);
        assert_eq!(start, LEAST_START);
        assert!(x.is_finite() && y.is_finite());
    }
}

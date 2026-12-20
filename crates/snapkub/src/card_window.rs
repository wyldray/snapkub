//! The card at work: it counts down, waits while people point at it, and shows that saving worked.

use std::time::{Duration, Instant};

use application::ports::PortError;
use domain::{
    geometry::PxRect,
    motion::{self, mix},
    picture::Picture,
};
use platform::{event_loop::Next, preferences::Preferences};
use ui::{
    card::{Card, CardCommand, Contents, Copied},
    panel::{Kit, Panel, PanelEvent, Stand},
};

/// How often the line that shows the time left is drawn. It moves half a pixel at a time.
const LINE_STEP: Duration = Duration::from_millis(40);
/// Long enough to read two lines.
const WARNING_STAYS: Duration = Duration::from_secs(7);

pub struct CardWindow {
    panel: Panel<Card>,
    calm: bool,
    /// How long the card stays from now on.
    left: Duration,
    /// Since when the time runs, if it does.
    running: Option<Instant>,
    /// The time does not run before this moment, when the picture has landed.
    starts: Instant,
    drawn: Instant,
    saved: Option<Instant>,
}

impl CardWindow {
    /// `behind` is what the card covers, when the desk cannot show that yet.
    pub fn open(
        kit: Kit,
        stand: Stand,
        contents: Contents,
        behind: Option<&Picture>,
    ) -> Result<Self, PortError> {
        let calm = kit.preferences.calm;
        let card = Card::new(contents, stand.scale, &*kit.studio()?)?;
        let panel = match behind {
            Some(behind) => Panel::open_over(card, kit, stand, behind)?,
            None => Panel::open(card, kit, stand)?,
        };
        let now = Instant::now();
        Ok(Self {
            panel,
            calm,
            left: motion::CARD_STAYS,
            running: None,
            starts: now + motion::FLIGHT.duration(),
            drawn: now,
            saved: None,
        })
    }

    /// Where the small picture is on the desk.
    pub fn landing(&self) -> PxRect {
        let corner = self.panel.place().origin();
        self.panel
            .view
            .thumb_place(self.panel.scale())
            .offset(corner.x, corner.y)
    }

    pub fn place(&self) -> PxRect {
        self.panel.place()
    }

    pub fn close(&mut self) {
        self.panel.close();
    }

    pub fn is_closed(&self) -> bool {
        self.panel.is_closed()
    }

    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), PortError> {
        self.calm = preferences.calm;
        self.panel.set_preferences(preferences)
    }

    pub fn show_copied(&mut self, copied: Copied) {
        if self.panel.view.copied != copied {
            self.panel.view.copied = copied;
            self.redraw();
        }
    }

    /// The picture left its set. The card is drawn again as the card of a picture that stood
    /// alone, in the same place and at the same size.
    pub fn leave_set(&mut self, picture: &Picture, copied: Copied) {
        let scale = self.panel.scale();
        if self.panel.view.leave_set(picture, scale).is_err() {
            // The card keeps its old look, but its status is still true.
            return self.show_copied(copied);
        }
        self.panel.view.copied = copied;
        // A failed redraw leaves the last picture standing, and the panel tries again by itself.
        let _ = self.panel.redress();
    }

    /// Says on the card what did not work. `false` when nobody would see it there.
    pub fn warn(&mut self, words: &str, kit: &Kit) -> bool {
        let Ok(studio) = kit.studio() else {
            return false;
        };
        if self.panel.is_closing() || self.panel.is_closed() {
            return false;
        }
        self.panel.view.warn(words, &studio);
        self.left = WARNING_STAYS;
        // A failed redraw leaves the last picture standing, and the panel tries again by itself.
        let _ = self.panel.redress();
        true
    }

    /// The picture was saved. Nothing is left to do here, so the card soon goes.
    pub fn show_saved(&mut self) {
        self.saved = Some(Instant::now());
        self.left = motion::CARD_STAYS_SAVED;
        // It is no longer true that something did not work.
        if self.panel.view.forget_warning() {
            let _ = self.panel.redress();
        }
    }

    pub fn events(&mut self) -> Vec<CardCommand> {
        let mut commands = Vec::new();
        for event in self.panel.events() {
            match event {
                PanelEvent::Chosen(command) => {
                    // People go on, so it was read.
                    if self.panel.view.forget_warning() {
                        let _ = self.panel.redress();
                    }
                    commands.push(command);
                }
                PanelEvent::Dismissed | PanelEvent::Closed => self.close(),
                _ => {}
            }
        }
        commands
    }

    /// While `held` people are busy with the card somewhere else, such as in the file dialog.
    pub fn tick(&mut self, now: Instant, held: bool) -> Next {
        let mut next = self.count_down(now, held);
        if let Some(since) = self.saved {
            let elapsed = now.saturating_duration_since(since);
            let grown = motion::TICK.progress(elapsed, self.calm);
            let size = mix(motion::TICK_FROM_SCALE, 1.0, grown);
            if self.panel.view.saved != Some(size) {
                self.panel.view.saved = Some(size);
                self.redraw();
                next = Next::Frame;
            }
        }
        next.sooner(self.panel.tick(now))
    }

    fn count_down(&mut self, now: Instant, held: bool) -> Next {
        if let Some(since) = self.running {
            self.left = self
                .left
                .saturating_sub(now.saturating_duration_since(since));
        }
        // With the keyboard it takes longer to get to a button than a glance does.
        let is_held = held || self.panel.is_pointed() || self.panel.is_active();
        let rests = is_held || self.panel.is_closing();
        self.running = (!rests && now >= self.starts).then_some(now);
        if rests {
            return Next::Wait;
        }
        if now < self.starts {
            return Next::WaitFor(self.starts - now);
        }
        if self.left.is_zero() {
            self.close();
            return Next::Frame;
        }
        if self.saved.is_none() && now.saturating_duration_since(self.drawn) >= LINE_STEP {
            self.drawn = now;
            self.panel.view.left = self.left.as_secs_f32() / motion::CARD_STAYS.as_secs_f32();
            if self.panel.view.shows_time() {
                self.redraw();
            }
        }
        Next::WaitFor(self.left.min(LINE_STEP))
    }

    /// A failed redraw leaves the last picture standing, and the panel tries again by itself.
    fn redraw(&mut self) {
        let _ = self.panel.refresh();
    }
}

//! A part of the screen that is recorded as a video: the frame around it, and the small panel next to it
//! that begins and ends it and hands the video out.

use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use application::ports::PortError;
use platform::{
    event_loop::Next,
    host::Waker,
    preferences::{Preferences, double_click_time},
    recording::{Ask, Recorded, Recorder, Trouble, Why},
    screens::work_area,
    shell, windows_finder,
};
use ui::{
    area_ring::AreaRing,
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand, View},
    record_panel::{RecordCommand, RecordPanel, Stage},
    strings::record as words,
    switch::Switch,
};

use crate::{
    filming::{Camera, Film, Filming, State},
    long_window::Part,
    placing,
};

/// Between the part of the screen and the panel.
const GAP: f32 = 14.0;
/// How long the panel with the finished video stays when nobody points at it.
const STAYS: Duration = Duration::from_secs(12);
/// Long enough to read that it is gone.
const STAYS_DELETED: Duration = Duration::from_millis(2500);

/// What is heard in a video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sound {
    pub computer: bool,
    pub microphone: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Told {
    /// There is a video, and nobody has copied it yet.
    Made(PathBuf),
    /// It is in the bin.
    Deleted,
    Over,
}

impl std::fmt::Debug for Told {
    /// Without the name of the file.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Made(_) => "Made",
            Self::Deleted => "Deleted",
            Self::Over => "Over",
        })
    }
}

pub struct RecordWindow {
    panel: Panel<RecordPanel>,
    part: Part,
    /// There as long as something is recorded, or can be with the next click.
    ring: Option<AreaRing>,
    filming: Filming,
    waker: Waker,
    calm: bool,
    /// Buttons came up under the pointer, and a click on what was there before may be on its way.
    deaf_until: Instant,
    /// Enter and Esc come here from every program.
    has_keys: bool,
    others_need_keys: bool,

    // The finished video.
    is_copied: bool,
    note: Option<&'static str>,
    bin: Option<Receiver<bool>>,
    is_deleted: bool,
    /// How long the panel stays from now on, and since when that time runs.
    left: Duration,
    running: Option<Instant>,
}

/// The process that records, for the real app.
pub fn camera(waker: Waker) -> Camera {
    let recorder = Recorder::new(waker);
    Box::new(move |ask| Ok(Box::new(recorder.start(ask)?) as Box<dyn Film>))
}

impl RecordWindow {
    pub fn open(
        kit: Kit,
        part: Part,
        sound: Sound,
        hotkey: Option<String>,
        camera: Camera,
        waker: Waker,
    ) -> Result<Self, PortError> {
        let calm = kit.preferences.calm;
        let view = RecordPanel {
            stage: Stage::Ready(None),
            computer_sound: Switch::new(sound.computer),
            microphone: Switch::new(sound.microphone),
            hotkey,
        };
        let gap = part.scale.px(GAP);
        let stand = placing::beside(part.area, gap, view.size()).ok_or(PortError::BadPicture)?;
        windows_finder::bring_forward(part.area.middle());
        let ring = AreaRing::around(part.area, part.screen, part.scale)?;
        let stand = Stand {
            keyboard: Keyboard::EnterAndEsc,
            ..stand
        };
        let ask = Ask {
            area: part.area,
            computer_sound: sound.computer,
            microphone: sound.microphone,
        };
        Ok(Self {
            panel: Panel::open(view, kit, stand)?,
            part,
            ring: Some(ring),
            filming: Filming::new(camera, ask),
            waker,
            calm,
            deaf_until: Instant::now(),
            has_keys: true,
            others_need_keys: false,
            is_copied: false,
            note: None,
            bin: None,
            is_deleted: false,
            left: STAYS,
            running: None,
        })
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        self.calm = preferences.calm;
        // One that cannot be drawn now keeps its old look.
        let _ = self.panel.set_preferences(preferences);
    }

    pub fn sound(&self) -> Sound {
        Sound {
            computer: self.filming.ask.computer_sound,
            microphone: self.filming.ask.microphone,
        }
    }

    /// People have begun, and the video is not there yet.
    pub fn is_busy(&self) -> bool {
        self.filming.is_busy()
    }

    /// Ends the video, or whatever comes before it.
    pub fn stop(&mut self) {
        self.filming.stop();
    }

    /// Other windows of ours have their own use for Enter and Esc while people work in them.
    pub fn leave_keys_to_others(&mut self, on: bool) {
        self.others_need_keys = on;
    }

    /// It did not work, and people have to hear why.
    pub fn has_failed(&self) -> bool {
        matches!(self.filming.state(), State::Ready(Some(_)))
    }

    /// The screens are different now. What is recorded there ends by itself, and what was only chosen
    /// may lie somewhere else.
    pub fn screens_changed(&mut self) {
        if self.filming.is_ready() {
            self.filming.cancel();
        } else {
            self.filming.stop();
        }
        placing::bring_in(&mut self.panel);
    }

    pub fn show_copied(&mut self, is_copied: bool) {
        self.is_copied = is_copied;
    }

    /// Says what happened, and when it wants to run again.
    pub fn turn(&mut self, now: Instant) -> (Option<Told>, Next) {
        for event in self.panel.events() {
            match event {
                PanelEvent::Chosen(command) if now >= self.deaf_until => self.follow(command, now),
                PanelEvent::Dismissed | PanelEvent::Closed => self.leave(),
                _ => {}
            }
        }
        let was_done = matches!(self.filming.state(), State::Done(_));
        let next = self.filming.turn(now);
        let mut told = None;
        let next = match self.filming.state() {
            State::Done(recorded) => {
                if !was_done {
                    told = Some(Told::Made(recorded.file.clone()));
                }
                if self.hear_bin() {
                    told = Some(Told::Deleted);
                }
                next.sooner(self.count_down(now))
            }
            State::Over => {
                self.panel.close();
                next
            }
            _ => next,
        };
        self.show(now);
        let next = next
            .sooner(self.move_switches(now))
            .sooner(self.panel.tick(now));
        if self.panel.is_closed() {
            return (Some(Told::Over), Next::Frame);
        }
        (told, next)
    }

    fn follow(&mut self, command: RecordCommand, now: Instant) {
        match command {
            RecordCommand::ComputerSound => {
                self.filming.ask.computer_sound = !self.filming.ask.computer_sound;
            }
            RecordCommand::Microphone => {
                self.filming.ask.microphone = !self.filming.ask.microphone;
            }
            RecordCommand::Begin => self.filming.begin(now),
            RecordCommand::Cancel => self.filming.cancel(),
            RecordCommand::Stop => self.filming.stop(),
            RecordCommand::Close => self.panel.close(),
            RecordCommand::Play | RecordCommand::ShowFolder | RecordCommand::Delete => {
                self.use_video(command);
            }
        }
    }

    fn use_video(&mut self, command: RecordCommand) {
        let State::Done(recorded) = self.filming.state() else {
            return;
        };
        let file = &recorded.file;
        // It is an ordinary file, and people may have done something with it already.
        let done = match command {
            _ if !file.is_file() => Err(words::FILE_GONE),
            RecordCommand::Play => shell::open_file(file).map_err(|_| words::NOT_OPENED),
            RecordCommand::ShowFolder => shell::show_in_folder(file).map_err(|_| words::NOT_OPENED),
            _ => {
                if self.bin.is_none() {
                    self.bin = Some(shell::put_into_bin(file, self.waker));
                }
                Ok(())
            }
        };
        self.note = done.err();
        self.left = STAYS;
    }

    /// Whether the video has just gone into the bin.
    fn hear_bin(&mut self) -> bool {
        let Some(bin) = &self.bin else {
            return false;
        };
        let is_deleted = match bin.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => false,
            Ok(is_deleted) => is_deleted,
        };
        self.bin = None;
        self.is_deleted = is_deleted;
        if is_deleted {
            self.left = STAYS_DELETED;
        } else {
            self.note = Some(words::NOT_DELETED);
        }
        is_deleted
    }

    /// Esc, or Windows wants the panel gone.
    fn leave(&mut self) {
        match self.filming.state() {
            State::Done(_) => self.panel.close(),
            State::Ready(_) => self.filming.cancel(),
            _ => self.filming.stop(),
        }
    }

    fn count_down(&mut self, now: Instant) -> Next {
        if let Some(since) = self.running {
            let gone = now.saturating_duration_since(since);
            self.left = self.left.saturating_sub(gone);
        }
        let is_held = self.panel.is_pointed() || self.panel.is_active() || self.bin.is_some();
        let rests = is_held || self.panel.is_closing();
        self.running = (!rests).then_some(now);
        if rests {
            return Next::Wait;
        }
        if self.left.is_zero() {
            self.panel.close();
            return Next::Frame;
        }
        Next::WaitFor(self.left)
    }

    fn stage(&self, now: Instant) -> Stage {
        match self.filming.state() {
            State::Ready(trouble) => Stage::Ready(trouble.map(what_to_do)),
            State::Counting(_, left) => Stage::Counting(*left),
            State::Starting(_) => Stage::Starting,
            State::Rolling(_, since) => {
                Stage::Rolling(now.saturating_duration_since(*since).as_secs())
            }
            State::Saving(_) => Stage::Saving,
            State::GivingUp(_) => Stage::GivingUp,
            State::Done(_) if self.is_deleted => Stage::Deleted,
            State::Done(recorded) => Stage::Done {
                seconds: (recorded.length.as_secs_f64().round() as u64).max(1),
                note: self.note.or(what_to_know(recorded)),
                is_copied: self.is_copied,
            },
            State::Over => self.panel.view.stage.clone(),
        }
    }

    /// Brings the windows in line with what is going on.
    fn show(&mut self, now: Instant) {
        match self.filming.state() {
            State::Saving(_) | State::Done(_) | State::Over => self.ring = None,
            // Nobody records a place that they do not see. A frame that cannot be drawn now is tried
            // again at the next turn.
            State::Ready(_) if self.ring.is_none() => {
                let Part {
                    area,
                    screen,
                    scale,
                } = self.part;
                self.ring = AreaRing::around(area, screen, scale).ok();
            }
            _ => {}
        }
        // After trouble people may be typing somewhere else already.
        let is_fresh = matches!(self.filming.state(), State::Ready(None));
        let wants_keys = is_fresh && !self.others_need_keys;
        if wants_keys != self.has_keys {
            self.has_keys = wants_keys;
            self.panel.borrow_keys(wants_keys);
        }
        let stage = self.stage(now);
        if self.panel.view.stage == stage {
            return;
        }
        let is_another = |a: &Stage, b| std::mem::discriminant(a) != std::mem::discriminant(b);
        if is_another(&stage, &self.panel.view.stage) {
            self.deaf_until = now + double_click_time();
        }
        let before = self.panel.place();
        self.panel.view.stage = stage;
        let after = self.panel.place();
        // A failed redraw leaves the old look, and the panel tries again by itself.
        if after.size() != before.size() {
            let middle = before.middle().x - after.w / 2;
            let place = domain::geometry::PxRect { x: middle, ..after };
            let free = work_area(before.middle()).map_or(place, |(free, _)| free);
            let _ = self.panel.reshape(place.kept_in(free).origin());
        }
        let _ = self.panel.refresh();
    }

    fn move_switches(&mut self, now: Instant) -> Next {
        let sound = self.sound();
        let view = &mut self.panel.view;
        view.computer_sound.turn(sound.computer);
        view.microphone.turn(sound.microphone);
        // Both, one after the other: neither may wait for the other one to end.
        let moved = [
            view.computer_sound.step(now, self.calm),
            view.microphone.step(now, self.calm),
        ];
        if !moved.contains(&true) {
            return Next::Wait;
        }
        let _ = self.panel.refresh();
        Next::Frame
    }
}

fn what_to_do(trouble: Trouble) -> &'static str {
    match trouble {
        Trouble::NoEncoder => words::NO_ENCODER,
        Trouble::NoMicrophone => words::NO_MICROPHONE,
        Trouble::NoRoom => words::NO_ROOM,
        Trouble::CannotWrite => words::CANNOT_WRITE,
        Trouble::ScreenGone => words::SCREEN_GONE,
        Trouble::Other => words::OTHER,
    }
}

fn what_to_know(recorded: &Recorded) -> Option<&'static str> {
    match recorded.why {
        Why::Stopped => recorded.lost_sound.then_some(words::LOST_SOUND),
        Why::TooLong => Some(words::TOO_LONG),
        Why::TooLarge => Some(words::TOO_LARGE),
        Why::DiskFull => Some(words::DISK_FULL),
        Why::ScreenChanged => Some(words::SCREEN_CHANGED),
        Why::Faltered => Some(words::FALTERED),
    }
}

#[cfg(test)]
mod tests;

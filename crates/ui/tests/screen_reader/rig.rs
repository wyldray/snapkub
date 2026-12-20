//! The side of the app: a panel on the hidden stage, and a loop as the app has it. A client lives on
//! a thread of its own and talks to the panel either as any client does or through a `Remote`.

use std::{
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use application::ports::{PortError, Screen, ScreenSource};
use domain::{
    geometry::{PxPoint, PxRect, Scale},
    picture::Picture,
};
use platform::{
    event_loop::{self, Next},
    preferences::Preferences,
    screens::Desk,
    stage::Stage,
};
use ui::{
    inbox::{Cursor, Inbox},
    kit::Kit,
    layer::{Layer, Nature},
    painter::Workshop,
    panel::{Panel, PanelEvent, Stand},
    voice::{Key, Role, Scene, Thing},
};

use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        WindowsAndMessaging::{PostThreadMessageW, WM_NULL},
    },
};

use crate::{Answer, PATIENCE, board::Board, client::Client};

/// Where the panel stands on the desk.
pub const CORNER: PxPoint = PxPoint::new(40, 30);

/// The same grey everywhere, so that nothing depends on what is on the desk.
struct Plain;

impl ScreenSource for Plain {
    fn screens(&self) -> Result<Vec<Screen>, PortError> {
        Desk.screens()
    }

    fn grab(&self, place: PxRect) -> Result<Picture, PortError> {
        let count = (place.w * place.h) as usize;
        Ok(Picture::new(place.size(), vec![0xffe0_e0e0; count])?)
    }
}

pub fn kit(calm: bool) -> Kit {
    Kit {
        workshop: Rc::new(Workshop::default()),
        source: Arc::new(Plain),
        preferences: Preferences {
            dark: false,
            calm,
            high_contrast: false,
        },
    }
}

/// As the app's manifest does it. Places would come out scaled otherwise.
pub fn see_real_pixels() {
    // SAFETY: takes a constant. It fails when an earlier test did it already.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Dropped from top to bottom.
pub struct Rig {
    /// `None` once it was closed.
    pub panel: Option<Panel<Board>>,
    /// What the panel told the app.
    pub events: Vec<PanelEvent<u32>>,
    pub kit: Kit,
    pub scale: Scale,
    /// The handle of the panel as a number, which may go to other threads.
    pub window: usize,
    /// For what a panel cannot show here: Windows makes no window of the hidden stage the active one.
    pub bare: Option<Bare>,
    stage: Stage,
}

/// A window without a panel. A test says itself what is on it.
pub struct Bare {
    layer: Layer,
    inbox: Rc<Inbox>,
}

impl Bare {
    pub fn new() -> Answer<Self> {
        let inbox = Rc::new(Inbox::new(Cursor::Arrow, false));
        let place = PxRect::new(600, 30, 100, 100);
        let layer = Layer::new(place, Nature::default(), None, inbox.clone())?;
        Ok(Self { layer, inbox })
    }

    pub fn window(&self) -> usize {
        self.layer.handle().0 as usize
    }

    /// Two buttons with these names, and which of them has the keyboard.
    pub fn show(&self, names: &[String], focus: Option<u32>) {
        let place = PxRect::new(600, 30, 100, 100);
        let thing = |(number, name): (u32, &String)| Thing {
            key: Key::Button(number),
            inside: None,
            role: Role::Button,
            name: name.clone(),
            hint: String::new(),
            shortcut: String::new(),
            place,
            is_seen: true,
            works: true,
            takes_keyboard: true,
            line: None,
        };
        let scene = Scene {
            title: "bare".to_owned(),
            place,
            things: (0..).zip(names).map(thing).collect(),
            focus: focus.map(Key::Button),
            is_active: focus.is_some(),
        };
        if let Some(voice) = self.inbox.voice() {
            voice.show(self.layer.handle(), scene, Vec::new());
        }
    }
}

type Job = Box<dyn FnOnce(&mut Rig) + Send>;

/// Lets the thread of a client do something to the panel.
pub struct Remote {
    jobs: Sender<Job>,
    home: Home,
}

/// The thread of the window, which sleeps until there is something to do.
#[derive(Clone, Copy)]
struct Home(u32);

impl Home {
    fn wake(self) {
        // SAFETY: the message says nothing. A thread that has ended only makes the call fail.
        let _ = unsafe { PostThreadMessageW(self.0, WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.home.wake();
    }
}

impl Remote {
    /// Does it on the thread of the window, after everything that was asked before, and comes back
    /// once the panel shows the result.
    pub fn on_rig<T: Send + 'static>(
        &self,
        act: impl FnOnce(&mut Rig) -> T + Send + 'static,
    ) -> Answer<T> {
        let answer = self.start(act)?.recv_timeout(PATIENCE);
        Ok(answer.map_err(|_| "the panel is stuck")?)
    }

    /// As `on_rig`, without waiting for it.
    pub fn start<T: Send + 'static>(
        &self,
        act: impl FnOnce(&mut Rig) -> T + Send + 'static,
    ) -> Answer<Receiver<T>> {
        let (tell, told) = channel();
        let job: Job = Box::new(move |rig| {
            let answer = act(rig);
            rig.turn();
            let _ = tell.send(answer);
        });
        let sent = self.jobs.send(job);
        sent.map_err(|_| "the panel's thread has ended")?;
        self.home.wake();
        Ok(told)
    }

    pub fn on_board<T: Send + 'static>(
        &self,
        act: impl FnOnce(&mut Board) -> T + Send + 'static,
    ) -> Answer<T> {
        let changed = self.on_rig(move |rig| {
            let panel = rig.panel.as_mut()?;
            let answer = act(&mut panel.view);
            panel.refresh().ok().map(|()| answer)
        })?;
        changed.ok_or_else(|| "there is no panel".into())
    }

    /// What the panel told the app since the last call.
    pub fn events(&self) -> Answer<Vec<PanelEvent<u32>>> {
        // Whatever was posted before this is in the queue already.
        self.on_rig(|rig| {
            rig.turn();
            std::mem::take(&mut rig.events)
        })
    }

    pub fn close(&self) -> Answer<()> {
        self.on_rig(|rig| rig.panel = None)
    }
}

impl Rig {
    pub fn new(scale: Scale) -> Answer<Self> {
        see_real_pixels();
        Ok(Self {
            panel: None,
            events: Vec::new(),
            kit: kit(true),
            scale,
            window: 0,
            bare: None,
            stage: Stage::enter()?,
        })
    }

    /// With a board on the stage.
    pub fn open(scale: Scale) -> Answer<Self> {
        let mut rig = Self::new(scale)?;
        rig.show(Board::new())?;
        Ok(rig)
    }

    pub fn show(&mut self, board: Board) -> Answer<()> {
        let stand = Stand::new(CORNER, self.scale);
        // Two at the same place could not be told apart.
        self.panel = None;
        let panel = Panel::open(board, self.kit.clone(), stand)?;
        let place = panel.place();
        self.panel = Some(panel);
        let window = self.stage.standing_at(place);
        self.window = window.ok_or("the panel has no window")?.number();
        Ok(())
    }

    fn turn(&mut self) -> Next {
        let Some(panel) = &mut self.panel else {
            return Next::Wait;
        };
        self.events.extend(panel.events());
        panel.tick(Instant::now()).unwrap_or(Next::Wait)
    }

    /// Runs as the app does while a client goes on on a thread of its own.
    pub fn meet<T: Send>(
        &mut self,
        act: impl FnOnce(&Client, &Remote) -> Answer<T> + Send,
    ) -> Answer<T> {
        self.run_beside(|remote| act(&Client::new()?, remote))
    }

    /// As `meet`, without anybody who listens.
    pub fn run_beside<T: Send>(
        &mut self,
        act: impl FnOnce(&Remote) -> Answer<T> + Send,
    ) -> Answer<T> {
        let (send, jobs) = channel();
        // SAFETY: takes no arguments.
        let home = Home(unsafe { GetCurrentThreadId() });
        std::thread::scope(|scope| {
            let other = scope.spawn(move || {
                Stage::visit()?;
                act(&Remote { jobs: send, home })
            });
            self.run(&jobs, home, || other.is_finished());
            let gone = |_| Err("the other thread panicked".into());
            other.join().unwrap_or_else(gone)
        })
    }

    fn run(&mut self, jobs: &Receiver<Job>, home: Home, is_over: impl Fn() -> bool) {
        let mut due: Vec<Job> = Vec::new();
        event_loop::run(|| {
            // They came before the queue was emptied, so what was posted before them is done.
            for job in due.drain(..) {
                job(self);
            }
            let next = self.turn();
            due.extend(jobs.try_iter());
            if !due.is_empty() {
                // At once, but not before the queue is empty again.
                home.wake();
            } else if is_over() {
                return Next::Quit;
            }
            // The end of the other thread comes without a word.
            next.sooner(Next::WaitFor(Duration::from_millis(5)))
        });
    }
}

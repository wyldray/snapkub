//! Shows a web page as a phone, a tablet or a desktop does, and captures all of it.
//!
//! The page is in a window of the browser that comes with Windows, which is a program of its own with
//! memory of its own. All of that is gone when the window closes. The app steers it through a pipe and never
//! goes online itself. Cookies and sign-ins stay in a folder of the app, apart from the browser that people
//! use every day, so that nobody has to sign in again for each page.

mod driver;
mod edge;
mod pane;
mod queue;
mod stitch;
mod wire;

use std::{
    fmt, fs,
    io::BufReader,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    thread,
    time::{Duration, Instant},
};

use application::ports::PortError;
use domain::{
    geometry::{PxRect, PxSize},
    web::{Address, Device, Trouble, View},
};

pub use self::pane::Pane;
use self::{
    driver::{Driver, Heard, Order},
    edge::Edge,
    queue::Queue,
};
use crate::{error::told, host::Waker, install, settings_store};

/// The folder of the browser's things, in the folder of the app's settings.
pub const FOLDER: &str = "Web";

/// Until the browser has written down what it keeps.
const ENDING: Duration = Duration::from_secs(8);
/// How long the app waits at its end for the browser to hear of it.
const PARTING: Duration = Duration::from_millis(500);

/// How often to look whether the browser of an earlier run is gone.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// What a new profile begins with: no offer to translate a page, no page of welcome, and no list of the pages
/// that people were on.
const FIRST_SETTINGS: &str = r#"{"translate":{"enabled":false},"browser":{"has_seen_welcome_page":true},"history":{"saving_disabled":true}}"#;
/// Every browser keeps this file open as long as it uses the folder, and it goes with the browser.
const IN_USE: &str = "lockfile";

/// Opens web windows.
pub struct Browser {
    waker: Waker,
    folder: PathBuf,
    /// Only one browser at a time uses the folder. A second one would hand its page over to the first and end.
    queue: Queue,
}

/// One web window. It closes when this is dropped.
pub struct Visit {
    orders: Sender<Heard>,
    news: Receiver<News>,
    /// Hears when the browser knows that it has to end.
    parting: Receiver<()>,
    is_over: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The window of this process is there and waits for `show`, and then for `go`.
    Ready {
        process: u32,
    },
    /// The page is there, although it may still be loading.
    Opened,
    /// Whether others can listen to what goes to the page and back. It comes whenever that changes, also after
    /// a click on a link.
    Connected {
        is_unsafe: bool,
    },
    /// There is no page. The window is empty and waits for another address.
    Failed(Trouble),
    /// The number of the picture that is made now, from one on.
    Capturing {
        device: Device,
        number: usize,
        of: usize,
    },
    /// All that people wanted, but for the devices where it did not work.
    Captured(Vec<Shot>),
    NoCapture(Trouble),
    /// People stopped it, and everything is as it was.
    Cancelled,
    /// The last news: the window is gone, and if it never came, this is why.
    Closed(Option<Trouble>),
}

/// The picture of a whole page.
#[derive(Clone, PartialEq, Eq)]
pub struct Shot {
    pub device: Device,
    pub png: Vec<u8>,
    pub size: PxSize,
    /// How many dots make an inch of the page.
    pub dpi: u32,
    /// The page goes on below that.
    pub is_cut: bool,
}

impl fmt::Debug for Shot {
    /// Never prints what is on the page.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shot")
            .field("device", &self.device)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Browser {
    /// `waker` is told when there is news.
    pub fn new(waker: Waker) -> Self {
        Self::keeping_in(waker, settings_store::profile_folder().join(FOLDER))
    }

    /// The browser keeps its things in `folder`, which is made if it is not there.
    pub fn keeping_in(waker: Waker, folder: PathBuf) -> Self {
        Self {
            waker,
            folder,
            queue: Queue::default(),
        }
    }

    /// Returns at once. The first news tells whether it works. `window` says about where the window comes
    /// up, in units of the main screen.
    pub fn open(&self, window: PxRect) -> Result<Visit, PortError> {
        let (orders, heard) = channel();
        let (tell, news) = channel();
        let (part, parting) = channel();
        let (waker, folder) = (self.waker, self.folder.clone());
        let (place, to_driver) = (self.queue.join(), orders.clone());
        let tell = move |news| {
            // Nobody hears it when the window was given up.
            let _ = tell.send(news);
            waker.wake();
        };
        let drive = move || {
            place.wait();
            wait_until_free(&folder);
            // The browser before this one took its time, and people have changed their mind.
            if heard
                .try_iter()
                .any(|heard| matches!(heard, Heard::Order(Order::Close)))
            {
                return tell(News::Closed(None));
            }
            drive(&folder, window, (to_driver, heard), tell, part);
        };
        let started = thread::Builder::new().name("web".to_owned()).spawn(drive);
        told("start a thread", started)?;
        Ok(Visit {
            orders,
            news,
            parting,
            is_over: false,
        })
    }

    /// Whether the browser keeps anything, such as cookies.
    pub fn keeps_something(&self) -> bool {
        self.folder.is_dir()
    }

    /// Deletes all that the browser keeps, as soon as no window is open. The answer comes later, and the
    /// waker tells when.
    pub fn forget(&self) -> Receiver<bool> {
        let (tell, answer) = channel();
        let (waker, folder, place) = (self.waker, self.folder.clone(), self.queue.join());
        thread::spawn(move || {
            place.wait();
            wait_until_free(&folder);
            let _ = tell.send(forget(&folder).is_ok());
            waker.wake();
        });
        answer
    }
}

/// The browser that an earlier run of the app left to end by itself may still be there.
fn wait_until_free(folder: &Path) {
    let (file, since) = (folder.join(IN_USE), Instant::now());
    while fs::symlink_metadata(&file).is_ok() && since.elapsed() < ENDING {
        thread::sleep(LOOK_AGAIN);
    }
}

/// Something else lies where the browser would keep its things. Behind a link nothing could ever be deleted.
fn is_blocked(folder: &Path) -> bool {
    fs::symlink_metadata(folder).is_ok_and(|found| !found.is_dir())
}

/// Deletes the folder with all that is in it. A link in its place is not followed, and neither are links
/// inside of it.
pub(crate) fn forget(folder: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(folder) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(folder),
        // It is not ours.
        Ok(_) => Err(std::io::ErrorKind::NotADirectory.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

impl Visit {
    /// What has happened since the last time.
    pub fn news(&mut self) -> Option<News> {
        if self.is_over {
            return None;
        }
        let news = match self.news.try_recv() {
            Ok(news) => news,
            Err(TryRecvError::Empty) => return None,
            // The thread ended without a word.
            Err(TryRecvError::Disconnected) => News::Closed(Some(Trouble::Other)),
        };
        self.is_over = matches!(news, News::Closed(_));
        Some(news)
    }

    /// Lays the page out as on this device. During a capture it waits for the end of that.
    pub fn show(&self, device: Device, view: View) {
        self.order(Order::Show(device, view));
    }

    /// Opens a page. The news is `Opened`, `Failed` or `Cancelled`.
    pub fn go(&self, address: Address) {
        self.order(Order::Go(address));
    }

    pub fn reload(&self) {
        self.order(Order::Reload);
    }

    /// Captures the page as each of these devices shows it. The last news of that is `Captured`,
    /// `NoCapture` or `Cancelled`.
    pub fn capture(&self, devices: &[Device]) {
        self.order(Order::Capture(devices.to_vec()));
    }

    /// Stops the capture, or the way to a page.
    pub fn cancel(&self) {
        self.order(Order::Cancel);
    }

    /// Closes the window. `Closed` comes when the browser has ended.
    pub fn close(&self) {
        self.order(Order::Close);
    }

    fn order(&self, order: Order) {
        // Fails only when the window is gone, and then there is news soon.
        let _ = self.orders.send(Heard::Order(order));
    }
}

impl Drop for Visit {
    /// The app may end right after this, and the browser has to know before.
    fn drop(&mut self) {
        if !self.is_over {
            self.close();
            let _ = self.parting.recv_timeout(PARTING);
        }
    }
}

/// The life of one window, on a thread of its own.
fn drive(
    folder: &Path,
    window: PxRect,
    (to_us, heard): (Sender<Heard>, Receiver<Heard>),
    mut tell: impl FnMut(News),
    part: Sender<()>,
) {
    let Some(program) = edge::find() else {
        return tell(News::Closed(Some(Trouble::NoBrowser)));
    };
    if is_blocked(folder) {
        return tell(News::Closed(Some(Trouble::Other)));
    }
    prepare(folder);
    let Ok((edge, ends)) = Edge::start(&program, folder, window) else {
        return tell(News::Closed(Some(why())));
    };
    // It ends when the browser does, or when nobody hears it any more.
    let listener = thread::Builder::new().name("web pipe".to_owned());
    let listener = listener.spawn(move || {
        let from = BufReader::with_capacity(64 * 1024, ends.from);
        wire::listen(from, wire::LONGEST_MESSAGE, |message| {
            to_us.send(Heard::Message(message)).is_ok()
        });
        let _ = to_us.send(Heard::Gone);
    });
    let mut driver = Driver::new(ends.to, heard, &mut tell);
    let was_there = listener.is_ok() && driver.run(edge.id);
    driver.close();
    edge.let_go();
    let _ = part.send(());
    let has_ended = edge.has_ended(ENDING);
    // Whatever is left of it now has nothing to write down.
    edge.end();
    if !has_ended {
        edge.has_ended(ENDING);
    }
    tell(News::Closed((!was_there).then(why)));
}

/// Why the browser does not do what we want.
fn why() -> Trouble {
    if edge::is_forbidden() {
        Trouble::Forbidden
    } else if install::is_raised() {
        // It starts itself once more without those rights, and that one does not know our pipe.
        Trouble::TooManyRights
    } else {
        Trouble::Other
    }
}

/// Settings that a new profile begins with. Without them the page still works.
fn prepare(folder: &Path) {
    let inside = folder.join("Default");
    let file = inside.join("Preferences");
    if !file.exists() {
        let _ = fs::create_dir_all(&inside).and_then(|()| fs::write(file, FIRST_SETTINGS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::set_store::random;

    #[test]
    fn the_browser_keeps_nothing_behind_a_link_and_waits_for_the_last_one() {
        let base = std::env::temp_dir().join(format!("snapkub web {:032x}", random().unwrap()));
        assert!(!is_blocked(&base.join("Web")));
        fs::create_dir_all(&base).unwrap();
        assert!(!is_blocked(&base));
        let file = base.join(IN_USE);
        fs::write(&file, b"").unwrap();
        assert!(is_blocked(&file));
        let gone = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            fs::remove_file(file).unwrap();
        });
        let since = Instant::now();
        wait_until_free(&base);
        assert!(since.elapsed() >= Duration::from_millis(200));
        gone.join().unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn all_that_the_browser_keeps_is_deleted_but_nothing_behind_a_link() {
        let base = std::env::temp_dir().join(format!("snapkub web {:032x}", random().unwrap()));
        let (ours, other) = (base.join("Web"), base.join("other"));
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("kept.txt"), b"x").unwrap();
        prepare(&ours);
        assert!(ours.join("Default").join("Preferences").is_file());
        let link = |link: &Path| {
            let mut command = std::process::Command::new("cmd.exe");
            command.args(["/c", "mklink", "/J"]).arg(link).arg(&other);
            assert!(command.output().unwrap().status.success());
        };
        link(&ours.join("link"));
        assert!(forget(&ours).is_ok());
        assert!(!ours.exists() && other.join("kept.txt").exists());
        // There is nothing more to delete, which is as good.
        assert!(forget(&ours).is_ok());
        link(&ours);
        assert!(forget(&ours).is_err());
        assert!(other.join("kept.txt").exists());
        fs::remove_dir(&ours).unwrap();
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn settings_that_are_there_already_stay() {
        let folder = std::env::temp_dir().join(format!("snapkub web {:032x}", random().unwrap()));
        prepare(&folder);
        let file = folder.join("Default").join("Preferences");
        fs::write(&file, b"{}").unwrap();
        prepare(&folder);
        assert_eq!(fs::read(&file).unwrap(), b"{}");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_picture_never_prints_what_is_on_the_page() {
        let shot = Shot {
            device: Device::Phone,
            png: b"secret".to_vec(),
            size: PxSize::new(1, 2),
            dpi: 96,
            is_cut: false,
        };
        let shown = format!("{:?}", News::Captured(vec![shot]));
        assert!(!shown.contains("115") && !shown.contains("png"), "{shown}");
    }
}

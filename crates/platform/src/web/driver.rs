//! Steers the browser: one thread asks it for one thing after the other, and hears in between what people
//! want next.
//!
//! What the browser says about a page can be anything, because the page has a say in it. It is only ever
//! compared, or bounded before it is used, and none of it is written down anywhere.

use std::{
    collections::VecDeque,
    io::Write,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

use domain::{
    geometry::DipSize,
    web::{Address, Device, Trouble, View, course, is_unsafe},
};
use serde_json::{Value, json};

use super::{
    News, Shot,
    stitch::{Mismatch, stitched},
    wire::Message,
};

/// Until the browser answers at all. The first start of a new profile takes the longest.
const START: Duration = Duration::from_secs(30);
/// For what takes no time at all.
const SOON: Duration = Duration::from_secs(10);
/// Until a page answers. Browsers wait much longer, but people do not.
const PAGE: Duration = Duration::from_secs(30);
/// A capture does not wait longer than this for a page that is still loading.
const LOADING: Duration = Duration::from_secs(8);
/// For looking through the page once. The script itself ends long before.
const WALK: Duration = Duration::from_secs(12);
/// One strip. A large one takes two seconds on a slow computer.
const STRIP: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_millis(50);

/// What the window shows as long as there is no page.
const NOTHING: &str =
    "data:text/html,<title>SnapKub</title><meta name=color-scheme content='light dark'>";

/// Where people are on the page.
const POSITION: &str = "globalThis.isOver = false; [scrollX, scrollY]";

/// Scrolls through the page once, because many pages load their pictures only when somebody comes near them,
/// waits a little for those, and ends at the top.
const WALK_THROUGH: &str = "(async () => {
const rest = ms => new Promise(done => setTimeout(done, ms));
const to = y => globalThis.isOver || scrollTo({ left: 0, top: y, behavior: 'instant' });
const page = document.scrollingElement || document.documentElement;
const end = performance.now() + 2500;
for (let y = 0; y < Math.min(page.scrollHeight, 30000) && performance.now() < end; y += innerHeight) {
to(y); await rest(60); }
to(0);
const late = [...document.images].filter(image => !image.complete).slice(0, 500);
const come = late.map(image => new Promise(done => {
image.addEventListener('load', done, { once: true });
image.addEventListener('error', done, { once: true }); }));
await Promise.race([Promise.all([...come, document.fonts.ready]), rest(3000)]);
await rest(150); })()";

/// What the thread hears.
pub(super) enum Heard {
    Message(Message),
    Order(Order),
    /// The browser says no more.
    Gone,
}

/// What people want.
pub(super) enum Order {
    Show(Device, View),
    Go(Address),
    Reload,
    Capture(Vec<Device>),
    /// Stops the capture or the way to a page.
    Cancel,
    Close,
}

/// Why something was not done.
#[derive(Debug, PartialEq, Eq)]
enum Stop {
    /// The browser is gone, or has to go.
    Over,
    Cancelled,
    Late,
    Refused,
}

impl From<Mismatch> for Stop {
    fn from(_: Mismatch) -> Self {
        Self::Refused
    }
}

/// A place on a page, and the world of ours there that knows it.
#[derive(Clone, Copy)]
struct Place {
    world: u64,
    left: f64,
    top: f64,
}

pub(super) struct Driver<W, T> {
    to: W,
    heard: Receiver<Heard>,
    tell: T,
    last: u64,
    /// A picture that the browser has not handed over yet, and how long to wait for that at most.
    drawing: Option<(u64, Instant)>,
    /// The page that we steer, as the browser calls it.
    session: Option<String>,
    waiting: VecDeque<Order>,
    /// People want the window closed.
    is_unwanted: bool,
    /// Something is going on that people can stop.
    can_stop: bool,
    is_loaded: bool,
    /// Of the page that people are on. Nothing if the browser has said something that makes no sense.
    address: Option<String>,
    /// People went on although nobody vouches for the other computer.
    has_bad_certificate: bool,
    /// They could at some time since the window came up.
    was_unsafe: bool,
    /// Others can listen to the connection to the page.
    is_unsafe: bool,
    shown: Option<(Device, View)>,
    /// What the page takes itself to be on. That takes several calls, and mostly stays the same.
    posing_as: Option<Device>,
    /// The number that browsers of this version tell pages.
    version: String,
}

impl<W: Write, T: FnMut(News)> Driver<W, T> {
    /// `tell` hears the news.
    pub fn new(to: W, heard: Receiver<Heard>, tell: T) -> Self {
        Self {
            to,
            heard,
            tell,
            last: 0,
            drawing: None,
            session: None,
            waiting: VecDeque::new(),
            is_unwanted: false,
            can_stop: false,
            is_loaded: true,
            address: Some(String::new()),
            has_bad_certificate: false,
            was_unsafe: false,
            is_unsafe: false,
            shown: None,
            posing_as: None,
            version: String::new(),
        }
    }

    /// Follows orders until people close the window or want it closed. `false` when the browser never
    /// became ready.
    pub fn run(&mut self, process: u32) -> bool {
        if self.connect().is_err() {
            return self.is_unwanted;
        }
        (self.tell)(News::Ready { process });
        while let Ok(order) = self.next_order() {
            if self.follow(order) == Err(Stop::Over) {
                break;
            }
        }
        true
    }

    /// Asks the browser to end, as if people had closed all of its windows. It ends sooner when the pipe that
    /// it listens to is gone as well.
    pub fn close(mut self) {
        self.session = None;
        let _ = self.send("Browser.close", &json!({}));
    }

    fn next_order(&mut self) -> Result<Order, Stop> {
        loop {
            if let Some(order) = self.waiting.pop_front() {
                return Ok(order);
            }
            self.hear(None)?;
        }
    }

    fn follow(&mut self, order: Order) -> Result<(), Stop> {
        match order {
            Order::Show(device, view) => {
                self.shown = Some((device, view));
                only_if_over(self.show(device, view))
            }
            Order::Go(address) => self.go(address),
            Order::Reload => {
                self.is_loaded = false;
                only_if_over(self.call("Page.reload", json!({}), SOON).map(drop))
            }
            Order::Capture(devices) => self.capture(&devices),
            Order::Cancel => Ok(()),
            Order::Close => Err(Stop::Over),
        }
    }

    // The conversation

    fn send(&mut self, method: &str, what: &Value) -> Result<u64, Stop> {
        self.last += 1;
        let mut message = json!({ "id": self.last, "method": method, "params": what });
        if let (Some(session), Some(parts)) = (&self.session, message.as_object_mut()) {
            parts.insert("sessionId".to_owned(), json!(session));
        }
        let mut text = message.to_string().into_bytes();
        text.push(0);
        let sent = self.to.write_all(&text).and_then(|()| self.to.flush());
        sent.map(|()| self.last).map_err(|_| Stop::Over)
    }

    /// Asks for something and waits for the answer.
    fn call(&mut self, method: &str, what: Value, patience: Duration) -> Result<Message, Stop> {
        let id = self.send(method, &what)?;
        self.answer(id, patience)
    }

    fn answer(&mut self, id: u64, patience: Duration) -> Result<Message, Stop> {
        let end = Instant::now() + patience;
        loop {
            // An answer to an earlier question comes too late.
            if let Some(answer) = self.hear(Some(end))?.filter(|m| m.id == Some(id)) {
                return if answer.is_refusal() {
                    Err(Stop::Refused)
                } else {
                    Ok(answer)
                };
            }
        }
    }

    /// Whatever comes next, until `end`. Only answers are handed on.
    fn hear(&mut self, end: Option<Instant>) -> Result<Option<Message>, Stop> {
        let heard = match end {
            None => self.heard.recv().map_err(|_| Stop::Over)?,
            Some(end) => {
                let left = end.saturating_duration_since(Instant::now());
                self.heard.recv_timeout(left).map_err(|e| match e {
                    RecvTimeoutError::Timeout => Stop::Late,
                    RecvTimeoutError::Disconnected => Stop::Over,
                })?
            }
        };
        match heard {
            Heard::Gone => Err(Stop::Over),
            Heard::Order(Order::Close) => {
                self.is_unwanted = true;
                Err(Stop::Over)
            }
            Heard::Order(Order::Cancel) => {
                let before = self.waiting.len();
                let is_long = |order: &Order| matches!(order, Order::Go(_) | Order::Capture(_));
                self.waiting.retain(|order| !is_long(order));
                if self.can_stop {
                    return Err(Stop::Cancelled);
                }
                // It had not even begun.
                if self.waiting.len() < before {
                    (self.tell)(News::Cancelled);
                }
                Ok(None)
            }
            Heard::Order(order) => {
                self.waiting.push_back(order);
                Ok(None)
            }
            Heard::Message(message) if message.id.is_some() => {
                let is_it = |(id, _): &mut (u64, Instant)| message.id == Some(*id);
                self.drawing.take_if(is_it);
                Ok(Some(message))
            }
            Heard::Message(message) => self.note(&message).map(|()| None),
        }
    }

    fn note(&mut self, message: &Message) -> Result<(), Stop> {
        match message.event.as_deref() {
            Some("Page.loadEventFired") if message.session == self.session => {
                self.is_loaded = true;
                Ok(())
            }
            Some("Page.frameNavigated") if message.session == self.session => {
                self.look_at(message);
                Ok(())
            }
            Some("Security.visibleSecurityStateChanged") if message.session == self.session => {
                let state = message.word(&["visibleSecurityState", "securityState"]);
                self.has_bad_certificate = state.is_none_or(|state| state == "insecure-broken");
                self.judge();
                Ok(())
            }
            // People have closed the window. The browser may well stay without one.
            Some("Target.detachedFromTarget")
                if self.session.is_some() && message.word(&["sessionId"]) == self.session =>
            {
                Err(Stop::Over)
            }
            _ => Ok(()),
        }
    }

    /// The page has changed, or a part of it. A part can have a name that nobody can read, and must not be
    /// taken for the page because of that.
    fn look_at(&mut self, message: &Message) {
        let frame = message.parts_of("frame").unwrap_or_default();
        if frame.contains_key("parentId") {
            return;
        }
        let address = frame.get("url").map(|part| part.get());
        self.address = address.and_then(|part| serde_json::from_str(part).ok());
        self.judge();
    }

    /// Says when it changes whether others can listen. What nobody understands counts as unsafe.
    fn judge(&mut self) {
        let address = self.address.as_ref();
        // A page can fill another one of its own making, and go there. The browser says nothing about the
        // certificate then, and nobody can tell which page it was.
        let is_made = address.is_some_and(|address| {
            let made = ["blob:", "filesystem:", "about:"];
            made.iter().any(|made| address.starts_with(made))
        });
        let is_unsafe = address.is_none_or(|address| is_unsafe(address, self.has_bad_certificate))
            || (is_made && self.was_unsafe);
        self.was_unsafe |= is_unsafe;
        if is_unsafe != self.is_unsafe {
            self.is_unsafe = is_unsafe;
            (self.tell)(News::Connected { is_unsafe });
        }
    }

    fn wait(&mut self, time: Duration) -> Result<(), Stop> {
        let end = Instant::now() + time;
        loop {
            match self.hear(Some(end)) {
                Ok(_) => {}
                Err(Stop::Late) => return Ok(()),
                Err(stop) => return Err(stop),
            }
        }
    }

    // The page

    fn connect(&mut self) -> Result<(), Stop> {
        let end = Instant::now() + START;
        let answer = self.call("Browser.getVersion", json!({}), START)?;
        self.version = answer
            .word(&["product"])
            .map_or_else(String::new, |p| major(&p));
        let target = loop {
            let answer = self.call("Target.getTargets", json!({}), SOON)?;
            if let Some(target) = answer.value(&["targetInfos"]).as_ref().and_then(first_page) {
                break target;
            }
            if Instant::now() > end {
                return Err(Stop::Late);
            }
            self.wait(RETRY)?;
        };
        let what = json!({ "targetId": target, "flatten": true });
        let answer = self.call("Target.attachToTarget", what, SOON)?;
        self.session = Some(answer.word(&["sessionId"]).ok_or(Stop::Refused)?);
        self.call("Page.enable", json!({}), SOON)?;
        // It tells about certificates. The address alone tells the rest.
        only_if_over(self.call("Security.enable", json!({}), SOON).map(drop))?;
        // A page that was opened ahead of time comes with a session of its own, and we would lose sight of it.
        let what = json!({ "isAllowed": false });
        only_if_over(
            self.call("Page.setPrerenderingAllowed", what, SOON)
                .map(drop),
        )?;
        // They would take their width from the page.
        let what = json!({ "hidden": true });
        only_if_over(
            self.call("Emulation.setScrollbarsHidden", what, SOON)
                .map(drop),
        )
    }

    /// Lays the page out as on this device.
    fn show(&mut self, device: Device, view: View) -> Result<(), Stop> {
        self.finish_drawing()?;
        let (screen, is_wide) = (view.screen, view.screen.w > view.screen.h);
        let what = json!({
            "width": screen.w,
            "height": screen.h,
            "screenWidth": screen.w,
            "screenHeight": screen.h,
            "deviceScaleFactor": device.density(),
            "mobile": device.has_touch(),
            "scale": view.zoom,
            "screenOrientation": {
                "type": if is_wide { "landscapePrimary" } else { "portraitPrimary" },
                "angle": 0,
            },
        });
        // The browser gets all of it at once and does it in this order. So even if the page is too busy to
        // answer now, or people stop waiting for it, it is all of this device in the end.
        let mut asked = vec![self.send("Emulation.setDeviceMetricsOverride", &what)?];
        if self.posing_as != Some(device) {
            for (method, what) in pose(device, &self.version) {
                asked.push(self.send(method, &what)?);
            }
            self.posing_as = Some(device);
        }
        // The answers can come in any order.
        let end = Instant::now() + SOON;
        while !asked.is_empty() {
            let Some(answer) = self.hear(Some(end))? else {
                continue;
            };
            let before = asked.len();
            asked.retain(|id| answer.id != Some(*id));
            if asked.len() < before && answer.is_refusal() {
                self.posing_as = None;
                return Err(Stop::Refused);
            }
        }
        Ok(())
    }

    /// Waits until the browser has handed over the last picture. It goes on with that when nobody wants it any
    /// more, and gives the page the size back then that it had before, whatever came in between.
    fn finish_drawing(&mut self) -> Result<(), Stop> {
        while let Some((_, end)) = self.drawing {
            match self.hear(Some(end)) {
                Ok(_) => {}
                Err(Stop::Late) => self.drawing = None,
                Err(stop) => return Err(stop),
            }
        }
        Ok(())
    }

    fn go(&mut self, address: Address) -> Result<(), Stop> {
        self.can_stop = true;
        let reached = self.reach(&address);
        self.can_stop = false;
        let news = match reached {
            Ok(Reached::Page) => News::Opened,
            // Older pages have no safe connection, but it may also be somebody in between who wants to listen.
            Ok(Reached::Refused) if address.is_guess() => News::Failed(Trouble::NoSafeWay),
            Ok(Reached::Refused) => News::Failed(Trouble::NoAnswer),
            Ok(Reached::Nothing(trouble)) => News::Failed(trouble),
            Err(Stop::Over) => return Err(Stop::Over),
            Err(Stop::Cancelled) => News::Cancelled,
            Err(Stop::Late) => News::Failed(Trouble::NoAnswer),
            Err(Stop::Refused) => News::Failed(Trouble::NoPage),
        };
        if news != News::Opened {
            // The browser has words of its own for this, and they are hard to understand.
            only_if_over(self.call("Page.stopLoading", json!({}), SOON).map(drop))?;
            let nothing = json!({ "url": NOTHING });
            only_if_over(self.call("Page.navigate", nothing, SOON).map(drop))?;
        }
        (self.tell)(news);
        Ok(())
    }

    fn reach(&mut self, address: &Address) -> Result<Reached, Stop> {
        self.is_loaded = false;
        let what = json!({ "url": address.as_str() });
        let answer = self.call("Page.navigate", what, PAGE)?;
        let error = answer.word(&["errorText"]);
        Ok(error.map_or(Reached::Page, |error| Reached::of(&error)))
    }

    // The capture

    fn capture(&mut self, devices: &[Device]) -> Result<(), Stop> {
        let Some((device, view)) = self.shown else {
            (self.tell)(News::NoCapture(Trouble::NoPicture));
            return Ok(());
        };
        self.can_stop = true;
        let width = f64::from(view.zoom) * f64::from(device.size().w);
        let mut place = None;
        let shots = self.place().and_then(|found| {
            place = found;
            self.shots(devices, found.map(|place| place.world), width)
        });
        self.can_stop = false;
        match shots {
            Ok(shots) => {
                self.put_back(device, view, place)?;
                (self.tell)(News::Captured(shots));
                Ok(())
            }
            Err(Stop::Over) => Err(Stop::Over),
            // The page may be too busy to answer, and people should not have to wait for that.
            Err(stop) => {
                (self.tell)(match stop {
                    Stop::Cancelled => News::Cancelled,
                    _ => News::NoCapture(Trouble::NoPicture),
                });
                self.put_back(device, view, place)
            }
        }
    }

    /// The page is again as people looked at it.
    fn put_back(&mut self, device: Device, view: View, place: Option<Place>) -> Result<(), Stop> {
        only_if_over(self.show(device, view))?;
        place.map_or(Ok(()), |place| self.go_back(place))
    }

    /// The page on each of the devices, without those where that does not work. `width` is how wide the page is
    /// in the window, so that people see all of it meanwhile.
    fn shots(
        &mut self,
        devices: &[Device],
        world: Option<u64>,
        width: f64,
    ) -> Result<Vec<Shot>, Stop> {
        let end = Instant::now() + LOADING;
        while !self.is_loaded {
            match self.hear(Some(end)) {
                Ok(_) => {}
                // It is captured as far as it is there.
                Err(Stop::Late) => break,
                Err(stop) => return Err(stop),
            }
        }
        let mut shots = Vec::with_capacity(devices.len());
        for (index, device) in devices.iter().enumerate() {
            (self.tell)(News::Capturing {
                device: *device,
                number: index + 1,
                of: devices.len(),
            });
            let zoom = (width / f64::from(device.size().w)).clamp(0.05, 1.0) as f32;
            match self.shot(*device, world, zoom) {
                Ok(shot) => shots.push(shot),
                // It hangs. The others would take as long.
                Err(Stop::Late) if self.drawing.is_some() => break,
                Err(Stop::Late | Stop::Refused) => {}
                Err(stop) => return Err(stop),
            }
        }
        if shots.is_empty() {
            return Err(Stop::Refused);
        }
        Ok(shots)
    }

    fn shot(&mut self, device: Device, world: Option<u64>, zoom: f32) -> Result<Shot, Stop> {
        let view = View {
            zoom,
            screen: device.size(),
            room: DipSize::default(),
        };
        self.show(device, view)?;
        if let Some(world) = world {
            let what = json!({
                "expression": WALK_THROUGH,
                "contextId": world,
                "awaitPromise": true,
            });
            match self.call("Runtime.evaluate", what, WALK) {
                // Whatever kept the page from being looked through, there is still something to capture.
                Ok(_) | Err(Stop::Late | Stop::Refused) => {}
                Err(stop) => return Err(stop),
            }
        }
        self.picture(device)
    }

    /// Where people are on the page. Nothing if the page does not say.
    fn place(&mut self) -> Result<Option<Place>, Stop> {
        let found = self.own_world().and_then(|world| {
            let what = json!({
                "expression": POSITION,
                "contextId": world,
                "returnByValue": true,
            });
            let answer = self.call("Runtime.evaluate", what, SOON)?;
            let from = answer.value(&["result", "value"]);
            let at = |i: usize| {
                let at = from.as_ref().and_then(|from| from.get(i)?.as_f64());
                at.filter(|at| at.is_finite()).unwrap_or(0.0)
            };
            Ok(Place {
                world,
                left: at(0),
                top: at(1),
            })
        });
        match found {
            Ok(place) => Ok(Some(place)),
            Err(Stop::Late | Stop::Refused) => Ok(None),
            Err(stop) => Err(stop),
        }
    }

    fn go_back(&mut self, place: Place) -> Result<(), Stop> {
        let Place { world, left, top } = place;
        let what = json!({
            "expression": format!(
                "globalThis.isOver = true; scrollTo({{ left: {left}, top: {top}, behavior: 'instant' }})"
            ),
            "contextId": world,
        });
        only_if_over(self.call("Runtime.evaluate", what, SOON).map(drop))
    }

    /// A place for our scripts where nothing of the page can change what they do.
    fn own_world(&mut self) -> Result<u64, Stop> {
        let answer = self.call("Page.getFrameTree", json!({}), SOON)?;
        let frame = answer.word(&["frameTree", "frame", "id"]);
        let what = json!({ "frameId": frame.ok_or(Stop::Refused)?, "worldName": "SnapKub" });
        let answer = self.call("Page.createIsolatedWorld", what, SOON)?;
        let world = answer.value(&["executionContextId"]);
        world.and_then(|id| id.as_u64()).ok_or(Stop::Refused)
    }

    fn picture(&mut self, device: Device) -> Result<Shot, Stop> {
        let answer = self.call("Page.getLayoutMetrics", json!({}), SOON)?;
        let side = |name| answer.number(&["cssContentSize", name]).unwrap_or(0.0);
        let course = course(device, (side("width"), side("height")));
        let scale = f64::from(course.density) / f64::from(device.density());
        let strips = course.strips().map(|(from, height)| {
            let what = json!({
                "format": "png",
                "captureBeyondViewport": true,
                "optimizeForSpeed": true,
                "clip": { "x": 0, "y": from, "width": course.page.w, "height": height, "scale": scale },
            });
            let id = self.send("Page.captureScreenshot", &what)?;
            self.drawing = Some((id, Instant::now() + STRIP + SOON));
            let answer = self.answer(id, STRIP)?;
            let png = answer.bytes("data").ok_or(Stop::Refused)?;
            Ok::<_, Stop>((height * course.density, png))
        });
        Ok(Shot {
            device,
            png: stitched(course.picture(), strips)?,
            size: course.picture(),
            dpi: course.dpi(),
            is_cut: course.is_cut,
        })
    }
}

/// Most of what goes wrong is no reason to give the window up.
fn only_if_over(result: Result<(), Stop>) -> Result<(), Stop> {
    match result {
        Err(Stop::Over) => result,
        _ => Ok(()),
    }
}

/// The first page that has a window.
fn first_page(targets: &Value) -> Option<String> {
    let mut targets = targets.as_array()?.iter();
    let page = targets.find(|target| target["type"] == "page")?;
    page["targetId"].as_str().map(str::to_owned)
}

/// The first number in something like `Edg/159.0.4402.72`.
fn major(product: &str) -> String {
    let version = product.split('/').nth(1).unwrap_or_default();
    version
        .chars()
        .take_while(char::is_ascii_digit)
        .take(6)
        .collect()
}

/// What to ask for so that pages take the browser for one on this device.
fn pose(device: Device, version: &str) -> [(&'static str, Value); 3] {
    let has_touch = device.has_touch();
    let fingers = if has_touch { 5 } else { 1 };
    let kind = if has_touch { "mobile" } else { "desktop" };
    [
        (
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": has_touch, "maxTouchPoints": fingers }),
        ),
        (
            "Emulation.setEmitTouchEventsForMouse",
            json!({ "enabled": has_touch, "configuration": kind }),
        ),
        ("Emulation.setUserAgentOverride", agent(device, version)),
    ]
}

/// How the browser introduces itself to pages. On a desktop it is what it is.
fn agent(device: Device, version: &str) -> Value {
    let name = match device {
        Device::Desktop => return json!({ "userAgent": "" }),
        Device::Phone => "Mobile ",
        Device::Tablet => "",
    };
    json!({
        "userAgent": format!(
            "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/{version}.0.0.0 {name}Safari/537.36"
        ),
        "platform": "Linux armv81",
        "userAgentMetadata": {
            "platform": "Android",
            "platformVersion": "10",
            "architecture": "",
            "model": "K",
            "mobile": device == Device::Phone,
            "brands": [
                { "brand": "Chromium", "version": version },
                { "brand": "Google Chrome", "version": version },
            ],
        },
    })
}

/// Where an address led.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reached {
    /// There is something to see, such as the page, or a warning that people can answer in the window itself.
    Page,
    /// The computer is there and says that it offers nothing of this kind.
    Refused,
    Nothing(Trouble),
}

impl Reached {
    /// What the browser's name of an error means.
    fn of(error: &str) -> Self {
        let error = error.strip_prefix("net::ERR_").unwrap_or(error);
        let is = |starts: &[&str]| starts.iter().any(|start| error.starts_with(start));
        if is(&["CERT_", "HTTP_RESPONSE_CODE_FAILURE"]) {
            Self::Page
        } else if error == "CONNECTION_REFUSED" {
            Self::Refused
        } else if is(&["NAME_", "DNS_"]) {
            Self::Nothing(Trouble::NoSuchName)
        } else if is(&["INTERNET_DISCONNECTED", "NETWORK_", "PROXY_"]) {
            Self::Nothing(Trouble::Offline)
        } else if is(&["ABORTED", "UNKNOWN_URL", "UNSAFE_", "INVALID_", "BLOCKED_"]) {
            Self::Nothing(Trouble::NoPage)
        } else {
            Self::Nothing(Trouble::NoAnswer)
        }
    }
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;

//! Looking at a web page in the sizes of a phone, a tablet and a desktop: which address people mean, how
//! large the page is on the screen, and in which strips it is captured.
//!
//! Lengths of a page are in the units that web pages count in, 96 to the inch.

use std::fmt;

use crate::{
    geometry::{DipSize, PxRect, PxSize, Scale},
    long_picture::{MOST_PIXELS, MOST_ROWS},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    Phone,
    Tablet,
    Desktop,
}

impl Device {
    pub const ALL: [Self; 3] = [Self::Phone, Self::Tablet, Self::Desktop];

    /// What the page takes for its screen.
    pub const fn size(self) -> PxSize {
        match self {
            Self::Phone => PxSize::new(390, 844),
            Self::Tablet => PxSize::new(820, 1180),
            Self::Desktop => PxSize::new(1440, 900),
        }
    }

    /// People use it with their fingers.
    pub const fn has_touch(self) -> bool {
        !matches!(self, Self::Desktop)
    }

    /// How many dots of its screen make a unit of the page.
    pub const fn density(self) -> i32 {
        if self.has_touch() { 2 } else { 1 }
    }
}

/// How a picture shows a web page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub device: Device,
    /// How many dots of the picture make an inch of the page.
    pub dpi: u32,
}

/// Why people do not get what they wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The browser that comes with Windows is not there.
    NoBrowser,
    /// Whoever looks after this computer does not let other programs steer the browser.
    Forbidden,
    /// The app runs with more rights than people have, and the browser refuses to.
    TooManyRights,
    Offline,
    /// Nobody knows a computer by this name.
    NoSuchName,
    /// The computer is there, but no web page.
    NoAnswer,
    /// It offers no safe connection. Only people can say that another one will do.
    NoSafeWay,
    /// The address leads to a file to keep, or to nothing at all.
    NoPage,
    /// The page is there, but no picture of it could be made.
    NoPicture,
    Other,
}

// The address

/// Longer ones do not work everywhere, and nobody types them.
pub const LONGEST_ADDRESS: usize = 2048;

/// The address of a web page. It may tell where people work or hold a key, so nothing here prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    full: String,
    /// People did not say how to get there.
    is_guess: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAddress {
    Empty,
    TooLong,
    /// Something else than a web page, such as a file or a command.
    NotWeb,
    /// It does not look like an address.
    Unclear,
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Address")
    }
}

impl Address {
    /// What people typed or pasted. Without a scheme the page is asked for over a safe connection, unless
    /// it is on this computer or has only a number, where hardly anything offers one.
    pub fn parse(words: &str) -> Result<Self, NoAddress> {
        let words = words.trim();
        if words.is_empty() {
            return Err(NoAddress::Empty);
        }
        if words.len() > 4 * LONGEST_ADDRESS || words.chars().count() > LONGEST_ADDRESS {
            return Err(NoAddress::TooLong);
        }
        if words.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(NoAddress::Unclear);
        }
        let (scheme, rest) = split_scheme(words);
        if let Some(scheme) = scheme {
            let scheme = ["http", "https"]
                .into_iter()
                .find(|known| scheme.eq_ignore_ascii_case(known))
                .ok_or(NoAddress::NotWeb)?;
            let rest = rest.strip_prefix("//").ok_or(NoAddress::Unclear)?;
            host_of(rest).ok_or(NoAddress::Unclear)?;
            return Ok(Self {
                full: format!("{scheme}://{rest}"),
                is_guess: false,
            });
        }
        let host = host_of(rest).ok_or(NoAddress::Unclear)?;
        let is_near = is_near(host);
        // One word alone is more likely something else that was on the clipboard.
        if !is_near && !host.trim_end_matches('.').contains('.') {
            return Err(NoAddress::Unclear);
        }
        let scheme = if is_near { "http" } else { "https" };
        Ok(Self {
            full: format!("{scheme}://{rest}"),
            is_guess: !is_near,
        })
    }

    /// Whether people most likely copied these words to open them. Many words have a dot in them, so only
    /// what says that it is an address counts.
    pub fn is_obvious(words: &str) -> bool {
        Self::parse(words).is_ok_and(|address| {
            let has_scheme = split_scheme(words.trim()).0.is_some();
            has_scheme || !address.is_guess
        })
    }

    pub fn as_str(&self) -> &str {
        &self.full
    }

    /// People did not say how to get there, so it was us who chose the safe way.
    pub fn is_guess(&self) -> bool {
        self.is_guess
    }
}

/// What people do not have although they asked for it, once the page is captured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lack {
    /// There is no picture for these. Without a picture for any device there would be no capture.
    missing: [Option<Device>; 2],
    /// The page goes on below one of the pictures.
    pub is_cut: bool,
}

impl Lack {
    pub fn new(missing: impl IntoIterator<Item = Device>, is_cut: bool) -> Self {
        let mut missing = missing.into_iter();
        Self {
            missing: [missing.next(), missing.next()],
            is_cut,
        }
    }

    pub fn missing(&self) -> impl Iterator<Item = Device> + use<> {
        self.missing.into_iter().flatten()
    }
}

/// Whether others can listen to what goes to the page at this address and back. Only what is known to be safe
/// counts as that. With a bad certificate nobody knows who is at the other end.
pub fn is_unsafe(address: &str, has_bad_certificate: bool) -> bool {
    // There is no page yet.
    if address.is_empty() {
        return false;
    }
    // A page that another one made. It is as safe as that one.
    let address = ["blob:", "filesystem:"]
        .into_iter()
        .find_map(|made| address.strip_prefix(made))
        .unwrap_or(address);
    let Some((scheme, rest)) = address.split_once(':') else {
        return true;
    };
    let stays_here = || {
        let host = rest.strip_prefix("//").and_then(host_of);
        host.is_some_and(is_here)
    };
    match scheme {
        // The browser makes these itself.
        "about" | "data" | "edge" | "chrome" | "chrome-error" => false,
        "https" => has_bad_certificate && !stays_here(),
        "http" => !stays_here(),
        _ => true,
    }
}

/// The scheme in front of the first colon, and what comes after it. What follows the name of a computer
/// there is a number.
fn split_scheme(words: &str) -> (Option<&str>, &str) {
    let Some((scheme, rest)) = words.split_once(':') else {
        return (None, words);
    };
    let is_name = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let port = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let is_port = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    if is_name && !is_port {
        (Some(scheme), rest)
    } else {
        (None, words)
    }
}

/// The name of the computer in an address without its scheme.
fn host_of(rest: &str) -> Option<&str> {
    let place = rest.split(['/', '\\', '?', '#']).next()?;
    let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
    let (host, port) = if place.starts_with('[') {
        let end = place.find(']')? + 1;
        let (host, port) = place.split_at_checked(end)?;
        (
            host,
            port.strip_prefix(':').or(port.is_empty().then_some("")),
        )
    } else {
        match place.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (place, Some("")),
        }
    };
    let port = port?;
    let is_port = port.is_empty() || port.parse::<u16>().is_ok_and(|port| port > 0);
    let is_name = host.starts_with('[') || {
        let mut parts = host.trim_end_matches('.').split('.');
        parts.all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| !c.is_ascii() || c.is_ascii_alphanumeric() || "-_".contains(c))
        })
    };
    (is_port && is_name).then_some(host)
}

/// Nothing that goes there leaves this computer.
fn is_here(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let number = host.parse::<std::net::Ipv4Addr>();
    number.is_ok_and(|number| number.is_loopback())
        || host == "[::1]"
        || host == "localhost"
        || host.ends_with(".localhost")
}

/// It is this computer, a name for tests, or a number.
fn is_near(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let is_number = host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok();
    let ends = ["localhost", "test", "local"];
    is_number
        || host == "localhost"
        || host
            .rsplit_once('.')
            .is_some_and(|(_, end)| ends.contains(&end))
}

// On the screen

/// How a page is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// How large the page is in the window, in units of the screen.
    pub room: DipSize,
    /// How much smaller than it would be on its device, at most 1.
    pub zoom: f32,
    /// How large the page takes its screen to be. Always as wide as the device.
    pub screen: PxSize,
}

/// Smaller than this nobody can read a page. It loses height instead.
const LEAST_ZOOM: f32 = 0.6;
/// A page that is only a little too high loses height too, because letters are sharpest as they are.
const ALMOST: f32 = 0.9;

/// How to show a page of this device in a room of at most this size. No window is narrower than
/// `narrowest`.
pub fn view(device: Device, room: DipSize, narrowest: f32) -> View {
    let size = device.size();
    let (w, h) = (size.w as f32, size.h as f32);
    let room = DipSize::new(room.w.max(narrowest).max(1.0), room.h.max(1.0));
    let across = (room.w / w).min(1.0);
    let down = room.h / h;
    let down = if down >= ALMOST { 1.0 } else { down };
    let least = LEAST_ZOOM.max(narrowest / w);
    let zoom = across.min(down.max(least));
    let shown = (h * zoom).min(room.h);
    View {
        room: DipSize::new(w * zoom, shown),
        zoom,
        screen: PxSize::new(size.w, (shown / zoom).round().clamp(1.0, h) as i32),
    }
}

/// What the browser's window has around the page, in design units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Frame {
    pub fn between(window: PxRect, page: PxRect, scale: Scale) -> Self {
        let side = |px: i32| scale.dip(px.max(0));
        Self {
            left: side(page.x - window.x),
            top: side(page.y - window.y),
            right: side(window.right() - page.right()),
            bottom: side(window.bottom() - page.bottom()),
        }
    }

    /// How much of a window is not the page.
    pub fn size(self) -> DipSize {
        DipSize {
            w: self.left + self.right,
            h: self.top + self.bottom,
        }
    }

    /// The window for a page of this size. The page is in the middle of `room`, and the window begins at the
    /// top of it.
    pub fn around(self, page: DipSize, room: PxRect, scale: Scale) -> PxRect {
        let page = scale.size_px(page);
        let [left, top] = [self.left, self.top].map(|side| scale.px(side));
        let [right, bottom] = [self.right, self.bottom].map(|side| scale.px(side));
        PxRect::new(
            room.middle().x - page.w / 2 - left,
            room.y,
            left + page.w + right,
            top + page.h + bottom,
        )
    }

    /// Where the page is in this window.
    pub fn inside(self, window: PxRect, scale: Scale) -> PxRect {
        let frame = self.size();
        PxRect::new(
            window.x + scale.px(self.left),
            window.y + scale.px(self.top),
            (window.w - scale.px(frame.w)).max(0),
            (window.h - scale.px(frame.h)).max(0),
        )
    }
}

// The capture

/// How many dots make a unit of the page in a capture, whatever the device has, so that all of them are as
/// sharp in a document.
const DENSITY: i32 = 2;
/// No strip is higher, because the browser draws nothing that is higher than 16,384 dots.
const HIGHEST_STRIP: i32 = 4000;
/// Nor larger, so that little of a page is in memory at once.
const LARGEST_STRIP: i32 = 16_000_000;
/// A page that is wider than its device shows that something sticks out. This much of it is enough.
const WIDEST: i32 = 4;

/// How a whole page is captured, from the top to the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Course {
    /// What is captured of the page.
    pub page: PxSize,
    /// How many dots of the picture make a unit of the page.
    pub density: i32,
    /// The page goes on below that.
    pub is_cut: bool,
}

/// `page` is how large the browser says that the page is. That can be anything.
pub fn course(device: Device, page: (f64, f64)) -> Course {
    let size = device.size();
    // What is not a number becomes the least.
    let whole = |length: f64, least: i32| (length.ceil().max(least.into()) as i32).max(least);
    let w = whole(page.0, size.w).min(size.w * WIDEST);
    let h = whole(page.1, size.h);
    let fits = |density: i32, h: i32| {
        let rows = i64::from(h) * i64::from(density);
        let dots = rows * i64::from(w) * i64::from(density);
        rows <= i64::from(MOST_ROWS) && dots <= MOST_PIXELS as i64
    };
    if fits(DENSITY, h) {
        return Course {
            page: PxSize::new(w, h),
            density: DENSITY,
            is_cut: false,
        };
    }
    let most = MOST_ROWS.min((MOST_PIXELS / w as usize) as i32);
    Course {
        page: PxSize::new(w, h.min(most)),
        density: 1,
        is_cut: h > most,
    }
}

impl Course {
    /// How large the picture becomes.
    pub fn picture(&self) -> PxSize {
        PxSize::new(self.page.w * self.density, self.page.h * self.density)
    }

    /// How dense the picture is, so that it is as large in a document as the page on a screen.
    pub fn dpi(&self) -> u32 {
        96 * self.density.unsigned_abs()
    }

    /// Where each strip begins and how high it is. They follow one another without a gap.
    pub fn strips(&self) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (total, density) = (self.page.h, self.density);
        let step = LARGEST_STRIP / (self.page.w * density * density);
        let step = step.clamp(1, HIGHEST_STRIP);
        (0..total)
            .step_by(step as usize)
            .map(move |from| (from, step.min(total - from)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(words: &str) -> String {
        Address::parse(words).unwrap().as_str().to_owned()
    }

    #[test]
    fn an_address_without_a_scheme_gets_the_one_that_works_there() {
        for (words, expected) in [
            ("localhost:3000", "http://localhost:3000"),
            ("localhost", "http://localhost"),
            ("LocalHost:8080/a?b=c#d", "http://LocalHost:8080/a?b=c#d"),
            ("shop.localhost:5173/", "http://shop.localhost:5173/"),
            ("shop.test", "http://shop.test"),
            ("printer.local", "http://printer.local"),
            ("127.0.0.1:8000", "http://127.0.0.1:8000"),
            ("192.168.1.20", "http://192.168.1.20"),
            ("[::1]:3000/x", "http://[::1]:3000/x"),
            ("example.com", "https://example.com"),
            ("example.com:8443/a", "https://example.com:8443/a"),
            (
                "www.example.co.th/a/b?c=1:2",
                "https://www.example.co.th/a/b?c=1:2",
            ),
            ("ไทย.คอม/หน้าแรก", "https://ไทย.คอม/หน้าแรก"),
            ("  https://example.com/a  \r\n", "https://example.com/a"),
            ("HTTP://example.com", "http://example.com"),
            ("http://wiki/", "http://wiki/"),
            ("https://me:key@example.com/", "https://me:key@example.com/"),
        ] {
            assert_eq!(full(words), expected);
        }
    }

    #[test]
    fn what_is_no_web_page_is_refused() {
        use NoAddress as N;
        for (words, why) in [
            ("", N::Empty),
            (" \t\n", N::Empty),
            ("javascript:alert(1)", N::NotWeb),
            ("JavaScript://%0aalert(1)", N::NotWeb),
            ("file:///C:/Windows/win.ini", N::NotWeb),
            ("C:\\Users\\me\\page.html", N::NotWeb),
            ("data:text/html,<b>x</b>", N::NotWeb),
            ("edge://settings", N::NotWeb),
            ("about:blank", N::NotWeb),
            ("view-source:https://example.com", N::NotWeb),
            ("ftp://example.com", N::NotWeb),
            ("mailto:me@example.com", N::NotWeb),
            ("hello", N::Unclear),
            ("hello.", N::Unclear),
            ("two words.com", N::Unclear),
            ("a.com\u{0}", N::Unclear),
            ("https://exa\nmple.com", N::Unclear),
            ("https:example.com", N::Unclear),
            ("https://", N::Unclear),
            ("http:///path", N::Unclear),
            ("//example.com", N::Unclear),
            ("example..com", N::Unclear),
            (".com", N::Unclear),
            ("/local/file.html", N::Unclear),
            ("example.com:99999", N::Unclear),
            ("example.com:0", N::Unclear),
            ("[::1", N::Unclear),
            ("[::1]x", N::Unclear),
            ("<b>a.b</b>", N::Unclear),
            ("--flag.com=1", N::Unclear),
        ] {
            assert_eq!(Address::parse(words), Err(why), "{words:?}");
        }
        let long = |n: usize| format!("https://a.com/{}", "ก".repeat(n - 14));
        assert!(Address::parse(&long(LONGEST_ADDRESS)).is_ok());
        assert_eq!(Address::parse(&long(LONGEST_ADDRESS + 1)), Err(N::TooLong));
        assert_eq!(Address::parse(&"a".repeat(9_000_000)), Err(N::TooLong));
    }

    #[test]
    fn only_an_address_without_a_way_to_get_there_is_a_guess() {
        let is_guess = |words| Address::parse(words).unwrap().is_guess();
        assert!(is_guess("a.com/b"));
        for words in ["https://a.com/b", "http://a.com/b", "localhost:3000"] {
            assert!(!is_guess(words), "{words}");
        }
    }

    #[test]
    fn others_can_listen_unless_the_connection_is_safe_or_stays_on_this_computer() {
        for address in [
            "http://a.com/",
            "http://192.168.1.5:3000/",
            "http://localhost.a.com/",
            "http://localhost@a.com/",
            "http://a.com#localhost",
            "blob:http://a.com/1",
            "filesystem:http://a.com/1",
            "ftp://a.com/",
            "http://",
            // One that a page without a name of its own has made.
            "blob:null/1",
            "blob:",
            "https",
        ] {
            assert!(is_unsafe(address, false), "{address}");
        }
        for address in [
            "https://a.com/",
            "http://localhost:3000/a",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://[::1]:80/",
            "blob:https://a.com/1",
            "data:text/html,http://a.com",
            "chrome-error://chromewebdata/",
            "about:blank",
            "",
        ] {
            assert!(!is_unsafe(address, false), "{address}");
        }
        for address in [
            "https://a.com/",
            "blob:https://a.com/1",
            "https://a.com#localhost",
        ] {
            assert!(is_unsafe(address, true), "{address}");
        }
        // People who build a page make certificates of their own.
        for address in [
            "https://localhost:3000/",
            "https://127.0.0.1/",
            "about:blank",
            "",
        ] {
            assert!(!is_unsafe(address, true), "{address}");
        }
    }

    #[test]
    fn only_words_that_say_that_they_are_an_address_are_taken_from_the_clipboard() {
        for words in ["https://a.com", "localhost:3000", "127.0.0.1", " http://a "] {
            assert!(Address::is_obvious(words), "{words}");
        }
        for words in ["report.docx", "a.com", "hello", "file:///a", "me@a.com", ""] {
            assert!(!Address::is_obvious(words), "{words}");
        }
    }

    #[test]
    fn an_address_is_never_printed() {
        let address = Address::parse("https://me:secret@example.com").unwrap();
        assert_eq!(format!("{address:?}"), "Address");
    }

    #[test]
    fn a_page_is_as_large_as_on_its_device_where_the_screen_has_room() {
        let large = DipSize::new(2560.0, 1300.0);
        for device in Device::ALL {
            let size = device.size();
            let view = view(device, large, 300.0);
            assert_eq!((view.zoom, view.screen), (1.0, size));
            assert_eq!(view.room, DipSize::new(size.w as f32, size.h as f32));
        }
    }

    #[test]
    fn a_page_is_always_as_wide_as_its_device_and_never_leaves_the_room() {
        for device in Device::ALL {
            for w in (320..2600).step_by(37) {
                for h in (100..1500).step_by(31) {
                    let room = DipSize::new(w as f32, h as f32);
                    let view = view(device, room, 300.0);
                    let size = device.size();
                    assert_eq!(view.screen.w, size.w);
                    assert!((1..=size.h).contains(&view.screen.h));
                    assert!(view.zoom > 0.0 && view.zoom <= 1.0);
                    assert!(view.room.w <= room.w + 0.01 && view.room.h <= room.h + 0.01);
                    assert!(view.room.w >= 299.9, "{view:?}");
                    let high = view.screen.h as f32 * view.zoom;
                    assert!((high - view.room.h).abs() <= 1.0, "{view:?}");
                }
            }
        }
    }

    #[test]
    fn a_page_shrinks_to_be_whole_but_not_until_nobody_can_read_it() {
        // A laptop at 100%, below the title of the window and above the panel.
        let laptop = DipSize::new(1900.0, 880.0);
        let tablet = view(Device::Tablet, laptop, 300.0);
        assert!((tablet.zoom - 880.0 / 1180.0).abs() < 0.001);
        assert_eq!(tablet.screen, Device::Tablet.size());
        // Only a little too high.
        let desktop = view(Device::Desktop, laptop, 300.0);
        assert_eq!((desktop.zoom, desktop.screen.h), (1.0, 880));
        // One at 150%.
        let small = DipSize::new(1270.0, 560.0);
        let tablet = view(Device::Tablet, small, 300.0);
        assert_eq!((tablet.zoom, tablet.screen.h), (0.6, 933));
        let phone = view(Device::Phone, small, 300.0);
        assert!((phone.room.w - 300.0).abs() < 0.01);
        assert_eq!(phone.screen.h, 728);
    }

    #[test]
    fn the_window_goes_around_the_page() {
        // It has a title and edges that nobody sees.
        let scale = Scale::from_dpi(144);
        let (window, now) = (
            PxRect::new(100, 50, 624, 1356),
            PxRect::new(112, 95, 600, 1299),
        );
        let frame = Frame::between(window, now, scale);
        assert_eq!(frame.size(), DipSize { w: 16.0, h: 38.0 });
        assert_eq!(frame.inside(window, scale), now);
        let (page, room) = (
            DipSize { w: 820.0, h: 600.0 },
            PxRect::new(1920, 10, 2000, 1000),
        );
        let place = frame.around(page, room, scale);
        assert_eq!(place, PxRect::new(2920 - 615 - 12, 10, 1254, 957));
        assert_eq!(frame.inside(place, scale).size(), scale.size_px(page));
        // On another monitor everything is smaller.
        let place = frame.around(page, room, Scale::from_dpi(96));
        assert_eq!(place.size(), PxSize::new(836, 638));
        // Whatever the browser says, there is a window.
        let odd = Frame::between(now, window, scale);
        assert_eq!(odd, Frame::default());
        assert_eq!(
            frame.inside(PxRect::new(0, 0, 5, 5), scale).size(),
            PxSize::new(0, 0)
        );
    }

    #[test]
    fn a_page_is_captured_whole_and_sharp_as_long_as_that_is_possible() {
        let phone = course(Device::Phone, (390.0, 6000.4));
        assert_eq!(phone.page, PxSize::new(390, 6001));
        assert_eq!((phone.density, phone.is_cut, phone.dpi()), (2, false, 192));
        assert_eq!(phone.picture(), PxSize::new(780, 12_002));
        // A short page still fills its screen.
        assert_eq!(course(Device::Desktop, (1440.0, 10.0)).page.h, 900);
        // Too high to be that sharp.
        let high = course(Device::Phone, (390.0, 20_000.0));
        assert_eq!((high.density, high.is_cut, high.dpi()), (1, false, 96));
        let endless = course(Device::Phone, (390.0, 90_000.0));
        assert_eq!((endless.page.h, endless.is_cut), (30_000, true));
        let wide = course(Device::Desktop, (9_000.0, 90_000.0));
        assert_eq!(wide.page.w, 5760);
        assert!(wide.is_cut && wide.picture().area().unwrap() <= MOST_PIXELS);
    }

    #[test]
    fn whatever_the_browser_says_the_strips_cover_the_page_once() {
        let odd = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -5.0, 0.0, 1e300];
        let usual = [
            390.0, 391.5, 1000.0, 4000.0, 4001.0, 8191.9, 29_999.0, 30_001.0,
        ];
        for device in Device::ALL {
            for w in odd.iter().chain(&usual) {
                for h in odd.iter().chain(&usual) {
                    let course = course(device, (*w, *h));
                    let picture = course.picture();
                    assert!(picture.h <= MOST_ROWS, "{course:?}");
                    assert!(picture.area().unwrap() <= MOST_PIXELS, "{course:?}");
                    let mut next = 0;
                    for (from, high) in course.strips() {
                        assert_eq!(from, next);
                        assert!((1..=HIGHEST_STRIP).contains(&high));
                        let dots = high * course.page.w * course.density * course.density;
                        assert!(dots <= LARGEST_STRIP);
                        next = from + high;
                    }
                    assert_eq!(next, course.page.h);
                }
            }
        }
    }
}

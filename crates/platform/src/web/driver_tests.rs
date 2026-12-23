use std::{
    cell::RefCell,
    io,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
};

use domain::{
    geometry::{DipSize, PxSize},
    web::view,
};

use super::*;
use crate::web::{stitch::tests::strip, wire};

type Asked = Rc<RefCell<Vec<(String, Value)>>>;

/// A browser that answers at once, inside of the call that asks it.
struct Fake<F> {
    to_us: Sender<Heard>,
    asked: Asked,
    /// What it says when it is asked for something. Without an answer it stays silent.
    answer: F,
    is_gone: bool,
}

impl<F: FnMut(&str, &Value) -> Vec<Value>> Write for Fake<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.is_gone {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let text = bytes.strip_suffix(&[0]).unwrap();
        let ask: Value = serde_json::from_slice(text).unwrap();
        let (method, what) = (ask["method"].as_str().unwrap(), &ask["params"]);
        assert_eq!(
            ask.get("sessionId").is_some(),
            is_for_the_page(method),
            "{method}"
        );
        self.asked
            .borrow_mut()
            .push((method.to_owned(), what.clone()));
        for mut said in (self.answer)(method, what) {
            if said.get("method").is_none() && said.get("id").is_none() {
                said["id"] = ask["id"].clone();
            }
            say(&self.to_us, &said);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn is_for_the_page(method: &str) -> bool {
    !(method.starts_with("Browser.") || method.starts_with("Target."))
}

fn say(to: &Sender<Heard>, what: &Value) {
    let mut text = what.to_string().into_bytes();
    text.push(0);
    wire::listen(&text[..], wire::LONGEST_MESSAGE, |message| {
        to.send(Heard::Message(message)).is_ok()
    });
}

/// How a browser usually answers.
fn usually(method: &str, what: &Value) -> Value {
    let result = match method {
        "Browser.getVersion" => json!({ "product": "Edg/159.0.4402.72" }),
        "Target.getTargets" => json!({ "targetInfos": [
            { "type": "service_worker", "targetId": "other" },
            { "type": "page", "targetId": "ours" },
        ]}),
        "Target.attachToTarget" => {
            assert_eq!(*what, json!({ "targetId": "ours", "flatten": true }));
            json!({ "sessionId": "S" })
        }
        "Page.getFrameTree" => json!({ "frameTree": { "frame": { "id": "F" } } }),
        "Page.createIsolatedWorld" => json!({ "executionContextId": 7 }),
        "Runtime.evaluate" => json!({ "result": { "value": [0, 321.5] } }),
        "Page.getLayoutMetrics" => json!({ "cssContentSize": { "width": 390, "height": 1300 } }),
        "Page.captureScreenshot" => {
            let clip = &what["clip"];
            let side = |name: &str| clip[name].as_f64().unwrap() * 2.0;
            let png = strip(side("width") as i32, 0..side("height") as i32, 0xff);
            json!({ "data": in_letters(&png) })
        }
        _ => json!({}),
    };
    json!({ "result": result })
}

fn in_letters(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let all = three
            .iter()
            .fold(0u32, |all, byte| all << 8 | u32::from(*byte))
            << (8 * (3 - three.len()));
        for i in 0..4 {
            let letter = LETTERS[(all >> (18 - 6 * i) & 63) as usize];
            text.push(if i > three.len() { '=' } else { letter.into() });
        }
    }
    text
}

struct Scene {
    news: Vec<News>,
    asked: Vec<(String, Value)>,
    was_there: bool,
}

impl Scene {
    fn methods(&self) -> Vec<&str> {
        self.asked
            .iter()
            .map(|(method, _)| method.as_str())
            .collect()
    }

    fn all(&self, method: &str) -> Vec<&Value> {
        let asked = self.asked.iter().filter(|(asked, _)| asked == method);
        asked.map(|(_, what)| what).collect()
    }
}

/// Steers a browser that answers like `answer`, or in the usual way where that says nothing. `on` hears the
/// news and may order something more. The orders end with the window.
fn play(
    orders: Vec<Order>,
    mut answer: impl FnMut(&str, &Value) -> Option<Vec<Value>>,
    mut on: impl FnMut(&News, &Sender<Heard>),
) -> Scene {
    let (to_us, heard) = channel();
    let (asked, mut news) = (Asked::default(), Vec::new());
    let fake = Fake {
        to_us: to_us.clone(),
        asked: asked.clone(),
        answer: |method: &str, what: &Value| {
            answer(method, what).unwrap_or_else(|| vec![usually(method, what)])
        },
        is_gone: false,
    };
    for order in orders {
        to_us.send(Heard::Order(order)).unwrap();
    }
    let mut driver = Driver::new(fake, heard, |now| {
        on(&now, &to_us);
        news.push(now);
    });
    let was_there = driver.run(42);
    driver.close();
    let asked = asked.borrow().clone();
    Scene {
        news,
        asked,
        was_there,
    }
}

fn then_close(is_last: impl Fn(&News) -> bool) -> impl FnMut(&News, &Sender<Heard>) {
    move |news, orders| {
        if is_last(news) {
            orders.send(Heard::Order(Order::Close)).unwrap();
        }
    }
}

fn phone() -> Order {
    let room = DipSize::new(1000.0, 1000.0);
    Order::Show(Device::Phone, view(Device::Phone, room, 300.0))
}

fn go(words: &str) -> Order {
    Order::Go(Address::parse(words).unwrap())
}

const READY: News = News::Ready { process: 42 };

#[test]
fn a_page_opens_in_the_size_of_the_device() {
    let is_open = then_close(|news| *news == News::Opened);
    let scene = play(vec![phone(), go("example.com")], |_, _| None, is_open);
    assert_eq!(scene.news, [READY, News::Opened]);
    assert!(scene.was_there);
    let metrics = scene.all("Emulation.setDeviceMetricsOverride");
    assert_eq!(metrics.len(), 1);
    assert_eq!(
        (&metrics[0]["width"], &metrics[0]["height"]),
        (&json!(390), &json!(844))
    );
    assert_eq!(
        (&metrics[0]["mobile"], &metrics[0]["scale"]),
        (&json!(true), &json!(1.0))
    );
    let agent = scene.all("Emulation.setUserAgentOverride")[0];
    let name = agent["userAgent"].as_str().unwrap();
    assert!(name.contains("Chrome/159.0.0.0 Mobile"), "{name}");
    assert_eq!(
        scene.all("Page.navigate"),
        [&json!({ "url": "https://example.com" })]
    );
    assert_eq!(scene.methods().last(), Some(&"Browser.close"));
}

#[test]
fn nobody_gets_to_a_page_without_a_safe_connection_unasked() {
    let refuse = |error: &'static str| {
        move |method: &str, what: &Value| {
            let url = what["url"].as_str().unwrap_or_default();
            let is_it = method == "Page.navigate" && url.starts_with("http");
            is_it.then(|| vec![json!({ "result": { "errorText": error } })])
        }
    };
    let refused = "net::ERR_CONNECTION_REFUSED";
    for (words, error, trouble) in [
        ("example.com", refused, Trouble::NoSafeWay),
        ("https://example.com", refused, Trouble::NoAnswer),
        ("http://example.com", refused, Trouble::NoAnswer),
        ("localhost:3000", refused, Trouble::NoAnswer),
        (
            "example.com",
            "net::ERR_CONNECTION_RESET",
            Trouble::NoAnswer,
        ),
        (
            "example.com",
            "net::ERR_NAME_NOT_RESOLVED",
            Trouble::NoSuchName,
        ),
    ] {
        let is_done = then_close(|news| *news != READY);
        let scene = play(vec![go(words)], refuse(error), is_done);
        assert_eq!(scene.news, [READY, News::Failed(trouble)], "{words}");
        // It asks once, and then shows nothing.
        let all = scene.all("Page.navigate");
        assert_eq!(all.len(), 2, "{words}");
        assert_eq!(all[1]["url"], NOTHING);
    }
    // A certificate is a question for people, which the browser asks itself.
    let is_done = then_close(|news| *news != READY);
    let odd = refuse("net::ERR_CERT_AUTHORITY_INVALID");
    let scene = play(vec![go("example.com")], odd, is_done);
    assert_eq!(scene.news, [READY, News::Opened]);
}

#[test]
fn people_hear_when_others_can_listen_wherever_they_go_on_the_page() {
    let went = |url: &str, parent: Option<&str>| {
        let mut frame = json!({ "id": "1", "url": url });
        if let Some(parent) = parent {
            frame["parentId"] = parent.into();
        }
        json!({ "method": "Page.frameNavigated", "sessionId": "S", "params": { "frame": frame } })
    };
    let scene = play(
        vec![go("https://example.com"), Order::Reload],
        |method, _| match method {
            "Page.navigate" => Some(vec![
                went("https://example.com/", None),
                went("http://advert.example/", Some("1")),
                went("http://example.com/moved", None),
                went("http://example.com/again", None),
                json!({ "result": {} }),
            ]),
            "Page.reload" => Some(vec![
                went("https://example.com/", None),
                json!({ "result": {} }),
            ]),
            _ => None,
        },
        then_close(|news| *news == News::Connected { is_unsafe: false }),
    );
    let is_unsafe = |is_unsafe| News::Connected { is_unsafe };
    assert_eq!(
        scene.news,
        [READY, is_unsafe(true), News::Opened, is_unsafe(false)]
    );
}

const WENT: &str = "Page.frameNavigated";
const CERTIFICATE: &str = "Security.visibleSecurityStateChanged";

/// What the browser says about a certificate.
fn state(state: &str) -> String {
    format!(r#"{{"visibleSecurityState":{{"securityState":"{state}"}}}}"#)
}

/// What it says when the window goes to this address.
fn page(url: &str) -> String {
    format!(r#"{{"frame":{{"id":"1","url":"{url}"}}}}"#)
}

/// Takes what the browser says, and answers what people are told of it: whether others can listen.
fn ear() -> impl FnMut(&str, &str) -> Vec<bool> {
    let (told, news) = (Rc::<RefCell<Vec<bool>>>::default(), channel().1);
    let ears = told.clone();
    let mut driver = Driver::new(io::sink(), news, move |news| {
        if let News::Connected { is_unsafe } = news {
            ears.borrow_mut().push(is_unsafe);
        }
    });
    driver.session = Some("S".to_owned());
    move |event, what| {
        let text = format!(r#"{{"method":"{event}","sessionId":"S","params":{what}}}"#);
        wire::listen(&[text.as_bytes(), &[0]].concat()[..], 4096, |message| {
            driver.note(&message).is_ok()
        });
        told.take()
    }
}

#[test]
fn a_page_cannot_hide_that_others_can_listen_by_making_another_one() {
    for made in [
        "blob:https://a.com/1",
        "about:blank",
        "filesystem:https://a.com/1",
    ] {
        // The browser knows no certificate for such a page. It says so before or after the page is there.
        for is_first in [false, true] {
            let mut hear = ear();
            hear(WENT, &page("https://a.com/"));
            assert_eq!(hear(CERTIFICATE, &state("insecure-broken")), [true]);
            let mut said = Vec::new();
            if is_first {
                said.extend(hear(CERTIFICATE, &state("neutral")));
            }
            said.extend(hear(WENT, &page(made)));
            said.extend(hear(CERTIFICATE, &state("neutral")));
            assert_ne!(said.last(), Some(&false), "{made}");
            // Another site is what it is.
            hear(CERTIFICATE, &state("secure"));
            assert_eq!(hear(WENT, &page("https://b.com/")), [false]);
        }
        let mut hear = ear();
        assert_eq!(hear(WENT, &page("http://a.com/")), [true]);
        assert!(hear(WENT, &page(made)).is_empty(), "{made}");
        assert_eq!(hear(WENT, &page("data:text/html,")), [false]);
        // Without such a site before it there is nothing to say.
        assert!(ear()(WENT, &page(made)).is_empty(), "{made}");
    }
}

#[test]
fn nothing_that_a_page_says_hides_that_others_can_listen() {
    let mut hear = ear();
    assert_eq!(hear(WENT, &page("http://a.com/")), [true]);
    // Half a letter as the name of a part of the page, which no text can hold.
    let part = r#"{"frame":{"id":"2","parentId":"1","name":"\ud800","url":"https://a.com/"}}"#;
    assert!(hear(WENT, part).is_empty());
    let part = r#"{"frame":{"id":"2","parentId":"\ud800","url":"about:blank"}}"#;
    assert!(hear(WENT, part).is_empty());
    assert_eq!(hear(WENT, &page("https://a.com/")), [false]);
    // What makes no sense is not taken for safe.
    for odd in [
        r#"{"frame":{"id":"1"}}"#,
        r#"{"frame":{"id":"1","url":"\ud800"}}"#,
        "{}",
    ] {
        assert_eq!(hear(WENT, odd), [true], "{odd}");
        assert_eq!(hear(WENT, &page("https://a.com/")), [false]);
    }
    // People went on although the certificate is a bad one.
    assert!(hear(CERTIFICATE, &state("secure")).is_empty());
    assert_eq!(hear(CERTIFICATE, &state("insecure-broken")), [true]);
    assert_eq!(hear(CERTIFICATE, &state("secure")), [false]);
    assert_eq!(hear(CERTIFICATE, "{}"), [true]);
    assert_eq!(hear(WENT, &page("https://localhost:3000/")), [false]);
}

#[test]
fn errors_of_the_browser_mean_something_to_people() {
    for (error, expected) in [
        (
            "net::ERR_NAME_NOT_RESOLVED",
            Reached::Nothing(Trouble::NoSuchName),
        ),
        (
            "net::ERR_DNS_TIMED_OUT",
            Reached::Nothing(Trouble::NoSuchName),
        ),
        (
            "net::ERR_INTERNET_DISCONNECTED",
            Reached::Nothing(Trouble::Offline),
        ),
        (
            "net::ERR_PROXY_CONNECTION_FAILED",
            Reached::Nothing(Trouble::Offline),
        ),
        (
            "net::ERR_CONNECTION_TIMED_OUT",
            Reached::Nothing(Trouble::NoAnswer),
        ),
        ("net::ERR_CONNECTION_REFUSED", Reached::Refused),
        (
            "net::ERR_CONNECTION_RESET",
            Reached::Nothing(Trouble::NoAnswer),
        ),
        (
            "net::ERR_SSL_PROTOCOL_ERROR",
            Reached::Nothing(Trouble::NoAnswer),
        ),
        (
            "net::ERR_EMPTY_RESPONSE",
            Reached::Nothing(Trouble::NoAnswer),
        ),
        ("net::ERR_ABORTED", Reached::Nothing(Trouble::NoPage)),
        ("net::ERR_UNSAFE_PORT", Reached::Nothing(Trouble::NoPage)),
        (
            "net::ERR_BLOCKED_BY_ADMINISTRATOR",
            Reached::Nothing(Trouble::NoPage),
        ),
        ("net::ERR_CERT_DATE_INVALID", Reached::Page),
        ("net::ERR_HTTP_RESPONSE_CODE_FAILURE", Reached::Page),
        ("something new", Reached::Nothing(Trouble::NoAnswer)),
        ("", Reached::Nothing(Trouble::NoAnswer)),
    ] {
        assert_eq!(Reached::of(error), expected, "{error}");
    }
}

#[test]
fn people_can_stop_the_way_to_a_page() {
    // It never answers.
    let silent = |method: &str, what: &Value| {
        let is_page = what["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("http"));
        (method == "Page.navigate" && is_page).then(Vec::new)
    };
    let on = |news: &News, orders: &Sender<Heard>| {
        let more = match news {
            News::Ready { .. } => vec![go("example.com"), Order::Cancel],
            _ => vec![Order::Close],
        };
        for order in more {
            orders.send(Heard::Order(order)).unwrap();
        }
    };
    let since = Instant::now();
    let scene = play(vec![], silent, on);
    assert_eq!(scene.news, [READY, News::Cancelled]);
    assert!(since.elapsed() < Duration::from_secs(5));
    let addresses = scene.all("Page.navigate");
    let addresses: Vec<_> = addresses.iter().map(|what| &what["url"]).collect();
    assert_eq!(addresses, [&json!("https://example.com"), &json!(NOTHING)]);
    // It has not even begun when people stop it.
    let on = then_close(|news| *news == READY);
    let scene = play(vec![go("example.com"), Order::Cancel], silent, on);
    assert_eq!(scene.news, [News::Cancelled, READY]);
    assert!(scene.all("Page.navigate").is_empty());
    // With nothing to stop it does nothing.
    let orders = vec![Order::Cancel, phone(), Order::Cancel, go("example.com")];
    let is_open = then_close(|news| *news == News::Opened);
    let scene = play(orders, |_, _| None, is_open);
    assert_eq!(scene.news, [READY, News::Opened]);
    assert_eq!(scene.all("Emulation.setDeviceMetricsOverride").len(), 1);
}

#[test]
fn every_size_is_captured_and_then_the_page_is_as_before() {
    let orders = vec![phone(), Order::Capture(Device::ALL.to_vec())];
    let is_done = then_close(|news| matches!(news, News::Captured(_)));
    let scene = play(orders, |_, _| None, is_done);
    for (index, device) in Device::ALL.into_iter().enumerate() {
        let (number, of) = (index + 1, 3);
        assert_eq!(
            scene.news[index + 1],
            News::Capturing { device, number, of }
        );
    }
    let shots = match scene.news.last() {
        Some(News::Captured(shots)) => &shots[..],
        _ => &[],
    };
    assert_eq!(shots.len(), 3);
    for (shot, device) in shots.iter().zip(Device::ALL) {
        assert_eq!((shot.device, shot.dpi, shot.is_cut), (device, 192, false));
        let w = device.size().w;
        assert_eq!(shot.size, PxSize::new(2 * w, 2600));
    }
    let widths: Vec<_> = scene.all("Emulation.setDeviceMetricsOverride");
    let widths: Vec<_> = widths
        .iter()
        .map(|what| what["width"].as_i64().unwrap())
        .collect();
    assert_eq!(widths, [390, 390, 820, 1440, 390]);
    // People are back where they were, and nothing scrolls away from there.
    let last = scene.all("Runtime.evaluate").pop().unwrap()["expression"].clone();
    let last = last.as_str().unwrap();
    assert!(
        last.contains("top: 321.5") && last.contains("isOver = true"),
        "{last}"
    );
}

#[test]
fn a_page_that_cannot_be_captured_is_no_reason_to_give_up() {
    let mut left = 1;
    let refuse = |method: &str, _: &Value| {
        let is_it = method == "Page.captureScreenshot" && left > 0;
        is_it.then(|| {
            left -= 1;
            vec![json!({ "error": { "message": "no" } })]
        })
    };
    let capture = || Order::Capture(vec![Device::Phone]);
    let orders = vec![phone(), capture(), capture()];
    let is_done = then_close(|news| matches!(news, News::Captured(_)));
    let scene = play(orders, refuse, is_done);
    assert_eq!(scene.news[2], News::NoCapture(Trouble::NoPicture));
    assert!(matches!(scene.news[4], News::Captured(_)));
    // Nothing is shown yet.
    let scene = play(
        vec![capture()],
        |_, _| None,
        then_close(|news| *news != READY),
    );
    assert_eq!(scene.news, [READY, News::NoCapture(Trouble::NoPicture)]);
}

#[test]
fn whatever_a_page_says_about_itself_stays_within_bounds() {
    let sizes = [
        json!({ "width": "wide", "height": null }),
        json!({ "width": -5, "height": 0 }),
        json!({ "width": 1e300, "height": 1e300 }),
        json!([]),
    ];
    for size in sizes {
        let odd = |method: &str, what: &Value| match method {
            "Page.getLayoutMetrics" => Some(vec![json!({ "result": { "cssContentSize": size } })]),
            "Page.captureScreenshot" => {
                let clip = &what["clip"];
                let (w, h) = (
                    clip["width"].as_i64().unwrap(),
                    clip["height"].as_i64().unwrap(),
                );
                assert!((390..=1560).contains(&w) && (1..=4000).contains(&h));
                // It gives something else than it was asked for.
                Some(vec![
                    json!({ "result": { "data": in_letters(&strip(5, 0..5, 0xff)) } }),
                ])
            }
            "Runtime.evaluate" => Some(vec![
                json!({ "result": { "result": { "value": "x);alert(1" } } }),
            ]),
            _ => None,
        };
        let orders = vec![phone(), Order::Capture(vec![Device::Phone])];
        let is_done = then_close(|news| matches!(news, News::NoCapture(_) | News::Captured(_)));
        let scene = play(orders, odd, is_done);
        assert_eq!(scene.news[2], News::NoCapture(Trouble::NoPicture));
        let asked = format!("{:?}", scene.all("Runtime.evaluate"));
        assert!(!asked.contains("alert"));
    }
}

#[test]
fn a_capture_can_be_stopped_and_what_was_asked_meanwhile_waits() {
    let room = DipSize::new(1000.0, 600.0);
    let on = |news: &News, orders: &Sender<Heard>| {
        let more = match news {
            News::Capturing { number: 2, .. } => {
                let tablet = view(Device::Tablet, room, 300.0);
                vec![Order::Show(Device::Tablet, tablet), Order::Cancel]
            }
            // People hear of it before the page is as it was, which can take a while.
            News::Cancelled => vec![go("example.com")],
            News::Opened => vec![Order::Close],
            _ => vec![],
        };
        for order in more {
            orders.send(Heard::Order(order)).unwrap();
        }
    };
    let orders = vec![phone(), Order::Capture(Device::ALL.to_vec())];
    let scene = play(orders, |_, _| None, on);
    assert!(scene.news.ends_with(&[News::Cancelled, News::Opened]));
    let metrics = scene.all("Emulation.setDeviceMetricsOverride");
    // First it is a phone again, and then a tablet.
    let widths: Vec<_> = metrics
        .iter()
        .rev()
        .take(2)
        .map(|what| &what["width"])
        .collect();
    assert_eq!(widths, [&json!(820), &json!(390)]);
}

#[test]
fn a_capture_that_is_stopped_halfway_to_another_device_leaves_the_page_on_the_right_one() {
    let (to_us, heard) = channel();
    let asked = Asked::default();
    let orders = to_us.clone();
    let answer = move |method: &str, what: &Value| {
        let is_desktop = method == "Emulation.setTouchEmulationEnabled" && what["enabled"] == false;
        if is_desktop {
            orders.send(Heard::Order(Order::Cancel)).unwrap();
        }
        vec![usually(method, what)]
    };
    let fake = Fake {
        to_us: to_us.clone(),
        asked: asked.clone(),
        answer,
        is_gone: false,
    };
    for order in [phone(), Order::Capture(vec![Device::Desktop])] {
        to_us.send(Heard::Order(order)).unwrap();
    }
    let mut news = Vec::new();
    Driver::new(fake, heard, |now| {
        let more = match now {
            News::Cancelled => Some(go("a.com")),
            News::Opened => Some(Order::Close),
            _ => None,
        };
        if let Some(order) = more {
            to_us.send(Heard::Order(order)).unwrap();
        }
        news.push(now);
    })
    .run(42);
    assert!(news.contains(&News::Cancelled), "{news:?}");
    let asked = asked.borrow();
    let touch = asked
        .iter()
        .filter(|(method, _)| method == "Emulation.setTouchEmulationEnabled");
    let touch: Vec<_> = touch.map(|(_, what)| &what["enabled"]).collect();
    assert_eq!(touch, [&json!(true), &json!(false), &json!(true)]);
}

#[test]
fn the_page_gets_its_size_back_only_after_the_last_picture_is_done() {
    let (to_us, heard) = channel();
    let mut asked = 0;
    let done = Arc::new(AtomicBool::new(true));
    let (is_done, orders) = (done.clone(), to_us.clone());
    let answer = move |method: &str, what: &Value| {
        asked += 1;
        let is_sized = method == "Emulation.setDeviceMetricsOverride";
        assert!(
            !is_sized || is_done.load(Ordering::SeqCst),
            "it would not stay"
        );
        if method != "Page.captureScreenshot" {
            return vec![usually(method, what)];
        }
        // People stop it, and the browser is not done before a while.
        let id = asked;
        is_done.store(false, Ordering::SeqCst);
        orders.send(Heard::Order(Order::Cancel)).unwrap();
        let (later, done) = (orders.clone(), done.clone());
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            done.store(true, Ordering::SeqCst);
            say(&later, &json!({ "id": id, "result": {} }));
        });
        vec![]
    };
    let fake = Fake {
        to_us: to_us.clone(),
        asked: Asked::default(),
        answer,
        is_gone: false,
    };
    for order in [phone(), Order::Capture(vec![Device::Desktop])] {
        to_us.send(Heard::Order(order)).unwrap();
    }
    let (since, mut news) = (Instant::now(), Vec::new());
    let mut driver = Driver::new(fake, heard, |now| {
        match now {
            News::Cancelled => {
                // People hear of it at once.
                assert!(since.elapsed() < Duration::from_millis(70));
                to_us.send(Heard::Order(go("a.com"))).unwrap();
            }
            News::Opened => to_us.send(Heard::Order(Order::Close)).unwrap(),
            _ => {}
        }
        news.push(now);
    });
    driver.run(42);
    assert_eq!(driver.shown.map(|(device, _)| device), Some(Device::Phone));
    drop(driver);
    assert!(news.ends_with(&[News::Cancelled, News::Opened]));
}

#[test]
fn a_page_that_is_too_busy_becomes_all_of_the_device_later() {
    let (to_us, heard) = channel();
    let asked = Asked::default();
    let fake = Fake {
        to_us: to_us.clone(),
        asked: asked.clone(),
        answer: |method: &str, what: &Value| {
            if method == "Emulation.setDeviceMetricsOverride" {
                to_us.send(Heard::Order(Order::Close)).unwrap();
                return vec![];
            }
            vec![usually(method, what)]
        },
        is_gone: false,
    };
    to_us.send(Heard::Order(phone())).unwrap();
    Driver::new(fake, heard, |_| {}).run(42);
    let asked: Vec<_> = asked
        .borrow()
        .iter()
        .rev()
        .take(4)
        .map(|(m, _)| m.clone())
        .collect();
    let all = [
        "Emulation.setUserAgentOverride",
        "Emulation.setEmitTouchEventsForMouse",
        "Emulation.setTouchEmulationEnabled",
        "Emulation.setDeviceMetricsOverride",
    ];
    assert_eq!(asked, all);
}

#[test]
fn a_device_that_cannot_be_captured_leaves_the_others_alone() {
    let mut captured = 0;
    let refuse_second = |method: &str, _: &Value| {
        captured += usize::from(method == "Page.captureScreenshot");
        let is_it = method == "Page.captureScreenshot" && captured == 2;
        is_it.then(|| vec![json!({ "error": { "message": "no" } })])
    };
    let orders = vec![phone(), Order::Capture(Device::ALL.to_vec())];
    let is_done = then_close(|news| matches!(news, News::Captured(_)));
    let scene = play(orders, refuse_second, is_done);
    let devices: Vec<_> = match scene.news.last() {
        Some(News::Captured(shots)) => shots.iter().map(|shot| shot.device).collect(),
        _ => vec![],
    };
    assert_eq!(devices, [Device::Phone, Device::Desktop]);
}

#[test]
fn closing_ends_everything_at_once() {
    let on = |news: &News, orders: &Sender<Heard>| {
        if matches!(news, News::Capturing { .. }) {
            orders.send(Heard::Order(Order::Close)).unwrap();
        }
    };
    let orders = vec![phone(), Order::Capture(Device::ALL.to_vec())];
    let scene = play(orders, |_, _| None, on);
    assert_eq!((scene.news.len(), scene.was_there), (2, true));
    assert!(scene.all("Page.captureScreenshot").is_empty());
    // Even before there is anything.
    let scene = play(vec![Order::Close], |_, _| None, |_, _| {});
    assert!(scene.was_there && scene.news.is_empty());
}

#[test]
fn the_end_comes_when_people_close_the_window() {
    let gone = |session: &str| json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": session } });
    let say_so = |method: &str, what: &Value| {
        (method == "Page.navigate").then(|| vec![gone("another"), usually(method, what), gone("S")])
    };
    let scene = play(vec![go("example.com")], say_so, |_, _| {});
    assert_eq!(scene.news, [READY, News::Opened]);
    assert!(scene.was_there);
}

#[test]
fn a_browser_that_does_not_get_ready_is_told() {
    let refuse = |method: &str, _: &Value| {
        (method == "Target.attachToTarget").then(|| vec![json!({ "error": {} })])
    };
    let scene = play(vec![], refuse, |_, _| {});
    assert!(!scene.was_there && scene.news.is_empty());
    let (to_us, heard) = channel();
    to_us.send(Heard::Gone).unwrap();
    assert!(!Driver::new(io::sink(), heard, |_| {}).run(1));
}

#[test]
fn an_answer_to_an_earlier_question_is_not_taken_for_this_one() {
    let late = |method: &str, what: &Value| {
        (method == "Page.navigate").then(|| {
            let mut old = json!({ "result": { "errorText": "net::ERR_NAME_NOT_RESOLVED" } });
            old["id"] = json!(1);
            vec![old, usually(method, what)]
        })
    };
    let is_done = then_close(|news| *news != READY);
    let scene = play(vec![go("example.com")], late, is_done);
    assert_eq!(scene.news, [READY, News::Opened]);
}

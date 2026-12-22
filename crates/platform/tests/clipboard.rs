//! Pastes for real, but on a window station of our own: that has its own clipboard, so the one
//! people are using stays as it is. The station belongs to the whole process, so everything that
//! needs it is one test, run on one thread, with other programs played by short-lived threads.
#![allow(clippy::unwrap_used, clippy::undocumented_unsafe_blocks)]

use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    slice,
    sync::mpsc,
    thread,
    time::Duration,
};

use application::{
    collect::Collect,
    ports::{Badge, ClipboardWriter, Format, Offered, PictureCodec, PortError, Rendered},
    set_offer::SetOffer,
    shelf::{Chosen, Shelf},
};
use domain::{
    geometry::{PxPoint, PxSize},
    picture::Picture,
    stack::{self, GROUND, LINE, Metrics},
};
use platform::{
    clipboard::words,
    codec::PngCodec,
    event_loop::{self, Next},
    host::{Host, HostEvent},
    set_store::SetFolder,
};
use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, HANDLE, HGLOBAL, LPARAM, WPARAM},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_HDROP, CF_TEXT, CF_UNICODETEXT},
            StationsAndDesktops::{
                CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, HDESK,
                SetProcessWindowStation, SetThreadDesktop,
            },
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, ENDSESSION_CLOSEAPP, ENDSESSION_LOGOFF, SendMessageW,
            WINDOW_EX_STYLE, WM_CLOSE, WM_ENDSESSION, WM_NCCREATE, WS_POPUP,
        },
    },
    core::{PCWSTR, w},
};

const DPI: u32 = 96;

fn own_station() -> HDESK {
    unsafe {
        let station = CreateWindowStationW(None, 0, GENERIC_ALL.0, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        let desktop = CreateDesktopW(
            w!("default"),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
        desktop
    }
}

/// A picture whose pixels tell its number and its place: no two of them are the same.
fn picture(n: u32, w: i32, h: i32) -> Picture {
    let argb = (0..(w * h) as u32)
        .map(|i| 0xff00_0000 | ((n * 0x30_0000 + i * 0x1_0305) & 0x00ff_ffff))
        .collect();
    Picture::new(PxSize::new(w, h), argb).unwrap()
}

fn pictures() -> Vec<Picture> {
    vec![picture(1, 7, 5), picture(2, 6, 4), picture(3, 5, 3)]
}

fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

/// What another program gets when it pastes.
fn paste(format: u32) -> Option<Vec<u8>> {
    unsafe {
        OpenClipboard(None).unwrap();
        let data = GetClipboardData(format).ok().map(|h| {
            let block = HGLOBAL(h.0);
            let bytes = slice::from_raw_parts(GlobalLock(block).cast::<u8>(), GlobalSize(block));
            let copy = bytes.to_vec();
            let _ = GlobalUnlock(block);
            copy
        });
        CloseClipboard().unwrap();
        data
    }
}

/// Every format on the clipboard, in the order they were put there.
fn listed() -> Vec<u32> {
    unsafe {
        OpenClipboard(None).unwrap();
        let (mut all, mut at) = (Vec::new(), 0);
        loop {
            at = EnumClipboardFormats(at);
            if at == 0 {
                break;
            }
            all.push(at);
        }
        CloseClipboard().unwrap();
        all
    }
}

fn is_there(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// Plays another program on its own thread while this one answers Windows' requests for data.
fn as_another_program<T: Send + 'static>(
    desktop: isize,
    host: &Host,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (send, receive) = mpsc::channel();
    let waker = host.waker();
    thread::spawn(move || {
        unsafe { SetThreadDesktop(HDESK(desktop as *mut _)).unwrap() };
        send.send(work()).unwrap();
        waker.wake();
    });
    let mut got = None;
    let mut turns = 0;
    event_loop::run(|| {
        got = receive.try_recv().ok();
        turns += 1;
        if got.is_some() || turns > 400 {
            Next::Quit
        } else {
            Next::WaitFor(Duration::from_millis(20))
        }
    });
    got.unwrap()
}

/// What was pasted, format by format.
struct Pasted {
    rich: Option<Vec<u8>>,
    html: Option<Vec<u8>>,
    files: Option<Vec<u8>>,
    png: Option<Vec<u8>>,
    bitmap: Option<Vec<u8>>,
    drop_effect: Option<Vec<u8>>,
}

fn paste_everything() -> Pasted {
    Pasted {
        rich: paste(format(w!("Rich Text Format"))),
        html: paste(format(w!("HTML Format"))),
        files: paste(u32::from(CF_HDROP.0)),
        png: paste(format(w!("PNG"))),
        bitmap: paste(u32::from(CF_DIB.0)),
        drop_effect: paste(format(w!("Preferred DropEffect"))),
    }
}

// ---- one picture, as before -----------------------------------------------------------------

fn single_picture() -> Picture {
    let argb = (0..7 * 5).map(|i| 0xff00_0000 | (i * 7_654_321)).collect();
    Picture::new(PxSize::new(7, 5), argb).unwrap()
}

fn check_single(png: Option<Vec<u8>>, bitmap: Option<Vec<u8>>) {
    let wanted = single_picture();
    // A clipboard block may be longer than what was put in it; PNG and bitmap know their own end.
    assert_eq!(
        PngCodec.decode(&png.unwrap()).unwrap().argb(),
        wanted.argb()
    );
    let bitmap = bitmap.unwrap();
    let stride = 24;
    for y in 0..5usize {
        let row = &bitmap[40 + (4 - y) * stride..];
        for x in 0..7usize {
            let got = &row[x * 3..x * 3 + 3];
            assert_eq!(got, &wanted.argb()[y * 7 + x].to_le_bytes()[..3]);
        }
    }
}

fn one_picture_on_the_shelf(desktop: isize, host: &Host) {
    let shelf = Shelf::new(Rc::new(PngCodec), single_picture());
    let clipboard = host.clipboard().unwrap();
    clipboard.offer(shelf.clone()).unwrap();
    // Win+V and the cloud are told to stay out.
    for flag in [
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        assert_eq!(paste(format(flag)).unwrap()[..4], [0; 4]);
    }
    for packed in [false, true] {
        if packed {
            shelf.pack().unwrap();
            clipboard.offer(shelf.clone()).unwrap();
        }
        let (png, bitmap) = as_another_program(desktop, host, || {
            (paste(format(w!("PNG"))), paste(u32::from(CF_DIB.0)))
        });
        check_single(png, bitmap);
    }
    // Only the picture's own two formats were offered, and no files.
    assert!(!is_there(u32::from(CF_HDROP.0)));
    assert!(clipboard.is_ours());
}

// ---- a set of three pictures ----------------------------------------------------------------

/// A badge that is a solid orange square with one see-through corner.
struct Disc;

const ORANGE: u32 = 0xffff_6413;

impl Badge for Disc {
    fn badge(&self, _step: usize, side: i32) -> Result<Picture, PortError> {
        let mut argb = vec![ORANGE; (side * side) as usize];
        argb[0] = 0;
        Ok(Picture::new(PxSize::new(side, side), argb)?)
    }
}

/// A folder of our own in the temp folder that is gone when the test ends, whatever happens.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hex_bytes(text: &str) -> Vec<u8> {
    let digit = |b: u8| (b as char).to_digit(16).unwrap() as u8;
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| digit(pair[0]) << 4 | digit(pair[1]))
        .collect()
}

fn base64_bytes(text: &str) -> Vec<u8> {
    const DIGITS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut bits, mut have) = (0u32, 0);
    for c in text.trim_end_matches('=').chars() {
        bits = bits << 6 | DIGITS.find(c).unwrap() as u32;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    out
}

/// The text up to the zero that ends it. Text formats must end that way.
fn text_of(block: &[u8]) -> &str {
    let end = block.iter().position(|b| *b == 0).unwrap();
    std::str::from_utf8(&block[..end]).unwrap()
}

/// The PNG of every picture in the rich text, in order.
fn rich_pictures(rtf: &str) -> Vec<Vec<u8>> {
    rtf.split("\\pict")
        .skip(1)
        .map(|part| {
            let from = part.find("\\pichgoal").unwrap();
            let start = from + part[from..].find(' ').unwrap() + 1;
            let hex: String = part[start..]
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .collect();
            hex_bytes(&hex)
        })
        .collect()
}

/// The PNG of every picture in the web page, in order.
fn html_pictures(html: &str) -> Vec<Vec<u8>> {
    const OPEN: &str = "data:image/png;base64,";
    html.split(OPEN)
        .skip(1)
        .map(|part| base64_bytes(&part[..part.find('"').unwrap()]))
        .collect()
}

/// The names in a list of files: a header, then wide names, each ended by a zero, then a zero more.
fn dropped_files(block: &[u8]) -> Vec<PathBuf> {
    let start = u32::from_le_bytes(block[0..4].try_into().unwrap()) as usize;
    let wide = u32::from_le_bytes(block[16..20].try_into().unwrap());
    assert_eq!((start, wide), (20, 1));
    let units: Vec<u16> = block[start..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let last = units.iter().rposition(|u| *u != 0).unwrap();
    // The last name ends with a zero, and one more zero ends the list.
    assert_eq!(units[last + 1..last + 3], [0, 0]);
    units[..=last]
        .split(|u| *u == 0)
        .map(|name| PathBuf::from(String::from_utf16(name).unwrap()))
        .collect()
}

fn check_the_pictures(found: &[Vec<u8>], wanted: &[Picture], what: &str) {
    assert_eq!(found.len(), wanted.len(), "{what}");
    for (png, wanted) in found.iter().zip(wanted) {
        let got = PngCodec.decode(png).unwrap();
        assert_eq!(got.size(), wanted.size(), "{what}");
        assert_eq!(got.argb(), wanted.argb(), "{what}");
    }
}

/// The joined picture holds every picture at its place, in order, with its line and its badge.
fn check_the_joined_picture(joined: &Picture, wanted: &[Picture]) {
    let sizes: Vec<_> = wanted.iter().map(Picture::size).collect();
    let layout = stack::plan(&sizes, Metrics::new(DPI, true).unwrap()).unwrap();
    assert_eq!(joined.size(), layout.size());
    let at = |x, y| joined.pixel(PxPoint::new(x, y)).unwrap();
    assert_eq!(at(0, 0), GROUND);
    for (place, picture) in layout.places().iter().zip(wanted) {
        for y in 0..picture.size().h {
            for x in 0..picture.size().w {
                assert_eq!(
                    at(place.picture.x + x, place.picture.y + y),
                    picture.pixel(PxPoint::new(x, y)).unwrap()
                );
            }
        }
        assert_eq!(at(place.frame.x, place.frame.y), LINE);
        let badge = place.badge.unwrap();
        assert_eq!(at(badge.x + 1, badge.y + 1), ORANGE);
        assert_eq!(at(badge.x, badge.y), GROUND);
    }
}

/// The bitmap, read back into a picture. It starts with the bottom row and has no see-through.
fn bitmap_picture(block: &[u8]) -> Picture {
    let header = |from: usize| i32::from_le_bytes(block[from..from + 4].try_into().unwrap());
    assert_eq!((header(0), block[14]), (40, 24));
    let (w, h) = (header(4), header(8));
    let stride = (w as usize * 3).next_multiple_of(4);
    let mut argb = Vec::new();
    for y in 0..h as usize {
        let row = &block[40 + (h as usize - 1 - y) * stride..];
        argb.extend(
            (0..w as usize)
                .map(|x| u32::from_le_bytes([row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 0xff])),
        );
    }
    Picture::new(PxSize::new(w, h), argb).unwrap()
}

/// Everything but the files, which stay only as long as the app does.
fn check_the_set_without_files(pasted: &Pasted, wanted: &[Picture]) {
    let rich = text_of(pasted.rich.as_ref().unwrap());
    check_the_pictures(&rich_pictures(rich), wanted, "rich text");
    let steps: Vec<_> = (1..=3)
        .map(|n| rich.find(&format!("Step {n}")).unwrap())
        .collect();
    assert!(steps.is_sorted());

    let page = pasted.html.as_ref().unwrap();
    let html = text_of(page);
    check_the_pictures(&html_pictures(html), wanted, "html");
    let steps: Vec<_> = (1..=3)
        .map(|n| html.find(&format!("Step {n}")).unwrap())
        .collect();
    assert!(steps.is_sorted());
    // The page says where it ends, and that is where the zero is.
    let end = html.split("EndHTML:").nth(1).unwrap();
    assert_eq!(end[..10].parse::<usize>().unwrap(), html.len());

    let joined = PngCodec.decode(pasted.png.as_ref().unwrap()).unwrap();
    check_the_joined_picture(&joined, wanted);
    let bitmap = bitmap_picture(pasted.bitmap.as_ref().unwrap());
    assert_eq!(bitmap.size(), joined.size());
    assert_eq!(bitmap.argb(), joined.argb());
}

fn check_the_files(block: &[u8], wanted: &[Picture]) -> Vec<PathBuf> {
    let files = dropped_files(block);
    let names: Vec<_> = files
        .iter()
        .map(|f| f.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["SnapKub 1.png", "SnapKub 2.png", "SnapKub 3.png"]);
    for (file, wanted) in files.iter().zip(wanted) {
        assert!(file.is_absolute());
        let got = PngCodec.decode(&fs::read(file).unwrap()).unwrap();
        assert_eq!(got.argb(), wanted.argb());
    }
    files
}

/// An offer of which one format cannot be built, and which writes down what it was asked for.
struct Flaky {
    asked: RefCell<Vec<Format>>,
    bitmap_weight: usize,
}

impl Flaky {
    fn new(bitmap_weight: usize) -> Rc<Self> {
        Rc::new(Self {
            asked: RefCell::default(),
            bitmap_weight,
        })
    }
}

impl Offered for Flaky {
    fn formats(&self) -> &[Format] {
        &[
            Format::Rich,
            Format::Html,
            Format::Files,
            Format::Png,
            Format::Bitmap,
        ]
    }

    fn weight(&self, format: Format) -> usize {
        match format {
            Format::Bitmap => self.bitmap_weight,
            _ => 1,
        }
    }

    fn render(&self, format: Format) -> Result<Rendered, PortError> {
        self.asked.borrow_mut().push(format);
        match format {
            Format::Html => Ok(Rendered::Built(b"<p>hi</p>".to_vec())),
            Format::Png => Ok(Rendered::Bytes(b"not really a png".as_slice().into())),
            _ => Err(PortError::BadPicture),
        }
    }
}

/// When the app ends, a format that cannot be built is left out and the others still stay. The
/// files are not even asked for, and no promise of them is left.
fn a_failing_format_does_not_stop_the_others() {
    let host = Host::new().unwrap();
    let flaky = Flaky::new(1);
    host.clipboard().unwrap().offer(flaky.clone()).unwrap();
    drop(host);
    assert_eq!(
        *flaky.asked.borrow(),
        [Format::Rich, Format::Html, Format::Png, Format::Bitmap]
    );
    assert!(!is_there(format(w!("Rich Text Format"))));
    assert!(!is_there(u32::from(CF_HDROP.0)));
    assert!(!is_there(format(w!("Preferred DropEffect"))));
    let html = paste(format(w!("HTML Format"))).unwrap();
    assert_eq!(text_of(&html), "<p>hi</p>");
    assert_eq!(
        paste(format(w!("PNG"))).unwrap()[..16],
        *b"not really a png"
    );
}

/// When the app ends, a bitmap that would take too much of Windows' memory is not even built.
fn a_bitmap_that_is_too_heavy_is_not_left_behind() {
    let host = Host::new().unwrap();
    let flaky = Flaky::new(300_000_000);
    host.clipboard().unwrap().offer(flaky.clone()).unwrap();
    drop(host);
    assert!(!flaky.asked.borrow().contains(&Format::Bitmap));
    assert!(!is_there(u32::from(CF_DIB.0)));
    assert!(is_there(format(w!("PNG"))));
}

/// When people sign out nothing is built, because the clipboard ends as well. When only the app has
/// to go, which an installer may ask for, what can stay is left behind as always.
fn nothing_is_built_when_the_session_ends() {
    let reasons = [
        (0, false),
        (ENDSESSION_LOGOFF, false),
        (ENDSESSION_CLOSEAPP, true),
    ];
    for (reason, stays) in reasons {
        let host = Host::new().unwrap();
        let flaky = Flaky::new(1);
        host.clipboard().unwrap().offer(flaky.clone()).unwrap();
        let acted = Rc::new(Cell::new(false));
        let act = acted.clone();
        host.when_session_ends(move || act.set(true));
        unsafe {
            SendMessageW(
                host.handle(),
                WM_ENDSESSION,
                Some(WPARAM(1)),
                Some(LPARAM(reason as isize)),
            )
        };
        // Windows may end us as soon as it has its answer.
        assert_eq!(acted.get(), !stays);
        let told = std::iter::from_fn(|| host.next_event());
        assert!(told.into_iter().any(|e| e == HostEvent::SessionEnds));
        drop(host);
        assert_eq!(flaky.asked.borrow().is_empty(), !stays);
        assert_eq!(is_there(format(w!("PNG"))), stays);
    }
}

fn no_clipboard_was_taken(host: &Host) -> bool {
    let mut taken = false;
    while let Some(event) = host.next_event() {
        taken |= event == HostEvent::ClipboardTaken;
    }
    !taken
}

fn copy_something_else() {
    copy_slowly(|| {});
}

/// Copies a little text, and calls `opened` while it has the clipboard open but nothing is changed.
fn copy_slowly(opened: impl FnOnce()) {
    unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        OpenClipboard(Some(window)).unwrap();
        opened();
        EmptyClipboard().unwrap();
        let block = GlobalAlloc(GMEM_MOVEABLE, 4).unwrap();
        let at = GlobalLock(block).cast::<u8>();
        at.copy_from_nonoverlapping([b'h', b'i', 0, 0].as_ptr(), 4);
        let _ = GlobalUnlock(block);
        SetClipboardData(u32::from(CF_TEXT.0), Some(HANDLE(block.0))).unwrap();
        CloseClipboard().unwrap();
        DestroyWindow(window).unwrap();
    }
}

/// Another program copies something while we put a changed set on the clipboard or take it off.
/// What it copied stays, and we find out.
fn what_is_copied_during_a_change_stays(desktop: isize, host: &Host, offer: &Rc<SetOffer>) {
    let clipboard = host.clipboard().unwrap();
    type Change = fn(&dyn ClipboardWriter, Rc<SetOffer>) -> Result<(), PortError>;
    let changes: [Change; 2] = [
        |clipboard, offer| clipboard.replace(offer),
        |clipboard, _| clipboard.withdraw(),
    ];
    for change in changes {
        clipboard.offer(offer.clone()).unwrap();
        let (opened, wait_for_open) = mpsc::channel();
        let (done, wait_for_done) = mpsc::channel();
        let waker = host.waker();
        thread::spawn(move || {
            unsafe { SetThreadDesktop(HDESK(desktop as *mut _)).unwrap() };
            copy_slowly(|| {
                opened.send(()).unwrap();
                thread::sleep(Duration::from_millis(30));
            });
            done.send(()).unwrap();
            waker.wake();
        });
        wait_for_open.recv().unwrap();
        assert!(clipboard.is_ours());
        // The other program waits for us to hear that the clipboard is being emptied, so either we
        // give up first or it is done before we get in.
        assert!(change(&*clipboard, offer.clone()).is_err());
        let mut turns = 0;
        event_loop::run(|| {
            turns += 1;
            if wait_for_done.try_recv().is_ok() || turns > 400 {
                Next::Quit
            } else {
                Next::WaitFor(Duration::from_millis(20))
            }
        });
        assert!(!clipboard.is_ours());
        assert_eq!(paste(u32::from(CF_TEXT.0)).unwrap()[..2], *b"hi");
        // There is nothing of ours to change any more, and asking again does no harm.
        assert_eq!(
            change(&*clipboard, offer.clone()),
            Err(PortError::ClipboardTaken)
        );
        assert_eq!(paste(u32::from(CF_TEXT.0)).unwrap()[..2], *b"hi");
    }
    while host.next_event().is_some() {}
}

/// People cover something in a picture while another program keeps the clipboard to itself. The
/// promises that lie on it are ours already, so whoever pastes next gets the covered picture.
fn a_change_that_could_not_be_copied_is_still_what_people_paste(desktop: isize, host: &Host) {
    let clipboard = host.clipboard().unwrap();
    let before = Shelf::new(Rc::new(PngCodec), single_picture());
    let after = Shelf::new(Rc::new(PngCodec), picture(9, 40, 30));
    clipboard.offer(before).unwrap();
    let (opened, wait_for_open) = mpsc::channel();
    let (let_go, wait_to_let_go) = mpsc::channel::<()>();
    let holder = thread::spawn(move || unsafe {
        SetThreadDesktop(HDESK(desktop as *mut _)).unwrap();
        OpenClipboard(None).unwrap();
        opened.send(()).unwrap();
        wait_to_let_go.recv().unwrap();
        CloseClipboard().unwrap();
    });
    wait_for_open.recv().unwrap();
    assert!(clipboard.replace(after.clone()).is_err());
    let_go.send(()).unwrap();
    holder.join().unwrap();
    let pasted = paste(format(w!("PNG"))).unwrap();
    assert_eq!(
        PngCodec.decode(&pasted).unwrap().argb(),
        picture(9, 40, 30).argb()
    );
    while host.next_event().is_some() {}
}

/// Only Windows makes windows. Somebody else who says so is not listened to.
fn a_window_is_made_only_once(host: &Host) {
    unsafe { SendMessageW(host.handle(), WM_NCCREATE, None, Some(LPARAM(8))) };
    unsafe { SendMessageW(host.handle(), WM_CLOSE, None, None) };
    assert_eq!(host.next_event(), Some(HostEvent::AskedToClose));
}

fn only_what_people_chose_may_be_remembered(host: &Host) {
    let clipboard = host.clipboard().unwrap();
    let shelf = Shelf::new(Rc::new(PngCodec), single_picture());
    clipboard.offer(Rc::new(Chosen(shelf.clone()))).unwrap();
    let flags = [
        format(w!("CanIncludeInClipboardHistory")),
        format(w!("CanUploadToCloudClipboard")),
    ];
    assert!(flags.iter().all(|flag| !is_there(*flag)));
    assert!(is_there(format(w!("PNG"))));
    // The next one is private again.
    clipboard.offer(shelf).unwrap();
    assert!(flags.iter().all(|flag| is_there(*flag)));
}

fn words_come_back_as_they_were(desktop: isize, host: &Host) {
    let ours = host.handle();
    for text in ["กรุณากดปุ่มนี้ก่อน ✂️", "a", ""] {
        words::put(ours, text).unwrap();
        assert_eq!(words::get(ours, 100).unwrap(), text);
    }
    words::put(ours, "ตัดให้สั้นลง").unwrap();
    assert_eq!(words::get(ours, 3).unwrap(), "ตัด");
    // Two units are one letter here, and it is never cut in half.
    words::put(ours, "a✂😀😀").unwrap();
    assert_eq!(words::get(ours, 3).unwrap(), "a✂😀");
    // A picture is not text.
    let shelf = Shelf::new(Rc::new(PngCodec), single_picture());
    host.clipboard().unwrap().offer(shelf).unwrap();
    assert!(words::get(ours, 100).is_none());
    // Another program may leave out the zero at the end, and half a letter there.
    as_another_program(desktop, host, copy_bad_text);
    assert_eq!(words::get(ours, 100).unwrap(), "ab");
    // Copied words take the place of a picture, which its windows have to know.
    assert!(!no_clipboard_was_taken(host));
}

/// A video is an ordinary file on the clipboard, and stays there when the app goes.
fn a_video_is_there_for_good(desktop: isize, host: &Host) {
    let clipboard = host.clipboard().unwrap();
    let file = PathBuf::from("C:\\Videos\\วิดีโอ 1.mp4");
    let shelf = Shelf::new(Rc::new(PngCodec), single_picture());
    clipboard.offer(shelf).unwrap();
    let put = clipboard.put_film(&file).unwrap();
    // The picture that was there is gone, and its windows have to know.
    assert!(!clipboard.is_ours());
    let block = as_another_program(desktop, host, || paste(u32::from(CF_HDROP.0))).unwrap();
    assert_eq!(dropped_files(&block), std::slice::from_ref(&file));
    let effect = paste(format(w!("Preferred DropEffect"))).unwrap();
    assert_eq!(effect[..4], 1u32.to_le_bytes());
    assert!(is_there(format(w!("CanUploadToCloudClipboard"))));
    clipboard.take_film_off(put);
    assert!(!is_there(u32::from(CF_HDROP.0)));
    // What somebody copied since then is not ours to take away.
    let put = clipboard.put_film(&file).unwrap();
    as_another_program(desktop, host, copy_something_else);
    clipboard.take_film_off(put);
    assert!(is_there(u32::from(CF_TEXT.0)));
    while host.next_event().is_some() {}
}

fn copy_bad_text() {
    unsafe {
        OpenClipboard(None).unwrap();
        EmptyClipboard().unwrap();
        let bytes = [b'a', 0, b'b', 0, 0xFF];
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
        let at = GlobalLock(block).cast::<u8>();
        at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        let _ = GlobalUnlock(block);
        SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(block.0))).unwrap();
        CloseClipboard().unwrap();
    }
}

#[test]
fn another_program_gets_every_format_while_we_run_and_what_can_stay_after_we_end() {
    let desktop = own_station().0 as isize;
    let scratch = Scratch(
        std::env::temp_dir().join(format!("snapkub-clipboard-test-{}", std::process::id())),
    );
    let host = Host::new().unwrap();

    a_window_is_made_only_once(&host);
    one_picture_on_the_shelf(desktop, &host);
    a_change_that_could_not_be_copied_is_still_what_people_paste(desktop, &host);
    only_what_people_chose_may_be_remembered(&host);
    words_come_back_as_they_were(desktop, &host);
    a_video_is_there_for_good(desktop, &host);

    // A set of three pictures, kept the way the app keeps them.
    let wanted = pictures();
    let store = Rc::new(SetFolder::under(scratch.0.join("SnapKub")));
    let mut collect = Collect::new(Rc::new(PngCodec), store.clone());
    for picture in &wanted {
        collect.add(picture).unwrap();
    }
    let offer = SetOffer::new(
        collect.set().clone(),
        store.clone(),
        Rc::new(PngCodec),
        Rc::new(Disc),
        DPI,
        |step| format!("Step {step}"),
    );
    let clipboard = host.clipboard().unwrap();

    // Putting an offer on, even over our own, is not another program taking the clipboard.
    clipboard.offer(offer.clone()).unwrap();
    clipboard.offer(offer.clone()).unwrap();
    assert!(clipboard.is_ours());
    assert!(no_clipboard_was_taken(&host));

    // The formats come in the order a program should take them, after the two flags.
    let ours = [
        format(w!("Rich Text Format")),
        format(w!("HTML Format")),
        u32::from(CF_HDROP.0),
        format(w!("PNG")),
        u32::from(CF_DIB.0),
    ];
    let order = as_another_program(desktop, &host, listed);
    let in_ours: Vec<_> = order.iter().copied().filter(|f| ours.contains(f)).collect();
    assert_eq!(in_ours, ours);
    let position = |f: u32| order.iter().position(|o| *o == f).unwrap();
    for flag in [
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        assert!(position(format(flag)) < position(ours[0]));
    }

    // Another program pastes every format at once.
    let pasted = as_another_program(desktop, &host, paste_everything);
    check_the_set_without_files(&pasted, &wanted);
    assert_eq!(pasted.drop_effect.unwrap()[..4], 1u32.to_le_bytes());
    let files = check_the_files(&pasted.files.unwrap(), &wanted);
    assert!(offer.left_out().is_empty());
    assert!(clipboard.is_ours());

    // Another program copies something: the offer is gone, and we are told once.
    as_another_program(desktop, &host, copy_something_else);
    assert!(!clipboard.is_ours());
    assert!(!is_there(format(w!("PNG"))));
    let mut told = 0;
    while let Some(event) = host.next_event() {
        told += usize::from(event == HostEvent::ClipboardTaken);
    }
    assert_eq!(told, 1);

    what_is_copied_during_a_change_stays(desktop, &host, &offer);

    a_failing_format_does_not_stop_the_others();
    a_bitmap_that_is_too_heavy_is_not_left_behind();
    nothing_is_built_when_the_session_ends();

    // Nobody has pasted this time, so as the app ends it has to leave what it can behind.
    clipboard.offer(offer.clone()).unwrap();
    assert!(no_clipboard_was_taken(&host));
    drop(clipboard);
    drop(host);
    for format in &ours[..2] {
        assert!(is_there(*format));
    }
    assert!(is_there(ours[3]) && is_there(ours[4]));
    // The files go with the app, and so does the promise of them.
    assert!(!is_there(u32::from(CF_HDROP.0)));
    assert!(!is_there(format(w!("Preferred DropEffect"))));
    let left = Pasted {
        rich: paste(ours[0]),
        html: paste(ours[1]),
        files: None,
        png: paste(ours[3]),
        bitmap: paste(ours[4]),
        drop_effect: None,
    };
    check_the_set_without_files(&left, &wanted);
    for flag in [
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        assert_eq!(paste(format(flag)).unwrap()[..4], [0; 4]);
    }

    // Once the set is let go, the files that were pasted are gone from the disk.
    assert!(files.iter().all(|f| f.exists()));
    drop((offer, collect, store));
    assert!(files.iter().all(|f| !f.exists()));
    assert!(!Path::new(&scratch.0).join("SnapKub").exists());
}

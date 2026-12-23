//! Puts the parts together and decides what follows from what.

use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use application::{
    change_settings::{KeyChange, change_hotkey, leave_unused_print_screen, take_print_screen},
    pictures::{Copies, Page, Pictures, Tools},
    ports::{
        Autostart, ClipboardWriter, CopyCount, HotkeyRegistrar, PortError, Screen, ScreenSource,
        SettingsStore,
    },
};
use domain::{
    film::LEAST_SIDE,
    geometry::{DipRect, PxPoint, PxRect, PxSize, Scale},
    hotkey::Hotkey,
    motion,
    settings::{Delay, Settings},
};
use platform::{
    autostart::RunKey,
    clipboard::Clipboard,
    codec::PngCodec,
    dib::Dib,
    event_loop::Next,
    host::{Host, HostEvent, TRAY_MESSAGE},
    hotkey::HotkeySlot,
    memory,
    open::Opener,
    preferences::Preferences,
    reading::Reader,
    save::Saver,
    screens::{is_locked, work_area},
    set_store::SetFolder,
    settings_store::JsonFile,
    shell,
    snipping_tool::PrintScreenSwitch,
    tray::TrayIcon,
    web::Browser,
    wheel::Mouse,
    windows_finder::Desktop,
};
use ui::{
    badge::Disc,
    card, icons,
    menu::{Menu, MenuCommand},
    overlay::{OverlayEvent, Session, Take},
    painter::{Studio, Workshop},
    panel::{Keyboard, Kit, Panel, PanelEvent, Stand, View},
    strings::{self, notice},
};

use crate::{
    asks::Ask,
    bench::{Bench, Cut},
    farewell_window::{Answer, FarewellWindow},
    filming::area_on,
    long_window::{Ended, LongWindow, Part},
    placing,
    record_window::{RecordWindow, Sound, Told, camera},
    settings_window::{Opening, SettingsWindow, Wish},
    wait_window::{WaitWindow, Waited},
    web_window::{self, WebWindow},
};

/// After the last window closes: long enough not to slow down a quick second capture.
const TIDY_AFTER: Duration = Duration::from_millis(400);
/// A click on the tray icon first takes the focus from the menu, which closes it. The same click
/// must not open it again.
const SAME_CLICK: Duration = Duration::from_millis(300);
const TRAY_ICON_SIZE: f32 = 16.0;
/// How often to ask for the capture key while another program has it. Windows does not tell when it
/// is free.
const TRY_KEY_AGAIN: Duration = Duration::from_secs(2);
/// The same for Print Screen, right after Windows was told to let go of it.
const TRY_PRINT_SCREEN_AGAIN: Duration = Duration::from_millis(100);
/// Windows needs a fraction of this to let go.
const PRINT_SCREEN_COMES_IN: Duration = Duration::from_secs(4);
/// Right after signing in Explorer may be too busy to take the icon.
const TRY_TRAY_AGAIN: Duration = Duration::from_secs(2);
/// After this many tries Explorer is not running. It sends word when it starts.
const TRAY_TRIES: u8 = 30;

/// What people started a capture with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    Key,
    Button,
    /// The one for long pictures.
    LongButton,
    VideoButton,
}

/// Fields are dropped from top to bottom: windows first, the host last, because it still answers
/// for the clipboard while it goes.
pub struct App {
    menu: Option<Panel<Menu>>,
    menu_left: Option<Instant>,
    page: Option<SettingsWindow>,
    farewell: Option<FarewellWindow>,
    bench: Bench,
    /// Last of the windows: what comes after the cut already lies on top of it.
    session: Option<Session>,
    /// A part of the screen that is scrolled through.
    long: Option<LongWindow>,
    /// A capture that starts in a moment.
    wait: Option<WaitWindow>,
    /// A part of the screen that is recorded as a video.
    film: Option<RecordWindow>,
    /// What people wanted to hear in their last video. Kept only until the app ends, so that nobody
    /// records what they say weeks later without a thought.
    sound: Sound,
    /// The last video, as it was put on the clipboard.
    film_copied: Option<CopyCount>,
    /// People have closed the app, and it goes as soon as their video is there.
    quits_after_film: bool,
    /// A web page that people try in several sizes.
    web: Option<WebWindow>,
    /// Older ones, until their browser has ended.
    webs_leaving: Vec<WebWindow>,
    /// Where people went last. Only until the app ends, because it is nobody else's business.
    web_words: String,
    browser: Rc<Browser>,
    /// The drawing tools, kept only while a window is open.
    workshop: Rc<Workshop>,
    tidy_at: Option<Instant>,
    is_quitting: bool,
    /// When to offer the tray icon again, and how many tries are left.
    tray_next: Option<(Instant, u8)>,

    settings: Settings,
    /// The settings have changed since they were kept.
    owes_saving: bool,
    key_works: bool,
    /// When another program last kept us from the key.
    key_tried: Instant,
    /// Windows lets go of Print Screen, and it is waited for until then.
    print_screen_comes_by: Option<Instant>,
    preferences: Preferences,

    source: Arc<dyn ScreenSource>,
    store: JsonFile,
    autostart: RunKey,
    tray: TrayIcon,
    keys: HotkeySlot,
    clipboard: Rc<Clipboard>,
    host: Host,
}

impl App {
    pub fn start(source: Arc<dyn ScreenSource>) -> Result<Self, PortError> {
        let host = Host::new()?;
        let workshop = Rc::new(Workshop::default());
        let store = JsonFile::in_profile();
        let mut settings = store.load();
        // The app may have ended while it waited for the key.
        leave_unused_print_screen(&mut settings, &PrintScreenSwitch::of_windows(), &store);
        let keys = HotkeySlot::new(host.handle());
        let key_works = keys.register(settings.hotkey).is_ok();
        let clipboard = host.clipboard().ok_or(PortError::BadPicture)?;
        let files = Rc::new(SetFolder::in_temp());
        let last = files.clone();
        host.when_session_ends(move || last.take_all_away());
        let pictures = Pictures::new(Tools {
            codec: Rc::new(PngCodec),
            store: files,
            clipboard: clipboard.clone(),
            badge: Rc::new(Disc::new(workshop.clone())),
            heading: strings::set::heading,
        });
        let preferences = Preferences::read();
        let kit = Kit {
            workshop: workshop.clone(),
            source: source.clone(),
            preferences,
        };
        let mut app = Self {
            menu: None,
            menu_left: None,
            page: None,
            farewell: None,
            bench: Bench::new(
                pictures,
                Saver::new(host.waker()),
                Opener::new(host.waker()),
                Reader::new(host.waker()),
                Reader::new(host.waker()),
                kit,
            ),
            session: None,
            long: None,
            wait: None,
            film: None,
            sound: Sound::default(),
            film_copied: None,
            quits_after_film: false,
            web: None,
            webs_leaving: Vec::new(),
            web_words: String::new(),
            browser: Rc::new(Browser::new(host.waker())),
            tidy_at: Some(Instant::now()),
            is_quitting: false,
            tray_next: None,
            settings,
            owes_saving: false,
            key_works,
            key_tried: Instant::now(),
            print_screen_comes_by: None,
            preferences,
            source,
            store,
            autostart: RunKey::of_this_program()?,
            tray: tray_icon(&host, &*workshop.studio()?)?,
            workshop,
            keys,
            clipboard,
            host,
        };
        app.show_tray(TRAY_TRIES);
        app.bench.show_key(app.settings.hotkey.to_string());
        let settings = &app.settings;
        app.bench
            .begin_with(settings.choices.clone(), settings.editor_fills_screen);
        if !app.settings.welcomed || !key_works {
            app.open_settings();
        }
        Ok(app)
    }

    /// Runs after every batch of messages. Says when it wants to run again.
    pub fn turn(&mut self) -> Next {
        let mut next = self.run_once();
        // Some window calls let Windows deliver messages that were sent, such as the end of our
        // clipboard offer. What they queued during the turn is heard now, not at the next message,
        // which may be a long time away.
        while next != Next::Quit
            && let Some(event) = self.host.next_event()
        {
            self.hear(event);
            next = self.run_once();
        }
        next
    }

    fn run_once(&mut self) -> Next {
        while let Some(event) = self.host.next_event() {
            self.hear(event);
        }
        let now = Instant::now();
        let next = self
            .run_menu(now)
            .sooner(self.run_settings(now))
            // After the settings, which can ask for a key at once.
            .sooner(self.run_key(now))
            .sooner(self.run_farewell(now))
            .sooner(self.run_bench(now))
            .sooner(self.run_wait(now))
            .sooner(self.run_capture(now))
            .sooner(self.run_long(now))
            .sooner(self.run_film(now))
            .sooner(self.run_web(now))
            .sooner(self.run_tray(now))
            .sooner(self.tidy(now));
        if self.is_quitting {
            self.host.stop_answering();
            return Next::Quit;
        }
        next
    }

    fn hear(&mut self, event: HostEvent) {
        match event {
            HostEvent::HotkeyPressed => {
                let listening = self.page.as_mut().is_some_and(|p| p.takes_capture_key());
                if !listening {
                    self.capture(Start::Key);
                }
            }
            HostEvent::TrayClicked => self.click_tray(),
            HostEvent::TrayLost => self.show_tray(TRAY_TRIES),
            HostEvent::ScreensChanged => {
                self.session = None;
                self.wait = None;
                self.renew_tray_icon();
                self.menu = None;
                self.page = None;
                self.farewell = None;
                self.bench.screens_changed();
                if let Some(film) = &mut self.film {
                    film.screens_changed();
                }
                if let Some(web) = &mut self.web {
                    web.screens_changed();
                }
                // Its card comes up where it can be seen.
                self.finish_long();
            }
            HostEvent::PreferencesChanged => self.follow_windows(),
            HostEvent::OpenedAgain => self.open_settings(),
            HostEvent::AskedToClose => self.quit(),
            HostEvent::SessionEnds => self.is_quitting = true,
            HostEvent::ClipboardTaken => self.bench.clipboard_taken(),
            HostEvent::Pasted { worked } => {
                self.bench.pasted(worked);
                self.tidy_at = Some(Instant::now() + TIDY_AFTER);
            }
        }
    }

    fn follow_windows(&mut self) {
        let now = Preferences::read();
        if now == self.preferences {
            return;
        }
        self.preferences = now;
        if let Some(menu) = &mut self.menu
            && menu.set_preferences(now).is_err()
        {
            self.menu = None;
        }
        if let Some(page) = &mut self.page
            && page.set_preferences(now).is_err()
        {
            self.page = None;
        }
        if let Some(farewell) = &mut self.farewell
            && farewell.set_preferences(now).is_err()
        {
            self.farewell = None;
        }
        if let Some(long) = &mut self.long {
            long.set_preferences(now);
        }
        if let Some(wait) = &mut self.wait {
            wait.set_preferences(now);
        }
        if let Some(film) = &mut self.film {
            film.set_preferences(now);
        }
        if let Some(web) = &mut self.web {
            web.set_preferences(now);
        }
        self.bench.set_preferences(now);
    }

    fn kit(&self) -> Kit {
        Kit {
            workshop: self.workshop.clone(),
            source: self.source.clone(),
            preferences: self.preferences,
        }
    }

    // The tray

    fn show_tray(&mut self, tries: u8) {
        let done = self.tray.show().is_ok() || tries == 0;
        self.tray_next = (!done).then(|| (Instant::now() + TRY_TRAY_AGAIN, tries - 1));
    }

    fn run_tray(&mut self, now: Instant) -> Next {
        match self.tray_next {
            Some((at, tries)) if now >= at => {
                self.show_tray(tries);
                self.run_tray(now)
            }
            Some((at, _)) => Next::WaitFor(at - now),
            None => Next::Wait,
        }
    }

    // The menu

    fn click_tray(&mut self) {
        let same_click = self
            .menu_left
            .take()
            .is_some_and(|left| left.elapsed() < SAME_CLICK);
        if let Some(menu) = &mut self.menu {
            menu.close();
        } else if !same_click && self.session.is_none() {
            // Without a menu people still have the capture key.
            self.menu = self.open_menu().ok();
        }
    }

    fn open_menu(&mut self) -> Result<Panel<Menu>, PortError> {
        let menu = Menu {
            hotkey: self.settings.hotkey.to_string(),
            delay: self.settings.delay,
            has_latest: self.bench.has_latest(),
            is_recording: self.is_recording(),
        };
        let stand =
            placing::by_the_tray(self.tray.place(), menu.size()).ok_or(PortError::BadPicture)?;
        Panel::open(menu, self.kit(), stand)
    }

    fn run_menu(&mut self, now: Instant) -> Next {
        let Some(menu) = &mut self.menu else {
            return Next::Wait;
        };
        let mut chosen = None;
        for event in menu.events() {
            match event {
                PanelEvent::Chosen(command) => chosen = Some(command),
                PanelEvent::Dismissed | PanelEvent::Closed => menu.close(),
                PanelEvent::Left => {
                    self.menu_left = Some(now);
                    menu.close();
                }
                _ => {}
            }
        }
        if let Some(command) = chosen {
            self.follow(command);
        }
        let Some(menu) = &mut self.menu else {
            return Next::Wait;
        };
        let next = menu.tick(now);
        if menu.is_closed() {
            self.menu = None;
            return Next::Wait;
        }
        next
    }

    fn follow(&mut self, command: MenuCommand) {
        match command {
            MenuCommand::Capture => self.capture(Start::Button),
            MenuCommand::Long => self.capture(Start::LongButton),
            MenuCommand::Video => self.capture(Start::VideoButton),
            MenuCommand::Web => {
                self.open_web();
                self.menu = None;
            }
            MenuCommand::StopVideo => {
                if let Some(film) = &mut self.film {
                    film.stop();
                }
                self.menu = None;
            }
            MenuCommand::Later(delay) => self.capture_later(delay, Take::Seen),
            MenuCommand::Settings => {
                self.open_settings();
                self.menu = None;
            }
            MenuCommand::Quit => {
                self.quit();
                if let Some(menu) = &mut self.menu {
                    menu.close();
                }
            }
            MenuCommand::Latest => {
                let stands = self.bench.text_place();
                let stand = placing::in_the_corner(card::SIZE, stands).map(|stand| Stand {
                    // People who chose this with the keyboard go on with it.
                    keyboard: Keyboard::AtOnce,
                    ..card_stand(stand)
                });
                self.bench.show_latest(stand);
                if let Some(menu) = &mut self.menu {
                    menu.close();
                }
            }
        }
    }

    // The end

    /// Ends the app, unless people would lose something. Then they are asked first.
    fn quit(&mut self) {
        // A question would come up in front of the frozen screens.
        self.session = None;
        self.wait = None;
        // What has been taken so far can still be pasted afterwards.
        self.finish_long();
        if let Some(film) = self.film.as_mut().filter(|film| film.is_busy()) {
            film.stop();
            self.quits_after_film = true;
            return;
        }
        if !self.bench.may_quit() {
            return;
        }
        let pins = self.bench.pins();
        if let Some(farewell) = &self.farewell {
            farewell.raise();
        } else if pins > 0 {
            self.farewell = FarewellWindow::open(self.kit(), pins).ok();
        }
        // If nobody can be asked, the app does what it was told.
        self.is_quitting |= self.farewell.is_none();
    }

    fn run_farewell(&mut self, now: Instant) -> Next {
        let Some(farewell) = &mut self.farewell else {
            return Next::Wait;
        };
        let (answer, next) = farewell.turn(now, self.bench.pins());
        match answer {
            None => return next,
            Some(Answer::Stay) => {}
            Some(Answer::Quit) => self.is_quitting |= self.bench.may_quit(),
        }
        self.farewell = None;
        Next::Frame
    }

    // Settings

    fn open_settings(&mut self) {
        if self.session.is_some() {
            return;
        }
        if let Some(page) = &self.page {
            page.raise();
            return;
        }
        let with = Opening {
            hotkey: self.settings.hotkey,
            key_works: self.key_works,
            autostart: self.autostart.is_on(),
            welcome: !self.settings.welcomed,
        };
        self.page = SettingsWindow::open(self.kit(), with).ok();
        if let Some(page) = &mut self.page
            && self.print_screen_comes_by.is_some()
        {
            page.show_coming();
        }
        if self.page.is_some() && !self.settings.welcomed {
            self.settings.welcomed = true;
            self.remember();
        }
    }

    /// The tray is on the first screen and follows its scale. An icon of another size looks blurred.
    fn renew_tray_icon(&mut self) {
        let scale = tray_scale();
        if self.tray.size().w != scale.px(TRAY_ICON_SIZE)
            && let Ok(studio) = self.workshop.studio()
            && let Ok(mark) = tray_mark(scale, &studio)
        {
            let _ = self.tray.change_icon(mark.size(), mark.argb());
        }
    }

    /// Keeps the settings. If the disk refuses, they still hold until the app closes.
    fn remember(&self) {
        let _ = self.store.save(&self.settings);
    }

    fn run_settings(&mut self, now: Instant) -> Next {
        let wishes = self.page.as_mut().map(SettingsWindow::events);
        for wish in wishes.into_iter().flatten() {
            self.grant(wish);
        }
        let Some(page) = &mut self.page else {
            return Next::Wait;
        };
        let next = page.tick(now);
        if page.is_closed() {
            self.page = None;
            return Next::Wait;
        }
        next
    }

    /// Without a capture key the app is of little use, and the program that has it may let go.
    fn run_key(&mut self, now: Instant) -> Next {
        if let Some(until) = self.print_screen_comes_by {
            return self.wait_for_print_screen(now, until);
        }
        if self.key_works {
            return Next::Wait;
        }
        let wait = TRY_KEY_AGAIN.saturating_sub(now.saturating_duration_since(self.key_tried));
        if !wait.is_zero() {
            return Next::WaitFor(wait);
        }
        self.key_tried = now;
        self.key_works = self.keys.register(self.settings.hotkey).is_ok();
        if !self.key_works {
            return Next::WaitFor(TRY_KEY_AGAIN);
        }
        if let Some(page) = &mut self.page {
            page.key_works();
        }
        Next::Wait
    }

    /// Uses `hotkey` from now on. Says whether that worked.
    fn change_key(&mut self, hotkey: Hotkey) -> bool {
        let change = change_hotkey(&mut self.settings, hotkey, &self.keys, &self.store);
        self.key_works = change.key_works();
        !matches!(change, KeyChange::Taken { .. })
    }

    fn take_print_screen(&mut self) {
        let snipping_tool = PrintScreenSwitch::of_windows();
        if take_print_screen(&mut self.settings, &snipping_tool, &self.store).is_err() {
            shell::open_keyboard_settings();
            self.tray.tell(notice::KEY_STAYS);
            return;
        }
        self.print_screen_comes_by = Some(Instant::now() + PRINT_SCREEN_COMES_IN);
        if let Some(page) = &mut self.page {
            page.show_coming();
        }
    }

    fn wait_for_print_screen(&mut self, now: Instant, until: Instant) -> Next {
        let tried = now.saturating_duration_since(self.key_tried);
        let wait = TRY_PRINT_SCREEN_AGAIN.saturating_sub(tried);
        if !wait.is_zero() {
            return Next::WaitFor(wait);
        }
        self.key_tried = now;
        let came = self.change_key(Hotkey::PRINT_SCREEN);
        if !came && now < until {
            return Next::WaitFor(TRY_PRINT_SCREEN_AGAIN);
        }
        self.stop_waiting();
        self.bench.show_key(self.settings.hotkey.to_string());
        if let Some(page) = &mut self.page {
            page.end_waiting(self.settings.hotkey, self.key_works, came);
        }
        Next::WaitFor(TRY_KEY_AGAIN)
    }

    /// Print Screen came, or another key is the one to use.
    fn stop_waiting(&mut self) {
        self.print_screen_comes_by = None;
        let snipping_tool = PrintScreenSwitch::of_windows();
        leave_unused_print_screen(&mut self.settings, &snipping_tool, &self.store);
    }

    fn grant(&mut self, wish: Wish) {
        match wish {
            Wish::UseKey(hotkey) => {
                let works = self.change_key(hotkey);
                self.stop_waiting();
                self.bench.show_key(self.settings.hotkey.to_string());
                if let Some(page) = &mut self.page {
                    page.show_key(self.settings.hotkey, self.key_works);
                    if !works {
                        page.show_taken(hotkey);
                    }
                }
            }
            Wish::TakePrintScreen => self.take_print_screen(),
            Wish::StartWithWindows(on) => {
                let _ = self.autostart.set(on);
                let is_on = self.autostart.is_on();
                if let Some(page) = &mut self.page {
                    page.show_autostart(is_on);
                }
                if is_on != on {
                    self.tray.tell(notice::AUTOSTART_FAILED);
                }
            }
            Wish::CaptureNow => self.capture(Start::Button),
        }
    }

    // Capturing

    fn is_choosing(&self) -> bool {
        let session = self.session.as_ref();
        session.is_some_and(|s| s.overlay.is_choosing())
    }

    fn capture(&mut self, start: Start) {
        if self.is_choosing() {
            return;
        }
        // The same key that began it also ends it.
        if self.long.is_some() {
            return self.finish_long();
        }
        if let Some(film) = self.film.as_mut().filter(|film| film.is_busy()) {
            return film.stop();
        }
        let waiting = self.wait.take();
        let take = match start {
            // Who presses the key while the time runs is ready earlier.
            Start::Key => waiting.map_or(Take::Seen, |wait| wait.take),
            Start::Button => Take::Seen,
            Start::LongButton => Take::Long,
            Start::VideoButton => Take::Video,
        };
        self.freeze(take, start != Start::Key);
    }

    /// What is open now goes, and the screens freeze after a while.
    fn capture_later(&mut self, delay: Delay, take: Take) {
        if self.long.is_some() {
            return self.finish_long();
        }
        if self.is_recording() {
            return;
        }
        self.clear_the_way();
        if self.settings.delay != delay {
            self.settings.delay = delay;
            self.owes_saving = true;
        }
        let hotkey = self.key_works.then(|| self.settings.hotkey.to_string());
        match WaitWindow::open(self.kit(), delay, take, hotkey) {
            Ok(wait) => self.wait = Some(wait),
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
    }

    fn run_wait(&mut self, now: Instant) -> Next {
        let Some(wait) = &mut self.wait else {
            return Next::Wait;
        };
        let (ended, next) = wait.turn(now);
        let Some(ended) = ended else {
            return next;
        };
        let take = wait.take;
        self.wait = None;
        // Nobody would see the frozen screens before they come back.
        if ended == Waited::Over && !is_locked() {
            self.freeze(take, false);
        }
        Next::Frame
    }

    /// Our own windows never show up in a picture, but they would lie above the frozen screen.
    fn clear_the_way(&mut self) {
        // The last cut may still be showing. Nobody has to wait for it.
        self.session = None;
        self.wait = None;
        // Nothing is being recorded, or this would not have come so far.
        self.film = None;
        self.quits_after_film = false;
        self.menu = None;
        self.page = None;
        self.farewell = None;
        // A page that people look at stays: it may be what they want to capture.
        if let Some(web) = &mut self.web {
            web.make_way();
        }
        self.bench.make_room();
    }

    fn freeze(&mut self, take: Take, by_click: bool) {
        self.clear_the_way();
        let waker = self.host.waker();
        match Session::start(self.kit(), &Desktop, waker, take) {
            Ok(mut session) => {
                if by_click {
                    session.overlay.expect_second_click();
                }
                self.session = Some(session);
            }
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
    }

    fn run_capture(&mut self, now: Instant) -> Next {
        let Some(session) = &mut self.session else {
            // Nobody has to wait for the disk with a frozen screen in front of them.
            if std::mem::take(&mut self.owes_saving) {
                self.remember();
            }
            return Next::Wait;
        };
        match session.turn(now) {
            Ok((Some(OverlayEvent::Chosen(area)), _)) => {
                match session.overlay.take() {
                    Take::Seen => self.finish(area),
                    Take::Long => self.begin_long(area),
                    Take::Video => self.begin_film(area),
                }
                // The bench has run in this turn already. The card and the flight that `finish`
                // started get their first tick at the next frame.
                return Next::Frame;
            }
            Ok((Some(OverlayEvent::Later(delay)), _)) => {
                let take = session.overlay.take();
                self.capture_later(delay, take);
                return Next::Frame;
            }
            Ok((None, next)) if !session.overlay.is_over() => return next,
            Ok(_) => {}
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
        self.session = None;
        // What had to wait for the frozen screens to go comes up now.
        Next::Frame
    }

    /// The picture is ready to paste before the cut is even shown.
    fn finish(&mut self, area: PxRect) {
        let Some(session) = &mut self.session else {
            return;
        };
        let capture = &session.overlay.capture;
        let Ok(picture) = capture.finish(&*self.source, area) else {
            self.session = None;
            self.tray.tell(notice::CAPTURE_FAILED);
            return;
        };
        let middle = area.middle();
        let home = capture.screens().iter().find(|s| s.place.contains(middle));
        let cut = Cut {
            picture,
            area,
            is_seen: true,
            dpi: home.map_or(Scale::ONE, |s| s.scale).dpi(),
            // The desk still shows the frozen screens, so the card looks through to those.
            card: placing::in_the_corner(card::SIZE, self.bench.text_place()).map(|stand| {
                let size = stand.scale.size_px(card::SIZE);
                let place = PxRect::new(stand.corner.x, stand.corner.y, size.w, size.h);
                let behind = capture.finish(&*self.source, place).ok();
                (card_stand(stand), behind)
            }),
        };
        if self.clipboard.is_stuck() {
            // Copying will have to wait for another program. Nobody should have to look at a
            // frozen screen meanwhile.
            self.session = None;
            self.bench.receive(Cut {
                is_seen: false,
                ..cut
            });
            return;
        }
        self.bench.receive(cut);
        session.overlay.snip(area);
    }

    /// The frozen screens go first, so that what lies behind them can move.
    fn begin_long(&mut self, area: PxRect) {
        let Some(session) = self.session.take() else {
            return;
        };
        let screens = session.overlay.capture.screens();
        let middle = area.middle();
        let home = screens.iter().find(|s| s.place.contains(middle));
        let touched = screens.iter().filter(|s| s.place.intersect(area).is_some());
        let part = Part {
            area,
            screen: touched.fold(PxRect::default(), |all, s| all.union(s.place)),
            scale: home.map_or(Scale::ONE, |s| s.scale),
        };
        drop(session);
        match LongWindow::open(self.kit(), part) {
            Ok(long) => self.long = Some(long),
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
    }

    fn run_long(&mut self, now: Instant) -> Next {
        let Some(long) = &mut self.long else {
            return Next::Wait;
        };
        let is_busy_elsewhere = self.menu.is_some()
            || self.page.is_some()
            || self.farewell.is_some()
            || self.web.as_ref().is_some_and(WebWindow::is_typed_in);
        long.leave_keys_to_others(is_busy_elsewhere);
        let (ended, next) = long.turn(now, &*self.source, &Mouse);
        match ended {
            None => return next,
            Some(Ended::Cancelled) => self.long = None,
            Some(Ended::Done) => self.finish_long(),
            Some(Ended::Full) => {
                self.finish_long();
                self.bench.warn(notice::LONG_FULL);
            }
        }
        Next::Frame
    }

    /// Takes what there is so far, the same way as any other picture.
    fn finish_long(&mut self) {
        let Some(long) = self.long.take() else {
            return;
        };
        let (Ok(picture), part) = long.finish(&*self.source) else {
            return self.tray.tell(notice::CAPTURE_FAILED);
        };
        let stand = placing::in_the_corner(card::SIZE, self.bench.text_place());
        self.bench.receive(Cut {
            picture,
            area: part.area,
            // It is longer than what people see there.
            is_seen: false,
            dpi: part.scale.dpi(),
            card: stand.map(|stand| (card_stand(stand), None)),
        });
    }

    // Recording

    fn is_recording(&self) -> bool {
        self.film.as_ref().is_some_and(RecordWindow::is_busy)
    }

    /// Shows the frame and the switches. Nothing is recorded before people say so.
    fn begin_film(&mut self, area: PxRect) {
        let Some(session) = self.session.take() else {
            return;
        };
        // A video is of one screen.
        let shared = |s: &&Screen| s.place.intersect(area).and_then(|r| r.size().area());
        let screens = session.overlay.capture.screens().iter();
        let home = screens.max_by_key(shared).map(|s| (s.place, s.scale));
        drop(session);
        let opened = home
            .ok_or(PortError::BadPicture)
            .and_then(|(screen, scale)| {
                let part = Part {
                    area: area_on(screen, area, LEAST_SIDE),
                    screen,
                    scale,
                };
                let hotkey = self.key_works.then(|| self.settings.hotkey.to_string());
                let waker = self.host.waker();
                RecordWindow::open(self.kit(), part, self.sound, hotkey, camera(waker), waker)
            });
        match opened {
            Ok(film) => self.film = Some(film),
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
    }

    fn run_film(&mut self, now: Instant) -> Next {
        let Some(film) = &mut self.film else {
            return Next::Wait;
        };
        let is_busy_elsewhere = self.menu.is_some()
            || self.page.is_some()
            || self.farewell.is_some()
            || self.web.as_ref().is_some_and(WebWindow::is_typed_in);
        film.leave_keys_to_others(is_busy_elsewhere);
        let (told, next) = film.turn(now);
        self.sound = film.sound();
        let is_busy = film.is_busy();
        let has_failed = film.has_failed();
        let next = if told.is_some() { Next::Frame } else { next };
        match told {
            None => {}
            Some(Told::Made(file)) => {
                let is_stuck = self.clipboard.is_stuck();
                let put = (!is_stuck).then(|| self.clipboard.put_film(&file));
                self.film_copied = put.and_then(Result::ok);
                if let Some(put) = self.film_copied {
                    self.bench.count_other(put);
                }
                film.show_copied(self.film_copied.is_some());
            }
            Some(Told::Deleted) => {
                if let Some(put) = self.film_copied.take() {
                    self.clipboard.take_film_off(put);
                }
            }
            Some(Told::Over) => self.film = None,
        }
        // Something else was copied since.
        if self.film_copied.is_some()
            && self.film_copied != Some(self.clipboard.count())
            && let Some(film) = &mut self.film
        {
            self.film_copied = None;
            film.show_copied(false);
        }
        // Whoever lost a video has to hear of it first.
        if !is_busy && std::mem::take(&mut self.quits_after_film) && !has_failed {
            self.quit();
        }
        next
    }

    // Trying a web page in several sizes

    fn open_web(&mut self) {
        if let Some(web) = self.web.as_mut().filter(|web| !web.is_closing()) {
            return web.raise();
        }
        self.webs_leaving.extend(self.web.take());
        match WebWindow::open(self.kit(), self.browser.clone(), &self.web_words) {
            Ok(web) => self.web = Some(web),
            Err(_) => self.tray.tell(notice::WEB_FAILED),
        }
    }

    fn run_web(&mut self, now: Instant) -> Next {
        // Nothing comes up in front of the frozen screens.
        if self.session.is_some() {
            return Next::Wait;
        }
        let mut next = Next::Wait;
        self.webs_leaving.retain_mut(|web| {
            let (told, more) = web.turn(now, web_window::Desk::default());
            next = next.sooner(more);
            !matches!(told, Some(web_window::Told::Over))
        });
        let desk = web_window::Desk {
            room: self.bench.room(),
            copies: self.bench.copies(),
        };
        let Some(web) = &mut self.web else {
            return next;
        };
        let (told, more) = web.turn(now, desk);
        if self.web_words != web.words() {
            self.web_words = web.words().to_owned();
        }
        match told {
            None => {}
            Some(web_window::Told::Captured {
                pages,
                since,
                is_awaited,
            }) => self.receive_pages(pages, since, is_awaited),
            Some(web_window::Told::NoRoom) => self.tray.tell(notice::NO_ROOM_FOR_PAGES),
            Some(web_window::Told::Over) => self.web = None,
        }
        next.sooner(more)
    }

    /// One page is a picture like any other, and several are a set.
    fn receive_pages(&mut self, mut pages: Vec<Page>, since: Copies, is_awaited: bool) {
        let quietly = self.bench.has_newer(since);
        if pages.len() > 1 {
            // It must not take the letters that people type somewhere else by now.
            let keyboard = if is_awaited {
                Keyboard::AtOnce
            } else {
                Keyboard::WhenClicked
            };
            return self.bench.receive_pages(pages, quietly, keyboard);
        }
        let stand = placing::in_the_corner(card::SIZE, self.bench.text_place()).map(card_stand);
        if let Some(page) = pages.pop() {
            self.bench.receive_page(page, quietly, stand);
        }
    }

    fn run_bench(&mut self, now: Instant) -> Next {
        let is_capturing = self.is_choosing() || self.long.is_some() || self.is_recording();
        let (asks, next) = self.bench.turn(now, is_capturing);
        for ask in asks {
            match ask {
                Ask::Capture => self.capture(Start::Button),
                Ask::Keep(choices) => {
                    self.settings.choices = choices;
                    self.owes_saving = true;
                }
                Ask::FillScreen(fills) => {
                    self.settings.editor_fills_screen = fills;
                    self.owes_saving = true;
                }
                Ask::Tell(words) => self.tray.tell(&words),
                Ask::Quit => self.quit(),
            }
        }
        next
    }

    // Memory

    /// Once nothing moves, gives back everything that only windows need. What is drawn again later,
    /// such as a pin in another theme, starts the wait anew.
    fn tidy(&mut self, now: Instant) -> Next {
        let looking = self.menu.is_some()
            || self.page.is_some()
            || self.farewell.is_some()
            || self.session.is_some()
            || self.long.is_some()
            || self.wait.is_some()
            || self.film.is_some()
            || !self.webs_leaving.is_empty()
            || self.web.as_ref().is_some_and(|web| !web.is_still());
        if looking || !self.bench.is_resting() {
            self.tidy_at = Some(now + TIDY_AFTER);
            return Next::Wait;
        }
        if self.tidy_at.is_none() && self.workshop.is_open() {
            self.tidy_at = Some(now + TIDY_AFTER);
        }
        let Some(at) = self.tidy_at else {
            return Next::Wait;
        };
        if now < at {
            return Next::WaitFor(at - now);
        }
        self.tidy_at = None;
        self.workshop.close();
        self.bench.rest();
        if let Some(web) = &mut self.web {
            web.rest();
        }
        memory::give_back();
        Next::Wait
    }
}

/// How the card comes and goes: out of the corner it stands in.
fn card_stand(stand: Stand) -> Stand {
    Stand {
        anchor: (0.5, 0.8),
        arrives: motion::CARD_ARRIVES,
        leaves: motion::CARD_LEAVES,
        ..stand
    }
}

fn tray_icon(host: &Host, studio: &Studio) -> Result<TrayIcon, PortError> {
    let mark = tray_mark(tray_scale(), studio)?;
    let tip = strings::TRAY_TIP;
    TrayIcon::new(host.handle(), TRAY_MESSAGE, tip, mark.size(), mark.argb())
}

fn tray_scale() -> Scale {
    work_area(PxPoint::default()).map_or(Scale::ONE, |(_, scale)| scale)
}

fn tray_mark(scale: Scale, studio: &Studio) -> Result<Dib, PortError> {
    let side = scale.px(TRAY_ICON_SIZE);
    let mut dib = Dib::new(PxSize::new(side, side))?;
    let all = DipRect::new(0.0, 0.0, TRAY_ICON_SIZE, TRAY_ICON_SIZE);
    studio.paint(&mut dib, scale, PxPoint::default(), |p| icons::mark(p, all))?;
    Ok(dib)
}

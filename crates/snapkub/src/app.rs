//! Puts the parts together and decides what follows from what.

use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use application::{
    change_settings::{KeyChange, change_hotkey},
    ports::{Autostart, ClipboardWriter, HotkeyRegistrar, PictureCodec, PortError, SettingsStore},
    shelf::Shelf,
};
use domain::{
    geometry::{DipRect, PxPoint, PxRect, PxSize, Scale},
    settings::Settings,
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
    preferences::Preferences,
    screens::{Desk, work_area},
    settings_store::JsonFile,
    shell,
    tray::TrayIcon,
    windows_finder::Desktop,
};
use ui::{
    icons,
    menu::{Menu, MenuCommand},
    overlay::{OverlayEvent, Session},
    painter::Studio,
    panel::{Kit, Panel, PanelEvent, View},
    strings::{self, notice},
};

use crate::{
    placing,
    settings_window::{Opening, SettingsWindow, Wish},
};

/// After the last window closes: long enough not to slow down a quick second capture.
const TIDY_AFTER: Duration = Duration::from_millis(400);
/// A click on the tray icon first takes the focus from the menu, which closes it. The same click
/// must not open it again.
const SAME_CLICK: Duration = Duration::from_millis(300);
const TRAY_ICON_SIZE: f32 = 16.0;
/// Right after signing in Explorer may be too busy to take the icon.
const TRY_TRAY_AGAIN: Duration = Duration::from_secs(2);
/// After this many tries Explorer is not running. It sends word when it starts.
const TRAY_TRIES: u8 = 30;

/// Fields are dropped from top to bottom: windows first, the host last, because it still answers
/// for the clipboard while it goes.
pub struct App {
    menu: Option<Panel<Menu>>,
    menu_left: Option<Instant>,
    page: Option<SettingsWindow>,
    session: Option<Session>,
    latest: Option<Rc<Shelf>>,
    /// The drawing tools, kept only while a window is open.
    studio: Option<Rc<Studio>>,
    tidy_at: Option<Instant>,
    is_quitting: bool,
    /// When to offer the tray icon again, and how many tries are left.
    tray_next: Option<(Instant, u8)>,

    settings: Settings,
    key_works: bool,
    preferences: Preferences,

    desk: Arc<Desk>,
    codec: Rc<dyn PictureCodec>,
    store: JsonFile,
    autostart: RunKey,
    tray: TrayIcon,
    keys: HotkeySlot,
    clipboard: Rc<Clipboard>,
    host: Host,
}

impl App {
    pub fn start() -> Result<Self, PortError> {
        let host = Host::new()?;
        let studio = Rc::new(Studio::new()?);
        let store = JsonFile::in_profile();
        let settings = store.load();
        let keys = HotkeySlot::new(host.handle());
        let key_works = keys.register(settings.hotkey).is_ok();
        let mut app = Self {
            menu: None,
            menu_left: None,
            page: None,
            session: None,
            latest: None,
            tidy_at: Some(Instant::now()),
            is_quitting: false,
            tray_next: None,
            settings,
            key_works,
            preferences: Preferences::read(),
            desk: Arc::new(Desk),
            codec: Rc::new(PngCodec),
            store,
            autostart: RunKey,
            tray: tray_icon(&host, &studio)?,
            studio: Some(studio),
            keys,
            clipboard: host.clipboard().ok_or(PortError::BadPicture)?,
            host,
        };
        app.show_tray(TRAY_TRIES);
        if !settings.welcomed || !key_works {
            app.open_settings();
        }
        Ok(app)
    }

    /// Runs after every batch of messages. Says when it wants to run again.
    pub fn turn(&mut self) -> Next {
        while let Some(event) = self.host.next_event() {
            self.hear(event);
        }
        let now = Instant::now();
        let next = self
            .run_menu(now)
            .sooner(self.run_settings(now))
            .sooner(self.run_capture(now))
            .sooner(self.run_tray(now))
            .sooner(self.tidy(now));
        if self.is_quitting { Next::Quit } else { next }
    }

    fn hear(&mut self, event: HostEvent) {
        match event {
            HostEvent::HotkeyPressed => {
                let listening = self.page.as_mut().is_some_and(|p| p.takes_capture_key());
                if !listening {
                    self.capture();
                }
            }
            HostEvent::TrayClicked => self.click_tray(),
            HostEvent::TrayLost => self.show_tray(TRAY_TRIES),
            HostEvent::ScreensChanged => {
                self.session = None;
                self.menu = None;
                self.page = None;
            }
            HostEvent::PreferencesChanged => self.follow_windows(),
            HostEvent::OpenedAgain => self.open_settings(),
            HostEvent::AskedToClose => self.is_quitting = true,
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
    }

    fn kit(&mut self) -> Result<Kit, PortError> {
        let studio = match &self.studio {
            Some(studio) => studio.clone(),
            None => self.studio.insert(Rc::new(Studio::new()?)).clone(),
        };
        Ok(Kit {
            studio,
            source: self.desk.clone(),
            preferences: self.preferences,
        })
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
            // Opening a picture comes with the editor.
            has_latest: false,
        };
        let stand =
            placing::by_the_tray(self.tray.place(), menu.size()).ok_or(PortError::BadPicture)?;
        Panel::open(menu, self.kit()?, stand)
    }

    fn run_menu(&mut self, now: Instant) -> Next {
        let Some(menu) = &mut self.menu else {
            return Next::Wait;
        };
        let mut chosen = None;
        for event in menu.events() {
            match event {
                PanelEvent::Chosen(command) => chosen = Some(command),
                PanelEvent::Dismissed => menu.close(),
                PanelEvent::Left => {
                    self.menu_left = Some(now);
                    menu.close();
                }
                PanelEvent::Key(_) => {}
            }
        }
        if let Some(command) = chosen {
            self.follow(command);
        }
        let Some(menu) = &mut self.menu else {
            return Next::Wait;
        };
        match menu.tick(now) {
            Ok(next) if !menu.is_closed() => next,
            _ => {
                self.menu = None;
                Next::Wait
            }
        }
    }

    fn follow(&mut self, command: MenuCommand) {
        match command {
            MenuCommand::Capture => self.capture(),
            MenuCommand::Settings => {
                self.menu = None;
                self.open_settings();
            }
            MenuCommand::Quit => self.is_quitting = true,
            MenuCommand::Latest => {}
        }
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
        if !self.key_works {
            // The program that held the key may be gone by now.
            self.key_works = self.keys.register(self.settings.hotkey).is_ok();
        }
        let with = Opening {
            hotkey: self.settings.hotkey,
            key_works: self.key_works,
            autostart: self.autostart.is_on(),
            welcome: !self.settings.welcomed,
        };
        self.page = self
            .kit()
            .and_then(|kit| SettingsWindow::open(kit, with))
            .ok();
        if self.page.is_some() && !self.settings.welcomed {
            self.settings.welcomed = true;
            self.remember();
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
        match page.tick(now) {
            Ok(next) if !page.is_closed() => next,
            _ => {
                self.page = None;
                Next::Wait
            }
        }
    }

    fn grant(&mut self, wish: Wish) {
        match wish {
            Wish::UseKey(hotkey) => {
                let change = change_hotkey(&mut self.settings, hotkey, &self.keys, &self.store);
                self.key_works = change.key_works();
                let taken = matches!(change, KeyChange::Taken { .. });
                if let Some(page) = &mut self.page {
                    page.show_key(self.settings.hotkey, !taken);
                }
            }
            Wish::StartWithWindows(on) => {
                let _ = self.autostart.set(on);
                let on = self.autostart.is_on();
                if let Some(page) = &mut self.page {
                    page.show_autostart(on);
                }
            }
            Wish::OpenWindowsSettings => shell::open_keyboard_settings(),
            Wish::CaptureNow => self.capture(),
        }
    }

    // Capturing

    fn capture(&mut self) {
        let is_choosing = |s: &Session| s.overlay.is_choosing();
        if self.session.as_ref().is_some_and(is_choosing) {
            return;
        }
        // The last cut may still be showing. Nobody has to wait for it.
        self.session = None;
        // Our own windows never show up in a picture, but they would lie above the frozen screen.
        self.menu = None;
        self.page = None;
        let eager_hints = self.settings.tips_left > 0;
        let waker = self.host.waker();
        let session = self
            .kit()
            .and_then(|kit| Session::start(kit, &Desktop, waker, eager_hints));
        match session {
            Ok(session) => self.session = Some(session),
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
        if eager_hints {
            self.settings.tips_left -= 1;
            self.remember();
        }
    }

    fn run_capture(&mut self, now: Instant) -> Next {
        let Some(session) = &mut self.session else {
            return Next::Wait;
        };
        match session.turn(now) {
            Ok((Some(OverlayEvent::Chosen(area)), next)) => {
                self.finish(area);
                return next;
            }
            Ok((None, next)) if !session.overlay.is_over() => return next,
            Ok(_) => {}
            Err(_) => self.tray.tell(notice::CAPTURE_FAILED),
        }
        self.session = None;
        Next::Wait
    }

    /// The picture is ready to paste before the cut is even shown.
    fn finish(&mut self, area: PxRect) {
        let Some(session) = &mut self.session else {
            return;
        };
        match session.overlay.capture.finish(&*self.desk, area) {
            Ok(picture) => {
                let shelf = Shelf::new(self.codec.clone(), picture);
                if self.clipboard.offer(shelf.clone()).is_err() {
                    self.tray.tell(notice::COPY_FAILED);
                }
                self.latest = Some(shelf);
                session.overlay.snip(area);
            }
            Err(_) => {
                self.session = None;
                self.tray.tell(notice::CAPTURE_FAILED);
            }
        }
    }

    // Memory

    /// Once nothing is open, gives back everything that only windows need.
    fn tidy(&mut self, now: Instant) -> Next {
        if self.menu.is_some() || self.page.is_some() || self.session.is_some() {
            self.tidy_at = Some(now + TIDY_AFTER);
            return Next::Wait;
        }
        let Some(at) = self.tidy_at else {
            return Next::Wait;
        };
        if now < at {
            return Next::WaitFor(at - now);
        }
        self.tidy_at = None;
        self.studio = None;
        if let Some(latest) = &self.latest {
            // A picture that cannot be packed simply stays as it is.
            let _ = latest.pack();
        }
        memory::give_back();
        Next::Wait
    }
}

fn tray_icon(host: &Host, studio: &Studio) -> Result<TrayIcon, PortError> {
    let scale = work_area(PxPoint::default()).map_or(Scale::ONE, |(_, s)| s);
    let side = scale.px(TRAY_ICON_SIZE);
    let mut dib = Dib::new(PxSize::new(side, side))?;
    let all = DipRect::new(0.0, 0.0, TRAY_ICON_SIZE, TRAY_ICON_SIZE);
    studio.paint(&mut dib, scale, PxPoint::default(), |p| icons::mark(p, all))?;
    let tip = strings::TRAY_TIP;
    TrayIcon::new(host.handle(), TRAY_MESSAGE, tip, dib.size(), dib.argb())
}

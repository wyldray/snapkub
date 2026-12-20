//! UI Automation's own library. It takes a few hundred kilobytes, so it comes in only once somebody
//! listens, and nothing in the program may name its functions the usual way: Windows would load it
//! together with the program then.

use std::{
    ffi::c_void,
    mem::{transmute, transmute_copy},
    sync::OnceLock,
};

use platform::preferences::narrator_may_run;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{
                IRawElementProviderSimple, NotificationKind, NotificationKind_Other,
                NotificationProcessing, NotificationProcessing_MostRecent, UIA_EVENT_ID,
                UIA_PROPERTY_ID,
            },
            WindowsAndMessaging::{
                SPI_GETSCREENREADER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
            },
        },
    },
    core::{BOOL, BSTR, Error, HRESULT, Interface, Result, s, w},
};

type Provider = *mut c_void;

/// Its functions, as `uiautomationcoreapi.h` declares them.
pub struct Library {
    clients_are_listening: unsafe extern "system" fn() -> BOOL,
    return_provider: unsafe extern "system" fn(HWND, WPARAM, LPARAM, Provider) -> LRESULT,
    host_provider: unsafe extern "system" fn(HWND, *mut Provider) -> HRESULT,
    disconnect: unsafe extern "system" fn(Provider) -> HRESULT,
    raise_event: unsafe extern "system" fn(Provider, UIA_EVENT_ID) -> HRESULT,
    raise_change: unsafe extern "system" fn(Provider, UIA_PROPERTY_ID, VARIANT, VARIANT) -> HRESULT,
    raise_notification: unsafe extern "system" fn(
        Provider,
        NotificationKind,
        NotificationProcessing,
        *const u16,
        *const u16,
    ) -> HRESULT,
}

static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();

/// Somebody asked what is on a window, so the library is needed from now on.
pub fn load() -> Option<&'static Library> {
    LIBRARY.get_or_init(Library::find).as_ref()
}

/// The library, if it is here already.
pub fn loaded() -> Option<&'static Library> {
    LIBRARY.get().and_then(Option::as_ref)
}

/// Loads the library if a screen reader seems to run. It may not ask about a window that comes
/// up without the keyboard, and would miss what that window has to say.
pub fn expect_screen_reader() {
    let mut runs = BOOL(0);
    // SAFETY: Windows writes one BOOL into `runs`, which outlives the call.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENREADER,
            0,
            Some((&raw mut runs).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if (asked.is_ok() && runs.as_bool()) || narrator_may_run() {
        load();
    }
}

impl Library {
    // The types are those of the fields. Saying them again could only make them differ.
    #[allow(clippy::missing_transmute_annotations)]
    fn find() -> Option<Self> {
        // SAFETY: the name is a constant, the library comes from the Windows folder only, and it is
        // never unloaded. Each function gets the type that Windows' own header gives it.
        unsafe {
            let library = LoadLibraryExW(
                w!("UIAutomationCore.dll"),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .ok()?;
            let find = |name| GetProcAddress(library, name);
            Some(Self {
                clients_are_listening: transmute(find(s!("UiaClientsAreListening"))?),
                return_provider: transmute(find(s!("UiaReturnRawElementProvider"))?),
                host_provider: transmute(find(s!("UiaHostProviderFromHwnd"))?),
                disconnect: transmute(find(s!("UiaDisconnectProvider"))?),
                raise_event: transmute(find(s!("UiaRaiseAutomationEvent"))?),
                raise_change: transmute(find(s!("UiaRaiseAutomationPropertyChangedEvent"))?),
                raise_notification: transmute(find(s!("UiaRaiseNotificationEvent"))?),
            })
        }
    }

    /// Somebody wants to hear about events.
    pub fn is_heard(&self) -> bool {
        // SAFETY: takes no arguments.
        unsafe { (self.clients_are_listening)() }.as_bool()
    }

    /// The answer to a window's `WM_GETOBJECT`.
    pub fn answer(
        &self,
        window: HWND,
        w: WPARAM,
        l: LPARAM,
        provider: &IRawElementProviderSimple,
    ) -> LRESULT {
        // SAFETY: the window got this message just now, and the provider outlives the call.
        unsafe { (self.return_provider)(window, w, l, provider.as_raw()) }
    }

    /// What Windows itself knows of the window.
    pub fn host(&self, window: HWND) -> Result<IRawElementProviderSimple> {
        let mut host = std::ptr::null_mut();
        // SAFETY: `host` outlives the call. A window that is gone is an error.
        unsafe { (self.host_provider)(window, &mut host) }.ok()?;
        if host.is_null() {
            return Err(Error::empty());
        }
        // SAFETY: what Windows put there is a reference that is ours now.
        Ok(unsafe { IRawElementProviderSimple::from_raw(host) })
    }

    /// The window goes, so the library keeps nothing that it knows of it.
    pub fn forget(&self, window: HWND) {
        // SAFETY: zeros and no provider are how a window says that it goes.
        unsafe { (self.return_provider)(window, WPARAM(0), LPARAM(0), std::ptr::null_mut()) };
    }

    /// Clients that hold this object get errors from now on, and the library lets go of it. There is
    /// nothing left to do when this fails: the object stays until the client has had enough of it.
    pub fn disconnect(&self, provider: &IRawElementProviderSimple) {
        // SAFETY: the provider outlives the call.
        let _ = unsafe { (self.disconnect)(provider.as_raw()) };
    }

    /// The events are only a help, so nobody has to know when one fails.
    pub fn tell(&self, provider: &IRawElementProviderSimple, event: UIA_EVENT_ID) {
        // SAFETY: the provider outlives the call.
        let _ = unsafe { (self.raise_event)(provider.as_raw(), event) };
    }

    pub fn tell_change(
        &self,
        provider: &IRawElementProviderSimple,
        property: UIA_PROPERTY_ID,
        [old, new]: [VARIANT; 2],
    ) {
        // The library only reads them, so they are still ours to free.
        let copy = |value: &VARIANT| {
            // SAFETY: the copy is never dropped, and what it points to lives until the call returns.
            unsafe { transmute_copy(value) }
        };
        // SAFETY: the provider and both values outlive the call.
        let _ = unsafe { (self.raise_change)(provider.as_raw(), property, copy(&old), copy(&new)) };
    }

    pub fn tell_news(&self, provider: &IRawElementProviderSimple, words: &str, activity: &str) {
        let (words, activity) = (BSTR::from(words), BSTR::from(activity));
        // SAFETY: the provider and both texts outlive the call.
        let _ = unsafe {
            (self.raise_notification)(
                provider.as_raw(),
                NotificationKind_Other,
                // What is not true any more is not worth waiting for.
                NotificationProcessing_MostRecent,
                words.as_ptr(),
                activity.as_ptr(),
            )
        };
    }
}

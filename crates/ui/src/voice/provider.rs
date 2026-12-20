//! What UI Automation calls: objects that look things up in the newest scene of their window.
//!
//! Windows calls them whenever it likes, on threads of its own, and also while the app is busy with
//! something else. So they hold no part of the panel, only a key for what they stand for. A press
//! becomes a message to the window, and the panel decides later what comes of it.

// The names are Windows' own, and a `match` on them would be taken for a new variable.
#![allow(non_upper_case_globals)]

use std::{
    collections::HashSet,
    sync::{Arc, Condvar, Mutex, PoisonError},
    thread::{self, ThreadId},
    time::Duration,
};

use domain::geometry::{PxPoint, PxRect};
use windows::{
    Win32::{
        Foundation::{E_OUTOFMEMORY, HWND},
        System::{
            Com::SAFEARRAY,
            Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
            Variant::{VARIANT, VT_I4},
        },
        UI::Accessibility::{
            IInvokeProvider, IInvokeProvider_Impl, IRawElementProviderAdviseEvents,
            IRawElementProviderAdviseEvents_Impl, IRawElementProviderFragment,
            IRawElementProviderFragment_Impl, IRawElementProviderFragmentRoot,
            IRawElementProviderFragmentRoot_Impl, IRawElementProviderSimple,
            IRawElementProviderSimple_Impl, ISelectionItemProvider, ISelectionItemProvider_Impl,
            IToggleProvider, IToggleProvider_Impl, IWindowProvider, IWindowProvider_Impl,
            NavigateDirection, NavigateDirection_FirstChild, NavigateDirection_LastChild,
            NavigateDirection_NextSibling, NavigateDirection_Parent,
            NavigateDirection_PreviousSibling, ProviderOptions, ProviderOptions_ServerSideProvider,
            ToggleState, ToggleState_Off, ToggleState_On, UIA_AcceleratorKeyPropertyId,
            UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId,
            UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED, UIA_E_INVALIDOPERATION,
            UIA_EVENT_ID, UIA_HasKeyboardFocusPropertyId, UIA_HelpTextPropertyId,
            UIA_InvokePatternId, UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId,
            UIA_IsOffscreenPropertyId, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
            UIA_NamePropertyId, UIA_NotificationEventId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
            UIA_PositionInSetPropertyId, UIA_RadioButtonControlTypeId, UIA_SelectionItemPatternId,
            UIA_SizeOfSetPropertyId, UIA_TextControlTypeId, UIA_TogglePatternId,
            UIA_WindowControlTypeId, UIA_WindowPatternId, UiaAppendRuntimeId, UiaRect,
            WindowInteractionState, WindowInteractionState_ReadyForUserInteraction,
            WindowVisualState, WindowVisualState_Minimized, WindowVisualState_Normal,
        },
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongW, IsIconic, WINDOW_EX_STYLE, WS_EX_TOPMOST,
        },
    },
    core::{BOOL, BSTR, Error, HRESULT, IUnknown, IUnknownImpl, Result, implement},
};

use super::{
    library,
    request::{Post, Request},
    scene::{Key, Role, Scene, Thing},
};

/// How long a caller waits for the first scene. The panel makes it as soon as the window has
/// answered, so this only runs out when the app is busy.
const FIRST_SCENE: Duration = Duration::from_millis(200);

/// What the window and the objects that speak for it have in common.
pub struct Shared {
    /// The way to the window.
    pub post: Post,
    /// The thread of the window. It makes the scenes, so it must not wait for one.
    home: ThreadId,
    show: Mutex<Show>,
    begins: Condvar,
    /// What there has ever been an object for. The library may still hold it.
    given: Mutex<HashSet<Key>>,
}

/// Windows calls the objects on any thread, and they are made of nothing else.
const _: () = {
    const fn goes_anywhere<T: Send + Sync>() {}
    goes_anywhere::<Shared>();
};

enum Show {
    /// Somebody has asked, and the panel does not know yet.
    Soon,
    Now(Arc<Scene>),
    /// The window is gone.
    Over,
}

impl Shared {
    pub fn new(window: HWND) -> Arc<Self> {
        Arc::new(Self {
            post: Post::new(window),
            home: thread::current().id(),
            show: Mutex::new(Show::Soon),
            begins: Condvar::new(),
            given: Mutex::default(),
        })
    }

    /// Answers what was there before.
    pub fn show(&self, scene: Arc<Scene>) -> Option<Arc<Scene>> {
        self.turn_to(Show::Now(scene))
    }

    pub fn end(&self) {
        self.turn_to(Show::Over);
    }

    /// Clears the panel, except that everything with an object is there for a last time, without
    /// words and with nothing to do. Answers these objects.
    pub fn farewell(self: &Arc<Self>) -> Vec<IRawElementProviderSimple> {
        let given = std::mem::take(&mut *self.given.lock().unwrap_or_else(PoisonError::into_inner));
        self.show(Arc::new(Scene::of_shadows(given.iter().copied())));
        let parts = given.into_iter().map(|key| provider(self, Some(key)));
        parts.collect()
    }

    fn turn_to(&self, next: Show) -> Option<Arc<Scene>> {
        let before = {
            let mut show = self.show.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*show, Show::Over) {
                return None;
            }
            std::mem::replace(&mut *show, next)
        };
        self.begins.notify_all();
        match before {
            Show::Now(scene) => Some(scene),
            Show::Soon | Show::Over => None,
        }
    }

    /// The newest scene. The lock is free again before anybody looks at it.
    fn scene(&self) -> Result<Arc<Scene>> {
        let mut show = self.show.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*show, Show::Soon) && thread::current().id() != self.home {
            let begins = self
                .begins
                .wait_timeout_while(show, FIRST_SCENE, |show| matches!(show, Show::Soon));
            show = begins.unwrap_or_else(PoisonError::into_inner).0;
        }
        match &*show {
            Show::Now(scene) => Ok(scene.clone()),
            Show::Soon => Ok(Arc::default()),
            Show::Over => Err(not_there()),
        }
    }

    fn options(&self) -> Result<ProviderOptions> {
        self.scene().map(|_| ProviderOptions_ServerSideProvider)
    }

    fn is_minimised(&self) -> bool {
        // SAFETY: a window that is gone is not minimised.
        unsafe { IsIconic(self.post.window()) }.as_bool()
    }

    fn ask(&self, request: Request) -> Result<()> {
        self.post.send(request).map_err(|_| not_there())
    }

    fn part(self: &Arc<Self>, key: Key) -> Part {
        let mut given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        given.insert(key);
        Part {
            shared: self.clone(),
            key,
        }
    }
}

/// The object for the panel itself, or for a thing on it.
pub fn provider(shared: &Arc<Shared>, key: Option<Key>) -> IRawElementProviderSimple {
    match key {
        Some(key) => shared.part(key).into(),
        None => Root(shared.clone()).into(),
    }
}

fn fragment(shared: &Arc<Shared>, key: Option<Key>) -> IRawElementProviderFragment {
    match key {
        Some(key) => shared.part(key).into(),
        None => Root(shared.clone()).into(),
    }
}

/// The panel as a whole. Windows itself knows the rest of what there is to know of a window.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IRawElementProviderAdviseEvents,
    IWindowProvider
)]
struct Root(Arc<Shared>);

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        self.0.options()
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.0.scene()?;
        match pattern {
            UIA_WindowPatternId => Ok(self.to_interface::<IWindowProvider>().into()),
            _ => nothing(),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let scene = self.0.scene()?;
        Ok(match property {
            UIA_NamePropertyId if !scene.title.is_empty() => words(&scene.title),
            UIA_ControlTypePropertyId => UIA_WindowControlTypeId.0.into(),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.0.scene()?;
        let library = library::loaded().ok_or_else(not_there)?;
        library.host(self.0.post.window())
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let scene = self.0.scene()?;
        // Windows itself knows what is around a window.
        let to = end_of(direction, scene.inside(None)).ok_or_else(Error::empty)?;
        Ok(fragment(&self.0, Some(to.key)))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.0.scene()?;
        // Windows gives a window its own.
        nothing()
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.0.scene().map(|scene| rect(scene.place))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.0.scene()?;
        nothing()
    }

    fn SetFocus(&self) -> Result<()> {
        // Windows has already given the window the keyboard by now, if it takes it.
        self.0.scene().map(|_| ())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.0.scene()?;
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let scene = self.0.scene()?;
        let spot = PxPoint::new(x.floor() as i32, y.floor() as i32);
        Ok(fragment(&self.0, scene.at(spot).map(|thing| thing.key)))
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let scene = self.0.scene()?;
        let key = scene.focus.ok_or_else(Error::empty)?;
        Ok(fragment(&self.0, Some(key)))
    }
}

impl IRawElementProviderAdviseEvents_Impl for Root_Impl {
    /// Whoever comes to a panel that is open already has missed what it had to say.
    fn AdviseEventAdded(&self, event: UIA_EVENT_ID, _: *const SAFEARRAY) -> Result<()> {
        if event == UIA_NotificationEventId {
            self.0.ask(Request::Again)?;
        }
        Ok(())
    }

    fn AdviseEventRemoved(&self, _: UIA_EVENT_ID, _: *const SAFEARRAY) -> Result<()> {
        Ok(())
    }
}

/// Windows passes on what a window without a title bar has to say only if it has this.
impl IWindowProvider_Impl for Root_Impl {
    fn SetVisualState(&self, _: WindowVisualState) -> Result<()> {
        self.0.scene()?;
        Err(failure(UIA_E_INVALIDOPERATION))
    }

    fn Close(&self) -> Result<()> {
        self.0.scene()?;
        self.0.ask(Request::Close)
    }

    /// It never takes long until a panel answers again.
    fn WaitForInputIdle(&self, _: i32) -> Result<BOOL> {
        self.0.scene().map(|_| true.into())
    }

    fn CanMaximize(&self) -> Result<BOOL> {
        self.0.scene().map(|_| false.into())
    }

    fn CanMinimize(&self) -> Result<BOOL> {
        self.0.scene().map(|_| false.into())
    }

    fn IsModal(&self) -> Result<BOOL> {
        self.0.scene().map(|_| false.into())
    }

    fn WindowVisualState(&self) -> Result<WindowVisualState> {
        self.0.scene()?;
        Ok(if self.0.is_minimised() {
            WindowVisualState_Minimized
        } else {
            WindowVisualState_Normal
        })
    }

    fn WindowInteractionState(&self) -> Result<WindowInteractionState> {
        let ready = WindowInteractionState_ReadyForUserInteraction;
        self.0.scene().map(|_| ready)
    }

    fn IsTopmost(&self) -> Result<BOOL> {
        self.0.scene()?;
        // SAFETY: a window that is gone has no styles.
        let style = unsafe { GetWindowLongW(self.0.post.window(), GWL_EXSTYLE) };
        let style = WINDOW_EX_STYLE(style.cast_unsigned());
        Ok(style.contains(WS_EX_TOPMOST).into())
    }
}

/// A button, a line of text or some other words on the panel.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider
)]
struct Part {
    shared: Arc<Shared>,
    key: Key,
}

impl Part {
    /// Looks at the thing as it is now, if it is still there.
    fn look<T>(&self, answer: impl FnOnce(&Scene, &Thing) -> Result<T>) -> Result<T> {
        let scene = self.shared.scene()?;
        let thing = scene.find(self.key).ok_or_else(not_there)?;
        answer(&scene, thing)
    }

    /// The number of the button, if there is something to do with it now.
    fn button(&self) -> Result<u32> {
        self.look(|_, thing| match thing.key {
            _ if !thing.works => Err(failure(UIA_E_ELEMENTNOTENABLED)),
            Key::Button(number) if thing.role != Role::Lines => Ok(number),
            _ => Err(failure(UIA_E_INVALIDOPERATION)),
        })
    }

    fn press(&self) -> Result<()> {
        self.shared.ask(Request::Press(self.button()?))
    }

    fn to(&self, key: Option<Key>) -> Result<IRawElementProviderFragment> {
        Ok(fragment(&self.shared, key))
    }
}

impl IRawElementProviderSimple_Impl for Part_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        self.look(|_, _| self.shared.options())
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        let role = self.look(|_, thing| Ok(thing.role))?;
        match (pattern, role) {
            (UIA_InvokePatternId, Role::Button) => {
                Ok(self.to_interface::<IInvokeProvider>().into())
            }
            (UIA_TogglePatternId, Role::Switch(_)) => {
                Ok(self.to_interface::<IToggleProvider>().into())
            }
            (UIA_SelectionItemPatternId, Role::Choice(_)) => {
                Ok(self.to_interface::<ISelectionItemProvider>().into())
            }
            _ => nothing(),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.look(|scene, thing| {
            Ok(match (property, thing.line) {
                (UIA_NamePropertyId, _) => words(&thing.name),
                (UIA_HelpTextPropertyId, _) => words(&thing.hint),
                (UIA_AcceleratorKeyPropertyId, _) => words(&thing.shortcut),
                (UIA_ControlTypePropertyId, _) => kind(thing).0.into(),
                (UIA_IsEnabledPropertyId, _) => thing.works.into(),
                (UIA_IsKeyboardFocusablePropertyId, _) => {
                    (thing.takes_keyboard && thing.works).into()
                }
                (UIA_HasKeyboardFocusPropertyId, _) => (scene.focus == Some(thing.key)).into(),
                (UIA_IsOffscreenPropertyId, _) => {
                    (!thing.is_seen || self.shared.is_minimised()).into()
                }
                (UIA_PositionInSetPropertyId, Some((line, _))) => number(line).into(),
                (UIA_SizeOfSetPropertyId, Some((_, lines))) => number(lines).into(),
                _ => VARIANT::default(),
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.look(|_, _| nothing())
    }
}

impl IRawElementProviderFragment_Impl for Part_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.look(|scene, thing| {
            let place = |t: &&Thing| t.key == self.key;
            let mut beside = scene.inside(thing.inside);
            let to = match direction {
                NavigateDirection_Parent => return self.to(thing.inside),
                NavigateDirection_NextSibling => beside.skip_while(|t| !place(t)).nth(1),
                NavigateDirection_PreviousSibling => {
                    beside.rfind(place).and_then(|_| beside.next_back())
                }
                _ => end_of(direction, scene.inside(Some(self.key))),
            };
            self.to(Some(to.ok_or_else(Error::empty)?.key))
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.look(|_, _| {
            let (sort, number) = match self.key {
                Key::Button(number) => (1, number),
                Key::Note(number) => (2, number),
                Key::Line(number) => (3, number),
            };
            // Windows puts the number of the window in front.
            array(&[UiaAppendRuntimeId as i32, sort, number.cast_signed()])
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.look(|_, thing| Ok(rect(thing.place)))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.look(|_, _| nothing())
    }

    fn SetFocus(&self) -> Result<()> {
        let request = self.look(|_, thing| match thing.key {
            _ if !thing.works => Err(failure(UIA_E_ELEMENTNOTENABLED)),
            Key::Button(number) if thing.takes_keyboard => Ok(Request::Focus(number)),
            Key::Line(number) if thing.takes_keyboard => Ok(Request::Line(number)),
            _ => Err(failure(UIA_E_INVALIDOPERATION)),
        })?;
        self.shared.ask(request)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.look(|_, _| Ok(Root(self.shared.clone()).into()))
    }
}

impl IInvokeProvider_Impl for Part_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Part_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.look(|_, thing| Ok(toggled(thing.role == Role::Switch(true))))
    }
}

impl ISelectionItemProvider_Impl for Part_Impl {
    fn Select(&self) -> Result<()> {
        self.press()
    }

    /// Only one can be picked.
    fn AddToSelection(&self) -> Result<()> {
        self.look(|_, _| Err(failure(UIA_E_INVALIDOPERATION)))
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.look(|_, _| Err(failure(UIA_E_INVALIDOPERATION)))
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.look(|_, thing| Ok((thing.role == Role::Choice(true)).into()))
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.look(|_, _| nothing())
    }
}

pub fn toggled(is_on: bool) -> ToggleState {
    if is_on {
        ToggleState_On
    } else {
        ToggleState_Off
    }
}

fn kind(thing: &Thing) -> UIA_CONTROLTYPE_ID {
    match thing.role {
        // As Windows' own switches do it.
        Role::Button | Role::Switch(_) => UIA_ButtonControlTypeId,
        Role::Choice(_) => UIA_RadioButtonControlTypeId,
        Role::Lines => UIA_ListControlTypeId,
        Role::Words if thing.line.is_some() => UIA_ListItemControlTypeId,
        Role::Words => UIA_TextControlTypeId,
    }
}

/// The first or the last of these.
fn end_of<'a>(
    direction: NavigateDirection,
    mut things: impl DoubleEndedIterator<Item = &'a Thing>,
) -> Option<&'a Thing> {
    match direction {
        NavigateDirection_FirstChild => things.next(),
        NavigateDirection_LastChild => things.next_back(),
        _ => None,
    }
}

fn words(text: &str) -> VARIANT {
    if text.is_empty() {
        return VARIANT::default();
    }
    BSTR::from(text).into()
}

fn number(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn rect(r: PxRect) -> UiaRect {
    UiaRect {
        left: r.x.into(),
        top: r.y.into(),
        width: r.w.into(),
        height: r.h.into(),
    }
}

/// A list of numbers that belongs to whoever gets it.
fn array(numbers: &[i32]) -> Result<*mut SAFEARRAY> {
    // SAFETY: the array holds as many numbers as are put into it, each from a local of its type. It
    // is destroyed if it does not reach the caller.
    unsafe {
        let all = SafeArrayCreateVector(VT_I4, 0, numbers.len() as u32);
        if all.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        for (i, number) in (0..).zip(numbers) {
            if let Err(e) = SafeArrayPutElement(all, &i, (&raw const *number).cast()) {
                let _ = SafeArrayDestroy(all);
                return Err(e);
            }
        }
        Ok(all)
    }
}

/// The call worked, and there is nothing to give.
fn nothing<T>() -> Result<T> {
    Err(Error::empty())
}

fn not_there() -> Error {
    failure(UIA_E_ELEMENTNOTAVAILABLE)
}

fn failure(code: u32) -> Error {
    Error::from_hresult(HRESULT(code.cast_signed()))
}

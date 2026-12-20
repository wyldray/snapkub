//! The side of the screen reader: UI Automation as Windows gives it to any program that asks.

use domain::geometry::PxRect;
use ui::voice::Role;
use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetUBound},
        },
        UI::Accessibility::{
            CUIAutomation8, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
            IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationTreeWalker,
            ToggleState_On, UIA_CONTROLTYPE_ID, UIA_InvokePatternId, UIA_SelectionItemPatternId,
            UIA_TogglePatternId,
        },
    },
    core::{BSTR, Interface, Result},
};

use crate::Answer;

pub struct Client {
    pub automation: IUIAutomation,
    pub walker: IUIAutomationTreeWalker,
}

/// Something on the panel, or the panel itself, as a client holds it.
#[derive(Clone)]
pub struct Element(pub IUIAutomationElement);

/// All that a client can learn of a thing by looking at it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub name: String,
    pub hint: String,
    pub key: String,
    pub kind: UIA_CONTROLTYPE_ID,
    /// What people can do with it, and its state.
    pub role: Option<Role>,
    pub place: PxRect,
    pub works: bool,
    pub is_seen: bool,
    pub takes_keyboard: bool,
    pub has_keyboard: bool,
    /// Which one it is of how many.
    pub line: (i32, i32),
}

pub fn text(words: BSTR) -> String {
    String::from_utf16_lossy(&words)
}

impl Client {
    /// For a thread that does nothing else. It stays in the apartment until it ends.
    pub fn new() -> Answer<Self> {
        // SAFETY: plain calls without pointers. The apartment lives as long as the thread, so
        // everything made in it is released first.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let walker = automation.RawViewWalker()?;
            Ok(Self { automation, walker })
        }
    }

    pub fn window(&self, number: usize) -> Result<Element> {
        // SAFETY: a window that is not there is an error.
        unsafe { self.automation.ElementFromHandle(HWND(number as *mut _)) }.map(Element)
    }

    /// `None` when there is nothing that way.
    fn step(found: Result<IUIAutomationElement>) -> Result<Option<Element>> {
        match found {
            Ok(element) => Ok(Some(Element(element))),
            Err(e) if e.code().is_ok() => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn first(&self, of: &Element) -> Result<Option<Element>> {
        // SAFETY: the element is alive as long as it is borrowed, as in all calls below.
        Self::step(unsafe { self.walker.GetFirstChildElement(&of.0) })
    }

    pub fn last(&self, of: &Element) -> Result<Option<Element>> {
        // SAFETY: as above.
        Self::step(unsafe { self.walker.GetLastChildElement(&of.0) })
    }

    pub fn next(&self, to: &Element) -> Result<Option<Element>> {
        // SAFETY: as above.
        Self::step(unsafe { self.walker.GetNextSiblingElement(&to.0) })
    }

    pub fn previous(&self, to: &Element) -> Result<Option<Element>> {
        // SAFETY: as above.
        Self::step(unsafe { self.walker.GetPreviousSiblingElement(&to.0) })
    }

    pub fn parent(&self, of: &Element) -> Result<Option<Element>> {
        // SAFETY: as above.
        Self::step(unsafe { self.walker.GetParentElement(&of.0) })
    }

    pub fn is_same(&self, one: &Element, other: &Element) -> Result<bool> {
        // SAFETY: as above.
        unsafe { self.automation.CompareElements(&one.0, &other.0) }.map(Into::into)
    }

    /// What is right inside, in order.
    pub fn inside(&self, of: &Element) -> Result<Vec<Element>> {
        let mut all: Vec<Element> = self.first(of)?.into_iter().collect();
        while let Some(next) = all
            .last()
            .map(|last| self.next(last))
            .transpose()?
            .flatten()
        {
            all.push(next);
        }
        Ok(all)
    }

    /// The same from the other end.
    pub fn inside_from_behind(&self, of: &Element) -> Result<Vec<Element>> {
        let mut all: Vec<Element> = self.last(of)?.into_iter().collect();
        while let Some(next) = all
            .last()
            .map(|last| self.previous(last))
            .transpose()?
            .flatten()
        {
            all.push(next);
        }
        all.reverse();
        Ok(all)
    }

    /// The panel and everything on it.
    pub fn walk(&self, window: usize) -> Result<Vec<Element>> {
        let root = self.window(window)?;
        let mut all = self.inside(&root)?;
        if let Some(list) = all.last() {
            let lines = self.inside(list)?;
            all.extend(lines);
        }
        all.push(root);
        Ok(all)
    }

    /// The thing right on the panel that is called so.
    pub fn called(&self, name: &str, window: usize) -> Answer<Element> {
        for element in self.inside(&self.window(window)?)? {
            if element.name()? == name {
                return Ok(element);
            }
        }
        Err(format!("nothing is called {name}").into())
    }
}

impl Element {
    pub fn name(&self) -> Result<String> {
        // SAFETY: the element is alive as long as it is borrowed, as in all calls below.
        unsafe { self.0.CurrentName() }.map(text)
    }

    pub fn look(&self) -> Result<Seen> {
        let e = &self.0;
        // SAFETY: as above. What comes back is a copy.
        unsafe {
            let place = e.CurrentBoundingRectangle()?;
            let (w, h) = (place.right - place.left, place.bottom - place.top);
            Ok(Seen {
                name: self.name()?,
                hint: text(e.CurrentHelpText()?),
                key: text(e.CurrentAcceleratorKey()?),
                kind: e.CurrentControlType()?,
                role: self.role()?,
                place: PxRect::new(place.left, place.top, w, h),
                works: e.CurrentIsEnabled()?.into(),
                is_seen: !e.CurrentIsOffscreen()?.as_bool(),
                takes_keyboard: e.CurrentIsKeyboardFocusable()?.into(),
                has_keyboard: e.CurrentHasKeyboardFocus()?.into(),
                line: self.line()?,
            })
        }
    }

    fn line(&self) -> Result<(i32, i32)> {
        use windows::Win32::UI::Accessibility::IUIAutomationElement4;
        let e: IUIAutomationElement4 = self.0.cast()?;
        // SAFETY: as above.
        unsafe { Ok((e.CurrentPositionInSet()?, e.CurrentSizeOfSet()?)) }
    }

    fn role(&self) -> Result<Option<Role>> {
        let (invoke, toggle, select) = (self.invoker()?, self.switch()?, self.choice()?);
        // SAFETY: as above.
        unsafe {
            Ok(match (invoke, toggle, select) {
                (Some(_), None, None) => Some(Role::Button),
                (None, Some(t), None) => {
                    Some(Role::Switch(t.CurrentToggleState()? == ToggleState_On))
                }
                (None, None, Some(s)) => Some(Role::Choice(s.CurrentIsSelected()?.into())),
                _ => None,
            })
        }
    }

    fn pattern<T>(found: Result<T>) -> Result<Option<T>> {
        match found {
            Ok(pattern) => Ok(Some(pattern)),
            Err(e) if e.code().is_ok() => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn invoker(&self) -> Result<Option<IUIAutomationInvokePattern>> {
        // SAFETY: the number and the type belong together, as in the two below.
        Self::pattern(unsafe { self.0.GetCurrentPatternAs(UIA_InvokePatternId) })
    }

    pub fn switch(&self) -> Result<Option<IUIAutomationTogglePattern>> {
        // SAFETY: as above.
        Self::pattern(unsafe { self.0.GetCurrentPatternAs(UIA_TogglePatternId) })
    }

    pub fn choice(&self) -> Result<Option<IUIAutomationSelectionItemPattern>> {
        // SAFETY: as above.
        Self::pattern(unsafe { self.0.GetCurrentPatternAs(UIA_SelectionItemPatternId) })
    }

    pub fn set_focus(&self) -> Result<()> {
        // SAFETY: as above.
        unsafe { self.0.SetFocus() }
    }

    /// The numbers that tell it from everything else on the desk.
    pub fn runtime_id(&self) -> Result<Vec<i32>> {
        // SAFETY: the array is ours, holds numbers of four bytes, and goes away at the end.
        unsafe {
            let all = self.0.GetRuntimeId()?;
            let numbers = SafeArrayGetUBound(all, 1).and_then(|last| {
                (0..=last)
                    .map(|i| {
                        let mut number = 0i32;
                        SafeArrayGetElement(all, &i, (&raw mut number).cast())?;
                        Ok(number)
                    })
                    .collect()
            });
            SafeArrayDestroy(all)?;
            numbers
        }
    }
}

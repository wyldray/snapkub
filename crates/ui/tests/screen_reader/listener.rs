//! Writes down every event that a client hears about one panel.

#![allow(non_upper_case_globals)]

use std::sync::mpsc::{Receiver, Sender, channel};

use windows::{
    Win32::{
        System::Variant::{VARIANT, VT_BSTR, VT_I4},
        UI::Accessibility::{
            IUIAutomation5, IUIAutomationElement, IUIAutomationEventHandler,
            IUIAutomationEventHandler_Impl, IUIAutomationFocusChangedEventHandler,
            IUIAutomationFocusChangedEventHandler_Impl, IUIAutomationNotificationEventHandler,
            IUIAutomationNotificationEventHandler_Impl, IUIAutomationPropertyChangedEventHandler,
            IUIAutomationPropertyChangedEventHandler_Impl, NotificationKind,
            NotificationProcessing, ToggleState_On, TreeScope_Subtree, UIA_EVENT_ID,
            UIA_NamePropertyId, UIA_PROPERTY_ID, UIA_SelectionItem_ElementSelectedEventId,
            UIA_ToggleToggleStatePropertyId,
        },
    },
    core::{BSTR, Interface, Ref, Result, implement},
};

use crate::{
    Answer, PATIENCE,
    client::{Client, Element, text},
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heard {
    /// The keyboard is on the thing with this name now.
    Keyboard(String),
    Switched(String, bool),
    Picked(String),
    /// The thing is called so from now on.
    Renamed(String),
    News(String),
}

/// What all handlers share.
#[derive(Clone)]
struct Desk {
    /// The process that the panel belongs to.
    program: i32,
    tell: Sender<Heard>,
}

impl Desk {
    fn write(&self, heard: Heard) -> Result<()> {
        let _ = self.tell.send(heard);
        Ok(())
    }
}

#[implement(
    IUIAutomationEventHandler,
    IUIAutomationFocusChangedEventHandler,
    IUIAutomationNotificationEventHandler,
    IUIAutomationPropertyChangedEventHandler
)]
struct Ear(Desk);

fn name(sender: Ref<IUIAutomationElement>) -> Result<String> {
    Element(sender.ok()?.clone()).name()
}

impl IUIAutomationEventHandler_Impl for Ear_Impl {
    fn HandleAutomationEvent(&self, at: Ref<IUIAutomationElement>, _: UIA_EVENT_ID) -> Result<()> {
        self.0.write(Heard::Picked(name(at)?))
    }
}

impl IUIAutomationFocusChangedEventHandler_Impl for Ear_Impl {
    /// Windows only has this for the whole computer. What other programs do is none of our business.
    fn HandleFocusChangedEvent(&self, at: Ref<IUIAutomationElement>) -> Result<()> {
        // SAFETY: the element is alive during the call.
        if unsafe { at.ok()?.CurrentProcessId() }? != self.0.program {
            return Ok(());
        }
        self.0.write(Heard::Keyboard(name(at)?))
    }
}

impl IUIAutomationNotificationEventHandler_Impl for Ear_Impl {
    fn HandleNotificationEvent(
        &self,
        _: Ref<IUIAutomationElement>,
        _: NotificationKind,
        _: NotificationProcessing,
        words: &BSTR,
        _: &BSTR,
    ) -> Result<()> {
        self.0.write(Heard::News(text(words.clone())))
    }
}

impl IUIAutomationPropertyChangedEventHandler_Impl for Ear_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        at: Ref<IUIAutomationElement>,
        property: UIA_PROPERTY_ID,
        new: &VARIANT,
    ) -> Result<()> {
        // SAFETY: the kind says which field of the value holds it.
        let heard = unsafe {
            let value = &new.Anonymous.Anonymous;
            match property {
                UIA_ToggleToggleStatePropertyId if value.vt == VT_I4 => {
                    let is_on = value.Anonymous.lVal == ToggleState_On.0;
                    Heard::Switched(name(at)?, is_on)
                }
                UIA_NamePropertyId if value.vt == VT_BSTR => {
                    Heard::Renamed(text((*value.Anonymous.bstrVal).clone()))
                }
                _ => return Ok(()),
            }
        };
        self.0.write(heard)
    }
}

/// Hears everything there is to hear of one panel, and of nothing else on the computer.
pub struct Listener<'a> {
    client: &'a Client,
    told: Receiver<Heard>,
}

impl Drop for Listener<'_> {
    fn drop(&mut self) {
        // SAFETY: the client is alive. A handler that is gone already is fine.
        let _ = unsafe { self.client.automation.RemoveAllEventHandlers() };
    }
}

impl<'a> Listener<'a> {
    pub fn new(client: &'a Client, panel: &Element) -> Answer<Self> {
        let (tell, told) = channel();
        // SAFETY: the element is alive during the call.
        let program = unsafe { panel.0.CurrentProcessId() }?;
        let ear = || {
            Ear(Desk {
                program,
                tell: tell.clone(),
            })
        };
        let (automation, at) = (&client.automation, &panel.0);
        let keyboard: IUIAutomationFocusChangedEventHandler = ear().into();
        let events: IUIAutomationEventHandler = ear().into();
        let news: IUIAutomationNotificationEventHandler = ear().into();
        let changes: IUIAutomationPropertyChangedEventHandler = ear().into();
        let properties = [UIA_ToggleToggleStatePropertyId, UIA_NamePropertyId];
        // SAFETY: everything that is passed outlives the calls. Windows keeps the handlers itself.
        unsafe {
            let picked = UIA_SelectionItem_ElementSelectedEventId;
            automation.AddAutomationEventHandler(picked, at, TreeScope_Subtree, None, &events)?;
            automation.AddFocusChangedEventHandler(None, &keyboard)?;
            automation.AddPropertyChangedEventHandlerNativeArray(
                at,
                TreeScope_Subtree,
                None,
                &changes,
                &properties,
            )?;
            let newer: IUIAutomation5 = automation.cast()?;
            newer.AddNotificationEventHandler(at, TreeScope_Subtree, None, &news)?;
        }
        Ok(Self { client, told })
    }

    /// Everything up to the last of `ends`, which a test makes happen after all that it looks for.
    pub fn until(&self, ends: &[Heard]) -> Answer<Vec<Heard>> {
        let mut all = Vec::new();
        while !ends.iter().all(|end| all.contains(end)) {
            let next = self.told.recv_timeout(PATIENCE);
            all.push(next.map_err(|_| format!("only heard {all:?}"))?);
        }
        all.retain(|heard| !ends.contains(heard));
        Ok(all)
    }
}

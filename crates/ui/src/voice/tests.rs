//! The objects themselves, called as Windows calls them. What a client makes of them is in
//! `tests/screen_reader`. Hit testing and the keyboard are here, because the hidden stage has neither:
//! Windows finds no window under a point there and never makes one the active one.

use std::{
    sync::mpsc::channel,
    thread,
    time::{Duration, Instant},
};

use domain::geometry::PxRect;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Ole::SafeArrayDestroy,
        UI::Accessibility::{
            IInvokeProvider, IRawElementProviderFragment, IRawElementProviderFragmentRoot,
            IRawElementProviderSimple, ISelectionItemProvider, IToggleProvider, IWindowProvider,
            NavigateDirection_FirstChild, NavigateDirection_LastChild,
            NavigateDirection_NextSibling, NavigateDirection_Parent,
            NavigateDirection_PreviousSibling, UIA_E_ELEMENTNOTAVAILABLE, UIA_InvokePatternId,
            UIA_NamePropertyId, UIA_WindowPatternId, WindowVisualState_Maximized,
        },
    },
    core::{BSTR, HRESULT, Interface, Result},
};

use super::{
    provider::{Shared, provider},
    scene::{Key, Role, Scene, Thing},
};

const GONE: HRESULT = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);

const BUTTON: Key = Key::Button(0);
const LIST: Key = Key::Button(1);
const LINE: Key = Key::Line(0);

fn thing(key: Key, name: &str, place: PxRect) -> Thing {
    Thing {
        key,
        inside: None,
        role: Role::Button,
        name: name.to_owned(),
        hint: String::new(),
        shortcut: String::new(),
        place,
        is_seen: true,
        works: true,
        takes_keyboard: true,
        line: None,
    }
}

/// A button, a line in a list, and a button that is scrolled out of sight.
fn scene() -> Scene {
    let list = PxRect::new(0, 50, 100, 40);
    Scene {
        title: "panel".to_owned(),
        place: PxRect::new(-20, 0, 200, 200),
        things: vec![
            thing(BUTTON, "button", PxRect::new(-10, 0, 40, 20)),
            Thing {
                role: Role::Lines,
                ..thing(LIST, "list", list)
            },
            Thing {
                inside: Some(LIST),
                line: Some((1, 1)),
                role: Role::Words,
                ..thing(LINE, "line", PxRect::new(0, 50, 100, 20))
            },
            Thing {
                is_seen: false,
                ..thing(Key::Button(2), "hidden", PxRect::new(100, 100, 20, 20))
            },
        ],
        focus: None,
        is_active: false,
    }
}

/// Objects that speak for no window at all.
fn shared() -> std::sync::Arc<Shared> {
    Shared::new(HWND::default())
}

fn root(shared: &std::sync::Arc<Shared>) -> IRawElementProviderFragmentRoot {
    provider(shared, None).cast().unwrap()
}

fn name(fragment: &IRawElementProviderFragment) -> String {
    let simple: IRawElementProviderSimple = fragment.cast().unwrap();
    // SAFETY: the object is alive, and a name is always a text.
    unsafe {
        let value = simple.GetPropertyValue(UIA_NamePropertyId).unwrap();
        let text: &BSTR = &value.Anonymous.Anonymous.Anonymous.bstrVal;
        String::from_utf16_lossy(text)
    }
}

#[test]
fn a_point_belongs_to_what_people_see_there() {
    let shared = shared();
    shared.show(scene().into());
    // SAFETY: the object is alive during the call.
    let at = |x, y| name(&unsafe { root(&shared).ElementProviderFromPoint(x, y) }.unwrap());
    assert_eq!(at(0.0, 0.0), "button");
    // Left of the first screen, and right at the edges.
    assert_eq!(at(-9.5, 19.9), "button");
    assert_eq!(at(-10.1, 5.0), "panel");
    assert_eq!(at(0.0, 20.0), "panel");
    // The line lies on its list, which goes on below it.
    assert_eq!(at(50.0, 60.0), "line");
    assert_eq!(at(50.0, 80.0), "list");
    // Nobody sees the button that is there.
    assert_eq!(at(110.0, 110.0), "panel");
    assert_eq!(at(f64::NAN, f64::INFINITY), "panel");
}

#[test]
fn the_panel_knows_what_has_the_keyboard() {
    let shared = shared();
    shared.show(scene().into());
    let root = root(&shared);
    // SAFETY: the object is alive during the call, as below.
    let nothing = unsafe { root.GetFocus() }.unwrap_err();
    assert!(nothing.code().is_ok());
    shared.show(
        Scene {
            focus: Some(LINE),
            is_active: true,
            ..scene()
        }
        .into(),
    );
    // SAFETY: as above.
    assert_eq!(name(&unsafe { root.GetFocus() }.unwrap()), "line");
}

/// Lets a test take an object to another thread, as Windows does.
struct Anywhere<T>(T);

// SAFETY: the objects hold nothing but an `Arc` of `Shared` and a key, which can go to any thread.
unsafe impl<T> Send for Anywhere<T> {}

/// Calls everything that an object can be asked, and answers what came of it.
fn ask_all(object: &IRawElementProviderSimple) -> Vec<Result<()>> {
    let fragment: IRawElementProviderFragment = object.cast().unwrap();
    let mut all = Vec::new();
    // SAFETY: the object is alive. What comes back is released, and an array is ours to destroy.
    unsafe {
        all.push(object.ProviderOptions().map(drop));
        all.push(object.GetPatternProvider(UIA_InvokePatternId).map(drop));
        all.push(object.GetPropertyValue(UIA_NamePropertyId).map(drop));
        all.push(object.HostRawElementProvider().map(drop));
        for way in [
            NavigateDirection_Parent,
            NavigateDirection_FirstChild,
            NavigateDirection_LastChild,
            NavigateDirection_NextSibling,
            NavigateDirection_PreviousSibling,
        ] {
            all.push(fragment.Navigate(way).map(drop));
        }
        let id = fragment.GetRuntimeId();
        all.push(id.and_then(|array| SafeArrayDestroy(array)));
        all.push(fragment.BoundingRectangle().map(drop));
        all.push(fragment.GetEmbeddedFragmentRoots().map(drop));
        all.push(fragment.SetFocus());
        all.push(fragment.FragmentRoot().map(drop));
        if let Ok(root) = object.cast::<IRawElementProviderFragmentRoot>() {
            all.push(root.ElementProviderFromPoint(0.0, 0.0).map(drop));
            all.push(root.GetFocus().map(drop));
        }
        if let Ok(button) = object.cast::<IInvokeProvider>() {
            all.push(button.Invoke());
            let switch: IToggleProvider = button.cast().unwrap();
            all.push(switch.Toggle());
            all.push(switch.ToggleState().map(drop));
            let choice: ISelectionItemProvider = button.cast().unwrap();
            all.push(choice.Select());
            all.push(choice.AddToSelection());
            all.push(choice.RemoveFromSelection());
            all.push(choice.IsSelected().map(drop));
            all.push(choice.SelectionContainer().map(drop));
        }
    }
    all
}

#[test]
fn an_object_that_outlives_its_window_answers_with_an_error_on_every_thread() {
    const LAPS: usize = 200;
    let shared = shared();
    shared.show(scene().into());
    let keys = [None, Some(BUTTON), Some(LIST), Some(LINE)];
    thread::scope(|scope| {
        let (tell, has_begun) = channel();
        for _ in 0..4 {
            let objects = Anywhere(keys.map(|key| provider(&shared, key)));
            let tell = tell.clone();
            scope.spawn(move || {
                let objects = objects;
                // The window goes while they are all asking.
                for lap in 0.. {
                    let answers = objects.0.iter().map(ask_all);
                    let answers: Vec<_> = answers.flatten().collect();
                    let is_over = answers
                        .iter()
                        .all(|a| a.as_ref().is_err_and(|e| e.code() == GONE));
                    if lap == 0 {
                        let _ = tell.send(());
                    }
                    if is_over {
                        break;
                    }
                }
                // From here on there is never anything else.
                for object in objects.0.iter().cycle().take(LAPS) {
                    assert!(
                        ask_all(object)
                            .into_iter()
                            .all(|a| a.unwrap_err().code() == GONE)
                    );
                }
            });
        }
        for _ in 0..4 {
            has_begun.recv().unwrap();
        }
        shared.farewell();
        shared.end();
        // Nothing brings it back.
        shared.show(scene().into());
    });
}

#[test]
fn a_thing_that_went_away_is_gone_and_the_rest_stays() {
    let shared = shared();
    shared.show(scene().into());
    let [button, list] = [BUTTON, LIST].map(|key| provider(&shared, Some(key)));
    let mut fewer = scene();
    fewer.things.retain(|thing| thing.key != BUTTON);
    shared.show(fewer.into());
    assert!(
        ask_all(&button)
            .into_iter()
            .all(|a| a.unwrap_err().code() == GONE)
    );
    // SAFETY: the object is alive during the call.
    assert!(unsafe { list.GetPropertyValue(UIA_NamePropertyId) }.is_ok());
}

#[test]
fn whoever_asks_before_the_first_scene_waits_for_it_but_not_for_ever() {
    let asked = |meanwhile: fn(&Shared)| {
        let shared = shared();
        let object = Anywhere(provider(&shared, None));
        let (tell, is_asking) = channel();
        thread::scope(|scope| {
            let asks = scope.spawn(move || {
                let object = object;
                let began = Instant::now();
                let _ = tell.send(());
                // SAFETY: the object is alive during the call.
                let answer = unsafe {
                    object
                        .0
                        .cast::<IRawElementProviderFragment>()?
                        .BoundingRectangle()
                };
                answer.map(|place| (place.width, began.elapsed()))
            });
            is_asking.recv().unwrap();
            meanwhile(&shared);
            asks.join().unwrap()
        })
    };
    let (width, _) = asked(|shared| {
        shared.show(scene().into());
    })
    .unwrap();
    assert_eq!(width, 200.0);
    let gone = asked(Shared::end).unwrap_err();
    assert_eq!(gone.code(), GONE);
    // Nobody ever says what is on the panel, so there is nothing on it.
    let (width, waited) = asked(|_| {}).unwrap();
    assert_eq!(width, 0.0);
    assert!(
        waited >= Duration::from_millis(150),
        "did not wait: {waited:?}"
    );
}

#[test]
fn the_window_itself_never_waits_for_a_scene() {
    let shared = shared();
    let object = provider(&shared, None);
    let began = Instant::now();
    for _ in 0..1000 {
        // SAFETY: the object is alive during the call.
        unsafe { object.ProviderOptions() }.unwrap();
    }
    // It would take more than three minutes otherwise.
    assert!(began.elapsed() < Duration::from_secs(60));
}

#[test]
fn only_the_panel_itself_stands_for_the_window() {
    let shared = shared();
    shared.show(scene().into());
    let button = provider(&shared, Some(BUTTON));
    // SAFETY: the object is alive during the call.
    let host = unsafe { button.HostRawElementProvider() }.unwrap_err();
    assert!(host.code().is_ok());
}

#[test]
fn a_panel_is_a_window_that_can_only_be_closed() {
    let shared = shared();
    shared.show(scene().into());
    let object = provider(&shared, None);
    // SAFETY: the objects are alive during the calls.
    unsafe {
        let window = object.GetPatternProvider(UIA_WindowPatternId).unwrap();
        let window: IWindowProvider = window.cast().unwrap();
        assert!(!window.CanMaximize().unwrap().as_bool());
        assert!(!window.CanMinimize().unwrap().as_bool());
        assert!(window.SetVisualState(WindowVisualState_Maximized).is_err());
        assert!(!window.IsTopmost().unwrap().as_bool());
        shared.end();
        assert_eq!(window.Close().unwrap_err().code(), GONE);
        assert_eq!(window.IsTopmost().unwrap_err().code(), GONE);
    }
}

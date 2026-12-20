//! What every view has to be able to say, for the tests of the views. Nothing here prints the words
//! of a line: they may be what somebody captured.

use domain::geometry::{PxRect, Scale};

use crate::{
    panel::View,
    voice::{Ground, Numbers, Scene, Thing},
};

/// The scene of `view` as a screen reader gets it, for a panel that people work in.
pub fn scene_of<V: View>(view: &V) -> Scene {
    let ground = Ground {
        place: PxRect::new(100, 100, 1000, 1000),
        scale: Scale::ONE,
        takes_keyboard: true,
        is_active: true,
        focused: None,
    };
    Scene::new(view, &mut Numbers::default(), &ground)
}

/// The panel has a title, and everything on it has a name that is not empty, does not end with a
/// bracket and is not the name of another thing or the title. `state` tells which state it is, if
/// this fails.
pub fn assert_named<V: View>(view: &V, state: &str) -> Scene {
    let scene = scene_of(view);
    assert!(!scene.title.is_empty(), "{state}: the panel has no title");
    let mut names = vec![scene.title.as_str()];
    for thing in scene.things.iter().filter(|t| t.line.is_none()) {
        let name = thing.name.as_str();
        assert!(!name.is_empty(), "{state}: {:?} has no name", thing.key);
        let ends = name.ends_with([')', ']', '}', '）']);
        assert!(
            !ends,
            "{state}: the name of {:?} ends with a bracket",
            thing.key
        );
        assert!(
            !names.contains(&name),
            "{state}: {:?} says {name:?} twice",
            thing.key
        );
        names.push(name);
    }
    scene
}

/// The names of the things that are not lines, in the order they are read.
pub fn names(scene: &Scene) -> Vec<&str> {
    let things = scene.things.iter().filter(|t| t.line.is_none());
    things.map(|t| t.name.as_str()).collect()
}

/// The thing with this name.
pub fn named<'a>(scene: &'a Scene, name: &str) -> &'a Thing {
    scene.things.iter().find(|t| t.name == name).expect(name)
}

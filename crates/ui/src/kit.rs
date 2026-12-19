//! What every window needs from the rest of the app.

use std::{rc::Rc, sync::Arc};

use application::ports::{PortError, ScreenSource};
use platform::preferences::Preferences;

use crate::{
    painter::{Studio, Workshop},
    theme::Theme,
};

#[derive(Clone)]
pub struct Kit {
    pub workshop: Rc<Workshop>,
    pub source: Arc<dyn ScreenSource>,
    pub preferences: Preferences,
}

impl Kit {
    pub fn theme(&self) -> Theme {
        Theme::pick(self.preferences.dark, self.preferences.high_contrast)
    }

    pub fn studio(&self) -> Result<Rc<Studio>, PortError> {
        self.workshop.studio()
    }
}

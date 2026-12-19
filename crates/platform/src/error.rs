use std::io;

use application::ports::PortError;
use windows::core::Error;

/// Names the step that failed and keeps Windows' own code.
pub(crate) trait Step<T> {
    fn step(self, what: &'static str) -> Result<T, PortError>;
}

impl<T> Step<T> for Result<T, Error> {
    fn step(self, what: &'static str) -> Result<T, PortError> {
        self.map_err(|e| PortError::System {
            what,
            code: e.code().0,
        })
    }
}

pub(crate) fn last_error(what: &'static str) -> PortError {
    PortError::System {
        what,
        code: Error::from_thread().code().0,
    }
}

/// The same for what the standard library did.
pub(crate) fn told<T>(what: &'static str, result: io::Result<T>) -> Result<T, PortError> {
    // The error's own text may name a file, so only its number goes on.
    result.map_err(|e| PortError::System {
        what,
        code: e.raw_os_error().unwrap_or(-1),
    })
}

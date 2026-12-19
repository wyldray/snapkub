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

//! What can go wrong while reading text. No message ever holds text, pixels or paths.

use application::ports::PortError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OcrError {
    #[error("a text model could not be loaded")]
    Load,
    #[error("a text model could not be run")]
    Run,
    #[error("a text model gave an answer of an unexpected shape")]
    Shape,
}

impl From<OcrError> for PortError {
    fn from(error: OcrError) -> Self {
        // The port wants a number for the log of whoever calls it. These stay the same on purpose.
        let code = match error {
            OcrError::Load => 1,
            OcrError::Run => 2,
            OcrError::Shape => 3,
        };
        PortError::System {
            what: "reading text",
            code,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_becomes_a_port_error_with_its_own_code() {
        let codes: Vec<Option<i32>> = [OcrError::Load, OcrError::Run, OcrError::Shape]
            .into_iter()
            .map(|e| match PortError::from(e) {
                PortError::System { code, .. } => Some(code),
                _ => None,
            })
            .collect();
        assert_eq!(codes, [Some(1), Some(2), Some(3)]);
    }
}

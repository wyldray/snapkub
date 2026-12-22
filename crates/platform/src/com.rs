//! COM, for the code that needs it on the thread it runs on.

use application::ports::PortError;
use windows::Win32::System::Com::{
    COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx,
    CoUninitialize,
};

use crate::error::Step;

/// COM on this thread, until this is dropped.
pub(crate) struct Com;

impl Com {
    pub(crate) fn start() -> Result<Self, PortError> {
        Self::start_as(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
    }

    /// For objects that Windows calls from threads of its own, as sound and video are.
    pub(crate) fn start_shared() -> Result<Self, PortError> {
        Self::start_as(COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE)
    }

    fn start_as(kind: COINIT) -> Result<Self, PortError> {
        // SAFETY: the matching end is in `Drop`, after everything that uses COM is gone.
        unsafe { CoInitializeEx(None, kind) }
            .ok()
            .step("start COM")?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: matches the successful start on the same thread.
        unsafe { CoUninitialize() };
    }
}

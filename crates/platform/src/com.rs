//! COM, for the code that needs it on the thread it runs on.

use application::ports::PortError;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

use crate::error::Step;

/// COM on this thread, until this is dropped.
pub(crate) struct Com;

impl Com {
    pub(crate) fn start() -> Result<Self, PortError> {
        // SAFETY: the matching end is in `Drop`, after everything that uses COM is gone.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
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

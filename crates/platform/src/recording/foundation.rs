//! Media Foundation, which makes the video.
//!
//! Some editions of Windows come without it. Its libraries are loaded only here, and nothing in the
//! program may name its functions the usual way: the whole app would not start on such a Windows.

use std::{ffi::c_void, mem::transmute, ptr::null_mut};

use application::ports::PortError;
use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMFAttributes, IMFByteStream, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter,
            MF_VERSION, MFSTARTUP_NOSOCKET,
        },
        System::{
            Com::IStream,
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{Error, HRESULT, Interface, PCWSTR, Result, s, w},
};

use crate::error::Step;

type Object = *mut c_void;

/// Its functions, as `mfapi.h` and `mfreadwrite.h` declare them.
pub(super) struct Foundation {
    end: unsafe extern "system" fn() -> HRESULT,
    make_type: unsafe extern "system" fn(*mut Object) -> HRESULT,
    make_sample: unsafe extern "system" fn(*mut Object) -> HRESULT,
    make_buffer: unsafe extern "system" fn(u32, *mut Object) -> HRESULT,
    make_attributes: unsafe extern "system" fn(*mut Object, u32) -> HRESULT,
    make_stream: unsafe extern "system" fn(Object, *mut Object) -> HRESULT,
    make_writer: unsafe extern "system" fn(PCWSTR, Object, Object, *mut Object) -> HRESULT,
}

impl Foundation {
    /// COM runs on this thread for longer than the result lives.
    // The types are those of the fields. Saying them again could only make them differ.
    #[allow(clippy::missing_transmute_annotations)]
    pub(super) fn start() -> std::result::Result<Self, PortError> {
        // SAFETY: the names are constants, the libraries come from the Windows folder only, and they
        // are never unloaded. Each function gets the type that Windows' own headers give it.
        let (start, all) = unsafe {
            let load = |name| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32);
            let platform = load(w!("mfplat.dll")).step("load Media Foundation")?;
            let writers = load(w!("mfreadwrite.dll")).step("load the video writer")?;
            let find = |library, name| {
                GetProcAddress(library, name)
                    .ok_or_else(Error::from_thread)
                    .step("find a function of Media Foundation")
            };
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT =
                transmute(find(platform, s!("MFStartup"))?);
            let all = Self {
                end: transmute(find(platform, s!("MFShutdown"))?),
                make_type: transmute(find(platform, s!("MFCreateMediaType"))?),
                make_sample: transmute(find(platform, s!("MFCreateSample"))?),
                make_buffer: transmute(find(platform, s!("MFCreateMemoryBuffer"))?),
                make_attributes: transmute(find(platform, s!("MFCreateAttributes"))?),
                make_stream: transmute(find(platform, s!("MFCreateMFByteStreamOnStream"))?),
                make_writer: transmute(find(writers, s!("MFCreateSinkWriterFromURL"))?),
            };
            (start, all)
        };
        // SAFETY: takes plain values. The app talks to no network, so neither does this library.
        if let Err(e) = unsafe { start(MF_VERSION, MFSTARTUP_NOSOCKET) }.ok() {
            // What did not start must not be ended.
            std::mem::forget(all);
            return Err(e).step("start Media Foundation");
        }
        Ok(all)
    }

    pub(super) fn media_type(&self) -> Result<IMFMediaType> {
        // SAFETY: the function makes one object of this kind.
        unsafe { made(|out| (self.make_type)(out)) }
    }

    pub(super) fn sample(&self) -> Result<IMFSample> {
        // SAFETY: as above.
        unsafe { made(|out| (self.make_sample)(out)) }
    }

    pub(super) fn buffer(&self, bytes: u32) -> Result<IMFMediaBuffer> {
        // SAFETY: as above.
        unsafe { made(|out| (self.make_buffer)(bytes, out)) }
    }

    pub(super) fn attributes(&self) -> Result<IMFAttributes> {
        // SAFETY: as above. The number is only a first guess of how many there will be.
        unsafe { made(|out| (self.make_attributes)(out, 8)) }
    }

    pub(super) fn byte_stream(&self, stream: &IStream) -> Result<IMFByteStream> {
        // SAFETY: as above. The new object holds on to the stream itself.
        unsafe { made(|out| (self.make_stream)(stream.as_raw(), out)) }
    }

    /// Writes to `to` only. No name means that no file is opened.
    pub(super) fn sink_writer(
        &self,
        to: &IMFByteStream,
        how: &IMFAttributes,
    ) -> Result<IMFSinkWriter> {
        // SAFETY: as above. Both objects outlive the call, and the writer holds on to what it needs.
        unsafe { made(|out| (self.make_writer)(PCWSTR::null(), to.as_raw(), how.as_raw(), out)) }
    }
}

impl Drop for Foundation {
    fn drop(&mut self) {
        // SAFETY: matches the successful start.
        let _ = unsafe { (self.end)() };
    }
}

/// # Safety
/// When `make` succeeds it leaves one reference to a `T`, which is ours.
unsafe fn made<T: Interface>(make: impl FnOnce(*mut Object) -> HRESULT) -> Result<T> {
    let mut object = null_mut();
    make(&mut object).ok()?;
    if object.is_null() {
        return Err(Error::empty());
    }
    // SAFETY: the caller promises it.
    Ok(unsafe { T::from_raw(object) })
}

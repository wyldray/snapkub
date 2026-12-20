//! What this process holds, as Windows counts it.

use windows::{
    Win32::{
        Foundation::HMODULE,
        System::{
            Com::{APTTYPE, APTTYPEQUALIFIER, CoGetApartmentType},
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            ProcessStatus::{
                EnumProcessModules, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
                PROCESS_MEMORY_COUNTERS_EX,
            },
            Threading::{
                GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
                GetProcessHandleCount,
            },
        },
        UI::WindowsAndMessaging::{
            SPI_GETSCREENREADER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
    },
    core::{BOOL, s, w},
};

use crate::Answer;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub handles: u32,
    pub drawing: u32,
    pub windows: u32,
    pub modules: u32,
    /// Bytes that only this process has.
    pub private: usize,
}

impl Counts {
    pub fn now() -> Answer<Self> {
        let mut counts = Self::default();
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of_val(&memory) as u32;
        let mut first = HMODULE::default();
        let mut room = 0;
        // SAFETY: the process is this one, and every pointer is to a local with room for what comes.
        unsafe {
            let me = GetCurrentProcess();
            GetProcessHandleCount(me, &mut counts.handles)?;
            counts.drawing = GetGuiResources(me, GR_GDIOBJECTS);
            counts.windows = GetGuiResources(me, GR_USEROBJECTS);
            EnumProcessModules(me, &mut first, size_of::<HMODULE>() as u32, &mut room)?;
            let memory = (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>();
            GetProcessMemoryInfo(me, memory, size)?;
        }
        counts.modules = room / size_of::<HMODULE>() as u32;
        counts.private = memory.PrivateUsage;
        Ok(counts)
    }

    pub fn print(self) -> String {
        let Self {
            handles,
            drawing,
            windows,
            modules,
            private,
        } = self;
        format!("{handles} {drawing} {windows} {modules} {private}")
    }

    pub fn read(line: &str) -> Answer<Self> {
        let numbers: Vec<usize> = line.split(' ').map(str::parse).collect::<Result<_, _>>()?;
        let [handles, drawing, windows, modules, private] = numbers[..] else {
            return Err("these are no counts".into());
        };
        let small = |n: usize| u32::try_from(n);
        Ok(Self {
            handles: small(handles)?,
            drawing: small(drawing)?,
            windows: small(windows)?,
            modules: small(modules)?,
            private,
        })
    }
}

/// UI Automation's library is in this process.
pub fn is_library_here() -> bool {
    // SAFETY: the name is a constant, and the handle is only compared.
    unsafe { GetModuleHandleW(w!("UIAutomationCore.dll")) }.is_ok()
}

/// Somebody on this computer hears the events of programs. Only for a process that has the library.
pub fn is_anybody_listening() -> Option<bool> {
    // SAFETY: the names are constants, and the function has exactly this type.
    unsafe {
        let library = GetModuleHandleW(w!("UIAutomationCore.dll")).ok()?;
        let ask = GetProcAddress(library, s!("UiaClientsAreListening"))?;
        let ask: unsafe extern "system" fn() -> BOOL = std::mem::transmute(ask);
        Some(ask().as_bool())
    }
}

/// The person at this computer uses a screen reader, so every program has the library.
pub fn is_screen_reader_on() -> bool {
    let mut runs = BOOL(0);
    let room = Some((&raw mut runs).cast());
    // SAFETY: Windows writes one BOOL into `runs`, which outlives the call. Nothing is changed.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENREADER,
            0,
            room,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_ok() && runs.as_bool()
}

/// What COM thinks of this thread.
pub fn apartment() -> String {
    let (mut kind, mut more) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
    // SAFETY: both locals outlive the call.
    match unsafe { CoGetApartmentType(&mut kind, &mut more) } {
        Ok(()) => format!("{} {}", kind.0, more.0),
        Err(e) => format!("{:x}", e.code().0),
    }
}

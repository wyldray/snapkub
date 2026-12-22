//! Limits that Windows holds a process to that we started.

use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Child,
    time::Duration,
};

use application::ports::PortError;
use windows::Win32::{
    Foundation::HANDLE,
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_LIMIT_PROCESS_TIME,
        JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    },
};

use crate::error::Step;

/// A process in it never takes more than the limits allow, for as long as it runs.
pub(crate) struct Job(OwnedHandle);

pub(crate) struct Limits {
    /// In bytes.
    pub(crate) memory: usize,
    /// Time on the processor.
    pub(crate) work: Option<Duration>,
    /// The process ends when the job is dropped, and so when this process ends in any way.
    pub(crate) ends_with_us: bool,
}

impl Job {
    pub(crate) fn new(limits: Limits) -> Result<Self, PortError> {
        // It has no reason to start anything, and after a crash nobody asks people about it.
        let mut flags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        if limits.work.is_some() {
            flags |= JOB_OBJECT_LIMIT_PROCESS_TIME;
        }
        if limits.ends_with_us {
            flags |= JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                // In steps of 100 nanoseconds.
                PerProcessUserTimeLimit: limits.work.map_or(0, |t| t.as_millis() as i64 * 10_000),
                LimitFlags: flags,
                ActiveProcessLimit: 1,
                ..Default::default()
            },
            ProcessMemoryLimit: limits.memory,
            ..Default::default()
        };
        // SAFETY: the new handle has no other owner, and the limits outlive the call that reads
        // them and have the size that is given.
        unsafe {
            let job = CreateJobObjectW(None, None).step("make a job")?;
            let job = OwnedHandle::from_raw_handle(job.0);
            SetInformationJobObject(
                HANDLE(job.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
            .step("set the limits of a job")?;
            Ok(Self(job))
        }
    }

    pub(crate) fn take_in(&self, child: &Child) -> Result<(), PortError> {
        // SAFETY: both handles are open for as long as they are borrowed.
        unsafe {
            AssignProcessToJobObject(
                HANDLE(self.0.as_raw_handle()),
                HANDLE(child.as_raw_handle()),
            )
        }
        .step("put a process into its job")
    }

    /// Ends the process at once.
    pub(crate) fn end(&self) {
        // SAFETY: the handle is open, and only a process that we started is in the job.
        unsafe {
            let _ = TerminateJobObject(HANDLE(self.0.as_raw_handle()), 1);
        }
    }
}

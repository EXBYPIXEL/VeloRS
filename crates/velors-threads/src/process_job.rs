//! Start a Windows child with its entire process tree owned by one job.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// Owns a non-inheritable job handle. Dropping it terminates every process in the job.
pub struct ProcessJob(OwnedHandle);

impl ProcessJob {
    /// Start the child suspended so it cannot start helpers before joining the job.
    pub fn spawn(mut command: Command) -> io::Result<(Child, Self)> {
        let job = Self::new()?;
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
        let mut child = command.spawn()?;
        let started = job.assign(&child).and_then(|()| resume(child.id()));
        if let Err(err) = started {
            drop(job);
            // Assignment itself can fail, leaving the child suspended outside the job.
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        Ok((child, job))
    }

    fn new() -> io::Result<Self> {
        // SAFETY: null attributes and name request an anonymous, non-inheritable job.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateJobObjectW returned a new owned handle.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the job is open and the pointer and size match the information class.
        let set = unsafe {
            SetInformationJobObject(
                job.0.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    fn assign(&self, child: &Child) -> io::Result<()> {
        // SAFETY: self and child own the respective handles during this call.
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn resume(pid: u32) -> io::Result<()> {
    // Command retains the process handle but closes the initial thread handle.
    // SAFETY: a thread snapshot accepts zero for the process ID.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the snapshot is a newly owned handle.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot is open and entry is correctly sized for the call.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: access is limited to querying the listed thread's owner
            // and resuming it.
            let thread = unsafe {
                OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                    0,
                    entry.th32ThreadID,
                )
            };
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: OpenThread returned a new owned handle with the
            // requested access.
            let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
            // The snapshot is stale by now: if the child's thread ended
            // after it was taken, its ID may have been reused by a thread
            // of another process, which must not be resumed in its place.
            // SAFETY: the thread handle is open and has
            // THREAD_QUERY_LIMITED_INFORMATION access.
            let owner_pid = unsafe { GetProcessIdOfThread(thread.as_raw_handle()) };
            if owner_pid == 0 {
                return Err(io::Error::last_os_error());
            }
            check_thread_owner(owner_pid, pid)?;
            // SAFETY: the thread handle is open and has THREAD_SUSPEND_RESUME access.
            return match unsafe { ResumeThread(thread.as_raw_handle()) } {
                1 => Ok(()),
                u32::MAX => Err(io::Error::last_os_error()),
                _ => Err(io::Error::other(
                    "unexpected suspended process thread state",
                )),
            };
        }
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        // SAFETY: the snapshot is open and entry is correctly sized for the call.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) } != 0;
    }
    Err(io::Error::other("suspended process thread was not found"))
}

fn check_thread_owner(owner_pid: u32, pid: u32) -> io::Result<()> {
    if owner_pid == pid {
        Ok(())
    } else {
        Err(io::Error::other(
            "suspended process thread changed owner before resume",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_owner_check_accepts_the_childs_thread() {
        assert!(check_thread_owner(42, 42).is_ok());
    }

    #[test]
    fn thread_owner_check_rejects_a_reused_thread_id() {
        let err = check_thread_owner(43, 42).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert!(
            err.to_string()
                .contains("changed owner before resume"),
            "{err}"
        );
    }
}

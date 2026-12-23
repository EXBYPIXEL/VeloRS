//! macOS extended ACL inspection through an open file descriptor.

use std::ffi::{c_int, c_uint, c_void};
use std::io;
use std::os::fd::{AsRawFd as _, BorrowedFd};
use std::ptr;

// Darwin's <sys/acl.h>.
const ACL_TYPE_EXTENDED: c_uint = 0x100;
const ACL_FIRST_ENTRY: c_int = 0;

unsafe extern "C" {
    fn acl_get_fd_np(fd: c_int, acl_type: c_uint) -> *mut c_void;
    fn acl_get_entry(acl: *mut c_void, entry_id: c_int, entry: *mut *mut c_void) -> c_int;
    fn acl_free(acl: *mut c_void) -> c_int;
}

/// Check whether the open file or directory has any entries in its extended ACL.
pub fn has_extended_acl_entries(fd: BorrowedFd<'_>) -> io::Result<bool> {
    // SAFETY: The borrowed descriptor stays open throughout the call.
    let acl = unsafe { acl_get_fd_np(fd.as_raw_fd(), ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            // Darwin reports ENOENT for an absent ACL.
            Some(libc::ENOENT | libc::ENOTSUP | libc::EOPNOTSUPP) => Ok(false),
            _ => Err(err),
        };
    }

    let mut entry = ptr::null_mut();
    // SAFETY: The system returned a live ACL and entry points to writable storage.
    let code = unsafe { acl_get_entry(acl, ACL_FIRST_ENTRY, &mut entry) };
    // errno is only meaningful when acl_get_entry returns -1; capture it before
    // acl_free can overwrite it, and let the classifier ignore it otherwise.
    let result = first_entry_result(code, entry.is_null(), io::Error::last_os_error());
    // SAFETY: This releases the ACL returned by acl_get_fd_np exactly once.
    unsafe { acl_free(acl) };
    result
}

/// Interpret `acl_get_entry(ACL_FIRST_ENTRY)` strictly by its Darwin contract:
/// 0 with an entry means the ACL has entries, -1 with `EINVAL` means a valid
/// ACL has none, and -1 with any other errno is a real failure. Anything
/// else (a success that produced no entry, or a return value other than 0/-1)
/// is inconsistent, so it must not be resolved through whatever stale errno
/// happens to be set — a leftover `EINVAL` would otherwise mask an entry that
/// is actually present as "no ACL".
fn first_entry_result(result: c_int, entry_is_null: bool, err: io::Error) -> io::Result<bool> {
    match result {
        0 if !entry_is_null => Ok(true),
        // Darwin reports EINVAL when ACL_FIRST_ENTRY on a valid ACL finds no entry.
        -1 if err.raw_os_error() == Some(libc::EINVAL) => Ok(false),
        -1 => Err(err),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "acl_get_entry returned an inconsistent result",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::first_entry_result;
    use std::io;

    fn os_error(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    #[test]
    fn present_entry_ignores_stale_errno() {
        assert!(first_entry_result(0, false, os_error(libc::EINVAL)).unwrap());
    }

    #[test]
    fn empty_acl_is_no_entries() {
        assert!(!first_entry_result(-1, true, os_error(libc::EINVAL)).unwrap());
    }

    #[test]
    fn other_failure_propagates_errno() {
        let err = first_entry_result(-1, true, os_error(libc::EACCES)).unwrap_err();
        assert_eq!(err.raw_os_error(), Some(libc::EACCES));
    }

    #[test]
    fn success_without_entry_is_an_error_not_entries() {
        let err = first_entry_result(0, true, os_error(libc::EINVAL)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn unexpected_return_is_not_masked_by_stale_einval() {
        // Regression: previously any non-zero result was read through errno,
        // so a stale EINVAL turned this into Ok(false) ("no ACL entries").
        for code in [1, -2] {
            let err = first_entry_result(code, false, os_error(libc::EINVAL)).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        }
    }
}

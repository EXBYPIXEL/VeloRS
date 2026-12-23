//! Windows file publication and removal through open handles.

use std::io;
use std::mem::{offset_of, size_of, size_of_val};
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle};
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
};
use windows_sys::Win32::Foundation::{HANDLE, RtlNtStatusToDosError};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

// FILE_RENAME_INFORMATION ends in a variable-length UTF-16 name.
#[repr(C)]
struct RenameBuffer {
    replace: u32,
    root: HANDLE,
    name_bytes: u32,
    name: [u16; 256],
}

const _: () =
    assert!(offset_of!(RenameBuffer, root) == offset_of!(FILE_RENAME_INFORMATION, RootDirectory));
const _: () = assert!(
    offset_of!(RenameBuffer, name_bytes) == offset_of!(FILE_RENAME_INFORMATION, FileNameLength)
);
const _: () =
    assert!(offset_of!(RenameBuffer, name) == offset_of!(FILE_RENAME_INFORMATION, FileName));

/// Whether `name` is one file name the published file can be opened by
/// afterwards. The NT rename below takes the name relative to a directory
/// handle, so it bypasses the Win32 name rules: it would happily create a
/// reserved device name (`CON`, `aux.txt`, `COM1`) or a name ending in a dot
/// or space, which ordinary Win32 opens then resolve to a device or to the
/// stripped name instead of the published file. Reject those up front, with
/// the separators and stream colon that would make it more than one name,
/// and the remaining characters Win32 forbids in a file name (`<>"|?*` and
/// the control characters), which it likewise cannot open literally.
fn is_publishable_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['\\', '/', ':', '<', '>', '"', '|', '?', '*'])
        || name.bytes().any(|byte| byte < 0x20)
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(['.', ' ']);
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || (stem.len() == 4
            && (stem.as_bytes()[..3].eq_ignore_ascii_case(b"COM")
                || stem.as_bytes()[..3].eq_ignore_ascii_case(b"LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    !reserved
}

/// Rename the file relative to an open destination directory. The source handle
/// needs DELETE access. The destination name must be one file name.
pub fn rename_new(
    file: BorrowedHandle<'_>,
    target: BorrowedHandle<'_>,
    name: &str,
) -> io::Result<()> {
    if !is_publishable_name(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut info = RenameBuffer {
        replace: 0,
        root: target.as_raw_handle(),
        name_bytes: 0,
        name: [0; 256],
    };
    for (index, col) in name.encode_utf16().enumerate() {
        *info
            .name
            .get_mut(index)
            .ok_or(io::ErrorKind::InvalidInput)? = col;
        info.name_bytes += size_of::<u16>() as u32;
    }
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: both handles and the correctly laid out buffers are live during
    // the synchronous call. The kernel receives a basename relative to target.
    let result = unsafe {
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut status,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
            FileRenameInformation,
        )
    };
    if result < 0 {
        // SAFETY: this maps the status value returned by NtSetInformationFile.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(result) } as i32,
        ));
    }
    Ok(())
}

/// Delete the file or empty directory when its remaining handles close.
pub fn delete_on_close(file: &impl AsHandle) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the borrow keeps the handle open and the disposition stays live
    // with the size required for this information class.
    let result = unsafe {
        SetFileInformationByHandle(
            file.as_handle().as_raw_handle(),
            FileDispositionInfo,
            (&raw const disposition).cast(),
            size_of_val(&disposition) as u32,
        )
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_publishable_name;

    #[test]
    fn reserved_and_stripped_names_are_not_publishable() {
        // Names the NT rename would create but Win32 opens cannot reach as
        // that file: reserved devices (any case, with an extension) and
        // names Win32 strips a trailing dot or space from.
        for name in [
            "CON",
            "aux.txt",
            "Nul",
            "COM1",
            "lpt9.dat",
            "con .txt",
            "report.",
            "report ",
            ".",
            "..",
            "",
            "a/b",
            "a\\b",
            "a:b",
            // Characters Win32 forbids in a file name, which the NT rename
            // would create but a Win32 open cannot name literally.
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "a\u{1}b",
            "a\tb",
            "a\nb",
        ] {
            assert!(!is_publishable_name(name), "{name:?} must be rejected");
        }
        // Ordinary names stay publishable, including lookalikes of devices
        // and a four-byte non-ASCII stem the COM/LPT check must not slice.
        for name in [
            "console.txt",
            "com0",
            "com10",
            "auxiliary",
            ".hidden",
            "éé",
            "report (final)+v2.txt",
        ] {
            assert!(is_publishable_name(name), "{name:?} must be accepted");
        }
    }
}

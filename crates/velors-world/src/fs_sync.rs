//! Making a rename durable: the folder that holds the renamed file synced.
use std::io;
use std::path::Path;

/// `folder` synced, so the renames into it are on the disk before what
/// depends on them is written. A no-op on Windows: a directory cannot be
/// opened and synced there the way POSIX allows, so a rename there stays
/// only as durable as NTFS's journal makes it.
///
/// A path that is not a folder is an error, never a silent success:
/// syncing the file (or FIFO, or device) that sits where the folder was
/// expected makes no rename durable, and reporting it synced would let a
/// caller acknowledge a save the disk may still lose.
pub fn sync_dir(folder: &Path) -> io::Result<()> {
    // A bare file name's parent is "": the working directory.
    let folder = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    #[cfg(unix)]
    sync_dir_unix(folder)?;
    #[cfg(not(unix))]
    check_folder(folder)?;
    // Recorded only once the folder is synced (or the filesystem has
    // refused, below): recording first let a failed sync pass the tests
    // that check which folders a caller synced.
    #[cfg(test)]
    SYNCED.with(|synced| synced.borrow_mut().push(folder.to_owned()));
    Ok(())
}

/// The non-Unix half of `sync_dir`: no folder handle can be synced
/// there, but the path must still be a folder that exists -- a missing
/// or inaccessible one is the caller's error, never a silent success
/// (the metadata error used to be swallowed, so a vanished folder
/// reported itself synced). Also the Unix fallback when a filesystem
/// refuses the directory open itself (see `open_error`), so it is
/// compiled everywhere.
fn check_folder(folder: &Path) -> io::Result<()> {
    match std::fs::metadata(folder) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(not_a_folder(folder)),
        Err(error) => Err(error),
    }
}

fn not_a_folder(folder: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotADirectory,
        format!("{} is not a folder", folder.display()),
    )
}

/// Some filesystems (network and FUSE ones among them) refuse to sync a
/// directory, at the open or at the sync itself. A rename there is as
/// durable as they make it; failing every upgrade and new world over it
/// would be worse.
#[cfg(any(unix, test))]
fn sync_refused(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
    )
}

/// `op` again while a signal interrupts it: an interrupted open or fsync
/// has not failed, and the save it guards should not fail either.
#[cfg(any(unix, test))]
fn retry_interrupted<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match op() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            result => return result,
        }
    }
}

/// What a failed directory open means. A filesystem refusing the open
/// (`sync_refused`) is tolerated only once the path is proven to be a
/// real folder: tolerating it blindly reported a missing folder -- or
/// a plain file sitting where the folder was expected -- as synced on
/// any filesystem that answers the `O_DIRECTORY` open with `EINVAL` or
/// `EOPNOTSUPP`, breaking `sync_dir`'s never-a-silent-success rule.
/// Even then it is not merely tolerated: the refusal may be of the
/// `O_DIRECTORY` flag, not of syncing, so `sync_dir_fallback` retries
/// the sync without that flag before giving up on durability --
/// reporting success without ever syncing let a caller acknowledge a
/// save whose rename the disk could still lose. Other errors keep
/// their kind, with `ENOTDIR` reworded to name the path. Compiled
/// under `test` everywhere so the refusal logic is exercised on
/// non-Unix CI too.
#[cfg(any(unix, test))]
fn open_error(folder: &Path, error: io::Error) -> io::Result<()> {
    if sync_refused(&error) {
        check_folder(folder)?;
        sync_dir_fallback(folder)
    } else if error.kind() == io::ErrorKind::NotADirectory {
        Err(not_a_folder(folder))
    } else {
        Err(error)
    }
}

/// The opened handle proven to be a folder before it is synced: the
/// path checks race a swap, and a filesystem may let `O_DIRECTORY`
/// through, so the handle itself -- the thing about to be synced --
/// is what must be a folder, never a file or device in its place.
#[cfg(unix)]
fn ensure_open_folder(folder: &Path, file: &std::fs::File) -> io::Result<()> {
    if file.metadata()?.is_dir() {
        Ok(())
    } else {
        Err(not_a_folder(folder))
    }
}

/// What a failed fallback open means. A second refusal -- the
/// filesystem will not open the folder at all -- is tolerated only
/// once `folder` is re-proven to still be a real folder: the check in
/// `open_error` raced this open, and tolerating blindly reported a
/// folder swapped for a file, or removed, as synced. Other errors
/// keep their kind. Compiled under `test` everywhere, like
/// `open_error`, so the refusal logic is exercised on non-Unix CI too.
#[cfg(any(unix, test))]
fn fallback_open_error(folder: &Path, error: io::Error) -> io::Result<()> {
    if sync_refused(&error) {
        check_folder(folder)
    } else {
        Err(error)
    }
}

/// The fallback when the `O_DIRECTORY` open was refused but `folder`
/// is a real folder: open it without `O_DIRECTORY` and sync that
/// handle. `O_NONBLOCK` stays, so a FIFO swapped in after the folder
/// check cannot block the open, and the handle itself is checked to
/// be a folder before it is synced, so the swap cannot get a file or
/// device synced in the folder's place either. Only a second refusal
/// is tolerated, and only for a folder re-proven to still be one
/// (see `fallback_open_error`).
#[cfg(unix)]
fn sync_dir_fallback(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    let file = match retry_interrupted(|| options.open(folder)) {
        Ok(file) => file,
        Err(error) => return fallback_open_error(folder, error),
    };
    ensure_open_folder(folder, &file)?;
    sync_open_dir(&file)
}

/// Non-Unix has no folder handle to fall back to; the folder check in
/// `open_error` is the whole of it. Compiled only under `test`, where
/// `open_error` itself is compiled on non-Unix.
#[cfg(all(not(unix), test))]
fn sync_dir_fallback(folder: &Path) -> io::Result<()> {
    check_folder(folder)
}

/// An opened folder synced, a filesystem refusing the sync itself
/// tolerated (see `sync_refused`).
#[cfg(unix)]
fn sync_open_dir(file: &std::fs::File) -> io::Result<()> {
    match retry_interrupted(|| file.sync_all()) {
        Err(error) if sync_refused(&error) => Ok(()),
        result => result,
    }
}

#[cfg(unix)]
fn sync_dir_unix(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_DIRECTORY: a file, FIFO or device at `folder` fails the open
    // (ENOTDIR) instead of being opened and synced in the folder's place
    // -- a FIFO's plain read open would block besides. O_NONBLOCK keeps
    // a special file from blocking the open on a filesystem that lets
    // O_DIRECTORY through, and the handle check below catches that
    // filesystem: without it the file it let through was synced and
    // reported as the folder, exactly what the fallback already
    // refused to do.
    let mut options = std::fs::OpenOptions::new();
    options.read(true).custom_flags(
        (rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::NONBLOCK).bits() as i32,
    );
    let file = match retry_interrupted(|| options.open(folder)) {
        Ok(file) => file,
        Err(error) => return open_error(folder, error),
    };
    ensure_open_folder(folder, &file)?;
    sync_open_dir(&file)
}

#[cfg(test)]
thread_local! {
    /// The folders this thread synced, for tests that check which.
    pub(crate) static SYNCED: std::cell::RefCell<Vec<std::path::PathBuf>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syncs_a_real_folder_and_records_it() {
        SYNCED.with(|s| s.borrow_mut().clear());
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        sync_dir(&dir).unwrap();
        assert_eq!(SYNCED.with(|s| s.take()), vec![dir.clone()]);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn empty_folder_means_the_working_directory() {
        SYNCED.with(|s| s.borrow_mut().clear());
        sync_dir(Path::new("")).unwrap();
        assert_eq!(
            SYNCED.with(|s| s.take()),
            vec![std::path::PathBuf::from(".")]
        );
    }

    #[test]
    fn a_missing_folder_is_an_error_not_a_silent_skip() {
        SYNCED.with(|s| s.borrow_mut().clear());
        let missing = std::env::temp_dir().join(format!(
            "velors-fs-sync-missing-{}",
            std::process::id()
        ));
        let error = sync_dir(&missing).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(SYNCED.with(|s| s.take()).is_empty());
    }

    /// A regular file where the folder was expected: syncing the file
    /// itself makes no rename into its folder durable, so it is an
    /// error and records nothing.
    #[test]
    fn a_file_is_not_a_folder() {
        SYNCED.with(|s| s.borrow_mut().clear());
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-file-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r.0.0.mca");
        std::fs::write(&file, b"region").unwrap();
        let error = sync_dir(&file).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
        assert!(SYNCED.with(|s| s.take()).is_empty());
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    /// The production pattern (region/datafix/cache): write a temp
    /// file, rename it into the folder, sync the folder. The renamed
    /// file is there whole and the folder is the one recorded.
    #[test]
    fn rename_into_a_folder_then_sync_it() {
        SYNCED.with(|s| s.borrow_mut().clear());
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-rename-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let temporary = dir.join("r.0.0.mca.tmp");
        let live = dir.join("r.0.0.mca");
        std::fs::write(&temporary, b"region-bytes").unwrap();
        std::fs::rename(&temporary, &live).unwrap();
        sync_dir(&dir).unwrap();
        assert_eq!(std::fs::read(&live).unwrap(), b"region-bytes");
        assert_eq!(SYNCED.with(|s| s.take()), vec![dir.clone()]);
        let _ = std::fs::remove_file(&live);
        let _ = std::fs::remove_dir(&dir);
    }

    /// The non-Unix check, exercised everywhere: a real folder passes,
    /// a file is NotADirectory, a missing path propagates NotFound
    /// instead of the old silent success.
    #[test]
    fn check_folder_rejects_files_and_missing_paths() {
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-check-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        check_folder(&dir).unwrap();
        let file = dir.join("level.dat");
        std::fs::write(&file, b"dat").unwrap();
        assert_eq!(
            check_folder(&file).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        assert_eq!(
            check_folder(&dir.join("gone")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_syncs_a_link_to_a_file_does_not() {
        SYNCED.with(|s| s.borrow_mut().clear());
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-link-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r.0.0.mca");
        std::fs::write(&file, b"region").unwrap();
        let folder_link = dir.join("folder-link");
        let file_link = dir.join("file-link");
        let dangling = dir.join("dangling-link");
        for link in [&folder_link, &file_link, &dangling] {
            let _ = std::fs::remove_file(link);
        }
        std::os::unix::fs::symlink(&dir, &folder_link).unwrap();
        std::os::unix::fs::symlink(&file, &file_link).unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), &dangling).unwrap();
        sync_dir(&folder_link).unwrap();
        assert_eq!(SYNCED.with(|s| s.take()), vec![folder_link.clone()]);
        assert_eq!(
            sync_dir(&file_link).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        assert!(sync_dir(&dangling).is_err());
        assert!(SYNCED.with(|s| s.take()).is_empty());
        for link in [&folder_link, &file_link, &dangling, &file] {
            let _ = std::fs::remove_file(link);
        }
        let _ = std::fs::remove_dir(&dir);
    }

    /// A filesystem refusing the directory open falls back only for
    /// a path proven to be a real folder: the old blind tolerance
    /// reported a missing folder or a plain file as synced.
    #[test]
    fn a_refused_open_falls_back_only_for_a_real_folder() {
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-refused-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("level.dat");
        std::fs::write(&file, b"dat").unwrap();
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::Unsupported] {
            open_error(&dir, io::Error::from(kind)).unwrap();
            assert_eq!(
                open_error(&file, io::Error::from(kind)).unwrap_err().kind(),
                io::ErrorKind::NotADirectory,
                "{kind:?} on a file"
            );
            assert_eq!(
                open_error(&dir.join("gone"), io::Error::from(kind))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::NotFound,
                "{kind:?} on a missing folder"
            );
        }
        // Non-refused errors are never tolerated, even for a real folder.
        assert_eq!(
            open_error(&dir, io::Error::from(io::ErrorKind::PermissionDenied))
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    /// The fallback itself: a real folder is opened and synced, a
    /// plain file and a FIFO are rejected by the handle check (the
    /// FIFO without blocking the open), and a missing path keeps its
    /// NotFound. Before the fallback existed a refused `O_DIRECTORY`
    /// open reported success without syncing anything.
    #[cfg(unix)]
    #[test]
    fn the_fallback_syncs_a_folder_and_rejects_the_rest() {
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-fallback-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        sync_dir_fallback(&dir).unwrap();
        let file = dir.join("level.dat");
        std::fs::write(&file, b"dat").unwrap();
        assert_eq!(
            sync_dir_fallback(&file).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        let fifo = dir.join("pipe");
        let _ = std::fs::remove_file(&fifo);
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        assert_eq!(
            sync_dir_fallback(&fifo).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        assert_eq!(
            sync_dir_fallback(&dir.join("gone")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_file(&fifo);
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    /// A refused open on a folder that cannot be opened at all is an
    /// error, not the old silent success: the fallback really tries
    /// to open it, and the permission failure surfaces. Root ignores
    /// the permission bits, so there the open simply succeeds.
    #[cfg(unix)]
    #[test]
    fn a_refused_open_on_an_unreadable_folder_is_not_a_silent_success() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-unreadable-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = open_error(&dir, io::Error::from(io::ErrorKind::InvalidInput));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        if let Err(error) = result {
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        }
        let _ = std::fs::remove_dir(&dir);
    }

    /// The handle check both sync paths now share: a folder handle
    /// passes, a plain file's handle is NotADirectory naming the
    /// path. Before it reached the main path, a filesystem letting
    /// `O_DIRECTORY` through got the file synced as the folder.
    #[cfg(unix)]
    #[test]
    fn an_open_handle_must_be_a_folder_to_be_synced() {
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-handle-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        ensure_open_folder(&dir, &std::fs::File::open(&dir).unwrap()).unwrap();
        let file = dir.join("level.dat");
        std::fs::write(&file, b"dat").unwrap();
        let error =
            ensure_open_folder(&file, &std::fs::File::open(&file).unwrap()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
        assert!(
            error.to_string().contains(&file.display().to_string()),
            "{error}"
        );
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    /// The second refusal is tolerated only for a folder re-proven
    /// to still be one: before, the fallback returned success
    /// blindly, so a folder swapped for a file -- or removed --
    /// between the first check and the fallback open reported
    /// itself synced. Non-refused errors are never tolerated.
    #[test]
    fn a_second_refusal_is_tolerated_only_for_a_still_real_folder() {
        let dir = std::env::temp_dir().join(format!(
            "velors-fs-sync-second-refusal-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("level.dat");
        std::fs::write(&file, b"dat").unwrap();
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::Unsupported] {
            fallback_open_error(&dir, io::Error::from(kind)).unwrap();
            assert_eq!(
                fallback_open_error(&file, io::Error::from(kind))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::NotADirectory,
                "{kind:?} on a file"
            );
            assert_eq!(
                fallback_open_error(&dir.join("gone"), io::Error::from(kind))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::NotFound,
                "{kind:?} on a missing folder"
            );
        }
        assert_eq!(
            fallback_open_error(&dir, io::Error::from(io::ErrorKind::PermissionDenied))
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn only_refused_kinds_are_tolerated() {
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::Unsupported] {
            assert!(sync_refused(&io::Error::from(kind)), "{kind:?}");
        }
        for kind in [
            io::ErrorKind::NotFound,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::NotADirectory,
            io::ErrorKind::Interrupted,
        ] {
            assert!(!sync_refused(&io::Error::from(kind)), "{kind:?}");
        }
    }

    #[test]
    fn interrupted_operations_are_retried_others_are_not() {
        let mut attempts = 0;
        let value = retry_interrupted(|| {
            attempts += 1;
            if attempts < 3 {
                Err(io::Error::from(io::ErrorKind::Interrupted))
            } else {
                Ok(attempts)
            }
        })
        .unwrap();
        assert_eq!(value, 3);
        let mut attempts = 0;
        let error = retry_interrupted(|| -> io::Result<()> {
            attempts += 1;
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(attempts, 1);
    }
}

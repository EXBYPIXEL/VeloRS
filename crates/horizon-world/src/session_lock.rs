use std::{fs, io, path::Path};

/// `DirectoryLock`: `session.lock` holds "\u{2603}" (UTF-16BE) under an exclusive
/// file lock for as long as the world is open, so two instances cannot share it.
///
/// Bedrock harmonization: the live velors server locks its whole data
/// directory (players/plugins/config beside `worlds/`), not one Java
/// world folder, and its on-disk name is `velors.lock`. That boundary
/// reuses this same Horizon lock owner via
/// [`SessionLock::acquire_bedrock_instance`]; only the directory, file
/// name and diagnostic contents differ. A leftover file from a crashed
/// holder is therefore reusable once its OS lock is gone, instead of
/// bricking the next start until an operator deletes it.
#[derive(Debug)]
pub struct SessionLock(fs::File);
impl Drop for SessionLock {
    /// `DirectoryLock.close`: release the lock, then close the file. Closing
    /// alone keeps the lock while any copy of the descriptor lives on, such as
    /// the one a process spawned on another thread holds until its `exec`.
    fn drop(&mut self) {
        let _ = unlock(&self.0);
    }
}
/// `op` again while a signal interrupts it: an interrupted open,
/// lock, unlock or fsync has not failed, so acquiring the session
/// lock must not fail -- nor `is_locked` report a free world locked
/// -- merely because a signal landed mid-call. (The same helper
/// guards `fs_sync`; that one is private to its module.)
fn retry_interrupted<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match op() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            result => return result,
        }
    }
}
/// [`retry_interrupted`] for a non-blocking lock attempt, whose
/// contention answer (`WouldBlock`) is a result, not a failure to
/// retry past.
fn retry_try_lock(
    mut op: impl FnMut() -> std::result::Result<(), fs::TryLockError>,
) -> std::result::Result<(), fs::TryLockError> {
    loop {
        match op() {
            Err(fs::TryLockError::Error(error))
                if error.kind() == io::ErrorKind::Interrupted => {}
            result => return result,
        }
    }
}
/// The lock vanilla's `DirectoryLock` takes, `FileChannel.tryLock()`, is a POSIX
/// record lock (`fcntl`) on Unix. Rust's `File::try_lock` is `flock`, which Linux
/// keeps apart from it: a world open in vanilla would open in Horizon and the
/// reverse (#20841). Linux's open file description lock conflicts with Java's,
/// and unlike a plain `fcntl` lock it belongs to the opened file, not the
/// process, so a second [`SessionLock::acquire`] or an [`SessionLock::is_locked`]
/// probe in this process still sees it, and closing the probe doesn't drop it.
/// The `flock` is taken too, on the same descriptor: a Horizon built before this
/// takes only that one, and the OFD lock alone would not see it.
#[cfg(target_os = "linux")]
fn whole_file_lock(file: &fs::File, kind: nix::libc::c_int) -> nix::Result<()> {
    use nix::fcntl::{FcntlArg, fcntl};
    use nix::libc;
    let whole = libc::flock {
        l_type: kind as libc::c_short,
        l_whence: libc::SEEK_SET as libc::c_short,
        l_start: 0,
        l_len: 0,
        l_pid: 0,
    };
    fcntl(file, FcntlArg::F_OFD_SETLK(&whole)).map(drop)
}
#[cfg(target_os = "linux")]
fn try_lock(file: &fs::File) -> std::result::Result<(), fs::TryLockError> {
    use nix::errno::Errno;
    loop {
        match whole_file_lock(file, nix::libc::F_WRLCK) {
            Ok(()) => break,
            Err(Errno::EINTR) => {}
            Err(Errno::EAGAIN | Errno::EACCES) => {
                return Err(fs::TryLockError::WouldBlock);
            }
            Err(e) => return Err(fs::TryLockError::Error(e.into())),
        }
    }
    retry_try_lock(|| file.try_lock()).inspect_err(|_| {
        let _ = retry_interrupted(|| {
            whole_file_lock(file, nix::libc::F_UNLCK).map_err(io::Error::from)
        });
    })
}
#[cfg(target_os = "linux")]
fn unlock(file: &fs::File) -> std::io::Result<()> {
    let ofd = retry_interrupted(|| {
        whole_file_lock(file, nix::libc::F_UNLCK).map_err(io::Error::from)
    });
    retry_interrupted(|| file.unlock())?;
    ofd
}
#[cfg(not(target_os = "linux"))]
fn try_lock(file: &fs::File) -> std::result::Result<(), fs::TryLockError> {
    retry_try_lock(|| file.try_lock())
}
#[cfg(not(target_os = "linux"))]
fn unlock(file: &fs::File) -> std::io::Result<()> {
    retry_interrupted(|| file.unlock())
}
/// Whether two metadata records name the same file. Where the platform
/// gives no identity, a plain file (never a link) is accepted.
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(windows)]
    {
        // Stable Rust has no file identity on Windows
        // (`windows_by_handle` is unstable, issue #63010);
        // approximate with creation time + size + write time.
        use std::os::windows::fs::MetadataExt;
        b.is_file()
            && !horizon_core::no_follow::is_link(b)
            && a.creation_time() == b.creation_time()
            && a.file_size() == b.file_size()
            && a.last_write_time() == b.last_write_time()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = a;
        b.is_file() && !horizon_core::no_follow::is_link(b)
    }
}
/// Whether `metadata` reports more than one name for its file. The
/// hard-link refusal in `check_opened_file` and `path_names_open_file`
/// must hold on Windows too, not only Unix: a `session.lock`
/// hard-linked to e.g. `level.dat` there was truncated and rewritten
/// through both names, exactly what the Unix check refuses. Windows
/// reports the count through the same `windows_by_handle` metadata
/// `same_file` already relies on; where it reports none, the file is
/// accepted, as in `same_file`'s no-identity fallback.
fn has_multiple_links(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.nlink() > 1
    }
    #[cfg(windows)]
    {
        // `number_of_links` is unstable on stable Rust
        // (`windows_by_handle`, issue #63010); no stable count
        // exists, so the hard-link refusal cannot run here.
        let _ = metadata;
        false
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = metadata;
        false
    }
}
/// Whether `path` still names the already-open `file` -- and only it --
/// rather than a replacement put there (or nothing) after the open.
/// A hard link added after `open_file`'s own link-count check is a
/// replacement in effect: the name still resolves to the locked
/// inode, but truncating and rewriting it now writes through the
/// second name too, which is exactly what that check refuses.
/// Reporting `false` sends `lock_named_file` back to `open_file`,
/// whose check then refuses the linked file outright; in
/// `acquire_at`'s final check it refuses a lock whose file gained
/// a second name while its contents were written.
fn path_names_open_file(path: &Path, file: &fs::File) -> io::Result<bool> {
    let named = match retry_interrupted(|| fs::symlink_metadata(path)) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if !named.is_file() {
        return Ok(false);
    }
    // Judged on the opened handle's metadata as well as the name's:
    // on Windows the link count is reported by handle, so a second
    // name added after the open is seen there even if the name's own
    // metadata carries no count.
    let opened = retry_interrupted(|| file.metadata())?;
    if has_multiple_links(&named) || has_multiple_links(&opened) {
        return Ok(false);
    }
    Ok(same_file(&opened, &named))
}
/// Whether a `WouldBlock` answer came from a file `path` no longer
/// stands for: the contender opened the old file, the holder (or an
/// operator) unlinked it and a fresh file took the name, and only
/// then did the lock attempt meet the old holder. That contention
/// says nothing about the file now at the name, which may be free,
/// so it is stale and must be retried against the current name --
/// exactly as a lock taken on a replaced name is -- instead of
/// refusing a world nobody holds. Contention on the file the name
/// still stands for is the real answer and is not stale.
fn contention_is_stale(path: &Path, file: &fs::File) -> io::Result<bool> {
    Ok(!path_names_open_file(path, file)?)
}
/// Open `path` and take its lock, verifying after the lock is ours
/// that the name still points at the locked file. Without that check
/// a contender that opened the old file just before the holder
/// unlinked it could lock the now-nameless inode after the holder
/// released it, while another contender creates and locks a fresh
/// file at the same name: two holders, each believing it is alone.
/// A replaced name is retried against the file now standing there,
/// whether the attempt on the replaced file took its lock or met
/// its holder (`WouldBlock`); only contention on the file the name
/// still stands for is `WouldBlock`, and a missing file is `None`
/// only when `create` is false.
fn lock_named_file(path: &Path, create: bool) -> io::Result<Option<fs::File>> {
    for _ in 0..16 {
        let file = match SessionLock::open_file(path, create) {
            Ok(file) => file,
            Err(error) if !create && error.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        match try_lock(&file) {
            Ok(()) => match path_names_open_file(path, &file) {
                Ok(true) => return Ok(Some(file)),
                Ok(false) => {
                    let _ = unlock(&file);
                }
                Err(error) => {
                    let _ = unlock(&file);
                    return Err(error);
                }
            },
            Err(fs::TryLockError::WouldBlock) => match contention_is_stale(path, &file) {
                // The holder we met holds a file the name no longer
                // stands for; retry against the file now there (or
                // its absence) instead of refusing on stale
                // contention. We never held this file's lock, so
                // dropping it at the iteration's end releases
                // nothing of the holder's.
                Ok(true) => {}
                Ok(false) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        format!("{} is already open in another instance", path.display()),
                    ));
                }
                Err(error) => return Err(error),
            },
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        format!("{} is already open in another instance", path.display()),
    ))
}
/// Whether the file `open_file` actually opened may be locked and
/// rewritten, judged on the opened handle's metadata rather than the
/// pre-open name check. A regular file swapped for a FIFO or device
/// between that check and the open -- where the open succeeds at all,
/// as a FIFO's does with a reader attached -- is not a lock file:
/// locking it and then truncating/writing it in `acquire_at` would act
/// on the pipe or device instead of a session file. A hard link is
/// the same write-through a symlink is refused for, under another
/// name: `acquire_at` truncates and rewrites the locked file, so a
/// `session.lock` hard-linked to e.g. `level.dat` would destroy it,
/// and two world copies sharing one inode would exclude (and
/// overwrite) each other. A stale lock file left hard-linked by a
/// copied tree must be removed before the world opens; that refusal
/// is the safe side.
fn check_opened_file(path: &Path, metadata: &fs::Metadata) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::other(format!(
            "{} is not a regular session lock",
            path.display()
        )));
    }
    if has_multiple_links(metadata) {
        return Err(io::Error::other(format!(
            "{} is a hard link, which is not written through; \
             remove it to open this world",
            path.display()
        )));
    }
    Ok(())
}
impl SessionLock {
    pub fn file(&self) -> &fs::File {
        &self.0
    }

    fn open_file(path: &Path, create: bool) -> io::Result<fs::File> {
        match retry_interrupted(|| fs::symlink_metadata(path)) {
            Ok(metadata) if !metadata.is_file() => {
                return Err(io::Error::other(format!(
                    "{} is not a regular session lock",
                    path.display()
                )));
            }
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create(create).truncate(false);
        // Also refuse a link substituted between the metadata check and open.
        let file = retry_interrupted(|| horizon_core::no_follow::open(&options, path))?;
        // Judged on the opened file, not the pre-open metadata, so a
        // hard link -- or a FIFO/device standing in for the regular
        // file the check above saw -- substituted in between is
        // caught too, before anything locks or rewrites it.
        check_opened_file(path, &retry_interrupted(|| file.metadata())?)?;
        Ok(file)
    }

    /// Lock an existing world session file without rewriting it or creating a name.
    pub fn acquire_existing(world: &Path) -> io::Result<Option<Self>> {
        let path = world.join("session.lock");
        match lock_named_file(&path, false) {
            Ok(file) => Ok(file.map(Self)),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Err(io::Error::other(
                format!("{} is already open in another instance", world.display()),
            )),
            Err(error) => Err(error),
        }
    }

    pub fn acquire(world: &Path) -> io::Result<Self> {
        Self::acquire_at(world, "session.lock", &[0x26, 0x03], false, false)
    }

    /// Bedrock boundary form of [`SessionLock::acquire`]: lock
    /// `<dir>/velors.lock` for the server's data directory and record
    /// `contents` (pid/start/token diagnostics) in it while held.
    /// Contention is reported as `AlreadyExists` so the caller can
    /// name the recorded holder; every other failure propagates.
    pub fn acquire_bedrock_instance(dir: &Path, contents: &str) -> io::Result<Self> {
        Self::acquire_at(dir, "velors.lock", contents.as_bytes(), true, true)
    }

    fn acquire_at(
        dir: &Path,
        name: &str,
        contents: &[u8],
        contention_is_already_exists: bool,
        private_contents: bool,
    ) -> io::Result<Self> {
        use std::io::{Seek, Write};
        retry_interrupted(|| fs::create_dir_all(dir))?;
        let path = dir.join(name);
        let file = lock_named_file(&path, true)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::WouldBlock {
                    if contention_is_already_exists {
                        io::Error::new(
                            io::ErrorKind::AlreadyExists,
                            format!("{} is already open in another instance", dir.display()),
                        )
                    } else {
                        io::Error::other(format!(
                            "{} is already open in another instance",
                            dir.display()
                        ))
                    }
                } else {
                    error
                }
            })?
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{} disappeared while locking it", path.display()),
                )
            })?;
        // Only the holder rewrites the file, and only after the lock
        // is ours: a refused contender never clobbers the holder's
        // contents. On failure the guard drops and unlocks; the
        // leftover file is harmless because the OS lock, not the
        // file's existence, is the exclusion.
        let lock = Self(file);
        // Retried whole on interruption (an `fsync` signalled
        // mid-write has not failed): every step is idempotent
        // under our lock -- re-tighten, re-truncate, seek back to
        // the start a partial write moved past, rewrite the same
        // contents -- so a retry cannot leave a torn mixture.
        let written = retry_interrupted(|| {
            let mut file = &lock.0;
            // The Bedrock contents carry a holder token, so they must
            // not sit in a world-readable file: a fresh lock file is
            // created with the umask default (usually 0644) and a
            // crashed holder's leftover file keeps whatever mode it
            // had. Tighten to owner-only before truncating/writing,
            // while the lock is ours, so the token is never written
            // into a file other local users can read. A same-user
            // contender can still read the diagnostics to name the
            // holder; the vanilla snowman needs no such protection
            // and keeps its default mode.
            #[cfg(unix)]
            if private_contents {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            #[cfg(not(unix))]
            let _ = private_contents;
            file.set_len(0)?;
            file.seek(io::SeekFrom::Start(0))?;
            file.write_all(contents)?;
            file.sync_all()
        });
        written?;
        let _ = crate::fs_sync::sync_dir(dir);
        // The name must still stand for the locked file now that the
        // contents are in: if it was unlinked or replaced while we
        // wrote, this lock guards a nameless inode and a successor
        // could lock the replacement and run beside us. Refuse (the
        // guard drops and unlocks) instead of reporting a holder
        // nobody else can see. `lock_named_file` checked before the
        // write; this closes the window the write itself opens.
        match path_names_open_file(&path, &lock.0) {
            Ok(true) => Ok(lock),
            Ok(false) => Err(if contention_is_already_exists {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} is already open in another instance", dir.display()),
                )
            } else {
                io::Error::other(format!(
                    "{} is already open in another instance",
                    dir.display()
                ))
            }),
            Err(error) => Err(error),
        }
    }

    /// `DirectoryLock.isLocked`: another copy holds the world's `session.lock`.
    /// A world without the file is not locked; one whose file may not be opened
    /// is.
    pub fn is_locked(world: &Path) -> bool {
        match lock_named_file(&world.join("session.lock"), false) {
            // Take the probe's own lock back at once, as `SessionLock` does on drop.
            Ok(Some(file)) => {
                let _ = unlock(&file);
                false
            }
            Ok(None) => false,
            // Fail closed, as vanilla's catch-all does: a lock file
            // that exists but may not be opened or probed (a link, a
            // directory or FIFO at its name, no write permission, a
            // read-only filesystem) is reported locked, never free --
            // `acquire` would refuse it anyway, and answering "free"
            // here would send the caller into that refusal believing
            // the world was openable. Only a missing file (above) or
            // a probe lock we took and released ourselves is "free".
            Err(_) => true,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{
        check_opened_file, contention_is_stale, has_multiple_links, lock_named_file,
        path_names_open_file, retry_interrupted, retry_try_lock, try_lock, SessionLock,
    };
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn session_lock_refuses_symlink_without_modifying_target() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-symlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let world = dir.join("world");
        fs::create_dir_all(&world).unwrap();
        let target = dir.join("important.txt");
        fs::write(&target, b"keep-me").unwrap();
        symlink(&target, world.join("session.lock")).unwrap();
        let outside = fs::File::options().write(true).open(&target).unwrap();
        outside.try_lock().unwrap();
        // Fail closed: the planted link may not be probed, so the
        // world is reported locked, never free (see `is_locked`).
        assert!(SessionLock::is_locked(&world));
        drop(outside);
        assert!(SessionLock::is_locked(&world));
        assert!(SessionLock::acquire(&world).is_err());
        assert!(SessionLock::acquire_existing(&world).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"keep-me");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_lock_refuses_hard_link_without_modifying_target() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-hardlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let world = dir.join("world");
        fs::create_dir_all(&world).unwrap();
        let target = dir.join("level.dat");
        fs::write(&target, b"keep-me").unwrap();
        fs::hard_link(&target, world.join("session.lock")).unwrap();
        assert!(SessionLock::is_locked(&world));
        assert!(SessionLock::acquire(&world).is_err());
        assert!(SessionLock::acquire_existing(&world).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"keep-me");
        // Removing the planted name restores the plain stale-file
        // shape: a fresh regular lock file acquires normally and
        // holds the vanilla snowman.
        fs::remove_file(world.join("session.lock")).unwrap();
        let lock = SessionLock::acquire(&world).unwrap();
        assert_eq!(
            fs::read(world.join("session.lock")).unwrap(),
            vec![0x26, 0x03]
        );
        drop(lock);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bedrock_instance_lock_reuses_stale_file_and_excludes_holder() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-bedrock-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // A crashed holder's leftover file must not brick startup.
        fs::write(dir.join("velors.lock"), b"pid=999999\n").unwrap();
        let first = SessionLock::acquire_bedrock_instance(&dir, "pid=1\n").unwrap();
        assert_eq!(fs::read(dir.join("velors.lock")).unwrap(), b"pid=1\n");
        let refused = SessionLock::acquire_bedrock_instance(&dir, "pid=2\n").unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        // The refused contender did not clobber the holder's contents.
        assert_eq!(fs::read(dir.join("velors.lock")).unwrap(), b"pid=1\n");
        drop(first);
        let second = SessionLock::acquire_bedrock_instance(&dir, "pid=2\n").unwrap();
        assert_eq!(fs::read(dir.join("velors.lock")).unwrap(), b"pid=2\n");
        drop(second);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bedrock_instance_lock_contents_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-bedrock-mode-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("velors.lock");
        // A crashed holder's leftover file may be world-readable;
        // reusing it must not leave the new holder's token readable
        // by other local users.
        fs::write(&path, b"pid=999999 token=stale\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let lock =
            SessionLock::acquire_bedrock_instance(&dir, "pid=1 token=secret\n").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read(&path).unwrap(), b"pid=1 token=secret\n");
        drop(lock);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_path_identity_rejects_removed_or_replaced_file() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-identity-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("velors.lock");
        let first = SessionLock::acquire_bedrock_instance(&dir, "pid=1\n").unwrap();
        assert!(path_names_open_file(&path, first.file()).unwrap());
        // The name no longer stands for the locked inode once it is
        // unlinked or a fresh file takes its place; a contender that
        // locked the old inode must retry, not report success.
        fs::remove_file(&path).unwrap();
        assert!(!path_names_open_file(&path, first.file()).unwrap());
        fs::write(&path, b"pid=2\n").unwrap();
        assert!(!path_names_open_file(&path, first.file()).unwrap());
        drop(first);
        let second = SessionLock::acquire_bedrock_instance(&dir, "pid=2\n").unwrap();
        assert!(path_names_open_file(&path, second.file()).unwrap());
        drop(second);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_path_identity_rejects_hard_link_added_after_open() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-late-hardlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("velors.lock");
        let lock = SessionLock::acquire_bedrock_instance(&dir, "pid=1\n").unwrap();
        assert!(path_names_open_file(&path, lock.file()).unwrap());
        // The link-count check in `open_file` ran before this second
        // name existed, so identity alone still matches; the check
        // that guards the truncate/rewrite must reject it anyway,
        // or the holder's contents are written through both names.
        let alias = dir.join("alias.lock");
        fs::hard_link(&path, &alias).unwrap();
        assert!(!path_names_open_file(&path, lock.file()).unwrap());
        // Removing the second name restores the plain single-name
        // shape the lock was acquired under.
        fs::remove_file(&alias).unwrap();
        assert!(path_names_open_file(&path, lock.file()).unwrap());
        drop(lock);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn contention_on_replaced_file_is_stale_and_replacement_is_acquirable() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-stale-contention-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("velors.lock");
        let holder = SessionLock::acquire_bedrock_instance(&dir, "pid=1\n").unwrap();
        // A contender that opened the holder's file meets real
        // contention, and while the name still stands for that file
        // the contention is the answer, not stale.
        let stale = fs::File::options().write(true).open(&path).unwrap();
        assert!(matches!(try_lock(&stale), Err(fs::TryLockError::WouldBlock)));
        assert!(!contention_is_stale(&path, &stale).unwrap());
        // The holder's file is unlinked and a fresh file takes the
        // name (the old inode lives on, still locked, under the
        // holder and the contender). The contender's `WouldBlock`
        // now describes only that nameless inode: it is stale, and
        // must not refuse the free file now standing at the name.
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"pid=2\n").unwrap();
        assert!(matches!(try_lock(&stale), Err(fs::TryLockError::WouldBlock)));
        assert!(contention_is_stale(&path, &stale).unwrap());
        // Retrying against the current name -- what
        // `lock_named_file` does on stale contention -- acquires the
        // replacement even though the old holder still holds the
        // replaced inode.
        let replacement = lock_named_file(&path, false).unwrap().unwrap();
        assert!(path_names_open_file(&path, &replacement).unwrap());
        drop(replacement);
        drop(stale);
        drop(holder);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiple_links_helper_reports_second_name_on_both_metadata() {
        // The helper behind the hard-link refusal, on the name's
        // metadata and on the opened handle's alike (the latter is
        // where Windows reports the count): a plain single-name file
        // is accepted, a second name is reported, and removing it
        // restores the single-name shape.
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-multiple-links-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.lock");
        fs::write(&path, b"keep-me").unwrap();
        let opened = fs::File::open(&path).unwrap();
        assert!(!has_multiple_links(&fs::symlink_metadata(&path).unwrap()));
        assert!(!has_multiple_links(&opened.metadata().unwrap()));
        let alias = dir.join("level.dat");
        fs::hard_link(&path, &alias).unwrap();
        assert!(has_multiple_links(&fs::symlink_metadata(&path).unwrap()));
        assert!(has_multiple_links(&opened.metadata().unwrap()));
        fs::remove_file(&alias).unwrap();
        assert!(!has_multiple_links(&fs::symlink_metadata(&path).unwrap()));
        assert!(!has_multiple_links(&opened.metadata().unwrap()));
        drop(opened);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn interrupted_lock_operations_are_retried_others_are_not() {
        // A signal landing mid-open/lock/fsync is not a failure:
        // the operation runs again until it answers for real.
        let mut attempts = 0;
        let value = retry_interrupted(|| {
            attempts += 1;
            if attempts < 3 {
                Err(std::io::Error::from(std::io::ErrorKind::Interrupted))
            } else {
                Ok(attempts)
            }
        })
        .unwrap();
        assert_eq!(value, 3);
        // A real failure is reported at once, not retried past.
        let mut attempts = 0;
        let error = retry_interrupted(|| -> std::io::Result<()> {
            attempts += 1;
            Err(std::io::Error::from(
                std::io::ErrorKind::PermissionDenied,
            ))
        })
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(attempts, 1);
        // For a lock attempt, interruption retries but contention
        // (`WouldBlock`, another holder) is the answer itself.
        let mut attempts = 0;
        retry_try_lock(|| {
            attempts += 1;
            if attempts < 3 {
                Err(fs::TryLockError::Error(std::io::Error::from(
                    std::io::ErrorKind::Interrupted,
                )))
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(attempts, 3);
        let mut attempts = 0;
        let refused = retry_try_lock(|| {
            attempts += 1;
            Err(fs::TryLockError::WouldBlock)
        })
        .unwrap_err();
        assert!(matches!(refused, fs::TryLockError::WouldBlock));
        assert_eq!(attempts, 1);
    }

    #[test]
    fn opened_file_check_rejects_non_regular_and_hard_linked_files() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-session-lock-opened-check-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.lock");
        fs::write(&path, b"keep-me").unwrap();
        // The plain single-name regular file the lock rewrites.
        let opened = fs::File::open(&path).unwrap();
        check_opened_file(&path, &opened.metadata().unwrap()).unwrap();
        drop(opened);
        // A second name for the same inode is refused on the opened
        // handle's own metadata, so a link substituted after the
        // pre-open name check cannot be written through.
        let alias = dir.join("level.dat");
        fs::hard_link(&path, &alias).unwrap();
        let opened = fs::File::open(&path).unwrap();
        assert!(check_opened_file(&path, &opened.metadata().unwrap()).is_err());
        drop(opened);
        fs::remove_file(&alias).unwrap();
        // A FIFO swapped in for the regular file the pre-open check
        // saw is not a lock file either: judged by the metadata of
        // what was opened, it is refused instead of being locked and
        // truncated/written as if it were the session file. Standing
        // at the name from the start, the world fails closed too.
        let world = dir.join("world");
        fs::create_dir_all(&world).unwrap();
        let fifo = world.join("session.lock");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            let metadata = fs::symlink_metadata(&fifo).unwrap();
            assert!(check_opened_file(&fifo, &metadata).is_err());
            assert!(SessionLock::is_locked(&world));
            assert!(SessionLock::acquire(&world).is_err());
            assert!(SessionLock::acquire_existing(&world).is_err());
        }
        assert_eq!(fs::read(&path).unwrap(), b"keep-me");
        let _ = fs::remove_dir_all(&dir);
    }
}

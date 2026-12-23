//! Opening files for writing without following a symbolic link at their name.
//!
//! A world, pack or source tree that came from elsewhere may hold a link where the game writes
//! (`session.lock`, `level.dat_new`, a region's `.mcc` temporary), planted to send the write to a
//! file outside it. Vanilla writes through a fresh temporary file renamed into place
//! (`Files.createTempFile`, `Util.safeReplaceFile`), which replaces a link at the final name rather
//! than writing where it points; these are the two opens that keep that true for Horizon's own
//! temporaries and in-place files.
//!
//! Bedrock status: live in the server (`src/`) — the file log
//! (`server::set_log_file`, append open refused through a link), crash reports,
//! log rotation (`console::rotate_latest_log_dated`), the wandering-trader and
//! end-dragon world files (`write_in`, world dir as trusted root), and plugin
//! `config.toml`/`kv.json`/`permissions.json`. The one deliberate exception is
//! `src/persistence.rs`: it is std-only by design (compiles standalone, no
//! dependency) and serves operator-owned files, where `atomic_write`
//! deliberately resolves a symlink so an operator's linked
//! `server.properties`/player file stays linked — the opposite policy, for
//! trusted names only, never for writes into an untrusted tree.
//!
//! Surface note: `check_parents` has no caller outside this module (only
//! `create_with`/`write_in` and the tests below), so it is private, not
//! `pub`; `create_in` likewise has no production caller in `src/` or
//! `crates/` (tests only), so it is `#[cfg(test)]`. Of the remaining
//! `pub` functions, `open`/`write`/`write_in` have direct `src/`
//! callers (above); `is_link` has none there and is reached through
//! crates `src/` calls (`horizon-items` `content_namespaces`
//! datapack scan, `horizon-core` `no_ai::set` via `no_ai::command`).
//! One duplicate remains outside this file: the Linux/Android marker
//! read in `content_namespaces` still hand-rolls
//! `O_NONBLOCK | O_NOFOLLOW`, claiming this module's `open` replaces
//! custom flags with `NOFOLLOW` alone — stale since `open` adds
//! `NONBLOCK` itself (below), so that branch can delegate here; it
//! is not deleted from this file's lane. `create` and
//! `create_with` stay `pub` only because other crates compile against
//! them (`horizon-client-lib` `save::write_durable_io`,
//! `horizon-world` `datafix::files`); neither chain is reached from
//! `src/` today — `write_durable`'s callers are `#[cfg(test)]` stats
//! code and a `Stopwatches::save` nothing calls, and the datafix file
//! writers are the offline Java-world upgrade path (the one datafix
//! entry `src/` calls, `bedrock_stored_stats_json`, writes nothing).
//! Demoting either would break those crates' builds, so they are
//! compile-kept, not live; do not count them as wired until a `src/`
//! caller reaches them.
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Component, Path};

/// Whether `meta` (from `symlink_metadata`, or a handle opened with
/// `FILE_FLAG_OPEN_REPARSE_POINT`) is a link that must not be followed. On
/// Windows that is any reparse point — a junction's file type is not
/// `is_symlink`, but following it leaves the tree just the same. Public so
/// callers deciding whether a name is a link (rather than opening it) use
/// this one test instead of re-deriving it and missing junctions.
pub fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// `options` opened at `path`, failing instead of following when `path` itself is a symbolic link
/// (on Windows, any reparse point: a symlink or a junction). Folders above `path` are followed;
/// the parent check in [`create_with`]/[`write_in`] covers that when they must not be. Any platform custom
/// flags already set on `options` are replaced by the no-follow flag, so callers must not rely on
/// passing their own `custom_flags` through here. On Unix the open itself is also non-blocking: a
/// FIFO planted where a regular file is expected (the same untrusted tree that could plant the
/// link) must not hang the caller inside `open` — a read open then reads as empty (or
/// `WouldBlock` while a writer is attached but silent) and a write open
/// fails instead of waiting for a reader that will never come. That flag is the open's, not the
/// caller's, so it is cleared again before the file is handed back — left set, it would ride
/// along on the returned handle (and anything it is duplicated into) as a status the caller never
/// asked for; only a FIFO opened for reading alone keeps it, since the read-as-empty behaviour
/// above depends on it. A FIFO opened for writing, alone or with reading (a reader was already
/// attached for the write-only case, or the open would have failed), is cleared like a regular
/// file: kept, the flag would make the caller's writes fail with `WouldBlock` whenever the
/// pipe filled, a status they never asked for either.
pub fn open(options: &OpenOptions, path: &Path) -> io::Result<File> {
    let mut options = options.clone();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
        use std::os::unix::io::AsFd;
        // An open that would go through a link fails with ELOOP; a missing file is created at
        // `path` as usual. NONBLOCK rides along so a FIFO planted at `path` cannot block the
        // open itself (see the function doc).
        options.custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
        );
        let file = options.open(path).map_err(|e| link_error(path, e))?;
        // Clear NONBLOCK again now the open is past, except on a FIFO opened
        // for reading alone, whose read-as-empty behaviour is that flag; a
        // FIFO opened for writing, alone or with reading, is cleared too
        // (see the function doc), so its access mode is read first and the
        // `metadata` round-trip that identifies a FIFO is skipped entirely
        // for write opens -- the log append among them. The get/set
        // round-trip keeps every other
        // status flag the caller did ask for (`APPEND`, say): setting a
        // bare flag word here would silently drop those.
        let flags = rustix::fs::fcntl_getfl(file.as_fd())?;
        if flags.contains(rustix::fs::OFlags::NONBLOCK)
            && (flags.contains(rustix::fs::OFlags::WRONLY)
                || flags.contains(rustix::fs::OFlags::RDWR)
                || !file.metadata()?.file_type().is_fifo())
        {
            rustix::fs::fcntl_setfl(file.as_fd(), flags - rustix::fs::OFlags::NONBLOCK)?;
        }
        Ok(file)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Refuse a link already there before opening, so a truncating or writing `options`
        // cannot act on the reparse point before the check below runs.
        if fs::symlink_metadata(path).is_ok_and(|meta| is_link(&meta)) {
            return Err(linked(path));
        }
        // FILE_FLAG_OPEN_REPARSE_POINT: a link put there meanwhile is opened as itself, never as
        // what it names, and then refused.
        options.custom_flags(0x0020_0000);
        let file = options.open(path)?;
        if is_link(&file.metadata()?) {
            return Err(linked(path));
        }
        Ok(file)
    }
    #[cfg(not(any(unix, windows)))]
    {
        if fs::symlink_metadata(path).is_ok_and(|meta| is_link(&meta)) {
            return Err(linked(path));
        }
        options.open(path)
    }
}

/// `p`'s components with `.` dropped: `.` carries no location, so `./world`
/// and `world` name the same place. An iterator, not a collected list:
/// [`check_parents`] walks it once for the prefix and lexical passes
/// together and, only for a nested path, once more for the disk pass,
/// where collecting allocated two `Vec`s per call -- and the separate
/// root-itself refusal allocated two more -- on every
/// [`create_with`]/[`write_in`], pure overhead beside the syscalls
/// that follow.
fn normalized_components(p: &Path) -> impl Iterator<Item = Component<'_>> {
    p.components().filter(|c| !matches!(c, Component::CurDir))
}

/// Refuse a symbolic link or a non-directory in any existing parent component below `root`.
/// The root itself is trusted and may be a link to a directory, as with a selected world or
/// source tree, but `path` naming the root itself is refused as a directory: a real folder
/// there is refused by the callers' own checks, and a link to one must be refused the same
/// way, not unlinked and replaced by a file. Missing ancestors are left for the caller to
/// create. The check is lexical as well as on disk: a `..` component is refused even though
/// `path` starts with `root`, since it would step back out of the trusted tree. It is still
/// a check, not a lock — an ancestor swapped for a link after it runs is only caught at the
/// final name, by [`open`]/`create_new`.
fn check_parents(path: &Path, root: &Path) -> io::Result<()> {
    let outside = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is outside trusted root {}",
                path.display(),
                root.display()
            ),
        )
    };
    // Every root component must match `path`'s in order; what follows
    // in `path` is the part below the root. Anchoring needs no pass of
    // its own: a mismatch either fails this prefix match (one side
    // anchored, the other not, with root components still to match) or
    // leaves a `RootDir`/`Prefix` below an empty or `.` root, which
    // the lexical pass below refuses -- so such a root never claims
    // an absolute path. The earlier separate anchoring walk re-scanned
    // both paths only to reach the same refusals.
    let mut root_len = 0usize;
    let mut path_parts = normalized_components(path);
    for root_part in normalized_components(root) {
        root_len += 1;
        if path_parts.next() != Some(root_part) {
            return Err(outside());
        }
    }
    // Lexical pass over every component below the root, continuing the
    // same iterator, before any disk check: the disk pass below stops
    // at the first missing ancestor (left for the caller to create),
    // so a `..` hiding behind one -- `root/missing/../../outside` --
    // would otherwise never be seen, and would step out of the root
    // once `missing` exists. Counting here also settles the two
    // no-disk cases without re-scanning: nothing below the root names
    // the root itself, however either is spelled (`world` against
    // `./world`), and a direct child has no parent below the root to
    // check on disk, so the `current` path is not built at all.
    let mut below_len = 0usize;
    for component in path_parts {
        below_len += 1;
        match component {
            Component::Normal(_) => {}
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(outside());
            }
        }
    }
    if below_len == 0 {
        return Err(is_directory(path));
    }
    if below_len == 1 {
        return Ok(());
    }
    // Reserve the whole path up front: `root.to_path_buf()` is sized for
    // the root alone, so the first `push` below reallocates and copies
    // on every nested call -- pure overhead beside the
    // `symlink_metadata` syscalls that are the point of this pass.
    let mut current = std::path::PathBuf::with_capacity(path.as_os_str().len());
    current.push(root);
    let mut components = normalized_components(path).skip(root_len).peekable();
    while let Some(component) = components.next() {
        // The final component is the file itself, never checked here:
        // pushing it would copy its (possibly long) name into `current`
        // -- and can force the reserved buffer to grow when `root` is
        // spelled longer than its spelling in `path` (`./world`) --
        // for a path nothing then reads.
        if components.peek().is_none() {
            break;
        }
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(meta) if is_link(&meta) => return Err(linked(&current)),
            Ok(meta) if !meta.is_dir() => {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    format!("{} is not a directory", current.display()),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn check_default_root(path: &Path) -> &Path {
    // A parentless path is a root itself (`/`); naming it its own trusted
    // root lets `create_with` refuse it as a folder, instead of reporting
    // it outside a `.` it was never under.
    path.parent().unwrap_or(path)
}

/// Remove what stands at `path` (whose `symlink_metadata` is `meta`) without
/// touching what a link there names. A real folder is refused; a link to
/// one is not a folder here (on Windows a junction reports as a directory,
/// hence the link check first) and is unlinked. The one owner of that
/// removal, shared by [`create_with`] and [`write_in`]'s rename.
fn remove_existing(path: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if meta.is_dir() && !is_link(meta) {
        return Err(is_directory(path));
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) => {
            // A link to a folder on Windows is unlinked with `remove_dir`,
            // which removes only it. Recheck it is still a link first: a
            // real empty folder swapped in since `meta` was read must be
            // refused like one that was always there, not removed.
            if fs::symlink_metadata(path).is_ok_and(|now| is_link(&now)) {
                return fs::remove_dir(path).map_err(|_| error);
            }
            // Windows refuses to delete a read-only file, so a replacement
            // `write_in` itself left read-only could never be replaced
            // again. Clear the bit on the same plain file and retry,
            // restoring it if the retry still fails.
            #[cfg(windows)]
            if meta.is_file()
                && meta.permissions().readonly()
                && fs::symlink_metadata(path)
                    .is_ok_and(|now| now.is_file() && !is_link(&now) && same_file(meta, &now))
            {
                let mut permissions = meta.permissions();
                permissions.set_readonly(false);
                if fs::set_permissions(path, permissions).is_ok() {
                    match fs::remove_file(path) {
                        Ok(()) => return Ok(()),
                        Err(retry) => {
                            let mut restore = meta.permissions();
                            restore.set_readonly(true);
                            let _ = fs::set_permissions(path, restore);
                            return Err(retry);
                        }
                    }
                }
            }
            Err(error)
        }
    }
}

/// A new, empty file at `path` opened for writing with `options` (its mode, say; append and
/// truncate are cleared, since the file starts empty): what stood there first is removed unless
/// it is a folder, which is refused. That is a stale temporary of an earlier write, or a link,
/// which is unlinked without touching what it names. Any platform custom flags already set on
/// `options` are cleared (an append flag passed that way would undo the clearing above), so
/// callers must not rely on passing their own `custom_flags` through here. `root` is trusted and
/// may itself be a link to a directory; parent components below it are checked against that root.
/// The file is made with `create_new`, which never goes through a link, so one put there meanwhile
/// makes this fail instead of being written through.
pub fn create_with(mut options: OpenOptions, path: &Path, root: &Path) -> io::Result<File> {
    check_parents(path, root)?;
    options
        .write(true)
        .append(false)
        .truncate(false)
        .create_new(true);
    // Custom flags are cleared, as `open` replaces them: left in place, an
    // append or truncate flag passed that way would undo the clearing
    // above, and a non-blocking or path-only flag would hand back a file
    // that cannot be written as promised.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0);
    }
    // `create_new` first: nothing standing at the name is the usual case
    // for a temporary (the previous write renamed its own away), and the
    // exclusive create settles that atomically in the one syscall, where
    // stat-then-create paid a `symlink_metadata` on every call only to
    // learn the name was free. Only a name already taken -- a stale
    // temporary, a link, a folder -- takes the check-and-remove path
    // below, and then the create is retried once.
    match options.open(path) {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            match fs::symlink_metadata(path) {
                Ok(meta) => remove_existing(path, &meta)?,
                // Vanished since the failed create; the retry below is
                // the same exclusive create either way.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            #[cfg(unix)]
            {
                // A link planted since the removal above fails
                // `create_new` with `AlreadyExists`, exactly like a real
                // file; report it as the link refusal [`open`] gives,
                // not as a plain name clash.
                options.open(path).map_err(|e| link_error(path, e))
            }
            #[cfg(not(unix))]
            {
                options.open(path)
            }
        }
        Err(error) => {
            #[cfg(unix)]
            {
                Err(link_error(path, error))
            }
            #[cfg(not(unix))]
            {
                Err(error)
            }
        }
    }
}

/// [`create_with`] with default options. Only the final name is protected: the parent folder is
/// the trusted root, so a link there is followed. Prefer [`create_with`] with the real tree root
/// (the world or pack folder) whenever the caller knows it.
pub fn create(path: &Path) -> io::Result<File> {
    create_with(OpenOptions::new(), path, check_default_root(path))
}

/// [`create`] with an explicit trusted tree root. Test-only: no production
/// caller in `src/` or `crates/`; production callers use [`create_with`].
#[cfg(test)]
fn create_in(path: &Path, root: &Path) -> io::Result<File> {
    create_with(OpenOptions::new(), path, root)
}

/// `bytes` written to `path` through [`write_in`]. With `sync`, the file's data is synced to disk
/// before the rename and the parent folder is synced after it (on Unix), so the name itself is
/// durable too, not just the bytes it pointed at before a crash. Same parent-trust limit as
/// [`create`]; prefer [`write_in`].
pub fn write(path: &Path, bytes: &[u8], sync: bool) -> io::Result<()> {
    write_in(path, bytes, sync, check_default_root(path))
}

/// [`write`] with an explicit trusted tree root. The bytes land in a fresh
/// temporary beside `path` first and are renamed into place only once whole
/// (and synced, with `sync`), as vanilla's `Util.safeReplaceFile` does: a
/// write or sync failure removes the temporary and leaves what stood at
/// `path` untouched, instead of deleting the original and then failing
/// halfway. The rename replaces a link at `path` itself, never what it
/// names. Replacing a plain file keeps its permissions (a chmod-600 plugin
/// `kv.json` must not come back umask-readable); a link's target permissions
/// are never adopted, since the link is replaced, not followed. Off Unix
/// the rename cannot replace an existing name, so what stands there is
/// removed after the temporary is whole and just before the rename: a
/// failure in that last step can still lose the original there.
pub fn write_in(path: &Path, bytes: &[u8], sync: bool, root: &Path) -> io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    check_parents(path, root)?;
    // A folder at the name is refused before any temporary is made, so the
    // refusal leaves neither a partial file nor a stray temporary behind.
    let existing = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => {
            return Err(is_directory(path));
        }
        Ok(meta) => Some(meta),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let permissions = existing
        .as_ref()
        .filter(|meta| meta.is_file() && !is_link(meta))
        .map(|meta| meta.permissions());
    // A fresh temporary in the same folder (so the rename stays on one
    // filesystem), made with `create_new` under an unpredictable-enough
    // name: a link or file planted at a guessed name is never followed or
    // deleted, the next name is tried instead. The parent components are
    // the ones `check_parents` just approved for `path` itself.
    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().unwrap_or(Path::new(""));
    let (temporary, mut file) = loop {
        // `u64`, not the `u128` `as_nanos` returns: nanoseconds fit a
        // `u64` until 2554, and past that the counter above and the
        // `create_new` retry carry uniqueness, so the stamp only has
        // to stay unpredictable -- formatting it at `u128` width paid
        // wide division on every call for digits a `u64` already holds.
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let temporary = temporary_path(
            parent,
            std::process::id(),
            NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed),
            stamp,
        );
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        // Set the mode at creation on Unix, so the replacement is never
        // briefly umask-readable before its bytes land.
        #[cfg(unix)]
        if let Some(permissions) = &permissions {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            // `0o7777`, not `0o777`: the special bits are part of
            // the permissions being kept, and masking them off
            // silently dropped a setuid/setgid/sticky file's bits
            // on every replacement.
            options.mode(permissions.mode() & 0o7777);
        }
        match options.open(&temporary) {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let created = file.metadata().ok();
    // Remove only the temporary this call created: if the name was
    // replaced meanwhile, what stands there now is someone else's.
    let discard_temporary = |temporary: &Path, created: &Option<fs::Metadata>| {
        if let (Some(created), Ok(now)) = (created, fs::symlink_metadata(temporary)) {
            if same_file(created, &now) {
                let _ = remove_existing(temporary, &now);
            }
        }
    };
    let written = (|| {
        // The creation mode above is still masked by the umask, so a
        // group-writable (0o664) file would come back 0o644 under the
        // usual 0o022. Restore the exact mode on the still-empty file
        // when the umask actually stripped bits: creation already
        // ensured it was never more readable than the file it
        // replaces, and this only returns it to that file's own
        // permissions before any bytes land. When nothing was stripped
        // (the usual 0o644 under 0o022) the metadata already captured
        // above for the discard check says so, and the restoring
        // `fchmod` -- a syscall on every replacement of an existing
        // file, churning the temporary's ctime and ACL mask to set
        // the mode it already has -- is skipped.
        #[cfg(unix)]
        if let Some(permissions) = &permissions {
            use std::os::unix::fs::PermissionsExt;
            let wanted = permissions.mode() & 0o7777;
            let already = created
                .as_ref()
                .is_some_and(|meta| meta.permissions().mode() & 0o7777 == wanted);
            if !already {
                file.set_permissions(fs::Permissions::from_mode(wanted))?;
            }
        }
        file.write_all(bytes)?;
        if sync {
            file.sync_all()?;
        }
        // Non-Unix permissions are only the read-only bit, applied last:
        // setting it first could refuse the write itself. Unix mode was
        // already set at creation, above.
        #[cfg(not(unix))]
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        Ok(())
    })();
    // Closed before the rename: Windows will not rename an open file.
    drop(file);
    if let Err(error) = written {
        discard_temporary(&temporary, &created);
        return Err(error);
    }
    #[cfg(not(unix))]
    {
        // The rename below cannot replace an existing name off Unix, so
        // what stands at `path` is removed now that the temporary is
        // whole. Rechecked rather than trusting `existing`: a folder
        // swapped in meanwhile is refused, a link is unlinked.
        let cleared = match fs::symlink_metadata(path) {
            Ok(meta) => remove_existing(path, &meta),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = cleared {
            discard_temporary(&temporary, &created);
            return Err(error);
        }
    }
    if let Err(error) = fs::rename(&temporary, path) {
        discard_temporary(&temporary, &created);
        return Err(error);
    }
    if sync {
        sync_parent(path)?;
    }
    Ok(())
}

/// The temporary's path beside `path`: `parent` joined with the
/// `.velors-write-<pid>-<counter>-<stamp>.tmp` name [`write_in`] creates
/// with `create_new`. The name is formatted into a stack buffer instead
/// of a `format!` string: it is at most 70 bytes (the 14-byte prefix,
/// a `u32` pid, a `u64` counter and a `u64` stamp at their widest,
/// three dashes and `.tmp`), so the 72-byte buffer always holds it and
/// the only allocation left is the joined path itself -- one heap
/// string fewer on every `write_in`, beside the syscalls that follow.
/// That path is reserved whole up front: `Path::join` clones the
/// parent into a buffer sized for the parent alone, so pushing the
/// name onto it reallocates and copies on every call. The pushes
/// themselves are `join`'s own mechanism, not hand-rolled separator
/// logic, so a parent spelled as a bare drive (`C:`) or a verbatim
/// path joins exactly as it did through `join`.
fn temporary_path(parent: &Path, pid: u32, counter: u64, stamp: u64) -> std::path::PathBuf {
    use std::fmt::Write as _;
    struct Name<'a> {
        buffer: &'a mut [u8],
        len: usize,
    }
    impl std::fmt::Write for Name<'_> {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            let bytes = text.as_bytes();
            self.buffer[self.len..self.len + bytes.len()].copy_from_slice(bytes);
            self.len += bytes.len();
            Ok(())
        }
    }
    let mut buffer = [0u8; 72];
    let mut name = Name {
        buffer: &mut buffer,
        len: 0,
    };
    // Infallible while the bound above holds: the widest name is 70
    // bytes, inside the 72-byte buffer, so no write can run past it.
    let _ = write!(name, ".velors-write-{pid}-{counter}-{stamp}.tmp");
    let len = name.len;
    // Digits, dashes and dots only, so the name is always ASCII.
    let name = std::str::from_utf8(&buffer[..len]).expect("temporary name is ASCII");
    let mut path = std::path::PathBuf::with_capacity(parent.as_os_str().len() + 1 + len);
    path.push(parent);
    path.push(name);
    path
}

/// The parent folder of `path` synced, so a rename into it survives a
/// crash: syncing only the file (as `write_in` did before) leaves the
/// folder entry itself free to revert to the old name or vanish, which
/// is exactly the half-state the temporary-plus-rename exists to avoid.
/// The one owner of that folder sync for these writes. Off Unix there is
/// no folder handle to sync (Windows journals the rename in NTFS), and a
/// filesystem that refuses to sync a folder at all (some Android FUSE
/// mounts answer `EINVAL`/`ENOTSUP`) is best-effort rather than a failed
/// write: the bytes are already whole and in place, and refusing would
/// report a completed replacement as lost. A parent the caller may write
/// and search but not read (mode `0o300`) is the same case: creating and
/// renaming inside it needs no read permission, but opening it for the
/// sync does, so `EACCES`/`EPERM` there must not fail a write that has
/// already landed either. Real I/O errors still fail.
/// The folder is opened non-blocking, as in [`open`]: the parent name is
/// looked up again after the rename, and a FIFO swapped in for the folder
/// meanwhile must not hang the sync inside `open` — syncing it then fails
/// `EINVAL`, which the best-effort rule above already absorbs.
fn sync_parent(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let mut options = OpenOptions::new();
        options
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
        match options.open(parent).and_then(|folder| folder.sync_all()) {
            Ok(()) => Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidInput
                        | io::ErrorKind::Unsupported
                        | io::ErrorKind::PermissionDenied
                ) =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Whether two metadata records name the same file. Where the platform
/// gives no identity, a plain file (never a link) is accepted, as before.
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(windows)]
    {
        // `volume_serial_number`/`file_index` are unstable on stable
        // Rust (`windows_by_handle`, issue #63010), so identity is
        // approximated by creation time + size + last write time,
        // and a plain file (never a link) is still required.
        use std::os::windows::fs::MetadataExt;
        b.is_file()
            && !is_link(b)
            && a.creation_time() == b.creation_time()
            && a.file_size() == b.file_size()
            && a.last_write_time() == b.last_write_time()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = a;
        b.is_file() && !is_link(b)
    }
}

/// The one refusal for a real folder standing where a file must go,
/// shared by [`check_parents`], [`remove_existing`] and [`write_in`].
fn is_directory(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::IsADirectory,
        format!("{} is a directory", path.display()),
    )
}

fn linked(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{} is a symbolic link, which is not written through",
            path.display()
        ),
    )
}

#[cfg(unix)]
fn link_error(path: &Path, error: io::Error) -> io::Error {
    // A link opened in place fails ELOOP; one opened `create_new` fails
    // EEXIST, exactly like a real file. Either way the name itself is
    // rechecked before calling it a link refusal: ELOOP alone does not
    // say the final name is the link, since a link loop in a parent
    // component fails the same way, and reporting `path` as the link
    // then both misnames it and drops the loop error callers may match.
    let loop_or_exists = error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error())
        || error.kind() == io::ErrorKind::AlreadyExists;
    if loop_or_exists && fs::symlink_metadata(path).is_ok_and(|meta| is_link(&meta)) {
        linked(path)
    } else {
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("horizon-no-follow-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn link(target: &Path, link: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    /// A link at the name is refused, and what it names keeps its bytes.
    #[cfg(unix)]
    #[test]
    fn open_refuses_a_link_and_leaves_its_target() {
        let dir = scratch("open");
        fs::write(dir.join("outside"), b"keep").unwrap();
        link(&dir.join("outside"), &dir.join("session.lock"));
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let error = open(&options, &dir.join("session.lock")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        assert_eq!(fs::read(dir.join("outside")).unwrap(), b"keep");
        // A dangling one is not created through either.
        link(&dir.join("missing"), &dir.join("dangling"));
        let error = open(&options, &dir.join("dangling")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        assert!(!dir.join("missing").exists());
        // A link loop in a parent component also fails ELOOP, but the
        // final name is not a link there, so the loop error itself is
        // reported, not a refusal naming `loop/file` as the link.
        link(&dir.join("loop"), &dir.join("loop"));
        let error = open(&options, &dir.join("loop/file")).unwrap_err();
        assert_eq!(
            error.raw_os_error(),
            Some(rustix::io::Errno::LOOP.raw_os_error()),
            "{error}"
        );
        assert_ne!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        // `create_new` on a link is the same refusal, not `AlreadyExists`
        // (which a real file at the name still reports).
        let mut exclusive = OpenOptions::new();
        exclusive.write(true).create_new(true);
        let error = open(&exclusive, &dir.join("session.lock")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        let error = open(&exclusive, &dir.join("outside")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A FIFO planted where a regular file is expected must not block
    /// `open`: the read side comes back empty at once and the write side
    /// fails, instead of either waiting for the other end forever (the
    /// hang a planted link is refused to prevent, by other means).
    #[cfg(unix)]
    #[test]
    fn open_does_not_block_on_a_fifo() {
        use std::io::Read;
        let dir = scratch("fifo");
        let fifo = dir.join("config.default.toml");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            let mut read_options = OpenOptions::new();
            read_options.read(true);
            let mut file = open(&read_options, &fifo).unwrap();
            let mut bytes = Vec::new();
            assert_eq!(file.read_to_end(&mut bytes).unwrap(), 0);
            drop(file);
            let mut write_options = OpenOptions::new();
            write_options.write(true).append(true);
            assert!(open(&write_options, &fifo).is_err());
            // A regular file through the same open still reads its bytes.
            fs::write(dir.join("plain"), b"bytes").unwrap();
            let mut file = open(&read_options, &dir.join("plain")).unwrap();
            assert_eq!(file.read_to_end(&mut bytes).unwrap(), 5);
            assert_eq!(bytes, b"bytes");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// `NONBLOCK` guards the open itself and is then cleared: the returned
    /// handle must not carry a status flag the caller never asked for,
    /// while a flag they did ask for (`APPEND`, the log open) survives the
    /// clearing. A FIFO is the one exception — it keeps `NONBLOCK`, which
    /// its read-as-empty behaviour depends on.
    #[cfg(unix)]
    #[test]
    fn open_clears_nonblock_but_keeps_append() {
        use std::io::{Seek, SeekFrom};
        use std::os::unix::io::AsFd;
        let dir = scratch("open-flags");
        let path = dir.join("latest.log");
        fs::write(&path, b"old").unwrap();
        let mut options = OpenOptions::new();
        options.write(true).append(true);
        let mut file = open(&options, &path).unwrap();
        let flags = rustix::fs::fcntl_getfl(file.as_fd()).unwrap();
        assert!(!flags.contains(rustix::fs::OFlags::NONBLOCK), "{flags:?}");
        assert!(flags.contains(rustix::fs::OFlags::APPEND), "{flags:?}");
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"new").unwrap();
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), b"oldnew");
        let fifo = dir.join("planted");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            let mut read_options = OpenOptions::new();
            read_options.read(true);
            let file = open(&read_options, &fifo).unwrap();
            let flags = rustix::fs::fcntl_getfl(file.as_fd()).unwrap();
            assert!(flags.contains(rustix::fs::OFlags::NONBLOCK), "{flags:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A write-only FIFO keeps no `NONBLOCK`: with a reader attached the
    /// open succeeds, and the flag that guarded it must not ride along
    /// making writes `WouldBlock` when the pipe fills -- only a FIFO
    /// opened for reading keeps it (above). `APPEND`, which the caller
    /// did ask for, survives the clearing, and the bytes reach the reader.
    #[cfg(unix)]
    #[test]
    fn open_clears_nonblock_on_a_write_only_fifo() {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsFd;
        let dir = scratch("fifo-write-flags");
        let fifo = dir.join("planted");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            // The reader first, non-blocking so its own open does not
            // wait for the writer this test is about to open.
            let mut reader_options = OpenOptions::new();
            reader_options
                .read(true)
                .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
            let mut reader = reader_options.open(&fifo).unwrap();
            let mut write_options = OpenOptions::new();
            write_options.write(true).append(true);
            let mut writer = open(&write_options, &fifo).unwrap();
            let flags = rustix::fs::fcntl_getfl(writer.as_fd()).unwrap();
            assert!(!flags.contains(rustix::fs::OFlags::NONBLOCK), "{flags:?}");
            assert!(flags.contains(rustix::fs::OFlags::APPEND), "{flags:?}");
            writer.write_all(b"bytes").unwrap();
            drop(writer);
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, b"bytes");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A FIFO opened for reading *and* writing keeps no `NONBLOCK` either:
    /// `O_RDWR` does not contain the `O_WRONLY` bit the clearing check
    /// keyed on, so it used to keep the flag and its writes would
    /// `WouldBlock` when the pipe filled -- the status the write-only
    /// clearing above exists to avoid. Only a read-only FIFO keeps it.
    #[cfg(unix)]
    #[test]
    fn open_clears_nonblock_on_a_read_write_fifo() {
        use std::io::Read;
        use std::os::unix::io::AsFd;
        let dir = scratch("fifo-read-write-flags");
        let fifo = dir.join("planted");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            let mut options = OpenOptions::new();
            options.read(true).write(true);
            let mut file = open(&options, &fifo).unwrap();
            let flags = rustix::fs::fcntl_getfl(file.as_fd()).unwrap();
            assert!(!flags.contains(rustix::fs::OFlags::NONBLOCK), "{flags:?}");
            file.write_all(b"bytes").unwrap();
            let mut bytes = [0u8; 5];
            file.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes, b"bytes");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A link or stale file at a temporary's name is replaced by a new file; a link's target and a
    /// dangling link's missing target are untouched.
    #[cfg(unix)]
    #[test]
    fn create_replaces_a_link_without_writing_through_it() {
        let dir = scratch("create");
        fs::write(dir.join("outside"), b"keep").unwrap();
        link(&dir.join("outside"), &dir.join("level.dat_new"));
        link(&dir.join("missing"), &dir.join("c.0.0.mcc.tmp"));
        fs::write(dir.join("stale"), b"old bytes").unwrap();
        for name in ["level.dat_new", "c.0.0.mcc.tmp", "stale"] {
            create(&dir.join(name)).unwrap().write_all(b"new").unwrap();
            let meta = fs::symlink_metadata(dir.join(name)).unwrap();
            assert!(meta.is_file(), "{name}");
            assert_eq!(fs::read(dir.join(name)).unwrap(), b"new", "{name}");
        }
        assert_eq!(fs::read(dir.join("outside")).unwrap(), b"keep");
        assert!(!dir.join("missing").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Replacing a plain file through `write` keeps its permissions: a
    /// chmod-600 file must not come back umask-readable.
    #[cfg(unix)]
    #[test]
    fn write_preserves_existing_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("permissions");
        let path = dir.join("kv.json");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write(&path, b"new", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(
            fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // A mode the umask would strip bits from (group-writable under
        // the usual 0o022) is restored exactly, not left masked.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o664)).unwrap();
        write(&path, b"newer", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer");
        assert_eq!(
            fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777,
            0o664
        );
        // The usual mode the umask leaves untouched at creation is
        // preserved just the same, with no restoring `fchmod` needed.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write(&path, b"newest", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newest");
        assert_eq!(
            fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        // The special bits are permissions too: a setuid file must not
        // come back with them silently masked off.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o4755)).unwrap();
        write(&path, b"special", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"special");
        assert_eq!(
            fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o7777,
            0o4755
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A selected world or source tree may itself be a link, while links inside it are refused.
    #[cfg(unix)]
    #[test]
    fn create_allows_a_trusted_linked_root() {
        let real = scratch("root-real");
        let root = real.with_file_name(format!(
            "horizon-no-follow-root-link-{}",
            std::process::id()
        ));
        let _ = fs::remove_file(&root);
        link(&real, &root);
        let path = root.join("nested").join("file");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        create_in(&path, &root).unwrap();
        assert!(path.is_file());
        assert!(real.join("nested/file").is_file());
        let _ = fs::remove_file(&root);
        let _ = fs::remove_dir_all(&real);
    }

    /// A real folder at the name is refused and left standing, and a link
    /// as a parent below the root is refused while the root itself may be
    /// one (covered above).
    #[cfg(unix)]
    #[test]
    fn create_refuses_a_folder_and_a_linked_parent() {
        let dir = scratch("folder");
        fs::create_dir(dir.join("folder")).unwrap();
        let error = create(&dir.join("folder")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::IsADirectory, "{error}");
        assert!(dir.join("folder").is_dir());
        let elsewhere = scratch("folder-elsewhere");
        link(&elsewhere, &dir.join("linked"));
        let error = create_in(&dir.join("linked/file"), &dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        assert!(!elsewhere.join("file").exists());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&elsewhere);
    }

    /// The trusted root itself is never the file being created: a link
    /// standing as the root (a selected world may be one) is refused as a
    /// directory, not unlinked and replaced by a file, however the same
    /// root is spelled.
    #[cfg(unix)]
    #[test]
    fn create_refuses_the_trusted_root_itself() {
        let real = scratch("root-itself-real");
        fs::write(real.join("keep"), b"keep").unwrap();
        let root = real.with_file_name(format!(
            "horizon-no-follow-root-itself-{}",
            std::process::id()
        ));
        let _ = fs::remove_file(&root);
        link(&real, &root);
        for path in [root.clone(), root.join(".")] {
            let error = create_in(&path, &root).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::IsADirectory, "{error}");
            let error = write_in(&path, b"new", false, &root).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::IsADirectory, "{error}");
        }
        // The root link and what it names are untouched, and a file
        // inside the root is still created as usual.
        assert!(fs::symlink_metadata(&root).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(real.join("keep")).unwrap(), b"keep");
        create_in(&root.join("file"), &root).unwrap();
        assert!(real.join("file").is_file());
        let _ = fs::remove_file(&root);
        let _ = fs::remove_dir_all(&real);
    }

    /// A `..` behind a missing ancestor is still refused: the disk check
    /// stops at the missing folder (the caller may create it), but the
    /// lexical check must not, or the path escapes the trusted root once
    /// that folder exists.
    #[test]
    fn check_parents_refuses_dotdot_behind_a_missing_ancestor() {
        let dir = scratch("dotdot");
        let outside_name = format!("horizon-no-follow-outside-{}", std::process::id());
        let escaping = dir
            .join("missing")
            .join("..")
            .join("..")
            .join(&outside_name);
        let error = check_parents(&escaping, &dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        assert!(create_in(&escaping, &dir).is_err());
        assert!(!dir.parent().unwrap().join(&outside_name).exists());
        // A plain missing ancestor without `..` stays allowed.
        assert!(check_parents(&dir.join("missing").join("file"), &dir).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    /// `.` components name no location: `./world` and `world` are the same
    /// trusted root either way round, but a `.` root never claims an
    /// absolute path, and the filesystem root is refused as a folder.
    #[test]
    fn check_parents_ignores_dot_components_but_not_anchoring() {
        assert!(check_parents(Path::new("world/file"), Path::new("./world")).is_ok());
        assert!(check_parents(Path::new("./world/file"), Path::new("world")).is_ok());
        assert!(check_parents(Path::new("file"), Path::new(".")).is_ok());
        // The root itself, however spelled, is refused as a
        // directory here, not left for a caller to unlink and
        // replace with a file.
        assert_eq!(
            check_parents(Path::new("world"), Path::new("./world"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::IsADirectory
        );
        assert_eq!(
            check_parents(Path::new("/"), Path::new("/"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::IsADirectory
        );
        assert!(check_parents(Path::new("/etc/file"), Path::new(".")).is_err());
        assert!(check_parents(Path::new("/etc/file"), Path::new("")).is_err());
        assert!(check_parents(Path::new("world/../file"), Path::new("./world")).is_err());
        #[cfg(unix)]
        assert_eq!(
            create(Path::new("/")).unwrap_err().kind(),
            io::ErrorKind::IsADirectory
        );
    }

    /// Replacing a read-only file still writes the new bytes and leaves
    /// the replacement read-only, rather than failing on its own mode.
    #[cfg(unix)]
    #[test]
    fn write_replaces_a_read_only_file_and_keeps_it_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("readonly");
        let path = dir.join("kv.json");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        write(&path, b"new", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(
            fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777,
            0o444
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// `write` replaces the name itself, never what it names, and leaves no
    /// temporary behind: a link at the name is replaced with its target
    /// untouched, a hard link's other name keeps the old bytes, and a
    /// folder at the name is refused with nothing stray created.
    #[cfg(unix)]
    #[test]
    fn write_replaces_the_name_and_leaves_no_temporary() {
        let dir = scratch("write-replace");
        fs::write(dir.join("outside"), b"keep").unwrap();
        link(&dir.join("outside"), &dir.join("kv.json"));
        write_in(&dir.join("kv.json"), b"new", true, &dir).unwrap();
        assert_eq!(fs::read(dir.join("kv.json")).unwrap(), b"new");
        assert!(!fs::symlink_metadata(dir.join("kv.json"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(dir.join("outside")).unwrap(), b"keep");
        fs::hard_link(dir.join("kv.json"), dir.join("alias")).unwrap();
        write_in(&dir.join("kv.json"), b"newer", false, &dir).unwrap();
        assert_eq!(fs::read(dir.join("kv.json")).unwrap(), b"newer");
        assert_eq!(fs::read(dir.join("alias")).unwrap(), b"new");
        fs::create_dir(dir.join("folder")).unwrap();
        let error = write_in(&dir.join("folder"), b"new", false, &dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::IsADirectory, "{error}");
        assert!(dir.join("folder").is_dir());
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["alias", "folder", "kv.json", "outside"]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A synced write lands whole, leaves no temporary, and syncs the
    /// parent folder so the rename itself is durable; a bare relative
    /// name syncs the current folder, not an empty path.
    #[cfg(unix)]
    #[test]
    fn write_with_sync_replaces_and_syncs_the_parent() {
        let dir = scratch("write-sync");
        write_in(&dir.join("kv.json"), b"old", false, &dir).unwrap();
        write_in(&dir.join("kv.json"), b"new", true, &dir).unwrap();
        assert_eq!(fs::read(dir.join("kv.json")).unwrap(), b"new");
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["kv.json"]);
        sync_parent(&dir.join("kv.json")).unwrap();
        sync_parent(Path::new("kv.json")).unwrap();
        assert!(sync_parent(&dir.join("missing").join("kv.json")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /// The parent folder is looked up again after the rename, so a FIFO
    /// standing where it was must not block the sync the way a plain
    /// `File::open` of it would: the non-blocking open succeeds and
    /// syncing a FIFO is the best-effort `EINVAL` case, not a hang and
    /// not a failed write.
    #[cfg(unix)]
    #[test]
    fn sync_parent_does_not_block_on_a_fifo() {
        let dir = scratch("sync-fifo");
        let fifo = dir.join("swapped-parent");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            sync_parent(&fifo.join("kv.json")).unwrap();
            // A real folder still syncs as before.
            sync_parent(&dir.join("kv.json")).unwrap();
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A parent folder the caller may write and search but not read
    /// (mode `0o300`) still takes the temporary and the rename, so a
    /// synced write into it must not then fail on opening that folder
    /// to sync it: the replacement has already landed, and reporting
    /// it lost would be the false failure the best-effort folder sync
    /// exists to avoid.
    #[cfg(unix)]
    #[test]
    fn write_with_sync_into_a_write_only_parent() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("write-sync-write-only-parent");
        let parent = dir.join("parent");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o300)).unwrap();
        let written = write_in(&parent.join("kv.json"), b"new", true, &dir);
        let synced = sync_parent(&parent.join("kv.json"));
        // Restore before asserting, so cleanup can list the folder
        // even when an assertion below fails.
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        written.unwrap();
        synced.unwrap();
        assert_eq!(fs::read(parent.join("kv.json")).unwrap(), b"new");
        let _ = fs::remove_dir_all(&dir);
    }

    /// On Windows a read-only replacement must still be replaceable by the
    /// next `write`: deleting a read-only file is refused there, so the
    /// removal clears the bit on the same plain file first.
    #[cfg(windows)]
    #[test]
    fn write_replaces_a_read_only_file_on_windows() {
        let dir = scratch("readonly-windows");
        let path = dir.join("kv.json");
        fs::write(&path, b"old").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        write(&path, b"new", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        write(&path, b"newer", false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer");
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(false);
        let _ = fs::set_permissions(&path, permissions);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Anchoring must match in both directions, with no separate
    /// anchoring pass: an anchored root never claims a relative path,
    /// a relative or empty root never claims an absolute one, and a
    /// `..` as the only component below the root is outside it, not
    /// the root itself. The matching spellings still pass, and a
    /// direct child of an empty root stays allowed.
    #[test]
    fn check_parents_refuses_mismatched_anchoring_in_both_directions() {
        assert!(check_parents(Path::new("world/file"), Path::new("/world")).is_err());
        assert!(check_parents(Path::new("/world/file"), Path::new("world")).is_err());
        assert!(check_parents(Path::new("/file"), Path::new("")).is_err());
        assert!(check_parents(Path::new("file"), Path::new("/")).is_err());
        assert!(check_parents(Path::new("file"), Path::new("")).is_ok());
        assert!(check_parents(Path::new("/world/file"), Path::new("/world")).is_ok());
        let dir = scratch("anchoring");
        assert_eq!(
            check_parents(&dir.join(".."), &dir).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            check_parents(&dir, &dir).unwrap_err().kind(),
            io::ErrorKind::IsADirectory
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Append is cleared however it was asked for: a caller passing it as a
    /// custom flag (the way `open` replaces custom flags) must not get an
    /// append-only file back, or a seek-and-rewrite lands at the end
    /// instead of overwriting.
    #[cfg(unix)]
    #[test]
    fn create_clears_a_custom_append_flag() {
        use std::io::{Seek, SeekFrom};
        use std::os::unix::fs::OpenOptionsExt;
        let dir = scratch("create-custom-flags");
        let path = dir.join("level.dat_new");
        fs::write(&path, b"stale").unwrap();
        let mut options = OpenOptions::new();
        options
            .append(true)
            .custom_flags(rustix::fs::OFlags::APPEND.bits() as i32);
        let mut file = create_with(options, &path, &dir).unwrap();
        file.write_all(b"abcd").unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"XY").unwrap();
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), b"XYcd");
        let _ = fs::remove_dir_all(&dir);
    }

    /// The exclusive create is tried before anything at the name is
    /// stat'ed, so the cases that used to reach the removal through the
    /// stat must still land the same way through the `AlreadyExists`
    /// retry: a free name is created, a missing parent is `NotFound`
    /// with nothing made, and a read-only stale file or a FIFO standing
    /// at the name is replaced by a regular file, while a folder is
    /// still refused and left standing.
    #[cfg(unix)]
    #[test]
    fn create_tries_the_name_first_and_only_then_removes_what_stands_there() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("create-first");
        let free = dir.join("level.dat_new");
        create(&free).unwrap().write_all(b"new").unwrap();
        assert_eq!(fs::read(&free).unwrap(), b"new");
        let error = create_in(&dir.join("missing/file"), &dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound, "{error}");
        assert!(!dir.join("missing").exists());
        let stale = dir.join("stale");
        fs::write(&stale, b"old").unwrap();
        fs::set_permissions(&stale, fs::Permissions::from_mode(0o444)).unwrap();
        create(&stale).unwrap().write_all(b"new").unwrap();
        assert_eq!(fs::read(&stale).unwrap(), b"new");
        let fifo = dir.join("planted");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if made {
            create(&fifo).unwrap().write_all(b"new").unwrap();
            assert!(fs::symlink_metadata(&fifo).unwrap().is_file());
            assert_eq!(fs::read(&fifo).unwrap(), b"new");
        }
        fs::create_dir(dir.join("folder")).unwrap();
        let error = create(&dir.join("folder")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::IsADirectory, "{error}");
        assert!(dir.join("folder").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    /// A deeply nested path below the root is walked component by
    /// component in the one reserved buffer: every real folder passes
    /// and the file is created, while a link deep in the chain is
    /// refused and what it names stays untouched.
    #[cfg(unix)]
    #[test]
    fn check_parents_walks_a_deep_nested_path() {
        let dir = scratch("deep");
        let deep = dir.join("a/b/c/d/e/f");
        fs::create_dir_all(&deep).unwrap();
        let path = deep.join("file");
        assert!(check_parents(&path, &dir).is_ok());
        create_in(&path, &dir).unwrap();
        assert!(path.is_file());
        let elsewhere = scratch("deep-elsewhere");
        link(&elsewhere, &dir.join("a/b/c/linked"));
        let escaping = dir.join("a/b/c/linked/file");
        let error = check_parents(&escaping, &dir).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        assert!(create_in(&escaping, &dir).is_err());
        assert!(!elsewhere.join("file").exists());
        // A long final name is never copied into the walked path, and
        // a root spelled with a trailing `.` (longer than its spelling
        // in the path) still claims the same nested file, while the
        // linked parent above is refused whatever the final name is.
        let long_name = "a".repeat(200);
        assert!(check_parents(&deep.join(&long_name), &dir.join(".")).is_ok());
        assert!(check_parents(&dir.join("a/b/c/linked").join(&long_name), &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&elsewhere);
    }

    /// The temporary's name is formatted on the stack, so its widest
    /// spelling -- every field at its maximum -- must still fit the
    /// buffer whole, and the join must spell the same path the
    /// formatted string did for a bare name, the filesystem root and a
    /// folder with or without a trailing separator.
    #[test]
    fn temporary_path_names_the_temporary_beside_the_file() {
        let widest = temporary_path(Path::new("dir"), u32::MAX, u64::MAX, u64::MAX);
        assert_eq!(
            widest,
            Path::new("dir").join(format!(
                ".velors-write-{}-{}-{}.tmp",
                u32::MAX,
                u64::MAX,
                u64::MAX
            ))
        );
        // The bound the stack buffer is sized from, locked exactly:
        // a wider field or a longer prefix must fail here, not run
        // past the buffer in `temporary_path`.
        assert_eq!(widest.file_name().unwrap().len(), 70);
        for parent in ["", "/", "dir", "dir/", "dir//", ".", "..", "a/b"] {
            assert_eq!(
                temporary_path(Path::new(parent), 123, 456, 789),
                Path::new(parent).join(".velors-write-123-456-789.tmp"),
                "{parent:?}"
            );
        }
    }
}

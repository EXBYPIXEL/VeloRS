//! On-disk names shared by the game and offline world tools.
//!
//! Horizon copy, harmonized to Bedrock at the boundary: velors keeps
//! its Bedrock snapshot set in `worlds/<level-name>/` and has no
//! Anvil/native chunk conversion of its own, so the copied guards
//! are what stops a Horizon (Java) world folder pointed at velors
//! from being silently treated as an empty Bedrock world and mixed
//! with snapshot files. [`require_bedrock_world`] is that startup
//! guard; the offline datafix tools keep using [`require_anvil`].
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

pub const NATIVE_LEVEL: &str = "level.horizon.dat";
pub const NATIVE_STORE: &str = "chunks.horizon";
pub const CONVERT_JOURNAL: &str = ".chunk-convert-world";
pub const DIMENSION_CONVERT_JOURNALS: [&str; 2] =
    [".chunk-convert-to-native", ".chunk-convert-to-anvil"];
pub const PRUNE_STAGING: &str = ".horizon-prune";
pub const PRUNE_COMPLETE: &str = ".horizon-prune-complete";

pub fn require_no_dimension_conversion(dimension: &Path) -> io::Result<()> {
    for journal in DIMENSION_CONVERT_JOURNALS {
        let path = dimension.join(journal);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "{} has an unfinished chunk storage conversion",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

pub fn require_no_prune_transaction(dimension: &Path) -> io::Result<()> {
    for marker in [PRUNE_STAGING, PRUNE_COMPLETE] {
        let path = dimension.join(marker);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "{}: finish pending chunk-prune recovery before using native storage",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

pub fn is_native(world: &Path) -> bool {
    !matches!(fs::symlink_metadata(world.join(NATIVE_LEVEL)), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

/// What an existing directory named `chunks.horizon` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreDir {
    /// `commit.sec`, region files, or files and no subdirectories: native chunk records.
    Native,
    /// No entries. A native store is empty until its first flush (`SectorStore::open` creates
    /// the folder; `commit.sec` and region files come with the first write), and an Anvil
    /// dimension named `…/chunks.horizon` is empty until it saves. Either way it holds no records.
    Empty,
    /// Subdirectories and no store files: an Anvil dimension folder or an intermediate path.
    Dimension,
}

pub fn store_dir_kind(path: &Path) -> io::Result<StoreDir> {
    let mut empty = true;
    let mut has_subdir = false;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        empty = false;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        // A non-directory marker is still a marker (Horizon counted
        // the name alone): only a subdirectory named like a store file
        // is a dimension layout. Counting regular files and symlinks
        // only would let a store whose `commit.sec`/region entry is a
        // socket, FIFO, or device, with any subdirectory beside it,
        // classify as Dimension and slip past the Bedrock guard.
        // Marker names match case-insensitively
        // (as the `.sr` extension already did): on a case-insensitive
        // filesystem (Windows/macOS) `COMMIT.SEC` is the same file
        // Horizon would open, so an exact match would let it slip past
        // the same way beside a subdirectory.
        if !kind.is_dir()
            && (name.eq_ignore_ascii_case("commit.sec")
                || Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sr")))
        {
            return Ok(StoreDir::Native);
        }
        if kind.is_dir() {
            has_subdir = true;
        }
    }
    Ok(match (empty, has_subdir) {
        (true, _) => StoreDir::Empty,
        (false, true) => StoreDir::Dimension,
        (false, false) => StoreDir::Native,
    })
}

/// Whether `path` (an existing directory named `chunks.horizon`) holds native chunk records.
/// Outside a native world, an empty folder is not a store: refusing it protects no data, and
/// it may be an Anvil dimension with no saved chunks yet.
pub fn is_native_store_dir(path: &Path) -> io::Result<bool> {
    Ok(store_dir_kind(path)? == StoreDir::Native)
}

/// Whether `path`, a `chunks.horizon` folder directly in a level's folder, is that level's own
/// store rather than the folder of a level below it. Only a native world has stores, empty
/// ones included, and a store holds no folders: a level below named `…/chunks.horizon` keeps
/// its own store one folder further down.
pub fn is_own_native_store(path: &Path, native_world: bool) -> io::Result<bool> {
    if !native_world {
        return Ok(false);
    }
    // A store marker proves there are records here, not that the whole tree can be deleted.
    for entry in fs::read_dir(path)? {
        if !entry?.file_type()?.is_file() {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn has_conversion_journal(world: &Path) -> bool {
    !matches!(fs::symlink_metadata(world.join(CONVERT_JOURNAL)), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

/// Read the target format recorded in a world-level conversion journal, if present.
pub fn conversion_journal_target(world: &Path) -> io::Result<Option<String>> {
    let path = world.join(CONVERT_JOURNAL);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::other(format!(
                "{}: invalid chunk storage conversion journal",
                path.display()
            )));
        }
        Ok(_) => {}
    }
    const MAX_JOURNAL_BYTES: u64 = 64;
    let mut contents = Vec::new();
    fs::File::open(&path)?
        .take(MAX_JOURNAL_BYTES + 1)
        .read_to_end(&mut contents)?;
    let target = std::str::from_utf8(&contents).map(str::trim);
    match target {
        Ok(target @ ("native" | "anvil")) if contents.len() as u64 <= MAX_JOURNAL_BYTES => {
            Ok(Some(target.to_owned()))
        }
        _ => Err(io::Error::other(format!(
            "{}: unreadable chunk storage conversion journal",
            path.display()
        ))),
    }
}

pub fn require_no_conversion_journal(world: &Path) -> io::Result<()> {
    if let Some(target) = conversion_journal_target(world)? {
        return Err(io::Error::other(format!(
            "{}: world has an unfinished chunk storage conversion to {target}; re-run the conversion to finish it",
            world.display()
        )));
    }
    Ok(())
}

pub fn require_anvil(world: &Path, operation: &str) -> io::Result<()> {
    require_no_conversion_journal(world)?;
    if is_native(world) {
        return Err(io::Error::other(format!(
            "Cannot {operation}: {} uses native Horizon chunk storage",
            world.display()
        )));
    }
    // The level marker alone does not decide it here either: a partial
    // copy can lose `level.horizon.dat` while keeping the native
    // stores, and the offline tools must not then upgrade it as Anvil.
    require_no_native_storage(world, &format!("Cannot {operation}"), "")
}

/// Refuse every native store / unfinished-conversion marker a world
/// folder can hold: root and legacy dimension folders, then the
/// per-dimension tree. `context`/`hint` phrase the refusal for the
/// caller (Bedrock startup vs an offline Anvil operation).
fn require_no_native_storage(world: &Path, context: &str, hint: &str) -> io::Result<()> {
    for dir in [world.to_owned(), world.join("DIM-1"), world.join("DIM1")] {
        require_no_dimension_conversion(&dir)?;
        require_no_prune_transaction(&dir)?;
        require_no_native_store(&dir, context, hint)?;
    }
    require_no_dimension_native_storage(&world.join("dimensions"), 0, context, hint)
}

/// Refuse `dir`'s own `chunks.horizon` when it holds native records.
/// A missing folder is fine, and an empty or dimension-like one holds
/// no records, so neither is refused (see [`StoreDir`]).
fn require_no_native_store(dir: &Path, context: &str, hint: &str) -> io::Result<()> {
    let store = dir.join(NATIVE_STORE);
    // A symlink (dangling, or pointing at a folder) is not a store
    // directory: `read_dir` would follow it, and a dangling one reads
    // as NotFound — indistinguishable from a missing folder below.
    // Refuse it the way the dimension scan refuses a non-directory
    // store, instead of silently treating it as absent.
    match fs::symlink_metadata(&store) {
        Ok(metadata) if !metadata.is_dir() => {
            return Err(io::Error::other(format!(
                "{context}: {} is not a native store directory{hint}",
                store.display()
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    match is_native_store_dir(&store) {
        Ok(true) => Err(io::Error::other(format!(
            "{context}: {} holds native Horizon chunk records{hint}",
            store.display()
        ))),
        Ok(false) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
            Err(io::Error::other(format!(
                "{context}: {} is not a native store directory{hint}",
                store.display()
            )))
        }
        Err(error) => Err(error),
    }
}

/// Horizon keeps one native store per dimension, at
/// `dimensions/<namespace>/<path>/chunks.horizon` (the path may nest),
/// with the conversion journals and prune markers beside it — not in
/// the world root. Walk that tree the way Horizon's own
/// `scan_dimension_storage` does: stores and markers only count at
/// dimension depth (2+), a dimension itself named `chunks.horizon`
/// (subdirectories, no store files) is descended into rather than
/// refused, converter sidecars (`chunks.horizon.backup`,
/// `.chunk-convert-staging-*`) are backups, not live stores, and
/// symlinks are never followed: a symlinked directory in the tree
/// (the `dimensions` folder itself, a namespace, or a dimension)
/// hides its whole subtree from the scan, so it is refused the way
/// a symlinked store is, instead of being silently skipped.
fn require_no_dimension_native_storage(
    root: &Path,
    root_depth: usize,
    context: &str,
    hint: &str,
) -> io::Result<()> {
    // Explicit worklist, not recursion: the tree is whatever folder the
    // user pointed level-name at, and a deeply nested one must refuse
    // (or pass) cleanly instead of overflowing the startup stack.
    let mut pending = vec![(root.to_owned(), root_depth)];
    while let Some((path, depth)) = pending.pop() {
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => (),
            Ok(metadata)
                if metadata.file_type().is_symlink()
                    && fs::metadata(&path).is_ok_and(|target| target.is_dir()) =>
            {
                return Err(io::Error::other(format!(
                    "{context}: {} is a symlinked directory in the Horizon \
                     dimensions tree, so its chunk storage cannot be checked{hint}",
                    path.display()
                )));
            }
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        }
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name();
            let name_str = name.to_str();
            // `entry.path()` allocates a PathBuf copying the whole
            // parent path, so build it only in the branches that use
            // it: entries the scan ignores (regular files beside a
            // store, converter sidecars) never pay for it.
            // Refusal names match case-insensitively, like the store
            // markers in `store_dir_kind`: on a case-insensitive
            // filesystem an upper-case store/marker is the same entry
            // Horizon would open, and the scan enumerates names rather
            // than looking them up, so an exact match would miss it.
            // The converter-sidecar exemption below stays exact, so
            // this only ever widens refusal, never an exemption.
            if depth >= 2
                && name_str.is_some_and(|name| {
                    [
                        ".chunk-convert-to-native",
                        ".chunk-convert-to-anvil",
                        PRUNE_STAGING,
                        PRUNE_COMPLETE,
                    ]
                    .iter()
                    .any(|marker| name.eq_ignore_ascii_case(marker))
                })
            {
                return Err(io::Error::other(format!(
                    "{context}: {} has an unfinished Horizon chunk storage \
                     conversion or prune{hint}",
                    entry.path().display()
                )));
            } else if depth >= 2 && name.eq_ignore_ascii_case(NATIVE_STORE) {
                let path = entry.path();
                if !kind.is_dir() {
                    return Err(io::Error::other(format!(
                        "{context}: {} is not a native store directory{hint}",
                        path.display()
                    )));
                }
                match store_dir_kind(&path)? {
                    StoreDir::Native => {
                        return Err(io::Error::other(format!(
                            "{context}: {} holds native Horizon chunk records{hint}",
                            path.display()
                        )));
                    }
                    StoreDir::Empty => (),
                    StoreDir::Dimension => pending.push((path, depth + 1)),
                }
            } else if depth >= 2
                && name_str.is_some_and(|name| {
                    name == "chunks.horizon.backup"
                        || name.starts_with(".chunk-convert-staging-")
                })
            {
                // Converter sidecar: a backup, not a live store, whether
                // it is a real folder or a symlink to one.
            } else if kind.is_symlink() {
                let path = entry.path();
                if fs::metadata(&path).is_ok_and(|target| target.is_dir()) {
                    return Err(io::Error::other(format!(
                        "{context}: {} is a symlinked directory in the Horizon \
                         dimensions tree, so its chunk storage cannot be checked{hint}",
                        path.display()
                    )));
                }
            } else if kind.is_dir() {
                pending.push((entry.path(), depth + 1));
            }
        }
    }
    Ok(())
}

/// Bedrock startup guard for `worlds/<level-name>/`: refuse a folder
/// that is really a Horizon native world (or mid chunk-storage
/// conversion) instead of writing the Bedrock snapshot set into it.
/// A missing folder is a fresh Bedrock world, and an empty or
/// dimension-like `chunks.horizon` folder holds no native records,
/// so neither is refused (see [`StoreDir`]). The level marker alone
/// does not decide it: a partial copy can lose `level.horizon.dat`
/// while keeping the per-dimension stores, so those are scanned too.
pub fn require_bedrock_world(world: &Path) -> io::Result<()> {
    require_no_conversion_journal(world)?;
    if is_native(world) {
        return Err(io::Error::other(format!(
            "Cannot start: {} uses native Horizon chunk storage; \
             point level-name at a Bedrock world folder",
            world.display()
        )));
    }
    require_no_native_storage(
        world,
        "Cannot start",
        "; point level-name at a Bedrock world folder",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_journal_target_rejects_oversized_journal() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-world-storage-journal-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let journal = dir.join(CONVERT_JOURNAL);
        fs::write(&journal, b"native\n").unwrap();
        assert_eq!(
            conversion_journal_target(&dir).unwrap().as_deref(),
            Some("native")
        );
        fs::write(&journal, format!("native{}\n", " ".repeat(128))).unwrap();
        let error =
            conversion_journal_target(&dir).expect_err("oversized journal must be rejected");
        assert!(error.to_string().contains("unreadable"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_level_owns_its_native_store_but_not_a_level_below_named_like_one() {
        let root = std::env::temp_dir().join(format!("horizon-own-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = root.join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        assert!(is_own_native_store(&store, true).unwrap(), "empty store");
        fs::write(store.join("r.0.0.sr"), b"store").unwrap();
        assert!(
            is_own_native_store(&store, true).unwrap(),
            "store with records"
        );
        assert!(!is_own_native_store(&store, false).unwrap(), "Anvil world");
        let below = root.join("below").join(NATIVE_STORE);
        fs::create_dir_all(below.join(NATIVE_STORE)).unwrap();
        assert!(!is_own_native_store(&below, true).unwrap(), "level below");
        fs::write(below.join("commit.sec"), b"parent").unwrap();
        assert!(
            !is_own_native_store(&below, true).unwrap(),
            "the parent's first flush must not hide a level below it"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bedrock_world_guard_refuses_native_and_unfinished_conversion_only() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-world-guard-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        // Missing folder: fresh Bedrock world.
        assert!(require_bedrock_world(&root).is_ok());
        fs::create_dir_all(&root).unwrap();
        assert!(require_bedrock_world(&root).is_ok(), "empty folder");
        // Empty chunks.horizon holds no records: not refused.
        let store = root.join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        assert!(require_bedrock_world(&root).is_ok(), "empty store folder");
        // Native records without the level marker (partial copy).
        fs::write(store.join("commit.sec"), b"store").unwrap();
        assert!(require_bedrock_world(&root).is_err(), "native records");
        fs::remove_dir_all(&store).unwrap();
        // Native level marker.
        fs::write(root.join(NATIVE_LEVEL), b"native").unwrap();
        assert!(require_bedrock_world(&root).is_err(), "native level");
        fs::remove_file(root.join(NATIVE_LEVEL)).unwrap();
        // Unfinished conversion journal.
        fs::write(root.join(CONVERT_JOURNAL), b"native\n").unwrap();
        assert!(require_bedrock_world(&root).is_err(), "conversion journal");
        fs::remove_file(root.join(CONVERT_JOURNAL)).unwrap();
        assert!(require_bedrock_world(&root).is_ok(), "clean again");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bedrock_world_guard_scans_per_dimension_native_stores() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-dimension-guard-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        // Partial copy: no level marker, but the overworld dimension
        // still holds its native store records.
        let overworld = root.join("dimensions/minecraft/overworld");
        let store = overworld.join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        assert!(require_bedrock_world(&root).is_ok(), "empty dimension store");
        fs::write(store.join("commit.sec"), b"store").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "per-dimension native records"
        );
        fs::remove_dir_all(&store).unwrap();
        // A dimension conversion journal beside the store.
        fs::write(overworld.join(DIMENSION_CONVERT_JOURNALS[0]), b"").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "dimension conversion journal"
        );
        fs::remove_file(overworld.join(DIMENSION_CONVERT_JOURNALS[0])).unwrap();
        // A converter backup is not a live store.
        let backup = overworld.join("chunks.horizon.backup").join(NATIVE_STORE);
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("commit.sec"), b"store").unwrap();
        assert!(require_bedrock_world(&root).is_ok(), "converter backup");
        // A dimension itself named chunks.horizon is descended into:
        // its own nested store still refuses.
        let named = root.join("dimensions/pack").join(NATIVE_STORE);
        let nested = named.join(NATIVE_STORE);
        fs::create_dir_all(&nested).unwrap();
        assert!(
            require_bedrock_world(&root).is_ok(),
            "dimension named like a store, empty nested store"
        );
        fs::write(nested.join("r.0.0.sr"), b"store").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "nested store of a dimension named like one"
        );
        fs::remove_dir_all(root.join("dimensions/pack")).unwrap();
        // Legacy dimension folder holding a store.
        let legacy = root.join("DIM-1").join(NATIVE_STORE);
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("commit.sec"), b"store").unwrap();
        assert!(require_bedrock_world(&root).is_err(), "DIM-1 native records");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn store_dir_kind_counts_only_regular_files_as_store_markers() {
        let root = std::env::temp_dir().join(format!(
            "horizon-store-dir-kind-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let store = root.join(NATIVE_STORE);
        // A subdirectory named like a store file is a dimension layout,
        // not native records.
        fs::create_dir_all(store.join("commit.sec")).unwrap();
        fs::create_dir_all(store.join("region.sr")).unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Dimension);
        assert!(!is_native_store_dir(&store).unwrap());
        assert!(require_bedrock_world(&root).is_ok());
        // The same names as regular files are native records.
        fs::remove_dir_all(&store).unwrap();
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("r.0.0.SR"), b"store").unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Native);
        assert!(require_bedrock_world(&root).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn store_dir_kind_counts_symlinked_store_markers() {
        let root = std::env::temp_dir().join(format!(
            "horizon-store-dir-kind-symlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let store = root.join(NATIVE_STORE);
        // A subdirectory beside a symlinked marker must not reclassify
        // the store as a dimension layout and slip past the guard.
        fs::create_dir_all(store.join("nested")).unwrap();
        fs::write(root.join("commit-target"), b"store").unwrap();
        std::os::unix::fs::symlink(root.join("commit-target"), store.join("commit.sec"))
            .unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Native);
        assert!(require_bedrock_world(&root).is_err());
        fs::remove_file(store.join("commit.sec")).unwrap();
        std::os::unix::fs::symlink(root.join("commit-target"), store.join("r.0.0.sr"))
            .unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Native);
        assert!(require_bedrock_world(&root).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn store_dir_kind_counts_non_directory_store_markers() {
        let root =
            std::env::temp_dir().join(format!("horizon-store-sock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = root.join(NATIVE_STORE);
        // A subdirectory beside a socket (or FIFO/device) named like a
        // store file must not reclassify the store as a dimension
        // layout and slip past the guard: only a subdirectory with
        // that name is a dimension layout.
        fs::create_dir_all(store.join("nested")).unwrap();
        let socket =
            std::os::unix::net::UnixListener::bind(store.join("commit.sec")).unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Native);
        assert!(require_bedrock_world(&root).is_err());
        drop(socket);
        fs::remove_file(store.join("commit.sec")).unwrap();
        let socket =
            std::os::unix::net::UnixListener::bind(store.join("r.0.0.sr")).unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Native);
        assert!(require_bedrock_world(&root).is_err());
        drop(socket);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bedrock_world_guard_refuses_a_file_named_like_a_store() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-store-file-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(NATIVE_STORE), b"not a directory").unwrap();
        let error = require_bedrock_world(&root).expect_err("store file must be refused");
        assert!(
            error.to_string().contains("not a native store directory"),
            "{error}"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn bedrock_world_guard_refuses_a_symlink_named_like_a_store() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-store-symlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        // Dangling symlink: read_dir reports NotFound, which must not
        // be mistaken for a missing (hence harmless) store folder.
        std::os::unix::fs::symlink(root.join("nowhere"), root.join(NATIVE_STORE)).unwrap();
        let error = require_bedrock_world(&root).expect_err("dangling store symlink refused");
        assert!(
            error.to_string().contains("not a native store directory"),
            "{error}"
        );
        fs::remove_file(root.join(NATIVE_STORE)).unwrap();
        // Symlink to an empty folder: still not a store directory,
        // matching the dimension scan's refusal of non-directory stores.
        let empty = root.join("empty-target");
        fs::create_dir_all(&empty).unwrap();
        std::os::unix::fs::symlink(&empty, root.join(NATIVE_STORE)).unwrap();
        let error = require_bedrock_world(&root).expect_err("store symlink refused");
        assert!(
            error.to_string().contains("not a native store directory"),
            "{error}"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn bedrock_world_guard_refuses_symlinked_dimension_directories() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-dimension-symlink-{}",
            std::process::id()
        ));
        let outside = std::env::temp_dir().join(format!(
            "horizon-bedrock-dimension-symlink-target-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
        // A real Horizon dimension tree outside the world folder.
        let store = outside.join("minecraft/overworld").join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("commit.sec"), b"store").unwrap();
        fs::create_dir_all(&root).unwrap();
        // The dimensions folder itself is a symlink: the scan must not
        // silently skip the native records behind it.
        std::os::unix::fs::symlink(&outside, root.join("dimensions")).unwrap();
        let error =
            require_bedrock_world(&root).expect_err("symlinked dimensions folder refused");
        assert!(error.to_string().contains("symlinked directory"), "{error}");
        fs::remove_file(root.join("dimensions")).unwrap();
        // A dimension folder is a symlink to the native dimension.
        let namespace = root.join("dimensions/minecraft");
        fs::create_dir_all(&namespace).unwrap();
        std::os::unix::fs::symlink(
            outside.join("minecraft/overworld"),
            namespace.join("overworld"),
        )
        .unwrap();
        let error = require_bedrock_world(&root).expect_err("symlinked dimension refused");
        assert!(error.to_string().contains("symlinked directory"), "{error}");
        fs::remove_file(namespace.join("overworld")).unwrap();
        // A symlink to a file hides no subtree, and a converter backup
        // symlink is still a backup: neither is refused.
        let dimension = namespace.join("overworld");
        fs::create_dir_all(&dimension).unwrap();
        fs::write(outside.join("level.dat"), b"level").unwrap();
        std::os::unix::fs::symlink(outside.join("level.dat"), dimension.join("level.dat"))
            .unwrap();
        std::os::unix::fs::symlink(
            outside.join("minecraft/overworld"),
            dimension.join("chunks.horizon.backup"),
        )
        .unwrap();
        assert!(
            require_bedrock_world(&root).is_ok(),
            "file symlink and backup symlink"
        );
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn conversion_journal_target_rejects_non_utf8_journal() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-world-storage-journal-utf8-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(CONVERT_JOURNAL), [0xff, 0xfe]).unwrap();
        let error =
            conversion_journal_target(&dir).expect_err("non-UTF-8 journal must be rejected");
        assert!(error.to_string().contains("unreadable"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn require_anvil_refuses_partial_native_copy_without_level_marker() {
        let root = std::env::temp_dir().join(format!(
            "horizon-require-anvil-partial-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        // Empty store folder holds no records: still Anvil.
        let store = root.join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        assert!(require_anvil(&root, "upgrade world").is_ok(), "empty store");
        // Native records but no level.horizon.dat (partial copy) must
        // not be upgraded as Anvil, and the refusal names the operation,
        // not the Bedrock startup hint.
        fs::write(store.join("commit.sec"), b"store").unwrap();
        let error = require_anvil(&root, "upgrade world").expect_err("root native records");
        assert!(error.to_string().contains("Cannot upgrade world"), "{error}");
        assert!(!error.to_string().contains("level-name"), "{error}");
        fs::remove_dir_all(&store).unwrap();
        // Same for a per-dimension store.
        let dim_store = root
            .join("dimensions/minecraft/overworld")
            .join(NATIVE_STORE);
        fs::create_dir_all(&dim_store).unwrap();
        fs::write(dim_store.join("r.0.0.sr"), b"store").unwrap();
        assert!(
            require_anvil(&root, "upgrade world").is_err(),
            "per-dimension native records"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bedrock_world_guard_ignores_regular_files_outside_dimension_stores() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-dimension-files-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        // Store/marker names only count at dimension depth and inside a
        // store: the same names as regular files above that depth, or
        // beside the store, hold no native records.
        let dimension = root.join("dimensions/minecraft/overworld");
        fs::create_dir_all(&dimension).unwrap();
        fs::write(root.join("dimensions").join(NATIVE_STORE), b"file").unwrap();
        fs::write(root.join("dimensions/minecraft").join(NATIVE_STORE), b"file").unwrap();
        fs::write(dimension.join("commit.sec"), b"file").unwrap();
        fs::write(dimension.join("r.0.0.sr"), b"file").unwrap();
        fs::write(dimension.join("level.dat"), b"file").unwrap();
        assert!(
            require_bedrock_world(&root).is_ok(),
            "regular files outside a dimension store"
        );
        // The scan still descends past them to the dimension's store.
        let store = dimension.join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("commit.sec"), b"store").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "native records beside ignored regular files"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bedrock_world_guard_refuses_case_variant_native_names() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-case-variant-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        // On a case-insensitive filesystem (Windows/macOS) these are
        // the same entries Horizon would open; the scan enumerates
        // names, so it must not match them exactly only.
        let dimension = root.join("dimensions/minecraft/overworld");
        let store = dimension.join("CHUNKS.HORIZON");
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("commit.sec"), b"store").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "upper-case dimension store"
        );
        fs::remove_dir_all(&store).unwrap();
        fs::write(dimension.join(".CHUNK-CONVERT-TO-NATIVE"), b"").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "upper-case conversion marker"
        );
        fs::remove_dir_all(&root).unwrap();
        // An upper-case commit marker beside a subdirectory is still
        // native records, not a dimension layout.
        let store = root.join(NATIVE_STORE);
        fs::create_dir_all(store.join("nested")).unwrap();
        fs::write(store.join("COMMIT.SEC"), b"store").unwrap();
        assert_eq!(store_dir_kind(&store).unwrap(), StoreDir::Native);
        assert!(require_bedrock_world(&root).is_err(), "COMMIT.SEC marker");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bedrock_world_guard_scans_a_deeply_nested_dimensions_tree() {
        let root = std::env::temp_dir().join(format!(
            "horizon-bedrock-deep-dimensions-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        // Far deeper than any real dimension path; the scan must finish
        // (and still find the store at the bottom) without recursion.
        let mut deep = root.join("dimensions");
        for _ in 0..300 {
            deep.push("d");
        }
        let store = deep.join(NATIVE_STORE);
        fs::create_dir_all(&store).unwrap();
        assert!(require_bedrock_world(&root).is_ok(), "empty deep store");
        fs::write(store.join("commit.sec"), b"store").unwrap();
        assert!(
            require_bedrock_world(&root).is_err(),
            "native records at the bottom of a deep tree"
        );
        fs::remove_dir_all(&root).unwrap();
    }
}

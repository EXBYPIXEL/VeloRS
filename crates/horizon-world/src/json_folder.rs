//! A data folder's files read from the disk once while a load holds them.
//! Several tables are built from the same folder (the recipes: the crafting
//! tables, the stations, the recipe book, brewing), and each used to list and
//! read every file again: on a hard disk or under a virus scanner, each open
//! costs. The first reader lists and reads the folder; later readers share
//! those bytes for as long as one of them holds the [`Folder`], then it is
//! gone (nothing is kept past the load).
//!
//! Copied from Horizon, then harmonized for Bedrock: a folder's sharing
//! identity is its canonical path (the Bedrock data dir is reached through
//! symlinks and `.`/`..` spellings on Android/Windows), and listing
//! follows a symlinked subfolder once per real folder so a link cycle in
//! a pack cannot hang the load or list a file under two ids.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock, Weak},
};

/// One file: its path inside the folder without `.json` (`a/b`, as an id has
/// it), the file, and its bytes or the error reading it gave.
pub struct File {
    pub name: String,
    pub path: PathBuf,
    bytes: Result<Box<[u8]>, (io::ErrorKind, String)>,
}
impl File {
    pub fn bytes(&self) -> io::Result<&[u8]> {
        self.bytes
            .as_deref()
            .map_err(|(kind, message)| io::Error::new(*kind, message.clone()))
    }
}

/// Every `.json` file under a folder, its subfolders' too, in name order.
pub struct Folder {
    pub files: Vec<File>,
}

static OPEN: Mutex<Vec<(PathBuf, Weak<Folder>)>> = Mutex::new(Vec::new());

/// A loader already reading a folder. Resource tables start on several
/// threads; without this small single-flight gate, two of them can both miss
/// `OPEN` and walk/read the same tag or recipe directory before either has a
/// chance to publish its bytes.
struct InFlight {
    result: Mutex<Option<Result<Arc<Folder>, (io::ErrorKind, String)>>>,
    ready: Condvar,
}
static IN_FLIGHT: OnceLock<Mutex<std::collections::HashMap<PathBuf, Arc<InFlight>>>> =
    OnceLock::new();

fn in_flight() -> &'static Mutex<std::collections::HashMap<PathBuf, Arc<InFlight>>> {
    IN_FLIGHT.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn find(open: &[(PathBuf, Weak<Folder>)], dir: &Path) -> Option<Arc<Folder>> {
    // Skip a dead entry for this folder instead of stopping at it: it
    // must not shadow a live entry pushed after it.
    open.iter()
        .filter(|(d, _)| d == dir)
        .find_map(|(_, f)| f.upgrade())
}

/// The identity a folder is shared under: the same folder reached by
/// another spelling (`./`, a trailing slash, `sub/..`, a symlinked data
/// dir -- the Bedrock server's data folder on Android/Windows is routinely
/// one) is the same folder, so its readers share one copy and one
/// single-flight read instead of listing and reading it once per spelling.
/// A folder that can't be canonicalized (it may not exist yet) falls back
/// to its absolute spelling with `.` dropped but `..` kept: folding `..`
/// away lexically would mint an existing folder's identity for a path
/// that cannot be resolved at all (`dir/missing/..` is not `dir` when
/// `missing` does not exist, and through a symlink `..` need not even
/// land where the spelling suggests), so a reader of the bogus path
/// would be handed the held copy instead of an error. Keeping `..`
/// means such a key can never collide with a canonical one; a folder
/// that does exist canonicalizes above, so real spellings still share.
/// The empty path is not the current directory either: it keeps an
/// empty key no folder can be held under. Only the sharing key is
/// normalized; files keep the first reader's paths.
fn key(dir: &Path) -> PathBuf {
    if dir.as_os_str().is_empty() {
        return PathBuf::new();
    }
    if let Ok(canonical) = fs::canonicalize(dir) {
        return canonical;
    }
    let absolute = if dir.is_absolute() {
        dir.to_owned()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(dir)
    };
    let mut folded = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => folded.push(".."),
            other => folded.push(other.as_os_str()),
        }
    }
    folded
}

/// `dir`'s files if another reader holds them, without reading anything.
/// No production caller in the live tree (only this module's tests), so
/// it is test-only rather than public surface nothing calls.
#[cfg(test)]
fn held(dir: &Path) -> Option<Arc<Folder>> {
    find(&OPEN.lock().unwrap_or_else(|e| e.into_inner()), &key(dir))
}

/// The `.json` files under `dir`: shared with any other reader holding them,
/// else listed and read now. An error when `dir` itself can't be listed.
fn read_uncached(dir: &Path, key: &Path) -> io::Result<Arc<Folder>> {
    let files = match prepared(dir) {
        Some(files) => files,
        None => list(dir)?
            .into_iter()
            .map(|(name, path)| {
                let bytes = fs::read(&path)
                    .map(Vec::into_boxed_slice)
                    .map_err(|e| (e.kind(), e.to_string()));
                File { name, path, bytes }
            })
            .collect(),
    };
    let folder = Arc::new(Folder { files });
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    // Another reader may have read it meanwhile: share one copy.
    if let Some(theirs) = find(&open, key) {
        return Ok(theirs);
    }
    open.retain(|(_, f)| f.strong_count() > 0);
    open.push((key.to_owned(), Arc::downgrade(&folder)));
    Ok(folder)
}

pub fn read(dir: &Path) -> io::Result<Arc<Folder>> {
    // The empty path names no folder (it is not the current directory):
    // neither the held copy nor a prepared root may answer for it.
    if dir.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty folder path",
        ));
    }
    let key = key(dir);
    if let Some(folder) = find(&OPEN.lock().unwrap_or_else(|e| e.into_inner()), &key) {
        return Ok(folder);
    }
    let (flight, leader) = {
        let mut flights = in_flight().lock().unwrap_or_else(|e| e.into_inner());
        match flights.entry(key.clone()) {
            std::collections::hash_map::Entry::Occupied(entry) => (entry.get().clone(), false),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let flight = Arc::new(InFlight {
                    result: Mutex::new(None),
                    ready: Condvar::new(),
                });
                entry.insert(flight.clone());
                (flight, true)
            }
        }
    };
    if !leader {
        let mut result = flight.result.lock().unwrap_or_else(|e| e.into_inner());
        while result.is_none() {
            result = flight.ready.wait(result).unwrap_or_else(|e| e.into_inner());
        }
        return result
            .clone()
            .expect("json folder flight result")
            .map_err(|(kind, message)| io::Error::new(kind, message));
    }

    // A panic in the leader must not strand the followers waiting on
    // this flight (or leave it registered) forever: publish an error
    // for them, then let the panic continue on this thread.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        read_uncached(dir, &key)
    }));
    let result = match &outcome {
        Ok(result) => result
            .as_ref()
            .map(Arc::clone)
            .map_err(|e| (e.kind(), e.to_string())),
        Err(_) => Err((
            io::ErrorKind::Other,
            "json folder read panicked".to_owned(),
        )),
    };
    // Unregister before waking the followers: a reader arriving after
    // the read finished is not part of this flight, and joining it
    // would hand that reader this flight's error -- or bytes every
    // holder has since dropped -- instead of reading again. The
    // followers already hold the flight itself.
    {
        let mut flights = in_flight().lock().unwrap_or_else(|e| e.into_inner());
        if flights
            .get(&key)
            .is_some_and(|f| Arc::ptr_eq(f, &flight))
        {
            flights.remove(&key);
        }
    }
    {
        let mut published = flight.result.lock().unwrap_or_else(|e| e.into_inner());
        *published = Some(result.clone());
        flight.ready.notify_all();
    }
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
    result.map_err(|(kind, message)| io::Error::new(kind, message))
}

/// Whether one path component of a prepared name is a plain folder
/// name: not empty, `.` or `..`. The disk listing never mints those
/// (a `read_dir` entry is never `.`/`..`), so a data file holding
/// them -- damaged, or written by something else -- must not either:
/// a `..` namespace or folder component is joined back onto the
/// data folder by callers and walks out of it.
fn plain_component(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
}

/// Whether a prepared file's name is one the disk listing could mint:
/// every folder component plain, the file component non-empty. The
/// file component may itself be `.` or `..` -- the disk lists
/// `..json` and `...json` under those ids, and the `.json` suffix
/// re-attached below keeps the path inside the folder.
fn plain_name(name: &str) -> bool {
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_some() {
            if !plain_component(part) {
                return false;
            }
        } else if part.is_empty() {
            // A file named only `.json` has no id: the disk listing
            // excludes it (its extension is none), so the data file
            // must not mint an empty or `sub/` name for it either.
            return false;
        }
    }
    true
}

/// `dir`'s `.json` files from its prepared root's `horizon-data.bin`, when
/// that holds them: one open handle instead of a file opened for each.
fn prepared(dir: &Path) -> Option<Vec<File>> {
    let (data, rel) = horizon_core::prepared_files::find(dir)?;
    let prefix = format!("{rel}/");
    let mut files: Vec<File> = data
        .list(&rel)?
        .into_iter()
        .filter_map(|full| {
            let name = full.strip_prefix(&prefix)?.strip_suffix(".json")?;
            if !plain_name(name) {
                return None;
            }
            let bytes = data.read(full)?;
            Some(File {
                name: name.to_owned(),
                path: dir.join(format!("{name}.json")),
                bytes: bytes
                    .map(Vec::into_boxed_slice)
                    .map_err(|e| (e.kind(), e.to_string())),
            })
        })
        .collect();
    // In `list`'s order: by id, not by file name.
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Some(files)
}

/// The namespace folders under a `data` folder, sorted: those on the disk and
/// those a prepared root holds only in its data file.
pub fn namespaces(data: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .collect();
    if let Some(files) = horizon_core::prepared_files::files_under(data) {
        out.extend(files.iter().filter_map(|f| {
            // A namespace is a folder component: the disk never
            // yields an empty, `.` or `..` one, and callers join
            // the name back onto the data folder.
            let namespace = f.split_once('/')?.0;
            plain_component(namespace).then(|| namespace.to_owned())
        }));
    }
    out.sort();
    out.dedup();
    out
}

/// The `.json` files under `dir` and its subfolders, in name order: each
/// one's path inside the folder without the extension (`a/b`) and its file.
/// An error when `dir` itself can't be listed; a subfolder or an entry that
/// can't be is warned and skipped, as vanilla's `PathPackResources` keeps
/// what it found.
pub fn list(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    // A symlinked subfolder is followed (a pack may link its data in), but
    // each real folder is listed once: a link back to an ancestor -- or an
    // alias of a sibling -- would otherwise list its files again under a
    // second id, and a cycle would never finish.
    let mut visited = std::collections::HashSet::new();
    visited.insert(key(dir));
    // A real folder claims its files under its own name before any link
    // to it is followed: `read_dir` order is the filesystem's, so
    // claiming in entry order let an alias (`aaa -> brewing`) win over
    // the real folder on some disks and list every file under the
    // alias's id instead of its own. Linked folders wait until every
    // real folder reachable so far is listed; among links to one
    // folder, the first name in sorted order wins, every run alike.
    let mut stack = vec![dir.to_owned()];
    let mut linked: Vec<PathBuf> = Vec::new();
    let mut root = true;
    loop {
        if stack.is_empty() {
            if linked.is_empty() {
                break;
            }
            // One link at a time, so its real subfolders claim their
            // names before the next link is followed.
            linked.sort();
            let path = linked.remove(0);
            if visited.insert(key(&path)) {
                stack.push(path);
            } else {
                log::warn!("Horizon: {} is already listed; skipped", path.display());
            }
            continue;
        }
        let current = stack.pop().expect("stack checked non-empty");
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(e) if root => return Err(e),
            Err(e) => {
                log::warn!("Horizon: failed to list {}: {e}", current.display());
                continue;
            }
        };
        root = false;
        // Keep each entry's type from the listing itself: on Unix it is
        // the `d_type` the directory already gave and on Windows it is
        // in the directory entry, so a real folder, file or FIFO needs
        // no stat of its own -- under a virus scanner or on a hard disk
        // that was two stats (`is_dir`, then `metadata`) for every one
        // of a folder's thousands of files. Only a link (whose type
        // says nothing about its target) or an entry whose type the
        // listing could not give is followed with a stat, as before.
        let mut paths: Vec<(PathBuf, Option<fs::FileType>)> = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => paths.push((entry.path(), entry.file_type().ok())),
                Err(e) => {
                    log::warn!("Horizon: failed to list an entry of {}: {e}", dir.display())
                }
            }
        }
        // Entry paths in one folder are distinct, so unstable is exact.
        paths.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (path, kind) in paths {
            match kind {
                Some(kind) if kind.is_dir() && !kind.is_symlink() => {
                    if visited.insert(key(&path)) {
                        stack.push(path);
                    } else {
                        log::warn!("Horizon: {} is already listed; skipped", path.display());
                    }
                }
                Some(kind) if !kind.is_symlink() => {
                    if path.extension().is_some_and(|e| e == "json") {
                        // Regular files only: a FIFO, socket or device
                        // named `.json` has no bytes to read and opening
                        // one can block the load forever. Warned and
                        // skipped, as a subfolder that can't be listed is.
                        if kind.is_file() {
                            files.push(path);
                        } else {
                            log::warn!(
                                "Horizon: {} is not a regular file; skipped",
                                path.display()
                            );
                        }
                    }
                }
                // A link, or a type the listing could not give: follow
                // it. A link to a folder waits with the other links; a
                // link to a regular `.json` file counts as that file,
                // and a dangling one names nothing. `kind.is_some()`
                // here is a known link, so it needs no second stat to
                // prove it is one.
                _ => {
                    if path.is_dir() {
                        if kind.is_some()
                            || fs::symlink_metadata(&path)
                                .is_ok_and(|m| m.file_type().is_symlink())
                        {
                            linked.push(path);
                        } else if visited.insert(key(&path)) {
                            stack.push(path);
                        } else {
                            log::warn!(
                                "Horizon: {} is already listed; skipped",
                                path.display()
                            );
                        }
                    } else if path.extension().is_some_and(|e| e == "json") {
                        match fs::metadata(&path) {
                            Ok(meta) if meta.is_file() => files.push(path),
                            Ok(_) => log::warn!(
                                "Horizon: {} is not a regular file; skipped",
                                path.display()
                            ),
                            Err(e) => log::warn!(
                                "Horizon: failed to stat {}: {e}; skipped",
                                path.display()
                            ),
                        }
                    }
                }
            }
        }
    }
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .filter_map(|path| {
            let inside = path.strip_prefix(dir).unwrap_or(&path);
            // A name that is not UTF-8 has no id: lossy decoding would
            // mint the replacement character vanilla's id charset
            // rejects, and two distinct files (`a\xff.json`,
            // `a\xfe.json`) would collide on that one minted id and
            // overwrite each other in a caller's map. The prepared
            // data file already skips such a name, so listing it here
            // also made the folder's files depend on whether a data
            // file was present. Warned and skipped, as a FIFO is.
            for component in inside.iter() {
                if component.to_str().is_none() {
                    log::warn!(
                        "Horizon: {} is not a UTF-8 name; skipped",
                        path.display()
                    );
                    return None;
                }
            }
            // One allocation for the id, where `with_extension("")`
            // (a fresh `PathBuf`), a `Vec` of components and `join`
            // were three for every one of a folder's thousands of
            // files. Stripping the suffix also fixes the one name
            // `with_extension("")` got wrong: it turned `..json`
            // into `..`, colliding with `...json`'s id (one of the
            // two files overwrote the other in a caller's map) and
            // disagreeing with the prepared data file, which strips
            // the suffix and lists `..json` as `.` beside `...json`
            // as `..`. Every other dot stays (`a.b.json` is `a.b`).
            let mut name = String::with_capacity(inside.as_os_str().len());
            let mut first = true;
            for component in inside.iter() {
                if !first {
                    name.push('/');
                }
                first = false;
                name.push_str(component.to_str().expect("UTF-8 checked above"));
            }
            if name.ends_with(".json") {
                name.truncate(name.len() - ".json".len());
            }
            Some((name, path))
        })
        .collect();
    // Vanilla lists resources by id, in a map keyed by it
    // (`FallbackResourceManager`): `crushing` before `crushing/iron`, where
    // a path's components put the subfolder's file first. The ids are
    // distinct -- distinct entries under one folder, an aliased folder
    // listed once -- so the unstable sort is exact and allocates no
    // merge buffer.
    named.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(named)
}

/// Decode an enchantment definition at its resource boundary, naming a
/// malformed file. A definition is an object codec, so a syntactically
/// valid non-object (`[]`, `"x"`, `7`, `null`) is malformed too, not a
/// definition with every field defaulted: accepting it would mint a
/// bogus entry in a caller that inserts the value as-is.
pub fn enchantment_definition(bytes: &[u8], path: &Path) -> Option<serde_json::Value> {
    match serde_json::from_slice(bytes) {
        Ok(value @ serde_json::Value::Object(_)) => Some(value),
        Ok(_) => {
            log::warn!(
                "Skipping malformed enchantment {}: not an object",
                path.display()
            );
            None
        }
        Err(error) => {
            log::warn!("Skipping malformed enchantment {}: {error}", path.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("horizon-json-folder-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("brewing")).unwrap();
        fs::write(dir.join("stick.json"), b"{\"a\":1}").unwrap();
        fs::write(dir.join("brewing/awkward.json"), b"{}").unwrap();
        fs::write(dir.join("notes.txt"), b"not json").unwrap();
        dir
    }

    #[test]
    fn readers_share_the_bytes_while_one_holds_them_and_read_again_after() {
        let dir = folder("share");
        let first = read(&dir).unwrap();
        let names: Vec<_> = first.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        assert_eq!(first.files[1].bytes().unwrap(), b"{\"a\":1}");
        // Held: a change on the disk isn't seen, the copy read is shared.
        fs::write(dir.join("stick.json"), b"{\"a\":2}").unwrap();
        let second = read(&dir).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        drop((first, second));
        // Let go: the next reader reads the folder again.
        assert_eq!(read(&dir).unwrap().files[1].bytes().unwrap(), b"{\"a\":2}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Under a prepared root with a `horizon-data.bin`, the folder is read
    /// from it: the same files, names and order as the folder's.
    #[test]
    fn a_prepared_root_reads_the_folder_from_its_data_file() {
        let root =
            std::env::temp_dir().join(format!("horizon-json-folder-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let recipes = root.join("data/minecraft/recipe");
        fs::create_dir_all(recipes.join("crushing")).unwrap();
        fs::write(root.join("horizon-resources.json"), b"{}").unwrap();
        fs::write(recipes.join("crushing.json"), b"{\"c\":0}").unwrap();
        fs::write(recipes.join("crushing/iron.json"), b"{\"c\":1}").unwrap();
        fs::write(recipes.join("stick.json"), b"{\"a\":1}").unwrap();
        fs::write(recipes.join("notes.txt"), b"not json").unwrap();
        let from_folder: Vec<_> = list(&recipes)
            .unwrap()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        horizon_core::prepared_files::write(&root).unwrap();
        // Only the data file still has the stick's first bytes.
        fs::write(recipes.join("stick.json"), b"{\"a\":2}").unwrap();
        let folder = read(&recipes).unwrap();
        let names: Vec<_> = folder.files.iter().map(|f| f.name.clone()).collect();
        assert_eq!(names, from_folder);
        assert_eq!(names, ["crushing", "crushing/iron", "stick"]);
        assert_eq!(folder.files[2].bytes().unwrap(), b"{\"a\":1}");
        assert_eq!(folder.files[2].path, recipes.join("stick.json"));
        drop(folder);
        fs::remove_dir_all(&root).unwrap();
    }

    /// A prepared root's namespaces count when its data file holds them
    /// and the disk doesn't: each once, sorted, beside those on the disk.
    #[test]
    fn namespaces_include_a_prepared_roots_data_file() {
        let root =
            std::env::temp_dir().join(format!("horizon-json-folder-ns-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let data = root.join("data");
        fs::create_dir_all(data.join("minecraft/enchantment")).unwrap();
        fs::create_dir_all(data.join("harvestmod/enchantment")).unwrap();
        fs::write(root.join("horizon-resources.json"), b"{}").unwrap();
        fs::write(data.join("minecraft/enchantment/sharpness.json"), b"{}").unwrap();
        fs::write(data.join("harvestmod/enchantment/scythe.json"), b"{}").unwrap();
        horizon_core::prepared_files::write(&root).unwrap();
        // Only the data file still holds the mod's namespace.
        fs::remove_dir_all(data.join("harvestmod")).unwrap();
        assert_eq!(namespaces(&data), ["harvestmod", "minecraft"]);
        fs::remove_dir_all(&root).unwrap();
    }

    /// The same folder by another spelling shares the held copy instead of
    /// being listed and read again under a second identity.
    #[test]
    fn another_spelling_of_a_held_folder_shares_it() {
        let dir = folder("spelling");
        let first = read(&dir).unwrap();
        for spelling in [dir.join("."), dir.join("brewing/.."), dir.join("./brewing/..")] {
            let again = read(&spelling).unwrap();
            assert!(Arc::ptr_eq(&first, &again), "{}", spelling.display());
            assert!(held(&spelling).is_some());
        }
        drop(first);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A path that cannot be resolved mints no held folder's identity:
    /// `missing/..` under a held folder is an error, not the held copy
    /// (folding `..` away lexically used to hand it over), and the
    /// empty path is not the current directory.
    #[test]
    fn an_unresolvable_path_does_not_share_a_held_folder() {
        let dir = folder("unresolvable");
        let first = read(&dir).unwrap();
        let bogus = dir.join("missing/..");
        assert!(held(&bogus).is_none());
        assert!(read(&bogus).is_err());
        assert!(held(Path::new("")).is_none());
        assert!(read(Path::new("")).is_err());
        // The real spelling still shares while held.
        assert!(Arc::ptr_eq(&first, &read(&dir.join("brewing/..")).unwrap()));
        drop(first);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A subfolder linking back to the folder itself lists each file once
    /// and finishes, instead of descending the cycle forever.
    #[cfg(unix)]
    #[test]
    fn a_symlink_cycle_lists_each_file_once() {
        let dir = folder("cycle");
        std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// An alias sorting before the real folder it links to does not
    /// claim the folder's files under the alias's id: the real name
    /// wins, whichever order the filesystem lists the entries in.
    #[cfg(unix)]
    #[test]
    fn an_alias_does_not_claim_the_real_folders_files() {
        let dir = folder("alias");
        std::os::unix::fs::symlink(dir.join("brewing"), dir.join("aaa")).unwrap();
        // A link to a folder only reached through another link, too.
        std::os::unix::fs::symlink(dir.join("brewing"), dir.join("zzz")).unwrap();
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A link to a regular `.json` file lists under the link's name
    /// (its type alone says nothing about the target, so it is
    /// followed), a link to a non-JSON file is ignored, and a link
    /// to a folder named `.json` is a folder, not a file: the real
    /// folder claims its files, so the link lists nothing twice.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_json_file_lists_under_the_links_name() {
        let dir = folder("link-file");
        std::os::unix::fs::symlink(dir.join("stick.json"), dir.join("linked.json")).unwrap();
        std::os::unix::fs::symlink(dir.join("notes.txt"), dir.join("linked.txt")).unwrap();
        std::os::unix::fs::symlink(dir.join("brewing"), dir.join("brewing.json")).unwrap();
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["brewing/awkward", "linked", "stick"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A failed read is not cached: once the folder exists, the next
    /// reader reads it instead of inheriting the earlier error.
    #[test]
    fn a_failed_read_is_not_cached() {
        let dir =
            std::env::temp_dir().join(format!("horizon-json-folder-retry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(read(&dir).is_err());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("stick.json"), b"{}").unwrap();
        let names: Vec<_> = read(&dir)
            .unwrap()
            .files
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert_eq!(names, ["stick"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A FIFO or a dangling link named `.json` is skipped, not opened:
    /// opening the FIFO would block the load forever.
    #[cfg(unix)]
    #[test]
    fn a_fifo_or_dangling_link_is_skipped_not_opened() {
        let dir = folder("fifo");
        std::os::unix::fs::symlink(dir.join("gone.json"), dir.join("dangling.json")).unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(dir.join("pipe.json"))
            .status()
            .unwrap();
        assert!(status.success());
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        let names: Vec<_> = read(&dir)
            .unwrap()
            .files
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A prepared root holding a file named only `.json` mints no
    /// empty id for it: the same names the disk listing gives.
    #[test]
    fn a_prepared_dot_json_file_mints_no_empty_id() {
        let root = std::env::temp_dir()
            .join(format!("horizon-json-folder-dotjson-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let recipes = root.join("data/minecraft/recipe");
        fs::create_dir_all(recipes.join("sub")).unwrap();
        fs::write(root.join("horizon-resources.json"), b"{}").unwrap();
        fs::write(recipes.join(".json"), b"{}").unwrap();
        fs::write(recipes.join("sub/.json"), b"{}").unwrap();
        fs::write(recipes.join("stick.json"), b"{}").unwrap();
        let from_folder: Vec<_> = list(&recipes)
            .unwrap()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(from_folder, ["stick"]);
        horizon_core::prepared_files::write(&root).unwrap();
        let names: Vec<_> = read(&recipes)
            .unwrap()
            .files
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert_eq!(names, from_folder);
        fs::remove_dir_all(&root).unwrap();
    }

    /// A prepared name's folder components are plain, as the disk
    /// listing's are: no empty, `.` or `..` component a caller could
    /// join back out of the folder, while a file component of `.` or
    /// `..` (`..json`, `...json` on the disk) still lists.
    #[test]
    fn prepared_names_have_plain_folder_components() {
        let goods = [
            "stick",
            "brewing/awkward",
            ".",
            "..",
            "sub/.",
            "sub/..",
            ".../x",
        ];
        for good in goods {
            assert!(plain_name(good), "{good:?}");
        }
        let bads = [
            "",
            "sub/",
            "/stick",
            "a//b",
            "./stick",
            "../stick",
            "a/./b",
            "a/../b",
        ];
        for bad in bads {
            assert!(!plain_name(bad), "{bad:?}");
        }
        assert!(plain_component("minecraft"));
        assert!(plain_component("..."));
        for bad in ["", ".", ".."] {
            assert!(!plain_component(bad), "{bad:?}");
        }
    }

    /// An enchantment definition is an object: a non-object or
    /// unparseable file is skipped, an object loads.
    #[test]
    fn enchantment_definition_requires_an_object() {
        let path = Path::new("data/minecraft/enchantment/sharpness.json");
        assert!(enchantment_definition(b"{\"max_level\":5}", path).is_some());
        let bads: [&[u8]; 5] = [b"[]", b"\"x\"", b"7", b"null", b"{"];
        for bad in bads {
            assert!(enchantment_definition(bad, path).is_none(), "{bad:?}");
        }
    }

    /// A file whose name is not UTF-8 mints no lossy id: two such
    /// files would collide on the replacement character and overwrite
    /// each other in a caller's map, and the prepared data file
    /// already skips them, so the disk listing must too.
    #[cfg(unix)]
    #[test]
    fn a_non_utf8_name_mints_no_lossy_id() {
        use std::os::unix::ffi::OsStrExt;
        let dir = folder("non-utf8");
        for raw in [&b"a\xff.json"[..], &b"a\xfe.json"[..]] {
            fs::write(dir.join(std::ffi::OsStr::from_bytes(raw)), b"{}").unwrap();
        }
        fs::create_dir_all(dir.join(std::ffi::OsStr::from_bytes(b"sub\xff"))).unwrap();
        fs::write(
            dir.join(std::ffi::OsStr::from_bytes(b"sub\xff"))
                .join("inner.json"),
            b"{}",
        )
        .unwrap();
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        let names: Vec<_> = read(&dir)
            .unwrap()
            .files
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert_eq!(names, ["brewing/awkward", "stick"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A dotted file name keeps every dot but the `.json` suffix:
    /// `a.b.json` is `a.b`, `..json` is `.` and `...json` is `..`
    /// (the `with_extension("")` this replaced minted `..` for
    /// both, so one overwrote the other in a caller's map, and the
    /// prepared data file already listed them as `.` and `..`),
    /// in a subfolder as at the top, sorted by that id.
    #[test]
    fn dotted_file_names_keep_every_dot_but_the_suffix() {
        let dir = folder("dotted");
        for name in ["a.b.json", "..json", "...json", ".hidden.json"] {
            fs::write(dir.join(name), b"{}").unwrap();
        }
        fs::write(dir.join("brewing/c.d.json"), b"{}").unwrap();
        fs::write(dir.join("brewing/..json"), b"{}").unwrap();
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            [
                ".",
                "..",
                ".hidden",
                "a.b",
                "brewing/.",
                "brewing/awkward",
                "brewing/c.d",
                "stick"
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_listed_is_an_error() {
        let dir =
            std::env::temp_dir().join(format!("horizon-json-folder-none-{}", std::process::id()));
        assert!(read(&dir).is_err());
    }
}

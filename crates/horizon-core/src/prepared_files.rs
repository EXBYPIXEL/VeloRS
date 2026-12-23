//! `horizon-data.bin`: the prepared folder's small files in one file.
//!
//! A start reads about 22,000 files of the prepared folder (recipes, tags,
//! models, textures...). Each costs a path lookup and an open, a seek on a hard
//! disk and, on Windows, a Defender scan: about 1 ms a file after a signature
//! update, over a minute at the first start (#1961). This file holds the same
//! bytes, written from the folder itself on the owner's machine (never
//! published), and is read through one open handle.
//!
//! A reader asks it first and falls back to the folder for what it doesn't hold
//! (sounds, the top-level tables), and for everything when it is missing,
//! written for another root (a resource pack's or a content mod's mirror of
//! this one), from another preparation (its copy of `horizon-resources.json`
//! differs), or damaged. `HORIZON_NO_DATA_FILE=1` turns it off.
//!
//! Layout, little-endian, every part 8-aligned:
//! - `HZDATA\0\0`, the version (u32), the file count (u32), the lengths (u64)
//!   of the root's path, of `horizon-resources.json` and of the name pool;
//! - the root's canonical path and the bytes of `horizon-resources.json`;
//! - the entries, in name order: name offset (u32) and length (u32) in the
//!   pool, data offset (u64, from the start of the file) and length (u64);
//! - the name pool: `/`-separated paths from the root;
//! - the files' bytes.
//!
//! Bedrock status: live through the production caller chain.
//! `src/server.rs` attaches the Horizon bridge when
//! `BH_HORIZON_RESOURCES` names a prepared root; that load reaches the
//! fluid tags (`level/data.rs` `load_fluid_tags` -> `tag_layers::load`
//! -> `json_folder`), which reads through here, as do the vendored
//! structure-template, enchant-lang and resource-source readers. There
//! is no separate prepare step in the Bedrock build, so the first read
//! of a prepared root (one holding `horizon-resources.json` and a held
//! folder) whose file is missing, stale or damaged writes it from the
//! folder itself ([`open`]) and serves that read from it; a root that
//! cannot be written (read-only bundle) falls back to the folder, and
//! a root without `horizon-resources.json` is never written. A root
//! probed before its marker lands is not cached as missing, so a
//! preparation that appears later in the same long-running process is
//! picked up by the next read. A folder once seen to look like a root
//! is not re-probed on every read (three stats per ancestor between a
//! file and its root is the per-file cost this file exists to
//! remove); only that positive answer is kept, and a folder that
//! loses its marker keeps owning its files, which then read from
//! the disk, never from an outer root's stale preparation. The bytes served are therefore the
//! prepared folder's own, through this file, whenever the bridge
//! load runs. `HORIZON_NO_DATA_FILE` is checked on every open and
//! its `None` is never cached, so toggling it in a long-running
//! process takes effect on the next read either way. Limit: nothing
//! in the Bedrock tree sets `BH_HORIZON_RESOURCES` by default, so
//! without it (and a prepared root on disk) this module is not
//! reached in a stock run; wiring a bundled/default root is the
//! shared-caller integrator's, not this file's. No duplicate local reader of `horizon-data.bin` exists
//! outside this module (checked by grep for the format magic/name).
//! Entries are accepted only in the writer's exact layout (the name
//! pool and the files' bytes partitioned sequentially, no trailing
//! bytes), so a damaged or foreign file cannot alias one name onto
//! another file's bytes; a dangling or looping link, or a name that
//! is not UTF-8, under a held folder is skipped like a FIFO instead
//! of poisoning the whole preparation and demoting every read to
//! the folder (the disk still serves the non-UTF-8 name, which no
//! reader of this file could ask for). A file swapped since it was
//! listed for a FIFO or a device, or resized, is refused before it
//! is read, so the write neither blocks on it nor reads past the
//! batch byte bound only to refuse it by length afterwards. The
//! writer's temporary name is cleared and created exclusively, so a
//! link planted at its predictable pid name is neither followed
//! (writing the preparation over its target) nor renamed into
//! place as a mirror the reader refuses.
//! `write` has no production caller (production preparation is the
//! private `write_with_readers` reached through `open`), so it is
//! compile-enforced demoted: `pub(crate)` in production, `pub` only
//! under `test`/`test-support` for other crates' tests (each caller
//! crate wires `horizon-core/test-support` in dev-dependencies);
//! `FILE_NAME`, `open`, `write_with_readers`,
//! `PreparedFiles::read_head` and `read_to_string` likewise have no
//! external production caller and are private, compiler-enforced.
use std::{
    borrow::Cow,
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// The file, in the prepared folder's root.
const FILE_NAME: &str = "horizon-data.bin";
/// The file it checks its preparation against.
const SOURCE: &str = "horizon-resources.json";
/// The folders it holds, with their subfolders: the resources, and the
/// structure templates world generation loads one by one.
const FOLDERS: [&str; 3] = ["data", "assets", "worldgen/structure"];
const MAGIC: [u8; 8] = *b"HZDATA\0\0";
/// 2: `worldgen/structure` joined the folders (a version 1 file lacks it).
const VERSION: u32 = 2;
const HEADER: usize = 40;
const ENTRY: usize = 24;

/// Whether `name` (from the root) is a file this holds: under its folders,
/// and not a sound (hundreds of MB, read one at a time while playing). A
/// held folder itself (`data`, `worldgen/structure`) is not a file: a held
/// file's name carries something past the folder and its `/` -- merely
/// carrying a `/` is not that test, since `worldgen/structure` carries one
/// in its own spelling, which once let that folder be claimed as a held
/// file (its read answered `NotFound` instead of the folder's own error,
/// and a damaged file could name an entry after the folder itself).
/// Whether `name` ends in the sound suffix, in any case: a `.OGG` sound
/// is still hundreds of MB read one at a time, and holding it would also
/// serve its stale prepared bytes where a `.ogg` reads from the disk.
fn is_sound(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".ogg")
}

fn holds_file(name: &str) -> bool {
    // The prefix test itself, with no second scan for a `/`: the rest
    // past a held folder must be `/` and at least one more byte.
    FOLDERS.iter().any(|folder| {
        name.strip_prefix(folder)
            .is_some_and(|rest| rest.len() > 1 && rest.starts_with('/'))
    }) && !is_sound(name)
}

/// `name` (from the root) with `.` and `..` resolved lexically, as the
/// writer spells the names it holds; `None` when it escapes the root or
/// names the root itself. A caller joining a root with a name that walks
/// through another folder (`data/minecraft/../minecraft/...`, a
/// subdirectory prefix with a `..` in it) asks for the same file the disk would open, so the
/// lookup resolves it instead of missing in the index and answering
/// `NotFound` for a file that is there. Lexical, like the writer's own
/// names: a link inside the root is held under the name it is reached
/// by, so resolving the spelling is resolving the held name.
/// Whether `name` is already spelled as the writer spells it (no
/// empty, `.` or `..` component, no trailing `/`): [`normalize_name`]
/// borrows it unchanged, and `find` can hand the caller's own path
/// slice through without allocating a `String` per read.
fn is_normalized(name: &str) -> bool {
    // One scan of the bytes, where the spelling it replaces scanned
    // three times (`ends_with`, a `contains("//")` search and a
    // `split('/')` walk) on every read, list and `find` ancestor.
    // Exactly its answer, quirks included: a leading `/` alone (an
    // empty first component) and the empty name still count as
    // normalized here -- the callers that care refuse those first.
    let bytes = name.as_bytes();
    let mut part_start = 0;
    for (at, &byte) in bytes.iter().enumerate() {
        if byte != b'/' {
            continue;
        }
        // A trailing `/`, or the first `/` of a `//`.
        if at + 1 == bytes.len() || bytes[at + 1] == b'/' {
            return false;
        }
        let part = &bytes[part_start..at];
        if part == b"." || part == b".." {
            return false;
        }
        part_start = at + 1;
    }
    let part = &bytes[part_start..];
    part != b"." && part != b".."
}

fn normalize_name(name: &str) -> Option<Cow<'_, str>> {
    if name.starts_with('/') || name.is_empty() {
        return None;
    }
    // Already spelled as the writer spells it (no empty, `.` or `..`
    // component): borrowed, no allocation. This is the hot path --
    // every `read`/`list`/`find` of an ordinary prepared name -- so
    // the `Vec` + `join` below is paid only for a name that actually
    // walks through another folder.
    if is_normalized(name) {
        return Some(Cow::Borrowed(name));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| Cow::Owned(parts.join("/")))
}

/// Whether `name` is one the writer could have written as an entry:
/// a held file spelled as the writer spells it. Exactly
/// `holds_file(name) && name.split('/').all(|part| !part.is_empty()
/// && part != "." && part != "..")`, but in [`is_normalized`]'s one
/// byte scan instead of a `split` walk building a slice per
/// component for every entry validated on open (tens of thousands).
/// The two agree because `holds_file` already refuses the spellings
/// where they could differ -- the empty name and a leading `/`,
/// whose empty first component `is_normalized` alone lets through;
/// every other empty component is a `//` or a trailing `/`, which
/// both refuse, as both refuse a `.` or `..` component.
fn entry_name_usable(name: &str) -> bool {
    holds_file(name) && is_normalized(name)
}

/// Whether `dir` (from the root) is one of the folders this holds, or under one.
fn holds_folder(dir: &str) -> bool {
    FOLDERS
        .iter()
        .any(|f| dir == *f || dir.strip_prefix(f).is_some_and(|r| r.starts_with('/')))
}

/// Whether `name` sorts below `dir` followed by `byte` -- the
/// `partition_point` predicates of a folder listing, computed on the
/// bytes instead of allocating the bound. With `byte == b'/'` it is
/// the listing's lower bound: `recipe.json` and `recipe` itself sort
/// below `recipe/`; `recipes/...` sorts above it. With
/// `byte == b'0'` (the byte after `/`) it is the upper bound: a name
/// under `recipe/` sorts below `recipe0`, and nothing else at or
/// above `recipe/` does, since no byte sits between `/` and `0`.
fn name_below_dir_byte(name: &str, dir: &str, byte: u8) -> bool {
    let (name, dir) = (name.as_bytes(), dir.as_bytes());
    let common = name.len().min(dir.len());
    match name[..common].cmp(&dir[..common]) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        // One is a prefix of the other: a name no longer than `dir`
        // sorts below `dir` plus a byte; a longer one is decided by
        // the byte where that bound's byte sits.
        std::cmp::Ordering::Equal => name.len() <= dir.len() || name[dir.len()] < byte,
    }
}

/// `root`, with an empty spelling (a relative path's topmost ancestor)
/// read as the current directory it names: `canonicalize("")` errors,
/// which would log a spurious "not used" and never read a file sitting
/// in the cwd.
fn root_or_cwd(root: &Path) -> &Path {
    if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    }
}

/// Whether `root`'s data file is a mirror's link to another root's file.
fn data_file_is_link(root: &Path) -> bool {
    fs::symlink_metadata(root.join(FILE_NAME))
        .is_ok_and(|meta| meta.file_type().is_symlink())
}

struct Entry {
    name: (u32, u32),
    data: (u64, u64),
}

/// An open `horizon-data.bin`.
pub struct PreparedFiles {
    file: File,
    names: Box<str>,
    entries: Box<[Entry]>,
}

impl PreparedFiles {
    fn name(&self, entry: &Entry) -> &str {
        &self.names[entry.name.0 as usize..][..entry.name.1 as usize]
    }
    /// The bytes of `name` (`/`-separated, from the root); `None` when this
    /// doesn't hold it (read it from the folder).
    pub fn read(&self, name: &str) -> Option<io::Result<Vec<u8>>> {
        self.read_head(name, u64::MAX)
    }
    /// At most the first `max` bytes of `name`, as [`PreparedFiles::read`].
    fn read_head(&self, name: &str, max: u64) -> Option<io::Result<Vec<u8>>> {
        let name = normalize_name(name)?;
        if !holds_file(&name) {
            return None;
        }
        self.read_head_normalized(&name, max)
    }
    /// [`PreparedFiles::read_head`] for a name already normalized and
    /// already known held -- what `find`/`held` hand the top-level
    /// `read`/`read_head`, so those pay the normalize + held check
    /// once per read, not twice.
    fn read_head_normalized(&self, name: &str, max: u64) -> Option<io::Result<Vec<u8>>> {
        let i = self
            .entries
            .binary_search_by(|e| self.name(e).cmp(name))
            .ok()?;
        let (offset, len) = self.entries[i].data;
        // `as usize` would silently truncate a >4 GiB entry on a 32-bit
        // target and hand back a short read as if it were the file.
        let Ok(want) = usize::try_from(len.min(max)) else {
            return Some(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "prepared file entry does not fit in memory",
            )));
        };
        // A damaged entry can claim most of the file: a failed
        // allocation is an error the caller sees, not an abort.
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(want).is_err() {
            return Some(Err(io::Error::other(
                "prepared file entry does not fit in memory",
            )));
        }
        bytes.resize(want, 0);
        Some(read_at(&self.file, &mut bytes, offset).map(|()| bytes))
    }
    /// The files under `dir` (`/`-separated, from the root) and its
    /// subfolders, in name order, by their names from the root; `None` when
    /// this doesn't hold that folder or has no file in it (list the folder).
    pub fn list(&self, dir: &str) -> Option<Vec<&str>> {
        let dir = normalize_name(dir)?;
        if !holds_folder(&dir) {
            return None;
        }
        self.list_normalized(&dir)
    }
    /// [`PreparedFiles::list`] for a folder already normalized and
    /// already known held (what `find` hands `files_under`), and
    /// without building the `"{dir}/"` prefix string just to binary
    /// search and prefix-test against it.
    fn list_normalized(&self, dir: &str) -> Option<Vec<&str>> {
        // Both ends of the folder's run in the sorted entries by
        // binary search: the names under `dir` are exactly those at
        // or above `"{dir}/"` and below `"{dir}0"` (`0` is the byte
        // after `/`). The end was a `starts_with(dir)` memcmp paid
        // for every name listed -- thousands on a recipe/tag listing
        // -- to rediscover where the run the sort already grouped
        // together stops.
        let start = self
            .entries
            .partition_point(|e| name_below_dir_byte(self.name(e), dir, b'/'));
        let end = start
            + self.entries[start..]
                .partition_point(|e| name_below_dir_byte(self.name(e), dir, b'0'));
        let names: Vec<&str> = self.entries[start..end]
            .iter()
            .map(|e| self.name(e))
            .collect();
        (!names.is_empty()).then_some(names)
    }
    fn open(root: &Path) -> io::Result<Option<Self>> {
        let path = root.join(FILE_NAME);
        // A mirror's link to another root's file.
        if fs::symlink_metadata(&path)?.file_type().is_symlink() {
            return Ok(None);
        }
        let mut file = File::open(&path)?;
        let size = file.metadata()?.len();
        let mut header = [0; HEADER];
        file.read_exact(&mut header)?;
        let u32_at = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let u64_at = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());
        if header[..8] != MAGIC || u32_at(8) != VERSION {
            return Ok(None);
        }
        let (count, root_len, source_len, pool_len) =
            (u32_at(12) as u64, u64_at(16), u64_at(24), u64_at(32));
        // A damaged header's lengths are untrusted: checked throughout, so
        // overflow is "not usable, read the folder" (above), never a panic
        // or a wrapped end that slips past the size check.
        let (Ok(root_len), Ok(source_len), Ok(pool_len)) = (
            usize::try_from(root_len),
            usize::try_from(source_len),
            usize::try_from(pool_len),
        ) else {
            return Ok(None);
        };
        let Some(index_len) = count
            .checked_mul(ENTRY as u64)
            .and_then(|len| usize::try_from(len).ok())
        else {
            return Ok(None);
        };
        let Some((root_pad, source_pad, pool_pad)) = (|| {
            Some((
                checked_pad(root_len)?,
                checked_pad(source_len)?,
                checked_pad(pool_len)?,
            ))
        })() else {
            return Ok(None);
        };
        let Some(index_end) = HEADER
            .checked_add(root_pad)
            .and_then(|end| end.checked_add(source_pad))
            .and_then(|end| end.checked_add(index_len))
            .and_then(|end| end.checked_add(pool_pad))
        else {
            return Ok(None);
        };
        if index_end as u64 > size {
            return Ok(None);
        }
        // The lengths are bounded by the file's size, but a sparse
        // damaged file can still claim an index that does not fit in
        // memory: that is "not usable", never an allocation abort.
        let mut index = Vec::new();
        if index.try_reserve_exact(index_end - HEADER).is_err() {
            return Ok(None);
        }
        index.resize(index_end - HEADER, 0);
        file.read_exact(&mut index)?;
        let (written_root, rest) = index.split_at(root_pad);
        let (source, rest) = rest.split_at(source_pad);
        let (raw_entries, pool) = rest.split_at(index_len);
        if written_root[..root_len] != *fs::canonicalize(root)?.as_os_str().as_encoded_bytes()
            || source[..source_len] != *fs::read(root.join(SOURCE))?
        {
            return Ok(None);
        }
        let Ok(names) = std::str::from_utf8(&pool[..pool_len]) else {
            return Ok(None);
        };
        let entries: Box<[Entry]> = raw_entries
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|e| {
                let at = |i: usize, n: usize| {
                    let mut b = [0; 8];
                    b[..n].copy_from_slice(&e[i..i + n]);
                    u64::from_le_bytes(b)
                };
                Entry {
                    name: (at(0, 4) as u32, at(4, 4) as u32),
                    data: (at(8, 8), at(16, 8)),
                }
            })
            .collect();
        let files = Self {
            file,
            names: names.into(),
            entries,
        };
        // Every name in the pool, in strict order; every file's bytes
        // inside the file; and the writer's exact layout throughout:
        // the names partition the pool and the bytes partition the rest
        // of the file, in entry order, with nothing left over. Anything
        // else is damaged or foreign -- in particular an entry aliasing
        // another file's bytes, which the bounds checks alone would
        // serve under this entry's name.
        let mut last: Option<&str> = None;
        let (mut name_at, mut data_at) = (0usize, index_end as u64);
        for e in files.entries.iter() {
            let (at, len) = (e.name.0 as usize, e.name.1 as usize);
            let name = at.checked_add(len).and_then(|end| files.names.get(at..end));
            let in_file = e.data.0 == data_at
                && at == name_at
                && e.data
                    .0
                    .checked_add(e.data.1)
                    .is_some_and(|end| end <= size);
            // A name the writer could never have written (the folder
            // itself, an empty, `.` or `..` component) means the file
            // is damaged or foreign: the folder is read instead.
            if name.is_none_or(|n| !entry_name_usable(n) || last.is_some_and(|l| l >= n))
                || !in_file
            {
                return Ok(None);
            }
            // Bounded by the checks above: the name ends in the pool,
            // the bytes end in the file.
            name_at += len;
            data_at += e.data.1;
            last = name;
        }
        if name_at != pool_len || data_at != size {
            return Ok(None);
        }
        Ok(Some(files))
    }
}

/// Roots already opened this process, by the spelling first asked for.
/// [`write_with_readers`] evicts its root: without that, a prepared
/// root whose write failed (cached `None`), or one rewritten with
/// a new preparation, would keep answering from the stale entry until
/// the process restarted, defeating the checks in
/// [`PreparedFiles::open`]. The generation counts evictions, so an
/// open that was in flight while a write evicted cannot insert the
/// stale entry it read back into the cache afterwards.
struct Opened {
    entries: Vec<(PathBuf, Option<Arc<PreparedFiles>>)>,
    generation: u64,
}
/// Read-locked on the hit path: every prepared read goes through
/// [`open`], and an exclusive lock there serialized all concurrent
/// readers of all roots behind one another for a linear scan and an
/// `Arc` clone. Only an insert/evict takes the write lock.
static OPENED: RwLock<Opened> = RwLock::new(Opened {
    entries: Vec::new(),
    generation: 0,
});

/// [`open`]'s answer once its IO is done, caching it in `opened`
/// under the rules there: a cached entry another thread inserted
/// meanwhile is shared -- except a cached `None`, which a fresh
/// `Some` from the same generation replaces instead of being
/// discarded behind it (the `None` may be one racer's transient
/// failure -- a write another process was mid-rename on -- and
/// keeping it would demote the root to the folder until the process
/// restarted, although this open just proved the file usable).
fn cache_opened(
    opened: &mut Opened,
    root: &Path,
    generation: u64,
    cache_none: bool,
    files: Option<Arc<PreparedFiles>>,
) -> Option<Arc<PreparedFiles>> {
    if let Some((_, cached)) = opened.entries.iter_mut().find(|(r, _)| r == root) {
        if cached.is_none() && files.is_some() && opened.generation == generation {
            *cached = files.clone();
            return files;
        }
        return cached.clone();
    }
    // A write evicted while this open was in flight: what was read may
    // be the preparation that write replaced, so answer with it (the
    // read began before the write finished) but do not cache it; the
    // next reader reopens and revalidates the new file.
    if opened.generation == generation && (files.is_some() || cache_none) {
        opened.entries.push((root.to_owned(), files.clone()));
    }
    files
}

/// `root`'s file, opened once per process; `None` when it has no usable one.
/// A prepared root whose file is missing, stale (another preparation, a
/// moved root) or damaged has it (re)written from its folders first: the
/// Bedrock build has no prepare step of its own, so without this the
/// writer would never run in production and every read would silently
/// take the slow folder path forever.
fn open(root: &Path) -> Option<Arc<PreparedFiles>> {
    // Checked before the cache, and its `None` is not cached: set
    // after a root was opened it must still turn the file off, and
    // unset after a probe under it the root must still prepare.
    if std::env::var_os("HORIZON_NO_DATA_FILE").is_some() {
        return None;
    }
    let root = root_or_cwd(root);
    // The lock is not held across the open itself: that IO is exactly
    // what a virus scanner delays, and every cached reader of every
    // other root would queue behind it.
    let generation = {
        let opened = OPENED.read().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, files)) = opened.entries.iter().find(|(r, _)| r == root) {
            return files.clone();
        }
        opened.generation
    };
    // A `None` for a root that is not prepared yet is not cached: its
    // marker (or a held folder) may land later in this process -- a
    // pack probed before its preparation -- and caching the miss
    // would demote it to the folder until the process restarted. A
    // prepared root's `None` (its write failed, say a read-only
    // bundle) stays cached, so every read does not retry the write;
    // an explicit `write` evicts it. Checked before the open, so a
    // root prepared while this open was in flight is retried by the
    // next reader instead of caching this open's miss.
    let cache_none = is_prepared_root(root);
    let files = open_or_prepare(root);
    let mut opened = OPENED.write().unwrap_or_else(PoisonError::into_inner);
    cache_opened(&mut opened, root, generation, cache_none, files)
}

/// Whether `root` is a prepared root this may write for: it carries its
/// preparation marker and at least one held folder, and its file is not
/// a mirror's link to another root's file (that root is read as a folder,
/// never overwritten through the link).
fn is_prepared_root(root: &Path) -> bool {
    root.join(SOURCE).is_file()
        && FOLDERS.iter().any(|folder| root.join(folder).is_dir())
        && !data_file_is_link(root)
}

/// `root`'s file, writing it from the folders first when `root` is a
/// prepared root and the file it has is missing or unusable. A root
/// that is not prepared, or cannot be written, answers `None` and its
/// readers take the folder, exactly as a missing file always did.
fn open_or_prepare(root: &Path) -> Option<Arc<PreparedFiles>> {
    match PreparedFiles::open(root) {
        Ok(Some(files)) => return Some(Arc::new(files)),
        Ok(None) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            if !is_prepared_root(root) {
                eprintln!("Horizon: {} not used: {e}", root.join(FILE_NAME).display());
                return None;
            }
            // Damaged past its header (truncated, unreadable): rewritten
            // below like a stale file, not served and not fatal.
        }
    }
    if !is_prepared_root(root) {
        return None;
    }
    // One preparation at a time per process: the first readers of a
    // root arrive together (the tag, recipe and structure loads), and
    // each would otherwise rewrite the whole file in turn. Whoever
    // waits reopens what the first wrote instead of writing again.
    static PREPARING: Mutex<()> = Mutex::new(());
    let _preparing = PREPARING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Ok(Some(files)) = PreparedFiles::open(root) {
        return Some(Arc::new(files));
    }
    let readers = std::thread::available_parallelism()
        .map(|threads| threads.get().min(8))
        .unwrap_or(1);
    match write_with_readers(root, readers) {
        Ok(()) => match PreparedFiles::open(root) {
            Ok(Some(files)) => Some(Arc::new(files)),
            Ok(None) => {
                eprintln!(
                    "Horizon: {} not used: written file does not match its root",
                    root.join(FILE_NAME).display()
                );
                None
            }
            Err(e) => {
                eprintln!("Horizon: {} not used: {e}", root.join(FILE_NAME).display());
                None
            }
        },
        Err(e) => match PreparedFiles::open(root) {
            // Another process preparing the same root may have finished
            // (where `remove_abandoned` cannot tell a live writer from
            // a stopped one, it can delete this process's temporary
            // file, failing the write above): serve the file that is
            // there now instead of caching `None` for this root
            // spelling until the process restarts.
            Ok(Some(files)) => Some(Arc::new(files)),
            _ => {
                eprintln!("Horizon: {} not used: {e}", root.join(FILE_NAME).display());
                None
            }
        },
    }
}

/// Whether `root` looks like a root that owns the paths under it: it
/// carries its preparation marker or its data file, or it is a pack
/// (`pack.mcmeta`). The probes run in `scratch`, reused across a
/// `find` walk, instead of allocating a `PathBuf` per probe per
/// ancestor; the stats themselves, their order and short-circuit
/// are unchanged.
fn looks_like_root(root: &Path, scratch: &mut PathBuf) -> bool {
    scratch.clear();
    scratch.push(root);
    scratch.push(SOURCE);
    if scratch.is_file() {
        return true;
    }
    scratch.clear();
    scratch.push(root);
    scratch.push(FILE_NAME);
    if fs::symlink_metadata(&*scratch).is_ok() {
        return true;
    }
    scratch.clear();
    scratch.push(root);
    scratch.push("pack.mcmeta");
    scratch.is_file()
}

/// Folders already seen to look like a root, by the spelling first
/// probed. Only the positive answer is kept across walks: a folder
/// probed before its marker lands must be probed again (its
/// preparation may appear later in this process), but one that
/// carried a marker and loses it can safely keep owning its files
/// -- the disk answers for them, never an outer root's stale
/// preparation. Without this, every read re-stats every ancestor
/// between the file and its root, three probes each, which is the
/// per-file filesystem cost this module exists to remove.
/// Read-locked on the hit path, like [`OPENED`]: every `find` walk
/// probes each ancestor here, and an exclusive lock serialized
/// concurrent readers per ancestor. Only a newly seen root writes.
static ROOT_LIKE: RwLock<BTreeSet<PathBuf>> = RwLock::new(BTreeSet::new());

/// The ancestors one `find` walk has already probed, and their
/// answers. A plain `Vec` here heap-allocated on every read, list
/// and `find` -- the walk it memoizes is the hot path this file
/// exists to make cheap -- although an ordinary walk probes only
/// its candidate root and the handful of ancestors between it and
/// the file. Those first entries sit inline on the stack; a walk
/// deeper than that spills to a `Vec` rather than losing the memo
/// and re-probing ancestors it already answered for.
struct Checked<'a> {
    inline: [Option<(&'a Path, bool)>; 16],
    len: usize,
    overflow: Vec<(&'a Path, bool)>,
}

impl<'a> Checked<'a> {
    fn new() -> Self {
        Self {
            inline: [None; 16],
            len: 0,
            overflow: Vec::new(),
        }
    }
    fn get(&self, root: &Path) -> Option<bool> {
        for entry in self.inline[..self.len].iter().flatten() {
            if entry.0 == root {
                return Some(entry.1);
            }
        }
        self.overflow
            .iter()
            .find(|(checked, _)| *checked == root)
            .map(|(_, yes)| *yes)
    }
    fn push(&mut self, root: &'a Path, yes: bool) {
        if self.len < self.inline.len() {
            self.inline[self.len] = Some((root, yes));
            self.len += 1;
        } else {
            self.overflow.push((root, yes));
        }
    }
}

/// [`looks_like_root`], memoized for one `find` walk (an ancestor
/// probed as a candidate and found not a root is probed again as a
/// "between" ancestor of the next candidate out, and the answer
/// cannot change inside the one walk) and, for a positive answer,
/// for the process ([`ROOT_LIKE`]).
fn looks_like_root_memo<'a>(
    root: &'a Path,
    scratch: &mut PathBuf,
    checked: &mut Checked<'a>,
) -> bool {
    if let Some(yes) = checked.get(root) {
        return yes;
    }
    if ROOT_LIKE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(root)
    {
        checked.push(root, true);
        return true;
    }
    let yes = looks_like_root(root, scratch);
    if yes {
        ROOT_LIKE
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(root.to_owned());
    }
    checked.push(root, yes);
    yes
}

/// The file holding `path` (a file or folder under a prepared root) and
/// `path` from that root; `None` when no root above it has a usable file.
pub fn find(path: &Path) -> Option<(Arc<PreparedFiles>, String)> {
    find_cow(path).map(|(files, rel)| (files, rel.into_owned()))
}

/// [`find`], borrowing `path`'s own spelling of the name from the root
/// when it is already the writer's: the internal readers (`read`,
/// `read_head`, `files_under`) only look the name up, so owning a
/// fresh `String` of it on every read was pure allocation.
fn find_cow(path: &Path) -> Option<(Arc<PreparedFiles>, Cow<'_, str>)> {
    let mut scratch = PathBuf::new();
    let mut checked = Checked::new();
    for (depth, root) in path.ancestors().skip(1).enumerate() {
        // Only a root holding one of the folders: no lookup for other paths.
        let Some(rel) = path.strip_prefix(root).ok() else {
            continue;
        };
        let Some(rel) = rel.to_str() else {
            continue;
        };
        // Where the separator already is `/`, the replace is the
        // identity and only allocated a copy of every candidate
        // spelling on the walk.
        let rel: Cow<'_, str> = if std::path::MAIN_SEPARATOR == '/' {
            Cow::Borrowed(rel)
        } else {
            Cow::Owned(rel.replace(std::path::MAIN_SEPARATOR, "/"))
        };
        // Resolved before the folder check, so a path that walks out of
        // a held folder and back in (`data/minecraft/../minecraft/...`)
        // is claimed under the name the writer held it by, and one that walks out
        // for good (`data/../facts.json`) is left to the disk instead of
        // missing in the index and answering `NotFound`. A spelling
        // already the writer's is borrowed from `path` itself.
        let rel: Cow<'_, str> = match rel {
            Cow::Borrowed(rel) if !rel.is_empty() && !rel.starts_with('/') && is_normalized(rel) => {
                Cow::Borrowed(rel)
            }
            rel => match normalize_name(&rel) {
                Some(rel) => Cow::Owned(rel.into_owned()),
                None => continue,
            },
        };
        if !holds_folder(&rel) {
            continue;
        }
        let root = root_or_cwd(root);
        // Only an ancestor that looks like a root owns `path`: a held
        // folder's name also occurs inside one (`data/minecraft/
        // worldgen/structure/...` is vanilla's datapack layout), and
        // claiming `data/minecraft` as the root would demote those
        // files to the disk forever. A root carries its preparation
        // marker or its data file; a pack nested under a prepared
        // `data/` carries `pack.mcmeta` and still owns its files, so
        // it is never served the outer preparation's bytes.
        if !looks_like_root_memo(root, &mut scratch, &mut checked) {
            continue;
        }
        // The nearest such root owns `path`: if it has no usable file
        // the folder is read, never an outer root. A root or pack
        // nested between `path` and this candidate owns it too, even
        // for a file that nested root does not hold
        // (`data/inner/worldgen/biomes.json`, a pack's `facts.json`):
        // claiming it here under the outer root's held `data/` would
        // serve the outer preparation's stale bytes, or `NotFound`,
        // for a file the nested root has on disk. Such a nested root
        // with a held path was already claimed above (nearest first),
        // so any root in between means the disk answers.
        if path
            .ancestors()
            .skip(1)
            .take(depth)
            .any(|between| looks_like_root_memo(between, &mut scratch, &mut checked))
        {
            return None;
        }
        return open(root).map(|files| (files, rel));
    }
    None
}

/// `path`'s bytes: from its prepared root's data file when that holds it,
/// where a file the data file doesn't have is missing (`NotFound`, without
/// asking the disk: a texture's `.mcmeta` or LabPBR maps, mostly absent);
/// else from the disk.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match held(path) {
        // `held` hands back a normalized, held name: no second
        // normalize + held check inside the lookup.
        Some((files, rel)) => files
            .read_head_normalized(&rel, u64::MAX)
            .unwrap_or_else(|| Err(io::ErrorKind::NotFound.into())),
        None => fs::read(path),
    }
}

/// The data file holding `path` as a held file (not a held folder, a
/// sound or a top-level table: those are the disk's), and `path` from
/// its root.
fn held(path: &Path) -> Option<(Arc<PreparedFiles>, Cow<'_, str>)> {
    find_cow(path).filter(|(_, rel)| holds_file(rel))
}

/// The files under `dir` (a folder of a prepared root) and its subfolders, as
/// `/`-separated paths from `dir` in name order, from the root's data file
/// without listing the disk: empty when it holds none there. `None` when no
/// data file holds `dir` (walk the folder).
pub fn files_under(dir: &Path) -> Option<Vec<String>> {
    let (files, rel) = find_cow(dir)?;
    // `find` hands back a normalized, held folder.
    let names = files.list_normalized(&rel).unwrap_or_default();
    Some(
        names
            .into_iter()
            .map(|name| name[rel.len() + 1..].to_owned())
            .collect(),
    )
}

/// At most the first `max` bytes of `path`, from where [`read`] takes them:
/// a header, without reading the whole file.
pub fn read_head(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    match held(path) {
        Some((files, rel)) => files
            .read_head_normalized(&rel, max)
            .unwrap_or_else(|| Err(io::ErrorKind::NotFound.into())),
        None => {
            let mut bytes = Vec::new();
            io::Read::read_to_end(&mut io::Read::take(File::open(path)?, max), &mut bytes)?;
            Ok(bytes)
        }
    }
}

/// [`read`] as UTF-8 text. No production caller in the Bedrock tree
/// (only this module's tests), so it is private.
#[cfg_attr(not(test), allow(dead_code))]
fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Write `root`'s file from its folders: through a temporary file renamed
/// into place, so a reader sees the old file or the new one. Nothing is
/// written for a root without `horizon-resources.json`. No production
/// caller (production preparation goes through `open`), so this is
/// `pub` only under `test`/`test-support`, `pub(crate)` otherwise.
#[cfg(any(test, feature = "test-support"))]
pub fn write(root: &Path) -> io::Result<()> {
    write_with_readers(root, 1)
}
#[cfg(not(any(test, feature = "test-support")))]
#[allow(dead_code)] // test-support surface; production uses write_with_readers
pub(crate) fn write(root: &Path) -> io::Result<()> {
    write_with_readers(root, 1)
}

/// [`write`], reading the folders' files on `readers` threads: a virus scanner
/// delays each file's first open, and scans several at once when several are
/// asked for. The threads run at normal priority: not for a game being played.
fn write_with_readers(root: &Path, readers: usize) -> io::Result<()> {
    // One writer per process: the temporary name carries only the pid,
    // so two concurrent writes of one root would share it (and each
    // one's `remove_abandoned` would delete the other's file mid-write).
    // Writes are a startup/prepare step; readers are not blocked.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let root = root_or_cwd(root);
    // A mirror's link to another root's file is never replaced or
    // written through, matching `is_prepared_root`/`PreparedFiles::open`:
    // an explicit `write` of a mirror must not destroy the link and
    // claim the mirror as a preparation of its own.
    if data_file_is_link(root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "prepared data file is a link to another root",
        ));
    }
    let source = fs::read(root.join(SOURCE))?;
    let canonical = fs::canonicalize(root)?;
    let root_bytes = canonical.as_os_str().as_encoded_bytes();
    let mut files = Vec::new();
    for folder in FOLDERS {
        // The folders above the held one are its ancestors too, the
        // root included: a link back to one of them would otherwise
        // hold the whole root again under the link's name, including
        // the previous data file, growing every rewrite by the file
        // it replaces. Seeding only the held folder itself left the
        // root as the one ancestor a link could re-enter.
        let mut ancestors = vec![canonical.clone()];
        let mut above = canonical.clone();
        let mut parts = folder.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                break;
            }
            above.push(part);
            // The intermediate folder may itself be a link, so its
            // canonical spelling is what a link back to it resolves
            // to; a missing one is never walked, and its lexical
            // spelling only has to not match anything.
            ancestors.push(fs::canonicalize(&above).unwrap_or_else(|_| above.clone()));
        }
        walk(&root.join(folder), folder, &mut files, &mut ancestors, None)?;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let overflow = || io::Error::other("prepared files exceed the file format");
    // Name offsets are u32: a pool past that cannot be written, and
    // finding out mid-write would leave the entry that crosses it
    // already written (the temporary file is discarded either way,
    // but the error belongs before any writing).
    let pool_len: usize = files
        .iter()
        .try_fold(0usize, |total, (name, _, _)| total.checked_add(name.len()))
        .filter(|total| u32::try_from(*total).is_ok())
        .ok_or_else(overflow)?;
    let index_len = (files.len() as u64)
        .checked_mul(ENTRY as u64)
        .ok_or_else(overflow)?;
    let data_start = (HEADER as u64)
        .checked_add(pad(root_bytes.len() as u64))
        .and_then(|at| at.checked_add(pad(source.len() as u64)))
        .and_then(|at| at.checked_add(index_len))
        .and_then(|at| at.checked_add(pad(pool_len as u64)))
        .ok_or_else(overflow)?;
    let tmp = root.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
    remove_abandoned(root);
    // The temporary name is predictable, and `remove_abandoned`
    // leaves this process's own name alone (its pid is alive): a
    // link planted there -- or a stale file a reused pid inherited
    // -- must not be followed or truncated, which would write the
    // preparation over the link's target and rename the link itself
    // into place as an unusable mirror. Clear the name (the
    // `WRITING` lock makes it this writer's alone in this process,
    // and no other process shares the pid), then create it
    // exclusively, so a name planted in between fails the write
    // instead of being followed.
    let _ = fs::remove_file(&tmp);
    let result = (|| {
        // A prepared file is tens of MB of small pieces (the index
        // alone is 24 bytes a file): a buffer that holds a real
        // slice of it, not the 8 KiB default's syscall per slice.
        let tmp_file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let mut out = BufWriter::with_capacity(256 * 1024, tmp_file);
        let mut header = [0u8; HEADER];
        header[..8].copy_from_slice(&MAGIC);
        header[8..12].copy_from_slice(&VERSION.to_le_bytes());
        header[12..16].copy_from_slice(
            &u32::try_from(files.len())
                .map_err(io::Error::other)?
                .to_le_bytes(),
        );
        for (at, len) in [(16, root_bytes.len()), (24, source.len()), (32, pool_len)] {
            header[at..at + 8].copy_from_slice(&(len as u64).to_le_bytes());
        }
        out.write_all(&header)?;
        write_padded(&mut out, root_bytes)?;
        write_padded(&mut out, &source)?;
        let (mut name_at, mut data_at) = (0u32, data_start);
        for (name, _, len) in &files {
            let name_len = u32::try_from(name.len()).map_err(io::Error::other)?;
            let mut entry = [0u8; ENTRY];
            entry[0..4].copy_from_slice(&name_at.to_le_bytes());
            entry[4..8].copy_from_slice(&name_len.to_le_bytes());
            entry[8..16].copy_from_slice(&data_at.to_le_bytes());
            entry[16..24].copy_from_slice(&len.to_le_bytes());
            out.write_all(&entry)?;
            name_at = name_at.checked_add(name_len).ok_or_else(|| {
                io::Error::other("prepared name pool exceeds the file format")
            })?;
            data_at = data_at
                .checked_add(*len)
                .ok_or_else(|| io::Error::other("prepared files exceed the file format"))?;
        }
        // The name pool straight from the names: collecting it first
        // copied every name a second time just to write it once.
        for (name, _, _) in &files {
            out.write_all(name.as_bytes())?;
        }
        out.write_all(&[0; 8][..pad(pool_len as u64) as usize - pool_len])?;
        let mut at = 0;
        while at < files.len() {
            let end = read_batch_end(&files, at);
            for bytes in read_listed(&files[at..end], readers)? {
                out.write_all(&bytes)?;
            }
            at = end;
        }
        out.into_inner()
            .map_err(io::IntoInnerError::into_error)?
            .sync_all()?;
        fs::rename(&tmp, root.join(FILE_NAME))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    } else {
        // The new file replaces whatever `open` cached for this root
        // (a `None` from before it existed, or the previous
        // preparation's bytes): evict every spelling of the root so
        // the next reader reopens and revalidates it. Holders of the
        // old `Arc` keep reading the old file, as a rename allows.
        let mut opened = OPENED.write().unwrap_or_else(PoisonError::into_inner);
        // Even when nothing was cached: an open in flight across this
        // write must not cache the preparation it replaced.
        opened.generation = opened.generation.wrapping_add(1);
        opened.entries.retain(|(cached, _)| {
            cached != root
                && fs::canonicalize(cached).ok().as_deref() != Some(canonical.as_path())
        });
    }
    result
}

/// How many files [`write_with_readers`] holds in memory at once.
const READ_BATCH: usize = 512;
/// How many bytes of files it holds at once, whichever bound comes
/// first: the count alone let a batch of large held files (textures,
/// structure templates -- everything but the sounds) hold hundreds of
/// MB while it was written out, memory pressure or an outright
/// allocation failure on a small machine during preparation. The many
/// small files of a preparation still batch by count, as before.
const READ_BATCH_BYTES: u64 = 64 * 1024 * 1024;

/// The end of the batch starting at `start`: at most [`READ_BATCH`]
/// files and at most [`READ_BATCH_BYTES`] bytes of them, but always at
/// least one file -- a single file past the byte bound is held alone
/// (reading it holds it anyway) instead of stalling the write.
fn read_batch_end(files: &[(String, PathBuf, u64)], start: usize) -> usize {
    let mut end = start;
    let mut bytes = 0u64;
    while end < files.len() && end - start < READ_BATCH {
        let len = files[end].2;
        if end > start && bytes.saturating_add(len) > READ_BATCH_BYTES {
            break;
        }
        bytes = bytes.saturating_add(len);
        end += 1;
    }
    end
}

/// `files`' bytes in their order, read on `readers` threads.
fn read_listed(files: &[(String, PathBuf, u64)], readers: usize) -> io::Result<Vec<Vec<u8>>> {
    if readers <= 1 {
        return files.iter().map(read_listed_file).collect();
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..readers)
            .map(|_| {
                scope.spawn(|| -> io::Result<Vec<(usize, Vec<u8>)>> {
                    let mut read = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(file) = files.get(at) else {
                            return Ok(read);
                        };
                        read.push((at, read_listed_file(file)?));
                    }
                })
            })
            .collect();
        let mut bytes = vec![Vec::new(); files.len()];
        for worker in workers {
            let read = worker
                .join()
                .map_err(|_| io::Error::other("a reader stopped"))??;
            for (at, file) in read {
                bytes[at] = file;
            }
        }
        Ok(bytes)
    })
}

fn read_listed_file((_, path, len): &(String, PathBuf, u64)) -> io::Result<Vec<u8>> {
    // Checked before the open, and the read bounded to one byte past
    // the listed length: a file swapped since the listing for a FIFO
    // or a device (`/dev/zero`) must fail as changed, not block the
    // write or be read without bound before the length check below
    // can refuse it -- the batch byte bound is only a bound if a
    // grown file cannot blow past it while it is being read.
    let changed = || io::Error::other(format!("{} changed", path.display()));
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() != *len {
        return Err(changed());
    }
    let mut bytes = Vec::new();
    // One byte past the file, so the end-of-file probe of the read
    // below does not reallocate and copy the whole file.
    bytes
        .try_reserve_exact(
            usize::try_from(len.saturating_add(1))
                .map_err(|_| io::Error::other("prepared file does not fit in memory"))?,
        )
        .map_err(|_| io::Error::other("prepared file does not fit in memory"))?;
    io::Read::read_to_end(
        &mut io::Read::take(File::open(path)?, len.saturating_add(1)),
        &mut bytes,
    )?;
    // Changed since it was listed: the offsets would be wrong.
    if bytes.len() as u64 != *len {
        return Err(changed());
    }
    Ok(bytes)
}

/// Whether `pid` names a process still running, as far as this
/// platform lets a writer tell: `/proc` on Linux. Elsewhere this
/// answers `false` (on Windows a file still being written can't be
/// removed anyway), so the cleanup below keeps its old reach there.
fn writer_is_alive(pid: u32) -> bool {
    cfg!(target_os = "linux") && Path::new(&format!("/proc/{pid}")).exists()
}

/// Removes the temporary files of writers that stopped midway (the game or the
/// launcher closed). A temporary file whose writer is still running
/// is another process preparing the same root: removing it would
/// fail that writer's rename (and leave its root answering `None`
/// from the cache), so on Linux it is left for its writer to rename
/// or for a later write to remove once the pid is gone -- a pid
/// since reused by an unrelated process likewise only delays the
/// removal. A name that is not a writer's own spelling
/// (`{FILE_NAME}.{pid}.tmp`) is not a writer's file and is left.
fn remove_abandoned(root: &Path) {
    let prefix = format!("{FILE_NAME}.");
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|name| {
            let pid = name.strip_prefix(&prefix)?.strip_suffix(".tmp")?;
            pid.parse::<u32>().ok().filter(|parsed| parsed.to_string() == pid)
        }) else {
            continue;
        };
        if !writer_is_alive(pid) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The files under `dir` (named `name` from the root) this holds, with their
/// paths and sizes. `ancestors` holds the canonical folders above `dir`:
/// a link back to one of them (a symlinked folder pointing at its own
/// parent) would otherwise recurse until the stack ran out. A link to a
/// folder elsewhere is followed under each name it is reached by.
/// `canonical` is `dir`'s canonical path when the caller already knows
/// it -- a plain subfolder's is its parent's canonical path plus its
/// name -- so in the ordinary walk only a held folder itself and a
/// linked folder pay a `canonicalize` (a realpath over every
/// component) per folder.
fn walk(
    dir: &Path,
    name: &str,
    out: &mut Vec<(String, PathBuf, u64)>,
    ancestors: &mut Vec<PathBuf>,
    canonical: Option<PathBuf>,
) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let canonical = match canonical {
        Some(canonical) => canonical,
        None => fs::canonicalize(dir)?,
    };
    if ancestors.contains(&canonical) {
        return Ok(());
    }
    ancestors.push(canonical);
    let result = walk_entries(entries, name, out, ancestors);
    ancestors.pop();
    result
}

fn walk_entries(
    entries: fs::ReadDir,
    name: &str,
    out: &mut Vec<(String, PathBuf, u64)>,
    ancestors: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in entries {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            // A name the pool cannot hold and no reader of the file
            // could ask for (`find` hands such a path to the disk):
            // skipping it, like the FIFO and the bad link below,
            // keeps the rest of the preparation instead of failing
            // the whole write and demoting every read to the folder.
            continue;
        };
        // The listing's own type, not a `metadata` per entry: a plain
        // folder, a sound and a FIFO are decided here without a stat,
        // and only a held file (for its length) and a link (for its
        // target) still pay one.
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if kind.is_dir() {
            // A plain folder, even one named like a sound: its
            // canonical path is this folder's (the last ancestor)
            // plus its name, so neither the `metadata` nor the
            // `canonicalize` the old walk paid per folder is needed.
            let canonical = ancestors.last().map(|parent| parent.join(file_name));
            let child = format!("{name}/{file_name}");
            walk(&entry.path(), &child, out, ancestors, canonical)?;
        } else if kind.is_file() {
            // Under a held folder by construction, so `holds_file`
            // of the child name is exactly "not a sound" here.
            if is_sound(file_name) {
                continue;
            }
            let path = entry.path();
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                // Removed since the listing (or replaced by a link):
                // no bytes to prepare, like the bad link below.
                Err(e)
                    if e.kind() == io::ErrorKind::NotFound
                        || fs::symlink_metadata(&path)
                            .is_ok_and(|meta| meta.file_type().is_symlink()) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            };
            // Replaced since the listing, the metadata decides, as
            // it did when it was the only check: a folder is walked,
            // a FIFO is never read.
            let child = format!("{name}/{file_name}");
            if meta.is_dir() {
                walk(&path, &child, out, ancestors, None)?;
            } else if meta.is_file() {
                out.push((child, path, meta.len()));
            }
        } else if kind.is_symlink() {
            let path = entry.path();
            let child = format!("{name}/{file_name}");
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                // A dangling or looping link (or a file removed since
                // the listing) has no bytes to prepare, like the FIFO
                // below: skipping it keeps one bad link from failing
                // the whole write and demoting every read of the
                // root to the folder.
                Err(e)
                    if e.kind() == io::ErrorKind::NotFound
                        || fs::symlink_metadata(&path)
                            .is_ok_and(|meta| meta.file_type().is_symlink()) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            };
            if meta.is_dir() {
                walk(&path, &child, out, ancestors, None)?;
            } else if meta.is_file() && holds_file(&child) {
                out.push((child, path, meta.len()));
            }
        }
        // Anything else -- a FIFO, socket or device under a held
        // folder -- has no bytes to prepare, and reading one to find
        // out blocks the write (and every reader waiting on the
        // preparation) until a writer appears: skipped, unstat'ed.
    }
    Ok(())
}

fn pad(len: u64) -> u64 {
    len.next_multiple_of(8)
}

/// [`pad`] for a length read from a file: `None` when it would overflow.
fn checked_pad(len: usize) -> Option<usize> {
    len.checked_add(7).map(|len| len & !7)
}

fn write_padded(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    out.write_all(bytes)?;
    out.write_all(&[0; 8][..(pad(bytes.len() as u64) as usize - bytes.len())])
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
}
#[cfg(windows)]
fn read_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match std::os::windows::fs::FileExt::seek_read(file, buf, offset) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                buf = &mut buf[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
#[cfg(not(any(unix, windows)))]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::io::Seek;
    static LOCK: Mutex<()> = Mutex::new(());
    let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut file = file;
    file.seek(io::SeekFrom::Start(offset))?;
    file.read_exact(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A prepared root with a few files, as `horizon-prepare` leaves it.
    fn root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("hz-prepared-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (name, bytes) in [
            (SOURCE, &b"{\"client_sha256\":\"a\"}"[..]),
            ("data/minecraft/recipe/stick.json", b"{\"stick\":1}"),
            ("data/minecraft/recipe/brewing/awkward.json", b"{}"),
            ("data/minecraft/tags/item/logs.json", b"[1,2,3]"),
            ("assets/minecraft/textures/block/stone.png", b"\x89PNG..."),
            ("assets/minecraft/sounds/ambient/cave1.ogg", b"OggS"),
            (
                "worldgen/structure/minecraft/fossil/spine_1.nbt",
                b"\x1f\x8b",
            ),
            ("worldgen/biomes.json", b"{}"),
            ("facts.json", b"{}"),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        root
    }

    /// A writer that stopped midway leaves its temporary file: the next write
    /// removes it, and nothing else -- not another `.tmp`, and not a
    /// file that merely starts like a writer's without a pid in it.
    #[test]
    fn a_write_removes_what_a_stopped_writer_left() {
        let root = root("abandoned");
        // No running writer has this pid (pid 1, say, may be alive).
        let left = root.join(format!("{FILE_NAME}.{}.tmp", u32::MAX));
        let other = root.join("other.tmp");
        let notes = root.join(format!("{FILE_NAME}.notes.tmp"));
        fs::write(&left, b"cut short").unwrap();
        fs::write(&other, b"not ours").unwrap();
        fs::write(&notes, b"not a writer's either").unwrap();
        write(&root).unwrap();
        assert!(!left.exists());
        assert!(other.exists());
        assert!(notes.exists());
        assert!(PreparedFiles::open(&root).unwrap().is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    /// Another process preparing the same root is still writing its
    /// temporary file: a write here must not remove it from under
    /// that writer (its rename would fail and its root would answer
    /// `None` from the cache), while its own file is still written.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_write_leaves_a_live_writers_temporary_file() {
        let root = root("live-writer");
        let mut writer = std::process::Command::new("sleep")
            .arg("10")
            .spawn()
            .unwrap();
        let theirs = root.join(format!("{FILE_NAME}.{}.tmp", writer.id()));
        fs::write(&theirs, b"still being written").unwrap();
        write(&root).unwrap();
        let kept = fs::read(&theirs).ok();
        let usable = PreparedFiles::open(&root).unwrap().is_some();
        writer.kill().unwrap();
        writer.wait().unwrap();
        assert_eq!(kept.as_deref(), Some(&b"still being written"[..]));
        assert!(usable, "this write's own file is usable");
        fs::remove_dir_all(&root).unwrap();
    }

    /// A link planted at this process's own temporary name is not
    /// followed: `remove_abandoned` leaves a live pid's file alone,
    /// so following it would write the preparation over the link's
    /// target and rename the link into place as a mirror the reader
    /// refuses. The target is untouched and the file written is a
    /// regular, usable one.
    #[cfg(unix)]
    #[test]
    fn a_write_does_not_follow_a_link_at_its_temporary_name() {
        let root = root("tmp-link");
        let victim = root.join("victim.txt");
        fs::write(&victim, b"sentinel").unwrap();
        let tmp = root.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
        std::os::unix::fs::symlink(&victim, &tmp).unwrap();
        write(&root).unwrap();
        assert_eq!(fs::read(&victim).unwrap(), b"sentinel");
        assert!(
            !fs::symlink_metadata(root.join(FILE_NAME))
                .unwrap()
                .file_type()
                .is_symlink(),
            "the written file is not the planted link"
        );
        assert!(PreparedFiles::open(&root).unwrap().is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A root read before its file existed, then written in the same
    /// process, is read from the file afterwards; a rewrite likewise
    /// replaces the cached preparation instead of serving it forever.
    #[test]
    fn a_write_replaces_what_open_cached_for_the_root() {
        let root = root("invalidate");
        let stick = root.join("data/minecraft/recipe/stick.json");
        // No file yet: the first read writes it and `open` caches it.
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        write(&root).unwrap();
        fs::write(&stick, b"changed on disk").unwrap();
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        // Rewrite with new bytes: the cached file must not win.
        fs::write(&stick, b"{\"stick\":2}").unwrap();
        write(&root).unwrap();
        fs::write(&stick, b"changed again").unwrap();
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":2}");
        fs::remove_dir_all(&root).unwrap();
    }

    /// A folder linking back to its own parent is not walked forever;
    /// the real files are still written and read back.
    #[cfg(unix)]
    #[test]
    fn a_folder_linking_back_to_its_parent_is_not_walked_forever() {
        let root = root("link-cycle");
        std::os::unix::fs::symlink(root.join("data"), root.join("data/minecraft/loop")).unwrap();
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files.read("data/minecraft/recipe/stick.json").unwrap().unwrap(),
            b"{\"stick\":1}"
        );
        assert!(
            files
                .list("data/minecraft")
                .unwrap()
                .iter()
                .all(|name| !name.contains("loop")),
            "the cycle contributes no names"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// A link back to the root itself, or to the folder above a held
    /// folder, is a link back to an ancestor too: walking it would
    /// hold the whole root again under the link's name, including
    /// the previous `horizon-data.bin`, so every rewrite would grow
    /// by the file it replaces. The real files are still written.
    #[cfg(unix)]
    #[test]
    fn a_link_back_to_the_root_is_not_walked() {
        let root = root("root-link");
        std::os::unix::fs::symlink(&root, root.join("data/minecraft/root-link")).unwrap();
        std::os::unix::fs::symlink(
            root.join("worldgen"),
            root.join("worldgen/structure/worldgen-link"),
        )
        .unwrap();
        write(&root).unwrap();
        let first = fs::metadata(root.join(FILE_NAME)).unwrap().len();
        write(&root).unwrap();
        assert_eq!(
            fs::metadata(root.join(FILE_NAME)).unwrap().len(),
            first,
            "a rewrite does not hold the file it replaces"
        );
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files.read("data/minecraft/recipe/stick.json").unwrap().unwrap(),
            b"{\"stick\":1}"
        );
        assert!(
            files
                .list("data")
                .unwrap()
                .iter()
                .all(|name| !name.contains("root-link")),
            "the root link contributes no names"
        );
        assert!(
            files
                .list("worldgen/structure")
                .unwrap()
                .iter()
                .all(|name| !name.contains("worldgen-link")),
            "the worldgen link contributes no names"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// Readers racing a rewrite see the old preparation or the new
    /// one, never the changed-on-disk bytes, and once the write has
    /// finished every later read is the new preparation (an open in
    /// flight across the write must not cache the old one back).
    #[test]
    fn reads_racing_a_rewrite_never_cache_the_old_preparation() {
        let root = root("racing-rewrite");
        let stick = root.join("data/minecraft/recipe/stick.json");
        write(&root).unwrap();
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        fs::write(&stick, b"{\"stick\":2}").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        let bytes = read(&stick).unwrap();
                        assert!(bytes == b"{\"stick\":1}" || bytes == b"{\"stick\":2}");
                    }
                });
            }
            write(&root).unwrap();
        });
        fs::write(&stick, b"changed on disk").unwrap();
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":2}");
        fs::remove_dir_all(&root).unwrap();
    }

    /// Concurrent writes of one root in one process both succeed and
    /// leave a usable file (they share a pid-named temporary file).
    #[test]
    fn concurrent_writes_of_one_root_leave_a_usable_file() {
        let root = root("concurrent-write");
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| write(&root).unwrap());
            }
        });
        assert!(PreparedFiles::open(&root).unwrap().is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    /// The production path with no prepare step: the first read of a
    /// prepared root writes its file and is served from it, so a later
    /// change on disk is not what readers see. A root without the
    /// preparation marker is read from the folder and never written.
    #[test]
    fn a_first_read_prepares_a_prepared_root_and_only_that() {
        let root = root("first-read");
        let stick = root.join("data/minecraft/recipe/stick.json");
        assert!(!root.join(FILE_NAME).exists());
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        assert!(root.join(FILE_NAME).is_file(), "the read wrote the file");
        fs::write(&stick, b"changed on disk").unwrap();
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        assert_eq!(
            files_under(&root.join("data/minecraft/recipe")).unwrap(),
            ["brewing/awkward.json", "stick.json"]
        );
        fs::remove_dir_all(&root).unwrap();

        let plain =
            std::env::temp_dir().join(format!("hz-prepared-plain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&plain);
        fs::create_dir_all(plain.join("data")).unwrap();
        fs::write(plain.join("data/x.json"), b"{}").unwrap();
        assert_eq!(read(&plain.join("data/x.json")).unwrap(), b"{}");
        assert!(!plain.join(FILE_NAME).exists(), "no marker, no file");
        fs::remove_dir_all(&plain).unwrap();
    }

    /// A stale file (the root was reprepared or moved) and a damaged
    /// one (cut short past its header) are rewritten by the next read
    /// instead of silently demoting every reader to the folder.
    #[test]
    fn a_stale_or_damaged_file_is_rewritten_on_read() {
        // Not `root` for the first folder: that would shadow the
        // helper of the same name the second folder is built with.
        let stale = root("stale-rewrite");
        write(&stale).unwrap();
        fs::write(stale.join(SOURCE), b"{\"client_sha256\":\"b\"}").unwrap();
        assert!(PreparedFiles::open(&stale).unwrap().is_none());
        let stick = stale.join("data/minecraft/recipe/stick.json");
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        assert!(PreparedFiles::open(&stale).unwrap().is_some());
        fs::remove_dir_all(&stale).unwrap();

        let root = root("damaged-rewrite");
        write(&root).unwrap();
        let bin = root.join(FILE_NAME);
        let bytes = fs::read(&bin).unwrap();
        fs::write(&bin, &bytes[..10]).unwrap();
        let stick = root.join("data/minecraft/recipe/stick.json");
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        assert!(PreparedFiles::open(&root).unwrap().is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A prepared root nested under another root's held folder owns its
    /// files: the nearest root answers, never the outer preparation.
    #[test]
    fn the_nearest_root_owns_a_nested_prepared_root() {
        let root = root("nested");
        let inner = root.join("data/inner");
        fs::create_dir_all(inner.join("data")).unwrap();
        fs::write(inner.join(SOURCE), b"{\"client_sha256\":\"inner\"}").unwrap();
        // One path, two roots: the outer file holds it as
        // `data/inner/data/file.json`, the inner as `data/file.json`.
        fs::write(inner.join("data/file.json"), b"outer").unwrap();
        write(&root).unwrap();
        fs::write(inner.join("data/file.json"), b"inner").unwrap();
        assert_eq!(read(&inner.join("data/file.json")).unwrap(), b"inner");
        assert!(inner.join(FILE_NAME).is_file(), "the inner root prepared");
        fs::remove_dir_all(&root).unwrap();
    }

    /// A held folder's name inside a root (`data/minecraft/worldgen/
    /// structure/...`, vanilla's datapack layout) is not a root: the
    /// prepared root above it serves those files. A pack nested under
    /// the root (its `pack.mcmeta` marks it) still owns its files and
    /// reads them from the disk, never the outer preparation.
    #[test]
    fn a_held_folder_name_inside_a_root_is_not_a_root() {
        let root = root("held-name");
        let village = root.join("data/minecraft/worldgen/structure/village.json");
        fs::create_dir_all(village.parent().unwrap()).unwrap();
        fs::write(&village, b"{\"village\":1}").unwrap();
        let pack = root.join("data/pack");
        fs::create_dir_all(pack.join("assets/minecraft")).unwrap();
        fs::write(pack.join("pack.mcmeta"), b"{}").unwrap();
        fs::write(pack.join("assets/minecraft/pack.json"), b"pack").unwrap();
        write(&root).unwrap();
        fs::write(&village, b"changed on disk").unwrap();
        assert_eq!(read(&village).unwrap(), b"{\"village\":1}");
        assert_eq!(
            files_under(&root.join("data/minecraft/worldgen/structure")).unwrap(),
            ["village.json"]
        );
        fs::write(pack.join("assets/minecraft/pack.json"), b"pack changed").unwrap();
        assert_eq!(
            read(&pack.join("assets/minecraft/pack.json")).unwrap(),
            b"pack changed"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// Several readers write the same file as one, past a batch's worth of files.
    #[test]
    fn readers_write_the_file_one_reader_writes() {
        let root = root("readers");
        for at in 0..READ_BATCH + 3 {
            let name = root.join(format!("data/minecraft/recipe/r{at}.json"));
            fs::write(name, format!("{{\"at\":{at}}}")).unwrap();
        }
        write(&root).unwrap();
        let one = fs::read(root.join(FILE_NAME)).unwrap();
        write_with_readers(&root, 4).unwrap();
        assert!(one == fs::read(root.join(FILE_NAME)).unwrap());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A file that can't be read is an error however many readers there are.
    #[test]
    fn a_reader_error_stops_the_write() {
        let root = root("reader-error");
        let gone = root.join("gone");
        let listed = [("gone".to_owned(), gone, 1)];
        assert!(read_listed(&listed, 1).is_err());
        assert!(read_listed(&listed, 4).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A file swapped since it was listed for a FIFO or a device, or
    /// grown or shrunk, fails as changed without being read: reading
    /// it first and checking the length afterwards would block on
    /// the FIFO, read a device without bound, and blow past the
    /// batch byte bound on a grown file before the check could
    /// refuse it. A file exactly as listed still reads.
    #[test]
    fn a_listed_file_swapped_or_resized_is_refused_without_reading_it() {
        let root = root("listed-swap");
        let listed = |path: PathBuf, len: u64| [("listed".to_owned(), path, len)];
        let grown = root.join("grown");
        fs::write(&grown, b"12345").unwrap();
        assert!(read_listed(&listed(grown, 2), 1).is_err(), "grown");
        let shrunk = root.join("shrunk");
        fs::write(&shrunk, b"12").unwrap();
        assert!(read_listed(&listed(shrunk, 5), 1).is_err(), "shrunk");
        let exact = root.join("exact");
        fs::write(&exact, b"123").unwrap();
        assert_eq!(read_listed(&listed(exact, 3), 1).unwrap(), [b"123".to_vec()]);
        #[cfg(unix)]
        {
            let fifo = root.join("pipe");
            let made = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap();
            assert!(made.success(), "mkfifo {fifo:?}");
            assert!(read_listed(&listed(fifo, 1), 1).is_err(), "a FIFO is not read");
            assert!(
                read_listed(&listed(PathBuf::from("/dev/zero"), 1), 1).is_err(),
                "a device is not read"
            );
        }
        fs::remove_dir_all(&root).unwrap();
    }

    /// A read batch is bounded by bytes as well as by count, so a run
    /// of large held files is not all held in memory while it is
    /// written; a file past the byte bound on its own still forms a
    /// batch, so the write always makes progress.
    #[test]
    fn a_read_batch_is_bounded_by_bytes_not_only_by_count() {
        let listed = |lens: &[u64]| {
            lens.iter()
                .map(|len| (String::new(), PathBuf::new(), *len))
                .collect::<Vec<_>>()
        };
        // Exactly the byte bound is one batch; one byte more is not.
        let files = listed(&[READ_BATCH_BYTES / 2, READ_BATCH_BYTES / 2, 1]);
        assert_eq!(read_batch_end(&files, 0), 2);
        assert_eq!(read_batch_end(&files, 2), 3);
        // An oversized file is held alone, and the next batch follows it.
        let files = listed(&[READ_BATCH_BYTES + 1, 1]);
        assert_eq!(read_batch_end(&files, 0), 1);
        assert_eq!(read_batch_end(&files, 1), 2);
        // Small files still batch by count.
        let files = listed(&vec![0; READ_BATCH + 3]);
        assert_eq!(read_batch_end(&files, 0), READ_BATCH);
        assert_eq!(read_batch_end(&files, READ_BATCH), READ_BATCH + 3);
        // Nothing to read is an empty batch at the end.
        assert_eq!(read_batch_end(&[], 0), 0);
    }

    /// Every file of its folders reads back as the folder has it; the sounds
    /// and the top-level tables are left to the folder.
    #[test]
    fn the_file_reads_and_lists_what_the_folders_hold() {
        let root = root("reads");
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        for name in [
            "data/minecraft/recipe/stick.json",
            "data/minecraft/recipe/brewing/awkward.json",
            "data/minecraft/tags/item/logs.json",
            "assets/minecraft/textures/block/stone.png",
        ] {
            assert_eq!(
                files.read(name).unwrap().unwrap(),
                fs::read(root.join(name)).unwrap()
            );
        }
        assert!(
            files
                .read("assets/minecraft/sounds/ambient/cave1.ogg")
                .is_none()
        );
        assert!(files.read("facts.json").is_none());
        assert!(files.read("worldgen/biomes.json").is_none());
        assert_eq!(
            files
                .read("worldgen/structure/minecraft/fossil/spine_1.nbt")
                .unwrap()
                .unwrap(),
            b"\x1f\x8b"
        );
        assert!(files.read("data/minecraft/recipe/missing.json").is_none());
        assert_eq!(
            files.list("data/minecraft/recipe").unwrap(),
            [
                "data/minecraft/recipe/brewing/awkward.json",
                "data/minecraft/recipe/stick.json"
            ]
        );
        // `recipe` is not a prefix of `recipes`.
        assert!(files.list("data/minecraft/recipes").is_none());
        assert!(files.list("worldgen").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    /// A file from another preparation, damaged, or a link from another
    /// root's mirror is not used: the folder is read instead.
    #[test]
    fn a_file_that_does_not_match_its_root_is_not_used() {
        let root = root("stale");
        write(&root).unwrap();
        fs::write(root.join(SOURCE), b"{\"client_sha256\":\"b\"}").unwrap();
        assert!(
            PreparedFiles::open(&root).unwrap().is_none(),
            "another preparation"
        );

        write(&root).unwrap();
        let bin = root.join(FILE_NAME);
        let bytes = fs::read(&bin).unwrap();
        fs::write(&bin, &bytes[..bytes.len() - 3]).unwrap();
        assert!(PreparedFiles::open(&root).unwrap().is_none(), "cut short");

        write(&root).unwrap();
        // A mirror of the root (a resource pack's, a content mod's) holding a
        // copy of its file and its horizon-resources.json.
        let mirror =
            std::env::temp_dir().join(format!("hz-prepared-mirror-{}", std::process::id()));
        let _ = fs::remove_dir_all(&mirror);
        fs::create_dir_all(&mirror).unwrap();
        fs::copy(&bin, mirror.join(FILE_NAME)).unwrap();
        fs::copy(root.join(SOURCE), mirror.join(SOURCE)).unwrap();
        assert!(
            PreparedFiles::open(&mirror).unwrap().is_none(),
            "another root's copy"
        );
        #[cfg(unix)]
        {
            fs::remove_file(mirror.join(FILE_NAME)).unwrap();
            std::os::unix::fs::symlink(&bin, mirror.join(FILE_NAME)).unwrap();
            assert!(
                PreparedFiles::open(&mirror).unwrap().is_none(),
                "another root's link"
            );
        }
        let _ = fs::remove_dir_all(&mirror);
        let _ = fs::remove_dir_all(&root);
    }

    /// A damaged header claiming lengths near `u64::MAX` is not used (the
    /// folder is read instead), not a panic or a wrapped size check.
    #[test]
    fn a_header_with_overflowing_lengths_is_not_used() {
        let root = root("overflow");
        for (count, root_len, source_len, pool_len) in [
            (0, u64::MAX, 0, 0),
            (0, 0, u64::MAX - 3, 0),
            (u32::MAX, 0, 0, u64::MAX),
        ] {
            let mut header = Vec::new();
            header.extend_from_slice(&MAGIC);
            header.extend_from_slice(&VERSION.to_le_bytes());
            header.extend_from_slice(&count.to_le_bytes());
            for len in [root_len, source_len, pool_len] {
                header.extend_from_slice(&len.to_le_bytes());
            }
            assert_eq!(header.len(), HEADER);
            fs::write(root.join(FILE_NAME), &header).unwrap();
            assert!(PreparedFiles::open(&root).unwrap().is_none());
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// A folder's files come from the file, without the disk: one added since
    /// isn't listed (as `read` doesn't find it), and a folder it holds nothing
    /// in is empty. Outside its folders, the disk is walked.
    #[test]
    fn files_under_lists_a_folder_from_the_file() {
        let root = root("under");
        write(&root).unwrap();
        fs::write(root.join("assets/minecraft/textures/block/added.png"), b"x").unwrap();
        assert_eq!(
            files_under(&root.join("assets/minecraft/textures")).unwrap(),
            ["block/stone.png"]
        );
        assert_eq!(
            files_under(&root.join("worldgen/structure")).unwrap(),
            ["minecraft/fossil/spine_1.nbt"]
        );
        assert!(
            files_under(&root.join("assets/minecraft/textures/entity"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(files_under(&root.join("worldgen")), None);
        let _ = fs::remove_dir_all(&root);
    }

    /// `find` gives the file and the path from its root for a folder under a
    /// root that has one, and nothing elsewhere.
    #[test]
    fn find_walks_up_to_the_root_with_a_file() {
        let root = root("find");
        write(&root).unwrap();
        let (_, rel) = find(&root.join("data/minecraft/recipe")).unwrap();
        assert_eq!(rel, "data/minecraft/recipe");
        let (_, rel) = find(&root.join("worldgen/structure/minecraft")).unwrap();
        assert_eq!(rel, "worldgen/structure/minecraft");
        // The top-level tables beside the structures stay on the disk.
        assert!(find(&root.join("worldgen")).is_none());
        assert!(find(&root.join("worldgen/biomes.json")).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    /// Under a root with a file, a file it holds reads from it and a file it
    /// doesn't is missing even when the disk has one now; a file outside its
    /// folders, or a sound, reads from the disk.
    #[test]
    fn read_takes_the_file_for_what_it_holds() {
        let root = root("read");
        write(&root).unwrap();
        let stick = root.join("data/minecraft/recipe/stick.json");
        fs::write(&stick, b"changed on disk").unwrap();
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        let added = root.join("assets/minecraft/textures/block/stone_n.png");
        fs::write(&added, b"added after").unwrap();
        assert_eq!(read(&added).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(read(&root.join("facts.json")).unwrap(), b"{}");
        let sound = root.join("assets/minecraft/sounds/ambient/cave1.ogg");
        assert_eq!(read(&sound).unwrap(), b"OggS");
        // A header: from the file for what it holds, from the disk for the rest.
        assert_eq!(read_head(&stick, 4).unwrap(), b"{\"st");
        assert_eq!(read_head(&stick, 100).unwrap(), b"{\"stick\":1}");
        // `read_to_string` (Horizon's API) serves the file's bytes too.
        assert_eq!(read_to_string(&stick).unwrap(), "{\"stick\":1}");
        assert_eq!(read_head(&sound, 2).unwrap(), b"Og");
        assert_eq!(
            read_head(&added, 2).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A path that walks through another folder with `..` asks for the
    /// same file the disk would open: it reads and lists from the data
    /// file under the resolved name, a path that walks out of the held
    /// folders for good reads from the disk, and a held folder itself is
    /// not a held file.
    #[test]
    fn a_path_with_dotdot_resolves_before_it_is_looked_up() {
        let root = root("dotdot");
        write(&root).unwrap();
        let stick = root.join("data/minecraft/../minecraft/recipe/stick.json");
        assert_eq!(read(&stick).unwrap(), b"{\"stick\":1}");
        assert_eq!(read_head(&stick, 4).unwrap(), b"{\"st");
        assert_eq!(
            files_under(&root.join("data/minecraft/../minecraft/recipe")).unwrap(),
            ["brewing/awkward.json", "stick.json"]
        );
        assert_eq!(read(&root.join("data/../facts.json")).unwrap(), b"{}");
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files
                .read("assets/../data/minecraft/recipe/stick.json")
                .unwrap()
                .unwrap(),
            b"{\"stick\":1}"
        );
        assert_eq!(
            files.list("data/minecraft/recipe/").unwrap(),
            [
                "data/minecraft/recipe/brewing/awkward.json",
                "data/minecraft/recipe/stick.json"
            ]
        );
        assert!(files.read("data").is_none());
        assert!(files.read("../data/minecraft/recipe/stick.json").is_none());
        assert_ne!(
            read(&root.join("data")).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "a folder reads as a folder, not as a missing held file"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A FIFO under a held folder has no bytes to prepare: the write
    /// skips it instead of blocking on reading it, and the real files
    /// are still written and read back.
    #[cfg(unix)]
    #[test]
    fn a_fifo_under_a_held_folder_does_not_block_the_write() {
        let root = root("fifo");
        let fifo = root.join("data/minecraft/recipe/pipe.json");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success(), "mkfifo {fifo:?}");
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files.read("data/minecraft/recipe/stick.json").unwrap().unwrap(),
            b"{\"stick\":1}"
        );
        assert!(files.read("data/minecraft/recipe/pipe.json").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    /// A nested root's or pack's files outside its held folders are
    /// its own: the outer root, which holds them under its `data/`,
    /// must not claim them and serve its stale preparation (or
    /// `NotFound`) instead of the nested root's disk.
    #[test]
    fn a_nested_roots_unheld_files_are_not_claimed_by_the_outer_root() {
        let root = root("nested-unheld");
        let inner = root.join("data/inner");
        fs::create_dir_all(inner.join("data")).unwrap();
        fs::create_dir_all(inner.join("worldgen")).unwrap();
        fs::write(inner.join(SOURCE), b"{\"client_sha256\":\"inner\"}").unwrap();
        fs::write(inner.join("data/file.json"), b"inner").unwrap();
        fs::write(inner.join("worldgen/biomes.json"), b"inner-biomes").unwrap();
        fs::write(inner.join("facts.json"), b"inner-facts").unwrap();
        let pack = root.join("data/pack");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("pack.mcmeta"), b"{}").unwrap();
        fs::write(pack.join("facts.json"), b"pack-facts").unwrap();
        write(&root).unwrap();
        fs::write(inner.join("worldgen/biomes.json"), b"changed").unwrap();
        fs::write(inner.join("facts.json"), b"changed").unwrap();
        fs::write(pack.join("facts.json"), b"changed").unwrap();
        assert_eq!(read(&inner.join("worldgen/biomes.json")).unwrap(), b"changed");
        assert_eq!(read(&inner.join("facts.json")).unwrap(), b"changed");
        assert_eq!(read(&pack.join("facts.json")).unwrap(), b"changed");
        assert_eq!(files_under(&inner.join("worldgen")), None);
        // The inner root's held files are still its own preparation's.
        fs::write(inner.join("data/file.json"), b"inner2").unwrap();
        assert_eq!(read(&inner.join("data/file.json")).unwrap(), b"inner2");
        assert!(inner.join(FILE_NAME).is_file(), "the inner root prepared");
        fs::remove_dir_all(&root).unwrap();
    }

    /// An explicit write of a mirror refuses its link to another
    /// root's file instead of replacing the link.
    #[cfg(unix)]
    #[test]
    fn a_write_refuses_a_mirrors_link() {
        let root = root("mirror-write");
        write(&root).unwrap();
        // Not `hz-prepared-mirror-write-{pid}`: that is `root`'s own
        // folder (`hz-prepared-{tag}-{pid}`), and removing the
        // "mirror" would delete the root under test.
        let mirror = std::env::temp_dir()
            .join(format!("hz-prepared-mirror-write-mirror-{}", std::process::id()));
        let _ = fs::remove_dir_all(&mirror);
        fs::create_dir_all(&mirror).unwrap();
        fs::copy(root.join(SOURCE), mirror.join(SOURCE)).unwrap();
        std::os::unix::fs::symlink(root.join(FILE_NAME), mirror.join(FILE_NAME)).unwrap();
        assert!(write(&mirror).is_err());
        assert!(
            fs::symlink_metadata(mirror.join(FILE_NAME))
                .unwrap()
                .file_type()
                .is_symlink(),
            "the link is left as it was"
        );
        let _ = fs::remove_dir_all(&mirror);
        let _ = fs::remove_dir_all(&root);
    }

    /// An entry aliasing another file's bytes (or trailing bytes the
    /// writer never wrote) is damaged, however well the header, root
    /// and preparation marker match: the folder is read instead.
    #[test]
    fn an_entry_aliasing_another_files_bytes_is_not_used() {
        let root = root("aliasing-entry");
        write(&root).unwrap();
        let bin = root.join(FILE_NAME);
        let original = fs::read(&bin).unwrap();
        let u64_at = |bytes: &[u8], at: usize| {
            u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize
        };
        // The first entry's data offset: header, padded root and source.
        let entry = HEADER + pad(u64_at(&original, 16) as u64) as usize
            + pad(u64_at(&original, 24) as u64) as usize;
        let mut aliased = original.clone();
        let offset = u64_at(&aliased, entry + 8) as u64;
        aliased[entry + 8..entry + 16].copy_from_slice(&(offset + 1).to_le_bytes());
        fs::write(&bin, &aliased).unwrap();
        assert!(
            PreparedFiles::open(&root).unwrap().is_none(),
            "bytes not where the writer put them"
        );
        let mut trailing = original;
        trailing.push(0);
        fs::write(&bin, &trailing).unwrap();
        assert!(
            PreparedFiles::open(&root).unwrap().is_none(),
            "trailing bytes"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A dangling or looping link under a held folder is skipped, like
    /// a FIFO: the real files are still written and read back, instead
    /// of the whole preparation failing on the one bad link.
    #[cfg(unix)]
    #[test]
    fn a_dangling_or_looping_link_does_not_block_the_write() {
        let root = root("bad-links");
        std::os::unix::fs::symlink(
            root.join("data/minecraft/recipe/gone.json"),
            root.join("data/minecraft/recipe/dangling.json"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            root.join("data/minecraft/recipe/loop.json"),
            root.join("data/minecraft/recipe/loop.json"),
        )
        .unwrap();
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files.read("data/minecraft/recipe/stick.json").unwrap().unwrap(),
            b"{\"stick\":1}"
        );
        assert!(files.read("data/minecraft/recipe/dangling.json").is_none());
        assert!(files.read("data/minecraft/recipe/loop.json").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    /// A name that is not UTF-8 under a held folder cannot be held
    /// (the pool is text, and `find` hands such a path to the disk),
    /// so the write skips it like a FIFO or a bad link: the real
    /// files are still prepared, and the non-UTF-8 file and folder
    /// still read from the disk instead of the whole root demoting
    /// to the folder.
    #[cfg(unix)]
    #[test]
    fn a_non_utf8_name_does_not_block_the_write() {
        use std::os::unix::ffi::OsStrExt;
        let root = root("non-utf8");
        let bad_file = root
            .join("data/minecraft/recipe")
            .join(std::ffi::OsStr::from_bytes(b"bad-\xff.json"));
        fs::write(&bad_file, b"disk bytes").unwrap();
        let bad_dir = root
            .join("data/minecraft")
            .join(std::ffi::OsStr::from_bytes(b"dir-\xff"));
        fs::create_dir_all(&bad_dir).unwrap();
        fs::write(bad_dir.join("inner.json"), b"inner").unwrap();
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files.read("data/minecraft/recipe/stick.json").unwrap().unwrap(),
            b"{\"stick\":1}"
        );
        assert_eq!(read(&bad_file).unwrap(), b"disk bytes");
        fs::write(bad_dir.join("inner.json"), b"changed on disk").unwrap();
        assert_eq!(read(&bad_dir.join("inner.json")).unwrap(), b"changed on disk");
        let _ = fs::remove_dir_all(&root);
    }

    /// A root probed before it was prepared (a pack folder first, its
    /// preparation marker landing later in the same process) is not
    /// cached as having no file: the next read prepares and serves it.
    #[test]
    fn a_root_prepared_after_a_first_probe_is_not_cached_as_missing() {
        let root =
            std::env::temp_dir().join(format!("hz-prepared-late-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(root.join("pack.mcmeta"), b"{}").unwrap();
        fs::write(root.join("data/x.json"), b"{\"x\":1}").unwrap();
        assert_eq!(read(&root.join("data/x.json")).unwrap(), b"{\"x\":1}");
        assert!(!root.join(FILE_NAME).exists(), "no marker, no file");
        fs::write(root.join(SOURCE), b"{\"client_sha256\":\"late\"}").unwrap();
        assert_eq!(read(&root.join("data/x.json")).unwrap(), b"{\"x\":1}");
        assert!(root.join(FILE_NAME).is_file(), "the later read prepared it");
        fs::write(root.join("data/x.json"), b"changed on disk").unwrap();
        assert_eq!(read(&root.join("data/x.json")).unwrap(), b"{\"x\":1}");
        fs::remove_dir_all(&root).unwrap();
    }

    /// The allocation-free fast paths answer exactly what the
    /// allocating spellings they replaced answered: a name already
    /// in the writer's spelling is borrowed unchanged, a walking
    /// name resolves as before, and the folder-prefix predicate
    /// matches comparing against the built `"{dir}/"` string.
    #[test]
    fn the_fast_paths_match_the_allocating_spellings() {
        for (name, want) in [
            ("data/minecraft/recipe/stick.json", Some("data/minecraft/recipe/stick.json")),
            ("data/.hidden/x.json", Some("data/.hidden/x.json")),
            ("data/..foo/x.json", Some("data/..foo/x.json")),
            ("data/minecraft/../minecraft/x.json", Some("data/minecraft/x.json")),
            ("data//minecraft/x.json", Some("data/minecraft/x.json")),
            ("data/minecraft/", Some("data/minecraft")),
            ("./data/x.json", Some("data/x.json")),
            ("", None),
            (".", None),
            ("..", None),
            ("../data/x.json", None),
            ("data/../../x.json", None),
            ("/data/x.json", None),
        ] {
            assert_eq!(normalize_name(name).as_deref(), want, "{name}");
        }
        assert!(matches!(
            normalize_name("data/minecraft/x.json"),
            Some(Cow::Borrowed(_))
        ));
        // The one-scan spelling check answers exactly what the
        // three scans it replaced answered, empty name and leading
        // `/` included.
        for name in [
            "",
            "/",
            "/data/x.json",
            "//data/x.json",
            "data/x.json",
            "data//x.json",
            "data/x.json/",
            ".",
            "..",
            "...",
            "./data/x.json",
            "data/./x.json",
            "data/../x.json",
            "data/.",
            "data/..",
            "data/.hidden/x.json",
            "data/..foo/x.json",
            "data/.../x.json",
        ] {
            assert_eq!(
                is_normalized(name),
                !name.ends_with('/')
                    && !name.contains("//")
                    && !name.split('/').any(|part| part == "." || part == ".."),
                "{name:?}"
            );
        }
        let dir = "data/minecraft/recipe";
        for name in [
            "data/minecraft/recipe",
            "data/minecraft/recipe.json",
            "data/minecraft/recipe/",
            "data/minecraft/recipe/stick.json",
            "data/minecraft/recipes/stick.json",
            "data/minecraft/recip",
            "data/minecraft/recipf/z.json",
            "data/minecraft",
            "assets/minecraft/x.png",
            "data/minecraft/recipe0",
            "data/minecraft/recipe0/x.json",
        ] {
            assert_eq!(
                name_below_dir_byte(name, dir, b'/'),
                name < format!("{dir}/").as_str(),
                "{name} below the lower bound"
            );
            assert_eq!(
                name_below_dir_byte(name, dir, b'0'),
                name < format!("{dir}0").as_str(),
                "{name} below the upper bound"
            );
        }
    }

    /// A listing is exactly the folder's own run in the sorted
    /// entries: siblings that sort around it -- `recipes/`,
    /// `recipe0/`, and `recipf/`, whose `/` sits where the folder's
    /// own would -- are not listed, however the run's end is found.
    #[test]
    fn a_listing_stops_at_the_folders_own_run() {
        let root = root("listing-run");
        for name in [
            "data/minecraft/recipes/y.json",
            "data/minecraft/recipe0/x.json",
            "data/minecraft/recipf/z.json",
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"{}").unwrap();
        }
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files.list("data/minecraft/recipe").unwrap(),
            [
                "data/minecraft/recipe/brewing/awkward.json",
                "data/minecraft/recipe/stick.json"
            ]
        );
        assert_eq!(
            files_under(&root.join("data/minecraft/recipe")).unwrap(),
            ["brewing/awkward.json", "stick.json"]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A sound's suffix in another case is still a sound: it is not
    /// held, so it reads from the disk like a `.ogg`, instead of being
    /// baked into the file and served stale from the preparation.
    #[test]
    fn an_uppercase_sound_suffix_is_not_held() {
        let root = root("uppercase-sound");
        let sound = root.join("assets/minecraft/sounds/ambient/cave2.OGG");
        fs::write(&sound, b"OggS").unwrap();
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert!(
            files
                .read("assets/minecraft/sounds/ambient/cave2.OGG")
                .is_none()
        );
        fs::write(&sound, b"changed on disk").unwrap();
        assert_eq!(read(&sound).unwrap(), b"changed on disk");
        fs::remove_dir_all(&root).unwrap();
    }

    /// The walk decides by the listing's type: a folder named like a
    /// sound is still walked (and a link to a folder likewise), while
    /// a regular sound file is not held. Skipping by suffix alone,
    /// before the type is known, would lose the folders' files.
    #[test]
    fn a_sound_named_folder_is_walked_but_a_sound_file_is_not_held() {
        let root = root("sound-folder");
        let inner = root.join("data/minecraft/sounds.ogg/inner.json");
        fs::create_dir_all(inner.parent().unwrap()).unwrap();
        fs::write(&inner, b"inner").unwrap();
        let sound = root.join("data/minecraft/recipe/voice.ogg");
        fs::write(&sound, b"OggS").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            root.join("data/minecraft/recipe"),
            root.join("data/minecraft/link.ogg"),
        )
        .unwrap();
        write(&root).unwrap();
        let files = PreparedFiles::open(&root).unwrap().unwrap();
        assert_eq!(
            files
                .read("data/minecraft/sounds.ogg/inner.json")
                .unwrap()
                .unwrap(),
            b"inner"
        );
        assert!(files.read("data/minecraft/recipe/voice.ogg").is_none());
        #[cfg(unix)]
        assert_eq!(
            files
                .read("data/minecraft/link.ogg/stick.json")
                .unwrap()
                .unwrap(),
            b"{\"stick\":1}"
        );
        fs::write(&sound, b"changed on disk").unwrap();
        assert_eq!(read(&sound).unwrap(), b"changed on disk");
        fs::remove_dir_all(&root).unwrap();
    }

    /// A folder known to look like a root (a pack under a prepared
    /// root) is not re-probed on every read: losing its marker
    /// mid-process still leaves its files to the disk, never to the
    /// outer preparation's stale bytes. A folder probed before its
    /// marker lands is re-probed, so the marker still takes effect.
    #[test]
    fn a_known_root_like_folder_is_not_reprobed_but_a_new_marker_is() {
        let root = root("root-like-memo");
        let pack = root.join("data/pack");
        fs::create_dir_all(pack.join("assets/minecraft")).unwrap();
        fs::write(pack.join("pack.mcmeta"), b"{}").unwrap();
        fs::write(pack.join("assets/minecraft/pack.json"), b"pack").unwrap();
        let plain = root.join("data/plain");
        fs::create_dir_all(plain.join("assets/minecraft")).unwrap();
        fs::write(plain.join("assets/minecraft/plain.json"), b"plain").unwrap();
        write(&root).unwrap();
        // The pack owns its file; the plain folder's is the outer
        // preparation's (both probed on the way to their roots here).
        assert_eq!(
            read(&pack.join("assets/minecraft/pack.json")).unwrap(),
            b"pack"
        );
        fs::write(plain.join("assets/minecraft/plain.json"), b"changed").unwrap();
        assert_eq!(
            read(&plain.join("assets/minecraft/plain.json")).unwrap(),
            b"plain"
        );
        // Marker removed: the known pack still owns its file, so the
        // disk answers instead of the outer preparation.
        fs::remove_file(pack.join("pack.mcmeta")).unwrap();
        fs::write(pack.join("assets/minecraft/pack.json"), b"changed").unwrap();
        assert_eq!(
            read(&pack.join("assets/minecraft/pack.json")).unwrap(),
            b"changed"
        );
        // Marker landed after a negative probe: re-probed, and the
        // new pack owns its file from then on.
        fs::write(plain.join("pack.mcmeta"), b"{}").unwrap();
        assert_eq!(
            read(&plain.join("assets/minecraft/plain.json")).unwrap(),
            b"changed"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// A cached `None` (one racer's transient failure) does not
    /// swallow a fresh usable file opened in the same generation:
    /// the `Some` replaces it and is the answer. Across a write's
    /// eviction (a newer generation) it does not: that `Some` may be
    /// the preparation the write replaced.
    #[test]
    fn a_fresh_some_replaces_a_cached_none_of_its_generation() {
        let root = root("cache-none");
        write(&root).unwrap();
        let files = Arc::new(PreparedFiles::open(&root).unwrap().unwrap());
        let mut opened = Opened {
            entries: vec![(root.clone(), None)],
            generation: 7,
        };
        let answer = cache_opened(&mut opened, &root, 7, true, Some(files.clone()));
        assert!(answer.is_some(), "the fresh file is the answer");
        assert!(
            opened.entries[0].1.is_some(),
            "and replaces the cached None"
        );
        // A stale-generation Some neither replaces nor is cached.
        let mut opened = Opened {
            entries: vec![(root.clone(), None)],
            generation: 8,
        };
        let answer = cache_opened(&mut opened, &root, 7, true, Some(files));
        assert!(answer.is_none(), "the newer cache entry is shared");
        assert!(opened.entries[0].1.is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A held folder itself is not a held file, including the one
    /// whose own spelling carries a `/`: `worldgen/structure` reads
    /// as the folder it is (the disk's error), not as a missing held
    /// file, while a file under it still reads from the preparation.
    #[test]
    fn the_nested_held_folder_itself_is_not_a_held_file() {
        assert!(!holds_file("data"));
        assert!(!holds_file("assets"));
        assert!(!holds_file("worldgen/structure"));
        assert!(!holds_file("worldgen/structure/"));
        assert!(holds_file("data/x.json"));
        assert!(holds_file("worldgen/structure/minecraft/fossil/spine_1.nbt"));
        assert!(!holds_file("worldgen/structure/voice.ogg"));
        let root = root("held-folder-itself");
        write(&root).unwrap();
        assert_ne!(
            read(&root.join("worldgen/structure")).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "a folder reads as a folder, not as a missing held file"
        );
        assert_eq!(
            read(&root.join("worldgen/structure/minecraft/fossil/spine_1.nbt")).unwrap(),
            b"\x1f\x8b"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// The internal lookup borrows an ordinary path's own spelling
    /// of its name from the root (no `String` per read); a path that
    /// walks through another folder still resolves, owned.
    #[test]
    fn find_cow_borrows_an_ordinary_spelling() {
        let root = root("find-cow");
        write(&root).unwrap();
        let stick = root.join("data/minecraft/recipe/stick.json");
        let (_, rel) = find_cow(&stick).unwrap();
        assert_eq!(rel, "data/minecraft/recipe/stick.json");
        assert!(matches!(rel, Cow::Borrowed(_)), "no allocation");
        let walking = root.join("data/minecraft/../minecraft/recipe/stick.json");
        let (_, rel) = find_cow(&walking).unwrap();
        assert_eq!(rel, "data/minecraft/recipe/stick.json");
        assert!(matches!(rel, Cow::Owned(_)), "resolved, so owned");
        fs::remove_dir_all(&root).unwrap();
    }

    /// The one-scan entry-name check answers exactly what the
    /// `split('/')` walk it replaced answered, over every spelling
    /// built from the components that decide it (empty, `.`, `..`,
    /// a sound, a dotted name) under held and unheld prefixes --
    /// the empty name and a leading `/` included, where
    /// `is_normalized` alone would differ.
    #[test]
    fn the_entry_name_check_matches_the_split_walk() {
        let reference = |name: &str| {
            holds_file(name)
                && name
                    .split('/')
                    .all(|part| !part.is_empty() && part != "." && part != "..")
        };
        let parts = ["", ".", "..", "...", ".hidden", "..foo", "x.json", "x.ogg", "x.OGG"];
        for prefix in ["", "/", "data", "assets", "worldgen/structure", "worldgen", "datax"] {
            for first in parts {
                for second in parts {
                    for name in [
                        format!("{prefix}/{first}"),
                        format!("{prefix}/{first}/{second}"),
                        format!("{prefix}/{first}/{second}/"),
                    ] {
                        assert_eq!(entry_name_usable(&name), reference(&name), "{name:?}");
                    }
                }
            }
        }
        for name in ["", "/", "data", "worldgen/structure", "data/x.json"] {
            assert_eq!(entry_name_usable(name), reference(name), "{name:?}");
        }
        assert!(entry_name_usable("worldgen/structure/minecraft/fossil/spine_1.nbt"));
        assert!(!entry_name_usable("data/minecraft//x.json"));
        assert!(!entry_name_usable("data/minecraft/x.json/"));
        assert!(!entry_name_usable("/data/x.json"));
    }

    /// The walk's probe memo answers for every ancestor it was
    /// given, past its inline entries as well as within them: a
    /// deeper walk spills instead of forgetting an answer and
    /// re-probing that ancestor, and an ancestor never probed is
    /// still a miss. Matching is by the path's spelling, as the
    /// `Vec` it replaces matched.
    #[test]
    fn the_walk_memo_remembers_past_its_inline_entries() {
        let paths: Vec<PathBuf> = (0..20)
            .map(|at| PathBuf::from(format!("root-{at}")))
            .collect();
        let mut checked = Checked::new();
        for (at, path) in paths.iter().enumerate() {
            assert_eq!(checked.get(path), None, "{path:?} not probed yet");
            checked.push(path, at % 2 == 0);
        }
        for (at, path) in paths.iter().enumerate() {
            assert_eq!(checked.get(path), Some(at % 2 == 0), "{path:?}");
        }
        assert_eq!(checked.get(Path::new("root-19")), Some(false));
        assert_eq!(checked.get(Path::new("elsewhere")), None);
    }
}

//! Data-only inputs carried from an owning load boundary to native load hooks.
//!
//! Horizon copy, harmonized for Bedrock: velors is a dedicated server and
//! loads no Horizon native mods, so this module deliberately has no
//! production constructor yet — its live surface is the context type the
//! loot/item-default/worldgen hook signatures carry. Do not fabricate a
//! caller that builds a context and discards it; wiring belongs with a real
//! native-mod/plugin load boundary that consumes registry/settings output.
//! The Bedrock-side hardening below (deterministic fluid-tag order, sorted
//! settings snapshots with repeated package entries merged, fail-closed
//! single-key `read_setting` that never scans unrelated entries) keeps
//! that future wiring from inheriting nondeterminism or a
//! path-traversal bypass.
use std::{
    collections::{BTreeMap, HashMap},
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The phase that owns this data load, selected before handing work to loaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataLoadOrigin {
    ServerDataLoad,
    ClientPreload,
}

/// Immutable metadata captured with the loaded item data. Later data loads
/// borrow the same registry snapshot instead of scanning it again.
pub struct LoadInputs {
    /// Shared as one snapshot: deriving inputs for a recipe pass
    /// (`LoadContext::with_fluid_tags`) reuses this map instead of cloning
    /// every registry name and tree node.
    registries: Arc<BTreeMap<String, Arc<[String]>>>,
    /// The fluid tags a recipe load reads for its ingredients' `#tags`:
    /// each tag id to its fluids, in the sources' order. Empty until a load
    /// that reads recipe resources fills them.
    fluid_tags: Arc<[(String, Arc<[String]>)]>,
    settings_root: PathBuf,
}

impl LoadInputs {
    pub fn new(registries: BTreeMap<String, Vec<String>>, settings_root: PathBuf) -> Self {
        Self {
            registries: Arc::new(
                registries
                    .into_iter()
                    .map(|(name, ids)| (name, ids.into()))
                    .collect(),
            ),
            fluid_tags: Arc::from([]),
            settings_root,
        }
    }
    /// The inputs with the fluid `tags` a recipe load reads
    /// (`data/<ns>/tags/fluid`), each tag's fluids in the sources' order.
    pub fn with_fluid_tags(mut self, tags: HashMap<String, Vec<String>>) -> Self {
        self.fluid_tags = shared_fluid_tags(tags);
        self
    }
}

/// A load's registry snapshot with the settings captured for its mods.
#[derive(Clone)]
struct Snapshot {
    inputs: Arc<LoadInputs>,
    settings: Arc<[(String, Arc<[(String, String)]>)]>,
}

impl Snapshot {
    /// Captures settings for `mod_ids`; the registry inputs are shared, not scanned again.
    fn capture<'a>(inputs: Arc<LoadInputs>, mod_ids: impl IntoIterator<Item = &'a str>) -> Self {
        let settings = shared_settings(capture_settings(&inputs.settings_root, mod_ids));
        Self { inputs, settings }
    }

    fn registry(&self, name: &str) -> Option<Arc<[String]>> {
        self.inputs.registries.get(name).cloned()
    }

    /// The fluid tags the inputs carry, each tag's fluids in the sources'
    /// order; empty until a load that reads recipe resources fills them.
    fn fluid_tags(&self) -> &Arc<[(String, Arc<[String]>)]> {
        &self.inputs.fluid_tags
    }

    fn setting(&self, mod_id: &str, key: &str) -> Option<String> {
        let mod_at = self
            .settings
            .binary_search_by(|(known, _)| known.as_str().cmp(mod_id))
            .ok()?;
        let values = &self.settings[mod_at].1;
        let at = values
            .binary_search_by(|(known, _)| known.as_str().cmp(key))
            .ok()?;
        Some(values[at].1.clone())
    }
}

fn shared_settings(
    settings: BTreeMap<String, BTreeMap<String, String>>,
) -> Arc<[(String, Arc<[(String, String)]>)]> {
    settings
        .into_iter()
        .map(|(id, values)| (id, values.into_iter().collect()))
        .collect()
}

/// The one fluid-tag conversion both load boundaries use. Tag ids are sorted
/// (the `HashMap` input has no order to preserve, and a Bedrock load must not
/// publish hash-random order); each tag's fluids keep the sources' order.
/// A tag's contents are a set in vanilla (`TagLoader.tryBuildTag` builds a
/// `LinkedHashSet`), so a fluid a source repeats — directly or through a
/// nested tag another layer already expanded — collapses to its first
/// occurrence instead of being published (and matched) twice.
fn shared_fluid_tags(tags: HashMap<String, Vec<String>>) -> Arc<[(String, Arc<[String]>)]> {
    let mut tags: Vec<_> = tags.into_iter().collect();
    tags.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    tags.into_iter()
        .map(|(tag, mut fluids)| {
            if fluids.len() <= 32 {
                // Most tags name a handful of fluids: dedup in place
                // against the kept prefix, with no seen-set or keep-mask
                // allocation at all. The kept prefix is exactly the
                // first occurrences in source order, so this publishes
                // the same set as the hash path below; a skipped
                // duplicate swapped into `read` is never revisited.
                let mut write = 0;
                for read in 0..fluids.len() {
                    if fluids[..write].contains(&fluids[read]) {
                        continue;
                    }
                    fluids.swap(write, read);
                    write += 1;
                }
                fluids.truncate(write);
            } else {
                // First-occurrence dedup over borrowed names: cloning
                // every fluid into the seen-set allocated and copied
                // each string once just to throw the set away. The
                // keep-mask is computed while the names are borrowed,
                // then applied in place.
                let mut seen = std::collections::HashSet::with_capacity(fluids.len());
                let keep: Vec<bool> = fluids
                    .iter()
                    .map(|fluid| seen.insert(fluid.as_str()))
                    .collect();
                drop(seen);
                let mut keep = keep.into_iter();
                fluids.retain(|_| keep.next().unwrap_or(false));
            }
            (tag, fluids.into())
        })
        .collect()
}

/// `Snapshot::setting` binary-searches both levels, so a settings snapshot
/// is only usable sorted with unique ids/keys. Horizon's registration
/// capture already publishes that shape; anything else is normalized
/// instead of silently missing keys. Repeated package entries are merged
/// (a later value wins for a repeated key, as in a map insert), rather
/// than letting the later entry discard keys only the earlier one carried.
fn normalized_settings(
    settings: Arc<[(String, Arc<[(String, String)]>)]>,
) -> Arc<[(String, Arc<[(String, String)]>)]> {
    let sorted_unique = settings.windows(2).all(|pair| pair[0].0 < pair[1].0)
        && settings
            .iter()
            .all(|(_, values)| values.windows(2).all(|pair| pair[0].0 < pair[1].0));
    if sorted_unique {
        return settings;
    }
    let mut merged: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (id, values) in settings.iter() {
        merged
            .entry(id.clone())
            .or_default()
            .extend(values.iter().cloned());
    }
    shared_settings(merged)
}

/// Whether `value` is exactly one normal path component: the only shape a
/// package id or setting key may take at this filesystem boundary.
///
/// The check is textual, not just `components()`-based: `components()`
/// normalizes `reader/`, `reader/.` and `mode/` down to the single
/// component they alias, so accepting them would capture settings under a
/// non-canonical package id no `setting("reader", ..)` lookup can find (and
/// let a key read a file it does not name). On Windows a trailing dot or
/// space, a `:` alternate-data-stream suffix, a backslash separator and a
/// reserved device stem alias or escape the named entry the same way.
fn is_single_normal_component(value: &str) -> bool {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains(|c| c == '/' || c == '\0')
    {
        return false;
    }
    if cfg!(windows)
        && (value.contains(|c| c == '\\' || c == ':')
            || value.ends_with(|c| c == '.' || c == ' ')
            || is_windows_reserved_stem(value))
    {
        return false;
    }
    let mut components = Path::new(value).components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

/// Whether `value`'s stem is a Windows reserved device name (`CON`, `NUL`,
/// `COM1`, ...), which opens the device instead of a settings entry there.
/// The Win32 list also reserves the superscript-digit spellings (`COM¹`,
/// `LPT²`, ...) as the same devices, and `CONIN$`/`CONOUT$` name the
/// console devices, so those stems are refused too.
fn is_windows_reserved_stem(value: &str) -> bool {
    let stem = value.split('.').next().unwrap_or(value);
    const RESERVED: [&str; 32] = [
        "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3",
        "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT0",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹",
        "LPT²", "LPT³",
    ];
    RESERVED.iter().any(|name| stem.eq_ignore_ascii_case(name))
}

/// Origin and borrowed engine inputs for one owning load. This contains no
/// game, world handles or mutable registry access.
#[derive(Clone)]
pub struct LoadContext {
    origin: DataLoadOrigin,
    snapshot: Snapshot,
}

impl LoadContext {
    /// Called at a load boundary, never by a reader of already-loaded data.
    /// Captures settings for the owning phase's loaded package IDs; reusing the
    /// registry inputs for another load still captures fresh settings.
    pub fn new<'a>(
        origin: DataLoadOrigin,
        inputs: Arc<LoadInputs>,
        mod_ids: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Self {
            origin,
            snapshot: Snapshot::capture(inputs, mod_ids),
        }
    }

    /// The initial resource load over registration's already-captured, sorted
    /// settings. Only this load's admitted package IDs remain visible; values
    /// and (when the scope is unchanged) the outer snapshot are shared.
    pub fn from_settings_snapshot<'a>(
        origin: DataLoadOrigin,
        inputs: Arc<LoadInputs>,
        mod_ids: impl IntoIterator<Item = &'a str>,
        settings: Arc<[(String, Arc<[(String, String)]>)]>,
    ) -> Self {
        let ids: std::collections::BTreeSet<_> = mod_ids.into_iter().collect();
        let settings = normalized_settings(settings);
        let settings = if settings.iter().all(|(id, _)| ids.contains(id.as_str())) {
            settings
        } else {
            settings
                .iter()
                .filter(|(id, _)| ids.contains(id.as_str()))
                .cloned()
                .collect()
        };
        Self {
            origin,
            snapshot: Snapshot { inputs, settings },
        }
    }

    /// A new owning load of `origin` over this load's registry inputs, with fresh settings.
    pub fn for_load<'a>(
        &self,
        origin: DataLoadOrigin,
        mod_ids: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Self::new(origin, self.snapshot.inputs.clone(), mod_ids)
    }

    /// This load over the same registries and settings, with the fluid `tags`
    /// its recipe pass reads (`data/<ns>/tags/fluid`): what that pass's
    /// ingredient hooks resolve fluid `#tags` with. A recipe load builds it
    /// where it knows its overlay; loads that read no recipe resources share
    /// the inputs as-is, with no tags.
    pub fn with_fluid_tags(&self, tags: HashMap<String, Vec<String>>) -> Self {
        let inputs = Arc::new(LoadInputs {
            registries: self.snapshot.inputs.registries.clone(),
            fluid_tags: shared_fluid_tags(tags),
            settings_root: self.snapshot.inputs.settings_root.clone(),
        });
        Self {
            origin: self.origin,
            snapshot: Snapshot {
                inputs,
                settings: self.snapshot.settings.clone(),
            },
        }
    }

    /// The fluid tags this load's recipe pass reads: each tag id to its
    /// fluids, in the sources' order. Empty where no recipe pass filled them.
    pub fn fluid_tags(&self) -> &Arc<[(String, Arc<[String]>)]> {
        self.snapshot.fluid_tags()
    }

    /// Readers of this load's resource generation, with the same captured
    /// settings. Starting a distinct generation uses `loop_context` instead.
    pub fn captured_loop_context(&self, side: LoopSide) -> LoopContext {
        LoopContext {
            side,
            snapshot: self.snapshot.clone(),
            recipe_properties: Default::default(),
        }
    }

    /// The context of a menu, recipe or player-list loop of `side`, over this
    /// load's registry inputs, with fresh settings. Built where the side's loop
    /// owner starts or reloads its resources, never by a reader.
    pub fn loop_context<'a>(
        &self,
        side: LoopSide,
        mod_ids: impl IntoIterator<Item = &'a str>,
    ) -> LoopContext {
        LoopContext {
            side,
            snapshot: Snapshot::capture(self.snapshot.inputs.clone(), mod_ids),
            recipe_properties: Default::default(),
        }
    }

    /// The context of the server's world generation, over this load's
    /// registry inputs, with fresh settings. Built where the server starts or
    /// reloads its resources, never by a reader.
    pub fn worldgen_context<'a>(
        &self,
        mod_ids: impl IntoIterator<Item = &'a str>,
    ) -> WorldgenContext {
        WorldgenContext {
            snapshot: Snapshot::capture(self.snapshot.inputs.clone(), mod_ids),
        }
    }

    pub fn origin(&self) -> DataLoadOrigin {
        self.origin
    }

    /// Names in registry ID order, from the load's registry snapshot.
    pub fn registry(&self, name: &str) -> Option<Arc<[String]>> {
        self.snapshot.registry(name)
    }

    /// A loaded mod's setting captured at this load boundary, with no file I/O.
    pub fn setting(&self, mod_id: &str, key: &str) -> Option<String> {
        self.snapshot.setting(mod_id, key)
    }
}

/// The side a loop context serves, chosen where the context is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoopSide {
    Server,
    Client,
}

/// Registries, settings and the side for hooks fired inside a menu, recipe or
/// player-list loop, where no game is at hand. It holds no game, world handle
/// or mutable registry access, and is built once per resource generation.
#[derive(Clone)]
pub struct LoopContext {
    side: LoopSide,
    snapshot: Snapshot,
    recipe_properties: Arc<HashMap<String, std::collections::HashSet<String>>>,
}

#[path = "native_load_context/recipe_properties.rs"]
mod recipe_properties;

impl LoopContext {
    pub fn side(&self) -> LoopSide {
        self.side
    }

    /// The same resource generation's settings and registries for world generation.
    /// Sharing this snapshot performs no capture or diagnostic reporting.
    pub fn worldgen_context(&self) -> WorldgenContext {
        WorldgenContext {
            snapshot: self.snapshot.clone(),
        }
    }

    /// Names in registry ID order, from the registry snapshot it was built over.
    pub fn registry(&self, name: &str) -> Option<Arc<[String]>> {
        self.snapshot.registry(name)
    }

    /// A loaded mod's setting captured when this context was built, with no file I/O.
    pub fn setting(&self, mod_id: &str, key: &str) -> Option<String> {
        self.snapshot.setting(mod_id, key)
    }
}

/// Capture regular UTF-8 files only, never following symlinks (even within the root).
/// Refused keys are absent. Limits are measured before whitespace trimming.
pub const MAX_SETTING_BYTES: usize = 64 * 1024;
const MAX_VISITED_NAMES: usize = 4096;
pub const MAX_SETTING_KEYS: usize = 1024;
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

pub fn capture_settings<'a>(
    settings_root: &Path,
    mod_ids: impl IntoIterator<Item = &'a str>,
) -> BTreeMap<String, BTreeMap<String, String>> {
    capture_settings_with_diagnostics(settings_root, mod_ids, |diagnostics| {
        log::warn!("Mod settings snapshot omissions at {settings_root:?}:\n{diagnostics}");
    })
}

fn capture_settings_with_diagnostics<'a>(
    settings_root: &Path,
    mod_ids: impl IntoIterator<Item = &'a str>,
    report: impl FnOnce(&str),
) -> BTreeMap<String, BTreeMap<String, String>> {
    use std::fmt::Write;
    let mut diagnostics = String::new();
    let settings = capture_settings_with_report(settings_root, mod_ids, |mod_id, key, reason| {
        match key {
            Some(key) => writeln!(diagnostics, "  {mod_id:?}/{key:?}: {reason}"),
            None => writeln!(diagnostics, "  mod {mod_id:?}: {reason}"),
        }
        .expect("writing diagnostics to a String");
    });
    if !diagnostics.is_empty() {
        report(&diagnostics);
    }
    settings
}

fn capture_settings_with_report<'a>(
    settings_root: &Path,
    mod_ids: impl IntoIterator<Item = &'a str>,
    mut report: impl FnMut(&str, Option<&OsStr>, &dyn std::fmt::Display),
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut settings = BTreeMap::new();
    let mut total = 0;
    for mod_id in mod_ids
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
    {
        // Package ids are normally validated at load time; do not let this public
        // filesystem boundary interpret a path supplied by a caller.
        if !is_single_normal_component(mod_id) {
            report(mod_id, None, &"unsafe package path");
            continue;
        }
        let files = match snapshot_files(settings_root, mod_id) {
            Ok(files) => files,
            // A mod need not declare or save any settings. Absence of its
            // directory (or the settings root) does not omit a key.
            Err(SnapshotError::Missing) => continue,
            Err(SnapshotError::Directory(error)) => {
                report(
                    mod_id,
                    None,
                    &format_args!("cannot inspect settings directory: {error}"),
                );
                continue;
            }
            Err(SnapshotError::Enumeration { names, error }) => {
                for key in &names {
                    report(
                        mod_id,
                        Some(key),
                        &format_args!("enumeration failed: {error}"),
                    );
                }
                report(
                    mod_id,
                    None,
                    &format_args!("cannot finish enumerating settings: {error}"),
                );
                continue;
            }
            Err(SnapshotError::EnumerationLimit(names)) => {
                for key in &names {
                    report(
                        mod_id,
                        Some(key),
                        &format_args!(
                            "package exceeds enumeration limit ({MAX_VISITED_NAMES} names)"
                        ),
                    );
                }
                continue;
            }
            Err(SnapshotError::InvalidKey { names, index }) => {
                for key in &names {
                    report(
                        mod_id,
                        Some(key),
                        &format_args!("package contains a non-UTF-8 key: {:?}", names[index]),
                    );
                }
                continue;
            }
        };
        let mut values = BTreeMap::new();
        for (key, file) in files {
            let key = key.into_string().expect("validated UTF-8 setting name");
            let mut file = match file {
                Ok(file) => file,
                Err(error) => {
                    report(
                        mod_id,
                        Some(key.as_ref()),
                        &format_args!("unsafe or unreadable entry: {error}"),
                    );
                    continue;
                }
            };
            if values.len() >= MAX_SETTING_KEYS {
                report(
                    mod_id,
                    Some(key.as_ref()),
                    &format_args!("key limit ({MAX_SETTING_KEYS})"),
                );
                continue;
            }
            use std::io::Read;
            let mut bytes = Vec::new();
            if let Err(error) = file
                .by_ref()
                .take((MAX_SETTING_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
            {
                report(
                    mod_id,
                    Some(key.as_ref()),
                    &format_args!("read failed: {error}"),
                );
                continue;
            }
            if bytes.len() > MAX_SETTING_BYTES {
                report(
                    mod_id,
                    Some(key.as_ref()),
                    &format_args!("file byte limit ({MAX_SETTING_BYTES})"),
                );
                continue;
            }
            if bytes.len() > MAX_SNAPSHOT_BYTES - total {
                report(
                    mod_id,
                    Some(key.as_ref()),
                    &format_args!("snapshot byte limit ({MAX_SNAPSHOT_BYTES})"),
                );
                continue;
            }
            let value = match String::from_utf8(bytes) {
                Ok(value) => value,
                Err(error) => {
                    report(
                        mod_id,
                        Some(key.as_ref()),
                        &format_args!("invalid UTF-8: {}", error.utf8_error()),
                    );
                    continue;
                }
            };
            total += value.len();
            values.insert(key, value.trim().to_owned());
        }
        settings.insert(mod_id.to_owned(), values);
    }
    settings
}

#[derive(Debug)]
enum SnapshotError {
    Missing,
    Directory(std::io::Error),
    Enumeration {
        names: Vec<OsString>,
        error: std::io::Error,
    },
    EnumerationLimit(Vec<OsString>),
    InvalidKey {
        names: Vec<OsString>,
        index: usize,
    },
}

impl From<std::io::Error> for SnapshotError {
    fn from(error: std::io::Error) -> Self {
        Self::Directory(error)
    }
}

// Only a missing root/package directory means no settings. A missing individual
// entry or a failed enumeration still reports the unreadable scope or key.
fn settings_directory<T>(result: std::io::Result<T>) -> Result<T, SnapshotError> {
    result.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            SnapshotError::Missing
        } else {
            SnapshotError::Directory(error)
        }
    })
}

// Reject the whole package beyond the enumeration budget: retaining an arbitrary
// prefix would make the result depend on filesystem enumeration order again.
fn sorted_names(
    names: impl Iterator<Item = std::io::Result<OsString>>,
) -> Result<Vec<OsString>, SnapshotError> {
    let mut result = Vec::new();
    for name in names {
        let name = match name {
            Ok(name) => name,
            Err(error) => {
                return Err(SnapshotError::Enumeration {
                    names: result,
                    error,
                });
            }
        };
        result.push(name);
        if result.len() > MAX_VISITED_NAMES {
            result.sort_unstable();
            return Err(SnapshotError::EnumerationLimit(result));
        }
    }
    // The native encoding is a superset of UTF-8: valid keys retain their
    // existing byte order without revalidating UTF-8 on every comparison.
    result.sort_unstable_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
    // Preserve whole-package refusal for an invalid filename, but retain the
    // actual names so the diagnostic identifies what was discarded and why.
    if let Some(index) = result.iter().position(|key| key.to_str().is_none()) {
        return Err(SnapshotError::InvalidKey {
            names: result,
            index,
        });
    }
    Ok(result)
}

#[cfg(unix)]
fn setting_open_flags() -> rustix::fs::OFlags {
    use rustix::fs::OFlags;
    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC
}

/// Open the settings root and package directory descriptor-relative,
/// refusing a symlink at either boundary. This is the one traversal both
/// the whole-package snapshot and the single-key read share, so neither
/// can drift into following a link the other refuses.
#[cfg(unix)]
fn open_settings_package(
    root: &Path,
    mod_id: &str,
) -> Result<std::os::fd::OwnedFd, SnapshotError> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = setting_open_flags() | OFlags::DIRECTORY;
    // Rebuild the root from its components before opening: `O_NOFOLLOW`
    // only refuses a symlink in the final component, and a trailing `/`
    // or `/.` makes the kernel resolve through a symlinked root instead
    // (`alias/` and `alias/.` open the target `alias` alone refuses).
    // Components drop those aliases, so every spelling of the root gets
    // the same no-follow verdict; a real directory spelled either way
    // still opens.
    let root: PathBuf = root.components().collect();
    let root = settings_directory(open(root.as_path(), flags, Mode::empty()).map_err(Into::into))?;
    settings_directory(openat(&root, mod_id, flags, Mode::empty()).map_err(Into::into))
}

/// Open one entry of an already-open package directory without following
/// a symlink. Regular-file validation is the caller's, on the opened
/// descriptor, so a path replaced after the open cannot change the verdict.
#[cfg(unix)]
fn open_setting_entry(
    directory: &std::os::fd::OwnedFd,
    key: &OsStr,
) -> std::io::Result<fs::File> {
    use rustix::fs::{Mode, openat};
    Ok(fs::File::from(openat(
        directory,
        key,
        setting_open_flags(),
        Mode::empty(),
    )?))
}

#[cfg(unix)]
fn ensure_regular_file(file: fs::File) -> std::io::Result<fs::File> {
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "entry is not a regular file",
        ));
    }
    Ok(file)
}

#[cfg(unix)]
fn snapshot_files(
    root: &Path,
    mod_id: &str,
) -> Result<impl Iterator<Item = (OsString, std::io::Result<fs::File>)>, SnapshotError> {
    snapshot_files_with_hook(root, mod_id, |_| {})
}

#[cfg(unix)]
fn snapshot_files_with_hook(
    root: &Path,
    mod_id: &str,
    after_open: impl Fn(&str),
) -> Result<impl Iterator<Item = (OsString, std::io::Result<fs::File>)>, SnapshotError> {
    use rustix::fs::Dir;
    use std::os::unix::ffi::OsStrExt;
    let directory = open_settings_package(root, mod_id)?;
    let entries = Dir::read_from(&directory).map_err(std::io::Error::from)?;
    let names = sorted_names(entries.filter_map(|entry| {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => return Some(Err(error.into())),
        };
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            return None;
        }
        Some(Ok(OsStr::from_bytes(name.to_bytes()).to_owned()))
    }))?;
    Ok(names.into_iter().map(move |key| {
        let file = (|| {
            let file = open_setting_entry(&directory, key.as_os_str())?;
            if let Some(key) = key.to_str() {
                after_open(key);
            }
            ensure_regular_file(file)
        })();
        (key, file)
    }))
}

/// The single setting file `key` of a package, opened directly: no
/// directory enumeration, so an unrelated entry (a non-UTF-8 name, a
/// package past the enumeration budget) cannot refuse this read.
#[cfg(unix)]
fn snapshot_file(root: &Path, mod_id: &str, key: &str) -> Option<fs::File> {
    let directory = open_settings_package(root, mod_id).ok()?;
    ensure_regular_file(open_setting_entry(&directory, OsStr::new(key)).ok()?).ok()
}

/// Open the settings root and package directory as capabilities, refusing
/// a reparse point at either boundary. A root with no file name (`.`,
/// `..`, a drive root) is opened ambiently and only the package boundary
/// is no-follow, matching the Unix open of such a root; a bare relative
/// root resolves against the current directory instead of failing on an
/// empty parent.
#[cfg(windows)]
fn open_settings_package(
    root: &Path,
    mod_id: &str,
) -> Result<cap_std::fs::Dir, SnapshotError> {
    use cap_fs_ext::DirExt;
    use cap_std::fs::Dir;
    if root.as_os_str().is_empty() {
        return Err(SnapshotError::Missing);
    }
    let directory = match root.file_name() {
        Some(name) => {
            let parent = match root.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            let parent = settings_directory(Dir::open_ambient_dir(
                parent,
                cap_std::ambient_authority(),
            ))?;
            settings_directory(parent.open_dir_nofollow(name))?
        }
        None => settings_directory(Dir::open_ambient_dir(
            root,
            cap_std::ambient_authority(),
        ))?,
    };
    settings_directory(directory.open_dir_nofollow(mod_id))
}

/// Open one regular, non-reparse entry of an already-open package
/// directory, validating both the path and the opened descriptor.
#[cfg(windows)]
fn open_setting_entry(
    directory: &cap_std::fs::Dir,
    key: &OsStr,
) -> std::io::Result<fs::File> {
    use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
    use cap_std::fs::{MetadataExt, OpenOptions};
    let refuse = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "entry is not a regular file or is a reparse point",
        )
    };
    let metadata = directory.symlink_metadata(key)?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
        return Err(refuse());
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = directory.open_with(key, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
        return Err(refuse());
    }
    Ok(file.into_std())
}

#[cfg(windows)]
fn snapshot_files(
    root: &Path,
    mod_id: &str,
) -> Result<impl Iterator<Item = (OsString, std::io::Result<fs::File>)>, SnapshotError> {
    let directory = open_settings_package(root, mod_id)?;
    let names = sorted_names(directory.entries()?.map(|entry| Ok(entry?.file_name())))?;
    Ok(names.into_iter().map(move |key| {
        let file = open_setting_entry(&directory, key.as_os_str());
        (key, file)
    }))
}

/// The single setting file `key` of a package, opened directly: no
/// directory enumeration, so an unrelated entry cannot refuse this read.
#[cfg(windows)]
fn snapshot_file(root: &Path, mod_id: &str, key: &str) -> Option<fs::File> {
    let directory = open_settings_package(root, mod_id).ok()?;
    open_setting_entry(&directory, OsStr::new(key)).ok()
}

#[cfg(not(any(unix, windows)))]
fn snapshot_files(
    root: &Path,
    mod_id: &str,
) -> Result<impl Iterator<Item = (OsString, std::io::Result<fs::File>)>, SnapshotError> {
    // Fail closed on targets without descriptor-relative no-follow traversal.
    let _ = (root, mod_id);
    Err::<std::iter::Empty<(OsString, std::io::Result<fs::File>)>, _>(
        std::io::Error::from(std::io::ErrorKind::Unsupported).into(),
    )
}

#[cfg(not(any(unix, windows)))]
fn snapshot_file(root: &Path, mod_id: &str, key: &str) -> Option<fs::File> {
    // Fail closed on targets without descriptor-relative no-follow traversal.
    let _ = (root, mod_id, key);
    None
}

/// Registries and settings for hooks fired while a feature generates, on a
/// worldgen worker or the server thread, where no game is at hand. It holds no
/// game, world handle or mutable registry access, and is built once per
/// resource generation of the server.
pub struct WorldgenContext {
    snapshot: Snapshot,
}

impl WorldgenContext {
    /// Names in registry ID order, from the registry snapshot it was built over.
    pub fn registry(&self, name: &str) -> Option<Arc<[String]>> {
        self.snapshot.registry(name)
    }

    /// A loaded mod's setting captured when this context was built, with no file I/O.
    pub fn setting(&self, mod_id: &str, key: &str) -> Option<String> {
        self.snapshot.setting(mod_id, key)
    }
}

/// Read the same per-key storage as the runtime settings service. No folder is
/// created, and unrelated mod data files are not scanned or loaded eagerly.
///
/// Bedrock harmonization: this is the same trust boundary as
/// [`capture_settings`], so it fails closed the same way — `key` must be one
/// normal path component, symlinks are never followed (root, package
/// directory, or file), and the value must be UTF-8 within
/// [`MAX_SETTING_BYTES`]. The previous `directory.join(key)` read followed
/// `../` and symlinks with no size bound.
pub fn read_setting(directory: &Path, key: &str) -> Option<String> {
    if !is_single_normal_component(key) {
        return None;
    }
    let name = directory.file_name()?.to_str()?;
    let parent = match directory.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    // Open the one key directly through the shared no-follow traversal:
    // enumerating the package here would let an unrelated entry (a
    // non-UTF-8 name, a package past the enumeration budget) refuse a
    // valid key, and would open every entry sorted before it.
    let mut file = snapshot_file(parent, name, key)?;
    use std::io::Read;
    let mut bytes = Vec::new();
    file.by_ref()
        .take((MAX_SETTING_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_SETTING_BYTES {
        return None;
    }
    String::from_utf8(bytes)
        .ok()
        .map(|value| value.trim().to_owned())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn fluid_tags_publish_sorted_tags_with_source_fluid_order() {
        let inputs = LoadInputs::new(BTreeMap::new(), PathBuf::new()).with_fluid_tags(
            HashMap::from([
                (
                    "minecraft:water".to_owned(),
                    // A repeated fluid collapses to its first occurrence,
                    // as in vanilla's `LinkedHashSet` tag contents.
                    vec!["minecraft:water".to_owned(), "minecraft:water".to_owned()],
                ),
                (
                    "example:both".to_owned(),
                    vec![
                        "minecraft:lava".to_owned(),
                        "minecraft:water".to_owned(),
                        "minecraft:lava".to_owned(),
                    ],
                ),
            ]),
        );
        let tags: Vec<(&str, &[String])> = inputs
            .fluid_tags
            .iter()
            .map(|(tag, fluids)| (tag.as_str(), &fluids[..]))
            .collect();
        assert_eq!(
            tags,
            [
                (
                    "example:both",
                    &["minecraft:lava".to_owned(), "minecraft:water".to_owned()][..]
                ),
                ("minecraft:water", &["minecraft:water".to_owned()][..]),
            ]
        );
        // The recipe-pass boundary (`LoadContext::with_fluid_tags`) shares
        // the same conversion, so it deduplicates the same way.
        let load = LoadContext::new(
            DataLoadOrigin::ServerDataLoad,
            Arc::new(LoadInputs::new(BTreeMap::new(), PathBuf::new())),
            [],
        )
        .with_fluid_tags(HashMap::from([(
            "example:both".to_owned(),
            vec![
                "minecraft:water".to_owned(),
                "minecraft:lava".to_owned(),
                "minecraft:water".to_owned(),
            ],
        )]));
        assert_eq!(
            &load.fluid_tags()[0].1[..],
            &["minecraft:water".to_owned(), "minecraft:lava".to_owned()][..]
        );
    }

    #[test]
    fn fluid_tag_dedup_keeps_first_occurrence_at_and_past_the_small_path() {
        // Small tags dedup in place; larger ones take the hash path.
        // Both must publish first occurrences in source order, including
        // at the boundary between the two paths.
        let small = shared_fluid_tags(HashMap::from([(
            "example:small".to_owned(),
            vec![
                "minecraft:lava".to_owned(),
                "minecraft:water".to_owned(),
                "minecraft:lava".to_owned(),
                "example:steam".to_owned(),
                "minecraft:water".to_owned(),
            ],
        )]));
        assert_eq!(
            &small[0].1[..],
            &[
                "minecraft:lava".to_owned(),
                "minecraft:water".to_owned(),
                "example:steam".to_owned(),
            ][..]
        );
        // 29 distinct + 3 repeats is the longest small-path list (32);
        // 30 distinct + 3 repeats is the shortest hash-path list (33).
        for distinct in [29usize, 30] {
            let mut fluids: Vec<String> = (0..distinct)
                .map(|index| format!("example:fluid{index}"))
                .collect();
            // Repeats of the last, first and a middle fluid, in that
            // order, must not move or duplicate any of them.
            fluids.push(format!("example:fluid{}", distinct - 1));
            fluids.push("example:fluid0".to_owned());
            fluids.push("example:fluid17".to_owned());
            let tags = shared_fluid_tags(HashMap::from([("example:many".to_owned(), fluids)]));
            let expected: Vec<String> = (0..distinct)
                .map(|index| format!("example:fluid{index}"))
                .collect();
            assert_eq!(&tags[0].1[..], &expected[..], "distinct={distinct}");
        }
        // An all-duplicate small tag collapses to the single fluid.
        let repeated = shared_fluid_tags(HashMap::from([(
            "example:one".to_owned(),
            vec!["minecraft:water".to_owned(); 5],
        )]));
        assert_eq!(&repeated[0].1[..], &["minecraft:water".to_owned()][..]);
    }

    #[test]
    fn unsorted_settings_snapshot_is_normalized_for_lookup() {
        let settings: Arc<[(String, Arc<[(String, String)]>)]> = Arc::from([
            (
                "reader".to_owned(),
                Arc::from([
                    ("mode".to_owned(), "stale".to_owned()),
                    ("extra".to_owned(), "kept".to_owned()),
                    ("mode".to_owned(), "fresh".to_owned()),
                ]),
            ),
            (
                "absent".to_owned(),
                Arc::from([("mode".to_owned(), "hidden".to_owned())]),
            ),
            // A repeated package entry merges: its keys join the first
            // entry's instead of discarding them, later values winning.
            (
                "reader".to_owned(),
                Arc::from([
                    ("other".to_owned(), "also-kept".to_owned()),
                    ("mode".to_owned(), "final".to_owned()),
                ]),
            ),
        ]);
        let load = LoadContext::from_settings_snapshot(
            DataLoadOrigin::ServerDataLoad,
            Arc::new(LoadInputs::new(BTreeMap::new(), PathBuf::new())),
            ["reader"],
            settings,
        );
        assert_eq!(load.setting("reader", "mode").as_deref(), Some("final"));
        assert_eq!(load.setting("reader", "extra").as_deref(), Some("kept"));
        assert_eq!(
            load.setting("reader", "other").as_deref(),
            Some("also-kept")
        );
        assert_eq!(load.setting("absent", "mode"), None);
    }

    #[test]
    fn read_setting_refuses_traversal_and_oversize() {
        let root = std::env::temp_dir().join(format!(
            "velors-read-setting-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let package = root.join("reader");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("mode"), "  on\n").unwrap();
        fs::write(root.join("secret"), "outside").unwrap();
        fs::write(package.join("large"), vec![b'x'; MAX_SETTING_BYTES + 1]).unwrap();
        assert_eq!(read_setting(&package, "mode").as_deref(), Some("on"));
        assert_eq!(read_setting(&package, "../secret"), None);
        assert_eq!(read_setting(&package, "large"), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret"), package.join("linked")).unwrap();
            assert_eq!(read_setting(&package, "linked"), None);
            // An unrelated non-UTF-8 entry refuses a whole-package
            // capture, but the single-key read never scans it.
            use std::os::unix::ffi::OsStringExt;
            fs::write(package.join(OsString::from_vec(vec![0xff])), "junk").unwrap();
            assert_eq!(read_setting(&package, "mode").as_deref(), Some("on"));
            // A symlinked package directory is still refused.
            std::os::unix::fs::symlink(&package, root.join("alias")).unwrap();
            assert_eq!(read_setting(&root.join("alias"), "mode"), None);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn aliased_package_ids_and_keys_are_refused_not_normalized() {
        let root = std::env::temp_dir().join(format!(
            "velors-aliased-setting-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let package = root.join("reader");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("mode"), "on").unwrap();
        // `reader/` and `reader/.` alias the package directory; capturing
        // under either spelling would store settings no canonical lookup
        // finds, so only the exact id is admitted.
        let captured = capture_settings(&root, ["reader", "reader/", "reader/."]);
        assert_eq!(captured.keys().collect::<Vec<_>>(), ["reader"]);
        assert_eq!(captured["reader"]["mode"], "on");
        assert_eq!(read_setting(&package, "mode").as_deref(), Some("on"));
        for aliased in ["mode/", "mode/.", "./mode", "mode\0"] {
            assert_eq!(read_setting(&package, aliased), None, "{aliased:?}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_settings_root_is_refused_under_trailing_aliases() {
        let root = std::env::temp_dir().join(format!(
            "velors-root-alias-setting-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let real = root.join("real");
        fs::create_dir_all(real.join("reader")).unwrap();
        fs::write(real.join("reader").join("mode"), "on").unwrap();
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        // A trailing `/` or `/.` must not resolve through the symlinked
        // root that the bare spelling refuses.
        for aliased in [
            alias.clone(),
            PathBuf::from(format!("{}/", alias.display())),
            alias.join("."),
        ] {
            assert!(
                capture_settings(&aliased, ["reader"]).is_empty(),
                "{aliased:?}"
            );
        }
        // The same spellings of a real root still capture.
        for spelled in [
            real.clone(),
            PathBuf::from(format!("{}/", real.display())),
            real.join("."),
        ] {
            assert_eq!(
                capture_settings(&spelled, ["reader"])["reader"]["mode"],
                "on",
                "{spelled:?}"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn windows_reserved_stems_include_superscript_and_console_devices() {
        // The stem check itself is platform-independent (only its use in
        // `is_single_normal_component` is Windows-gated), so the reserved
        // spellings are pinned on every target.
        for reserved in [
            "con", "NUL.txt", "com0", "com1", "LPT0.txt", "LPT9.tar.gz", "com¹", "COM².txt",
            "lpt³", "CONIN$", "conout$.txt",
        ] {
            assert!(is_windows_reserved_stem(reserved), "{reserved:?}");
        }
        for ordinary in ["console", "com10", "lpt", "reader", ".con"] {
            assert!(!is_windows_reserved_stem(ordinary), "{ordinary:?}");
        }
    }

    #[test]
    fn with_fluid_tags_shares_the_registry_snapshot_instead_of_cloning_it() {
        let load = LoadContext::new(
            DataLoadOrigin::ServerDataLoad,
            Arc::new(LoadInputs::new(
                BTreeMap::from([
                    (
                        "item".to_owned(),
                        vec!["minecraft:stone".to_owned(), "minecraft:dirt".to_owned()],
                    ),
                    ("block".to_owned(), vec!["minecraft:stone".to_owned()]),
                ]),
                PathBuf::new(),
            )),
            [],
        );
        let tagged = load.with_fluid_tags(HashMap::from([(
            "example:both".to_owned(),
            vec![
                "minecraft:water".to_owned(),
                "minecraft:lava".to_owned(),
                "minecraft:water".to_owned(),
                "minecraft:lava".to_owned(),
            ],
        )]));
        // The recipe pass derives new inputs, but the registry snapshot is
        // the same allocation, not a cloned map of cloned names.
        assert!(Arc::ptr_eq(
            &load.snapshot.inputs.registries,
            &tagged.snapshot.inputs.registries
        ));
        assert_eq!(
            tagged.registry("item").as_deref(),
            Some(
                &[
                    "minecraft:stone".to_owned(),
                    "minecraft:dirt".to_owned()
                ][..]
            )
        );
        assert_eq!(
            &tagged.fluid_tags()[0].1[..],
            &["minecraft:water".to_owned(), "minecraft:lava".to_owned()][..]
        );
    }
}

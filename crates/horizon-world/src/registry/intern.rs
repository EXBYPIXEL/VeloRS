//! Retain numeric snapshots without retaining another copy of equal imported data.
//!
//! Horizon copy, byte-identical before the Bedrock layer below. Upstream's
//! only production caller is the client renderer's asset load
//! (`horizon-client-render` `assets.rs`, via the mod API's
//! `registry_installation_identity`); that crate and the mod/Parts host are
//! not in this tree, and velors has no mod installation identity of its
//! own, so nothing in the Bedrock server calls [`BlockRegistry::intern`]
//! yet — do not wire a synthetic caller to fake liveness. The Bedrock
//! harmonization is the identity owner at the bottom of this file: a velors
//! host loading prepared Horizon resources gets a stable, never-recycled
//! installation identity from the resources directory instead of inventing
//! a raw `usize` that could collide with another host's mod list and
//! silently share its payload and worker owners.
use super::{BlockRegistry, data::Data};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

struct Snapshot {
    data: Arc<Data>,
    installations: HashMap<usize, &'static BlockRegistry>,
}

// Mod-list identities are never recycled: the owning installation is process-lived.
// Separate mod lists never share a payload, even when their numeric rows happen to match.
static SNAPSHOTS: LazyLock<Mutex<HashMap<usize, Vec<Snapshot>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

impl BlockRegistry {
    /// Retain a registry for an immutable host installation.
    ///
    /// This is host plumbing, not a mod API. `mods` identifies the retained mod list;
    /// `parts` identifies its immutable Parts installation. Without a Parts identity,
    /// a future metadata owner is unknown, so only imported data may be shared.
    /// Worker resources and saved-state caches remain attached to each registry wrapper.
    #[doc(hidden)]
    pub fn intern(self, (mods, parts): (usize, Option<usize>)) -> &'static Self {
        let mut snapshots = SNAPSHOTS.lock().unwrap_or_else(|error| error.into_inner());
        let snapshots = snapshots.entry(mods).or_default();
        let snapshot = if let Some(index) = snapshots
            .iter()
            .position(|snapshot| *snapshot.data == *self.data)
        {
            &mut snapshots[index]
        } else {
            snapshots.push(Snapshot {
                data: self.data.clone(),
                installations: HashMap::new(),
            });
            snapshots
                .last_mut()
                .expect("just inserted registry snapshot")
        };
        if let Some(parts) = parts
            && let Some(&registry) = snapshot.installations.get(&parts)
        {
            return registry;
        }
        let mut registry = self;
        registry.data = snapshot.data.clone();
        let registry = Box::leak(Box::new(registry));
        if let Some(parts) = parts {
            snapshot.installations.insert(parts, registry);
        }
        registry
    }
}

/// Installation identities for Bedrock resource directories, allocated
/// once per directory and never recycled, like mod-list identities above.
/// Allocated above the range a host would pick by hand for
/// [`BlockRegistry::intern`], so the two identity spaces cannot collide.
static BEDROCK_IDENTITIES: LazyLock<Mutex<HashMap<PathBuf, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_BEDROCK_IDENTITY: AtomicUsize = AtomicUsize::new(1 << 32);

/// The stable installation identity of one prepared-resources directory.
/// The same directory (however spelled, symlinks resolved when it exists)
/// always answers the same identity; different directories never share
/// one, even with equal contents — separate installations stay separate,
/// exactly as separate mod lists do. Content changed in place is still
/// safe: [`BlockRegistry::intern`] only shares a payload whose numeric
/// data compares equal.
pub fn bedrock_resources_identity(resources_dir: &Path) -> usize {
    let key = std::fs::canonicalize(resources_dir)
        .unwrap_or_else(|_| resources_dir.to_path_buf());
    let mut identities = BEDROCK_IDENTITIES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    *identities
        .entry(key)
        .or_insert_with(|| NEXT_BEDROCK_IDENTITY.fetch_add(1, Ordering::Relaxed))
}

impl BlockRegistry {
    /// Retain a registry loaded from a Bedrock host's prepared Horizon
    /// resources directory. There is no Parts installation on this side,
    /// so the wrapper (worker resource, saved-state cache) is never
    /// shared; only an equal numeric payload from an earlier load of the
    /// same directory is retained instead of copied.
    #[doc(hidden)]
    pub fn intern_bedrock_resources(self, resources_dir: &Path) -> &'static Self {
        self.intern((bedrock_resources_identity(resources_dir), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockStateId;

    fn registry(default: u32, reversed: bool) -> BlockRegistry {
        let states = if reversed {
            r#"[["",false,false,"",{"id":"test:lamp","properties":{"lit":"true"}}],["",false,false,"",{"id":"test:lamp","properties":{"lit":"false"}}]]"#
        } else {
            r#"[["",false,false,"",{"id":"test:lamp","properties":{"lit":"false"}}],["",false,false,"",{"id":"test:lamp","properties":{"lit":"true"}}]]"#
        };
        BlockRegistry::from_facts_json(
            format!(r#"{{"defaults":{{"test:lamp":{default}}},"states":{states}}}"#).as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn same_installation_reuses_wrapper_but_new_epoch_only_shares_data() {
        let first = registry(0, false).intern((101, Some(1)));
        assert!(first.mod_worker_resource.set(Arc::new(42_u32)).is_ok());
        let same = registry(0, false).intern((101, Some(1)));
        assert!(std::ptr::eq(first, same));
        assert_eq!(
            same.mod_worker_resource
                .get()
                .unwrap()
                .downcast_ref::<u32>(),
            Some(&42)
        );
        let next = registry(0, false).intern((101, Some(2)));
        assert!(!std::ptr::eq(first, next));
        assert!(Arc::ptr_eq(&first.data, &next.data));
        assert!(next.mod_worker_resource.get().is_none());
    }

    #[test]
    fn different_mods_order_and_defaults_keep_distinct_payloads() {
        let first = registry(0, false).intern((102, Some(1)));
        let other_mods = registry(0, false).intern((103, Some(1)));
        let reordered = registry(1, true).intern((102, Some(1)));
        let defaults = registry(1, false).intern((102, Some(1)));
        for other in [other_mods, reordered, defaults] {
            assert!(!std::ptr::eq(first, other));
            assert!(!Arc::ptr_eq(&first.data, &other.data));
        }
        assert_eq!(first.default_state("test:lamp"), Some(BlockStateId(0)));
        assert_eq!(defaults.default_state("test:lamp"), Some(BlockStateId(1)));
        assert_eq!(
            first
                .state(BlockStateId(0))
                .unwrap()
                .properties
                .get("lit")
                .unwrap(),
            "false"
        );
        assert_eq!(
            reordered
                .state(BlockStateId(0))
                .unwrap()
                .properties
                .get("lit")
                .unwrap(),
            "true"
        );
    }

    #[test]
    fn bedrock_resources_identity_is_stable_distinct_and_shares_only_data() {
        let dir_a = Path::new("/velors-intern-test-resources-a");
        let dir_b = Path::new("/velors-intern-test-resources-b");
        assert_eq!(
            bedrock_resources_identity(dir_a),
            bedrock_resources_identity(dir_a)
        );
        assert_ne!(
            bedrock_resources_identity(dir_a),
            bedrock_resources_identity(dir_b)
        );
        assert!(bedrock_resources_identity(dir_a) >= 1 << 32);
        let first = registry(0, false).intern_bedrock_resources(dir_a);
        let reload = registry(0, false).intern_bedrock_resources(dir_a);
        assert!(!std::ptr::eq(first, reload));
        assert!(Arc::ptr_eq(&first.data, &reload.data));
        let other_dir = registry(0, false).intern_bedrock_resources(dir_b);
        assert!(!Arc::ptr_eq(&first.data, &other_dir.data));
        // Content changed in place: a different payload is never shared.
        let changed = registry(1, false).intern_bedrock_resources(dir_a);
        assert!(!Arc::ptr_eq(&first.data, &changed.data));
        assert_eq!(changed.default_state("test:lamp"), Some(BlockStateId(1)));
    }

    #[test]
    fn unknown_installations_never_share_worker_owners() {
        let first = registry(0, false).intern((104, None));
        let next = registry(0, false).intern((104, None));
        assert!(!std::ptr::eq(first, next));
        assert!(Arc::ptr_eq(&first.data, &next.data));
    }
}

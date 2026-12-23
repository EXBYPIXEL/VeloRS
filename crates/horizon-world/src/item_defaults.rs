//! A shared snapshot of the item defaults loaded after registries freeze.
//! Native changes are applied by the owning load, never by metadata readers.
//!
//! Wiring audit (grep over `src/` + `crates/`, excluding this file,
//! 2026-12-17): the one production caller is
//! `ItemDefaults::from_prototypes`, reached from the root crate's
//! Bedrock catalog builder (`src/items.rs`
//! `build_bedrock_item_catalog_with_audit` via the `item_catalog()`
//! OnceLock) through horizon-items'
//! `Items::bind_catalog_component_defaults`, whose converted
//! `component_defaults` ingredient predicates and `clean_stack` read.
//! `read`/`shared` have no production caller — only cross-crate tests
//! construct snapshots with them, so they stay `pub` for those tests
//! and are not claimed production-live. `ItemData` has no caller at
//! all and is `pub(crate)` until an integrator wires the owning load.

use crate::native_load_context::LoadContext;
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

/// An immutable default-component snapshot. Kept only while a resource load
/// holds it: a later load reads the files and applies native hooks afresh.
pub(crate) type Defaults = BTreeMap<String, Value>;
static SHARED: Mutex<Vec<(PathBuf, Weak<ItemDefaults>)>> = Mutex::new(Vec::new());

/// A resource load already reading `items.json` for a root. Several
/// startup tables ask for defaults in parallel; without this gate they
/// can all miss `SHARED` and reread the same export. This is the codec
/// snapshot only: native hooks fire in the owning load (`apply_native`),
/// not here.
struct InFlight {
    result: Mutex<Option<Result<Arc<ItemDefaults>, (io::ErrorKind, String)>>>,
    ready: Condvar,
}
static IN_FLIGHT: OnceLock<Mutex<std::collections::HashMap<PathBuf, Arc<InFlight>>>> =
    OnceLock::new();

fn in_flight() -> &'static Mutex<std::collections::HashMap<PathBuf, Arc<InFlight>>> {
    IN_FLIGHT.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Retires a leader's flight if the leader leaves without publishing —
/// above all when `read` panics and unwinds past `shared`. Without
/// this, the flight stays in the map with no result forever: every
/// waiter blocks on the condvar and every later caller for the root
/// joins the same dead flight instead of retrying the load. Dropping
/// an armed guard publishes an error and removes the flight, so
/// waiters wake with a failure and the next caller starts a fresh
/// read. The leader disarms it once it has published itself.
struct FlightGuard<'a> {
    flight: &'a Arc<InFlight>,
    key: &'a Path,
    armed: bool,
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            publish(
                self.flight,
                self.key,
                &Err((
                    io::ErrorKind::Interrupted,
                    "item defaults load did not complete".to_owned(),
                )),
            );
        }
    }
}

/// Share parsed defaults with the other tables built during this load. Callers
/// that need a fresh read regardless of other loads can still use [`read`].
pub fn shared(root: &Path) -> io::Result<Arc<ItemDefaults>> {
    // Key both caches by the canonical root: the same directory reached
    // through a different spelling (`root/nested/..`, a symlink, a
    // relative vs absolute path) is the same load, and keying by the raw
    // path would let it miss `SHARED`, join no flight, and reread the
    // export into a second, divergent snapshot. A root that cannot be
    // canonicalised (it does not exist) keeps its raw spelling; its
    // `read` below fails the same way it did before.
    let key = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let held = || {
        SHARED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(path, _)| path == &key)
            .and_then(|(_, value)| value.upgrade())
    };
    if let Some(value) = held() {
        return Ok(value);
    }

    let (flight, leader) = {
        let mut flights = in_flight().lock().unwrap_or_else(|e| e.into_inner());
        // A leader may have published and dropped its flight between the
        // unlocked `held()` check above and this lock; recheck before
        // starting a second read of the same root.
        if let Some(value) = held() {
            return Ok(value);
        }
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
            .expect("item defaults flight result")
            .map_err(|(kind, message)| io::Error::new(kind, message));
    }

    // Armed before the read: a panic in `read` (or anywhere below
    // before `publish`) must still retire this flight for the waiters.
    let mut guard = FlightGuard {
        flight: &flight,
        key: &key,
        armed: true,
    };
    // The read runs without either cache lock held.
    let result = read(root)
        .map(Arc::new)
        .map_err(|e| (e.kind(), e.to_string()));
    if let Ok(value) = &result {
        let mut cache = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(other) = cache
            .iter()
            .find(|(path, _)| path == &key)
            .and_then(|(_, v)| v.upgrade())
        {
            drop(cache);
            let result = Ok(other);
            publish(&flight, &key, &result);
            guard.armed = false;
            return result.map_err(|(kind, message)| io::Error::new(kind, message));
        }
        cache.retain(|(_, value)| value.strong_count() > 0);
        cache.push((key.clone(), Arc::downgrade(value)));
    }
    publish(&flight, &key, &result);
    guard.armed = false;
    result.map_err(|(kind, message)| io::Error::new(kind, message))
}

/// Publish a flight's result and retire the flight under the flight-map
/// lock, so a caller arriving mid-publish either joins this flight and
/// gets its result or finds the snapshot in `SHARED` — never a stale
/// flight whose holders have all dropped, and never a duplicate read.
fn publish(
    flight: &InFlight,
    root: &Path,
    result: &Result<Arc<ItemDefaults>, (io::ErrorKind, String)>,
) {
    let mut flights = in_flight().lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut published = flight.result.lock().unwrap_or_else(|e| e.into_inner());
        // First result wins: if this publish itself panics after
        // setting the result, the leader's `FlightGuard` republishes
        // an error on unwind, and waiters that already woke with the
        // real result must not disagree with ones still waking.
        if published.is_none() {
            *published = Some(result.clone());
        }
    }
    flight.ready.notify_all();
    flights.remove(root);
    // Prune dead roots on every completed load, including failed ones,
    // so `SHARED` does not grow one stale weak per root ever read.
    SHARED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, value)| value.strong_count() > 0);
}

/// The largest stack size a native mod may set: `ItemStack.count` is a `u32`,
/// but the count is a VarInt on the wire and is saved as an `int`, so a
/// larger one would turn negative (and lose its item) on the way out.
const MAX_STACK_SIZE: i64 = MAX_INT_COMPONENT;
/// The same `int` ceiling for the other plain-int components below.
const MAX_INT_COMPONENT: i64 = i32::MAX as i64;

/// Vanilla's `ExtraCodecs.intRange(1, 99)` on a data pack's own value.
const VANILLA_MAX_STACK_SIZE: i64 = 99;
const STACK_SIZE: &str = "minecraft:max_stack_size";
/// Vanilla's other plain-int default components: `MAX_DAMAGE` is
/// `ExtraCodecs.POSITIVE_INT` and `DAMAGE` is
/// `ExtraCodecs.NON_NEGATIVE_INT`, both bounded by the `int` the
/// component is saved and sent as. A declared `max_damage` of 0 is
/// the catalog projection's loader default and keeps its presence
/// (the binder binds it deliberately), so the floor here is 0, not
/// the codec's 1: what must not publish is a value no codec could
/// have produced at all — negative, fractional, non-numeric, or
/// past `i32::MAX`, which the JSON-to-compound conversion would
/// otherwise carry into the defaults as a long/string tag that
/// `clean_stack` and ingredient predicates then compare stacks
/// against.
const MAX_DAMAGE: &str = "minecraft:max_damage";
const DAMAGE: &str = "minecraft:damage";

/// `value` as an integer in `min..=max`, or None when it is not an
/// integer: the shared shape of the plain-int components above.
/// Vanilla's codecs are `intRange`-family, so a fractional value is
/// invalid data, not a value to truncate toward a different limit.
fn bounded_int(value: &Value, min: i64, max: i64) -> Option<i64> {
    if let Some(n) = value.as_i64() {
        return Some(n.clamp(min, max));
    }
    if let Some(n) = value.as_u64() {
        return Some((n.min(max as u64)) as i64);
    }
    value
        .as_f64()
        .filter(|n| n.is_finite() && n.fract() == 0.0)
        .map(|n| (n as i64).clamp(min, max))
}

// Root-keyed caches must also distinguish two snapshots of the same files.
fn next_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Hook point for NeoForge's `ModifyDefaultComponentsEvent`: asked once per
/// item after registries freeze. Metadata readers share the resulting snapshot;
/// a datapack reload does not replay this event.
#[inline(never)]
pub fn native_modify_default_components(
    context: &LoadContext,
    item: &str,
    components: &mut Map<String, Value>,
) {
    crate::native_load_hooks::modify_default_components(context, item, components);
}

/// One owning load's published defaults and metadata, shared across loader workers.
/// No caller yet (see the module audit): kept `pub(crate)` for the
/// integrator that wires the owning load, not claimed live.
#[allow(dead_code)]
pub(crate) struct ItemData {
    root: PathBuf,
    context: LoadContext,
    defaults: ItemDefaults,
    description_ids: BTreeMap<String, String>,
}

#[allow(dead_code)]
impl ItemData {
    pub(crate) fn load(root: &Path, context: LoadContext) -> io::Result<Self> {
        let mut defaults = read(root)?;
        // The prepared report seeds ITEM_NAME from Item.getDescriptionId. Keep that
        // identity separate from prototype edits, which can replace or remove ITEM_NAME.
        let description_ids = defaults
            .entries()
            .iter()
            .filter_map(|(item, components)| {
                let key = components
                    .get("minecraft:item_name")?
                    .get("translate")?
                    .as_str()?;
                Some((item.clone(), key.to_owned()))
            })
            .collect();
        defaults.apply_native(&context);
        Ok(Self {
            root: root.to_owned(),
            context,
            defaults,
            description_ids,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn defaults(&self) -> &ItemDefaults {
        &self.defaults
    }

    /// The item's untranslated identity from the unmodified item report.
    pub(crate) fn description_id(&self, item: &str) -> Option<&str> {
        self.description_ids.get(item).map(String::as_str)
    }

    pub(crate) fn context(&self) -> &LoadContext {
        &self.context
    }

    /// Renderers borrow the post-hook JSON itself. Validate at the same
    /// boundary as before, including for a server without model definitions.
    pub(crate) fn prototypes(&self) -> io::Result<&Arc<Defaults>> {
        for (id, value) in self.defaults.entries() {
            if !value.is_object() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{id}: component prototype is not an object"),
                ));
            }
        }
        Ok(&self.defaults.entries)
    }
}

/// One resource generation's default components. The owning loader applies
/// native changes before publishing this; consumers only borrow its entries.
pub struct ItemDefaults {
    entries: Arc<Defaults>,
    generation: u64,
    /// The registration-time event has fired for this snapshot. It is
    /// asked once per item and never replayed, so a second
    /// `apply_native` must not re-run hooks over already-modified
    /// components (a hook that appends or increments would apply twice).
    native_applied: bool,
}

impl ItemDefaults {
    /// Publish prototypes projected by a Bedrock catalog, where no
    /// Horizon `items.json` export ships to [`read`]. This is the same
    /// snapshot boundary as the file codec: entries are owned in
    /// deterministic item-id order, each generation is distinct, and a
    /// projected stack size is kept to vanilla's `1..=99` instead of
    /// letting the catalog binder maintain a second defaults snapshot.
    pub fn from_prototypes(prototypes: impl IntoIterator<Item = (String, Value)>) -> Self {
        Self::from_entries(prototypes.into_iter().collect())
    }

    fn from_entries(mut entries: Defaults) -> Self {
        for components in entries.values_mut() {
            let Some(components) = components.as_object_mut() else {
                continue;
            };
            // The same boundary `apply_native` enforces for hooks: a
            // numeric value is kept to vanilla's range, and a value
            // that is not an integer at all (a string, bool, null,
            // fraction or object in a pack export or a projected
            // prototype) is dropped rather than published, where it
            // would land in the defaults as a non-int tag no stack's
            // component can ever equal. Absence is the readers'
            // vanilla default, as for an unset component.
            for (key, min, max) in [
                (STACK_SIZE, 1, VANILLA_MAX_STACK_SIZE),
                (MAX_DAMAGE, 0, MAX_INT_COMPONENT),
                (DAMAGE, 0, MAX_INT_COMPONENT),
            ] {
                // Most entries already carry the canonical integer:
                // leave those untouched instead of allocating a fresh
                // key string and re-inserting the same value for every
                // item in the catalog. A float spelling of an integer
                // (`16.0`) has no `as_i64`, so it still normalises to
                // the integer tag readers compare against.
                let bounded = components
                    .get(key)
                    .map(|value| (bounded_int(value, min, max), value.as_i64()));
                match bounded {
                    Some((Some(size), canonical)) if canonical != Some(size) => {
                        components.insert(key.into(), size.into());
                    }
                    Some((None, _)) => {
                        components.remove(key);
                    }
                    _ => {}
                }
            }
        }
        Self {
            entries: Arc::new(entries),
            generation: next_generation(),
            native_applied: false,
        }
    }

    pub fn entries(&self) -> &BTreeMap<String, Value> {
        &self.entries
    }

    /// Identity for caches of metadata derived from this snapshot.
    /// No caller outside this module's tests yet, so `pub(crate)`.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Apply the registration-time event before the snapshot is shared.
    /// Fires once per snapshot: a repeat call is a no-op rather than a
    /// replay over components the hooks already modified.
    pub(crate) fn apply_native(&mut self, context: &LoadContext) {
        if self.native_applied {
            return;
        }
        // Mark before firing: if a hook panics part-way, the entries are
        // already partially modified, so a retry must not replay the
        // event over the items that were reached.
        self.native_applied = true;
        for (item, components) in Arc::make_mut(&mut self.entries) {
            let Value::Object(components) = components else {
                continue;
            };
            let pack: Vec<(&str, i64, Option<Value>)> = [
                (STACK_SIZE, 1),
                (MAX_DAMAGE, 0),
                (DAMAGE, 0),
            ]
            .into_iter()
            .map(|(key, min)| (key, min, components.get(key).cloned()))
            .collect();
            native_modify_default_components(context, item, components);
            // Hooks bypass the codec. Preserve removal, bound numeric
            // values to the wire/save range, and keep the pack value
            // for a non-integer.
            for (key, min, pack) in pack {
                match components.get(key).cloned() {
                    None => {}
                    Some(size) => match bounded_int(&size, min, MAX_INT_COMPONENT) {
                        Some(size) => {
                            components.insert(key.into(), size.into());
                        }
                        None => match pack {
                            Some(pack) => {
                                components.insert(key.into(), pack);
                            }
                            None => {
                                components.remove(key);
                            }
                        },
                    },
                }
            }
        }
        self.generation = next_generation();
    }
}

/// Decode a default-component report, keeping a data pack's stack sizes in
/// vanilla's `1..=99`. This is a codec, not a native firing boundary: the owning
/// loader calls `apply_native` once, then publishes the immutable snapshot.
pub fn read(root: &Path) -> io::Result<ItemDefaults> {
    let entries: Defaults = serde_json::from_slice(&fs::read(root.join("items.json"))?)?;
    Ok(ItemDefaults::from_entries(entries))
}

#[cfg(test)]
mod tests {
    use std::fs;

    #[test]
    fn a_load_shares_one_snapshot_and_the_next_load_reads_changes() {
        let root =
            std::env::temp_dir().join(format!("horizon-default-snapshot-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let write = |size| {
            fs::write(
                root.join("items.json"),
                format!(r#"{{"test:item":{{"minecraft:max_stack_size":{size}}}}}"#),
            )
            .unwrap()
        };
        write(16);
        let first = super::shared(&root).unwrap();
        write(64);
        let second = super::shared(&root).unwrap();
        assert_eq!(
            second.entries()["test:item"]["minecraft:max_stack_size"],
            16
        );
        // Explicit fresh reads remain available even while a load owns its snapshot.
        assert_eq!(
            super::read(&root).unwrap().entries()["test:item"]["minecraft:max_stack_size"],
            64
        );
        drop((first, second));
        let next = super::shared(&root).unwrap();
        assert_eq!(next.entries()["test:item"]["minecraft:max_stack_size"], 64);
        drop(next);
        fs::write(root.join("items.json"), "broken").unwrap();
        assert!(super::shared(&root).is_err());
        write(2);
        assert_eq!(
            super::shared(&root).unwrap().entries()["test:item"]["minecraft:max_stack_size"],
            2
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// A data pack's stack size is kept to vanilla's 1..=99, so stack
    /// arithmetic never sees a 0, and a mod may raise it above 99 (up to the
    /// count the wire and the save carry). A size that is not a number is
    /// dropped, not published as a non-int tag.
    #[test]
    fn data_pack_sizes_stay_in_vanilla_range() {
        let root = std::env::temp_dir().join(format!("horizon-stack-sizes-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let items = r#"{"a:none": {"minecraft:max_stack_size": 0},
            "a:less": {"minecraft:max_stack_size": -5},
            "a:many": {"minecraft:max_stack_size": 500},
            "a:some": {"minecraft:max_stack_size": 16}, "a:unset": {},
            "a:string": {"minecraft:max_stack_size": "16"},
            "a:null": {"minecraft:max_stack_size": null},
            "a:bool": {"minecraft:max_stack_size": true}}"#;
        fs::write(root.join("items.json"), items).unwrap();
        let items = super::read(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        let size = |id: &str| items.entries()[id].get("minecraft:max_stack_size").cloned();
        assert_eq!(
            [
                "a:none", "a:less", "a:many", "a:some", "a:unset", "a:string", "a:null", "a:bool"
            ]
            .map(size),
            [
                Some(1.into()),
                Some(1.into()),
                Some(99.into()),
                Some(16.into()),
                None,
                None,
                None,
                None
            ]
        );
    }

    /// Bedrock catalog prototypes enter through the same snapshot owner
    /// as a Horizon export, including stack-size sanitisation.
    #[test]
    fn catalog_prototypes_share_the_snapshot_boundary() {
        let defaults = super::ItemDefaults::from_prototypes([
            (
                "minecraft:bread".into(),
                serde_json::json!({"minecraft:max_stack_size": 500}),
            ),
            (
                "minecraft:air".into(),
                serde_json::json!({"minecraft:max_stack_size": 0}),
            ),
            (
                "minecraft:stone".into(),
                serde_json::json!({"minecraft:max_stack_size": "64"}),
            ),
            (
                "minecraft:egg".into(),
                serde_json::json!({"minecraft:max_stack_size": 16.9}),
            ),
            ("minecraft:broken".into(), serde_json::json!(7)),
        ]);
        assert_eq!(
            defaults.entries().keys().collect::<Vec<_>>(),
            [
                "minecraft:air",
                "minecraft:bread",
                "minecraft:broken",
                "minecraft:egg",
                "minecraft:stone"
            ]
        );
        // A projected size that is not a number is dropped at the same
        // boundary, so the bound defaults carry no non-int size tag.
        assert_eq!(
            defaults.entries()["minecraft:stone"].get("minecraft:max_stack_size"),
            None
        );
        // A fractional size is invalid intRange data, dropped rather
        // than truncated to a stack limit nobody declared.
        assert_eq!(
            defaults.entries()["minecraft:egg"].get("minecraft:max_stack_size"),
            None
        );
        // A non-object prototype is preserved, not silently dropped:
        // the downstream converter rejects it with the item id.
        assert_eq!(defaults.entries()["minecraft:broken"], 7);
        assert_eq!(
            defaults.entries()["minecraft:air"]["minecraft:max_stack_size"],
            1
        );
        assert_eq!(
            defaults.entries()["minecraft:bread"]["minecraft:max_stack_size"],
            99
        );
        assert_ne!(
            defaults.generation(),
            super::ItemDefaults::from_prototypes([]).generation()
        );
    }

    /// The durability ints enter through the same boundary as the
    /// stack size: numeric values are kept to the `int` range a
    /// vanilla codec produces, a declared `max_damage` of 0 keeps
    /// its presence, and a non-integer is dropped rather than
    /// published as a tag no stack can equal.
    #[test]
    fn durability_components_stay_in_vanilla_range() {
        let defaults = super::ItemDefaults::from_prototypes([
            (
                "a:neg".into(),
                serde_json::json!({"minecraft:max_damage": -5, "minecraft:damage": -3}),
            ),
            (
                "a:huge".into(),
                serde_json::json!({"minecraft:max_damage": 5_000_000_000u64}),
            ),
            (
                "a:junk".into(),
                serde_json::json!({"minecraft:max_damage": "250", "minecraft:damage": 1.5}),
            ),
            (
                "a:ok".into(),
                serde_json::json!({"minecraft:max_damage": 250, "minecraft:damage": 7}),
            ),
            (
                "a:zero".into(),
                serde_json::json!({"minecraft:max_damage": 0}),
            ),
        ]);
        let get = |id: &str, key: &str| defaults.entries()[id].get(key).cloned();
        assert_eq!(get("a:neg", "minecraft:max_damage"), Some(0.into()));
        assert_eq!(get("a:neg", "minecraft:damage"), Some(0.into()));
        assert_eq!(
            get("a:huge", "minecraft:max_damage"),
            Some(super::MAX_INT_COMPONENT.into())
        );
        assert_eq!(get("a:junk", "minecraft:max_damage"), None);
        assert_eq!(get("a:junk", "minecraft:damage"), None);
        assert_eq!(get("a:ok", "minecraft:max_damage"), Some(250.into()));
        assert_eq!(get("a:ok", "minecraft:damage"), Some(7.into()));
        assert_eq!(get("a:zero", "minecraft:max_damage"), Some(0.into()));
    }

    /// Already-canonical integers survive the boundary unchanged,
    /// while a float spelling of an integer still normalises to the
    /// integer value (the untouched-entry fast path must not publish
    /// the float tag).
    #[test]
    fn canonical_ints_pass_and_float_ints_normalise() {
        let defaults = super::ItemDefaults::from_prototypes([
            (
                "a:canonical".into(),
                serde_json::json!({"minecraft:max_stack_size": 16, "minecraft:max_damage": 250}),
            ),
            (
                "a:float".into(),
                serde_json::json!({"minecraft:max_stack_size": 16.0, "minecraft:damage": 7.0}),
            ),
        ]);
        let get = |id: &str, key: &str| defaults.entries()[id].get(key).cloned();
        assert_eq!(get("a:canonical", "minecraft:max_stack_size"), Some(16.into()));
        assert_eq!(get("a:canonical", "minecraft:max_damage"), Some(250.into()));
        assert_eq!(get("a:float", "minecraft:max_stack_size"), Some(16.into()));
        assert_eq!(get("a:float", "minecraft:damage"), Some(7.into()));
        assert!(defaults.entries()["a:float"]["minecraft:max_stack_size"].is_i64());
        assert!(defaults.entries()["a:float"]["minecraft:damage"].is_i64());
    }

    /// Concurrent first loads of one root share the leader's snapshot:
    /// every caller gets the same `Arc`, not one read per thread.
    #[test]
    fn concurrent_shared_loads_get_one_snapshot() {
        let root =
            std::env::temp_dir().join(format!("horizon-default-race-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("items.json"),
            r#"{"test:item":{"minecraft:max_stack_size":16}}"#,
        )
        .unwrap();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let root = root.clone();
                std::thread::spawn(move || super::shared(&root).unwrap())
            })
            .collect();
        let snapshots: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert!(
            snapshots
                .iter()
                .all(|s| std::sync::Arc::ptr_eq(s, &snapshots[0]))
        );
        drop(snapshots);
        fs::remove_dir_all(root).unwrap();
    }

    /// The same root reached through a different path spelling is the
    /// same load: it shares the held snapshot instead of missing the
    /// cache and rereading a changed export into a second snapshot.
    #[test]
    fn shared_load_keys_on_the_canonical_root() {
        let root =
            std::env::temp_dir().join(format!("horizon-default-alias-{}", std::process::id()));
        fs::create_dir_all(root.join("nested")).unwrap();
        let write = |size| {
            fs::write(
                root.join("items.json"),
                format!(r#"{{"test:item":{{"minecraft:max_stack_size":{size}}}}}"#),
            )
            .unwrap()
        };
        write(16);
        let first = super::shared(&root).unwrap();
        write(64);
        let aliased = super::shared(&root.join("nested").join("..")).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &aliased));
        assert_eq!(
            aliased.entries()["test:item"]["minecraft:max_stack_size"],
            16
        );
        drop((first, aliased));
        fs::remove_dir_all(root).unwrap();
    }

    /// A mod's own size is kept to 1..=i32::MAX, a value that is not a number
    /// leaves the data pack's, and a removed component stays removed.
    #[test]
    fn mod_sizes_are_sanitised() {
        crate::native_load_hooks::testing::install();
        let root = std::env::temp_dir().join(format!("horizon-mod-sizes-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let items = r#"{"a:raised": {"minecraft:max_stack_size": 64},
            "a:zero": {"minecraft:max_stack_size": 16},
            "a:huge": {"minecraft:max_stack_size": 64},
            "a:string": {"minecraft:max_stack_size": 16},
            "a:removed": {"minecraft:max_stack_size": 64}}"#;
        fs::write(root.join("items.json"), items).unwrap();
        let inputs =
            crate::native_load_context::LoadInputs::new(Default::default(), root.join("settings"));
        let context = crate::native_load_context::LoadContext::new(
            crate::native_load_context::DataLoadOrigin::ServerDataLoad,
            std::sync::Arc::new(inputs),
            [],
        );
        let mut items = super::read(&root).unwrap();
        items.apply_native(&context);
        fs::remove_dir_all(&root).unwrap();
        let size = |id: &str| items.entries()[id].get("minecraft:max_stack_size").cloned();
        assert_eq!(
            ["a:raised", "a:zero", "a:huge", "a:string", "a:removed"].map(size),
            [
                Some(500.into()),
                Some(1.into()),
                Some(super::MAX_STACK_SIZE.into()),
                Some(16.into()),
                None
            ]
        );
    }

    /// The registration-time event fires once per snapshot: a second
    /// `apply_native` neither replays the hooks over the components
    /// they already modified nor bumps the generation that keys
    /// caches of metadata derived from this snapshot.
    #[test]
    fn native_event_fires_once_per_snapshot() {
        crate::native_load_hooks::testing::install();
        let inputs = crate::native_load_context::LoadInputs::new(
            Default::default(),
            std::env::temp_dir().join(format!("horizon-native-once-{}", std::process::id())),
        );
        let context = crate::native_load_context::LoadContext::new(
            crate::native_load_context::DataLoadOrigin::ServerDataLoad,
            std::sync::Arc::new(inputs),
            [],
        );
        let mut items = super::ItemDefaults::from_prototypes([(
            "a:raised".into(),
            serde_json::json!({"minecraft:max_stack_size": 64}),
        )]);
        items.apply_native(&context);
        assert_eq!(
            items.entries()["a:raised"]["minecraft:max_stack_size"],
            500
        );
        let entries_after_first = items.entries().clone();
        let generation_after_first = items.generation();
        items.apply_native(&context);
        assert_eq!(items.entries(), &entries_after_first);
        assert_eq!(items.generation(), generation_after_first);
    }

    /// A leader that leaves without publishing (its `read` panicked)
    /// must not poison the root: the armed guard wakes waiters with
    /// an error and retires the flight so the next caller retries,
    /// while a disarmed guard (the leader published itself) leaves
    /// the flight exactly as it found it.
    #[test]
    fn an_unpublished_flight_is_retired_by_its_guard() {
        let make_flight = |suffix: &str| {
            let key = std::env::temp_dir()
                .join(format!("horizon-flight-guard-{}-{suffix}", std::process::id()));
            let flight = std::sync::Arc::new(super::InFlight {
                result: std::sync::Mutex::new(None),
                ready: std::sync::Condvar::new(),
            });
            super::in_flight()
                .lock()
                .unwrap()
                .insert(key.clone(), flight.clone());
            (key, flight)
        };

        let (key, flight) = make_flight("armed");
        drop(super::FlightGuard {
            flight: &flight,
            key: &key,
            armed: true,
        });
        assert!(matches!(
            flight.result.lock().unwrap().clone(),
            Some(Err((std::io::ErrorKind::Interrupted, _)))
        ));
        assert!(!super::in_flight().lock().unwrap().contains_key(&key));

        let (key, flight) = make_flight("disarmed");
        drop(super::FlightGuard {
            flight: &flight,
            key: &key,
            armed: false,
        });
        assert!(flight.result.lock().unwrap().is_none());
        assert!(super::in_flight().lock().unwrap().contains_key(&key));
        super::in_flight().lock().unwrap().remove(&key);
    }
}

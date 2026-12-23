//! Runtime block-state IDs imported from a version-pinned registry data export.
//! This supplies identities and default properties, not block behavior.
//!
//! Horizon copy, harmonized to Bedrock at the saved-entry boundary: the
//! registry itself stays Horizon's Java-shaped state table, while
//! [`BlockRegistry::tolerant_state_id_from_nbt`] also reads the legacy
//! `{Name, Properties}` spelling and Bedrock's `{name, states, version}`
//! palette entry, whose state values are typed (bool/int/string) instead of
//! Horizon's all-string properties.
mod data;
mod facts;
mod intern;
mod json;
pub(crate) mod snapshot;
use horizon_core::fast_hash::FxHashMap;
pub use json::BlockStateJsonCodec;
pub(crate) use json::java_integer;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    sync::{
        RwLock,
        atomic::{AtomicUsize, Ordering},
    },
};
use {
    crate::{DATA_VERSION, chunk::BlockState, compression::invalid},
    horizon_core::nbt::Tag,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockStateId(pub u32);

pub struct BlockRegistry {
    /// Game-owned, immutable mod worker metadata for this numeric registry snapshot.
    /// Filled at resource resolution before any worker can use it; never shared across registries.
    pub mod_worker_resource: std::sync::OnceLock<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    /// Game-owned: per block state, the index of the installed code mod whose content it is
    /// (`u16::MAX`: none). Set once from this registry's own mod list, before its world ticks.
    pub code_block_owners: std::sync::OnceLock<Box<[u16]>>,
    /// Optional higher-layer template data transform, frozen before placement workers start.
    pub structure_block_entity_transform: std::sync::OnceLock<
        std::sync::Arc<
            dyn crate::worldgen::structure::block_entity_transform::BlockEntityTransform,
        >,
    >,
    data: std::sync::Arc<data::Data>,
    /// Saved palette entries by the NBT they came from ([`Self::saved_state_id`]).
    /// A saved area repeats the same dozen states in every section of every
    /// column; this outlives one column, unlike the cache it replaces.
    saved_states: RwLock<FxHashMap<Tag, Option<BlockStateId>>>,
}
// Bound retained cache entries across all live registries, even registries
// leaked by asset loading: a leaked registry never drops, so its slots stay
// taken and the bound still holds. A registry that does drop returns its
// slots (see the `Drop` impl below); without that, the first 8192 distinct
// entries of the process lifetime would fill the bound forever and every
// later registry (a reload, the next world) would silently lose the cache.
static SAVED_STATE_SLOTS: AtomicUsize = AtomicUsize::new(0);
const SAVED_STATE_SLOT_LIMIT: usize = 8192;

fn reserve_saved_state_slot() -> bool {
    let mut count = SAVED_STATE_SLOTS.load(Ordering::Relaxed);
    while count < SAVED_STATE_SLOT_LIMIT {
        match SAVED_STATE_SLOTS.compare_exchange_weak(
            count,
            count + 1,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return true,
            Err(actual) => count = actual,
        }
    }
    false
}

impl Drop for BlockRegistry {
    fn drop(&mut self) {
        // Every retained entry reserved exactly one slot and entries are
        // never removed, so the cache length is this registry's share of
        // the bound. Saturating, so a miscount can never wrap the counter
        // and silently lift the bound for everyone else.
        let retained = self
            .saved_states
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .len();
        if retained > 0 {
            let _ = SAVED_STATE_SLOTS.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                Some(count.saturating_sub(retained))
            });
        }
    }
}

/// The saved-entry spellings this registry reads, in precedence order for
/// the name (legacy `Name` first, as the old entity-NBT reader had it, then
/// Bedrock `name`, then Horizon's `id`) and weakest-to-strongest for the
/// property compound, so a later valid value wins in tolerant resolution.
const SAVED_NAME_KEYS: [&str; 3] = ["Name", "name", "id"];
const SAVED_PROPERTY_KEYS: [&str; 3] = ["Properties", "states", "properties"];

fn saved_key_is(key: &horizon_core::nbt::JavaString, name: &str) -> bool {
    key.0.iter().copied().eq(name.encode_utf16())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SavedKey {
    Name,
    Property,
    Other,
}

/// Which saved-entry field `key` spells, if any. Length first: the six
/// spellings have only four lengths (`id`; `Name`/`name`; `states`;
/// `Properties`/`properties`), so a key of any other length is an extra
/// field with no UTF-16 comparison at all, and a key of a spelling's
/// length is compared against that length's spellings only instead of
/// all six. This runs on every saved-entry lookup, cache hits included.
fn saved_key_kind(key: &horizon_core::nbt::JavaString) -> SavedKey {
    match key.0.len() {
        2 if saved_key_is(key, "id") => SavedKey::Name,
        4 if saved_key_is(key, "Name") || saved_key_is(key, "name") => SavedKey::Name,
        6 if saved_key_is(key, "states") => SavedKey::Property,
        10 if saved_key_is(key, "Properties") || saved_key_is(key, "properties") => {
            SavedKey::Property
        }
        _ => SavedKey::Other,
    }
}

/// One saved property value in Horizon's string form. Bedrock states are
/// typed: a byte is both its number and (for 0/1) its boolean spelling, in
/// that order, so tolerant resolution keeps whichever the block accepts;
/// wider integers are their decimal string. Anything else is an invalid
/// value and contributes nothing.
fn saved_property_values(value: &Tag, out: &mut Vec<String>) {
    match value {
        Tag::String(value) => out.push(value.to_string_lossy()),
        Tag::Byte(value) => {
            out.push(value.to_string());
            match value {
                0 => out.push("false".to_owned()),
                1 => out.push("true".to_owned()),
                _ => {}
            }
        }
        Tag::Short(value) => out.push(value.to_string()),
        Tag::Int(value) => out.push(value.to_string()),
        Tag::Long(value) => out.push(value.to_string()),
        _ => {}
    }
}

/// The property entries of a saved entry, lossily decoded: a missing or
/// non-compound property field reads as no entries.
fn saved_properties(tag: &Tag) -> Vec<(String, String)> {
    let mut properties = Vec::new();
    for key in SAVED_PROPERTY_KEYS {
        if let Some(Tag::Compound(map)) = tag.get(key) {
            for (name, value) in map {
                let mut values = Vec::new();
                saved_property_values(value, &mut values);
                properties.extend(
                    values
                        .into_iter()
                        .map(|value| (name.to_string_lossy(), value)),
                );
            }
        }
    }
    properties
}

// Bound both the count and size of cached keys. Unusual or oversized NBT is
// resolved normally without retaining it for the lifetime of the registry.
fn cacheable_saved_state(tag: &Tag) -> bool {
    fn short_string(tag: &Tag) -> bool {
        matches!(tag, Tag::String(s) if s.0.len() <= 128)
    }
    fn scalar(tag: &Tag) -> bool {
        short_string(tag)
            || matches!(
                tag,
                Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_)
            )
    }
    match tag {
        Tag::String(_) => short_string(tag),
        // Name + properties + one ignored field (Bedrock's `version`, or an
        // extra key an older writer left behind).
        Tag::Compound(map) if map.len() <= 3 => {
            // One pass, classifying each key once: the property cap is
            // per saved entry, not per spelling, so the running total
            // is checked as each property compound is seen. An entry
            // carrying all three property compounds at the per-compound
            // cap would otherwise retain three times the property
            // entries (and key/value strings) the bound intends,
            // multiplied by every retained cache slot. Such an entry
            // still resolves; it just is not retained.
            let mut property_entries = 0usize;
            map.iter().all(|(key, value)| {
                // Top-level keys are retained in the cloned cache key
                // too, so an oversized extra key must not slip past
                // the size bound just because its value is a small
                // scalar.
                if key.0.len() > 128 {
                    return false;
                }
                match saved_key_kind(key) {
                    SavedKey::Name => short_string(value),
                    SavedKey::Property => match value {
                        Tag::Compound(props) => {
                            property_entries += props.len();
                            property_entries <= 16
                                && props
                                    .iter()
                                    .all(|(k, v)| k.0.len() <= 128 && scalar(v))
                        }
                        _ => false,
                    },
                    SavedKey::Other => scalar(value),
                }
            })
        }
        _ => false,
    }
}
/// The hash [`BlockRegistry`] indexes states by (fixed keys: the same in
/// every process).
fn state_key(state: &BlockState) -> u64 {
    named_state_key(
        &state.name,
        state
            .properties
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    )
}

fn named_state_key<'a>(name: &str, properties: impl Iterator<Item = (&'a str, &'a str)>) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    for (key, value) in properties {
        key.hash(&mut hasher);
        value.hash(&mut hasher);
    }
    hasher.finish()
}
impl BlockRegistry {
    pub fn from_nbt(tag: &Tag) -> io::Result<Self> {
        if tag.get("DataVersion") != Some(&Tag::Int(DATA_VERSION)) {
            return Err(invalid("block registry DataVersion mismatch"));
        }
        let Some(Tag::List(entries)) = tag.get("states") else {
            return Err(invalid("missing registry states"));
        };
        let Some(Tag::Compound(defaults)) = tag.get("defaults") else {
            return Err(invalid("missing registry defaults"));
        };
        let states = entries
            .iter()
            .map(BlockState::from_nbt)
            .collect::<io::Result<_>>()?;
        let defaults = defaults
            .iter()
            .map(|(name, id)| {
                let name = name.to_string().map_err(|e| invalid(e.to_string()))?;
                let Tag::Int(id) = id else {
                    return Err(invalid("default state ID is not an int"));
                };
                Ok((name, i64::from(*id)))
            })
            .collect::<io::Result<_>>()?;
        Self::from_states(states, defaults)
    }

    /// The registry of a resources `facts.json` (`{"states": [[..., ..., ...,
    /// ..., state], ...], "defaults": {name: id}}`), read as it streams: no
    /// JSON or NBT tree of the whole file is built. For a pack of 190,000
    /// states the two trees were several hundred megabytes at startup.
    pub fn from_facts_json(reader: impl io::Read) -> io::Result<Self> {
        Ok(Self::from_facts_json_with_flags(reader)?.0)
    }

    /// [`Self::from_facts_json`], with each state's `(air, fluid)` columns.
    pub fn from_facts_json_with_flags(
        reader: impl io::Read,
    ) -> io::Result<(Self, Vec<(bool, bool)>)> {
        let facts: facts::Facts =
            facts::with_shared_strings(|| serde_json::from_reader(io::BufReader::new(reader)))
                .map_err(|e| invalid(e.to_string()))?;
        Self::from_facts(facts)
    }

    /// [`Self::from_facts_json_with_flags`] over bytes already in memory.
    ///
    /// `serde_json` cannot borrow out of a reader, so `from_reader` copies
    /// every string it parses; over one slice it borrows instead. The facts
    /// are about 10 MB and sit at the head of the start, before anything
    /// else in the core bundle can begin, so the difference is on the
    /// critical path.
    pub fn from_facts_json_bytes(bytes: &[u8]) -> io::Result<(Self, Vec<(bool, bool)>)> {
        let facts: facts::Facts = facts::with_shared_strings(|| serde_json::from_slice(bytes))
            .map_err(|e| invalid(e.to_string()))?;
        Self::from_facts(facts)
    }

    fn from_facts(facts: facts::Facts) -> io::Result<(Self, Vec<(bool, bool)>)> {
        let flags = facts.states.iter().map(|r| (r.air, r.fluid)).collect();
        let states = facts.states.into_iter().map(|r| r.state).collect();
        Ok((Self::from_states(states, facts.defaults)?, flags))
    }

    fn from_states(states: Vec<BlockState>, defaults: BTreeMap<String, i64>) -> io::Result<Self> {
        if states.is_empty() || states.len() > i32::MAX as usize {
            return Err(invalid("invalid registry size"));
        }
        let mut result = data::Data {
            states: Vec::with_capacity(states.len()),
            ids: HashMap::with_capacity(states.len()),
            collided: BTreeMap::new(),
            defaults: BTreeMap::new(),
        };
        // The states' property names and values: a few hundred strings, shared.
        let mut strings = crate::block_state_properties::SharedStrings::default();
        for (i, mut state) in states.into_iter().enumerate() {
            state.properties.share(&mut strings);
            // Hash the state once: the duplicate check and the id
            // insert used to hash the name and every property twice
            // per state (~190,000 states at startup). A duplicate
            // necessarily hashes to its original's slot — the occupant
            // itself, or a collided state under that occupant — so a
            // vacant slot cannot be a duplicate, and an occupied one
            // is a duplicate exactly when it matches the occupant or a
            // collided state, which is what `Data::id` reported.
            match result.ids.entry(state_key(&state)) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(i as u32);
                }
                std::collections::hash_map::Entry::Occupied(slot) => {
                    if result.states[*slot.get() as usize] == state
                        || result.collided.contains_key(&state)
                    {
                        return Err(invalid("duplicate block registry state"));
                    }
                    result
                        .collided
                        .insert(state.clone(), BlockStateId(i as u32));
                }
            }
            result.states.push(state);
        }
        for (name, id) in defaults {
            if id < 0
                || id > i64::from(i32::MAX)
                || result
                    .states
                    .get(id as usize)
                    .is_none_or(|s| s.name != name)
            {
                return Err(invalid("invalid default block state ID"));
            }
            result.defaults.insert(name, BlockStateId(id as u32));
        }
        // One pass for both checks below. States arrive grouped by
        // block (StateDefinition order), so cache the previous state's
        // block: the distinct-name insert and the default lookup then
        // happen once per run of a block instead of once per state
        // (a BTreeSet build plus a BTreeMap lookup for each of a big
        // pack's ~190,000 states at startup). The cache is keyed by
        // name equality, so interleaved blocks simply miss and
        // re-lookup; grouping is never assumed for correctness.
        //
        // Every state of a block carries the default's property names:
        // tolerant resolution, `resolve` and `property_values` all build
        // their candidate from the default's property set, so a state
        // with different names would be silently unreachable through
        // them instead of rejected here as corrupt registry data.
        // Property pairs are sorted by name, so key order is set order.
        let mut names: BTreeSet<&str> = BTreeSet::new();
        let mut previous: Option<(&str, &BlockState)> = None;
        let mut inconsistent = false;
        for state in &result.states {
            let default = match previous {
                Some((name, default)) if name == state.name => default,
                _ => {
                    names.insert(state.name.as_str());
                    // A name with no default is reported after the
                    // pass, as the missing-defaults error it is;
                    // until then its run compares against its first
                    // state, so it cannot also trip the check below.
                    let default = result
                        .defaults
                        .get(&state.name)
                        .map_or(state, |id| &result.states[id.0 as usize]);
                    previous = Some((state.name.as_str(), default));
                    default
                }
            };
            if state.properties.keys().ne(default.properties.keys()) {
                inconsistent = true;
            }
        }
        if names.len() != result.defaults.len()
            || names
                .iter()
                .any(|name| !result.defaults.contains_key(*name))
        {
            return Err(invalid("registry is missing block defaults"));
        }
        if inconsistent {
            return Err(invalid(
                "registry block states have inconsistent properties",
            ));
        }
        Ok(Self {
            data: std::sync::Arc::new(result),
            mod_worker_resource: std::sync::OnceLock::new(),
            code_block_owners: std::sync::OnceLock::new(),
            structure_block_entity_transform: std::sync::OnceLock::new(),
            saved_states: RwLock::new(FxHashMap::default()),
        })
    }
    pub fn len(&self) -> usize {
        self.data.states.len()
    }
    pub fn is_empty(&self) -> bool {
        self.data.states.is_empty()
    }
    pub fn state(&self, id: BlockStateId) -> Option<&BlockState> {
        self.data.states.get(id.0 as usize)
    }
    pub fn id(&self, state: &BlockState) -> Option<BlockStateId> {
        self.data.id(state).or_else(|| {
            // The same Bedrock bare/empty-namespace name boundary as
            // `default_state`/`id_by_properties`/`resolve`: a descriptor
            // read from a saved entry (`stone`, `:stone`) names
            // `minecraft:stone`, so its exact state must be findable here
            // too instead of only through the tolerant/default lookups.
            // Identity stays exact — the property set must match a
            // registered state as-is, with no default filling — and an
            // exact registered block of that bare name is never crossed
            // to the vanilla block when the descriptor is not one of its
            // states (see `tolerant_state_id`).
            match state.name.split_once(':') {
                None | Some(("", _)) if !self.data.defaults.contains_key(&state.name) => {
                    let properties: Vec<(&str, &str)> = state
                        .properties
                        .iter()
                        .map(|(key, value)| (key.as_str(), value.as_str()))
                        .collect();
                    self.id_by_properties(&state.name, &properties)
                }
                _ => None,
            }
        })
    }
    /// Look up an exact state by name and all properties in name order, without copying them.
    pub fn id_by_properties(
        &self,
        name: &str,
        properties: &[(&str, &str)],
    ) -> Option<BlockStateId> {
        let id = self.data.id_by_properties(name, properties)?;
        // An exact registered name wins over the bare/empty-namespace
        // vanilla spelling (see `default_state`/`id`): when `name` itself
        // is registered, a hit under a different name came from the
        // `minecraft:` fallback for properties that are not a state of
        // the exact block, so it is no hit at all rather than the
        // vanilla block of the same bare name.
        if self.data.defaults.contains_key(name)
            && self.state(id).is_some_and(|state| state.name != name)
        {
            return None;
        }
        Some(id)
    }

    /// The id a saved palette entry resolves to, with `decode_column`'s rules:
    /// a missing, unknown or invalid property keeps the block's default for
    /// just that property, and an entry with no readable known block name is
    /// air (`None`). Memoized by the entry's own NBT, so a repeated state
    /// costs one hash of its name and properties and one comparison, with no
    /// `String`, no `Debug` and no UTF-16 decoding.
    ///
    /// Equal entries always resolve alike; entries the old parsed-state cache
    /// would have merged but that differ in NBT (an ignored extra key, or two
    /// spellings of one string) simply get their own entries with the same id.
    pub fn saved_state_id(&self, tag: &Tag) -> Option<BlockStateId> {
        let cacheable = cacheable_saved_state(tag);
        if cacheable
            && let Some(&hit) = self
                .saved_states
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(tag)
        {
            return hit;
        }
        let id = self.tolerant_state_id_from_nbt(tag);
        // With the slot bound full, retaining is impossible until some
        // registry drops, so skip the write lock, the key hash and the
        // clone that `reserve_saved_state_slot` would only reject. A
        // slot freed concurrently is no correctness issue: this entry
        // simply stays unretained and a later lookup can cache it.
        if cacheable && SAVED_STATE_SLOTS.load(Ordering::Relaxed) < SAVED_STATE_SLOT_LIMIT {
            let mut cache = self.saved_states.write().unwrap_or_else(|e| e.into_inner());
            if !cache.contains_key(tag) {
                // Clone before reserving, so a panicking clone cannot
                // strand a slot no retained entry accounts for (the
                // `Drop` impl returns slots by retained-entry count).
                let key = tag.clone();
                if reserve_saved_state_slot() {
                    cache.insert(key, id);
                }
            }
        }
        id
    }
    pub fn default_state(&self, name: &str) -> Option<BlockStateId> {
        self.data.default_id(name)
    }
    /// Every registered block id (`minecraft:stone`, ...).
    pub fn block_names(&self) -> impl Iterator<Item = &str> {
        self.data.defaults.keys().map(String::as_str)
    }

    /// Resolve `name` with a supplied property set the way vanilla 26.3's
    /// tolerant block-state readers do (`NbtUtils.readBlockState` and
    /// `BlockState.CODEC`): start from the block's default state, apply each
    /// supplied property whose value the block accepts, and keep the current
    /// value for a property whose value it does not. Missing properties keep
    /// their defaults and unknown property keys are ignored, so valid
    /// properties survive alongside missing, unknown and invalid ones. An
    /// unknown block name is `None`.
    ///
    /// Allocation-light: the candidate is the default state's borrowed
    /// property pairs, never a cloned state. The supplied set is first
    /// tried whole (last value per property wins), so a valid final state
    /// is not rejected merely because some intermediate combination of
    /// its properties is not a registered state, and the caller's
    /// property order (Bedrock state order at the harmonization boundary,
    /// not registry order) cannot change the result. When the whole set
    /// is not a state, the block's states are scanned for the best fit
    /// in registry property order: each property prefers its later
    /// supplied values over its earlier ones over the default, a state
    /// that changes an unsupplied property or takes an unsupplied
    /// non-default value is not a candidate, and earlier properties
    /// outrank later ones. So neither an invalid sibling nor a
    /// possible-but-combination-invalid one can discard a valid
    /// combination whose intermediate steps are not registered states,
    /// which a one-property-at-a-time replay would lose.
    pub fn tolerant_state_id(
        &self,
        name: &str,
        properties: &[(&str, &str)],
    ) -> Option<BlockStateId> {
        let default = self.default_state(name)?;
        let default_state = self.state(default)?;
        // Look states up under the default's own registered name: passing
        // the caller's spelling would let `id_by_properties` fall back
        // from an exact registered name (a mod block literally `log`)
        // to the vanilla block (`minecraft:log`) whenever the supplied
        // properties are not a state of the exact block, instead of
        // keeping that block's defaults as tolerant reading requires.
        let name = default_state.name.as_str();
        if default_state.properties.is_empty() {
            return Some(default);
        }
        let mut candidate: Vec<(&str, &str)> = default_state
            .properties
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        for &(key, value) in properties {
            if let Some(slot) = candidate.iter().position(|(known, _)| *known == key) {
                candidate[slot].1 = value;
            }
        }
        if let Some(id) = self.id_by_properties(name, &candidate) {
            return Some(id);
        }
        // The whole supplied set is not a state (an invalid value, or a
        // combination the registry does not carry). Rank each property's
        // values by preference: later supplied values first (the
        // saved-entry spellings rely on this, weakest first, and a
        // Bedrock byte's boolean spelling follows its number), then the
        // default. An invalid supplied value simply never matches a
        // state, so it cannot discard valid siblings. Then take the
        // block's state with the lexicographically smallest ranks in
        // registry property order, so which valid properties survive is
        // deterministic, not caller-order dependent, and a combination
        // that only forms a state together survives a conflicting
        // sibling. The default state always qualifies, so a best state
        // always exists.
        let mut preferences: Vec<Vec<&str>> = candidate
            .iter()
            .map(|&(key, _)| {
                let mut values: Vec<&str> = Vec::new();
                for &(supplied_key, value) in properties.iter().rev() {
                    if supplied_key == key && !values.contains(&value) {
                        values.push(value);
                    }
                }
                values
            })
            .collect();
        for (slot, (_, value)) in preferences
            .iter_mut()
            .zip(default_state.properties.iter())
        {
            if !slot.contains(&value.as_str()) {
                slot.push(value.as_str());
            }
        }
        let mut best: Option<(BlockStateId, Vec<usize>)> = None;
        let mut ranks: Vec<usize> = Vec::with_capacity(candidate.len());
        'states: for (id, state) in self.data.states.iter().enumerate() {
            if state.name != default_state.name {
                continue;
            }
            ranks.clear();
            // Property pairs are sorted by name (see `from_states`), and
            // the candidate is in that same order, so one merge pass over
            // the state's pairs finds each candidate property instead of
            // a map lookup per property. Extra pairs are skipped and a
            // missing candidate property still rejects the state, exactly
            // as the per-property `get` did. While the ranks so far tie
            // the best state's, a worse rank at any property makes the
            // whole rank list lexicographically worse whatever follows,
            // so the state is abandoned there instead of being ranked to
            // the end; a tied prefix is never pruned, so a later property
            // can still win the state its place.
            let mut entries = state.properties.iter();
            let mut entry = entries.next();
            let mut prefix_tied_with_best = best.is_some();
            for (slot, (key, _)) in candidate.iter().enumerate() {
                while let Some((entry_key, _)) = entry {
                    if entry_key.as_str() >= *key {
                        break;
                    }
                    entry = entries.next();
                }
                let Some((entry_key, value)) = entry else {
                    continue 'states;
                };
                if entry_key.as_str() != *key {
                    continue 'states;
                }
                entry = entries.next();
                match preferences[slot]
                    .iter()
                    .position(|known| *known == value.as_str())
                {
                    Some(rank) => {
                        if prefix_tied_with_best
                            && let Some((_, best_ranks)) = &best
                        {
                            match rank.cmp(&best_ranks[slot]) {
                                std::cmp::Ordering::Greater => continue 'states,
                                std::cmp::Ordering::Less => prefix_tied_with_best = false,
                                std::cmp::Ordering::Equal => {}
                            }
                        }
                        ranks.push(rank);
                    }
                    None => continue 'states,
                }
            }
            if ranks.iter().all(|&rank| rank == 0) {
                return Some(BlockStateId(id as u32));
            }
            if best
                .as_ref()
                .is_none_or(|(_, best_ranks)| ranks.as_slice() < best_ranks.as_slice())
            {
                best = Some((BlockStateId(id as u32), ranks.clone()));
            }
        }
        best.map_or(Some(default), |(id, _)| Some(id))
    }

    /// [`Self::tolerant_state_id`] over a saved entry: a bare block name,
    /// Horizon's `{id, properties}`, the legacy `{Name, Properties}`, or
    /// Bedrock's `{name, states, version}` palette entry. Bedrock's typed
    /// state values read as their string form (a byte as its number and,
    /// for 0/1, its boolean spelling); any other non-string value is an
    /// invalid value and skips its property, and a property field that is
    /// not a compound reads as no properties. An entry with no readable
    /// block name is `None`.
    pub fn tolerant_state_id_from_nbt(&self, tag: &Tag) -> Option<BlockStateId> {
        let (name, properties) = match tag {
            Tag::String(name) => (name.to_string_lossy(), Vec::new()),
            _ => {
                let name = SAVED_NAME_KEYS.iter().find_map(|key| match tag.get(key) {
                    Some(Tag::String(name)) => Some(name.to_string_lossy()),
                    _ => None,
                })?;
                (name, saved_properties(tag))
            }
        };
        let properties: Vec<(&str, &str)> = properties
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        self.tolerant_state_id(&name, &properties)
    }

    /// The values `property` takes on `block`, in `Property.getPossibleValues`
    /// order. The state list is in `StateDefinition` order (properties sorted
    /// by name, values in their own order), so a value's first appearance is
    /// that order.
    pub fn property_values(&self, block: &str, property: &str) -> Vec<&str> {
        // Resolve the name the way `default_state`/`id_by_properties` do,
        // so a bare or empty-namespace Bedrock spelling (`log`, `:log`)
        // reads the vanilla table while an exact registered name still
        // wins over it; an unknown block has no values.
        let Some(default) = self.default_state(block) else {
            return Vec::new();
        };
        let block = self.state(default).unwrap().name.as_str();
        let mut values: Vec<&str> = Vec::new();
        for state in self
            .data
            .states
            .iter()
            .filter(|state| state.name.as_str() == block)
        {
            if let Some(value) = state.properties.get(property) {
                let value = value.as_str();
                if !values.contains(&value) {
                    values.push(value);
                }
            }
        }
        values
    }

    /// Resolve a saved descriptor, supplying omitted default properties. Unlike
    /// vanilla's lenient logging paths, invalid properties return a typed error.
    pub fn resolve(&self, descriptor: &BlockState) -> io::Result<BlockStateId> {
        let default = self
            .default_state(&descriptor.name)
            .ok_or_else(|| invalid("unknown block name"))?;
        let default = self.state(default).unwrap();
        for key in descriptor.properties.keys() {
            if !default.properties.contains_key(key) {
                return Err(invalid("unknown block property"));
            }
        }
        // The default's pairs with the descriptor's supplied values borrowed in: no
        // clone of the default state (name, map and per-property strings) per entry.
        let properties: Vec<(&str, &str)> = default
            .properties
            .iter()
            .map(|(key, value)| {
                (
                    key.as_str(),
                    descriptor
                        .properties
                        .get(key)
                        .map_or(value.as_str(), String::as_str),
                )
            })
            .collect();
        // Under the default's registered name, not the descriptor's
        // spelling, so an exact registered name cannot fall back to
        // the vanilla block of the same bare name (see
        // `tolerant_state_id`); an invalid value for that block errors.
        self.id_by_properties(&default.name, &properties)
            .ok_or_else(|| invalid("invalid block property value"))
    }
}

/// A per-state table (`occlusion.nbt`, `cached-collision.nbt`, ...) whose
/// `states` list, the identity of every state it describes in id order, has
/// been checked against `registry`.
#[derive(Clone, Copy)]
pub struct BlockTable<'t, 'r> {
    tag: &'t Tag,
    registry: &'r BlockRegistry,
    /// How many levels, from this one down, [`BlockTableFile::read`] checked
    /// while reading: their `states` lists are kept empty in the tree.
    read_checked: u8,
}
impl<'t, 'r> BlockTable<'t, 'r> {
    /// Checks that `tag`'s `states` names the registry's states in id order.
    pub fn check(tag: &'t Tag, registry: &'r BlockRegistry, what: &str) -> io::Result<Self> {
        Self {
            tag,
            registry,
            read_checked: 0,
        }
        .checked(what)
    }
    fn checked(self, what: &str) -> io::Result<Self> {
        let Some(Tag::List(states)) = self.tag.get("states") else {
            return Err(invalid(format!("missing {what} state identities")));
        };
        if self.read_checked == 0 {
            if states.len() != self.registry.len() {
                return Err(invalid(format!("{what} registry size mismatch")));
            }
            for (id, state) in states.iter().enumerate() {
                if self.registry.state(BlockStateId(id as u32))
                    != Some(&BlockState::from_nbt(state)?)
                {
                    return Err(invalid(format!("{what} state identities differ")));
                }
            }
        }
        Ok(self)
    }
    /// The table nested under `key` (`block-properties.nbt`'s `occlusion`),
    /// with its own `states`, checked the same way.
    pub fn nested(&self, key: &str, what: &str) -> io::Result<Self> {
        Self {
            tag: self
                .tag
                .get(key)
                .ok_or_else(|| invalid(format!("missing {what}")))?,
            registry: self.registry,
            read_checked: self.read_checked.saturating_sub(1),
        }
        .checked(what)
    }
    pub fn tag(&self) -> &'t Tag {
        self.tag
    }
    pub fn get(&self, key: &str) -> Option<&'t Tag> {
        self.tag.get(key)
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
}

/// A per-state table read from its file with its state identities checked
/// while reading, so they never exist as a tree: for 190,000 states (a big
/// modpack) that tree took 300-600 MB per table.
pub struct BlockTableFile<'r> {
    tag: Tag,
    registry: &'r BlockRegistry,
}
impl<'r> BlockTableFile<'r> {
    /// [`Self::read`] of the file at `path`.
    pub fn open(path: &std::path::Path, registry: &'r BlockRegistry) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::read(&bytes, registry).map_err(|e| invalid(format!("{}: {e}", path.display())))
    }
    /// Reads `bytes`, checking every `states` list of the root compound and
    /// of the compounds directly under it against `registry`.
    pub fn read(bytes: &[u8], registry: &'r BlockRegistry) -> io::Result<Self> {
        let mut visit = |states: &mut horizon_core::nbt::ListElements<'_, '_, '_>| {
            if states.len() != registry.len() {
                return Err(states.error("table registry size mismatch"));
            }
            let mut id = 0u32;
            while let Some(tag) = states.next_element()? {
                let state =
                    BlockState::from_nbt(&tag).map_err(|_| states.error("invalid table state"))?;
                if registry.state(BlockStateId(id)) != Some(&state) {
                    return Err(states.error("table state identities differ"));
                }
                id += 1;
            }
            Ok(())
        };
        let (named, _) = horizon_core::nbt::read_named_streaming(
            bytes,
            horizon_core::nbt::Limits::tables(),
            "states",
            &mut visit,
        )
        .map_err(|e| invalid(e.to_string()))?;
        Ok(Self {
            tag: named.tag,
            registry,
        })
    }
    /// The table, checked (`what` names it in errors).
    pub fn table(&self, what: &str) -> io::Result<BlockTable<'_, 'r>> {
        BlockTable {
            tag: &self.tag,
            registry: self.registry,
            read_checked: 2,
        }
        .checked(what)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::nbt::{Compound, JavaString};

    fn state(name: &str, properties: &[(&str, &str)]) -> Tag {
        let mut map = Compound::new();
        map.insert(JavaString::from("id"), Tag::String(name.into()));
        if !properties.is_empty() {
            let mut props = Compound::new();
            for (key, value) in properties {
                props.insert(JavaString::from(*key), Tag::String((*value).into()));
            }
            map.insert(JavaString::from("properties"), Tag::Compound(props));
        }
        Tag::Compound(map)
    }

    /// A registry with a defaulted block, a block with one property and one
    /// with two.
    fn registry() -> BlockRegistry {
        let states = [
            state("minecraft:air", &[]),
            state("minecraft:stone", &[]),
            state("test:log", &[("axis", "x")]),
            state("test:log", &[("axis", "y")]),
            state("test:log", &[("axis", "z")]),
            state("test:door", &[("facing", "north"), ("open", "false")]),
            state("test:door", &[("facing", "east"), ("open", "false")]),
            state("test:door", &[("facing", "north"), ("open", "true")]),
        ];
        let defaults = [
            ("minecraft:air", 0),
            ("minecraft:stone", 1),
            ("test:log", 3),
            ("test:door", 5),
        ];
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.into())),
            (
                "defaults",
                Tag::compound(defaults.into_iter().map(|(name, id)| (name, Tag::Int(id)))),
            ),
        ]))
        .unwrap()
    }

    fn materialized(name: &str, properties: &[(&str, Tag)]) -> Tag {
        let mut map = Compound::new();
        map.insert(JavaString::from("id"), Tag::String(name.into()));
        if !properties.is_empty() {
            let mut props = Compound::new();
            for (key, value) in properties {
                props.insert(JavaString::from(*key), value.clone());
            }
            map.insert(JavaString::from("properties"), Tag::Compound(props));
        }
        Tag::Compound(map)
    }

    /// `decode_column`'s per-column cache and resolution, unchanged, as the
    /// reference the new path must agree with.
    fn old_state_id(
        registry: &BlockRegistry,
        tag: &Tag,
        cache: &mut HashMap<String, u32>,
        air: u32,
    ) -> u32 {
        let state = BlockState::from_nbt(tag).ok();
        let key = state
            .as_ref()
            .map(|s| format!("{}{:?}", s.name, s.properties))
            .unwrap_or_default();
        *cache.entry(key).or_insert_with(|| {
            state
                .and_then(|s| {
                    registry.id(&s).or_else(|| {
                        let default = registry.default_state(&s.name)?;
                        let mut full = registry.state(default)?.clone();
                        for (k, v) in &s.properties {
                            if full.properties.contains_key(k) {
                                full.properties.insert(k.clone(), v.clone());
                            }
                        }
                        registry.id(&full).or(Some(default))
                    })
                })
                .map_or(air, |id| id.0)
        })
    }

    #[test]
    fn saved_palette_entries_resolve_as_the_per_column_cache_did() {
        let registry = registry();
        let air = registry.default_state("minecraft:air").unwrap().0;
        let tags = [
            // Known states, with and without the properties they carry.
            state("minecraft:stone", &[]),
            Tag::String("minecraft:stone".into()),
            state("test:log", &[("axis", "z")]),
            state("test:log", &[]),
            state("test:door", &[("facing", "north"), ("open", "false")]),
            state("test:door", &[("open", "true"), ("facing", "north")]),
            state("test:door", &[("open", "true")]),
            state("test:door", &[("facing", "east")]),
            // Missing properties take the defaults, unknown names are ignored,
            // an unknown value falls back to the default state, and an entry
            // with an ignored extra key still has its own cache slot.
            state("test:log", &[("bogus", "x")]),
            state("test:log", &[("axis", "bogus")]),
            state("test:log", &[("axis", "")]),
            state("minecraft:stone", &[("bogus", "x")]),
            materialized("test:log", &[]),
            Tag::compound([
                ("id", Tag::String("minecraft:stone".into())),
                ("extra", Tag::Int(7)),
            ]),
            // Entries with no readable block name, which resolve to air.
            Tag::compound([("id", Tag::Int(1))]),
            Tag::String(JavaString(vec![0xd800])),
            Tag::Compound(Compound::new()),
            // An unknown block name.
            state("minecraft:nope", &[]),
        ];
        // The old cache was per column; the new one lives in the registry, so
        // repeat the whole palette (a column's worth of entries) three times.
        for round in 0..3 {
            let mut cache = HashMap::new();
            for (i, tag) in tags.iter().enumerate() {
                let new = registry.saved_state_id(tag).map_or(air, |id| id.0);
                let old = old_state_id(&registry, tag, &mut cache, air);
                assert_eq!(new, old, "round {round} entry {i}: {tag:?}");
            }
        }
        // A few ids stated independently of both implementations.
        let id = |tag: &Tag| registry.saved_state_id(tag).map_or(air, |id| id.0);
        assert_eq!(id(&state("minecraft:stone", &[])), 1);
        assert_eq!(id(&Tag::String("minecraft:stone".into())), 1);
        assert_eq!(id(&state("test:log", &[("axis", "z")])), 4);
        assert_eq!(id(&state("test:log", &[])), 3);
        assert_eq!(id(&state("test:log", &[("axis", "bogus")])), 3);
        assert_eq!(id(&state("test:door", &[("open", "true")])), 7);
        assert_eq!(id(&state("test:door", &[("facing", "east")])), 6);
        assert_eq!(id(&Tag::String(JavaString(vec![0xd800]))), air);
        // An invalid value keeps only its own property's default: the valid
        // `facing` still applies, `open` stays at its default `false`, and
        // the unknown key is ignored. A non-string value, and a
        // `properties` that is not a compound, behave the same way.
        assert_eq!(
            id(&state(
                "test:door",
                &[("facing", "east"), ("open", "bogus"), ("bogus", "x")],
            )),
            6
        );
        assert_eq!(id(&materialized("test:log", &[("axis", Tag::Int(5))])), 3);
        assert_eq!(
            id(&Tag::compound([
                ("id", Tag::String("test:log".into())),
                ("properties", Tag::String("axis=y".into())),
            ])),
            3
        );
    }
    #[test]
    fn bedrock_and_legacy_saved_entries_resolve_through_the_same_owner() {
        let registry = registry();
        // Legacy `{Name, Properties}` (the old entity-NBT spelling).
        assert_eq!(
            registry.saved_state_id(&Tag::compound([
                ("Name", Tag::String("test:door".into())),
                (
                    "Properties",
                    Tag::compound([("open", Tag::String("true".into()))]),
                ),
            ])),
            Some(BlockStateId(7)),
        );
        // Bedrock `{name, states, version}`: `open` is a typed byte, read
        // as its boolean spelling because "1" is not a value the block
        // accepts; `version` is ignored and the entry stays cacheable.
        let bedrock = Tag::compound([
            ("name", Tag::String("test:door".into())),
            ("states", Tag::compound([("open", Tag::Byte(1))])),
            ("version", Tag::Int(18_060_001)),
        ]);
        assert!(cacheable_saved_state(&bedrock));
        assert_eq!(registry.saved_state_id(&bedrock), Some(BlockStateId(7)));
        // A typed integer state reads as its decimal string, and an
        // invalid typed sibling keeps only its own property's default.
        let levels = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("test:level", &[("level", "0"), ("open", "false")]),
                    state("test:level", &[("level", "2"), ("open", "false")]),
                    state("test:level", &[("level", "2"), ("open", "true")]),
                ]),
            ),
            ("defaults", Tag::compound([("test:level", Tag::Int(0))])),
        ]))
        .unwrap();
        assert_eq!(
            levels.saved_state_id(&Tag::compound([
                ("name", Tag::String("test:level".into())),
                (
                    "states",
                    Tag::compound([("level", Tag::Int(2)), ("open", Tag::Byte(1))]),
                ),
                ("version", Tag::Int(18_060_001)),
            ])),
            Some(BlockStateId(2)),
        );
        assert_eq!(
            levels.saved_state_id(&Tag::compound([
                ("name", Tag::String("test:level".into())),
                (
                    "states",
                    Tag::compound([("level", Tag::Int(9)), ("open", Tag::Byte(0))]),
                ),
            ])),
            Some(BlockStateId(0)),
        );
    }
    #[test]
    fn tolerant_resolution_keeps_valid_siblings_of_invalid_properties() {
        let registry = registry();
        // Door states: 5 = north/false (default), 6 = east/false, 7 = north/true.
        assert_eq!(
            registry.tolerant_state_id(
                "test:door",
                &[("facing", "east"), ("open", "bogus"), ("bogus", "x")],
            ),
            Some(BlockStateId(6)),
        );
        // A missing property keeps its default while a valid sibling applies.
        assert_eq!(
            registry.tolerant_state_id("test:door", &[("open", "true")]),
            Some(BlockStateId(7)),
        );
        // An invalid repeat of a property keeps the earlier valid value.
        assert_eq!(
            registry.tolerant_state_id("test:door", &[("facing", "east"), ("facing", "bogus")]),
            Some(BlockStateId(6)),
        );
        assert_eq!(
            registry.tolerant_state_id("test:log", &[("axis", "bogus")]),
            Some(BlockStateId(3)),
        );
        assert_eq!(registry.tolerant_state_id("test:nope", &[]), None);
        // `east`/`true` are each valid but their combination is not a
        // state: which one survives follows registry property order
        // (`facing` before `open`), never the caller's order.
        for properties in [
            [("facing", "east"), ("open", "true")],
            [("open", "true"), ("facing", "east")],
        ] {
            assert_eq!(
                registry.tolerant_state_id("test:door", &properties),
                Some(BlockStateId(6)),
            );
        }
        // A valid final state whose intermediate combinations are not
        // states still resolves, in either caller order.
        let diagonal = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("test:pair", &[("a", "0"), ("b", "0"), ("c", "0")]),
                    state("test:pair", &[("a", "1"), ("b", "1"), ("c", "0")]),
                ]),
            ),
            ("defaults", Tag::compound([("test:pair", Tag::Int(0))])),
        ]))
        .unwrap();
        for properties in [[("a", "1"), ("b", "1")], [("b", "1"), ("a", "1")]] {
            assert_eq!(
                diagonal.tolerant_state_id("test:pair", &properties),
                Some(BlockStateId(1)),
            );
        }
        // An invalid sibling value keeps only its own default; it must
        // not discard the valid diagonal combination with it.
        assert_eq!(
            diagonal.tolerant_state_id(
                "test:pair",
                &[("a", "1"), ("b", "1"), ("c", "bogus")],
            ),
            Some(BlockStateId(1)),
        );
    }
    #[test]
    fn tolerant_resolution_keeps_a_combination_over_a_conflicting_sibling() {
        // `a`+`b` only form a state together, and `c=1` is a value the
        // block can take but not alongside them. Supplying all three
        // must keep the earlier-registry-order combination (`a1b1c0`)
        // and drop `c`, in either caller order; replaying one property
        // at a time reverted `a` and `b` (neither is a state alone)
        // and kept only `c`.
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("test:pair", &[("a", "0"), ("b", "0"), ("c", "0")]),
                    state("test:pair", &[("a", "1"), ("b", "1"), ("c", "0")]),
                    state("test:pair", &[("a", "0"), ("b", "0"), ("c", "1")]),
                ]),
            ),
            ("defaults", Tag::compound([("test:pair", Tag::Int(0))])),
        ]))
        .unwrap();
        for properties in [
            [("a", "1"), ("b", "1"), ("c", "1")],
            [("c", "1"), ("b", "1"), ("a", "1")],
        ] {
            assert_eq!(
                registry.tolerant_state_id("test:pair", &properties),
                Some(BlockStateId(1)),
            );
        }
        // An unsupplied property still keeps its default: `a=1` alone
        // cannot pull `b` from its default to reach the diagonal state.
        assert_eq!(
            registry.tolerant_state_id("test:pair", &[("a", "1")]),
            Some(BlockStateId(0)),
        );
    }
    #[test]
    fn tolerant_fallback_pruning_keeps_tied_prefixes_and_rejects_worse_ones() {
        // Supplying a=b=c=d=1 is not a state, so the fallback ranks the
        // block's states. State 2 ties state 1 on `a` and `b` and wins
        // on `c`, so a tied prefix must survive to be ranked; state 3 is
        // worse on `a` alone and must not win on its better `b`/`c`/`d`,
        // and state 4 ties on `a`/`b`, loses on `c`, and must not win
        // on its better `d`.
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state(
                        "test:quad",
                        &[("a", "0"), ("b", "0"), ("c", "0"), ("d", "0")],
                    ),
                    state(
                        "test:quad",
                        &[("a", "1"), ("b", "0"), ("c", "0"), ("d", "0")],
                    ),
                    state(
                        "test:quad",
                        &[("a", "1"), ("b", "0"), ("c", "1"), ("d", "0")],
                    ),
                    state(
                        "test:quad",
                        &[("a", "0"), ("b", "1"), ("c", "1"), ("d", "1")],
                    ),
                    state(
                        "test:quad",
                        &[("a", "1"), ("b", "0"), ("c", "0"), ("d", "1")],
                    ),
                ]),
            ),
            ("defaults", Tag::compound([("test:quad", Tag::Int(0))])),
        ]))
        .unwrap();
        for properties in [
            [("a", "1"), ("b", "1"), ("c", "1"), ("d", "1")],
            [("d", "1"), ("c", "1"), ("b", "1"), ("a", "1")],
        ] {
            assert_eq!(
                registry.tolerant_state_id("test:quad", &properties),
                Some(BlockStateId(2)),
            );
        }
    }
    #[test]
    fn property_values_resolve_bare_bedrock_names_like_other_lookups() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:log", &[("axis", "x")]),
                    state("minecraft:log", &[("axis", "y")]),
                    state("log", &[("axis", "z")]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:log", Tag::Int(1)),
                    ("log", Tag::Int(2)),
                ]),
            ),
        ]))
        .unwrap();
        // An exact registered name wins over the vanilla spelling.
        assert_eq!(registry.property_values("log", "axis"), ["z"]);
        assert_eq!(registry.property_values("minecraft:log", "axis"), ["x", "y"]);
        assert_eq!(registry.property_values(":log", "axis"), ["x", "y"]);
        assert!(registry.property_values("custom:log", "axis").is_empty());
        assert!(registry.property_values("minecraft:nope", "axis").is_empty());
        assert!(registry.property_values("minecraft:log", "bogus").is_empty());
        // The same exact-name win holds for state resolution: `axis=x`
        // is not a state of the exact `log` block (only `z`), so
        // tolerant reading keeps its default and strict resolution
        // errors, rather than crossing to `minecraft:log`'s `x` state.
        // The empty-namespace spelling still reaches the vanilla block.
        assert_eq!(
            registry.tolerant_state_id("log", &[("axis", "x")]),
            Some(BlockStateId(2))
        );
        assert_eq!(
            registry.tolerant_state_id(":log", &[("axis", "x")]),
            Some(BlockStateId(0))
        );
        assert_eq!(
            registry.saved_state_id(&state("log", &[("axis", "x")])),
            Some(BlockStateId(2))
        );
        let exact = BlockState::from_nbt(&state("log", &[("axis", "x")])).unwrap();
        assert!(registry.resolve(&exact).is_err());
        let vanilla = BlockState::from_nbt(&state(":log", &[("axis", "x")])).unwrap();
        assert_eq!(registry.resolve(&vanilla).unwrap(), BlockStateId(0));
    }
    #[test]
    fn id_resolves_bare_bedrock_names_like_other_lookups() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:stone", &[]),
                    state("minecraft:log", &[("axis", "x")]),
                    state("minecraft:log", &[("axis", "y")]),
                    state("log", &[("axis", "z")]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:stone", Tag::Int(0)),
                    ("minecraft:log", Tag::Int(2)),
                    ("log", Tag::Int(3)),
                ]),
            ),
        ]))
        .unwrap();
        let id = |name: &str, properties: &[(&str, &str)]| {
            registry.id(&BlockState::from_nbt(&state(name, properties)).unwrap())
        };
        // Bare and empty-namespace descriptors name the vanilla block,
        // as they already did through `default_state`, `resolve` and
        // `tolerant_state_id`.
        assert_eq!(id("stone", &[]), Some(BlockStateId(0)));
        assert_eq!(id(":stone", &[]), Some(BlockStateId(0)));
        assert_eq!(id(":log", &[("axis", "x")]), Some(BlockStateId(1)));
        // An exact registered name wins, and a descriptor that is not a
        // state of that exact block does not cross to the vanilla block
        // of the same bare name.
        assert_eq!(id("log", &[("axis", "z")]), Some(BlockStateId(3)));
        assert_eq!(id("log", &[("axis", "x")]), None);
        // Identity stays exact: no default filling for a missing
        // property, no tolerance for an unknown one, and a foreign
        // namespace is never guessed as vanilla.
        assert_eq!(id("minecraft:log", &[("axis", "x")]), Some(BlockStateId(1)));
        assert_eq!(id(":log", &[]), None);
        assert_eq!(id("stone", &[("bogus", "x")]), None);
        assert_eq!(id("custom:stone", &[]), None);
        assert_eq!(id("", &[]), None);
        // The same exact-name win holds for `id_by_properties` itself:
        // `axis=x` is not a state of the exact `log` block, so it must
        // not cross to `minecraft:log`, while the bare spelling still
        // reaches the vanilla block when no exact name is registered.
        assert_eq!(registry.id_by_properties("log", &[("axis", "x")]), None);
        assert_eq!(
            registry.id_by_properties("log", &[("axis", "z")]),
            Some(BlockStateId(3))
        );
        assert_eq!(
            registry.id_by_properties(":log", &[("axis", "x")]),
            Some(BlockStateId(1))
        );
        assert_eq!(registry.id_by_properties("stone", &[]), Some(BlockStateId(0)));
    }
    #[test]
    fn saved_cache_is_bounded_and_registry_local_under_concurrency() {
        let registry = registry();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for i in 0..8300 {
                        let name = format!("unknown:{i}");
                        assert_eq!(registry.saved_state_id(&state(&name, &[])), None);
                    }
                    assert_eq!(
                        registry.saved_state_id(&state("test:log", &[])),
                        Some(BlockStateId(3))
                    );
                });
            }
        });
        assert!(registry.saved_states.read().unwrap().len() <= 8192);
        assert!(SAVED_STATE_SLOTS.load(Ordering::Relaxed) <= 8192);
        let oversized = state(&"x".repeat(129), &[]);
        assert!(!cacheable_saved_state(&oversized));
        let other = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(vec![state("test:log", &[])])),
            ("defaults", Tag::compound([("test:log", Tag::Int(0))])),
        ]))
        .unwrap();
        assert_eq!(
            other.saved_state_id(&state("test:log", &[])),
            Some(BlockStateId(0))
        );
    }
    #[test]
    fn saved_cache_slots_return_when_registry_drops() {
        // The slot counter is process-global and other tests run in
        // parallel, so an attempt can be masked by a concurrent insert
        // (or find the bound momentarily full and retain nothing).
        // Retry: a dropped registry's slot must eventually be seen
        // returning, or the bound fills for the process lifetime and
        // every later registry silently loses the cache.
        for _ in 0..1000 {
            let registry = registry();
            assert_eq!(
                registry.saved_state_id(&state("test:log", &[])),
                Some(BlockStateId(3))
            );
            if registry.saved_states.read().unwrap().len() != 1 {
                drop(registry);
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            let before = SAVED_STATE_SLOTS.load(Ordering::Relaxed);
            drop(registry);
            if SAVED_STATE_SLOTS.load(Ordering::Relaxed) < before {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("dropping a registry never returned its saved-state cache slot");
    }
    #[test]
    fn saved_cache_rejects_oversized_top_level_keys() {
        let registry = registry();
        let entry_with_extra_key = |key_len: usize| {
            let mut map = Compound::new();
            map.insert(JavaString::from("id"), Tag::String("test:log".into()));
            map.insert(
                JavaString::from("properties"),
                Tag::compound([("axis", Tag::String("z".into()))]),
            );
            map.insert(JavaString::from("x".repeat(key_len).as_str()), Tag::Int(1));
            Tag::Compound(map)
        };
        // A key at the bound is cacheable; one past it is not, even
        // though its value is a small scalar and the entry itself
        // still resolves (axis=z) without being retained.
        assert!(cacheable_saved_state(&entry_with_extra_key(128)));
        let oversized = entry_with_extra_key(129);
        assert!(!cacheable_saved_state(&oversized));
        assert_eq!(registry.saved_state_id(&oversized), Some(BlockStateId(4)));
        assert!(
            !registry
                .saved_states
                .read()
                .unwrap()
                .contains_key(&oversized)
        );
    }
    #[test]
    fn saved_cache_property_cap_counts_all_saved_spellings() {
        let registry = registry();
        // One saved entry split across two property spellings: the
        // 16-property retained-size cap counts the entry's property
        // entries in total, so 8 + 8 stays cacheable while 9 + 8
        // does not, even though each compound alone is under the cap.
        let entry = |legacy: usize, bedrock: usize| {
            let props = |count: usize, first: (&str, &str)| {
                let mut map = Compound::new();
                map.insert(
                    JavaString::from(first.0),
                    Tag::String(first.1.into()),
                );
                for i in 1..count {
                    map.insert(
                        JavaString::from(format!("bogus{i}").as_str()),
                        Tag::String("x".into()),
                    );
                }
                Tag::Compound(map)
            };
            Tag::compound([
                ("name", Tag::String("test:door".into())),
                ("Properties", props(legacy, ("open", "true"))),
                ("states", props(bedrock, ("facing", "north"))),
            ])
        };
        assert!(cacheable_saved_state(&entry(8, 8)));
        let oversized = entry(9, 8);
        assert!(!cacheable_saved_state(&oversized));
        // Not retained is not rejected: the entry still resolves
        // (open=true, facing=north), it just takes no cache slot.
        assert_eq!(registry.saved_state_id(&oversized), Some(BlockStateId(7)));
        assert!(
            !registry
                .saved_states
                .read()
                .unwrap()
                .contains_key(&oversized)
        );
    }
    #[test]
    fn saved_cache_classifies_every_saved_spelling_and_rejects_the_rest() {
        let registry = registry();
        let props = || Tag::compound([("axis", Tag::String("z".into()))]);
        // Every name and property spelling, alone and combined, is
        // cacheable; classification is by exact spelling, so the
        // length-first dispatch must not wave a lookalike through as
        // the field it resembles.
        for name_key in ["Name", "name", "id"] {
            assert!(cacheable_saved_state(&Tag::compound([(
                name_key,
                Tag::String("test:log".into()),
            )])));
            for property_key in ["Properties", "states", "properties"] {
                assert!(cacheable_saved_state(&Tag::compound([
                    (name_key, Tag::String("test:log".into())),
                    (property_key, props()),
                ])));
            }
        }
        // A lookalike of a spelling's length is an extra field: a
        // small scalar under it stays cacheable, a compound under it
        // does not, and it never supplies the block name or properties
        // (the real `id` below still resolves axis=z).
        for lookalike in ["ix", "naxe", "Nane", "statex", "propertiez", "Propertiez"] {
            assert!(cacheable_saved_state(&Tag::compound([
                ("id", Tag::String("test:log".into())),
                (lookalike, Tag::Int(1)),
            ])));
            assert!(!cacheable_saved_state(&Tag::compound([
                ("id", Tag::String("test:log".into())),
                (lookalike, props()),
            ])));
        }
        let lookalike_entry = Tag::compound([
            ("id", Tag::String("test:log".into())),
            ("properties", props()),
            ("statex", Tag::Int(1)),
        ]);
        assert!(cacheable_saved_state(&lookalike_entry));
        assert_eq!(registry.saved_state_id(&lookalike_entry), Some(BlockStateId(4)));
        // The field shapes themselves: a name must be a short string,
        // a property field must be a compound of short scalar entries,
        // an extra field must be a small scalar, and a fourth
        // top-level field is not retained however small.
        assert!(!cacheable_saved_state(&Tag::compound([(
            "id",
            Tag::Int(1),
        )])));
        assert!(!cacheable_saved_state(&Tag::compound([
            ("id", Tag::String("test:log".into())),
            ("properties", Tag::String("axis=z".into())),
        ])));
        assert!(!cacheable_saved_state(&Tag::compound([
            ("id", Tag::String("test:log".into())),
            (
                "properties",
                Tag::compound([("axis", Tag::List(vec![]))]),
            ),
        ])));
        let mut oversized_prop_key = Compound::new();
        oversized_prop_key.insert(
            JavaString::from("x".repeat(129).as_str()),
            Tag::String("z".into()),
        );
        assert!(!cacheable_saved_state(&Tag::compound([
            ("id", Tag::String("test:log".into())),
            ("properties", Tag::Compound(oversized_prop_key)),
        ])));
        assert!(!cacheable_saved_state(&Tag::compound([
            ("id", Tag::String("test:log".into())),
            ("extra", props()),
        ])));
        assert!(!cacheable_saved_state(&Tag::compound([
            ("id", Tag::String("test:log".into())),
            ("properties", props()),
            ("version", Tag::Int(1)),
            ("extra", Tag::Int(2)),
        ])));
    }
    #[test]
    fn registry_rejects_states_whose_properties_differ_from_the_default() {
        // The default carries `facing`+`open`; a sibling missing `open`
        // (or carrying an extra name) could never be reached by the
        // candidate-from-default lookups, so loading must reject it
        // instead of silently accepting a corrupt registry.
        for sibling in [
            state("test:door", &[("facing", "east")]),
            state(
                "test:door",
                &[("facing", "east"), ("open", "false"), ("powered", "true")],
            ),
        ] {
            let result = BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![
                        state("test:door", &[("facing", "north"), ("open", "false")]),
                        sibling,
                    ]),
                ),
                ("defaults", Tag::compound([("test:door", Tag::Int(0))])),
            ]));
            assert!(result.is_err(), "inconsistent sibling must be rejected");
        }
        // The same block with a consistent property set still loads.
        assert!(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![
                        state("test:door", &[("facing", "north"), ("open", "false")]),
                        state("test:door", &[("facing", "east"), ("open", "true")]),
                    ]),
                ),
                ("defaults", Tag::compound([("test:door", Tag::Int(0))])),
            ]))
            .is_ok()
        );
    }
    #[test]
    fn registry_validation_handles_interleaved_block_states() {
        // Validation caches the previous state's block (states normally
        // arrive grouped), so interleaved blocks must still validate
        // against their own defaults: a stale cache would compare the
        // log states against the door default's property names and
        // reject this registry, or wave the corrupt variants through.
        let build = |states: Vec<Tag>, defaults: Vec<(&str, i32)>| {
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                (
                    "defaults",
                    Tag::compound(
                        defaults
                            .into_iter()
                            .map(|(name, id)| (name, Tag::Int(id))),
                    ),
                ),
            ]))
        };
        let door = |facing: &str, open: &str| {
            state("test:door", &[("facing", facing), ("open", open)])
        };
        let log = |axis: &str| state("test:log", &[("axis", axis)]);
        let registry = build(
            vec![
                door("north", "false"),
                log("y"),
                door("east", "true"),
                log("z"),
            ],
            vec![("test:door", 0), ("test:log", 1)],
        )
        .unwrap();
        assert_eq!(
            registry.tolerant_state_id("test:door", &[("facing", "east"), ("open", "true")]),
            Some(BlockStateId(2))
        );
        assert_eq!(
            registry.tolerant_state_id("test:log", &[("axis", "z")]),
            Some(BlockStateId(3))
        );
        // An inconsistent state in a later run of its block is still
        // rejected, and a block whose default is missing is still
        // rejected even though its states are not contiguous.
        assert!(
            build(
                vec![
                    door("north", "false"),
                    log("y"),
                    state("test:door", &[("facing", "east")]),
                ],
                vec![("test:door", 0), ("test:log", 1)],
            )
            .is_err()
        );
        assert!(
            build(
                vec![door("north", "false"), log("y"), door("east", "true")],
                vec![("test:door", 0)],
            )
            .is_err()
        );
    }
    #[test]
    fn registry_rejects_duplicate_states_wherever_they_repeat() {
        // The duplicate check shares the id insert's single hash, so a
        // repeat must still be caught whether it follows its original
        // directly or after other blocks' states, while distinct
        // states of one block still load and resolve.
        let build = |states: Vec<Tag>| {
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                (
                    "defaults",
                    Tag::compound([("test:log", Tag::Int(0)), ("test:stone", Tag::Int(1))]),
                ),
            ]))
        };
        let log = |axis: &str| state("test:log", &[("axis", axis)]);
        assert!(build(vec![log("y"), state("test:stone", &[]), log("y")]).is_err());
        assert!(build(vec![log("y"), log("y")]).is_err());
        assert!(build(vec![state("test:stone", &[]), state("test:stone", &[])]).is_err());
        let registry = build(vec![log("y"), state("test:stone", &[]), log("z")]).unwrap();
        assert_eq!(
            registry.tolerant_state_id("test:log", &[("axis", "z")]),
            Some(BlockStateId(2))
        );
        assert_eq!(registry.default_state("test:stone"), Some(BlockStateId(1)));
    }
}

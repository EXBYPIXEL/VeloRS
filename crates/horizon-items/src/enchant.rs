//! Data-driven enchantments (`data/minecraft/enchantment/*.json`): the
//! registry, ordered enchantment tags, `EnchantmentHelper` selection and cost
//! rules used by the enchanting table, display names, and evaluation of the
//! value/attribute effect components (`LevelBasedValue`, `EnchantmentValueEffect`
//! and the loot-condition subset that enchantment requirements use).
//!
//! Bedrock status: this module is the single owner of the live
//! enchantment registry and its output paths. The server seeds the
//! registry in `src/gameplay.rs` (`with_entries`) and every live
//! enchant query there is a call into this module: table costs
//! (`enchantment_cost`; its stack-shaped `enchantment_cost_of`
//! helper is private to this module), Bedrock table/provider
//! selection (`bedrock_available_results`/`bedrock_select`/
//! `bedrock_single_provider` -- the former `src/gameplay.rs`
//! candidate/selection duplicate is deleted; Java loot selection
//! stays `select`/`available_results`/`select_with_value` via
//! `items`), compatibility/curse/primary/applicability, combat and
//! attribute magnitudes (`modify_damage`/`modify_value_with`/
//! `attribute_add`/`attribute_add_f64`/`ignite_seconds`/`level_value`/
//! `apply_value_effect`), curse gates (`has_component`/
//! `prevents_armor_change`), and bookshelf power
//! (`Items::default_enchant_power`, called by server
//! `bookshelf_power` over the catalog's
//! `#minecraft:enchantment_power_provider` block tag; the inline
//! `== "minecraft:bookshelf"` duplicate is deleted).
//! `load_with`/`select`/`modify_value` are live through loot
//! enchantment selection in `items` and trident `modify_value`;
//! `bind_damage_catalog` is live through
//! `Items::bind_component_damage_catalog` (`ingredient_defaults.rs`).
//! Internal helpers (`select_with_value`/`is_primary`/
//! `for_each_attribute_entry`/`condition`/`enchantable_of`/`item_in`/`props`/
//! `tag_members`) are private and reached only through those live
//! paths, so they are not separately live surface.
//! `available_results`/`primary_answers` are `pub(crate)` only
//! because crate tests call them directly (`primary_items` tests,
//! `enchant_select_tests`); their production callers are internal
//! (`select_with_value`, the selection paths), so that visibility
//! is not a live-surface claim either. `tag`/`can_enchant`/
//! `select`/`load_with`/`bind_damage_catalog`/`damage_tags` are
//! `pub(crate)` with real crate production callers in `items.rs`/
//! `ingredient_defaults.rs`/`loot_tags.rs`. Remaining
//! zero-caller surface is `#[cfg(test)]` below
//! (`full_name`/`full_name_in`/`full_name_with`/`tooltip`/
//! `tooltip_text`/`ordered_tooltip`/`enchant_from_provider`/
//! `modifier_rows`/`modify_entity_value`/
//! `modify_unfiltered_value`/`pick_highest_level`/`translate`/
//! `register_damage_effects`/`set_numeric_levels`, plus `load`
//! as `#[cfg(test)] pub(crate)` for `enchant_lang_tests`): Bedrock
//! clients render enchant names from ids (no server tooltip/lore
//! seam), no loot/trade/mob-gear seam names a provider id yet, and
//! nothing registers custom damage effects or flips numeric levels
//! on the Bedrock path, so those stay test-only until a production
//! caller lands -- they are not claimed live.
//! Curse identity is edition-spanning: Bedrock `binding`/
//! `vanishing`, Java `binding_curse`/`vanishing_curse` and this
//! server's `curse_of_*` are one enchantment, resolved
//! exact-entry-first in `get` (so a registry holding either
//! spelling answers every spelling, and a data pack's own
//! `minecraft:binding` still wins its exact name) and by
//! `same_enchant` in tag/compatibility/pool identity.
//! Visibility is compile-enforced to that audit (grep `src/` +
//! `crates/`): registry/provider/definition fields and helpers
//! with no external production reader are private/`pub(crate)`
//! (`description*`/`native_post_attack` are read only by tests;
//! `Enchantment::id` is read only inside this crate, the
//! `providers` map and `EnchantmentProvider` only in this
//! module, and the `tests` sample module only by this crate's
//! tests, so none of them is `pub`).
//! The exception that stays `pub` without an external reader is
//! `EffectContext`'s unset fields: server/trident construct that
//! struct with `..Default::default()`, which requires every field
//! visible; that visibility is not a live-surface claim.
//! `ItemProps` carries only `enchantable`, the one field a live
//! path reads (`enchantable`/`enchantable_of`, seeded by server
//! gameplay and `load_with`): its former `repairable`/`glint`/
//! `rarity`/`trim_material`/`brewing_fuel` fields were written at
//! load and read nowhere in `src/` or `crates/` -- duplicate
//! dead copies of components other owners already answer
//! (`properties::repairable`, `item_data::brewing_fuel`) -- so
//! they are deleted, not kept as dead `pub` surface. The remaining
//! `pub` fields (`list`/`tags`/`entity_tags`/`props` and
//! `Enchantment`'s level/weight/cost/effects) are not demotable:
//! server gameplay seeds `tags`/`entity_tags`/`props` and reads
//! `list` plus those definition fields on the live Bedrock path.
mod holder_sets;
use crate::item_data::Levels;
use crate::items::{ItemStack, Items};
use holder_sets::HolderSetBinding;
#[cfg(test)]
use horizon_client_core::lang;
use horizon_client_core::text::Text;
use horizon_core::random::{LegacyRandom, RandomSource};
use horizon_world::tag_layers::TagLayers;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::Arc,
};
// Only the test-only numeric-levels flag below reads these.
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

impl Items {
    /// Vanilla's enchantment-provider tag gives 1.0; non-members give 0.0.
    /// Parts may override this answer; tag membership is not a separate particle-provider test.
    /// Production caller: server `bookshelf_power` (the Bedrock
    /// catalog seeds the tag with `minecraft:bookshelf`).
    pub fn default_enchant_power(&self, block: &str) -> f32 {
        if self.block_in_tag("minecraft:enchantment_power_provider", &resource_id(block)) {
            1.0
        } else {
            0.0
        }
    }
}

/// Load-owned custom damage effect slots. Installed before resources load.
static DAMAGE_EFFECT_IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Publish registered identifiers before enchantment content is read.
/// Zero callers in the whole tree: no production seam registers custom
/// damage effects, so this is test-only until one lands (the load path
/// still reads the empty registry and refuses unknown custom effects).
#[cfg(test)]
fn register_damage_effects(ids: Vec<String>) {
    assert!(
        DAMAGE_EFFECT_IDS.set(ids).is_ok(),
        "damage effects already registered"
    );
}

/// A value node compiled at content load. Slots never enter content JSON or network data.
/// The payload fields are read by `apply` through `modify_damage`,
/// whose production caller is the melee bonus in `src/gameplay.rs`;
/// nodes are resolved and stored at load so unknown custom effects
/// refuse there.
#[derive(Clone)]
enum DamageValueEffect {
    Builtin(Value),
    AllOf(Vec<Self>),
    Custom {
        slot: usize,
        config: horizon_core::nbt::Tag,
    },
}
impl DamageValueEffect {
    fn resolve(effect: &Value, ids: &[String]) -> Result<Self, String> {
        match bare_type(effect["type"].as_str().unwrap_or("")) {
            "all_of" => effect["effects"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|effect| Self::resolve(effect, ids))
                .collect::<Result<Vec<_>, _>>()
                .map(Self::AllOf),
            kind if kind.is_empty() || !kind.contains(':') || kind.starts_with("minecraft:") => {
                Ok(Self::Builtin(effect.clone()))
            }
            kind => ids
                .iter()
                .position(|id| id == kind)
                .ok_or_else(|| format!("unknown enchantment damage value effect {kind}"))
                .and_then(|slot| {
                    horizon_core::json_nbt::json_to_tag(effect)
                        .map(|config| Self::Custom { slot, config })
                        .map_err(|error| error.to_string())
                }),
        }
    }
    fn is_custom(&self) -> bool {
        match self {
            Self::Custom { .. } => true,
            Self::AllOf(nodes) => nodes.iter().any(Self::is_custom),
            Self::Builtin(_) => false,
        }
    }
    fn apply(
        &self,
        level: u32,
        random: &mut LegacyRandom,
        value: f32,
        custom: &mut impl FnMut(usize, &horizon_core::nbt::Tag, u32, f32) -> f32,
    ) -> f32 {
        match self {
            Self::Builtin(effect) => apply_value_effect(effect, level, random, value),
            Self::AllOf(nodes) => nodes.iter().fold(value, |value, node| {
                node.apply(level, random, value, custom)
            }),
            Self::Custom { slot, config } => {
                let result = custom(*slot, config, level, value);
                // Bound mod output before a subsequent per-unit built-in effect.
                if result.is_nan() {
                    value
                } else {
                    result.clamp(0.0, 1024.0)
                }
            }
        }
    }
}

fn resolve_damage_effects(
    effects: &Value,
    ids: &[String],
) -> Result<Option<Vec<DamageValueEffect>>, String> {
    // The component key is a `ResourceLocation` too: a bare
    // `"damage"` or empty-namespace `":damage"` key means
    // `minecraft:damage` (parse_entry normalizes the stored map
    // the same way, explicit full key first, then empty-namespace,
    // then bare -- the priority read here).
    let damage = if effects.get("minecraft:damage").is_some() {
        &effects["minecraft:damage"]
    } else if effects.get(":damage").is_some() {
        &effects[":damage"]
    } else {
        &effects["damage"]
    };
    let nodes = damage
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| DamageValueEffect::resolve(&entry["effect"], ids))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(nodes
        .iter()
        .any(DamageValueEffect::is_custom)
        .then_some(nodes))
}

/// Levels as numbers in enchantment names ("Sharpness 5"): Horizon's PvP & HUD option, off by
/// default (vanilla's numerals). Its only readers are the test-only
/// name/tooltip surface and nothing flips it in production, so the flag
/// and its setter are test-only too.
#[cfg(test)]
static NUMERIC_LEVELS: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
fn set_numeric_levels(on: bool) {
    NUMERIC_LEVELS.store(on, Ordering::Relaxed);
}

/// A Java codec `int` field (`Codec.INT` / `intRange`): DFU reads
/// the JSON number through `Number.intValue()`, so a float-form
/// integer a generator emitted (`"max_level": 5.0`, `"base": 10.0`)
/// is 5 / 10, truncating any fraction toward zero. Serde's
/// `as_i64`/`as_u64` reject the float form outright, which silently
/// defaulted such a definition's weight, levels, cost windows,
/// anvil cost, provider costs and enchantable value. Saturate
/// past the `i64` range instead of wrapping, as the callers'
/// existing clamps then bound it to the vanilla codec range.
fn codec_int(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    if let Some(u) = v.as_u64() {
        return Some(u.min(i64::MAX as u64) as i64);
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .map(|f| f.trunc().clamp(i64::MIN as f64, i64::MAX as f64) as i64)
}

/// `Enchantment.Cost`: base + per_level_above_first * (level - 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    base: i32,
    per_level: i32,
}
impl Cost {
    fn parse(v: &Value) -> Self {
        // Saturate, never truncate: a data pack's cost past the
        // `i32` range wrapped to the opposite sign through `as`,
        // turning an unreachable window into a free offer.
        let bounded = |field: &str, default: i64| {
            codec_int(&v[field])
                .unwrap_or(default)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        Self {
            base: bounded("base", 1),
            per_level: bounded("per_level_above_first", 0),
        }
    }
    pub fn calculate(self, level: u32) -> i32 {
        // Java `int` arithmetic wraps; a data pack's extreme cost or a
        // level past `i32::MAX` must wrap the same way, not panic in
        // debug builds on the live enchanting-table path.
        self.base
            .wrapping_add(self.per_level.wrapping_mul((level as i32).wrapping_sub(1)))
    }
}
#[derive(Clone, Debug)]
pub struct Enchantment {
    pub(crate) id: Arc<str>,
    /// The name the pinned English map gave at load: the fallback for a
    /// language that has no entry for the key below.
    #[cfg_attr(not(test), allow(dead_code))] // test-only name surface reads it
    pub(crate) description: String,
    /// `description`'s translation key (`enchantment.minecraft.<name>`).
    #[cfg_attr(not(test), allow(dead_code))] // test-only name surface reads it
    description_key: String,
    /// The parsed `description` component (`Enchantment.description`) as the definition wrote it.
    #[cfg_attr(not(test), allow(dead_code))] // no production reader yet
    description_text: Text,
    pub max_level: u32,
    /// `EnchantmentDefinition.min_level` (1 when the file leaves it out).
    min_level: u32,
    pub weight: u32,
    pub anvil_cost: u32,
    pub min_cost: Cost,
    pub max_cost: Cost,
    /// `supported_items` / `primary_items`: item ids or `#tags`.
    supported: Vec<String>,
    primary: Option<Vec<String>>,
    exclusive: HashSet<Arc<str>>,
    slots: Vec<String>,
    pub effects: Value,
    /// Mod-owned post-attack payloads, converted once when the definition loads.
    #[cfg_attr(not(test), allow(dead_code))] // no production reader yet
    native_post_attack: HashMap<usize, Arc<horizon_core::nbt::Tag>>,
}
/// The item component the enchanting rules read. `pub` only so
/// server gameplay can seed the registry's props table; the one
/// reader is [`Enchantments::enchantable`].
#[derive(Clone, Debug, Default)]
pub struct ItemProps {
    /// `minecraft:enchantable.value`.
    pub enchantable: u32,
}
/// An enchantment provider (`EnchantmentProvider`,
/// `data/<namespace>/enchantment_provider/**`), its holder set resolved to
/// enchantment ids in HolderSet order at load.
#[derive(Clone, Debug)]
enum EnchantmentProvider {
    /// `minecraft:single`: one enchantment at a sampled level.
    Single {
        enchantment: Arc<str>,
        level: horizon_world::worldgen::value_provider::IntProvider,
    },
    /// `minecraft:enchantments_by_cost`: `selectEnchantment` at a sampled cost.
    ByCost {
        pool: Vec<Arc<str>>,
        cost: horizon_world::worldgen::value_provider::IntProvider,
    },
    /// `minecraft:enchantments_by_cost_with_difficulty`: `selectEnchantment` at a cost
    /// from `min_cost` spanning `max_cost_span` by the difficulty multiplier.
    ByCostWithDifficulty {
        pool: Vec<Arc<str>>,
        min_cost: i32,
        max_cost_span: i32,
    },
}

/// The providers vanilla registers in code (`VanillaEnchantmentProviders`),
/// before any data pack file replaces one. Their pool is the
/// `#on_mob_spawn_equipment` tag's timeless members, which the loaded tags
/// replace wholesale when the registry loads; an empty snapshot (tests)
/// keeps the rest.
fn vanilla_providers() -> HashMap<String, EnchantmentProvider> {
    use horizon_world::worldgen::value_provider::IntProvider;
    let single = |enchantment: &str, level: i32| EnchantmentProvider::Single {
        enchantment: Arc::from(enchantment),
        level: IntProvider::Constant(level),
    };
    HashMap::from([
        (
            "minecraft:pillager_spawn_crossbow".to_owned(),
            single("minecraft:piercing", 1),
        ),
        (
            "minecraft:raid/pillager_post_wave_3".to_owned(),
            single("minecraft:quick_charge", 1),
        ),
        (
            "minecraft:raid/pillager_post_wave_5".to_owned(),
            single("minecraft:quick_charge", 2),
        ),
        (
            "minecraft:raid/vindicator".to_owned(),
            single("minecraft:sharpness", 1),
        ),
        (
            "minecraft:raid/vindicator_post_wave_5".to_owned(),
            single("minecraft:sharpness", 2),
        ),
        (
            "minecraft:enderman_loot_drop".to_owned(),
            single("minecraft:silk_touch", 1),
        ),
    ])
}
#[derive(Clone)]
pub struct Enchantments {
    pub list: Vec<Enchantment>,
    index: HashMap<Arc<str>, usize>,
    custom_damage: HashMap<Arc<str>, Vec<DamageValueEffect>>,
    /// Enchantment tags in vanilla `HolderSet` order (nested tags expanded in place).
    pub tags: HashMap<String, Vec<Arc<str>>>,
    pub entity_tags: HashMap<String, HashSet<String>>,
    pub(crate) damage_tags: HashMap<String, HashSet<String>>,
    pub props: HashMap<Arc<str>, ItemProps>,
    lang: HashMap<String, String>,
    /// The mods' `isPrimaryItemFor` answers resolved for this snapshot
    /// (`ItemPart::is_primary_item_for`).
    primary_answers: crate::primary_items::PrimaryAnswerTable,
    /// `EnchantmentProvider`s by id: vanilla's code registrations, replaced
    /// file by file by the loaded `enchantment_provider` data.
    providers: HashMap<String, EnchantmentProvider>,
}
impl Default for Enchantments {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            index: HashMap::new(),
            custom_damage: HashMap::new(),
            tags: HashMap::new(),
            entity_tags: HashMap::new(),
            damage_tags: HashMap::new(),
            props: HashMap::new(),
            lang: HashMap::new(),
            primary_answers: Default::default(),
            providers: vanilla_providers(),
        }
    }
}

fn string_list(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .filter_map(|e| e.as_str().map(str::to_owned))
            .collect(),
        _ => vec![],
    }
}
/// A dispatch `type`/`condition` id with vanilla's default
/// namespace applied: the codecs read these as `ResourceLocation`s,
/// so a data pack writing `"type": "add"` or `":add"` (empty
/// namespace, which `ResourceLocation.parse` also defaults) means
/// `minecraft:add`. Matching only the full form silently no-oped
/// such definitions (value effects, requirements, providers,
/// level values). A foreign namespace (`mod:add`) is returned
/// untouched and still matches nothing built-in.
fn bare_type(id: &str) -> &str {
    id.strip_prefix("minecraft:")
        .or_else(|| id.strip_prefix(':'))
        .unwrap_or(id)
}

/// The stored form of a `ResourceLocation` a caller named: a bare
/// `"damage"` or empty-namespace `":damage"` means
/// `minecraft:damage`, as `parse_entry` stores effect-component
/// keys and the identifier owner canonicalizes tag entries.
/// Read-side lookups must apply the same default namespace, or a
/// bare/empty-namespace component/attribute/enchantment name
/// silently matches nothing.
fn resource_id(id: &str) -> std::borrow::Cow<'_, str> {
    if id.is_empty() {
        std::borrow::Cow::Borrowed(id)
    } else if let Some(path) = id.strip_prefix(':') {
        std::borrow::Cow::Owned(format!("minecraft:{path}"))
    } else if id.contains(':') {
        std::borrow::Cow::Borrowed(id)
    } else {
        std::borrow::Cow::Owned(format!("minecraft:{id}"))
    }
}

/// A row of a seeded tag table (`tags`/`entity_tags`/
/// `damage_tags`, the pub tables server gameplay fills, and
/// the `item_tags`/ordered block/fluid/biome/structure tables
/// an [`EffectContext`] carries) by tag name: the canonical
/// `minecraft:` row first, then the empty-namespace row, then
/// the bare one -- the spelling priority `props` already
/// applies to its seeded rows. A
/// direct seeder keying a vanilla tag bare (`in_enchanting_table`)
/// or empty-namespace stored a row the canonical-only lookup
/// matched nothing against, so the treasure gate filtered
/// every candidate out of the enchanting table and bare
/// entity/damage tag rows made their requirements never fire.
/// A foreign namespace never falls back to the bare row, which
/// is vanilla's.
fn seeded_tag<'a, V>(map: &'a HashMap<String, V>, name: &str) -> Option<&'a V> {
    seeded_lookup(map, name)
}

/// [`seeded_tag`]'s lookup for any seeded table (`props` keys
/// its rows by `Arc<str>`, the tag tables by `String`): the
/// canonical `minecraft:` row first, then the empty-namespace
/// row, then the bare one, a foreign namespace never falling
/// back to vanilla's bare row. This runs per combat/condition
/// evaluation and per `enchantable` read, and the former form
/// allocated on every bare/empty-namespace name (the canonical
/// `resource_id` string) and again on every canonical miss
/// (the `:{bare}` fallback string) -- exactly the seeded
/// spellings the fallback exists for. Build those short keys
/// in a stack buffer instead (the `get` pattern), allocating
/// only past the buffer; the keys looked up, and their order,
/// are unchanged in every spelling.
fn seeded_lookup<'a, K, V>(map: &'a HashMap<K, V>, name: &str) -> Option<&'a V>
where
    K: std::borrow::Borrow<str> + Eq + std::hash::Hash,
{
    fn prefixed<'a, K, V>(map: &'a HashMap<K, V>, prefix: &str, rest: &str) -> Option<&'a V>
    where
        K: std::borrow::Borrow<str> + Eq + std::hash::Hash,
    {
        let len = prefix.len() + rest.len();
        let mut buffer = [0u8; 128];
        if len > buffer.len() {
            return map.get(&*format!("{prefix}{rest}"));
        }
        buffer[..prefix.len()].copy_from_slice(prefix.as_bytes());
        buffer[prefix.len()..len].copy_from_slice(rest.as_bytes());
        // The prefix is ASCII and `rest` is a slice of the
        // `&str` name, so the key is always valid UTF-8.
        std::str::from_utf8(&buffer[..len])
            .ok()
            .and_then(|key| map.get(key))
    }
    if name.is_empty() || (name.contains(':') && !name.starts_with(':')) {
        if let Some(value) = map.get(name) {
            return Some(value);
        }
        let bare = name.strip_prefix("minecraft:")?;
        prefixed(map, ":", bare).or_else(|| map.get(bare))
    } else {
        let path = name.strip_prefix(':').unwrap_or(name);
        prefixed(map, "minecraft:", path)
            .or_else(|| prefixed(map, ":", path))
            .or_else(|| map.get(path))
    }
}

/// The curse an enchantment name belongs to, across editions:
/// Bedrock writes `binding`/`vanishing`, Java data writes
/// `binding_curse`/`vanishing_curse`, and the Bedrock-seeded
/// registry stores `curse_of_binding`/`curse_of_vanishing`.
/// All three spellings (bare, empty-namespace or `minecraft:`)
/// are one enchantment; a foreign namespace (`test:binding`)
/// is a mod's own entry and belongs to no curse. The one owner
/// of that identity: `get` resolves it exact-entry-first, and
/// tag/compatibility/pool checks compare through
/// [`same_enchant`]. Mapping only towards `curse_of_*` (the
/// former Bedrock-selection helper) missed every curse in a
/// Java-loaded registry, whose entries are `*_curse`.
fn curse_alias(name: &str) -> Option<&'static str> {
    match bare_type(name) {
        "binding" | "binding_curse" | "curse_of_binding" => Some("curse_of_binding"),
        "vanishing" | "vanishing_curse" | "curse_of_vanishing" => Some("curse_of_vanishing"),
        _ => None,
    }
}

/// A `ResourceLocation` as its (namespace, path) pair with the
/// default namespace applied, without allocating the stored form
/// [`resource_id`] builds for a bare/empty-namespace name: this
/// pair is equal exactly when the stored forms are (the empty id
/// stays its own pair, distinct from `minecraft:`).
fn canonical_id(id: &str) -> (&str, &str) {
    if id.is_empty() {
        return ("", "");
    }
    match id.split_once(':') {
        Some(("", path)) => ("minecraft", path),
        Some(pair) => pair,
        None => ("minecraft", id),
    }
}

/// Whether two enchantment names are the same enchantment: the
/// same `ResourceLocation`, or two spellings of one curse.
fn same_enchant(a: &str, b: &str) -> bool {
    canonical_id(a) == canonical_id(b)
        || curse_alias(a).is_some_and(|alias| Some(alias) == curse_alias(b))
}

/// `minecraft`'s tags of `registry` under `data` (`data/minecraft`).
fn read_tag_dir(
    data: &Path,
    registry: &str,
    overlay: &horizon_world::loot::PackOverlay,
) -> HashMap<String, TagLayers> {
    read_tag_dir_in(data, "minecraft", registry, overlay)
}
/// The resource root's `data/` namespaces other than `minecraft`, in name
/// order: content mods' files land there (`horizon_client::mod_content`'s
/// overlay), as a data pack's namespaces do in `RegistryDataLoader`.
fn other_namespaces(root: &Path) -> Vec<String> {
    let mut out = horizon_world::json_folder::namespaces(&root.join("data"));
    out.retain(|ns| ns != "minecraft");
    out
}
/// The tag files of `data/<namespace>/tags/<registry>/` (`data` is
/// `data/<namespace>`), less those a pack's filter hides.
fn read_tag_dir_in(
    data: &Path,
    namespace: &str,
    registry: &str,
    overlay: &horizon_world::loot::PackOverlay,
) -> HashMap<String, TagLayers> {
    let Ok(folder) = horizon_world::json_folder::read(&data.join("tags").join(registry)) else {
        return HashMap::new();
    };
    folder
        .files
        .iter()
        .filter(|file| !overlay.hides(namespace, &format!("tags/{registry}/{}.json", file.name)))
        .filter_map(|file| {
            let v = serde_json::from_slice::<Value>(file.bytes().ok()?).ok()?;
            Some((
                format!("{namespace}:{}", file.name),
                TagLayers::from_file(&v),
            ))
        })
        .collect()
}
/// Roman numerals as in `enchantment.level.N` (falls back to the number).
pub fn level_name(level: u32) -> String {
    const NAMES: [&str; 10] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    NAMES
        .get(level.wrapping_sub(1) as usize)
        .map_or_else(|| level.to_string(), |s| (*s).to_owned())
}

/// A holder set (`#tag`, one id, or a list of both) resolved against the
/// loaded enchantment tags, in HolderSet order. The one resolver for
/// every enchantment holder set read here: provider pools and
/// `exclusive_set` alike (a `#tag` inside a list expands in place;
/// keeping it literal never matched an enchantment id, so a
/// list-form `exclusive_set` silently excluded nothing).
fn holder_set_ids(v: &Value, tags: &HashMap<String, Vec<Arc<str>>>) -> Vec<Arc<str>> {
    let one = |entry: &str, out: &mut Vec<Arc<str>>| {
        if let Some(tag) = entry.strip_prefix('#') {
            // Holder-set entries are ResourceLocations: a bare
            // `#exclusive_set/damage` / `sharpness` means the
            // `minecraft:` form the tag table and registry store.
            // Comparing/storing them literally made a bare
            // exclusive_set exclude nothing and a bare provider
            // pool match no enchantment.
            if let Some(members) = seeded_tag(tags, tag) {
                // Members are ResourceLocations too: a tag seeded
                // with a bare/`:`-prefixed member names the
                // `minecraft:` holder, as `in_tag` already reads
                // it. Keeping the stored spelling let one holder
                // enter a provider pool twice (bare through the
                // tag, full directly), doubling its pick weight.
                out.extend(
                    members
                        .iter()
                        .map(|member| Arc::from(&*resource_id(member))),
                );
            }
        } else {
            out.push(Arc::from(&*resource_id(entry)));
        }
    };
    let mut out = Vec::new();
    match v {
        Value::String(id) => one(id, &mut out),
        Value::Array(list) => {
            for entry in list.iter().filter_map(Value::as_str) {
                one(entry, &mut out);
            }
        }
        _ => {}
    }
    out
}
/// One `enchantment_provider` file (`EnchantmentProviderTypes`' codecs);
/// `None` for a file no vanilla type reads, which keeps the registration
/// already there.
fn parse_provider(v: &Value, tags: &HashMap<String, Vec<Arc<str>>>) -> Option<EnchantmentProvider> {
    use horizon_world::worldgen::value_provider::IntProvider;
    let int_provider =
        |field: &str| -> Option<IntProvider> { IntProvider::from_json(&v[field].to_string()).ok() };
    // `enchantments` is a required holder set in both by-cost
    // codecs: a missing/malformed one is a file vanilla does not
    // read (`None`, keeping the registration already there, as a
    // missing `cost`/`min_cost` already does), not an explicit
    // empty pool -- resolving it through `holder_set_ids` alone
    // silently replaced a working provider with one that enchants
    // nothing. An explicit `[]` stays a readable empty pool.
    let pool = || -> Option<Vec<Arc<str>>> {
        match &v["enchantments"] {
            Value::String(_) => Some(holder_set_ids(&v["enchantments"], tags)),
            Value::Array(list) if list.iter().all(Value::is_string) => {
                Some(holder_set_ids(&v["enchantments"], tags))
            }
            _ => None,
        }
    };
    // The registered dispatch names are
    // `enchantments_by_cost`/`enchantments_by_cost_with_difficulty`
    // (bare forms take the `minecraft:` namespace through
    // `bare_type`): matching `by_cost` instead made every vanilla
    // by-cost provider file -- `mob_spawn_equipment`, the trade
    // providers -- parse to `None`, so `load_with` kept the code
    // registration (or nothing) and the file's pool/cost never
    // landed.
    match bare_type(v["type"].as_str().unwrap_or("")) {
        "single" => Some(EnchantmentProvider::Single {
            enchantment: Arc::from(&*resource_id(v["enchantment"].as_str()?)),
            level: int_provider("level")?,
        }),
        "enchantments_by_cost" => Some(EnchantmentProvider::ByCost {
            pool: pool()?,
            cost: int_provider("cost")?,
        }),
        "enchantments_by_cost_with_difficulty" => Some(EnchantmentProvider::ByCostWithDifficulty {
            pool: pool()?,
            // Saturate, never truncate (as in `Cost::parse`):
            // 2^32+5 wrapped through `as i32` to a near-free
            // min_cost, and a wrapped span inverted the range.
            min_cost: codec_int(&v["min_cost"])?
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            max_cost_span: codec_int(&v["max_cost_span"])?
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        }),
        _ => None,
    }
}

fn description_component(id: &str, description: &Value) -> Text {
    if description.is_null() {
        Text::literal(id.trim_start_matches("minecraft:").replace('_', " "))
    } else {
        horizon_client_core::scoreboard::comp_text(description)
    }
}

/// One registry entry from its definition (`Enchantment.DIRECT_CODEC`).
fn parse_entry(
    id: &str,
    v: &Value,
    tags: &HashMap<String, Vec<Arc<str>>>,
    lang: &HashMap<String, String>,
) -> crate::Result<Enchantment> {
    // The definition itself is an object (`Enchantment.DIRECT_CODEC`):
    // a non-object one (a number, a string, a list, `null`) indexed
    // to `null` for every field below, so each malformed-field
    // refusal read it as absent and it loaded as an identity-only
    // entry -- a registry row `get` resolves and selection weighs,
    // for a definition vanilla refuses at load. An explicit `{}`
    // stays that identity-only entry.
    if !v.is_object() {
        return Err(format!("enchantment {id}: definition must be an object").into());
    }
    if let Some(field) = ["supported_items", "primary_items", "exclusive_set"]
        .into_iter()
        .find(|field| v[*field].is_object())
    {
        return Err(format!(
            "enchantment {id} {field}: holder-set object has no owning registry binding"
        )
        .into());
    }
    // `exclusive_set` is a holder set (one id, one `#tag`, or a
    // list of them): a present-but-malformed one (a number, a
    // bool, a list with a non-string entry `holder_set_ids`
    // would drop) is a definition vanilla refuses at load, not
    // an empty set -- resolving it to nothing made the
    // enchantment compatible with everything it was meant to
    // exclude on the live table/anvil conflict check. Absent
    // or `null` stays the optional field's empty set, and an
    // explicit `[]` stays exactly that.
    if let Some(exclusive) = v.get("exclusive_set")
        && !exclusive.is_null()
        && !exclusive.is_string()
        && !exclusive
            .as_array()
            .is_some_and(|list| list.iter().all(Value::is_string))
    {
        return Err(format!(
            "enchantment {id} exclusive_set: holder set must be an id, a #tag, or a list of them"
        )
        .into());
    }
    // `supported_items` is the same holder-set shape, with the
    // same refusal: a present-but-malformed one (a number, a
    // bool, a list with a non-string entry `string_list` would
    // drop) resolved to an empty/partial set, so the
    // enchantment silently applied to nothing (or only part of
    // its items) on the live table/anvil/provider paths --
    // indistinguishable from an identity-only entry. Absent or
    // `null` stays that identity-only empty set, and an
    // explicit `[]` stays exactly that.
    if let Some(supported) = v.get("supported_items")
        && !supported.is_null()
        && !supported.is_string()
        && !supported
            .as_array()
            .is_some_and(|list| list.iter().all(Value::is_string))
    {
        return Err(format!(
            "enchantment {id} supported_items: holder set must be an id, a #tag, or a list of them"
        )
        .into());
    }
    // `effects` is the component map itself, with the same
    // refusal: a present-but-malformed one (a number, a bool, a
    // list, a bare string) stored verbatim below, so every
    // reader indexed it to nothing and the enchantment was
    // offered on the live table/anvil/provider paths while
    // silently doing nothing -- indistinguishable from an
    // identity-only entry. Absent or `null` stays that
    // identity-only empty map, and an explicit `{}` stays
    // exactly that.
    if let Some(effects) = v.get("effects")
        && !effects.is_null()
        && !effects.is_object()
    {
        return Err(format!(
            "enchantment {id} effects: effect components must be an object"
        )
        .into());
    }
    // `min_cost`/`max_cost` are `Enchantment.Cost` objects, with
    // the same refusal: a present-but-malformed one (a bare
    // number, a string, a list, or a non-number `base`/
    // `per_level_above_first`) read through `Cost::parse` as
    // base 1 / per-level 0, so a definition meaning a minimum
    // cost of 30 was offered at its maximum level from modified
    // level 1 on the Bedrock min-cost-only table path.
    // Absent/`null` (and an absent/`null` inner field) stays
    // the identity-only default `Cost::parse` already gives.
    for field in ["min_cost", "max_cost"] {
        if let Some(cost) = v.get(field)
            && !cost.is_null()
            && !(cost.is_object()
                && ["base", "per_level_above_first"].iter().all(|key| {
                    cost.get(key)
                        .is_none_or(|n| n.is_null() || codec_int(n).is_some())
                }))
        {
            return Err(format!(
                "enchantment {id} {field}: cost must be an object with numeric base/per_level_above_first"
            )
            .into());
        }
    }
    // The definition's numeric fields are codec `int`s, with
    // the same refusal: a present-but-malformed one (a string
    // `"5"`, a bool, a list) read through `codec_int` below as
    // absent, so `max_level`/`weight`/`min_level` silently
    // defaulted to 1 and `anvil_cost` to 0 -- a definition
    // meaning level 5 at anvil cost 4 was offered as a
    // level-1 enchantment the anvil applied for free.
    // Absent/`null` stays the identity-only default below,
    // and a float-form number stays the codec `int` Java
    // reads (`codec_int`).
    for field in ["weight", "max_level", "min_level", "anvil_cost"] {
        if let Some(number) = v.get(field)
            && !number.is_null()
            && codec_int(number).is_none()
        {
            return Err(format!(
                "enchantment {id} {field}: definition number must be numeric"
            )
            .into());
        }
    }
    // Effect component keys are `ResourceLocation`s: a bare
    // `"damage"`/`"post_attack"` or empty-namespace `":damage"`
    // key means the `minecraft:` form every reader below (and
    // the live magnitude paths) looks up. A definition naming
    // several forms keeps the explicit full key, then the
    // empty-namespace one, then the bare one -- the priority
    // `resolve_damage_effects` reads the raw map with, so the
    // compiled custom nodes and the stored entries never come
    // from different spellings of the component.
    let effects = match v["effects"].as_object() {
        Some(map) => {
            let mut normalized = serde_json::Map::new();
            // Full keys first, so they win over a defaulted twin
            // whatever the map's iteration order.
            for (key, value) in map
                .iter()
                .filter(|(k, _)| k.contains(':') && !k.starts_with(':'))
            {
                normalized.insert(key.clone(), value.clone());
            }
            for (key, value) in map.iter().filter(|(k, _)| k.starts_with(':')) {
                normalized
                    .entry(resource_id(key).into_owned())
                    .or_insert_with(|| value.clone());
            }
            for (key, value) in map.iter().filter(|(k, _)| !k.contains(':')) {
                normalized
                    .entry(resource_id(key).into_owned())
                    .or_insert_with(|| value.clone());
            }
            Value::Object(normalized)
        }
        None => v["effects"].clone(),
    };
    let native_post_attack = effects["minecraft:post_attack"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, e)| {
            e["effect"]["type"].as_str().is_some_and(|k| {
                k.contains(':') && !k.starts_with("minecraft:") && !k.starts_with(':')
            })
        })
        .map(|(i, e)| {
            horizon_core::json_nbt::json_to_tag(&e["effect"]).map(|tag| (i, Arc::new(tag)))
        })
        .collect::<Result<HashMap<_, _>, _>>()
        .map_err(|error| format!("{id}: {error}"))?;
    let exclusive = holder_set_ids(&v["exclusive_set"], tags);
    let key = v["description"]["translate"].as_str().unwrap_or("");
    let description_text = description_component(id, &v["description"]);
    let description = lang.get(key).cloned().unwrap_or_else(|| {
        // A data pack's entry may name itself with a literal component
        // rather than a translation key.
        if key.is_empty() && !v["description"].is_null() {
            description_text.plain()
        } else {
            id.trim_start_matches("minecraft:").replace('_', " ")
        }
    });
    // Vanilla's codec ranges (`EnchantmentDefinition`): weight
    // 1..=1024, levels 1..=255. Clamp instead of truncating
    // through `as u32`: 2^32+5 read as max_level 5, and a merely
    // huge max_level made the selection scans walk billions of
    // levels on the live table path. `anvil_cost` saturates at
    // `i32::MAX`, the widest the Bedrock boundary casts it to.
    let bounded = |field: &str, default: i64, max: i64| {
        codec_int(&v[field]).unwrap_or(default).clamp(1, max) as u32
    };
    let max_level = bounded("max_level", 1, 255);
    Ok(Enchantment {
        native_post_attack,
        id: Arc::from(id),
        description,
        description_key: key.to_owned(),
        description_text,
        max_level,
        min_level: bounded("min_level", 1, 255).min(max_level),
        weight: bounded("weight", 1, 1024),
        anvil_cost: codec_int(&v["anvil_cost"])
            .unwrap_or(0)
            .clamp(0, i64::from(i32::MAX)) as u32,
        min_cost: Cost::parse(&v["min_cost"]),
        max_cost: Cost::parse(&v["max_cost"]),
        supported: string_list(&v["supported_items"]),
        // `primary_items` is optional: a null/malformed scalar is
        // absent (fall back to `supported_items`), not an explicit
        // empty holder set -- reading it as `Some([])` made the
        // enchantment primary for nothing, so selection never
        // offered it. A list with a non-string entry is malformed
        // the same way: `string_list` dropping that entry left a
        // partial set, or `Some([])` when it was the only entry.
        // An explicit `[]` still means exactly that.
        primary: v
            .get("primary_items")
            .filter(|p| {
                p.is_string()
                    || p.as_array()
                        .is_some_and(|list| list.iter().all(Value::is_string))
            })
            .map(string_list),
        exclusive: exclusive.into_iter().collect(),
        slots: string_list(&v["slots"]),
        effects,
    })
}

impl Enchantments {
    /// Use the same frozen registry and resolved tags as player damage.
    pub(crate) fn bind_damage_catalog(&mut self, catalog: &horizon_world::damage_source::Catalog) {
        self.damage_tags = catalog
            .tags()
            .map(|tag| {
                (
                    tag.to_owned(),
                    catalog.tag_members(tag).map(str::to_owned).collect(),
                )
            })
            .collect();
    }
    /// Refuse the load if a mod effect payload cannot be represented as NBT.
    /// Errors identify the enchantment; arbitrary JSON payloads had no prior refusal message.
    #[cfg(test)]
    pub(crate) fn load(
        root: &Path,
        defaults: &horizon_world::item_defaults::ItemDefaults,
    ) -> crate::Result<Self> {
        Self::load_with(root, &horizon_world::loot::PackOverlay::NONE, defaults)
    }
    /// `RegistryDataLoader.load`: load from a resource root; `overlay` (world-pack content
    /// files) overrides definitions and joins enchantment tags in pack order, a
    /// `replace` file dropping the lower sources' (`TagLoader.load`).
    pub(crate) fn load_with(
        root: &Path,
        overlay: &horizon_world::loot::PackOverlay,
        defaults: &horizon_world::item_defaults::ItemDefaults,
    ) -> crate::Result<Self> {
        let data = root.join("data/minecraft");
        let mut raw_tags = read_tag_dir(&data, "enchantment", overlay);
        let namespaces = other_namespaces(root);
        // Mods' own enchantment tags (`data/<ns>/tags/enchantment/`): an
        // `exclusive_set` or a tag of the mod's enchantments.
        for ns in &namespaces {
            let dir = root.join("data").join(ns);
            for (id, values) in read_tag_dir_in(&dir, ns, "enchantment", overlay) {
                raw_tags.insert(id, values);
            }
        }
        for (id, files) in overlay.tag_kind("enchantment") {
            for bytes in files {
                let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
                    continue;
                };
                raw_tags.entry(id.clone()).or_default().push(&v);
            }
        }
        // The enchantments are a data-driven registry: only the `#tag`
        // references are checked, not the elements.
        let tags: HashMap<String, Vec<Arc<str>>> = TagLayers::resolve_all(raw_tags, |_| true)
            .into_iter()
            .map(|(id, members)| (id, members.into_iter().map(Arc::from).collect()))
            .collect();
        let unordered = |raw| {
            TagLayers::resolve_all(raw, |_| true)
                .into_iter()
                .map(|(id, members)| (id, members.into_iter().collect()))
                .collect::<HashMap<String, HashSet<String>>>()
        };
        // The game's own files less what a pack's filter hides, with the packs' layers over them.
        let entity_tags = crate::items::load_tags(root, "entity_type", overlay)?;
        let damage_tags = match horizon_world::damage_source::Catalog::load(root, overlay) {
            Ok(catalog) => catalog
                .tags()
                .map(|tag| {
                    (
                        tag.to_owned(),
                        catalog.tag_members(tag).map(str::to_owned).collect(),
                    )
                })
                .collect(),
            // Small tools/fixtures may not carry the prepared catalog.
            Err(_) => unordered(read_tag_dir(&data, "damage_type", overlay)),
        };
        // The registry lists entries sorted by id, like the data-pack loader.
        let mut files: BTreeMap<String, Value> =
            crate::items::data_files(root, "enchantment", overlay)
                .into_iter()
                .collect();
        if files.values().any(HolderSetBinding::needed) {
            let binding =
                HolderSetBinding::load(root, overlay, defaults, files.keys().cloned().collect())?;
            for (id, value) in &mut files {
                binding.bind(id, value)?;
            }
        }
        let read_lang = |path: &Path| {
            let mut map = HashMap::new();
            if let Ok(b) = horizon_core::prepared_files::read(path) {
                horizon_client_core::lang::read_lang_file(&b, &mut map);
            }
            map
        };
        let mut lang: HashMap<String, String> =
            read_lang(&root.join("assets/minecraft/lang/en_us.json"))
                .into_iter()
                .filter(|(k, _)| {
                    k.starts_with("enchantment.")
                        || k.starts_with("attribute.")
                        || k.starts_with("item.modifiers.")
                        || k.starts_with("effect.")
                        || k.starts_with("item.minecraft.potion")
                        || k.starts_with("item.minecraft.splash_potion")
                        || k.starts_with("item.minecraft.lingering_potion")
                        || k.starts_with("item.minecraft.tipped_arrow")
                        || k.starts_with("item.minecraft.firework_rocket.")
                        || k.starts_with("item.minecraft.firework_star.")
                        || k.starts_with("trim_")
                        || k.starts_with("potion.")
                        || k.starts_with("container.")
                        || k.starts_with("merchant.")
                        || k.starts_with("entity.minecraft.")
                        || k.starts_with("gui.recipebook.")
                        || k.starts_with("gui.togglable_slot")
                        || k.starts_with("block.minecraft.banner.")
                        || k.starts_with("recipe.toast.")
                })
                .collect();
        for ns in &namespaces {
            for (k, v) in read_lang(&root.join("assets").join(ns).join("lang/en_us.json")) {
                if k.starts_with("enchantment.") {
                    lang.entry(k).or_insert(v);
                }
            }
        }
        let mut custom_damage = HashMap::new();
        let list = files
            .iter()
            .filter_map(|(id, v)| {
                match resolve_damage_effects(
                    &v["effects"],
                    DAMAGE_EFFECT_IDS.get().map_or(&[], Vec::as_slice),
                ) {
                    Ok(Some(nodes)) => {
                        custom_damage.insert(Arc::from(id.as_str()), nodes);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        eprintln!("enchantment {id}: {error}");
                        return None;
                    }
                }
                Some(parse_entry(id, v, &tags, &lang))
            })
            .collect::<crate::Result<Vec<_>>>()?;
        let index = list
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.clone(), i))
            .collect();
        let mut props = HashMap::new();
        // Defaults projected by a Bedrock catalog may key an
        // item bare (`diamond_sword`) or empty-namespace
        // (`:diamond_sword`); `props` reads the canonical
        // `minecraft:` form, so storing the key verbatim
        // silently zeroed that item's enchantability on the
        // loot/table selection paths. When several spellings of
        // one item are present the explicit full id wins, then
        // empty-namespace, then bare -- the priority every other
        // spelling reader here applies (`parse_entry`,
        // `entity_subpredicate`). That cannot ride on the
        // entries' id order: a bare `netherite_sword`/`trident`
        // sorts after `minecraft:netherite_sword` and overwrote
        // the full-id row (and a bare row likewise overwrote
        // its empty-namespace twin), so insert in spelling
        // order instead.
        for rank in 0..3 {
            for (id, c) in defaults.entries() {
                let spelling = if id.starts_with(':') {
                    1
                } else if id.contains(':') {
                    2
                } else {
                    0
                };
                if spelling != rank {
                    continue;
                }
                props.insert(
                    Arc::from(&*resource_id(id)),
                    ItemProps {
                        enchantable: codec_int(&c["minecraft:enchantable"]["value"])
                            .unwrap_or(0)
                            .clamp(0, i64::from(i32::MAX)) as u32,
                    },
                );
            }
        }
        // `enchantment_provider` files over vanilla's code registrations,
        // their holder sets resolved against the tags loaded above.
        let mut providers = vanilla_providers();
        for (id, v) in crate::items::data_files(root, "enchantment_provider", overlay) {
            if let Some(provider) = parse_provider(&v, &tags) {
                providers.insert(id, provider);
            }
        }
        Ok(Self {
            list,
            index,
            custom_damage,
            tags,
            entity_tags,
            damage_tags,
            props,
            lang,
            primary_answers: Default::default(),
            providers,
        })
    }
    /// The `isPrimaryItemFor` answers installed for this snapshot
    /// ([`crate::primary_items`]); selection reads them through here.
    /// `pub(crate)` only for crate tests; production reads are internal.
    pub(crate) fn primary_answers(&self) -> &crate::primary_items::PrimaryAnswerTable {
        &self.primary_answers
    }
    pub fn get(&self, id: &str) -> Option<&Enchantment> {
        // Registry keys are full ResourceLocations; a bare name
        // (`sharpness`, as Bedrock boundaries and data packs
        // write it) is the `minecraft:` entry, not a miss that
        // silently zeroes every magnitude read through here.
        // This is the hot lookup behind every magnitude and
        // selection read, and a bare/empty-namespace name used
        // to allocate its canonical `String` on every call:
        // build that short canonical form in a stack buffer
        // instead (the `item_matches` pattern), allocating
        // through `resource_id` only past the buffer. The key
        // looked up is exactly `resource_id(id)` in every
        // spelling -- the empty id stays its own key, distinct
        // from `minecraft:` -- so the answer is unchanged.
        let found = if id.is_empty() || (id.contains(':') && !id.starts_with(':')) {
            self.index.get(id)
        } else {
            let path = id.strip_prefix(':').unwrap_or(id);
            let canonical_len = "minecraft:".len() + path.len();
            let mut buffer = [0u8; 128];
            if canonical_len > buffer.len() {
                self.index.get(&*resource_id(id))
            } else {
                buffer[.."minecraft:".len()].copy_from_slice(b"minecraft:");
                buffer["minecraft:".len()..canonical_len].copy_from_slice(path.as_bytes());
                match std::str::from_utf8(&buffer[..canonical_len]) {
                    Ok(canonical) => self.index.get(canonical),
                    // Unreachable: the prefix is ASCII and `path`
                    // is a slice of the `&str` id.
                    Err(_) => None,
                }
            }
        };
        if let Some(&i) = found {
            return Some(&self.list[i]);
        }
        // A curse named in another edition's spelling is the
        // entry this registry holds under its own spelling
        // (`binding` for a Java-loaded `binding_curse`, and the
        // reverse on the Bedrock-seeded registry). Exact entry
        // first, above, so a data pack's own `minecraft:binding`
        // is never shadowed by the alias.
        let forms: [&str; 3] = match curse_alias(id)? {
            "curse_of_binding" => [
                "minecraft:curse_of_binding",
                "minecraft:binding_curse",
                "minecraft:binding",
            ],
            _ => [
                "minecraft:curse_of_vanishing",
                "minecraft:vanishing_curse",
                "minecraft:vanishing",
            ],
        };
        forms
            .iter()
            .find_map(|form| self.index.get(*form))
            .map(|&i| &self.list[i])
    }
    /// The table a client plays a server with: this one and the server's
    /// entries it lacks (a data pack's), from the definitions the registry
    /// sync sent; `None` when there are none. The names then come from the
    /// entries' own `description`, as `Enchantment.getFullname` reads it.
    pub fn with_entries<'a>(
        &self,
        entries: impl IntoIterator<Item = (&'a str, &'a Value)>,
    ) -> crate::Result<Option<Self>> {
        let mut table = None::<Self>;
        for (id, v) in entries {
            // A synced entry named bare (`sharpness`) is the
            // `minecraft:` registry entry every lookup reads.
            // Borrow the `Cow`: a full id needs no owned copy
            // (`into_owned` cloned it per synced entry anyway).
            let id_cow = resource_id(id);
            let id = &*id_cow;
            // A registry holds each id once: an entry repeated in
            // this same batch (bare and full form included) is the
            // entry already taken, not a second row -- a duplicate
            // row in `list` would double its weighted-pick chance
            // in Bedrock table/provider selection, which iterates
            // the list, while `get` read only the last copy.
            if self.index.contains_key(id)
                || table
                    .as_ref()
                    .is_some_and(|t| t.index.contains_key(id))
            {
                continue;
            }
            let nodes = match resolve_damage_effects(
                &v["effects"],
                DAMAGE_EFFECT_IDS.get().map_or(&[], Vec::as_slice),
            ) {
                Ok(nodes) => nodes,
                Err(error) => {
                    eprintln!("synced enchantment {id}: {error}; retaining display definition");
                    None
                }
            };
            let t = table.get_or_insert_with(|| self.clone());
            let e = parse_entry(id, v, &t.tags, &t.lang)?;
            if let Some(nodes) = nodes {
                t.custom_damage.insert(e.id.clone(), nodes);
            }
            t.index.insert(e.id.clone(), t.list.len());
            t.list.push(e);
        }
        Ok(table)
    }
    /// The longest `minecraft:ignite` the attacker's `minecraft:post_attack`
    /// effects (Fire Aspect) set on the victim, in seconds: the effects whose
    /// requirements hold for `ctx` (0 when none).
    pub fn ignite_seconds(
        &self,
        enchants: &[(Arc<str>, u32)],
        ctx: &EffectContext<'_>,
        random: &mut LegacyRandom,
    ) -> f32 {
        let mut seconds = 0.0f32;
        for (id, level) in enchants {
            let Some(def) = self.get(id) else { continue };
            for effect in def.effects["minecraft:post_attack"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let mut scoped = *ctx;
                scoped.enchantment_level = *level;
                if effect["enchanted"] != "attacker"
                    || effect["affected"] != "victim"
                    || !effect
                        .get("requirements")
                        .is_none_or(|r| self.condition(r, *level, &scoped, random))
                {
                    continue;
                }
                // An entity effect may nest under `minecraft:all_of`
                // (`EnchantmentEntityEffect.AllOf`); reading only the
                // top level silently dropped an ignite written that
                // way. The entry's requirements gate the whole nest,
                // as vanilla evaluates them once for the entry.
                fn ignite_duration(e: &Value, level: u32, seconds: &mut f32) {
                    match e["type"].as_str().map(bare_type) {
                        Some("ignite") => {
                            *seconds = seconds.max(level_value(&e["duration"], level));
                        }
                        Some("all_of") => {
                            for sub in e["effects"].as_array().into_iter().flatten() {
                                ignite_duration(sub, level, seconds);
                            }
                        }
                        _ => {}
                    }
                }
                ignite_duration(&effect["effect"], *level, &mut seconds);
            }
        }
        seconds
    }
    pub(crate) fn tag(&self, name: &str) -> &[Arc<str>] {
        self.tag_members(name).unwrap_or(&[])
    }
    fn tag_members(&self, name: &str) -> Option<&[Arc<str>]> {
        // A holder set carries one `#`: strip only that one, as
        // `holder_set_ids`/`entity_matches`/`match_tool` do.
        // Trimming every leading `#` resolved a malformed
        // `##minecraft:curse` to the curse tag, so a pool or
        // `in_tag` query written that way matched a tag it
        // never named.
        seeded_tag(&self.tags, name.strip_prefix('#').unwrap_or(name)).map(Vec::as_slice)
    }
    pub fn in_tag(&self, name: &str, id: &str) -> bool {
        // A curse member stored under one edition's spelling
        // still contains the enchantment named in another
        // (`is_curse("binding")` over a `binding_curse` member).
        self.tag(name).iter().any(|e| same_enchant(e, id))
    }
    pub fn is_curse(&self, id: &str) -> bool {
        self.in_tag("minecraft:curse", id)
    }
    #[cfg(test)]
    fn translate(&self, key: &str) -> Option<&str> {
        self.lang.get(key).map(String::as_str)
    }
    fn props(&self, item: &str) -> Option<&ItemProps> {
        // A direct seeder of the pub table (server gameplay) may
        // key a vanilla item bare or empty-namespace, as a
        // Bedrock catalog names it; that row is the `minecraft:`
        // entry, not a miss. Empty-namespace wins over bare,
        // as in `load_with`'s spelling order above. A foreign
        // namespace never falls back to the bare name, which is
        // vanilla's row. The one seeded-row lookup, shared with
        // the tag tables.
        seeded_lookup(&self.props, item)
    }
    pub fn enchantable(&self, item: &str) -> u32 {
        // Saturate at `i32::MAX`, as `load_with` already clamps
        // the rows it stores: a direct seeder of the pub table
        // past that bound read back through an `i32` boundary
        // (the Bedrock selection value) as a negative -- no
        // enchantability at all -- instead of the widest value
        // the codec admits.
        self.props(item)
            .map_or(0, |p| p.enchantable.min(i32::MAX as u32))
    }
    /// `ItemStack.get(DataComponents.ENCHANTABLE)`: the stack's component,
    /// else the item's default; a removed component leaves none.
    fn enchantable_of(&self, stack: &ItemStack) -> u32 {
        let data = stack.data();
        if data.is_some_and(|d| d.other("!minecraft:enchantable").is_some()) {
            return 0;
        }
        if let Some(tag) = data.and_then(|d| d.other("minecraft:enchantable")) {
            // `Enchantable.CODEC` converts boxed numbers, so a
            // `15L`/`15.0` value (SNBT, a data pack's patch) is 15,
            // not the 0 a Byte/Short/Int-only read gave -- which
            // silently unenchanted the stack on the loot/table
            // selection paths. The shared reader is the one owner
            // of that conversion; non-positive stays none, as the
            // codec requires a positive value.
            return tag
                .get("value")
                .and_then(crate::properties::component_int)
                .filter(|value| *value > 0)
                .map_or(0, |value| value as u32);
        }
        self.enchantable(&stack.item)
    }
    /// Whether `item` matches an id / `#tag` list.
    fn item_in(items: &Items, specs: &[String], item: &str) -> bool {
        // Tag membership tables store full ids; a bare item name
        // must canonicalize before the membership test, not only
        // in the direct-id comparison.
        let item = resource_id(item);
        specs.iter().any(|spec| {
            crate::properties::item_matches(spec, &item, |tag| {
                items.item_in_tag(tag, &item)
            })
        })
    }
    /// `Enchantment.canEnchant` / `isSupportedItem`.
    pub(crate) fn can_enchant(&self, items: &Items, id: &str, item: &str) -> bool {
        self.get(id)
            .is_some_and(|e| Self::item_in(items, &e.supported, item))
    }
    /// `Enchantment.isPrimaryItem`: the `primary_items` set when the
    /// definition carries one, else `supported_items`. It is a
    /// replacement, not an intersection: vanilla only requires
    /// `primary_items` to be a subset by data convention, and a
    /// definition whose primary set names an item outside its
    /// supported set still offers the enchantment on that item in
    /// selection (the anvil/`can_enchant` gate stays supported-only).
    fn is_primary(&self, items: &Items, e: &Enchantment, item: &str) -> bool {
        match &e.primary {
            Some(primary) => Self::item_in(items, primary, item),
            None => Self::item_in(items, &e.supported, item),
        }
    }
    /// `Enchantment.areCompatible`.
    pub fn compatible(&self, a: &str, b: &str) -> bool {
        // Identity is the resolved entry when both names resolve
        // (so two distinct exact entries stay distinct), else
        // the curse-alias identity: `binding` against
        // `curse_of_binding` is an enchantment against itself,
        // never a compatible pair, and an `exclusive_set` naming
        // one spelling excludes the other. Resolve each name
        // once and compare without allocating a key string per
        // name/member: selection calls this per candidate pair,
        // and the former key closure re-ran `get` (and built a
        // `String`) for both names and every exclusive member.
        // The exclusive test needs no resolved-key comparison
        // beside `same_enchant`: `get` resolves only an exact id
        // or a curse alias, so a member whose resolved key equals
        // the other name's already names that same enchantment
        // (or the same curse) under `same_enchant`.
        let (a_def, b_def) = (self.get(a), self.get(b));
        let same = match (a_def, b_def) {
            (Some(a_def), Some(b_def)) => a_def.id == b_def.id,
            _ => same_enchant(a, b),
        };
        if same {
            return false;
        }
        let excl = |def: Option<&Enchantment>, y: &str| {
            def.is_some_and(|e| e.exclusive.iter().any(|m| same_enchant(m, y)))
        };
        !excl(a_def, b) && !excl(b_def, a)
    }
    /// `Enchantment.getFullname` as plain text and whether it is a curse (red).
    #[cfg(test)]
    fn full_name(&self, id: &str, level: u32) -> (String, bool) {
        let language = horizon_client_core::lang::current();
        self.full_name_in(language.as_deref(), id, level)
    }
    /// `Enchantment.getFullname` against `language`; `None` (no language loaded: a
    /// dedicated server, the probes) keeps the English names loaded above.
    #[cfg(test)]
    fn full_name_in(
        &self,
        language: Option<&horizon_client_core::lang::Language>,
        id: &str,
        level: u32,
    ) -> (String, bool) {
        let numeric = NUMERIC_LEVELS.load(Ordering::Relaxed);
        self.full_name_with(language, id, level, numeric)
    }
    /// [`Enchantments::full_name_in`] with the level as a number when `numeric`.
    #[cfg(test)]
    fn full_name_with(
        &self,
        language: Option<&horizon_client_core::lang::Language>,
        id: &str,
        level: u32,
        numeric: bool,
    ) -> (String, bool) {
        let Some(e) = self.get(id) else {
            return (format!("{id} {}", level_name(level)), false);
        };
        let mut name = language
            .and_then(|language| language.get(&e.description_key))
            .unwrap_or(&e.description)
            .to_owned();
        if let Some(suffix) = self.level_suffix(e, language, level, numeric) {
            name.push(' ');
            name.push_str(&suffix);
        }
        (name, self.is_curse(id))
    }

    #[cfg(test)]
    fn level_suffix(
        &self,
        enchantment: &Enchantment,
        language: Option<&lang::Language>,
        level: u32,
        numeric: bool,
    ) -> Option<String> {
        if level == 1 && enchantment.max_level == 1 {
            return None;
        }
        if numeric {
            return Some(level.to_string());
        }
        let key = format!("enchantment.level.{level}");
        if let Some(name) = language
            .and_then(|language| language.get(&key))
            .or_else(|| self.translate(&key))
        {
            Some(name.to_owned())
        } else if (1..=10).contains(&level) {
            Some(level_name(level))
        } else {
            Some(key)
        }
    }
    /// Tooltip lines for a level list, in `#tooltip_order` then remaining order.
    /// Zero production callers (no item-lore UI seam yet): test-only.
    #[cfg(test)]
    fn tooltip(&self, levels: &[(Arc<str>, u32)]) -> Vec<(String, bool)> {
        let language = lang::current();
        let numeric = NUMERIC_LEVELS.load(Ordering::Relaxed);
        self.ordered_tooltip(levels, |id, level| {
            self.full_name_with(language.as_deref(), id, level, numeric)
        })
    }

    /// The visible enchantment tooltip, with the description's translation key
    /// still on the root component so a mod can identify the line after localization.
    #[cfg(test)]
    fn tooltip_text(&self, levels: &[(Arc<str>, u32)]) -> Vec<(Text, bool)> {
        let language = lang::current();
        let numeric = NUMERIC_LEVELS.load(Ordering::Relaxed);
        self.ordered_tooltip(levels, |id, level| {
            let Some(e) = self.get(id) else {
                return (Text::literal(format!("{id} {}", level_name(level))), false);
            };
            let mut name = if e.description_key.is_empty() {
                Text::literal(&e.description)
            } else {
                Text::translate_with_fallback(&e.description_key, &e.description, &[])
            };
            if let Some(suffix) = self.level_suffix(e, language.as_deref(), level, numeric) {
                name.push(format!(" {suffix}"));
            }
            (name, self.is_curse(id))
        })
    }

    #[cfg(test)]
    fn ordered_tooltip<T>(
        &self,
        levels: &[(Arc<str>, u32)],
        mut line: impl FnMut(&str, u32) -> T,
    ) -> Vec<T> {
        let order = self.tag("minecraft:tooltip_order");
        let mut out = Vec::new();
        for id in order {
            // A level named bare/empty-namespace is the ordered
            // `minecraft:` holder, not a second line after it.
            if let Some((_, l)) = levels
                .iter()
                .find(|(e, _)| resource_id(e) == resource_id(id))
            {
                out.push(line(id, *l));
            }
        }
        for (id, l) in levels {
            if !order.iter().any(|o| resource_id(o) == resource_id(id)) {
                out.push(line(id, *l));
            }
        }
        out
    }

    // ---- Enchanting table (EnchantmentHelper) ----

    /// `EnchantmentHelper.getEnchantmentCost`.
    pub fn enchantment_cost<R: RandomSource>(
        &self,
        random: &mut R,
        slot: usize,
        bookcases: i32,
        item: &str,
    ) -> i32 {
        // A fresh stack carries no `ENCHANTABLE` patch, so its
        // enchantability is the item default this entry point reads.
        self.enchantment_cost_of(random, slot, bookcases, &ItemStack::new(item, 1))
    }
    /// `EnchantmentHelper.getEnchantmentCost` for a stack's own `ENCHANTABLE`.
    /// Live through `enchantment_cost` (the enchanting-table slots).
    fn enchantment_cost_of<R: RandomSource>(
        &self,
        random: &mut R,
        slot: usize,
        bookcases: i32,
        stack: &ItemStack,
    ) -> i32 {
        self.enchantment_cost_with(random, slot, bookcases, self.enchantable_of(stack))
    }
    fn enchantment_cost_with<R: RandomSource>(
        &self,
        random: &mut R,
        slot: usize,
        bookcases: i32,
        enchantable: u32,
    ) -> i32 {
        if enchantable == 0 {
            return 0;
        }
        // Vanilla counts 0..=15 bookshelves; a negative count from a
        // caller must not shift the cost below the no-bookshelf roll.
        let bookcases = bookcases.clamp(0, 15);
        let selected = next_int(random, 8) + 1 + (bookcases >> 1) + next_int(random, bookcases + 1);
        // Vanilla's switch has only the three table slots; any
        // other slot is 0, not the third slot's cost (the draws
        // above are still consumed, as vanilla computes the
        // selected level before switching).
        match slot {
            0 => (selected / 3).max(1),
            1 => selected * 2 / 3 + 1,
            2 => selected.max(bookcases * 2),
            _ => 0,
        }
    }
    /// `EnchantmentHelper.getAvailableEnchantmentResults` (`pub(crate)`
    /// only for `primary_items` tests; production caller is
    /// `select_with_value`). A non-book is offered an
    /// enchantment that is primary for it: vanilla's `isPrimaryItem`, or the answer a part
    /// gave when this snapshot's parts installed (`ItemPart::is_primary_item_for`,
    /// [`Self::primary_answers`]).
    pub(crate) fn available_results<'a>(
        &'a self,
        items: &Items,
        value: i32,
        item: &str,
        pool: &[Arc<str>],
    ) -> Vec<(Arc<str>, u32)> {
        // Borrow the `Cow`: the common full id allocates
        // nothing (`into_owned` cloned it on every selection).
        let item_cow = resource_id(item);
        let item = &*item_cow;
        let book = item == "minecraft:book";
        // The pool is a holder set: a `#tag` entry inside a list
        // expands in place like a bare tag (the loot caller passes
        // `options` list entries verbatim, so comparing a tag
        // literally silently dropped every member), and a holder
        // named twice -- directly and through a tag, or repeated --
        // is offered once, as vanilla's holder set holds it once;
        // a duplicate row would double its weighted-pick chance.
        // Dedup on the resolved entry, not the spelling: pool
        // entries `binding` and `curse_of_binding` are one holder
        // in a registry holding either spelling, and offering
        // both doubled its weighted-pick chance. Keep the
        // resolved entry itself, keyed by its shared `Arc<str>`
        // id: the former spelling list allocated a `String` key
        // (and a canonical `Arc<str>`) per pool entry/member,
        // then resolved every kept spelling through `get` a
        // second time below. An entry naming no definition was
        // only ever skipped by that second resolve, so dropping
        // it here changes nothing offered.
        let mut entries: Vec<&'a Enchantment> = Vec::new();
        let mut seen: HashSet<Arc<str>> = HashSet::new();
        let mut keep = |id: &str, entries: &mut Vec<&'a Enchantment>| {
            // A member/entry stored bare/`:`-prefixed is the
            // `minecraft:` holder (`in_tag` reads it so, and
            // `get` applies the same default namespace);
            // dedup on the stored spelling offered it again
            // beside its full-id pool entry, as two weighted
            // rows for one enchantment.
            if let Some(e) = self.get(id)
                && seen.insert(e.id.clone())
            {
                entries.push(e);
            }
        };
        for entry in pool {
            if entry.starts_with('#') {
                for member in self.tag(entry) {
                    keep(member, &mut entries);
                }
            } else {
                keep(entry, &mut entries);
            }
        }
        let mut out = Vec::new();
        for e in entries {
            if !(book
                || self
                    .primary_answers()
                    .answer(item, &e.id)
                    .unwrap_or_else(|| self.is_primary(items, e, item)))
            {
                continue;
            }
            // Vanilla scans max_level down to min_level: a definition
            // whose min_level is above 1 is never offered below it,
            // even when a low level's cost window contains the value.
            for level in (e.min_level.max(1)..=e.max_level).rev() {
                if value >= e.min_cost.calculate(level) && value <= e.max_cost.calculate(level) {
                    out.push((e.id.clone(), level));
                    break;
                }
            }
        }
        out
    }
    fn weighted<R: RandomSource>(
        &self,
        random: &mut R,
        list: &[(Arc<str>, u32)],
    ) -> Option<(Arc<str>, u32)> {
        // Resolve each candidate's weight once: the former form
        // re-ran `get` (a registry hash lookup, plus the curse
        // alias fallback on a miss) for every candidate again in
        // the cumulative walk, although a weight cannot change
        // between the total and the walk. Selection lists are
        // small, so the weights ride in a stack buffer with no
        // allocation; a list past the buffer keeps the former
        // re-resolving walk. The total, the draw and the walk
        // order are unchanged either way.
        let mut weights = [0i64; 64];
        let cached = list.len() <= weights.len();
        let mut total: i64 = 0;
        for (i, (id, _)) in list.iter().enumerate() {
            let weight = self.get(id).map_or(0, |e| i64::from(e.weight));
            if cached {
                weights[i] = weight;
            }
            total += weight;
        }
        if total <= 0 {
            return None;
        }
        // Preserve vanilla's int draw. Oversized pack totals use one unsigned
        // long modulo the total, a bounded, slightly biased fallback.
        let mut index = if total <= i64::from(i32::MAX) {
            i64::from(next_int(random, total as i32))
        } else {
            ((random.next_long() as u64) % total as u64) as i64
        };
        for (i, (id, l)) in list.iter().enumerate() {
            index -= if cached {
                weights[i]
            } else {
                self.get(id).map_or(0, |e| i64::from(e.weight))
            };
            if index < 0 {
                return Some((id.clone(), *l));
            }
        }
        None
    }
    /// `EnchantmentHelper.enchantItemFromProvider`: the provider named `id`
    /// enchants `stack`, as the picks its `upgrade`s leave. A missing
    /// provider leaves the stack unenchanted (vanilla's `lookupOrThrow`
    /// would fail the load, which the file parse already applied).
    /// `special` is the difficulty instance's special multiplier.
    #[cfg(test)]
    fn enchant_from_provider<R: RandomSource>(
        &self,
        items: &Items,
        id: &str,
        random: &mut R,
        stack: &ItemStack,
        special: f32,
    ) -> Levels {
        let Some(provider) = self.providers.get(&*resource_id(id)) else {
            return Vec::new();
        };
        match provider {
            EnchantmentProvider::Single { enchantment, level } => {
                let Some(definition) = self.get(enchantment) else {
                    return Vec::new();
                };
                let sampled = level.sample(random).unwrap_or(1);
                // `Mth.clamp(sample, min, max)` on the signed sample: a
                // negative sample takes the minimum, never wraps to the
                // maximum through an unsigned cast.
                let lo = definition.min_level as i32;
                let hi = definition.max_level as i32;
                let level = if sampled < lo {
                    lo
                } else if sampled > hi {
                    hi
                } else {
                    sampled
                } as u32;
                vec![(enchantment.clone(), level)]
            }
            EnchantmentProvider::ByCost { pool, cost } => {
                let cost = cost.sample(random).unwrap_or(0);
                self.select(items, random, stack, cost, pool)
            }
            EnchantmentProvider::ByCostWithDifficulty {
                pool,
                min_cost,
                max_cost_span,
            } => {
                // Saturate in i64: a saturated span plus a
                // positive special multiplier overflowed i32
                // (debug panic; release wrap to a negative top,
                // silently sampling the minimum cost).
                let top = (i64::from(*min_cost)
                    + (special * *max_cost_span as f32) as i64)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                    as i32;
                let cost = random
                    .next_int_between_inclusive(*min_cost, top)
                    .unwrap_or(*min_cost);
                self.select(items, random, stack, cost, pool)
            }
        }
    }
    /// Select enchantments using the stack's enchantable component.
    pub(crate) fn select<R: RandomSource>(
        &self,
        items: &Items,
        random: &mut R,
        stack: &ItemStack,
        cost: i32,
        pool: &[Arc<str>],
    ) -> Levels {
        self.select_with_value(
            items,
            random,
            &stack.item,
            cost,
            pool,
            self.enchantable_of(stack),
        )
    }
    /// Select with the enchantability of the stack after its component patch.
    fn select_with_value<R: RandomSource>(
        &self,
        items: &Items,
        random: &mut R,
        item: &str,
        cost: i32,
        pool: &[Arc<str>],
        value: u32,
    ) -> Levels {
        // Borrow the `Cow`: the common full id allocates
        // nothing (`into_owned` cloned it on every selection).
        let item_cow = resource_id(item);
        let item = &*item_cow;
        let mut results = Vec::new();
        // Saturate past `i32::MAX` (the `enchantable` bound
        // above) instead of bailing: the early return selected
        // nothing and spent none of the draws vanilla's widest
        // enchantability spends, shifting every later roll on
        // the loot random stream.
        let value = value.min(i32::MAX as u32) as i32;
        if value == 0 {
            return results;
        }
        let bound = value / 4 + 1;
        let mut cost = cost
            .wrapping_add(1)
            .wrapping_add(next_int(random, bound))
            .wrapping_add(next_int(random, bound));
        let span = (random.next_float() + random.next_float() - 1.0) * 0.15;
        cost = ((cost as f32 + cost as f32 * span).round() as i32).max(1);
        let mut available = self.available_results(items, cost, item, pool);
        if !available.is_empty() {
            if let Some(first) = self.weighted(random, &available) {
                results.push(first);
            }
            while next_int(random, 50) <= cost {
                if let Some((last, _)) = results.last() {
                    let last = last.clone();
                    available.retain(|(e, _)| self.compatible(&last, e));
                }
                // Vanilla keeps drawing `nextInt(50)` (and halving
                // the cost) even once no candidate remains; breaking
                // here would leave the loot random stream ahead of
                // vanilla's for every roll after this selection.
                if !available.is_empty()
                    && let Some(next) = self.weighted(random, &available)
                {
                    results.push(next);
                }
                cost /= 2;
            }
        }
        // `EnchantmentHelper.selectEnchantment`'s last step: a book
        // loses one pick at random when it rolled more than one
        // (`bedrock_select` deliberately keeps every pick;
        // this Java-shaped path --
        // loot `enchant_with_levels` in `items` -- must not).
        // Without it a loot-enchanted book kept the full roll.
        if item == "minecraft:book" && results.len() > 1 {
            let drop = next_int(random, results.len() as i32) as usize;
            results.remove(drop.min(results.len() - 1));
        }
        results
    }

    /// Bedrock table/provider candidates at a modified level: the
    /// highest level of each primary enchantment whose MINIMUM cost
    /// is <= `modified_level` (any enchantment for a book). Bedrock
    /// ignores the maximum-cost bound Java's
    /// [`Self::available_results`] checks, so e.g. Feather Falling IV
    /// (window 23..=29) is still offered at modified 50. `pool`
    /// restricts candidates (empty = all; bare vanilla names,
    /// full ids and `#tag` holder sets all match), treasure
    /// enchantments (outside
    /// `#minecraft:in_enchanting_table`) only when `allow_treasure`.
    /// An identity-only entry with no supported items (Java-only
    /// Sweeping Edge in the Bedrock registry) is never a candidate,
    /// book included. Registry order is candidate order.
    /// Production caller: `src/gameplay.rs` `available_enchants` /
    /// table + provider selection.
    pub fn bedrock_available_results(
        &self,
        items: &Items,
        item: &str,
        modified_level: i32,
        pool: &[&str],
        allow_treasure: bool,
    ) -> Vec<(Arc<str>, u32)> {
        // Borrow the `Cow`: the common full id allocates
        // nothing (`into_owned` cloned it on every selection).
        let item_cow = resource_id(item);
        let item = &*item_cow;
        let book = item == "minecraft:book";
        // Resolve the treasure tag and the pool once, not per
        // candidate: the former filter re-ran the tag lookup
        // (and its member scan) for every registry entry, and
        // for every pool entry re-ran `get` -- allocating the
        // canonical id of a bare name (`smite`) again for each
        // candidate it was compared against. The answers are
        // the same: a `#tag` pool entry expands to its members
        // (comparing it literally matched nothing), a direct
        // entry matches the entry it resolves to -- a curse in
        // any edition's spelling (`binding` over a Java-loaded
        // `binding_curse`) -- or the id it names outright.
        let table_members = (!allow_treasure).then(|| self.tag("minecraft:in_enchanting_table"));
        let pool_tags: Vec<_> = pool
            .iter()
            .filter(|entry| entry.starts_with('#'))
            .map(|entry| self.tag(entry))
            .collect();
        let pool_direct: Vec<_> = pool
            .iter()
            .filter(|entry| !entry.starts_with('#'))
            .map(|entry| (self.get(entry).map(|d| d.id.clone()), resource_id(*entry)))
            .collect();
        self.list
            .iter()
            .filter(|e| {
                !e.supported.is_empty()
                    && table_members
                        .is_none_or(|members| members.iter().any(|m| same_enchant(m, &e.id)))
                    && (pool.is_empty()
                        || pool_direct.iter().any(|(resolved, named)| {
                            resolved.as_deref() == Some(&*e.id) || &*named == &*e.id
                        })
                        || pool_tags
                            .iter()
                            .any(|members| members.iter().any(|m| same_enchant(m, &e.id))))
                    && (book
                        || self
                            .primary_answers()
                            .answer(item, &e.id)
                            .unwrap_or_else(|| self.is_primary(items, e, item)))
            })
            .filter_map(|e| {
                (e.min_level.max(1)..=e.max_level)
                    .rev()
                    .find(|level| e.min_cost.calculate(*level) <= modified_level)
                    .map(|level| (e.id.clone(), level))
            })
            .collect()
    }

    /// Bedrock enchantment selection (enchanting table, loot/trade
    /// generation, mob gear): modified level
    /// `max(1, floor((cost+1+randInt(e/4)+randInt(e/4))
    ///   * (0.85 + 0.3*randFloat()) + 0.5))` with a UNIFORM float
    /// (Java's [`Self::select_with_value`] uses a triangular +-15%),
    /// min-cost-only candidates
    /// ([`Self::bedrock_available_results`], levels fixed from the
    /// initial modified level), weighted picks where incompatible
    /// candidates are skipped when drawn (not removed upfront, so
    /// they still soak weight), extra-enchant chance
    /// `(e_cost+1)/50` with decay `floor(4*e_cost/5)+1` (Java
    /// halves), and books keep every pick (Java removes one at
    /// random). `enchantability` is the caller's Bedrock value for
    /// `item` (the registry props plus its material-table fallback
    /// live at that boundary). `rolls` are uniform [0,1); missing /
    /// non-finite rolls read as 0.5, finite rolls clamp to
    /// [0, 0.999_999]. Production caller: `src/gameplay.rs`
    /// `select_table_enchants` / `select_provider_enchants`.
    pub fn bedrock_select(
        &self,
        items: &Items,
        item: &str,
        enchantability: i32,
        slot_cost: i32,
        pool: &[&str],
        allow_treasure: bool,
        rolls: &[f64],
    ) -> Levels {
        if slot_cost <= 0 || enchantability <= 0 {
            return Vec::new();
        }
        let mut idx = 0usize;
        let mut roll = || {
            let r = rolls.get(idx).copied().unwrap_or(0.5);
            idx += 1;
            if r.is_finite() {
                r.clamp(0.0, 0.999_999)
            } else {
                0.5
            }
        };
        // randInt(floor(e/4)) inclusive, twice. i64 throughout: a
        // provider cost near `i32::MAX` (loot/trade data) must not
        // overflow the modified level or the decay below.
        let bound = i64::from(enchantability / 4);
        let draw = |r: f64| ((r * (bound + 1) as f64) as i64).min(bound);
        let base = i64::from(slot_cost) + 1 + draw(roll()) + draw(roll());
        let mut e_cost = ((base as f64 * (0.85 + 0.3 * roll()) + 0.5).floor() as i64).max(1);
        let mut candidates = self.bedrock_available_results(
            items,
            item,
            e_cost.min(i64::from(i32::MAX)) as i32,
            pool,
            allow_treasure,
        );
        // Each candidate's weight once, beside it: the draw
        // loop formerly re-resolved every candidate through
        // `get` twice per pick (the total, then the cumulative
        // walk), although a candidate's weight cannot change
        // while it waits. `total` is the same sum, decremented
        // by each drawn candidate's weight.
        let mut weights: Vec<i64> = candidates
            .iter()
            .map(|(id, _)| self.get(id).map_or(0, |e| i64::from(e.weight)))
            .collect();
        let mut total: i64 = weights.iter().sum();
        let mut out: Levels = Vec::new();
        while !candidates.is_empty() {
            if total <= 0 {
                break;
            }
            // Weighted pick over the caller roll: the same draw the
            // deleted gameplay duplicate took through the vendored
            // weighted list (`(roll * total) as i32`, cumulative
            // weights, last candidate as the unreachable fallback).
            let mut pick = ((roll() * total as f64) as i64).min(total - 1);
            let mut chosen = candidates.len() - 1;
            for (i, weight) in weights.iter().enumerate() {
                pick -= *weight;
                if pick < 0 {
                    chosen = i;
                    break;
                }
            }
            total -= weights.remove(chosen);
            let (name, level) = candidates.remove(chosen);
            // Bedrock: an incompatible draw is skipped, not added;
            // it has still consumed its weight for this draw.
            if out.iter().all(|(n, _)| self.compatible(n, &name)) {
                out.push((name, level));
            }
            if candidates.is_empty() {
                break;
            }
            // Extra-enchant chance (e_cost+1)/50, then 4/5 decay.
            // Vanilla draws nextInt(50) <= e_cost, a DISCRETE draw:
            // floor(roll*50) is that draw. A continuous
            // `roll()*50.0 > e_cost` break test would continue with
            // probability e_cost/50, one fiftieth short at every
            // modified level (at e_cost 1: 2% instead of 4%).
            if i64::from((roll() * 50.0) as i32) > e_cost {
                break;
            }
            e_cost = 4 * e_cost / 5 + 1;
        }
        out
    }

    /// A Bedrock single-enchantment provider pick: `enchant` (bare
    /// vanilla name or full id) at `level` clamped to the
    /// definition's level range, only when the enchantment applies
    /// to `item` (a book takes every supported enchantment; an
    /// identity-only entry with no supported items -- Java-only
    /// Sweeping Edge -- applies to nothing, book included, as it
    /// has no Bedrock id to write). Production caller:
    /// `src/gameplay.rs` `enchant_from_provider` (Single arm).
    pub fn bedrock_single_provider(
        &self,
        items: &Items,
        item: &str,
        enchant: &str,
        level: i32,
    ) -> Levels {
        // `get` resolves a curse named in any edition's
        // spelling to the entry this registry holds.
        let Some(e) = self.get(enchant) else {
            return Vec::new();
        };
        if e.supported.is_empty()
            || !(&*resource_id(item) == "minecraft:book"
                || self.can_enchant(items, &e.id, item))
        {
            return Vec::new();
        }
        let lo = e.min_level.max(1) as i32;
        let hi = (e.max_level as i32).max(lo);
        vec![(e.id.clone(), level.clamp(lo, hi) as u32)]
    }

    // ---- Effect components ----

    /// Run `component` value effects of every enchantment on `stack` over `value`.
    pub fn modify_value(
        &self,
        stack: Option<&ItemStack>,
        component: &str,
        ctx: &EffectContext<'_>,
        random: &mut LegacyRandom,
        value: f32,
    ) -> f32 {
        let Some(stack) = stack else { return value };
        let mut value = value;
        for (id, level) in stack.all_enchantments().iter() {
            value = self.modify_value_with(id, *level, component, ctx, random, value);
        }
        value
    }
    pub fn modify_value_with(
        &self,
        id: &str,
        level: u32,
        component: &str,
        ctx: &EffectContext<'_>,
        random: &mut LegacyRandom,
        value: f32,
    ) -> f32 {
        let Some(e) = self.get(id) else { return value };
        self.apply_filtered_value(
            &e.effects[&*resource_id(component)],
            level,
            ctx,
            (random, None),
            value,
        )
    }

    /// `Enchantment.modifyEntityFilteredValue`: requirements use the loot
    /// context's level random and the value effect uses the entity's random.
    #[cfg(test)]
    fn modify_entity_value(
        &self,
        stack: &ItemStack,
        component: &str,
        ctx: &EffectContext<'_>,
        level_random: &mut horizon_core::random::LevelRandom,
        entity_random: &mut horizon_core::random::EntityRandom,
        mut value: f32,
    ) -> f32 {
        for (id, level) in stack.all_enchantments().iter() {
            if let Some(e) = self.get(id) {
                value = self.apply_filtered_value(
                    &e.effects[&*resource_id(component)],
                    *level,
                    ctx,
                    (entity_random, Some(level_random)),
                    value,
                );
            }
        }
        value
    }

    fn apply_filtered_value(
        &self,
        effects: &Value,
        level: u32,
        ctx: &EffectContext<'_>,
        (random, mut requirement_random): (&mut LegacyRandom, Option<&mut LegacyRandom>),
        mut value: f32,
    ) -> f32 {
        for effect in effects.as_array().into_iter().flatten() {
            // Each effect is evaluated with its own enchantment's level as
            // `ENCHANTMENT_LEVEL`, as vanilla builds the loot context.
            let mut scoped = *ctx;
            scoped.enchantment_level = level;
            if let Some(req) = effect.get("requirements")
                && !self.condition(
                    req,
                    level,
                    &scoped,
                    requirement_random.as_deref_mut().unwrap_or(&mut *random),
                )
            {
                continue;
            }
            value = apply_value_effect(&effect["effect"], level, random, value);
        }
        value
    }
    /// `Enchantment.modifyUnfilteredValue`: the component itself is a value
    /// effect, with no requirements or loot context.
    #[cfg(test)]
    fn modify_unfiltered_value(
        &self,
        stack: &ItemStack,
        component: &str,
        random: &mut horizon_core::random::EntityRandom,
        mut value: f32,
    ) -> f32 {
        for (id, level) in stack.all_enchantments().iter() {
            if let Some(effect) = self
                .get(id)
                .and_then(|e| e.effects.get(&*resource_id(component)))
            {
                value = apply_value_effect(effect, *level, random, value);
            }
        }
        value
    }

    /// `EnchantmentHelper.pickHighestLevel`: choose the highest-level
    /// enchantment providing the component, then clamp the level to its list.
    /// The lookup reads the stack's own enchantment component.
    #[cfg(test)]
    fn pick_highest_level(&self, stack: &ItemStack, component: &str) -> Option<&Value> {
        let mut highest = None;
        for (id, level) in stack.enchantments() {
            if highest.is_none_or(|(_, best)| *level > best)
                && let Some(list) = self
                    .get(id)
                    .and_then(|e| e.effects[&*resource_id(component)].as_array())
                    .filter(|list| !list.is_empty())
            {
                highest = Some((list, *level));
            }
        }
        let (list, level) = highest?;
        list.get((level as usize).min(list.len()).checked_sub(1)?)
    }

    /// Evaluate damage with a gameplay-owned callback for resolved custom nodes.
    /// Production caller: `enchant_melee_bonus` in `src/gameplay.rs`
    /// (sharpness/smite/bane over the Bedrock target-class gate).
    pub fn modify_damage(
        &self,
        levels: &[(Arc<str>, u32)],
        ctx: &EffectContext<'_>,
        random: &mut LegacyRandom,
        mut value: f32,
        custom: &mut impl FnMut(usize, &horizon_core::nbt::Tag, u32, f32) -> f32,
    ) -> f32 {
        if !self.has_custom_damage(levels) {
            for (id, level) in levels.iter() {
                value =
                    self.modify_value_with(id, *level, "minecraft:damage", ctx, random, value);
            }
            return value;
        }
        for (id, level) in levels.iter() {
            // Custom nodes are keyed by the resolved entry id: a
            // curse named by alias must not skip them.
            let Some(nodes) = self
                .get(id)
                .and_then(|e| self.custom_damage.get(&*e.id))
            else {
                value = self.modify_value_with(id, *level, "minecraft:damage", ctx, random, value);
                continue;
            };
            // The compiled nodes were resolved from this entry's
            // definition at load; if the (public) list no longer
            // carries it, or its damage entries no longer line up
            // with the nodes, fall back to the built-in evaluation
            // instead of panicking or silently dropping entries
            // the zip would truncate.
            let Some(enchantment) = self.get(id) else {
                value = self.modify_value_with(id, *level, "minecraft:damage", ctx, random, value);
                continue;
            };
            let entries = enchantment.effects["minecraft:damage"].as_array();
            if entries.is_none_or(|entries| entries.len() != nodes.len()) {
                value = self.modify_value_with(id, *level, "minecraft:damage", ctx, random, value);
                continue;
            }
            for (entry, node) in entries.into_iter().flatten().zip(nodes) {
                let mut scoped = *ctx;
                scoped.enchantment_level = *level;
                if entry
                    .get("requirements")
                    .is_none_or(|req| self.condition(req, *level, &scoped, random))
                {
                    value = node.apply(*level, random, value, custom);
                }
            }
        }
        value
    }
    /// Whether this stack needs the gameplay callback evaluator. Keys were resolved at load.
    /// Live through `modify_damage`'s fast path.
    fn has_custom_damage(&self, levels: &[(Arc<str>, u32)]) -> bool {
        if self.custom_damage.is_empty() {
            return false;
        }
        levels.iter().any(|(id, _)| {
            self.get(id)
                .is_some_and(|e| self.custom_damage.contains_key(&*e.id))
        })
    }
    /// `EnchantmentHelper.has`: whether `stack` has any enchantment providing
    /// `component`. It reads the stack's own component.
    pub fn has_component(&self, stack: &ItemStack, component: &str) -> bool {
        let component = resource_id(component);
        stack.enchantments().iter().any(|(id, _)| {
            self.get(id).is_some_and(|e| {
                // A `null` effect value is no component at all,
                // and neither is an empty effect list: every other
                // reader here (value/attribute/ignite loops)
                // already treats both as absent, so counting the
                // key alone locked armour / destroyed drops for a
                // definition carrying no such effect. A bool/string
                // is no component shape either (`false` still
                // counted, locking armour on a definition that
                // switched the effect off). The shapes that count
                // are the unit `{}` prevent_armor_change uses, a
                // non-empty entry list, and a level value
                // (number/object, e.g. `repair_with_xp`).
                e.effects.get(&*component).is_some_and(|value| {
                    value.is_number()
                        || value.is_object()
                        || value.as_array().is_some_and(|list| !list.is_empty())
                })
            })
        })
    }
    /// `EnchantmentHelper.has(stack, PREVENT_ARMOR_CHANGE)`: whether an enchantment on `stack`
    /// keeps it on as worn armour (Curse of Binding, or a data pack's own).
    pub fn prevents_armor_change(&self, stack: &ItemStack) -> bool {
        self.has_component(stack, "minecraft:prevent_armor_change")
    }
    /// Walk the `minecraft:attributes` entries of `stack`'s
    /// enchantments -- (definition, level, entry) per entry --
    /// reporting whether every enchantment on the stack resolved
    /// to a definition. The one owner of that walk for
    /// `attribute_add`/`modifier_rows`/`attribute_add_f64`, which
    /// used to each re-walk it (and could drift on which
    /// enchantments/entries count). Callback-shaped, not a
    /// collected `Vec`: the live `attribute_add` paths (dig
    /// speed, knockback, swift sneak) paid one allocation per
    /// call only to filter most entries back out.
    fn for_each_attribute_entry<'a>(
        &'a self,
        stack: &ItemStack,
        mut visit: impl FnMut(&'a Enchantment, u32, &'a Value),
    ) -> bool {
        let mut resolved = true;
        for (id, level) in stack.all_enchantments().iter() {
            let Some(e) = self.get(id) else {
                resolved = false;
                continue;
            };
            for a in e.effects["minecraft:attributes"]
                .as_array()
                .into_iter()
                .flatten()
            {
                visit(e, *level, a);
            }
        }
        resolved
    }
    /// `EnchantmentHelper.forEachModifier` as an item's tooltip lists them: the
    /// `minecraft:attributes` effects of `stack`'s enchantments, one row per
    /// slot group the enchantment lists.
    #[cfg(test)]
    fn modifier_rows(&self, stack: &ItemStack) -> Vec<crate::item_data::ModifierRow> {
        let mut rows = Vec::new();
        self.for_each_attribute_entry(stack, |e, level, a| {
            for slot in &e.slots {
                // Canonical ids/operation, as `attribute_add`
                // reads them: a bare/empty-namespace definition
                // spelling is the `minecraft:` entry.
                rows.push(crate::item_data::ModifierRow::new(
                    &resource_id(a["attribute"].as_str().unwrap_or("")),
                    &resource_id(a["id"].as_str().unwrap_or("")),
                    f64::from(level_value(&a["amount"], level)),
                    bare_type(a["operation"].as_str().unwrap_or("add_value")),
                    slot,
                ));
            }
        });
        rows
    }
    /// Sum of `add_value` amounts of one attribute from enchantments on `stack`.
    /// Walks [`Self::for_each_attribute_entry`] directly, as
    /// [`Self::attribute_add_f64`] does, comparing attribute ids
    /// as allocation-free `canonical_id` pairs: the former walk
    /// materialised a `Vec` of entries and a canonical `String`
    /// per bare attribute name on this live gameplay path (dig
    /// speed, knockback, swift sneak) only to filter most of
    /// them out. A missing definition contributes nothing here
    /// (the f64 path is the one that reports it as `None`).
    pub fn attribute_add(&self, stack: Option<&ItemStack>, attribute: &str) -> f64 {
        let Some(stack) = stack else { return 0.0 };
        let attribute = canonical_id(attribute);
        let mut total = 0.0;
        self.for_each_attribute_entry(stack, |_, level, effect| {
            // Attribute ids are ResourceLocations: a bare or
            // empty-namespace name a definition wrote is the
            // `minecraft:` entry, as `canonical_id` reads it.
            if canonical_id(effect["attribute"].as_str().unwrap_or("")) == attribute
                && bare_type(effect["operation"].as_str().unwrap_or("add_value")) == "add_value"
            {
                total += f64::from(level_value(&effect["amount"], level));
            }
        });
        total
    }
    /// [`Self::attribute_add`] with each amount evaluated in f64.
    /// Horizon's `LevelBasedValue` arithmetic is f32, so a fraction
    /// such as Depth Strider's level/3 cannot reach a Bedrock f64
    /// boundary exact through it. This is the same registry-owned
    /// definition and `add_value` selection, with only the arithmetic
    /// width changed. `None` when the stack is absent, an enchantment
    /// definition is missing, no matching `add_value` effect exists,
    /// or a matching amount is malformed/unsupported; callers can then
    /// use the f32 path and its missing-definition reporting.
    pub fn attribute_add_f64(
        &self,
        stack: Option<&ItemStack>,
        attribute: &str,
    ) -> Option<f64> {
        let stack = stack?;
        let attribute = canonical_id(attribute);
        let mut total = 0.0;
        let mut found = false;
        let mut malformed = false;
        // A missing definition anywhere on the stack is `None`
        // (the caller's f32 fallback logs it), even when another
        // enchantment contributed: the walk reports it. Amounts
        // are pure reads, so summing during the walk and
        // discarding on `!resolved` answers exactly as checking
        // `resolved` before the sum did.
        let resolved = self.for_each_attribute_entry(stack, |_, level, effect| {
            if canonical_id(effect["attribute"].as_str().unwrap_or("")) == attribute
                && bare_type(effect["operation"].as_str().unwrap_or("add_value")) == "add_value"
            {
                match level_value_f64(&effect["amount"], level) {
                    Some(amount) => {
                        total += amount;
                        found = true;
                    }
                    None => malformed = true,
                }
            }
        });
        (resolved && found && !malformed).then_some(total)
    }
    fn entity_matches(&self, spec: &Value, entity: Option<&str>) -> bool {
        let Some(entity) = entity else { return false };
        // Spec ids/tags and the entity id are ResourceLocations:
        // bare forms (`zombie`, `#sensitive_to_smite`) mean the
        // `minecraft:` entries the tag table stores. Compared as
        // allocation-free `canonical_id` pairs and walked in
        // place: this runs per combat requirement evaluation,
        // and the former form built the entity's canonical
        // `String`, a canonical `String` per bare spec/member
        // compared, and a cloned `Vec<String>` for a list spec.
        // A non-string list entry is dropped, as `string_list`
        // dropped it; any other spec shape matches nothing.
        let entity = canonical_id(entity);
        // A holder set: one id, one `#tag`, or a list mixing both
        // (e.g. `["#minecraft:sensitive_to_smite", "minecraft:zombie"]`).
        // Tag entries inside the list resolve like a bare tag does;
        // comparing them literally never matched, so a requirement
        // written that way silently never fired.
        let one = |s: &str| match s.strip_prefix('#') {
            Some(tag) => seeded_tag(&self.entity_tags, tag)
                .is_some_and(|t| t.iter().any(|m| canonical_id(m) == entity)),
            None => canonical_id(s) == entity,
        };
        match spec {
            Value::String(s) => one(s),
            Value::Array(list) => list.iter().filter_map(Value::as_str).any(one),
            _ => false,
        }
    }
    /// The loot-condition subset enchantment `requirements` use.
    /// An unproven requirement (see [`Self::condition_opt`]) fails
    /// closed here, at the boundary every caller reads.
    fn condition(
        &self,
        c: &Value,
        level: u32,
        ctx: &EffectContext<'_>,
        random: &mut LegacyRandom,
    ) -> bool {
        self.condition_opt(c, level, ctx, random).unwrap_or(false)
    }
    /// [`Self::condition`] with the unproven case kept distinct:
    /// `None` is a requirement nothing evaluated -- an unknown
    /// condition type, a malformed field, a sub-predicate this
    /// context cannot answer -- not a proven `false`. Collapsing
    /// the two let `inverted` turn every unproven requirement
    /// into a proven one and fire the effect on it (an unknown
    /// type, a `{}` term, an unevaluated `equipment` predicate),
    /// the fail-open the malformed-field arms below each guard
    /// against at the top level. Only composition reads the
    /// distinction; the wrapper above keeps every top-level
    /// answer (and every random draw: `all_of` still stops at
    /// the first non-true term, `any_of` still walks past an
    /// unproven one looking for a proven true).
    fn condition_opt(
        &self,
        c: &Value,
        level: u32,
        ctx: &EffectContext<'_>,
        random: &mut LegacyRandom,
    ) -> Option<bool> {
        // The level the evaluated effect belongs to: the context's when a
        // value-effect loop scoped one in, else the caller's.
        let level = if ctx.enchantment_level != 0 {
            ctx.enchantment_level
        } else {
            level
        };
        match bare_type(c["type"].as_str().or(c["condition"].as_str()).unwrap_or("")) {
            // A missing/malformed term is unproven, not true:
            // inverting it would fire the effect on a requirement
            // nothing evaluated.
            "inverted" => {
                if !c["term"].is_object() {
                    return None;
                }
                self.condition_opt(&c["term"], level, ctx, random)
                    .map(|proven| !proven)
            }
            // `terms` is a required list: a missing/malformed one
            // is unproven, not vacuously true -- flattening it to
            // an empty list let `all_of` fire an effect whose
            // requirement nothing evaluated (the `inverted` rule
            // above). An empty list keeps vanilla's answer
            // (all_of true, any_of false).
            "all_of" => {
                let terms = c["terms"].as_array()?;
                for term in terms {
                    match self.condition_opt(term, level, ctx, random) {
                        Some(true) => {}
                        // A proven false decides it; an unproven
                        // term stops the walk exactly where the
                        // collapsed `false` used to, so no later
                        // term's random draw moves.
                        other => return other,
                    }
                }
                Some(true)
            }
            "any_of" => {
                let terms = c["terms"].as_array()?;
                let mut unproven = false;
                for term in terms {
                    match self.condition_opt(term, level, ctx, random) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => unproven = true,
                    }
                }
                if unproven { None } else { Some(false) }
            }
            "match_tool" => {
                // Shape first, verdict after (the
                // `damage_source_properties`/`entity_properties`
                // rule): a malformed predicate is unproven even
                // with no tool in the context -- returning that
                // absence as a proven false first let `inverted`
                // flip a predicate nothing validated into a
                // firing requirement.
                // `LootItemMatchToolCondition.predicate` is
                // optional: a bare `match_tool` matches any tool
                // present, exactly as `predicate: {}` does.
                // Reading the absent predicate through `only_keys`
                // failed it closed, silently disabling an effect
                // whose requirement named no predicate (the loot
                // engine's `match_tool` already reads it this way).
                let items = match c.get("predicate") {
                    None => None,
                    Some(predicate) => {
                        // Only `items` is evaluated here; a
                        // predicate also naming
                        // count/components/etc. is unproven, so it
                        // must fail rather than match on the item
                        // alone.
                        if !only_keys(predicate, &["items"]) {
                            return None;
                        }
                        let items = &predicate["items"];
                        if items.is_null() {
                            None
                        } else {
                            // A holder set is one id or a list of
                            // ids: any other shape (a number, a
                            // list with a non-string entry
                            // `string_list` would drop) is
                            // unproven, not a proven mismatch.
                            if !items.is_string()
                                && !items.as_array().is_some_and(|list| {
                                    list.iter().all(Value::is_string)
                                })
                            {
                                return None;
                            }
                            Some(items)
                        }
                    }
                };
                let Some(tool) = ctx.tool else {
                    return Some(false);
                };
                let Some(items) = items else {
                    return Some(true);
                };
                // A `#tag` entry this context cannot answer (no
                // item tables carried) is unproven, not a proven
                // mismatch: collapsing it to `false` let
                // `inverted` fire an effect gated on the tool
                // *not* being in a tag nothing checked. A direct
                // id match still proves the holder set, and a tag
                // the carried tables do not hold is the proven
                // empty set.
                let mut unproven = false;
                // Walked borrowed, not cloned through
                // `string_list`: the shape gate above already
                // proved a string or an all-string list, and this
                // runs per requirement evaluation.
                let tool_id = canonical_id(tool);
                for s in items
                    .as_str()
                    .into_iter()
                    .chain(items.as_array().into_iter().flatten().filter_map(Value::as_str))
                {
                    match s.strip_prefix('#') {
                        Some(tag) => match ctx.items {
                            None => unproven = true,
                            Some(i) => {
                                // The carried `item_tags` table is
                                // seeded like the tables above: a
                                // row keyed bare/empty-namespace
                                // is the `minecraft:` tag, not a
                                // proven-empty set.
                                if seeded_tag(&i.item_tags, tag).is_some_and(|t| {
                                    t.iter().any(|m| canonical_id(m) == tool_id)
                                }) {
                                    return Some(true);
                                }
                            }
                        },
                        None => {
                            if canonical_id(s) == tool_id {
                                return Some(true);
                            }
                        }
                    }
                }
                if unproven { None } else { Some(false) }
            }
            "damage_source_properties" => {
                // `DamageSourceCondition.predicate` is optional:
                // a bare condition matches any damage source,
                // exactly as `predicate: {}` below does (the loot
                // engine reads it this way). Reading the absent
                // predicate through `only_keys` failed it closed,
                // silently disabling an effect whose requirement
                // named no predicate. A present-but-malformed
                // predicate still fails closed below. No damage
                // source at all is a proven false, as in the loot
                // engine: `damage_type: None` is absence here (as
                // `tool`/`this` absence is above), not a source
                // whose every tag test reads `expected: false`.
                if c.get("predicate").is_none() {
                    return Some(ctx.damage_type.is_some());
                }
                let p = &c["predicate"];
                // `direct_entity`/`source_entity` sub-predicates
                // cannot be answered from this context; ignoring
                // them fired the effect unproven.
                if !only_keys(p, &["is_direct", "tags"]) {
                    return None;
                }
                // A present-but-malformed `is_direct` (a string,
                // `null`) is unproven, not absent: reading it
                // through `as_bool` dropped the directness gate
                // entirely, so the effect fired for direct and
                // indirect damage alike. A boolean that merely
                // disagrees is a proven false.
                // Shape first, verdict after the `tags` shape
                // below: an early proven false here would let
                // `inverted` flip a predicate whose tags nothing
                // validated.
                let is_direct = match p.get("is_direct") {
                    None => None,
                    Some(direct) => match direct.as_bool() {
                        Some(direct) => Some(direct),
                        None => return None,
                    },
                };
                // `tags`, when present, is a list of {id, expected}:
                // a malformed one (a bare string, `null`, an entry
                // with no id) is unproven, not vacuously satisfied --
                // flattening it away fired the effect on a damage
                // requirement nothing evaluated. Same for a
                // present-but-malformed `expected`: defaulting a
                // string `"false"` to `true` inverted the tag test
                // instead of failing it.
                let Some(tags) = (match p.get("tags") {
                    None => Some(&[][..]),
                    Some(tags) => tags.as_array().map(Vec::as_slice),
                }) else {
                    return None;
                };
                // Validate every entry before any verdict below
                // (the shape-first rule above), then re-read the
                // same entries for the verdict: collecting them
                // into a `Vec` first allocated on every damage
                // requirement evaluation for a list this small.
                for t in tags {
                    if !only_keys(t, &["id", "expected"])
                        || t["id"].as_str().is_none()
                        || t.get("expected").is_some_and(|e| e.as_bool().is_none())
                    {
                        return None;
                    }
                }
                // The predicate is well-formed now, so absence is
                // the proven false the bare form returns above:
                // without it `is_direct: false` (the default) and
                // an `expected: false` tag both passed on a
                // context carrying no damage at all.
                let Some(damage_type) = ctx.damage_type else {
                    return Some(false);
                };
                if is_direct.is_some_and(|direct| direct != ctx.is_direct) {
                    return Some(false);
                }
                let damage_id = canonical_id(damage_type);
                for t in tags {
                    // Both reads were proven by the validation
                    // pass above; the defaults here are unreachable
                    // spellings of that proof, not new answers.
                    let id = t["id"].as_str().unwrap_or("");
                    let expected = t.get("expected").and_then(Value::as_bool).unwrap_or(true);
                    // One `#` only (the `tag_members` rule): a
                    // `##minecraft:is_fall` id names no damage
                    // tag, so it cannot satisfy `expected: true`.
                    let has = seeded_tag(&self.damage_tags, id.strip_prefix('#').unwrap_or(id))
                        .is_some_and(|s| s.iter().any(|m| canonical_id(m) == damage_id));
                    if has != expected {
                        return Some(false);
                    }
                }
                Some(true)
            }
            "entity_properties" => {
                // Only entity type, movement fall distance and the
                // flying flag are evaluated (see `movement_matches`);
                // any other predicate field (equipment, effects,
                // distance, location, other flags/movement axes)
                // is unproven and must fail, not be ignored.
                // Sub-predicate keys are `ResourceLocation`s: a
                // bare `entity_type`/`movement`/`flags` or the
                // empty-namespace form means the `minecraft:`
                // sub-predicate (the loot holder-set reader
                // accepts the bare form too). Reading only the
                // full form failed such a requirement closed, so
                // an effect gated on it silently never fired. A
                // foreign namespace still fails closed below.
                if !only_keys(
                    &c["predicate"],
                    &[
                        "minecraft:entity_type",
                        ":entity_type",
                        "entity_type",
                        "type",
                        "minecraft:movement",
                        ":movement",
                        "movement",
                        "minecraft:flags",
                        ":flags",
                        "flags",
                    ],
                ) || entity_subpredicate(&c["predicate"], "movement")
                    .is_some_and(|movement| !only_keys(movement, &["fall_distance"]))
                    || entity_subpredicate(&c["predicate"], "flags")
                        .is_some_and(|flags| !only_keys(flags, &["is_flying"]))
                {
                    return None;
                }
                // Shape first, verdict after (as in
                // `damage_source_properties` above): a malformed
                // movement bound/flag is unproven even beside a
                // proven entity-type mismatch -- returning that
                // false first let `inverted` flip a predicate
                // whose movement nothing validated into a firing
                // requirement. A well-formed movement this
                // context cannot answer does not preempt the
                // mismatch: only its shape is checked here.
                if !movement_shape_ok(&c["predicate"]) {
                    return None;
                }
                // `entity` defaults to `this` only when absent: a
                // present-but-malformed role (`null`, a number) is
                // unproven, not `this` -- reading it through
                // `unwrap_or("this")` fired the requirement against
                // the victim for a role nothing named.
                let entity = match c.get("entity") {
                    None => ctx.this,
                    Some(role) => match role.as_str() {
                        Some("this") => ctx.this,
                        Some("attacker") => ctx.attacker,
                        Some("direct_attacker") => ctx.direct_attacker,
                        _ => return None,
                    },
                };
                // A present-but-null/malformed `entity_type`
                // sub-predicate is unproven, not an absent one:
                // only a predicate naming neither it nor the
                // legacy `type` matches on presence alone. A
                // holder set is one id or a list of ids; any
                // other shape is the malformed case, not a
                // proven mismatch.
                let holder_set = |spec: &Value| {
                    spec.is_string()
                        || spec
                            .as_array()
                            .is_some_and(|list| list.iter().all(Value::is_string))
                };
                let type_matches = match entity_subpredicate(&c["predicate"], "entity_type") {
                    Some(spec) => {
                        if !holder_set(spec) {
                            return None;
                        }
                        self.entity_matches(spec, entity)
                    }
                    None => {
                        let spec = &c["predicate"]["type"];
                        if !spec.is_null() && !holder_set(spec) {
                            return None;
                        }
                        spec.is_null() && entity.is_some() || self.entity_matches(spec, entity)
                    }
                };
                if !type_matches {
                    return Some(false);
                }
                movement_matches(&c["predicate"], role_state(c, ctx))
            }
            "random_chance" => {
                // The codec's chance is a float or an
                // `enchantment_level` amount; anything else (a
                // `constant` level value, a string, a missing
                // field) is unproven, not a chance to evaluate --
                // reading it through `level_value` let
                // `{"type":"minecraft:constant","value":2}` fire
                // always. The amount itself must be a level value
                // this evaluator knows, too: an unknown/missing
                // amount type (or a malformed known one) read
                // through `level_value` as a proven 0, spending
                // the draw and letting `inverted` flip that 0
                // into a firing requirement. `level_value_f64`
                // is the strict shape check (`None` for exactly
                // those shapes); the chance still evaluates in
                // f32 as before. Fail closed without drawing, as
                // the malformed terms above do.
                let chance = match &c["chance"] {
                    Value::Number(n) => n.as_f64().map(|f| f as f32),
                    Value::Object(o)
                        if o.get("type").and_then(Value::as_str)
                            .is_some_and(|t| bare_type(t) == "enchantment_level") =>
                    {
                        o.get("amount")
                            .filter(|amount| level_value_f64(amount, level).is_some())
                            .map(|amount| level_value(amount, level))
                    }
                    _ => None,
                };
                chance.map(|chance| random.next_float() < chance)
            }
            // `LocationCheck.test`: the predicate at ORIGIN (the entity's
            // position, or the captured place's origin). Without either the
            // check fails, as a loot roll's does.
            "location_check" => {
                let mut owned = horizon_world::loot::LootPlace::default();
                let place = match ctx.place {
                    Some(p) => Some(p),
                    None => ctx.origin.map(|origin| {
                        owned = horizon_world::loot::LootPlace {
                            origin: Some(origin),
                            ..Default::default()
                        };
                        &owned
                    }),
                };
                let items = ctx.items;
                Some(horizon_world::loot::evaluate_location_check(
                    c,
                    place,
                    None,
                    &|registry, value| location_holder_set(items, registry, value),
                ))
            }
            // An unknown/foreign condition type is unproven:
            // vanilla refuses it at load, so no answer here is
            // a proven false for `inverted` to flip.
            _ => None,
        }
    }
}

/// Whether `value` is an object naming no field outside `allowed`:
/// the fail-closed gate for predicate fields `condition` does not
/// evaluate. A non-object (including a missing predicate) is not
/// proven either.
fn only_keys(value: &Value, allowed: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.keys().all(|key| allowed.contains(&key.as_str())))
}

/// One `entity_properties` sub-predicate by name, in whichever
/// `ResourceLocation` spelling the definition wrote it: the
/// explicit `minecraft:` form wins, then empty-namespace, then
/// bare -- the priority `parse_entry` stores effect components
/// with. `None` only when no spelling is present.
fn entity_subpredicate<'a>(predicate: &'a Value, name: &str) -> Option<&'a Value> {
    // Allocation-free spelling match: the former form built two
    // `format!` key strings per call, and one `entity_properties`
    // requirement reaches this nine times (the shape gate, the
    // type read, `movement_shape_ok` twice over, and
    // `movement_matches`), so every combat magnitude evaluation
    // paid up to eighteen small allocations to find three keys.
    // The predicate object is tiny (the `only_keys` gate bounds
    // it), so one key walk with the same priority -- full form
    // outright, then empty-namespace, then bare -- answers
    // identically; a foreign namespace still matches nothing,
    // and a non-object predicate is still `None`.
    let mut empty_namespace = None;
    let mut bare = None;
    for (key, value) in predicate.as_object()? {
        if key.strip_prefix("minecraft:") == Some(name) {
            return Some(value);
        } else if key.strip_prefix(':') == Some(name) {
            empty_namespace = Some(value);
        } else if key == name {
            bare = Some(value);
        }
    }
    empty_namespace.or(bare)
}

/// A `location_check`'s HolderSet (the block, fluid, biome and structure
/// sets a `LocationPredicate` names) against the item tables the context
/// carries: all four registries resolve there, under the directory names
/// `evaluate_location_check` passes (`worldgen/biome`,
/// `worldgen/structure` included -- resolving only block/fluid left every
/// biome/structure `#tag` requirement an empty set that never fired,
/// although `Items` loads both ordered tables). An unknown registry
/// resolves to nothing, as an unknown tag does; a bare id or list still
/// names its entries.
fn location_holder_set(items: Option<&Items>, registry: &str, value: &Value) -> Vec<String> {
    let members = |tag: &str| -> Vec<String> {
        let tags = match registry {
            "block" => items.map(|i| &i.block_tag_order),
            "fluid" => items.map(|i| &i.fluid_tag_order),
            "worldgen/biome" => items.map(|i| &i.biome_tag_order),
            "worldgen/structure" => items.map(|i| &i.structure_tag_order),
            _ => None,
        };
        // A row seeded bare/empty-namespace is the `minecraft:`
        // tag, as in every other seeded table here. One `#`
        // only (the `tag_members` rule): `##minecraft:logs`
        // names no tag and resolves to nothing.
        tags.and_then(|t| seeded_tag(t, tag.strip_prefix('#').unwrap_or(tag)))
            .map(|members| {
                // Members are ResourceLocations too: a tag seeded
                // with a bare/`:`-prefixed member names the
                // `minecraft:` entry the place captured, as
                // every other holder-set reader here already
                // canonicalizes it. Returning the stored spelling
                // never equalled the captured id, so the
                // requirement silently never fired.
                members
                    .iter()
                    .map(|member| resource_id(member).into_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    // A `#tag` inside a list expands like a bare tag (HolderSet order:
    // in place); returning it literally never matched a captured
    // block/fluid, so a requirement written that way silently never fired.
    let mut out = Vec::new();
    let mut one = |entry: &str| {
        if entry.starts_with('#') {
            out.extend(members(entry));
        } else {
            // Captured block/fluid/biome ids are full
            // ResourceLocations; a bare holder entry must
            // canonicalize or it never equals the captured id.
            out.push(resource_id(entry).into_owned());
        }
    };
    match value {
        Value::String(s) => one(s),
        Value::Array(a) => {
            for entry in a.iter().filter_map(Value::as_str) {
                one(entry);
            }
        }
        _ => {}
    }
    out
}
/// What enchantment requirement predicates can see.
#[derive(Clone, Copy, Default)]
pub struct EffectContext<'a> {
    pub items: Option<&'a Items>,
    /// The tool for `match_tool` (the enchanted item, or the ammo for ammo_use).
    pub tool: Option<&'a str>,
    /// Damage type id (e.g. `minecraft:fall`).
    pub damage_type: Option<&'a str>,
    pub is_direct: bool,
    /// Entity type ids: the victim/user ("this"), attacker and direct attacker.
    pub this: Option<&'a str>,
    pub attacker: Option<&'a str>,
    pub direct_attacker: Option<&'a str>,
    /// The direct attacker's fall distance and whether it flies (elytra or
    /// abilities), for `movement` and `flags` predicates.
    pub direct_motion: Option<(f64, bool)>,
    /// `LootContextParams.ORIGIN`: the entity's position, which
    /// `Enchantment.entityContext` and `Enchantment.damageContext` set to
    /// `entity.position()` (and `blockHitContext` to the hit block's centre).
    pub origin: Option<[f64; 3]>,
    /// The facts captured at [`Self::origin`] for a `location_check`
    /// (dimension, biome, block, light, fluid, sky, structures), when the
    /// caller could read them from its level. Without one, a `condition`'s
    /// `location_check` tests the position alone, and a field it cannot
    /// answer fails, as a loot roll without a captured place does.
    pub place: Option<&'a horizon_world::loot::LootPlace>,
    /// `LootContextParams.ENCHANTMENT_LEVEL`: the level of the enchantment
    /// whose effect is being evaluated, as the value-effect loops set it
    /// per effect. 0 outside one, where the level a caller passes to
    /// [`Enchantments::condition`] stands.
    pub enchantment_level: u32,
}
/// The fall distance and flying flag known for an `entity_properties` role.
fn role_state(c: &Value, ctx: &EffectContext<'_>) -> Option<(f64, bool)> {
    match c["entity"].as_str().unwrap_or("this") {
        "direct_attacker" => ctx.direct_motion,
        _ => None,
    }
}
/// Whether the `movement`/`flags` sub-predicates are shapes
/// [`movement_matches`] can evaluate: a present-but-malformed
/// bound/flag is unproven, not absent -- reading
/// `{"min": "1"}` / `"high"` through `as_f64` gave no bounds at
/// all, a bounds object naming no `min`/`max` this evaluator
/// reads (`{"minimum": 1}`, or a stray key beside a real bound)
/// likewise read as unbounded, and a string `is_flying` read
/// as no flag, so the requirement fired at any fall distance
/// (or, flag alone, with
/// no known state at all), the fail-closed rule the rest of
/// `condition` applies to malformed terms. An empty bounds
/// object stays vanilla's unbounded `MinMaxBounds`. Split out
/// so `entity_properties` can validate the shape before its
/// entity-type verdict, without an unanswerable-but-well-formed
/// movement preempting a proven type mismatch.
fn movement_shape_ok(predicate: &Value) -> bool {
    let fall = entity_subpredicate(predicate, "movement")
        .and_then(|movement| movement.get("fall_distance"));
    let flying = entity_subpredicate(predicate, "flags")
        .and_then(|flags| flags.get("is_flying"));
    let fall_ok = fall.is_none_or(|fall| {
        fall.is_number()
            || (only_keys(fall, &["min", "max"])
                && fall.as_object().is_some_and(|bounds| {
                    ["min", "max"]
                        .iter()
                        .all(|key| bounds.get(*key).is_none_or(Value::is_number))
                }))
    });
    fall_ok && flying.is_none_or(Value::is_boolean)
}
/// `EntityPredicate`'s `minecraft:movement` fall distance and
/// `minecraft:flags` is_flying (the parts enchantment requirements use).
/// `None` is unproven -- a malformed bound/flag, or a state this
/// context does not know -- not a proven mismatch.
fn movement_matches(predicate: &Value, state: Option<(f64, bool)>) -> Option<bool> {
    let fall = entity_subpredicate(predicate, "movement")
        .and_then(|movement| movement.get("fall_distance"));
    let flying = entity_subpredicate(predicate, "flags")
        .and_then(|flags| flags.get("is_flying"));
    if !movement_shape_ok(predicate) {
        return None;
    }
    if fall.is_none() && flying.is_none() {
        return Some(true);
    }
    let (distance, is_flying) = state?;
    // MinMaxBounds.Doubles: a number is an exact bound.
    let bound = |key: &str| {
        fall.and_then(|fall| {
            fall.as_f64()
                .or_else(|| fall.get(key).and_then(Value::as_f64))
        })
    };
    // MinMaxBounds.Doubles.matches
    Some(
        bound("min").is_none_or(|min| min <= distance)
            && bound("max").is_none_or(|max| distance <= max)
            && flying
                .and_then(Value::as_bool)
                .is_none_or(|f| f == is_flying),
    )
}
fn next_int<R: RandomSource>(random: &mut R, bound: i32) -> i32 {
    random.next_int_bound(bound.max(1)).unwrap_or(0)
}
/// `LevelBasedValue.calculate`.
pub fn level_value(v: &Value, level: u32) -> f32 {
    let l = level as f32;
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::Object(o) => {
            let f = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            match bare_type(o.get("type").and_then(Value::as_str).unwrap_or("")) {
                "linear" => f("base") + f("per_level_above_first") * (l - 1.0),
                "levels_squared" => l * l + f("added"),
                "clamped" => {
                    let value = level_value(&o["value"], level);
                    let (min, max) = (f("min"), f("max"));
                    // Mth.clamp compares the lower bound first and uses Math.min.
                    // Unlike f32::clamp it cannot panic when decoding missed bad bounds.
                    if value < min {
                        min
                    } else if value.is_nan() || value.total_cmp(&max).is_le() {
                        value
                    } else {
                        max
                    }
                }
                "fraction" => {
                    let d = level_value(&o["denominator"], level);
                    if d == 0.0 {
                        0.0
                    } else {
                        level_value(&o["numerator"], level) / d
                    }
                }
                "exponent" => {
                    level_value(&o["base"], level).powf(level_value(&o["power"], level))
                }
                "lookup" => {
                    let values = o.get("values").and_then(Value::as_array);
                    // Level 0 (no enchantment) takes the fallback, as
                    // an out-of-range level does; `level - 1` underflowed.
                    match values.and_then(|a| {
                        level.checked_sub(1).and_then(|i| a.get(i as usize))
                    }) {
                        Some(v) => v.as_f64().unwrap_or(0.0) as f32,
                        None => level_value(&o["fallback"], level),
                    }
                }
                // Recurse like `level_value_f64`: a constant wrapping a
                // nested level value evaluated there but read as 0 here,
                // so the f32 magnitude paths disagreed with the f64
                // Bedrock boundary on the same definition.
                "constant" => level_value(&o["value"], level),
                // An unknown/foreign type is not a constant: reading
                // its `value` field anyway let a definition vanilla
                // refuses at load (or a mod type this build does not
                // know) silently contribute that number to every
                // live magnitude (damage, protection, attributes).
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}
/// [`level_value`] evaluated in f64 for Bedrock boundaries whose
/// result must retain fraction precision. Unlike the f32 Horizon
/// evaluator, malformed or unsupported shapes return `None` instead
/// of silently reading as zero.
fn level_value_f64(v: &Value, level: u32) -> Option<f64> {
    let l = f64::from(level);
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Object(o) => {
            let field = |k: &str| o.get(k).and_then(Value::as_f64);
            match bare_type(o.get("type").and_then(Value::as_str).unwrap_or("")) {
                "linear" => Some(field("base")? + field("per_level_above_first")? * (l - 1.0)),
                "levels_squared" => Some(l * l + field("added")?),
                "clamped" => {
                    let value = level_value_f64(o.get("value")?, level)?;
                    let (min, max) = (field("min")?, field("max")?);
                    Some(if value < min {
                        min
                    } else if value.is_nan() || value.total_cmp(&max).is_le() {
                        value
                    } else {
                        max
                    })
                }
                "fraction" => {
                    let denominator = level_value_f64(o.get("denominator")?, level)?;
                    if denominator == 0.0 {
                        Some(0.0)
                    } else {
                        Some(level_value_f64(o.get("numerator")?, level)? / denominator)
                    }
                }
                "exponent" => Some(
                    level_value_f64(o.get("base")?, level)?
                        .powf(level_value_f64(o.get("power")?, level)?),
                ),
                "lookup" => match o
                    .get("values")
                    .and_then(Value::as_array)
                    .and_then(|values| {
                        level.checked_sub(1).and_then(|i| values.get(i as usize))
                    }) {
                    Some(value) => value.as_f64(),
                    None => level_value_f64(o.get("fallback")?, level),
                },
                "constant" => level_value_f64(o.get("value")?, level),
                // Unsupported type: `None`, so `attribute_add_f64`
                // falls back instead of trusting a stray `value`
                // field on a type this evaluator does not know.
                _ => None,
            }
        }
        _ => None,
    }
}
/// `EnchantmentValueEffect.process`.
pub fn apply_value_effect(
    effect: &Value,
    level: u32,
    random: &mut LegacyRandom,
    value: f32,
) -> f32 {
    match bare_type(effect["type"].as_str().unwrap_or("")) {
        "add" => value + level_value(&effect["value"], level),
        "multiply" => value * level_value(&effect["factor"], level),
        "set" => level_value(&effect["value"], level),
        "remove_binomial" => {
            let p = level_value(&effect["chance"], level);
            // Vanilla floors the count first (`Mth.floor(value)`)
            // and subtracts the removed count from the original
            // value, so a fractional value keeps its fraction and
            // the large-count approximation runs on the floored
            // count, not the raw float.
            let n = value.floor();
            // A non-finite count is malformed, not a roll: the
            // loop below would draw `i32::MAX` times for
            // `value = inf, p = 0` and hang the live path.
            if !n.is_finite() {
                return value;
            }
            // Far past any vanilla count (item damage/counts),
            // the per-unit loop is a hang a data pack can trigger
            // with a huge value and a near-0/1 chance (where
            // vanilla's approximation below does not apply).
            // Bound it: the exact answers at the ends, the same
            // normal approximation in between. Counts at or
            // under the cap keep vanilla's exact draws/stream.
            if n > 1_000_000.0 {
                if !(p > 0.0) {
                    return value;
                }
                if p >= 1.0 {
                    return value - n;
                }
                let miu = (f64::from(n) * f64::from(p)).floor();
                let sigma = (f64::from(n) * f64::from(p) * f64::from(1.0 - p)).sqrt();
                // Round like vanilla's approximation below: the
                // removed amount is a whole count, so a fractional
                // draw must not eat into the value's own fraction
                // (the floored-count rule at the top of this arm).
                let removed =
                    (miu + random.next_gaussian() * sigma).round().clamp(0.0, f64::from(n));
                return value - removed as f32;
            }
            // Normal approximation for large counts (written as vanilla's negated tests).
            let large = n > 128.0 && n * p >= 20.0 && n * (1.0 - p) >= 20.0;
            let removed = if large {
                let miu = (f64::from(n) * f64::from(p)).floor();
                let sigma = (f64::from(n) * f64::from(p) * f64::from(1.0 - p)).sqrt();
                ((miu + random.next_gaussian() * sigma).round() as i32).clamp(0, n as i32)
            } else {
                let mut d = 0;
                for _ in 0..n as i32 {
                    if random.next_float() < p {
                        d += 1;
                    }
                }
                d
            };
            value - removed as f32
        }
        "all_of" => effect["effects"]
            .as_array()
            .into_iter()
            .flatten()
            .fold(value, |v, e| apply_value_effect(e, level, random, v)),
        _ => value,
    }
}

#[cfg(any(test, feature = "test-support"))]
// `test-support` (dev-dependency of horizon-client-lib/command)
// compiles this module into a non-test build of this crate,
// where `sample`/`sample_items` have no caller (their only
// readers are this crate's `#[cfg(test)]` modules): silence
// that dead-code warning without claiming a live surface.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn demoted_zero_caller_surface_still_behaves() {
        // Pins for the `#[cfg(test)]` demotions above: no
        // production caller exists for those, but the bodies stay
        // honest. (`default_enchant_power` is not one of them --
        // server `bookshelf_power` calls it; an empty catalog seeds
        // no power-provider tag, so 0.0 here. `enchantment_cost_of`/
        // `has_custom_damage` below are private helpers live through
        // `enchantment_cost`/`modify_damage`, pinned directly.)
        assert_eq!(Items::empty().default_enchant_power("minecraft:bookshelf"), 0.0);
        let e = sample();
        let levels = [(Arc::from("minecraft:sharpness"), 1)];
        let tooltip = e.tooltip_text(&levels);
        assert_eq!(tooltip.len(), 1);
        assert!(!tooltip[0].1);
        let stack = ItemStack::new("minecraft:diamond_sword", 1);
        let mut random = LegacyRandom::new(42);
        assert!(e.enchantment_cost_of(&mut random, 2, 15, &stack) > 0);
        assert!(!e.has_custom_damage(&levels));
        assert_eq!(e.tooltip(&levels).len(), 1);
        assert!(e.modifier_rows(&stack).is_empty());
        assert!(
            e.enchant_from_provider(
                &sample_items(),
                "test:missing_provider",
                &mut random,
                &stack,
                0.0,
            )
            .is_empty()
        );
        // The `pub(crate)` helpers: tag membership in HolderSet order,
        // `#tag` item matching, and a zero enchantability selecting
        // nothing without drawing randomness.
        assert_eq!(e.tag("minecraft:in_enchanting_table").len(), 4);
        assert!(e.tag("minecraft:no_such_tag").is_empty());
        assert!(Enchantments::item_in(
            &sample_items(),
            &["#minecraft:enchantable/melee_weapon".to_owned()],
            "minecraft:diamond_sword",
        ));
        assert!(!Enchantments::item_in(
            &sample_items(),
            &["#minecraft:enchantable/melee_weapon".to_owned()],
            "minecraft:iron_boots",
        ));
        let before = random.state();
        assert!(e
            .select_with_value(
                &sample_items(),
                &mut random,
                "minecraft:diamond_sword",
                30,
                &e.tag("minecraft:in_enchanting_table").to_vec(),
                0,
            )
            .is_empty());
        assert_eq!(random.state(), before);
    }

    #[test]
    fn enchantable_component_converts_boxed_numbers() {
        // `Enchantable.CODEC` reads any boxed number: a Long/Float/
        // Double `value` is the enchantability, not 0 (which made
        // loot/table selection skip the stack entirely).
        let e = sample();
        for value in [
            horizon_core::nbt::Tag::Long(15),
            horizon_core::nbt::Tag::Float(15.0f32.to_bits()),
            horizon_core::nbt::Tag::Double(15.0f64.to_bits()),
        ] {
            let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
            stack.data_mut().set_other(
                "minecraft:enchantable",
                Some(horizon_core::nbt::Tag::compound([("value", value)])),
            );
            assert_eq!(e.enchantable_of(&stack), 15);
        }
        // Non-positive is not a valid enchantability.
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().set_other(
            "minecraft:enchantable",
            Some(horizon_core::nbt::Tag::compound([(
                "value",
                horizon_core::nbt::Tag::Long(0),
            )])),
        );
        assert_eq!(e.enchantable_of(&stack), 0);
        // Past `i32::MAX` saturates at the codec bound, as
        // `load_with` clamps its rows: a direct seeder's
        // `u32::MAX` read back negative at an `i32` boundary,
        // and selection bailed on it without spending the
        // draws the widest enchantability spends.
        let mut e = sample();
        e.props.insert(
            Arc::from("minecraft:golden_sword"),
            ItemProps {
                enchantable: u32::MAX,
            },
        );
        assert_eq!(e.enchantable("minecraft:golden_sword"), i32::MAX as u32);
        let items = sample_items();
        let pool = e.tag("minecraft:in_enchanting_table").to_vec();
        let mut huge_random = LegacyRandom::new(42);
        let huge = e.select_with_value(
            &items,
            &mut huge_random,
            "minecraft:diamond_sword",
            30,
            &pool,
            u32::MAX,
        );
        let mut clamped_random = LegacyRandom::new(42);
        let clamped = e.select_with_value(
            &items,
            &mut clamped_random,
            "minecraft:diamond_sword",
            30,
            &pool,
            i32::MAX as u32,
        );
        assert_eq!(huge, clamped);
        assert_eq!(huge_random.state(), clamped_random.state());
        assert_ne!(huge_random.state(), LegacyRandom::new(42).state());
    }

    #[test]
    fn bedrock_selection_is_min_cost_only_with_incompatible_soak() {
        let e = sample();
        let items = sample_items();
        // Min-cost only: Sharpness V (window 45..=65) and Feather
        // Falling IV (23..=29) are offered far above their Java max
        // windows; treasure (Mending, the curses) never from the
        // table pool, and a book is primary to everything supported.
        assert_eq!(
            e.bedrock_available_results(&items, "minecraft:diamond_sword", 50, &[], false),
            vec![
                (Arc::from("minecraft:sharpness"), 5),
                (Arc::from("minecraft:smite"), 5),
                (Arc::from("minecraft:unbreaking"), 3),
            ]
        );
        assert_eq!(
            e.bedrock_available_results(&items, "minecraft:book", 50, &[], false),
            vec![
                (Arc::from("minecraft:sharpness"), 5),
                (Arc::from("minecraft:smite"), 5),
                (Arc::from("minecraft:unbreaking"), 3),
                (Arc::from("minecraft:feather_falling"), 4),
            ]
        );
        // Pool restriction matches bare vanilla names.
        assert_eq!(
            e.bedrock_available_results(
                &items,
                "minecraft:diamond_sword",
                50,
                &["smite"],
                false
            ),
            vec![(Arc::from("minecraft:smite"), 5)]
        );
        // All-zero rolls: e_cost 26 fixes Sharpness/Smite/Unbreaking
        // III; Smite is drawn second, skipped as incompatible with
        // Sharpness (soaking its weight), then Unbreaking lands.
        assert_eq!(
            e.bedrock_select(
                &items,
                "minecraft:diamond_sword",
                10,
                30,
                &[],
                false,
                &[0.0; 16]
            ),
            vec![
                (Arc::from("minecraft:sharpness"), 3),
                (Arc::from("minecraft:unbreaking"), 3),
            ]
        );
        assert!(e
            .bedrock_select(&items, "minecraft:diamond_sword", 0, 30, &[], false, &[])
            .is_empty());
        // Single provider: clamped, applicability-gated, book takes it.
        assert_eq!(
            e.bedrock_single_provider(&items, "minecraft:diamond_sword", "sharpness", 99),
            vec![(Arc::from("minecraft:sharpness"), 5)]
        );
        assert!(e
            .bedrock_single_provider(&items, "minecraft:diamond_sword", "feather_falling", 4)
            .is_empty());
        assert_eq!(
            e.bedrock_single_provider(&items, "minecraft:book", "minecraft:mending", 0),
            vec![(Arc::from("minecraft:mending"), 1)]
        );
        // Bookshelf power reads the provider block tag.
        let mut catalog = Items::empty();
        catalog.set_tags(
            crate::items::TagRegistry::Block,
            HashMap::from([(
                "minecraft:enchantment_power_provider".to_owned(),
                vec!["minecraft:bookshelf".to_owned()],
            )]),
        );
        assert_eq!(catalog.default_enchant_power("minecraft:bookshelf"), 1.0);
        assert_eq!(catalog.default_enchant_power("minecraft:stone"), 0.0);
    }

    #[test]
    fn bedrock_pool_resolution_keeps_alias_tag_and_named_matches() {
        // Pins for resolving the treasure tag and pool once in
        // `bedrock_available_results`: every spelling that
        // matched per candidate still matches, and only it.
        let mut e = sample();
        let items = sample_items();
        e.tags
            .insert("minecraft:curse".to_owned(), vec![Arc::from("binding")]);
        // A curse named by another edition's spelling resolves
        // to the entry held, not to a same-effect namesake.
        assert_eq!(
            e.bedrock_available_results(&items, "minecraft:book", 50, &["binding"], true),
            vec![(Arc::from("minecraft:binding_curse"), 1)]
        );
        // A `#tag` pool entry expands through the same alias
        // identity for its members, bare tag name included.
        assert_eq!(
            e.bedrock_available_results(&items, "minecraft:book", 50, &["#curse"], true),
            vec![(Arc::from("minecraft:binding_curse"), 1)]
        );
        // The treasure gate still filters pool picks it does
        // not hold, however the pool named them.
        assert_eq!(
            e.bedrock_available_results(
                &items,
                "minecraft:book",
                50,
                &["binding", "#minecraft:in_enchanting_table", "mending"],
                false
            ),
            vec![
                (Arc::from("minecraft:sharpness"), 5),
                (Arc::from("minecraft:smite"), 5),
                (Arc::from("minecraft:unbreaking"), 3),
                (Arc::from("minecraft:feather_falling"), 4),
            ]
        );
        // A direct entry naming a row the index does not hold
        // still matches that row by name alone.
        let mut named = e.list[0].clone();
        named.id = Arc::from("test:bare_entry");
        e.list.push(named);
        assert_eq!(
            e.bedrock_available_results(&items, "minecraft:book", 50, &["test:bare_entry"], true),
            vec![(Arc::from("test:bare_entry"), 5)]
        );
    }

    #[test]
    fn bare_resource_names_and_tag_pools_resolve_like_vanilla() {
        let e = sample();
        let items = sample_items();
        // A `#tag` pool entry expands to its members.
        assert_eq!(
            e.bedrock_available_results(
                &items,
                "minecraft:diamond_sword",
                50,
                &["#minecraft:in_enchanting_table"],
                false
            ),
            e.bedrock_available_results(&items, "minecraft:diamond_sword", 50, &[], false)
        );
        // A provider cost at the i32 edge selects instead of overflowing.
        assert!(
            !e.bedrock_select(
                &items,
                "minecraft:diamond_sword",
                10,
                i32::MAX,
                &[],
                false,
                &[0.5; 16]
            )
            .is_empty()
        );
        // Bare component/attribute names take the minecraft namespace
        // on the read side, matching how definitions are stored.
        let definition = json!({"effects":{
            "damage":[{"effect":{"type":"add","value":2.0}}],
            "attributes":[{"attribute":"mining_efficiency","id":"enchantment.efficiency",
                "amount":3.0,"operation":"minecraft:add_value"}],
            "prevent_armor_change":{}}});
        let reg = Enchantments::default()
            .with_entries([("test:bare", &definition)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().enchantments.push(("test:bare".into(), 1));
        let ctx = EffectContext::default();
        assert_eq!(
            reg.modify_value_with(
                "test:bare",
                1,
                "damage",
                &ctx,
                &mut LegacyRandom::new(0),
                1.0
            ),
            3.0
        );
        assert!(reg.has_component(&stack, "prevent_armor_change"));
        assert_eq!(
            reg.attribute_add(Some(&stack), "mining_efficiency"),
            3.0
        );
        assert_eq!(
            reg.attribute_add(Some(&stack), "minecraft:mining_efficiency"),
            3.0
        );
    }


    #[test]
    fn bare_ids_resolve_on_every_live_enchant_path() {
        // ResourceLocation default namespace, read side: bare
        // enchantment/item/entity/damage/tag names are the
        // `minecraft:` entries, as a data pack (and the Bedrock
        // boundary) writes them. Before this, each bare form
        // below silently matched nothing on a live path.
        let e = sample();
        let items = sample_items();
        assert!(e.get("sharpness").is_some());
        assert!(e.in_tag("#in_enchanting_table", "sharpness"));
        assert!(e.is_curse("binding_curse") == e.is_curse("minecraft:binding_curse"));
        assert!(!e.compatible("sharpness", "minecraft:sharpness"));
        assert!(!e.compatible("sharpness", "smite"));
        assert_eq!(e.enchantable("diamond_sword"), 10);
        assert!(e.can_enchant(&items, "sharpness", "diamond_sword"));
        // Pool dedup across spellings, bare book, bare tag pool.
        let pool: Vec<Arc<str>> = ["sharpness", "minecraft:sharpness", "#in_enchanting_table"]
            .iter()
            .map(|s| Arc::from(*s))
            .collect();
        let available = e.available_results(&items, 20, "book", &pool);
        assert_eq!(
            available
                .iter()
                .filter(|(id, _)| &**id == "minecraft:sharpness")
                .count(),
            1,
            "{available:?}"
        );
        assert!(
            available
                .iter()
                .any(|(id, _)| &**id == "minecraft:feather_falling")
        );
        // Bare exclusive_set id/tag in a synced definition.
        let by_id = json!({"exclusive_set":"smite","effects":{}});
        let by_tag = json!({"exclusive_set":"#tooltip_order","effects":{}});
        let e2 = sample()
            .with_entries([("bare_excl", &by_id), ("test:by_tag", &by_tag)])
            .unwrap()
            .unwrap();
        assert!(e2.get("bare_excl").is_some());
        assert!(!e2.compatible("bare_excl", "smite"));
        assert!(!e2.compatible("test:by_tag", "unbreaking"));
        // Bare entity/damage requirement specs (smite/feather
        // falling magnitudes are live through modify_value).
        assert!(e.entity_matches(&json!("#sensitive_to_smite"), Some("zombie")));
        assert!(e.entity_matches(&json!("zombie"), Some("minecraft:zombie")));
        let ctx = EffectContext {
            damage_type: Some("fall"),
            ..Default::default()
        };
        let req = json!({"type":"damage_source_properties",
            "predicate":{"tags":[{"expected":true,"id":"#is_fall"}]}});
        assert!(e.condition(&req, 1, &ctx, &mut LegacyRandom::new(0)));
        // Bare location holder entries canonicalize.
        assert_eq!(
            location_holder_set(Some(&items), "block", &json!(["bookshelf"])),
            vec!["minecraft:bookshelf".to_owned()]
        );
    }

    #[test]
    fn empty_namespace_ids_resolve_like_vanilla() {
        // `ResourceLocation.parse` defaults an empty namespace
        // too: `:sharpness` is `minecraft:sharpness`, as the
        // identifier owner canonicalizes tag entries. Before
        // this, `resource_id`/`bare_type` treated the leading
        // colon as a foreign namespace and every live path
        // below silently matched nothing.
        let e = sample();
        let items = sample_items();
        assert!(e.get(":sharpness").is_some());
        assert!(e.in_tag("#:in_enchanting_table", ":sharpness"));
        assert!(!e.compatible(":sharpness", "sharpness"));
        assert!(!e.compatible(":sharpness", ":smite"));
        assert_eq!(e.enchantable(":diamond_sword"), 10);
        assert!(e.can_enchant(&items, ":sharpness", ":diamond_sword"));
        // Pool dedup across spellings, empty-namespace book/tag.
        let pool: Vec<Arc<str>> = [":sharpness", "minecraft:sharpness", "#:in_enchanting_table"]
            .iter()
            .map(|s| Arc::from(*s))
            .collect();
        let available = e.available_results(&items, 20, ":book", &pool);
        assert_eq!(
            available
                .iter()
                .filter(|(id, _)| &**id == "minecraft:sharpness")
                .count(),
            1,
            "{available:?}"
        );
        // Bedrock pool/single-provider curse aliases in the
        // empty-namespace spelling.
        let curse = json!({"max_level":1,"supported_items":"minecraft:book","effects":{}});
        let reg = Enchantments::default()
            .with_entries([("minecraft:curse_of_binding", &curse)])
            .unwrap()
            .unwrap();
        assert_eq!(
            reg.bedrock_single_provider(&items, ":book", ":binding", 5),
            vec![(Arc::from("minecraft:curse_of_binding"), 1)]
        );
        assert_eq!(
            reg.bedrock_available_results(&items, ":book", 50, &[":binding"], true),
            vec![(Arc::from("minecraft:curse_of_binding"), 1)]
        );
        // Empty-namespace effect component/type spellings in a
        // definition, read back through the live magnitude and
        // curse-gate paths.
        let definition = json!({"effects":{
            ":damage":[{"effect":{"type":":add","value":2.0}}],
            ":prevent_armor_change":{}}});
        let reg = Enchantments::default()
            .with_entries([(":empty_ns", &definition)])
            .unwrap()
            .unwrap();
        assert!(reg.get("minecraft:empty_ns").is_some());
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack
            .data_mut()
            .enchantments
            .push(("minecraft:empty_ns".into(), 1));
        assert_eq!(
            reg.modify_value_with(
                ":empty_ns",
                1,
                ":damage",
                &EffectContext::default(),
                &mut LegacyRandom::new(0),
                1.0
            ),
            3.0
        );
        assert!(reg.has_component(&stack, ":prevent_armor_change"));
        assert!(reg.prevents_armor_change(&stack));
        // Empty-namespace requirement specs.
        assert!(e.entity_matches(&json!("#:sensitive_to_smite"), Some(":zombie")));
        let ctx = EffectContext {
            damage_type: Some(":fall"),
            ..Default::default()
        };
        let req = json!({"type":":damage_source_properties",
            "predicate":{"tags":[{"expected":true,"id":"#:is_fall"}]}});
        assert!(e.condition(&req, 1, &ctx, &mut LegacyRandom::new(0)));
    }

    #[test]
    fn bare_keyed_props_rows_answer_the_minecraft_item() {
        // The read side canonicalizes (`enchantable("diamond_sword")`
        // above), but a props row seeded under the bare or
        // empty-namespace spelling -- a Bedrock catalog's item
        // name, in `load_with`'s defaults or a direct seeder of
        // the pub table -- was stored verbatim and matched
        // nothing, silently zeroing enchantability (and with it
        // table cost / loot selection) for that item.
        let mut e = sample();
        e.props.insert(
            Arc::from("golden_sword"),
            ItemProps { enchantable: 22 },
        );
        e.props.insert(
            Arc::from(":netherite_sword"),
            ItemProps { enchantable: 15 },
        );
        assert_eq!(e.enchantable("minecraft:golden_sword"), 22);
        assert_eq!(e.enchantable("golden_sword"), 22);
        assert_eq!(e.enchantable(":netherite_sword"), 15);
        assert_eq!(e.enchantable("minecraft:netherite_sword"), 15);
        // A foreign namespace is a mod's own item: it never
        // falls back to vanilla's bare row.
        assert_eq!(e.enchantable("test:golden_sword"), 0);
        // The canonical row wins over its bare twin.
        assert_eq!(e.enchantable("diamond_sword"), 10);
        // With no canonical row, empty-namespace wins over bare.
        e.props.insert(Arc::from("trident"), ItemProps { enchantable: 8 });
        e.props
            .insert(Arc::from(":trident"), ItemProps { enchantable: 9 });
        assert_eq!(e.enchantable("minecraft:trident"), 9);
        // A name past the seeded lookup's stack buffer still
        // resolves every spelling (its allocating fallback):
        // bare row by canonical name, empty-namespace row by
        // bare name, and no foreign-namespace fallback.
        let long = "x".repeat(200);
        e.props.insert(
            Arc::from(long.as_str()),
            ItemProps { enchantable: 31 },
        );
        assert_eq!(e.enchantable(&format!("minecraft:{long}")), 31);
        assert_eq!(e.enchantable(&format!("test:{long}")), 0);
        let long_empty = "y".repeat(200);
        e.props.insert(
            Arc::from(format!(":{long_empty}").as_str()),
            ItemProps { enchantable: 32 },
        );
        assert_eq!(e.enchantable(&long_empty), 32);

        // `load_with` publishes defaults under the canonical id,
        // an explicit full-id entry winning over its bare twin.
        let root = std::env::temp_dir().join(format!(
            "horizon-enchantment-props-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("items.json"), b"{}").unwrap();
        let defaults = horizon_world::item_defaults::ItemDefaults::from_prototypes([
            (
                "golden_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 22}}),
            ),
            (
                ":iron_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 9}}),
            ),
            (
                "minecraft:iron_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 14}}),
            ),
            // A bare name sorting after `minecraft:` must not
            // overwrite the full-id row, and a bare row must not
            // overwrite its empty-namespace twin: spelling
            // priority, not the entries' id order.
            (
                "netherite_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 5}}),
            ),
            (
                ":netherite_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 7}}),
            ),
            (
                "minecraft:netherite_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 15}}),
            ),
            (
                "wooden_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 3}}),
            ),
            (
                ":wooden_sword".to_owned(),
                json!({"minecraft:enchantable": {"value": 4}}),
            ),
        ]);
        let loaded = Enchantments::load(&root, &defaults).unwrap();
        assert_eq!(loaded.enchantable("minecraft:golden_sword"), 22);
        assert_eq!(loaded.enchantable("golden_sword"), 22);
        assert_eq!(loaded.enchantable("iron_sword"), 14);
        assert_eq!(loaded.enchantable("minecraft:netherite_sword"), 15);
        assert_eq!(loaded.enchantable("wooden_sword"), 4);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bare_keyed_tag_tables_answer_the_minecraft_tag() {
        // `props` rows seeded bare already answer (above); the
        // pub tag tables a direct seeder fills had no such
        // fallback: a bare/`:`-keyed `in_enchanting_table` row
        // matched nothing, so the treasure gate filtered every
        // candidate out of the table, and bare entity/damage
        // tag rows made smite/feather-falling requirements
        // never fire.
        let mut e = sample();
        // The canonical row wins over its bare twin.
        e.tags.insert(
            "in_enchanting_table".into(),
            vec![Arc::from("minecraft:mending")],
        );
        assert!(e.in_tag("minecraft:in_enchanting_table", "minecraft:sharpness"));
        assert!(!e.in_tag("minecraft:in_enchanting_table", "minecraft:mending"));
        // Without it, empty-namespace wins over bare.
        e.tags.remove("minecraft:in_enchanting_table");
        e.tags.insert(
            ":in_enchanting_table".into(),
            vec![Arc::from("minecraft:unbreaking")],
        );
        assert!(e.in_tag("#in_enchanting_table", "minecraft:unbreaking"));
        assert!(!e.in_tag("minecraft:in_enchanting_table", "minecraft:mending"));
        // A foreign namespace never falls back to the bare row.
        assert!(!e.in_tag("test:in_enchanting_table", "minecraft:mending"));
        // Holder-set expansion reads the same seeded rows.
        assert_eq!(
            holder_set_ids(&json!("#in_enchanting_table"), &e.tags),
            vec![Arc::from("minecraft:unbreaking")]
        );
        // Entity/damage tag tables likewise.
        e.entity_tags.remove("minecraft:sensitive_to_smite");
        e.entity_tags.insert(
            "sensitive_to_smite".into(),
            ["minecraft:zombie".to_owned()].into_iter().collect(),
        );
        assert!(e.entity_matches(
            &json!("#minecraft:sensitive_to_smite"),
            Some("minecraft:zombie")
        ));
        e.damage_tags.remove("minecraft:is_fall");
        e.damage_tags.insert(
            ":is_fall".into(),
            ["minecraft:fall".to_owned()].into_iter().collect(),
        );
        let ctx = EffectContext {
            damage_type: Some("minecraft:fall"),
            ..Default::default()
        };
        let req = json!({"type":"minecraft:damage_source_properties",
            "predicate":{"tags":[{"expected":true,"id":"#minecraft:is_fall"}]}});
        assert!(e.condition(&req, 1, &ctx, &mut LegacyRandom::new(0)));
    }

    #[test]
    fn curse_spellings_are_one_enchantment_across_editions() {
        // The sample registry is Java-shaped (`binding_curse`);
        // Bedrock's `binding` and this server's `curse_of_binding`
        // must still reach it on every live path, where the
        // one-way alias mapping missed it entirely (and called
        // the curse compatible with itself).
        let mut e = sample();
        let items = sample_items();
        e.tags.insert(
            "minecraft:curse".to_owned(),
            vec![Arc::from("minecraft:binding_curse")],
        );
        for name in ["binding", "binding_curse", "curse_of_binding", ":binding"] {
            assert_eq!(
                e.get(name).map(|d| &*d.id),
                Some("minecraft:binding_curse"),
                "{name}"
            );
            assert!(e.is_curse(name), "{name}");
        }
        assert!(!e.compatible("binding", "curse_of_binding"));
        assert!(e.compatible("binding", "sharpness"));
        let mut stack = ItemStack::new("minecraft:diamond_chestplate", 1);
        stack.data_mut().enchantments.push(("binding".into(), 1));
        assert!(e.prevents_armor_change(&stack));
        assert_eq!(
            e.bedrock_single_provider(&items, "minecraft:book", "binding", 5),
            vec![(Arc::from("minecraft:binding_curse"), 1)]
        );
        assert_eq!(
            e.bedrock_available_results(&items, "minecraft:book", 50, &["binding"], true),
            vec![(Arc::from("minecraft:binding_curse"), 1)]
        );
        // Both spellings in one pool are one holder, offered once.
        let pool: Vec<Arc<str>> = ["binding", "curse_of_binding"]
            .iter()
            .map(|s| Arc::from(*s))
            .collect();
        assert_eq!(
            e.available_results(&items, 50, "minecraft:book", &pool),
            vec![(Arc::from("minecraft:binding_curse"), 1)]
        );
        // The reverse registry shape: only `curse_of_vanishing`
        // stored, every spelling answers, and an exact
        // `minecraft:binding` entry is never shadowed by the alias.
        let definition = |max_level| {
            json!({"max_level":max_level,"supported_items":"minecraft:book","effects":{}})
        };
        let reg = Enchantments::default()
            .with_entries([
                ("minecraft:curse_of_vanishing", &definition(1)),
                ("minecraft:binding", &definition(3)),
                ("minecraft:curse_of_binding", &definition(1)),
            ])
            .unwrap()
            .unwrap();
        for name in ["vanishing", "vanishing_curse", "curse_of_vanishing"] {
            assert_eq!(
                reg.get(name).map(|d| &*d.id),
                Some("minecraft:curse_of_vanishing"),
                "{name}"
            );
        }
        assert_eq!(reg.get("binding").unwrap().max_level, 3);
        assert_eq!(reg.get("curse_of_binding").unwrap().max_level, 1);
        // A foreign namespace's `binding` is its own entry.
        assert!(reg.get("test:binding").is_none());
        assert!(!same_enchant("test:binding", "binding"));
    }

    #[test]
    fn compatible_resolves_each_name_once_without_collapsing_distinct_entries() {
        // Pins for the allocation-free `compatible`: identity is
        // the resolved entry when both names resolve, so a
        // registry holding two exact curse spellings as distinct
        // entries keeps them compatible, while one entry reached
        // through another spelling is still itself. An
        // `exclusive_set` naming one curse spelling excludes the
        // entry stored under another, and unresolved curse
        // spellings are still one enchantment.
        let definition = |exclusive: Value| {
            json!({"max_level":1,"supported_items":"minecraft:book",
                "exclusive_set":exclusive,"effects":{}})
        };
        let distinct = Enchantments::default()
            .with_entries([
                ("minecraft:binding", &definition(json!([]))),
                ("minecraft:curse_of_binding", &definition(json!([]))),
            ])
            .unwrap()
            .unwrap();
        assert!(distinct.compatible("binding", "curse_of_binding"));
        assert!(!distinct.compatible("binding", ":binding"));
        let reg = Enchantments::default()
            .with_entries([
                ("minecraft:binding_curse", &definition(json!([]))),
                ("test:ward", &definition(json!(["binding"]))),
            ])
            .unwrap()
            .unwrap();
        assert!(!reg.compatible("binding", "curse_of_binding"));
        assert!(!reg.compatible("test:ward", "curse_of_binding"));
        assert!(!reg.compatible("curse_of_binding", "test:ward"));
        assert!(reg.compatible("test:ward", "vanishing"));
        let empty = Enchantments::default();
        assert!(!empty.compatible("binding", "curse_of_binding"));
        assert!(empty.compatible("binding", "vanishing_curse"));
        assert!(same_enchant(":sharpness", "sharpness"));
        assert!(same_enchant(":", "minecraft:"));
        assert!(!same_enchant("", "minecraft:"));
        assert!(!same_enchant("test:binding", "binding"));
    }

    #[test]
    fn available_results_never_offers_below_min_level() {
        // Cost windows: L1 1..=5, L2 11..=15, L3 21..=25, min_level 3.
        let definition = json!({"min_level":3,"max_level":5,"weight":1,
            "supported_items":"minecraft:book","slots":["mainhand"],
            "min_cost":{"base":1,"per_level_above_first":10},
            "max_cost":{"base":5,"per_level_above_first":10},"effects":{}});
        let e = Enchantments::default()
            .with_entries([("test:minned", &definition)])
            .unwrap()
            .unwrap();
        let pool = [Arc::from("test:minned")];
        let items = sample_items();
        // 12 sits in L2's window only: below min_level, so no offer.
        assert!(e
            .available_results(&items, 12, "minecraft:book", &pool)
            .is_empty());
        // 22 sits in L3's window: offered at exactly min_level.
        assert_eq!(
            e.available_results(&items, 22, "minecraft:book", &pool),
            vec![(Arc::from("test:minned"), 3)]
        );
    }

    #[test]
    fn definition_numbers_clamp_to_vanilla_codec_ranges() {
        // Extreme data-pack numbers must saturate/clamp, never
        // truncate through `as`: 2^32+5 was max_level 5, a huge
        // max_level hung the selection level scan, and a cost
        // past i32 wrapped to a free (negative) window.
        let definition = json!({"min_level":999,"max_level":4294967301u64,
            "weight":4294967297u64,"anvil_cost":4294967295u64,
            "supported_items":"minecraft:book","slots":["mainhand"],
            "min_cost":{"base":5000000000i64,"per_level_above_first":-5000000000i64},
            "max_cost":{"base":1,"per_level_above_first":0},"effects":{}});
        let e = Enchantments::default()
            .with_entries([("test:extreme", &definition)])
            .unwrap()
            .unwrap();
        let entry = e.get("test:extreme").unwrap();
        assert_eq!(entry.max_level, 255);
        assert_eq!(entry.min_level, 255);
        assert_eq!(entry.weight, 1024);
        assert_eq!(entry.anvil_cost, i32::MAX as u32);
        assert_eq!(entry.min_cost.base, i32::MAX);
        assert_eq!(entry.min_cost.per_level, i32::MIN);
        // The clamped scan answers at once (no offer: the saturated
        // minimum cost is unreachable), where the unclamped
        // max_level walked billions of levels.
        assert!(e
            .bedrock_available_results(&sample_items(), "minecraft:book", 50, &[], true)
            .is_empty());
        // Provider costs saturate the same way: 2^32+5 truncated
        // to a near-free min_cost through `as i32`.
        let provider = parse_provider(
            &json!({"type":"minecraft:enchantments_by_cost_with_difficulty",
                "enchantments":[],"min_cost":4294967301i64,
                "max_cost_span":-4294967301i64}),
            &HashMap::new(),
        );
        assert!(matches!(
            provider,
            Some(EnchantmentProvider::ByCostWithDifficulty {
                min_cost: i32::MAX,
                max_cost_span: i32::MIN,
                ..
            })
        ));
        // Float-form integers are the same codec `int`s Java's
        // `Number.intValue()` reads (`5.0` is 5, `10.9` truncates
        // to 10): serde's `as_i64`/`as_u64` rejected them, silently
        // defaulting the levels, weight, anvil cost and cost
        // windows of a generator-emitted definition.
        let float_form = json!({"min_level":2.0,"max_level":5.0,
            "weight":10.0,"anvil_cost":4.0,
            "supported_items":"minecraft:book","slots":["mainhand"],
            "min_cost":{"base":10.9,"per_level_above_first":11.0},
            "max_cost":{"base":21.0,"per_level_above_first":11.0},
            "effects":{}});
        let e = Enchantments::default()
            .with_entries([("test:float_form", &float_form)])
            .unwrap()
            .unwrap();
        let entry = e.get("test:float_form").unwrap();
        assert_eq!(entry.min_level, 2);
        assert_eq!(entry.max_level, 5);
        assert_eq!(entry.weight, 10);
        assert_eq!(entry.anvil_cost, 4);
        assert_eq!(entry.min_cost.base, 10);
        assert_eq!(entry.min_cost.per_level, 11);
        assert_eq!(entry.max_cost.base, 21);
        // A float-form provider cost parses the same way instead
        // of keeping the registration it was meant to replace.
        let provider = parse_provider(
            &json!({"type":"minecraft:enchantments_by_cost_with_difficulty",
                "enchantments":[],"min_cost":5.0,"max_cost_span":18.0}),
            &HashMap::new(),
        );
        assert!(matches!(
            provider,
            Some(EnchantmentProvider::ByCostWithDifficulty {
                min_cost: 5,
                max_cost_span: 18,
                ..
            })
        ));
    }

    #[test]
    fn level_value_clamping_uses_the_lower_bound_first() {
        let value =
            |min, max| json!({"type":"minecraft:clamped", "value":3.0, "min":min, "max":max});
        assert_eq!(level_value(&value(4.0, 5.0), 1), 4.0);
        assert_eq!(level_value(&value(1.0, 2.0), 1), 2.0);
        // Vanilla's codec rejects inverted bounds. If one arrives anyway, the
        // evaluator follows the comparison order without panicking.
        assert_eq!(level_value(&value(4.0, 2.0), 1), 4.0);
    }

    #[test]
    fn holder_set_lists_and_edge_levels_stay_honest() {
        // A `#tag` inside an entity_type list resolves, not just a bare tag.
        let mut e = Enchantments::default();
        e.entity_tags.insert(
            "minecraft:sensitive_to_smite".to_owned(),
            ["minecraft:zombie".to_owned()].into_iter().collect(),
        );
        let spec = json!(["#minecraft:sensitive_to_smite", "minecraft:skeleton"]);
        assert!(e.entity_matches(&spec, Some("minecraft:zombie")));
        assert!(e.entity_matches(&spec, Some("minecraft:skeleton")));
        assert!(!e.entity_matches(&spec, Some("minecraft:creeper")));
        // Lookup at level 0 takes the fallback instead of underflowing.
        let lookup = json!({"type":"minecraft:lookup","values":[1.0,2.0],"fallback":9.0});
        assert_eq!(level_value(&lookup, 0), 9.0);
        assert_eq!(level_value(&lookup, 2), 2.0);
        // Extreme costs wrap like Java ints instead of panicking.
        let cost = Cost {
            base: i32::MAX,
            per_level: 8,
        };
        assert_eq!(cost.calculate(2), i32::MAX.wrapping_add(8));
        // A negative bookshelf count rolls exactly like zero bookshelves.
        let table = sample();
        let mut a = LegacyRandom::new(7);
        let mut b = LegacyRandom::new(7);
        assert_eq!(
            table.enchantment_cost(&mut a, 2, -3, "minecraft:diamond_sword"),
            table.enchantment_cost(&mut b, 2, 0, "minecraft:diamond_sword")
        );
    }

    #[test]
    fn exclusive_set_list_expands_tag_entries() {
        // `exclusive_set` is a HolderSet: a list may mix ids and
        // `#tag`s. The tag entry must expand to its members, or
        // `compatible` (the live conflict check) never sees them.
        let definition = json!({"supported_items":"minecraft:book","slots":["mainhand"],
            "exclusive_set":["#minecraft:in_enchanting_table","minecraft:mending"],
            "effects":{}});
        let e = sample()
            .with_entries([("test:exclusive", &definition)])
            .unwrap()
            .unwrap();
        // Sharpness is in the tag, mending is named beside it.
        assert!(!e.compatible("test:exclusive", "minecraft:sharpness"));
        assert!(!e.compatible("test:exclusive", "minecraft:mending"));
        assert!(e.compatible("test:exclusive", "minecraft:binding_curse"));
        // The bare forms keep working: one id, and one `#tag`.
        let by_id = json!({"exclusive_set":"minecraft:sharpness","effects":{}});
        let by_tag = json!({"exclusive_set":"#minecraft:tooltip_order","effects":{}});
        let e = sample()
            .with_entries([("test:by_id", &by_id), ("test:by_tag", &by_tag)])
            .unwrap()
            .unwrap();
        assert!(!e.compatible("test:by_id", "minecraft:sharpness"));
        assert!(e.compatible("test:by_id", "minecraft:smite"));
        assert!(!e.compatible("test:by_tag", "minecraft:unbreaking"));
        assert!(e.compatible("test:by_tag", "minecraft:mending"));
        // A present-but-malformed `exclusive_set` refuses the
        // definition instead of resolving to an empty set that
        // excludes nothing: a scalar, and a list whose
        // non-string entry would be dropped beside a real id.
        for exclusive in [json!(123), json!(true), json!(["minecraft:sharpness", 123])] {
            let definition = json!({"exclusive_set": exclusive, "effects":{}});
            let error = sample()
                .with_entries([("test:malformed_exclusive", &definition)])
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("test:malformed_exclusive"),
                "{error}"
            );
            assert!(error.to_string().contains("exclusive_set"), "{error}");
        }
        // Absent, `null` and explicit `[]` stay the empty set.
        for definition in [
            json!({"effects":{}}),
            json!({"exclusive_set":null,"effects":{}}),
            json!({"exclusive_set":[],"effects":{}}),
        ] {
            assert!(
                sample()
                    .with_entries([("test:no_exclusive", &definition)])
                    .unwrap()
                    .is_some()
            );
        }
    }

    #[test]
    fn entity_filtered_values_draw_requirements_and_effects_from_their_owners() {
        use horizon_core::random::{EntityRandom, LevelRandom};

        let component = "minecraft:projectile_count";
        // Seed 42 draws about 0.728 and 0.055. Both requirements pass in this
        // order, but the removal requirement would fail if checked first.
        let add = json!({"effects":{component:[{
            "requirements":{"condition":"minecraft:random_chance","chance":0.8},
            "effect":{"type":"minecraft:add","value":2}
        }]}});
        let remove = json!({"effects":{component:[{
            "requirements":{"condition":"minecraft:random_chance","chance":0.1},
            "effect":{"type":"minecraft:remove_binomial","chance":1.0}
        }]}});
        let enchantments = Enchantments::default()
            .with_entries([("test:add", &add), ("test:remove", &remove)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:crossbow", 1);
        stack.data_mut().enchantments.extend([
            ("test:add".into(), 1),
            ("test:unresolved".into(), 1),
            ("test:remove".into(), 1),
        ]);
        let mut level = LevelRandom::for_level(LegacyRandom::new(42));
        let mut entity = EntityRandom::own(LegacyRandom::new(17));
        assert_eq!(
            enchantments.modify_entity_value(
                &stack,
                component,
                &EffectContext::default(),
                &mut level,
                &mut entity,
                3.0,
            ),
            0.0
        );
        let mut expected_level = LegacyRandom::new(42);
        for _ in 0..2 {
            expected_level.next_float();
        }
        let mut expected_entity = LegacyRandom::new(17);
        for _ in 0..5 {
            expected_entity.next_float();
        }
        assert_eq!(level.state(), expected_level.state());
        assert_eq!(entity.state(), expected_entity.state());
    }

    #[test]
    fn unfiltered_value_effects_use_the_level_on_the_stack() {
        let component = "minecraft:trident_spin_attack_strength";
        let definition = json!({"effects":{component:{
            "type":"minecraft:add","value":{"type":"minecraft:linear","base":1.5,"per_level_above_first":0.75}
        }}});
        let id = "test:spin";
        let enchantments = Enchantments::default()
            .with_entries([(id, &definition)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().enchantments.push((id.into(), 4));
        let mut random = horizon_core::random::EntityRandom::own(LegacyRandom::new(17));
        assert_eq!(
            enchantments.modify_unfiltered_value(&stack, component, &mut random, 0.0),
            3.75
        );
    }

    #[test]
    fn level_indexed_components_use_the_highest_provider_and_clamp_to_its_last_entry() {
        let component = "minecraft:trident_sound";
        let lower = json!({"effects":{component:["minecraft:item.trident.throw"]}});
        let higher = json!({"effects":{component:["minecraft:item.trident.riptide_1","minecraft:item.trident.riptide_2"]}});
        let enchantments = Enchantments::default()
            .with_entries([("test:lower", &lower), ("test:higher", &higher)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.data_mut().enchantments.extend([
            ("minecraft:unrelated".into(), 255),
            ("test:lower".into(), 2),
            ("test:higher".into(), 3),
        ]);
        assert_eq!(
            enchantments
                .pick_highest_level(&stack, component)
                .and_then(Value::as_str),
            Some("minecraft:item.trident.riptide_2")
        );
    }

    #[test]
    fn custom_damage_output_is_bounded_before_builtin_nodes() {
        let node = DamageValueEffect::resolve(
            &json!({"type":"minecraft:all_of", "effects":[
                {"type":"test:damage"}, {"type":"minecraft:remove_binomial","chance":0},
                {"type":"minecraft:add","value":2}
            ]}),
            &["test:damage".into()],
        )
        .unwrap();
        for (output, expected) in [
            (f32::NAN, 9.0),
            (f32::INFINITY, 1026.0),
            (f32::NEG_INFINITY, 2.0),
            (-1.0, 2.0),
            (f32::MAX, 1026.0),
        ] {
            assert_eq!(
                node.apply(1, &mut LegacyRandom::new(0), 7.0, &mut |_, _, _, _| output),
                expected
            );
        }
    }

    #[test]
    fn synced_unknown_damage_retains_enchantment_definition() {
        let definition = json!({"description":"Remote", "effects":{"minecraft:damage":[
            {"effect":{"type":"remote:damage"}}
        ]}});
        let table = sample()
            .with_entries([("remote:enchantment", &definition)])
            .unwrap()
            .unwrap();
        assert!(table.get("remote:enchantment").is_some());
    }

    #[test]
    fn parse_entry_retains_description_component() {
        let literal_def = json!({
            "description": {"text": "Drill", "color": "gold"},
            "max_level": 3,
            "supported_items": "minecraft:diamond_pickaxe",
            "weight": 1,
            "min_cost": {"base": 1, "per_level_above_first": 0},
            "max_cost": {"base": 1, "per_level_above_first": 0},
            "anvil_cost": 1,
            "slots": ["mainhand"],
            "effects": {}
        });
        let translated_def = json!({
            "description": {"translate": "enchantment.example.frost"},
            "max_level": 2,
            "supported_items": "minecraft:diamond_sword",
            "weight": 1,
            "min_cost": {"base": 1, "per_level_above_first": 0},
            "max_cost": {"base": 1, "per_level_above_first": 0},
            "anvil_cost": 1,
            "slots": ["mainhand"],
            "effects": {}
        });
        let table = sample()
            .with_entries([
                ("fixture:drill", &literal_def),
                ("fixture:frost", &translated_def),
            ])
            .unwrap()
            .unwrap();
        let drill = table.get("fixture:drill").unwrap();
        assert_eq!(drill.description, "Drill");
        assert_eq!(drill.description_text.plain(), "Drill");
        assert_eq!(drill.description_text.component()["color"], json!("gold"));
        let frost = table.get("fixture:frost").unwrap();
        assert_eq!(frost.description_key, "enchantment.example.frost");
        assert_eq!(
            frost.description_text.component()["translate"],
            json!("enchantment.example.frost")
        );
    }

    #[test]
    fn legacy_value_types_remain_noops() {
        for kind in ["minecraft:exponential", "minecraft:unknown", "add", ""] {
            let node = DamageValueEffect::resolve(&json!({"type":kind}), &[]).unwrap();
            assert_eq!(
                node.apply(1, &mut LegacyRandom::new(0), 7.0, &mut |_, _, _, _| panic!(
                    "not custom"
                )),
                7.0
            );
        }
    }

    #[test]
    fn custom_damage_nodes_compose_with_vanilla_in_order() {
        let mut enchantments = sample();
        let node = json!({"type":"minecraft:all_of", "effects":[
            {"type":"minecraft:add", "value":2},
            {"type":"test:scale", "factor":3},
            {"type":"minecraft:all_of", "effects":[
                {"type":"test:offset", "value":4},
                {"type":"minecraft:multiply", "factor":2}
            ]}
        ]});
        let compiled =
            DamageValueEffect::resolve(&node, &["test:scale".into(), "test:offset".into()])
                .unwrap();
        enchantments
            .custom_damage
            .insert("minecraft:sharpness".into(), vec![compiled]);
        let index = enchantments.index["minecraft:sharpness"];
        enchantments.list[index].effects = json!({"minecraft:damage":[{"effect":node}]});
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().enchantments = vec![("minecraft:sharpness".into(), 2)];
        let mut calls = Vec::new();
        let result = enchantments.modify_damage(
            &stack.all_enchantments(),
            &EffectContext::default(),
            &mut LegacyRandom::new(0),
            5.0,
            &mut |slot, config, level, value| {
                calls.push((slot, level, value));
                let config = horizon_core::json_nbt::tag_to_json(config).unwrap();
                match slot {
                    0 => value * config["factor"].as_f64().unwrap() as f32,
                    1 => value + config["value"].as_f64().unwrap() as f32,
                    _ => panic!("unresolved slot"),
                }
            },
        );
        // ((5 + 2) * 3 + 4) * 2, including both nested custom nodes.
        assert_eq!(result, 50.0);
        assert_eq!(calls, [(0, 2, 7.0), (1, 2, 21.0)]);
    }

    #[test]
    fn custom_damage_requirements_skip_callbacks_and_keep_random_order() {
        let mut enchantments = sample();
        let effect = json!({"type":"test:damage"});
        enchantments.custom_damage.insert(
            "minecraft:sharpness".into(),
            vec![DamageValueEffect::resolve(&effect, &["test:damage".into()]).unwrap()],
        );
        let index = enchantments.index["minecraft:sharpness"];
        enchantments.list[index].effects = json!({"minecraft:damage":[{
            "effect":effect, "requirements":{"condition":"minecraft:random_chance", "chance":0.0}
        }]});
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().enchantments = vec![("minecraft:sharpness".into(), 1)];
        let mut random = LegacyRandom::new(42);
        let value = enchantments.modify_damage(
            &stack.all_enchantments(),
            &EffectContext::default(),
            &mut random,
            7.0,
            &mut |_, _, _, _| panic!("a refused node must not run"),
        );
        assert_eq!(value, 7.0);
        // java.util.Random(42): nextFloat for the condition, then nextInt.
        assert_eq!(random.next_int(), 234_785_527);
    }

    #[test]
    fn unknown_custom_damage_is_refused_with_its_identifier() {
        let node = json!({"type":"minecraft:all_of", "effects":[{"type":"missing:damage"}]});
        assert_eq!(
            DamageValueEffect::resolve(&node, &[]).err().unwrap(),
            "unknown enchantment damage value effect missing:damage"
        );
    }

    #[test]
    fn damage_without_custom_nodes_preserves_vanilla_values_and_random() {
        let enchantments = sample();
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        let mut calls = 0;
        for (levels, expected) in [
            (vec![], 7.0),
            (vec![("minecraft:sharpness".into(), 3)], 9.0),
            (vec![("minecraft:smite".into(), 2)], 12.0),
        ] {
            stack.data_mut().enchantments = levels;
            let context = EffectContext {
                this: Some("minecraft:zombie"),
                ..Default::default()
            };
            let mut random = LegacyRandom::new(42);
            assert_eq!(
                enchantments.modify_damage(
                    &stack.all_enchantments(),
                    &context,
                    &mut random,
                    7.0,
                    &mut |_, _, _, value| {
                        calls += 1;
                        value
                    }
                ),
                expected
            );
            assert_eq!(random.next_int(), -1_170_105_035);
        }
        assert_eq!(calls, 0);
    }

    #[test]
    fn world_pack_definitions_join_catalog_in_overlay_priority() {
        let root = std::env::temp_dir().join(format!(
            "horizon-enchantment-overlay-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let write = |path: &str, value: &Value| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
            std::fs::read(path).unwrap()
        };
        let definition = |description: &str, max_level| {
            json!({
                "description": description, "supported_items": "minecraft:diamond_sword",
                "weight": 1, "max_level": max_level,
                "min_cost": {"base": 1, "per_level_above_first": 0},
                "max_cost": {"base": 1, "per_level_above_first": 0},
                "anvil_cost": 1, "slots": ["mainhand"],
                "effects": {"minecraft:damage": [{"effect": {"type": "minecraft:add", "value": 2.0}}]}
            })
        };
        write(
            "data/minecraft/enchantment/mending.json",
            &definition("Vanilla retained", 1),
        );
        write(
            "data/minecraft/enchantment/sharpness.json",
            &definition("Vanilla base", 5),
        );
        write(
            "data/minecraft/tags/enchantment/fixture.json",
            &json!({"values": ["minecraft:mending"]}),
        );
        write(
            "data/minecraft/tags/damage_type/fixture.json",
            &json!({"values": ["minecraft:generic"]}),
        );
        write(
            "data/minecraft/tags/entity_type/fixture.json",
            &json!({"values": ["minecraft:pig"]}),
        );
        let custom = write(
            "packs/custom/data/wpenchant/enchantment/loaded.json",
            &definition("Custom loaded", 1),
        );
        let low = write(
            "packs/low/data/minecraft/enchantment/sharpness.json",
            &definition("Lower override", 2),
        );
        let high = write(
            "packs/high/data/minecraft/enchantment/sharpness.json",
            &definition("Higher override", 3),
        );
        let tag = write(
            "packs/custom/data/wpenchant/tags/enchantment/fixture.json",
            &json!({"values": ["wpenchant:loaded"]}),
        );
        let files = vec![
            ("enchantment/wpenchant:loaded".to_owned(), vec![custom]),
            (
                "enchantment/minecraft:sharpness".to_owned(),
                vec![low, high],
            ),
            ("tags/wpenchant:enchantment/fixture".to_owned(), vec![tag]),
        ];
        write("items.json", &json!({}));
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let base = Enchantments::load(&root, &defaults).unwrap();
        let loaded = Enchantments::load_with(
            &root,
            &horizon_world::loot::PackOverlay {
                files: &files,
                ..horizon_world::loot::PackOverlay::NONE
            },
            &defaults,
        )
        .unwrap();
        assert_eq!(
            loaded.get("minecraft:mending").unwrap().description,
            "Vanilla retained"
        );
        assert_eq!(loaded.damage_tags, base.damage_tags);
        assert_eq!(loaded.entity_tags, base.entity_tags);
        assert_eq!(
            loaded.tag("minecraft:fixture"),
            base.tag("minecraft:fixture")
        );
        assert!(loaded.in_tag("wpenchant:fixture", "wpenchant:loaded"));
        assert!(loaded.get("wpenchant:missing").is_none());
        let custom = loaded
            .get("wpenchant:loaded")
            .expect("actual overlay definition must enter the catalog");
        assert_eq!(custom.description, "Custom loaded");
        assert_eq!(custom.max_level, 1);
        assert_eq!(
            loaded.get("minecraft:sharpness").unwrap().description,
            "Higher override"
        );
        assert_eq!(loaded.get("minecraft:sharpness").unwrap().max_level, 3);
        assert_eq!(
            loaded.modify_value_with(
                "wpenchant:loaded",
                1,
                "minecraft:damage",
                &EffectContext::default(),
                &mut LegacyRandom::new(0),
                1.0
            ),
            3.0
        );
        assert!(
            Enchantments::load(&root, &defaults)
                .unwrap()
                .get("wpenchant:loaded")
                .is_none()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A content mod's enchantments (`data/<ns>/enchantment/`, copied into the
    /// resource root beside vanilla's) join the catalog with their own tags and
    /// English names, nested files keep their path, and a world's pack still
    /// replaces one.
    #[test]
    fn mod_namespace_definitions_join_catalog() {
        let root = std::env::temp_dir().join(format!(
            "horizon-enchantment-mods-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let write = |path: &str, value: &Value| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
            std::fs::read(path).unwrap()
        };
        std::fs::create_dir_all(root.join("data/harvestmod/enchantment/tools")).unwrap();
        std::fs::write(
            root.join("data/harvestmod/enchantment/tools/broken.json"),
            b"{",
        )
        .unwrap();
        let definition = |description: Value, max_level| {
            json!({
                "description": description, "supported_items": "minecraft:diamond_hoe",
                "weight": 1, "max_level": max_level,
                "min_cost": {"base": 1, "per_level_above_first": 0},
                "max_cost": {"base": 1, "per_level_above_first": 0},
                "anvil_cost": 1, "slots": ["mainhand"],
                "exclusive_set": "#harvestmod:exclusive/area"
            })
        };
        write(
            "data/minecraft/enchantment/mending.json",
            &json!({"description": "Mending", "supported_items": "minecraft:diamond_hoe",
                "max_level": 1, "weight": 2, "anvil_cost": 4, "slots": ["any"],
                "min_cost": {"base": 1, "per_level_above_first": 0},
                "max_cost": {"base": 1, "per_level_above_first": 0}}),
        );
        write(
            "data/harvestmod/enchantment/scythe.json",
            &definition(json!({"translate": "enchantment.harvestmod.scythe"}), 3),
        );
        write(
            "data/harvestmod/enchantment/tools/sweep.json",
            &definition(json!("Sweep"), 1),
        );
        write(
            "data/harvestmod/tags/enchantment/exclusive/area.json",
            &json!({"values": ["harvestmod:scythe", "harvestmod:tools/sweep"]}),
        );
        write(
            "data/minecraft/tags/enchantment/in_enchanting_table.json",
            &json!({"values": ["minecraft:mending", "harvestmod:scythe"]}),
        );
        write(
            "assets/harvestmod/lang/en_us.json",
            &json!({"enchantment.harvestmod.scythe": "Scythe", "item.harvestmod.x": "X"}),
        );
        write("items.json", &json!({}));
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let loaded = Enchantments::load(&root, &defaults).unwrap();
        let scythe = loaded
            .get("harvestmod:scythe")
            .expect("a mod's own enchantment must enter the catalog");
        assert_eq!(scythe.description, "Scythe");
        assert_eq!(scythe.max_level, 3);
        assert!(scythe.exclusive.contains("harvestmod:tools/sweep"));
        assert_eq!(
            loaded.get("harvestmod:tools/sweep").unwrap().description,
            "Sweep"
        );
        assert!(loaded.in_tag("harvestmod:exclusive/area", "harvestmod:scythe"));
        assert!(loaded.in_tag("minecraft:in_enchanting_table", "harvestmod:scythe"));
        assert!(loaded.get("minecraft:mending").is_some());
        assert!(loaded.get("minecraft:scythe").is_none());
        assert!(loaded.get("harvestmod:tools/broken").is_none());

        // A world's pack replaces the mod's definition for its id.
        let pack = write(
            "packs/p/data/harvestmod/enchantment/scythe.json",
            &definition(json!("Pack scythe"), 5),
        );
        let files = vec![("enchantment/harvestmod:scythe".to_owned(), vec![pack])];
        let packed = Enchantments::load_with(
            &root,
            &horizon_world::loot::PackOverlay::new(&files),
            &defaults,
        )
        .unwrap();
        let scythe = packed.get("harvestmod:scythe").unwrap();
        assert_eq!(scythe.description, "Pack scythe");
        assert_eq!(scythe.max_level, 5);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_payloads_are_retained_and_invalid_definitions_refused() {
        let tags = HashMap::new();
        let lang = HashMap::new();
        let definition = json!({"effects":{"minecraft:post_attack":[
            {"effect":{"type":"minecraft:ignite","duration":4}},
            {"effect":{"type":"example:charge","amount":42}}
        ]}});
        let entry = parse_entry("example:charge", &definition, &tags, &lang).unwrap();
        assert!(!entry.native_post_attack.contains_key(&0));
        let payload = &entry.native_post_attack[&1];
        assert_eq!(
            payload.get("amount"),
            Some(&horizon_core::nbt::Tag::Byte(42))
        );
        assert!(Arc::ptr_eq(payload, &entry.clone().native_post_attack[&1]));
        let bad = json!({"effects":{"minecraft:post_attack":[{"effect":{"type":"example:charge","bad":null}}]}});
        assert!(parse_entry("example:charge", &bad, &tags, &lang).is_err());
        let base = sample();
        let before = base.list.len();
        let error = base
            .with_entries([("example:valid", &definition), ("example:invalid", &bad)])
            .err()
            .unwrap();
        assert!(error.to_string().contains("example:invalid"));
        assert_eq!(base.list.len(), before);
        assert!(base.get("example:valid").is_none());

        let root = std::env::temp_dir().join(format!(
            "horizon-enchant-refusal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("data/example/enchantment")).unwrap();
        std::fs::write(root.join("items.json"), "{}").unwrap();
        std::fs::write(
            root.join("data/example/enchantment/invalid.json"),
            bad.to_string(),
        )
        .unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let error = Enchantments::load(&root, &defaults).err().unwrap();
        assert!(error.to_string().contains("example:invalid"));
        std::fs::remove_file(root.join("data/example/enchantment/invalid.json")).unwrap();
        let files = vec![(
            "enchantment/example:charge".to_owned(),
            vec![serde_json::to_vec(&definition).unwrap()],
        )];
        let overlay = horizon_world::loot::PackOverlay {
            files: &files,
            ..horizon_world::loot::PackOverlay::NONE
        };
        let loaded = Enchantments::load_with(&root, &overlay, &defaults).unwrap();
        assert_eq!(
            loaded.get("example:charge").unwrap().native_post_attack[&1].get("amount"),
            Some(&horizon_core::nbt::Tag::Byte(42))
        );
        let files = vec![(
            "enchantment/example:invalid".to_owned(),
            vec![serde_json::to_vec(&bad).unwrap()],
        )];
        let overlay = horizon_world::loot::PackOverlay {
            files: &files,
            ..horizon_world::loot::PackOverlay::NONE
        };
        assert!(
            Enchantments::load_with(&root, &overlay, &defaults)
                .err()
                .unwrap()
                .to_string()
                .contains("example:invalid")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A small registry built from literal JSON matching the vanilla files.
    pub(crate) fn sample() -> Enchantments {
        let defs = [
            (
                "minecraft:sharpness",
                json!({"anvil_cost":1,"description":{"translate":"enchantment.minecraft.sharpness"},"exclusive_set":"#minecraft:exclusive_set/damage","max_cost":{"base":21,"per_level_above_first":11},"max_level":5,"min_cost":{"base":1,"per_level_above_first":11},"primary_items":"#minecraft:enchantable/melee_weapon","supported_items":"#minecraft:enchantable/sharp_weapon","weight":10,"slots":["mainhand"],"effects":{"minecraft:damage":[{"effect":{"type":"minecraft:add","value":{"type":"minecraft:linear","base":1.0,"per_level_above_first":0.5}}}]}}),
            ),
            (
                "minecraft:smite",
                json!({"anvil_cost":2,"exclusive_set":"#minecraft:exclusive_set/damage","max_cost":{"base":25,"per_level_above_first":8},"max_level":5,"min_cost":{"base":5,"per_level_above_first":8},"primary_items":"#minecraft:enchantable/melee_weapon","supported_items":"#minecraft:enchantable/weapon","weight":5,"effects":{"minecraft:damage":[{"effect":{"type":"minecraft:add","value":{"type":"minecraft:linear","base":2.5,"per_level_above_first":2.5}},"requirements":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"#minecraft:sensitive_to_smite"}}}]}}),
            ),
            (
                "minecraft:unbreaking",
                json!({"anvil_cost":2,"max_cost":{"base":55,"per_level_above_first":8},"max_level":3,"min_cost":{"base":5,"per_level_above_first":8},"supported_items":"#minecraft:enchantable/durability","weight":5,"effects":{"minecraft:item_damage":[{"effect":{"type":"minecraft:remove_binomial","chance":{"type":"minecraft:fraction","denominator":{"type":"minecraft:linear","base":2.0,"per_level_above_first":1.0},"numerator":{"type":"minecraft:linear","base":1.0,"per_level_above_first":1.0}}}}]}}),
            ),
            (
                "minecraft:mending",
                json!({"anvil_cost":4,"max_cost":{"base":75,"per_level_above_first":25},"max_level":1,"min_cost":{"base":25,"per_level_above_first":25},"supported_items":"#minecraft:enchantable/durability","weight":2}),
            ),
            (
                "minecraft:feather_falling",
                json!({"anvil_cost":2,"max_cost":{"base":11,"per_level_above_first":6},"max_level":4,"min_cost":{"base":5,"per_level_above_first":6},"supported_items":"#minecraft:enchantable/foot_armor","weight":5,"effects":{"minecraft:damage_protection":[{"effect":{"type":"minecraft:add","value":{"type":"minecraft:linear","base":3.0,"per_level_above_first":3.0}},"requirements":{"type":"minecraft:damage_source_properties","predicate":{"tags":[{"expected":true,"id":"#minecraft:is_fall"},{"expected":false,"id":"#minecraft:bypasses_invulnerability"}]}}}]}}),
            ),
            (
                "minecraft:binding_curse",
                json!({"anvil_cost":8,"description":{"translate":"enchantment.minecraft.binding_curse"},"effects":{"minecraft:prevent_armor_change":{}},"max_cost":{"base":50,"per_level_above_first":0},"max_level":1,"min_cost":{"base":25,"per_level_above_first":0},"slots":["armor"],"supported_items":"#minecraft:enchantable/equippable","weight":1}),
            ),
            // A data pack's own enchantment with Curse of Binding's effect under another id.
            (
                "test:clinging",
                json!({"anvil_cost":8,"description":"Clinging","effects":{"minecraft:prevent_armor_change":{}},"max_cost":{"base":50,"per_level_above_first":0},"max_level":1,"min_cost":{"base":25,"per_level_above_first":0},"slots":["armor"],"supported_items":"#minecraft:enchantable/equippable","weight":1}),
            ),
        ];
        let list: Vec<Enchantment> = defs
            .iter()
            .map(|(id, v)| Enchantment {
                id: Arc::from(*id),
                description: id.trim_start_matches("minecraft:").into(),
                description_key: v["description"]["translate"].as_str().unwrap_or("").into(),
                description_text: description_component(id, &v["description"]),
                max_level: v["max_level"].as_u64().unwrap() as u32,
                min_level: v["min_level"].as_u64().unwrap_or(1) as u32,
                weight: v["weight"].as_u64().unwrap() as u32,
                anvil_cost: v["anvil_cost"].as_u64().unwrap() as u32,
                min_cost: Cost::parse(&v["min_cost"]),
                max_cost: Cost::parse(&v["max_cost"]),
                supported: string_list(&v["supported_items"]),
                primary: v.get("primary_items").map(string_list),
                exclusive: if v["exclusive_set"].is_null() {
                    HashSet::new()
                } else {
                    [
                        Arc::from("minecraft:sharpness"),
                        Arc::from("minecraft:smite"),
                    ]
                    .into_iter()
                    .collect()
                },
                slots: vec![],
                effects: v["effects"].clone(),
                native_post_attack: HashMap::new(),
            })
            .collect();
        let index = list
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.clone(), i))
            .collect();
        let pool: Vec<Arc<str>> = [
            "minecraft:feather_falling",
            "minecraft:sharpness",
            "minecraft:smite",
            "minecraft:unbreaking",
            "minecraft:mending",
        ]
        .iter()
        .map(|s| Arc::from(*s))
        .collect();
        let mut tags = HashMap::new();
        tags.insert(
            "minecraft:in_enchanting_table".to_owned(),
            pool[..4].to_vec(),
        );
        tags.insert(
            "minecraft:tooltip_order".to_owned(),
            vec![
                Arc::from("minecraft:sharpness"),
                Arc::from("minecraft:unbreaking"),
            ],
        );
        let mut entity_tags = HashMap::new();
        entity_tags.insert(
            "minecraft:sensitive_to_smite".to_owned(),
            ["minecraft:zombie".to_owned()].into_iter().collect(),
        );
        let mut damage_tags = HashMap::new();
        damage_tags.insert(
            "minecraft:is_fall".to_owned(),
            ["minecraft:fall".to_owned()].into_iter().collect(),
        );
        let mut props = HashMap::new();
        for (item, value) in [
            ("minecraft:diamond_sword", 10),
            ("minecraft:iron_sword", 14),
            ("minecraft:book", 1),
            ("minecraft:iron_boots", 9),
        ] {
            props.insert(
                Arc::from(item),
                ItemProps {
                    enchantable: value,
                    ..Default::default()
                },
            );
        }
        Enchantments {
            list,
            index,
            custom_damage: HashMap::new(),
            tags,
            entity_tags,
            damage_tags,
            props,
            lang: HashMap::new(),
            primary_answers: Default::default(),
            providers: vanilla_providers(),
        }
    }
    pub(crate) fn sample_items() -> Items {
        let mut item_tags: HashMap<String, HashSet<String>> = HashMap::new();
        let swords = ["minecraft:diamond_sword", "minecraft:iron_sword"];
        for tag in [
            "enchantable/melee_weapon",
            "enchantable/sharp_weapon",
            "enchantable/weapon",
            "enchantable/durability",
        ] {
            item_tags.insert(
                format!("minecraft:{tag}"),
                swords.iter().map(|s| (*s).to_owned()).collect(),
            );
        }
        item_tags
            .get_mut("minecraft:enchantable/durability")
            .unwrap()
            .insert("minecraft:iron_boots".into());
        item_tags.insert(
            "minecraft:enchantable/foot_armor".into(),
            ["minecraft:iron_boots".to_owned()].into_iter().collect(),
        );
        Items::for_tests(item_tags)
    }

    #[test]
    fn level_based_values() {
        assert_eq!(
            level_value(
                &json!({"type":"minecraft:linear","base":1.0,"per_level_above_first":0.5}),
                5
            ),
            3.0
        );
        assert_eq!(
            level_value(&json!({"type":"minecraft:levels_squared","added":1.0}), 3),
            10.0
        );
        assert_eq!(
            level_value(
                &json!({"type":"minecraft:fraction","numerator":{"type":"minecraft:linear","base":1.0,"per_level_above_first":1.0},"denominator":{"type":"minecraft:linear","base":2.0,"per_level_above_first":1.0}}),
                3
            ),
            0.75
        );
        // Constant reads its value; an unknown type carrying a
        // `value` field contributes nothing, not that number.
        assert_eq!(
            level_value(&json!({"type":"minecraft:constant","value":2.5}), 3),
            2.5
        );
        // A constant wrapping a nested level value evaluates it, as
        // the f64 evaluator already did.
        assert_eq!(
            level_value(
                &json!({"type":"minecraft:constant","value":{"type":"minecraft:linear","base":1.0,"per_level_above_first":2.0}}),
                3
            ),
            5.0
        );
        assert_eq!(
            level_value(&json!({"type":"minecraft:unknown","value":2.5}), 3),
            0.0
        );
        assert_eq!(level_name(4), "IV");
        assert_eq!(
            Cost {
                base: 1,
                per_level: 11
            }
            .calculate(5),
            45
        );
    }

    #[test]
    fn attribute_add_f64_keeps_fraction_precision() {
        let definition = json!({"effects":{"minecraft:attributes":[{
            "attribute":"water_movement_efficiency",
            "id":"enchantment.depth_strider",
            "amount":{"type":"fraction",
                "numerator":{"type":"linear","base":1.0,
                    "per_level_above_first":1.0},
                "denominator":3.0},
            "operation":"add_value"
        }]}});
        let reg = Enchantments::default()
            .with_entries([("test:depth", &definition)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:diamond_boots", 1);
        stack.enchant("test:depth", 1);
        assert_eq!(
            reg.attribute_add_f64(Some(&stack), "minecraft:water_movement_efficiency"),
            Some(1.0 / 3.0)
        );
        assert_eq!(
            reg.attribute_add_f64(Some(&stack), "minecraft:movement_speed"),
            None
        );
        assert_eq!(reg.attribute_add_f64(None, "water_movement_efficiency"), None);
        assert_eq!(
            level_value_f64(&json!({"type":"minecraft:unknown"}), 1),
            None
        );
        // A stray `value` on an unknown type is still unsupported.
        assert_eq!(
            level_value_f64(&json!({"type":"minecraft:unknown","value":2.5}), 1),
            None
        );
        assert_eq!(
            level_value_f64(&json!({"type":"minecraft:constant","value":2.5}), 1),
            Some(2.5)
        );
    }

    #[test]
    fn attribute_add_sums_only_add_value_and_skips_missing_definitions() {
        // Pins for the direct `for_each_attribute_entry` walk: a
        // multiplied operation never enters the `add_value` sum,
        // an absent operation defaults to `add_value`, another
        // attribute is filtered out, and an enchantment with no
        // definition contributes 0 (not the f64 path's `None`).
        let definition = json!({"effects":{"minecraft:attributes":[
            {"attribute":"minecraft:movement_speed","id":"test:a",
                "amount":0.5,"operation":"minecraft:add_value"},
            {"attribute":"movement_speed","id":"test:b","amount":0.25},
            {"attribute":"minecraft:movement_speed","id":"test:c",
                "amount":10.0,"operation":"minecraft:add_multiplied_base"},
            {"attribute":"minecraft:attack_damage","id":"test:d",
                "amount":7.0,"operation":"minecraft:add_value"}
        ]}});
        let reg = Enchantments::default()
            .with_entries([("test:speed", &definition)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:diamond_boots", 1);
        stack.enchant("test:speed", 1);
        stack.enchant("test:missing", 1);
        assert_eq!(
            reg.attribute_add(Some(&stack), "movement_speed"),
            0.75
        );
        assert_eq!(reg.attribute_add(None, "movement_speed"), 0.0);
    }

    #[test]
    fn allocation_free_hot_paths_keep_canonical_answers() {
        // Regression pins for the allocation-free walk/comparisons
        // (`for_each_attribute_entry`, `canonical_id` in
        // `attribute_add`/`attribute_add_f64`/`entity_matches`/
        // `match_tool`/`damage_source_properties`): every spelling
        // the allocating form answered must answer identically,
        // including the empty-id edge (`""` is its own id, `":"`
        // is `minecraft:`) and a foreign namespace never folding
        // into vanilla's.
        let definition = json!({"effects":{"minecraft:attributes":[
            {"attribute":"movement_speed","id":"test:a","amount":0.5},
            {"attribute":":movement_speed","id":"test:b","amount":0.25},
            {"attribute":"minecraft:movement_speed","id":"test:c","amount":0.125},
            {"attribute":"test:movement_speed","id":"test:d","amount":10.0},
            {"id":"test:e","amount":2.0},
            {"attribute":":","id":"test:f","amount":4.0}
        ]}});
        let reg = Enchantments::default()
            .with_entries([("test:speed", &definition)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:diamond_boots", 1);
        stack.enchant("test:speed", 1);
        for name in ["movement_speed", ":movement_speed", "minecraft:movement_speed"] {
            assert_eq!(reg.attribute_add(Some(&stack), name), 0.875, "{name}");
            assert_eq!(
                reg.attribute_add_f64(Some(&stack), name),
                Some(0.875),
                "{name}"
            );
        }
        assert_eq!(reg.attribute_add(Some(&stack), "test:movement_speed"), 10.0);
        assert_eq!(reg.attribute_add(Some(&stack), ""), 2.0);
        assert_eq!(reg.attribute_add(Some(&stack), ":"), 4.0);
        assert_eq!(reg.attribute_add(Some(&stack), "minecraft:"), 4.0);
        // A malformed matching amount is still `None` in f64,
        // and so is a missing definition beside a good sum.
        let bad = json!({"effects":{"minecraft:attributes":[
            {"attribute":"movement_speed","id":"test:a","amount":"fast"}
        ]}});
        let reg = Enchantments::default()
            .with_entries([("test:bad", &bad)])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:diamond_boots", 1);
        stack.enchant("test:bad", 1);
        assert_eq!(reg.attribute_add_f64(Some(&stack), "movement_speed"), None);
        stack.enchant("test:missing", 1);
        assert_eq!(reg.attribute_add_f64(Some(&stack), "movement_speed"), None);

        // Entity holder sets: a list mixing a `#tag` (bare member
        // stored) with direct ids, a dropped non-string entry,
        // and foreign/empty edges.
        let mut e = Enchantments::default();
        e.entity_tags.insert(
            "minecraft:sensitive_to_smite".to_owned(),
            ["zombie".to_owned(), ":skeleton".to_owned()]
                .into_iter()
                .collect(),
        );
        let spec = json!(["#sensitive_to_smite", ":creeper", 7, "test:zombie"]);
        assert!(e.entity_matches(&spec, Some("minecraft:zombie")));
        assert!(e.entity_matches(&spec, Some(":skeleton")));
        assert!(e.entity_matches(&spec, Some("creeper")));
        assert!(!e.entity_matches(&spec, Some("minecraft:pig")));
        assert!(!e.entity_matches(&json!("test:zombie"), Some("zombie")));
        assert!(!e.entity_matches(&json!(7), Some("zombie")));
        assert!(!e.entity_matches(&spec, None));
        assert!(e.entity_matches(&json!(""), Some("")));
        assert!(!e.entity_matches(&json!(":"), Some("")));

        // `match_tool` list form, borrowed: a tag entry plus a
        // direct id, against a bare tool name; and a damage tag
        // whose member is stored bare.
        let items = sample_items();
        let ctx = EffectContext {
            items: Some(&items),
            tool: Some("diamond_sword"),
            damage_type: Some(":fall"),
            ..Default::default()
        };
        let mut r = LegacyRandom::new(0);
        assert!(e.condition(
            &json!({"type":"minecraft:match_tool","predicate":{"items":[
                "#minecraft:enchantable/foot_armor", ":diamond_sword"]}}),
            1,
            &ctx,
            &mut r
        ));
        assert!(!e.condition(
            &json!({"type":"minecraft:match_tool","predicate":{"items":[
                "#minecraft:enchantable/foot_armor", "iron_sword"]}}),
            1,
            &ctx,
            &mut r
        ));
        e.damage_tags.insert(
            "minecraft:is_fall".to_owned(),
            ["fall".to_owned()].into_iter().collect(),
        );
        assert!(e.condition(
            &json!({"type":"minecraft:damage_source_properties",
                "predicate":{"tags":[{"expected":true,"id":"#is_fall"}]}}),
            1,
            &ctx,
            &mut r
        ));
    }

    #[test]
    fn enchanting_cost_matches_vanilla_formula() {
        let e = sample();
        // Replays EnchantmentHelper.getEnchantmentCost draws by hand.
        for seed in [0i64, 1, 42, -7, 123456] {
            for bookcases in [0, 5, 15, 20] {
                let mut a = LegacyRandom::new(seed);
                let mut b = LegacyRandom::new(seed);
                let costs: Vec<i32> = (0..3)
                    .map(|slot| {
                        e.enchantment_cost(&mut a, slot, bookcases, "minecraft:diamond_sword")
                    })
                    .collect();
                let bc = bookcases.min(15);
                let expect: Vec<i32> = (0..3)
                    .map(|slot| {
                        let s = b.next_int_bound(8).unwrap()
                            + 1
                            + (bc >> 1)
                            + b.next_int_bound(bc + 1).unwrap();
                        match slot {
                            0 => (s / 3).max(1),
                            1 => s * 2 / 3 + 1,
                            _ => s.max(bc * 2),
                        }
                    })
                    .collect();
                assert_eq!(costs, expect);
                assert!(costs[2] <= 30);
            }
        }
        assert_eq!(
            e.enchantment_cost(&mut LegacyRandom::new(0), 0, 15, "minecraft:stick"),
            0
        );
        // A slot past the table's three is vanilla's switch
        // default (0), not the third slot's cost, and its two
        // draws are still consumed.
        let mut a = LegacyRandom::new(42);
        assert_eq!(
            e.enchantment_cost(&mut a, 3, 15, "minecraft:diamond_sword"),
            0
        );
        let mut b = LegacyRandom::new(42);
        assert!(e.enchantment_cost(&mut b, 2, 15, "minecraft:diamond_sword") > 0);
        assert_eq!(a.state(), b.state());
    }

    #[test]
    fn selection_respects_costs_and_exclusivity() {
        let e = sample();
        let items = sample_items();
        let pool = e.tag("minecraft:in_enchanting_table").to_vec();
        for seed in 0..200 {
            let mut r = LegacyRandom::new(seed);
            let picked = e.select(
                &items,
                &mut r,
                &ItemStack::new("minecraft:diamond_sword", 1),
                30,
                &pool,
            );
            assert!(!picked.is_empty());
            let has = |id: &str| picked.iter().any(|(p, _)| &**p == id);
            assert!(
                !(has("minecraft:sharpness") && has("minecraft:smite")),
                "{picked:?}"
            );
            assert!(!has("minecraft:feather_falling"));
            for (id, l) in &picked {
                assert!(*l >= 1 && *l <= e.get(id).unwrap().max_level);
            }
        }
        // Books accept every enchantment in the pool.
        let mut r = LegacyRandom::new(3);
        let available = e.available_results(&items, 20, "minecraft:book", &pool);
        assert!(
            available
                .iter()
                .any(|(id, _)| &**id == "minecraft:feather_falling")
        );
        assert!(
            e.select(
                &items,
                &mut r,
                &ItemStack::new("minecraft:stick", 1),
                30,
                &pool
            )
            .is_empty()
        );
    }

    #[test]
    fn book_selection_drops_one_pick_at_random() {
        // Two compatible enchants both in window at cost 30: the
        // roll can pick both, and vanilla then removes one at
        // random from a book, so a book always ends with exactly
        // one. (Before the removal some seeds kept both.)
        let e = sample();
        let items = sample_items();
        let pool: Vec<Arc<str>> = ["minecraft:unbreaking", "minecraft:feather_falling"]
            .iter()
            .map(|s| Arc::from(*s))
            .collect();
        for seed in 0..200 {
            let picked = e.select(
                &items,
                &mut LegacyRandom::new(seed),
                &ItemStack::new("minecraft:book", 1),
                30,
                &pool,
            );
            assert_eq!(picked.len(), 1, "seed {seed}: {picked:?}");
        }
    }

    #[test]
    fn selection_keeps_drawing_after_candidates_run_out() {
        // Vanilla `selectEnchantment` draws `nextInt(50)` until it
        // beats the halving cost even when filtering left no
        // candidate; stopping early desyncs the loot random stream.
        // One candidate at a cost whose modified level always beats
        // the first extra draw (>= 86 > 49) forces at least two.
        let mut e = sample();
        e.list.retain(|entry| &*entry.id == "minecraft:sharpness");
        e.list[0].max_cost = Cost {
            base: 1000,
            per_level: 0,
        };
        let items = sample_items();
        let pool: Vec<Arc<str>> = vec![Arc::from("minecraft:sharpness")];
        let mut random = LegacyRandom::new(42);
        let picked = e.select(
            &items,
            &mut random,
            &ItemStack::new("minecraft:diamond_sword", 1),
            100,
            &pool,
        );
        assert_eq!(picked.len(), 1, "{picked:?}");
        // Replay vanilla's draws: enchantability bound 10/4+1,
        // triangular span, weighted pick over weight 10, then the
        // extra-enchant loop with no candidate left to add.
        let mut sim = LegacyRandom::new(42);
        let mut cost = 101 + next_int(&mut sim, 3) + next_int(&mut sim, 3);
        let span = (sim.next_float() + sim.next_float() - 1.0) * 0.15;
        cost = ((cost as f32 + cost as f32 * span).round() as i32).max(1);
        let _ = next_int(&mut sim, 10);
        while next_int(&mut sim, 50) <= cost {
            cost /= 2;
        }
        assert_eq!(random.state(), sim.state());
    }

    #[test]
    fn selection_pool_expands_tag_entries_and_offers_each_holder_once() {
        // A list-form holder set mixing a `#tag` with a member it
        // already contains (the loot `options` shape): the tag's
        // members are offered, and the repeated holder once only.
        let e = sample();
        let items = sample_items();
        let pool: Vec<Arc<str>> = [
            "#minecraft:in_enchanting_table",
            "minecraft:sharpness",
            "minecraft:sharpness",
        ]
        .iter()
        .map(|s| Arc::from(*s))
        .collect();
        let available = e.available_results(&items, 20, "minecraft:book", &pool);
        let count = |id: &str| available.iter().filter(|(a, _)| &**a == id).count();
        assert_eq!(count("minecraft:feather_falling"), 1, "{available:?}");
        assert_eq!(count("minecraft:sharpness"), 1, "{available:?}");
        assert_eq!(count("minecraft:unbreaking"), 1, "{available:?}");
        // The same holder stored bare/empty-namespace inside the
        // tag is still that holder: beside its full-id pool entry
        // it is offered once, not as a second weighted row. The
        // holder-set resolver canonicalizes tag members the same
        // way for provider pools/exclusive sets.
        let mut e = e;
        e.tags.insert(
            "minecraft:in_enchanting_table".to_owned(),
            vec![Arc::from("sharpness"), Arc::from(":unbreaking")],
        );
        let available = e.available_results(&items, 20, "minecraft:book", &pool);
        let count = |id: &str| available.iter().filter(|(a, _)| &**a == id).count();
        assert_eq!(count("minecraft:sharpness"), 1, "{available:?}");
        assert_eq!(count("minecraft:unbreaking"), 1, "{available:?}");
        assert_eq!(
            holder_set_ids(&json!(["#in_enchanting_table", "minecraft:sharpness"]), &e.tags),
            vec![
                Arc::from("minecraft:sharpness"),
                Arc::from("minecraft:unbreaking"),
                Arc::from("minecraft:sharpness"),
            ]
        );
    }

    #[test]
    fn available_results_dedups_on_the_resolved_entry_once() {
        // Regression for the resolved-entry dedup: every spelling
        // of one holder (bare, empty-namespace, full id, and the
        // curse's other-edition names) is offered once, in pool
        // order, and a pool entry naming no definition is dropped
        // rather than offered or shadowing a later real entry.
        let e = sample();
        let items = sample_items();
        let pool: Vec<Arc<str>> = [
            "binding",
            "curse_of_binding",
            "minecraft:binding_curse",
            "test:unknown",
            "sharpness",
            ":sharpness",
            "minecraft:sharpness",
        ]
        .iter()
        .map(|s| Arc::from(*s))
        .collect();
        assert_eq!(
            e.available_results(&items, 30, "minecraft:book", &pool),
            vec![
                (Arc::from("minecraft:binding_curse"), 1),
                (Arc::from("minecraft:sharpness"), 3),
            ]
        );
    }

    #[test]
    fn value_effects_and_requirements() {
        let e = sample();
        let items = sample_items();
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1);
        sword.enchant("minecraft:sharpness", 5);
        let mut r = LegacyRandom::new(1);
        let ctx = EffectContext {
            items: Some(&items),
            this: Some("minecraft:zombie"),
            ..Default::default()
        };
        assert_eq!(
            e.modify_value(Some(&sword), "minecraft:damage", &ctx, &mut r, 0.0),
            3.0
        );
        let mut smite = ItemStack::new("minecraft:diamond_sword", 1);
        smite.enchant("minecraft:smite", 2);
        assert_eq!(
            e.modify_value(Some(&smite), "minecraft:damage", &ctx, &mut r, 0.0),
            5.0
        );
        let pig = EffectContext {
            this: Some("minecraft:pig"),
            ..ctx
        };
        assert_eq!(
            e.modify_value(Some(&smite), "minecraft:damage", &pig, &mut r, 0.0),
            0.0
        );
        let mut boots = ItemStack::new("minecraft:iron_boots", 1);
        boots.enchant("minecraft:feather_falling", 4);
        let fall = EffectContext {
            damage_type: Some("minecraft:fall"),
            ..Default::default()
        };
        assert_eq!(
            e.modify_value(
                Some(&boots),
                "minecraft:damage_protection",
                &fall,
                &mut r,
                0.0
            ),
            12.0
        );
        let lava = EffectContext {
            damage_type: Some("minecraft:lava"),
            ..Default::default()
        };
        assert_eq!(
            e.modify_value(
                Some(&boots),
                "minecraft:damage_protection",
                &lava,
                &mut r,
                0.0
            ),
            0.0
        );
        // Unbreaking III keeps about 1/4 of durability hits.
        let mut tool = ItemStack::new("minecraft:diamond_sword", 1);
        tool.enchant("minecraft:unbreaking", 3);
        let kept: f32 = (0..4000)
            .map(|_| e.modify_value(Some(&tool), "minecraft:item_damage", &ctx, &mut r, 1.0))
            .sum();
        assert!((800.0..1200.0).contains(&kept), "{kept}");
    }

    /// Primary replaces supported in selection, and requirement
    /// predicates fail closed on fields this evaluator cannot
    /// answer instead of firing on the fields it can.
    #[test]
    fn primary_replaces_supported_and_conditions_fail_closed() {
        let mut e = sample();
        let items = sample_items();
        // Sharpness primary on boots, supported only on swords:
        // selection offers it on boots (primary set), while
        // `can_enchant` (anvil) still refuses.
        let sharpness = e
            .list
            .iter_mut()
            .find(|entry| &*entry.id == "minecraft:sharpness")
            .unwrap();
        sharpness.primary = Some(vec!["minecraft:iron_boots".to_owned()]);
        let pool = vec![Arc::from("minecraft:sharpness")];
        assert_eq!(
            e.available_results(&items, 20, "minecraft:iron_boots", &pool)
                .len(),
            1
        );
        assert!(
            e.available_results(&items, 20, "minecraft:diamond_sword", &pool)
                .is_empty()
        );
        assert!(!e.can_enchant(&items, "minecraft:sharpness", "minecraft:iron_boots"));

        let ctx = EffectContext {
            items: Some(&items),
            tool: Some("minecraft:diamond_sword"),
            this: Some("minecraft:zombie"),
            damage_type: Some("minecraft:fall"),
            ..Default::default()
        };
        let mut r = LegacyRandom::new(1);
        let check = |e: &Enchantments, c: Value, r: &mut LegacyRandom| {
            e.condition(&c, 1, &ctx, r)
        };
        // Evaluated fields still pass.
        assert!(check(
            &e,
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:entity_type":"#minecraft:sensitive_to_smite"}}),
            &mut r
        ));
        // Sub-predicate keys are ResourceLocations: the bare and
        // empty-namespace spellings name the same sub-predicate.
        for key in ["entity_type", ":entity_type"] {
            let mut predicate = serde_json::Map::new();
            predicate.insert(key.to_owned(), json!("#minecraft:sensitive_to_smite"));
            assert!(
                check(
                    &e,
                    json!({"type":"minecraft:entity_properties","entity":"this",
                           "predicate":Value::Object(predicate)}),
                    &mut r
                ),
                "{key}"
            );
        }
        // Bare `movement`/`flags` sub-predicates read the direct
        // attacker's state, like the full forms.
        let motion_ctx = EffectContext {
            direct_attacker: Some("minecraft:zombie"),
            direct_motion: Some((2.0, false)),
            ..Default::default()
        };
        assert!(e.condition(
            &json!({"type":"minecraft:entity_properties","entity":"direct_attacker",
                    "predicate":{"movement":{"fall_distance":{"min":1.0}},
                                 ":flags":{"is_flying":false}}}),
            1,
            &motion_ctx,
            &mut r
        ));
        // A present-but-malformed fall bound / flying flag is
        // unproven, not absent: it must not fire at the known
        // state above (2.0, not flying) the way no bound would.
        for predicate in [
            json!({"movement":{"fall_distance":{"min":"1.0"}}}),
            json!({"movement":{"fall_distance":"high"}}),
            json!({"movement":{"fall_distance":null}}),
            // A bounds object naming no bound this evaluator
            // reads, or a stray key beside a real one, is
            // unproven too: both read as unbounded before and
            // fired at the known state above.
            json!({"movement":{"fall_distance":{"minimum":1.0}}}),
            json!({"movement":{"fall_distance":{"min":1.0,"bogus":1}}}),
            json!({"flags":{"is_flying":"false"}}),
        ] {
            let c = json!({"type":"minecraft:entity_properties",
                           "entity":"direct_attacker","predicate":predicate});
            assert!(!e.condition(&c, 1, &motion_ctx, &mut r), "{c}");
        }
        // Unproven, not a proven mismatch: `inverted` must not
        // flip the unknown-bound form into a firing requirement.
        assert!(!e.condition(
            &json!({"type":"minecraft:inverted",
                    "term":{"type":"minecraft:entity_properties",
                            "entity":"direct_attacker",
                            "predicate":{"movement":
                                {"fall_distance":{"minimum":1.0}}}}}),
            1,
            &motion_ctx,
            &mut r
        ));
        assert!(check(
            &e,
            json!({"type":"minecraft:match_tool",
                   "predicate":{"items":"minecraft:diamond_sword"}}),
            &mut r
        ));
        // A bare `match_tool` (no predicate: the field is
        // optional in vanilla) matches any tool present, like
        // `predicate: {}`; with no tool it still fails.
        assert!(check(&e, json!({"type":"minecraft:match_tool"}), &mut r));
        assert!(check(
            &e,
            json!({"type":"minecraft:match_tool","predicate":{}}),
            &mut r
        ));
        assert!(!e.condition(
            &json!({"type":"minecraft:match_tool"}),
            1,
            &EffectContext::default(),
            &mut r
        ));
        // A `null` effect component provides nothing: it must
        // not lock armour the way the unit `{}` form does.
        let null_def = json!({"effects":{"minecraft:prevent_armor_change":null}});
        let empty_def = json!({"effects":{"minecraft:prevent_armor_change":[]}});
        let unit_def = json!({"effects":{"minecraft:prevent_armor_change":{}}});
        let reg = Enchantments::default()
            .with_entries([
                ("test:null_curse", &null_def),
                ("test:empty_curse", &empty_def),
                ("test:unit_curse", &unit_def),
            ])
            .unwrap()
            .unwrap();
        let mut stack = ItemStack::new("minecraft:diamond_chestplate", 1);
        stack
            .data_mut()
            .enchantments
            .push(("test:null_curse".into(), 1));
        // An empty effect list is absent too, like `null`.
        stack
            .data_mut()
            .enchantments
            .push(("test:empty_curse".into(), 1));
        assert!(!reg.has_component(&stack, "minecraft:prevent_armor_change"));
        assert!(!reg.prevents_armor_change(&stack));
        stack
            .data_mut()
            .enchantments
            .push(("test:unit_curse".into(), 1));
        assert!(reg.prevents_armor_change(&stack));
        // Well-formed damage-source fields still pass: `is_direct`
        // matching the context and an absent `expected` (vanilla's
        // default `true`) over the fall tag this context carries.
        assert!(check(
            &e,
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"is_direct":false,
                                "tags":[{"id":"#minecraft:is_fall"}]}}),
            &mut r
        ));
        // A bare `damage_source_properties` (no predicate: the
        // field is optional in vanilla) matches like
        // `predicate: {}`; a present-but-malformed predicate
        // is unproven, not absent.
        assert!(check(
            &e,
            json!({"type":"minecraft:damage_source_properties"}),
            &mut r
        ));
        assert!(check(
            &e,
            json!({"type":"minecraft:damage_source_properties","predicate":{}}),
            &mut r
        ));
        for predicate in [json!(null), json!("#minecraft:is_fall")] {
            let c = json!({"type":"minecraft:damage_source_properties",
                           "predicate":predicate});
            assert!(!check(&e, c.clone(), &mut r), "{c}");
        }
        // No damage source is a proven false, not a source that
        // passes every vacuous test: the bare form, `predicate:
        // {}`, `is_direct: false` (the context default) and an
        // `expected: false` tag all fired on a default context
        // before. A malformed predicate there stays unproven,
        // so `inverted` flips the proven absence only.
        let no_damage = EffectContext::default();
        for c in [
            json!({"type":"minecraft:damage_source_properties"}),
            json!({"type":"minecraft:damage_source_properties","predicate":{}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"is_direct":false}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":[{"id":"#minecraft:is_fall","expected":false}]}}),
        ] {
            assert!(!e.condition(&c, 1, &no_damage, &mut r), "{c}");
        }
        assert!(e.condition(
            &json!({"type":"minecraft:inverted",
                    "term":{"type":"minecraft:damage_source_properties"}}),
            1,
            &no_damage,
            &mut r
        ));
        assert!(!e.condition(
            &json!({"type":"minecraft:inverted",
                    "term":{"type":"minecraft:damage_source_properties",
                            "predicate":{"is_direct":"false"}}}),
            1,
            &no_damage,
            &mut r
        ));
        // Unevaluated fields fail closed, even beside passing ones.
        for c in [
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:entity_type":"#minecraft:sensitive_to_smite",
                                "minecraft:equipment":{"mainhand":{"items":"minecraft:stick"}}}}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:flags":{"is_on_ground":true}}}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:movement":{"speed":{"min":1.0}}}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":[{"id":"#minecraft:is_fall","expected":true}],
                                "direct_entity":{"minecraft:entity_type":"minecraft:zombie"}}}),
            json!({"type":"minecraft:match_tool",
                   "predicate":{"items":"minecraft:diamond_sword","count":2}}),
            json!({"type":"minecraft:inverted"}),
            // A missing/malformed `terms` list is unproven, not
            // vacuously true; same for a malformed damage `tags`.
            json!({"type":"minecraft:all_of"}),
            json!({"type":"minecraft:all_of","terms":{"type":"minecraft:random_chance","chance":1.0}}),
            json!({"type":"minecraft:any_of"}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":"#minecraft:is_fall"}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":[{"expected":false}]}}),
            // Present-but-malformed booleans are unproven, not
            // absent/defaulted: a string `is_direct` dropped the
            // directness gate, and a string `expected` defaulted
            // to `true`, so both fired on this fall context.
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"is_direct":"false",
                                "tags":[{"id":"#minecraft:is_fall","expected":true}]}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"is_direct":null}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":null}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":[{"id":"#minecraft:is_fall","expected":"true"}]}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"tags":[{"id":"#minecraft:is_fall","expected":true,
                                          "bogus":1}]}}),
            json!({"type":"minecraft:entity_properties","entity":"this"}),
            // A present-but-malformed `entity` role is unproven,
            // not the absent-field default `this`: both fired on
            // this zombie context before.
            json!({"type":"minecraft:entity_properties","entity":null,
                   "predicate":{"minecraft:entity_type":"#minecraft:sensitive_to_smite"}}),
            json!({"type":"minecraft:entity_properties","entity":123,
                   "predicate":{"minecraft:entity_type":"#minecraft:sensitive_to_smite"}}),
            // A foreign-namespace sub-predicate is not evaluated
            // here, and a null one is unproven, not absent.
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"test:entity_type":"#minecraft:sensitive_to_smite"}}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"entity_type":null}}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"movement":null}}),
        ] {
            assert!(!check(&e, c.clone(), &mut r), "{c}");
        }
        // remove_binomial floors the count and keeps the fraction:
        // chance 1 removes the one whole unit of 1.5, leaving 0.5.
        assert_eq!(
            apply_value_effect(
                &json!({"type":"minecraft:remove_binomial","chance":1.0}),
                1,
                &mut r,
                1.5
            ),
            0.5
        );
        // A compiled custom-damage key whose entry is gone falls
        // back instead of panicking.
        e.custom_damage.insert(
            Arc::from("test:gone"),
            vec![DamageValueEffect::Builtin(
                json!({"type":"minecraft:add","value":2.0}),
            )],
        );
        assert_eq!(
            e.modify_damage(
                &[(Arc::from("test:gone"), 1)],
                &ctx,
                &mut r,
                7.0,
                &mut |_, _, _, _| panic!("no custom node may run"),
            ),
            7.0
        );
    }

    #[test]
    fn inverted_unproven_requirement_stays_unproven() {
        let e = sample();
        let items = sample_items();
        let ctx = EffectContext {
            items: Some(&items),
            tool: Some("minecraft:diamond_sword"),
            this: Some("minecraft:zombie"),
            direct_attacker: Some("minecraft:zombie"),
            ..Default::default()
        };
        let mut r = LegacyRandom::new(1);
        let inverted = |term: Value| json!({"type":"minecraft:inverted","term":term});
        // Proven answers still invert: a skeleton predicate over
        // this zombie is a proven false, a zombie one proven true.
        assert!(e.condition(
            &inverted(json!({"type":"minecraft:entity_properties","entity":"this",
                             "predicate":{"minecraft:entity_type":"minecraft:skeleton"}})),
            1,
            &ctx,
            &mut r
        ));
        assert!(!e.condition(
            &inverted(json!({"type":"minecraft:entity_properties","entity":"this",
                             "predicate":{"minecraft:entity_type":"minecraft:zombie"}})),
            1,
            &ctx,
            &mut r
        ));
        // A well-formed movement this context cannot answer
        // (no motion state for `this`) does not preempt that
        // proven mismatch: only its shape is checked first.
        assert!(e.condition(
            &inverted(json!({"type":"minecraft:entity_properties","entity":"this",
                             "predicate":{"minecraft:entity_type":"minecraft:skeleton",
                                          "movement":{"fall_distance":{"min":1.0}}}})),
            1,
            &ctx,
            &mut r
        ));
        // Composition keeps the distinction: a proven false
        // decides `all_of` before the unproven term, and a
        // proven true decides `any_of` after it.
        assert!(e.condition(
            &inverted(json!({"type":"minecraft:all_of","terms":[
                {"type":"minecraft:entity_properties","entity":"this",
                 "predicate":{"minecraft:entity_type":"minecraft:skeleton"}},
                {"type":"minecraft:bogus"}]})),
            1,
            &ctx,
            &mut r
        ));
        assert!(!e.condition(
            &inverted(json!({"type":"minecraft:any_of","terms":[
                {"type":"minecraft:bogus"},
                {"type":"minecraft:entity_properties","entity":"this",
                 "predicate":{"minecraft:entity_type":"minecraft:zombie"}}]})),
            1,
            &ctx,
            &mut r
        ));
        // Everything nothing evaluated stays unproven under
        // `inverted`, instead of flipping the collapsed `false`
        // into a firing requirement.
        for term in [
            json!({}),
            json!({"type":"minecraft:bogus"}),
            json!({"type":123}),
            json!({"type":"minecraft:all_of"}),
            json!({"type":"minecraft:all_of","terms":[{"type":"minecraft:bogus"}]}),
            json!({"type":"minecraft:any_of","terms":[{"type":"minecraft:bogus"}]}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:equipment":{}}}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"entity_type":null}}),
            // The direct attacker's motion is not in this
            // context, so its movement predicate is unanswered.
            json!({"type":"minecraft:entity_properties","entity":"direct_attacker",
                   "predicate":{"movement":{"fall_distance":{"min":1.0}}}}),
            // A malformed movement bound/flag beside a proven
            // entity-type mismatch (skeleton over this zombie)
            // is unproven, not the proven false `inverted`
            // flips: shape is validated before the type verdict.
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:entity_type":"minecraft:skeleton",
                                "movement":{"fall_distance":"high"}}}),
            json!({"type":"minecraft:entity_properties","entity":"this",
                   "predicate":{"minecraft:entity_type":"minecraft:skeleton",
                                "flags":{"is_flying":"yes"}}}),
            json!({"type":"minecraft:random_chance","chance":"always"}),
            json!({"type":"minecraft:match_tool","predicate":{"items":123}}),
            json!({"type":"minecraft:damage_source_properties",
                   "predicate":{"is_direct":"false"}}),
        ] {
            let c = inverted(term);
            assert!(!e.condition(&c, 1, &ctx, &mut r), "{c}");
        }
        // A `match_tool` `#tag` holder set with no item tables in
        // the context is unproven, not a proven mismatch: it
        // fails closed directly and stays unproven under
        // `inverted`, even beside a proven-mismatching direct id.
        let no_items = EffectContext {
            tool: Some("minecraft:diamond_sword"),
            ..Default::default()
        };
        for items in [
            json!("#minecraft:enchantable/melee_weapon"),
            json!(["minecraft:stick", "#minecraft:enchantable/melee_weapon"]),
        ] {
            let term = json!({"type":"minecraft:match_tool","predicate":{"items":items}});
            assert!(!e.condition(&term, 1, &no_items, &mut r), "{term}");
            assert!(
                !e.condition(&inverted(term.clone()), 1, &no_items, &mut r),
                "{term}"
            );
        }
        // A direct id match beside the unanswerable tag still
        // proves the holder set.
        let proven = json!({"type":"minecraft:match_tool",
            "predicate":{"items":["minecraft:diamond_sword",
                                  "#minecraft:enchantable/melee_weapon"]}});
        assert!(e.condition(&proven, 1, &no_items, &mut r));
        assert!(!e.condition(&inverted(proven), 1, &no_items, &mut r));
        // No tool at all is a proven false only for a
        // well-formed predicate (bare, `{}`, or a holder set):
        // a malformed one is unproven there too, so `inverted`
        // must not flip it into a firing requirement -- the
        // shape-first rule the damage/entity arms already keep.
        let no_tool = EffectContext::default();
        for term in [
            json!({"type":"minecraft:match_tool","predicate":{"items":123}}),
            json!({"type":"minecraft:match_tool",
                   "predicate":{"items":["minecraft:diamond_sword",123]}}),
            json!({"type":"minecraft:match_tool",
                   "predicate":{"items":"minecraft:diamond_sword","count":1}}),
            json!({"type":"minecraft:match_tool","predicate":"diamond_sword"}),
        ] {
            assert!(!e.condition(&term, 1, &no_tool, &mut r), "{term}");
            assert!(
                !e.condition(&inverted(term.clone()), 1, &no_tool, &mut r),
                "{term}"
            );
        }
        for term in [
            json!({"type":"minecraft:match_tool"}),
            json!({"type":"minecraft:match_tool","predicate":{}}),
            json!({"type":"minecraft:match_tool",
                   "predicate":{"items":"minecraft:diamond_sword"}}),
        ] {
            assert!(!e.condition(&term, 1, &no_tool, &mut r), "{term}");
            assert!(
                e.condition(&inverted(term.clone()), 1, &no_tool, &mut r),
                "{term}"
            );
        }
        // With the tables carried, the tag answers (the sample
        // melee-weapon tag holds the diamond sword), and a tag
        // they do not hold is a proven empty set `inverted`
        // flips.
        assert!(e.condition(
            &json!({"type":"minecraft:match_tool",
                    "predicate":{"items":"#minecraft:enchantable/melee_weapon"}}),
            1,
            &ctx,
            &mut r
        ));
        assert!(e.condition(
            &inverted(json!({"type":"minecraft:match_tool",
                             "predicate":{"items":"#minecraft:nope"}})),
            1,
            &ctx,
            &mut r
        ));
    }

    /// `LocationCheck.test` in enchantment requirements tests the predicate
    /// at ORIGIN (the entity's position): a position bound holds inside it
    /// and fails outside, an offset shifts the tested point, and no origin
    /// fails. A field the place did not capture (here: dimension) fails.
    #[test]
    fn location_check_tests_against_the_context_origin() {
        let e = sample();
        let mut r = LegacyRandom::new(1);
        let check = |offset_x: i64| {
            json!({"type":"minecraft:location_check","offsetX":offset_x,
                   "predicate":{"position":{"x":{"min":10.0,"max":20.0}}}})
        };
        let at = |origin: Option<[f64; 3]>| EffectContext {
            origin,
            ..Default::default()
        };
        assert!(e.condition(&check(0), 1, &at(Some([15.0, 64.0, 0.0])), &mut r));
        assert!(!e.condition(&check(0), 1, &at(Some([25.0, 64.0, 0.0])), &mut r));
        // The offset moves the tested point off the origin.
        assert!(e.condition(&check(15), 1, &at(Some([5.0, 64.0, 0.0])), &mut r));
        assert!(!e.condition(&check(0), 1, &at(None), &mut r));
        let dimension = json!({"type":"minecraft:location_check",
            "predicate":{"dimension":"minecraft:overworld"}});
        assert!(!e.condition(&dimension, 1, &at(Some([15.0, 64.0, 0.0])), &mut r));
        // An origin-only context captured no fluid: a fluid predicate
        // naming the empty fluid fails there (uncaptured is not empty),
        // while a place that captured the empty fluid matches it.
        let empty_fluid = json!({"type":"minecraft:location_check",
            "predicate":{"fluid":{"fluids":"minecraft:empty"}}});
        assert!(
            !e.condition(&empty_fluid, 1, &at(Some([15.0, 64.0, 0.0])), &mut r),
            "origin-only context must not match the empty fluid"
        );
        let captured_empty = horizon_world::loot::LootPlace {
            origin: Some([15.0, 64.0, 0.0]),
            fluid: Some("minecraft:empty".to_owned()),
            fluid_captured: true,
            ..Default::default()
        };
        let in_place = EffectContext {
            origin: Some([15.0, 64.0, 0.0]),
            place: Some(&captured_empty),
            ..Default::default()
        };
        assert!(e.condition(&empty_fluid, 1, &in_place, &mut r));
        // A `#tag` inside a holder-set list expands in place, like a
        // bare tag; it must not survive as a literal `#...` entry.
        let mut items = Items::empty();
        items.block_tag_order.insert(
            "minecraft:logs".to_owned(),
            vec!["minecraft:oak_log".to_owned()],
        );
        let mixed = json!(["minecraft:stone", "#minecraft:logs"]);
        assert_eq!(
            location_holder_set(Some(&items), "block", &mixed),
            ["minecraft:stone", "minecraft:oak_log"]
        );
        assert_eq!(
            location_holder_set(Some(&items), "block", &json!("#minecraft:logs")),
            ["minecraft:oak_log"]
        );
        // An unknown tag in a list contributes nothing, keeping the rest.
        assert_eq!(
            location_holder_set(
                Some(&items),
                "block",
                &json!(["#minecraft:nope", "minecraft:dirt"])
            ),
            ["minecraft:dirt"]
        );
    }

    #[test]
    fn entity_subpredicate_spelling_priority_without_key_strings() {
        // Regression for the allocation-free key walk: the
        // spelling priority is unchanged (full form wins over
        // empty-namespace, which wins over bare, whatever the
        // map order), a foreign namespace matches nothing, and
        // a non-object predicate stays `None`.
        let all = json!({
            "movement": "bare",
            ":movement": "empty",
            "minecraft:movement": "full",
        });
        assert_eq!(entity_subpredicate(&all, "movement"), Some(&json!("full")));
        let no_full = json!({"movement": "bare", ":movement": "empty"});
        assert_eq!(
            entity_subpredicate(&no_full, "movement"),
            Some(&json!("empty"))
        );
        let bare_only = json!({"flags": {"is_flying": true}});
        assert_eq!(
            entity_subpredicate(&bare_only, "flags"),
            Some(&json!({"is_flying": true}))
        );
        let foreign = json!({"mod:movement": "foreign"});
        assert_eq!(entity_subpredicate(&foreign, "movement"), None);
        assert_eq!(entity_subpredicate(&json!("movement"), "movement"), None);
        assert_eq!(entity_subpredicate(&json!(null), "movement"), None);
        // A longer key sharing the prefix is a different
        // sub-predicate, not this one.
        let longer = json!({"minecraft:movement_extra": 1, ":movement_extra": 2});
        assert_eq!(entity_subpredicate(&longer, "movement"), None);
    }

    /// A `damage_protection` effect gated on `location_check` fires only
    /// where the wearer's ORIGIN satisfies it: the entity-filtered value
    /// path carries the origin through to the requirement.
    #[test]
    fn entity_filtered_effects_fire_at_their_origin() {
        let def = json!({
            "description":{"translate":"enchantment.minecraft.protection"},
            "effects":{"minecraft:damage_protection":[{
                "effect":{"type":"minecraft:add","value":3},
                "requirements":{"type":"minecraft:location_check",
                    "predicate":{"position":{"y":{"min":60.0}}}}
            }]},
            "slots":["armor"],"supported_items":"#minecraft:enchantable/armor"
        });
        let e = Enchantments::default()
            .with_entries([("minecraft:protection", &def)])
            .unwrap()
            .unwrap();
        let mut boots = ItemStack::new("minecraft:iron_boots", 1);
        boots.enchant("minecraft:protection", 1);
        let mut r = LegacyRandom::new(1);
        let high = EffectContext {
            origin: Some([0.0, 64.0, 0.0]),
            ..Default::default()
        };
        let low = EffectContext {
            origin: Some([0.0, 0.0, 0.0]),
            ..Default::default()
        };
        assert_eq!(
            e.modify_value(
                Some(&boots),
                "minecraft:damage_protection",
                &high,
                &mut r,
                0.0
            ),
            3.0
        );
        assert_eq!(
            e.modify_value(
                Some(&boots),
                "minecraft:damage_protection",
                &low,
                &mut r,
                0.0
            ),
            0.0
        );
        assert_eq!(
            e.modify_value(
                Some(&boots),
                "minecraft:damage_protection",
                &EffectContext::default(),
                &mut r,
                0.0
            ),
            0.0
        );
    }

    #[test]
    fn names_and_tooltip_order() {
        let e = sample();
        assert_eq!(e.full_name("minecraft:mending", 1).0, "mending");
        assert_eq!(e.full_name("minecraft:sharpness", 1).0, "sharpness I");
        // PvP & HUD's numbers: any level, past vanilla's numerals too; a one-level
        // enchantment still has none.
        let number = |id, level| e.full_name_with(None, id, level, true).0;
        assert_eq!(number("minecraft:sharpness", 5), "sharpness 5");
        assert_eq!(number("minecraft:sharpness", 255), "sharpness 255");
        assert_eq!(number("minecraft:mending", 1), "mending");
        let levels = vec![
            (Arc::from("minecraft:unbreaking"), 3),
            (Arc::from("minecraft:mending"), 1),
            (Arc::from("minecraft:sharpness"), 2),
        ];
        let lines: Vec<String> = e.tooltip(&levels).into_iter().map(|l| l.0).collect();
        assert_eq!(lines, ["sharpness II", "unbreaking III", "mending"]);
        assert!(!e.compatible("minecraft:sharpness", "minecraft:smite"));
        assert!(e.compatible("minecraft:sharpness", "minecraft:unbreaking"));
    }

    #[test]
    fn high_enchantment_names_keep_the_untranslated_key() {
        let mut e = sample();
        assert_eq!(
            e.full_name_in(None, "minecraft:sharpness", 255).0,
            "sharpness enchantment.level.255"
        );
        // A pack may supply names beyond vanilla's I through X, including
        // the English fallback used when no client language is loaded.
        e.lang.insert("enchantment.level.11".into(), "XI".into());
        assert_eq!(
            e.full_name_in(None, "minecraft:sharpness", 11).0,
            "sharpness XI"
        );
    }

    /// A server's data-pack enchantment the game lacks is named by the
    /// `description` it sent (`Enchantment.getFullname`), with the level
    /// numeral unless both the level and the maximum are 1; the game's own
    /// entries keep their tables.
    #[test]
    fn synced_entries_name_themselves() {
        let e = sample();
        assert_eq!(e.full_name("enchex:drill", 2).0, "enchex:drill II");
        let drill = json!({"description":{"text":"Drill"},"max_level":3,"supported_items":"#minecraft:enchantable/mining"});
        let hex = json!({"description":"Hex","max_level":1});
        let other = json!({"description":{"text":"Other"},"max_level":5});
        let synced = e
            .with_entries([
                ("enchex:drill", &drill),
                ("enchex:hex", &hex),
                ("minecraft:sharpness", &other),
                // The same id again in one batch: still one entry,
                // the first definition, never a duplicate list row.
                ("enchex:drill", &other),
            ])
            .unwrap()
            .unwrap();
        assert_eq!(synced.get("enchex:drill").unwrap().max_level, 3);
        assert_eq!(synced.full_name("enchex:drill", 2).0, "Drill II");
        assert_eq!(synced.full_name("enchex:drill", 1).0, "Drill I");
        assert_eq!(synced.full_name("enchex:hex", 1).0, "Hex");
        assert_eq!(synced.full_name("minecraft:sharpness", 1).0, "sharpness I");
        assert_eq!(synced.list.len(), e.list.len() + 2);
        // Nothing new: the game's table stays in use.
        assert!(
            e.with_entries([("minecraft:sharpness", &other)])
                .unwrap()
                .is_none()
        );
    }

    /// The enchantment's name and its level come from the selected language,
    /// with the English name loaded above as the fallback.
    #[test]
    fn names_follow_the_language() {
        struct Mem(HashMap<String, Vec<u8>>);
        impl horizon_client_core::lang::ResourceSource for Mem {
            fn read(&self, path: &str) -> Option<Vec<u8>> {
                self.0.get(path).cloned()
            }
        }
        let ru = Mem(HashMap::from([(
            "assets/minecraft/lang/ru_ru.json".to_owned(),
            r#"{"enchantment.minecraft.sharpness":"Острота","enchantment.level.5":"V"}"#
                .as_bytes()
                .to_vec(),
        )]));
        let ru = horizon_client_core::lang::Language::load(&[&ru], "ru_ru");
        let e = sample();
        assert_eq!(
            e.full_name_in(Some(&ru), "minecraft:sharpness", 5).0,
            "Острота V"
        );
        // mending carries no key in the fixture: the English name stays.
        assert_eq!(
            e.full_name_in(Some(&ru), "minecraft:mending", 1).0,
            "mending"
        );
    }
}

#[cfg(test)]
mod ignite_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn false_conditions_do_not_suppress_enchantment_tag_operations() {
        let root = std::env::temp_dir().join(format!(
            "horizon-enchantment-tag-conditions-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("data/minecraft/tags/enchantment")).unwrap();
        std::fs::write(root.join("items.json"), "{}").unwrap();
        std::fs::write(root.join("data/minecraft/tags/enchantment/conditional.json"), json!({"neoforge:conditions":[{"type":"neoforge:false"}],"values":["minecraft:sharpness"]}).to_string()).unwrap();
        let files = vec![("tags/minecraft:enchantment/conditional".into(), vec![json!({"neoforge:conditions":[{"type":"neoforge:false"}],"values":["minecraft:smite"],"remove":["minecraft:sharpness"]}).to_string().into_bytes()])];
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let base = Enchantments::load(&root, &defaults).unwrap();
        assert_eq!(
            base.tag("minecraft:conditional")
                .iter()
                .map(|id| id.as_ref())
                .collect::<Vec<_>>(),
            ["minecraft:sharpness"]
        );
        let loaded = Enchantments::load_with(
            &root,
            &horizon_world::loot::PackOverlay::new(&files),
            &defaults,
        )
        .unwrap();
        assert_eq!(
            loaded
                .tag("minecraft:conditional")
                .iter()
                .map(|id| id.as_ref())
                .collect::<Vec<_>>(),
            ["minecraft:smite"]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Fire Aspect as the data pack has it: 4 seconds per level.
    fn registry() -> Enchantments {
        let fire_aspect = Enchantment {
            native_post_attack: HashMap::new(),
            id: Arc::from("minecraft:fire_aspect"),
            description: "fire_aspect".into(),
            description_key: String::new(),
            description_text: Text::literal("fire_aspect"),
            max_level: 2,
            min_level: 1,
            weight: 2,
            anvil_cost: 4,
            min_cost: Cost::parse(&json!({"base":10,"per_level_above_first":20})),
            max_cost: Cost::parse(&json!({"base":60,"per_level_above_first":20})),
            supported: vec![],
            primary: None,
            exclusive: HashSet::new(),
            slots: vec![],
            effects: json!({"minecraft:post_attack":[{"effect":{"type":"minecraft:ignite","duration":{"type":"minecraft:linear","base":4.0,"per_level_above_first":4.0}},"enchanted":"attacker","affected":"victim"}]}),
        };
        let index = [(fire_aspect.id.clone(), 0)].into_iter().collect();
        Enchantments {
            list: vec![fire_aspect],
            index,
            ..Default::default()
        }
    }

    /// `EnchantmentHelper.enchantItemFromProvider`: a `single` provider
    /// upgrades its enchantment clamped to the definition's level range
    /// without drawing random, and vanilla's code-registered providers
    /// read their shipped levels.
    #[test]
    fn providers_enchant_and_clamp_like_vanilla() {
        use horizon_world::worldgen::value_provider::IntProvider;
        let definition = |id: &str, min_level, max_level| Enchantment {
            id: Arc::from(id),
            description: id.into(),
            description_key: String::new(),
            description_text: Text::literal(id),
            max_level,
            min_level,
            weight: 1,
            anvil_cost: 1,
            min_cost: Cost::parse(&json!({"base":1,"per_level_above_first":0})),
            max_cost: Cost::parse(&json!({"base":50,"per_level_above_first":0})),
            supported: vec![],
            primary: None,
            exclusive: HashSet::new(),
            slots: vec![],
            effects: json!({}),
            native_post_attack: HashMap::new(),
        };
        let mut registry_hold = Enchantments {
            list: vec![
                definition("minecraft:piercing", 1, 4),
                definition("minecraft:sharpness", 2, 5),
            ],
            index: HashMap::new(),
            ..Default::default()
        };
        registry_hold.index = registry_hold
            .list
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.clone(), i))
            .collect();
        let items = Items::for_tests(Default::default());
        let crossbow = ItemStack::new("minecraft:crossbow", 1);
        let mut random = LegacyRandom::new(42);
        let picked = registry_hold.enchant_from_provider(
            &items,
            "minecraft:pillager_spawn_crossbow",
            &mut random,
            &crossbow,
            1.0,
        );
        assert_eq!(picked, vec![(Arc::from("minecraft:piercing"), 1)]);
        assert_eq!(
            format!("{random:?}"),
            format!("{:?}", LegacyRandom::new(42)),
            "a constant level draws nothing"
        );

        // A data pack's `single` at level 9 over a max-5 definition, and at
        // level 1 under a min-2 definition, both clamp to the range.
        registry_hold.providers.insert(
            "test:over".into(),
            EnchantmentProvider::Single {
                enchantment: Arc::from("minecraft:sharpness"),
                level: IntProvider::Constant(9),
            },
        );
        registry_hold.providers.insert(
            "test:under".into(),
            EnchantmentProvider::Single {
                enchantment: Arc::from("minecraft:sharpness"),
                level: IntProvider::Constant(1),
            },
        );
        let axe = ItemStack::new("minecraft:iron_axe", 1);
        assert_eq!(
            registry_hold.enchant_from_provider(&items, "test:over", &mut random, &axe, 1.0),
            vec![(Arc::from("minecraft:sharpness"), 5)]
        );
        assert_eq!(
            registry_hold.enchant_from_provider(&items, "test:under", &mut random, &axe, 1.0),
            vec![(Arc::from("minecraft:sharpness"), 2)]
        );
        // A negative sample takes the minimum too (`Mth.clamp` on the signed
        // value), never the maximum through an unsigned wrap.
        registry_hold.providers.insert(
            "test:negative".into(),
            EnchantmentProvider::Single {
                enchantment: Arc::from("minecraft:sharpness"),
                level: IntProvider::Constant(-3),
            },
        );
        assert_eq!(
            registry_hold.enchant_from_provider(&items, "test:negative", &mut random, &axe, 1.0),
            vec![(Arc::from("minecraft:sharpness"), 2)]
        );
        assert!(
            registry_hold
                .enchant_from_provider(&items, "test:missing", &mut random, &axe, 1.0)
                .is_empty()
        );
    }

    #[test]
    fn malformed_provider_pool_keeps_existing_registration() {
        // `enchantments` is required in both by-cost codecs: a
        // missing/malformed pool must not parse as an explicit
        // empty pool, or `load_with` would replace a working
        // provider with one that enchants nothing (a missing
        // `cost` already keeps the registration this way).
        let tags = HashMap::new();
        for v in [
            json!({"type":"minecraft:enchantments_by_cost","cost":10}),
            json!({"type":"minecraft:enchantments_by_cost","enchantments":null,"cost":10}),
            json!({"type":"minecraft:enchantments_by_cost","enchantments":123,"cost":10}),
            json!({"type":"minecraft:enchantments_by_cost","enchantments":[123],"cost":10}),
            json!({"type":"minecraft:enchantments_by_cost_with_difficulty",
                   "min_cost":1,"max_cost_span":5}),
            json!({"type":"minecraft:enchantments_by_cost_with_difficulty","enchantments":{},
                   "min_cost":1,"max_cost_span":5}),
        ] {
            assert!(parse_provider(&v, &tags).is_none(), "{v}");
        }
        // An explicit empty pool and named pools still parse.
        for v in [
            json!({"type":"minecraft:enchantments_by_cost","enchantments":[],"cost":10}),
            json!({"type":"minecraft:enchantments_by_cost","enchantments":"minecraft:sharpness","cost":10}),
            json!({"type":"minecraft:enchantments_by_cost_with_difficulty",
                   "enchantments":["minecraft:sharpness"],
                   "min_cost":1,"max_cost_span":5}),
            // Bare dispatch names take the `minecraft:` namespace,
            // as every other codec id here does.
            json!({"type":"enchantments_by_cost","enchantments":[],"cost":10}),
            json!({"type":":enchantments_by_cost_with_difficulty",
                   "enchantments":[],"min_cost":1,"max_cost_span":5}),
        ] {
            assert!(parse_provider(&v, &tags).is_some(), "{v}");
        }
        // `by_cost` is not a registered type name: a file naming
        // it is one vanilla does not read, not a by-cost provider.
        for v in [
            json!({"type":"minecraft:by_cost","enchantments":[],"cost":10}),
            json!({"type":"minecraft:by_cost_with_difficulty",
                   "enchantments":[],"min_cost":1,"max_cost_span":5}),
        ] {
            assert!(parse_provider(&v, &tags).is_none(), "{v}");
        }
    }

    #[test]
    fn weight_totals_enchantments() {
        for weights in [
            [0, 0, 0],
            [1, 2, 3],
            [7, 0, 11],
            [i32::MAX as u32; 3],
            [u32::MAX; 3],
        ] {
            let mut reg = registry();
            let template = reg.list[0].clone();
            reg.list.clear();
            reg.index.clear();
            let mut list = vec![];
            for (i, weight) in weights.into_iter().enumerate() {
                let mut e = template.clone();
                e.id = Arc::from(format!("test:{i}"));
                e.weight = weight;
                list.push((e.id.clone(), 1));
                reg.index.insert(e.id.clone(), i);
                reg.list.push(e);
            }
            let total: i64 = weights.iter().map(|&w| i64::from(w)).sum();
            for seed in 0..64 {
                let mut expected = LegacyRandom::new(seed);
                let pick = if total == 0 {
                    None
                } else {
                    let mut at = if total <= i64::from(i32::MAX) {
                        i64::from(expected.next_int_bound(total as i32).unwrap())
                    } else {
                        ((expected.next_long() as u64) % total as u64) as i64
                    };
                    weights
                        .iter()
                        .position(|&w| {
                            at -= i64::from(w);
                            at < 0
                        })
                        .map(|i| list[i].clone())
                };
                let mut random = LegacyRandom::new(seed);
                assert_eq!(reg.weighted(&mut random, &list), pick);
                assert_eq!(random.next_long(), expected.next_long());
            }
            assert!(reg.weighted(&mut LegacyRandom::new(0), &[]).is_none());
        }
    }

    #[test]
    fn fire_aspect_ignites_for_four_seconds_a_level() {
        let reg = registry();
        let mut random = LegacyRandom::new(0);
        let ctx = EffectContext {
            this: Some("minecraft:player"),
            ..Default::default()
        };
        let mut fire = |level| {
            let held = [(Arc::from("minecraft:fire_aspect"), level)];
            reg.ignite_seconds(&held, &ctx, &mut random)
        };
        assert_eq!(fire(1) * 20.0, 80.0);
        assert_eq!(fire(2) * 20.0, 160.0);
        assert_eq!(reg.ignite_seconds(&[], &ctx, &mut random), 0.0);
    }

    #[test]
    fn bare_type_ids_take_the_minecraft_namespace() {
        // Vanilla codecs read dispatch ids as ResourceLocations:
        // "add"/"linear"/"random_chance"/"single" and a bare
        // "damage" component key all mean the minecraft: form.
        // Before bare_type these definitions silently no-oped on
        // the live modify_value_with path.
        let def = json!({"weight":1,"max_level":3,
            "min_cost":{"base":1,"per_level_above_first":1},
            "max_cost":{"base":9,"per_level_above_first":1},
            "supported_items":"minecraft:diamond_sword",
            "effects":{"damage":[{"effect":{"type":"add","value":
                {"type":"linear","base":2.0,"per_level_above_first":1.0}},
                "requirements":{"condition":"random_chance","chance":1.0}}]}});
        let reg = Enchantments::default()
            .with_entries([("test:bare", &def)])
            .unwrap()
            .unwrap();
        let ctx = EffectContext::default();
        assert_eq!(
            reg.modify_value_with(
                "test:bare", 3, "minecraft:damage", &ctx,
                &mut LegacyRandom::new(0), 10.0),
            14.0
        );
        // A foreign namespace is not a built-in.
        assert_eq!(
            apply_value_effect(
                &json!({"type":"mod:add","value":5}), 1,
                &mut LegacyRandom::new(0), 10.0),
            10.0
        );
        // Bare provider type and bare all_of custom-node resolution.
        assert!(matches!(
            parse_provider(
                &json!({"type":"single",
                    "enchantment":"minecraft:sharpness","level":2}),
                &HashMap::new()),
            Some(EnchantmentProvider::Single { .. })
        ));
        assert!(resolve_damage_effects(
            &json!({"damage":[{"effect":{"type":"all_of",
                "effects":[{"type":"missing:damage"}]}}]}),
            &[],
        )
        .is_err());
    }

    #[test]
    fn ignite_nested_in_all_of_still_ignites() {
        // `EnchantmentEntityEffect.AllOf`: a data pack may wrap the
        // ignite (here twice, beside a non-ignite sibling); the
        // longest nested duration is the answer, and an entry whose
        // requirements fail gates the whole nest.
        let mut reg = registry();
        reg.list[0].effects = json!({"minecraft:post_attack":[
            {"effect":{"type":"minecraft:all_of","effects":[
                {"type":"minecraft:damage_entity","damage_type":"minecraft:on_fire","min_damage":1,"max_damage":2},
                {"type":"minecraft:all_of","effects":[
                    {"type":"minecraft:ignite","duration":3},
                    {"type":"minecraft:ignite","duration":{"type":"minecraft:linear","base":4.0,"per_level_above_first":4.0}}
                ]}
            ]},"enchanted":"attacker","affected":"victim"},
            {"effect":{"type":"minecraft:all_of","effects":[
                {"type":"minecraft:ignite","duration":99}
            ]},"enchanted":"attacker","affected":"victim",
             "requirements":{"type":"minecraft:entity_properties","entity":"this",
                "predicate":{"minecraft:entity_type":"minecraft:zombie"}}}
        ]});
        let ctx = EffectContext {
            this: Some("minecraft:player"),
            ..Default::default()
        };
        let held = [(Arc::from("minecraft:fire_aspect"), 2)];
        assert_eq!(
            reg.ignite_seconds(&held, &ctx, &mut LegacyRandom::new(0)),
            8.0
        );
    }

    #[test]
    fn context_tag_tables_answer_bare_keys_and_biome_structure_tags() {
        // The tag tables an `EffectContext` carries are seeded
        // like this module's own: a row keyed bare or
        // empty-namespace is the `minecraft:` tag. Reading only
        // the canonical key made a bare-keyed `item_tags` row a
        // proven-empty `match_tool` set and bare-keyed
        // block/fluid rows resolve to nothing; and a
        // `location_check` biome/structure `#tag` resolved to
        // nothing at all, although `Items` loads both ordered
        // tables, so such a requirement never fired.
        let mut items = Items::empty();
        items.item_tags.insert(
            "swords".to_owned(),
            ["diamond_sword".to_owned()].into_iter().collect(),
        );
        items.item_tags.insert(
            ":axes".to_owned(),
            ["minecraft:iron_axe".to_owned()].into_iter().collect(),
        );
        items
            .block_tag_order
            .insert("logs".to_owned(), vec!["oak_log".to_owned()]);
        items
            .fluid_tag_order
            .insert(":water".to_owned(), vec!["water".to_owned()]);
        items.biome_tag_order.insert(
            "minecraft:is_overworld".to_owned(),
            vec!["plains".to_owned()],
        );
        items.structure_tag_order.insert(
            "village".to_owned(),
            vec!["village_plains".to_owned()],
        );
        let e = sample();
        let mut r = LegacyRandom::new(1);
        for (tag, tool) in [
            ("#minecraft:swords", "minecraft:diamond_sword"),
            ("#axes", "iron_axe"),
        ] {
            let ctx = EffectContext {
                items: Some(&items),
                tool: Some(tool),
                ..Default::default()
            };
            assert!(
                e.condition(
                    &json!({"type":"minecraft:match_tool",
                            "predicate":{"items":tag}}),
                    1,
                    &ctx,
                    &mut r
                ),
                "{tag}"
            );
        }
        // A foreign namespace never falls back to the bare row.
        let ctx = EffectContext {
            items: Some(&items),
            tool: Some("minecraft:diamond_sword"),
            ..Default::default()
        };
        assert!(!e.condition(
            &json!({"type":"minecraft:match_tool",
                    "predicate":{"items":"#mod:swords"}}),
            1,
            &ctx,
            &mut r
        ));
        assert_eq!(
            location_holder_set(Some(&items), "block", &json!("#minecraft:logs")),
            ["minecraft:oak_log"]
        );
        assert_eq!(
            location_holder_set(Some(&items), "fluid", &json!("#water")),
            ["minecraft:water"]
        );
        assert_eq!(
            location_holder_set(
                Some(&items),
                "worldgen/biome",
                &json!("#minecraft:is_overworld")
            ),
            ["minecraft:plains"]
        );
        assert_eq!(
            location_holder_set(
                Some(&items),
                "worldgen/structure",
                &json!(["#village", "minecraft:mineshaft"])
            ),
            ["minecraft:village_plains", "minecraft:mineshaft"]
        );
        assert!(
            location_holder_set(
                Some(&items),
                "worldgen/biome",
                &json!("#mod:is_overworld")
            )
            .is_empty()
        );
        // End to end: a biome-tag `location_check` fires at a
        // captured member biome.
        let place = horizon_world::loot::LootPlace {
            origin: Some([0.0, 64.0, 0.0]),
            biome: Some("minecraft:plains".to_owned()),
            ..Default::default()
        };
        let ctx = EffectContext {
            items: Some(&items),
            origin: place.origin,
            place: Some(&place),
            ..Default::default()
        };
        assert!(e.condition(
            &json!({"type":"minecraft:location_check",
                    "predicate":{"biomes":"#minecraft:is_overworld"}}),
            1,
            &ctx,
            &mut r
        ));
    }

    #[test]
    fn malformed_shapes_fail_closed_and_huge_counts_stay_bounded() {
        // A null `primary_items` is absent (primary falls back to
        // supported), an explicit `[]` is primary for nothing;
        // bool/string effect values are no component, while the
        // unit `{}` and a numeric level value still count.
        let definition = |primary: Value| {
            json!({"weight":1,"max_level":1,
                "min_cost":{"base":1,"per_level_above_first":0},
                "max_cost":{"base":50,"per_level_above_first":0},
                "supported_items":"minecraft:diamond_sword",
                "primary_items":primary,
                "effects":{"minecraft:prevent_armor_change":false,
                    "minecraft:prevent_equipment_drop":"yes",
                    "minecraft:repair_with_xp":2,
                    "minecraft:damage":[{"effect":{"type":"minecraft:add","value":5},
                        "requirements":{"type":"minecraft:random_chance",
                            "chance":{"type":"minecraft:constant","value":2}}}]}})
        };
        let items = Items::empty();
        let pool = [Arc::from("test:malformed")];
        for (primary, offered) in [(Value::Null, true), (json!([]), false)] {
            let def = definition(primary);
            let reg = Enchantments::default()
                .with_entries([("test:malformed", &def)])
                .unwrap()
                .unwrap();
            assert_eq!(
                !reg.available_results(&items, 10, "minecraft:diamond_sword", &pool)
                    .is_empty(),
                offered
            );
            let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
            stack.data_mut().enchantments.push(("test:malformed".into(), 1));
            assert!(!reg.prevents_armor_change(&stack));
            assert!(!reg.has_component(&stack, "minecraft:prevent_equipment_drop"));
            assert!(reg.has_component(&stack, "minecraft:repair_with_xp"));
            // A `constant` chance is not the codec's float /
            // enchantment_level shape: unproven, and no draw spent.
            let mut random = LegacyRandom::new(7);
            assert_eq!(
                reg.modify_value_with(
                    "test:malformed", 1, "minecraft:damage",
                    &EffectContext::default(), &mut random, 10.0),
                10.0
            );
            assert_eq!(random.next_long(), LegacyRandom::new(7).next_long());
        }
        // Location holder-set tag members canonicalize like direct
        // entries: a bare seeded member is the captured full id.
        let mut items = Items::empty();
        items.block_tag_order.insert(
            "minecraft:logs".to_owned(),
            vec!["oak_log".to_owned(), ":birch_log".to_owned()],
        );
        assert_eq!(
            location_holder_set(Some(&items), "block", &json!("#logs")),
            ["minecraft:oak_log", "minecraft:birch_log"]
        );
        // Huge remove_binomial counts return bounded answers
        // instead of looping per unit (or i32::MAX times at inf).
        let binomial = |chance: f64, value: f32| {
            apply_value_effect(
                &json!({"type":"minecraft:remove_binomial","chance":chance}),
                1,
                &mut LegacyRandom::new(3),
                value,
            )
        };
        assert_eq!(binomial(0.0, 1_099_511_627_776.0), 1_099_511_627_776.0);
        assert_eq!(binomial(1.0, 1_099_511_627_776.0), 0.0);
        assert_eq!(binomial(0.0, f32::INFINITY), f32::INFINITY);
        let half = binomial(0.5, 1_099_511_627_776.0);
        assert!((half - 549_755_813_888.0).abs() < 10_000_000.0, "{half}");
        // Just past the cap the approximation still removes a
        // whole count: the value's fraction survives, as it does
        // under vanilla's rounded large-count approximation.
        let just_past = binomial(0.5, 1_000_001.5);
        assert_eq!(just_past.fract(), 0.5, "{just_past}");
        assert!((0.0..=1_000_001.5).contains(&just_past), "{just_past}");
    }

    #[test]
    fn malformed_supported_items_refused_and_malformed_primary_falls_back() {
        // A present-but-malformed `supported_items` refuses the
        // definition, as `exclusive_set` does: resolving it
        // through `string_list` dropped the non-string entry and
        // left an empty/partial set, so the enchantment silently
        // applied to nothing (or only part of its items).
        for supported in [
            json!(123),
            json!(true),
            json!(["minecraft:diamond_sword", 123]),
            json!([123]),
        ] {
            let definition = json!({"supported_items": supported, "effects":{}});
            let error = Enchantments::default()
                .with_entries([("test:malformed_supported", &definition)])
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("test:malformed_supported"),
                "{error}"
            );
            assert!(error.to_string().contains("supported_items"), "{error}");
        }
        // Absent, `null` and explicit `[]` stay the
        // identity-only empty set.
        for definition in [
            json!({"effects":{}}),
            json!({"supported_items":null,"effects":{}}),
            json!({"supported_items":[],"effects":{}}),
        ] {
            let reg = Enchantments::default()
                .with_entries([("test:no_supported", &definition)])
                .unwrap()
                .unwrap();
            assert!(reg.get("test:no_supported").unwrap().supported.is_empty());
        }
        // A `primary_items` list with a non-string entry is
        // malformed like a malformed scalar: absent, so primary
        // falls back to `supported_items` and selection offers
        // it on the supported item -- not `Some([])` (primary
        // for nothing) or the partial set beside the dropped
        // entry. An explicit `[]` stays primary for nothing.
        let items = Items::empty();
        let pool = [Arc::from("test:malformed_primary")];
        for (primary, offered) in [
            (json!([123]), true),
            (json!(["minecraft:iron_sword", 123]), true),
            (json!([]), false),
        ] {
            let definition = json!({"weight":1,"max_level":1,
                "min_cost":{"base":1,"per_level_above_first":0},
                "max_cost":{"base":50,"per_level_above_first":0},
                "supported_items":"minecraft:diamond_sword",
                "primary_items":primary,
                "effects":{}});
            let reg = Enchantments::default()
                .with_entries([("test:malformed_primary", &definition)])
                .unwrap()
                .unwrap();
            assert_eq!(
                !reg.available_results(&items, 10, "minecraft:diamond_sword", &pool)
                    .is_empty(),
                offered,
                "primary_items {primary}"
            );
        }
    }

    #[test]
    fn malformed_effects_refused_and_absent_effects_stay_identity() {
        // A present-but-malformed `effects` refuses the
        // definition, as `supported_items`/`exclusive_set` do:
        // storing it verbatim left every reader indexing it to
        // nothing, so the enchantment was offered while silently
        // doing nothing.
        for effects in [
            json!(123),
            json!(true),
            json!([]),
            json!([{"minecraft:damage": []}]),
            json!("minecraft:damage"),
        ] {
            let definition = json!({"supported_items": "minecraft:diamond_sword",
                "effects": effects});
            let error = Enchantments::default()
                .with_entries([("test:malformed_effects", &definition)])
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("test:malformed_effects"),
                "{error}"
            );
            assert!(error.to_string().contains("effects"), "{error}");
        }
        // Absent, `null` and explicit `{}` stay the
        // identity-only empty component map.
        for definition in [
            json!({"supported_items": "minecraft:diamond_sword"}),
            json!({"supported_items": "minecraft:diamond_sword", "effects": null}),
            json!({"supported_items": "minecraft:diamond_sword", "effects": {}}),
        ] {
            let reg = Enchantments::default()
                .with_entries([("test:no_effects", &definition)])
                .unwrap()
                .unwrap();
            assert!(reg.get("test:no_effects").is_some());
        }
    }

    #[test]
    fn malformed_cost_windows_refused_and_absent_costs_stay_identity() {
        // A present-but-malformed `min_cost`/`max_cost` refuses
        // the definition, as `effects` does: reading it through
        // `Cost::parse` defaulted it to base 1 / per-level 0, so
        // a minimum cost meant to be 30 offered the maximum
        // level from modified level 1.
        for (field, cost) in [
            ("min_cost", json!(30)),
            ("min_cost", json!("30")),
            ("min_cost", json!({"base": "30"})),
            (
                "min_cost",
                json!({"base": 30, "per_level_above_first": true}),
            ),
            ("max_cost", json!([50])),
            ("max_cost", json!({"base": []})),
        ] {
            let mut definition = json!({"supported_items": "minecraft:book",
                "effects": {}});
            definition[field] = cost;
            let error = Enchantments::default()
                .with_entries([("test:malformed_cost", &definition)])
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("test:malformed_cost"),
                "{error}"
            );
            assert!(error.to_string().contains(field), "{error}");
        }
        // Absent/`null` costs and absent inner fields keep the
        // identity-only defaults `Cost::parse` gives.
        for (definition, min, max) in [
            (json!({"effects": {}}), (1, 0), (1, 0)),
            (
                json!({"min_cost": null, "max_cost": null, "effects": {}}),
                (1, 0),
                (1, 0),
            ),
            (
                json!({"min_cost": {"base": 10},
                    "max_cost": {"per_level_above_first": 2}, "effects": {}}),
                (10, 0),
                (1, 2),
            ),
        ] {
            let reg = Enchantments::default()
                .with_entries([("test:no_cost", &definition)])
                .unwrap()
                .unwrap();
            let entry = reg.get("test:no_cost").unwrap();
            assert_eq!((entry.min_cost.base, entry.min_cost.per_level), min);
            assert_eq!((entry.max_cost.base, entry.max_cost.per_level), max);
        }
    }

    #[test]
    fn malformed_definition_numbers_refused_and_absent_numbers_stay_identity() {
        // A present-but-malformed numeric field refuses the
        // definition, as a malformed cost window does: reading
        // it through `codec_int` defaulted `max_level`/`weight`/
        // `min_level` to 1 and `anvil_cost` to 0, so a
        // definition meaning level 5 at anvil cost 4 was offered
        // as a level-1 enchantment the anvil applied for free.
        for (field, number) in [
            ("weight", json!("10")),
            ("weight", json!({})),
            ("max_level", json!("5")),
            ("min_level", json!(true)),
            ("anvil_cost", json!([4])),
            ("anvil_cost", json!("4")),
        ] {
            let mut definition = json!({"supported_items": "minecraft:book",
                "effects": {}});
            definition[field] = number;
            let error = Enchantments::default()
                .with_entries([("test:malformed_number", &definition)])
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("test:malformed_number"),
                "{error}"
            );
            assert!(error.to_string().contains(field), "{error}");
        }
        // Absent/`null` numbers keep the identity-only defaults,
        // and float-form numbers stay the codec `int`s Java reads.
        for definition in [
            json!({"effects": {}}),
            json!({"weight": null, "max_level": null,
                "min_level": null, "anvil_cost": null, "effects": {}}),
        ] {
            let reg = Enchantments::default()
                .with_entries([("test:no_numbers", &definition)])
                .unwrap()
                .unwrap();
            let entry = reg.get("test:no_numbers").unwrap();
            assert_eq!(
                (entry.weight, entry.max_level, entry.min_level, entry.anvil_cost),
                (1, 1, 1, 0)
            );
        }
        let definition = json!({"weight": 10.0, "max_level": 5.0,
            "min_level": 2.0, "anvil_cost": 4.0, "effects": {}});
        let reg = Enchantments::default()
            .with_entries([("test:float_numbers", &definition)])
            .unwrap()
            .unwrap();
        let entry = reg.get("test:float_numbers").unwrap();
        assert_eq!(
            (entry.weight, entry.max_level, entry.min_level, entry.anvil_cost),
            (10, 5, 2, 4)
        );
    }

    #[test]
    fn malformed_definition_refused_and_empty_definition_stays_identity() {
        // A non-object definition refuses, as a malformed field
        // does: indexing it gave `null` for every field, so it
        // loaded as an identity-only entry `get` resolves.
        for definition in [
            json!(123),
            json!("sharpness"),
            json!([]),
            json!(true),
            Value::Null,
        ] {
            let error = Enchantments::default()
                .with_entries([("test:malformed_definition", &definition)])
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("test:malformed_definition"),
                "{error}"
            );
            assert!(error.to_string().contains("definition"), "{error}");
        }
        // An explicit `{}` stays the identity-only entry.
        let definition = json!({});
        let reg = Enchantments::default()
            .with_entries([("test:empty_definition", &definition)])
            .unwrap()
            .unwrap();
        let entry = reg.get("test:empty_definition").unwrap();
        assert!(entry.supported.is_empty());
        assert_eq!((entry.weight, entry.max_level), (1, 1));
    }

    #[test]
    fn get_canonical_lookup_keeps_every_spelling_identity() {
        // Pins for the stack-buffer canonical lookup in `get`:
        // a bare/empty-namespace name is the `minecraft:` entry
        // at, inside and past the buffer boundary (a path of
        // 118 makes the canonical form exactly the buffer, 119
        // takes the allocating fallback), the empty id stays
        // distinct from `minecraft:`, a foreign namespace never
        // folds into vanilla's, and a canonical miss still
        // reaches the curse-alias fallback.
        let definition = json!({"supported_items":"minecraft:book","effects":{}});
        let bare_at_buffer = "a".repeat(118);
        let bare_past_buffer = "b".repeat(119);
        let full_at_buffer = format!("minecraft:{bare_at_buffer}");
        let full_past_buffer = format!("minecraft:{bare_past_buffer}");
        let reg = Enchantments::default()
            .with_entries([
                (full_at_buffer.as_str(), &definition),
                (full_past_buffer.as_str(), &definition),
                ("minecraft:", &definition),
            ])
            .unwrap()
            .unwrap();
        for (bare, full) in [
            (&bare_at_buffer, &full_at_buffer),
            (&bare_past_buffer, &full_past_buffer),
        ] {
            assert_eq!(&*reg.get(bare).unwrap().id, full.as_str());
            assert_eq!(&*reg.get(&format!(":{bare}")).unwrap().id, full.as_str());
            assert_eq!(&*reg.get(full).unwrap().id, full.as_str());
        }
        assert_eq!(&*reg.get(":").unwrap().id, "minecraft:");
        assert!(reg.get("").is_none());
        let e = sample();
        for name in ["sharpness", ":sharpness", "minecraft:sharpness"] {
            assert_eq!(
                e.get(name).map(|d| &*d.id),
                Some("minecraft:sharpness"),
                "{name}"
            );
        }
        assert!(e.get("test:sharpness").is_none());
        assert!(e.get("").is_none());
        assert!(e.get(":").is_none());
        assert_eq!(
            e.get("binding").map(|d| &*d.id),
            Some("minecraft:binding_curse")
        );
    }

    #[test]
    fn weighted_pick_resolves_weights_once_without_changing_the_draw() {
        // Pins for the stack-cached weights in `weighted`: the
        // pick and the random stream are the former
        // resolve-twice walk's, on both sides of the cache
        // buffer, with a missing entry weighing 0 and a curse
        // named by its Bedrock spelling resolving its weight.
        let e = sample();
        // Sample weights: sharpness 10, smite 5, mending 2,
        // binding_curse 1 (named `binding` here).
        let small: Vec<(Arc<str>, u32)> = [
            ("minecraft:sharpness", 5),
            ("test:missing", 1),
            ("minecraft:smite", 4),
            ("minecraft:mending", 1),
            ("binding", 1),
        ]
        .iter()
        .map(|(id, level)| (Arc::from(*id), *level))
        .collect();
        let weights = [10, 0, 5, 2, 1];
        for seed in 0..200 {
            let mut sim = LegacyRandom::new(seed);
            let mut index = i64::from(next_int(&mut sim, 18));
            let mut expected = None;
            for ((id, level), weight) in small.iter().zip(weights) {
                index -= weight;
                if index < 0 {
                    expected = Some((id.clone(), *level));
                    break;
                }
            }
            let mut random = LegacyRandom::new(seed);
            assert_eq!(e.weighted(&mut random, &small), expected, "seed {seed}");
            assert_eq!(random.state(), sim.state(), "seed {seed}");
        }
        // Past the 64-entry cache the walk re-resolves, with
        // the same pick and stream: 33 sharpness (10) and 32
        // smite (5) total 490.
        let large: Vec<(Arc<str>, u32)> = (0..65)
            .map(|i| {
                if i % 2 == 0 {
                    (Arc::from("minecraft:sharpness"), i as u32)
                } else {
                    (Arc::from("minecraft:smite"), i as u32)
                }
            })
            .collect();
        for seed in 0..200 {
            let mut sim = LegacyRandom::new(seed);
            let mut index = i64::from(next_int(&mut sim, 490));
            let mut expected = None;
            for (i, (id, level)) in large.iter().enumerate() {
                index -= if i % 2 == 0 { 10 } else { 5 };
                if index < 0 {
                    expected = Some((id.clone(), *level));
                    break;
                }
            }
            let mut random = LegacyRandom::new(seed);
            assert_eq!(e.weighted(&mut random, &large), expected, "seed {seed}");
            assert_eq!(random.state(), sim.state(), "seed {seed}");
        }
        // No positive weight draws nothing.
        let mut random = LegacyRandom::new(42);
        assert!(e
            .weighted(&mut random, &[(Arc::from("test:missing"), 1)])
            .is_none());
        assert!(e.weighted(&mut random, &[]).is_none());
        assert_eq!(random.state(), LegacyRandom::new(42).state());
    }

    #[test]
    fn double_hash_tag_names_resolve_to_nothing() {
        // A holder set carries one `#`: `##tag` names no tag.
        // Trimming every leading `#` resolved it anyway on the
        // tag/pool, damage-tag and location-tag paths, while
        // `holder_set_ids`/`entity_matches` already refused it.
        let e = sample();
        assert!(e.in_tag("#minecraft:in_enchanting_table", "minecraft:sharpness"));
        assert!(!e.in_tag("##minecraft:in_enchanting_table", "minecraft:sharpness"));
        assert!(!e.in_tag("##in_enchanting_table", "minecraft:sharpness"));
        assert!(e.tag("##minecraft:in_enchanting_table").is_empty());
        assert!(
            e.bedrock_available_results(
                &sample_items(),
                "minecraft:diamond_sword",
                50,
                &["##minecraft:in_enchanting_table"],
                false,
            )
            .is_empty()
        );
        let ctx = EffectContext {
            damage_type: Some("minecraft:fall"),
            ..Default::default()
        };
        for (id, expected) in [("#minecraft:is_fall", true), ("##minecraft:is_fall", false)] {
            let req = json!({"type":"minecraft:damage_source_properties",
                "predicate":{"tags":[{"expected":true,"id":id}]}});
            assert_eq!(
                e.condition(&req, 1, &ctx, &mut LegacyRandom::new(0)),
                expected,
                "{id}"
            );
        }
        let mut items = Items::empty();
        items
            .block_tag_order
            .insert("minecraft:logs".to_owned(), vec!["oak_log".to_owned()]);
        assert_eq!(
            location_holder_set(Some(&items), "block", &json!("#minecraft:logs")),
            ["minecraft:oak_log"]
        );
        assert!(
            location_holder_set(Some(&items), "block", &json!("##minecraft:logs")).is_empty()
        );
    }
}

#[cfg(test)]
#[path = "enchant_lang_tests.rs"]
mod lang_tests;

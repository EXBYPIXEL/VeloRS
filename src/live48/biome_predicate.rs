//! PRODUCTION-CALLED, not six-rule complete, 2026-12-16: the
//! explicit production callers answer through this file —
//! ore gates via per-position [`explicit_ore_gate_allows_at`]
//! (`src/worldgen.rs` ore loop per candidate position,
//! Y-aware sampler; centre-only check and
//! `mountain_ore_biomes` deleted)
//! and structures via [`explicit_structure_predicate_at`]
//! (`src/structures.rs::structure_predicate` delegates with
//! candidate position + Y-aware sampler, local biome match
//! deleted). Output effect:
//! emerald/infested + badlands-gold ore placement and every
//! structure biome/height gate; the surface-rule badlands
//! uses also answer here ([`explicit_badlands_biome_contains`]
//! / [`cached_explicit_ore_gate_set`]`("badlands")`) and the
//! local `BADLAND_BIOMES` const is deleted. All 9/9 explicit
//! worldgen sets also answer here via
//! [`explicit_worldgen_biome_contains`] (`src/worldgen.rs`:
//! `sandy`/`frozen_ocean`/`jungle_tag`/`desert_pair`/
//! `hay_pile`/`sweet_berry`/`cold_sweet_berry`/
//! `mega_taiga_dead_bush`/`river_seagrass`; local lists
//! deleted, integrator-landed; the former `swamp_pair`
//! holder duplicate is deleted and waterlily reads the
//! witch-hut id const directly;
//! grep-verified 2026-12-16 and source-pinned by
//! `explicit_worldgen_sets_all_production_called_in_worldgen_source`).
//! NOT six-rule complete:
//! membership is explicit-id holder sets, NOT vanilla
//! `#minecraft:is_*` / `has_structure/...` tags (no tag
//! bundle ships), `CURRENT.is_live() == false`, and no phone
//! behaviour is proven for this lane.
//! Build/tests are the freeze cycle's to confirm.
//! Visibility audit 2026-12-16: items with production
//! callers outside this file stay reachable from them
//! (`explicit_structure_predicate`,
//! `cached_explicit_ore_gate_set`
//! + `BedrockBiomeSet::iter`,
//! `explicit_badlands_biome_contains`,
//! `explicit_worldgen_biome_contains`); zero-external-
//! caller items are `pub(crate)`; test-only ones are
//! cfg-demoted out of production (g1-tests, plus
//! core-tests where worldgen tests consume them). The
//! one remaining allow(dead_code) is the data-parked
//! ShippedBiomeTagBundle::Present variant, constructed
//! only when a real tag bundle ships. Both per-position
//! APIs now have
//! production callers — [`explicit_structure_predicate_at`]
//! (`src/structures.rs::structure_predicate`) and
//! [`explicit_ore_gate_allows_at`] (`src/worldgen.rs` ore
//! loop, per candidate position) — same crate, so
//! `pub(crate)` suffices and no dead-code allow remains on
//! either (border-pinned by `per_position_border_tests`
//! below). The centre-biome [`explicit_ore_gate_allows`]
//! form is now only the membership core / test reference,
//! not the production ore check — set contents and the
//! `is_live` contract unchanged.
//! Lane 48 `biome_predicate`: Bedrock wrapper over vendored Horizon
//! `horizon_world::worldgen::biome_predicate::BiomePredicateBindings`
//! (`crates/horizon-world/src/worldgen/biome_predicate.rs`, 133 lines,
//! LGPL-3.0-or-later, same licence as this tree), mounted via
//! `pub mod live48;` (`src/lib.rs`) + `pub mod biome_predicate;`
//! (`src/live48/mod.rs:36`). This lane edits only this file and
//! ran no cargo; compile/test status is the integrator build's
//! to confirm, not claimed here.
//!
//! # What the vendored module is (read in full)
//!
//! Immutable biome identities + resolved holder sets for world
//! predicates. Its whole public surface:
//!
//! ```text
//! pub struct BiomePredicateBindings { names, tags }        // private fields
//! impl BiomePredicateBindings {
//!     pub fn new(names: &BTreeMap<String, BiomeId>,
//!                tags: &BTreeMap<String, Vec<String>>)
//!         -> Result<Self, DecodeError>                     // :13
//!     pub fn resolve(&self, json: &str)
//!         -> Result<Arc<BTreeSet<BiomeId>>, DecodeError>   // :49
//! }
//! impl holder_set::HolderLookup for BiomePredicateBindings // :72
//! ```
//!
//! `new` canonicalises every name/tag through Horizon's
//! `identifier` (bare `plains` -> `minecraft:plains`, invalid chars
//! rejected), rejects duplicate canonical names, duplicate
//! `BiomeId`s and duplicate tags, and fails on any tag entry naming
//! an unknown biome. `resolve` reads any holder-set form
//! `horizon_world::holder_set` reads: a plain id
//! (`"minecraft:plains"`), a list of ids and `#tag`s expanded in
//! place, `#tag` (shares the bound
//! tag's `Arc`, no copy), and NeoForge `neoforge:any` / `and` /
//! `or` (`values`) / `not` (`value`) objects, nested. Unknown
//! biome/tag and malformed JSON are `DecodeError`s, never empty
//! sets. The vendored doc on `new` is the contract this wrapper
//! must not break: "IDs must belong to the same registry snapshot
//! as the world's biome query."
//!
//! Existing vendored consumers (the real call shape to mirror):
//! `worldgen/live.rs:115` and `worldgen/generator_decoration.rs:190`
//! both build
//! `Arc::new(BiomePredicateBindings::new(&data.biome_names().iter()
//! .enumerate().map(|(i, name)| (name.to_string(), BiomeId(i as
//! u32))).collect(), &data.biome_tags)?)` and hand clones to
//! `FeatureBlockBindings::with_biomes` (`block_feature.rs:230`) and
//! `StateProviderBindings::with_biomes` (`state_provider.rs:64`);
//! both then answer `predicate_biome_set(json)` by
//! `self.biomes.resolve(json)`, erroring
//! `DecodeError::Field("predicate biome registry")` when unbound.
//! So in the vendored pipeline `BiomeId` is a `GeneratorData`
//! registry index, NOT a Bedrock biome id.
//!
//! # This wrapper
//!
//! [`BiomePredicate`] holds one `Arc<BiomePredicateBindings>` plus
//! which snapshot its ids belong to, and delegates everything:
//! construction, `resolve`, and `HolderLookup`. It adds no tag
//! table, no name table and no second resolver. Two constructors,
//! two snapshots, never interchangeable:
//!
//! - `BiomePredicate::new` — caller-supplied registry snapshot,
//!   exactly the vendored signature. Use this with
//!   `GeneratorData`-style enumerated ids;
//!   `BiomePredicate::arc_registry` then feeds
//!   `with_biomes(...)` above. Raw tag files expand through
//!   the same `from_tag_json_snapshot` core the Bedrock tag
//!   constructors use; there is no separate registry
//!   tag-file wrapper (zero production caller, deleted).
//! - [`BiomePredicate::from_bedrock_names`] — local Bedrock
//!   snapshot: names from the existing single table
//!   `crate::biome_params::BEDROCK_BIOME_NAMES` as
//!   `minecraft:<java_name> -> BiomeId(bedrock_id as u32)`, tags
//!   still caller-supplied, either pre-expanded
//!   ([`BiomePredicate::from_bedrock_names`]) or as raw vanilla
//!   tag-file JSON ([`BiomePredicate::from_bedrock_tag_json`],
//!   expanded by vendored `TagDefinitions`, nested `#tag` /
//!   optional / `remove` / `replace` included). Only this
//!   snapshot may answer [`BiomePredicate::contains_bedrock`] /
//!   [`BiomePredicate::resolve_bedrock_ids`]; the other snapshot
//!   errors instead of mislabelling registry indices as Bedrock
//!   ids. Conversely a Bedrock snapshot must NOT be passed
//!   to `with_biomes`, whose predicate sets are compared against
//!   registry-index biome queries.
//!
//! # Production wiring: explicit legs DONE, tag legs owed
//!
//! 1. DONE (integrator): mounted via `pub mod live48;`
//!    (`src/lib.rs:227`) + `pub mod biome_predicate;`
//!    (`src/live48/mod.rs:36`); no Cargo.toml change was
//!    needed (`horizon-world` is already a root dependency).
//!    The explicit-id callers below are DONE, production-called
//!    (ore gates, structure delegate, surface badlands, all
//!    9 explicit worldgen sets; local duplicates deleted).
//!    Steps 2-4 are only the
//!    remaining TAG wiring that would replace explicit
//!    membership with vanilla tags — not done, and until it
//!    lands `is_live()` stays false.
//! 2. Supply real biome tags. This is the blocked input (below):
//!    either ship/load the vanilla `tags/worldgen/biome/*.json`
//!    set (`minecraft:is_ocean`, `minecraft:has_structure/…`, …)
//!    as tag-name -> file-JSON text and build ONE shared
//!    `BiomePredicate::from_bedrock_tag_json(&files)?` at
//!    generator construction (pre-expanded membership may use
//!    `from_bedrock_names(&tags)` instead), or land the
//!    `GeneratorData` bundle and build
//!    `BiomePredicate::new(&enumerated_names, &tags)` the way
//!    vendored `live.rs:115` does. The tag-JSON constructors are
//!    deliberately strict: malformed files and unresolved
//!    required entries are errors, never dropped tags. A Java
//!    tag naming a biome absent from `BEDROCK_BIOME_NAMES`
//!    therefore fails construction; the data lane must ship a
//!    Bedrock-mapped bundle or extend that table explicitly —
//!    this wrapper must not silently omit the entry. Do not
//!    hand-write tag membership in `src/` to fill the gap —
//!    that is the local duplicate this lane exists to delete,
//!    recreated with worse provenance.
//! 3. Tag call sites, once step 2 exists (the explicit-id
//!    versions already answer in production today):
//!    - `src/structures.rs::structure_predicate`
//!      already delegates to
//!      [`explicit_structure_predicate_at`] (candidate
//!      position + Y-aware sampler)
//!      (local biome match deleted); tag wiring swaps its
//!      explicit sets for pre-resolved sets from step 2
//!      (resolve once at construction, e.g.
//!      `bedrock_set(r##""#minecraft:has_structure/village_plains"##)?`
//!      per structure, cached — never `resolve` per chunk),
//!      keeping the height conditions exact. Arms with no
//!      vanilla tag (`ruined_portal`, `ancient_city`, `mineshaft`,
//!      `trial_chambers` height/deep-dark logic) stay as they are;
//!      do not invent tags for them.
//!    - `src/worldgen.rs` ore loop already gates per
//!      candidate position through
//!      [`explicit_ore_gate_allows_at`] (Y-aware sampler;
//!      centre-only check, both local checks and
//!      `mountain_ore_biomes` deleted; worldgen line numbers
//!      are deliberately not cited — that file is under
//!      concurrent integrator edit); tag wiring swaps the
//!      explicit badlands/mountains sets for the pre-resolved
//!      `#minecraft:is_badlands` / `#minecraft:is_mountain`
//!      sets. WARNING, badlands is NOT a membership-preserving
//!      swap: the explicit set is {37, 38, 39, 165}, but the
//!      vanilla (Java-shaped) `#minecraft:is_badlands` has no
//!      `badlands_plateau` biome to name, so it resolves to
//!      {37, 38, 165} and silently drops Bedrock-only plateau
//!      39 (see [`explicit_badlands_ore_set`]). The tag lane
//!      must either union the explicit 39 back in or record a
//!      deliberate decision to drop it and update the pins in
//!      the same change — never present the swap as equivalent.
//!    - Feature/state-provider predicates, when those lanes land:
//!      `bindings.with_biomes(predicate.arc_registry()?)` —
//!      checked registry snapshot only (see above).
//! 4. Local duplicates: the explicit-era ones are already
//!    deleted (structure biome match, ore gate checks,
//!    `mountain_ore_biomes`, and `BADLAND_BIOMES` — its
//!    surface-rule/band/mesa uses re-pointed at
//!    [`explicit_badlands_biome_contains`] /
//!    [`cached_explicit_ore_gate_set`]). The contract's
//!    `local_duplicates_deleted` leg nevertheless stays
//!    false until the tag call sites in step 3 land, since
//!    `violations()` requires both tag legs first; only then
//!    delete the explicit lists this file pins, same change.
//!    NOT deleted: `BEDROCK_BIOME_NAMES` / `biome_name` id<->name
//!    tables (Bedrock boundary, not predicate logic) and
//!    `COLD_BIOMES`/`SNOW_BIOMES` freeze tables (temperature
//!    behaviour, no vanilla biome tag expresses them).
//!
//! # Tag blocker contract (pass 5, typed + test-pinned; pass 6 hardened)
//!
//! The owed wiring above is no longer prose only:
//! [`BiomeTagBlockerContract::CURRENT`] is the current snapshot
//! (mounted + mountain gate + both explicit ore gates +
//! explicit structure predicate + all 9 explicit worldgen
//! sets production-called, tag legs
//! missing, `is_live() == false`); whoever lands a leg flips it only in the same
//! change, and the pin test below then has to be updated
//! deliberately — nobody flips a bool to claim complete biome
//! predicates. Pass 6 closed the forge paths around that:
//! the contract's fields are private (read via getters), so
//! code outside this file cannot construct an all-true
//! contract and call `is_live()` on it — `CURRENT` can only
//! change by editing this file, which is the same change
//! that updates the pin test. Out-of-order legs (e.g.
//! `phone_verified` without tag data, duplicates deleted
//! before both call sites switched) are reported by
//! `violations()` and also gate `is_live()`, so a partial
//! state cannot be dressed up as a later stage. The data
//! leg likewise has an executable shape: the data lane
//! ships tag-name -> file-JSON text, the integrator builds
//! the one shared predicate through
//! [`validate_bedrock_tag_bundle`] with
//! [`REQUIRED_BIOME_TAGS`] (extended with the full
//! `has_structure/…` family the shipped bundle carries), and
//! an empty/partial bundle — exactly today's in-tree state —
//! fails at construction listing every missing/empty required
//! tag, instead of erroring per chunk or matching nothing.
//! Pass 6 also hardened that validator's own inputs: an
//! empty required list is an error (it previously validated
//! any bundle, including today's empty one), duplicate
//! canonical required tags are an error (padding the list
//! proves nothing), and required tag names must be plain
//! identifiers — a `#`-prefixed, quoted, whitespace-padded
//! or otherwise malformed name is rejected before it is
//! ever interpolated into holder-set JSON, so a crafted
//! required string cannot resolve as some other holder set
//! and pass for a tag that was never bound. Failure
//! messages always name the canonical tag. What validation
//! still cannot prove: that a bound tag's membership is
//! the vanilla membership — a bundle binding
//! `is_mountain` to plains passes shape checks; membership
//! provenance is the data lane's, checked against the
//! shipped bundle, not invented here.
//! `REQUIRED_BIOME_TAGS` is the full production inventory
//! documented at its definition below: 23 tags = 18
//! `has_structure/…` + the 2 ore gates + 3 closure tags
//! (`is_beach`/`is_deep_ocean`/`is_ocean`), NOT only the tags
//! named in this header's wiring plan. It is still not the
//! full vanilla `tags/worldgen/biome/` set, and no bundle
//! ships yet, so the inventory alone flips no contract leg.
//! Its exact contents are pin-tested (pass 6), so quietly
//! dropping a required tag fails a test instead of shrinking
//! the contract.
//!
//! # Blocked for six-rule-complete tags (grep, 2026-12-16)
//!
//! - Explicit production callers exist (ore gates +
//!   structure predicate + surface badlands + all 10
//!   explicit worldgen sets, header; local
//!   duplicates deleted). No caller outside this file uses
//!   `bedrock_set`/`validate_bedrock_tag_bundle`/the contract.
//!   The vendored module is
//!   `pub mod biome_predicate;`
//!   (crates/horizon-world/src/worldgen.rs:9), so unlike private
//!   vendored modules it IS reachable from `src/`; the block is
//!   data, not visibility or mounting.
//! - No biome tag data ships in this repo to bind:
//!   `grep -rn "is_ocean|has_structure" src/ datapacks/ data/
//!   config/` -> only comments (e.g. `src/structures.rs`,
//!   `src/jigsaw.rs`) and this file's own
//!   [`REQUIRED_BIOME_TAGS`] name inventory — no tag-file
//!   membership anywhere; `datapacks/` holds only a README and
//!   `data/` holds no worldgen bundle. Without tags, `resolve`
//!   can only answer plain ids/lists — the `#tag` forms vanilla
//!   feature/structure JSON actually uses would all error
//!   `unknown biome tag`.
//! - The vendored tag source is not reachable from `src/`:
//!   `GeneratorData::biome_tags` is `pub(in crate::worldgen)`
//!   (crates/horizon-world/src/worldgen/generator/data.rs:61),
//!   `biome_names()`/`biome_id()` are pub but the tag map is
//!   not (only per-tag `registry_tag_members` lookup is), and
//!   no production code outside `src/live48/` constructs
//!   `GeneratorData` (pass 4 grep, unchanged at pass 5: one
//!   comment in dimensions.rs:51). So the vendored
//!   `live.rs:115` construction cannot be copied from the
//!   production path today; step 2 needs the bundle or a
//!   shipped tag set, owned by the coordinator/data lane.
//!
//! Until tag data lands: production-called only (explicit
//! ore/structure/worldgen gates only), `is_live()` stays
//! false, and nothing about phone behaviour is proven.
//! Its tests exercise only
//! caller-supplied fixture tags — they do NOT prove any vanilla
//! tag membership, because no vanilla tag data exists in tree.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use horizon_world::{
    holder_set::HolderLookup,
    worldgen::{
        biome::BiomeId, biome_predicate::BiomePredicateBindings, tags::TagDefinitions,
        DecodeError,
    },
};

/// Which registry snapshot a [`BiomePredicate`]'s ids belong to.
/// The vendored contract ("same registry snapshot as the world's
/// biome query") makes mixing these a silent wrong-biome bug, so
/// the wrapper tracks it and refuses cross-snapshot answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Snapshot {
    /// Caller-supplied names/ids (e.g. `GeneratorData` indices).
    Registry,
    /// `BEDROCK_BIOME_NAMES`: `BiomeId(bedrock_id as u32)`.
    Bedrock,
}

/// Resolved biome holder sets over one immutable snapshot.
/// Cheap to clone/share: the vendored bindings sit behind `Arc`,
/// exactly as `with_biomes` consumes them.
#[derive(Clone)]
pub(crate) struct BiomePredicate {
    inner: Arc<BiomePredicateBindings>,
    snapshot: Snapshot,
}

impl std::fmt::Debug for BiomePredicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BiomePredicate")
            .field("snapshot", &self.snapshot)
            .finish_non_exhaustive()
    }
}

/// One holder set pre-resolved to Bedrock biome ids: the value a
/// production caller caches beside its structure/ore table and
/// tests per chunk, instead of re-parsing holder-set JSON.
/// Cheap to clone (shared `Arc` set).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockBiomeSet {
    ids: Arc<BTreeSet<i32>>,
}

impl BedrockBiomeSet {
    pub(crate) fn contains(&self, biome: i32) -> bool {
        self.ids.contains(&biome)
    }

    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = i32> + '_ {
        self.ids.iter().copied()
    }

    /// The shared id set, for callers that already store
    /// `Arc<BTreeSet<i32>>`. Production-called by the
    /// shipped-bundle ancient_city/mineshaft gates below.
    pub(crate) fn as_set(&self) -> &Arc<BTreeSet<i32>> {
        &self.ids
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_tag_json_extra_tests {
    use super::*;

    #[test]
    fn tag_file_can_name_plateau_only_with_the_extra_pair() {
        // Fixture only, not shipped tag data: a tag file
        // naming the Bedrock-only plateau variant the
        // overworld table omits.
        let files = BTreeMap::from([(
            "minecraft:plateau_fixture".into(),
            r#"{"values":["minecraft:plains","minecraft:badlands_plateau"]}"#.into(),
        )]);
        // Plain Bedrock tag-JSON path: unknown biome, error.
        assert!(BiomePredicate::from_bedrock_tag_json(&files).is_err());
        // With the exact extra pair it binds and resolves to
        // both ids, plateau 39 kept rather than dropped.
        let predicate = BiomePredicate::from_bedrock_tag_json_with_extra(
            &[(39, "badlands_plateau")],
            &files,
        )
        .unwrap();
        let set = predicate.bedrock_set(r##""#minecraft:plateau_fixture""##).unwrap();
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![1, 39]);
        // A wrong id<->name extra is rejected, not minted to
        // make the tag file expand.
        assert!(BiomePredicate::from_bedrock_tag_json_with_extra(
            &[(39, "jungle_hills")],
            &files,
        )
        .is_err());
    }
}

impl BiomePredicate {
    /// Registry snapshot: direct delegation to
    /// `BiomePredicateBindings::new`. `names` maps biome id
    /// strings (bare names canonicalise to `minecraft:…`) to the
    /// snapshot's `BiomeId`s; `tags` maps tag names to member
    /// biome id strings. Duplicate canonical names/ids/tags and
    /// unknown tag members are errors from the vendored code.
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn new(
        names: &BTreeMap<String, BiomeId>,
        tags: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self, DecodeError> {
        Self::from_parts(names, tags, Snapshot::Registry)
    }

    /// Bedrock snapshot: names from
    /// `crate::biome_params::BEDROCK_BIOME_NAMES` (the existing
    /// single id<->Java-name table; hill/mutated variant ids the
    /// builder never emits are absent there, so a tag naming one
    /// errors `unknown biome` instead of silently matching
    /// nothing), tags caller-supplied as in `Self::new`.
    pub(crate) fn from_bedrock_names(
        tags: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self, DecodeError> {
        Self::from_parts(&bedrock_names_with_extra(&[])?, tags, Snapshot::Bedrock)
    }

    /// Bedrock snapshot plus caller-supplied extra Bedrock
    /// id<->name pairs the overworld table deliberately omits
    /// (e.g. `(39, "badlands_plateau")`, a Bedrock-only variant
    /// id `BEDROCK_BIOME_NAMES` does not carry — and, grep-
    /// verified 2026-12-16, no current generator path emits:
    /// `biome_params`' badlands/plateau pickers return only
    /// 37/38/165, so 39 is a dead-but-kept member, not a live
    /// one). Extra names are bare lowercase identifiers;
    /// any name/id conflicting with the table or another extra
    /// is an error, never a silent override — this is how a
    /// gate covering a variant id resolves through Horizon
    /// today instead of staying a local `&[i32]` duplicate
    /// until tag data ships.
    pub(crate) fn from_bedrock_names_with_extra(
        extra: &[(i32, &str)],
        tags: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self, DecodeError> {
        Self::from_parts(&bedrock_names_with_extra(extra)?, tags, Snapshot::Bedrock)
    }

    /// Bedrock snapshot from raw tag files:
    /// [`Self::from_tag_json_snapshot`] over
    /// `BEDROCK_BIOME_NAMES`. This is the constructor step 2
    /// of the module wiring calls once real tag data ships; a
    /// required entry naming a biome the Bedrock table does not
    /// carry is an error here, not a silent omission.
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn from_bedrock_tag_json(
        tag_files: &BTreeMap<String, String>,
    ) -> Result<Self, DecodeError> {
        Self::from_tag_json_snapshot(&bedrock_names_with_extra(&[])?, tag_files, Snapshot::Bedrock)
    }

    /// `Self::from_bedrock_tag_json` plus the extra pairs of
    /// [`Self::from_bedrock_names_with_extra`]. Without this,
    /// the raw-tag-file path could never name a variant id
    /// the overworld table omits (e.g. `badlands_plateau`
    /// 39): the pre-expanded path could keep 39 in a gate,
    /// but a shipped tag bundle naming it failed expansion
    /// as an unknown biome, so the tag lane's only options
    /// were dropping 39 or staying on explicit sets. Extra
    /// pairs go through the same full-table/conflict gate;
    /// a wrong pairing errors before any tag file expands.
    pub(crate) fn from_bedrock_tag_json_with_extra(
        extra: &[(i32, &str)],
        tag_files: &BTreeMap<String, String>,
    ) -> Result<Self, DecodeError> {
        Self::from_tag_json_snapshot(
            &bedrock_names_with_extra(extra)?,
            tag_files,
            Snapshot::Bedrock,
        )
    }

    /// The one expand-then-bind sequence behind every
    /// tag-file constructor, so the snapshot label can never
    /// drift from the name map the files expanded against.
    /// `tag_files` maps a tag name (`minecraft:is_ocean`,
    /// bare names canonicalise) to that tag file's JSON text
    /// (`{"values":[…]}`), the shape a shipped
    /// `tags/worldgen/biome/` bundle carries. Expansion is
    /// the vendored `TagDefinitions` (nested `#tag` entries,
    /// `{"id":…,"required":false}`, NeoForge
    /// `remove`/`replace`), never a local reimplementation.
    /// Stricter than the vendored bundle loader,
    /// deliberately: a malformed file or an unresolved
    /// required entry fails construction instead of dropping
    /// the tag, so a shipped bundle cannot silently lose
    /// membership. Keys canonicalising to the same tag merge
    /// as resource-stack layers, non-canonical spellings
    /// (bare `rep`, `:rep`) first and the canonical spelling
    /// (`minecraft:rep`) last, each group in `BTreeMap` key
    /// order — so a `replace` in the canonical file clears
    /// the bare-spelled base instead of layer order depending
    /// on how the spellings happen to sort.
    fn from_tag_json_snapshot(
        names: &BTreeMap<String, BiomeId>,
        tag_files: &BTreeMap<String, String>,
        snapshot: Snapshot,
    ) -> Result<Self, DecodeError> {
        let tags = expand_tag_json(names, tag_files)?;
        Self::from_parts(names, &tags, snapshot)
    }

    fn from_parts(
        names: &BTreeMap<String, BiomeId>,
        tags: &BTreeMap<String, Vec<String>>,
        snapshot: Snapshot,
    ) -> Result<Self, DecodeError> {
        Ok(Self {
            inner: Arc::new(BiomePredicateBindings::new(names, tags)?),
            snapshot,
        })
    }

    /// The one snapshot gate every labelled/unlabelled answer
    /// goes through, so the refusal (and its message, pinned by
    /// the slice tests) cannot drift between entry points.
    /// Callers invoke it before parsing any holder-set JSON:
    /// a wrong-snapshot call must report the snapshot, not a
    /// JSON error in input that was never the problem.
    fn require_snapshot(&self, expected: Snapshot) -> Result<(), DecodeError> {
        if self.snapshot == expected {
            return Ok(());
        }
        Err(DecodeError::Field(match expected {
            Snapshot::Registry => "biome predicate snapshot is not registry ids",
            Snapshot::Bedrock => "biome predicate snapshot is not Bedrock ids",
        }))
    }

    /// Whether ids in resolved sets are Bedrock biome ids
    /// (`from_bedrock_names`) rather than registry indices.
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn is_bedrock_snapshot(&self) -> bool {
        self.snapshot == Snapshot::Bedrock
    }

    /// The vendored bindings, for
    /// `FeatureBlockBindings::with_biomes` /
    /// `StateProviderBindings::with_biomes`. Registry snapshot
    /// only, checked: a Bedrock snapshot here would compare
    /// Bedrock ids against registry-index biome queries (see
    /// module docs), so it errors instead of handing the wrong
    /// ids to the vendored consumers.
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn arc_registry(&self) -> Result<Arc<BiomePredicateBindings>, DecodeError> {
        self.require_snapshot(Snapshot::Registry)?;
        Ok(self.inner.clone())
    }

    /// Resolve one holder-set JSON value (`"minecraft:plains"`,
    /// `["minecraft:plains", …]`, `"#minecraft:is_ocean"`,
    /// `{"type":"neoforge:not","value":"#minecraft:is_ocean"}`,
    /// …) to its member set. Registry snapshot only, like
    /// [`Self::arc_registry`] and the `HolderLookup` impl: the
    /// returned `BiomeId`s are unlabelled, so a Bedrock
    /// snapshot answering here would hand Bedrock ids to a
    /// registry-index consumer (plains as `BiomeId(1)`),
    /// bypassing that gate. Bedrock callers use
    /// [`Self::bedrock_set`] / [`Self::contains_bedrock`],
    /// which label the ids. A plain `#tag` returns the bound
    /// tag's shared `Arc`. Resolve once and cache the set —
    /// this parses JSON on every call.
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn resolve(&self, json: &str) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
        self.require_snapshot(Snapshot::Registry)?;
        self.inner.resolve(json)
    }

    /// Holder-set JSON as Bedrock biome ids. Bedrock snapshot
    /// only; a registry snapshot errors rather than relabelling
    /// registry indices as Bedrock ids.
    pub(crate) fn resolve_bedrock_ids(
        &self,
        json: &str,
    ) -> Result<Arc<BTreeSet<i32>>, DecodeError> {
        Ok(self.bedrock_set(json)?.ids)
    }

    /// Holder-set JSON as a cacheable [`BedrockBiomeSet`]:
    /// resolve once at construction, `contains` per chunk.
    /// Bedrock snapshot only, as [`Self::resolve_bedrock_ids`].
    pub(crate) fn bedrock_set(&self, json: &str) -> Result<BedrockBiomeSet, DecodeError> {
        self.require_snapshot(Snapshot::Bedrock)?;
        let set = self.inner.resolve(json)?;
        let mut ids = BTreeSet::new();
        for id in set.iter() {
            ids.insert(
                i32::try_from(id.0)
                    .map_err(|_| DecodeError::Field("biome id out of Bedrock range"))?,
            );
        }
        Ok(BedrockBiomeSet {
            ids: Arc::new(ids),
        })
    }

    /// Membership of one registry `BiomeId` in a holder set.
    /// Registry snapshot only, via [`Self::resolve`]'s gate
    /// (a Bedrock snapshot's unlabelled `BiomeId` answer
    /// would be read as a registry index); Bedrock callers
    /// use [`Self::contains_bedrock`]. Prefer caching the
    /// resolved set for per-chunk checks.
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn contains(&self, json: &str, biome: BiomeId) -> Result<bool, DecodeError> {
        Ok(self.resolve(json)?.contains(&biome))
    }

    /// Membership of one Bedrock biome id (as `worldgen::Gen`
    /// emits) in a holder set. Bedrock snapshot only; negative
    /// ids are simply not members.
    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn contains_bedrock(&self, json: &str, biome: i32) -> Result<bool, DecodeError> {
        self.require_snapshot(Snapshot::Bedrock)?;
        // Resolve first so a malformed/unknown holder set errors
        // even for a negative (never-member) biome id.
        let set = self.inner.resolve(json)?;
        let Ok(id) = u32::try_from(biome) else {
            return Ok(false);
        };
        Ok(set.contains(&BiomeId(id)))
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod slice_snapshot_gate_tests {
    use super::*;

    #[test]
    fn bedrock_snapshot_refuses_unlabelled_biome_id_answers() {
        // Regression: `resolve`/`contains` delegated for every
        // snapshot, so a Bedrock predicate returned plains as
        // BiomeId(1) to any registry-index consumer, bypassing
        // the arc_registry/HolderLookup snapshot gate. The
        // labelled Bedrock answers must keep working.
        let bedrock = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        assert!(bedrock.resolve(r#""minecraft:plains""#).is_err());
        assert!(bedrock.contains(r#""minecraft:plains""#, BiomeId(1)).is_err());
        assert!(bedrock.contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
        assert!(bedrock.bedrock_set(r#""minecraft:plains""#).unwrap().contains(1));
        // Registry snapshot still answers in its own BiomeIds.
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let registry = BiomePredicate::new(&names, &BTreeMap::new()).unwrap();
        assert_eq!(
            *registry.resolve(r#""minecraft:plains""#).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        assert!(registry.contains(r#""minecraft:plains""#, BiomeId(0)).unwrap());
    }

    #[test]
    fn snapshot_gate_outranks_malformed_json_and_survives_clone() {
        // Gap: the gates above were only pinned with valid
        // holder-set JSON. A refactor that parsed first would
        // report a JSON/unknown-biome error instead of the
        // snapshot refusal, sending the caller to fix JSON
        // that was never the problem; and a clone that dropped
        // the snapshot tag would silently reopen the gate.
        // Exact refusal, not a substring: every gated entry
        // point must surface the one `require_snapshot`
        // message verbatim, for input that is empty, not
        // JSON, the wrong JSON type, or well-formed but
        // naming an unknown biome/tag — i.e. the gate runs
        // before both parsing and semantic lookup, so none
        // of those distinct errors can leak through first.
        const REGISTRY_REFUSAL: &str =
            "invalid world generation field: biome predicate snapshot is not registry ids";
        const BEDROCK_REFUSAL: &str =
            "invalid world generation field: biome predicate snapshot is not Bedrock ids";
        let bedrock = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let registry = BiomePredicate::new(&names, &BTreeMap::new()).unwrap();
        for json in [
            "",
            "not json",
            "123",
            "null",
            r#""minecraft:no_such_biome""#,
            r##""#minecraft:no_such_tag""##,
        ] {
            for err in [
                bedrock.resolve(json).unwrap_err(),
                bedrock.contains(json, BiomeId(u32::MAX)).unwrap_err(),
                bedrock.clone().resolve(json).unwrap_err(),
            ] {
                assert_eq!(err.to_string(), REGISTRY_REFUSAL, "{json}");
            }
            for err in [
                registry.bedrock_set(json).unwrap_err(),
                registry.resolve_bedrock_ids(json).unwrap_err(),
                // Extreme id too: the snapshot gate also
                // outranks the negative-id non-member path.
                registry.contains_bedrock(json, i32::MIN).unwrap_err(),
                registry.clone().bedrock_set(json).unwrap_err(),
            ] {
                assert_eq!(err.to_string(), BEDROCK_REFUSAL, "{json}");
            }
        }
        // Clones keep answering on their own snapshot.
        assert!(bedrock.clone().contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
        assert!(registry.clone().contains(r#""minecraft:plains""#, BiomeId(0)).unwrap());
        // The bindings hand-off is gated too, not just the
        // resolve/contains answers: a Bedrock predicate (or its
        // clone) must never reach `with_biomes`, while a
        // registry predicate shares the one bindings Arc.
        assert_eq!(
            bedrock.arc_registry().err().unwrap().to_string(),
            REGISTRY_REFUSAL
        );
        assert_eq!(
            bedrock.clone().arc_registry().err().unwrap().to_string(),
            REGISTRY_REFUSAL
        );
        let arc = registry.arc_registry().unwrap();
        assert!(Arc::ptr_eq(&arc, &registry.clone().arc_registry().unwrap()));
        // Every constructor tags its snapshot correctly: the
        // extra-pair and tag-JSON Bedrock forms refuse the
        // registry hand-off, and the registry tag-JSON form
        // answers in registry ids.
        let with_extra = BiomePredicate::from_bedrock_names_with_extra(
            &[(39, "badlands_plateau")],
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(with_extra.is_bedrock_snapshot());
        assert!(with_extra.arc_registry().is_err());
        assert!(with_extra.resolve(r#""minecraft:badlands_plateau""#).is_err());
        assert!(with_extra
            .bedrock_set(r#""minecraft:badlands_plateau""#)
            .unwrap()
            .contains(39));
        let bedrock_tag_json =
            BiomePredicate::from_bedrock_tag_json(&BTreeMap::new()).unwrap();
        assert!(bedrock_tag_json.is_bedrock_snapshot());
        assert!(bedrock_tag_json.arc_registry().is_err());
        let registry_tag_json = BiomePredicate::from_tag_json_snapshot(
            &names,
            &BTreeMap::from([(
                "is_plains".into(),
                r#"{"values":["plains"]}"#.into(),
            )]),
            Snapshot::Registry,
        )
        .unwrap();
        assert!(!registry_tag_json.is_bedrock_snapshot());
        assert!(registry_tag_json.arc_registry().is_ok());
        assert_eq!(
            *registry_tag_json.resolve(r##""#minecraft:is_plains""##).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
    }

    #[test]
    fn bedrock_any_not_universe_is_snapshot_table_not_all_bedrock_ids() {
        // Gap: `neoforge:any`/`not` were only pinned on the
        // registry fixture, where the universe is the whole
        // caller table. On the Bedrock snapshot the universe
        // is only `BEDROCK_BIOME_NAMES` (the overworld subset):
        // an omitted variant id such as 39 is silently a
        // non-member of both `any` and `not plains`, even
        // though it is a real Bedrock biome that is not
        // plains. Pin that boundary so the tag lane decides
        // deliberately (full-table snapshot vs explicit
        // extras) before wiring vanilla holder sets that use
        // `any`/`not` through this snapshot, instead of
        // inheriting the subset universe by accident. An
        // explicit extra pair does join the universe.
        let bedrock = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        let table: BTreeSet<i32> = crate::biome_params::BEDROCK_BIOME_NAMES
            .iter()
            .map(|(id, _)| *id)
            .collect();
        assert!(!table.contains(&39));
        // Guard the exact-set pin below against vacuity: the
        // complement is only meaningful if plains (1) is in
        // the universe to be removed and desert (2) remains.
        assert!(table.contains(&1) && table.contains(&2));
        assert_eq!(
            *bedrock
                .resolve_bedrock_ids(r#"{"type":"neoforge:any"}"#)
                .unwrap(),
            table
        );
        let not_plains = bedrock
            .bedrock_set(r#"{"type":"neoforge:not","value":"minecraft:plains"}"#)
            .unwrap();
        // Exact complement, not spot checks: a `not` that
        // dropped every other member (or kept only desert)
        // would pass contains(2)/!contains(1) alone.
        let expected_not_plains: BTreeSet<i32> =
            table.iter().copied().filter(|id| *id != 1).collect();
        assert_eq!(
            not_plains.iter().collect::<BTreeSet<i32>>(),
            expected_not_plains
        );
        assert!(!not_plains.contains(39));
        assert!(!bedrock
            .contains_bedrock(r#"{"type":"neoforge:any"}"#, 39)
            .unwrap());
        let with_extra = BiomePredicate::from_bedrock_names_with_extra(
            &[(39, "badlands_plateau")],
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(with_extra
            .contains_bedrock(r#"{"type":"neoforge:any"}"#, 39)
            .unwrap());
        assert!(with_extra
            .contains_bedrock(
                r#"{"type":"neoforge:not","value":"minecraft:plains"}"#,
                39
            )
            .unwrap());
    }

    #[test]
    fn contains_bedrock_extreme_ids_never_wrap_and_still_validate_json() {
        // Gap: negative ids were only documented ("simply not
        // members"), never pinned at the extremes. A refactor
        // casting `biome as u32` would wrap i32::MIN to a huge
        // registry id, and an early `biome < 0 -> false` return
        // before resolving would let malformed/unknown holder
        // sets pass silently for exactly the corrupt ids a
        // caller most needs flagged. Extremes are non-members
        // for a valid set, and still errors for a bad one.
        let bedrock = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        for biome in [i32::MIN, -1, i32::MAX] {
            assert!(
                !bedrock.contains_bedrock(r#""minecraft:plains""#, biome).unwrap(),
                "{biome}"
            );
            assert!(bedrock.contains_bedrock("not json", biome).is_err(), "{biome}");
            assert!(
                bedrock.contains_bedrock(r#""minecraft:no_such_biome""#, biome).is_err(),
                "{biome}"
            );
        }
        assert!(bedrock.contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
    }

    #[test]
    fn preexpanded_tag_keys_and_members_canonicalise_like_names() {
        // Gap: pre-expanded tags were only pinned in canonical
        // spelling (`minecraft:is_dry` -> `minecraft:desert`).
        // The vendored constructor canonicalises tag keys and
        // members through the same `identifier` as biome names,
        // so a bare key/member must bind the canonical tag; a
        // wrapper that stored either verbatim would leave
        // `#minecraft:is_dry` unbound (or its member unknown)
        // for exactly the spelling a hand-written bundle uses.
        // A foreign-namespace key stays a distinct tag, and a
        // bound-but-empty tag resolves empty instead of
        // erroring like an unbound one.
        let tags = BTreeMap::from([
            (
                "is_dry".into(),
                vec!["desert".into(), "minecraft:desert".into(), ":desert".into()],
            ),
            ("example:is_wet".into(), vec!["ocean".into()]),
            ("is_empty".into(), Vec::new()),
        ]);
        let bedrock = BiomePredicate::from_bedrock_names(&tags).unwrap();
        for json in [
            r##""#is_dry""##,
            r##""#minecraft:is_dry""##,
            r##""#:is_dry""##,
        ] {
            assert_eq!(
                *bedrock.resolve_bedrock_ids(json).unwrap(),
                BTreeSet::from([2]),
                "{json}"
            );
        }
        assert!(bedrock.contains_bedrock(r##""#is_dry""##, 2).unwrap());
        assert!(!bedrock.contains_bedrock(r##""#is_dry""##, 1).unwrap());
        // Foreign namespace is not folded into minecraft:.
        assert_eq!(
            *bedrock.resolve_bedrock_ids(r##""#example:is_wet""##).unwrap(),
            BTreeSet::from([0])
        );
        assert!(bedrock
            .resolve_bedrock_ids(r##""#minecraft:is_wet""##)
            .is_err());
        // Bound-but-empty is a real empty set, not unknown-tag.
        assert!(bedrock
            .bedrock_set(r##""#minecraft:is_empty""##)
            .unwrap()
            .is_empty());
        assert!(!bedrock.contains_bedrock(r##""#is_empty""##, 2).unwrap());
    }

    #[test]
    fn duplicate_canonical_names_ids_and_preexpanded_tags_are_errors() {
        // Gap: canonicalisation was pinned only for a single
        // spelling binding the canonical name/tag. Two
        // spellings of one canonical biome/tag in the same
        // pre-expanded map must be a construction error, not
        // a silent merge or last-wins override (the tag-JSON
        // constructors merge layers deliberately; the
        // pre-expanded form must not) — even when the
        // duplicate tag's membership is identical, so an
        // idempotent-merge refactor cannot pass. Duplicate
        // BiomeIds under distinct names are likewise errors,
        // since resolved sets could not tell the biomes apart.
        let duplicate_names = BTreeMap::from([
            ("plains".into(), BiomeId(0)),
            ("minecraft:plains".into(), BiomeId(1)),
        ]);
        assert!(BiomePredicate::new(&duplicate_names, &BTreeMap::new()).is_err());
        let duplicate_ids = BTreeMap::from([
            ("plains".into(), BiomeId(0)),
            ("desert".into(), BiomeId(0)),
        ]);
        assert!(BiomePredicate::new(&duplicate_ids, &BTreeMap::new()).is_err());
        let names = BTreeMap::from([("minecraft:desert".into(), BiomeId(2))]);
        for duplicate_tags in [
            BTreeMap::from([
                ("is_dry".into(), vec!["desert".into()]),
                ("minecraft:is_dry".into(), vec!["minecraft:desert".into()]),
            ]),
            BTreeMap::from([
                (":is_dry".into(), vec!["desert".into()]),
                ("is_dry".into(), vec!["desert".into()]),
            ]),
        ] {
            assert!(
                BiomePredicate::new(&names, &duplicate_tags).is_err(),
                "{duplicate_tags:?}"
            );
            assert!(
                BiomePredicate::from_bedrock_names(&duplicate_tags).is_err(),
                "{duplicate_tags:?}"
            );
        }
        // A single spelling of the same tag still binds.
        let single = BTreeMap::from([("is_dry".into(), vec!["desert".into()])]);
        assert!(BiomePredicate::from_bedrock_names(&single).is_ok());
    }

    #[test]
    fn debug_names_snapshot_and_extreme_ids_still_validate_holder_set() {
        // Gap: the hand-written Debug impl (snapshot only,
        // bindings hidden) was unpinned, and extreme-id
        // membership was only checked against a valid holder
        // set. A short-circuit that answered `false` for an
        // out-of-range id before resolving would silently
        // accept an unbound `#tag` / malformed JSON exactly
        // when the caller most needs the error.
        let bedrock = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        let bedrock_debug = format!("{bedrock:?}");
        assert!(bedrock_debug.contains("BiomePredicate"), "{bedrock_debug}");
        assert!(bedrock_debug.contains("Bedrock"), "{bedrock_debug}");
        assert!(bedrock.is_bedrock_snapshot());
        for biome in [i32::MIN, -1, i32::MAX] {
            assert!(bedrock.contains_bedrock(r##""#minecraft:is_ocean""##, biome).is_err());
            assert!(bedrock.contains_bedrock("not json", biome).is_err());
        }
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let registry = BiomePredicate::new(&names, &BTreeMap::new()).unwrap();
        let registry_debug = format!("{registry:?}");
        assert!(registry_debug.contains("Registry"), "{registry_debug}");
        assert!(!registry.is_bedrock_snapshot());
        assert!(!registry
            .contains(r#""minecraft:plains""#, BiomeId(u32::MAX))
            .unwrap());
        assert!(registry.contains("not json", BiomeId(u32::MAX)).is_err());
        assert!(registry
            .contains(r##""#minecraft:is_ocean""##, BiomeId(u32::MAX))
            .is_err());
    }

    #[test]
    fn bedrock_set_empty_clone_sharing_and_extreme_ids() {
        // Gap: `is_empty`'s true branch, clone Arc-sharing and
        // value-vs-identity equality were unpinned, and a valid
        // empty holder list must not be confused with the
        // unknown-tag error path.
        let bedrock = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        let empty = bedrock.bedrock_set("[]").unwrap();
        assert_eq!(empty.len(), 0);
        assert!(empty.is_empty());
        assert_eq!(empty.iter().count(), 0);
        assert!(!empty.contains(1));
        assert!(!bedrock.contains_bedrock("[]", 1).unwrap());
        // Duplicates collapse and iteration is sorted Bedrock
        // id order, not holder-list order (desert=2, plains=1).
        let set = bedrock
            .bedrock_set(r#"["minecraft:desert","minecraft:plains","minecraft:desert"]"#)
            .unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![1, 2]);
        // Clone shares the cached Arc; an independently
        // resolved equal set is `==` by value, not identity.
        assert!(Arc::ptr_eq(set.as_set(), set.clone().as_set()));
        let again = bedrock
            .bedrock_set(r#"["minecraft:plains","minecraft:desert"]"#)
            .unwrap();
        assert_eq!(set, again);
        assert!(!Arc::ptr_eq(set.as_set(), again.as_set()));
        // Extreme ids are plain non-members on both the
        // negative-refusal and u32-conversion paths.
        for biome in [i32::MIN, i32::MAX] {
            assert!(!bedrock
                .contains_bedrock(r#""minecraft:plains""#, biome)
                .unwrap());
            assert!(!set.contains(biome));
        }
    }
}

/// `BEDROCK_BIOME_NAMES` (plus `extra`) as a bindings name
/// map: the one construction for both. Duplicate names and
/// duplicate ids are both rejected here (the map insert
/// would otherwise hide one of each).
fn bedrock_names_with_extra(
    extra: &[(i32, &str)],
) -> Result<BTreeMap<String, BiomeId>, DecodeError> {
    let mut names = BTreeMap::new();
    let mut ids = BTreeSet::new();
    // The one insert/conflict gate for base and extra pairs:
    // both sides are checked before either is inserted, so a
    // conflict never leaves a half-inserted pair behind.
    let mut insert_pair = |id: i32,
                           name: &str,
                           conflict: &'static str|
     -> Result<(), DecodeError> {
        let id = u32::try_from(id)
            .map_err(|_| DecodeError::Field("negative Bedrock biome id"))?;
        let key = format!("minecraft:{name}");
        if names.contains_key(&key) || ids.contains(&id) {
            return Err(DecodeError::Field(conflict));
        }
        names.insert(key, BiomeId(id));
        ids.insert(id);
        Ok(())
    };
    for (id, name) in crate::biome_params::BEDROCK_BIOME_NAMES {
        insert_pair(*id, name, "duplicate Bedrock biome name")?;
    }
    for (id, name) in extra {
        // Vanilla shape, not just charset: letter-led, single
        // underscores between segments. `_x`, `x_`, `x__y` and
        // digit-led spellings are never registry names; the
        // charset-only gate let them fall through to the
        // pairing error, misreporting a malformed name as a
        // wrong id pairing.
        let plain = name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && !name.ends_with('_')
            && !name.contains("__")
            && name.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
            });
        if !plain {
            return Err(DecodeError::Field("extra Bedrock biome name not plain"));
        }
        // The overworld subset above cannot catch a wrong
        // pairing for a variant/nether/End name it omits
        // (e.g. `(39, "jungle_hills")`, `(999, "nether_wastes")`
        // would silently mint a false id<->name mapping).
        // Extra pairs must match the one full table exactly;
        // a genuinely new Bedrock biome lands there first.
        // That table carries shipped Bedrock identifiers
        // (39 `mesa_plateau`), while this predicate's base
        // table and documented extras use the Java-name
        // vocabulary (39 `badlands_plateau`), so resolve
        // through the single owner covering both
        // vocabularies instead of the identifier table
        // alone, which rejected the documented extra.
        if crate::biome_params::bedrock_biome_id_for_name(name) != Some(*id) {
            return Err(DecodeError::Field(
                "extra Bedrock biome name/id not in full table",
            ));
        }
        insert_pair(
            *id,
            name,
            "extra Bedrock biome name/id conflicts with table",
        )?;
    }
    Ok(names)
}

#[cfg(all(test, feature = "g1-tests"))]
mod extra_bedrock_name_table_tests {
    use super::*;

    #[test]
    fn extra_pairs_must_match_full_bedrock_table() {
        // Correct omitted-variant pairs still resolve.
        for extra in [
            &[(39, "badlands_plateau")][..],
            &[(22, "jungle_hills"), (41, "deep_warm_ocean")][..],
        ] {
            assert!(
                BiomePredicate::from_bedrock_names_with_extra(
                    extra,
                    &BTreeMap::new(),
                )
                .is_ok(),
                "{extra:?}"
            );
        }
        // Wrong id for a real omitted name, real id under a
        // wrong name, and invented pairs are all rejected
        // instead of minting a false mapping.
        for extra in [
            &[(39, "jungle_hills")][..],
            &[(22, "badlands_plateau")][..],
            &[(999, "nether_wastes")][..],
            &[(39, "the_end")][..],
            &[(999, "invented_biome")][..],
        ] {
            assert!(
                BiomePredicate::from_bedrock_names_with_extra(
                    extra,
                    &BTreeMap::new(),
                )
                .is_err(),
                "{extra:?}"
            );
        }
    }

    #[test]
    fn exact_duplicate_extras_are_conflicts_not_idempotent() {
        // Documented contract: any extra name/id conflicting
        // with the table or another extra is an error, never a
        // silent override. The wrong-pair cases above do not
        // pin the exact-duplicate paths: an extra repeating a
        // base-table pair verbatim (plains = 1, already in
        // BEDROCK_BIOME_NAMES) and the same omitted pair listed
        // twice must both fail, not be absorbed idempotently.
        for extra in [
            &[(1, "plains")][..],
            &[(39, "badlands_plateau"), (39, "badlands_plateau")][..],
        ] {
            assert!(
                BiomePredicate::from_bedrock_names_with_extra(
                    extra,
                    &BTreeMap::new(),
                )
                .is_err(),
                "{extra:?}"
            );
        }
    }

    #[test]
    fn extra_pairs_actually_resolve_and_only_those() {
        // Gap: the ok cases above only assert construction
        // succeeds. An extra that was validated but silently
        // dropped before insertion would still pass, while
        // every holder set naming that biome failed later;
        // conversely, one extra must not make other omitted
        // names resolvable as a side effect.
        let plain = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        assert!(plain.bedrock_set(r#""minecraft:badlands_plateau""#).is_err());

        let with_plateau = BiomePredicate::from_bedrock_names_with_extra(
            &[(39, "badlands_plateau")],
            &BTreeMap::new(),
        )
        .unwrap();
        let set = with_plateau
            .bedrock_set(r#""minecraft:badlands_plateau""#)
            .unwrap();
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![39]);
        assert!(set.contains(39));
        assert!(!set.contains(38));
        // Only the listed extra was added: another omitted
        // variant stays unresolvable on this predicate.
        assert!(with_plateau
            .bedrock_set(r#""minecraft:jungle_hills""#)
            .is_err());

        let with_both = BiomePredicate::from_bedrock_names_with_extra(
            &[(22, "jungle_hills"), (41, "deep_warm_ocean")],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            with_both
                .bedrock_set(r#"["minecraft:deep_warm_ocean","minecraft:jungle_hills"]"#)
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            vec![22, 41]
        );

        // Duplicate extras report the conflict gate, not the
        // plain-name or full-table pairing gates: both pairs
        // below are plain and correctly paired, so only the
        // conflict check can reject them.
        for extra in [
            &[(1, "plains")][..],
            &[(39, "badlands_plateau"), (39, "badlands_plateau")][..],
        ] {
            let message = BiomePredicate::from_bedrock_names_with_extra(
                extra,
                &BTreeMap::new(),
            )
            .unwrap_err()
            .to_string();
            assert!(
                message.contains("conflicts with table"),
                "{extra:?}: {message}"
            );
        }
    }

    #[test]
    fn non_plain_extra_names_fail_the_plain_gate_not_the_table() {
        // The plain-name gate (vanilla shape: letter-led,
        // single underscores between segments) runs before
        // the full-table pairing
        // check, so a namespaced/upper-case/padded spelling
        // of a real omitted biome must report the plain
        // gate — if that gate were dropped, the table check
        // would still reject these, but with the pairing
        // message, and a future table entry spelled this
        // way would mint a name the bindings canonicalise
        // differently. Pin the message, not just is_err.
        for extra in [
            &[(39, "minecraft:badlands_plateau")][..],
            &[(39, "Badlands_Plateau")][..],
            &[(39, "badlands-plateau")][..],
            &[(39, "badlands plateau")][..],
            &[(39, "badlands_plateau ")][..],
            &[(39, "")][..],
            // A valid extra first must not let a later
            // non-plain extra slip through as partial success.
            &[(22, "jungle_hills"), (39, "Badlands_Plateau")][..],
        ] {
            let message = BiomePredicate::from_bedrock_names_with_extra(
                extra,
                &BTreeMap::new(),
            )
            .unwrap_err()
            .to_string();
            assert!(
                message.contains("extra Bedrock biome name not plain"),
                "{extra:?}: {message}"
            );
        }
        // Empty-segment / non-letter-led shapes are malformed
        // names, not wrong pairings: they must report the
        // plain gate too, not fall through to the table.
        for extra in [
            &[(39, "39badlands_plateau")][..],
            &[(39, "_badlands_plateau")][..],
            &[(39, "badlands_plateau_")][..],
            &[(39, "badlands__plateau")][..],
            &[(39, "_")][..],
        ] {
            let message = BiomePredicate::from_bedrock_names_with_extra(
                extra,
                &BTreeMap::new(),
            )
            .unwrap_err()
            .to_string();
            assert!(
                message.contains("extra Bedrock biome name not plain"),
                "{extra:?}: {message}"
            );
        }
    }

    #[test]
    fn extra_gate_reports_first_offender_in_list_order() {
        // Gap: each extra gate (plain, full-table pairing,
        // conflict) was pinned only in isolation. When
        // several extras are wrong at once, the reported
        // gate must be the first offender's, in list order —
        // a refactor that validated all names before all
        // pairings (or vice versa) would send the integrator
        // to fix the wrong entry first and still pass the
        // single-offender pins above.
        for (extra, gate) in [
            // Conflict first, non-plain second.
            (
                &[(1, "plains"), (39, "Badlands_Plateau")][..],
                "conflicts with table",
            ),
            // Non-plain first, conflict second.
            (
                &[(39, "Badlands_Plateau"), (1, "plains")][..],
                "extra Bedrock biome name not plain",
            ),
            // Wrong pairing first, conflict second.
            (
                &[(39, "jungle_hills"), (1, "plains")][..],
                "not in full table",
            ),
            // Conflict first, wrong pairing second.
            (
                &[(1, "plains"), (39, "jungle_hills")][..],
                "conflicts with table",
            ),
            // A valid extra first does not mask the offender
            // after it, whichever gate that offender trips.
            (
                &[(22, "jungle_hills"), (39, "jungle_hills")][..],
                "not in full table",
            ),
            // Negative ids never reach the negative-id check:
            // no such pair exists in the full table, so the
            // pairing gate reports them (even for a real
            // omitted name under its negated id).
            (
                &[(-39, "badlands_plateau")][..],
                "not in full table",
            ),
            (&[(-1, "plains")][..], "not in full table"),
        ] {
            let message = BiomePredicate::from_bedrock_names_with_extra(
                extra,
                &BTreeMap::new(),
            )
            .unwrap_err()
            .to_string();
            assert!(message.contains(gate), "{extra:?}: {message}");
        }
    }

    #[test]
    fn extra_names_resolve_inside_caller_tag_bindings() {
        // Gap: extras were pinned only through holder-set
        // JSON on an empty tag map. The documented purpose
        // is a gate/tag covering a variant id, so the extra
        // name must also be visible to caller tag bindings
        // at construction (which resolve eagerly): the same
        // tag naming badlands_plateau must fail without the
        // extra and resolve to exactly {37, 39} with it —
        // an extra inserted only into a holder-set side
        // table would pass every pin above and still break
        // the tag lane.
        let tags = BTreeMap::from([(
            "minecraft:is_badlands".into(),
            vec![
                "minecraft:badlands".into(),
                "minecraft:badlands_plateau".into(),
            ],
        )]);
        assert!(BiomePredicate::from_bedrock_names(&tags).is_err());
        let predicate = BiomePredicate::from_bedrock_names_with_extra(
            &[(39, "badlands_plateau")],
            &tags,
        )
        .unwrap();
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:is_badlands""##)
                .unwrap(),
            BTreeSet::from([37, 39])
        );
        assert!(predicate
            .contains_bedrock(r##""#minecraft:is_badlands""##, 39)
            .unwrap());
        assert!(!predicate
            .contains_bedrock(r##""#minecraft:is_badlands""##, 38)
            .unwrap());
    }

    #[test]
    fn extra_names_canonicalise_like_base_names_in_caller_tags() {
        // Gap: the extra was pinned in caller tags only under
        // its namespaced spelling, queried namespaced. Base
        // names canonicalise bare / `:`-led inside tag values
        // and bare / `:`-led tag queries (pinned above); an
        // extra inserted under a non-canonical key would pass
        // the namespaced pin yet break a caller tag written
        // bare, exactly the spelling pre-expanded tag maps
        // use. Every spelling must resolve to the same set.
        for spelling in [
            "badlands_plateau",
            ":badlands_plateau",
            "minecraft:badlands_plateau",
        ] {
            let tags = BTreeMap::from([(
                "is_badlands".into(),
                vec!["badlands".into(), spelling.into()],
            )]);
            let predicate = BiomePredicate::from_bedrock_names_with_extra(
                &[(39, "badlands_plateau")],
                &tags,
            )
            .unwrap();
            for json in [
                r##""#is_badlands""##,
                r##""#minecraft:is_badlands""##,
                r##""#:is_badlands""##,
            ] {
                assert_eq!(
                    *predicate.resolve_bedrock_ids(json).unwrap(),
                    BTreeSet::from([37, 39]),
                    "{spelling} {json}"
                );
            }
        }
    }
}

/// Mountain ore gate (emerald/infested stone) membership:
/// the union of [`VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS`]
/// (vanilla Bedrock `#minecraft:mountains`, 7) and
/// [`MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS`] (the +3
/// windswept trio), both single-owner consts in the
/// tag-inventory section below -- no second 10-id literal
/// here or in tests. Direct Bedrock ids, no stringly
/// holder-set JSON, no name lookup, no fallible step on
/// the production path. Exactly the former local
/// `mountain_ore_biomes` gate for the `mountains` ore
/// batches (`src/features.rs`: `emerald_ore`,
/// `infested_stone`), production-called via
/// [`explicit_ore_gate_allows_at`] per candidate position
/// in the `src/worldgen.rs` ore loop (Y-aware sampler, so
/// boundary chunks gate each candidate on its own biome,
/// not the chunk centre). NOT `#minecraft:is_mountain`
/// -- no tag bundle ships, mountain-sounding non-members
/// stay out (13 `snowy_mountains`, 163
/// `windswept_savanna`), and a future tag swap must union
/// the windswept extra back in or emerald/infested
/// placement silently drops from all three.

/// The one infallible construction for the explicit-id ore
/// sets below: membership is the const slice verbatim, so
/// the production (cached) paths cannot panic and the two
/// gates cannot drift in how their sets are built.
fn explicit_id_set(ids: &[i32]) -> BedrockBiomeSet {
    BedrockBiomeSet {
        ids: Arc::new(ids.iter().copied().collect()),
    }
}

/// Union of single-owner id slices (vanilla base + named
/// extra diff), same infallible construction as
/// [`explicit_id_set`]: the base/extra consts are the one
/// membership definition, never a re-listed combined
/// literal at the call site.
fn explicit_id_set_union(parts: &[&[i32]]) -> BedrockBiomeSet {
    BedrockBiomeSet {
        ids: Arc::new(
            parts
                .iter()
                .flat_map(|part| part.iter().copied())
                .collect(),
        ),
    }
}

/// Mountain set in the fallible shape the other explicit
/// sets expose. Always `Ok` — kept only so callers and
/// tests share one signature; no resolution happens here.
/// Construction is [`explicit_id_set_union`] alone (no
/// per-gate wrapper), so the cached production path
/// cannot panic.
pub(crate) fn explicit_mountain_ore_set() -> Result<BedrockBiomeSet, DecodeError> {
    Ok(explicit_id_set_union(&[
        VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS,
        MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS,
    ]))
}

/// Bedrock-only `badlands_plateau` biome id, named so its
/// inclusion in [`EXPLICIT_BADLANDS_ORE_BIOME_IDS`] below --
/// and any future tag-lane union back in -- is a deliberate,
/// greppable decision, never a bare magic 39 that swapping
/// in the vanilla `#minecraft:is_badlands` tag (which has
/// no plateau biome to name, resolving to {37, 38, 165})
/// can drop unnoticed. Handling pinned explicitly: plateau
/// 39 IS a badlands member at every explicit entry point
/// (ore gate, cached surface set,
/// `explicit_badlands_biome_contains`)
/// despite having no current producer; removing it requires
/// updating this const's uses and the pin test
/// `badlands_explicit_set_keeps_plateau_39_that_future_tag_set_drops`
/// in the same change.
pub(crate) const BADLANDS_PLATEAU_BIOME_ID: i32 = 39;

/// Badlands ore gate (extra gold) membership, as Bedrock
/// biome ids directly — like
/// the mountain ore ids above, no stringly
/// holder-set JSON, no name lookup, and no fallible step
/// (hence no `expect`/panic) on the production path.
/// Exact former `BADLAND_BIOMES` membership (const
/// deleted): 37 `badlands`, 38 `wooded_badlands`,
/// 39 `badlands_plateau`, 165 `eroded_badlands`; the
/// membership tests re-check those pairs independently.
/// The plateau id is Bedrock-only and absent from
/// `BEDROCK_BIOME_NAMES` (the overworld-producible subset;
/// the full `BEDROCK_DEFINITION_BIOMES` table does carry
/// its name), which the direct-id form sidesteps.
/// Plateau 39 currently has NO producer (grep-verified
/// 2026-12-16: `biome_params`' badlands/plateau pickers emit
/// only 37/38/165), so its membership changes no generated
/// output today; it is kept anyway for former-const parity
/// and so a future producer — or a foreign/imported biome
/// id 39 reaching a gate — still gets badlands treatment
/// instead of silently falling out. Do not delete it as
/// "dead" without that being a deliberate, pin-updating
/// decision. Production-called via
/// [`explicit_ore_gate_allows_at`] (ore loop, per
/// candidate position),
/// [`explicit_badlands_biome_contains`] and the surface
/// rules' [`cached_explicit_ore_gate_set`]`("badlands")`.
/// NOT `#minecraft:is_badlands`: the vanilla Java-shaped tag
/// names only {badlands, wooded_badlands, eroded_badlands}
/// = {37, 38, 165} — there is no Java `badlands_plateau`
/// biome for it to name — so swapping this explicit set for
/// the resolved tag DROPS 39. That difference is pinned by
/// `badlands_explicit_set_keeps_plateau_39_that_future_tag_set_drops`;
/// the tag lane must union [`BADLANDS_PLATEAU_BIOME_ID`]
/// back in or deliberately drop
/// it (module docs, wiring step 3).
pub(crate) const EXPLICIT_BADLANDS_ORE_BIOME_IDS: &[i32] =
    &[37, 38, BADLANDS_PLATEAU_BIOME_ID, 165];

/// Badlands set in the fallible shape the other explicit
/// sets expose. Always `Ok` — kept only so callers and
/// tests share one signature; no resolution happens here.
/// Construction is [`explicit_id_set`] alone (no per-gate
/// wrapper), so the cached production path cannot panic.
pub(crate) fn explicit_badlands_ore_set() -> Result<BedrockBiomeSet, DecodeError> {
    Ok(explicit_id_set(EXPLICIT_BADLANDS_ORE_BIOME_IDS))
}


/// Remaining explicit structure biome sets, as Bedrock ids
/// directly -- like the trail-ruins / mountain / badlands
/// id consts, no stringly holder-set JSON, no name lookup,
/// and no fallible step on the production path. Each const
/// is the single owner of its structure's membership:
/// [`resolve_structure_biome_set`] answers from these slices
/// (plus the trail-ruins base+extra union), and no holder
/// literal re-lists any of them (the former worldgen
/// `swamp_pair` holder duplicate is deleted; waterlily
/// reads the witch-hut const, its sole owner). The
/// exact-membership pin test
/// (`explicit_structure_sets_pin_exact_predicate_membership`)
/// re-lists every set independently, so editing a const
/// without updating the pin fails there. NOT vanilla
/// `#minecraft:has_structure/...` tag resolutions -- no tag
/// bundle ships, `CURRENT.is_live()` stays false; when data
/// lands each set is replaced by its real tag deliberately,
/// diff-checked against these ids. Variant ids absent from
/// `BEDROCK_BIOME_NAMES` (`desert_hills`=17,
/// `jungle_hills`=22, `deep_warm_ocean`=41) are plain
/// members here; the direct-id form needs no name-table
/// extras to name them.
///
/// `village`: plains, desert, taiga, snowy_plains,
/// snowy_taiga, savanna, savanna_plateau,
/// sunflower_plains, meadow. Bedrock-only member:
/// snowy_taiga (30) generates taiga-style villages in
/// Bedrock, unlike the Java has_structure tags
/// (village_taiga = taiga only); omitting it made villages
/// impossible in snowy taiga.
pub(crate) const EXPLICIT_VILLAGE_STRUCTURE_BIOME_IDS: &[i32] =
    &[1, 2, 5, 12, 30, 35, 36, 129, 186];

/// `desert_temple`: desert only.
pub(crate) const EXPLICIT_DESERT_TEMPLE_STRUCTURE_BIOME_IDS: &[i32] =
    &[2];

/// `jungle_temple`: jungle, jungle_hills, sparse_jungle,
/// bamboo_jungle.
pub(crate) const EXPLICIT_JUNGLE_TEMPLE_STRUCTURE_BIOME_IDS: &[i32] =
    &[21, 22, 23, 48];

/// `pillager_outpost`: plains, desert, windswept_hills,
/// taiga, snowy_plains, windswept_gravelly_hills,
/// snowy_taiga, windswept_forest, savanna,
/// savanna_plateau, sunflower_plains, windswept_savanna,
/// snowy_slopes, grove, meadow, stony_peaks. Snowy taiga
/// (30) is a Bedrock member as for villages; both
/// windswept ids 3 (`windswept_hills`) and 131
/// (`windswept_gravelly_hills`, Bedrock
/// `extreme_hills_mutated`; 20 is `extreme_hills_edge`,
/// no Java counterpart, never gravelly hills) are
/// members.
pub(crate) const EXPLICIT_PILLAGER_OUTPOST_STRUCTURE_BIOME_IDS: &[i32] =
    &[1, 2, 3, 5, 12, 30, 34, 35, 36, 129, 131, 163, 184, 185, 186, 189];

/// `woodland_mansion`: dark_forest, pale_garden.
pub(crate) const EXPLICIT_WOODLAND_MANSION_STRUCTURE_BIOME_IDS: &[i32] =
    &[29, 193];

/// `ocean_monument`: deep_ocean, deep_warm_ocean,
/// deep_lukewarm_ocean, deep_cold_ocean,
/// deep_frozen_ocean.
pub(crate) const EXPLICIT_OCEAN_MONUMENT_STRUCTURE_BIOME_IDS: &[i32] =
    &[24, 41, 43, 45, 47];

/// `ocean_ruin`: ocean, deep_ocean, warm_ocean,
/// deep_warm_ocean, lukewarm_ocean,
/// deep_lukewarm_ocean, cold_ocean, deep_cold_ocean,
/// frozen_ocean, deep_frozen_ocean.
pub(crate) const EXPLICIT_OCEAN_RUIN_STRUCTURE_BIOME_IDS: &[i32] =
    &[0, 24, 40, 41, 42, 43, 44, 45, 46, 47];

/// `shipwreck`: ocean, beach, deep_ocean, snowy_beach,
/// warm_ocean, lukewarm_ocean, cold_ocean, frozen_ocean.
pub(crate) const EXPLICIT_SHIPWRECK_STRUCTURE_BIOME_IDS: &[i32] =
    &[0, 16, 24, 26, 40, 42, 44, 46];

/// `igloo`: snowy_plains, snowy_taiga, ice_spikes,
/// snowy_slopes.
pub(crate) const EXPLICIT_IGLOO_STRUCTURE_BIOME_IDS: &[i32] =
    &[12, 30, 140, 184];

/// `witch_hut`: swamp, mangrove_swamp.
pub(crate) const EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS: &[i32] =
    &[6, 191];

// Compile-time witch-hut pin: exactly swamp=6 then
// mangrove_swamp=191, in that order, no extra member
// (mutated swamp=134 included) -- drift fails the build,
// not only the dedicated tests below.
const _: () = assert!(
    EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS.len() == 2
        && EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS[0] == 6
        && EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS[1] == 191
);

/// `fossil`: desert, swamp, desert_hills.
/// mangrove_swamp is NOT a member (that was a false
/// positive); desert_hills was the false negative.
pub(crate) const EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS: &[i32] =
    &[2, 6, 17];

/// `buried_treasure`: ocean, beach, deep_ocean,
/// snowy_beach, warm_ocean, deep_warm_ocean,
/// lukewarm_ocean, deep_lukewarm_ocean, cold_ocean,
/// deep_cold_ocean, frozen_ocean, deep_frozen_ocean.
pub(crate) const EXPLICIT_BURIED_TREASURE_STRUCTURE_BIOME_IDS: &[i32] =
    &[0, 16, 24, 26, 40, 41, 42, 43, 44, 45, 46, 47];

/// Structure biome gate as a pre-resolved Bedrock set: the
/// exact explicit membership for each biome-gated structure
/// name (the local biome arms in `src/structures.rs` are
/// deleted; this file is the one definition), answered from
/// the `EXPLICIT_*_STRUCTURE_BIOME_IDS` consts above --
/// except `trail_ruins`, the direct-id union of
/// [`VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS`] +
/// [`TRAIL_RUINS_EXTRA_BIOME_IDS`] (tag-inventory
/// section), so its +4 diff has one owner. This is the
/// structure counterpart of [`explicit_mountain_ore_set`]:
/// NOT a vanilla `#minecraft:has_structure/...` tag claim
/// -- no tag bundle ships in-repo, so membership is pinned
/// as explicit ids and must be replaced by the real tags
/// when data lands (`CURRENT.is_live()` stays false).
/// These sets are biome membership only: the strict height
/// gates are applied by [`explicit_structure_predicate`],
/// not at the call site (`village` height `> 61`,
/// `pillager_outpost` height `> 63`, `ruined_portal`
/// height `> 59`; a height exactly at the threshold
/// fails). Returns `None` for arms with no biome
/// membership to resolve (`ruined_portal` height-only,
/// `ancient_city` deep_dark-only / `mineshaft` overworld-only here,
/// `trial_chambers` is `biome != deep_dark`, a negation
/// over ids outside this snapshot, not a holder set) and
/// for unknown names (which
/// [`explicit_structure_predicate`] answers `false`).
/// Wiring DONE:
/// `structure_predicate` delegates (position + sampler) to
/// [`explicit_structure_predicate_at`], which answers via
/// [`explicit_structure_predicate`] from the cached form
/// of these sets; the local biome arms are deleted (one
/// definition).
pub(crate) fn explicit_structure_biome_set(
    name: &str,
) -> Option<Result<BedrockBiomeSet, DecodeError>> {
    resolve_structure_biome_set(name)
}

/// [`explicit_structure_biome_set`] from the single-owner
/// id consts: every listed structure answers `Some(Ok(..))`
/// infallibly (the fallible shape is kept only so callers
/// and tests share one signature, as with the ore sets);
/// unknown and no-biome-membership names return `None`.
/// `trail_ruins` answers from its direct-id base+extra
/// union, identically on the fresh and cached paths.
fn resolve_structure_biome_set(
    name: &str,
) -> Option<Result<BedrockBiomeSet, DecodeError>> {
    if name == "trail_ruins" {
        return Some(Ok(explicit_id_set_union(&[
            VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS,
            TRAIL_RUINS_EXTRA_BIOME_IDS,
        ])));
    }
    let ids: &[i32] = match name {
        "village" => EXPLICIT_VILLAGE_STRUCTURE_BIOME_IDS,
        "desert_temple" => EXPLICIT_DESERT_TEMPLE_STRUCTURE_BIOME_IDS,
        "jungle_temple" => EXPLICIT_JUNGLE_TEMPLE_STRUCTURE_BIOME_IDS,
        "pillager_outpost" => {
            EXPLICIT_PILLAGER_OUTPOST_STRUCTURE_BIOME_IDS
        }
        "woodland_mansion" => {
            EXPLICIT_WOODLAND_MANSION_STRUCTURE_BIOME_IDS
        }
        "ocean_monument" => EXPLICIT_OCEAN_MONUMENT_STRUCTURE_BIOME_IDS,
        "ocean_ruin" => EXPLICIT_OCEAN_RUIN_STRUCTURE_BIOME_IDS,
        "shipwreck" => EXPLICIT_SHIPWRECK_STRUCTURE_BIOME_IDS,
        "igloo" => EXPLICIT_IGLOO_STRUCTURE_BIOME_IDS,
        "witch_hut" => EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS,
        "fossil" => EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS,
        "buried_treasure" => {
            EXPLICIT_BURIED_TREASURE_STRUCTURE_BIOME_IDS
        }
        _ => return None,
    };
    Some(Ok(explicit_id_set(ids)))
}

#[cfg(all(test, feature = "g1-tests"))]
mod structure_biome_id_constant_tests {
    use super::{
        explicit_structure_biome_set, resolve_structure_biome_set,
        EXPLICIT_BURIED_TREASURE_STRUCTURE_BIOME_IDS,
        EXPLICIT_DESERT_TEMPLE_STRUCTURE_BIOME_IDS,
        EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS,
        EXPLICIT_IGLOO_STRUCTURE_BIOME_IDS,
        EXPLICIT_JUNGLE_TEMPLE_STRUCTURE_BIOME_IDS,
        EXPLICIT_OCEAN_MONUMENT_STRUCTURE_BIOME_IDS,
        EXPLICIT_OCEAN_RUIN_STRUCTURE_BIOME_IDS,
        EXPLICIT_PILLAGER_OUTPOST_STRUCTURE_BIOME_IDS,
        EXPLICIT_SHIPWRECK_STRUCTURE_BIOME_IDS,
        EXPLICIT_STRUCTURE_BIOME_NAMES,
        EXPLICIT_VILLAGE_STRUCTURE_BIOME_IDS,
        EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS,
        EXPLICIT_WOODLAND_MANSION_STRUCTURE_BIOME_IDS,
        TRAIL_RUINS_EXTRA_BIOME_IDS,
        VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS,
    };

    #[test]
    fn id_consts_are_sorted_deduped_and_resolve_listed_names() {
        // Shape only -- exact membership stays pinned
        // independently by
        // `explicit_structure_sets_pin_exact_predicate_membership`,
        // never by re-reading these consts. Sorted/deduped
        // keeps a drive-by duplicate or reorder visible, and
        // every listed name must resolve through the consts
        // (or the trail-ruins union) while no-biome arms and
        // unknown names stay `None`, never an error or a set.
        for ids in [
            EXPLICIT_VILLAGE_STRUCTURE_BIOME_IDS,
            EXPLICIT_DESERT_TEMPLE_STRUCTURE_BIOME_IDS,
            EXPLICIT_JUNGLE_TEMPLE_STRUCTURE_BIOME_IDS,
            EXPLICIT_PILLAGER_OUTPOST_STRUCTURE_BIOME_IDS,
            EXPLICIT_WOODLAND_MANSION_STRUCTURE_BIOME_IDS,
            EXPLICIT_OCEAN_MONUMENT_STRUCTURE_BIOME_IDS,
            EXPLICIT_OCEAN_RUIN_STRUCTURE_BIOME_IDS,
            EXPLICIT_SHIPWRECK_STRUCTURE_BIOME_IDS,
            EXPLICIT_IGLOO_STRUCTURE_BIOME_IDS,
            EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS,
            EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS,
            EXPLICIT_BURIED_TREASURE_STRUCTURE_BIOME_IDS,
        ] {
            assert!(!ids.is_empty());
            assert!(
                ids.windows(2).all(|pair| pair[0] < pair[1]),
                "sorted/deduped: {ids:?}"
            );
        }
        for name in EXPLICIT_STRUCTURE_BIOME_NAMES {
            assert_eq!(
                resolve_structure_biome_set(name).unwrap().unwrap(),
                explicit_structure_biome_set(name).unwrap().unwrap(),
                "{name}"
            );
        }
        for name in ["ruined_portal", "ancient_city", "trial_chambers", ""] {
            assert!(resolve_structure_biome_set(name).is_none(), "{name:?}");
        }
    }

    #[test]
    fn resolver_membership_is_identical_to_named_id_consts() {
        // Identity pin, not shape: swapping two resolver
        // arms (or pointing one at another structure's
        // const) keeps every set sorted/deduped and still
        // resolving, so the shape test above cannot see it.
        // Each name must resolve to exactly its own const,
        // and each const must be exactly the literal
        // membership -- no holder-set literal re-lists any
        // of these in production; this test is the pin.
        let cases: &[(&str, &[i32], &[i32])] = &[
            (
                "village",
                EXPLICIT_VILLAGE_STRUCTURE_BIOME_IDS,
                &[1, 2, 5, 12, 30, 35, 36, 129, 186],
            ),
            (
                "desert_temple",
                EXPLICIT_DESERT_TEMPLE_STRUCTURE_BIOME_IDS,
                &[2],
            ),
            (
                "jungle_temple",
                EXPLICIT_JUNGLE_TEMPLE_STRUCTURE_BIOME_IDS,
                &[21, 22, 23, 48],
            ),
            (
                "pillager_outpost",
                EXPLICIT_PILLAGER_OUTPOST_STRUCTURE_BIOME_IDS,
                &[1, 2, 3, 5, 12, 30, 34, 35, 36, 129, 131, 163, 184, 185, 186, 189],
            ),
            (
                "woodland_mansion",
                EXPLICIT_WOODLAND_MANSION_STRUCTURE_BIOME_IDS,
                &[29, 193],
            ),
            (
                "ocean_monument",
                EXPLICIT_OCEAN_MONUMENT_STRUCTURE_BIOME_IDS,
                &[24, 41, 43, 45, 47],
            ),
            (
                "ocean_ruin",
                EXPLICIT_OCEAN_RUIN_STRUCTURE_BIOME_IDS,
                &[0, 24, 40, 41, 42, 43, 44, 45, 46, 47],
            ),
            (
                "shipwreck",
                EXPLICIT_SHIPWRECK_STRUCTURE_BIOME_IDS,
                &[0, 16, 24, 26, 40, 42, 44, 46],
            ),
            (
                "igloo",
                EXPLICIT_IGLOO_STRUCTURE_BIOME_IDS,
                &[12, 30, 140, 184],
            ),
            (
                "witch_hut",
                EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS,
                &[6, 191],
            ),
            (
                "fossil",
                EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS,
                &[2, 6, 17],
            ),
            (
                "buried_treasure",
                EXPLICIT_BURIED_TREASURE_STRUCTURE_BIOME_IDS,
                &[0, 16, 24, 26, 40, 41, 42, 43, 44, 45, 46, 47],
            ),
        ];
        // Exactly 12 single-const structures: a dropped
        // or added case cannot pass by shrinking/growing
        // both sides of the coverage comparison below, and
        // the listed names (12 single-const + trail_ruins
        // union) are pinned exactly, in order.
        assert_eq!(cases.len(), 12, "single-const structures");
        assert_eq!(
            EXPLICIT_STRUCTURE_BIOME_NAMES,
            &[
                "village",
                "desert_temple",
                "jungle_temple",
                "pillager_outpost",
                "woodland_mansion",
                "ocean_monument",
                "ocean_ruin",
                "shipwreck",
                "igloo",
                "witch_hut",
                "trail_ruins",
                "fossil",
                "buried_treasure",
            ][..],
            "listed structure names exhaustive"
        );
        // Coverage: every listed structure except
        // `trail_ruins` (union, pinned below), in listed
        // order -- a new arm without a const pin fails.
        assert_eq!(
            cases.iter().map(|(name, _, _)| *name).collect::<Vec<_>>(),
            EXPLICIT_STRUCTURE_BIOME_NAMES
                .iter()
                .copied()
                .filter(|name| *name != "trail_ruins")
                .collect::<Vec<_>>()
        );
        for (name, const_ids, literal) in cases {
            assert_eq!(const_ids, literal, "{name} const");
            let resolved =
                resolve_structure_biome_set(name).unwrap().unwrap();
            assert_eq!(
                resolved.iter().collect::<Vec<_>>(),
                *const_ids,
                "{name} resolver == const"
            );
            assert_eq!(
                explicit_structure_biome_set(name)
                    .unwrap()
                    .unwrap()
                    .iter()
                    .collect::<Vec<_>>(),
                *literal,
                "{name} explicit == literal"
            );
            // Cached production path answers identically
            // to the same single const, not a stale copy.
            let cached =
                super::cached_explicit_structure_biome_set(name)
                    .unwrap_or_else(|| panic!("{name} cached"));
            assert_eq!(
                cached.iter().collect::<Vec<_>>(),
                *const_ids,
                "{name} cached == const"
            );
            for biome in (-1..=200).chain([i32::MIN, i32::MAX]) {
                assert_eq!(
                    resolved.contains(biome),
                    const_ids.contains(&biome),
                    "{name} biome={biome}"
                );
                assert_eq!(
                    cached.contains(biome),
                    const_ids.contains(&biome),
                    "{name} cached biome={biome}"
                );
            }
        }
        // `trail_ruins` has no single const: the resolver
        // membership is identically the base+extra union,
        // disjoint and exactly the literal set.
        assert_eq!(
            VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS,
            &[5, 21, 27, 30, 32, 160]
        );
        assert_eq!(TRAIL_RUINS_EXTRA_BIOME_IDS, &[4, 12, 48, 191]);
        let mut union: Vec<i32> = VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS
            .iter()
            .chain(TRAIL_RUINS_EXTRA_BIOME_IDS)
            .copied()
            .collect();
        union.sort_unstable();
        union.dedup();
        assert_eq!(union, vec![4, 5, 12, 21, 27, 30, 32, 48, 160, 191]);
        assert_eq!(
            resolve_structure_biome_set("trail_ruins")
                .unwrap()
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            union,
            "trail_ruins resolver == base+extra union"
        );
        // Partition pin (not just union): vanilla base
        // [5, 21, 27, 30, 32, 160] and extra
        // [4, 12, 48, 191] are each strictly sorted,
        // mutually disjoint, and 6 + 4 = 10 with no
        // dedup masking an overlap or a moved id; the
        // fresh, cached and predicate paths all answer
        // exactly that union, exhaustively.
        for ids in [
            VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS,
            TRAIL_RUINS_EXTRA_BIOME_IDS,
        ] {
            assert!(
                ids.windows(2).all(|pair| pair[0] < pair[1]),
                "trail partition sorted/deduped: {ids:?}"
            );
        }
        assert_eq!(VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS.len(), 6);
        assert_eq!(TRAIL_RUINS_EXTRA_BIOME_IDS.len(), 4);
        assert_eq!(union.len(), 6 + 4);
        for biome in VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS {
            assert!(
                !TRAIL_RUINS_EXTRA_BIOME_IDS.contains(biome),
                "trail base/extra overlap biome={biome}"
            );
        }
        // Fresh and cached are the same exact set by
        // value, with pinned identity semantics: the
        // cached path returns the one shared `&'static`
        // set on every call (pointer-identical, never a
        // per-call re-resolve), while each fresh resolve
        // is an independently allocated equal set (never
        // the cached allocation, never another fresh
        // one). A cached path resolving a different
        // (e.g. base-only) union fails value identity
        // here even if iteration order masked it above.
        let fresh =
            explicit_structure_biome_set("trail_ruins").unwrap().unwrap();
        let fresh_again =
            explicit_structure_biome_set("trail_ruins").unwrap().unwrap();
        let cached =
            super::cached_explicit_structure_biome_set("trail_ruins")
                .unwrap();
        let cached_again =
            super::cached_explicit_structure_biome_set("trail_ruins")
                .unwrap();
        assert_eq!(fresh.len(), 10, "trail_ruins fresh len");
        assert_eq!(cached.len(), 10, "trail_ruins cached len");
        assert_eq!(cached, &fresh, "trail_ruins cached == fresh");
        assert_eq!(fresh_again, fresh, "trail_ruins fresh == fresh");
        assert!(
            std::ptr::eq(cached, cached_again),
            "trail fresh/cached identity: cached is one shared set"
        );
        assert!(
            std::sync::Arc::ptr_eq(
                cached.as_set(),
                cached_again.as_set()
            ),
            "trail cached Arc identity"
        );
        assert!(
            !std::sync::Arc::ptr_eq(fresh.as_set(), cached.as_set()),
            "trail fresh is not the cached allocation"
        );
        assert!(
            !std::sync::Arc::ptr_eq(
                fresh.as_set(),
                fresh_again.as_set()
            ),
            "trail fresh resolves are independent allocations"
        );
        assert_eq!(
            fresh.iter().collect::<Vec<_>>(),
            union,
            "trail_ruins explicit == base+extra union"
        );
        assert_eq!(
            cached.iter().collect::<Vec<_>>(),
            union,
            "trail_ruins cached == base+extra union"
        );
        // Exhaustive partition classification: every biome
        // id is in base xor extra xor neither -- never both
        // (disjoint), never a third source -- and fresh,
        // cached, the predicate and the sampled
        // `predicate_at` production path all answer exactly
        // base|extra, identically the literal union, at
        // heights spanning every other arm's threshold
        // (trail_ruins has no height leg: decision `None`,
        // so no height rejects a member or rescues a
        // non-member).
        const TRAIL_UNION_LITERAL: [i32; 10] =
            [4, 5, 12, 21, 27, 30, 32, 48, 160, 191];
        assert_eq!(union, TRAIL_UNION_LITERAL);
        for biome in (-1..=200).chain([i32::MIN, i32::MAX]) {
            let in_base =
                VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS.contains(&biome);
            let in_extra =
                TRAIL_RUINS_EXTRA_BIOME_IDS.contains(&biome);
            assert!(
                !(in_base && in_extra),
                "trail base/extra both biome={biome}"
            );
            let expected = in_base || in_extra;
            assert_eq!(
                expected,
                TRAIL_UNION_LITERAL.contains(&biome),
                "trail partition biome={biome}"
            );
            assert_eq!(
                fresh.contains(biome),
                expected,
                "trail fresh biome={biome}"
            );
            assert_eq!(
                cached.contains(biome),
                expected,
                "trail cached biome={biome}"
            );
            // Exactly 10 heights: both extremes, world
            // floor, and every other arm's threshold
            // boundary (59/60, 61/62, 63/64) plus 100.
            const TRAIL_HEIGHTS: [i32; 10] =
                [i32::MIN, -64, 59, 60, 61, 62, 63, 64, 100, i32::MAX];
            for height in TRAIL_HEIGHTS {
                assert_eq!(
                    super::structure_height_decision(
                        "trail_ruins", height
                    ),
                    None,
                    "trail_ruins height={height}"
                );
                assert_eq!(
                    super::explicit_structure_predicate(
                        "trail_ruins", biome, height
                    ),
                    expected,
                    "trail_ruins biome={biome} height={height}"
                );
                // Sampler position is decoupled from
                // `height`: x/y/z are pairwise distinct
                // and y (-41) equals none of the 10
                // heights, so handing the sampler
                // `height` as y, or any axis swap, fails
                // here (the old y == height call could
                // not tell them apart). Exactly one
                // sample per candidate, too.
                let samples = std::cell::Cell::new(0);
                assert_ne!(-41, height);
                assert_eq!(
                    super::explicit_structure_predicate_at(
                        "trail_ruins",
                        17,
                        -41,
                        -29,
                        height,
                        |x, y, z| {
                            samples.set(samples.get() + 1);
                            assert_eq!((x, y, z), (17, -41, -29));
                            biome
                        }
                    ),
                    expected,
                    "trail_ruins at biome={biome} height={height}"
                );
                assert_eq!(
                    samples.get(),
                    1,
                    "trail_ruins samples biome={biome} height={height}"
                );
            }
        }
        // Sampler position at the extremes: the sweep
        // above samples one ordinary position, so an
        // axis transform that only bites at the edges
        // (offset/negate/abs/clamp on one axis, or
        // handing the sampler `height` for an axis)
        // would pass it. Exactly 4 positions, every
        // axis pairwise distinct and none equal to
        // `height` (777), covering MIN/MAX on each
        // axis: the sampler must receive the exact
        // (x, y, z) once, and its returned biome --
        // base member 5, extra member 191, or
        // non-members 6/134 at the SAME position --
        // alone decides, so position cannot rescue
        // or reject a candidate either.
        const TRAIL_POSITIONS: [(i32, i32, i32); 4] = [
            (i32::MIN, 0, i32::MAX),
            (i32::MAX, -1, i32::MIN),
            (-1, i32::MAX, 1),
            (1, i32::MIN, -1),
        ];
        for (x, y, z) in TRAIL_POSITIONS {
            assert!(x != y && y != z && x != z);
            assert!(x != 777 && y != 777 && z != 777);
            for (biome, expected) in
                [(5, true), (191, true), (6, false), (134, false)]
            {
                let samples = std::cell::Cell::new(0);
                assert_eq!(
                    super::explicit_structure_predicate_at(
                        "trail_ruins",
                        x,
                        y,
                        z,
                        777,
                        |sx, sy, sz| {
                            samples.set(samples.get() + 1);
                            assert_eq!(
                                (sx, sy, sz),
                                (x, y, z),
                                "trail sampler position"
                            );
                            biome
                        }
                    ),
                    expected,
                    "trail_ruins at ({x},{y},{z}) biome={biome}"
                );
                assert_eq!(
                    samples.get(),
                    1,
                    "trail_ruins samples at ({x},{y},{z}) biome={biome}"
                );
            }
        }
        // Identity survives sampling: after the whole
        // exhaustive + extreme-position sampler sweep,
        // the cached path still returns the very same
        // shared allocation (sampling never swaps or
        // re-resolves the cache entry), and a fresh
        // resolve taken now is still an independent
        // allocation -- equal by value, identical to
        // neither the cached set nor either earlier
        // fresh set (fresh resolves are never interned
        // into, or served from, the cache).
        let cached_after =
            super::cached_explicit_structure_biome_set("trail_ruins")
                .unwrap();
        assert!(
            std::ptr::eq(cached, cached_after),
            "trail cached identity after sampling"
        );
        assert!(
            std::sync::Arc::ptr_eq(
                cached.as_set(),
                cached_after.as_set()
            ),
            "trail cached Arc identity after sampling"
        );
        let fresh_after =
            explicit_structure_biome_set("trail_ruins").unwrap().unwrap();
        assert_eq!(fresh_after, fresh, "trail fresh after sampling");
        assert_eq!(
            fresh_after.iter().collect::<Vec<_>>(),
            TRAIL_UNION_LITERAL,
            "trail fresh-after == literal union"
        );
        for other in [&fresh, &fresh_again] {
            assert!(
                !std::sync::Arc::ptr_eq(
                    fresh_after.as_set(),
                    other.as_set()
                ),
                "trail fresh-after is an independent allocation"
            );
        }
        assert!(
            !std::sync::Arc::ptr_eq(
                fresh_after.as_set(),
                cached.as_set()
            ),
            "trail fresh-after is not the cached allocation"
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod witch_hut_explicit_gate_pin_tests {
    use super::*;

    #[test]
    fn witch_hut_gate_is_swamp_pair_at_any_height() {
        // Dedicated witch-hut pin (the generic structure
        // pins cover every arm uniformly; this one names
        // the witch-hut contract so a drive-by edit to its
        // const/arm fails here first): exactly swamp=6 and
        // mangrove_swamp=191 pass, at ANY height -- no
        // village/pillager/ruined_portal threshold is
        // borrowed by this arm, and no height rescues a
        // non-member (mutated swamp=134 included) or
        // rejects a member. Fresh, cached and the sole-
        // owner const are the same exact membership.
        for (id, name) in [(6, "swamp"), (191, "mangrove_swamp")] {
            assert!(
                crate::biome_params::BEDROCK_BIOME_NAMES
                    .contains(&(id, name)),
                "provenance {id} {name}"
            );
        }
        assert_eq!(EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS, &[6, 191]);
        let fresh =
            explicit_structure_biome_set("witch_hut").unwrap().unwrap();
        let cached =
            cached_explicit_structure_biome_set("witch_hut").unwrap();
        assert_eq!(fresh.len(), 2);
        assert_eq!(fresh.iter().collect::<Vec<_>>(), vec![6, 191]);
        assert_eq!(cached, &fresh);
        assert_eq!(cached.iter().collect::<Vec<_>>(), vec![6, 191]);
        for height in
            [i32::MIN, -64, 0, 59, 60, 61, 62, 63, 64, 320, i32::MAX]
        {
            assert_eq!(
                structure_height_decision("witch_hut", height),
                None,
                "height={height}"
            );
            for biome in (-1..=200).chain([i32::MIN, i32::MAX]) {
                assert_eq!(
                    explicit_structure_predicate(
                        "witch_hut", biome, height
                    ),
                    [6, 191].contains(&biome),
                    "biome={biome} height={height}"
                );
            }
        }
        assert!(explicit_structure_predicate("witch_hut", 191, i32::MIN));
        assert!(!explicit_structure_predicate("witch_hut", 134, i32::MAX));
    }

    #[test]
    fn witch_hut_name_is_exact_and_swamp_hut_is_only_the_tag() {
        // `witch_hut` is listed once, in match-arm order;
        // its vanilla tag is the RENAMED
        // `minecraft:has_structure/swamp_hut` (exactly one
        // arm tag, exactly once in the required inventory,
        // and no `has_structure/witch_hut` tag is required).
        // The tag/alias spelling `swamp_hut` is NOT a
        // predicate arm: near misses fail closed on every
        // surface and never sample their way to a pass.
        assert_eq!(
            EXPLICIT_STRUCTURE_BIOME_NAMES
                .iter()
                .filter(|name| **name == "witch_hut")
                .count(),
            1
        );
        assert_eq!(EXPLICIT_STRUCTURE_BIOME_NAMES[9], "witch_hut");
        let arm_tags: Vec<&[&str]> = PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .filter(|(kind, name, _)| {
                *kind == "structure" && *name == "witch_hut"
            })
            .map(|(_, _, tags)| *tags)
            .collect();
        assert_eq!(
            arm_tags,
            vec![&["minecraft:has_structure/swamp_hut"][..]]
        );
        assert_eq!(
            REQUIRED_BIOME_TAGS
                .iter()
                .filter(|tag| {
                    **tag == "minecraft:has_structure/swamp_hut"
                })
                .count(),
            1
        );
        assert!(
            REQUIRED_BIOME_TAGS
                .iter()
                .all(|tag| *tag != "minecraft:has_structure/witch_hut"),
            "witch_hut arm must require the renamed swamp_hut tag"
        );
        // Sole owner: no other predicate arm (any kind)
        // may require the swamp_hut tag, and no near-tag
        // spelling may enter the required inventory.
        let tag_owners: Vec<(&str, &str)> = PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .filter(|(_, _, tags)| {
                tags.contains(&"minecraft:has_structure/swamp_hut")
            })
            .map(|(kind, name, _)| (*kind, *name))
            .collect();
        assert_eq!(tag_owners, vec![("structure", "witch_hut")]);
        for near_tag in [
            "minecraft:has_structure/witch_hut",
            "minecraft:has_structure/swamp_huts",
            "#minecraft:has_structure/swamp_hut",
            "has_structure/swamp_hut",
            "minecraft:swamp_hut",
            "swamp_hut",
        ] {
            assert!(
                !REQUIRED_BIOME_TAGS.contains(&near_tag),
                "near tag {near_tag:?} must not be required"
            );
        }
        for name in [
            "swamp_hut",
            "minecraft:swamp_hut",
            "minecraft:witch_hut",
            "witch_huts",
            "Witch_Hut",
            "WITCH_HUT",
            "witch-hut",
            "witchhut",
            " witch_hut",
            "witch_hut ",
            "swamp_huts",
            " swamp_hut",
            "swamp_hut ",
            "minecraft:has_structure/swamp_hut",
            "has_structure/swamp_hut",
            "#minecraft:has_structure/swamp_hut",
            "",
        ] {
            for biome in [6, 191] {
                assert!(
                    !explicit_structure_predicate(name, biome, i32::MAX),
                    "{name:?} biome={biome} must fail closed"
                );
            }
            assert!(explicit_structure_biome_set(name).is_none(), "{name:?}");
            assert!(
                cached_explicit_structure_biome_set(name).is_none(),
                "{name:?}"
            );
            let calls = std::cell::Cell::new(0);
            assert!(
                !explicit_structure_predicate_at(
                    name,
                    0,
                    0,
                    0,
                    i32::MAX,
                    |_, _, _| {
                        calls.set(calls.get() + 1);
                        6
                    },
                ),
                "{name:?} must fail closed at position"
            );
            assert_eq!(calls.get(), 0, "{name:?} must not sample");
        }
    }

    #[test]
    fn witch_hut_cross_gate_relations_and_production_row() {
        // Cross-gate relations the literal pin cannot see:
        // fossil shares plain swamp only (mangrove is
        // witch-hut-only vs fossil), trail_ruins shares
        // mangrove only (plain swamp is witch-hut-only vs
        // trail_ruins), and igloo is disjoint. No
        // `swamp_pair` worldgen holder remains: the
        // witch-hut const is the sole owner of {6, 191}
        // (waterlily reads it directly).
        let set = |name: &str| {
            explicit_structure_biome_set(name).unwrap().unwrap()
        };
        let witch_hut = set("witch_hut");
        let fossil = set("fossil");
        let trail_ruins = set("trail_ruins");
        let igloo = set("igloo");
        assert_eq!(
            witch_hut
                .as_set()
                .intersection(fossil.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![6],
            "fossil/witch_hut overlap is plain swamp only"
        );
        assert_eq!(
            witch_hut
                .as_set()
                .difference(fossil.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![191],
            "witch_hut-only vs fossil is mangrove_swamp"
        );
        assert_eq!(
            witch_hut
                .as_set()
                .intersection(trail_ruins.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![191],
            "trail_ruins/witch_hut overlap is mangrove only"
        );
        assert_eq!(
            witch_hut
                .as_set()
                .difference(trail_ruins.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![6],
            "witch_hut-only vs trail_ruins is plain swamp"
        );
        assert!(
            witch_hut.as_set().is_disjoint(igloo.as_set()),
            "witch_hut and igloo gates must not overlap"
        );
        // Exhaustive: EVERY other explicit gate's overlap
        // with witch_hut is exactly fossil={6},
        // trail_ruins={191}, all others empty -- a new
        // gate (or a member added to an existing one)
        // sharing 6/191 fails here, not silently.
        for name in EXPLICIT_STRUCTURE_BIOME_NAMES {
            if *name == "witch_hut" {
                continue;
            }
            let expected: &[i32] = match *name {
                "fossil" => &[6],
                "trail_ruins" => &[191],
                _ => &[],
            };
            assert_eq!(
                witch_hut
                    .as_set()
                    .intersection(set(name).as_set())
                    .copied()
                    .collect::<Vec<_>>(),
                expected,
                "witch_hut/{name} overlap"
            );
        }
        // Per-biome owners, in listed order: plain swamp
        // is owned by witch_hut+fossil only, mangrove by
        // witch_hut+trail_ruins only.
        for (biome, owners) in [
            (6, vec!["witch_hut", "fossil"]),
            (191, vec!["witch_hut", "trail_ruins"]),
        ] {
            assert_eq!(
                EXPLICIT_STRUCTURE_BIOME_NAMES
                    .iter()
                    .copied()
                    .filter(|name| set(name).contains(biome))
                    .collect::<Vec<_>>(),
                owners,
                "biome={biome} gate owners"
            );
        }
        assert!(explicit_worldgen_biome_set("swamp_pair").is_none());

        // Per-position form: a biome-deciding arm, so
        // `biome_at` is called exactly once with the exact
        // candidate position, while `height` never decides.
        let sampled = std::cell::Cell::new(None::<(i32, i32, i32)>);
        assert!(explicit_structure_predicate_at(
            "witch_hut",
            -33,
            -64,
            17,
            i32::MIN,
            |x, y, z| {
                sampled.set(Some((x, y, z)));
                191
            },
        ));
        assert_eq!(sampled.get(), Some((-33, -64, 17)));
        let calls = std::cell::Cell::new(0);
        assert!(!explicit_structure_predicate_at(
            "witch_hut",
            8,
            320,
            -8,
            i32::MAX,
            |_, _, _| {
                calls.set(calls.get() + 1);
                2
            },
        ));
        assert_eq!(calls.get(), 1, "witch_hut samples exactly once");

        // The production placement row this gate serves:
        // exactly one `witch_hut` row, random-spread
        // spacing 32 / separation 8, salt 14357620,
        // non-triangular, chance 1.0, radius 10 -- a row
        // edit must move this pin deliberately too.
        let rows: Vec<_> = crate::structures::STRUCTURES
            .iter()
            .filter(|def| def.name == "witch_hut")
            .collect();
        assert_eq!(rows.len(), 1);
        let def = rows[0];
        assert_eq!((def.spacing, def.separation), (32, 8));
        assert_eq!(def.salt, 14357620);
        // The three placement fields as one production
        // triple, so a partial row edit cannot pass by
        // moving only one of spacing/separation/salt.
        assert_eq!(
            (def.spacing, def.separation, def.salt),
            (32, 8, 14357620),
            "witch_hut production row triple"
        );
        // Random-spread geometry derived from the row:
        // a 24-chunk candidate window inside each
        // 32-chunk region, separation exactly a quarter
        // of spacing (and strictly inside it, so the
        // `nextInt(spacing - separation)` bound is
        // positive).
        assert_eq!(def.spacing - def.separation, 24);
        assert_eq!(def.separation * 4, def.spacing);
        assert!(0 < def.separation && def.separation < def.spacing);
        // Salt uniqueness across the whole production
        // table: no other row may share 14357620, or
        // two structure sets would draw correlated
        // candidate chunks from the same region seed.
        assert_eq!(
            crate::structures::STRUCTURES
                .iter()
                .filter(|other| other.salt == def.salt)
                .count(),
            1,
            "witch_hut salt must be unique in STRUCTURES"
        );
        // Off-by-one guard in the sequential salt
        // family: igloo 14357618, jungle_temple
        // 14357619, witch_hut 14357620, ocean_ruin
        // 14357621 -- swapping witch_hut with any
        // neighbour fails here by name.
        for (name, salt) in [
            ("igloo", 14357618),
            ("jungle_temple", 14357619),
            ("ocean_ruin", 14357621),
        ] {
            let other = crate::structures::STRUCTURES
                .iter()
                .find(|other| other.name == name)
                .unwrap_or_else(|| panic!("{name} row missing"));
            assert_eq!(other.salt, salt, "{name} neighbouring salt");
            assert_ne!(def.salt, other.salt, "witch_hut/{name} salt");
        }
        assert_eq!(def.salt - 14357619, 1, "one above jungle_temple");
        assert_eq!(14357621 - def.salt, 1, "one below ocean_ruin");
        // Exact (32, 8) spacing/separation cohort, in
        // table order: witch_hut is the last of five
        // rows on this grid; a spacing/separation edit
        // to any of them (or a new row joining the
        // grid) must move this pin deliberately.
        assert_eq!(
            crate::structures::STRUCTURES
                .iter()
                .filter(|other| {
                    other.spacing == 32 && other.separation == 8
                })
                .map(|other| other.name)
                .collect::<Vec<_>>(),
            vec![
                "desert_temple",
                "jungle_temple",
                "pillager_outpost",
                "igloo",
                "witch_hut",
            ],
            "witch_hut (32, 8) production cohort"
        );
        // Salt family: exactly four rows carry a
        // 14357618..=14357621 salt, contiguous with no
        // gap or duplicate, witch_hut third -- a salt
        // edit landing inside the family (or a new row
        // joining it) fails here even if it stays
        // globally unique.
        let mut family: Vec<_> = crate::structures::STRUCTURES
            .iter()
            .filter(|other| (14357618..=14357621).contains(&other.salt))
            .map(|other| (other.salt, other.name))
            .collect();
        family.sort_unstable();
        assert_eq!(
            family,
            vec![
                (14357618, "igloo"),
                (14357619, "jungle_temple"),
                (14357620, "witch_hut"),
                (14357621, "ocean_ruin"),
            ],
            "witch_hut salt family is contiguous"
        );
        assert_eq!(family[2].1, "witch_hut");
        for pair in family.windows(2) {
            assert_eq!(pair[1].0 - pair[0].0, 1, "salt family gap");
        }
        // Cohort salts, exact and in table order: the
        // five (32, 8) rows share grid geometry, so
        // distinct salts are the only thing decorrelating
        // their candidate chunks; witch_hut closes the
        // cohort and no two cohort salts may coincide.
        let cohort_salts: Vec<_> = crate::structures::STRUCTURES
            .iter()
            .filter(|other| {
                other.spacing == 32 && other.separation == 8
            })
            .map(|other| other.salt)
            .collect();
        assert_eq!(
            cohort_salts,
            vec![1257, 14357619, 165745296, 14357618, 14357620],
            "witch_hut (32, 8) cohort salts"
        );
        assert_eq!(cohort_salts.last(), Some(&def.salt));
        let mut distinct = cohort_salts.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), cohort_salts.len());
        // Cohort geometry, uniformly: every (32, 8) row
        // draws from a 24-chunk window in a 32-chunk
        // region (576 of 1024 chunk cells), separation
        // a quarter of spacing -- witch_hut included,
        // so a geometry edit to any cohort row (not
        // just witch_hut) moves this pin.
        for other in crate::structures::STRUCTURES.iter().filter(
            |other| other.spacing == 32 && other.separation == 8,
        ) {
            assert_eq!(
                (
                    other.spacing - other.separation,
                    other.separation * 4,
                    other.spacing * other.spacing,
                    (other.spacing - other.separation)
                        * (other.spacing - other.separation),
                ),
                (24, 32, 1024, 576),
                "{} cohort geometry",
                other.name
            );
        }
        assert!(!def.triangular);
        assert_eq!(def.chance, 1.0);
        assert_eq!(def.radius, 10);
    }

    #[test]
    fn witch_hut_salt_geometry_candidate_chunks_pinned() {
        // Salt GEOMETRY, not just the salt literal: the
        // production row (32, 8, 14357620) feeds
        // `structure_candidate_chunk`, whose region seed
        // is rx*341873128712 + rz*132897987541 + seed +
        // salt and whose linear spread draws
        // nextInt(32 - 8) per axis. The row/cohort pins
        // above cannot see a draw-order, region-division
        // or salt-addition drift that keeps the row
        // intact, so pin the candidate chunks themselves
        // (exact Java-LCG values, negative regions
        // included), the window/gap geometry they must
        // satisfy for every seed, and the salt's
        // decorrelating effect against the same-geometry
        // neighbours.
        let def = crate::structures::STRUCTURES
            .iter()
            .find(|def| def.name == "witch_hut")
            .unwrap();
        assert_eq!(
            (def.spacing, def.separation, def.salt),
            (32, 8, 14357620)
        );
        let candidate = |def: &crate::structures::StructureDef,
                         rx: i32,
                         rz: i32,
                         seed: i64| {
            crate::structures::structure_candidate_chunk(
                def, rx, rz, seed,
            )
        };
        // Exact candidates: seed 0 across positive,
        // negative and mixed regions, then a second
        // seed so a seed-ignoring (or salt-ignoring)
        // draw cannot pass both rows.
        for ((rx, rz), expected) in [
            ((0, 0), (0, 18)),
            ((1, 0), (32, 19)),
            ((0, 1), (22, 38)),
            ((-1, -1), (-30, -9)),
            ((-3, 2), (-91, 64)),
            ((5, -4), (173, -105)),
        ] {
            assert_eq!(
                candidate(def, rx, rz, 0),
                expected,
                "witch_hut candidate region ({rx}, {rz}) seed 0"
            );
        }
        for ((rx, rz), expected) in [
            ((0, 0), (12, 21)),
            ((-1, -1), (-27, -21)),
            ((5, -4), (165, -121)),
        ] {
            assert_eq!(
                candidate(def, rx, rz, 12345),
                expected,
                "witch_hut candidate region ({rx}, {rz}) seed 12345"
            );
        }
        // Window and gap geometry for every seed: the
        // offset inside each 32-chunk region lies in
        // [0, 24) on both axes (never in the 8-chunk
        // separation margin), so neighbouring-region
        // candidates are 9..=55 chunks apart per axis
        // -- strictly more than separation 8, never a
        // full two regions.
        for seed in [0, 7, -99, i64::MAX - 14357620] {
            for rx in -8..8 {
                for rz in -8..8 {
                    let (cx, cz) = candidate(def, rx, rz, seed);
                    assert!(
                        (0..24).contains(&(cx - rx * 32)),
                        "x offset region ({rx}, {rz}) seed {seed}"
                    );
                    assert!(
                        (0..24).contains(&(cz - rz * 32)),
                        "z offset region ({rx}, {rz}) seed {seed}"
                    );
                    let (nx, _) =
                        candidate(def, rx + 1, rz, seed);
                    let (_, nz) =
                        candidate(def, rx, rz + 1, seed);
                    assert!(
                        (9..=55).contains(&(nx - cx)),
                        "x gap region ({rx}, {rz}) seed {seed}"
                    );
                    assert!(
                        (9..=55).contains(&(nz - cz)),
                        "z gap region ({rx}, {rz}) seed {seed}"
                    );
                }
            }
        }
        // Salt enters the region seed additively with
        // the world seed: shifting salt by one and the
        // seed by minus one is the SAME candidate, in
        // both directions -- a salt that was hashed,
        // multiplied or dropped instead of added
        // breaks this identity.
        let mut salt_up = *def;
        salt_up.salt += 1;
        let mut salt_down = *def;
        salt_down.salt -= 1;
        for seed in [0, 7, -99] {
            for rx in -4..4 {
                for rz in -4..4 {
                    let here = candidate(def, rx, rz, seed);
                    assert_eq!(
                        candidate(&salt_up, rx, rz, seed - 1),
                        here,
                        "salt+1/seed-1 region ({rx}, {rz})"
                    );
                    assert_eq!(
                        candidate(&salt_down, rx, rz, seed + 1),
                        here,
                        "salt-1/seed+1 region ({rx}, {rz})"
                    );
                }
            }
        }
        // Decorrelation on the shared (32, 8) grid:
        // exact differing-candidate counts over the
        // 256 regions rx, rz in -8..8 at seed 0 against
        // igloo (salt -2), jungle_temple (salt -1) and
        // a salt+1 clone of witch_hut itself -- the
        // salt alone, geometry held fixed, moves
        // nearly every candidate, so an off-by-one
        // salt edit re-rolls the whole map.
        let differing = |other: &crate::structures::StructureDef| {
            (-8..8)
                .flat_map(|rx| (-8..8).map(move |rz| (rx, rz)))
                .filter(|(rx, rz)| {
                    candidate(def, *rx, *rz, 0)
                        != candidate(other, *rx, *rz, 0)
                })
                .count()
        };
        for (name, expected) in
            [("igloo", 256), ("jungle_temple", 245)]
        {
            let other = crate::structures::STRUCTURES
                .iter()
                .find(|other| other.name == name)
                .unwrap();
            assert_eq!(
                (other.spacing, other.separation),
                (32, 8),
                "{name} shares witch_hut geometry"
            );
            assert_eq!(
                differing(other),
                expected,
                "witch_hut/{name} differing candidates"
            );
        }
        assert_eq!(
            differing(&salt_up),
            247,
            "witch_hut salt+1 differing candidates"
        );
    }
    #[test]
    fn witch_hut_tag_const_and_position_gate_any_height() {
        // Tag exactness at its single literal owner: the
        // renamed vanilla tag, byte for byte -- no `#`
        // holder prefix, no `witch_hut` spelling, no
        // surrounding whitespace. (The arm/inventory pins
        // above reach this const only indirectly.)
        assert_eq!(
            REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT,
            "minecraft:has_structure/swamp_hut"
        );
        assert_eq!(REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT.len(), 33);
        assert!(!REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT.starts_with('#'));
        assert_eq!(
            REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT.trim(),
            REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT
        );

        // Per-position form at ANY height: exactly the
        // [6, 191] const decides, the sampler is called
        // exactly once with the exact candidate position,
        // and sampling `y` is never conflated with the
        // terrain `height` (opposite extremes included) --
        // no borrowed village/pillager/ruined_portal
        // threshold rejects a member or rescues 134.
        assert_eq!(EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS, &[6, 191]);
        for (y, height) in [
            (320, i32::MIN),
            (-64, i32::MAX),
            (i32::MAX, 59),
            (i32::MIN, 64),
            (0, 61),
            (63, 63),
        ] {
            for biome in [6, 191, 134, 2, -1] {
                let calls = std::cell::Cell::new(0);
                let sampled =
                    std::cell::Cell::new(None::<(i32, i32, i32)>);
                assert_eq!(
                    explicit_structure_predicate_at(
                        "witch_hut",
                        -17,
                        y,
                        29,
                        height,
                        |x, sy, z| {
                            calls.set(calls.get() + 1);
                            sampled.set(Some((x, sy, z)));
                            biome
                        },
                    ),
                    [6, 191].contains(&biome),
                    "biome={biome} y={y} height={height}"
                );
                assert_eq!(calls.get(), 1, "biome={biome} y={y}");
                assert_eq!(sampled.get(), Some((-17, y, 29)));
            }
        }
    }
}

/// Every `structure_predicate` name whose biome membership
/// [`explicit_structure_biome_set`] resolves, in match-arm
/// order. Pin-tested: a new biome-gated structure name
/// without an entry here (or vice versa) is a wiring gap,
/// not a silent pass.
pub(crate) const EXPLICIT_STRUCTURE_BIOME_NAMES: &[&str] = &[
    "village",
    "desert_temple",
    "jungle_temple",
    "pillager_outpost",
    "woodland_mansion",
    "ocean_monument",
    "ocean_ruin",
    "shipwreck",
    "igloo",
    "witch_hut",
    "trail_ruins",
    "fossil",
    "buried_treasure",
];

/// Collapse one structure's resolution to fail-closed:
/// `Some(Ok(set))` keeps the set; a missing arm or a
/// resolve error becomes `None` for that entry only.
fn fail_closed<T, E>(resolved: Option<Result<T, E>>) -> Option<T> {
    resolved.and_then(|resolved| resolved.ok())
}

fn cached_structure_sets(
) -> &'static [(&'static str, Option<BedrockBiomeSet>)] {
    static SETS: std::sync::OnceLock<
        Vec<(&'static str, Option<BedrockBiomeSet>)>,
    > = std::sync::OnceLock::new();
    SETS.get_or_init(|| {
        // Direct-id consts resolve infallibly, so the cache
        // is a plain per-name collect; `fail_closed` keeps
        // the isolation shape (a listed set that ever stops
        // resolving fails closed for that structure alone
        // instead of panicking the shared cache init -- and
        // with it every other structure's predicate -- on
        // first use). Exact-membership tests still pin every
        // listed set resolving, so a failure is caught
        // there, not hidden.
        EXPLICIT_STRUCTURE_BIOME_NAMES
            .iter()
            .map(|name| {
                let set = fail_closed(resolve_structure_biome_set(name));
                (*name, set)
            })
            .collect()
    })
}

/// Cached [`explicit_structure_biome_set`]: resolve once,
/// `contains` per candidate. `None` where the uncached
/// form returns `None`, and for a listed set that failed
/// to resolve (that structure then fails closed; the
/// other cached sets are unaffected).
pub(crate) fn cached_explicit_structure_biome_set(
    name: &str,
) -> Option<&'static BedrockBiomeSet> {
    cached_structure_sets()
        .iter()
        .find(|(listed, _)| *listed == name)
        .and_then(|(_, set)| set.as_ref())
}

#[cfg(all(test, feature = "g1-tests"))]
mod cached_structure_set_isolation_tests {
    use super::{
        cached_explicit_structure_biome_set, cached_structure_sets,
        explicit_structure_biome_set, fail_closed,
        EXPLICIT_STRUCTURE_BIOME_NAMES,
    };

    #[test]
    fn cached_structure_sets_equal_const_exhaustive_names_in_order() {
        // The cache slice itself, not just the per-name
        // accessor: exactly the const names, exhaustive and
        // in const order -- no dropped, extra, duplicated
        // or reordered entry can hide behind `find`.
        let cached = cached_structure_sets();
        assert_eq!(cached.len(), 13, "cached structure sets");
        assert_eq!(cached.len(), EXPLICIT_STRUCTURE_BIOME_NAMES.len());
        assert_eq!(
            cached.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            EXPLICIT_STRUCTURE_BIOME_NAMES,
            "cached names == const names, in order"
        );
        assert_eq!(
            cached.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            vec![
                "village",
                "desert_temple",
                "jungle_temple",
                "pillager_outpost",
                "woodland_mansion",
                "ocean_monument",
                "ocean_ruin",
                "shipwreck",
                "igloo",
                "witch_hut",
                "trail_ruins",
                "fossil",
                "buried_treasure",
            ],
            "cached names exhaustive, in order"
        );
        for ((name, set), expected) in cached
            .iter()
            .zip(EXPLICIT_STRUCTURE_BIOME_NAMES.iter())
        {
            assert_eq!(name, expected);
            let set = set
                .as_ref()
                .unwrap_or_else(|| panic!("{name} cached set"));
            // Cached membership equals the const-backed
            // fresh resolution for that name (single-const
            // sets and the trail_ruins union alike).
            assert_eq!(
                set,
                &explicit_structure_biome_set(name).unwrap().unwrap(),
                "{name} cached == const-backed set"
            );
            // The production accessor returns this very
            // cache entry, not another allocation.
            assert!(
                std::ptr::eq(
                    cached_explicit_structure_biome_set(name).unwrap(),
                    set
                ),
                "{name} accessor == cache entry"
            );
        }
    }

    #[test]
    fn one_unresolvable_set_fails_closed_alone() {
        // The cache build maps every listed name through
        // `fail_closed`: an error entry must not take the
        // neighbouring entries (or the whole cache init)
        // down with it, as the old `expect` chain did.
        let entries: Vec<(&str, Option<i32>)> = [
            ("village", Some(Ok(1))),
            ("broken", Some(Err("renamed biome"))),
            ("igloo", Some(Ok(30))),
            ("missing_arm", None),
        ]
        .into_iter()
        .map(|(name, resolved)| (name, fail_closed(resolved)))
        .collect();
        assert_eq!(
            entries,
            vec![
                ("village", Some(1)),
                ("broken", None),
                ("igloo", Some(30)),
                ("missing_arm", None),
            ]
        );
    }
}

/// Fossil gate policy, owned here with the fossil biome
/// set above (the structures caller delegates to
/// [`explicit_structure_predicate`] and duplicates no
/// membership list): exactly desert=2, swamp=6,
/// desert_hills=17 pass. Fossil has NO height leg
/// (`None` threshold: no height rejects a member or
/// rescues a non-member) and NO frequency roll in the
/// predicate: this gate is deterministic membership, so
/// a member candidate always passes it. Frequency is
/// NOT structure-region rarity (no vanilla spacing/
/// separation/salt structure set): fossil is a placed
/// feature — 1 attempt per chunk at scatter chance
/// 1/64 (BDS `desert_or_swamp_after_surface_fossil_
/// feature`). The single owner of those values is
/// `crate::structures` (`FOSSIL_ATTEMPTS_PER_CHUNK` /
/// `FOSSIL_SCATTER_*`), whose `STRUCTURES` fossil row
/// actually consults them (spacing 1 / separation 0 =
/// one attempt per chunk, chance 1/64); the aliases
/// below re-export that owner here, compile-time
/// asserted to the 1 x 1/64 model and cross-pinned to
/// the row in tests, so this predicate can never drift
/// into describing (or becoming) region rarity. Known
/// deviations stay owned/documented in `structures`:
/// per-chunk seeded roll vs BDS feature RNG stream,
/// chunk-centre origin, deepslate-diamond fossil rule
/// unmodelled. Mangrove swamp (191) is explicitly
/// excluded — the swamp leg is plain swamp only, never
/// the swamp pair. All constants are used by the
/// predicate path below, not just pinned.
pub(crate) const FOSSIL_HEIGHT_THRESHOLD: Option<i32> = None;
pub(crate) const FOSSIL_FREQUENCY_ROLL_IN_PREDICATE: bool = false;
pub(crate) const FOSSIL_IS_STRUCTURE_REGION_RARITY: bool = false;
pub(crate) const FOSSIL_PLACED_FEATURE_ATTEMPTS_PER_CHUNK: i32 =
    crate::structures::FOSSIL_ATTEMPTS_PER_CHUNK;
pub(crate) const FOSSIL_PLACED_FEATURE_SCATTER_NUMERATOR: i32 =
    crate::structures::FOSSIL_SCATTER_NUMERATOR;
pub(crate) const FOSSIL_PLACED_FEATURE_SCATTER_DENOMINATOR: i32 =
    crate::structures::FOSSIL_SCATTER_DENOMINATOR;
pub(crate) const FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID: i32 = 191;

// Compile-time fossil pin: the biome set is exactly
// desert=2, swamp=6, desert_hills=17 (in that order, no
// extra member), mangrove_swamp=191 is the excluded id
// and not a member, and there is no height threshold --
// so no height can reject a member or rescue mangrove.
// Any drift in the set, the excluded id, or the height
// policy fails the build, not only the tests below.
const _: () = assert!(
    EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS.len() == 3
        && EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS[0] == 2
        && EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS[1] == 6
        && EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS[2] == 17
        && FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID == 191
        && EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS[0]
            != FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID
        && EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS[1]
            != FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID
        && EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS[2]
            != FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID
        && matches!(FOSSIL_HEIGHT_THRESHOLD, None)
);

// Frequency truth, compile-time: the predicate itself
// has NO frequency roll and fossil is NOT structure-
// region rarity -- biome membership at any height (the
// pin above) is the whole gate, and frequency is solely
// the placed-feature model below. The single-Bernoulli
// encoding in `structures` is exact only at 1 attempt;
// any owner change to the 1 x 1/64 placed-feature model
// (or flipping either frequency flag) must update this
// gate deliberately and fails the build until it does.
const _: () = assert!(
    !FOSSIL_FREQUENCY_ROLL_IN_PREDICATE
        && !FOSSIL_IS_STRUCTURE_REGION_RARITY
        && FOSSIL_PLACED_FEATURE_ATTEMPTS_PER_CHUNK == 1
        && FOSSIL_PLACED_FEATURE_SCATTER_NUMERATOR == 1
        && FOSSIL_PLACED_FEATURE_SCATTER_DENOMINATOR == 64
);

/// Explicit height decision for the structure gate,
/// evaluated BEFORE any biome match in both
/// [`explicit_structure_predicate`] and
/// [`explicit_structure_predicate_at`]. `Some(decided)` is
/// the whole answer (a failed strict threshold, or
/// `ruined_portal`'s height-only gate); `None` means height
/// imposes no restriction and the biome match decides.
/// Keeping every height threshold here, ahead of the biome
/// arms, means reordering (or adding) biome-match arms
/// cannot drop a height gate: `village`/`pillager_outpost`
/// need no special biome arm at all and answer membership
/// through the generic cached-set arm like every other
/// biome-gated structure.
fn structure_height_decision(name: &str, height: i32) -> Option<bool> {
    match name {
        "village" if height <= 61 => Some(false),
        "pillager_outpost" if height <= 63 => Some(false),
        "ruined_portal" => Some(height > 59),
        // Fossil: policy threshold is `None`, so height
        // never decides; the biome match below does.
        "fossil" => {
            FOSSIL_HEIGHT_THRESHOLD.map(|threshold| height > threshold)
        }
        _ => None,
    }
}


/// Deep-dark Bedrock biome id: the sole vanilla
/// `has_structure/ancient_city` member.
pub(crate) const DEEP_DARK_BIOME_ID: i32 = 190;

/// Nether/End definition ids excluded from the overworld
/// mineshaft gate.
const NON_OVERWORLD_BIOME_IDS: &[i32] = &[8, 9, 178, 179, 180, 181];

/// True for every shipped overworld biome definition
/// (variant ids included), false for nether/End/unknown.
pub(crate) fn is_overworld_biome_id(biome: i32) -> bool {
    !NON_OVERWORLD_BIOME_IDS.contains(&biome)
        && crate::biome_params::BEDROCK_DEFINITION_BIOMES
            .iter()
            .any(|(id, _)| *id == biome)
}

/// Shipped Bedrock-adapted tag bundle for the two
/// structure gates that previously answered unconditional:
/// `has_structure/ancient_city` = {deep_dark} and
/// `has_structure/mineshaft` = every overworld definition.
/// Membership is generated from the single-owner definition
/// table (no re-listed literal), as tag-file JSON, and each
/// gate validates its own tag file before answering from it:
/// `ancient_city` names only deep_dark, which the base
/// Bedrock table carries, so [`validate_bedrock_tag_bundle`]
/// is its constructor; `mineshaft` also names variant ids
/// the base table omits, so it goes through
/// [`validate_bedrock_tag_bundle_with_extra`] with the extra
/// pairs returned here. This is NOT the full
/// vanilla `tags/worldgen/biome/` bundle (village/ore/
/// closure tags still answer from explicit sets), so the
/// blocker contract legs stay unflipped.
fn shipped_structure_tag_bundle(
) -> (BTreeMap<String, String>, Vec<(i32, &'static str)>) {
    let mut extra: Vec<(i32, &'static str)> = Vec::new();
    let mut name_for = |id: i32| -> &'static str {
        if let Some((_, name)) = crate::biome_params::BEDROCK_BIOME_NAMES
            .iter()
            .find(|(entry, _)| *entry == id)
        {
            return name;
        }
        let name = crate::biome_params::bedrock_definition_name(id)
            .expect("overworld definition id has a name");
        if !extra.iter().any(|(entry, _)| *entry == id) {
            extra.push((id, name));
        }
        name
    };
    let mineshaft: Vec<String> = crate::biome_params::BEDROCK_DEFINITION_BIOMES
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| is_overworld_biome_id(*id))
        .map(|id| format!("\"minecraft:{}\"", name_for(id)))
        .collect();
    let ancient = format!("\"minecraft:{}\"", name_for(DEEP_DARK_BIOME_ID));
    let files = BTreeMap::from([
        (
            "minecraft:has_structure/ancient_city".to_string(),
            format!("{{\"values\":[{ancient}]}}"),
        ),
        (
            "minecraft:has_structure/mineshaft".to_string(),
            format!("{{\"values\":[{}]}}", mineshaft.join(",")),
        ),
    ]);
    (files, extra)
}

fn shipped_structure_tag_set(tag: &str) -> Option<&'static BedrockBiomeSet> {
    static ANCIENT_CITY: std::sync::OnceLock<Option<BedrockBiomeSet>> =
        std::sync::OnceLock::new();
    static MINESHAFT: std::sync::OnceLock<Option<BedrockBiomeSet>> =
        std::sync::OnceLock::new();
    let cell = match tag {
        "ancient_city" => &ANCIENT_CITY,
        "mineshaft" => &MINESHAFT,
        _ => return None,
    };
    cell.get_or_init(|| {
        let (mut files, extra) = shipped_structure_tag_bundle();
        let key = format!("minecraft:has_structure/{tag}");
        let bundle = BTreeMap::from([(key.clone(), files.remove(&key)?)]);
        // Per-gate construction, no shared predicate: the
        // ancient_city file names only deep_dark (base-table
        // member), so the plain bundle validator builds it;
        // the mineshaft file names variant ids the base
        // table omits, so only the extra-pairs form can.
        // Either validation failing leaves the gate on its
        // same-membership fallback below, never partial tags.
        let predicate = match tag {
            "ancient_city" => {
                validate_bedrock_tag_bundle(&bundle, &[key.as_str()]).ok()?
            }
            _ => validate_bedrock_tag_bundle_with_extra(
                &bundle,
                &[key.as_str()],
                &extra,
            )
            .ok()?,
        };
        predicate.bedrock_set(&format!(r##""#{key}""##)).ok()
    })
    .as_ref()
}

/// Ancient-city biome gate: deep_dark only, answered from
/// the shipped tag bundle (direct-id fallback is the same
/// membership if bundle construction ever fails).
pub(crate) fn ancient_city_biome_contains(biome: i32) -> bool {
    match shipped_structure_tag_set("ancient_city") {
        Some(set) => set.as_set().contains(&biome),
        None => biome == DEEP_DARK_BIOME_ID,
    }
}

/// Mineshaft biome gate: every overworld biome, answered
/// from the shipped tag bundle (same fallback contract).
pub(crate) fn mineshaft_biome_contains(biome: i32) -> bool {
    match shipped_structure_tag_set("mineshaft") {
        Some(set) => set.as_set().contains(&biome),
        None => is_overworld_biome_id(biome),
    }
}

/// The one structure biome/height gate, on a sampled
/// biome: `src/structures.rs::structure_predicate`
/// delegates (candidate position + Y-aware sampler) to
/// [`explicit_structure_predicate_at`], which samples then
/// answers through this function (local match deleted), so
/// there is no second definition to compare against.
/// Biome arms answer from the cached explicit-id sets
/// above (the `EXPLICIT_*_STRUCTURE_BIOME_IDS` consts,
/// plus the trail-ruins base+extra union -- no holder-set
/// literal); arms with no biome set keep their exact
/// semantics (`ruined_portal` height-only,
/// `ancient_city` deep_dark-only / `mineshaft` overworld-only,
/// `trial_chambers` is `biome != 190` deep_dark, unknown
/// names false). The height gates are strict (`SEA_LEVEL`
/// = 63): village height `> 61` (first passing height
/// 62), pillager_outpost height `> 63` (first passing
/// 64), ruined_portal height `> 59` (first passing 60) —
/// a height exactly at a threshold fails, and for
/// village/pillager_outpost a passing height never
/// rescues a non-member biome. PRODUCTION-CALLED via
/// [`explicit_structure_predicate_at`] from the
/// `structure_predicate` delegate. NOT a vanilla
/// `#minecraft:has_structure/...` tag claim.
pub fn explicit_structure_predicate(name: &str, biome: i32, height: i32) -> bool {
    // Height first, explicitly: a failed village /
    // pillager_outpost threshold and the height-only
    // ruined_portal gate are decided here, before the biome
    // match, so no biome-arm ordering can drop them.
    if let Some(decided) = structure_height_decision(name, height) {
        return decided;
    }
    match name {
        "ancient_city" => ancient_city_biome_contains(biome),
        "mineshaft" => mineshaft_biome_contains(biome),
        "trial_chambers" => biome != 190,
        // Fossil: deterministic membership only — no
        // frequency roll in the predicate and no
        // structure-region rarity (flipping either policy
        // without adding the placed-feature 1/64 roll as
        // an input fails closed here instead of silently
        // changing density), and mangrove swamp stays
        // excluded even if the fossil id const above
        // ever gains it. Membership itself is the cached
        // fossil set, the single owner.
        "fossil" => {
            !FOSSIL_FREQUENCY_ROLL_IN_PREDICATE
                && !FOSSIL_IS_STRUCTURE_REGION_RARITY
                && biome != FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID
                && cached_explicit_structure_biome_set(name)
                    .is_some_and(|set| set.contains(biome))
        }
        // Every biome-gated structure, village and
        // pillager_outpost included (their height gates
        // already passed above); unknown names have no
        // cached set and fail closed.
        _ => cached_explicit_structure_biome_set(name)
            .is_some_and(|set| set.contains(biome)),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod ancient_city_mineshaft_gate_tests {
    use super::{
        ancient_city_biome_contains, explicit_structure_predicate,
        is_overworld_biome_id, mineshaft_biome_contains,
        shipped_structure_tag_set, DEEP_DARK_BIOME_ID,
        NON_OVERWORLD_BIOME_IDS,
    };

    #[test]
    fn ancient_city_mineshaft_arms_are_biome_gated_not_unconditional() {
        // Regression pin for the defect-list arms that once
        // answered unconditional `true`: ancient_city is
        // deep_dark-only and mineshaft is overworld-only, in
        // the direct helpers and through the production
        // predicate, at every height (height never rescues
        // a non-member biome for either arm).
        assert_eq!(DEEP_DARK_BIOME_ID, 190);
        let definitions = crate::biome_params::BEDROCK_DEFINITION_BIOMES;
        for id in NON_OVERWORLD_BIOME_IDS {
            assert!(
                definitions.iter().any(|(entry, _)| entry == id),
                "non-overworld id {id} must be a definition biome"
            );
        }
        let mut ancient_members = 0;
        let mut mineshaft_members = 0;
        for biome in (-2..=200).chain([i32::MIN, i32::MAX]) {
            let expected_ancient = biome == DEEP_DARK_BIOME_ID;
            let expected_mineshaft = is_overworld_biome_id(biome);
            assert_eq!(
                expected_mineshaft,
                definitions.iter().any(|(id, _)| *id == biome)
                    && !NON_OVERWORLD_BIOME_IDS.contains(&biome),
                "is_overworld_biome_id({biome})"
            );
            assert_eq!(
                ancient_city_biome_contains(biome),
                expected_ancient,
                "ancient_city helper biome={biome}"
            );
            assert_eq!(
                mineshaft_biome_contains(biome),
                expected_mineshaft,
                "mineshaft helper biome={biome}"
            );
            // The shipped tag bundle MUST resolve: the
            // helpers' same-membership fallback would mask a
            // broken bundle (unresolved variant name, extra
            // pair conflict) behind identical answers, so a
            // `None` set fails here instead of passing as
            // tag-backed. Its sets are the same membership
            // the helpers answer; an unknown tag never
            // resolves a set (pinned below).
            let ancient_set = shipped_structure_tag_set("ancient_city")
                .expect("shipped ancient_city tag bundle must validate");
            assert_eq!(ancient_set.contains(biome), expected_ancient);
            let mineshaft_set = shipped_structure_tag_set("mineshaft")
                .expect("shipped mineshaft tag bundle must validate");
            assert_eq!(mineshaft_set.contains(biome), expected_mineshaft);
            for height in [-64, 0, 63, 320] {
                assert_eq!(
                    explicit_structure_predicate(
                        "ancient_city",
                        biome,
                        height
                    ),
                    expected_ancient,
                    "ancient_city biome={biome} height={height}"
                );
                assert_eq!(
                    explicit_structure_predicate(
                        "mineshaft", biome, height
                    ),
                    expected_mineshaft,
                    "mineshaft biome={biome} height={height}"
                );
            }
            ancient_members += usize::from(expected_ancient);
            mineshaft_members += usize::from(expected_mineshaft);
        }
        assert!(shipped_structure_tag_set("trial_chambers").is_none());
        // Exactly one ancient-city biome; mineshaft covers
        // every definition biome except the six nether/End
        // ids — broad, but provably not unconditional.
        assert_eq!(ancient_members, 1);
        assert_eq!(
            mineshaft_members,
            definitions.len() - NON_OVERWORLD_BIOME_IDS.len()
        );
        // Named witnesses: plains/deep_dark/cherry_grove
        // host mineshafts, only deep_dark hosts ancient
        // cities, and nether/End/unknown host neither.
        for biome in [1, 190, 192] {
            assert!(mineshaft_biome_contains(biome), "biome={biome}");
        }
        assert!(ancient_city_biome_contains(190));
        for biome in [1, 8, 9, 178, 179, 180, 181, 192, -1, 194] {
            assert!(!ancient_city_biome_contains(biome), "biome={biome}");
        }
        for biome in [8, 9, 178, 179, 180, 181, -1, 194] {
            assert!(!mineshaft_biome_contains(biome), "biome={biome}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod snowy_taiga_structure_tests {
    use super::{
        cached_explicit_structure_biome_set, explicit_structure_predicate,
    };

    #[test]
    fn bedrock_snowy_taiga_hosts_village_and_outpost() {
        // snowy_taiga = 30 (BEDROCK_BIOME_NAMES). Bedrock
        // generates villages/outposts there; Java does not.
        // Height gates still apply strictly.
        assert!(explicit_structure_predicate("village", 30, 62));
        assert!(!explicit_structure_predicate("village", 30, 61));
        assert!(explicit_structure_predicate(
            "pillager_outpost",
            30,
            64
        ));
        assert!(!explicit_structure_predicate(
            "pillager_outpost",
            30,
            63
        ));
    }

    #[test]
    fn village_biomes_are_outpost_biomes_but_height_window_differs() {
        // Cross-arm relation the per-arm pins cannot see:
        // every village biome is also a pillager_outpost
        // biome, yet the height gates differ, so heights
        // 62..=63 are a village-only window even on shared
        // biomes. Conversely the 7 outpost-only biomes
        // (windswept trio 3/34/131, windswept_savanna 163,
        // snowy_slopes 184, grove 185, stony_peaks 189)
        // never host a village at any height. Collapsing
        // the two arms into one set+threshold — or swapping
        // thresholds — fails here.
        let village = cached_explicit_structure_biome_set("village").unwrap();
        let outpost =
            cached_explicit_structure_biome_set("pillager_outpost").unwrap();
        assert!(village.as_set().is_subset(outpost.as_set()));
        assert_eq!(
            outpost
                .as_set()
                .difference(village.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![3, 34, 131, 163, 184, 185, 189],
            "outpost-only biomes"
        );
        for biome in village.iter() {
            for height in [62, 63] {
                assert!(
                    explicit_structure_predicate("village", biome, height),
                    "village biome={biome} height={height}"
                );
                assert!(
                    !explicit_structure_predicate(
                        "pillager_outpost",
                        biome,
                        height
                    ),
                    "outpost biome={biome} height={height}"
                );
            }
            assert!(
                explicit_structure_predicate("pillager_outpost", biome, 64),
                "outpost biome={biome} height=64"
            );
        }
        for biome in [3, 34, 131, 163, 184, 185, 189] {
            assert!(explicit_structure_predicate(
                "pillager_outpost",
                biome,
                64
            ));
            assert!(
                !explicit_structure_predicate("village", biome, i32::MAX),
                "village biome={biome} must fail at any height"
            );
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod fossil_explicit_gate_pin_tests {
    use super::*;

    #[test]
    fn fossil_explicit_gate_is_desert_pair_plus_swamp_at_any_height() {
        // Fossil has no height leg and no vanilla
        // `has_structure/...` tag (see REQUIRED_BIOME_TAGS):
        // the explicit gate is exactly the Bedrock fossil
        // biomes desert=2, swamp=6 and desert_hills=17
        // (17 is a variant id BEDROCK_BIOME_NAMES omits;
        // owned by EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS).
        // In particular mangrove_swamp=191 is NOT a member
        // — the swamp leg is plain swamp only, not the
        // swamp pair — and no height rescues a non-member
        // or rejects a member (no village/ruined_portal
        // threshold borrowed by this arm).
        for (id, name) in [(2, "desert"), (6, "swamp"), (191, "mangrove_swamp")] {
            assert!(
                crate::biome_params::BEDROCK_BIOME_NAMES.contains(&(id, name)),
                "provenance {id} {name}"
            );
        }
        assert!(
            !crate::biome_params::BEDROCK_BIOME_NAMES
                .iter()
                .any(|(id, _)| *id == 17),
            "desert_hills=17 is a variant extra, not in BEDROCK_BIOME_NAMES"
        );
        let fresh = explicit_structure_biome_set("fossil").unwrap().unwrap();
        let cached = cached_explicit_structure_biome_set("fossil").unwrap();
        assert_eq!(fresh.len(), 3);
        assert_eq!(fresh.iter().collect::<Vec<_>>(), vec![2, 6, 17]);
        assert_eq!(cached, &fresh);
        assert_eq!(cached.iter().collect::<Vec<_>>(), vec![2, 6, 17]);
        for biome in (-1..=200).chain([i32::MIN, i32::MAX]) {
            let member = [2, 6, 17].contains(&biome);
            assert_eq!(fresh.contains(biome), member, "biome={biome}");
            for height in [i32::MIN, -64, 0, 59, 60, 61, 62, 63, 64, i32::MAX] {
                assert_eq!(
                    explicit_structure_predicate("fossil", biome, height),
                    member,
                    "biome={biome} height={height}"
                );
            }
        }
        assert!(explicit_structure_predicate("fossil", 17, i32::MIN));
        assert!(!explicit_structure_predicate("fossil", 191, i32::MAX));
    }

    #[test]
    fn fossil_gate_is_desert_pair_plus_plain_swamp_not_mangrove() {
        // Cross-gate decomposition the literal membership
        // pin cannot see: fossil = worldgen `desert_pair`
        // {2, 17} plus plain swamp {6} only. It is NOT
        // desert_temple union witch_hut:
        // mangrove_swamp=191 belongs to that gate, not
        // fossil, and desert_hills=17 belongs to fossil,
        // not desert_temple. A future tag/data swap that
        // moves any one of these gates must move fossil
        // deliberately too, or fail here.
        let fossil = explicit_structure_biome_set("fossil").unwrap().unwrap();
        let desert_temple = explicit_structure_biome_set("desert_temple")
            .unwrap()
            .unwrap();
        let witch_hut = explicit_structure_biome_set("witch_hut").unwrap().unwrap();
        let desert_pair = explicit_worldgen_biome_set("desert_pair").unwrap().unwrap();
        assert_eq!(desert_temple.iter().collect::<Vec<_>>(), vec![2]);
        assert_eq!(witch_hut.iter().collect::<Vec<_>>(), vec![6, 191]);
        // Sole owner: no `swamp_pair` holder remains.
        assert_eq!(
            witch_hut.iter().collect::<Vec<_>>(),
            EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS
        );
        assert!(explicit_worldgen_biome_set("swamp_pair").is_none());
        assert_eq!(desert_pair.iter().collect::<Vec<_>>(), vec![2, 17]);
        assert!(desert_pair.as_set().is_subset(fossil.as_set()));
        assert_eq!(
            desert_pair
                .iter()
                .chain([6])
                .collect::<BTreeSet<_>>(),
            fossil.iter().collect::<BTreeSet<_>>()
        );
        assert_eq!(
            fossil
                .as_set()
                .intersection(witch_hut.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![6],
            "fossil/witch_hut overlap is plain swamp only, not mangrove"
        );
        assert_eq!(
            fossil
                .as_set()
                .difference(witch_hut.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![2, 17],
            "fossil-only vs witch_hut is the desert pair"
        );
        assert_eq!(
            fossil
                .as_set()
                .difference(desert_temple.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![6, 17],
            "fossil-only vs desert_temple is swamp + desert_hills"
        );
    }

    #[test]
    fn fossil_name_is_exact_and_not_nether_fossil_or_a_required_tag() {
        // `fossil` is listed once, in match-arm order, and
        // only that exact bare spelling resolves: the
        // overworld desert/swamp gate is not `nether_fossil`,
        // and no fossil tag is required of a future bundle
        // (there is no vanilla has_structure fossil tag to
        // require). Near misses fail closed on every surface
        // and never sample their way to a pass at a position.
        assert_eq!(
            EXPLICIT_STRUCTURE_BIOME_NAMES
                .iter()
                .filter(|name| **name == "fossil")
                .count(),
            1
        );
        assert_eq!(EXPLICIT_STRUCTURE_BIOME_NAMES[11], "fossil");
        assert!(
            REQUIRED_BIOME_TAGS
                .iter()
                .all(|tag| !tag.contains("fossil")),
            "no fossil tag may be required: {REQUIRED_BIOME_TAGS:?}"
        );
        for name in [
            "nether_fossil",
            "fossils",
            "Fossil",
            " fossil",
            "fossil ",
            "minecraft:fossil",
            ":fossil",
            "",
        ] {
            for biome in [2, 6, 17, 191] {
                assert!(
                    !explicit_structure_predicate(name, biome, i32::MAX),
                    "{name:?} biome={biome} must fail closed"
                );
            }
            assert!(explicit_structure_biome_set(name).is_none(), "{name:?}");
            assert!(
                cached_explicit_structure_biome_set(name).is_none(),
                "{name:?}"
            );
            let calls = std::cell::Cell::new(0);
            assert!(
                !explicit_structure_predicate_at(name, 0, 0, 0, i32::MAX, |_, _, _| {
                    calls.set(calls.get() + 1);
                    2
                }),
                "{name:?} must fail closed at position"
            );
            assert_eq!(calls.get(), 0, "{name:?} must not sample");
        }
    }

    #[test]
    fn fossil_frequency_and_height_policy_constants_are_exhaustive() {
        // The policy constants are the predicate's actual
        // inputs, pinned at their exact values: no height
        // threshold, no frequency roll, mangrove excluded.
        assert_eq!(FOSSIL_HEIGHT_THRESHOLD, None);
        assert!(!FOSSIL_FREQUENCY_ROLL_IN_PREDICATE);
        assert_eq!(FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID, 191);
        // Frequency model: placed feature, not structure-
        // region rarity — aliases track the `structures`
        // owner exactly (no duplicated literal to drift),
        // at 1 attempt/chunk x scatter 1/64.
        assert!(!FOSSIL_IS_STRUCTURE_REGION_RARITY);
        assert_eq!(
            FOSSIL_PLACED_FEATURE_ATTEMPTS_PER_CHUNK,
            crate::structures::FOSSIL_ATTEMPTS_PER_CHUNK
        );
        assert_eq!(
            FOSSIL_PLACED_FEATURE_SCATTER_NUMERATOR,
            crate::structures::FOSSIL_SCATTER_NUMERATOR
        );
        assert_eq!(
            FOSSIL_PLACED_FEATURE_SCATTER_DENOMINATOR,
            crate::structures::FOSSIL_SCATTER_DENOMINATOR
        );
        assert_eq!(FOSSIL_PLACED_FEATURE_ATTEMPTS_PER_CHUNK, 1);
        assert_eq!(FOSSIL_PLACED_FEATURE_SCATTER_NUMERATOR, 1);
        assert_eq!(FOSSIL_PLACED_FEATURE_SCATTER_DENOMINATOR, 64);
        // The production row actually consults that model:
        // spacing 1 / separation 0 (every chunk is its own
        // attempt candidate) and chance exactly 1/64, so
        // pre-gate attempt density is 1/64 per chunk — a
        // region-rarity row (spacing > 1, density
        // chance/spacing^2) fails here.
        let def = crate::structures::STRUCTURES
            .iter()
            .find(|d| d.name == "fossil")
            .unwrap();
        assert_eq!((def.spacing, def.separation), (1, 0));
        assert_eq!(
            def.chance,
            f64::from(FOSSIL_PLACED_FEATURE_ATTEMPTS_PER_CHUNK
                * FOSSIL_PLACED_FEATURE_SCATTER_NUMERATOR)
                / f64::from(FOSSIL_PLACED_FEATURE_SCATTER_DENOMINATOR)
        );
        assert_eq!(def.chance, 1.0 / 64.0);
        let set = cached_explicit_structure_biome_set("fossil").unwrap();
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![2, 6, 17]);
        assert!(!set.contains(FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID));
        // Exhaustive over biomes x heights: height never
        // decides (decision is `None` at every height) and
        // the deterministic gate passes exactly the three
        // members at every height — no frequency thinning,
        // no height rescue/rejection, mangrove never passes.
        for height in [i32::MIN, -64, 0, 59, 60, 61, 62, 63, 64, 320, i32::MAX] {
            assert_eq!(
                structure_height_decision("fossil", height),
                None,
                "height={height}"
            );
            let passes: Vec<i32> = (-1..=200)
                .filter(|biome| {
                    explicit_structure_predicate("fossil", *biome, height)
                })
                .collect();
            assert_eq!(passes, vec![2, 6, 17], "height={height}");
        }
    }

    #[test]
    fn fossil_at_position_samples_once_and_height_never_decides() {
        // Per-position form: fossil is a biome-deciding arm,
        // so `biome_at` is called exactly once with the exact
        // candidate position, while `height` (and the sample
        // `y`) never decide — a desert-hills candidate at
        // the lowest height passes, a mangrove-swamp
        // candidate at the highest height does not.
        let sampled = std::cell::Cell::new(None::<(i32, i32, i32)>);
        let calls = std::cell::Cell::new(0);
        assert!(explicit_structure_predicate_at(
            "fossil",
            -17,
            -64,
            33,
            i32::MIN,
            |x, y, z| {
                calls.set(calls.get() + 1);
                sampled.set(Some((x, y, z)));
                17
            },
        ));
        assert_eq!(calls.get(), 1, "fossil samples exactly once");
        assert_eq!(sampled.get(), Some((-17, -64, 33)));

        let sampled = std::cell::Cell::new(None::<(i32, i32, i32)>);
        let calls = std::cell::Cell::new(0);
        assert!(!explicit_structure_predicate_at(
            "fossil",
            8,
            320,
            -8,
            i32::MAX,
            |x, y, z| {
                calls.set(calls.get() + 1);
                sampled.set(Some((x, y, z)));
                191
            },
        ));
        assert_eq!(calls.get(), 1, "fossil samples exactly once");
        assert_eq!(sampled.get(), Some((8, 320, -8)));
    }

    #[test]
    fn fossil_exhaustive_contiguous_height_sweep_pins_members_and_mangrove() {
        // Contiguous exhaustive height pin (not just sampled
        // thresholds): at EVERY height in the world range,
        // plus just-outside and extreme heights, fossil passes
        // exactly [2, 6, 17] over the full biome sweep and
        // mangrove_swamp=191 never passes. A single-height
        // special case, borrowed village/ruined_portal
        // threshold, or height rescue of mangrove fails here.
        for height in (-64..=320).chain([i32::MIN, -65, 321, i32::MAX]) {
            assert_eq!(
                structure_height_decision("fossil", height),
                None,
                "height={height}"
            );
            for biome in [2, 6, 17] {
                assert!(
                    explicit_structure_predicate("fossil", biome, height),
                    "member biome={biome} height={height}"
                );
            }
            assert!(
                !explicit_structure_predicate(
                    "fossil",
                    FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID,
                    height
                ),
                "mangrove height={height}"
            );
            let passes: Vec<i32> = (-1..=200)
                .filter(|biome| {
                    explicit_structure_predicate("fossil", *biome, height)
                })
                .collect();
            assert_eq!(passes, vec![2, 6, 17], "height={height}");
        }
    }

    #[test]
    fn fossil_gate_is_position_and_call_order_independent() {
        // Fossil frequency is placed-feature scatter owned
        // by `structures`, NOT structure-region rarity, so
        // neither candidate position nor call history may
        // thin this gate: the same sampled biome gives the
        // same answer at every x/y/z (chunk boundaries,
        // negatives, extremes), at every height, however
        // often and however interleaved with other gates it
        // is asked, always equal to the scalar predicate,
        // sampling exactly once at the exact position. A
        // spacing/separation/salt leg or a stateful 1/64
        // roll sneaking into the predicate fails here.
        let cached = cached_explicit_structure_biome_set("fossil").unwrap();
        for biome in [2, 6, 17, 191, 0, -1] {
            let expected = [2, 6, 17].contains(&biome);
            for (x, y, z) in [
                (0, 0, 0),
                (15, 63, 15),
                (16, 64, 16),
                (-16, -64, -16),
                (-17, 320, 31),
                (i32::MIN, 0, i32::MAX),
                (i32::MAX, 0, i32::MIN),
            ] {
                for height in [i32::MIN, -64, 61, 64, 320, i32::MAX] {
                    let calls = std::cell::Cell::new(0);
                    assert_eq!(
                        explicit_structure_predicate_at(
                            "fossil",
                            x,
                            y,
                            z,
                            height,
                            |sx, sy, sz| {
                                calls.set(calls.get() + 1);
                                assert_eq!((sx, sy, sz), (x, y, z));
                                biome
                            },
                        ),
                        expected,
                        "biome={biome} pos=({x},{y},{z}) height={height}"
                    );
                    assert_eq!(calls.get(), 1, "fossil samples once");
                    assert_eq!(
                        explicit_structure_predicate("fossil", biome, height),
                        expected,
                        "scalar biome={biome} height={height}"
                    );
                    // Interleaving other gates must not move
                    // fossil's answer (no shared call state).
                    let _ =
                        explicit_structure_predicate("village", biome, height);
                    let _ =
                        explicit_structure_predicate("witch_hut", 191, height);
                    assert_eq!(
                        explicit_structure_predicate("fossil", biome, height),
                        expected,
                        "interleaved biome={biome} height={height}"
                    );
                }
            }
        }
        // Repeated asking never thins a member, never
        // rescues mangrove, and the cached set is the same
        // allocation every time (no per-call rebuild/roll).
        for _ in 0..128 {
            assert!(explicit_structure_predicate("fossil", 6, 63));
            assert!(!explicit_structure_predicate(
                "fossil",
                FOSSIL_EXCLUDED_MANGROVE_SWAMP_BIOME_ID,
                63
            ));
            assert!(std::ptr::eq(
                cached,
                cached_explicit_structure_biome_set("fossil").unwrap()
            ));
        }
    }

    #[test]
    fn fossil_overlap_with_every_explicit_structure_is_exact() {
        // Full cross-structure overlap matrix, not just the
        // witch_hut/desert_temple pairs pinned above: desert=2
        // is shared with village, desert_temple and
        // pillager_outpost; plain swamp=6 only with witch_hut;
        // desert_hills=17 is fossil-only among ALL explicit
        // structure gates; every other gate (trail_ruins and
        // its mangrove extra included) is disjoint from
        // fossil. A member leaking into another gate, or
        // another gate's member leaking into fossil, fails
        // here even if fossil's own [2, 6, 17] pin stays green.
        let fossil = explicit_structure_biome_set("fossil").unwrap().unwrap();
        let expected: Vec<(&str, Vec<i32>)> = vec![
            ("village", vec![2]),
            ("desert_temple", vec![2]),
            ("jungle_temple", vec![]),
            ("pillager_outpost", vec![2]),
            ("woodland_mansion", vec![]),
            ("ocean_monument", vec![]),
            ("ocean_ruin", vec![]),
            ("shipwreck", vec![]),
            ("igloo", vec![]),
            ("witch_hut", vec![6]),
            ("trail_ruins", vec![]),
            ("fossil", vec![2, 6, 17]),
            ("buried_treasure", vec![]),
        ];
        assert_eq!(
            EXPLICIT_STRUCTURE_BIOME_NAMES.len(),
            expected.len(),
            "every explicit structure is in the overlap matrix"
        );
        for (name, overlap) in &expected {
            assert!(
                EXPLICIT_STRUCTURE_BIOME_NAMES.contains(name),
                "{name} listed"
            );
            let other =
                explicit_structure_biome_set(name).unwrap().unwrap();
            assert_eq!(
                fossil
                    .as_set()
                    .intersection(other.as_set())
                    .copied()
                    .collect::<Vec<_>>(),
                *overlap,
                "fossil/{name} overlap"
            );
            if *name != "fossil" {
                assert!(
                    !other.contains(17),
                    "desert_hills=17 is fossil-only, not {name}"
                );
            }
        }
        // Predicate-level co-pass at a height passing every
        // height gate (320): exactly these gates pass each
        // fossil member, and mangrove passes witch_hut +
        // trail_ruins but never fossil.
        for (biome, passing) in [
            (2, vec!["village", "desert_temple", "pillager_outpost", "fossil"]),
            (6, vec!["witch_hut", "fossil"]),
            (17, vec!["fossil"]),
            (191, vec!["witch_hut", "trail_ruins"]),
        ] {
            let actual: Vec<&str> = EXPLICIT_STRUCTURE_BIOME_NAMES
                .iter()
                .copied()
                .filter(|name| {
                    explicit_structure_predicate(name, biome, 320)
                })
                .collect();
            assert_eq!(actual, passing, "biome={biome} co-pass");
        }
    }

    #[test]
    fn fossil_biome_set_has_one_production_definition_and_arm() {
        // Single-owner source pin: the behavioural pins
        // above would stay green if a second fossil
        // membership list appeared beside the const and
        // the resolver quietly switched to it, so pin
        // the definition site itself -- exactly one
        // fossil biome-id const, carrying exactly
        // desert=2, swamp=6, desert_hills=17, and exactly
        // one resolver arm answering `fossil` from that
        // const. Needles are split so this test's own
        // source cannot satisfy or inflate the counts.
        let src = include_str!("biome_predicate.rs");
        assert_eq!(
            src.matches(concat!("const ", "EXPLICIT_FOSSIL_"))
                .count(),
            1,
            "exactly one fossil biome-id const"
        );
        assert_eq!(
            src.matches(concat!("&[2, 6, ", "17];")).count(),
            1,
            "fossil set literal defined once"
        );
        let arm = format!(
            "\"fossil\" => {},",
            concat!("EXPLICIT_FOSSIL_", "STRUCTURE_BIOME_IDS")
        );
        assert_eq!(
            src.matches(&arm).count(),
            1,
            "exactly one fossil resolver arm"
        );
        // The one definition is the set itself, in
        // order, with mangrove_swamp=191 excluded.
        assert_eq!(
            EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS,
            &[2, 6, 17][..]
        );
        assert!(
            !EXPLICIT_FOSSIL_STRUCTURE_BIOME_IDS.contains(&191),
            "mangrove_swamp is not a fossil biome"
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod vanilla_membership_diff_pin_tests {
    use super::*;

    fn diff(explicit: &BedrockBiomeSet, vanilla: &[i32]) -> (Vec<i32>, Vec<i32>) {
        let explicit: BTreeSet<i32> = explicit.iter().collect();
        let vanilla: BTreeSet<i32> = vanilla.iter().copied().collect();
        (
            explicit.difference(&vanilla).copied().collect(),
            vanilla.difference(&explicit).copied().collect(),
        )
    }

    fn assert_names(pairs: &[(i32, &str)]) {
        for (id, name) in pairs {
            assert!(
                crate::biome_params::BEDROCK_BIOME_NAMES
                    .iter()
                    .any(|pair| *pair == (*id, *name)),
                "provenance {id} {name}"
            );
        }
    }

    #[test]
    fn trail_ruins_explicit_set_is_vanilla_bedrock_plus_four() {
        // Vanilla Bedrock `#minecraft:has_structure_trail_ruins`
        // has 6 members, under legacy Bedrock names:
        // birch_forest=27, cold_taiga=snowy_taiga=30,
        // jungle=21, mega_taiga=old_growth_pine_taiga=32,
        // redwood_taiga_mutated=old_growth_spruce_taiga=160,
        // taiga=5 (ids/names per BEDROCK_BIOME_NAMES).
        // The explicit production set is a strict superset:
        // exactly +4, nothing vanilla missing. The 4 extras
        // are NOT vanilla trail-ruins biomes; they are kept
        // (not silently deleted) until Bedrock placement data
        // or a phone test proves whether they are deliberate
        // Bedrock behaviour or over-generation. Do not claim
        // this set is the vanilla tag, and do not shrink it
        // on this pin alone.
        let vanilla_bedrock = VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS;
        // Exact partition pin: literal ids, so moving an id
        // between base and extra (union/lengths unchanged)
        // or swapping an extra for another biome fails here,
        // not just a size change.
        assert_eq!(vanilla_bedrock, [5, 21, 27, 30, 32, 160].as_slice());
        assert_eq!(TRAIL_RUINS_EXTRA_BIOME_IDS, [4, 12, 48, 191].as_slice());
        assert_names(&[
            (5, "taiga"),
            (21, "jungle"),
            (27, "birch_forest"),
            (30, "snowy_taiga"),
            (32, "old_growth_pine_taiga"),
            (160, "old_growth_spruce_taiga"),
            // The +4 extras:
            (4, "forest"),
            (12, "snowy_plains"),
            (48, "bamboo_jungle"),
            (191, "mangrove_swamp"),
        ]);
        let explicit = cached_explicit_structure_biome_set("trail_ruins").unwrap();
        assert_eq!(TRAIL_RUINS_EXTRA_BIOME_IDS.len(), 4);
        assert_eq!(
            explicit.len(),
            vanilla_bedrock.len() + TRAIL_RUINS_EXTRA_BIOME_IDS.len()
        );
        let (extra, missing) = diff(explicit, vanilla_bedrock);
        assert_eq!(extra, vec![4, 12, 48, 191], "+4 vs vanilla Bedrock");
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
        assert_eq!(missing, Vec::<i32>::new(), "no vanilla member missing");
        // Output effect through the production predicate:
        // every vanilla member and every pinned extra passes;
        // the Java-only member below does not.
        for biome in vanilla_bedrock.iter().chain(extra.iter()) {
            assert!(
                explicit_structure_predicate("trail_ruins", *biome, 100),
                "trail_ruins biome={biome}"
            );
        }
        // Trail/mountain partition literal pin: the two
        // base+extra unions are exact sorted literals, each
        // base is disjoint from its extra, and the unions
        // are disjoint from each other -- so an id moved
        // between base/extra, duplicated across the
        // partition, or added to both gates fails here even
        // if every length/diff above still balances.
        // Cross-negatives through both production gates.
        let trail_union: Vec<i32> = explicit.iter().collect();
        assert_eq!(
            trail_union,
            vec![4, 5, 12, 21, 27, 30, 32, 48, 160, 191]
        );
        let base: BTreeSet<i32> = vanilla_bedrock.iter().copied().collect();
        let extra_set: BTreeSet<i32> =
            TRAIL_RUINS_EXTRA_BIOME_IDS.iter().copied().collect();
        assert!(base.is_disjoint(&extra_set), "trail base/extra overlap");
        let mountain = explicit_mountain_ore_set().unwrap();
        let mountain_union: Vec<i32> = mountain.iter().collect();
        assert_eq!(
            mountain_union,
            vec![3, 34, 131, 182, 183, 184, 185, 186, 189, 192]
        );
        let mountain_base: BTreeSet<i32> =
            VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS.iter().copied().collect();
        let mountain_extra: BTreeSet<i32> =
            MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS
                .iter()
                .copied()
                .collect();
        assert!(
            mountain_base.is_disjoint(&mountain_extra),
            "mountain base/extra overlap"
        );
        let trail_set: BTreeSet<i32> = trail_union.iter().copied().collect();
        let mountain_set: BTreeSet<i32> =
            mountain_union.iter().copied().collect();
        assert!(
            trail_set.is_disjoint(&mountain_set),
            "trail/mountain partition overlap"
        );
        for biome in &mountain_union {
            assert!(
                !explicit_structure_predicate("trail_ruins", *biome, 100),
                "mountain biome={biome} must not pass trail_ruins"
            );
        }
        for biome in &trail_union {
            assert!(
                !explicit_ore_gate_allows(Some("mountains"), *biome),
                "trail biome={biome} must not pass mountains"
            );
        }
        // Exhaustive partition classification: each union is
        // exactly base | extra (constructed set equality, not
        // only the literals above), sizes add with no hidden
        // dedup, and over every id in range plus extremes a
        // biome is in at most one of the four parts, in a
        // union iff in exactly one of its parts, and the two
        // production gates answer iff their union contains it
        // -- never both gates, never a third source.
        assert_eq!(
            base.union(&extra_set).copied().collect::<BTreeSet<_>>(),
            trail_set,
            "trail union == base | extra"
        );
        assert_eq!(
            mountain_base
                .union(&mountain_extra)
                .copied()
                .collect::<BTreeSet<_>>(),
            mountain_set,
            "mountain union == base | extra"
        );
        assert_eq!(base.len() + extra_set.len(), trail_set.len());
        assert_eq!(
            mountain_base.len() + mountain_extra.len(),
            mountain_set.len()
        );
        let (mut trail_seen, mut mountain_seen) = (0usize, 0usize);
        for biome in (-1..=200).chain([201, 9999, i32::MIN, i32::MAX]) {
            let parts = [
                base.contains(&biome),
                extra_set.contains(&biome),
                mountain_base.contains(&biome),
                mountain_extra.contains(&biome),
            ];
            assert!(
                parts.iter().filter(|part| **part).count() <= 1,
                "partition parts overlap biome={biome}"
            );
            assert_eq!(
                trail_set.contains(&biome),
                parts[0] ^ parts[1],
                "trail partition biome={biome}"
            );
            assert_eq!(
                mountain_set.contains(&biome),
                parts[2] ^ parts[3],
                "mountain partition biome={biome}"
            );
            assert_eq!(
                explicit.contains(biome),
                trail_set.contains(&biome),
                "trail set biome={biome}"
            );
            assert_eq!(
                mountain.contains(biome),
                mountain_set.contains(&biome),
                "mountain set biome={biome}"
            );
            assert_eq!(
                explicit_structure_predicate("trail_ruins", biome, 100),
                trail_set.contains(&biome),
                "trail gate biome={biome}"
            );
            assert_eq!(
                explicit_ore_gate_allows(Some("mountains"), biome),
                mountain_set.contains(&biome),
                "mountain gate biome={biome}"
            );
            assert!(
                !(trail_set.contains(&biome)
                    && mountain_set.contains(&biome)),
                "trail/mountain both biome={biome}"
            );
            trail_seen += usize::from(trail_set.contains(&biome));
            mountain_seen += usize::from(mountain_set.contains(&biome));
        }
        assert_eq!(trail_seen, trail_set.len(), "trail exhaustive count");
        assert_eq!(
            mountain_seen,
            mountain_set.len(),
            "mountain exhaustive count"
        );
    }

    #[test]
    fn mountain_ore_set_is_vanilla_bedrock_mountains_plus_three() {
        // Vanilla Bedrock `#minecraft:mountains` has 7
        // members: jagged_peaks=182, frozen_peaks=183,
        // snowy_slopes=184, grove=185, meadow=186,
        // stony_peaks=189, cherry_grove=192. The explicit
        // mountain ore gate (emerald/infested) is a strict
        // superset: exactly +3, nothing vanilla missing.
        // Unlike the trail-ruins extras, this +3 is the
        // windswept-hills trio, which IS vanilla emerald-ore
        // territory (vanilla emerald generates in the 7
        // mountain biomes plus these 3) — so swapping this
        // gate for a resolved `mountains` tag would silently
        // drop emerald/infested placement from all three.
        // Keep the trio; a tag swap must union them back in.
        let vanilla_bedrock_mountains = VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS;
        // Exact partition pin, as for trail ruins above.
        assert_eq!(
            vanilla_bedrock_mountains,
            [182, 183, 184, 185, 186, 189, 192].as_slice()
        );
        assert_eq!(MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS, [3, 34, 131].as_slice());
        assert_names(&[
            (182, "jagged_peaks"),
            (183, "frozen_peaks"),
            (184, "snowy_slopes"),
            (185, "grove"),
            (186, "meadow"),
            (189, "stony_peaks"),
            (192, "cherry_grove"),
            // The +3 extras:
            (3, "windswept_hills"),
            (34, "windswept_forest"),
            (131, "windswept_gravelly_hills"),
        ]);
        let explicit = explicit_mountain_ore_set().unwrap();
        assert_eq!(MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS.len(), 3);
        assert_eq!(
            explicit.len(),
            vanilla_bedrock_mountains.len()
                + MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS.len()
        );
        let (extra, missing) = diff(&explicit, vanilla_bedrock_mountains);
        assert_eq!(extra, vec![3, 34, 131], "+3 vs vanilla Bedrock mountains");
        assert_eq!(missing, Vec::<i32>::new(), "no vanilla member missing");
        // Same diff through the cached set and ore-loop gate
        // production actually queries.
        let cached = cached_explicit_ore_gate_set("mountains").unwrap();
        assert_eq!(diff(cached, vanilla_bedrock_mountains), (extra.clone(), missing));
        for biome in vanilla_bedrock_mountains.iter().chain(extra.iter()) {
            assert!(
                explicit_ore_gate_allows(Some("mountains"), *biome),
                "mountains biome={biome}"
            );
        }
        // Cross-negatives: the windswept extra is
        // mountains-only. No mountain member (base or the
        // [3, 34, 131] extra) passes the badlands ore gate,
        // and no badlands member passes mountains -- a
        // swapped/merged gate set, or the trio copied into
        // the wrong gate, fails here even if each gate's
        // own positive membership above still passes.
        // Checked through the explicit sets, the cached
        // sets, the centre gate, and the per-position
        // production gate the ore loop actually calls.
        assert_eq!(
            EXPLICIT_BADLANDS_ORE_BIOME_IDS,
            [37, 38, 39, 165].as_slice()
        );
        let badlands = explicit_badlands_ore_set().unwrap();
        let badlands_cached =
            cached_explicit_ore_gate_set("badlands").unwrap();
        let mountain_set: BTreeSet<i32> = explicit.iter().collect();
        let badlands_set: BTreeSet<i32> = badlands.iter().collect();
        assert!(
            mountain_set.is_disjoint(&badlands_set),
            "mountain/badlands ore gates overlap"
        );
        for biome in vanilla_bedrock_mountains
            .iter()
            .chain(MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS.iter())
        {
            assert!(!badlands.contains(*biome), "badlands set {biome}");
            assert!(
                !badlands_cached.contains(*biome),
                "badlands cached {biome}"
            );
            assert!(
                !explicit_ore_gate_allows(Some("badlands"), *biome),
                "mountain biome={biome} must not pass badlands"
            );
            assert!(
                !explicit_ore_gate_allows_at(
                    Some("badlands"),
                    0,
                    64,
                    0,
                    |_, _, _| *biome
                ),
                "mountain biome={biome} must not pass badlands at"
            );
        }
        for biome in EXPLICIT_BADLANDS_ORE_BIOME_IDS {
            assert!(!explicit.contains(*biome), "mountain set {biome}");
            assert!(!cached.contains(*biome), "mountain cached {biome}");
            assert!(
                !explicit_ore_gate_allows(Some("mountains"), *biome),
                "badlands biome={biome} must not pass mountains"
            );
            assert!(
                !explicit_ore_gate_allows_at(
                    Some("mountains"),
                    0,
                    64,
                    0,
                    |_, _, _| *biome
                ),
                "badlands biome={biome} must not pass mountains at"
            );
        }
        // Mountain-sounding non-members stay out of the
        // mountains gate specifically: 13 `snowy_mountains`
        // and the fourth windswept biome, 163
        // `windswept_savanna` -- the extra is exactly the
        // trio above, not every windswept/mountain name.
        for biome in [13, 163] {
            assert!(!explicit.contains(biome), "mountain set {biome}");
            assert!(
                !explicit_ore_gate_allows(Some("mountains"), biome),
                "non-member biome={biome} must not pass mountains"
            );
            assert!(
                !explicit_ore_gate_allows_at(
                    Some("mountains"),
                    0,
                    64,
                    0,
                    |_, _, _| biome
                ),
                "non-member biome={biome} must not pass mountains at"
            );
        }
        // And the trio itself passes the per-position
        // production gate, so the negatives above cannot
        // pass vacuously via a gate that rejects the extra.
        for biome in MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS {
            assert!(
                explicit_ore_gate_allows_at(
                    Some("mountains"),
                    0,
                    64,
                    0,
                    |_, _, _| *biome
                ),
                "windswept extra biome={biome} must pass mountains at"
            );
        }
    }


    #[test]
    fn mountain_membership_partition_classifies_every_id_once_at_every_gate() {
        // Partition pin, not just union membership: the
        // pins above prove the 10-id union exhaustively
        // at the fresh/cached/centre gates and spot-check
        // the per-position gate (trio, badlands,
        // non-members), but no pin carries each id's
        // CLASS -- vanilla base (7), windswept extra
        // (3), or neither -- through every entry point
        // for every id. An id silently moving between
        // base and extra (union unchanged), a duplicate
        // inside a const slice (set dedup hides it), or
        // the candidate/cell gates answering a different
        // class than the centre gate would pass those.
        // So: literal parts, strictly increasing (no
        // in-slice duplicate), disjoint, sizes add to
        // the union with no hidden dedup, and over the
        // full id range plus extremes every id lands in
        // exactly one class and all five entry points
        // (fresh set, cached set, centre gate,
        // per-position gate, vein-cell gate) agree with
        // that class -- member iff base xor extra.
        let base_ids = VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS;
        let extra_ids = MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS;
        assert_eq!(base_ids, [182, 183, 184, 185, 186, 189, 192].as_slice());
        assert_eq!(extra_ids, [3, 34, 131].as_slice());
        for part in [base_ids, extra_ids] {
            assert!(
                part.windows(2).all(|w| w[0] < w[1]),
                "mountain part not strictly increasing: {part:?}"
            );
        }
        let base: BTreeSet<i32> = base_ids.iter().copied().collect();
        let extra: BTreeSet<i32> = extra_ids.iter().copied().collect();
        assert_eq!(base.len(), base_ids.len(), "base duplicate hidden");
        assert_eq!(extra.len(), extra_ids.len(), "extra duplicate hidden");
        assert!(base.is_disjoint(&extra), "mountain base/extra overlap");
        let fresh = explicit_mountain_ore_set().unwrap();
        let cached = cached_explicit_ore_gate_set("mountains").unwrap();
        assert_eq!(&fresh, cached, "fresh/cached mountain sets differ");
        assert_eq!(fresh.len(), base.len() + extra.len());
        assert_eq!(
            fresh.iter().collect::<Vec<_>>(),
            vec![3, 34, 131, 182, 183, 184, 185, 186, 189, 192]
        );
        let (mut base_seen, mut extra_seen, mut neither_seen) =
            (0usize, 0usize, 0usize);
        for biome in (-2..=210).chain([i32::MIN, i32::MAX]) {
            let in_base = base.contains(&biome);
            let in_extra = extra.contains(&biome);
            let neither = !in_base && !in_extra;
            assert_eq!(
                [in_base, in_extra, neither]
                    .iter()
                    .filter(|class| **class)
                    .count(),
                1,
                "mountain partition class biome={biome}"
            );
            let member = in_base ^ in_extra;
            assert_eq!(member, !neither, "mountain class biome={biome}");
            base_seen += usize::from(in_base);
            extra_seen += usize::from(in_extra);
            neither_seen += usize::from(neither);
            assert_eq!(fresh.contains(biome), member, "fresh {biome}");
            assert_eq!(cached.contains(biome), member, "cached {biome}");
            assert_eq!(
                explicit_ore_gate_allows(Some("mountains"), biome),
                member,
                "centre gate biome={biome}"
            );
            // Per-position production gate: sampler called
            // exactly once with the exact candidate
            // position, answer is this id's class.
            let calls = std::cell::Cell::new(0usize);
            let seen = std::cell::Cell::new((0, 0, 0));
            assert_eq!(
                explicit_ore_gate_allows_at(
                    Some("mountains"),
                    11,
                    -37,
                    -5,
                    |x, y, z| {
                        calls.set(calls.get() + 1);
                        seen.set((x, y, z));
                        biome
                    }
                ),
                member,
                "position gate biome={biome}"
            );
            assert_eq!(calls.get(), 1, "position sampler biome={biome}");
            assert_eq!(seen.get(), (11, -37, -5), "position biome={biome}");
            // Vein-cell gate: a sampled cave biome decides
            // alone in the same class; the surface leg is
            // never sampled behind a `Some` cave answer.
            let cave_calls = std::cell::Cell::new(0usize);
            let surface_calls = std::cell::Cell::new(0usize);
            assert_eq!(
                explicit_ore_gate_allows_cell(
                    Some("mountains"),
                    11,
                    -37,
                    -5,
                    |x, y, z| {
                        cave_calls.set(cave_calls.get() + 1);
                        assert_eq!((x, y, z), (11, -37, -5));
                        Some(biome)
                    },
                    |_, _, _| {
                        surface_calls.set(surface_calls.get() + 1);
                        i32::MIN
                    }
                ),
                member,
                "cell gate biome={biome}"
            );
            assert_eq!(cave_calls.get(), 1, "cell cave biome={biome}");
            assert_eq!(surface_calls.get(), 0, "cell surface biome={biome}");
        }
        // Class counts over the swept range: exactly the
        // 7 base + 3 extra, everything else neither --
        // no class gains or loses an id at the edges.
        assert_eq!((base_seen, extra_seen, neither_seen), (7, 3, 205));
    }
    #[test]
    fn java_shaped_tags_are_not_membership_preserving_swaps() {
        // The +4/+3 pins above are against the Bedrock tags.
        // A future Java-shaped tag bundle differs again, so
        // neither swap is membership-preserving:
        // - Java `#minecraft:has_structure/trail_ruins` (6)
        //   names old_growth_birch_forest=155 where Bedrock
        //   names birch_forest=27: vs the explicit set that
        //   is 5 extra (4/12/27/48/191) and 1 missing (155),
        //   net +4 by size but not a superset.
        // - Java `#minecraft:is_mountain` (6) omits grove=185
        //   (Java files grove under is_forest): vs the
        //   explicit ore gate that is 4 extra (3/34/131/185),
        //   net +4, not the Bedrock +3.
        // Whoever lands tag data must pick the edition
        // deliberately and update these pins in that change;
        // resolving a Java tag and calling it equivalent
        // would move trail ruins out of birch forest into
        // old-growth birch, and drop grove emerald/infested.
        assert_names(&[(155, "old_growth_birch_forest")]);
        let trail = cached_explicit_structure_biome_set("trail_ruins").unwrap();
        let (extra, missing) = diff(trail, &[5, 21, 30, 32, 155, 160]);
        assert_eq!(extra, vec![4, 12, 27, 48, 191]);
        assert_eq!(missing, vec![155]);
        assert!(!explicit_structure_predicate("trail_ruins", 155, 100));

        let mountain = explicit_mountain_ore_set().unwrap();
        let (extra, missing) = diff(&mountain, &[182, 183, 184, 186, 189, 192]);
        assert_eq!(extra, vec![3, 34, 131, 185]);
        assert_eq!(missing, Vec::<i32>::new());
        assert!(explicit_ore_gate_allows(Some("mountains"), 185));
    }
}

/// Per-candidate-position structure gate:
/// [`explicit_structure_predicate`] evaluated on the biome
/// AT the candidate position `(x, y, z)`, not on a
/// chunk-centre / start-column biome. This is the
/// structure counterpart of [`explicit_ore_gate_allows_at`]
/// and is PRODUCTION-CALLED: the integrator wired
/// `src/structures.rs::structure_predicate` to delegate
/// here with each candidate position and a Y-aware sampler
/// (placement gate + woodland-mansion radius samples;
/// source-pinned by
/// `explicit_structure_predicate_production_called_in_structures_source`
/// below). Explicit-id membership only — still not a
/// vanilla-tag / six-rule-complete claim.
///
/// `height` stays a separate input: it is the terrain
/// height at the candidate column (the strict village /
/// pillager_outpost / ruined_portal thresholds apply to
/// it), while `y` is only the sampling Y handed to
/// `biome_at` (e.g. the structure origin / quart depth for
/// `trial_chambers`' deep_dark negation). The two are
/// deliberately not conflated: a village candidate sampled
/// at a deep `y` still passes on a surface `height`, and a
/// high `y` never rescues a failing `height`.
/// `biome_at` is the caller's position biome query and MUST
/// be Y-aware (the biome told at that depth, falling back
/// to the surface column), not a surface-only
/// `biome_at(x, z)`: it is called with the exact
/// `(x, y, z)` given. Contract, pinned by the tests below:
/// - biome-deciding arms (every
///   [`EXPLICIT_STRUCTURE_BIOME_NAMES`] entry past its
///   height threshold, plus `ancient_city` deep_dark-only,
///   `mineshaft` overworld-only, and `trial_chambers`):
///   `biome_at` is called exactly once, with the exact
///   position, and the answer is
///   [`explicit_structure_predicate`] on the sampled
///   biome — this function adds sampling, never a second
///   membership/height definition;
/// - arms already decided without a biome
///   (`ruined_portal` height-only, village at height
///   `<= 61`, pillager_outpost at height `<= 63`) and
///   unknown names (fail closed) answer WITHOUT calling
///   `biome_at`, so decided candidates pay no biome
///   sampling and a typo'd name cannot sample its way to
///   a pass.
pub(crate) fn explicit_structure_predicate_at<F>(
    name: &str,
    x: i32,
    y: i32,
    z: i32,
    height: i32,
    biome_at: F,
) -> bool
where
    F: FnOnce(i32, i32, i32) -> i32,
{
    // Height first, explicitly (see
    // `structure_height_decision`): height-decided arms
    // answer here without sampling, whatever order the
    // biome arms below are in.
    if let Some(decided) = structure_height_decision(name, height) {
        return decided;
    }
    match name {
        "ancient_city" | "mineshaft" | "trial_chambers" => {
            explicit_structure_predicate(name, biome_at(x, y, z), height)
        }
        _ if cached_explicit_structure_biome_set(name).is_none() => false,
        _ => explicit_structure_predicate(name, biome_at(x, y, z), height),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod height_gate_before_biome_match_tests {
    use super::{
        cached_explicit_structure_biome_set, explicit_structure_predicate,
        explicit_structure_predicate_at, structure_height_decision,
        EXPLICIT_STRUCTURE_BIOME_NAMES,
    };
    use std::cell::Cell;

    // Every name the gate knows, plus unknown / near-miss
    // names that must fail closed.
    const NAMES: &[&str] = &[
        "village",
        "desert_temple",
        "jungle_temple",
        "pillager_outpost",
        "woodland_mansion",
        "ocean_monument",
        "ocean_ruin",
        "shipwreck",
        "igloo",
        "witch_hut",
        "trail_ruins",
        "fossil",
        "buried_treasure",
        "ruined_portal",
        "ancient_city",
        "mineshaft",
        "trial_chambers",
        "stronghold",
        "",
        " village",
        "village ",
        "Village",
        "pillager-outpost",
        "ruined-portal",
        "ancient-city",
        "mineshafts",
        "trial-chambers",
        "minecraft:village",
        "minecraft:ruined_portal",
        "pillager_outpost ",
        " ruined_portal",
    ];
    // Below / at / above every strict threshold (59, 61,
    // 63), plus extremes that must not wrap.
    const HEIGHTS: &[i32] = &[
        i32::MIN, -64, 0, 58, 59, 60, 61, 62, 63, 64, 65, 100, i32::MAX,
    ];

    #[test]
    fn height_decision_pins_every_name_and_height() {
        // The explicit pre-biome-match decision, exhaustively:
        // only village / pillager_outpost failures and
        // ruined_portal (either way) are height-decided;
        // every other name/height defers to the biome match.
        for name in NAMES {
            for height in HEIGHTS {
                let expected = match (*name, *height) {
                    ("village", height) if height <= 61 => Some(false),
                    ("pillager_outpost", height) if height <= 63 => {
                        Some(false)
                    }
                    ("ruined_portal", height) => Some(height > 59),
                    _ => None,
                };
                assert_eq!(
                    structure_height_decision(name, *height),
                    expected,
                    "{name} height={height}"
                );
            }
        }
    }

    #[test]
    fn predicate_exhaustive_over_names_biomes_and_heights() {
        // Current behaviour pinned independently of arm
        // order: height gates are strict and conjunctive
        // with membership, ruined_portal is height-only,
        // ancient_city deep_dark-only / mineshaft overworld-only,
        // trial_chambers is biome != 190, other listed
        // structures are pure membership, unknown names
        // always false. A biome-arm reorder that dropped a
        // height gate (e.g. village answering through the
        // generic cached-set arm at height <= 61) fails here
        // for every member biome.
        assert_eq!(
            EXPLICIT_STRUCTURE_BIOME_NAMES.len(),
            13,
            "NAMES must cover every biome-gated structure"
        );
        for name in EXPLICIT_STRUCTURE_BIOME_NAMES {
            assert!(NAMES.contains(name), "{name} missing from NAMES");
        }
        for name in NAMES {
            let member = |biome: i32| {
                cached_explicit_structure_biome_set(name)
                    .is_some_and(|set| set.contains(biome))
            };
            for biome in (-2..=200).chain([i32::MIN, i32::MAX]) {
                for height in HEIGHTS {
                    let expected = match *name {
                        "village" => member(biome) && *height > 61,
                        "pillager_outpost" => {
                            member(biome) && *height > 63
                        }
                        "ruined_portal" => *height > 59,
                        "ancient_city" => biome == 190,
                        "mineshaft" => {
                            crate::biome_params::BEDROCK_DEFINITION_BIOMES
                                .iter()
                                .any(|(id, _)| *id == biome)
                                && ![8, 9, 178, 179, 180, 181].contains(&biome)
                        }
                        "trial_chambers" => biome != 190,
                        _ => member(biome),
                    };
                    assert_eq!(
                        explicit_structure_predicate(name, biome, *height),
                        expected,
                        "{name} biome={biome} height={height}"
                    );
                }
            }
        }
    }

    #[test]
    fn predicate_at_exhaustive_sampling_and_answers() {
        // Same pin through the per-position form: the answer
        // always equals the biome form on the sampled biome,
        // and sampling happens exactly once only for
        // biome-deciding arms — never for height-decided,
        // unknown names, at any height.
        for name in NAMES {
            for height in HEIGHTS {
                for sampled in [1, 37, 190, i32::MIN, i32::MAX] {
                    let calls = Cell::new(0);
                    let answer = explicit_structure_predicate_at(
                        name,
                        3,
                        -40,
                        5,
                        *height,
                        |x, y, z| {
                            assert_eq!((x, y, z), (3, -40, 5));
                            calls.set(calls.get() + 1);
                            sampled
                        },
                    );
                    assert_eq!(
                        answer,
                        explicit_structure_predicate(name, sampled, *height),
                        "{name} sampled={sampled} height={height}"
                    );
                    let decided_without_biome =
                        matches!(*name, "ruined_portal") || (*name == "village" && *height <= 61)
                        || (*name == "pillager_outpost" && *height <= 63)
                        || (!EXPLICIT_STRUCTURE_BIOME_NAMES.contains(name)
                            && !matches!(
                                *name,
                                "ancient_city"
                                    | "mineshaft"
                                    | "trial_chambers"
                            ));
                    assert_eq!(
                        calls.get(),
                        if decided_without_biome { 0 } else { 1 },
                        "{name} sampled={sampled} height={height}"
                    );
                }
            }
        }
    }

    #[test]
    fn height_names_cover_every_production_structure_once() {
        // NAMES is hand-written; tie it to the production
        // table so a structure added to `STRUCTURES`
        // without a height-decision pin (or a duplicate /
        // stale NAMES entry) fails here instead of
        // silently answering through an unpinned arm.
        use std::collections::BTreeSet;
        let names: BTreeSet<&str> = NAMES.iter().copied().collect();
        assert_eq!(names.len(), NAMES.len(), "duplicate NAMES entry");
        let production: BTreeSet<&str> = crate::structures::STRUCTURES
            .iter()
            .map(|def| def.name)
            .collect();
        assert_eq!(
            production.len(),
            crate::structures::STRUCTURES.len(),
            "duplicate STRUCTURES name"
        );
        // Known names = biome-gated holder sets + the four
        // special arms; exactly the production table.
        let known: BTreeSet<&str> = EXPLICIT_STRUCTURE_BIOME_NAMES
            .iter()
            .copied()
            .chain([
                "ruined_portal",
                "ancient_city",
                "mineshaft",
                "trial_chambers",
            ])
            .collect();
        assert_eq!(known, production, "known arms vs STRUCTURES");
        assert!(
            production.is_subset(&names),
            "production name missing from NAMES: {:?}",
            production.difference(&names).collect::<Vec<_>>()
        );
        // Every other NAMES entry is an unknown/near-miss
        // that must fail closed (pinned above); none may
        // shadow a production name.
        for name in names.difference(&production) {
            assert!(
                cached_explicit_structure_biome_set(name).is_none(),
                "{name:?} is not production but resolves a set"
            );
        }
    }

    #[test]
    fn height_decision_contiguous_sweep_has_no_gaps() {
        // HEIGHTS samples the thresholds; sweep every
        // height in the world range contiguously (plus
        // extremes) so no single-height special case
        // between sampled heights can hide a gate change.
        for name in NAMES {
            for height in (-64..=320).chain([i32::MIN, -65, 321, i32::MAX]) {
                let expected = match (*name, height) {
                    ("village", height) if height <= 61 => Some(false),
                    ("pillager_outpost", height) if height <= 63 => {
                        Some(false)
                    }
                    ("ruined_portal", height) => Some(height > 59),
                    _ => None,
                };
                assert_eq!(
                    structure_height_decision(name, height),
                    expected,
                    "{name} height={height}"
                );
                // A decided height is the whole predicate
                // answer for every biome class: member,
                // non-member, deep_dark, extremes.
                if let Some(decided) = expected {
                    for biome in [1, 30, 37, 190, i32::MIN, i32::MAX] {
                        assert_eq!(
                            explicit_structure_predicate(
                                name, biome, height
                            ),
                            decided,
                            "{name} biome={biome} height={height}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn height_decision_transition_points_are_unique() {
        // Exact decision-shape pin, not just sampled values:
        // over the whole contiguous world height range each
        // name's height decision changes at most once, at
        // exactly its strict threshold + 1. Village /
        // pillager_outpost go decided-false -> defer (a
        // passing height never decides true; membership
        // still decides), ruined_portal goes decided-false
        // -> decided-true, and every other name (fossil
        // included: threshold `None`) never transitions.
        // `Some(true)` is ruined_portal-only at any height,
        // extremes included, and the extreme decisions equal
        // the world-range edge decisions (no wrap past the
        // range). A second gate, a shifted threshold, or a
        // passing-height `Some(true)` shortcut for village /
        // pillager_outpost fails here even if every sampled
        // HEIGHTS value still happened to match.
        for name in NAMES {
            let mut transitions: Vec<(i32, Option<bool>, Option<bool>)> =
                Vec::new();
            let mut previous = structure_height_decision(name, -64);
            for height in -63..=320 {
                let decision = structure_height_decision(name, height);
                if decision != previous {
                    transitions.push((height, previous, decision));
                }
                previous = decision;
            }
            let expected: &[(i32, Option<bool>, Option<bool>)] =
                match *name {
                    "village" => &[(62, Some(false), None)],
                    "pillager_outpost" => &[(64, Some(false), None)],
                    "ruined_portal" => {
                        &[(60, Some(false), Some(true))]
                    }
                    _ => &[],
                };
            assert_eq!(transitions, expected, "{name} transitions");
            assert_eq!(
                structure_height_decision(name, i32::MIN),
                structure_height_decision(name, -64),
                "{name} low extreme"
            );
            assert_eq!(
                structure_height_decision(name, i32::MAX),
                structure_height_decision(name, 320),
                "{name} high extreme"
            );
            for height in (-64..=320).chain([i32::MIN, i32::MAX]) {
                assert_eq!(
                    structure_height_decision(name, height)
                        == Some(true),
                    *name == "ruined_portal" && height > 59,
                    "{name} height={height} Some(true) ownership"
                );
            }
        }
        // Boundary table spelled out: last decided-false and
        // first non-false height per gated name.
        assert_eq!(
            structure_height_decision("village", 61),
            Some(false)
        );
        assert_eq!(structure_height_decision("village", 62), None);
        assert_eq!(
            structure_height_decision("pillager_outpost", 63),
            Some(false)
        );
        assert_eq!(
            structure_height_decision("pillager_outpost", 64),
            None
        );
        assert_eq!(
            structure_height_decision("ruined_portal", 59),
            Some(false)
        );
        assert_eq!(
            structure_height_decision("ruined_portal", 60),
            Some(true)
        );
    }

    #[test]
    fn height_decision_precedes_biome_match_in_both_predicates() {
        // Behavioural pins prove the per-position form
        // decides before sampling; this source pin covers
        // the biome form too (where order is otherwise
        // unobservable): in both predicates the single
        // height decision, with its early return, sits
        // before the biome `match`, so reordering biome
        // arms cannot drop a height gate. Needles are
        // split so this test cannot satisfy itself.
        let src = include_str!("biome_predicate.rs");
        assert_eq!(
            src.matches(concat!("fn structure_height_", "decision("))
                .count(),
            1,
            "height decision must have one definition"
        );
        for def in [
            concat!("pub fn explicit_structure_", "predicate("),
            concat!("pub(crate) fn explicit_structure_", "predicate_at"),
        ] {
            let start = src.find(def).expect("predicate definition");
            let body = &src[start..];
            let end = body.find("\n}\n").expect("predicate end");
            let body = &body[..end];
            let decision = body
                .find(concat!(
                    "if let Some(decided) = structure_height_",
                    "decision(name, height)"
                ))
                .expect("height decision call");
            assert_eq!(
                body.matches(concat!("structure_height_", "decision("))
                    .count(),
                1,
                "{def}: exactly one height decision"
            );
            let early_return = body[decision..]
                .find("return decided;")
                .map(|offset| decision + offset)
                .expect("decided early return");
            let biome_match = body
                .find("match name {")
                .expect("biome match");
            assert!(
                decision < early_return && early_return < biome_match,
                "{def}: height decision must precede biome match"
            );
            // Single owner: no height threshold literal may
            // reappear in either biome match, where arm
            // order could shadow or contradict the decision
            // above. (Neither body mentions them in comments
            // either, so this stays a plain substring pin.)
            for threshold in ["59", "61", "63"] {
                assert!(
                    !body.contains(threshold),
                    "{def}: height threshold {threshold} duplicated \
                     outside structure_height_decision"
                );
            }
        }
        // And the decision itself owns each strict
        // threshold exactly once.
        let def = concat!("fn structure_height_", "decision(");
        let start = src.find(def).expect("decision definition");
        let body = &src[start..];
        let body = &body[..body.find("\n}\n").expect("decision end")];
        for arm in [
            concat!("\"village\" if height <= ", "61"),
            concat!("\"pillager_outpost\" if height <= ", "63"),
            concat!("\"ruined_portal\" => Some(height > ", "59)"),
        ] {
            assert_eq!(body.matches(arm).count(), 1, "{arm}");
        }
    }

    #[test]
    fn height_decision_arm_inventory_exhaustive_no_extra_gate() {
        // Gap closed: the pins above sweep the world height
        // range plus extremes and count each known arm once,
        // but an EXTRA decision arm (e.g. a single-height
        // special case outside -64..=320, or a second guard
        // on a known name) would pass every one of them --
        // the known arms would still appear once and no
        // sampled height would hit the extra gate. Pin the
        // decision's whole arm inventory, so the three
        // strict thresholds plus the fossil `None` policy
        // are provably the only height gates, and pin the
        // decision formula at heights far outside the world
        // range on both sides. Needles are split so this
        // test cannot satisfy (or break) the source pins
        // above by containing their literals.
        let src = include_str!("biome_predicate.rs");
        let def = concat!("fn structure_height_", "decision(");
        let start = src.find(def).expect("decision definition");
        let body = &src[start..];
        let body = &body[..body.find("\n}\n").expect("decision end")];
        // Arms only: drop the signature (its `i32` is not a
        // threshold literal).
        let arms = &body[body.find('{').expect("decision open")..];
        // Exactly five arms: village, pillager_outpost,
        // ruined_portal, fossil, and the deferring wildcard.
        assert_eq!(arms.matches("=>").count(), 5, "decision arm count");
        for arm in [
            concat!("\"village\" if height <= ", "61 => Some(false),"),
            concat!(
                "\"pillager_outpost\" if height <= ",
                "63 => Some(false),"
            ),
            concat!("\"ruined_portal\" => Some(height > ", "59),"),
            concat!("\"fossil\" => {"),
            "_ => None,",
        ] {
            assert_eq!(arms.matches(arm).count(), 1, "{arm}");
        }
        // No sixth named arm can hide: the four names above
        // are the only string literals in the decision.
        assert_eq!(arms.matches('"').count(), 8, "decision name literals");
        // Exactly two guards (the village/outpost failures)
        // and no equality/range operator beyond the two
        // `<=` failures and the two `>` passes (ruined_portal
        // and the fossil threshold map): a single-height
        // `==` special case or a `>=` shortcut fails here.
        assert_eq!(arms.matches(" if ").count(), 2, "decision guards");
        assert_eq!(arms.matches("<=").count(), 2, "decision <= count");
        // Spaced ` > ` so the five `=>` arm arrows are not
        // counted as comparisons.
        assert_eq!(arms.matches(" > ").count(), 2, "decision > count");
        assert!(!arms.contains("=="), "decision equality gate");
        assert!(!arms.contains(">="), "decision >= gate");
        assert!(!arms.contains("matches!"), "decision matches gate");
        // The only numeric literals are the three strict
        // thresholds, in arm order: no extra height value
        // (inside or outside the world range) is named.
        let mut literals: Vec<&str> = Vec::new();
        let mut rest = arms;
        while let Some(first) = rest.find(|c: char| c.is_ascii_digit()) {
            let tail = &rest[first..];
            let len = tail
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(tail.len());
            literals.push(&tail[..len]);
            rest = &tail[len..];
        }
        assert_eq!(literals, ["61", "63", "59"], "decision literals");
        // Behaviourally, far outside the world range on both
        // sides (near/far, just past each extreme) the same
        // formula holds for every name: village/outpost
        // still defer above their thresholds (never decide
        // true), ruined_portal is decided by height alone,
        // and every other name still defers.
        for name in NAMES {
            for height in [
                i32::MIN,
                i32::MIN + 1,
                -1_000_000,
                -1_000,
                -66,
                -65,
                321,
                322,
                1_000,
                1_000_000,
                i32::MAX - 1,
                i32::MAX,
            ] {
                let expected = match (*name, height) {
                    ("village", height) if height <= 61 => Some(false),
                    ("pillager_outpost", height) if height <= 63 => {
                        Some(false)
                    }
                    ("ruined_portal", height) => Some(height > 59),
                    _ => None,
                };
                assert_eq!(
                    structure_height_decision(name, height),
                    expected,
                    "{name} height={height} outside world range"
                );
            }
        }
        // And in both predicates nothing biome-shaped runs
        // before the height decision: no biome match, no
        // sampling, no cached-set lookup ahead of it, so
        // "height first" is exhaustive over the whole
        // pre-decision prefix, not just decision < match.
        for def in [
            concat!("pub fn explicit_structure_", "predicate("),
            concat!("pub(crate) fn explicit_structure_", "predicate_at"),
        ] {
            let start = src.find(def).expect("predicate definition");
            let body = &src[start..];
            let body = &body[..body.find("\n}\n").expect("predicate end")];
            let decision = body
                .find(concat!(
                    "if let Some(decided) = structure_height_",
                    "decision(name, height)"
                ))
                .expect("height decision call");
            // From the opening brace, so the definition
            // line itself is not counted as biome work.
            let open = body.find('{').expect("predicate open");
            let prefix = &body[open..decision];
            for biome_work in [
                concat!("match ", "name {"),
                concat!("biome_", "at("),
                concat!("cached_explicit_structure_", "biome_set"),
                concat!("explicit_structure_", "predicate("),
            ] {
                assert!(
                    !prefix.contains(biome_work),
                    "{def}: {biome_work} before height decision"
                );
            }
        }
    }

    #[test]
    fn both_forms_exhaustive_over_biomes_and_contiguous_heights() {
        // Gap closed: the scalar form was exhaustive over
        // biomes x sampled heights and the decision over
        // contiguous heights, but the per-position form was
        // only sampled (5 biomes x sampled heights), so a
        // sampling/answer drift at an unsampled biome or a
        // single contiguous height could hide. Pin both
        // forms over the same full biome domain, and the
        // per-position form over every contiguous height.
        for name in NAMES {
            for biome in (-2..=200).chain([i32::MIN, i32::MAX]) {
                for height in HEIGHTS {
                    let calls = Cell::new(0);
                    let answer = explicit_structure_predicate_at(
                        name,
                        -7,
                        123,
                        9,
                        *height,
                        |x, y, z| {
                            assert_eq!((x, y, z), (-7, 123, 9));
                            calls.set(calls.get() + 1);
                            biome
                        },
                    );
                    assert_eq!(
                        answer,
                        explicit_structure_predicate(
                            name, biome, *height
                        ),
                        "{name} biome={biome} height={height}"
                    );
                    // Sampling iff height defers AND the arm
                    // is biome-deciding; a height decision
                    // (either way) never samples.
                    let samples = structure_height_decision(
                        name, *height,
                    )
                    .is_none()
                        && (EXPLICIT_STRUCTURE_BIOME_NAMES
                            .contains(name)
                            || matches!(
                                *name,
                                "ancient_city"
                                    | "mineshaft"
                                    | "trial_chambers"
                            ));
                    assert_eq!(
                        calls.get(),
                        if samples { 1 } else { 0 },
                        "{name} biome={biome} height={height} calls"
                    );
                    if let Some(decided) =
                        structure_height_decision(name, *height)
                    {
                        assert_eq!(
                            answer, decided,
                            "{name} biome={biome} height={height}"
                        );
                    }
                }
            }
            // Every contiguous world height (plus just
            // outside / extremes), member-class and
            // non-member-class sampled biomes: same
            // sampling rule, no single-height exception.
            for height in
                (-64..=320).chain([i32::MIN, -65, 321, i32::MAX])
            {
                for sampled in [1, 37, 190] {
                    let calls = Cell::new(0);
                    let answer = explicit_structure_predicate_at(
                        name,
                        0,
                        height,
                        0,
                        height,
                        |_, _, _| {
                            calls.set(calls.get() + 1);
                            sampled
                        },
                    );
                    assert_eq!(
                        answer,
                        explicit_structure_predicate(
                            name, sampled, height
                        ),
                        "{name} sampled={sampled} height={height}"
                    );
                    let samples =
                        structure_height_decision(name, height)
                            .is_none()
                            && (EXPLICIT_STRUCTURE_BIOME_NAMES
                                .contains(name)
                                || matches!(
                                    *name,
                                    "ancient_city"
                                        | "mineshaft"
                                        | "trial_chambers"
                                ));
                    assert_eq!(
                        calls.get(),
                        if samples { 1 } else { 0 },
                        "{name} sampled={sampled} height={height} calls"
                    );
                }
            }
        }
    }

    #[test]
    fn height_decided_special_arms_deleted_exhaustive() {
        // Gap closed: the behavioural pins above cannot see
        // a redundant special arm that duplicates the
        // generic cached-set answer, or a dead arm for a
        // height-decided name sitting after the height
        // decision -- both pass every name/biome/height
        // sweep while resurrecting a second owner the
        // height decision deleted. Pin the whole biome-
        // match arm inventory of both forms: exactly the
        // surviving special arms plus the generic arm,
        // and no quoted arm for any other name, checked
        // exhaustively over NAMES and the production
        // table. The per-position form keeps one fewer
        // special: fossil answers through its generic arm
        // and the scalar delegate, never a local arm.
        // Needles are split so this test cannot satisfy
        // itself.
        let src = include_str!("biome_predicate.rs");
        let forms: [(&str, &[&str], usize, &[&str]); 2] = [
            (
                concat!("pub fn explicit_structure_", "predicate("),
                &[
                    "ancient_city",
                    "mineshaft",
                    "trial_chambers",
                    "fossil",
                ],
                0,
                &[
                    concat!(
                        "\"ancient_city\" => ancient_city_",
                        "biome_contains(biome),"
                    ),
                    concat!(
                        "\"mineshaft\" => mineshaft_",
                        "biome_contains(biome),"
                    ),
                    concat!(
                        "\"trial_chambers\" => biome ",
                        "!= 190,"
                    ),
                    concat!("\"fossil\" => ", "{"),
                    concat!(
                        "_ => cached_explicit_structure_",
                        "biome_set(name)"
                    ),
                ],
            ),
            (
                concat!(
                    "pub(crate) fn explicit_structure_",
                    "predicate_at"
                ),
                &["ancient_city", "mineshaft", "trial_chambers"],
                1,
                &[
                    concat!(
                        "\"ancient_city\" | \"mineshaft\" | ",
                        "\"trial_chambers\" => {"
                    ),
                    concat!(
                        "_ if cached_explicit_structure_",
                        "biome_set(name).is_none() => false,"
                    ),
                    concat!(
                        "_ => explicit_structure_",
                        "predicate(name, biome_at(x, y, z), height),"
                    ),
                ],
            ),
        ];
        for (def, specials, guards, arm_heads) in forms {
            let start = src.find(def).expect("predicate definition");
            let body = &src[start..];
            let end = body.find("\n}\n").expect("predicate end");
            let body = &body[..end];
            let match_start = body
                .find(concat!("match ", "name {"))
                .expect("biome match");
            // Code only: comments may name the deleted arms.
            let code: String = body[match_start..]
                .lines()
                .filter(|line| {
                    !line.trim_start().starts_with("//")
                })
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(
                code.matches("=>").count(),
                arm_heads.len(),
                "{def}: biome-match arm count"
            );
            assert_eq!(
                code.matches(" if ").count(),
                guards,
                "{def}: biome-match guard count"
            );
            assert_eq!(
                code.matches('"').count(),
                specials.len() * 2,
                "{def}: biome-match name literals"
            );
            for head in arm_heads {
                assert_eq!(
                    code.matches(head).count(),
                    1,
                    "{def}: arm head {head}"
                );
            }
            // Exhaustive: a quoted arm exists exactly for
            // the surviving specials -- every height-
            // decided and biome-gated name, every unknown
            // or near-miss name, and every production
            // structure is classified, so a deleted arm
            // cannot reappear under any name.
            for name in NAMES.iter().copied().chain(
                crate::structures::STRUCTURES
                    .iter()
                    .map(|structure| structure.name),
            ) {
                assert_eq!(
                    code.contains(&format!("\"{name}\"")),
                    specials.contains(&name),
                    "{def}: {name:?} special-arm presence"
                );
            }
        }
    }

    #[test]
    fn height_decision_thresholds_pin_to_sea_level_datum() {
        // Gap closed: every pin above states the strict
        // thresholds as absolute literals (59/61/63), while
        // the predicate doc defines them against the
        // SEA_LEVEL datum (= 63). Nothing tied the two
        // owners together, so moving `crate::config::
        // SEA_LEVEL` would silently strand the literal
        // gates off-datum. Pin the relation itself: first
        // non-false heights are SEA_LEVEL - 3
        // (ruined_portal, decided true), SEA_LEVEL - 1
        // (village, defers to membership) and
        // SEA_LEVEL + 1 (pillager_outpost, defers), giving
        // four exact decision windows over the whole
        // height range, extremes included.
        let sea = crate::config::SEA_LEVEL;
        assert_eq!(sea, 63, "SEA_LEVEL datum");
        for height in
            (-64..=320).chain([i32::MIN, -65, 321, i32::MAX])
        {
            let expected = if height <= sea - 4 {
                (Some(false), Some(false), Some(false))
            } else if height <= sea - 2 {
                (Some(false), Some(false), Some(true))
            } else if height <= sea {
                (None, Some(false), Some(true))
            } else {
                (None, None, Some(true))
            };
            assert_eq!(
                (
                    structure_height_decision("village", height),
                    structure_height_decision(
                        "pillager_outpost",
                        height
                    ),
                    structure_height_decision(
                        "ruined_portal",
                        height
                    ),
                ),
                expected,
                "height={height} sea={sea}"
            );
        }
        // Window edges spelled out at the datum: at
        // SEA_LEVEL itself a village defers but an outpost
        // is still height-refused; one above, both defer
        // and only ruined_portal is height-decided true.
        assert_eq!(structure_height_decision("village", sea), None);
        assert_eq!(
            structure_height_decision("pillager_outpost", sea),
            Some(false)
        );
        assert_eq!(
            structure_height_decision("pillager_outpost", sea + 1),
            None
        );
        assert_eq!(
            structure_height_decision("ruined_portal", sea - 4),
            Some(false)
        );
        assert_eq!(
            structure_height_decision("ruined_portal", sea - 3),
            Some(true)
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod structure_predicate_at_position_tests {
    use super::{
        explicit_structure_predicate, explicit_structure_predicate_at,
        EXPLICIT_STRUCTURE_BIOME_NAMES,
    };
    use std::cell::Cell;

    // Bedrock ids (BEDROCK_BIOME_NAMES): plains 1 (village /
    // pillager_outpost member), desert 2 (desert_temple
    // member), snowy_taiga 30 (village / igloo member),
    // badlands 37 (member of no structure set used here),
    // deep_dark 190 (trial_chambers negation).

    #[test]
    fn position_biome_decides_not_chunk_centre() {
        // Centre badlands, candidate column plains: the
        // village the centre biome would refuse passes here
        // (height 62 clears the strict > 61 gate).
        assert!(!explicit_structure_predicate("village", 37, 62));
        assert!(explicit_structure_predicate_at(
            "village",
            15,
            62,
            3,
            62,
            |x, _y, _z| if x >= 8 { 1 } else { 37 },
        ));
        // Centre plains, candidate column badlands: the
        // village the centre biome would allow is refused.
        assert!(explicit_structure_predicate("village", 1, 62));
        assert!(!explicit_structure_predicate_at(
            "village",
            2,
            62,
            3,
            62,
            |x, _y, _z| if x >= 8 { 1 } else { 37 },
        ));
        // Same boundary behaviour on a height-free arm:
        // only the desert column hosts the desert temple.
        assert!(explicit_structure_predicate_at(
            "desert_temple",
            -1,
            70,
            31,
            70,
            |x, _y, _z| if x < 0 { 2 } else { 1 },
        ));
        assert!(!explicit_structure_predicate_at(
            "desert_temple",
            0,
            70,
            31,
            70,
            |x, _y, _z| if x < 0 { 2 } else { 1 },
        ));
    }

    #[test]
    fn y_is_forwarded_and_height_is_not_y() {
        // One column, deep_dark quart below / plains above:
        // only the Y-aware answer separates them, so a
        // Y-blind (surface-only) sampler would fail here.
        // `height` is irrelevant to trial_chambers and is
        // passed at an extreme to prove it stays out.
        let biome_at = |_x: i32, y: i32, _z: i32| {
            if y < 0 { 190 } else { 1 }
        };
        assert!(!explicit_structure_predicate_at(
            "trial_chambers",
            8,
            -30,
            8,
            i32::MAX,
            biome_at,
        ));
        assert!(explicit_structure_predicate_at(
            "trial_chambers",
            8,
            70,
            8,
            i32::MIN,
            biome_at,
        ));
        // Sampling `y` never substitutes for terrain
        // `height`: a deep origin under a passing surface
        // height still hosts the village...
        assert!(explicit_structure_predicate_at(
            "village",
            8,
            -40,
            8,
            62,
            |_x, _y, _z| 1,
        ));
        // ...and the exact position reaches the sampler,
        // unshifted (no centre substitution, no quart
        // rounding here: rounding is the sampler's own
        // contract).
        let seen = Cell::new((0, 0, 0));
        assert!(explicit_structure_predicate_at(
            "village",
            -17,
            33,
            409,
            62,
            |x, y, z| {
                seen.set((x, y, z));
                30
            },
        ));
        assert_eq!(seen.get(), (-17, 33, 409));
    }

    #[test]
    fn decided_and_unknown_arms_never_sample() {
        let calls = Cell::new(0);
        let sampler = |_x: i32, _y: i32, _z: i32| {
            calls.set(calls.get() + 1);
            1
        };
        // Height thresholds already decide these, strictly:
        // a member biome at the position cannot rescue a
        // height exactly at the threshold, and a high
        // sampling `y` is not a height.
        assert!(!explicit_structure_predicate_at(
            "village",
            0,
            200,
            0,
            61,
            sampler,
        ));
        assert!(!explicit_structure_predicate_at(
            "pillager_outpost",
            0,
            200,
            0,
            63,
            sampler,
        ));
        // Height-only arm, then biome-gated ancient/mineshaft.
        assert!(!explicit_structure_predicate_at(
            "ruined_portal",
            0,
            0,
            0,
            59,
            sampler,
        ));
        assert!(explicit_structure_predicate_at(
            "ruined_portal",
            0,
            0,
            0,
            60,
            sampler,
        ));
        // Biome-gated arms sample once: plains hosts a
        // mineshaft, never an ancient city.
        assert!(!explicit_structure_predicate_at(
            "ancient_city",
            0,
            -64,
            0,
            i32::MIN,
            sampler,
        ));
        assert!(explicit_structure_predicate_at(
            "mineshaft",
            0,
            -64,
            0,
            i32::MIN,
            sampler,
        ));
        assert_eq!(calls.get(), 2);
        // Unknown names fail closed, exactly as the
        // biome form — including a has_structure tag name
        // mistaken for a structure name, and near misses
        // (case / padding / namespace / plural) of every
        // decided or height-gated arm: at height 70 with a
        // plains sampler each would pass if matching ever
        // turned fuzzy, so none may sample or pass.
        for name in [
            "village_plains",
            "is_village",
            "",
            "Village",
            " village",
            "village ",
            "minecraft:village",
            "pillager_outpost ",
            "ruined_portal ",
            "ancient_city ",
            "Ancient_city",
            "mineshafts",
            "trial_chambers ",
            "Trial_chambers",
        ] {
            assert!(
                !explicit_structure_predicate(name, 1, i32::MAX),
                "{name:?} biome form must fail closed"
            );
            assert!(
                !explicit_structure_predicate_at(name, 0, 70, 0, 70, sampler),
                "{name:?} must fail closed at position"
            );
        }
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn extreme_heights_and_position_never_wrap_or_sample_decided() {
        // Height thresholds are plain strict comparisons:
        // extreme heights must decide exactly like the
        // threshold-adjacent ones above, with no wrapping
        // arithmetic (e.g. `height - 62`) flipping a
        // decided arm back into sampling.
        let calls = Cell::new(0);
        let sampler = |_x: i32, _y: i32, _z: i32| {
            calls.set(calls.get() + 1);
            1 // plains: village / pillager_outpost member
        };
        for name in ["village", "pillager_outpost"] {
            assert!(!explicit_structure_predicate_at(
                name,
                0,
                70,
                0,
                i32::MIN,
                sampler,
            ));
        }
        assert!(!explicit_structure_predicate_at(
            "ruined_portal",
            0,
            70,
            0,
            i32::MIN,
            sampler,
        ));
        assert!(explicit_structure_predicate_at(
            "ruined_portal",
            0,
            70,
            0,
            i32::MAX,
            sampler,
        ));
        assert_eq!(calls.get(), 0);
        // Passing extreme height still needs membership:
        // sampled exactly once, member passes and the
        // non-member answer is not rescued by the height.
        for name in ["village", "pillager_outpost"] {
            assert!(explicit_structure_predicate_at(
                name,
                0,
                70,
                0,
                i32::MAX,
                sampler,
            ));
            assert!(!explicit_structure_predicate_at(
                name,
                0,
                70,
                0,
                i32::MAX,
                |_x, _y, _z| 37,
            ));
        }
        assert_eq!(calls.get(), 2);
        // Extreme position reaches the sampler unshifted:
        // any centre/quart arithmetic on the way in would
        // wrap or panic at these corners.
        let seen = Cell::new((0, 0, 0));
        assert!(explicit_structure_predicate_at(
            "village",
            i32::MAX,
            i32::MIN,
            i32::MAX,
            i32::MAX,
            |x, y, z| {
                seen.set((x, y, z));
                1
            },
        ));
        assert_eq!(seen.get(), (i32::MAX, i32::MIN, i32::MAX));
    }

    #[test]
    fn biome_arms_sample_once_and_match_biome_form() {
        // Every biome-deciding name, across all three
        // height thresholds: identical answer to the biome
        // form on the sampled biome, sampling exactly once
        // unless a height threshold already decided it.
        let names = EXPLICIT_STRUCTURE_BIOME_NAMES
            .iter()
            .copied()
            .chain(["trial_chambers"]);
        for name in names {
            for height in [59, 60, 61, 62, 63, 64] {
                let decided = (name == "village" && height <= 61)
                    || (name == "pillager_outpost" && height <= 63);
                for biome in -1..=200 {
                    let calls = Cell::new(0);
                    let at = explicit_structure_predicate_at(
                        name,
                        5,
                        -5,
                        5,
                        height,
                        |_x, _y, _z| {
                            calls.set(calls.get() + 1);
                            biome
                        },
                    );
                    assert_eq!(
                        at,
                        explicit_structure_predicate(name, biome, height),
                        "{name} biome={biome} height={height}"
                    );
                    assert_eq!(
                        calls.get(),
                        if decided { 0 } else { 1 },
                        "{name} biome={biome} height={height}"
                    );
                }
            }
        }
    }

    #[test]
    fn z_is_forwarded_and_extreme_sampled_biomes_keep_semantics() {
        // The x- and y-deciding cases above cannot catch a
        // sampler call that drops or substitutes z (e.g.
        // forwarding the chunk-centre z): here only z
        // separates a snowy_taiga column from a plains
        // column at the same x/y.
        let biome_at = |_x: i32, _y: i32, z: i32| {
            if z >= 0 { 30 } else { 1 }
        };
        assert!(explicit_structure_predicate_at(
            "igloo",
            8,
            70,
            0,
            70,
            biome_at,
        ));
        assert!(!explicit_structure_predicate_at(
            "igloo",
            8,
            70,
            -1,
            70,
            biome_at,
        ));
        // Exact position reaches the sampler on the
        // pillager_outpost arm too (the tuple pin above is
        // village-only), negatives unshifted.
        let seen = Cell::new((0, 0, 0));
        assert!(explicit_structure_predicate_at(
            "pillager_outpost",
            -409,
            64,
            17,
            64,
            |x, y, z| {
                seen.set((x, y, z));
                1
            },
        ));
        assert_eq!(seen.get(), (-409, 64, 17));
        // A sampler answer outside every Bedrock id
        // (foreign/corrupt quart) is a non-member for the
        // holder-set arms, still sampled exactly once —
        // the equivalence sweep above only reaches
        // -1..=200. trial_chambers keeps its negation
        // semantics instead: anything but deep_dark 190,
        // extremes included, passes.
        for biome in [i32::MIN, -100_000, 100_000, i32::MAX] {
            for name in ["village", "desert_temple"] {
                let calls = Cell::new(0);
                assert!(
                    !explicit_structure_predicate_at(
                        name,
                        5,
                        70,
                        5,
                        70,
                        |_x, _y, _z| {
                            calls.set(calls.get() + 1);
                            biome
                        },
                    ),
                    "{name} biome={biome}"
                );
                assert_eq!(calls.get(), 1, "{name} biome={biome}");
            }
            assert!(explicit_structure_predicate_at(
                "trial_chambers",
                5,
                -30,
                5,
                -30,
                |_x, _y, _z| biome,
            ));
        }
    }
}


#[cfg(all(test, feature = "g1-tests"))]
mod structure_memo_quart_rng_trial_dup_tests {
    use super::{
        cached_explicit_structure_biome_set, explicit_structure_predicate,
        explicit_structure_predicate_at,
    };
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    // The per-position predicate itself is stateless (one
    // exact-position sample, decided arms sample nothing);
    // the quart memo lives caller-side in
    // `structures::structure_predicate_biome_cached`. These
    // pins cover the seam the owner depends on: quart key
    // (x AND y AND z), miss samples the exact candidate
    // position, no RNG read/advanced by memo or predicate,
    // one shared cache per candidate, and zero duplicate
    // `trial_chambers` negation outside this owner.

    #[test]
    fn quart_key_cells_pin() {
        use crate::biome_params::quart_origin;
        // Same quart cell (incl. negatives, y-only inside
        // the cell) keys identically; crossing any axis
        // boundary -- y included, the cave leg is
        // y-dependent -- keys differently.
        for (a, b) in [(8, 11), (-4, -1), (64, 67), (-30, -29)] {
            assert_eq!(quart_origin(a), quart_origin(b), "{a}/{b}");
        }
        for (a, b) in [(11, 12), (-5, -4), (67, 68), (-29, -28)] {
            assert_ne!(quart_origin(a), quart_origin(b), "{a}/{b}");
        }
        assert_eq!(quart_origin(8), 8);
        assert_eq!(quart_origin(-1), -4);
        assert_eq!(quart_origin(-30), -32);
    }

    #[test]
    fn memo_reuse_and_rng_untouched_through_predicate_at() {
        // Mirror of the caller memo contract over the owner
        // predicate: first sample in a quart cell decides
        // every same-quart candidate (even when a fresh
        // sample would flip), the next quart resamples,
        // decided arms neither sample nor memoize, and a
        // stand-in RNG counter is never advanced by any of
        // it -- candidate/frequency rolls stay the caller's,
        // in encounter order, untouched by predicate/memo.
        let cache: RefCell<HashMap<(i32, i32, i32), i32>> =
            RefCell::new(HashMap::new());
        let samples = Cell::new(0);
        let rng = Cell::new(0x5eed_i64);
        let memo = |x: i32, y: i32, z: i32, fresh: i32| {
            let key = (
                crate::biome_params::quart_origin(x),
                crate::biome_params::quart_origin(y),
                crate::biome_params::quart_origin(z),
            );
            if let Some(biome) = cache.borrow().get(&key) {
                return *biome;
            }
            samples.set(samples.get() + 1);
            cache.borrow_mut().insert(key, fresh);
            fresh
        };
        // Village: plains (1) sampled at (8, 64, 8); the
        // same-quart candidate reuses it instead of the
        // badlands (37) a fresh sample would return.
        assert!(explicit_structure_predicate_at(
            "village", 8, 64, 8, 64, |x, y, z| memo(x, y, z, 1),
        ));
        assert!(explicit_structure_predicate_at(
            "village", 11, 67, 11, 64, |x, y, z| memo(x, y, z, 37),
        ));
        assert_eq!(samples.get(), 1);
        // Next x quart resamples and now refuses.
        assert!(!explicit_structure_predicate_at(
            "village", 12, 64, 8, 64, |x, y, z| memo(x, y, z, 37),
        ));
        assert_eq!(samples.get(), 2);
        // trial_chambers at its -30 depth: deep_dark (190)
        // in the y quart -32..=-29 refuses, and a same-quart
        // plains fresh sample cannot rescue it via resample;
        // one y quart up (-28) resamples and passes.
        assert!(!explicit_structure_predicate_at(
            "trial_chambers", 8, -30, 8, -30,
            |x, y, z| memo(x, y, z, 190),
        ));
        assert!(!explicit_structure_predicate_at(
            "trial_chambers", 9, -29, 9, -30,
            |x, y, z| memo(x, y, z, 1),
        ));
        assert!(explicit_structure_predicate_at(
            "trial_chambers", 8, -28, 8, -30,
            |x, y, z| memo(x, y, z, 1),
        ));
        assert_eq!(samples.get(), 4);
        assert_eq!(cache.borrow().len(), 4);
        // Height-decided village never reaches the memo.
        assert!(!explicit_structure_predicate_at(
            "village", 40, 61, 40, 61, |x, y, z| memo(x, y, z, 1),
        ));
        assert_eq!(samples.get(), 4);
        assert_eq!(cache.borrow().len(), 4);
        assert_eq!(rng.get(), 0x5eed);
    }

    #[test]
    fn per_position_memoized_quart_sampler_preserves_rng_draw_order() {
        // Structure analogue of the ore gate's draw-order
        // pin, over the per-position sampler seam: a
        // placement draw, then the predicate on the
        // caller-side quart-memoized sampler, then a stamp
        // draw on pass. Gate + memo must consume ZERO draws
        // and never reorder them: misses land in candidate
        // encounter order (first candidate per quart cell,
        // exact unshifted position), hits are silent, and
        // decided arms (height-only,
        // height-failed, unknown) neither sample nor
        // populate the memo -- the later gated candidate in
        // their quart still misses (candidates 5-8). The
        // key is quart(x) AND quart(y) AND quart(z):
        // trial_chambers resamples one y quart up, a
        // z-only quart change resamples, and negative
        // quart cells key by floor, not truncation.
        // Memoized verdicts equal the unmemoized gate.
        fn raw_biome(x: i32, y: i32, z: i32) -> i32 {
            // Quart-constant, like the production sampler:
            // plains (1) village quarts, badlands (37)
            // refusal quarts, deep_dark (190) trial quart,
            // desert (2) negative village quart.
            let q = (
                crate::biome_params::quart_origin(x),
                crate::biome_params::quart_origin(y),
                crate::biome_params::quart_origin(z),
            );
            match q {
                (40, 64, 40) | (48, 64, 48) | (8, -28, 8) => 1,
                (8, -32, 8) => 190,
                (-4, 64, -4) => 2,
                _ => 37,
            }
        }
        // (name, (x, y, z), height): height stays separate
        // from the sampling y (candidate 6 samples at
        // y=64 but fails on height=61 without sampling).
        let candidates: [(&str, (i32, i32, i32), i32); 15] = [
            ("ancient_city", (40, 64, 40), 64),
            ("village", (41, 65, 41), 64),
            ("village", (43, 67, 43), 64),
            ("village", (44, 64, 40), 64),
            ("ruined_portal", (48, 64, 48), 60),
            ("village", (49, 64, 49), 61),
            ("village ", (50, 66, 50), 64),
            ("village", (51, 67, 51), 62),
            ("trial_chambers", (8, -30, 8), -30),
            ("trial_chambers", (11, -29, 11), -30),
            ("trial_chambers", (8, -28, 8), -30),
            ("village", (-1, 64, -1), 64),
            ("village", (-4, 67, -4), 64),
            ("village", (-5, 64, -1), 64),
            ("village", (40, 64, 44), 64),
        ];
        let events = RefCell::new(Vec::<String>::new());
        let memo = RefCell::new(HashMap::<(i32, i32, i32), i32>::new());
        let rng = Cell::new(0);
        let draw = |events: &RefCell<Vec<String>>| {
            events.borrow_mut().push(format!("draw{}", rng.get()));
            rng.set(rng.get() + 1);
        };
        let mut verdicts = Vec::new();
        for (name, (x, y, z), height) in candidates {
            draw(&events);
            let pass = explicit_structure_predicate_at(
                name,
                x,
                y,
                z,
                height,
                |px, py, pz| {
                    let key = (
                        crate::biome_params::quart_origin(px),
                        crate::biome_params::quart_origin(py),
                        crate::biome_params::quart_origin(pz),
                    );
                    if let Some(biome) = memo.borrow().get(&key).copied() {
                        return biome;
                    }
                    events
                        .borrow_mut()
                        .push(format!("miss({px},{py},{pz})"));
                    let biome = raw_biome(px, py, pz);
                    memo.borrow_mut().insert(key, biome);
                    biome
                },
            );
            events
                .borrow_mut()
                .push(if pass { "pass" } else { "fail" }.to_string());
            if pass {
                draw(&events);
            }
            verdicts.push(pass);
        }
        assert_eq!(
            verdicts,
            vec![
                false, true, true, false, true, false, false, true, false,
                false, true, true, true, false, false
            ]
        );
        assert_eq!(
            events
                .borrow()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec![
                "draw0", "miss(40,64,40)", "fail", //
                "draw1", "pass", "draw2", //
                "draw3", "pass", "draw4", //
                "draw5", "miss(44,64,40)", "fail", //
                "draw6", "pass", "draw7", //
                "draw8", "fail", //
                "draw9", "fail", //
                "draw10", "miss(51,67,51)", "pass", "draw11", //
                "draw12", "miss(8,-30,8)", "fail", //
                "draw13", "fail", //
                "draw14", "miss(8,-28,8)", "pass", "draw15", //
                "draw16", "miss(-1,64,-1)", "pass", "draw17", //
                "draw18", "pass", "draw19", //
                "draw20", "miss(-5,64,-1)", "fail", //
                "draw21", "miss(40,64,44)", "fail",
            ]
        );
        assert_eq!(rng.get(), 22);
        assert_eq!(
            *memo.borrow(),
            HashMap::from([
                ((40, 64, 40), 1),
                ((44, 64, 40), 37),
                ((48, 64, 48), 1),
                ((8, -32, 8), 190),
                ((8, -28, 8), 1),
                ((-4, 64, -4), 2),
                ((-8, 64, -4), 37),
                ((40, 64, 44), 37),
            ])
        );
        // Memoization changes sampling, never answers.
        for ((name, (x, y, z), height), memoized) in
            candidates.iter().zip(&verdicts)
        {
            assert_eq!(
                explicit_structure_predicate_at(
                    name, *x, *y, *z, *height, raw_biome,
                ),
                *memoized,
                "name={name:?} pos=({x},{y},{z}) height={height}"
            );
        }
    }

    #[test]
    fn caller_memo_quart_rng_and_trial_dup_zero_source_pin() {
        let structures = include_str!("../structures.rs");
        let production = structures
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod tests {")
            .next()
            .unwrap_or(structures);
        let compact: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        // Memo body, exactly once: quart-origin key on all
        // three axes, hit returns without sampling, miss
        // samples the candidate's exact unshifted position
        // and stores under the quart key.
        assert_eq!(
            compact
                .matches(
                    "fnstructure_predicate_biome_cached<F>(\
                     cache:&mutHashMap<(i32,i32,i32),i32>,\
                     x:i32,y:i32,z:i32,sample:F,)->i32where\
                     F:FnOnce(i32,i32,i32)->i32,{letkey=(\
                     crate::biome_params::quart_origin(x),\
                     crate::biome_params::quart_origin(y),\
                     crate::biome_params::quart_origin(z),);\
                     ifletSome(biome)=cache.get(&key){\
                     return*biome;}letbiome=sample(x,y,z);\
                     cache.insert(key,biome);biome}"
                )
                .count(),
            1,
            "caller quart memo body drifted"
        );
        // No RNG in the memo slice: nothing reads or
        // advances a roll between predicate evaluations.
        let memo_slice = production
            .split("fn structure_predicate_biome_cached")
            .nth(1)
            .unwrap_or("")
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod biome_predicate_gate_tests")
            .next()
            .unwrap_or("");
        for needle in ["rng", "Rng", "Random", "random"] {
            assert!(
                !memo_slice.contains(needle),
                "memo slice mentions {needle}"
            );
        }
        // One shared cache per candidate (candidate gate +
        // mansion radius), created exactly once.
        assert_eq!(
            compact
                .matches(
                    "letmutpredicate_biome_cache:\
                     HashMap<(i32,i32,i32),i32>=HashMap::new();"
                )
                .count(),
            1,
            "predicate memo cache creation drifted"
        );
        // trial_chambers duplicate definition: zero. The
        // negation lives only in this owner
        // (`explicit_structure_predicate`); the caller only
        // picks the -30 sampling depth (via the sole depth
        // owner `structure_start_y`, through
        // `structure_candidate_y`), exactly once, and
        // holds no holder set for it.
        for needle in [
            "\"trial_chambers\"=>biome!=190",
            "biome!=190",
            "!=190",
        ] {
            assert_eq!(
                compact.matches(needle).count(),
                0,
                "duplicate trial_chambers negation in structures: {needle}"
            );
        }
        // Sampling depth, decomposed over its sole owners:
        // the origin caller derives candidate_y from
        // `structure_candidate_y` exactly once; that helper
        // routes only trial_chambers to `structure_start_y`
        // and every other structure to its surface height;
        // and the -30 depth literal lives exactly once, in
        // `structure_start_y`. (The former inline
        // `if name == "trial_chambers" { -30 }` caller form
        // duplicated that literal and is deleted.)
        for needle in [
            "letcandidate_y=\
             structure_candidate_y(name,col.height);",
            "fnstructure_candidate_y(name:&str,\
             surface_height:i32)->i32{\
             ifname==\"trial_chambers\"{\
             structure_start_y(name,surface_height)\
             }else{surface_height}}",
            "\"trial_chambers\"=>-30,",
        ] {
            assert_eq!(
                compact.matches(needle).count(),
                1,
                "trial_chambers sampling depth drifted: {needle}"
            );
        }
        assert!(cached_explicit_structure_biome_set("trial_chambers")
            .is_none());
        for biome in -1..=200 {
            assert_eq!(
                explicit_structure_predicate("trial_chambers", biome, 0),
                biome != 190,
                "trial_chambers biome={biome}"
            );
        }
    }
}

/// Cached ore-gate sets by `features::OreBatch::biome_gate`
/// name: `Some` only for the two biome gates (`badlands`,
/// `mountains`); other gates (`gold_lower_half`, `None`)
/// are not biome membership and return `None` here so the
/// caller cannot mistake them for an empty set.
pub fn cached_explicit_ore_gate_set(gate: &str) -> Option<&'static BedrockBiomeSet> {
    static BADLANDS: std::sync::OnceLock<BedrockBiomeSet> = std::sync::OnceLock::new();
    static MOUNTAINS: std::sync::OnceLock<BedrockBiomeSet> = std::sync::OnceLock::new();
    match gate {
        // Infallible direct-id construction: no panic path.
        "badlands" => Some(
            BADLANDS.get_or_init(|| explicit_id_set(EXPLICIT_BADLANDS_ORE_BIOME_IDS)),
        ),
        "mountains" => Some(
            MOUNTAINS.get_or_init(|| {
                explicit_id_set_union(&[
                    VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS,
                    MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS,
                ])
            }),
        ),
        _ => None,
    }
}

/// Ore-loop gate check as one call: `true` when the batch
/// may place in `biome`. The one non-biome gate in
/// `features::ORE_BATCHES` (`gold_lower_half`, a rarity
/// modifier, not membership) and `None` pass; an UNKNOWN
/// gate fails closed (`false`) — the ore loop's two checks
/// would silently pass a typo'd/new biome gate ungated,
/// so the substitute deliberately diverges there (no
/// current batch is affected: the gate inventory is
/// test-pinned against `ORE_BATCHES` below). The production
/// ore loop calls the per-position
/// [`explicit_ore_gate_allows_at`] instead; this centre-biome
/// form is the membership core it mirrors and the test
/// reference for that contract.
pub fn explicit_ore_gate_allows(gate: Option<&str>, biome: i32) -> bool {
    match gate {
        None | Some("gold_lower_half") => true,
        Some(name) => cached_explicit_ore_gate_set(name)
            .is_some_and(|set| set.contains(biome)),
    }
}

/// Per-placement-position ore gate: [`explicit_ore_gate_allows`]
/// evaluated on the biome AT the candidate position
/// `(x, y, z)`, not on the chunk-centre biome.
/// PRODUCTION-CALLED in the `src/worldgen.rs` ore loop,
/// inside the placed-positions loop, with a Y-aware sampler
/// (cave biome at the candidate depth, falling back to the
/// surface column); the centre-only batch check is deleted,
/// so boundary chunks gate each candidate on its own biome.
///
/// `biome_at` is the caller's position biome query and MUST
/// be Y-aware (the biome told at that depth, e.g. the cave
/// quart at `(x, y, z)` falling back to the surface column),
/// not a surface-only `biome_at(x, z)`: it is called with the
/// exact `(x, y, z)` given, `y` included, so a mountain
/// surface over a non-mountain cave quart (or vice versa)
/// gates on the quart the ore would actually place in.
/// Contract, pinned by the tests below:
/// - known biome gate (`badlands` / `mountains`): `biome_at`
///   is called exactly once, with the exact position, and
///   the answer is that biome's membership — identical to
///   [`explicit_ore_gate_allows`] on the sampled biome;
/// - `None` / `gold_lower_half` (not biome membership) pass
///   and unknown gates fail closed, both WITHOUT calling
///   `biome_at`, so ungated batches pay no biome sampling
///   and a typo'd gate cannot sample its way to a pass.
pub(crate) fn explicit_ore_gate_allows_at<F>(
    gate: Option<&str>,
    x: i32,
    y: i32,
    z: i32,
    biome_at: F,
) -> bool
where
    F: FnOnce(i32, i32, i32) -> i32,
{
    // One decision core for candidate and vein-cell
    // gating: the caller's already-combined Y-aware
    // sampler is the cave leg, so the surface leg is
    // unreachable (non-member sentinel, never sampled
    // for ungated/unknown gates either).
    explicit_ore_gate_allows_cell(
        gate,
        x,
        y,
        z,
        |px, py, pz| Some(biome_at(px, py, pz)),
        |_px, _py, _pz| i32::MIN,
    )
}

/// Per-vein-cell ore gate with explicit cave/surface
/// fallback: the boundary-vein form of
/// [`explicit_ore_gate_allows_at`]. A batch/vein is NOT
/// decided by the chunk-centre biome or by the vein
/// origin cell: the integrator calls this for every
/// stamped vein cell `(x, y, z)` (before that cell's
/// target/discard rolls), so spill across a biome/quart
/// boundary is refused cell by cell and spill back into
/// a member biome is allowed even when the origin cell
/// failed. Contract, pinned by the tests below:
/// - known biome gate (`badlands` / `mountains`):
///   `cave_at` is called exactly once with the exact
///   cell position; `Some(cave)` decides alone (the
///   surface column is not sampled, so a member cave
///   quart under a non-member surface passes and vice
///   versa), and only `None` falls back to `surface_at`,
///   called exactly once with the same exact position;
/// - `None` / `gold_lower_half` pass and unknown gates
///   fail closed, both WITHOUT calling either sampler.
/// No RNG is touched; quart memoization stays with the
/// caller's samplers.
pub(crate) fn explicit_ore_gate_allows_cell<C, S>(
    gate: Option<&str>,
    x: i32,
    y: i32,
    z: i32,
    cave_at: C,
    surface_at: S,
) -> bool
where
    C: FnOnce(i32, i32, i32) -> Option<i32>,
    S: FnOnce(i32, i32, i32) -> i32,
{
    match gate {
        None | Some("gold_lower_half") => true,
        Some(name) => cached_explicit_ore_gate_set(name).is_some_and(|set| {
            set.contains(
                cave_at(x, y, z)
                    .unwrap_or_else(|| surface_at(x, y, z)),
            )
        }),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod ore_memo_pin_tests {
    use super::explicit_ore_gate_allows_at;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    // The per-position ore predicate itself is stateless
    // (one exact-position sample; ungated / pass-through /
    // unknown gates sample nothing); the quart memo lives
    // caller-side in `worldgen::ore_gate_biome_cached`,
    // shared across every ore batch in a chunk. These pins
    // cover the seam the owner depends on: quart key (x AND
    // y AND z), first miss in a cell deciding every
    // same-quart candidate across gates, decided gates
    // neither sampling nor memoizing, and no RNG touched.

    #[test]
    fn memo_reuse_across_gates_and_rng_untouched_through_ore_gate_at() {
        // Mirror of the caller memo contract over the owner
        // predicate. Bedrock ids: meadow 186 (mountains
        // gate only), badlands 37 (badlands gate only),
        // plains 1 (neither).
        let cache: RefCell<HashMap<(i32, i32, i32), i32>> =
            RefCell::new(HashMap::new());
        let samples = Cell::new(0);
        let rng = Cell::new(0x5eed_i64);
        let memo = |x: i32, y: i32, z: i32, fresh: i32| {
            let key = (
                crate::biome_params::quart_origin(x),
                crate::biome_params::quart_origin(y),
                crate::biome_params::quart_origin(z),
            );
            if let Some(biome) = cache.borrow().get(&key) {
                return *biome;
            }
            samples.set(samples.get() + 1);
            cache.borrow_mut().insert(key, fresh);
            fresh
        };
        // Mountains: meadow sampled at (8, 64, 8); the
        // same-quart candidate reuses it instead of the
        // plains a fresh sample would return.
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"), 8, 64, 8, |x, y, z| memo(x, y, z, 186),
        ));
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"), 11, 67, 11, |x, y, z| memo(x, y, z, 1),
        ));
        assert_eq!(samples.get(), 1);
        // The memo is shared across batches/gates and keyed
        // by position only: a badlands candidate in the
        // same quart is decided by the memoized meadow,
        // not by the badlands a fresh sample would return.
        assert!(!explicit_ore_gate_allows_at(
            Some("badlands"), 9, 65, 9, |x, y, z| memo(x, y, z, 37),
        ));
        assert_eq!(samples.get(), 1);
        // Next x quart resamples: badlands passes there,
        // and a mountains candidate in that quart reuses
        // the badlands instead of resampling meadow.
        assert!(explicit_ore_gate_allows_at(
            Some("badlands"), 12, 64, 8, |x, y, z| memo(x, y, z, 37),
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("mountains"), 13, 66, 10, |x, y, z| memo(x, y, z, 186),
        ));
        assert_eq!(samples.get(), 2);
        // Y is in the key (cave leg): one y quart up at
        // the same x/z resamples and now refuses.
        assert!(!explicit_ore_gate_allows_at(
            Some("mountains"), 8, 68, 8, |x, y, z| memo(x, y, z, 1),
        ));
        assert_eq!(samples.get(), 3);
        // Negative quart cells key identically inside the
        // cell and differently across its boundary.
        assert!(explicit_ore_gate_allows_at(
            Some("badlands"), -1, -30, -1, |x, y, z| memo(x, y, z, 37),
        ));
        assert!(explicit_ore_gate_allows_at(
            Some("badlands"), -4, -29, -4, |x, y, z| memo(x, y, z, 1),
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("badlands"), -5, -30, -1, |x, y, z| memo(x, y, z, 1),
        ));
        assert_eq!(samples.get(), 5);
        assert_eq!(cache.borrow().len(), 5);
        // Decided gates never reach the memo: ungated and
        // gold_lower_half pass, an unknown gate fails
        // closed, none samples or populates a cell.
        assert!(explicit_ore_gate_allows_at(
            None, 40, 64, 40, |x, y, z| memo(x, y, z, 1),
        ));
        assert!(explicit_ore_gate_allows_at(
            Some("gold_lower_half"), 44, 64, 40,
            |x, y, z| memo(x, y, z, 1),
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("mountain"), 48, 64, 40, |x, y, z| memo(x, y, z, 186),
        ));
        assert_eq!(samples.get(), 5);
        assert_eq!(cache.borrow().len(), 5);
        assert_eq!(rng.get(), 0x5eed);
    }

    #[test]
    fn height_guard_cross_batch_z_quart_rng_order() {
        // Production ore-loop shape across batches sharing
        // ONE quart memo: placement draw -> height guard
        // (`y > height - 2 || y < -63` continues) ->
        // per-position gate on the memoized quart sampler
        // -> stamp draw only on a pass. Pins the seams the
        // single-sequence pins above do not combine:
        // height-refused candidates have already consumed
        // their placement draw but neither sample nor
        // populate the memo (a later candidate in their
        // quart still misses), a z-only quart change
        // resamples, and memo entries from an earlier
        // batch decide later batches/gates with no miss
        // and no RNG draw. Exact event order throughout,
        // batch markers and hit/miss biome identity
        // included, so a cross-batch hit cannot masquerade
        // as a fresh sample (or vice versa) in the log.
        fn raw_biome(x: i32, y: i32, z: i32) -> i32 {
            // Quart-constant: meadow (4,64,0), badlands
            // one z quart over (4,64,4) and deep
            // (4,-64,4), plains elsewhere.
            let q = (
                crate::biome_params::quart_origin(x),
                crate::biome_params::quart_origin(y),
                crate::biome_params::quart_origin(z),
            );
            match q {
                (4, 64, 0) => 186,
                (4, 64, 4) | (4, -64, 4) => 37,
                _ => 1,
            }
        }
        // (gate, candidates) per batch, in batch order.
        const B1: &[(i32, i32, i32)] = &[
            (5, 64, 1), // miss meadow, pass
            (7, 67, 3), // same quart hit, pass
            (5, 69, 1), // height-refused (y > 68)
            (6, 68, 2), // refused quart: still misses
            (5, 64, 5), // z-only quart: resamples
        ];
        const B2: &[(i32, i32, i32)] = &[
            (6, 65, 6),  // batch-1 badlands hit, pass
            (5, 64, 1),  // batch-1 meadow hit, fail
            (5, -64, 5), // height-refused (y < -63)
            (6, -63, 6), // refused quart: still misses
        ];
        const B3: &[(i32, i32, i32)] = &[(9, 64, 9)]; // ungated
        // Ungated quart was not populated: still misses.
        const B4: &[(i32, i32, i32)] = &[(10, 64, 10)];
        let batches: [(Option<&str>, &[(i32, i32, i32)]); 4] = [
            (Some("mountains"), B1),
            (Some("badlands"), B2),
            (None, B3),
            (Some("mountains"), B4),
        ];
        let events = RefCell::new(Vec::<String>::new());
        let memo = RefCell::new(HashMap::<(i32, i32, i32), i32>::new());
        let rng = Cell::new(0);
        let draw = |events: &RefCell<Vec<String>>| {
            events.borrow_mut().push(format!("draw{}", rng.get()));
            rng.set(rng.get() + 1);
        };
        for (batch_idx, (gate, candidates)) in
            batches.into_iter().enumerate()
        {
            events.borrow_mut().push(format!(
                "batch{batch_idx}:{}",
                gate.unwrap_or("ungated")
            ));
            for &(x, y, z) in candidates {
                draw(&events); // placement draws
                if y > 70 - 2 || y < -63 {
                    events
                        .borrow_mut()
                        .push(format!("height-skip({x},{y},{z})"));
                    continue;
                }
                let pass =
                    explicit_ore_gate_allows_at(gate, x, y, z, |px, py, pz| {
                        let key = (
                            crate::biome_params::quart_origin(px),
                            crate::biome_params::quart_origin(py),
                            crate::biome_params::quart_origin(pz),
                        );
                        if let Some(biome) = memo.borrow().get(&key).copied() {
                            events.borrow_mut().push(format!(
                                "hit({px},{py},{pz})={biome}"
                            ));
                            return biome;
                        }
                        let biome = raw_biome(px, py, pz);
                        events.borrow_mut().push(format!(
                            "miss({px},{py},{pz})={biome}"
                        ));
                        memo.borrow_mut().insert(key, biome);
                        biome
                    });
                events
                    .borrow_mut()
                    .push(if pass { "pass" } else { "fail" }.into());
                if pass {
                    draw(&events); // vein stamp draws
                }
            }
        }
        assert_eq!(
            events
                .borrow()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec![
                "batch0:mountains", //
                "draw0", "miss(5,64,1)=186", "pass", "draw1", //
                "draw2", "hit(7,67,3)=186", "pass", "draw3", //
                "draw4", "height-skip(5,69,1)", //
                "draw5", "miss(6,68,2)=1", "fail", //
                "draw6", "miss(5,64,5)=37", "fail", //
                "batch1:badlands", //
                "draw7", "hit(6,65,6)=37", "pass", "draw8", //
                "draw9", "hit(5,64,1)=186", "fail", //
                "draw10", "height-skip(5,-64,5)", //
                "draw11", "miss(6,-63,6)=37", "pass", "draw12", //
                "batch2:ungated", //
                "draw13", "pass", "draw14", //
                "batch3:mountains", //
                "draw15", "miss(10,64,10)=1", "fail",
            ]
        );
        assert_eq!(rng.get(), 16);
        assert_eq!(memo.borrow().len(), 5);
        assert_eq!(
            *memo.borrow(),
            HashMap::from([
                ((4, 64, 0), 186),
                ((4, 68, 0), 1),
                ((4, 64, 4), 37),
                ((4, -64, 4), 37),
                ((8, 64, 8), 1),
            ])
        );
    }

    #[test]
    fn caller_ore_memo_source_pin() {
        let worldgen = include_str!("../worldgen.rs");
        // Production ore loop + memo body sit before the
        // memo's own test module in worldgen.rs.
        let production = worldgen
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod ore_gate_biome_cache_tests")
            .next()
            .unwrap_or(worldgen);
        let compact: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        // One memo per chunk, declared before the batch
        // loop so every batch shares it (a per-batch cache
        // would resample and could flip a gate answer
        // between batches in the same quart).
        let decl = "letmutore_biome_cache:\
            FxHashMap<(i32,i32,i32),i32>=FxHashMap::default();";
        assert_eq!(compact.matches(decl).count(), 1);
        let batch_loop = "forbatchincrate::features::ORE_BATCHES{";
        assert_eq!(compact.matches(batch_loop).count(), 1);
        // Sole gate caller: per candidate position, through
        // the memo, whose miss sampler is the Y-aware
        // `cave_biome_at(sx, sy, sz)` with the
        // surface-column fallback.
        let caller = "explicit_ore_gate_allows_at(gate,x,y,z,\
            |px,py,pz|ore_gate_biome_cached(\
            &mutore_biome_cache,px,py,pz,\
            |sx,sy,sz|self.cave_biome_at(sx,sy,sz)\
            .unwrap_or_else(||self.column_at(sx,sz).biome)))";
        assert_eq!(compact.matches(caller).count(), 1);
        // Memo body, exactly once: quart-origin key on all
        // three axes, hit returns without sampling, miss
        // samples the candidate's exact unshifted position
        // and stores under the quart key. No RNG parameter
        // or draw exists in the signature/body.
        let body = "fnore_gate_biome_cached<F>(\
            cache:&mutFxHashMap<(i32,i32,i32),i32>,\
            x:i32,y:i32,z:i32,sample:F,)->i32\
            whereF:FnOnce(i32,i32,i32)->i32,{\
            letkey=(crate::biome_params::quart_origin(x),\
            crate::biome_params::quart_origin(y),\
            crate::biome_params::quart_origin(z),);\
            ifletSome(biome)=cache.get(&key){return*biome;}\
            letbiome=sample(x,y,z);\
            cache.insert(key,biome);biome}";
        assert_eq!(compact.matches(body).count(), 1);
        // Order: memo declared, then batches, then the
        // per-candidate gate, then the vein stamp it
        // guards -- the gate cannot drift after placement
        // or outside the shared-memo scope unnoticed.
        let decl_at = compact.find(decl).unwrap();
        let loop_at = compact.find(batch_loop).unwrap();
        let gate_at = compact.find(caller).unwrap();
        let stamp_at = compact[gate_at..]
            .find("self.place_ore_vein(")
            .map(|off| gate_at + off)
            .unwrap();
        assert!(decl_at < loop_at && loop_at < gate_at);
        assert!(gate_at < stamp_at);
    }

    #[test]
    fn caller_ore_rng_order_no_centre_batch_early_exit_pin() {
        // Production RNG order + no centre-batch return:
        // batch modifiers (gold rarity first) -> placement
        // draws from feature_rng -> height guard -> the
        // per-candidate memoized-quart gate -> vein stamp
        // draws. The gate/memo sit between the two draw
        // sites and touch no RNG (body pinned above), and
        // nothing before placement can skip/return a whole
        // batch on a centre biome: the only continues in
        // the ore segment are the per-candidate height
        // guard and the per-candidate gate refusal.
        let worldgen = include_str!("../worldgen.rs");
        let production = worldgen
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod ore_gate_biome_cache_tests")
            .next()
            .unwrap_or(worldgen);
        let compact: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let decl = "letmutore_biome_cache:\
            FxHashMap<(i32,i32,i32),i32>=FxHashMap::default();";
        let start = compact.find(decl).unwrap();
        let stamp = "self.place_ore_vein(&mutblocks,bounds,\
            &mutheights,&carved,&blob_cells,&mutfeature_rng,\
            ore,x,y,z,size,discard);";
        let end = compact[start..]
            .find(stamp)
            .map(|off| start + off + stamp.len())
            .unwrap();
        let seg = &compact[start..end];
        let at = |needle: &str| {
            seg.find(needle)
                .unwrap_or_else(|| panic!("missing {needle}"))
        };
        let batch_at = at("forbatchincrate::features::ORE_BATCHES{");
        let rarity_at = at(
            "ifgate==Some(\"gold_lower_half\"){\
             modifiers.insert(0,crate::features::\
             placement_rarity(2));}",
        );
        let placed_at = at(
            "for(x,y,z)inplaced_positions(&modifiers,cx,cz,\
             &mutfeature_rng){",
        );
        let height_at =
            at("ify>self.height_at(x,z)-2||y<-63{continue;}");
        let gate_at = at(
            "explicit_ore_gate_allows_at(gate,x,y,z,\
             |px,py,pz|ore_gate_biome_cached(",
        );
        let stamp_at = at(stamp);
        assert!(batch_at < rarity_at && rarity_at < placed_at);
        assert!(placed_at < height_at && height_at < gate_at);
        assert!(gate_at < stamp_at);
        // No centre-batch early exit before placement draws:
        // no continue/return and no centre-biome gate form
        // in the batch preamble. Copper size no longer
        // reads the centre cave biome there either: it is
        // sampled per candidate below (pinned at the end).
        let preamble = &seg[batch_at..placed_at];
        for banned in [
            "continue",
            "break",
            "return",
            "explicit_ore_gate_allows(gate",
            "center_biome",
            "centre_biome",
        ] {
            assert!(
                !preamble.contains(banned),
                "centre-batch early exit {banned} back in ore preamble"
            );
        }
        // Exactly the two per-candidate continues (the
        // bare-word count also catches a labelled
        // continue), no break/return anywhere in the
        // segment, and feature_rng is named only at the
        // placement and stamp draw sites: the bare rng
        // count forbids a second/aliased stream, and
        // random/Rng forbid a differently named one.
        assert_eq!(seg.matches("continue").count(), 2);
        assert_eq!(seg.matches("continue;").count(), 2);
        for banned in [
            "break",
            "return",
            "explicit_ore_gate_allows(gate",
            "center_biome",
            "centre_biome",
            "random",
            "Rng",
        ] {
            assert_eq!(seg.matches(banned).count(), 0, "{banned}");
        }
        assert_eq!(seg.matches("feature_rng").count(), 2);
        assert_eq!(seg.matches("rng").count(), 2);
        // Every ordered step occurs exactly once, so a
        // duplicated placement/stamp/gate/rarity site
        // cannot hide behind the first-occurrence order
        // checks above and draw RNG out of order.
        for needle in [
            "forbatchincrate::features::ORE_BATCHES{",
            "ore_placement_modifiers(batch)",
            "placement_rarity(2)",
            "placed_positions(",
            "ify>self.height_at(x,z)-2||y<-63{continue;}",
            "explicit_ore_gate_allows_at(gate,x,y,z,",
            "place_ore_vein(",
        ] {
            assert_eq!(seg.matches(needle).count(), 1, "{needle}");
        }
        // Modifier chain is built before the gold rarity
        // is inserted at its head (rarity must be the
        // first modifier drawn). No cave_biome read at all
        // in the preamble: any one there is a centre-batch
        // gate/size creeping back. Segment-wide the two
        // cave_biome reads are both per candidate, after
        // placement: the gate's cave_biome_at sampler leg
        // and the copper-size sample at the candidate's
        // own (x, y, z), between gate and stamp.
        assert!(at("ore_placement_modifiers(batch)") < rarity_at);
        assert_eq!(preamble.matches("cave_biome").count(), 0);
        assert_eq!(seg.matches("cave_biome").count(), 2);
        let copper_at = at(
            "copper_ore_vein_size(size0,\
             self.cave_biome_at(x,y,z))",
        );
        assert!(gate_at < copper_at && copper_at < stamp_at);
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod ore_gate_at_position_tests {
    use super::{
        explicit_ore_gate_allows, explicit_ore_gate_allows_at,
        explicit_ore_gate_allows_cell,
    };
    use std::cell::Cell;

    // Bedrock ids (BEDROCK_BIOME_NAMES): plains 1 (neither
    // gate), badlands 37 + plateau 39 (badlands gate),
    // meadow 186 (mountains gate).

    #[test]
    fn position_biome_decides_not_chunk_centre() {
        // Centre plains, candidate column meadow: the batch
        // the centre gate would skip places here.
        assert!(!explicit_ore_gate_allows(Some("mountains"), 1));
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"),
            15,
            120,
            3,
            |x, _y, _z| if x >= 8 { 186 } else { 1 },
        ));
        // Centre meadow, candidate column plains: the batch
        // the centre gate would run is refused here.
        assert!(explicit_ore_gate_allows(Some("mountains"), 186));
        assert!(!explicit_ore_gate_allows_at(
            Some("mountains"),
            2,
            120,
            3,
            |x, _y, _z| if x >= 8 { 186 } else { 1 },
        ));
        // Same boundary behaviour on the badlands gate,
        // incl. Bedrock-only plateau 39 at the position.
        assert!(explicit_ore_gate_allows_at(
            Some("badlands"),
            -1,
            40,
            31,
            |x, _y, _z| if x < 0 { 39 } else { 1 },
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("badlands"),
            0,
            40,
            31,
            |x, _y, _z| if x < 0 { 39 } else { 1 },
        ));
    }

    #[test]
    fn y_is_forwarded_and_decides_at_same_xz() {
        // One column, meadow above / plains-depth cave quart
        // below: only the Y-aware answer separates them, so
        // a Y-blind (surface-only) sampler would fail here.
        let biome_at = |_x: i32, y: i32, _z: i32| {
            if y >= 64 { 186 } else { 1 }
        };
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"),
            8,
            200,
            8,
            biome_at,
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("mountains"),
            8,
            -20,
            8,
            biome_at,
        ));
        // Exact position reaches the sampler, unshifted
        // (no centre substitution, no quart rounding here:
        // rounding is the sampler's own contract).
        let seen = Cell::new((0, 0, 0));
        assert!(explicit_ore_gate_allows_at(
            Some("badlands"),
            -17,
            33,
            409,
            |x, y, z| {
                seen.set((x, y, z));
                37
            },
        ));
        assert_eq!(seen.get(), (-17, 33, 409));
    }

    #[test]
    fn non_biome_and_unknown_gates_never_sample() {
        let calls = Cell::new(0);
        let sampler = |_x: i32, _y: i32, _z: i32| {
            calls.set(calls.get() + 1);
            186
        };
        assert!(explicit_ore_gate_allows_at(None, 0, 0, 0, sampler));
        assert!(explicit_ore_gate_allows_at(
            Some("gold_lower_half"),
            0,
            -56,
            0,
            sampler,
        ));
        // Unknown gate fails closed, exactly as the
        // centre-biome form, without sampling.
        assert!(!explicit_ore_gate_allows_at(
            Some("is_mountain"),
            0,
            0,
            0,
            sampler,
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some(""),
            0,
            0,
            0,
            sampler,
        ));
        // Near misses of the pass-through and biome gates
        // (case / padding / namespace / plural) fail
        // closed too: a fuzzy match on `gold_lower_half`
        // would pass ungated, and on `mountains` would
        // sample the meadow answer and pass — neither may
        // happen, in either form, for a member biome.
        for gate in [
            "Gold_lower_half",
            " gold_lower_half",
            "gold_lower_half ",
            "minecraft:gold_lower_half",
            "gold_lower_halfs",
            "Badlands",
            "badlands ",
            "mountains ",
            "minecraft:mountains",
        ] {
            assert!(
                !explicit_ore_gate_allows(Some(gate), 186),
                "{gate:?} biome form must fail closed"
            );
            assert!(
                !explicit_ore_gate_allows_at(Some(gate), 0, 0, 0, sampler),
                "{gate:?} must fail closed at position"
            );
        }
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn known_gate_samples_once_and_matches_biome_form() {
        for gate in ["badlands", "mountains"] {
            for biome in -1..=200 {
                let calls = Cell::new(0);
                let at = explicit_ore_gate_allows_at(
                    Some(gate),
                    5,
                    -5,
                    5,
                    |_x, _y, _z| {
                        calls.set(calls.get() + 1);
                        biome
                    },
                );
                assert_eq!(
                    at,
                    explicit_ore_gate_allows(Some(gate), biome),
                    "{gate} biome={biome}"
                );
                assert_eq!(calls.get(), 1, "{gate} biome={biome}");
            }
        }
    }

    #[test]
    fn z_is_forwarded_and_extreme_sampled_biomes_fail_closed() {
        // The x- and y-deciding cases above cannot catch a
        // sampler call that drops or substitutes z (e.g.
        // forwarding the chunk-centre z): here only z
        // separates a meadow column from a plains column
        // at the same x/y.
        let biome_at = |_x: i32, _y: i32, z: i32| {
            if z >= 0 { 186 } else { 1 }
        };
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"),
            8,
            120,
            0,
            biome_at,
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("mountains"),
            8,
            120,
            -1,
            biome_at,
        ));
        // Exact position reaches the sampler on the
        // mountains gate too (the tuple pin above is
        // badlands-only), negatives unshifted.
        let seen = Cell::new((0, 0, 0));
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"),
            -409,
            -33,
            17,
            |x, y, z| {
                seen.set((x, y, z));
                186
            },
        ));
        assert_eq!(seen.get(), (-409, -33, 17));
        // A sampler answer outside every Bedrock id
        // (foreign/corrupt quart) is a non-member for
        // both gates, still sampled exactly once — the
        // equivalence sweep above only reaches -1..=200.
        for gate in ["badlands", "mountains"] {
            for biome in [i32::MIN, -100_000, 100_000, i32::MAX] {
                let calls = Cell::new(0);
                assert!(
                    !explicit_ore_gate_allows_at(
                        Some(gate),
                        5,
                        -5,
                        5,
                        |_x, _y, _z| {
                            calls.set(calls.get() + 1);
                            biome
                        },
                    ),
                    "{gate} biome={biome}"
                );
                assert_eq!(calls.get(), 1, "{gate} biome={biome}");
            }
        }
    }

    #[test]
    fn extreme_positions_forward_unshifted_and_ungated_never_sample() {
        // The exact-position pins above use modest
        // coordinates, so an integrator-side "helpful"
        // offset/quart-rounding added inside this API
        // (e.g. `x + 8` toward the chunk centre) would
        // only overflow/wrap at the i32 edges and pass
        // every existing pin. The contract is exact
        // forwarding: extremes reach the sampler verbatim
        // on both known gates.
        for (gate, member) in [("badlands", 37), ("mountains", 186)] {
            for pos in [
                (i32::MIN, i32::MIN, i32::MIN),
                (i32::MAX, i32::MAX, i32::MAX),
                (i32::MIN, i32::MAX, i32::MIN),
                (i32::MAX, i32::MIN, i32::MAX),
            ] {
                let seen = Cell::new((0, 0, 0));
                assert!(
                    explicit_ore_gate_allows_at(
                        Some(gate),
                        pos.0,
                        pos.1,
                        pos.2,
                        |x, y, z| {
                            seen.set((x, y, z));
                            member
                        },
                    ),
                    "{gate} pos={pos:?}"
                );
                assert_eq!(seen.get(), pos, "{gate}");
            }
        }
        // Ungated/unknown gates at the same extremes
        // still never sample: no position arithmetic
        // (and no panic) happens before the gate match.
        let calls = Cell::new(0);
        let sampler = |_x: i32, _y: i32, _z: i32| {
            calls.set(calls.get() + 1);
            186
        };
        assert!(explicit_ore_gate_allows_at(
            None,
            i32::MIN,
            i32::MAX,
            i32::MIN,
            sampler,
        ));
        assert!(explicit_ore_gate_allows_at(
            Some("gold_lower_half"),
            i32::MAX,
            i32::MIN,
            i32::MAX,
            sampler,
        ));
        assert!(!explicit_ore_gate_allows_at(
            Some("is_mountain"),
            i32::MAX,
            i32::MAX,
            i32::MAX,
            sampler,
        ));
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn memoized_quart_sampler_preserves_rng_draw_order() {
        use std::cell::RefCell;
        use std::collections::HashMap;

        // Production shape (worldgen ore loop): placement
        // draws come from feature_rng, then the per-position
        // gate runs on a quart-memoized sampler, then a
        // passing vein stamps (more draws). Pin that gate +
        // memo consume ZERO rng draws and never reorder
        // them: the exact event log interleaves draws,
        // sampler misses (first encounter per quart cell, in
        // candidate order; hits silent) and verdicts. An
        // eager/sorting memo, or one drawing from the
        // feature stream, breaks the log. Ungated / unknown
        // gates neither sample nor populate the memo: a
        // later gated candidate in their quart still misses
        // (candidates 2 and 4). Memoized verdicts must also
        // equal the unmemoized gate on the same sequence.
        fn raw_biome(x: i32, y: i32, z: i32) -> i32 {
            // Quart-constant, like cave_biome_at / column_at:
            // meadow quart (4,64,0), badlands quart
            // (-4,40,-4), plains elsewhere.
            let q = (
                crate::biome_params::quart_origin(x),
                crate::biome_params::quart_origin(y),
                crate::biome_params::quart_origin(z),
            );
            match q {
                (4, 64, 0) => 186,
                (-4, 40, -4) => 37,
                _ => 1,
            }
        }
        let candidates: [(Option<&str>, (i32, i32, i32)); 12] = [
            (None, (9, 64, 9)),
            (Some("mountains"), (10, 65, 10)),
            (Some("is_mountain"), (13, 64, 9)),
            (Some("mountains"), (14, 66, 11)),
            (Some("mountains"), (5, 64, 1)),
            (Some("mountains"), (7, 67, 3)),
            (Some("gold_lower_half"), (6, 65, 2)),
            (Some("mountains"), (1, 64, 1)),
            (Some("mountains"), (5, 68, 1)),
            (Some("badlands"), (-1, 40, -1)),
            (Some("badlands"), (-4, 43, -4)),
            (Some("badlands"), (-5, 40, -1)),
        ];
        let events = RefCell::new(Vec::<String>::new());
        let memo = RefCell::new(HashMap::<(i32, i32, i32), i32>::new());
        let rng = Cell::new(0);
        let draw = |events: &RefCell<Vec<String>>| {
            events.borrow_mut().push(format!("draw{}", rng.get()));
            rng.set(rng.get() + 1);
        };
        let mut verdicts = Vec::new();
        for (gate, (x, y, z)) in candidates {
            draw(&events);
            let pass = explicit_ore_gate_allows_at(gate, x, y, z, |px, py, pz| {
                let key = (
                    crate::biome_params::quart_origin(px),
                    crate::biome_params::quart_origin(py),
                    crate::biome_params::quart_origin(pz),
                );
                if let Some(biome) = memo.borrow().get(&key).copied() {
                    return biome;
                }
                events
                    .borrow_mut()
                    .push(format!("miss({px},{py},{pz})"));
                let biome = raw_biome(px, py, pz);
                memo.borrow_mut().insert(key, biome);
                biome
            });
            events
                .borrow_mut()
                .push(if pass { "pass" } else { "fail" }.to_string());
            if pass {
                draw(&events);
            }
            verdicts.push(pass);
        }
        assert_eq!(
            verdicts,
            vec![
                true, false, false, false, true, true, true, false, false, true,
                true, false
            ]
        );
        assert_eq!(
            events
                .borrow()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec![
                "draw0", "pass", "draw1", //
                "draw2", "miss(10,65,10)", "fail", //
                "draw3", "fail", //
                "draw4", "miss(14,66,11)", "fail", //
                "draw5", "miss(5,64,1)", "pass", "draw6", //
                "draw7", "pass", "draw8", //
                "draw9", "pass", "draw10", //
                "draw11", "miss(1,64,1)", "fail", //
                "draw12", "miss(5,68,1)", "fail", //
                "draw13", "miss(-1,40,-1)", "pass", "draw14", //
                "draw15", "pass", "draw16", //
                "draw17", "miss(-5,40,-1)", "fail",
            ]
        );
        assert_eq!(rng.get(), 18);
        assert_eq!(memo.borrow().len(), 7);
        // Memoization changes sampling, never answers.
        for ((gate, (x, y, z)), memoized) in candidates.iter().zip(&verdicts) {
            assert_eq!(
                explicit_ore_gate_allows_at(*gate, *x, *y, *z, raw_biome),
                *memoized,
                "gate={gate:?} pos=({x},{y},{z})"
            );
        }
    }

    #[test]
    fn boundary_vein_cells_gate_on_own_position_not_origin() {
        use std::cell::RefCell;

        // A vein straddling a biome/quart boundary gates
        // per candidate cell: the origin verdict neither
        // allows spill into a non-member biome nor vetoes
        // spill into a member one. The predicate samples
        // every cell exactly once, verbatim, in vein order
        // (dedup is the caller's quart memo, not hidden
        // here, so same-quart cells still sample per call).
        let seen = RefCell::new(Vec::new());
        let run = |gate: Option<&str>,
                   cells: &[(i32, i32, i32)],
                   sampler: &dyn Fn(i32, i32, i32) -> i32|
         -> Vec<bool> {
            seen.borrow_mut().clear();
            let verdicts: Vec<bool> = cells
                .iter()
                .map(|&(x, y, z)| {
                    explicit_ore_gate_allows_at(gate, x, y, z, |sx, sy, sz| {
                        seen.borrow_mut().push((sx, sy, sz));
                        sampler(sx, sy, sz)
                    })
                })
                .collect();
            assert_eq!(seen.borrow().as_slice(), cells);
            verdicts
        };
        // Origin in badlands (x < 4), spill across the
        // x = 4 quart edge into plains: spill refused.
        assert_eq!(
            run(
                Some("badlands"),
                &[(2, 40, 8), (3, 40, 8), (4, 40, 8), (5, 41, 8), (3, 39, 9), (4, 39, 9)],
                &|x, _y, _z| if x < 4 { 37 } else { 1 },
            ),
            vec![true, true, false, false, true, false]
        );
        // Origin in plains, spill back into badlands:
        // origin failure does not veto the member cell.
        assert_eq!(
            run(
                Some("badlands"),
                &[(6, 40, 8), (5, 40, 8), (4, 40, 8), (3, 40, 8)],
                &|x, _y, _z| if x < 4 { 37 } else { 1 },
            ),
            vec![false, false, false, true]
        );
        // Negative seam: meadow only at x < 0.
        assert_eq!(
            run(
                Some("mountains"),
                &[(-2, 120, 0), (-1, 120, 0), (0, 120, 0), (1, 121, 0)],
                &|x, _y, _z| if x < 0 { 186 } else { 1 },
            ),
            vec![true, true, false, false]
        );
        // Vertical vein crossing the y = 64 quart edge:
        // cave-quart depth decides cell by cell.
        assert_eq!(
            run(
                Some("mountains"),
                &[(8, 62, 8), (8, 63, 8), (8, 64, 8), (8, 65, 8)],
                &|_x, y, _z| if y >= 64 { 186 } else { 1 },
            ),
            vec![false, false, true, true]
        );
    }

    #[test]
    fn boundary_vein_cell_cave_surface_fallback_not_centre_or_origin() {
        use std::cell::RefCell;

        // One badlands vein straddling the x = 4 quart
        // edge in a chunk whose centre column (x = 8) is
        // plains on both legs: neither the centre batch
        // verdict nor the origin cell decides the vein.
        // Per cell: a cave quart, when present, decides
        // alone; only `None` falls back to the surface
        // column. Bedrock ids: plains 1, badlands 37,
        // badlands plateau 39, meadow 186.
        let cells = [
            (2, 40, 8),
            (3, 40, 8),
            (4, 40, 8),
            (5, 40, 8),
            (6, 40, 8),
        ];
        // Cave leg per cell: member cave under plains
        // surface, no cave, plains cave under badlands
        // surface, no cave, no cave.
        let cave = [Some(37), None, Some(1), None, None];
        // Surface leg per cell (sampled only on fallback).
        let surface = [1, 37, 37, 1, 39];
        let cave_seen = RefCell::new(Vec::new());
        let surface_seen = RefCell::new(Vec::new());
        let verdicts: Vec<bool> = cells
            .iter()
            .enumerate()
            .map(|(i, &(x, y, z))| {
                explicit_ore_gate_allows_cell(
                    Some("badlands"),
                    x,
                    y,
                    z,
                    |sx, sy, sz| {
                        cave_seen.borrow_mut().push((sx, sy, sz));
                        cave[i]
                    },
                    |sx, sy, sz| {
                        surface_seen.borrow_mut().push((sx, sy, sz));
                        surface[i]
                    },
                )
            })
            .collect();
        // Cave member passes, surface fallback passes,
        // cave non-member refuses despite member surface,
        // surface fallback refuses, then spill back into
        // plateau passes after two refusals (origin and
        // centre verdicts veto nothing).
        assert_eq!(verdicts, vec![true, true, false, false, true]);
        // Cave sampled every cell exactly once, verbatim,
        // in vein order; surface sampled only the three
        // fallback cells, same exact positions.
        assert_eq!(cave_seen.borrow().as_slice(), cells.as_slice());
        assert_eq!(
            surface_seen.borrow().as_slice(),
            [(3, 40, 8), (5, 40, 8), (6, 40, 8)].as_slice()
        );
        // Vertical mountains vein: member cave quart
        // above the y = 64 edge over a plains surface,
        // then no cave quart below it falling back to a
        // meadow surface -- both pass, each on its own
        // leg; a plains cave quart under that same
        // meadow surface refuses.
        assert!(explicit_ore_gate_allows_cell(
            Some("mountains"),
            8,
            64,
            8,
            |_x, _y, _z| Some(186),
            |_x, _y, _z| 1,
        ));
        assert!(explicit_ore_gate_allows_cell(
            Some("mountains"),
            8,
            63,
            8,
            |_x, _y, _z| None,
            |_x, _y, _z| 186,
        ));
        assert!(!explicit_ore_gate_allows_cell(
            Some("mountains"),
            8,
            62,
            8,
            |_x, _y, _z| Some(1),
            |_x, _y, _z| 186,
        ));
        // Ungated / pass-through / unknown gates sample
        // neither leg, even with a member cave answer
        // on offer.
        let calls = Cell::new(0);
        for (gate, want) in [
            (None, true),
            (Some("gold_lower_half"), true),
            (Some("mountain"), false),
            (Some(""), false),
        ] {
            assert_eq!(
                explicit_ore_gate_allows_cell(
                    gate,
                    8,
                    40,
                    8,
                    |_x, _y, _z| {
                        calls.set(calls.get() + 1);
                        Some(186)
                    },
                    |_x, _y, _z| {
                        calls.set(calls.get() + 1);
                        186
                    },
                ),
                want,
                "gate={gate:?}"
            );
        }
        assert_eq!(calls.get(), 0);
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod per_position_border_tests {
    use super::{
        explicit_ore_gate_allows_at, explicit_ore_gate_allows_cell,
        explicit_structure_predicate_at, BiomeTagBlockerContract,
    };
    use std::cell::RefCell;

    // Bedrock ids: plains 1 (village member, neither ore
    // gate), badlands 37 (badlands ore gate, no village),
    // meadow 186 (mountains ore gate, no village). Chunk
    // columns are 16 wide (edges at rem_euclid(x, 16) in
    // {0, 15}, centre at 8); biome quarts are 4 wide.

    #[test]
    fn chunk_border_columns_flip_for_both_apis() {
        // Adjacent columns across every chunk border shape:
        // positive, negative, and the -1/0 origin seam, on
        // both axes. The sampler is a member biome on ONE
        // side only, so the answer must flip between the
        // two neighbouring candidate columns; a centre-only
        // gate (both columns resolving to one chunk centre,
        // or the wrong chunk's centre) cannot flip. Exact
        // sampled positions are recorded, in order.
        for (lo, hi) in [(-17, -16), (-1, 0), (15, 16), (31, 32)] {
            for axis in 0..2 {
                let seen = RefCell::new(Vec::new());
                // Member only at `hi` on the tested axis.
                let at = |v: i32| {
                    let (x, z) = if axis == 0 { (v, 8) } else { (8, v) };
                    let structure = explicit_structure_predicate_at(
                        "village",
                        x,
                        62,
                        z,
                        62,
                        |sx, sy, sz| {
                            seen.borrow_mut().push((sx, sy, sz));
                            if v == hi { 1 } else { 37 }
                        },
                    );
                    let ore = explicit_ore_gate_allows_at(
                        Some("mountains"),
                        x,
                        120,
                        z,
                        |sx, sy, sz| {
                            seen.borrow_mut().push((sx, sy, sz));
                            if v == hi { 186 } else { 1 }
                        },
                    );
                    (structure, ore)
                };
                assert_eq!(at(lo), (false, false), "axis={axis} lo={lo}");
                assert_eq!(at(hi), (true, true), "axis={axis} hi={hi}");
                let (lx, lz) = if axis == 0 { (lo, 8) } else { (8, lo) };
                let (hx, hz) = if axis == 0 { (hi, 8) } else { (8, hi) };
                assert_eq!(
                    seen.into_inner(),
                    vec![(lx, 62, lz), (lx, 120, lz), (hx, 62, hz), (hx, 120, hz)],
                    "axis={axis} border {lo}/{hi} sampled verbatim, once each"
                );
            }
        }
    }

    #[test]
    fn chunk_edges_and_corners_pass_where_centre_fails() {
        // Member biome ONLY on chunk-edge columns
        // (rem_euclid 0 or 15 on the tested axis): every
        // edge candidate passes even though its chunk
        // centre (rem_euclid 8) is a non-member, and the
        // centre candidate itself fails. A gate answering
        // from the centre biome inverts every row here.
        let edge = |v: i32| matches!(v.rem_euclid(16), 0 | 15);
        for v in [-32, -17, -16, -1, 0, 15, 16, 31, 32] {
            assert!(edge(v), "fixture: {v} is an edge column");
            assert!(
                explicit_structure_predicate_at("village", v, 62, 8, 62, |x, _y, _z| {
                    if edge(x) { 1 } else { 37 }
                }),
                "village at edge x={v}"
            );
            assert!(
                explicit_ore_gate_allows_at(Some("badlands"), 8, 40, v, |_x, _y, z| {
                    if edge(z) { 37 } else { 1 }
                }),
                "badlands ore at edge z={v}"
            );
        }
        for centre in [-24, -8, 8, 24] {
            assert!(!edge(centre), "fixture: {centre} is a centre column");
            assert!(!explicit_structure_predicate_at(
                "village",
                centre,
                62,
                8,
                62,
                |x, _y, _z| if edge(x) { 1 } else { 37 },
            ));
            assert!(!explicit_ore_gate_allows_at(
                Some("badlands"),
                8,
                40,
                centre,
                |_x, _y, z| if edge(z) { 37 } else { 1 },
            ));
        }
        // Corners need BOTH axes at an edge: corner
        // candidates pass, edge-midpoints and centres fail,
        // in the positive and the negative chunk alike.
        let corner = |x: i32, z: i32| edge(x) && edge(z);
        for (x, z) in [
            (0, 0),
            (0, 15),
            (15, 0),
            (15, 15),
            (-16, -16),
            (-16, -1),
            (-1, -16),
            (-1, -1),
        ] {
            assert!(explicit_structure_predicate_at(
                "village",
                x,
                62,
                z,
                62,
                |sx, _y, sz| if corner(sx, sz) { 1 } else { 37 },
            ), "village corner ({x},{z})");
            assert!(explicit_ore_gate_allows_at(
                Some("mountains"),
                x,
                120,
                z,
                |sx, _y, sz| if corner(sx, sz) { 186 } else { 1 },
            ), "mountains corner ({x},{z})");
        }
        for (x, z) in [(0, 8), (8, 0), (15, 8), (8, 15), (8, 8), (-1, -8), (-8, -8)] {
            assert!(!explicit_structure_predicate_at(
                "village",
                x,
                62,
                z,
                62,
                |sx, _y, sz| if corner(sx, sz) { 1 } else { 37 },
            ), "village non-corner ({x},{z})");
            assert!(!explicit_ore_gate_allows_at(
                Some("mountains"),
                x,
                120,
                z,
                |sx, _y, sz| if corner(sx, sz) { 186 } else { 1 },
            ), "mountains non-corner ({x},{z})");
        }
    }

    #[test]
    fn quart_borders_flip_without_rounding() {
        // One biome quart (4 columns) is the member region:
        // the columns just outside it fail, both edge
        // columns inside it pass — on x, on z, and (ore)
        // on y. Rounding the candidate to a chunk centre,
        // or to the wrong quart, moves at least one edge.
        for (outside_lo, edge_lo, edge_hi, outside_hi) in
            [(3, 4, 7, 8), (-5, -4, -1, 0), (11, 12, 15, 16)]
        {
            let member_x = |x: i32| (edge_lo..=edge_hi).contains(&x);
            for (x, want) in [
                (outside_lo, false),
                (edge_lo, true),
                (edge_hi, true),
                (outside_hi, false),
            ] {
                assert_eq!(
                    explicit_structure_predicate_at(
                        "village",
                        x,
                        62,
                        8,
                        62,
                        |sx, _y, _z| if member_x(sx) { 1 } else { 37 },
                    ),
                    want,
                    "village quart x={x}"
                );
                assert_eq!(
                    explicit_ore_gate_allows_at(
                        Some("mountains"),
                        8,
                        120,
                        x,
                        |_sx, _y, sz| if member_x(sz) { 186 } else { 1 },
                    ),
                    want,
                    "mountains quart z={x}"
                );
            }
        }
        // Y quart for ore: meadow quart at y in -4..=-1
        // over a plains surface column; both quart edges
        // place, the columns above/below do not.
        for (y, want) in [(-5, false), (-4, true), (-1, true), (0, false)] {
            assert_eq!(
                explicit_ore_gate_allows_at(
                    Some("mountains"),
                    8,
                    y,
                    8,
                    |_x, sy, _z| if (-4..=-1).contains(&sy) { 186 } else { 1 },
                ),
                want,
                "mountains y-quart y={y}"
            );
        }
    }

    #[test]
    fn quart_cell_corners_swapped_axes_and_y_quart_flip_verbatim() {
        // Gap in the quart pin above: it only crossed a
        // quart on structure-x / ore-z / ore-y, one axis at
        // a time, without recording sampled positions. Here
        // ONE member quart cell (x 4..=7, z -4..=-1: the
        // z quart straddles the sign seam) decides both
        // APIs, so structure-z and ore-x quart borders are
        // crossed too, all four cell corners pass, and the
        // columns just outside every side (and the diagonal
        // outside corners) fail. Exact sampled positions
        // are recorded in order: quart rounding, centre
        // substitution, or an axis swap moves a sample.
        let in_cell = |x: i32, z: i32| (4..=7).contains(&x) && (-4..=-1).contains(&z);
        let cases: &[((i32, i32), bool)] = &[
            ((4, -4), true),
            ((4, -1), true),
            ((7, -4), true),
            ((7, -1), true),
            ((3, -2), false),
            ((8, -2), false),
            ((5, -5), false),
            ((5, 0), false),
            ((3, -5), false),
            ((8, 0), false),
        ];
        let seen = RefCell::new(Vec::new());
        for &((x, z), want) in cases {
            assert_eq!(
                explicit_structure_predicate_at("village", x, 62, z, 62, |sx, sy, sz| {
                    seen.borrow_mut().push((sx, sy, sz));
                    if in_cell(sx, sz) { 1 } else { 37 }
                }),
                want,
                "village quart cell ({x},{z})"
            );
            assert_eq!(
                explicit_ore_gate_allows_at(Some("mountains"), x, 120, z, |sx, sy, sz| {
                    seen.borrow_mut().push((sx, sy, sz));
                    if in_cell(sx, sz) { 186 } else { 1 }
                }),
                want,
                "mountains quart cell ({x},{z})"
            );
        }
        let expected: Vec<(i32, i32, i32)> = cases
            .iter()
            .flat_map(|&((x, z), _)| [(x, 62, z), (x, 120, z)])
            .collect();
        assert_eq!(seen.into_inner(), expected, "sampled verbatim, once each");
        // Structure Y quart: deep_dark (190) fills exactly
        // the y quart -32..=-29, so trial_chambers (biome
        // != deep_dark) fails on both quart edges and
        // passes one block outside each; `height` stays
        // out of it (extreme height, same answers).
        for (y, want) in [(-33, true), (-32, false), (-29, false), (-28, true)] {
            assert_eq!(
                explicit_structure_predicate_at(
                    "trial_chambers",
                    8,
                    y,
                    8,
                    i32::MAX,
                    |_x, sy, _z| if (-32..=-29).contains(&sy) { 190 } else { 1 },
                ),
                want,
                "trial_chambers y-quart y={y}"
            );
        }
        // Quart-border correctness flips no contract leg.
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn ore_gate_cell_borders_sample_verbatim_cave_then_fallback() {
        // The cell API was border-pinned only via `_at`
        // above; pin `explicit_ore_gate_allows_cell`
        // itself. Chunk borders, both axes: the cave leg
        // is a member only on the `hi` column and decides
        // alone -- the surface leg offers a member biome
        // everywhere, so sampling it (or rounding either
        // column to a chunk centre / neighbouring quart)
        // flips `lo` to a pass. Cave positions recorded
        // verbatim, once each; surface never sampled.
        for (lo, hi) in [(-17, -16), (-1, 0), (15, 16), (31, 32)] {
            for axis in 0..2 {
                let cave_seen = RefCell::new(Vec::new());
                let surface_seen = RefCell::new(Vec::new());
                for v in [lo, hi] {
                    let (x, z) = if axis == 0 { (v, 8) } else { (8, v) };
                    assert_eq!(
                        explicit_ore_gate_allows_cell(
                            Some("mountains"),
                            x,
                            120,
                            z,
                            |sx, sy, sz| {
                                cave_seen.borrow_mut().push((sx, sy, sz));
                                Some(if v == hi { 186 } else { 1 })
                            },
                            |sx, sy, sz| {
                                surface_seen.borrow_mut().push((sx, sy, sz));
                                186
                            },
                        ),
                        v == hi,
                        "cell cave axis={axis} v={v}"
                    );
                }
                let (lx, lz) = if axis == 0 { (lo, 8) } else { (8, lo) };
                let (hx, hz) = if axis == 0 { (hi, 8) } else { (8, hi) };
                assert_eq!(
                    cave_seen.into_inner(),
                    vec![(lx, 120, lz), (hx, 120, hz)],
                    "axis={axis} border {lo}/{hi} cave verbatim"
                );
                assert!(
                    surface_seen.into_inner().is_empty(),
                    "axis={axis} border {lo}/{hi} surface unsampled"
                );
            }
        }
        // Quart-cell borders on the fallback leg: no cave
        // quart anywhere, surface member only inside the
        // one quart cell x 4..=7, z -4..=-1 (z straddles
        // the sign seam). All four corners pass, the
        // columns just outside every side fail, and BOTH
        // legs record every exact cell position in order:
        // quart rounding, centre substitution, or an axis
        // swap on either leg moves a recorded sample.
        let in_cell = |x: i32, z: i32| (4..=7).contains(&x) && (-4..=-1).contains(&z);
        let cases: &[((i32, i32), bool)] = &[
            ((4, -4), true),
            ((4, -1), true),
            ((7, -4), true),
            ((7, -1), true),
            ((3, -2), false),
            ((8, -2), false),
            ((5, -5), false),
            ((5, 0), false),
        ];
        let cave_seen = RefCell::new(Vec::new());
        let surface_seen = RefCell::new(Vec::new());
        for &((x, z), want) in cases {
            assert_eq!(
                explicit_ore_gate_allows_cell(
                    Some("badlands"),
                    x,
                    40,
                    z,
                    |sx, sy, sz| {
                        cave_seen.borrow_mut().push((sx, sy, sz));
                        None
                    },
                    |sx, sy, sz| {
                        surface_seen.borrow_mut().push((sx, sy, sz));
                        if in_cell(sx, sz) { 37 } else { 1 }
                    },
                ),
                want,
                "cell fallback quart ({x},{z})"
            );
        }
        let expected: Vec<(i32, i32, i32)> =
            cases.iter().map(|&((x, z), _)| (x, 40, z)).collect();
        assert_eq!(cave_seen.into_inner(), expected, "cave verbatim");
        assert_eq!(surface_seen.into_inner(), expected, "surface verbatim");
        // Y quart border on the fallback leg: surface
        // member only in y -4..=-1; both quart edges pass,
        // one block outside each fails, positions verbatim.
        let seen = RefCell::new(Vec::new());
        for (y, want) in [(-5, false), (-4, true), (-1, true), (0, false)] {
            assert_eq!(
                explicit_ore_gate_allows_cell(
                    Some("mountains"),
                    8,
                    y,
                    8,
                    |sx, sy, sz| {
                        seen.borrow_mut().push((sx, sy, sz));
                        None
                    },
                    |sx, sy, sz| {
                        seen.borrow_mut().push((sx, sy, sz));
                        if (-4..=-1).contains(&sy) { 186 } else { 1 }
                    },
                ),
                want,
                "cell fallback y-quart y={y}"
            );
        }
        assert_eq!(
            seen.into_inner(),
            vec![
                (8, -5, 8),
                (8, -5, 8),
                (8, -4, 8),
                (8, -4, 8),
                (8, -1, 8),
                (8, -1, 8),
                (8, 0, 8),
                (8, 0, 8),
            ],
            "y-quart cave+surface verbatim, once each"
        );
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn ore_gate_cell_chunk_border_fallback_verbatim_mixed_cave_decision() {
        // Gap in the cell border pin above: chunk borders
        // were crossed on the cave leg only, and the
        // fallback leg only at quart borders. Here the
        // fallback itself crosses every chunk-border
        // shape (positive, negative, the -1/0 seam, both
        // axes), and adjacent border cells mix the legs:
        // a `None` cave cell falls back while its
        // neighbour's `Some` cave biome decides alone.
        // One interleaved log pins cave-before-surface,
        // exact positions, and exactly which cells sample
        // the surface -- rounding either leg to a chunk
        // centre, sampling the surface for a decided cave
        // cell, or deciding the pair from one cell moves
        // or drops a log entry. Badlands 37 is the gate
        // member, plains 1 the non-member.
        let scenarios: [(
            [Option<i32>; 2],
            [i32; 2],
            [bool; 2],
            &[(&str, usize)],
        ); 3] = [
            // Fallback only: surface member on `hi` alone.
            (
                [None, None],
                [1, 37],
                [false, true],
                &[
                    ("cave", 0),
                    ("surface", 0),
                    ("cave", 1),
                    ("surface", 1),
                ],
            ),
            // Cave blocks spill: the fallback passes `lo`,
            // then the non-member cave quart refuses `hi`
            // despite the member surface column there.
            (
                [None, Some(1)],
                [37, 37],
                [true, false],
                &[("cave", 0), ("surface", 0), ("cave", 1)],
            ),
            // Cave rescues: the member cave quart passes
            // `lo` despite the non-member surface, then
            // the fallback refuses `hi`.
            (
                [Some(37), None],
                [1, 1],
                [true, false],
                &[("cave", 0), ("cave", 1), ("surface", 1)],
            ),
        ];
        for (lo, hi) in [(-17, -16), (-1, 0), (15, 16), (31, 32)] {
            for axis in 0..2 {
                for (scenario, (cave, surface, want, legs)) in
                    scenarios.iter().enumerate()
                {
                    let seen = RefCell::new(Vec::new());
                    for (idx, v) in [lo, hi].into_iter().enumerate() {
                        let (x, z) = if axis == 0 { (v, 8) } else { (8, v) };
                        assert_eq!(
                            explicit_ore_gate_allows_cell(
                                Some("badlands"),
                                x,
                                40,
                                z,
                                |sx, sy, sz| {
                                    seen.borrow_mut()
                                        .push(("cave", sx, sy, sz));
                                    cave[idx]
                                },
                                |sx, sy, sz| {
                                    seen.borrow_mut()
                                        .push(("surface", sx, sy, sz));
                                    surface[idx]
                                },
                            ),
                            want[idx],
                            "axis={axis} border {lo}/{hi} \
                             scenario={scenario} v={v}"
                        );
                    }
                    let expected: Vec<(&str, i32, i32, i32)> = legs
                        .iter()
                        .map(|&(leg, idx)| {
                            let v = [lo, hi][idx];
                            let (x, z) =
                                if axis == 0 { (v, 8) } else { (8, v) };
                            (leg, x, 40, z)
                        })
                        .collect();
                    assert_eq!(
                        seen.into_inner(),
                        expected,
                        "axis={axis} border {lo}/{hi} \
                         scenario={scenario} verbatim, once each"
                    );
                }
            }
        }
        // Diagonal chunk corners on the fallback leg
        // (mountains gate, meadow 186 member): the exact
        // corner cells pass, every cell one step across
        // either border -- edge or diagonal -- fails,
        // with both legs sampled verbatim per cell.
        let cases: &[((i32, i32), bool)] = &[
            ((15, 15), true),
            ((15, 16), false),
            ((16, 15), false),
            ((16, 16), false),
            ((-1, -1), true),
            ((-1, 0), false),
            ((0, -1), false),
            ((0, 0), false),
        ];
        let seen = RefCell::new(Vec::new());
        for &((x, z), want) in cases {
            assert_eq!(
                explicit_ore_gate_allows_cell(
                    Some("mountains"),
                    x,
                    120,
                    z,
                    |sx, sy, sz| {
                        seen.borrow_mut().push(("cave", sx, sy, sz));
                        None
                    },
                    |sx, sy, sz| {
                        seen.borrow_mut().push(("surface", sx, sy, sz));
                        if matches!((sx, sz), (15, 15) | (-1, -1)) {
                            186
                        } else {
                            1
                        }
                    },
                ),
                want,
                "cell fallback corner ({x},{z})"
            );
        }
        let expected: Vec<(&str, i32, i32, i32)> = cases
            .iter()
            .flat_map(|&((x, z), _)| {
                [("cave", x, 120, z), ("surface", x, 120, z)]
            })
            .collect();
        assert_eq!(
            seen.into_inner(),
            expected,
            "corner cave+surface verbatim, once each"
        );
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn ore_gate_at_extreme_chunk_quart_borders_sample_verbatim() {
        // Gap in the border pins above: chunk/quart
        // borders were crossed only near the origin, and
        // the i32-extreme positions only with an
        // unconditional member answer. Here the borders
        // themselves sit at the i32 edges -- chunk
        // borders MIN+15|MIN+16 and MAX-16|MAX-15,
        // quart borders MIN+3|MIN+4 and MAX-4|MAX-3 --
        // on both axes, both gates, member on the `hi`
        // side and then on the `lo` side. The sampler
        // decides from the SAMPLED coordinate, so any
        // offset/rounding arithmetic added inside the
        // API (overflowing or wrapping at these edges)
        // flips a verdict as well as moving a recorded
        // sample; each position is sampled verbatim,
        // exactly once, in order.
        let borders = [
            (i32::MIN + 15, i32::MIN + 16),
            (i32::MAX - 16, i32::MAX - 15),
            (i32::MIN + 3, i32::MIN + 4),
            (i32::MAX - 4, i32::MAX - 3),
        ];
        for (lo, hi) in borders {
            for axis in 0..2 {
                for (gate, member, y) in
                    [("mountains", 186, 120), ("badlands", 37, 40)]
                {
                    for member_on_hi in [true, false] {
                        let seen = RefCell::new(Vec::new());
                        for v in [lo, hi] {
                            let (x, z) =
                                if axis == 0 { (v, 8) } else { (8, v) };
                            assert_eq!(
                                explicit_ore_gate_allows_at(
                                    Some(gate),
                                    x,
                                    y,
                                    z,
                                    |sx, sy, sz| {
                                        seen.borrow_mut()
                                            .push((sx, sy, sz));
                                        let sampled =
                                            if axis == 0 { sx } else { sz };
                                        let member_side = if member_on_hi {
                                            hi
                                        } else {
                                            lo
                                        };
                                        if sampled == member_side {
                                            member
                                        } else {
                                            1
                                        }
                                    },
                                ),
                                (v == hi) == member_on_hi,
                                "{gate} axis={axis} border {lo}/{hi} \
                                 member_on_hi={member_on_hi} v={v}"
                            );
                        }
                        let (lx, lz) =
                            if axis == 0 { (lo, 8) } else { (8, lo) };
                        let (hx, hz) =
                            if axis == 0 { (hi, 8) } else { (8, hi) };
                        assert_eq!(
                            seen.into_inner(),
                            vec![(lx, y, lz), (hx, y, hz)],
                            "{gate} axis={axis} border {lo}/{hi} \
                             member_on_hi={member_on_hi} verbatim"
                        );
                    }
                }
            }
        }
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn per_position_apis_are_crate_private_and_not_live() {
        // Visibility pin (needles split so this test cannot
        // satisfy itself): all three per-position APIs
        // stay `pub(crate)` — same-crate production
        // callers (structures.rs / the worldgen.rs ore
        // loop); widening any to `pub`
        // fails here. Border correctness above flips no
        // contract leg: no tag bundle ships, so `is_live()`
        // stays false.
        let src = include_str!("biome_predicate.rs");
        for name in [
            concat!("explicit_structure_", "predicate_at"),
            concat!("explicit_ore_gate_", "allows_at"),
            concat!("explicit_ore_gate_", "allows_cell"),
        ] {
            assert_eq!(
                src.matches(&format!("pub(crate) fn {name}")).count(),
                1,
                "{name} must be defined once, pub(crate)"
            );
            // Exactly one `fn <name>` definition in the
            // file, and (above) it is the pub(crate) one:
            // no pub / pub(super) / pub(in ..) twin.
            assert_eq!(
                src.matches(&format!("fn {name}")).count(),
                1,
                "{name} must be defined exactly once"
            );
        }
        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }
}

/// Badlands membership for the non-ore uses in
/// `src/worldgen.rs` (bands / mesa checks; the surface
/// rules take `cached_explicit_ore_gate_set("badlands")`
/// slices directly): same cached explicit set as the ore
/// gate. Wiring DONE — every former
/// `BADLAND_BIOMES.contains(&biome)` use answers here and
/// the const is deleted, one badlands definition. NOT
/// `#minecraft:is_badlands`: this answers `true` for
/// Bedrock-only plateau 39 (currently producer-less, see
/// [`explicit_badlands_ore_set`]), which the future vanilla
/// tag set {37, 38, 165} would answer `false` for.
pub fn explicit_badlands_biome_contains(biome: i32) -> bool {
    cached_explicit_ore_gate_set("badlands")
        .is_some_and(|set| set.contains(biome))
}

/// Canonical Bedrock names for the badlands clay-band
/// sentinels 0..=6, in Horizon `ClayBandBlocks` field
/// order (terracotta, orange, yellow, brown, red, white,
/// light_gray; plain terracotta is `hardened_clay` on
/// Bedrock). This file is the single band-name owner:
/// `src/worldgen.rs` holds no band table of its own --
/// its `badland_band`/`badland_band_index` readers take
/// this const (length clamp) and
/// [`badland_band_name_or_default`] (name lookup), so
/// those two are production-live. The only remaining
/// copy is ids 0..=6 of `src/live48/material_stage.rs`
/// `BLOCK_NAMES` (its repoint is owed there, not this
/// lane); until then the pin test below asserts
/// material_stage's prefix still equals this table and
/// that worldgen defines no `BADLAND_BAND_NAMES` table
/// of its own (zero duplicate definition), so neither
/// copy can drift or reappear silently. No second band
/// table lives in this file (source-pinned by the test:
/// each name literal occurs exactly once).
pub(crate) const BADLAND_BAND_NAMES: &[&str; 7] = &[
    "minecraft:hardened_clay",
    "minecraft:orange_terracotta",
    "minecraft:yellow_terracotta",
    "minecraft:brown_terracotta",
    "minecraft:red_terracotta",
    "minecraft:white_terracotta",
    "minecraft:light_gray_terracotta",
];

/// Band name for one clay-band sentinel id, `None`
/// outside 0..=6 (fail-closed; the caller owns any
/// fallback policy).
pub(crate) fn badland_band_name(sentinel: usize) -> Option<&'static str> {
    BADLAND_BAND_NAMES.get(sentinel).copied()
}

/// Band name with worldgen's current fallback policy,
/// moved here verbatim so the repoint is behaviour-
/// preserving: a present sentinel clamps to the last
/// band, a missing one (`MaterialSurface::band`
/// answered `None`, negative band index) falls back to
/// band 0. Takes the raw sentinel id (`BlockStateId.0`)
/// so this file names no registry type.
pub(crate) fn badland_band_name_or_default(
    sentinel: Option<u32>,
) -> &'static str {
    // Clamp first, then answer through the strict
    // accessor: the clamped index is always in
    // 0..=6, so the fallback is unreachable today.
    // The clamp index is saturating and the
    // fallback reads through `first()`, not `[0]`:
    // `len() - 1` would underflow (and `[0]` would
    // panic) if the table ever shrank to empty, so
    // no input -- however extreme -- and no table
    // size can panic here.
    // Note the domain split: sentinel 39 here is
    // just an out-of-range band id (clamps to band
    // 6); biome id 39 (`badlands_plateau`) is a
    // different domain, answered by
    // [`explicit_badlands_biome_contains`].
    let index = sentinel
        .map(|id| {
            (id as usize)
                .min(BADLAND_BAND_NAMES.len().saturating_sub(1))
        })
        .unwrap_or(0);
    badland_band_name(index).unwrap_or_else(|| {
        BADLAND_BAND_NAMES.first().copied().unwrap_or("")
    })
}

#[cfg(all(test, feature = "g1-tests"))]
mod badland_band_name_tests {
    use super::*;

    #[test]
    fn band_names_are_exactly_the_seven_clay_bands_in_order() {
        // Expected names built with concat! so this test
        // is not a second copy of the table in-file.
        let expected = [
            concat!("minecraft:", "hardened_clay"),
            concat!("minecraft:", "orange_terracotta"),
            concat!("minecraft:", "yellow_terracotta"),
            concat!("minecraft:", "brown_terracotta"),
            concat!("minecraft:", "red_terracotta"),
            concat!("minecraft:", "white_terracotta"),
            concat!("minecraft:", "light_gray_terracotta"),
        ];
        assert_eq!(BADLAND_BAND_NAMES.len(), 7);
        assert_eq!(*BADLAND_BAND_NAMES, expected);
        // No duplicate band name.
        let unique: BTreeSet<_> =
            BADLAND_BAND_NAMES.iter().collect();
        assert_eq!(unique.len(), BADLAND_BAND_NAMES.len());
        // Pairwise uniqueness with positions (the set
        // check above cannot name a duplicated pair),
        // plus uniqueness of the unprefixed suffixes:
        // every band carries the `minecraft:` prefix
        // exactly once and no two suffixes collide, so
        // a future rename cannot hide a duplicate
        // behind a namespace change.
        for i in 0..BADLAND_BAND_NAMES.len() {
            let suffix = BADLAND_BAND_NAMES[i]
                .strip_prefix(concat!("mine", "craft:"))
                .unwrap_or_else(|| {
                    panic!("band {i} lacks namespace prefix")
                });
            assert!(!suffix.is_empty(), "band {i} empty suffix");
            assert!(
                !suffix.contains(':'),
                "band {i} suffix {suffix} has a second colon"
            );
            for j in (i + 1)..BADLAND_BAND_NAMES.len() {
                assert_ne!(
                    BADLAND_BAND_NAMES[i], BADLAND_BAND_NAMES[j],
                    "bands {i} and {j} duplicate"
                );
                assert_ne!(
                    suffix,
                    BADLAND_BAND_NAMES[j]
                        .strip_prefix(concat!("mine", "craft:"))
                        .unwrap_or(""),
                    "band suffixes {i} and {j} duplicate"
                );
            }
        }
        // Order is positional, not sorted: the table is
        // neither alphabetical nor its own reverse, and
        // the accessor sequence (not just the const)
        // reproduces the expected order front-to-back
        // while the reversed accessor sequence does not.
        let mut sorted = BADLAND_BAND_NAMES.to_vec();
        sorted.sort_unstable();
        assert_ne!(sorted.as_slice(), BADLAND_BAND_NAMES.as_slice());
        let forward: Vec<_> = (0..BADLAND_BAND_NAMES.len())
            .map(|i| badland_band_name(i).unwrap())
            .collect();
        assert_eq!(forward.as_slice(), expected.as_slice());
        let mut reversed = forward.clone();
        reversed.reverse();
        assert_ne!(reversed.as_slice(), expected.as_slice());
        assert_ne!(expected[0], expected[6]);
        // Accessor: exact per sentinel, None outside.
        for (i, name) in expected.iter().enumerate() {
            assert_eq!(badland_band_name(i), Some(*name), "{i}");
            assert_eq!(
                badland_band_name_or_default(Some(i as u32)),
                *name,
                "{i}"
            );
        }
        // Strict-accessor None extremes: first outside,
        // far outside, the top of the u32 sentinel
        // domain, and the top of usize all answer None
        // -- never clamp to band 6 (that fallback is
        // or_default's policy, pinned below), never wrap
        // to band 0, never panic. Last valid sentinel 6
        // stays Some (also covered by the loop above).
        assert_eq!(badland_band_name(6), Some(expected[6]));
        for outside in [
            7usize,
            8,
            100,
            1_000,
            u32::MAX as usize,
            usize::MAX - 1,
            usize::MAX,
        ] {
            assert_eq!(
                badland_band_name(outside),
                None,
                "{outside} must be None, not clamped/wrapped"
            );
            assert_ne!(
                badland_band_name(outside),
                Some(expected[6]),
                "{outside} must not clamp to band 6"
            );
            assert_ne!(
                badland_band_name(outside),
                Some(expected[0]),
                "{outside} must not wrap to band 0"
            );
        }
        // Worldgen fallback policy, verbatim: clamp high
        // sentinels to the last band (index 6), None to
        // band 0. Pin both clamp extremes and the exact
        // boundary: index 6 stays itself, every index
        // above it -- first outside, far outside, and the
        // u32 extremes -- lands on index 6, never wraps
        // to 0 or panics; Some(0) and None both land on
        // index 0.
        assert_eq!(
            badland_band_name_or_default(Some(6)),
            expected[6]
        );
        assert_ne!(
            badland_band_name_or_default(Some(6)),
            expected[5]
        );
        for clamped in [7u32, 8, 100, 1_000, u32::MAX - 1, u32::MAX] {
            assert_eq!(
                badland_band_name_or_default(Some(clamped)),
                expected[6],
                "{clamped} must clamp to band index 6"
            );
        }
        assert_eq!(
            badland_band_name_or_default(Some(0)),
            expected[0]
        );
        assert_eq!(badland_band_name_or_default(None), expected[0]);
        // Exhaustive low-domain index pin: every
        // sentinel 0..=255 (39 included) is strict-
        // `Some` iff <= 6 and clamps to
        // `expected[min(sentinel, 6)]` -- no off-by-
        // one, wrap, or biome-domain leak anywhere in
        // the range biome ids also occupy.
        for sentinel in 0u32..=255 {
            let strict = if sentinel <= 6 {
                Some(expected[sentinel as usize])
            } else {
                None
            };
            assert_eq!(
                badland_band_name(sentinel as usize),
                strict,
                "strict sentinel {sentinel}"
            );
            assert_eq!(
                badland_band_name_or_default(Some(sentinel)),
                expected[(sentinel as usize).min(6)],
                "clamp sentinel {sentinel}"
            );
        }
        // Sentinel 39 explicit at both accessors (the
        // biome-domain half is pinned just below):
        // strict `None`, never band 6/0; clamped to
        // band 6, never band 0.
        assert_eq!(badland_band_name(39), None);
        assert_ne!(badland_band_name(39), Some(expected[6]));
        assert_ne!(badland_band_name(39), Some(expected[0]));
        assert_eq!(
            badland_band_name_or_default(Some(39)),
            expected[6]
        );
        // Index code-fix source pin: the clamp index
        // is the saturating form exactly once, with
        // no underflowing `len() - 1` clamp and no
        // direct `[0]` fallback left in this file.
        let clamp_src = include_str!("biome_predicate.rs");
        assert_eq!(
            clamp_src
                .matches(concat!(
                    "BADLAND_BAND_NAMES.len().saturating_",
                    "sub(1)"
                ))
                .count(),
            1
        );
        assert_eq!(
            clamp_src
                .matches(concat!("BADLAND_BAND_NAMES.len() ", "- 1"))
                .count(),
            0
        );
        assert_eq!(
            clamp_src
                .matches(concat!(
                    "unwrap_or(BADLAND_BAND_",
                    "NAMES[0])"
                ))
                .count(),
            0
        );
        // Id-39 domain split, pinned explicitly: biome
        // id 39 is `badlands_plateau`, a badlands
        // member at the explicit gate (neighbours on
        // both sides and the signed extremes are not),
        // while 39 as a clay-band sentinel is simply
        // out of range -- strict accessor `None`,
        // fallback accessor clamped to band 6, never
        // band 0. Same for every badlands biome id
        // reused as a sentinel: membership in one
        // domain must not leak into the other.
        assert_eq!(BADLANDS_PLATEAU_BIOME_ID, 39);
        for biome in [37, 38, BADLANDS_PLATEAU_BIOME_ID, 165] {
            assert!(
                explicit_badlands_biome_contains(biome),
                "biome {biome} must be a badlands member"
            );
            assert_eq!(
                badland_band_name(biome as usize),
                None,
                "sentinel {biome} must be strict-None"
            );
            assert_eq!(
                badland_band_name_or_default(Some(biome as u32)),
                expected[6],
                "sentinel {biome} must clamp to band 6"
            );
        }
        assert_ne!(
            badland_band_name_or_default(Some(39)),
            expected[0]
        );
        for biome in [36, 40, 164, 166, -39, i32::MIN, i32::MAX] {
            assert!(
                !explicit_badlands_biome_contains(biome),
                "biome {biome} must not be a badlands member"
            );
        }
        // Exhaustive domain split: sweep every integer
        // that could plausibly be confused across the two
        // domains (negatives, all Bedrock biome ids, and
        // well past them) and pin both answers per id.
        // Biome membership is exactly {37, 38, 39, 165}
        // at every explicit entry point; the same integer
        // as a clay-band sentinel is strict-`Some` exactly
        // for 0..=6 and clamps to `expected[min(id, 6)]`.
        // The two positive sets are disjoint, so no id --
        // 39 included -- is both a badlands member and a
        // valid band sentinel, and neither domain's
        // answer can be derived from the other's.
        let badlands_set = explicit_badlands_ore_set().unwrap();
        let badlands_cached =
            cached_explicit_ore_gate_set("badlands").unwrap();
        assert_eq!(
            EXPLICIT_BADLANDS_ORE_BIOME_IDS,
            [37, 38, BADLANDS_PLATEAU_BIOME_ID, 165].as_slice()
        );
        assert_eq!(
            badlands_set.iter().collect::<Vec<_>>(),
            vec![37, 38, 39, 165]
        );
        assert_eq!(
            badlands_cached.iter().collect::<Vec<_>>(),
            vec![37, 38, 39, 165]
        );
        let mut members = Vec::new();
        let mut valid_sentinels = Vec::new();
        for id in -512i32..=1024 {
            let member = matches!(id, 37 | 38 | 39 | 165);
            if member {
                members.push(id);
            }
            assert_eq!(
                explicit_badlands_biome_contains(id),
                member,
                "biome-domain membership for {id}"
            );
            assert_eq!(
                badlands_set.contains(id),
                member,
                "explicit badlands set for {id}"
            );
            assert_eq!(
                badlands_cached.contains(id),
                member,
                "cached badlands set for {id}"
            );
            assert_eq!(
                explicit_ore_gate_allows(Some("badlands"), id),
                member,
                "badlands ore gate for {id}"
            );
            if id >= 0 {
                let strict = if id <= 6 {
                    valid_sentinels.push(id);
                    Some(expected[id as usize])
                } else {
                    None
                };
                assert_eq!(
                    badland_band_name(id as usize),
                    strict,
                    "strict band sentinel {id}"
                );
                assert_eq!(
                    badland_band_name_or_default(Some(id as u32)),
                    expected[(id as usize).min(6)],
                    "clamped band sentinel {id}"
                );
                assert!(
                    !(member && strict.is_some()),
                    "id {id} is both badlands member and valid band"
                );
            }
        }
        assert_eq!(members, vec![37, 38, 39, 165]);
        assert_eq!(valid_sentinels, vec![0, 1, 2, 3, 4, 5, 6]);
        assert!(
            members.iter().all(|id| !valid_sentinels.contains(id)),
            "badlands biome ids and band sentinels must be disjoint"
        );
        // The split at its sharpest, restated after the
        // sweep: 39 answers member in the biome domain
        // and out-of-range/clamped in the sentinel
        // domain, while every valid sentinel 0..=6
        // answers non-member as a biome.
        assert!(explicit_badlands_biome_contains(39));
        assert_eq!(badland_band_name(39), None);
        assert_eq!(
            badland_band_name_or_default(Some(39)),
            expected[6]
        );
        for sentinel in 0i32..=6 {
            assert!(
                !explicit_badlands_biome_contains(sentinel),
                "valid band sentinel {sentinel} must not be a badlands biome"
            );
        }
        // The still-duplicated material_stage prefix
        // (ids 0..=6) must not drift from the canonical
        // table until its repoint lands.
        assert_eq!(
            &crate::live48::material_stage::BLOCK_NAMES[..7],
            expected.as_slice()
        );
        // One table in-file + pub(crate) visibility pins:
        // each name literal occurs exactly once (the
        // const), and the owner items are pub(crate),
        // never pub.
        let src = include_str!("biome_predicate.rs");
        for name in expected {
            assert_eq!(
                src.matches(&format!("\"{name}\"")).count(),
                1,
                "{name} must appear once in-file"
            );
        }
        for decl in [
            concat!("pub(crate) const BADLAND_BAND_", "NAMES"),
            concat!("pub(crate) fn badland_band_", "name("),
            concat!(
                "pub(crate) fn badland_band_name_or_",
                "default("
            ),
        ] {
            assert_eq!(src.matches(decl).count(), 1, "{decl}");
        }
        assert_eq!(
            src.matches(concat!("pub const BADLAND_BAND_", "NAMES"))
                .count(),
            0
        );
        assert_eq!(
            src.matches(concat!("pub fn badland_band_", "name"))
                .count(),
            0
        );
        // Single-owner pin across the caller file:
        // worldgen defines no band table of its own
        // (zero duplicate definition) and reads this
        // owner through qualified paths.
        let worldgen = include_str!("../worldgen.rs");
        for dup in [
            concat!("const BADLAND_BAND_", "NAMES"),
            concat!("static BADLAND_BAND_", "NAMES"),
        ] {
            assert_eq!(worldgen.matches(dup).count(), 0, "{dup}");
        }
        for qualified in [
            concat!(
                "biome_predicate::BADLAND_BAND_",
                "NAMES"
            ),
            concat!(
                "biome_predicate::badland_band_name_or_",
                "default("
            ),
        ] {
            assert!(
                worldgen.matches(qualified).count() >= 1,
                "worldgen must read {qualified}"
            );
        }
        // Name-shape pin: every suffix is plain
        // snake_case (lowercase letters and single
        // interior underscores), so a rename cannot
        // smuggle in case, digits, or a doubled /
        // trailing separator past the exact table.
        for (i, name) in expected.iter().enumerate() {
            let suffix = (*name)
                .strip_prefix(concat!("mine", "craft:"))
                .unwrap();
            assert!(
                suffix
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_lowercase()),
                "band {i} suffix must start lowercase"
            );
            assert!(
                suffix.chars().all(|c| {
                    c.is_ascii_lowercase() || c == '_'
                }),
                "band {i} suffix {suffix} not snake_case"
            );
            assert!(
                !suffix.ends_with('_')
                    && !suffix.contains("__"),
                "band {i} suffix {suffix} bad underscore"
            );
        }
        // Power-of-two boundary extremes: every
        // 2^k-1 / 2^k / 2^k+1 sentinel from 2^3 to
        // the i32/u32 tops is strict-None and clamps
        // to band 6 (never band 0 or 5), so no
        // width-truncation or sign-boundary sentinel
        // can wrap into a valid band.
        for sentinel in [
            7u32, 8, 9, 15, 16, 17, 255, 256, 257, 511,
            512, 513, 1_023, 1_024, 1_025, 65_535,
            65_536, 65_537, (1 << 24) - 1, 1 << 24,
            (1 << 24) + 1, i32::MAX as u32 - 1,
            i32::MAX as u32, i32::MAX as u32 + 1,
            u32::MAX - 1, u32::MAX,
        ] {
            assert_eq!(
                badland_band_name(sentinel as usize),
                None,
                "strict boundary sentinel {sentinel}"
            );
            let clamped =
                badland_band_name_or_default(Some(sentinel));
            assert_eq!(clamped, expected[6], "{sentinel}");
            assert_ne!(clamped, expected[0], "{sentinel}");
            assert_ne!(clamped, expected[5], "{sentinel}");
            assert!(
                BADLAND_BAND_NAMES.contains(&clamped),
                "{sentinel} clamp must stay in table"
            );
        }
        // Strict accessor just past the u32 sentinel
        // domain (where usize is wider): still None,
        // never a truncated valid band.
        if let Some(past_u32) =
            (u32::MAX as usize).checked_add(1)
        {
            assert_eq!(badland_band_name(past_u32), None);
            assert_eq!(
                badland_band_name(past_u32 + 6),
                None
            );
        }
        // Owner no-bypass pin: the caller never calls
        // the strict accessor (its fallback policy is
        // the clamped one above) and never indexes
        // the table directly, and the four band-only
        // names appear nowhere in the caller -- a
        // renamed duplicate table there would need
        // them. (Bands 0/1/5 are excluded: the caller
        // legitimately names those blocks in surface
        // rules.) Needles are concat!-built so this
        // test adds no second copy in-file.
        for bypass in [
            concat!("badland_band_", "name("),
            concat!("BADLAND_BAND_", "NAMES["),
        ] {
            assert_eq!(
                worldgen.matches(bypass).count(),
                0,
                "worldgen must not bypass owner via {bypass}"
            );
        }
        for i in [2usize, 3, 4, 6] {
            assert_eq!(
                worldgen
                    .matches(&format!("\"{}\"", expected[i]))
                    .count(),
                0,
                "band-only name {} must stay owner-only",
                expected[i]
            );
        }
        // Sole-owner surface pin: the pins above keep
        // worldgen from defining or bypassing the table,
        // but nothing kept the owner from being widened
        // or shadowed elsewhere -- a re-export in the
        // live48 mod or the crate lib would create a
        // second public path to the pub(crate) owner,
        // and a named table/accessor in material_stage
        // would compete with this file even while its
        // BLOCK_NAMES prefix still matched. None of
        // those three surfaces may name the table or
        // either accessor at all. Needles are
        // concat!-built so this test adds no second
        // owner declaration in-file.
        for (surface, text) in [
            ("live48 mod", include_str!("mod.rs")),
            ("crate lib", include_str!("../lib.rs")),
            (
                "material_stage",
                include_str!("material_stage.rs"),
            ),
        ] {
            for ident in [
                concat!("BADLAND_BAND_", "NAMES"),
                concat!("badland_band_", "name"),
            ] {
                assert_eq!(
                    text.matches(ident).count(),
                    0,
                    "{surface} must not name or \
                     re-export {ident}"
                );
            }
        }
        // Every worldgen mention of the owner is
        // owner-qualified: the total identifier count
        // equals the qualified-path count for both the
        // table and the fallback accessor, so no
        // unqualified import, `as` alias, or local
        // shadow can read the bands without naming
        // this owner (the >= 1 halves keep the
        // equality from passing vacuously if the
        // production reads are ever deleted).
        for (ident, qualified) in [
            (
                concat!("BADLAND_BAND_", "NAMES"),
                concat!(
                    "biome_predicate::BADLAND_BAND_",
                    "NAMES"
                ),
            ),
            (
                concat!("badland_band_name_or_", "default"),
                concat!(
                    "biome_predicate::badland_band_",
                    "name_or_default("
                ),
            ),
        ] {
            assert!(
                worldgen.matches(qualified).count() >= 1,
                "worldgen must read {qualified}"
            );
            assert_eq!(
                worldgen.matches(ident).count(),
                worldgen.matches(qualified).count(),
                "every worldgen {ident} mention must \
                 be owner-qualified"
            );
        }
        // Bare-suffix half of the band-only pin above:
        // the four band-only names are absent from
        // worldgen even without the namespace prefix,
        // so a suffix-keyed duplicate table (or a
        // format!-built name) there cannot hide behind
        // the quoted-full-name check.
        for i in [2usize, 3, 4, 6] {
            let suffix = expected[i]
                .strip_prefix(concat!("mine", "craft:"))
                .unwrap();
            assert_eq!(
                worldgen.matches(suffix).count(),
                0,
                "band-only suffix {suffix} must stay \
                 owner-only"
            );
        }
        // The one remaining duplicate is bounded to
        // exactly the material_stage prefix: each band
        // name occurs in BLOCK_NAMES at its own band
        // position and nowhere else in that table, so
        // no second copy of any band hides past id 6
        // while the prefix equality above still holds.
        let block_names =
            crate::live48::material_stage::BLOCK_NAMES;
        for (i, name) in expected.iter().enumerate() {
            let positions: Vec<usize> = block_names
                .iter()
                .enumerate()
                .filter_map(|(pos, candidate)| {
                    (*candidate == *name).then_some(pos)
                })
                .collect();
            assert_eq!(
                positions,
                vec![i],
                "{name} sole material_stage position"
            );
        }
    }
}

/// Savanna membership as Bedrock biome ids directly --
/// like [`EXPLICIT_BADLANDS_ORE_BIOME_IDS`], no name
/// lookup and no fallible step on the production path.
/// The canonical savanna definition, production-called
/// by the server Frost Walker biome gate (`src/server.rs`
/// `frost_walker_biome_can_freeze`, which calls
/// [`explicit_savanna_biome_contains`]; the former
/// name match there is deleted, as for the
/// desert/badlands families that also answer here).
/// Exact trio 35/36/163. Id <-> name differs by table
/// for 163, and the pins below keep the two apart:
/// `crate::biome_params::BEDROCK_BIOME_NAMES` (Java
/// names) has 35 `savanna`, 36 `savanna_plateau`,
/// 163 `windswept_savanna`, while
/// `BEDROCK_DEFINITION_BIOMES` (shipped Bedrock
/// identifiers) has 35 `savanna`, 36 `savanna_plateau`,
/// 163 `savanna_mutated`. Id 164
/// (`savanna_plateau_mutated` in
/// `BEDROCK_DEFINITION_BIOMES`, absent from
/// `BEDROCK_BIOME_NAMES`) is deliberately NOT a
/// member: parity with the server's former name trio,
/// so wiring this predicate changed no freeze behaviour;
/// adding 164 is a deliberate, pin-updating decision,
/// not a drive-by. The third table,
/// `crate::biome_params::JAVA_BIOME_ALIASES` (Java
/// name -> id, only where the names differ), carries
/// exactly one savanna row -- `windswept_savanna` ->
/// 163 -- and no `savanna`/`savanna_plateau` row
/// (identical in both tables above) and no
/// `savanna_mutated`/`savanna_plateau_mutated` row
/// (definition-only names, no Java alias), so name
/// resolution cannot drift 163/164 apart from this
/// set. NOT a `#minecraft:is_savanna` tag
/// resolution -- no tag bundle ships, so this explicit
/// set is replaced by the real tag when data lands.
pub(crate) const EXPLICIT_SAVANNA_BIOME_IDS: &[i32] =
    &[35, 36, 163];

/// Savanna membership check as one call: `true` exactly
/// for [`EXPLICIT_SAVANNA_BIOME_IDS`]. Unknown/negative
/// ids fail closed (`false`); the caller owns any
/// unknown-id policy (Frost Walker: End-only freeze).
/// Production-called from `src/server.rs`
/// `frost_walker_biome_can_freeze`.
pub(crate) fn explicit_savanna_biome_contains(biome: i32) -> bool {
    EXPLICIT_SAVANNA_BIOME_IDS.contains(&biome)
}

#[cfg(all(test, feature = "g1-tests"))]
mod explicit_savanna_biome_tests {
    use super::*;

    #[test]
    fn savanna_predicate_membership_is_exactly_the_trio() {
        assert_eq!(EXPLICIT_SAVANNA_BIOME_IDS, &[35, 36, 163]);
        assert_eq!(EXPLICIT_SAVANNA_BIOME_IDS.len(), 3);
        assert!(!EXPLICIT_SAVANNA_BIOME_IDS.contains(&164));
        // Id <-> name pairs pinned per table: 163 is
        // `windswept_savanna` in the Java-name table but
        // `savanna_mutated` in the shipped-definition
        // table -- neither name may be checked against
        // the other table.
        for (id, java_name, definition_name) in [
            (35, "savanna", "savanna"),
            (36, "savanna_plateau", "savanna_plateau"),
            (163, "windswept_savanna", "savanna_mutated"),
        ] {
            assert!(
                crate::biome_params::BEDROCK_BIOME_NAMES
                    .contains(&(id, java_name)),
                "{id} {java_name} in BEDROCK_BIOME_NAMES"
            );
            assert!(
                crate::biome_params::BEDROCK_DEFINITION_BIOMES
                    .contains(&(id, definition_name)),
                "{id} {definition_name} in definitions"
            );
            assert!(explicit_savanna_biome_contains(id));
        }
        // Exhaustive over both in-repo biome tables:
        // membership is exactly the trio ids, and exactly
        // each table's own savanna name trio -- no other
        // named biome (desert/badlands siblings, mutated
        // variants included) is a member.
        for (id, name) in crate::biome_params::BEDROCK_BIOME_NAMES
        {
            assert_eq!(
                explicit_savanna_biome_contains(*id),
                matches!(*id, 35 | 36 | 163),
                "names biome {id} {name}"
            );
            assert_eq!(
                explicit_savanna_biome_contains(*id),
                matches!(
                    *name,
                    "savanna" | "savanna_plateau"
                        | "windswept_savanna"
                ),
                "names biome {id} {name}"
            );
        }
        for (id, name) in
            crate::biome_params::BEDROCK_DEFINITION_BIOMES
        {
            assert_eq!(
                explicit_savanna_biome_contains(*id),
                matches!(*id, 35 | 36 | 163),
                "definition biome {id} {name}"
            );
            assert_eq!(
                explicit_savanna_biome_contains(*id),
                matches!(
                    *name,
                    "savanna" | "savanna_plateau"
                        | "savanna_mutated"
                ),
                "definition biome {id} {name}"
            );
        }
        // 164 excluded, pinned from every side: it is a
        // real shipped definition (`savanna_plateau_
        // mutated`), absent from the Java-name table, and
        // still not a member (server name-trio parity,
        // see const docs).
        assert!(
            crate::biome_params::BEDROCK_DEFINITION_BIOMES
                .contains(&(164, "savanna_plateau_mutated")),
            "164 savanna_plateau_mutated in definitions"
        );
        assert!(
            !crate::biome_params::BEDROCK_BIOME_NAMES
                .iter()
                .any(|(id, _)| *id == 164),
            "164 absent from BEDROCK_BIOME_NAMES"
        );
        assert!(!explicit_savanna_biome_contains(164));
        // Cross-table negatives + uniqueness: the two
        // tables' 163 names must not leak into each
        // other, 164's definition name has no Java-name
        // row, and each pinned id/name occurs once per
        // table (a duplicate row could mask a rename).
        for (table, id, name) in [
            ("names", 163, "savanna_mutated"),
            ("names", 164, "savanna_plateau_mutated"),
            ("definitions", 163, "windswept_savanna"),
        ] {
            let rows: &[(i32, &str)] = if table == "names" {
                crate::biome_params::BEDROCK_BIOME_NAMES
            } else {
                crate::biome_params::BEDROCK_DEFINITION_BIOMES
            };
            assert!(
                !rows.contains(&(id, name)),
                "{id} {name} must not be in {table}"
            );
            assert!(
                !rows.iter().any(|(_, n)| *n == name),
                "{name} must not be in {table} at any id"
            );
        }
        for (id, java_name, definition_name) in [
            (35, "savanna", "savanna"),
            (36, "savanna_plateau", "savanna_plateau"),
            (163, "windswept_savanna", "savanna_mutated"),
            (164, "savanna_plateau_mutated", "savanna_plateau_mutated"),
        ] {
            let names = crate::biome_params::BEDROCK_BIOME_NAMES;
            let defs =
                crate::biome_params::BEDROCK_DEFINITION_BIOMES;
            let expect_names = usize::from(id != 164);
            assert_eq!(
                names.iter().filter(|(i, _)| *i == id).count(),
                expect_names,
                "names id {id} row count"
            );
            if id != 164 {
                assert_eq!(
                    names.iter().filter(|(_, n)| *n == java_name).count(),
                    1,
                    "names {java_name} row count"
                );
            }
            assert_eq!(
                defs.iter().filter(|(i, _)| *i == id).count(),
                1,
                "definitions id {id} row count"
            );
            assert_eq!(
                defs.iter().filter(|(_, n)| *n == definition_name).count(),
                1,
                "definitions {definition_name} row count"
            );
        }
        // Third table, same split: JAVA_BIOME_ALIASES
        // (Java name -> id, differing names only) has
        // exactly one savanna row, windswept_savanna ->
        // 163 (a member); savanna/savanna_plateau need
        // no alias (same name in both tables above),
        // the definition-only mutated names have no
        // Java alias at any id, and no alias resolves
        // to 35/36/164 -- so 164 cannot enter through
        // name resolution while staying out of the set.
        let aliases = crate::biome_params::JAVA_BIOME_ALIASES;
        assert_eq!(
            aliases
                .iter()
                .filter(|(_, id)| *id == 163)
                .count(),
            1,
            "aliases resolving to 163"
        );
        assert!(
            aliases.contains(&("windswept_savanna", 163)),
            "windswept_savanna -> 163 in JAVA_BIOME_ALIASES"
        );
        // Sole savanna alias, exhaustively by name:
        // filtering on the normalized name (ASCII
        // alphanumerics only, lowercased -- not only
        // the four known spellings, the exact-case
        // substring, or the 35/36/164 ids pinned
        // below) leaves exactly this one row, so a
        // duplicate `windswept_savanna` row resolving
        // elsewhere (or the same row twice), a
        // case/separator variant (`WINDSWEPT-
        // SAVANNA`, `sav_anna`, ...), or any other
        // `*savanna*` alias (mutated/plateau
        // spellings included) at any id, fails here
        // instead of slipping between the name list
        // and the id list. Every savanna alias is
        // pinned row-by-row to exactly
        // `windswept_savanna` -> 163, and the exact
        // row and name each occur once in the whole
        // table (duplicate-owner check).
        let savanna_aliases: Vec<(&str, i32)> = aliases
            .iter()
            .copied()
            .filter(|(name, _)| {
                name.chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_ascii_lowercase()
                    .contains("savanna")
            })
            .collect();
        assert_eq!(
            savanna_aliases.len(),
            1,
            "exactly one savanna JAVA_BIOME_ALIASES \
             row: {savanna_aliases:?}"
        );
        for alias in &savanna_aliases {
            assert_eq!(
                *alias,
                ("windswept_savanna", 163),
                "every savanna alias is exactly \
                 windswept_savanna -> 163"
            );
        }
        assert_eq!(
            savanna_aliases,
            vec![("windswept_savanna", 163)],
            "sole savanna JAVA_BIOME_ALIASES row"
        );
        assert_eq!(
            aliases
                .iter()
                .filter(|row| {
                    **row == ("windswept_savanna", 163)
                })
                .count(),
            1,
            "windswept_savanna -> 163 row count"
        );
        assert_eq!(
            aliases
                .iter()
                .filter(|(name, _)| {
                    *name == "windswept_savanna"
                })
                .count(),
            1,
            "windswept_savanna alias name count"
        );
        for name in [
            "savanna",
            "savanna_plateau",
            "savanna_mutated",
            "savanna_plateau_mutated",
        ] {
            assert!(
                !aliases.iter().any(|(n, _)| *n == name),
                "{name} must have no JAVA_BIOME_ALIASES row"
            );
        }
        for id in [35, 36, 164] {
            assert!(
                !aliases.iter().any(|(_, i)| *i == id),
                "no JAVA_BIOME_ALIASES row resolves to {id}"
            );
        }
        assert!(explicit_savanna_biome_contains(163));
        assert!(!explicit_savanna_biome_contains(164));
        // Order/uniqueness pin: strictly increasing, so
        // no duplicate or reordered row can hide behind
        // the set-equality assert above; 164 sits past
        // the last member, excluded by position too.
        assert!(
            EXPLICIT_SAVANNA_BIOME_IDS
                .windows(2)
                .all(|w| w[0] < w[1]),
            "savanna ids strictly increasing: \
             {EXPLICIT_SAVANNA_BIOME_IDS:?}"
        );
        assert_eq!(
            EXPLICIT_SAVANNA_BIOME_IDS.last(),
            Some(&163),
            "last savanna id is 163, not 164"
        );
        // Alias/set intersection pin: exactly one alias
        // row lands inside the savanna set at all, and
        // it is the sole windswept_savanna -> 163 row
        // pinned above -- no alias reaches 35/36, and
        // none smuggles 164 in as a member.
        let alias_members: Vec<(&str, i32)> = aliases
            .iter()
            .copied()
            .filter(|(_, id)| {
                explicit_savanna_biome_contains(*id)
            })
            .collect();
        assert_eq!(
            alias_members,
            vec![("windswept_savanna", 163)],
            "sole alias row inside savanna set"
        );
        assert!(
            !aliases.iter().any(|(_, id)| *id == 164),
            "no alias resolves to excluded 164"
        );
        // Sole savanna rows across all three tables,
        // collected exhaustively (normalized-name filter,
        // as for the alias table above): the Java-name
        // table carries exactly the member trio, the
        // shipped-definition table exactly the trio plus
        // excluded 164, and JAVA_BIOME_ALIASES (pinned
        // above) exactly windswept_savanna -> 163. No
        // fourth savanna row in any table, in any
        // case/separator spelling, can hide behind the
        // per-row checks.
        fn savanna_rows<'a>(
            rows: &[(i32, &'a str)],
        ) -> Vec<(i32, &'a str)> {
            rows.iter()
                .copied()
                .filter(|(_, name)| {
                    name.chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect::<String>()
                        .to_ascii_lowercase()
                        .contains("savanna")
                })
                .collect::<Vec<(i32, &str)>>()
        }
        assert_eq!(
            savanna_rows(
                crate::biome_params::BEDROCK_BIOME_NAMES
            ),
            vec![
                (35, "savanna"),
                (36, "savanna_plateau"),
                (163, "windswept_savanna"),
            ],
            "sole savanna BEDROCK_BIOME_NAMES rows"
        );
        assert_eq!(
            savanna_rows(
                crate::biome_params::BEDROCK_DEFINITION_BIOMES
            ),
            vec![
                (35, "savanna"),
                (36, "savanna_plateau"),
                (163, "savanna_mutated"),
                (164, "savanna_plateau_mutated"),
            ],
            "sole savanna definition rows (164 excluded)"
        );
        // Resolver-level pin: the sole alias is also the
        // sole savanna answer through every name-entry
        // point, so no resolver special-case can drift
        // from the tables. Java-alias resolution answers
        // only windswept_savanna (bare or minecraft:-
        // prefixed); definition resolution answers only
        // the shipped identifiers; the union resolver
        // answers both vocabularies and still lands 164
        // outside the member set; the strict Java-name
        // resolver answers only the member trio.
        use crate::biome_params::{
            bedrock_biome_id_for_name, bedrock_definition_id,
            bedrock_id_for_java_name, java_alias_bedrock_id,
            java_name_for_bedrock_id,
        };
        assert_eq!(
            java_alias_bedrock_id("windswept_savanna"),
            Some(163)
        );
        assert_eq!(
            java_alias_bedrock_id(
                "minecraft:windswept_savanna"
            ),
            Some(163)
        );
        for name in [
            "savanna",
            "savanna_plateau",
            "savanna_mutated",
            "savanna_plateau_mutated",
            "minecraft:savanna",
            "minecraft:savanna_mutated",
            "WINDSWEPT_SAVANNA",
            "windswept-savanna",
        ] {
            assert_eq!(
                java_alias_bedrock_id(name),
                None,
                "java alias {name} must not resolve"
            );
        }
        for (name, id) in [
            ("savanna", Some(35)),
            ("savanna_plateau", Some(36)),
            ("savanna_mutated", Some(163)),
            ("savanna_plateau_mutated", Some(164)),
            ("windswept_savanna", None),
            ("minecraft:windswept_savanna", None),
        ] {
            assert_eq!(
                bedrock_definition_id(name),
                id,
                "definition id {name}"
            );
        }
        for (name, id) in [
            ("savanna", 35),
            ("savanna_plateau", 36),
            ("windswept_savanna", 163),
            ("savanna_mutated", 163),
            ("savanna_plateau_mutated", 164),
            ("minecraft:windswept_savanna", 163),
        ] {
            assert_eq!(
                bedrock_biome_id_for_name(name),
                Some(id),
                "union resolver {name}"
            );
            assert_eq!(
                explicit_savanna_biome_contains(id),
                id != 164,
                "union resolver {name} membership"
            );
        }
        for (name, id) in [
            ("savanna", Some(35)),
            ("savanna_plateau", Some(36)),
            ("windswept_savanna", Some(163)),
            ("minecraft:windswept_savanna", Some(163)),
            ("savanna_mutated", None),
            ("savanna_plateau_mutated", None),
        ] {
            assert_eq!(
                bedrock_id_for_java_name(name),
                id,
                "java-name resolver {name}"
            );
        }
        for (id, name) in [
            (35, Some("savanna")),
            (36, Some("savanna_plateau")),
            (163, Some("windswept_savanna")),
            (164, None),
        ] {
            assert_eq!(
                java_name_for_bedrock_id(id),
                name,
                "java name for {id}"
            );
        }
        // Exhaustive over the id space around every real
        // biome id, plus extremes/unknowns: only the trio
        // answers true, exactly three hits in total.
        let mut hits = 0usize;
        for biome in (-1..=255).chain([i32::MIN, i32::MAX, 9999]) {
            assert_eq!(
                explicit_savanna_biome_contains(biome),
                matches!(biome, 35 | 36 | 163),
                "biome={biome}"
            );
            hits += explicit_savanna_biome_contains(biome) as usize;
        }
        assert_eq!(hits, 3);
        // Visibility pin: pub(crate) for the server caller,
        // not pub -- no external caller exists.
        let src = include_str!("biome_predicate.rs");
        let name = concat!("explicit_savanna_", "biome_contains");
        assert_eq!(
            src.matches(&format!("pub(crate) fn {name}")).count(),
            1,
            "{name} must be defined once, pub(crate)"
        );
        assert_eq!(
            src.matches(&format!("pub fn {name}")).count(),
            0,
            "{name} must not be pub"
        );
        // Const visibility pin, same rule as the fn:
        // pub(crate) owner, never pub.
        let const_name =
            concat!("EXPLICIT_SAVANNA_", "BIOME_IDS");
        assert_eq!(
            src.matches(&format!(
                "pub(crate) const {const_name}"
            ))
            .count(),
            1,
            "{const_name} must be defined once, pub(crate)"
        );
        assert_eq!(
            src.matches(&format!("pub const {const_name}"))
                .count(),
            0,
            "{const_name} must not be pub"
        );
        // Production-caller pin (six-rule: live means a
        // real caller, duplicate deleted): the server
        // Frost Walker gate reads this owner through the
        // qualified path exactly once in its slice, and
        // keeps no local savanna name/id trio of its own.
        let server = include_str!("../server.rs");
        let qualified = concat!(
            "crate::live48::biome_predicate::",
            "explicit_savanna_biome_contains("
        );
        assert!(
            server.matches(qualified).count() >= 1,
            "server must call {qualified}"
        );
        let gate = server
            .split("fn frost_walker_biome_can_freeze")
            .nth(1)
            .unwrap_or("")
            .split("/// Frost Walker step")
            .next()
            .unwrap_or("");
        assert_eq!(
            gate.matches(qualified).count(),
            1,
            "frost walker gate savanna call count"
        );
        for dup in [
            concat!("\"", "savanna", "\""),
            concat!("\"", "savanna_plateau", "\""),
            concat!("\"", "windswept_savanna", "\""),
            concat!("35 | 36 | ", "163"),
            concat!("EXPLICIT_SAVANNA_", "BIOME_IDS"),
        ] {
            assert_eq!(
                gate.matches(dup).count(),
                0,
                "frost walker gate duplicate {dup}"
            );
        }
        // Frost Walker outcome pin, tied to the gate's
        // own structure (the gate is private to
        // `server`, so its decision order is pinned
        // here and its inputs below): nether refusal
        // first, hot-family refusal second (savanna
        // via this owner), known-biome-or-End
        // allowance last. With those steps in that
        // order, 164 -- known
        // (`savanna_plateau_mutated`) but in no hot
        // family -- can freeze outside the nether,
        // the savanna trio never freezes in any
        // dimension, and an unknown id freezes only
        // in the End (never via the known-biome arm).
        assert_eq!(
            crate::worldgen::biome_name(164),
            Some("savanna_plateau_mutated")
        );
        assert!(!explicit_savanna_biome_contains(164));
        assert!(!explicit_badlands_biome_contains(164));
        assert!(!explicit_worldgen_biome_contains(
            "desert_pair", 164
        ));
        for unknown in [9999, -1, i32::MIN, i32::MAX] {
            assert_eq!(
                crate::worldgen::biome_name(unknown),
                None,
                "unknown biome {unknown} must be unnamed"
            );
            assert!(
                !explicit_savanna_biome_contains(unknown)
            );
            assert!(
                !explicit_badlands_biome_contains(unknown)
            );
            assert!(!explicit_worldgen_biome_contains(
                "desert_pair", unknown
            ));
        }
        let nether_at = gate
            .find("dim == dimensions::DIM_NETHER")
            .expect("frost walker gate nether refusal");
        let savanna_at = gate
            .find(qualified)
            .expect("frost walker gate savanna call");
        let known_at = gate
            .find("worldgen::biome_name(biome).is_some()")
            .expect("frost walker gate known-biome arm");
        let end_at = gate
            .find("dim == dimensions::DIM_END")
            .expect("frost walker gate End arm");
        assert_eq!(
            gate.matches("return false;").count(),
            2,
            "frost walker gate refusal count"
        );
        assert!(
            nether_at < savanna_at
                && savanna_at < known_at
                && known_at < end_at,
            "frost walker gate order: nether, hot \
             families, known-or-End"
        );
        // The allowance is exactly known-or-End, with
        // no third arm that could let an unknown id
        // freeze in the overworld.
        let allowance = gate[known_at..].trim();
        assert_eq!(
            allowance,
            "worldgen::biome_name(biome).is_some()\n            || dim == dimensions::DIM_END\n    }",
            "frost walker gate allowance shape"
        );
    }

    #[test]
    fn savanna_set_exclusion_from_sibling_and_structure_sets() {
        // Set-exclusion pin: membership above is exact,
        // but nothing yet kept the savanna set disjoint
        // from its sibling hot families or kept the
        // excluded 164 (and, for villages, 163) out of
        // every other explicit set that lists savanna
        // neighbours. A drive-by union -- adding the
        // trio to a worldgen gate, 164 to a structure
        // set, or savanna ids into badlands/desert --
        // must fail here, not only move a frost outcome.
        // Witnesses first, so disjointness is not
        // vacuous: 37 is badlands, 2 is desert_pair,
        // neither is savanna.
        assert!(explicit_badlands_biome_contains(37));
        assert!(explicit_worldgen_biome_contains(
            "desert_pair", 2
        ));
        assert!(!explicit_savanna_biome_contains(37));
        assert!(!explicit_savanna_biome_contains(2));
        for biome in
            (-1..=255).chain([i32::MIN, i32::MAX, 9999])
        {
            assert!(
                !(explicit_savanna_biome_contains(biome)
                    && explicit_badlands_biome_contains(biome)),
                "savanna/badlands overlap at {biome}"
            );
            assert!(
                !(explicit_savanna_biome_contains(biome)
                    && explicit_worldgen_biome_contains(
                        "desert_pair", biome
                    )),
                "savanna/desert_pair overlap at {biome}"
            );
        }
        // No worldgen gate lists any savanna id, and
        // none lists excluded 164 either.
        for name in EXPLICIT_WORLDGEN_BIOME_NAMES {
            for biome in [35, 36, 163, 164] {
                assert!(
                    !explicit_worldgen_biome_contains(
                        name, biome
                    ),
                    "worldgen gate {name} must exclude {biome}"
                );
            }
        }
        // Structure sets, exhaustively in listed order:
        // village takes 35/36 but excludes windswept
        // 163, pillager_outpost takes the whole trio,
        // every other structure set takes none of the
        // trio, and 164 is excluded from all of them.
        let structure_members: Vec<(&str, Vec<i32>)> =
            EXPLICIT_STRUCTURE_BIOME_NAMES
                .iter()
                .map(|name| {
                    let set =
                        explicit_structure_biome_set(name)
                            .expect("listed structure set")
                            .expect("structure set resolves");
                    assert!(
                        !set.contains(164),
                        "structure {name} must exclude 164"
                    );
                    let members: Vec<i32> =
                        EXPLICIT_SAVANNA_BIOME_IDS
                            .iter()
                            .copied()
                            .filter(|id| set.contains(*id))
                            .collect();
                    (*name, members)
                })
                .collect();
        assert_eq!(
            structure_members,
            vec![
                ("village", vec![35, 36]),
                ("desert_temple", vec![]),
                ("jungle_temple", vec![]),
                ("pillager_outpost", vec![35, 36, 163]),
                ("woodland_mansion", vec![]),
                ("ocean_monument", vec![]),
                ("ocean_ruin", vec![]),
                ("shipwreck", vec![]),
                ("igloo", vec![]),
                ("witch_hut", vec![]),
                ("trail_ruins", vec![]),
                ("fossil", vec![]),
                ("buried_treasure", vec![]),
            ],
            "savanna members per structure set"
        );
    }

    #[test]
    fn savanna_predicate_at_all_heights_and_sampler_positions() {
        // Height/sampler pin: the savanna predicate takes
        // only the sampled biome id, and production
        // samples it as `biome_at(cell.0, cell.2, dim)`
        // (x/z/dim, never the cell height `cell.1`).
        // So at EVERY height and EVERY sampler position
        // the answer is exactly trio membership of the
        // sampled id: no height rejects a member, no
        // height or position rescues 164 or an unknown
        // id, and the sampler is handed the exact
        // (x, z, dim) once per check.
        assert_eq!(EXPLICIT_SAVANNA_BIOME_IDS, &[35, 36, 163]);
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let last = Cell::new((0i32, 0i32, 0i32));
        let positions = [
            (0, 0),
            (1, -1),
            (-1, 1),
            (15, 16),
            (-16, -17),
            (30_000_000, -30_000_000),
            (i32::MIN, i32::MAX),
            (i32::MAX, i32::MIN),
        ];
        let mut expected_calls = 0usize;
        for biome in (-2..=200).chain([9999, i32::MIN, i32::MAX]) {
            let expected =
                EXPLICIT_SAVANNA_BIOME_IDS.contains(&biome);
            let mut sampler = |x: i32, z: i32, dim: i32| {
                calls.set(calls.get() + 1);
                last.set((x, z, dim));
                biome
            };
            for height in
                (-64..=320).chain([i32::MIN, -65, 321, i32::MAX])
            {
                for (x, z) in positions {
                    for dim in [0, 1, 2] {
                        let sampled = sampler(x, z, dim);
                        expected_calls += 1;
                        assert_eq!(
                            last.get(),
                            (x, z, dim),
                            "sampler position height={height}"
                        );
                        assert_eq!(
                            explicit_savanna_biome_contains(
                                sampled
                            ),
                            expected,
                            "biome={biome} height={height} \
                             pos=({x},{z}) dim={dim}"
                        );
                    }
                }
            }
            assert_eq!(
                calls.get(),
                expected_calls,
                "sampler call count biome={biome}"
            );
        }
        // Signature pins: neither the predicate nor the
        // production gate takes a height/y, and the
        // production sampler is the x/z/dim form.
        let own = include_str!("biome_predicate.rs");
        assert_eq!(
            own.matches(concat!(
                "pub(crate) fn explicit_savanna_",
                "biome_contains(biome: i32) -> bool"
            ))
            .count(),
            1,
            "savanna predicate signature takes biome only"
        );
        let server = include_str!("../server.rs");
        assert_eq!(
            server
                .matches(concat!(
                    "fn frost_walker_biome_can_freeze",
                    "(biome: i32, dim: i32) -> bool"
                ))
                .count(),
            1,
            "frost walker gate signature has no height"
        );
        assert_eq!(
            server
                .matches(concat!(
                    "pub fn biome_at(&self, x: i32, ",
                    "z: i32, dim: i32) -> i32"
                ))
                .count(),
            1,
            "production biome sampler is x/z/dim"
        );
        let tick = server
            .split("fn tick_frost_walker")
            .nth(1)
            .unwrap_or("")
            .split("fn tick_player_survival")
            .next()
            .unwrap_or("");
        assert_eq!(
            tick.matches(concat!(
                "self.world.biome_at(cell.0, ",
                "cell.2, dim)"
            ))
            .count(),
            1,
            "frost walker samples biome at cell x/z"
        );
        for height_sampler in [
            concat!("biome_at(cell.0, ", "cell.1"),
            concat!("biome_at_y", "("),
        ] {
            assert_eq!(
                tick.matches(height_sampler).count(),
                0,
                "frost walker must not sample by height: \
                 {height_sampler}"
            );
        }
    }

    #[test]
    fn savanna_predicate_all_heights_all_chunk_local_positions() {
        // Exhaustive-position companion to the sparse
        // sampler pin above: every chunk-local (x, z)
        // offset (all 256), at several chunk origins
        // (including negative and far ones), in every
        // dimension, at EVERY height in the build
        // range plus out-of-range extremes. The cell
        // height never reaches the sampler (x/z/dim
        // only, as pinned above), so one column answers
        // identically at all heights: trio members
        // (35/36/163) always true, and 164, the
        // neighbouring ids 34/37, and unknown ids are
        // never rescued by any height or position.
        use std::cell::Cell;
        assert_eq!(EXPLICIT_SAVANNA_BIOME_IDS, &[35, 36, 163]);
        let origins = [
            (0, 0),
            (-16, -16),
            (16, -32),
            (-1_000_000, 999_984),
        ];
        let biomes = [35, 36, 163, 164, 34, 37, -1, 9999];
        let calls = Cell::new(0usize);
        let last = Cell::new((0i32, 0i32, 0i32));
        let mut expected_calls = 0usize;
        for dim in [0, 1, 2] {
            for (origin_x, origin_z) in origins {
                for local_x in 0i32..16 {
                    for local_z in 0i32..16 {
                        let biome = biomes[((local_x * 16
                            + local_z) as usize)
                            % biomes.len()];
                        let expected =
                            matches!(biome, 35 | 36 | 163);
                        let mut column_answer = None;
                        for height in (-64..=320).chain([
                            i32::MIN,
                            -65,
                            321,
                            i32::MAX,
                        ]) {
                            let cell = (
                                origin_x + local_x,
                                height,
                                origin_z + local_z,
                            );
                            let mut sampler =
                                |x: i32, z: i32, d: i32| {
                                    calls.set(calls.get() + 1);
                                    last.set((x, z, d));
                                    biome
                                };
                            let sampled =
                                sampler(cell.0, cell.2, dim);
                            expected_calls += 1;
                            assert_eq!(sampled, biome);
                            assert_eq!(
                                last.get(),
                                (cell.0, cell.2, dim),
                                "sampler position                                  height={height}                                  cell={cell:?} dim={dim}"
                            );
                            let answer =
                                explicit_savanna_biome_contains(
                                    sampled,
                                );
                            assert_eq!(
                                answer, expected,
                                "biome={biome}                                  height={height}                                  cell={cell:?} dim={dim}"
                            );
                            match column_answer {
                                None => {
                                    column_answer = Some(answer)
                                }
                                Some(first) => assert_eq!(
                                    answer, first,
                                    "column answer changed                                      with height={height}                                      cell={cell:?} dim={dim}"
                                ),
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(calls.get(), expected_calls);
        // 3 dims x 4 origins x 256 local positions
        // x (385 build-range heights + 4 extremes).
        assert_eq!(expected_calls, 3 * 4 * 256 * 389);
    }
}


/// Worldgen biome gate as a pre-resolved Bedrock set: the
/// exact explicit membership of the local `src/worldgen.rs`
/// biome lists the integrator migrates onto this API
/// (`sandy`, `frozen_ocean`, `jungle_tag`, `desert_pair`,
/// `hay_pile`, `sweet_berry`, `cold_sweet_berry`,
/// `mega_taiga_dead_bush`, `river_seagrass`), resolved
/// through Horizon holder sets. No `swamp_pair` holder:
/// that duplicate of the witch-hut set is deleted and
/// [`EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS`] is sole owner
/// (waterlily reads it directly).
/// Explicit ids only — NOT vanilla `#minecraft:is_*` tags;
/// no tag bundle ships, so these lists must be replaced by
/// the real tags when data lands. Variant ids absent from
/// `BEDROCK_BIOME_NAMES` (`desert_hills`=17,
/// `taiga_hills`=19, `jungle_hills`=22,
/// `snowy_taiga_hills`=31, `old_growth_pine_hills`=33,
/// `bamboo_jungle_hills`=49) enter via
/// [`BiomePredicate::from_bedrock_names_with_extra`].
/// Returns `None` for unknown names, so a typo'd gate is
/// visible instead of matching nothing. Production status
/// (verified on disk 2026-12-16, grep `src/worldgen.rs`):
/// 9/9 sets are production-called from `src/worldgen.rs`
/// through [`explicit_worldgen_biome_contains`] — `sandy`,
/// `frozen_ocean`, `jungle_tag`, `desert_pair`, and the
/// integrator-landed next five
/// (`hay_pile` via `hay_pile_biome`, `sweet_berry` via
/// `sweet_berry_biome`, `cold_sweet_berry` via
/// `cold_sweet_berry_biome`, `mega_taiga_dead_bush` via
/// `mega_taiga_dead_bush_biome`, `river_seagrass` via
/// `river_seagrass_biome`; their local lists are deleted).
/// Explicit ids only, so this is still not six-rule
/// complete: no tag bundle, contract flags stay false and
/// `CURRENT.is_live() == false` (unchanged by this wiring).
pub(crate) fn explicit_worldgen_biome_set(
    name: &str,
) -> Option<Result<BedrockBiomeSet, DecodeError>> {
    let holder = match name {
        "sandy" => r#"["minecraft:desert","minecraft:beach","minecraft:desert_hills","minecraft:snowy_beach","minecraft:warm_ocean"]"#,
        "frozen_ocean" => {
            r#"["minecraft:frozen_ocean","minecraft:deep_frozen_ocean"]"#
        }
        "jungle_tag" => r#"["minecraft:jungle","minecraft:jungle_hills","minecraft:sparse_jungle","minecraft:bamboo_jungle","minecraft:bamboo_jungle_hills"]"#,
        "desert_pair" => r#"["minecraft:desert","minecraft:desert_hills"]"#,
        // Exact `src/worldgen.rs` lists, copied as-is:
        // `hay_pile_biome` = plains|sunflower_plains,
        // `sweet_berry_biome` = taiga|taiga_hills,
        // `cold_sweet_berry_biome` =
        // snowy_taiga|snowy_taiga_hills,
        // `mega_taiga_dead_bush_biome` =
        // old_growth_pine_taiga|old_growth_pine_hills|
        // old_growth_spruce_taiga,
        // `river_seagrass_biome` = river|frozen_river.
        "hay_pile" => r#"["minecraft:plains","minecraft:sunflower_plains"]"#,
        "sweet_berry" => r#"["minecraft:taiga","minecraft:taiga_hills"]"#,
        "cold_sweet_berry" => {
            r#"["minecraft:snowy_taiga","minecraft:snowy_taiga_hills"]"#
        }
        "mega_taiga_dead_bush" => r#"["minecraft:old_growth_pine_taiga","minecraft:old_growth_pine_hills","minecraft:old_growth_spruce_taiga"]"#,
        "river_seagrass" => r#"["minecraft:river","minecraft:frozen_river"]"#,
        _ => return None,
    };
    Some(
        BiomePredicate::from_bedrock_names_with_extra(
            &[
                (17, "desert_hills"),
                (19, "taiga_hills"),
                (22, "jungle_hills"),
                (31, "snowy_taiga_hills"),
                (33, "old_growth_pine_hills"),
                (49, "bamboo_jungle_hills"),
            ],
            &BTreeMap::new(),
        )
        .and_then(|predicate| predicate.bedrock_set(holder)),
    )
}

/// Every worldgen biome gate
/// [`explicit_worldgen_biome_set`] resolves, in match-arm
/// order. Pin-tested: a new local worldgen biome list
/// without an entry here (or vice versa) is a wiring gap,
/// not a silent pass.
pub(crate) const EXPLICIT_WORLDGEN_BIOME_NAMES: &[&str] = &[
    "sandy",
    "frozen_ocean",
    "jungle_tag",
    "desert_pair",
    "hay_pile",
    "sweet_berry",
    "cold_sweet_berry",
    "mega_taiga_dead_bush",
    "river_seagrass",
];

fn cached_worldgen_sets() -> &'static [(&'static str, BedrockBiomeSet)] {
    static SETS: std::sync::OnceLock<Vec<(&'static str, BedrockBiomeSet)>> =
        std::sync::OnceLock::new();
    SETS.get_or_init(|| {
        EXPLICIT_WORLDGEN_BIOME_NAMES
            .iter()
            .map(|name| {
                let set = explicit_worldgen_biome_set(name)
                    .expect("listed worldgen gate has a biome set")
                    .expect("explicit worldgen biome set resolves");
                (*name, set)
            })
            .collect()
    })
}

/// Cached [`explicit_worldgen_biome_set`]: resolve once,
/// `contains` per candidate. `None` exactly where the
/// uncached form returns `None`.
pub(crate) fn cached_explicit_worldgen_biome_set(
    name: &str,
) -> Option<&'static BedrockBiomeSet> {
    cached_worldgen_sets()
        .iter()
        .find(|(listed, _)| *listed == name)
        .map(|(_, set)| set)
}

/// Worldgen biome gate check as one call: `true` only when
/// `name` is a listed gate and `biome` is a member.
/// Unknown names fail closed (`false`) so a typo'd/new
/// gate cannot pass ungated.
pub fn explicit_worldgen_biome_contains(name: &str, biome: i32) -> bool {
    cached_explicit_worldgen_biome_set(name)
        .is_some_and(|set| set.contains(biome))
}

/// Canonical form for the known-name lookup in
/// [`expand_tag_json`]: bare and empty-namespace names take
/// `minecraft:`, matching the vendored identifier rules.
/// Anything still invalid is rejected later by the vendored
/// bindings constructor, or fails to match a tag entry here.
fn canonical_name(name: &str) -> String {
    match name.split_once(':') {
        Some(("", path)) => format!("minecraft:{path}"),
        Some(_) => name.to_string(),
        None => format!("minecraft:{name}"),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod canonical_tag_layer_tests {
    use super::*;

    // The documented layer contract (`from_tag_json_snapshot`) names
    // three spellings of one tag — bare `rep`, empty-namespace
    // `:rep`, canonical `minecraft:rep` — but the existing
    // layer test only ever pairs bare with canonical. The
    // empty-namespace spelling is the one raw `BTreeMap` order
    // would apply FIRST (`:` sorts before letters), so it is
    // also the one a two-pass-ordering regression would move
    // silently. Pin all three, plus `canonical_name` itself.
    fn resolved_rep(files: BTreeMap<String, String>) -> BTreeSet<BiomeId> {
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry)
            .unwrap()
            .resolve(r##""#minecraft:rep""##)
            .unwrap()
            .as_ref()
            .clone()
    }

    #[test]
    fn canonical_name_unifies_bare_empty_and_canonical_spellings() {
        for spelling in ["rep", ":rep", "minecraft:rep"] {
            assert_eq!(canonical_name(spelling), "minecraft:rep", "{spelling}");
            // Idempotent: the canonical form is a fixed point,
            // which `expand_tag_json`'s spelling classification
            // (`canonical_name(tag) == *tag`) relies on.
            assert_eq!(
                canonical_name(&canonical_name(spelling)),
                "minecraft:rep",
                "{spelling}"
            );
        }
        // A foreign namespace is already canonical-shaped and
        // must not be rewritten onto `minecraft:`.
        assert_eq!(canonical_name("example:rep"), "example:rep");
    }

    #[test]
    fn nested_path_spellings_merge_as_one_tag() {
        // Every layer pin above uses a flat path (`rep`), but
        // the required biome tags are nested
        // (`has_structure/…`): the slash must survive
        // canonicalisation and all three spellings must merge
        // as layers of the one canonical tag, not split into
        // distinct tags a bundle keyed bare/empty-namespace
        // would then fail to bind.
        for spelling in [
            "has_structure/buried_treasure",
            ":has_structure/buried_treasure",
            "minecraft:has_structure/buried_treasure",
        ] {
            assert_eq!(
                canonical_name(spelling),
                "minecraft:has_structure/buried_treasure",
                "{spelling}"
            );
        }
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        let files = BTreeMap::from([
            (
                ":has_structure/buried_treasure".into(),
                r#"{"values":["minecraft:plains"]}"#.into(),
            ),
            (
                "has_structure/buried_treasure".into(),
                r#"{"values":["minecraft:ocean"]}"#.into(),
            ),
            (
                "minecraft:has_structure/buried_treasure".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        let predicate = BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry).unwrap();
        assert_eq!(
            predicate
                .resolve(r##""#minecraft:has_structure/buried_treasure""##)
                .unwrap()
                .as_ref()
                .clone(),
            BTreeSet::from([BiomeId(0), BiomeId(1), BiomeId(2)])
        );
    }

    #[test]
    fn foreign_namespace_tag_is_distinct_and_bare_refs_canonicalise() {
        // `example:rep` shares only the path with
        // `minecraft:rep`: classifying it in the canonical
        // pass must not merge it as a layer of the minecraft
        // tag (its `replace` would clear plains) nor drop it.
        // Inside a file, bare entry spellings (`ocean`,
        // nested `#base`) canonicalise onto `minecraft:`
        // exactly like bare file keys do.
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        let files = BTreeMap::from([
            (
                "minecraft:base".into(),
                r#"{"values":["minecraft:plains"]}"#.into(),
            ),
            (
                "minecraft:rep".into(),
                r##"{"values":["#base","ocean"]}"##.into(),
            ),
            (
                "example:rep".into(),
                r#"{"replace":true,"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        let predicate = BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry).unwrap();
        assert_eq!(
            predicate
                .resolve(r##""#minecraft:rep""##)
                .unwrap()
                .as_ref()
                .clone(),
            BTreeSet::from([BiomeId(0), BiomeId(1)])
        );
        assert_eq!(
            predicate
                .resolve(r##""#example:rep""##)
                .unwrap()
                .as_ref()
                .clone(),
            BTreeSet::from([BiomeId(2)])
        );
    }

    #[test]
    fn empty_namespace_entries_canonicalise_inside_tag_files() {
        // File KEYS in all three spellings are pinned above
        // and bare ENTRIES (`#base`, `ocean`) in the foreign
        // test, but the empty-namespace entry spelling is
        // not: inside a file, `:ocean`, the nested `#:base`
        // and a `:desert` remove must canonicalise onto
        // `minecraft:` exactly like their bare forms, or a
        // bundle written that way would fail expansion as
        // unresolved (or silently keep the removed biome).
        let files = BTreeMap::from([
            (
                "minecraft:base".into(),
                r#"{"values":["minecraft:plains"]}"#.into(),
            ),
            (
                "minecraft:rep".into(),
                r##"{"values":["#:base",":ocean",":desert"],"remove":[":desert"]}"##
                    .into(),
            ),
        ]);
        assert_eq!(
            resolved_rep(files),
            BTreeSet::from([BiomeId(0), BiomeId(1)])
        );
    }

    #[test]
    fn canonical_replace_clears_both_non_canonical_layers() {
        // Order `:rep`, `rep`, then canonical `minecraft:rep`:
        // its `replace` clears BOTH earlier layers. Raw BTree
        // order (`:rep`, `minecraft:rep`, `rep`) would re-add
        // ocean (1) after the replace and answer {1, 2}.
        let files = BTreeMap::from([
            (":rep".into(), r#"{"values":["minecraft:plains"]}"#.into()),
            ("rep".into(), r#"{"values":["minecraft:ocean"]}"#.into()),
            (
                "minecraft:rep".into(),
                r#"{"replace":true,"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        assert_eq!(resolved_rep(files), BTreeSet::from([BiomeId(2)]));
    }

    #[test]
    fn non_canonical_layers_apply_in_btree_key_order() {
        // Within the non-canonical group each spelling applies
        // in `BTreeMap` key order, so `:rep` (plains) lands
        // before bare `rep`, whose `replace` therefore clears
        // plains; the canonical overlay then adds desert on
        // top. Bare-before-empty-namespace would instead
        // answer {0, 1, 2}.
        let files = BTreeMap::from([
            (":rep".into(), r#"{"values":["minecraft:plains"]}"#.into()),
            (
                "rep".into(),
                r#"{"replace":true,"values":["minecraft:ocean"]}"#.into(),
            ),
            (
                "minecraft:rep".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        assert_eq!(
            resolved_rep(files),
            BTreeSet::from([BiomeId(1), BiomeId(2)])
        );
        // No `replace` anywhere: all three spellings merge as
        // layers of the one canonical tag, nothing dropped.
        let files = BTreeMap::from([
            (":rep".into(), r#"{"values":["minecraft:plains"]}"#.into()),
            ("rep".into(), r#"{"values":["minecraft:ocean"]}"#.into()),
            (
                "minecraft:rep".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        assert_eq!(
            resolved_rep(files),
            BTreeSet::from([BiomeId(0), BiomeId(1), BiomeId(2)])
        );
    }

    #[test]
    fn required_tag_cycles_fail_expansion_not_partial_membership() {
        // A required nested reference that can never be built
        // first — self-reference or a mutual cycle — is an
        // unresolved required entry, so construction fails
        // even when the tag also lists a plain biome that
        // could have answered on its own. Silently dropping
        // the cyclic edge would ship a bundle whose membership
        // is not what its files say.
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        for files in [
            BTreeMap::from([(
                "minecraft:rep".into(),
                r##"{"values":["#minecraft:rep","minecraft:plains"]}"##.into(),
            )]),
            BTreeMap::from([
                (
                    "minecraft:a".into(),
                    r##"{"values":["#minecraft:b","minecraft:plains"]}"##.into(),
                ),
                (
                    "minecraft:b".into(),
                    r##"{"values":["#minecraft:a"]}"##.into(),
                ),
            ]),
        ] {
            let message = BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry)
                .err()
                .expect("required tag cycle must fail construction")
                .to_string();
            assert!(
                message.contains("unresolved biome tag entries"),
                "{message}"
            );
        }
        // The same self-reference marked optional follows
        // vanilla optional semantics instead: it contributes
        // nothing and the plain entry still resolves.
        let files = BTreeMap::from([(
            "minecraft:rep".into(),
            r##"{"values":["minecraft:plains",{"id":"#minecraft:rep","required":false}]}"##
                .into(),
        )]);
        assert_eq!(resolved_rep(files), BTreeSet::from([BiomeId(0)]));
    }

    #[test]
    fn canonical_remove_is_positional_across_layers() {
        // `remove` is only pinned within one file elsewhere;
        // across layers it is positional, so it also pins the
        // layer order. Canonical overlay applied last: its
        // `remove` clears plains from the bare base layer and
        // its own desert lands on top. Raw BTree order applies
        // `minecraft:rep` before `rep`, removing plains before
        // the base adds it and answering {0, 1, 2}.
        let files = BTreeMap::from([
            (
                "rep".into(),
                r#"{"values":["minecraft:plains","minecraft:ocean"]}"#.into(),
            ),
            (
                "minecraft:rep".into(),
                r#"{"values":["minecraft:desert"],"remove":["minecraft:plains"]}"#.into(),
            ),
        ]);
        assert_eq!(
            resolved_rep(files),
            BTreeSet::from([BiomeId(1), BiomeId(2)])
        );
        // Conversely a `remove` in the bare base layer cannot
        // reach forward into the canonical overlay: desert is
        // added after the removal and survives. Raw BTree
        // order would apply the overlay first and the base
        // removal would then delete desert, answering {1}.
        let files = BTreeMap::from([
            (
                "rep".into(),
                r#"{"values":["minecraft:ocean"],"remove":["minecraft:desert"]}"#.into(),
            ),
            (
                "minecraft:rep".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        assert_eq!(
            resolved_rep(files),
            BTreeSet::from([BiomeId(1), BiomeId(2)])
        );
    }

    #[test]
    fn unresolved_error_lists_every_broken_tag_and_its_dependents() {
        // Existing pins only check that one broken tag errors.
        // The data lane needs the whole gap in one message:
        // the root-cause tag with each unresolved entry (plain
        // and nested, `#` kept), every dependent tag that
        // therefore cannot build, and no blame for a tag whose
        // only missing entry is optional. Dropping dependents
        // (or stopping at the first broken tag) would send the
        // lane fixing one tag per construction attempt.
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        let files = BTreeMap::from([
            (
                "minecraft:a".into(),
                r##"{"values":["#minecraft:b","minecraft:plains"]}"##.into(),
            ),
            (
                "minecraft:b".into(),
                r##"{"values":["minecraft:nowhere","#minecraft:absent"]}"##.into(),
            ),
            (
                "minecraft:good".into(),
                r#"{"values":["minecraft:ocean",{"id":"minecraft:nowhere","required":false}]}"#
                    .into(),
            ),
        ]);
        let message = BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry)
            .err()
            .expect("unresolved required entries must fail construction")
            .to_string();
        assert!(
            message.contains("unresolved biome tag entries"),
            "{message}"
        );
        // Dependent `a` is named for the nested tag it needed,
        // root-cause `b` for both of its own missing entries.
        for blamed in [
            "minecraft:a: #minecraft:b",
            "minecraft:b: minecraft:nowhere",
            "minecraft:b: #minecraft:absent",
        ] {
            assert_eq!(message.matches(blamed).count(), 1, "{message}");
        }
        // The optional-missing tag builds fine and is not
        // blamed; plains/ocean entries that resolved are not
        // reported as missing either.
        assert!(!message.contains("minecraft:good"), "{message}");
        assert!(!message.contains("minecraft:plains"), "{message}");
        assert!(!message.contains("minecraft:ocean"), "{message}");
    }

    #[test]
    fn unresolved_error_blames_repeated_entry_once_across_layers() {
        // The same required entry repeated inside one file and
        // again in the canonical layer of the same tag is one
        // gap, not three: `TagDefinitions` keeps every
        // occurrence, so without dedup in `expand_tag_json`
        // the message blamed `minecraft:nowhere` three times
        // and `#minecraft:absent` twice for a single fix each.
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let files = BTreeMap::from([
            (
                "rep".into(),
                r##"{"values":["minecraft:nowhere","minecraft:nowhere","#minecraft:absent"]}"##
                    .into(),
            ),
            (
                "minecraft:rep".into(),
                r##"{"values":["minecraft:nowhere","#minecraft:absent"]}"##.into(),
            ),
        ]);
        let message = BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry)
            .err()
            .expect("unresolved required entries must fail construction")
            .to_string();
        for blamed in [
            "minecraft:rep: minecraft:nowhere",
            "minecraft:rep: #minecraft:absent",
        ] {
            assert_eq!(message.matches(blamed).count(), 1, "{message}");
        }
    }
}

/// Expand raw tag files to pre-expanded membership with the
/// vendored `TagDefinitions`. No membership is invented and
/// nothing is dropped silently: malformed JSON and unresolved
/// required entries are errors (optional entries follow vanilla
/// semantics inside `TagDefinitions`). Layer order for keys
/// canonicalising to the same tag: non-canonical spellings
/// first, canonical spelling last (see
/// `from_tag_json_snapshot`) — raw `BTreeMap` order
/// would apply `minecraft:rep` before `rep`, so its `replace`
/// cleared nothing and the base layer then re-added its
/// entries on top.
fn expand_tag_json(
    names: &BTreeMap<String, BiomeId>,
    tag_files: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<String>>, DecodeError> {
    let known: BTreeSet<String> = names.keys().map(|name| canonical_name(name)).collect();
    let mut definitions = TagDefinitions::default();
    for canonical_spelling in [false, true] {
        for (tag, json) in tag_files {
            if (canonical_name(tag) == *tag) == canonical_spelling {
                definitions.apply_json(tag, "caller", json)?;
            }
        }
    }
    let built = definitions
        .build(|id, _| known.contains(id).then(|| id.to_string()))
        .map_err(|_| DecodeError::Field("biome tag dependency order"))?;
    if !built.missing.is_empty() {
        // One blame per (tag, entry): the same required entry
        // repeated in a file, or repeated across layers of one
        // canonical tag, is one gap for the data lane to fix,
        // not one per occurrence. First-occurrence order is
        // kept, so distinct blames stay in build order.
        let mut seen = BTreeSet::new();
        let unresolved: Vec<String> = built
            .missing
            .iter()
            .flat_map(|(tag, entries)| {
                entries
                    .iter()
                    .map(move |entry| format!("{tag}: {}", entry.entry.display()))
            })
            .filter(|blame| seen.insert(blame.clone()))
            .collect();
        return Err(DecodeError::Registry(format!(
            "unresolved biome tag entries: {}",
            unresolved.join(", ")
        )));
    }
    Ok(built.tags)
}

// ---------------------------------------------------------------------------
// Tag blocker contract (pass 5; hardened pass 6; see header)
// ---------------------------------------------------------------------------

/// Vanilla Bedrock `#minecraft:has_structure_trail_ruins`
/// membership (6), Bedrock ids per
/// `crate::biome_params::BEDROCK_BIOME_NAMES`: 5 `taiga`,
/// 21 `jungle`, 27 `birch_forest`, 30 `snowy_taiga`,
/// 32 `old_growth_pine_taiga`,
/// 160 `old_growth_spruce_taiga`. Single owner: the
/// production `trail_ruins` predicate unions this with
/// [`TRAIL_RUINS_EXTRA_BIOME_IDS`] (see
/// `resolve_structure_biome_set`); no holder-JSON or test
/// literal re-lists it. Reference membership only -- no
/// tag bundle ships, this flips no contract leg and
/// `CURRENT.is_live()` stays false.
pub(crate) const VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS: &[i32] =
    &[5, 21, 27, 30, 32, 160];

/// The trail-ruins membership diff: exactly +4 over
/// [`VANILLA_BEDROCK_TRAIL_RUINS_BIOME_IDS`] in the
/// explicit production set -- 4 `forest`,
/// 12 `snowy_plains`, 48 `bamboo_jungle`,
/// 191 `mangrove_swamp`. These are NOT vanilla
/// trail-ruins biomes; kept (not silently deleted) until
/// Bedrock placement data or a phone test proves whether
/// they are deliberate Bedrock behaviour or
/// over-generation. Single owner, actually used by the
/// production predicate union; a future tag swap must
/// union this back in or record a deliberate drop and
/// update the pins in the same change -- never present
/// the swap as membership-preserving.
pub(crate) const TRAIL_RUINS_EXTRA_BIOME_IDS: &[i32] =
    &[4, 12, 48, 191];

/// Vanilla Bedrock `#minecraft:mountains` membership
/// (7), Bedrock ids per `BEDROCK_BIOME_NAMES`:
/// 182 `jagged_peaks`, 183 `frozen_peaks`,
/// 184 `snowy_slopes`, 185 `grove`, 186 `meadow`,
/// 189 `stony_peaks`, 192 `cherry_grove`. Single owner:
/// the production mountain ore gate unions this with
/// [`MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS`]
/// ([`explicit_mountain_ore_set`] and the cached
/// `mountains` gate); no combined 10-id literal remains.
/// Reference membership only -- no tag bundle ships and
/// `CURRENT.is_live()` stays false.
pub(crate) const VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS: &[i32] =
    &[182, 183, 184, 185, 186, 189, 192];

/// The mountain ore-gate membership diff: exactly +3
/// windswept over [`VANILLA_BEDROCK_MOUNTAIN_BIOME_IDS`]
/// -- 3 `windswept_hills`,
/// 34 `windswept_forest`, 131 `windswept_gravelly_hills`
/// (Bedrock `extreme_hills_mutated`; 20 is
/// `extreme_hills_edge`, no Java counterpart, never
/// gravelly hills -- see `biome_params`).
/// Unlike the trail-ruins extras this trio IS vanilla
/// emerald-ore territory (emerald generates in the 7
/// mountain biomes plus these 3), so swapping the gate
/// for a resolved `mountains`/`is_mountain` tag without
/// unioning this back in silently drops
/// emerald/infested placement from all three. Single
/// owner, actually used by both production mountain
/// constructions above.
pub(crate) const MOUNTAIN_ORE_WINDSWEPT_EXTRA_BIOME_IDS: &[i32] =
    &[3, 34, 131];

// Single literal owner for each required tag below:
// [`REQUIRED_BIOME_TAGS`], [`PREDICATE_ARM_REQUIRED_TAGS`]
// and [`REQUIRED_TAG_CLOSURE_DEPENDENTS`] all reference
// these consts, so no tag spelling is re-listed (and
// cannot drift) between inventory, arm table and
// closure table. Tests pin the literal spellings
// independently.
const REQUIRED_TAG_HAS_STRUCTURE_BURIED_TREASURE: &str = "minecraft:has_structure/buried_treasure";
const REQUIRED_TAG_HAS_STRUCTURE_DESERT_PYRAMID: &str = "minecraft:has_structure/desert_pyramid";
const REQUIRED_TAG_HAS_STRUCTURE_IGLOO: &str = "minecraft:has_structure/igloo";
const REQUIRED_TAG_HAS_STRUCTURE_JUNGLE_TEMPLE: &str = "minecraft:has_structure/jungle_temple";
const REQUIRED_TAG_HAS_STRUCTURE_MANSION: &str = "minecraft:has_structure/mansion";
const REQUIRED_TAG_HAS_STRUCTURE_MONUMENT: &str = "minecraft:has_structure/monument";
const REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_COLD: &str = "minecraft:has_structure/ocean_ruin_cold";
const REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_WARM: &str = "minecraft:has_structure/ocean_ruin_warm";
const REQUIRED_TAG_HAS_STRUCTURE_PILLAGER_OUTPOST: &str = "minecraft:has_structure/pillager_outpost";
const REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK: &str = "minecraft:has_structure/shipwreck";
const REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK_BEACHED: &str = "minecraft:has_structure/shipwreck_beached";
const REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT: &str = "minecraft:has_structure/swamp_hut";
const REQUIRED_TAG_HAS_STRUCTURE_TRAIL_RUINS: &str = "minecraft:has_structure/trail_ruins";
const REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_DESERT: &str = "minecraft:has_structure/village_desert";
const REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_PLAINS: &str = "minecraft:has_structure/village_plains";
const REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SAVANNA: &str = "minecraft:has_structure/village_savanna";
const REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SNOWY: &str = "minecraft:has_structure/village_snowy";
const REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_TAIGA: &str = "minecraft:has_structure/village_taiga";
const REQUIRED_TAG_IS_BADLANDS: &str = "minecraft:is_badlands";
const REQUIRED_TAG_IS_BEACH: &str = "minecraft:is_beach";
const REQUIRED_TAG_IS_DEEP_OCEAN: &str = "minecraft:is_deep_ocean";
const REQUIRED_TAG_IS_MOUNTAIN: &str = "minecraft:is_mountain";
const REQUIRED_TAG_IS_OCEAN: &str = "minecraft:is_ocean";

/// Minimum tags a shipped biome-tag bundle must bind before
/// the call sites in the header wiring can switch over:
/// the full production inventory (supervisor finding,
/// 2026-12-16), 23 tags = 18 `has_structure/…` + the 2 ore
/// gates + 3 closure tags. The 18 are the vanilla tags for
/// the explicit structure arms production answers today
/// ([`EXPLICIT_STRUCTURE_BIOME_NAMES`]): `village` splits
/// into the five `village_*` tags, `ocean_ruin` into
/// `ocean_ruin_cold`/`ocean_ruin_warm`, and `shipwreck`
/// into `shipwreck`/`shipwreck_beached`; `desert_temple`,
/// `woodland_mansion`, `ocean_monument` and `witch_hut`
/// take their vanilla tag names (`desert_pyramid`,
/// `mansion`, `monument`, `swamp_hut`). The `fossil` arm
/// has no vanilla `has_structure/…` tag (the overworld
/// desert/swamp set is not `nether_fossil`), and the
/// height/special arms (`ruined_portal`,
/// `ancient_city`, `mineshaft`, `trial_chambers`) keep
/// their logic, so none of those tags is required. The
/// closure tags (`is_beach`, `is_deep_ocean`, `is_ocean`)
/// are the nested `#minecraft:is_…` references inside the
/// required `has_structure/…` tags (buried treasure /
/// beached shipwreck, monument, shipwreck): without them
/// a bundle carrying the 18 still fails expansion as
/// unresolved. NOT the full vanilla
/// `tags/worldgen/biome/` set, and no bundle ships yet:
/// this inventory alone flips no contract leg and
/// `CURRENT.is_live()` stays false. Consulted directly
/// by [`validate_required_bedrock_tag_bundle`], the only
/// validation entry that may claim the full inventory.
pub(crate) const REQUIRED_BIOME_TAGS: &[&str] = &[
    REQUIRED_TAG_HAS_STRUCTURE_BURIED_TREASURE,
    REQUIRED_TAG_HAS_STRUCTURE_DESERT_PYRAMID,
    REQUIRED_TAG_HAS_STRUCTURE_IGLOO,
    REQUIRED_TAG_HAS_STRUCTURE_JUNGLE_TEMPLE,
    REQUIRED_TAG_HAS_STRUCTURE_MANSION,
    REQUIRED_TAG_HAS_STRUCTURE_MONUMENT,
    REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_COLD,
    REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_WARM,
    REQUIRED_TAG_HAS_STRUCTURE_PILLAGER_OUTPOST,
    REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK,
    REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK_BEACHED,
    REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT,
    REQUIRED_TAG_HAS_STRUCTURE_TRAIL_RUINS,
    REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_DESERT,
    REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_PLAINS,
    REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SAVANNA,
    REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SNOWY,
    REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_TAIGA,
    REQUIRED_TAG_IS_BADLANDS,
    REQUIRED_TAG_IS_BEACH,
    REQUIRED_TAG_IS_DEEP_OCEAN,
    REQUIRED_TAG_IS_MOUNTAIN,
    REQUIRED_TAG_IS_OCEAN,
];

/// Code-level arm -> required-tag table for
/// [`REQUIRED_BIOME_TAGS`]: `(kind, arm, tags)` for every
/// predicate arm in this file, so the 23-tag inventory is
/// checked against the arms instead of only described in
/// prose above. `structure` rows are
/// [`EXPLICIT_STRUCTURE_BIOME_NAMES`] in order, then the
/// four arms with no biome holder set (`ruined_portal`
/// height-only, `ancient_city` deep_dark-only / `mineshaft` overworld-only,
/// `trial_chambers` a negation); `ore` rows are the two
/// biome gates plus the non-biome `gold_lower_half`;
/// `worldgen` rows are [`EXPLICIT_WORLDGEN_BIOME_NAMES`].
/// An empty tag list is deliberate, not a gap: `fossil`
/// has no vanilla `has_structure/...` tag, the four
/// special structure arms keep their logic, and the
/// worldgen lists are explicit ids with no required tag
/// in the 23 inventory. Split/renamed arms name every
/// tag they need (`village` five, `ocean_ruin` and
/// `shipwreck` two each; `desert_temple` ->
/// `desert_pyramid`, `woodland_mansion` -> `mansion`,
/// `ocean_monument` -> `monument`, `witch_hut` ->
/// `swamp_hut`). Direct arm tags total 20 (18
/// `has_structure/...` + 2 ore); the remaining 3
/// inventory tags are closure-only, in
/// [`REQUIRED_TAG_CLOSURE_DEPENDENTS`]. The exhaustive
/// test below pins: every arm tag is in the inventory,
/// no inventory tag is orphaned (arm tags + closure keys
/// account for all 23, each exactly once), and arm names
/// match the source consts. Table only: no bundle ships,
/// no contract leg flips, `CURRENT.is_live()` stays
/// false.
#[cfg(all(test, feature = "g1-tests"))]
pub(crate) const PREDICATE_ARM_REQUIRED_TAGS: &[(&str, &str, &[&str])] = &[
    (
        "structure",
        "village",
        &[
            REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_DESERT,
            REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_PLAINS,
            REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SAVANNA,
            REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SNOWY,
            REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_TAIGA,
        ],
    ),
    (
        "structure",
        "desert_temple",
        &[REQUIRED_TAG_HAS_STRUCTURE_DESERT_PYRAMID],
    ),
    (
        "structure",
        "jungle_temple",
        &[REQUIRED_TAG_HAS_STRUCTURE_JUNGLE_TEMPLE],
    ),
    (
        "structure",
        "pillager_outpost",
        &[REQUIRED_TAG_HAS_STRUCTURE_PILLAGER_OUTPOST],
    ),
    (
        "structure",
        "woodland_mansion",
        &[REQUIRED_TAG_HAS_STRUCTURE_MANSION],
    ),
    (
        "structure",
        "ocean_monument",
        &[REQUIRED_TAG_HAS_STRUCTURE_MONUMENT],
    ),
    (
        "structure",
        "ocean_ruin",
        &[
            REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_COLD,
            REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_WARM,
        ],
    ),
    (
        "structure",
        "shipwreck",
        &[
            REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK,
            REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK_BEACHED,
        ],
    ),
    ("structure", "igloo", &[REQUIRED_TAG_HAS_STRUCTURE_IGLOO]),
    (
        "structure",
        "witch_hut",
        &[REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT],
    ),
    (
        "structure",
        "trail_ruins",
        &[REQUIRED_TAG_HAS_STRUCTURE_TRAIL_RUINS],
    ),
    ("structure", "fossil", &[]),
    (
        "structure",
        "buried_treasure",
        &[REQUIRED_TAG_HAS_STRUCTURE_BURIED_TREASURE],
    ),
    ("structure", "ruined_portal", &[]),
    ("structure", "ancient_city", &[]),
    ("structure", "mineshaft", &[]),
    ("structure", "trial_chambers", &[]),
    ("ore", "badlands", &[REQUIRED_TAG_IS_BADLANDS]),
    ("ore", "mountains", &[REQUIRED_TAG_IS_MOUNTAIN]),
    ("ore", "gold_lower_half", &[]),
    ("worldgen", "sandy", &[]),
    ("worldgen", "frozen_ocean", &[]),
    ("worldgen", "jungle_tag", &[]),
    ("worldgen", "desert_pair", &[]),
    ("worldgen", "hay_pile", &[]),
    ("worldgen", "sweet_berry", &[]),
    ("worldgen", "cold_sweet_berry", &[]),
    ("worldgen", "mega_taiga_dead_bush", &[]),
    ("worldgen", "river_seagrass", &[]),
];

/// The 3 closure-only inventory tags and the required
/// tags that nest them as `#minecraft:is_...` references
/// (see [`REQUIRED_BIOME_TAGS`]): no predicate arm names
/// them directly, so without this table they would be
/// orphans in the inventory. Every key and every
/// dependent must itself be in [`REQUIRED_BIOME_TAGS`];
/// `is_ocean` is both a closure key and a dependent of
/// `is_deep_ocean`. Pinned by the exhaustive test below.
pub(crate) const REQUIRED_TAG_CLOSURE_DEPENDENTS: &[(&str, &[&str])] = &[
    (
        REQUIRED_TAG_IS_BEACH,
        &[
            REQUIRED_TAG_HAS_STRUCTURE_BURIED_TREASURE,
            REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK,
            REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK_BEACHED,
        ],
    ),
    (
        REQUIRED_TAG_IS_DEEP_OCEAN,
        &[
            REQUIRED_TAG_HAS_STRUCTURE_MONUMENT,
            REQUIRED_TAG_IS_OCEAN,
        ],
    ),
    (
        REQUIRED_TAG_IS_OCEAN,
        &[REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK],
    ),
];

#[cfg(all(test, feature = "g1-tests"))]
mod required_tag_inventory_consistency_tests {
    use super::*;

    fn arm_tags(kind: &str, name: &str) -> &'static [&'static str] {
        PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .find(|(k, n, _)| *k == kind && *n == name)
            .map(|(_, _, tags)| *tags)
            .unwrap_or_else(|| panic!("no {kind} arm row for {name}"))
    }

    fn names_of(kind: &str) -> Vec<&'static str> {
        PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .filter(|(k, _, _)| *k == kind)
            .map(|(_, n, _)| *n)
            .collect()
    }

    #[test]
    fn every_arm_tag_in_inventory_and_no_orphan_tags() {
        // Inventory is exactly the 23 pinned tags.
        assert_eq!(REQUIRED_BIOME_TAGS.len(), 23);
        let inventory: BTreeSet<&str> =
            REQUIRED_BIOME_TAGS.iter().copied().collect();
        assert_eq!(inventory.len(), 23);

        // Arm rows: 17 structure + 3 ore + 9 worldgen,
        // each (kind, arm) once, no other kinds.
        assert_eq!(PREDICATE_ARM_REQUIRED_TAGS.len(), 29);
        assert_eq!(names_of("structure").len(), 17);
        assert_eq!(names_of("ore").len(), 3);
        assert_eq!(names_of("worldgen").len(), 9);
        let mut arms = BTreeSet::new();
        for (kind, name, tags) in PREDICATE_ARM_REQUIRED_TAGS {
            assert!(
                matches!(*kind, "structure" | "ore" | "worldgen"),
                "unknown arm kind {kind}"
            );
            assert!(arms.insert((*kind, *name)), "duplicate arm {kind}:{name}");
            // Row tags sorted, unique, canonical, and every
            // one present in the inventory.
            let mut sorted = tags.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, tags, "{kind}:{name} tags not sorted/unique");
            for tag in *tags {
                assert!(inventory.contains(*tag), "{kind}:{name} tag {tag} not in inventory");
                assert_eq!(canonical_required_tag(*tag).as_deref(), Some(*tag));
            }
        }

        // No orphans, no double-accounting: direct arm tags
        // (20) plus closure keys (3) cover all 23 inventory
        // tags, each exactly once.
        let mut accounted: BTreeMap<&str, usize> = BTreeMap::new();
        for (_, _, tags) in PREDICATE_ARM_REQUIRED_TAGS {
            for tag in *tags {
                *accounted.entry(*tag).or_insert(0) += 1;
            }
        }
        assert_eq!(accounted.len(), 20, "direct arm tags: {accounted:?}");
        for (closure, dependents) in REQUIRED_TAG_CLOSURE_DEPENDENTS {
            assert!(inventory.contains(*closure), "closure {closure} not in inventory");
            assert!(
                !accounted.contains_key(*closure),
                "closure {closure} also a direct arm tag"
            );
            *accounted.entry(*closure).or_insert(0) += 1;
            assert!(!dependents.is_empty(), "closure {closure} has no dependent");
            let mut sorted = dependents.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, dependents, "{closure} dependents not sorted/unique");
            for dependent in *dependents {
                assert_ne!(*dependent, *closure);
                assert!(
                    inventory.contains(*dependent),
                    "dependent {dependent} of {closure} not in inventory"
                );
            }
        }
        assert_eq!(accounted.len(), 23);
        assert!(accounted.values().all(|count| *count == 1), "{accounted:?}");
        assert_eq!(
            accounted.keys().copied().collect::<BTreeSet<_>>(),
            inventory,
            "orphan or extra tags vs inventory"
        );
        let closure_keys: Vec<&str> = REQUIRED_TAG_CLOSURE_DEPENDENTS
            .iter()
            .map(|(closure, _)| *closure)
            .collect();
        assert_eq!(
            closure_keys,
            ["minecraft:is_beach", "minecraft:is_deep_ocean", "minecraft:is_ocean"]
        );

        // Per-kind direct-tag totals: 18 + 2 + 0 = 20.
        for (kind, total) in [("structure", 18), ("ore", 2), ("worldgen", 0)] {
            let sum: usize = PREDICATE_ARM_REQUIRED_TAGS
                .iter()
                .filter(|(k, _, _)| *k == kind)
                .map(|(_, _, tags)| tags.len())
                .sum();
            assert_eq!(sum, total, "{kind} direct tags");
        }

        // Split and renamed arms name exactly their tags;
        // tagless arms are exactly the documented ones.
        assert_eq!(arm_tags("structure", "village").len(), 5);
        assert_eq!(
            arm_tags("structure", "ocean_ruin"),
            [
                "minecraft:has_structure/ocean_ruin_cold",
                "minecraft:has_structure/ocean_ruin_warm"
            ]
        );
        assert_eq!(
            arm_tags("structure", "shipwreck"),
            [
                "minecraft:has_structure/shipwreck",
                "minecraft:has_structure/shipwreck_beached"
            ]
        );
        for (arm, tag) in [
            ("desert_temple", "minecraft:has_structure/desert_pyramid"),
            ("woodland_mansion", "minecraft:has_structure/mansion"),
            ("ocean_monument", "minecraft:has_structure/monument"),
            ("witch_hut", "minecraft:has_structure/swamp_hut"),
        ] {
            assert_eq!(arm_tags("structure", arm), [tag], "{arm}");
        }
        for name in [
            "fossil",
            "ruined_portal",
            "ancient_city",
            "mineshaft",
            "trial_chambers",
        ] {
            assert!(arm_tags("structure", name).is_empty(), "{name}");
        }
        assert_eq!(arm_tags("ore", "badlands"), ["minecraft:is_badlands"]);
        assert_eq!(arm_tags("ore", "mountains"), ["minecraft:is_mountain"]);
        assert!(arm_tags("ore", "gold_lower_half").is_empty());

        // Arm names exhaustive against the source consts and
        // the live explicit-set APIs, in order.
        let structure = names_of("structure");
        assert_eq!(
            &structure[..EXPLICIT_STRUCTURE_BIOME_NAMES.len()],
            EXPLICIT_STRUCTURE_BIOME_NAMES
        );
        assert_eq!(
            &structure[EXPLICIT_STRUCTURE_BIOME_NAMES.len()..],
            ["ruined_portal", "ancient_city", "mineshaft", "trial_chambers"]
        );
        for name in EXPLICIT_STRUCTURE_BIOME_NAMES {
            assert!(
                explicit_structure_biome_set(name).is_some_and(|set| set.is_ok()),
                "{name} must resolve an explicit set"
            );
        }
        for name in ["ruined_portal", "ancient_city", "mineshaft", "trial_chambers"] {
            assert!(explicit_structure_biome_set(name).is_none(), "{name}");
        }
        assert_eq!(names_of("ore"), ["badlands", "mountains", "gold_lower_half"]);
        assert!(cached_explicit_ore_gate_set("badlands").is_some());
        assert!(cached_explicit_ore_gate_set("mountains").is_some());
        assert!(cached_explicit_ore_gate_set("gold_lower_half").is_none());
        assert_eq!(names_of("worldgen"), EXPLICIT_WORLDGEN_BIOME_NAMES);
        for name in EXPLICIT_WORLDGEN_BIOME_NAMES {
            assert!(arm_tags("worldgen", name).is_empty(), "{name}");
            assert!(cached_explicit_worldgen_biome_set(name).is_some(), "{name}");
        }

        // Consistency table alone ships no tag data.
        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn arm_tag_assignments_and_closure_dependents_exactly_pinned() {
        // The accounting test above pins counts and that
        // each of the 23 tags is accounted once, but a swap
        // between two single-tag arms (igloo <-> trail_ruins)
        // or a wrong closure dependent would still pass it.
        // Pin both tables literally, row order included, so
        // reassigning a required tag to another arm fails.
        let arms: &[(&str, &str, &[&str])] = &[
            (
                "structure",
                "village",
                &[
                    "minecraft:has_structure/village_desert",
                    "minecraft:has_structure/village_plains",
                    "minecraft:has_structure/village_savanna",
                    "minecraft:has_structure/village_snowy",
                    "minecraft:has_structure/village_taiga",
                ],
            ),
            (
                "structure",
                "desert_temple",
                &["minecraft:has_structure/desert_pyramid"],
            ),
            (
                "structure",
                "jungle_temple",
                &["minecraft:has_structure/jungle_temple"],
            ),
            (
                "structure",
                "pillager_outpost",
                &["minecraft:has_structure/pillager_outpost"],
            ),
            (
                "structure",
                "woodland_mansion",
                &["minecraft:has_structure/mansion"],
            ),
            (
                "structure",
                "ocean_monument",
                &["minecraft:has_structure/monument"],
            ),
            (
                "structure",
                "ocean_ruin",
                &[
                    "minecraft:has_structure/ocean_ruin_cold",
                    "minecraft:has_structure/ocean_ruin_warm",
                ],
            ),
            (
                "structure",
                "shipwreck",
                &[
                    "minecraft:has_structure/shipwreck",
                    "minecraft:has_structure/shipwreck_beached",
                ],
            ),
            ("structure", "igloo", &["minecraft:has_structure/igloo"]),
            (
                "structure",
                "witch_hut",
                &["minecraft:has_structure/swamp_hut"],
            ),
            (
                "structure",
                "trail_ruins",
                &["minecraft:has_structure/trail_ruins"],
            ),
            ("structure", "fossil", &[]),
            (
                "structure",
                "buried_treasure",
                &["minecraft:has_structure/buried_treasure"],
            ),
            ("structure", "ruined_portal", &[]),
            ("structure", "ancient_city", &[]),
            ("structure", "mineshaft", &[]),
            ("structure", "trial_chambers", &[]),
            ("ore", "badlands", &["minecraft:is_badlands"]),
            ("ore", "mountains", &["minecraft:is_mountain"]),
            ("ore", "gold_lower_half", &[]),
            ("worldgen", "sandy", &[]),
            ("worldgen", "frozen_ocean", &[]),
            ("worldgen", "jungle_tag", &[]),
            ("worldgen", "desert_pair", &[]),
            ("worldgen", "hay_pile", &[]),
            ("worldgen", "sweet_berry", &[]),
            ("worldgen", "cold_sweet_berry", &[]),
            ("worldgen", "mega_taiga_dead_bush", &[]),
            ("worldgen", "river_seagrass", &[]),
        ];
        assert_eq!(PREDICATE_ARM_REQUIRED_TAGS, arms);

        let closure: &[(&str, &[&str])] = &[
            (
                "minecraft:is_beach",
                &[
                    "minecraft:has_structure/buried_treasure",
                    "minecraft:has_structure/shipwreck",
                    "minecraft:has_structure/shipwreck_beached",
                ],
            ),
            (
                "minecraft:is_deep_ocean",
                &["minecraft:has_structure/monument", "minecraft:is_ocean"],
            ),
            (
                "minecraft:is_ocean",
                &["minecraft:has_structure/shipwreck"],
            ),
        ];
        assert_eq!(REQUIRED_TAG_CLOSURE_DEPENDENTS, closure);

        // Explicit order pin (arm_and_closure_order_explicitly_indexed):
        // the slice equalities above are order-sensitive,
        // but pin the flattened sequences index-by-index
        // too, so a future weakening of either equality
        // to a set comparison cannot silently let row,
        // tag, closure-key or dependent order drift.
        // Flattened arm rows in table order (29).
        let arm_order: Vec<(&str, &str)> = PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .map(|(kind, name, _)| (*kind, *name))
            .collect();
        assert_eq!(
            arm_order,
            [
                ("structure", "village"),
                ("structure", "desert_temple"),
                ("structure", "jungle_temple"),
                ("structure", "pillager_outpost"),
                ("structure", "woodland_mansion"),
                ("structure", "ocean_monument"),
                ("structure", "ocean_ruin"),
                ("structure", "shipwreck"),
                ("structure", "igloo"),
                ("structure", "witch_hut"),
                ("structure", "trail_ruins"),
                ("structure", "fossil"),
                ("structure", "buried_treasure"),
                ("structure", "ruined_portal"),
                ("structure", "ancient_city"),
                ("structure", "mineshaft"),
                ("structure", "trial_chambers"),
                ("ore", "badlands"),
                ("ore", "mountains"),
                ("ore", "gold_lower_half"),
                ("worldgen", "sandy"),
                ("worldgen", "frozen_ocean"),
                ("worldgen", "jungle_tag"),
                ("worldgen", "desert_pair"),
                ("worldgen", "hay_pile"),
                ("worldgen", "sweet_berry"),
                ("worldgen", "cold_sweet_berry"),
                ("worldgen", "mega_taiga_dead_bush"),
                ("worldgen", "river_seagrass"),
            ]
        );
        // Flattened direct arm tags in table order (20):
        // village five first, ore gates last.
        let tag_order: Vec<&str> = PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .flat_map(|(_, _, tags)| tags.iter().copied())
            .collect();
        assert_eq!(
            tag_order,
            [
                "minecraft:has_structure/village_desert",
                "minecraft:has_structure/village_plains",
                "minecraft:has_structure/village_savanna",
                "minecraft:has_structure/village_snowy",
                "minecraft:has_structure/village_taiga",
                "minecraft:has_structure/desert_pyramid",
                "minecraft:has_structure/jungle_temple",
                "minecraft:has_structure/pillager_outpost",
                "minecraft:has_structure/mansion",
                "minecraft:has_structure/monument",
                "minecraft:has_structure/ocean_ruin_cold",
                "minecraft:has_structure/ocean_ruin_warm",
                "minecraft:has_structure/shipwreck",
                "minecraft:has_structure/shipwreck_beached",
                "minecraft:has_structure/igloo",
                "minecraft:has_structure/swamp_hut",
                "minecraft:has_structure/trail_ruins",
                "minecraft:has_structure/buried_treasure",
                "minecraft:is_badlands",
                "minecraft:is_mountain",
            ]
        );
        // Closure keys in table order, then every
        // (closure, dependent) pair flattened in table
        // order (6): is_beach dependents first, the
        // is_ocean -> shipwreck pair last.
        let closure_order: Vec<&str> = REQUIRED_TAG_CLOSURE_DEPENDENTS
            .iter()
            .map(|(closure, _)| *closure)
            .collect();
        assert_eq!(
            closure_order,
            [
                "minecraft:is_beach",
                "minecraft:is_deep_ocean",
                "minecraft:is_ocean",
            ]
        );
        let dependent_order: Vec<(&str, &str)> =
            REQUIRED_TAG_CLOSURE_DEPENDENTS
                .iter()
                .flat_map(|(closure, dependents)| {
                    dependents
                        .iter()
                        .map(move |dependent| (*closure, *dependent))
                })
                .collect();
        assert_eq!(
            dependent_order,
            [
                (
                    "minecraft:is_beach",
                    "minecraft:has_structure/buried_treasure"
                ),
                (
                    "minecraft:is_beach",
                    "minecraft:has_structure/shipwreck"
                ),
                (
                    "minecraft:is_beach",
                    "minecraft:has_structure/shipwreck_beached"
                ),
                (
                    "minecraft:is_deep_ocean",
                    "minecraft:has_structure/monument"
                ),
                ("minecraft:is_deep_ocean", "minecraft:is_ocean"),
                (
                    "minecraft:is_ocean",
                    "minecraft:has_structure/shipwreck"
                ),
            ]
        );
    }

    #[test]
    fn required_tag_inventory_23_unique_and_shipped_bundle_absent_fail_closed() {
        // Single inventory gate: exactly 23 required tags
        // with no duplicate spelling (a duplicate would pad
        // the count while a real tag went missing), and
        // today no bundle ships -- Absent validates to no
        // predicate (explicit-list mode), never to a
        // partial-tag predicate claimed complete.
        assert_eq!(REQUIRED_BIOME_TAGS.len(), 23);
        let unique: BTreeSet<&str> =
            REQUIRED_BIOME_TAGS.iter().copied().collect();
        assert_eq!(
            unique.len(),
            23,
            "duplicate required tag in {REQUIRED_BIOME_TAGS:?}"
        );
        assert_eq!(
            shipped_biome_tag_bundle(),
            ShippedBiomeTagBundle::Absent
        );
        assert!(shipped_biome_tag_bundle().is_absent());
        assert!(shipped_biome_tag_bundle()
            .validate()
            .unwrap()
            .is_none());
        // Present-but-empty is not Absent: it fails closed
        // naming each of the 23 exactly once, so absence
        // cannot be faked by an empty shipped bundle.
        let message = ShippedBiomeTagBundle::Present(&BTreeMap::new())
            .validate()
            .unwrap_err()
            .to_string();
        for tag in REQUIRED_BIOME_TAGS {
            assert_eq!(
                message
                    .matches(&format!("{tag}: missing or unresolved"))
                    .count(),
                1,
                "{tag}: {message}"
            );
        }
        // Present with all 23 tag files but every file
        // empty is likewise not Absent and not a pass:
        // each tag fails exactly once as `: empty`
        // (never missing), so shipping placeholder files
        // cannot fake the inventory either.
        let empty_files: BTreeMap<String, String> = REQUIRED_BIOME_TAGS
            .iter()
            .map(|tag| {
                (
                    (*tag).to_string(),
                    r#"{"values":[]}"#.to_string(),
                )
            })
            .collect();
        assert_eq!(empty_files.len(), 23);
        let message = ShippedBiomeTagBundle::Present(&empty_files)
            .validate()
            .unwrap_err()
            .to_string();
        assert_eq!(message.matches(": empty").count(), 23, "{message}");
        assert!(
            !message.contains("missing or unresolved"),
            "{message}"
        );
        for tag in REQUIRED_BIOME_TAGS {
            assert_eq!(
                message.matches(&format!("{tag}: empty")).count(),
                1,
                "{tag}: {message}"
            );
        }
        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn inventory_consts_occurrences_and_every_subset_trap_fails() {
        // Pin the inventory itself, not only its set via
        // the arm/closure accounting: exact spellings in
        // exact order, each single-owner const equal to
        // its literal, so reordering, renaming or
        // respelling one const cannot hide behind the
        // accounted-set equality above.
        let expected: &[&str] = &[
            "minecraft:has_structure/buried_treasure",
            "minecraft:has_structure/desert_pyramid",
            "minecraft:has_structure/igloo",
            "minecraft:has_structure/jungle_temple",
            "minecraft:has_structure/mansion",
            "minecraft:has_structure/monument",
            "minecraft:has_structure/ocean_ruin_cold",
            "minecraft:has_structure/ocean_ruin_warm",
            "minecraft:has_structure/pillager_outpost",
            "minecraft:has_structure/shipwreck",
            "minecraft:has_structure/shipwreck_beached",
            "minecraft:has_structure/swamp_hut",
            "minecraft:has_structure/trail_ruins",
            "minecraft:has_structure/village_desert",
            "minecraft:has_structure/village_plains",
            "minecraft:has_structure/village_savanna",
            "minecraft:has_structure/village_snowy",
            "minecraft:has_structure/village_taiga",
            "minecraft:is_badlands",
            "minecraft:is_beach",
            "minecraft:is_deep_ocean",
            "minecraft:is_mountain",
            "minecraft:is_ocean",
        ];
        assert_eq!(REQUIRED_BIOME_TAGS, expected);
        for (constant, literal) in [
            (REQUIRED_TAG_HAS_STRUCTURE_BURIED_TREASURE, expected[0]),
            (REQUIRED_TAG_HAS_STRUCTURE_DESERT_PYRAMID, expected[1]),
            (REQUIRED_TAG_HAS_STRUCTURE_IGLOO, expected[2]),
            (REQUIRED_TAG_HAS_STRUCTURE_JUNGLE_TEMPLE, expected[3]),
            (REQUIRED_TAG_HAS_STRUCTURE_MANSION, expected[4]),
            (REQUIRED_TAG_HAS_STRUCTURE_MONUMENT, expected[5]),
            (REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_COLD, expected[6]),
            (REQUIRED_TAG_HAS_STRUCTURE_OCEAN_RUIN_WARM, expected[7]),
            (REQUIRED_TAG_HAS_STRUCTURE_PILLAGER_OUTPOST, expected[8]),
            (REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK, expected[9]),
            (REQUIRED_TAG_HAS_STRUCTURE_SHIPWRECK_BEACHED, expected[10]),
            (REQUIRED_TAG_HAS_STRUCTURE_SWAMP_HUT, expected[11]),
            (REQUIRED_TAG_HAS_STRUCTURE_TRAIL_RUINS, expected[12]),
            (REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_DESERT, expected[13]),
            (REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_PLAINS, expected[14]),
            (REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SAVANNA, expected[15]),
            (REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_SNOWY, expected[16]),
            (REQUIRED_TAG_HAS_STRUCTURE_VILLAGE_TAIGA, expected[17]),
            (REQUIRED_TAG_IS_BADLANDS, expected[18]),
            (REQUIRED_TAG_IS_BEACH, expected[19]),
            (REQUIRED_TAG_IS_DEEP_OCEAN, expected[20]),
            (REQUIRED_TAG_IS_MOUNTAIN, expected[21]),
            (REQUIRED_TAG_IS_OCEAN, expected[22]),
        ] {
            assert_eq!(constant, literal);
        }

        // Occurrence pin across all three tables
        // (inventory + arm tags + closure keys +
        // closure dependents = 23 + 20 + 3 + 6 = 52):
        // a tag duplicated into another arm/dependent
        // slot, or dropped from one, changes its count
        // even when the accounted set still matches.
        let mut occurrences: BTreeMap<&str, usize> = BTreeMap::new();
        for tag in REQUIRED_BIOME_TAGS {
            *occurrences.entry(*tag).or_insert(0) += 1;
        }
        for (_, _, tags) in PREDICATE_ARM_REQUIRED_TAGS {
            for tag in *tags {
                *occurrences.entry(*tag).or_insert(0) += 1;
            }
        }
        for (closure, dependents) in REQUIRED_TAG_CLOSURE_DEPENDENTS {
            *occurrences.entry(*closure).or_insert(0) += 1;
            for dependent in *dependents {
                *occurrences.entry(*dependent).or_insert(0) += 1;
            }
        }
        assert_eq!(occurrences.values().sum::<usize>(), 52);
        let expected_occurrences: BTreeMap<&str, usize> = [
            (expected[0], 3),
            (expected[1], 2),
            (expected[2], 2),
            (expected[3], 2),
            (expected[4], 2),
            (expected[5], 3),
            (expected[6], 2),
            (expected[7], 2),
            (expected[8], 2),
            (expected[9], 4),
            (expected[10], 3),
            (expected[11], 2),
            (expected[12], 2),
            (expected[13], 2),
            (expected[14], 2),
            (expected[15], 2),
            (expected[16], 2),
            (expected[17], 2),
            (expected[18], 2),
            (expected[19], 2),
            (expected[20], 2),
            (expected[21], 2),
            (expected[22], 3),
        ]
        .into_iter()
        .collect();
        assert_eq!(occurrences, expected_occurrences);

        // Subset trap, exhaustive over the inventory:
        // EVERY one-tag bundle passes the caller-list
        // form against its own subset yet fails both
        // full-inventory validation and the shipped
        // seam, blaming each other tag exactly once
        // and never the bound tag; and every 22-of-23
        // bundle likewise fails the seam blaming only
        // the omitted tag. No proper subset at either
        // extreme may be claimed complete.
        for bound in expected {
            let subset = BTreeMap::from([(
                (*bound).to_string(),
                r#"{"values":["minecraft:plains"]}"#.to_string(),
            )]);
            assert!(
                validate_bedrock_tag_bundle(&subset, &[*bound]).is_ok(),
                "{bound}"
            );
            for message in [
                validate_required_bedrock_tag_bundle(&subset)
                    .unwrap_err()
                    .to_string(),
                ShippedBiomeTagBundle::Present(&subset)
                    .validate()
                    .unwrap_err()
                    .to_string(),
            ] {
                assert_eq!(
                    message
                        .matches(&format!("{bound}: missing or unresolved"))
                        .count(),
                    0,
                    "{bound}: {message}"
                );
                for other in expected.iter().filter(|tag| *tag != bound) {
                    assert_eq!(
                        message
                            .matches(&format!("{other}: missing or unresolved"))
                            .count(),
                        1,
                        "{bound} bound, {other}: {message}"
                    );
                }
            }
            let almost: BTreeMap<String, String> = expected
                .iter()
                .filter(|tag| *tag != bound)
                .map(|tag| {
                    (
                        (*tag).to_string(),
                        r#"{"values":["minecraft:plains"]}"#.to_string(),
                    )
                })
                .collect();
            assert_eq!(almost.len(), 22);
            let message = ShippedBiomeTagBundle::Present(&almost)
                .validate()
                .unwrap_err()
                .to_string();
            assert_eq!(
                message
                    .matches(&format!("{bound}: missing or unresolved"))
                    .count(),
                1,
                "omitted {bound}: {message}"
            );
            for other in expected.iter().filter(|tag| *tag != bound) {
                assert_eq!(
                    message.matches(&format!("{other}:")).count(),
                    0,
                    "omitted {bound}, blamed {other}: {message}"
                );
            }
        }

        // Order index-by-index and strictly increasing
        // (the sorted order the BTreeMap occurrence keys
        // walk), not only as a whole slice.
        for (index, tag) in expected.iter().enumerate() {
            assert_eq!(REQUIRED_BIOME_TAGS[index], *tag);
            assert_eq!(occurrences.keys().nth(index), Some(tag));
        }
        assert!(expected.windows(2).all(|pair| pair[0] < pair[1]));

        // Occurrence decomposition by source: the 52
        // total and per-tag totals above would survive
        // moving a tag between sources (arm slot <->
        // dependent slot), so pin each source separately
        // (inventory 23 + arm tags 20 + closure keys 3 +
        // closure dependents 6 = 52; 5 distinct
        // dependents, shipwreck twice).
        let mut by_source: [BTreeMap<&str, usize>; 4] =
            Default::default();
        for tag in REQUIRED_BIOME_TAGS {
            *by_source[0].entry(*tag).or_insert(0) += 1;
        }
        for (_, _, tags) in PREDICATE_ARM_REQUIRED_TAGS {
            for tag in *tags {
                *by_source[1].entry(*tag).or_insert(0) += 1;
            }
        }
        for (closure, dependents) in REQUIRED_TAG_CLOSURE_DEPENDENTS {
            *by_source[2].entry(*closure).or_insert(0) += 1;
            for dependent in *dependents {
                *by_source[3].entry(*dependent).or_insert(0) += 1;
            }
        }
        assert_eq!(
            by_source
                .iter()
                .map(|source| source.values().sum::<usize>())
                .collect::<Vec<_>>(),
            [23, 20, 3, 6]
        );
        assert_eq!(
            by_source
                .iter()
                .map(|source| source.len())
                .collect::<Vec<_>>(),
            [23, 20, 3, 5]
        );
        for (index, tag) in expected.iter().enumerate() {
            // Closure-only tags (19 is_beach, 20
            // is_deep_ocean, 22 is_ocean) are keys, not
            // arm tags; dependents are buried_treasure,
            // monument, shipwreck (twice),
            // shipwreck_beached and is_ocean.
            let arm = usize::from(!matches!(index, 19 | 20 | 22));
            let dependent = match index {
                9 => 2,
                0 | 5 | 10 | 22 => 1,
                _ => 0,
            };
            let counts = [0, 1, 2, 3].map(|source| {
                by_source[source].get(tag).copied().unwrap_or(0)
            });
            assert_eq!(counts, [1, arm, 1 - arm, dependent], "{tag}");
            assert_eq!(
                expected_occurrences.get(tag).copied(),
                Some(counts.iter().sum::<usize>()),
                "{tag}"
            );
        }

        // Every proper-subset size, not only 1 and 22:
        // each prefix bundle of k < 23 tags fails both
        // full-inventory forms blaming exactly the 23-k
        // omitted tags once each (total blame pinned, so
        // no extra or bogus blame, and no `: empty`
        // blame for a merely omitted tag), while the
        // full 23-tag bundle passes both forms, proving
        // the failures are the omissions alone.
        for size in 0..=expected.len() {
            let bundle: BTreeMap<String, String> = expected[..size]
                .iter()
                .map(|tag| {
                    (
                        (*tag).to_string(),
                        r#"{"values":["minecraft:plains"]}"#.to_string(),
                    )
                })
                .collect();
            assert_eq!(bundle.len(), size);
            if size == expected.len() {
                assert!(
                    validate_required_bedrock_tag_bundle(&bundle).is_ok()
                );
                assert!(ShippedBiomeTagBundle::Present(&bundle)
                    .validate()
                    .unwrap()
                    .is_some());
                continue;
            }
            for message in [
                validate_required_bedrock_tag_bundle(&bundle)
                    .unwrap_err()
                    .to_string(),
                ShippedBiomeTagBundle::Present(&bundle)
                    .validate()
                    .unwrap_err()
                    .to_string(),
            ] {
                assert_eq!(
                    message.matches(": missing or unresolved").count(),
                    expected.len() - size,
                    "size {size}: {message}"
                );
                assert!(
                    !message.contains(": empty"),
                    "size {size}: {message}"
                );
                for (index, tag) in expected.iter().enumerate() {
                    assert_eq!(
                        message
                            .matches(&format!("{tag}: missing or unresolved"))
                            .count(),
                        usize::from(index >= size),
                        "size {size} {tag}: {message}"
                    );
                }
            }
        }
        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }
}

/// Canonical form of one required tag name, or `None` if it
/// is not a plain identifier. Bare and empty-namespace names
/// take `minecraft:` (as in [`canonical_name`] and the
/// vendored identifier rules, so `:is_mountain` names the
/// same tag as `is_mountain` everywhere in this file);
/// everything else must already be canonical: lowercase
/// `[a-z0-9_.-]` namespace (never exactly `..`, the one
/// namespace the vendored `Identifier` refuses despite the
/// charset), `[a-z0-9_./-]` path, no empty
/// path segment, no leading `#`, quote, whitespace or other
/// punctuation. This is the gate that keeps a required-tag
/// string from being interpolated into holder-set JSON as
/// anything but the tag it names (pass 6).
fn canonical_required_tag(tag: &str) -> Option<String> {
    // Charset/namespace rules are `Identifier`'s alone; only the
    // path-segment constraint (no empty, `.` or `..` segment) is local.
    let id = horizon_core::identifier::Identifier::try_parse(tag)?;
    id.path()
        .split('/')
        .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
        .then(|| id.to_string())
}

/// Build the one shared Bedrock predicate from a shipped tag
/// bundle, refusing an incomplete one: every tag in
/// `required_tags` (bare/empty-namespace names canonicalise) must resolve to
/// a non-empty Bedrock set. All failures are listed in one
/// error, under canonical tag names, so the data lane sees
/// the whole gap at construction instead of one
/// `unknown biome tag` per chunk. An empty bundle — today's
/// in-tree state — therefore always fails here; that is the
/// blocker, made executable. The required list itself is
/// validated first (pass 6): empty, duplicate-canonical and
/// non-identifier entries are errors, so no caller can
/// validate a bundle against nothing, pad the list, or
/// smuggle a different holder set in as a "tag name".
/// Strictness of [`BiomePredicate::from_bedrock_tag_json`]
/// (malformed files, unresolved required entries) applies
/// next, unchanged. Membership correctness (is this really
/// vanilla's `is_mountain`?) is not provable here and is
/// not claimed.
pub(crate) fn validate_bedrock_tag_bundle(
    tag_files: &BTreeMap<String, String>,
    required_tags: &[&str],
) -> Result<BiomePredicate, DecodeError> {
    validate_bedrock_tag_bundle_with_extra(tag_files, required_tags, &[])
}

/// [`validate_bedrock_tag_bundle`] plus extra Bedrock
/// id<->name pairs (variant ids the overworld table omits).
/// Production-called by the shipped-bundle gates below.
pub(crate) fn validate_bedrock_tag_bundle_with_extra(
    tag_files: &BTreeMap<String, String>,
    required_tags: &[&str],
    extra: &[(i32, &str)],
) -> Result<BiomePredicate, DecodeError> {
    if required_tags.is_empty() {
        return Err(DecodeError::Registry(
            "biome tag bundle incomplete: no required tags specified".to_string(),
        ));
    }
    let mut required = Vec::with_capacity(required_tags.len());
    let mut seen = BTreeSet::new();
    let mut rejected = Vec::new();
    // One blame per defect, first-occurrence order (as in
    // `expand_tag_json`): the same invalid name repeated, or
    // a third spelling of an already-duplicated tag, is one
    // gap to fix, not one error entry per occurrence.
    let mut reject = |blame: String| {
        if !rejected.contains(&blame) {
            rejected.push(blame);
        }
    };
    for tag in required_tags {
        match canonical_required_tag(tag) {
            Some(canonical) if seen.insert(canonical.clone()) => required.push(canonical),
            Some(canonical) => reject(format!("{canonical}: duplicate required tag")),
            None => reject(format!("{tag:?}: invalid required tag name")),
        }
    }
    if !rejected.is_empty() {
        return Err(DecodeError::Registry(format!(
            "biome tag bundle incomplete: {}",
            rejected.join(", ")
        )));
    }
    let predicate =
        BiomePredicate::from_bedrock_tag_json_with_extra(extra, tag_files)?;
    let mut failures = Vec::new();
    for tag in &required {
        // `tag` passed canonical_required_tag, so this
        // interpolation can only ever name that one tag.
        let holder = format!(r##""#{tag}""##);
        match predicate.bedrock_set(&holder) {
            Ok(set) if !set.is_empty() => {}
            Ok(_) => failures.push(format!("{tag}: empty")),
            Err(_) => failures.push(format!("{tag}: missing or unresolved")),
        }
    }
    if !failures.is_empty() {
        return Err(DecodeError::Registry(format!(
            "biome tag bundle incomplete: {}",
            failures.join(", ")
        )));
    }
    Ok(predicate)
}

/// Full-inventory validation entry: consults the
/// single-owner [`REQUIRED_BIOME_TAGS`] const itself
/// (23 = 20 direct arm tags + 3 closure-only tags, see
/// [`PREDICATE_ARM_REQUIRED_TAGS`] /
/// [`REQUIRED_TAG_CLOSURE_DEPENDENTS`]), so a caller
/// cannot shrink the required list to a subset that
/// happens to pass and claim a complete bundle.
/// [`validate_bedrock_tag_bundle`] remains the
/// caller-list form for fixtures/partial checks; only
/// this entry proves every required tag is bound
/// non-empty AND that the closure table holds in the
/// bundle itself: each dependent in
/// [`REQUIRED_TAG_CLOSURE_DEPENDENTS`] must expand to a
/// superset of its closure tag, so a bundle binding all
/// 23 tags while a dependent silently dropped its nested
/// `#minecraft:is_...` entry (or narrowed it with
/// `remove`) fails here instead of passing with the
/// closure tag bound but unused. The closure check runs
/// only after the missing/empty gate, so missing/empty
/// blame stays exact and sole. Still no shipped bundle
/// and no production caller: this flips no contract leg
/// and `CURRENT.is_live()` stays false.
pub(crate) fn validate_required_bedrock_tag_bundle(
    tag_files: &BTreeMap<String, String>,
) -> Result<BiomePredicate, DecodeError> {
    let predicate =
        validate_bedrock_tag_bundle(tag_files, REQUIRED_BIOME_TAGS)?;
    // Every required tag just resolved non-empty, so these
    // resolves cannot fail on a bound tag; propagate
    // rather than unwrap regardless.
    let mut failures = Vec::new();
    for (closure, dependents) in REQUIRED_TAG_CLOSURE_DEPENDENTS {
        let closure_set = predicate
            .resolve_bedrock_ids(&format!(r##""#{closure}""##))?;
        for dependent in *dependents {
            let dependent_set = predicate
                .resolve_bedrock_ids(&format!(r##""#{dependent}""##))?;
            if !closure_set.is_subset(&dependent_set) {
                failures.push(format!(
                    "closure {closure} not included by {dependent}"
                ));
            }
        }
    }
    if !failures.is_empty() {
        return Err(DecodeError::Registry(format!(
            "biome tag bundle incomplete: {}",
            failures.join(", ")
        )));
    }
    Ok(predicate)
}

/// Typed shipped-bundle seam for the production caller
/// path, replacing a bare `Option<&BTreeMap<..>>` (whose
/// `None` today is indistinguishable in type from any
/// other absent map, and whose `Some` invites validating
/// against a caller-shrunk required list). Two states
/// only, and they are not interchangeable:
/// [`Self::Absent`] = no bundle ships, production stays
/// in explicit-list mode; [`Self::Present`] = a bundle
/// claims to ship and must prove the full
/// [`REQUIRED_BIOME_TAGS`] inventory. There is no
/// required-list parameter anywhere on this seam, so the
/// subset trap (one bound tag passing a one-tag check
/// and being claimed complete) is unrepresentable
/// through it, not merely discouraged. Production-called
/// from `src/worldgen.rs::decoration_plan_state` via
/// [`shipped_biome_tag_bundle`]; today that yields
/// [`Self::Absent`], so no contract leg flips and
/// `CURRENT.is_live()` stays false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Present never constructed until a bundle ships
pub(crate) enum ShippedBiomeTagBundle<'a> {
    /// No `tags/worldgen/biome/` bundle ships in tree.
    Absent,
    /// A shipped bundle: tag name -> tag-file JSON, the
    /// shape [`validate_required_bedrock_tag_bundle`]
    /// consumes. Present-but-empty is this variant, not
    /// [`Self::Absent`], and fails validation.
    Present(&'a BTreeMap<String, String>),
}

impl<'a> ShippedBiomeTagBundle<'a> {
    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }

    /// Fail-closed production gate: absent yields
    /// `Ok(None)` (explicit-list mode, no predicate
    /// retained, nothing claimed live); present yields
    /// the one shared predicate only if every required
    /// tag binds non-empty, else `Err` naming each
    /// missing/empty tag -- the caller must fail closed
    /// on it, never fall back to partial tags. A subset
    /// bundle therefore errors here even though the
    /// caller-list form
    /// ([`validate_bedrock_tag_bundle`]) would pass it
    /// against its own subset; that contrast is pinned
    /// in `shipped_seam_typed_fail_closed_subset_trap`.
    pub(crate) fn validate(
        self,
    ) -> Result<Option<BiomePredicate>, DecodeError> {
        match self {
            Self::Absent => Ok(None),
            Self::Present(tag_files) => {
                validate_required_bedrock_tag_bundle(tag_files)
                    .map(Some)
            }
        }
    }
}

/// The shipped biome-tag bundle today: [`Absent`] --
/// no tag data exists in tree, so nothing here may
/// invent membership. The data lane changes this one
/// return (to `Present(&SHIPPED_TAG_FILES)` or a loaded
/// equivalent) in the same change that ships real tag
/// data and flips the contract legs; validation then
/// gates it fail-closed via
/// [`ShippedBiomeTagBundle::validate`].
///
/// [`Absent`]: ShippedBiomeTagBundle::Absent
pub(crate) const fn shipped_biome_tag_bundle(
) -> ShippedBiomeTagBundle<'static> {
    ShippedBiomeTagBundle::Absent
}

#[cfg(all(test, feature = "g1-tests"))]
mod required_tag_validation_tests {
    use super::*;

    fn complete_fixture() -> BTreeMap<String, String> {
        // Shape fixture only, not shipped/vanilla membership.
        REQUIRED_BIOME_TAGS
            .iter()
            .map(|tag| {
                (
                    (*tag).to_string(),
                    r#"{"values":["minecraft:plains"]}"#.to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn full_inventory_validation_consults_every_required_tag() {
        // Accounting: 23 = 20 direct + 3 closure-only,
        // disjoint, no orphan, each exactly once.
        let inventory: BTreeSet<&str> = REQUIRED_BIOME_TAGS.iter().copied().collect();
        assert_eq!(REQUIRED_BIOME_TAGS.len(), 23);
        assert_eq!(inventory.len(), 23);
        let direct: Vec<&str> = PREDICATE_ARM_REQUIRED_TAGS
            .iter()
            .flat_map(|(_, _, tags)| tags.iter().copied())
            .collect();
        assert_eq!(direct.len(), 20);
        let closure: Vec<&str> = REQUIRED_TAG_CLOSURE_DEPENDENTS
            .iter()
            .map(|(tag, _)| *tag)
            .collect();
        assert_eq!(closure.len(), 3);
        let accounted: BTreeSet<&str> =
            direct.iter().chain(closure.iter()).copied().collect();
        assert_eq!(accounted.len(), 23, "direct/closure overlap or duplicate");
        assert_eq!(accounted, inventory, "orphan required tag");

        // Complete fixture passes through the const-consulting
        // entry and every required tag resolves non-empty.
        let predicate =
            validate_required_bedrock_tag_bundle(&complete_fixture()).unwrap();
        for tag in REQUIRED_BIOME_TAGS {
            let set = predicate.bedrock_set(&format!(r##""#{tag}""##)).unwrap();
            assert!(set.contains(1), "{tag}");
        }

        // Empty bundle: identical blame to passing the const
        // explicitly, naming each of the 23 exactly once.
        let message = validate_required_bedrock_tag_bundle(&BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert_eq!(
            message,
            validate_bedrock_tag_bundle(&BTreeMap::new(), REQUIRED_BIOME_TAGS)
                .unwrap_err()
                .to_string()
        );
        for tag in REQUIRED_BIOME_TAGS {
            assert_eq!(
                message.matches(&format!("{tag}: missing or unresolved")).count(),
                1,
                "{tag}: {message}"
            );
        }

        // Exhaustive per-tag gate: dropping or emptying any
        // single required tag fails blaming only that tag.
        for omitted in REQUIRED_BIOME_TAGS {
            let mut dropped = complete_fixture();
            dropped.remove(*omitted);
            let message = validate_required_bedrock_tag_bundle(&dropped)
                .unwrap_err()
                .to_string();
            assert!(
                message.contains(&format!("{omitted}: missing or unresolved")),
                "{message}"
            );
            let mut emptied = complete_fixture();
            emptied.insert((*omitted).to_string(), r#"{"values":[]}"#.to_string());
            let empty_message = validate_required_bedrock_tag_bundle(&emptied)
                .unwrap_err()
                .to_string();
            assert!(
                empty_message.contains(&format!("{omitted}: empty")),
                "{empty_message}"
            );
            for other in REQUIRED_BIOME_TAGS.iter().filter(|tag| *tag != omitted) {
                assert!(!message.contains(&format!("{other}:")), "{message}");
                assert!(
                    !empty_message.contains(&format!("{other}:")),
                    "{empty_message}"
                );
            }
        }

        // Subset trap: one bound tag passes the caller-list
        // form but not full-inventory validation.
        let subset = BTreeMap::from([(
            "minecraft:is_badlands".to_string(),
            r#"{"values":["minecraft:plains"]}"#.to_string(),
        )]);
        assert!(
            validate_bedrock_tag_bundle(&subset, &["minecraft:is_badlands"]).is_ok()
        );
        let message = validate_required_bedrock_tag_bundle(&subset)
            .unwrap_err()
            .to_string();
        assert!(!message.contains("minecraft:is_badlands:"), "{message}");
        for tag in REQUIRED_BIOME_TAGS
            .iter()
            .filter(|tag| **tag != "minecraft:is_badlands")
        {
            assert!(message.contains(&format!("{tag}:")), "{message}");
        }

        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn closure_not_included_by_dependent_fails_full_validation_exactly() {
        // Gap: the closure table was pinned as literals and
        // the fixture dependents really nest, but full
        // validation never consulted the table -- a bundle
        // binding all 23 tags non-empty with dependents
        // that dropped the nested closure entry passed as
        // complete. Baseline plains-for-every-tag passes
        // (equal sets are subsets); moving one closure tag
        // to a biome its dependents lack must fail blaming
        // exactly that closure's table dependents, in table
        // order, nothing else. The three scenarios cover
        // all six closure->dependent pairs.
        assert!(validate_required_bedrock_tag_bundle(&complete_fixture()).is_ok());
        for (closure, value, expected) in [
            (
                "minecraft:is_beach",
                r#"{"values":["minecraft:beach"]}"#,
                "biome tag bundle incomplete: \
                 closure minecraft:is_beach not included by \
                 minecraft:has_structure/buried_treasure, \
                 closure minecraft:is_beach not included by \
                 minecraft:has_structure/shipwreck, \
                 closure minecraft:is_beach not included by \
                 minecraft:has_structure/shipwreck_beached",
            ),
            (
                "minecraft:is_deep_ocean",
                r#"{"values":["minecraft:deep_ocean"]}"#,
                "biome tag bundle incomplete: \
                 closure minecraft:is_deep_ocean not included by \
                 minecraft:has_structure/monument, \
                 closure minecraft:is_deep_ocean not included by \
                 minecraft:is_ocean",
            ),
            (
                // is_ocean moving also strands is_deep_ocean
                // (plains) outside it: both blames, table order.
                "minecraft:is_ocean",
                r#"{"values":["minecraft:ocean"]}"#,
                "biome tag bundle incomplete: \
                 closure minecraft:is_deep_ocean not included by \
                 minecraft:is_ocean, \
                 closure minecraft:is_ocean not included by \
                 minecraft:has_structure/shipwreck",
            ),
        ] {
            let mut bundle = complete_fixture();
            bundle.insert(closure.to_string(), value.to_string());
            let message = validate_required_bedrock_tag_bundle(&bundle)
                .unwrap_err()
                .to_string();
            assert_eq!(message, expected, "{closure}");
            // Caller-list form stays a partial check: the
            // same bundle passes against the closure tag
            // alone, so only the full entry claims closure.
            assert!(
                validate_bedrock_tag_bundle(&bundle, &[closure]).is_ok(),
                "{closure}"
            );
        }

        // A dependent narrowing its closure with `remove`
        // is the same defect through nesting, not a pass:
        // buried_treasure nests is_beach then removes one
        // member, so it no longer contains the closure.
        let mut bundle = complete_fixture();
        bundle.insert(
            "minecraft:is_beach".to_string(),
            r#"{"values":["minecraft:beach","minecraft:snowy_beach"]}"#
                .to_string(),
        );
        // shipwreck also owes is_ocean (plains here), so it
        // carries plains beside the beach nesting; only
        // buried_treasure's remove is the defect.
        bundle.insert(
            "minecraft:has_structure/shipwreck".to_string(),
            r##"{"values":["#minecraft:is_beach","minecraft:plains"]}"##
                .to_string(),
        );
        bundle.insert(
            "minecraft:has_structure/shipwreck_beached".to_string(),
            r##"{"values":["#minecraft:is_beach"]}"##.to_string(),
        );
        bundle.insert(
            "minecraft:has_structure/buried_treasure".to_string(),
            r##"{"values":["#minecraft:is_beach"],"remove":["minecraft:snowy_beach"]}"##
                .to_string(),
        );
        assert_eq!(
            validate_required_bedrock_tag_bundle(&bundle)
                .unwrap_err()
                .to_string(),
            "biome tag bundle incomplete: \
             closure minecraft:is_beach not included by \
             minecraft:has_structure/buried_treasure"
        );

        // Genuinely nesting dependents pass: every closure
        // reference present, expanded supersets hold.
        let mut bundle = complete_fixture();
        for (tag, value) in [
            (
                "minecraft:is_beach",
                r#"{"values":["minecraft:beach","minecraft:snowy_beach"]}"#,
            ),
            (
                "minecraft:is_deep_ocean",
                r#"{"values":["minecraft:deep_ocean"]}"#,
            ),
            (
                "minecraft:is_ocean",
                r##"{"values":["#minecraft:is_deep_ocean","minecraft:ocean"]}"##,
            ),
            (
                "minecraft:has_structure/buried_treasure",
                r##"{"values":["#minecraft:is_beach"]}"##,
            ),
            (
                "minecraft:has_structure/shipwreck_beached",
                r##"{"values":["#minecraft:is_beach"]}"##,
            ),
            (
                "minecraft:has_structure/shipwreck",
                r##"{"values":["#minecraft:is_beach","#minecraft:is_ocean"]}"##,
            ),
            (
                "minecraft:has_structure/monument",
                r##"{"values":["#minecraft:is_deep_ocean"]}"##,
            ),
        ] {
            bundle.insert(tag.to_string(), value.to_string());
        }
        assert!(validate_required_bedrock_tag_bundle(&bundle).is_ok());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn closure_partial_overlap_blames_all_dependents_in_table_order() {
        // Superset means the WHOLE closure set, not any
        // overlap: every dependent below shares exactly one
        // member with its closure tag and lacks the other,
        // so all six closure->dependent pairs fail at once.
        // Blame must name all six, exactly once each, in
        // REQUIRED_TAG_CLOSURE_DEPENDENTS table order
        // (beach x3, deep_ocean x2, ocean x1) -- not bundle
        // (BTreeMap) order, which would interleave them
        // differently, and not first-failure-only.
        let mut bundle = complete_fixture();
        for (tag, value) in [
            // Closures: two members each.
            (
                "minecraft:is_beach",
                r#"{"values":["minecraft:beach","minecraft:snowy_beach"]}"#,
            ),
            (
                "minecraft:is_deep_ocean",
                r#"{"values":["minecraft:deep_ocean","minecraft:deep_lukewarm_ocean"]}"#,
            ),
            // is_ocean is both a dependent of is_deep_ocean
            // (holds deep_ocean, lacks deep_lukewarm_ocean)
            // and a closure for shipwreck (its set is
            // {deep_ocean, ocean}).
            (
                "minecraft:is_ocean",
                r#"{"values":["minecraft:deep_ocean","minecraft:ocean"]}"#,
            ),
            // Dependents: partial overlap only, one member
            // of each closure they owe. Shipwreck owes both
            // is_beach and is_ocean and is partial on both.
            (
                "minecraft:has_structure/buried_treasure",
                r#"{"values":["minecraft:beach"]}"#,
            ),
            (
                "minecraft:has_structure/shipwreck",
                r#"{"values":["minecraft:beach","minecraft:ocean"]}"#,
            ),
            (
                "minecraft:has_structure/shipwreck_beached",
                r#"{"values":["minecraft:snowy_beach"]}"#,
            ),
            (
                "minecraft:has_structure/monument",
                r#"{"values":["minecraft:deep_lukewarm_ocean"]}"#,
            ),
        ] {
            bundle.insert(tag.to_string(), value.to_string());
        }
        assert_eq!(
            validate_required_bedrock_tag_bundle(&bundle)
                .unwrap_err()
                .to_string(),
            "biome tag bundle incomplete: \
             closure minecraft:is_beach not included by \
             minecraft:has_structure/buried_treasure, \
             closure minecraft:is_beach not included by \
             minecraft:has_structure/shipwreck, \
             closure minecraft:is_beach not included by \
             minecraft:has_structure/shipwreck_beached, \
             closure minecraft:is_deep_ocean not included by \
             minecraft:has_structure/monument, \
             closure minecraft:is_deep_ocean not included by \
             minecraft:is_ocean, \
             closure minecraft:is_ocean not included by \
             minecraft:has_structure/shipwreck"
        );
        // Completing every dependent to a true superset of
        // its closure (extra members allowed) passes, so
        // the failures above are the missing members, not
        // the fixture shape.
        for (tag, value) in [
            (
                "minecraft:is_ocean",
                r##"{"values":["#minecraft:is_deep_ocean","minecraft:ocean"]}"##,
            ),
            (
                "minecraft:has_structure/buried_treasure",
                r##"{"values":["#minecraft:is_beach","minecraft:plains"]}"##,
            ),
            (
                "minecraft:has_structure/shipwreck",
                r##"{"values":["#minecraft:is_beach","#minecraft:is_ocean"]}"##,
            ),
            (
                "minecraft:has_structure/shipwreck_beached",
                r##"{"values":["#minecraft:is_beach"]}"##,
            ),
            (
                "minecraft:has_structure/monument",
                r##"{"values":["#minecraft:is_deep_ocean"]}"##,
            ),
        ] {
            bundle.insert(tag.to_string(), value.to_string());
        }
        assert!(validate_required_bedrock_tag_bundle(&bundle).is_ok());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn shipped_seam_typed_fail_closed_subset_trap() {
        // Today: typed absent, not a bare None, and absent
        // validates to no predicate (explicit-list mode)
        // without claiming shipped/live.
        assert_eq!(
            shipped_biome_tag_bundle(),
            ShippedBiomeTagBundle::Absent
        );
        assert!(shipped_biome_tag_bundle().is_absent());
        assert!(shipped_biome_tag_bundle()
            .validate()
            .unwrap()
            .is_none());
        // Subset trap through the seam: one bound tag
        // passes the caller-list form against its own
        // subset, but the seam takes no required list, so
        // Present(subset) fails closed naming the other
        // 22 required tags and not the bound one.
        let subset = BTreeMap::from([(
            "minecraft:is_badlands".to_string(),
            r#"{"values":["minecraft:plains"]}"#.to_string(),
        )]);
        assert!(
            validate_bedrock_tag_bundle(&subset, &["minecraft:is_badlands"])
                .is_ok()
        );
        let message = ShippedBiomeTagBundle::Present(&subset)
            .validate()
            .unwrap_err()
            .to_string();
        assert!(!message.contains("minecraft:is_badlands:"), "{message}");
        for tag in REQUIRED_BIOME_TAGS
            .iter()
            .filter(|tag| **tag != "minecraft:is_badlands")
        {
            assert!(
                message.contains(&format!("{tag}: missing or unresolved")),
                "{tag}: {message}"
            );
        }

        // Present-but-empty is not absent: it fails closed
        // naming every required tag.
        let message = ShippedBiomeTagBundle::Present(&BTreeMap::new())
            .validate()
            .unwrap_err()
            .to_string();
        for tag in REQUIRED_BIOME_TAGS {
            assert!(
                message.contains(&format!("{tag}: missing or unresolved")),
                "{tag}: {message}"
            );
        }

        // Complete fixture (shape only, not vanilla
        // membership) yields the retained shared predicate;
        // validation alone flips no contract leg.
        let complete = complete_fixture();
        let predicate = ShippedBiomeTagBundle::Present(&complete)
            .validate()
            .unwrap()
            .expect("complete bundle yields predicate");
        assert!(predicate
            .contains_bedrock(r##""#minecraft:is_ocean""##, 1)
            .unwrap());
        assert!(!predicate
            .contains_bedrock(r##""#minecraft:is_ocean""##, 2)
            .unwrap());
        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.shared_predicate_built());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn placeholder_tag_shapes_fail_as_empty_never_pass() {
        // Only `{"values":[]}` was pinned as a placeholder
        // file. Every other stub shape that expands to no
        // membership -- replace / no-replace empty values,
        // remove-only, entry-remove-only, add-then-remove,
        // and optional-only entries naming absent biomes
        // or tags (vanilla optional semantics contribute
        // nothing) -- must fail full validation blaming
        // every required tag exactly once as `: empty`:
        // never pass, and never be misblamed missing /
        // unresolved or as a closure defect.
        for shape in [
            r#"{"values":[]}"#,
            r#"{"replace":true,"values":[]}"#,
            r#"{"replace":false,"values":[]}"#,
            r#"{"values":[],"remove":["minecraft:plains"]}"#,
            r#"{"values":[{"id":"minecraft:plains","remove":true}]}"#,
            r#"{"values":["minecraft:plains"],"remove":["minecraft:plains"]}"#,
            r#"{"values":[{"id":"minecraft:absent_placeholder","required":false}]}"#,
            r##"{"values":[{"id":"#minecraft:absent_placeholder","required":false}]}"##,
            r#"{"values":[],"comment":"placeholder"}"#,
        ] {
            let bundle: BTreeMap<String, String> =
                REQUIRED_BIOME_TAGS
                    .iter()
                    .map(|tag| {
                        ((*tag).to_string(), shape.to_string())
                    })
                    .collect();
            assert_eq!(bundle.len(), 23, "{shape}");
            let message =
                validate_required_bedrock_tag_bundle(&bundle)
                    .unwrap_err()
                    .to_string();
            assert_eq!(
                message.matches(": empty").count(),
                23,
                "{shape}: {message}"
            );
            assert!(
                !message.contains("missing or unresolved"),
                "{shape}: {message}"
            );
            assert!(
                !message.contains("closure"),
                "{shape}: {message}"
            );
            for tag in REQUIRED_BIOME_TAGS {
                assert_eq!(
                    message
                        .matches(&format!("{tag}: empty"))
                        .count(),
                    1,
                    "{shape} {tag}: {message}"
                );
            }
        }
        // Shapes that are not tag files at all are the
        // other placeholder stub: no `values` (or a null
        // or blank file) fails construction outright, so
        // it cannot pass either -- and is not dressed up
        // as the `: empty` verdict above.
        for shape in [
            r#"{}"#,
            r#"{"replace":true}"#,
            r#"{"values":null}"#,
            "",
        ] {
            let bundle: BTreeMap<String, String> =
                REQUIRED_BIOME_TAGS
                    .iter()
                    .map(|tag| {
                        ((*tag).to_string(), shape.to_string())
                    })
                    .collect();
            assert_eq!(bundle.len(), 23, "{shape:?}");
            let message =
                validate_required_bedrock_tag_bundle(&bundle)
                    .unwrap_err()
                    .to_string();
            assert!(
                !message.contains(": empty"),
                "{shape:?}: {message}"
            );
            assert!(
                !message.contains("missing or unresolved"),
                "{shape:?}: {message}"
            );
        }
        assert!(!BiomeTagBlockerContract::CURRENT.tag_data_shipped());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod validate_rejected_blame_tests {
    use super::*;

    #[test]
    fn repeated_required_defects_are_blamed_once_in_input_order() {
        // Regression: each occurrence pushed its own blame, so
        // a repeated invalid name and a third spelling of a
        // duplicated tag each repeated their error entry.
        let message = validate_bedrock_tag_bundle(
            &BTreeMap::new(),
            &[
                "#minecraft:is_ocean",
                "#minecraft:is_ocean",
                "is_mountain",
                ":is_mountain",
                "minecraft:is_mountain",
            ],
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: \
             \"#minecraft:is_ocean\": invalid required tag name, \
             minecraft:is_mountain: duplicate required tag",
            "{message}"
        );
    }
}

/// The legs that must all land before anyone may claim biome
/// predicates are six-rule complete. Owners: `tag_data_shipped` = data
/// lane; `shared_predicate_built` + both call-site legs +
/// `local_duplicates_deleted` = integrator (header wiring
/// steps 2-4); `phone_verified` = EXBY's phone test.
/// Fields are private (pass 6): outside this file the only
/// contract anyone can hold is [`Self::CURRENT`] (or
/// `default()`, all unlanded), read through the getters —
/// an all-true contract cannot be forged by a caller to
/// make `is_live()` say yes. Landing a leg means editing
/// `CURRENT` here, in the same change as the pin test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BiomeTagBlockerContract {
    /// Mounted in the build (`src/lib.rs` + `src/live48/mod.rs:36`).
    mounted: bool,
    /// Mountain ore gate answers through this file in
    /// production (explicit ids via
    /// [`explicit_ore_gate_allows_at`] per candidate
    /// position in the `src/worldgen.rs` ore loop; the
    /// local `mountain_ore_biomes` list is
    /// deleted). Production-called only: it needs no tag
    /// data and proves no tag membership — in particular
    /// it is NOT `#minecraft:is_mountain`.
    mountain_explicit_gate_live: bool,
    /// Both ore gates (mountains + badlands) answer through
    /// [`explicit_ore_gate_allows_at`] per candidate
    /// position in production (`src/worldgen.rs` ore loop,
    /// Y-aware sampler; centre-only + local checks deleted).
    explicit_ore_gates_live: bool,
    /// `structure_predicate` delegates (position +
    /// sampler) to [`explicit_structure_predicate_at`] in
    /// production (`src/structures.rs`; local biome match
    /// deleted), answering via
    /// [`explicit_structure_predicate`].
    explicit_structure_predicate_live: bool,
    /// Real vanilla biome tag data ships/loads in tree; today
    /// no `tags/worldgen/biome/` bundle exists to bind.
    tag_data_shipped: bool,
    /// One shared predicate built once at generator
    /// construction via [`validate_bedrock_tag_bundle`].
    shared_predicate_built: bool,
    /// TAG leg: `structure_predicate` biome arms answer
    /// from pre-resolved vanilla tag sets (the explicit-id
    /// delegate already answers today; height stays exact).
    structure_call_sites: bool,
    /// TAG leg: ore `badlands`/`mountains` gates answer
    /// from the pre-resolved `#minecraft:is_badlands` /
    /// `is_mountain` sets (explicit sets answer today).
    ore_gate_call_sites: bool,
    /// TAG leg: explicit lists deleted once both tag call
    /// sites land (the explicit-era local duplicates —
    /// structure match, ore checks, `BADLAND_BIOMES` — are
    /// already deleted; this leg stays false until then).
    local_duplicates_deleted: bool,
    /// EXBY's phone test passed on a build carrying the above.
    phone_verified: bool,
}
impl BiomeTagBlockerContract {
    /// Current snapshot (grep proof in header): mounted +
    /// mountain gate + both explicit ore gates + explicit
    /// structure predicate + all 9/9 explicit worldgen sets
    /// production-called (source-pinned in tests); tags unlanded, so
    /// `is_live() == false` (no contract leg for worldgen
    /// sets — explicit wiring alone flips nothing).
    /// Flip a leg only in the change that lands it, updating
    /// the pin test in the same change.
    pub(crate) const CURRENT: Self = Self {
        mounted: true,
        mountain_explicit_gate_live: true,
        explicit_ore_gates_live: true,
        explicit_structure_predicate_live: true,
        tag_data_shipped: false,
        shared_predicate_built: false,
        structure_call_sites: false,
        ore_gate_call_sites: false,
        local_duplicates_deleted: false,
        phone_verified: false,
    };

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn mounted(&self) -> bool {
        self.mounted
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn mountain_explicit_gate_live(&self) -> bool {
        self.mountain_explicit_gate_live
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn explicit_ore_gates_live(&self) -> bool {
        self.explicit_ore_gates_live
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn explicit_structure_predicate_live(&self) -> bool {
        self.explicit_structure_predicate_live
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn tag_data_shipped(&self) -> bool {
        self.tag_data_shipped
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn shared_predicate_built(&self) -> bool {
        self.shared_predicate_built
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn structure_call_sites(&self) -> bool {
        self.structure_call_sites
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn ore_gate_call_sites(&self) -> bool {
        self.ore_gate_call_sites
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn local_duplicates_deleted(&self) -> bool {
        self.local_duplicates_deleted
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn phone_verified(&self) -> bool {
        self.phone_verified
    }

    /// Live means every leg landed AND no leg claims to
    /// have landed before its prerequisites (pass 6).
    pub(crate) fn is_live(&self) -> bool {
        self.missing().is_empty() && self.violations().is_empty()
    }

    /// Legs claimed out of wiring order, as
    /// `<leg>_without_<prerequisite>`: tag data needs the
    /// mount, the shared predicate needs tag data, each
    /// call site needs the shared predicate, deleting the
    /// local duplicates needs BOTH call sites switched, and
    /// a phone pass needs the duplicates gone (hence, in
    /// order, everything before it). A non-empty list means
    /// the claimed state cannot be the real one — e.g. a
    /// phone pass on a build with no tag data proves
    /// nothing about biome predicates, whatever it proved
    /// about that build.
    pub(crate) fn violations(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.mountain_explicit_gate_live && !self.mounted {
            out.push("mountain_explicit_gate_live_without_mounted");
        }
        if self.explicit_ore_gates_live && !self.mountain_explicit_gate_live {
            out.push("explicit_ore_gates_live_without_mountain_explicit_gate_live");
        }
        if self.explicit_structure_predicate_live && !self.mounted {
            out.push("explicit_structure_predicate_live_without_mounted");
        }
        if self.tag_data_shipped && !self.mounted {
            out.push("tag_data_shipped_without_mounted");
        }
        if self.shared_predicate_built && !self.tag_data_shipped {
            out.push("shared_predicate_built_without_tag_data_shipped");
        }
        if self.structure_call_sites && !self.shared_predicate_built {
            out.push("structure_call_sites_without_shared_predicate_built");
        }
        if self.ore_gate_call_sites && !self.shared_predicate_built {
            out.push("ore_gate_call_sites_without_shared_predicate_built");
        }
        if self.local_duplicates_deleted && !self.structure_call_sites {
            out.push("local_duplicates_deleted_without_structure_call_sites");
        }
        if self.local_duplicates_deleted && !self.ore_gate_call_sites {
            out.push("local_duplicates_deleted_without_ore_gate_call_sites");
        }
        if self.phone_verified && !self.local_duplicates_deleted {
            out.push("phone_verified_without_local_duplicates_deleted");
        }
        out
    }

    #[cfg(any(all(test, feature = "g1-tests"), all(test, feature = "core-tests")))]
    pub(crate) fn is_coherent(&self) -> bool {
        self.violations().is_empty()
    }

    /// Unlanded legs, in wiring order (data first: without
    /// tags every `#tag` resolve errors, so no call site can
    /// switch before the bundle exists).
    pub(crate) fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.mounted {
            out.push("mounted");
        }
        if !self.mountain_explicit_gate_live {
            out.push("mountain_explicit_gate_live");
        }
        if !self.explicit_ore_gates_live {
            out.push("explicit_ore_gates_live");
        }
        if !self.explicit_structure_predicate_live {
            out.push("explicit_structure_predicate_live");
        }
        if !self.tag_data_shipped {
            out.push("tag_data_shipped");
        }
        if !self.shared_predicate_built {
            out.push("shared_predicate_built");
        }
        if !self.structure_call_sites {
            out.push("structure_call_sites");
        }
        if !self.ore_gate_call_sites {
            out.push("ore_gate_call_sites");
        }
        if !self.local_duplicates_deleted {
            out.push("local_duplicates_deleted");
        }
        if !self.phone_verified {
            out.push("phone_verified");
        }
        out
    }
}

/// Delegated for the registry snapshot only, so this wrapper
/// can be handed to `horizon_world::holder_set::resolve`
/// anywhere the vendored bindings can. A Bedrock snapshot
/// errors instead: its `BiomeId`s wrap Bedrock biome ids, and
/// handing them to a registry-index consumer through this
/// trait would bypass the checked `BiomePredicate::arc_registry`
/// gate and silently compare Bedrock ids against registry
/// indices (the cross-snapshot bug the wrapper exists to
/// refuse). Bedrock callers use `bedrock_set` /
/// `contains_bedrock`, which label the ids as Bedrock.
impl HolderLookup for BiomePredicate {
    type Id = BiomeId;

    fn what(&self) -> &str {
        self.inner.what()
    }

    fn entry(&self, id: &str) -> Result<Vec<BiomeId>, String> {
        if self.snapshot != Snapshot::Registry {
            return Err("biome predicate snapshot is not registry ids".to_string());
        }
        self.inner.entry(id)
    }

    fn tag(&self, tag: &str) -> Result<Vec<BiomeId>, String> {
        if self.snapshot != Snapshot::Registry {
            return Err("biome predicate snapshot is not registry ids".to_string());
        }
        self.inner.tag(tag)
    }

    fn all(&self) -> Result<Vec<BiomeId>, String> {
        if self.snapshot != Snapshot::Registry {
            return Err("biome predicate snapshot is not registry ids".to_string());
        }
        self.inner.all()
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;

    // Mounted (see header) so these run in the integrator build;
    // this lane ran no cargo. Fixture tags are caller-supplied
    // inventions for shape-testing only, NOT vanilla tag data.
    fn fixture() -> BiomePredicate {
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        let tags = BTreeMap::from([(
            "minecraft:is_ocean".into(),
            vec!["minecraft:ocean".into()],
        )]);
        BiomePredicate::new(&names, &tags).unwrap()
    }

    #[test]
    fn plain_tag_list_and_not_resolve() {
        let predicate = fixture();
        assert_eq!(
            *predicate.resolve(r#""minecraft:plains""#).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        // Bare names canonicalise, as vendored identifier() does.
        assert_eq!(
            *predicate.resolve(r#""plains""#).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        assert_eq!(
            *predicate
                .resolve(r#"["minecraft:plains", "minecraft:desert"]"#)
                .unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(2)])
        );
        let land = predicate
            .resolve(r##"{"type":"neoforge:not","value":"#minecraft:is_ocean"}"##)
            .unwrap();
        assert_eq!(*land, BTreeSet::from([BiomeId(0), BiomeId(2)]));
        assert!(predicate
            .contains(r##""#minecraft:is_ocean""##, BiomeId(1))
            .unwrap());
        assert!(!predicate
            .contains(r##""#minecraft:is_ocean""##, BiomeId(0))
            .unwrap());
    }

    #[test]
    fn plain_tag_shares_bound_arc() {
        let predicate = fixture();
        let a = predicate.resolve(r##""#minecraft:is_ocean""##).unwrap();
        let b = predicate.resolve(r##""#minecraft:is_ocean""##).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[test]
    fn unknown_and_duplicate_are_errors_not_empty() {
        let predicate = fixture();
        assert!(predicate.resolve(r#""minecraft:nowhere""#).is_err());
        assert!(predicate.resolve(r##""#minecraft:missing""##).is_err());
        assert!(predicate.resolve("not json").is_err());
        let dup_names = BTreeMap::from([
            ("plains".into(), BiomeId(0)),
            ("minecraft:plains".into(), BiomeId(1)),
        ]);
        assert!(BiomePredicate::new(&dup_names, &BTreeMap::new()).is_err());
        let dup_ids = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:desert".into(), BiomeId(0)),
        ]);
        assert!(BiomePredicate::new(&dup_ids, &BTreeMap::new()).is_err());
        let bad_tag = BTreeMap::from([(
            "minecraft:is_ocean".into(),
            vec!["minecraft:nowhere".into()],
        )]);
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        assert!(BiomePredicate::new(&names, &bad_tag).is_err());
    }

    #[test]
    fn registry_snapshot_refuses_bedrock_answers() {
        let predicate = fixture();
        assert!(!predicate.is_bedrock_snapshot());
        assert!(predicate.resolve_bedrock_ids(r#""minecraft:plains""#).is_err());
        assert!(predicate.contains_bedrock(r#""minecraft:plains""#, 1).is_err());
    }

    #[test]
    fn bedrock_snapshot_answers_in_bedrock_ids() {
        // Caller-supplied tag over the real Bedrock name table:
        // plains = 1, desert = 2 in BEDROCK_BIOME_NAMES.
        let tags = BTreeMap::from([(
            "minecraft:is_dry".into(),
            vec!["minecraft:desert".into()],
        )]);
        let predicate = BiomePredicate::from_bedrock_names(&tags).unwrap();
        assert!(predicate.is_bedrock_snapshot());
        assert_eq!(
            *predicate.resolve_bedrock_ids(r##""#minecraft:is_dry""##).unwrap(),
            BTreeSet::from([2])
        );
        assert!(predicate.contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
        assert!(!predicate.contains_bedrock(r#""minecraft:plains""#, 2).unwrap());
        assert!(!predicate.contains_bedrock(r#""minecraft:plains""#, -1).unwrap());
        // A biome the Bedrock table does not carry errors, not empty.
        assert!(predicate.resolve(r#""minecraft:nowhere""#).is_err());
    }

    #[test]
    fn holder_lookup_delegates() {
        let predicate = fixture();
        assert_eq!(predicate.what(), "biome");
        assert_eq!(predicate.entry("minecraft:ocean").unwrap(), vec![BiomeId(1)]);
        assert_eq!(predicate.tag("minecraft:is_ocean").unwrap(), vec![BiomeId(1)]);
        assert_eq!(predicate.all().unwrap().len(), 3);
        assert!(predicate.entry("minecraft:nowhere").is_err());
        // Bare spellings canonicalise through the lookup legs
        // too, and `all` follows canonical-name (BTreeMap)
        // order — desert, ocean, plains — not id order, which
        // is the order `any`/`not` answers inherit.
        assert_eq!(predicate.entry("ocean").unwrap(), vec![BiomeId(1)]);
        assert_eq!(predicate.tag("is_ocean").unwrap(), vec![BiomeId(1)]);
        assert_eq!(
            predicate.all().unwrap(),
            vec![BiomeId(2), BiomeId(1), BiomeId(0)]
        );
        assert!(predicate.tag("minecraft:missing").is_err());
    }

    #[test]
    fn holder_set_empty_and_duplicate_edges_fail_closed() {
        let predicate = fixture();
        // Empty forms are empty sets, never the universe:
        // an empty `and` must not widen to `any`.
        for json in [
            "[]",
            r#"{"type":"neoforge:or","values":[]}"#,
            r#"{"type":"neoforge:and","values":[]}"#,
            r#"{"type":"neoforge:not","value":{"type":"neoforge:any"}}"#,
        ] {
            assert!(predicate.resolve(json).unwrap().is_empty(), "{json}");
        }
        // `not` of the empty set is the whole registry.
        assert_eq!(
            *predicate
                .resolve(r#"{"type":"neoforge:not","value":[]}"#)
                .unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1), BiomeId(2)])
        );
        // Duplicates collapse; a `#tag` inside a plain list
        // expands in place, and an unknown leg/tag inside
        // a list or `and`/`or` errors instead of being
        // skipped — even when an earlier `and` leg already
        // emptied the intersection. (Re-pinned 2026-12-17:
        // this test previously pinned rejection of a `#tag`
        // in a plain list, but `holder_set` intentionally
        // harmonised mixed id/`#tag` lists — its module doc
        // and `plain_forms_resolve_as_vanilla_reads_them`
        // test in crates/horizon-world/src/holder_set.rs —
        // matching the enchantment/location readers, so
        // the known-tag expansion below is the actual, and
        // the unknown-tag list keeps the fail-closed pin.)
        assert_eq!(
            *predicate
                .resolve(r#"["minecraft:plains","plains","minecraft:plains"]"#)
                .unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        assert_eq!(
            *predicate
                .resolve(r##"["minecraft:plains","#minecraft:is_ocean"]"##)
                .unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1)])
        );
        assert!(predicate
            .resolve(r##"["minecraft:plains","#minecraft:missing"]"##)
            .is_err());
        assert!(predicate
            .resolve(
                r#"{"type":"neoforge:and","values":[[],"minecraft:nowhere"]}"#
            )
            .is_err());
        assert!(predicate
            .resolve(
                r#"{"type":"neoforge:or","values":["minecraft:plains","minecraft:nowhere"]}"#
            )
            .is_err());
        // Missing `values`/`value` fields error, not empty.
        assert!(predicate.resolve(r#"{"type":"neoforge:and"}"#).is_err());
        assert!(predicate.resolve(r#"{"type":"neoforge:not"}"#).is_err());
        // Malformed shapes error, never a guessed set: an
        // unknown/missing/non-string `type` must not fall
        // back to empty (structure spawns nowhere) or `any`
        // (spawns everywhere), `values` must be an array, a
        // plain list holds id/`#tag` strings only (no nested holder
        // objects), and a non-string/list/object top level
        // is not a holder set. An unknown leg nested after
        // a valid `or` leg errors instead of returning the
        // partial union.
        for json in [
            r#"{"type":"example:custom","values":["minecraft:plains"]}"#,
            r#"{"values":["minecraft:plains"]}"#,
            r#"{"type":123,"values":["minecraft:plains"]}"#,
            r#"{"type":"neoforge:or","values":"minecraft:plains"}"#,
            r#"{"type":"neoforge:not","value":123}"#,
            r#"[123]"#,
            r#"[null]"#,
            r#"[{"type":"neoforge:any"}]"#,
            "123",
            "null",
            "true",
            r#"{"type":"neoforge:or","values":["minecraft:plains",{"type":"example:custom"}]}"#,
        ] {
            assert!(predicate.resolve(json).is_err(), "{json}");
        }
    }

    #[test]
    fn holder_lookup_refuses_bedrock_snapshot() {
        // Regression: HolderLookup used to delegate for every
        // snapshot, so a Bedrock predicate handed to
        // holder_set::resolve (a registry-index consumer)
        // returned BiomeId(bedrock_id) — plains as BiomeId(1),
        // desert as BiomeId(2) — bypassing arc_registry's
        // snapshot check. Every lookup leg must error, while
        // the labelled Bedrock answers keep working.
        let tags = BTreeMap::from([(
            "minecraft:is_dry".into(),
            vec!["minecraft:desert".into()],
        )]);
        let predicate = BiomePredicate::from_bedrock_names(&tags).unwrap();
        for error in [
            predicate.entry("minecraft:plains").unwrap_err(),
            predicate.tag("minecraft:is_dry").unwrap_err(),
            predicate.all().unwrap_err(),
        ] {
            assert!(error.contains("not registry ids"), "{error}");
        }
        assert!(predicate.contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
        assert_eq!(
            *predicate.resolve_bedrock_ids(r##""#minecraft:is_dry""##).unwrap(),
            BTreeSet::from([2])
        );
    }

    #[test]
    fn and_or_any_resolve() {
        let predicate = fixture();
        let both = predicate
            .resolve(
                r##"{"type":"neoforge:and","values":[{"type":"neoforge:any"},"#minecraft:is_ocean"]}"##,
            )
            .unwrap();
        assert_eq!(*both, BTreeSet::from([BiomeId(1)]));
        let either = predicate
            .resolve(
                r#"{"type":"neoforge:or","values":["minecraft:plains","minecraft:desert"]}"#,
            )
            .unwrap();
        assert_eq!(*either, BTreeSet::from([BiomeId(0), BiomeId(2)]));
        // Nested composition: and(or(plains, desert),
        // not(desert)) keeps only plains — a flattening that
        // dropped the inner `not` (or applied it to the whole
        // `and`) would keep desert or empty the set. Duplicate
        // legs collapse instead of erroring or double-counting.
        let nested = predicate
            .resolve(
                r##"{"type":"neoforge:and","values":[{"type":"neoforge:or","values":["minecraft:plains","minecraft:desert","minecraft:plains"]},{"type":"neoforge:not","value":"minecraft:desert"}]}"##,
            )
            .unwrap();
        assert_eq!(*nested, BTreeSet::from([BiomeId(0)]));
        // or(and(any, ocean), desert) = ocean + desert: the
        // inner `and` must intersect before the outer union.
        let nested_or = predicate
            .resolve(
                r##"{"type":"neoforge:or","values":[{"type":"neoforge:and","values":[{"type":"neoforge:any"},"#minecraft:is_ocean"]},"minecraft:desert"]}"##,
            )
            .unwrap();
        assert_eq!(*nested_or, BTreeSet::from([BiomeId(1), BiomeId(2)]));
        assert_eq!(
            predicate.resolve(r#"{"type":"neoforge:any"}"#).unwrap().len(),
            3
        );
    }

    #[test]
    fn empty_tag_table_is_the_blocker_not_a_fallback() {
        // Exactly today's in-tree state: no vanilla tag data to
        // bind. Plain ids still resolve; every `#tag` form errors
        // instead of silently matching nothing/everything.
        let predicate = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        assert!(predicate.contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
        // Assert through the labelled Bedrock APIs, not
        // `resolve`: that is registry-only, so it errors on
        // this snapshot for plain ids too and would pass here
        // even if an unbound `#tag` silently bound empty.
        assert_eq!(
            **predicate.bedrock_set(r#""minecraft:plains""#).unwrap().as_set(),
            BTreeSet::from([1])
        );
        assert!(predicate.bedrock_set(r##""#minecraft:is_ocean""##).is_err());
        assert!(predicate
            .bedrock_set(r##""#minecraft:has_structure/village_plains""##)
            .is_err());
        // Unbound `#tag` errors even for a negative id, like a
        // malformed holder set below — never a quiet `false`.
        assert!(predicate
            .contains_bedrock(r##""#minecraft:is_ocean""##, -1)
            .is_err());
        // Malformed holder set errors even for a negative id.
        assert!(predicate.contains_bedrock("not json", -1).is_err());
        // Duplicate canonical tag names are rejected, not merged.
        let dup_tags = BTreeMap::from([
            ("is_ocean".into(), vec!["minecraft:ocean".into()]),
            ("minecraft:is_ocean".into(), vec!["minecraft:ocean".into()]),
        ]);
        assert!(BiomePredicate::from_bedrock_names(&dup_tags).is_err());
    }

    #[test]
    fn tag_json_expands_nested_optional_remove_replace_and_layers() {
        // Caller-supplied fixture files only — shape test, not
        // vanilla membership (no tag data ships in tree).
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        let files = BTreeMap::from([
            (
                "minecraft:is_ocean".into(),
                r##"{"values":["minecraft:ocean",{"id":"#minecraft:missing","required":false},{"id":"minecraft:nowhere","required":false}]}"##
                    .into(),
            ),
            (
                "minecraft:wet_or_dry".into(),
                r##"{"values":["#minecraft:is_ocean","minecraft:desert"],"remove":["minecraft:desert"]}"##
                    .into(),
            ),
            // Same canonical tag under two keys merges as layers:
            // bare spelling is the base, canonical spelling the
            // overlay applied last (not BTreeMap sort order,
            // where "minecraft:rep" precedes "rep" and the
            // replace below would clear nothing).
            ("extra".into(), r#"{"values":["minecraft:plains"]}"#.into()),
            (
                "minecraft:extra".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
            ("rep".into(), r#"{"values":["minecraft:plains"]}"#.into()),
            (
                "minecraft:rep".into(),
                r#"{"replace":true,"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        let predicate = BiomePredicate::from_tag_json_snapshot(&names, &files, Snapshot::Registry).unwrap();
        assert_eq!(
            *predicate.resolve(r##""#minecraft:wet_or_dry""##).unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        assert_eq!(
            *predicate.resolve(r##""#minecraft:extra""##).unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(2)])
        );
        assert_eq!(
            *predicate.resolve(r##""#minecraft:rep""##).unwrap(),
            BTreeSet::from([BiomeId(2)])
        );
        // The order rule is spelling-based, not replace-magic:
        // a replace in the bare base layer is cleared/added
        // over by the canonical overlay, so both survive.
        let reversed = BTreeMap::from([
            (
                "rep".into(),
                r#"{"replace":true,"values":["minecraft:plains"]}"#.into(),
            ),
            (
                "minecraft:rep".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        let predicate = BiomePredicate::from_tag_json_snapshot(&names, &reversed, Snapshot::Registry).unwrap();
        assert_eq!(
            *predicate.resolve(r##""#minecraft:rep""##).unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(2)])
        );
    }

    #[test]
    fn tag_json_required_missing_and_malformed_are_errors() {
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let unknown_biome = BTreeMap::from([(
            "minecraft:bad".into(),
            r#"{"values":["minecraft:nowhere"]}"#.into(),
        )]);
        assert!(BiomePredicate::from_tag_json_snapshot(&names, &unknown_biome, Snapshot::Registry).is_err());
        let unknown_tag = BTreeMap::from([(
            "minecraft:bad".into(),
            r##"{"values":["#minecraft:missing"]}"##.into(),
        )]);
        assert!(BiomePredicate::from_tag_json_snapshot(&names, &unknown_tag, Snapshot::Registry).is_err());
        let malformed = BTreeMap::from([("minecraft:bad".into(), "not json".into())]);
        assert!(BiomePredicate::from_tag_json_snapshot(&names, &malformed, Snapshot::Registry).is_err());
        // Same strictness on the Bedrock snapshot: a required
        // entry the Bedrock table does not carry fails, and an
        // empty bundle (today's in-tree state) binds no tags.
        assert!(BiomePredicate::from_bedrock_tag_json(&unknown_biome).is_err());
        let empty = BiomePredicate::from_bedrock_tag_json(&BTreeMap::new()).unwrap();
        // Via `bedrock_set`, not registry-only `resolve`:
        // the latter errors on any Bedrock snapshot, bound
        // tag or not, so it cannot pin "binds no tags".
        assert!(empty.bedrock_set(r##""#minecraft:is_ocean""##).is_err());
        assert!(empty.contains_bedrock(r#""minecraft:plains""#, 1).unwrap());
    }

    #[test]
    fn bedrock_tag_json_and_cached_set() {
        let files = BTreeMap::from([
            (
                "minecraft:is_dry".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
            (
                "minecraft:dry_or_plains".into(),
                r##"{"values":["#minecraft:is_dry","minecraft:plains"]}"##.into(),
            ),
        ]);
        let predicate = BiomePredicate::from_bedrock_tag_json(&files).unwrap();
        let set = predicate.bedrock_set(r##""#minecraft:dry_or_plains""##).unwrap();
        assert!(set.contains(1));
        assert!(set.contains(2));
        assert!(!set.contains(0));
        assert_eq!(set.len(), 2);
        assert!(!set.is_empty());
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(**set.as_set(), BTreeSet::from([1, 2]));
        // Bedrock ids must never reach the vendored consumers.
        assert!(predicate.arc_registry().is_err());
    }

    #[test]
    fn arc_registry_checks_snapshot_and_shares_bindings() {
        let predicate = fixture();
        let arc = predicate.arc_registry().unwrap();
        assert!(Arc::ptr_eq(&arc, &predicate.clone().arc_registry().unwrap()));
        assert_eq!(
            *arc.resolve(r##""#minecraft:is_ocean""##).unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        assert!(predicate.bedrock_set(r#""minecraft:plains""#).is_err());
    }

    #[test]
    fn tag_blocker_contract_current_is_mounted_not_live() {
        // Pass-5 pin: flip a leg only in the change that lands
        // it, and update this pin in that same change.
        let current = BiomeTagBlockerContract::CURRENT;
        assert!(current.mounted());
        assert!(current.mountain_explicit_gate_live());
        assert!(current.explicit_ore_gates_live());
        assert!(current.explicit_structure_predicate_live());
        assert!(!current.tag_data_shipped());
        assert!(!current.shared_predicate_built());
        assert!(!current.structure_call_sites());
        assert!(!current.ore_gate_call_sites());
        assert!(!current.local_duplicates_deleted());
        assert!(!current.phone_verified());
        assert!(current.is_coherent());
        assert!(!current.is_live());
        assert_eq!(
            current.missing(),
            vec![
                "tag_data_shipped",
                "shared_predicate_built",
                "structure_call_sites",
                "ore_gate_call_sites",
                "local_duplicates_deleted",
                "phone_verified",
            ]
        );
        assert_eq!(
            BiomeTagBlockerContract::default().missing().first(),
            Some(&"mounted")
        );
    }

    #[test]
    fn tag_blocker_contract_every_leg_gates_live() {
        let all = BiomeTagBlockerContract {
            mounted: true,
            mountain_explicit_gate_live: true,
            explicit_ore_gates_live: true,
            explicit_structure_predicate_live: true,
            tag_data_shipped: true,
            shared_predicate_built: true,
            structure_call_sites: true,
            ore_gate_call_sites: true,
            local_duplicates_deleted: true,
            phone_verified: true,
        };
        assert!(all.is_live());
        assert!(all.missing().is_empty());
        // Every leg individually gates live, not only the
        // last one: dropping any single leg from the all-true
        // contract must report exactly that leg as missing
        // (a `missing()` that silently dropped a leg would
        // let a partial contract claim live).
        for (leg, contract) in [
            (
                "mounted",
                BiomeTagBlockerContract {
                    mounted: false,
                    ..all
                },
            ),
            (
                "mountain_explicit_gate_live",
                BiomeTagBlockerContract {
                    mountain_explicit_gate_live: false,
                    ..all
                },
            ),
            (
                "explicit_ore_gates_live",
                BiomeTagBlockerContract {
                    explicit_ore_gates_live: false,
                    ..all
                },
            ),
            (
                "explicit_structure_predicate_live",
                BiomeTagBlockerContract {
                    explicit_structure_predicate_live: false,
                    ..all
                },
            ),
            (
                "tag_data_shipped",
                BiomeTagBlockerContract {
                    tag_data_shipped: false,
                    ..all
                },
            ),
            (
                "shared_predicate_built",
                BiomeTagBlockerContract {
                    shared_predicate_built: false,
                    ..all
                },
            ),
            (
                "structure_call_sites",
                BiomeTagBlockerContract {
                    structure_call_sites: false,
                    ..all
                },
            ),
            (
                "ore_gate_call_sites",
                BiomeTagBlockerContract {
                    ore_gate_call_sites: false,
                    ..all
                },
            ),
            (
                "local_duplicates_deleted",
                BiomeTagBlockerContract {
                    local_duplicates_deleted: false,
                    ..all
                },
            ),
            (
                "phone_verified",
                BiomeTagBlockerContract {
                    phone_verified: false,
                    ..all
                },
            ),
        ] {
            assert!(!contract.is_live(), "{leg} off must not be live");
            assert_eq!(contract.missing(), vec![leg], "{leg} off");
        }
        // Data alone is not live either.
        let data_only = BiomeTagBlockerContract {
            tag_data_shipped: true,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert!(!data_only.is_live());
        assert_eq!(data_only.missing().first(), Some(&"shared_predicate_built"));
    }

    #[test]
    fn validate_empty_bundle_lists_every_required_tag() {
        // Today's in-tree state, as the data lane would ship
        // it today: nothing. Construction must fail naming the
        // whole gap, not succeed with unresolvable `#tag`s.
        let error =
            validate_bedrock_tag_bundle(&BTreeMap::new(), REQUIRED_BIOME_TAGS).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("biome tag bundle incomplete"), "{message}");
        // Every required tag is named exactly once, as missing —
        // none is reported empty, dropped, or blamed twice.
        assert_eq!(
            message.matches(": missing or unresolved").count(),
            REQUIRED_BIOME_TAGS.len(),
            "{message}"
        );
        assert!(!message.contains(": empty"), "{message}");
        for tag in REQUIRED_BIOME_TAGS {
            assert!(
                message.contains(&format!("{tag}: missing or unresolved")),
                "{message} missing {tag}"
            );
        }
        // Validating today's empty bundle must not move the
        // contract: still honestly not live.
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
    }

    #[test]
    fn validate_remove_can_empty_a_tag_and_nested_remove_subtracts() {
        // Removal paths the empty-`values` fixtures cannot
        // pin: a tag emptied by `remove` is bound-but-empty
        // (reported `empty`, never `missing`), a nested
        // `#tag` in `remove` subtracts that tag's whole
        // membership, and removing an unbound nested tag is
        // optional (removes nothing, no unresolved error).
        let bundle = BTreeMap::from([
            (
                "minecraft:is_dry".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
            (
                "minecraft:is_badlands".into(),
                r##"{"values":["minecraft:plains","minecraft:desert"],"remove":["#minecraft:is_dry"]}"##
                    .into(),
            ),
            (
                "minecraft:is_mountain".into(),
                r#"{"values":["minecraft:plains"],"remove":["minecraft:plains"]}"#.into(),
            ),
            (
                "minecraft:extra_tag".into(),
                r##"{"values":["minecraft:plains"],"remove":["#minecraft:missing"]}"##.into(),
            ),
        ]);
        let predicate =
            validate_bedrock_tag_bundle(&bundle, &["minecraft:is_badlands"]).unwrap();
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:is_badlands""##)
                .unwrap(),
            BTreeSet::from([1])
        );
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:extra_tag""##)
                .unwrap(),
            BTreeSet::from([1])
        );
        let message = validate_bedrock_tag_bundle(&bundle, &["minecraft:is_mountain"])
            .unwrap_err()
            .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: minecraft:is_mountain: empty",
            "{message}"
        );
    }

    #[test]
    fn validate_partial_and_empty_tags_fail_complete_fixture_passes() {
        // Fixture membership only (shape test, not vanilla
        // data): one tag missing, one bound but empty.
        let partial = BTreeMap::from([
            (
                "minecraft:has_structure/buried_treasure".into(),
                r#"{"values":["minecraft:beach"]}"#.into(),
            ),
            (
                "minecraft:has_structure/trail_ruins".into(),
                r#"{"values":[]}"#.into(),
            ),
            (
                "minecraft:is_badlands".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
        ]);
        let message =
            validate_bedrock_tag_bundle(&partial, REQUIRED_BIOME_TAGS)
                .unwrap_err()
                .to_string();
        assert!(message.contains("minecraft:has_structure/trail_ruins: empty"), "{message}");
        assert!(message.contains("minecraft:is_mountain: missing"), "{message}");
        assert!(!message.contains("is_badlands"), "{message}");

        let mut complete = partial.clone();
        complete.insert(
            "minecraft:has_structure/trail_ruins".into(),
            r#"{"values":["minecraft:taiga"]}"#.into(),
        );
        complete.insert(
            "minecraft:is_mountain".into(),
            r#"{"values":["minecraft:windswept_hills"]}"#.into(),
        );
        // Bare required names canonicalise like tag entries do.
        let predicate =
            validate_bedrock_tag_bundle(&complete, &["is_badlands", "minecraft:is_mountain"])
                .unwrap();
        assert!(predicate.is_bedrock_snapshot());
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:is_badlands""##)
                .unwrap(),
            BTreeSet::from([2])
        );
        // Only the four fixture tags are bound in `complete`;
        // the other 19 required tags stay unbound here (the
        // full-inventory shape fixture is
        // `validate_required_tags_each_individually_gates_bundle`).
        for tag in [
            "minecraft:has_structure/buried_treasure",
            "minecraft:has_structure/trail_ruins",
            "minecraft:is_badlands",
            "minecraft:is_mountain",
        ] {
            let holder = format!(r##""#{tag}""##);
            assert!(!predicate.bedrock_set(&holder).unwrap().is_empty());
        }
        // Malformed bundle files still fail before validation.
        let malformed = BTreeMap::from([("minecraft:is_badlands".into(), "not json".into())]);
        assert!(validate_bedrock_tag_bundle(&malformed, REQUIRED_BIOME_TAGS).is_err());
    }

    #[test]
    fn validate_failures_follow_required_order_and_keep_extra_tags() {
        // Failures are reported in the caller's required-list
        // order (not sorted, not bundle order), mixing the
        // `empty` and `missing or unresolved` kinds, so the
        // data lane can diff the message against its list.
        let bundle = BTreeMap::from([
            (
                "minecraft:is_badlands".into(),
                r#"{"values":["minecraft:desert"]}"#.into(),
            ),
            ("minecraft:is_mountain".into(), r#"{"values":[]}"#.into()),
            (
                "minecraft:extra_tag".into(),
                r#"{"values":["minecraft:plains"]}"#.into(),
            ),
        ]);
        let message = validate_bedrock_tag_bundle(
            &bundle,
            &[
                "minecraft:is_ocean",
                "minecraft:is_mountain",
                "minecraft:is_badlands",
                "minecraft:is_beach",
            ],
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: \
             minecraft:is_ocean: missing or unresolved, \
             minecraft:is_mountain: empty, \
             minecraft:is_beach: missing or unresolved",
            "{message}"
        );
        // Success returns the whole shared predicate, not a
        // required-only view: a non-required tag bound in the
        // bundle stays resolvable through it.
        let predicate =
            validate_bedrock_tag_bundle(&bundle, &["minecraft:is_badlands"]).unwrap();
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:extra_tag""##)
                .unwrap(),
            BTreeSet::from([1])
        );
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:is_badlands""##)
                .unwrap(),
            BTreeSet::from([2])
        );
    }

    #[test]
    fn required_biome_tags_exact_sorted_unique_canonical() {
        // Exact pin (pass 6; full 23-tag production
        // inventory 2026-12-16): shrinking or renaming the
        // contract must fail here, not silently validate less.
        assert_eq!(REQUIRED_BIOME_TAGS.len(), 23);
        assert_eq!(
            REQUIRED_BIOME_TAGS
                .iter()
                .filter(|tag| tag.starts_with("minecraft:has_structure/"))
                .count(),
            18
        );
        for closure in [
            "minecraft:is_badlands",
            "minecraft:is_beach",
            "minecraft:is_deep_ocean",
            "minecraft:is_mountain",
            "minecraft:is_ocean",
        ] {
            assert!(REQUIRED_BIOME_TAGS.contains(&closure), "missing {closure}");
        }
        assert_eq!(
            REQUIRED_BIOME_TAGS,
            &[
                "minecraft:has_structure/buried_treasure",
                "minecraft:has_structure/desert_pyramid",
                "minecraft:has_structure/igloo",
                "minecraft:has_structure/jungle_temple",
                "minecraft:has_structure/mansion",
                "minecraft:has_structure/monument",
                "minecraft:has_structure/ocean_ruin_cold",
                "minecraft:has_structure/ocean_ruin_warm",
                "minecraft:has_structure/pillager_outpost",
                "minecraft:has_structure/shipwreck",
                "minecraft:has_structure/shipwreck_beached",
                "minecraft:has_structure/swamp_hut",
                "minecraft:has_structure/trail_ruins",
                "minecraft:has_structure/village_desert",
                "minecraft:has_structure/village_plains",
                "minecraft:has_structure/village_savanna",
                "minecraft:has_structure/village_snowy",
                "minecraft:has_structure/village_taiga",
                "minecraft:is_badlands",
                "minecraft:is_beach",
                "minecraft:is_deep_ocean",
                "minecraft:is_mountain",
                "minecraft:is_ocean",
            ]
        );
        // Expanding the inventory flips no contract leg:
        // no bundle ships, so still honestly not live.
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
        let mut sorted = REQUIRED_BIOME_TAGS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, REQUIRED_BIOME_TAGS);
        for tag in REQUIRED_BIOME_TAGS {
            assert_eq!(canonical_required_tag(*tag).as_deref(), Some(*tag));
        }
    }

    #[test]
    fn validate_empty_required_list_never_passes() {
        // Pass-6 hole: `&[]` used to validate any bundle,
        // including today's empty in-tree one.
        let message = validate_bedrock_tag_bundle(&BTreeMap::new(), &[])
            .unwrap_err()
            .to_string();
        assert!(message.contains("no required tags"), "{message}");
        let complete = BTreeMap::from([(
            "minecraft:is_badlands".into(),
            r#"{"values":["minecraft:desert"]}"#.into(),
        )]);
        assert!(validate_bedrock_tag_bundle(&complete, &[]).is_err());
    }

    #[test]
    fn validate_duplicate_and_invalid_required_tags_fail() {
        let bundle = BTreeMap::from([(
            "minecraft:is_badlands".into(),
            r#"{"values":["minecraft:desert"]}"#.into(),
        )]);
        // Same tag twice, once bare: padding proves nothing.
        let message = validate_bedrock_tag_bundle(
            &bundle,
            &["is_badlands", "minecraft:is_badlands"],
        )
        .unwrap_err()
        .to_string();
        assert!(
            message.contains("minecraft:is_badlands: duplicate required tag"),
            "{message}"
        );
        // Non-identifiers are rejected before any holder-set
        // JSON is built — including a quote-injection attempt
        // that would otherwise resolve as a plains holder set
        // for a tag that was never bound, and the already-
        // prefixed `#tag` holder form.
        for invalid in [
            "",
            "#minecraft:is_badlands",
            " minecraft:is_badlands",
            "minecraft:is_badlands ",
            "Minecraft:is_badlands",
            "minecraft:Is_Badlands",
            "minecraft:",
            // ":is_badlands" is NOT here: empty namespace
            // canonicalises to minecraft:, like bare names.
            // ".." matches the namespace charset but is the
            // one namespace the vendored Identifier refuses;
            // without this it passed the gate and was then
            // misreported as missing/unresolved, never invalid.
            "..:is_badlands",
            "a:b:c",
            "minecraft:/is_badlands",
            "minecraft:is_badlands/",
            "minecraft:has_structure//village_plains",
            "minecraft:is badlands",
            r#"minecraft:is_badlands","minecraft:plains"#,
        ] {
            let message = validate_bedrock_tag_bundle(&bundle, &[invalid])
                .unwrap_err()
                .to_string();
            assert!(
                message.contains("invalid required tag name"),
                "{invalid:?}: {message}"
            );
        }
        // Every rejected entry is listed, not just the first.
        let message =
            validate_bedrock_tag_bundle(&bundle, &["", "#minecraft:is_mountain"])
                .unwrap_err()
                .to_string();
        assert_eq!(message.matches("invalid required tag name").count(), 2, "{message}");
    }

    #[test]
    fn validate_failures_name_canonical_tag_and_empty_nesting() {
        // Bare required name, missing tag: the error names
        // the canonical tag the data lane must ship.
        let message = validate_bedrock_tag_bundle(&BTreeMap::new(), &["is_badlands"])
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("minecraft:is_badlands: missing or unresolved"),
            "{message}"
        );
        // Bound but effectively empty — via a nested empty
        // tag, or only an optional missing entry — is
        // `empty`, never a pass.
        for files in [
            BTreeMap::from([
                (
                    "minecraft:is_mountain".into(),
                    r##"{"values":["#minecraft:empty"]}"##.into(),
                ),
                ("minecraft:empty".into(), r#"{"values":[]}"#.into()),
            ]),
            BTreeMap::from([(
                "minecraft:is_mountain".into(),
                r#"{"values":[{"id":"minecraft:nowhere","required":false}]}"#.into(),
            )]),
        ] {
            let message =
                validate_bedrock_tag_bundle(&files, &["minecraft:is_mountain"])
                    .unwrap_err()
                    .to_string();
            assert!(message.contains("minecraft:is_mountain: empty"), "{message}");
        }
        // A bare bundle key binds the canonical required tag.
        let bare_key = BTreeMap::from([(
            "is_badlands".into(),
            r#"{"values":["minecraft:desert"]}"#.into(),
        )]);
        assert!(
            validate_bedrock_tag_bundle(&bare_key, &["minecraft:is_badlands"]).is_ok()
        );
    }

    #[test]
    fn validate_required_tags_each_individually_gates_bundle() {
        // Shape fixture generated from REQUIRED_BIOME_TAGS
        // itself: every tag gets the same placeholder member
        // purely so its set is non-empty. This asserts
        // validator wiring only — no vanilla membership is
        // claimed or pinned here, and CURRENT stays not-live.
        let complete: BTreeMap<String, String> = REQUIRED_BIOME_TAGS
            .iter()
            .map(|tag| {
                (
                    (*tag).to_string(),
                    r#"{"values":["minecraft:plains"]}"#.to_string(),
                )
            })
            .collect();
        // The full required list itself passes (not only the
        // subsets above), in canonical and in bare spelling.
        assert!(validate_bedrock_tag_bundle(&complete, REQUIRED_BIOME_TAGS).is_ok());
        let bare: Vec<&str> = REQUIRED_BIOME_TAGS
            .iter()
            .map(|tag| {
                tag.strip_prefix("minecraft:")
                    .expect("required tags are canonical")
            })
            .collect();
        assert!(validate_bedrock_tag_bundle(&complete, &bare).is_ok());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());
        for omitted in REQUIRED_BIOME_TAGS {
            // Dropping any single required tag fails naming
            // exactly that tag as missing; no other required
            // tag is blamed.
            let mut dropped = complete.clone();
            dropped.remove(*omitted);
            let message = validate_bedrock_tag_bundle(&dropped, REQUIRED_BIOME_TAGS)
                .unwrap_err()
                .to_string();
            assert!(
                message.contains(&format!("{omitted}: missing or unresolved")),
                "{message}"
            );
            assert_eq!(
                message.matches(": missing or unresolved").count(),
                1,
                "{message}"
            );
            for other in REQUIRED_BIOME_TAGS.iter().filter(|tag| *tag != omitted) {
                // Exact blame form, not bare substring:
                // `shipwreck` is a substring of
                // `shipwreck_beached`, `is_ocean` of
                // `is_deep_ocean`.
                assert!(
                    !message.contains(&format!("{other}: missing or unresolved")),
                    "{message} also blames {other}"
                );
            }
            // Emptying it instead fails as `empty`, likewise
            // alone.
            let mut emptied = complete.clone();
            emptied.insert((*omitted).to_string(), r#"{"values":[]}"#.to_string());
            let message = validate_bedrock_tag_bundle(&emptied, REQUIRED_BIOME_TAGS)
                .unwrap_err()
                .to_string();
            assert!(message.contains(&format!("{omitted}: empty")), "{message}");
            assert_eq!(message.matches(": empty").count(), 1, "{message}");
            for other in REQUIRED_BIOME_TAGS.iter().filter(|tag| *tag != omitted) {
                assert!(
                    !message.contains(&format!("{other}: empty")),
                    "{message} also blames {other}"
                );
            }
        }
    }

    /// Fixture for the closure-tag tests below: the three
    /// closure tags (`is_beach`/`is_deep_ocean`/`is_ocean`)
    /// plus the dependent `has_structure/…` tags that nest
    /// them, shaped like the vanilla files (shipwreck =
    /// beach + ocean, monument = deep ocean, buried
    /// treasure / beached shipwreck = beach, `is_ocean`
    /// nesting `#is_deep_ocean`). Membership is a test
    /// fixture over names `BEDROCK_BIOME_NAMES` carries —
    /// no vanilla membership is claimed or pinned (no tag
    /// bundle ships; see header), only that nested closure
    /// references expand, gate, and fail as a set.
    fn closure_tag_fixture() -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "minecraft:is_beach".into(),
                r#"{"values":["minecraft:beach","minecraft:snowy_beach"]}"#.into(),
            ),
            (
                "minecraft:is_deep_ocean".into(),
                r#"{"values":["minecraft:deep_ocean","minecraft:deep_lukewarm_ocean","minecraft:deep_cold_ocean","minecraft:deep_frozen_ocean"]}"#
                    .into(),
            ),
            (
                "minecraft:is_ocean".into(),
                r##"{"values":["#minecraft:is_deep_ocean","minecraft:ocean","minecraft:warm_ocean","minecraft:lukewarm_ocean","minecraft:cold_ocean","minecraft:frozen_ocean"]}"##
                    .into(),
            ),
            (
                "minecraft:has_structure/buried_treasure".into(),
                r##"{"values":["#minecraft:is_beach"]}"##.into(),
            ),
            (
                "minecraft:has_structure/shipwreck_beached".into(),
                r##"{"values":["#minecraft:is_beach"]}"##.into(),
            ),
            (
                "minecraft:has_structure/shipwreck".into(),
                r##"{"values":["#minecraft:is_beach","#minecraft:is_ocean"]}"##.into(),
            ),
            (
                "minecraft:has_structure/monument".into(),
                r##"{"values":["#minecraft:is_deep_ocean"]}"##.into(),
            ),
        ])
    }

    #[test]
    fn closure_tags_expand_into_dependent_structure_sets() {
        // Gap: the closure tags were only pinned as names in
        // REQUIRED_BIOME_TAGS and as placeholder members in
        // the generated validator fixture — never as the
        // nested `#minecraft:is_…` references that are the
        // whole reason they are required. A bundle whose
        // dependents silently dropped the nested entry (or
        // resolved it against the wrong tag) would pass
        // every existing test while buried treasure /
        // shipwreck / monument matched nothing. Bedrock
        // ids: ocean 0, beach 16, deep_ocean 24,
        // snowy_beach 26, warm_ocean 40, lukewarm_ocean 42,
        // deep_lukewarm_ocean 43, cold_ocean 44,
        // deep_cold_ocean 45, frozen_ocean 46,
        // deep_frozen_ocean 47.
        let required = [
            "minecraft:is_beach",
            "minecraft:is_deep_ocean",
            "minecraft:is_ocean",
            "minecraft:has_structure/buried_treasure",
            "minecraft:has_structure/shipwreck_beached",
            "minecraft:has_structure/shipwreck",
            "minecraft:has_structure/monument",
        ];
        for tag in required {
            assert!(REQUIRED_BIOME_TAGS.contains(&tag), "{tag} not required");
        }
        let predicate =
            validate_bedrock_tag_bundle(&closure_tag_fixture(), &required).unwrap();
        let set = |tag: &str| {
            (*predicate
                .resolve_bedrock_ids(&format!(r##""#{tag}""##))
                .unwrap())
            .clone()
        };
        let beach = BTreeSet::from([16, 26]);
        let deep_ocean = BTreeSet::from([24, 43, 45, 47]);
        let ocean = BTreeSet::from([0, 24, 40, 42, 43, 44, 45, 46, 47]);
        assert_eq!(set("minecraft:is_beach"), beach);
        assert_eq!(set("minecraft:is_deep_ocean"), deep_ocean);
        // `is_ocean` is its plain members plus the whole
        // nested deep set — no deep member lost, no beach
        // member leaked in through the nesting.
        assert_eq!(set("minecraft:is_ocean"), ocean);
        assert!(deep_ocean.is_subset(&ocean));
        assert!(beach.is_disjoint(&ocean));
        // Dependents answer exactly their closure set, and
        // shipwreck is the union of both closures.
        assert_eq!(set("minecraft:has_structure/buried_treasure"), beach);
        assert_eq!(set("minecraft:has_structure/shipwreck_beached"), beach);
        assert_eq!(set("minecraft:has_structure/monument"), deep_ocean);
        assert_eq!(
            set("minecraft:has_structure/shipwreck"),
            beach.union(&ocean).copied().collect::<BTreeSet<_>>()
        );
        // Exhaustive membership, not spot checks: each of
        // the seven tags answers `contains_bedrock` for
        // EVERY id in the Bedrock snapshot table exactly
        // as its pinned set says, and its member names in
        // table (id) order are pinned literally -- a
        // member swapped for a near-miss the fixture must
        // exclude (stony_shore 25 for beach,
        // deep_warm_ocean 41 / legacy_frozen_ocean 10 for
        // the oceans) fails by name and by id, and no
        // pinned id may fall outside the snapshot table.
        let shipwreck: BTreeSet<i32> =
            beach.union(&ocean).copied().collect();
        let expected: [(&str, &BTreeSet<i32>, &[&str]); 7] = [
            (
                "minecraft:is_beach",
                &beach,
                &["beach", "snowy_beach"],
            ),
            (
                "minecraft:is_deep_ocean",
                &deep_ocean,
                &[
                    "deep_ocean",
                    "deep_lukewarm_ocean",
                    "deep_cold_ocean",
                    "deep_frozen_ocean",
                ],
            ),
            (
                "minecraft:is_ocean",
                &ocean,
                &[
                    "ocean",
                    "deep_ocean",
                    "warm_ocean",
                    "lukewarm_ocean",
                    "deep_lukewarm_ocean",
                    "cold_ocean",
                    "deep_cold_ocean",
                    "frozen_ocean",
                    "deep_frozen_ocean",
                ],
            ),
            (
                "minecraft:has_structure/buried_treasure",
                &beach,
                &["beach", "snowy_beach"],
            ),
            (
                "minecraft:has_structure/shipwreck_beached",
                &beach,
                &["beach", "snowy_beach"],
            ),
            (
                "minecraft:has_structure/monument",
                &deep_ocean,
                &[
                    "deep_ocean",
                    "deep_lukewarm_ocean",
                    "deep_cold_ocean",
                    "deep_frozen_ocean",
                ],
            ),
            (
                "minecraft:has_structure/shipwreck",
                &shipwreck,
                &[
                    "ocean",
                    "beach",
                    "deep_ocean",
                    "snowy_beach",
                    "warm_ocean",
                    "lukewarm_ocean",
                    "deep_lukewarm_ocean",
                    "cold_ocean",
                    "deep_cold_ocean",
                    "frozen_ocean",
                    "deep_frozen_ocean",
                ],
            ),
        ];
        for (tag, ids, names) in expected {
            assert_eq!(&set(tag), ids, "{tag} resolved set");
            let member_names: Vec<&str> =
                crate::biome_params::BEDROCK_BIOME_NAMES
                    .iter()
                    .filter(|(id, _)| ids.contains(id))
                    .map(|(_, name)| *name)
                    .collect();
            assert_eq!(
                member_names.as_slice(),
                names,
                "{tag} member names"
            );
            assert_eq!(member_names.len(), ids.len(), "{tag}");
            for (id, name) in crate::biome_params::BEDROCK_BIOME_NAMES {
                assert_eq!(
                    predicate
                        .contains_bedrock(
                            &format!(r##""#{tag}""##),
                            *id,
                        )
                        .unwrap(),
                    ids.contains(id),
                    "{tag} vs {id} {name}"
                );
            }
            // No id outside the snapshot table is a member:
            // negative, the near-miss variant ids the table
            // omits (legacy_frozen_ocean 10, mushroom shore
            // 15, desert_hills 17, deep_warm_ocean 41), just
            // past the ocean run, and the i32 extreme.
            for id in [-1, 10, 15, 17, 41, 49, 50, 128, i32::MAX] {
                assert!(
                    !predicate
                        .contains_bedrock(
                            &format!(r##""#{tag}""##),
                            id,
                        )
                        .unwrap(),
                    "{tag} vs outside-table {id}"
                );
            }
        }
    }

    #[test]
    fn missing_or_empty_closure_tag_breaks_its_dependents() {
        // The closure tags are required precisely because
        // dependents nest them: dropping one must fail
        // construction naming every dependent that needed
        // it, never validate with the dependent quietly
        // shrunk to its remaining entries. Each case drops
        // one closure tag from the fixture; the blamed
        // `dependent: #closure` pairs are exact.
        let cases: &[(&str, &[&str])] = &[
            (
                "minecraft:is_beach",
                &[
                    "minecraft:has_structure/buried_treasure: #minecraft:is_beach",
                    "minecraft:has_structure/shipwreck_beached: #minecraft:is_beach",
                    "minecraft:has_structure/shipwreck: #minecraft:is_beach",
                ],
            ),
            (
                "minecraft:is_ocean",
                &["minecraft:has_structure/shipwreck: #minecraft:is_ocean"],
            ),
            (
                "minecraft:is_deep_ocean",
                &[
                    "minecraft:is_ocean: #minecraft:is_deep_ocean",
                    "minecraft:has_structure/monument: #minecraft:is_deep_ocean",
                ],
            ),
        ];
        for (dropped, blamed) in cases {
            let mut bundle = closure_tag_fixture();
            bundle.remove(*dropped);
            let message =
                validate_bedrock_tag_bundle(&bundle, REQUIRED_BIOME_TAGS)
                    .unwrap_err()
                    .to_string();
            assert!(
                message.contains("unresolved biome tag entries"),
                "{dropped}: {message}"
            );
            for pair in *blamed {
                assert_eq!(message.matches(pair).count(), 1, "{dropped}: {message}");
            }
        }
        // Bound-but-empty closure: dependents built only
        // from it are empty too, and both are blamed in
        // required order — an empty `is_beach` cannot pass
        // by hiding behind a non-empty-looking dependent.
        let mut bundle = closure_tag_fixture();
        bundle.insert("minecraft:is_beach".into(), r#"{"values":[]}"#.into());
        let message = validate_bedrock_tag_bundle(
            &bundle,
            &[
                "minecraft:is_beach",
                "minecraft:has_structure/buried_treasure",
                "minecraft:has_structure/shipwreck_beached",
            ],
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: \
             minecraft:is_beach: empty, \
             minecraft:has_structure/buried_treasure: empty, \
             minecraft:has_structure/shipwreck_beached: empty",
            "{message}"
        );
        // Empty deep-ocean closure, but `is_ocean` keeps
        // its plain members: only the closure and its
        // pure dependent are blamed, `is_ocean` is not —
        // emptiness propagates through nesting, not
        // sideways into a tag with members of its own.
        let mut bundle = closure_tag_fixture();
        bundle.insert(
            "minecraft:is_deep_ocean".into(),
            r#"{"values":[]}"#.into(),
        );
        let message = validate_bedrock_tag_bundle(
            &bundle,
            &[
                "minecraft:is_deep_ocean",
                "minecraft:has_structure/monument",
                "minecraft:is_ocean",
            ],
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: \
             minecraft:is_deep_ocean: empty, \
             minecraft:has_structure/monument: empty",
            "{message}"
        );
    }

    #[test]
    fn each_closure_dependent_removal_detected_and_uniquely_required() {
        // Gap: closure removal was only pinned as each
        // expected `dependent: #closure` pair occurring once
        // in the 7-tag fixture (extra blame would pass), and
        // dependent removal only in the placeholder bundle
        // where dependents nest nothing. Pin both directions
        // on a full bundle whose dependents really nest the
        // closure tags: baseline passes, so each single
        // removal/emptying below is the sole defect and its
        // blame must be exact and unique. Placeholder plains
        // for every required tag, overlaid with the closure
        // fixture; no vanilla membership is claimed.
        let mut complete: BTreeMap<String, String> = REQUIRED_BIOME_TAGS
            .iter()
            .map(|tag| {
                (
                    (*tag).to_string(),
                    r#"{"values":["minecraft:plains"]}"#.to_string(),
                )
            })
            .collect();
        complete.extend(closure_tag_fixture());
        assert!(validate_required_bedrock_tag_bundle(&complete).is_ok());
        assert!(!BiomeTagBlockerContract::CURRENT.is_live());

        // The unique dependents across the closure table,
        // pinned literally: a dependent dropped from (or
        // added to) the table fails here even if every
        // removal below still errors.
        let dependents: BTreeSet<&str> = REQUIRED_TAG_CLOSURE_DEPENDENTS
            .iter()
            .flat_map(|(_, dependents)| dependents.iter().copied())
            .collect();
        assert_eq!(
            dependents,
            BTreeSet::from([
                "minecraft:has_structure/buried_treasure",
                "minecraft:has_structure/monument",
                "minecraft:has_structure/shipwreck",
                "minecraft:has_structure/shipwreck_beached",
                "minecraft:is_ocean",
            ])
        );

        // Removing a closure tag blames exactly the tags
        // broken by it, each once, nothing else: the blamed
        // set is the transitive closure over the table, so
        // a dependent the fixture does not actually nest
        // (or an extra tag nesting the closure) is caught,
        // not just a missing expected pair. Transitive,
        // because `TagDefinitions::build` (vanilla/Horizon
        // semantics) invalidates a tag whose required
        // nested tag itself failed to build: dropping
        // `is_deep_ocean` also breaks `is_ocean`, so
        // `shipwreck: #minecraft:is_ocean` is blamed too,
        // not only the direct `dependent: #is_deep_ocean`
        // pairs.
        for (closure, _) in REQUIRED_TAG_CLOSURE_DEPENDENTS {
            let mut bundle = complete.clone();
            assert!(bundle.remove(*closure).is_some(), "{closure}");
            let message = validate_required_bedrock_tag_bundle(&bundle)
                .unwrap_err()
                .to_string();
            let blamed: Vec<&str> = message
                .split_once("unresolved biome tag entries: ")
                .unwrap_or_else(|| panic!("{closure}: {message}"))
                .1
                .split(", ")
                .collect();
            let mut expected: BTreeSet<String> = BTreeSet::new();
            let mut broken: BTreeSet<&str> = BTreeSet::from([*closure]);
            loop {
                let mut grew = false;
                for (nested, dependents) in REQUIRED_TAG_CLOSURE_DEPENDENTS {
                    if broken.contains(nested) {
                        for &dependent in *dependents {
                            expected
                                .insert(format!("{dependent}: #{nested}"));
                            grew |= broken.insert(dependent);
                        }
                    }
                }
                if !grew {
                    break;
                }
            }
            assert_eq!(blamed.len(), expected.len(), "{closure}: {message}");
            assert_eq!(
                blamed
                    .iter()
                    .map(|pair| pair.to_string())
                    .collect::<BTreeSet<_>>(),
                expected,
                "{closure}: {message}"
            );
        }

        // Each dependent is itself uniquely required with
        // nesting present: removing it fails naming only it
        // (or, for `is_ocean`, only the one tag nesting it),
        // and emptying it fails as exactly its own `empty`
        // -- a dependent silently covered by its closure tag
        // or a sibling would pass neither.
        for dependent in dependents {
            assert!(REQUIRED_BIOME_TAGS.contains(&dependent), "{dependent}");
            let mut removed = complete.clone();
            assert!(removed.remove(dependent).is_some(), "{dependent}");
            let message = validate_required_bedrock_tag_bundle(&removed)
                .unwrap_err()
                .to_string();
            if dependent == "minecraft:is_ocean" {
                // Also a closure key: its sole dependent nests
                // it, so removal surfaces as that one
                // unresolved pair, not missing-tag blame.
                assert_eq!(
                    message
                        .split_once("unresolved biome tag entries: ")
                        .unwrap_or_else(|| panic!("{message}"))
                        .1,
                    "minecraft:has_structure/shipwreck: #minecraft:is_ocean",
                    "{message}"
                );
            } else {
                assert_eq!(
                    message,
                    format!(
                        "biome tag bundle incomplete: \
                         {dependent}: missing or unresolved"
                    ),
                    "{dependent}"
                );
            }
            let mut emptied = complete.clone();
            emptied.insert(
                dependent.to_string(),
                r#"{"values":[]}"#.to_string(),
            );
            let message = validate_required_bedrock_tag_bundle(&emptied)
                .unwrap_err()
                .to_string();
            assert_eq!(
                message,
                format!("biome tag bundle incomplete: {dependent}: empty"),
                "{dependent}"
            );
        }
    }

    #[test]
    fn closure_dependent_remove_subtracts_locally_only() {
        // A dependent that nests a closure tag and then
        // `remove`s one inherited member must shrink only
        // itself: the closure tag and sibling dependents
        // nesting it keep the full set. Pins against an
        // aliased/shared-set expansion where the removal
        // mutates the closure set every dependent shares
        // (beach 16, snowy_beach 26 in the fixture).
        let mut bundle = closure_tag_fixture();
        bundle.insert(
            "minecraft:has_structure/buried_treasure".into(),
            r##"{"values":["#minecraft:is_beach"],"remove":["minecraft:snowy_beach"]}"##
                .into(),
        );
        let predicate = validate_bedrock_tag_bundle(
            &bundle,
            &[
                "minecraft:is_beach",
                "minecraft:has_structure/buried_treasure",
                "minecraft:has_structure/shipwreck_beached",
            ],
        )
        .unwrap();
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:has_structure/buried_treasure""##)
                .unwrap(),
            BTreeSet::from([16])
        );
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(r##""#minecraft:is_beach""##)
                .unwrap(),
            BTreeSet::from([16, 26])
        );
        assert_eq!(
            *predicate
                .resolve_bedrock_ids(
                    r##""#minecraft:has_structure/shipwreck_beached""##
                )
                .unwrap(),
            BTreeSet::from([16, 26])
        );
        assert!(!predicate
            .contains_bedrock(r##""#minecraft:has_structure/buried_treasure""##, 26)
            .unwrap());
        assert!(predicate
            .contains_bedrock(r##""#minecraft:has_structure/shipwreck_beached""##, 26)
            .unwrap());
        // Exhaustive membership for ALL seven closure /
        // dependent tags in this mutated bundle, not just
        // the three spot-checked above: the local `remove`
        // must not leak into the remaining tags either
        // (`is_deep_ocean`, `is_ocean`, monument,
        // shipwreck), and no tag may gain or lose a member
        // anywhere in the Bedrock snapshot table. Only
        // buried_treasure shrinks ({16}); every other tag
        // answers exactly its unmutated fixture set for
        // every snapshot id, and nothing outside the table
        // (near-miss variant ids 10/15/17/41 included).
        let expected: [(&str, &[i32]); 7] = [
            ("minecraft:is_beach", &[16, 26]),
            ("minecraft:is_deep_ocean", &[24, 43, 45, 47]),
            (
                "minecraft:is_ocean",
                &[0, 24, 40, 42, 43, 44, 45, 46, 47],
            ),
            ("minecraft:has_structure/buried_treasure", &[16]),
            (
                "minecraft:has_structure/shipwreck_beached",
                &[16, 26],
            ),
            (
                "minecraft:has_structure/monument",
                &[24, 43, 45, 47],
            ),
            (
                "minecraft:has_structure/shipwreck",
                &[0, 16, 24, 26, 40, 42, 43, 44, 45, 46, 47],
            ),
        ];
        for (tag, members) in expected {
            let members: BTreeSet<i32> =
                members.iter().copied().collect();
            assert_eq!(
                *predicate
                    .resolve_bedrock_ids(&format!(r##""#{tag}""##))
                    .unwrap(),
                members,
                "{tag} resolved set after local remove"
            );
            for (id, name) in crate::biome_params::BEDROCK_BIOME_NAMES {
                assert_eq!(
                    predicate
                        .contains_bedrock(
                            &format!(r##""#{tag}""##),
                            *id,
                        )
                        .unwrap(),
                    members.contains(id),
                    "{tag} vs {id} {name} after local remove"
                );
            }
            for id in [-1, 10, 15, 17, 41, 49, 50, 128, i32::MAX] {
                assert!(
                    !predicate
                        .contains_bedrock(
                            &format!(r##""#{tag}""##),
                            id,
                        )
                        .unwrap(),
                    "{tag} vs outside-table {id} after local remove"
                );
            }
        }
    }

    #[test]
    fn canonical_required_tag_accepts_only_plain_identifiers() {
        for (input, expected) in [
            ("is_mountain", "minecraft:is_mountain"),
            // Empty namespace canonicalises like bare, matching
            // canonical_name / the vendored identifier rules
            // (tag-file keys and `#tag` entries already do).
            (":is_mountain", "minecraft:is_mountain"),
            (
                "has_structure/buried_treasure",
                "minecraft:has_structure/buried_treasure",
            ),
            (
                ":has_structure/buried_treasure",
                "minecraft:has_structure/buried_treasure",
            ),
            (
                "minecraft:has_structure/trail_ruins",
                "minecraft:has_structure/trail_ruins",
            ),
            ("example:is_mountain", "example:is_mountain"),
            (
                "example-1:is_mountain.v2-x_y",
                "example-1:is_mountain.v2-x_y",
            ),
        ] {
            assert_eq!(
                canonical_required_tag(input).as_deref(),
                Some(expected),
                "{input}"
            );
        }
        // The empty-namespace spelling is the same required
        // tag for duplicate detection, and validates against a
        // bundle keyed with that same spelling.
        let message = validate_bedrock_tag_bundle(
            &BTreeMap::new(),
            &["is_mountain", ":is_mountain"],
        )
        .unwrap_err()
        .to_string();
        assert!(
            message.contains("minecraft:is_mountain: duplicate required tag"),
            "{message}"
        );
        let bundle = BTreeMap::from([(
            ":is_badlands".into(),
            r#"{"values":["minecraft:desert"]}"#.into(),
        )]);
        assert!(validate_bedrock_tag_bundle(&bundle, &[":is_badlands"]).is_ok());
        // Dot segments, empty segments and any non-identifier
        // byte are rejected, so a required string can never
        // resolve as a different holder set than it names.
        for invalid in [
            "minecraft:has_structure/../is_mountain",
            "minecraft:./is_mountain",
            "minecraft:../is_mountain",
            "/is_mountain",
            "minecraft//is_mountain",
            "minecraft:is\\mountain",
            "minecraft:is\tmountain",
            "minecraft:is\nmountain",
            "minecraft:is_montaña",
            "example:/is_mountain",
            "example:is_mountain/",
        ] {
            assert_eq!(canonical_required_tag(invalid), None, "{invalid:?}");
        }
        // A valid non-minecraft required tag is reported under
        // its own canonical name when unbound — never silently
        // remapped onto the minecraft tag of the same path.
        let message = validate_bedrock_tag_bundle(&BTreeMap::new(), &["example:is_mountain"])
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("example:is_mountain: missing or unresolved"),
            "{message}"
        );
    }

    #[test]
    fn validate_required_list_rejected_before_bundle_is_parsed() {
        // Required-list defects win over a malformed bundle:
        // a broken contract cannot hide behind bundle errors,
        // and the bundle is never half-validated.
        let malformed =
            BTreeMap::from([("minecraft:is_mountain".into(), "not json".into())]);
        let cases: &[(&[&str], &str)] = &[
            (&[], "no required tags"),
            (&["#minecraft:is_mountain"], "invalid required tag name"),
            (
                &["is_mountain", "minecraft:is_mountain"],
                "duplicate required tag",
            ),
        ];
        for (required, needle) in cases {
            let message = validate_bedrock_tag_bundle(&malformed, required)
                .unwrap_err()
                .to_string();
            assert!(message.contains(needle), "{message} missing {needle}");
            assert!(message.contains("biome tag bundle incomplete"), "{message}");
        }
        // An unrelated bound tag does not satisfy a required
        // one.
        let unrelated =
            BTreeMap::from([("minecraft:unrelated".into(), r#"{"values":[]}"#.into())]);
        let message = validate_bedrock_tag_bundle(&unrelated, &["minecraft:is_mountain"])
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("minecraft:is_mountain: missing or unresolved"),
            "{message}"
        );
        // A required tag whose only entry is an unresolved
        // nested tag fails construction instead of validating
        // as bound-but-empty.
        let unresolved = BTreeMap::from([(
            "minecraft:is_mountain".into(),
            r##"{"values":["#minecraft:absent"]}"##.into(),
        )]);
        let message = validate_bedrock_tag_bundle(&unresolved, &["minecraft:is_mountain"])
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("unresolved biome tag entries"),
            "{message}"
        );
    }

    #[test]
    fn validate_bundle_aggregates_all_failures_in_required_order() {
        // Documented contract: ALL failures are listed in
        // one error so the data lane sees the whole gap at
        // construction, not one tag per retry. The single-
        // omission pins above cannot catch a refactor that
        // returns on the first failure, drops later ones, or
        // reports them in bundle (BTreeMap) order instead of
        // required-list order. Required order here is the
        // reverse of alphabetical for the two failures
        // (is_ocean before is_mountain), and a valid tag
        // sits between them: it must not be blamed, and
        // neither failure may be duplicated or swallowed.
        let bundle = BTreeMap::from([
            ("minecraft:is_ocean".into(), r#"{"values":[]}"#.into()),
            (
                "minecraft:is_badlands".into(),
                r#"{"values":["minecraft:badlands"]}"#.into(),
            ),
            // minecraft:is_mountain deliberately absent.
        ]);
        let message = validate_bedrock_tag_bundle(
            &bundle,
            &[
                "minecraft:is_ocean",
                "minecraft:is_badlands",
                "minecraft:is_mountain",
            ],
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: \
             minecraft:is_ocean: empty, \
             minecraft:is_mountain: missing or unresolved",
            "{message}"
        );
        // Same aggregation on the required-list leg: an
        // invalid name AND a duplicate canonical name are
        // both reported in one error, in input order,
        // instead of the first defect masking the second.
        let message = validate_bedrock_tag_bundle(
            &BTreeMap::new(),
            &["#minecraft:is_ocean", "is_mountain", ":is_mountain"],
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            message,
            "biome tag bundle incomplete: \
             \"#minecraft:is_ocean\": invalid required tag name, \
             minecraft:is_mountain: duplicate required tag",
            "{message}"
        );
    }

    #[test]
    fn tag_blocker_contract_out_of_order_legs_are_violations() {
        // Each leg claimed without its prerequisite is named,
        // and none of these states is live or coherent. (This
        // module's tests can build literals; outside this
        // file the fields are private and only CURRENT /
        // default() are reachable.)
        let phone_only = BiomeTagBlockerContract {
            phone_verified: true,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert_eq!(
            phone_only.violations(),
            vec!["phone_verified_without_local_duplicates_deleted"]
        );
        assert!(!phone_only.is_coherent());
        assert!(!phone_only.is_live());

        let skipped = BiomeTagBlockerContract {
            shared_predicate_built: true,
            structure_call_sites: true,
            local_duplicates_deleted: true,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert_eq!(
            skipped.violations(),
            vec![
                "shared_predicate_built_without_tag_data_shipped",
                "local_duplicates_deleted_without_ore_gate_call_sites",
            ]
        );
        assert!(!skipped.is_live());

        let unmounted_data = BiomeTagBlockerContract {
            mounted: false,
            tag_data_shipped: true,
            ..BiomeTagBlockerContract::default()
        };
        assert_eq!(
            unmounted_data.violations(),
            vec!["tag_data_shipped_without_mounted"]
        );

        // Every leg claimed except the mount is still not
        // live: `is_live` needs no violations, not merely an
        // empty `missing` list apart from `mounted`. The
        // explicit ore leg is not named here — its
        // prerequisite (the mountain gate) is claimed.
        let unmounted_all = BiomeTagBlockerContract {
            mounted: false,
            mountain_explicit_gate_live: true,
            explicit_ore_gates_live: true,
            explicit_structure_predicate_live: true,
            tag_data_shipped: true,
            shared_predicate_built: true,
            structure_call_sites: true,
            ore_gate_call_sites: true,
            local_duplicates_deleted: true,
            phone_verified: true,
        };
        assert_eq!(unmounted_all.missing(), vec!["mounted"]);
        assert_eq!(
            unmounted_all.violations(),
            vec![
                "mountain_explicit_gate_live_without_mounted",
                "explicit_structure_predicate_live_without_mounted",
                "tag_data_shipped_without_mounted",
            ]
        );
        assert!(!unmounted_all.is_coherent());
        assert!(!unmounted_all.is_live());

        // The explicit ore gates cannot precede the mountain
        // gate they generalize.
        let ore_before_mountain = BiomeTagBlockerContract {
            mountain_explicit_gate_live: false,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert_eq!(
            ore_before_mountain.violations(),
            vec!["explicit_ore_gates_live_without_mountain_explicit_gate_live"]
        );
        assert!(!ore_before_mountain.is_live());

        // Both call sites claimed before the shared predicate
        // exists are each named, in wiring order, even with
        // tag data already shipped.
        let call_sites_first = BiomeTagBlockerContract {
            tag_data_shipped: true,
            structure_call_sites: true,
            ore_gate_call_sites: true,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert_eq!(
            call_sites_first.violations(),
            vec![
                "structure_call_sites_without_shared_predicate_built",
                "ore_gate_call_sites_without_shared_predicate_built",
            ]
        );
        assert!(!call_sites_first.is_coherent());

        // Deleting duplicates needs BOTH call sites: with
        // only the ore site switched, the structure leg is
        // the one named (mirror of `skipped` above).
        let deleted_before_structure = BiomeTagBlockerContract {
            tag_data_shipped: true,
            shared_predicate_built: true,
            ore_gate_call_sites: true,
            local_duplicates_deleted: true,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert_eq!(
            deleted_before_structure.violations(),
            vec!["local_duplicates_deleted_without_structure_call_sites"]
        );
        assert!(!deleted_before_structure.is_live());

        // In-order partial progress is coherent, just not live;
        // the all-landed state is both.
        let in_order = BiomeTagBlockerContract {
            tag_data_shipped: true,
            shared_predicate_built: true,
            structure_call_sites: true,
            ..BiomeTagBlockerContract::CURRENT
        };
        assert!(in_order.is_coherent());
        assert!(!in_order.is_live());
        assert_eq!(
            in_order.missing(),
            vec!["ore_gate_call_sites", "local_duplicates_deleted", "phone_verified"]
        );
        assert!(BiomeTagBlockerContract::default().is_coherent());
    }

    #[test]
    fn tag_blocker_contract_exhaustive_over_all_leg_combinations() {
        // Sampled states above cannot catch a leg wired to
        // the wrong prerequisite (or a getter/missing entry
        // swapped with its neighbour): enumerate all 2^10
        // leg combinations against the literal wiring table.
        // Leg order is the documented wiring order.
        let legs = [
            "mounted",
            "mountain_explicit_gate_live",
            "explicit_ore_gates_live",
            "explicit_structure_predicate_live",
            "tag_data_shipped",
            "shared_predicate_built",
            "structure_call_sites",
            "ore_gate_call_sites",
            "local_duplicates_deleted",
            "phone_verified",
        ];
        // (leg, prerequisite) index pairs, in violation
        // report order; deleting duplicates needs both call
        // sites, hence two entries for leg 8.
        let rules: [(usize, usize); 10] = [
            (1, 0),
            (2, 1),
            (3, 0),
            (4, 0),
            (5, 4),
            (6, 5),
            (7, 5),
            (8, 6),
            (8, 7),
            (9, 8),
        ];
        for mask in 0u32..(1 << legs.len()) {
            let on = |i: usize| mask & (1 << i) != 0;
            let contract = BiomeTagBlockerContract {
                mounted: on(0),
                mountain_explicit_gate_live: on(1),
                explicit_ore_gates_live: on(2),
                explicit_structure_predicate_live: on(3),
                tag_data_shipped: on(4),
                shared_predicate_built: on(5),
                structure_call_sites: on(6),
                ore_gate_call_sites: on(7),
                local_duplicates_deleted: on(8),
                phone_verified: on(9),
            };
            let getters = [
                contract.mounted(),
                contract.mountain_explicit_gate_live(),
                contract.explicit_ore_gates_live(),
                contract.explicit_structure_predicate_live(),
                contract.tag_data_shipped(),
                contract.shared_predicate_built(),
                contract.structure_call_sites(),
                contract.ore_gate_call_sites(),
                contract.local_duplicates_deleted(),
                contract.phone_verified(),
            ];
            for i in 0..legs.len() {
                assert_eq!(getters[i], on(i), "mask {mask:#x} getter {}", legs[i]);
            }
            let expected_missing: Vec<&str> = legs
                .iter()
                .enumerate()
                .filter(|(i, _)| !on(*i))
                .map(|(_, leg)| *leg)
                .collect();
            assert_eq!(contract.missing(), expected_missing, "mask {mask:#x}");
            let expected_violations: Vec<String> = rules
                .iter()
                .filter(|(leg, prereq)| on(*leg) && !on(*prereq))
                .map(|(leg, prereq)| format!("{}_without_{}", legs[*leg], legs[*prereq]))
                .collect();
            assert_eq!(
                contract.violations(),
                expected_violations,
                "mask {mask:#x}"
            );
            assert_eq!(
                contract.is_coherent(),
                expected_violations.is_empty(),
                "mask {mask:#x}"
            );
            // Live is exactly the all-landed state: no
            // partial or out-of-order claim can pass, and
            // the complete claim is not blocked either.
            assert_eq!(
                contract.is_live(),
                mask == (1 << legs.len()) - 1,
                "mask {mask:#x}"
            );
        }
    }

    #[test]
    fn mountain_ore_set_membership_is_independent_and_exact() {
        // Independent pin: the literal ids/names below are the
        // expected membership, written out in the test — never
        // derived from the mountain base/extra consts or from
        // another production set (no circular comparison).
        // Every entry point is checked against the literal.
        let expected: [i32; 10] =
            [3, 34, 131, 182, 183, 184, 185, 186, 189, 192];
        let expected_pairs: [(i32, &str); 10] = [
            (3, "windswept_hills"),
            (34, "windswept_forest"),
            (131, "windswept_gravelly_hills"),
            (182, "jagged_peaks"),
            (183, "frozen_peaks"),
            (184, "snowy_slopes"),
            (185, "grove"),
            (186, "meadow"),
            (189, "stony_peaks"),
            (192, "cherry_grove"),
        ];
        // Provenance: each id really carries that name in the
        // single Bedrock name table, checked independently of
        // how the production set is constructed.
        for (id, name) in expected_pairs {
            assert!(
                crate::biome_params::BEDROCK_BIOME_NAMES
                    .iter()
                    .any(|pair| *pair == (id, name)),
                "provenance {id} {name}"
            );
        }
        let fresh = explicit_mountain_ore_set().unwrap();
        assert_eq!(fresh.iter().collect::<Vec<_>>(), expected);
        assert_eq!(fresh.len(), 10);
        let cached = cached_explicit_ore_gate_set("mountains").unwrap();
        assert_eq!(cached.iter().collect::<Vec<_>>(), expected);
        // Exhaustive sweep: fresh, cached and the ore-loop
        // gate each answer exactly `expected` membership,
        // including neighbours and the i32 extremes.
        for biome in (-2..=210).chain([i32::MIN, i32::MAX]) {
            let member = expected.contains(&biome);
            assert_eq!(fresh.contains(biome), member, "fresh {biome}");
            assert_eq!(cached.contains(biome), member, "cached {biome}");
            assert_eq!(
                explicit_ore_gate_allows(Some("mountains"), biome),
                member,
                "gate {biome}"
            );
        }
        // Mountain-sounding and adjacent non-members stay out.
        for biome in [2, 4, 13, 19, 21, 33, 35, 163, 181, 187, 188, 190, 191, 193] {
            assert!(!fresh.contains(biome), "non-member {biome}");
            assert!(
                !explicit_ore_gate_allows(Some("mountains"), biome),
                "gate non-member {biome}"
            );
        }
        // Centre-gate output effect: filtering chunk-centre
        // biomes (what the ore loop does) keeps all 10 members
        // and drops every non-member centre, in order.
        let centres = [
            1, 3, 13, 34, 37, 131, 163, 182, 183, 184, 185, 186, 189, 191,
            192, 193,
        ];
        assert_eq!(
            centres
                .iter()
                .copied()
                .filter(|b| explicit_ore_gate_allows(Some("mountains"), *b))
                .collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn is_mountain_tag_set_resolves_exactly_and_is_not_the_ore_gate() {
        // The Java-shaped `#minecraft:is_mountain` set (6):
        // jagged_peaks=182, frozen_peaks=183,
        // snowy_slopes=184, meadow=186, stony_peaks=189,
        // cherry_grove=192 — grove=185 is filed under
        // is_forest there, and the windswept trio is absent.
        // Resolving that tag through the bundle validator
        // must yield exactly those ids under every canonical
        // spelling, and must NOT silently widen to the
        // explicit mountain ore gate (which adds exactly
        // 3/34/131/185 for emerald/infested placement).
        let files = BTreeMap::from([(
            "minecraft:is_mountain".into(),
            r#"{"values":["minecraft:jagged_peaks","minecraft:frozen_peaks","minecraft:snowy_slopes","minecraft:meadow","minecraft:stony_peaks","minecraft:cherry_grove"]}"#
                .into(),
        )]);
        let predicate =
            validate_bedrock_tag_bundle(&files, &["is_mountain"]).unwrap();
        let expected = [182, 183, 184, 186, 189, 192];
        for holder in [
            r##""#minecraft:is_mountain""##,
            r##""#is_mountain""##,
            r##""#:is_mountain""##,
        ] {
            let set = predicate.bedrock_set(holder).unwrap();
            assert_eq!(set.iter().collect::<Vec<_>>(), expected, "{holder}");
            assert_eq!(set.len(), expected.len(), "{holder}");
            assert_eq!(
                *predicate.resolve_bedrock_ids(holder).unwrap(),
                BTreeSet::from(expected),
                "{holder}"
            );
            for biome in expected {
                assert!(
                    predicate.contains_bedrock(holder, biome).unwrap(),
                    "{holder} member {biome}"
                );
            }
            // Ore-gate-only and mountain-sounding non-members.
            for biome in [3, 13, 20, 34, 163, 185] {
                assert!(
                    !predicate.contains_bedrock(holder, biome).unwrap(),
                    "{holder} non-member {biome}"
                );
            }
        }
        // A foreign namespace is a different, unbound tag —
        // never folded into `minecraft:is_mountain`.
        assert!(predicate
            .bedrock_set(r##""#example:is_mountain""##)
            .is_err());
        // Exact relation to the explicit ore gate: strict
        // subset, extra membership exactly the pinned four.
        let tag = predicate
            .bedrock_set(r##""#minecraft:is_mountain""##)
            .unwrap();
        let ore = explicit_mountain_ore_set().unwrap();
        assert!(tag.iter().all(|biome| ore.contains(biome)));
        assert_eq!(
            ore.iter()
                .filter(|biome| !tag.contains(*biome))
                .collect::<Vec<_>>(),
            vec![3, 34, 131, 185]
        );
        // No fallback: with no tag data bound, resolving
        // is_mountain errors instead of answering from the
        // explicit ore set, even though that gate is live.
        let unbound =
            BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        assert!(unbound
            .bedrock_set(r##""#minecraft:is_mountain""##)
            .is_err());
        assert!(explicit_ore_gate_allows(Some("mountains"), 186));
        assert!(
            validate_bedrock_tag_bundle(&BTreeMap::new(), &["is_mountain"])
                .is_err()
        );
    }

    #[test]
    fn explicit_ore_sets_pin_exact_gate_membership_and_output() {
        // Output effect: filtering centre biomes through each
        // gate (what the ore loop does) keeps exactly these.
        let mountain = explicit_mountain_ore_set().unwrap();
        assert_eq!(
            mountain.iter().collect::<Vec<_>>(),
            vec![3, 34, 131, 182, 183, 184, 185, 186, 189, 192]
        );
        let badlands = explicit_badlands_ore_set().unwrap();
        assert_eq!(badlands.iter().collect::<Vec<_>>(), vec![37, 38, 39, 165]);
        let centres = [1, 2, 3, 37, 39, 165, 182, 189, 192];
        assert_eq!(
            centres.iter().copied().filter(|b| mountain.contains(*b)).collect::<Vec<_>>(),
            vec![3, 182, 189, 192]
        );
        assert_eq!(
            centres.iter().copied().filter(|b| badlands.contains(*b)).collect::<Vec<_>>(),
            vec![37, 39, 165]
        );
        assert!(mountain.iter().all(|b| !badlands.contains(b)));
        for set in [&mountain, &badlands] {
            assert!(!set.contains(1) && !set.contains(2) && !set.contains(-1));
        }
    }

    #[test]
    fn explicit_ore_sets_membership_is_exact_exhaustively() {
        // Non-circular pin: every entry point (fresh set,
        // cached set, ore-loop gate, badlands helper) is
        // checked against the literal expected ids, not
        // against another production set. Set equality
        // below pins membership for every i32; the sweep
        // additionally drives every entry point over a
        // range far wider than any Bedrock biome id
        // (-512..=1024) plus far-outside and i32-extreme
        // ids, so no entry point can special-case an id
        // outside the swept core. Explicit ids only; no
        // tag membership is asserted or invented here.
        let cases: &[(&str, &[i32])] = &[
            ("mountains", &[3, 34, 131, 182, 183, 184, 185, 186, 189, 192]),
            ("badlands", &[37, 38, 39, 165]),
        ];
        for (gate, expected) in cases {
            let fresh = match *gate {
                "mountains" => explicit_mountain_ore_set().unwrap(),
                "badlands" => explicit_badlands_ore_set().unwrap(),
                _ => unreachable!(),
            };
            let cached = cached_explicit_ore_gate_set(gate).unwrap();
            assert_eq!(cached, &fresh, "{gate}");
            assert_eq!(fresh.len(), expected.len(), "{gate}");
            assert!(!fresh.is_empty(), "{gate}");
            assert_eq!(
                &**fresh.as_set(),
                &expected.iter().copied().collect::<BTreeSet<_>>(),
                "{gate}"
            );
            // Strictly ascending: sorted, no duplicates.
            assert!(
                fresh
                    .iter()
                    .collect::<Vec<_>>()
                    .windows(2)
                    .all(|w| w[0] < w[1]),
                "{gate}"
            );
            for biome in (-512..=1024).chain([
                i32::MIN,
                i32::MIN + 1,
                -100_000,
                100_000,
                i32::MAX - 1,
                i32::MAX,
            ]) {
                let member = expected.contains(&biome);
                assert_eq!(fresh.contains(biome), member, "{gate} biome={biome}");
                assert_eq!(cached.contains(biome), member, "{gate} biome={biome}");
                assert_eq!(
                    explicit_ore_gate_allows(Some(gate), biome),
                    member,
                    "{gate} biome={biome}"
                );
                if *gate == "badlands" {
                    assert_eq!(
                        explicit_badlands_biome_contains(biome),
                        member,
                        "badlands helper biome={biome}"
                    );
                }
            }
        }
        // The two ore gates are disjoint, member by member.
        let mountains = explicit_mountain_ore_set().unwrap();
        let badlands = explicit_badlands_ore_set().unwrap();
        assert!(mountains.iter().all(|b| !badlands.contains(b)));
        assert!(badlands.iter().all(|b| !mountains.contains(b)));
        // Gate names are exact: near-miss spellings and
        // tag-style names are unknown gates (fail closed),
        // never aliases for either ore set.
        for gate in [
            "mountain",
            "Mountains",
            "Badlands",
            "is_mountain",
            "is_badlands",
            " badlands",
            "mountains ",
        ] {
            assert!(cached_explicit_ore_gate_set(gate).is_none(), "{gate}");
            for biome in [3, 37, 39, 165, 192] {
                assert!(
                    !explicit_ore_gate_allows(Some(gate), biome),
                    "{gate} biome={biome}"
                );
            }
        }
    }

    #[test]
    fn explicit_ore_gates_production_called_in_worldgen_source() {
        // Source pin for the header/contract ore claim:
        // every ore entry point must be called from
        // production `src/worldgen.rs` (before its main
        // `mod tests`), not merely defined here, and the
        // deleted local duplicates must stay deleted.
        // Whitespace is stripped so single-line and
        // multi-line call formatting both match; the
        // needles carry call shape (arguments / `.expect`)
        // so a comment merely naming a function cannot
        // satisfy the pin. Explicit-id wiring only: the
        // tag leg and `is_live` stay false (below).
        let worldgen = include_str!("../worldgen.rs");
        let production = worldgen
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod tests {")
            .next()
            .unwrap_or(worldgen);
        let compact: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        // Ore loop: the one gate check, per candidate
        // position (x, y, z) on a Y-aware sampler (cave
        // biome at depth, surface-column fallback) — not
        // the chunk-centre biome; the centre-only form
        // must not come back as the production check. The
        // sampler runs through the per-chunk quart-cell
        // memo (`ore_gate_biome_cached`, exact because
        // both legs are quart-constant; a miss samples
        // the candidate's own position), so the needle
        // pins the memo layer too, not just the sampler.
        assert!(
            compact.contains(
                "explicit_ore_gate_allows_at(gate,x,y,z,\
                 |px,py,pz|ore_gate_biome_cached(\
                 &mutore_biome_cache,px,py,pz,\
                 |sx,sy,sz|self.cave_biome_at(sx,sy,sz)\
                 .unwrap_or_else(||self.column_at(sx,sz).biome)))"
            ),
            "ore loop does not call explicit_ore_gate_allows_at per position in src/worldgen.rs"
        );
        assert!(
            !compact.contains("explicit_ore_gate_allows(gate,"),
            "centre-only explicit_ore_gate_allows back in src/worldgen.rs ore loop"
        );
        // Surface rules: both badlands slices take the
        // cached set directly (two `.expect` call sites).
        assert!(
            compact
                .matches(
                    "cached_explicit_ore_gate_set(\"badlands\")\
                     .expect(\"badlandsoregateset\")"
                )
                .count()
                >= 2,
            "surface rules do not take cached badlands set in src/worldgen.rs"
        );
        // Non-ore badlands uses answer through the helper.
        assert!(
            compact.contains("explicit_badlands_biome_contains("),
            "explicit_badlands_biome_contains not production-called in src/worldgen.rs"
        );
        // Local duplicates stay deleted: no definition or
        // use of the former mountain list / badlands const
        // (comments naming them carry no call/const shape).
        for duplicate in [
            "fnmountain_ore_biomes(",
            "mountain_ore_biomes(",
            "constBADLAND_BIOMES",
            "BADLAND_BIOMES.contains",
        ] {
            assert!(
                !compact.contains(duplicate),
                "local duplicate {duplicate} back in src/worldgen.rs"
            );
        }
        // Gate inventory is exhaustive and actually
        // exercised: every production batch's gate is one
        // this file answers, and each answered gate is
        // carried by exactly the batches pinned here
        // (badlands gold, mountains emerald + infested,
        // gold_lower_half) — a gate no batch carries, or
        // a batch carrying an unanswered gate, fails.
        let mut counts = std::collections::BTreeMap::new();
        for batch in crate::features::ORE_BATCHES {
            assert!(
                matches!(
                    batch.biome_gate,
                    None | Some("badlands" | "mountains" | "gold_lower_half")
                ),
                "{} gate {:?} not answered by biome_predicate",
                batch.ore,
                batch.biome_gate
            );
            if let Some(gate) = batch.biome_gate {
                *counts.entry(gate).or_insert(0usize) += 1;
            }
        }
        assert_eq!(counts.get("badlands"), Some(&1));
        assert_eq!(counts.get("mountains"), Some(&2));
        assert_eq!(counts.get("gold_lower_half"), Some(&1));
        assert_eq!(counts.len(), 3);
        // Production-called explicit gates only: the
        // vanilla-tag leg is still owed, so not live.
        let current = BiomeTagBlockerContract::CURRENT;
        assert!(current.explicit_ore_gates_live());
        assert!(!current.ore_gate_call_sites());
        assert!(!current.is_live());
    }

    #[test]
    fn badlands_explicit_set_keeps_plateau_39_that_future_tag_set_drops() {
        // Explicit set vs future tag set, distinguished on
        // purpose: today's production set is {37, 38, 39, 165}
        // at every entry point, plateau 39 included, even
        // though 39 is Bedrock-only, absent from the
        // producible-name table, and currently producer-less
        // (see `explicit_badlands_ore_set` docs). The fixture
        // below is the shape of the future vanilla
        // `#minecraft:is_badlands` resolution — Java has no
        // `badlands_plateau` biome, so its members are only
        // {badlands, wooded_badlands, eroded_badlands} — NOT
        // shipped tag data (none exists in tree). It must
        // resolve to {37, 38, 165}: exactly the explicit set
        // minus {39}, nothing else gained or lost. If the tag
        // lane swaps the explicit set for that tag without
        // unioning 39 back in, this test is the record that
        // the swap drops plateau membership deliberately,
        // not equivalently.
        let explicit = explicit_badlands_ore_set().unwrap();
        assert_eq!(explicit.iter().collect::<Vec<_>>(), vec![37, 38, 39, 165]);
        assert!(explicit.contains(39));
        assert!(cached_explicit_ore_gate_set("badlands")
            .is_some_and(|set| set.contains(39)));
        assert!(explicit_ore_gate_allows(Some("badlands"), 39));
        assert!(explicit_badlands_biome_contains(39));

        // 39's absence from the producible table is why it
        // needs the `with_extra` entry: the plain Bedrock
        // snapshot cannot even name it, in a holder list or
        // in a tag file — both error, never silently match
        // nothing. Its three siblings are in the table.
        let table = crate::biome_params::BEDROCK_BIOME_NAMES;
        for (id, name) in [
            (37, "badlands"),
            (38, "wooded_badlands"),
            (165, "eroded_badlands"),
        ] {
            assert!(table.contains(&(id, name)), "{id} {name}");
        }
        assert!(!table.iter().any(|(id, _)| *id == 39));
        assert!(!table.iter().any(|(_, name)| *name == "badlands_plateau"));
        let plain = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        assert!(plain
            .bedrock_set(r#"["minecraft:badlands_plateau"]"#)
            .is_err());
        let plateau_tag = BTreeMap::from([(
            "minecraft:is_badlands".into(),
            r#"{"values":["minecraft:badlands","minecraft:badlands_plateau"]}"#.into(),
        )]);
        assert!(BiomePredicate::from_bedrock_tag_json(&plateau_tag).is_err());

        // Future-tag fixture: resolves through the same
        // constructor the tag lane will use, and differs
        // from the explicit set by exactly {39}.
        let tag_files = BTreeMap::from([(
            "minecraft:is_badlands".into(),
            r#"{"values":["minecraft:badlands","minecraft:wooded_badlands","minecraft:eroded_badlands"]}"#
                .into(),
        )]);
        let future_tag = BiomePredicate::from_bedrock_tag_json(&tag_files)
            .unwrap()
            .bedrock_set(r##""#minecraft:is_badlands""##)
            .unwrap();
        assert_eq!(future_tag.iter().collect::<Vec<_>>(), vec![37, 38, 165]);
        assert!(!future_tag.contains(39));
        assert_eq!(
            explicit
                .as_set()
                .difference(future_tag.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![39],
            "explicit-only members"
        );
        assert_eq!(
            future_tag
                .as_set()
                .difference(explicit.as_set())
                .copied()
                .collect::<Vec<_>>(),
            Vec::<i32>::new(),
            "tag-only members"
        );
        // Exhaustively: the two sets agree on every biome id
        // except 39, where explicit says member, tag says not.
        for biome in (-1..=200).chain([i32::MIN, i32::MAX]) {
            assert_eq!(
                explicit.contains(biome),
                future_tag.contains(biome) || biome == 39,
                "biome={biome}"
            );
        }
    }

    #[test]
    fn badlands_plateau_39_no_natural_producer_but_every_predicate_entry_handles_it() {
        // Producer side, exhaustive over the reachable
        // natural-generation tables: no overworld or nether
        // parameter point targets plateau 39, and it is
        // absent from the overworld-producible name table
        // (the climate pickers behind those points emit
        // only 37/38/165 at T=4, pinned in `biome_params`).
        // So natural generation never emits 39 today.
        for point in crate::biome_params::overworld_points()
            .iter()
            .chain(crate::biome_params::nether_points().iter())
        {
            assert_ne!(point.biome, BADLANDS_PLATEAU_BIOME_ID);
        }
        assert!(!crate::biome_params::BEDROCK_BIOME_NAMES
            .iter()
            .any(|(id, _)| *id == BADLANDS_PLATEAU_BIOME_ID));
        // Removal is still wrong: 39 is a shipped, nameable
        // definition (Bedrock `mesa_plateau`, legacy alias
        // `badlands_plateau`), so operator/config producers
        // (`/fillbiome`, fixed/checkerboard sources,
        // imported columns) CAN place id 39 even though
        // climate generation cannot. Deleting it from the
        // predicate would silently drop those columns out
        // of badlands treatment.
        assert_eq!(BADLANDS_PLATEAU_BIOME_ID, 39);
        assert_eq!(
            crate::biome_params::bedrock_definition_name(39),
            Some("mesa_plateau")
        );
        assert_eq!(
            crate::biome_params::java_alias_bedrock_id(
                "badlands_plateau"
            ),
            Some(39)
        );
        assert_eq!(
            crate::biome_params::bedrock_biome_id_for_name(
                "badlands_plateau"
            ),
            Some(39)
        );
        // The two badlands membership owners must not drift:
        // this module's explicit ore ids and `biome_params`'
        // canonical set are the same four ids, plateau in.
        assert_eq!(EXPLICIT_BADLANDS_ORE_BIOME_IDS, [37, 38, 39, 165]);
        assert_eq!(
            EXPLICIT_BADLANDS_ORE_BIOME_IDS,
            crate::biome_params::BADLANDS_BIOME_IDS
        );
        // Predicate side, exhaustive: EVERY badlands entry
        // point agrees on every id -- fresh set, cached
        // surface set, centre gate, per-position gate, and
        // the non-ore contains helper -- with membership
        // exactly {37, 38, 39, 165}, plateau included.
        let fresh = explicit_badlands_ore_set().unwrap();
        let cached = cached_explicit_ore_gate_set("badlands").unwrap();
        for biome in (-512..=1024).chain([
            i32::MIN,
            i32::MIN + 1,
            -100_000,
            100_000,
            i32::MAX - 1,
            i32::MAX,
        ]) {
            let member = matches!(biome, 37 | 38 | 39 | 165);
            assert_eq!(fresh.contains(biome), member, "biome={biome}");
            assert_eq!(cached.contains(biome), member, "biome={biome}");
            assert_eq!(
                explicit_ore_gate_allows(Some("badlands"), biome),
                member,
                "biome={biome}"
            );
            assert_eq!(
                explicit_ore_gate_allows_at(
                    Some("badlands"),
                    3,
                    64,
                    -5,
                    |_x, _y, _z| biome,
                ),
                member,
                "biome={biome}"
            );
            assert_eq!(
                explicit_badlands_biome_contains(biome),
                member,
                "biome={biome}"
            );
        }
    }

    #[test]
    fn explicit_structure_sets_pin_exact_predicate_membership() {
        // Exact sorted Bedrock ids per structure_predicate
        // biome arm (structures.rs), incl. variant ids 17/22/41
        // absent from BEDROCK_BIOME_NAMES, pillager's
        // 3 (windswept_hills) + 131 (windswept_gravelly_hills),
        // and Bedrock-only snowy_taiga 30 in village+pillager.
        let cases: &[(&str, &[i32])] = &[
            ("village", &[1, 2, 5, 12, 30, 35, 36, 129, 186]),
            ("desert_temple", &[2]),
            ("jungle_temple", &[21, 22, 23, 48]),
            (
                "pillager_outpost",
                &[1, 2, 3, 5, 12, 30, 34, 35, 36, 129, 131, 163, 184, 185, 186, 189],
            ),
            ("woodland_mansion", &[29, 193]),
            ("ocean_monument", &[24, 41, 43, 45, 47]),
            ("ocean_ruin", &[0, 24, 40, 41, 42, 43, 44, 45, 46, 47]),
            ("shipwreck", &[0, 16, 24, 26, 40, 42, 44, 46]),
            ("igloo", &[12, 30, 140, 184]),
            ("witch_hut", &[6, 191]),
            (
                "trail_ruins",
                &[4, 5, 12, 21, 27, 30, 32, 48, 160, 191],
            ),
            ("fossil", &[2, 6, 17]),
            (
                "buried_treasure",
                &[0, 16, 24, 26, 40, 41, 42, 43, 44, 45, 46, 47],
            ),
        ];
        // Coverage is exact, not sampled: the literal cases
        // below are every resolvable structure set, in
        // `EXPLICIT_STRUCTURE_BIOME_NAMES` order — a set added
        // to (or dropped from) production without a literal
        // case here fails, instead of passing unpinned via
        // the composition test's self-derived membership.
        assert_eq!(
            EXPLICIT_STRUCTURE_BIOME_NAMES,
            cases.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            "structure-set cases must cover every structure set exactly"
        );
        for (name, ids) in cases {
            let set = explicit_structure_biome_set(name).unwrap().unwrap();
            assert_eq!(set.len(), ids.len(), "{name}");
            assert!(!set.is_empty(), "{name}");
            assert_eq!(set.iter().collect::<Vec<_>>(), *ids, "{name}");
            // The cached set production actually queries is
            // the same exact membership, not merely equal in
            // size or overlapping.
            let cached = cached_explicit_structure_biome_set(name).unwrap();
            assert_eq!(cached, &set, "{name}");
            assert_eq!(cached.len(), ids.len(), "{name}");
            assert_eq!(cached.iter().collect::<Vec<_>>(), *ids, "{name}");
            // Exact membership, exhaustive over the biome-id
            // range (plus out-of-range sentinels): every id
            // is a member iff it is in the literal list, for
            // both the fresh and the cached set.
            for biome in (-1..=200).chain([i32::MIN, i32::MAX]) {
                assert_eq!(
                    set.contains(biome),
                    ids.contains(&biome),
                    "{name} biome={biome}"
                );
                assert_eq!(
                    cached.contains(biome),
                    ids.contains(&biome),
                    "{name} cached biome={biome}"
                );
            }
        }
        // Output effect: filtering candidate centre biomes
        // (what structure placement does) keeps exactly these.
        let village = explicit_structure_biome_set("village").unwrap().unwrap();
        let centres = [0, 1, 2, 5, 35, 37, 186, 189];
        assert_eq!(
            centres
                .iter()
                .copied()
                .filter(|b| village.contains(*b))
                .collect::<Vec<_>>(),
            vec![1, 2, 5, 35, 186]
        );
        // No explicit holder set for height-only/special/
        // negation arms or unknown names.
        for name in [
            "ruined_portal",
            "ancient_city",
            "mineshaft",
            "trial_chambers",
            "stronghold",
            "",
            "Village",
        ] {
            assert!(explicit_structure_biome_set(name).is_none(), "{name}");
            assert!(cached_explicit_structure_biome_set(name).is_none(), "{name}");
        }
    }

    #[test]
    fn explicit_structure_predicate_matches_pinned_membership_exhaustively() {
        // Composition check only: membership itself is
        // pinned independently against literal ids in
        // `explicit_structure_sets_pin_exact_predicate_membership`
        // above, and the strict height thresholds are pinned
        // against literal boundary outcomes in
        // `explicit_structure_height_gates_pin_strict_threshold_boundaries`
        // below (there are no local arms left to compare to).
        // Name list is exactly the resolvable arms, no dupes.
        let mut names = EXPLICIT_STRUCTURE_BIOME_NAMES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), EXPLICIT_STRUCTURE_BIOME_NAMES.len());
        for name in EXPLICIT_STRUCTURE_BIOME_NAMES {
            assert!(explicit_structure_biome_set(name).is_some(), "{name}");
            // Cached and uncached agree on every biome id.
            let cached = cached_explicit_structure_biome_set(name).unwrap();
            let fresh = explicit_structure_biome_set(name).unwrap().unwrap();
            assert_eq!(cached, &fresh, "{name}");
            for biome in -1..=200 {
                let member = fresh.contains(biome);
                // Height-free arms: predicate == membership at
                // any height; village/pillager add the strict
                // thresholds > 61 / > 63 (at-threshold fails).
                for height in [0, 59, 60, 61, 62, 63, 64, 100] {
                    let expected = match *name {
                        "village" => member && height > 61,
                        "pillager_outpost" => member && height > 63,
                        _ => member,
                    };
                    assert_eq!(
                        explicit_structure_predicate(name, biome, height),
                        expected,
                        "{name} biome={biome} height={height}"
                    );
                }
            }
        }
        // Non-holder-set arms keep their pinned semantics;
        // ruined_portal is strict > 59 (59 fails, 60 passes)
        // at every biome.
        for biome in -1..=200 {
            assert_eq!(
                explicit_structure_predicate("ruined_portal", biome, 59),
                false
            );
            assert!(explicit_structure_predicate("ruined_portal", biome, 60));
            assert_eq!(
                explicit_structure_predicate("ancient_city", biome, 0),
                biome == 190,
                "ancient_city biome={biome}"
            );
            assert_eq!(
                explicit_structure_predicate("mineshaft", biome, 0),
                crate::biome_params::BEDROCK_DEFINITION_BIOMES
                    .iter()
                    .any(|(id, _)| *id == biome)
                    && ![8, 9, 178, 179, 180, 181].contains(&biome),
                "mineshaft biome={biome}"
            );
            assert_eq!(
                explicit_structure_predicate("trial_chambers", biome, 0),
                biome != 190
            );
            assert!(!explicit_structure_predicate("stronghold", biome, 100));
            assert!(!explicit_structure_predicate("", biome, 100));
        }
        assert!(cached_explicit_structure_biome_set("ruined_portal").is_none());
        assert!(cached_explicit_structure_biome_set("trial_chambers").is_none());
    }

    #[test]
    fn explicit_worldgen_biome_sets_pin_membership() {
        // Exact explicit membership of the nine worldgen
        // lists (variant ids 17/19/22/31/33/49 included);
        // explicit ids, NOT vanilla tag membership.
        let cases: &[(&str, &[i32])] = &[
            ("sandy", &[2, 16, 17, 26, 40]),
            ("frozen_ocean", &[46, 47]),
            ("jungle_tag", &[21, 22, 23, 48, 49]),
            ("desert_pair", &[2, 17]),
            ("hay_pile", &[1, 129]),
            ("sweet_berry", &[5, 19]),
            ("cold_sweet_berry", &[30, 31]),
            ("mega_taiga_dead_bush", &[32, 33, 160]),
            ("river_seagrass", &[7, 11]),
        ];
        assert_eq!(
            EXPLICIT_WORLDGEN_BIOME_NAMES,
            cases.iter().map(|(name, _)| *name).collect::<Vec<_>>()
        );
        for (name, ids) in cases {
            let set = explicit_worldgen_biome_set(name).unwrap().unwrap();
            assert_eq!(set.iter().collect::<Vec<_>>(), *ids, "{name}");
            let cached = cached_explicit_worldgen_biome_set(name).unwrap();
            assert_eq!(cached, &set, "{name}");
            for biome in -1..=200 {
                assert_eq!(
                    explicit_worldgen_biome_contains(name, biome),
                    ids.contains(&biome),
                    "{name} biome={biome}"
                );
            }
        }
        // Unknown gates fail closed, never an empty set.
        for name in ["", "Sandy", "is_sandy", "ocean", "badlands", "swamp_pair"] {
            assert!(explicit_worldgen_biome_set(name).is_none(), "{name}");
            assert!(cached_explicit_worldgen_biome_set(name).is_none(), "{name}");
            assert!(!explicit_worldgen_biome_contains(name, 2), "{name}");
        }
    }

    #[test]
    fn explicit_worldgen_set_relations_and_exact_names() {
        // Cross-set behaviour the per-set membership pin
        // above cannot see: subset/disjoint relations the
        // worldgen callers rely on when gates stack (e.g. a
        // desert_pair column is always a sandy column, so
        // the sandy surface leg never needs re-checking),
        // plus exact-name lookup — padded, cased, or
        // namespaced spellings fail closed, never resolve
        // to the bare gate.
        let set = |name: &str| {
            explicit_worldgen_biome_set(name).unwrap().unwrap()
        };
        let sandy = set("sandy");
        let desert = set("desert_pair");
        for biome in -1..=200 {
            if desert.contains(biome) {
                assert!(sandy.contains(biome), "biome={biome}");
            }
        }
        assert_eq!(
            sandy
                .as_set()
                .difference(desert.as_set())
                .copied()
                .collect::<Vec<_>>(),
            vec![16, 26, 40],
            "sandy-only members"
        );
        // Berry gates never overlap: a column takes at most
        // one berry leg. Same for frozen-ocean vs river
        // seagrass.
        for (a, b) in [
            ("sweet_berry", "cold_sweet_berry"),
            ("frozen_ocean", "river_seagrass"),
            ("hay_pile", "sweet_berry"),
        ] {
            let (sa, sb) = (set(a), set(b));
            assert!(
                sa.as_set().is_disjoint(sb.as_set()),
                "{a} overlaps {b}"
            );
        }
        // Cross-API agreement: the witch-hut const is sole
        // owner of {6, 191} (no `swamp_pair` holder), and
        // every hay_pile biome is a village biome (height
        // gate aside).
        let witch_hut = explicit_structure_biome_set("witch_hut")
            .unwrap()
            .unwrap();
        assert_eq!(
            witch_hut.iter().collect::<Vec<_>>(),
            EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS
        );
        assert!(explicit_worldgen_biome_set("swamp_pair").is_none());
        let village = explicit_structure_biome_set("village")
            .unwrap()
            .unwrap();
        for biome in set("hay_pile").iter() {
            assert!(village.contains(biome), "biome={biome}");
        }
        // Exact names only, on both lookup surfaces.
        for name in [
            " sandy",
            "sandy ",
            "SANDY",
            "minecraft:sandy",
            "sandy\n",
        ] {
            assert!(explicit_worldgen_biome_set(name).is_none(), "{name:?}");
            assert!(
                cached_explicit_worldgen_biome_set(name).is_none(),
                "{name:?}"
            );
            assert!(!explicit_worldgen_biome_contains(name, 2), "{name:?}");
        }
        for name in [" village", "village ", "VILLAGE", "minecraft:village"] {
            assert!(
                !explicit_structure_predicate(name, 1, 100),
                "{name:?}"
            );
        }
        // Extreme heights/biomes stay total: no panic, and
        // the strict gates still decide by comparison only.
        assert!(explicit_structure_predicate(
            "village",
            1,
            i32::MAX
        ));
        assert!(!explicit_structure_predicate(
            "village",
            1,
            i32::MIN
        ));
        assert!(!explicit_structure_predicate(
            "ruined_portal",
            i32::MIN,
            i32::MIN
        ));
        assert!(explicit_structure_predicate(
            "trial_chambers",
            i32::MAX,
            i32::MIN
        ));
        assert!(!explicit_structure_predicate(
            "trial_chambers",
            190,
            i32::MAX
        ));
    }

    #[test]
    fn explicit_worldgen_sets_all_production_called_in_worldgen_source() {
        // Source pin for the header/contract 9/9 claim:
        // every listed worldgen gate must be called from
        // production `src/worldgen.rs` (before its main
        // `mod tests`), not merely defined here. Whitespace
        // is stripped so single-line and multi-line call
        // formatting both match; a renamed/deleted caller
        // fails here instead of leaving a stale count.
        // Explicit-id wiring only: tag legs and `is_live`
        // stay false (asserted below, unchanged).
        let worldgen = include_str!("../worldgen.rs");
        let production = worldgen
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod tests {")
            .next()
            .unwrap_or(worldgen);
        let compact: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert_eq!(EXPLICIT_WORLDGEN_BIOME_NAMES.len(), 9);
        for name in EXPLICIT_WORLDGEN_BIOME_NAMES {
            let needle =
                format!("explicit_worldgen_biome_contains(\"{name}\",");
            assert!(
                compact.contains(&needle),
                "{name} not production-called in src/worldgen.rs"
            );
        }
        let current = BiomeTagBlockerContract::CURRENT;
        assert!(!current.tag_data_shipped());
        assert!(!current.shared_predicate_built());
        assert!(!current.structure_call_sites());
        assert!(!current.ore_gate_call_sites());
        assert!(!current.local_duplicates_deleted());
        assert!(!current.phone_verified());
        assert!(!current.is_live());
    }

    #[test]
    fn explicit_ore_gate_allows_matches_ore_loop_checks() {
        let badlands = explicit_badlands_ore_set().unwrap();
        let mountains = explicit_mountain_ore_set().unwrap();
        assert_eq!(cached_explicit_ore_gate_set("badlands"), Some(&badlands));
        assert_eq!(cached_explicit_ore_gate_set("mountains"), Some(&mountains));
        // Non-biome gates are not empty sets: they pass.
        assert!(cached_explicit_ore_gate_set("gold_lower_half").is_none());
        assert!(cached_explicit_ore_gate_set("").is_none());
        for biome in -1..=200 {
            assert_eq!(
                explicit_ore_gate_allows(Some("badlands"), biome),
                badlands.contains(biome),
                "badlands biome={biome}"
            );
            assert_eq!(
                explicit_ore_gate_allows(Some("mountains"), biome),
                mountains.contains(biome),
                "mountains biome={biome}"
            );
            assert!(explicit_ore_gate_allows(Some("gold_lower_half"), biome));
            assert!(explicit_ore_gate_allows(None, biome));
            // Unknown gate fails closed, never ungated ore.
            assert!(!explicit_ore_gate_allows(Some("is_mountain"), biome));
            assert!(!explicit_ore_gate_allows(Some(""), biome));
        }
        // Gate inventory pinned to the production table: a
        // new biome_gate in features.rs fails here until this
        // file answers it, instead of passing ungated.
        for batch in crate::features::ORE_BATCHES {
            assert!(
                matches!(
                    batch.biome_gate,
                    None | Some("badlands" | "mountains" | "gold_lower_half")
                ),
                "{} gate {:?} not answered by biome_predicate",
                batch.ore,
                batch.biome_gate
            );
        }
        // Cached sets are the same allocation across calls.
        assert!(std::ptr::eq(
            cached_explicit_ore_gate_set("badlands").unwrap(),
            cached_explicit_ore_gate_set("badlands").unwrap()
        ));
    }

    #[test]
    fn ore_batches_pin_which_ore_carries_which_gate() {
        // Pairing pin: the inventory pins above count gates
        // (badlands x1, mountains x2, gold_lower_half x1)
        // but never say WHICH batch carries which gate, so
        // swapping gates between batches (emerald gated on
        // badlands, extra gold gated on mountains) or moving
        // the badlands gate onto the ordinary gold batch
        // would keep every count and membership pin green
        // while changing what generates where. Pin the
        // gated batches exactly, in table order, with the
        // Y band that tells the three gold batches apart:
        // only the y 32..=256 extra-gold batch is
        // badlands-gated, emerald + infested stone are the
        // mountains batches, and gold_lower_half rides the
        // deep y -64..=-48 gold batch.
        let gated: Vec<(&str, &str, i32, i32)> =
            crate::features::ORE_BATCHES
                .iter()
                .filter_map(|batch| {
                    batch
                        .biome_gate
                        .map(|gate| (batch.ore, gate, batch.y_lo, batch.y_hi))
                })
                .collect();
        assert_eq!(
            gated,
            vec![
                ("gold_ore", "badlands", 32, 256),
                ("emerald_ore", "mountains", -16, 320),
                ("gold_ore", "gold_lower_half", -64, -48),
                ("infested_stone", "mountains", 0, 64),
            ]
        );
        // Each pinned pairing answers as its gate requires
        // through the production gate entry point: member
        // biome passes, plains 1 fails a biome gate, and
        // the non-biome gold_lower_half passes plains too.
        for batch in crate::features::ORE_BATCHES {
            match batch.biome_gate {
                Some("badlands") => {
                    assert!(explicit_ore_gate_allows(batch.biome_gate, 37));
                    assert!(!explicit_ore_gate_allows(batch.biome_gate, 186));
                    assert!(!explicit_ore_gate_allows(batch.biome_gate, 1));
                }
                Some("mountains") => {
                    assert!(explicit_ore_gate_allows(batch.biome_gate, 186));
                    assert!(!explicit_ore_gate_allows(batch.biome_gate, 37));
                    assert!(!explicit_ore_gate_allows(batch.biome_gate, 1));
                }
                Some("gold_lower_half") => {
                    assert!(explicit_ore_gate_allows(batch.biome_gate, 1));
                    assert!(explicit_ore_gate_allows(batch.biome_gate, 37));
                }
                Some(other) => panic!("unanswered ore gate {other}"),
                None => assert!(explicit_ore_gate_allows(None, 1)),
            }
        }
    }

    #[test]
    fn explicit_structure_height_gates_pin_strict_threshold_boundaries() {
        // Independent boundary pin: every expected outcome
        // below is a literal, derived from neither the
        // production sets nor a recomputed `height > N`
        // formula. (The test this replaces compared
        // `explicit_structure_predicate` against
        // `structures::structure_predicate`, which delegates
        // (position + sampler) to the per-position form
        // answering through it — circular: it could never
        // catch a changed threshold.) Biome 1 (plains) is a
        // member of both the village and pillager_outpost
        // sets and biome 0 (ocean) is a member of neither,
        // per the literal id lists pinned in
        // `explicit_structure_sets_pin_exact_predicate_membership`.
        // Each gate is probed below, exactly at, and above
        // its threshold: village > 61, pillager_outpost
        // > 63, ruined_portal > 59 (strict — at-threshold
        // fails, threshold + 1 is the first passing height).
        let cases: &[(&str, i32, i32, bool)] = &[
            // village, member biome: 60 below, 61 at, 62 above.
            ("village", 1, 60, false),
            ("village", 1, 61, false),
            ("village", 1, 62, true),
            // village, non-member biome: no height rescues it.
            ("village", 0, 62, false),
            ("village", 0, 100, false),
            // pillager_outpost, member: 62 below, 63 at, 64 above.
            ("pillager_outpost", 1, 62, false),
            ("pillager_outpost", 1, 63, false),
            ("pillager_outpost", 1, 64, true),
            // pillager_outpost, non-member: no height rescues it.
            ("pillager_outpost", 0, 64, false),
            ("pillager_outpost", 0, 100, false),
            // ruined_portal, height-only: 58 below, 59 at,
            // 60 above, and the biome never matters.
            ("ruined_portal", 0, 58, false),
            ("ruined_portal", 0, 59, false),
            ("ruined_portal", 0, 60, true),
            ("ruined_portal", 1, 59, false),
            ("ruined_portal", 1, 60, true),
            ("ruined_portal", 190, 59, false),
            ("ruined_portal", 190, 60, true),
        ];
        for (name, biome, height, expected) in cases {
            assert_eq!(
                explicit_structure_predicate(name, *biome, *height),
                *expected,
                "{name} biome={biome} height={height}"
            );
        }
        // Unknown names fail closed even at a height that
        // passes every gate above, in a member biome.
        for name in ["stronghold", "", "Village"] {
            assert!(
                !explicit_structure_predicate(name, 1, 100),
                "{name} must not pass ungated"
            );
        }
        // Inventory pin (kept from the replaced test; this
        // part was not circular): every name in the
        // production STRUCTURES table is answered by exactly
        // one of a holder set or a special arm, so a new
        // structure fails here until it is answered above.
        let mut covered = 0;
        for def in crate::structures::STRUCTURES {
            let holder = cached_explicit_structure_biome_set(def.name).is_some();
            let special = matches!(
                def.name,
                "ruined_portal" | "ancient_city" | "mineshaft" | "trial_chambers"
            );
            assert!(holder ^ special, "{}: holder={holder} special={special}", def.name);
            covered += 1;
        }
        assert_eq!(
            covered,
            EXPLICIT_STRUCTURE_BIOME_NAMES.len() + 4,
            "STRUCTURES table grew/shrank vs answered arms"
        );
    }

    #[test]
    fn explicit_badlands_contains_pins_badland_biomes_membership() {
        // Exact `BADLAND_BIOMES` membership the integrator
        // deletes from worldgen.rs, exhaustive over ids.
        for biome in -1..=200 {
            assert_eq!(
                explicit_badlands_biome_contains(biome),
                matches!(biome, 37 | 38 | 39 | 165),
                "biome={biome}"
            );
        }
    }

    #[test]
    fn explicit_badlands_contains_includes_eroded_badlands_165() {
        // Named pin (wave3): eroded_badlands = 165 must stay
        // in the module's explicit badlands set / helper even
        // if a server-side hot list elsewhere omits it (that
        // omission is the integrator's to fix, not a reason
        // to shrink this set). Neighbours stay out.
        assert!(
            explicit_badlands_biome_contains(165),
            "eroded_badlands (165) dropped from explicit badlands set"
        );
        assert!(explicit_badlands_ore_set().unwrap().contains(165));
        assert!(cached_explicit_ore_gate_set("badlands")
            .is_some_and(|set| set.contains(165)));
        assert!(explicit_ore_gate_allows(Some("badlands"), 165));
        for biome in [36, 40, 164, 166] {
            assert!(
                !explicit_badlands_biome_contains(biome),
                "biome={biome} must not enter the badlands set"
            );
        }
        // Same section, frozen_ocean explicit set: exactly
        // frozen_ocean 46 + deep_frozen_ocean 47, no plain
        // ocean 0 / cold_ocean neighbours.
        assert!(explicit_worldgen_biome_contains("frozen_ocean", 46));
        assert!(explicit_worldgen_biome_contains("frozen_ocean", 47));
        for biome in [0, 10, 45, 48] {
            assert!(
                !explicit_worldgen_biome_contains("frozen_ocean", biome),
                "biome={biome} must not enter the frozen_ocean set"
            );
        }
    }

    #[test]
    fn extra_bedrock_names_reject_conflicts_and_non_plain() {
        let ok = BiomePredicate::from_bedrock_names_with_extra(
            &[(39, "badlands_plateau")],
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(ok.contains_bedrock(r#""minecraft:badlands_plateau""#, 39).unwrap());
        let plain = BiomePredicate::from_bedrock_names(&BTreeMap::new()).unwrap();
        assert!(plain.resolve(r#""minecraft:badlands_plateau""#).is_err());
        for extra in [
            &[(1, "badlands_plateau")][..],
            &[(39, "plains")][..],
            &[(-1, "badlands_plateau")][..],
            &[(39, "minecraft:badlands_plateau")][..],
            &[(39, "Badlands_Plateau")][..],
            &[(39, "")][..],
            &[(39, "x"), (39, "y")][..],
            &[(39, "x"), (41, "x")][..],
        ] {
            assert!(
                BiomePredicate::from_bedrock_names_with_extra(extra, &BTreeMap::new()).is_err(),
                "{extra:?}"
            );
        }
    }

    #[test]
    fn predicate_edges_at_extreme_inputs_match_documented_arms() {
        // Behaviour pin for inputs the exhaustive sweeps above
        // never reach (they stop at biome -1..=200 and ordinary
        // heights): i32-extreme biomes/heights and near-miss
        // spellings of the one pass-through ore gate. Every
        // expectation is a literal from the documented arms,
        // not recomputed from production sets or formulas.
        // Pass-through ore gates pass even extreme biomes;
        // a near-miss spelling is an unknown gate and must
        // fail closed, never inherit the pass-through.
        for biome in [i32::MIN, -1, 0, 37, 192, i32::MAX] {
            assert!(explicit_ore_gate_allows(None, biome), "none {biome}");
            assert!(
                explicit_ore_gate_allows(Some("gold_lower_half"), biome),
                "gold_lower_half {biome}"
            );
            for gate in [
                "Gold_Lower_Half",
                " gold_lower_half",
                "gold_lower_half ",
                "gold-lower-half",
            ] {
                assert!(
                    !explicit_ore_gate_allows(Some(gate), biome),
                    "{gate:?} biome={biome} must fail closed"
                );
            }
        }
        // Height gates at the extremes: member biome 1 passes
        // village/pillager only at a passing height, and no
        // height rescues a non-member or unknown/near-miss name.
        assert!(explicit_structure_predicate("village", 1, i32::MAX));
        assert!(!explicit_structure_predicate("village", 1, i32::MIN));
        assert!(explicit_structure_predicate(
            "pillager_outpost",
            1,
            i32::MAX
        ));
        assert!(!explicit_structure_predicate(
            "pillager_outpost",
            1,
            i32::MIN
        ));
        assert!(!explicit_structure_predicate("village", i32::MAX, i32::MAX));
        assert!(!explicit_structure_predicate(" village", 1, i32::MAX));
        assert!(!explicit_structure_predicate("village ", 1, i32::MAX));
        // Height-only / biome-gated / negation arms keep
        // their semantics at extreme heights and biomes.
        assert!(explicit_structure_predicate("ruined_portal", i32::MIN, i32::MAX));
        assert!(!explicit_structure_predicate("ruined_portal", i32::MAX, i32::MIN));
        for name in ["ancient_city", "mineshaft"] {
            assert!(!explicit_structure_predicate(name, i32::MIN, i32::MIN), "{name}");
            assert!(!explicit_structure_predicate(name, i32::MAX, i32::MAX), "{name}");
        }
        assert!(explicit_structure_predicate("ancient_city", 190, i32::MIN));
        assert!(explicit_structure_predicate("mineshaft", 1, i32::MIN));
        assert!(!explicit_structure_predicate("mineshaft", 8, 0));
        assert!(!explicit_structure_predicate("mineshaft", 9, 0));
        assert!(!explicit_structure_predicate("trial_chambers", 190, i32::MAX));
        assert!(!explicit_structure_predicate("trial_chambers", 190, i32::MIN));
        assert!(explicit_structure_predicate("trial_chambers", i32::MIN, i32::MIN));
        assert!(explicit_structure_predicate("trial_chambers", i32::MAX, i32::MAX));
        // Worldgen gates: extreme biomes are never members,
        // and near-miss gate names fail closed even for a
        // biome that is a member of the correctly-spelled gate
        // (2 = desert, in "sandy"/"desert_pair").
        for biome in [i32::MIN, i32::MAX] {
            for name in EXPLICIT_WORLDGEN_BIOME_NAMES {
                assert!(
                    !explicit_worldgen_biome_contains(name, biome),
                    "{name} biome={biome}"
                );
            }
        }
        assert!(explicit_worldgen_biome_contains("sandy", 2));
        for name in ["Sandy", " sandy", "sandy ", "desert-pair"] {
            assert!(
                !explicit_worldgen_biome_contains(name, 2),
                "{name:?} must fail closed"
            );
        }
    }

    #[test]
    fn cached_sets_are_stable_distinct_and_position_gate_edges_hold() {
        // Cache regression: repeated lookups return the same
        // allocation (resolve-once contract callers rely on
        // for cheap per-candidate checks), while different
        // gates never alias one another's set — an aliased
        // cache entry would silently gate one system on
        // another's biomes despite exact membership pins.
        for gate in ["badlands", "mountains"] {
            assert!(std::ptr::eq(
                cached_explicit_ore_gate_set(gate).unwrap(),
                cached_explicit_ore_gate_set(gate).unwrap()
            ), "{gate}");
        }
        assert!(!std::ptr::eq(
            cached_explicit_ore_gate_set("badlands").unwrap(),
            cached_explicit_ore_gate_set("mountains").unwrap()
        ));
        for name in EXPLICIT_STRUCTURE_BIOME_NAMES {
            assert!(std::ptr::eq(
                cached_explicit_structure_biome_set(name).unwrap(),
                cached_explicit_structure_biome_set(name).unwrap()
            ), "{name}");
        }
        for name in EXPLICIT_WORLDGEN_BIOME_NAMES {
            assert!(std::ptr::eq(
                cached_explicit_worldgen_biome_set(name).unwrap(),
                cached_explicit_worldgen_biome_set(name).unwrap()
            ), "{name}");
        }
        // Deleted duplicate stays deleted: no `swamp_pair`
        // cached set aliases the witch-hut {6, 191} set,
        // whose const is sole owner.
        assert!(cached_explicit_worldgen_biome_set("swamp_pair").is_none());
        assert!(!explicit_worldgen_biome_contains("swamp_pair", 6));
        assert_eq!(
            cached_explicit_structure_biome_set("witch_hut")
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            EXPLICIT_WITCH_HUT_STRUCTURE_BIOME_IDS
        );

        // Position gate at coordinate extremes: the exact
        // (x, y, z) reaches the sampler unshifted (no overflow
        // arithmetic, centre substitution, or clamping here),
        // and membership decides on the sampled biome.
        let seen = std::cell::Cell::new((0, 0, 0));
        assert!(explicit_ore_gate_allows_at(
            Some("mountains"),
            i32::MIN,
            i32::MAX,
            i32::MIN,
            |x, y, z| {
                seen.set((x, y, z));
                192
            },
        ));
        assert_eq!(seen.get(), (i32::MIN, i32::MAX, i32::MIN));
        assert!(!explicit_ore_gate_allows_at(
            Some("mountains"),
            i32::MAX,
            i32::MIN,
            i32::MAX,
            |_, _, _| 37,
        ));

        // Near-miss spellings of the pass-through gate fail
        // closed WITHOUT sampling, exactly like other unknown
        // gates; only the exact spelling / None pass unsampled.
        let calls = std::cell::Cell::new(0);
        let sampler = |_: i32, _: i32, _: i32| {
            calls.set(calls.get() + 1);
            192
        };
        for gate in [
            "Gold_Lower_Half",
            " gold_lower_half",
            "gold_lower_half ",
            "gold-lower-half",
            "mountains ",
            " badlands",
        ] {
            assert!(
                !explicit_ore_gate_allows_at(
                    Some(gate),
                    i32::MIN,
                    0,
                    i32::MAX,
                    sampler
                ),
                "{gate:?} must fail closed"
            );
        }
        assert!(explicit_ore_gate_allows_at(None, 0, 0, 0, sampler));
        assert!(explicit_ore_gate_allows_at(
            Some("gold_lower_half"),
            0,
            0,
            0,
            sampler
        ));
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn special_arm_near_miss_names_fail_closed() {
        // The biome-gated / height-only / negation arms are
        // the dangerous ones to misspell into: a lookup that
        // normalised case, padding, or `-`/`_` would let a
        // near-miss inherit the biome gate (ancient_city /
        // mineshaft), the height-only pass (ruined_portal),
        // or the negation pass (trial_chambers) instead of
        // failing closed like every unknown name. Probe each
        // near-miss under conditions where the exact arm
        // passes, with exact-spelling controls alongside.
        assert!(explicit_structure_predicate("ancient_city", 190, 0));
        assert!(!explicit_structure_predicate("ancient_city", 0, 0));
        assert!(explicit_structure_predicate("mineshaft", 0, 0));
        assert!(explicit_structure_predicate("ruined_portal", 0, 60));
        assert!(explicit_structure_predicate("trial_chambers", 1, 0));
        for name in [
            "Ancient_City",
            "ancient-city",
            " ancient_city",
            "ancient_city ",
            "MineShaft",
            "mine_shaft",
            "mineshaft ",
            "Ruined_Portal",
            "ruined-portal",
            " ruined_portal",
            "Trial_Chambers",
            "trial-chambers",
            "trial_chambers ",
            // Height-gated holder arms likewise: a near-miss
            // must not reach the member set at any height.
            "pillager-outpost",
            "Pillager_Outpost",
            " pillager_outpost",
        ] {
            assert!(
                !explicit_structure_predicate(name, 1, i32::MAX),
                "{name:?} must fail closed"
            );
            assert!(
                cached_explicit_structure_biome_set(name).is_none(),
                "{name:?} must not resolve to a holder set"
            );
            assert!(
                explicit_structure_biome_set(name).is_none(),
                "{name:?} must not resolve to a holder set"
            );
        }
    }

    #[test]
    fn namespaced_and_empty_gate_names_fail_closed() {
        // Unlike biome/tag names elsewhere in this module,
        // the explicit gate inventories are bare exact
        // strings: no caller passes a namespaced form, so
        // `minecraft:`-prefixed (or empty / bare-colon) names
        // are unknown gates and must fail closed on every
        // surface. A namespace-stripping refactor would
        // otherwise let `minecraft:ancient_city` inherit
        // the unconditional arm and `minecraft:gold_lower_half`
        // the pass-through, silently ungating both.
        // Exact-spelling controls first.
        assert!(explicit_structure_predicate("ancient_city", 190, 0));
        assert!(!explicit_structure_predicate("ancient_city", 1, 0));
        assert!(explicit_structure_predicate("village", 1, i32::MAX));
        assert!(explicit_ore_gate_allows(Some("mountains"), 192));
        assert!(explicit_ore_gate_allows(Some("gold_lower_half"), 1));
        assert!(explicit_worldgen_biome_contains("sandy", 2));
        for name in [
            "minecraft:ancient_city",
            "minecraft:mineshaft",
            "minecraft:ruined_portal",
            "minecraft:trial_chambers",
            "minecraft:village",
            "minecraft:pillager_outpost",
            ":village",
            "",
        ] {
            assert!(
                !explicit_structure_predicate(name, 1, i32::MAX),
                "{name:?} must fail closed"
            );
            assert!(
                cached_explicit_structure_biome_set(name).is_none(),
                "{name:?} must not resolve to a holder set"
            );
            // The per-position form must also refuse without
            // sampling: a namespaced name cannot sample its
            // way to a pass.
            let calls = std::cell::Cell::new(0);
            assert!(
                !explicit_structure_predicate_at(name, 0, 0, 0, i32::MAX, |_, _, _| {
                    calls.set(calls.get() + 1);
                    1
                }),
                "{name:?} must fail closed at position"
            );
            assert_eq!(calls.get(), 0, "{name:?} must not sample");
        }
        for gate in [
            "minecraft:mountains",
            "minecraft:badlands",
            "minecraft:gold_lower_half",
            ":mountains",
            "",
        ] {
            // 192/37 are members of the bare gates; the
            // namespaced spelling must still refuse.
            assert!(
                !explicit_ore_gate_allows(Some(gate), 192),
                "{gate:?} must fail closed"
            );
            assert!(
                !explicit_ore_gate_allows(Some(gate), 37),
                "{gate:?} must fail closed"
            );
            assert!(
                cached_explicit_ore_gate_set(gate).is_none(),
                "{gate:?} must not resolve to a gate set"
            );
            let calls = std::cell::Cell::new(0);
            assert!(
                !explicit_ore_gate_allows_at(Some(gate), 0, 0, 0, |_, _, _| {
                    calls.set(calls.get() + 1);
                    192
                }),
                "{gate:?} must fail closed at position"
            );
            assert_eq!(calls.get(), 0, "{gate:?} must not sample");
        }
        for name in ["minecraft:sandy", "minecraft:desert_pair", ":sandy", ""] {
            assert!(
                !explicit_worldgen_biome_contains(name, 2),
                "{name:?} must fail closed"
            );
            assert!(
                cached_explicit_worldgen_biome_set(name).is_none(),
                "{name:?} must not resolve to a worldgen set"
            );
        }
    }

    #[test]
    fn explicit_structure_predicate_production_called_in_structures_source() {
        // Source pin for the contract's
        // `explicit_structure_predicate_live: true` claim,
        // mirroring the ore/worldgen production-called pins
        // above: membership tests alone would stay green if
        // `src/structures.rs` regrew a local biome match and
        // stopped delegating here. Whitespace is stripped so
        // formatting cannot hide a change; the needles carry
        // exact call/body shape, so a comment naming the
        // function cannot satisfy them. The slice ends at
        // the main `mod tests`; the interleaved
        // `biome_predicate_gate_tests` module inside it
        // imports the predicate unqualified and calls
        // `structure_predicate` with literal positions /
        // samplers, so it cannot match the `crate::`-
        // qualified delegate body or the candidate-position
        // production callers below.
        let structures = include_str!("../structures.rs");
        let production = structures
            .split("\n#[cfg(all(test, feature = \"core-tests\"))]\nmod tests {")
            .next()
            .unwrap_or(structures);
        let compact: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        // Sole owner: `structure_predicate` is exactly the
        // position+sampler delegate, once — any local arm,
        // extra condition, centre-biome form, or second
        // definition breaks this.
        assert_eq!(
            compact
                .matches(
                    "pubfnstructure_predicate<F>(name:&str,x:i32,y:i32,z:i32,\
                     height:i32,biome_at:F)->boolwhereF:FnOnce(i32,i32,i32)->i32,{\
                     crate::live48::biome_predicate::\
                     explicit_structure_predicate_at(name,x,y,z,height,biome_at)}"
                )
                .count(),
            1,
            "structures.rs structure_predicate is not the exact delegate"
        );
        // Output effect: placement actually gates on it —
        // the candidate column is refused (`return None`)
        // when the predicate fails at the candidate position
        // `(ox, candidate_y, oz)`, and the mansion radius
        // samples go through the same predicate at each
        // sampled position. Both callers use the cached-
        // sampler form: the per-position closure forwards
        // its exact `(x, y, z)` to
        // `structure_predicate_biome_cached` over the shared
        // `predicate_biome_cache` memo, whose miss sampler
        // is the Y-aware `cave_biome_at(sx, sy, sz)` with
        // the surface-column fallback — so the pin still
        // proves a per-position production caller, not a
        // centre-biome shortcut.
        assert!(
            compact.contains(
                "if!structure_predicate(name,ox,candidate_y,oz,col.height,\
                 |x,y,z|structure_predicate_biome_cached(\
                 &mutpredicate_biome_cache,x,y,z,\
                 |sx,sy,sz|gen.cave_biome_at(sx,sy,sz)\
                 .unwrap_or_else(||gen.column_at(sx,sz).biome)),)\
                 {returnNone;}"
            ),
            "structure placement does not gate on structure_predicate"
        );
        assert_eq!(
            compact
                .matches(
                    "letallowed=structure_predicate(name,ox+dx,col.height,oz+dz,\
                     col.height,|x,y,z|{structure_predicate_biome_cached(\
                     &mutpredicate_biome_cache,x,y,z,\
                     |sx,sy,sz|gen.cave_biome_at(sx,sy,sz)\
                     .unwrap_or_else(||{gen.column_at(sx,sz).biome}))});"
                )
                .count(),
            1,
            "expected mansion-radius structure_predicate caller"
        );
        // The old centre-column biome form is gone.
        assert_eq!(
            compact
                .matches("structure_predicate(name,col.biome,col.height)")
                .count(),
            0,
            "old centre-biome structure_predicate form remains"
        );
        // Explicit-id wiring only: the vanilla-tag leg is
        // still owed, so not live.
        let current = BiomeTagBlockerContract::CURRENT;
        assert!(current.explicit_structure_predicate_live());
        assert!(!current.structure_call_sites());
        assert!(!current.is_live());
    }
}

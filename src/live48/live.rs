//! live48 bridge: vendored Velors `worldgen::live`
//! (`crates/velors-world/src/worldgen/live.rs`, `LiveFeatures` —
//! configured/placed features a live level reaches through
//! `Feature.place`: sapling/fungus growth, bone meal, nylium,
//! moss, huge mushrooms), opened from a worldgen bundle
//! (fetch-at-install, never in the repo; see HONEST STATUS).
//!
//! HONEST STATUS: bridge + bundle probe wired, NOT fully live.
//! - Production caller (integrator, this lane): `server.rs`
//!   `Game::new` first runs `bundle_fetch::ensure_bundle`
//!   (EXBY 2026-12-18: bundle beside the server used as-is,
//!   else one-time official Mojang download kept locally,
//!   else local generation, never fatal), then probes
//!   `BH_WORLGEN_BUNDLE` (else `<data_dir>/worldgen-bundle`)
//!   beside the existing `BH_VELORS_RESOURCES` attach,
//!   stores the result on `Game`, and logs the availability
//!   once. That is the whole output effect today: a missing
//!   or partial bundle names its files, and even a `Ready`
//!   bundle is only stored -- either way the local growers
//!   keep running, unchanged, until the adapter below lands.
//!   Since 2026-12-19 `Live::open` also returns the generator
//!   lane's startup Geyser mapping-audit census line when
//!   `GeneratorData::load` succeeded, and `Game::new` logs it
//!   (`[mapping-audit]`): fact-3 measurement only, flips
//!   nothing, never fatal.
//! - Duplicate NOT deleted: `server.rs` `grow_tree_at` (already
//!   through `live48::tree`) and the bonemeal `GrowMushroom` arm
//!   remain the growers. Deleting them before a Bedrock
//!   adapter can place would remove working growth for a
//!   feature set that cannot write into the world yet.
//! - Adapter NOT built: `place_*` needs a server-world
//!   `FeatureWorld + PlacementContext` translating Bedrock
//!   runtime ids <-> Java `BlockStateId` with broadcast writes.
//!   `PlacementContext` is not default-no-op (required
//!   `generation`/`min_y`/`height`; most defaults answer
//!   `Err(Unavailable)`), so a stub adapter would silently
//!   misplace. [`BEDROCK_ADAPTER_READY`] stays `false` and
//!   [`grower_owner`] therefore never hands growth to Velors
//!   yet, even if a bundle appears. The `place_*` entry
//!   points enforce the same state themselves
//!   (`adapter_blocks_placement`): while the adapter is not
//!   ready they return `NotLive` / `false` without touching
//!   the world or the random source, so a future caller that
//!   forgets the `grower_owner` check still cannot place
//!   through a stub adapter alongside the local growers.
//!   Flipping the const is the single switch that unblocks
//!   placement, ownership and the log line together.
//! - Fully live needs all five: production caller placing
//!   through the adapter + output effect in world + local
//!   duplicate growers deleted in the same change + snapshot
//!   pass + supervisor confirmation (then EXBY's phone test).
//!   Today only the caller/probe leg exists.
//!
//! Caller inventory (re-grep of `src/`+`crates/`+`tests/`+
//! `examples/`, 2026-12-18; docs/snapshots excluded): the
//! only production callers are in `server.rs` `Game::new` —
//! `Live::open`, `LiveOpen::describe`,
//! `LiveOpen::keep_local_growers`, `LiveOpen::into_live`,
//! and the stored `Option<Arc<Live>>` field, which is never
//! read back (`#[allow(dead_code)]` at the field). Those
//! stay `pub`. Everything else in this file has zero
//! production callers and is demoted `pub(crate)` so the
//! parked surface cannot read as live API:
//! `BEDROCK_ADAPTER_READY`, `GrowerOwner`/`grower_owner`,
//! `LiveOpen::{is_ready,owner,missing_files,error}`,
//! `Live::from_data`, the `PlacedFeatureOutcome` and
//! `ConfiguredFeatureOutcome` re-exports,
//! and every other `Live` method (`data`, `registry_*`,
//! `biome_*`, `configured*`, `placed`, `place_*`,
//! `decode_inline`, `structure_resources`, `block_tag_*`,
//! `bone_meal_features`). The parked methods each carry
//! targeted `#[allow(dead_code)]`: `missing_files`/`error`
//! are tests-only, the rest have no caller at all.
//! Demotion is visibility only: no body, signature or
//! behaviour changed, and no caller was invented. Promote
//! an item back only in the change that wires its real
//! production caller.
//!
//! Bundle path (no second authority): the probe and the
//! `&'static` registry promotion are the generator lane's
//! (`live48::generator::missing_bundle_files` /
//! `try_leak_registry`), so live features and a future
//! wholesale flip bind the same promoted registry, sized
//! against the same bundle. Probe first: a missing bundle
//! never touches the resources dir, never leaks a registry,
//! never half-loads. `block_flags.json` sizing is checked
//! against the owned registry before promotion
//! (`validate_bundle_block_flags` below): `GeneratorData::
//! load` rejects a length mismatch only after the registry
//! is leaked for the process lifetime, so promoting first
//! (the old order here, unlike `load_wholesale`) poisoned a
//! corrected retry with a different registry. That helper
//! mirrors the generator lane's private
//! `validate_bundle_block_flags` exactly because it is not
//! `pub(crate)` yet; integrator: promote that one and
//! delete the local copy in the same change, never keep
//! both. Promotion is the fallible
//! `try_leak_registry`, never the panicking `leak_registry`:
//! an unusable or already-promoted-different registry is a
//! named `BundleError` keeping the local growers, so the
//! production caller (`Game::new`) stays never-fatal.
//!
//! The wrapper adds no state and no local logic beyond the
//! adapter gate above: every other method forwards to
//! `LiveFeatures` verbatim, including `structure_resources`
//! (omitted by the deleted first wrapper).

use velors_core::random::RandomSource;
use velors_world::worldgen::{
    biome::BiomeId,
    biome_temperature::BiomeTemperatureSettings,
    biome_weather::BiomeWeatherBindings,
    feature::FeatureWorld,
    feature_graph::{FeatureDefinition, PlacedFeatureDefinition},
    generator::GeneratorData,
    live::LiveFeatures,
    placement::PlacementContext,
    structure::StructureResources,
    DecodeError,
};
use std::{collections::BTreeSet, path::Path, sync::Arc};

pub(crate) use velors_world::worldgen::live::{
    ConfiguredFeatureOutcome, PlacedFeatureOutcome,
};

/// Whether a Bedrock server-world `FeatureWorld +
/// PlacementContext` adapter exists for `place_*` to write
/// through. `false` today (header): the single named blocker
/// between a `Ready` bundle and Velors-owned growth.
pub(crate) const BEDROCK_ADAPTER_READY: bool = false;

/// Who owns sapling/fungus/bone-meal growth. Velors only when
/// the bundle opened `Ready` AND the Bedrock adapter exists;
/// every other combination keeps the local growers, so a
/// missing bundle can never silently disable growth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GrowerOwner {
    Local,
    VelorsLive,
}

pub(crate) const fn grower_owner(
    live_ready: bool,
    adapter_ready: bool,
) -> GrowerOwner {
    if live_ready && adapter_ready {
        GrowerOwner::VelorsLive
    } else {
        GrowerOwner::Local
    }
}

/// Fail-closed placement gate for the `place_*` entry points,
/// derived from the same decision as [`grower_owner`] for a
/// `Ready` bundle: placement is blocked exactly while growth
/// stays with the local growers because the Bedrock adapter
/// is not ready. Before this gate the const only steered
/// ownership and the log line, so any caller reaching
/// `place_*` directly could write through an incomplete
/// adapter while `owner()` still reported `Local` (double
/// growth next to the undeleted local growers).
const fn adapter_blocks_placement(adapter_ready: bool) -> bool {
    matches!(
        grower_owner(true, adapter_ready),
        GrowerOwner::Local
    )
}

/// Log text for a `Ready` bundle, keyed to the same
/// [`grower_owner`] decision the structured accessors report,
/// so the text can never contradict `owner()` /
/// `keep_local_growers()` for either adapter state.
const fn ready_description(adapter_ready: bool) -> &'static str {
    match grower_owner(true, adapter_ready) {
        GrowerOwner::VelorsLive => {
            "live features ready (Bedrock adapter ready, \
             Velors owns growth)"
        }
        GrowerOwner::Local => {
            "live features ready (adapter pending, \
             local growers kept)"
        }
    }
}

/// Result of opening live features from a bundle. Only `Ready`
/// carries a usable [`Live`]; every other variant keeps the
/// local growers and says why, by name.
pub enum LiveOpen {
    Ready(Live),
    /// Bundle loaded, but it carries no feature resources
    /// (`LiveFeatures::new` returned `Ok(None)`).
    NoFeatureResources,
    /// Required bundle files absent/unusable, named by the
    /// generator lane's probe; nothing was loaded.
    BundleMissing(Vec<&'static str>),
    /// A load stage failed; the stage and the vendored error
    /// are preserved, never collapsed into "no features".
    BundleError(String),
}

impl LiveOpen {
    pub(crate) fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    /// Who owns growth given this open outcome and today's
    /// adapter state. Structured form of the fact
    /// [`Self::describe`] renders as text, so callers and
    /// supervisors never parse the log string to decide.
    pub(crate) fn owner(&self) -> GrowerOwner {
        grower_owner(self.is_ready(), BEDROCK_ADAPTER_READY)
    }

    /// Local growers must keep running unless Velors actually
    /// opened AND can place through the Bedrock adapter.
    pub fn keep_local_growers(&self) -> bool {
        self.owner() == GrowerOwner::Local
    }

    /// Required bundle files the probe found absent/unusable,
    /// in probe order; empty for every non-`BundleMissing`
    /// outcome (a load was attempted, or succeeded).
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn missing_files(&self) -> &[&'static str] {
        match self {
            Self::BundleMissing(missing) => missing,
            _ => &[],
        }
    }

    /// The preserved load-stage error, for `BundleError` only;
    /// `None` for a blank payload, matching the "no reason
    /// recorded" [`Self::describe`] renders for it, so the
    /// structured accessor never contradicts the log text.
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn error(&self) -> Option<&str> {
        match self {
            Self::BundleError(e) if !e.trim().is_empty() => {
                Some(e)
            }
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            // Derived from the same owner decision as
            // `owner()`/`keep_local_growers()`, never hardcoded:
            // flipping `BEDROCK_ADAPTER_READY` when the adapter
            // lands must not leave this log line claiming the
            // adapter is pending and local growers are kept
            // while `owner()` hands growth to Velors.
            Self::Ready(_) => {
                ready_description(BEDROCK_ADAPTER_READY)
                    .to_string()
            }
            Self::NoFeatureResources => {
                "bundle carries no feature resources, \
                 local growers kept"
                    .to_string()
            }
            // The variants are `pub`, so a caller can construct
            // `BundleMissing(vec![])` / `BundleError("")` even
            // though `open` never returns either; the log line
            // must not render those as "missing , ..." or an
            // empty reason that reads like a named failure.
            // Blank/whitespace-only names are the same hole one
            // level down (`vec![""]` joined to "missing , ..."),
            // so only trimmed non-blank names are rendered, and
            // a padded error reason is trimmed to match.
            Self::BundleMissing(missing) => {
                let named: Vec<&str> = missing
                    .iter()
                    .copied()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .collect();
                if named.is_empty() {
                    "worldgen bundle missing (no files named), \
                     local growers kept"
                        .to_string()
                } else {
                    format!(
                        "worldgen bundle missing {}, \
                         local growers kept",
                        named.join(", ")
                    )
                }
            }
            Self::BundleError(e) if e.trim().is_empty() => {
                "worldgen bundle failed to open (no reason \
                 recorded), local growers kept"
                    .to_string()
            }
            Self::BundleError(e) => format!(
                "worldgen bundle failed to open ({}), \
                 local growers kept",
                e.trim()
            ),
        }
    }

    /// Take the opened features, if any, for storage on the
    /// server. Non-ready variants store nothing.
    pub fn into_live(self) -> Option<Arc<Live>> {
        match self {
            Self::Ready(live) => Some(Arc::new(live)),
            _ => None,
        }
    }
}

/// Preserved load-stage error, shared by both `open` stages.
fn bundle_error(
    stage: &str,
    path: &Path,
    e: impl std::fmt::Display,
) -> LiveOpen {
    LiveOpen::BundleError(format!("{stage} {}: {e}", path.display()))
}

/// Check the bundle's `block_flags.json` against the owned
/// registry *before* promotion (see header): same element
/// type the loader parses (`[is_air, has_fluid]` pairs) and
/// same error text as the generator lane's private helper,
/// so a malformed or wrongly-sized file is named pre-leak
/// instead of surfacing as the loader's bare serde error
/// post-leak. Sizing probe only; contents are still
/// validated by Velors itself.
fn validate_bundle_block_flags(
    bundle_dir: &Path,
    registry: &velors_world::registry::BlockRegistry,
) -> Result<(), String> {
    let path = bundle_dir.join("block_flags.json");
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!("block_flags.json in {}: {e}", bundle_dir.display())
    })?;
    let flags: Vec<(bool, bool)> =
        serde_json::from_str(&text).map_err(|e| {
            format!(
                "block_flags.json in {} is not an array of \
                 [is_air, has_fluid] pairs: {e}",
                bundle_dir.display()
            )
        })?;
    if flags.len() == registry.len() {
        Ok(())
    } else {
        Err(format!(
            "block_flags.json has {} entries but the java \
             block registry has {} states; they must be \
             sized against each other",
            flags.len(),
            registry.len()
        ))
    }
}

/// Bedrock boundary over vendored `LiveFeatures`. No added
/// state: the vendored caches/catalog are the only copy.
pub struct Live {
    inner: LiveFeatures,
}

impl Live {
    /// Open from a shipped bundle + prepared resources:
    /// probe (missing files named, nothing half-loaded),
    /// check `block_flags.json` sizing against the owned
    /// registry (pre-leak, see header), then promote the
    /// registry through the generator lane's single
    /// fallible `try_leak_registry`, load `GeneratorData`, then
    /// `LiveFeatures::new`. Never fabricates and never panics
    /// on a bad bundle/registry pair: absent bundle, absent
    /// feature resources and every load/promotion error are
    /// distinct outcomes, all keeping the local growers.
    /// The second return is the generator lane's startup
    /// Geyser mapping-audit census line (fact-3 measurement,
    /// `startup_mapping_audit`), present exactly when
    /// `GeneratorData::load` succeeded -- the only point
    /// where the fetched bundle, promoted registry and
    /// bundle biomes are all real -- whatever the
    /// live-features outcome after it. It flips nothing and
    /// never fails this open; the caller logs it.
    pub fn open(
        bundle_dir: &Path,
        resources_dir: &Path,
    ) -> (LiveOpen, Option<String>) {
        let missing =
            super::generator::missing_bundle_files(bundle_dir);
        if !missing.is_empty() {
            return (LiveOpen::BundleMissing(missing), None);
        }
        let loaded =
            match velors_world::level::data::load_registry(
                resources_dir,
            ) {
                Ok(registry) => registry,
                Err(e) => {
                    return (
                        bundle_error(
                            "registry from", resources_dir, e,
                        ),
                        None,
                    );
                }
            };
        // Sizing before the leak: a bundle sized against
        // another registry must fail while a corrected retry
        // can still promote its own registry.
        if let Err(e) =
            validate_bundle_block_flags(bundle_dir, &loaded)
        {
            return (
                bundle_error(
                    "block_flags pre-promotion check in",
                    bundle_dir,
                    e,
                ),
                None,
            );
        }
        // Fallible promotion: `leak_registry` panics on an
        // unusable registry or a different already-promoted
        // one, which would crash `Game::new` instead of
        // keeping the local growers.
        let registry =
            match super::generator::try_leak_registry(loaded) {
                Ok(registry) => registry,
                Err(e) => {
                    return (
                        bundle_error(
                            "registry promotion from",
                            resources_dir,
                            e,
                        ),
                        None,
                    );
                }
            };
        let data = match GeneratorData::load_with_resources(bundle_dir, resources_dir, registry)
        {
            Ok(data) => data,
            Err(e) => {
                return (
                    bundle_error(
                        "GeneratorData::load", bundle_dir, e,
                    ),
                    None,
                );
            }
        };
        // Fact-3 measurement over the fetched bundle (see
        // doc above): runs even if live features then turn
        // out absent, because the mapping census does not
        // depend on feature resources.
        let audit = super::generator::startup_mapping_audit(
            bundle_dir,
            registry,
            data.biome_names(),
        );
        let open = match Self::from_data(&data) {
            Ok(Some(live)) => LiveOpen::Ready(live),
            Ok(None) => LiveOpen::NoFeatureResources,
            Err(e) => LiveOpen::BundleError(e),
        };
        (open, Some(audit))
    }

    /// `LiveFeatures::new` over already-loaded generator data
    /// (the wholesale-flip caller shape). `Ok(None)` when the
    /// bundle carries no feature resources.
    pub(crate) fn from_data(
        data: &Arc<GeneratorData>,
    ) -> Result<Option<Self>, String> {
        LiveFeatures::new(data)
            .map(|inner| inner.map(|inner| Self { inner }))
            .map_err(|e| format!("LiveFeatures::new: {e}"))
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn data(&self) -> &Arc<GeneratorData> {
        self.inner.data()
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn registry_ids(
        &self,
        registry: &str,
    ) -> Option<&BTreeSet<String>> {
        self.inner.registry_ids(registry)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn registry_contains(
        &self,
        registry: &str,
        id: &str,
    ) -> Option<bool> {
        self.inner.registry_contains(registry, id)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn registry_tag_contains(
        &self,
        registry: &str,
        id: &str,
        tag: &str,
    ) -> Option<bool> {
        self.inner.registry_tag_contains(registry, id, tag)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn registry_tag_members(
        &self,
        registry: &str,
        tag: &str,
    ) -> Option<&[String]> {
        self.inner.registry_tag_members(registry, tag)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn biome_id(&self, name: &str) -> Option<BiomeId> {
        self.inner.biome_id(name)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn configured_json(
        &self,
        name: &str,
    ) -> Option<serde_json::Value> {
        self.inner.configured_json(name)
    }

    /// The structure templates and processor lists features
    /// place from (`/place structure` shape).
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn structure_resources(
        &self,
    ) -> Option<Arc<StructureResources>> {
        self.inner.structure_resources()
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn configured(
        &self,
        name: &str,
    ) -> Option<Arc<FeatureDefinition>> {
        self.inner.configured(name)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn placed(
        &self,
        name: &str,
    ) -> Option<Arc<PlacedFeatureDefinition>> {
        self.inner.placed(name)
    }

    /// Direct `ConfiguredFeature.place`, keeping unknown /
    /// not-live distinct from ran-and-placed-nothing (vendored
    /// honesty contract, forwarded verbatim). This is the
    /// outcome form a future adapter caller must use: the bool
    /// [`Self::place_configured`] below collapses unknown and
    /// not-live into `false`, which would read as a vanilla
    /// no-op and could silently drop growth the local growers
    /// would otherwise have done. While the Bedrock adapter
    /// is not ready this returns `NotLive` without touching
    /// `world`/`random` (fail-closed, see header).
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn place_configured_outcome<
        W: FeatureWorld + PlacementContext,
    >(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> ConfiguredFeatureOutcome
    where
        W::Error: std::fmt::Display,
    {
        if adapter_blocks_placement(BEDROCK_ADAPTER_READY) {
            return ConfiguredFeatureOutcome::NotLive;
        }
        self.inner
            .place_configured_outcome(name, world, random, origin)
    }

    /// `ConfiguredFeature.place` as a plain bool;
    /// unknown/unsupported/errored features -- and every
    /// feature while the Bedrock adapter is not ready --
    /// report `false`, never a fake placement, without
    /// touching `world`/`random`. Prefer
    /// [`Self::place_configured_outcome`] where the distinction
    /// matters.
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn place_configured<
        W: FeatureWorld + PlacementContext,
    >(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> bool
    where
        W::Error: std::fmt::Display,
    {
        if adapter_blocks_placement(BEDROCK_ADAPTER_READY) {
            return false;
        }
        self.inner.place_configured(name, world, random, origin)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn configured_inline(
        &self,
        json: &str,
    ) -> Option<FeatureDefinition> {
        self.inner.configured_inline(json)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn decode_inline(
        &self,
        json: &str,
    ) -> Result<FeatureDefinition, DecodeError> {
        self.inner.decode_inline(json)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn place_definition<
        W: FeatureWorld + PlacementContext,
    >(
        &self,
        feature: &FeatureDefinition,
        label: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> bool
    where
        W::Error: std::fmt::Display,
    {
        if adapter_blocks_placement(BEDROCK_ADAPTER_READY) {
            return false;
        }
        self.inner
            .place_definition(feature, label, world, random, origin)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn place_placed<W: FeatureWorld + PlacementContext>(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> bool
    where
        W::Error: std::fmt::Display,
    {
        if adapter_blocks_placement(BEDROCK_ADAPTER_READY) {
            return false;
        }
        self.inner.place_placed(name, world, random, origin)
    }

    /// Direct `PlacedFeature.place`, keeping unknown /
    /// biome-filter / not-live distinct from ran-and-placed-
    /// nothing (vendored honesty contract, forwarded verbatim).
    /// While the Bedrock adapter is not ready this returns
    /// `NotLive` without touching `world`/`random`
    /// (fail-closed, see header).
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn place_placed_outcome<
        W: FeatureWorld + PlacementContext,
    >(
        &self,
        name: &str,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> PlacedFeatureOutcome
    where
        W::Error: std::fmt::Display,
    {
        if adapter_blocks_placement(BEDROCK_ADAPTER_READY) {
            return PlacedFeatureOutcome::NotLive;
        }
        self.inner
            .place_placed_outcome(name, world, random, origin)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn biome_temperature(
        &self,
        biome: BiomeId,
    ) -> Option<BiomeTemperatureSettings> {
        self.inner.biome_temperature(biome)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn biome_weather(
        &self,
    ) -> Option<&BiomeWeatherBindings> {
        self.inner.biome_weather()
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn biome_in_tag(
        &self,
        biome: &str,
        tag: &str,
    ) -> bool {
        self.inner.biome_in_tag(biome, tag)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn block_tag_entries(
        &self,
        tag: &str,
    ) -> &[String] {
        self.inner.block_tag_entries(tag)
    }

    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn block_tag_contains(
        &self,
        tag: &str,
        block: &str,
    ) -> bool {
        self.inner.block_tag_contains(tag, block)
    }

    /// `BiomeGenerationSettings.getBoneMealFeatures` of a biome.
    #[allow(dead_code)] // parked: no production caller (see header)
    pub(crate) fn bone_meal_features(
        &self,
        biome: BiomeId,
    ) -> &[String] {
        self.inner.bone_meal_features(biome)
    }
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;

    /// Shared non-`Ready` contract; variant facts stay per-test.
    fn assert_non_ready_keeps_local_growers(open: LiveOpen) {
        assert!(!open.is_ready());
        assert_eq!(open.owner(), GrowerOwner::Local);
        assert!(open.keep_local_growers());
        assert!(open.describe().contains("local growers kept"));
        assert!(open.into_live().is_none());
    }

    fn temp_bundle_dir(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(
            1,
            std::sync::atomic::Ordering::Relaxed,
        );
        let dir = std::env::temp_dir().join(format!(
            "velors-live48-live-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn outcome_variants_are_distinct() {
        // The vendored honesty contract the bridge forwards:
        // only Placed executed; NotLive/Unknown/BiomeFilter
        // must never collapse into Placed(false).
        assert!(PlacedFeatureOutcome::Placed(true).executed());
        assert!(PlacedFeatureOutcome::Placed(false).executed());
        assert!(!PlacedFeatureOutcome::NotLive.executed());
        assert!(!PlacedFeatureOutcome::UnknownFeature.executed());
        assert!(!PlacedFeatureOutcome::BiomeFilter.executed());
        assert_ne!(
            PlacedFeatureOutcome::NotLive,
            PlacedFeatureOutcome::Placed(false)
        );
        // Same contract on the configured side, forwarded by
        // `place_configured_outcome`: unknown/not-live must
        // never collapse into Placed(false) either.
        assert!(ConfiguredFeatureOutcome::Placed(true).executed());
        assert!(ConfiguredFeatureOutcome::Placed(false).executed());
        assert!(!ConfiguredFeatureOutcome::NotLive.executed());
        assert!(
            !ConfiguredFeatureOutcome::UnknownFeature.executed()
        );
        assert_ne!(
            ConfiguredFeatureOutcome::NotLive,
            ConfiguredFeatureOutcome::Placed(false)
        );
        assert_ne!(
            ConfiguredFeatureOutcome::UnknownFeature,
            ConfiguredFeatureOutcome::Placed(false)
        );
    }

    #[test]
    fn grower_owner_needs_ready_and_adapter() {
        assert_eq!(grower_owner(false, false), GrowerOwner::Local);
        assert_eq!(grower_owner(true, false), GrowerOwner::Local);
        assert_eq!(grower_owner(false, true), GrowerOwner::Local);
        assert_eq!(
            grower_owner(true, true),
            GrowerOwner::VelorsLive
        );
        // Today the adapter leg is the named blocker.
        assert!(!BEDROCK_ADAPTER_READY);
    }

    #[test]
    fn ready_description_never_contradicts_owner() {
        // Regression: `describe()` hardcoded "adapter pending,
        // local growers kept" for Ready, so flipping
        // BEDROCK_ADAPTER_READY would leave the log line
        // contradicting owner()/keep_local_growers().
        let pending = ready_description(false);
        assert!(pending.contains("adapter pending"), "{pending}");
        assert!(pending.contains("local growers kept"), "{pending}");
        let ready = ready_description(true);
        assert!(!ready.contains("adapter pending"), "{ready}");
        assert!(!ready.contains("local growers kept"), "{ready}");
        assert!(ready.contains("Velors owns growth"), "{ready}");
        // Today's const selects the pending text, honestly.
        assert_eq!(
            ready_description(BEDROCK_ADAPTER_READY),
            pending
        );
    }

    #[test]
    fn placement_gate_is_fail_closed_until_adapter_ready() {
        // Regression: BEDROCK_ADAPTER_READY only steered
        // owner()/describe(); the place_* entry points
        // forwarded unconditionally, so a caller reaching
        // them directly could place through an incomplete
        // adapter while the local growers also ran. The gate
        // must block exactly while a Ready bundle still
        // leaves growth local, and open only with the
        // adapter -- the same flip that moves ownership.
        assert!(adapter_blocks_placement(false));
        assert!(!adapter_blocks_placement(true));
        assert_eq!(
            adapter_blocks_placement(false),
            grower_owner(true, false) == GrowerOwner::Local
        );
        assert_eq!(
            adapter_blocks_placement(true),
            grower_owner(true, true) == GrowerOwner::Local
        );
        // Today placement is blocked, honestly.
        assert!(adapter_blocks_placement(BEDROCK_ADAPTER_READY));
        // Every place_* entry point in the production half
        // of this file carries the gate exactly once, so a
        // new ungated placement method (or a dropped gate)
        // fails here instead of silently reopening the hole.
        // A Live/world fixture cannot be built without a
        // real bundle, so the wiring is pinned by source
        // scan and the decision itself by the asserts above.
        let src = include_str!("live.rs");
        let production = src
            .split("#[cfg(all(test")
            .next()
            .expect("production half of live.rs");
        let entry_points =
            production.matches("fn place_").count();
        assert!(entry_points > 0);
        let gates = production
            .matches(concat!(
                "adapter_blocks_placement(BEDROCK_",
                "ADAPTER_READY)"
            ))
            .count();
        assert_eq!(
            gates, entry_points,
            "every place_* entry point must be gated exactly \
             once ({gates} gates, {entry_points} entry points)"
        );
    }

    #[test]
    fn missing_bundle_names_every_file_and_keeps_growers() {
        // Probe-first: even with a nonexistent resources dir
        // the outcome is BundleMissing (registry never touched,
        // nothing leaked or half-loaded), naming all eleven
        // required files from the generator lane's probe.
        let (open, audit) = Live::open(
            Path::new("/nonexistent-velors-worldgen-bundle"),
            Path::new("/nonexistent-velors-resources"),
        );
        assert!(audit.is_none());
        match &open {
            LiveOpen::BundleMissing(missing) => {
                assert_eq!(
                    missing,
                    &super::super::generator::REQUIRED_BUNDLE_FILES
                        .to_vec()
                );
            }
            _ => panic!("expected BundleMissing"),
        }
        assert!(open.describe().contains("block_flags.json"));
        assert_non_ready_keeps_local_growers(open);
    }

    #[test]
    fn complete_shaped_bundle_reaches_registry_stage() {
        // A bundle whose files pass the shape probe must move
        // to the next real stage and fail there by name (no
        // prepared resources), not report BundleMissing or a
        // fake Ready/NoFeatureResources.
        let dir = temp_bundle_dir("test");
        for name in super::super::generator::REQUIRED_BUNDLE_FILES {
            let body =
                if name == "block_flags.json" { "[]" } else { "{}" };
            std::fs::write(dir.join(name), body).unwrap();
        }
        let (open, audit) = Live::open(
            &dir,
            Path::new("/nonexistent-velors-resources"),
        );
        assert!(audit.is_none());
        match &open {
            LiveOpen::BundleError(e) => {
                assert!(e.contains("registry"), "{e}");
            }
            _ => panic!("expected BundleError at registry stage"),
        }
        assert_non_ready_keeps_local_growers(open);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_bundle_names_only_absent_or_wrong_shape_files() {
        // Probe-first on a partial bundle (never a fabricated
        // valid one): shape-correct files drop out of the
        // missing list, a wrong-shape file stays named, order
        // follows the generator lane's probe, and no load stage
        // is reached (resources dir does not exist, yet the
        // outcome is BundleMissing, not BundleError).
        let dir = temp_bundle_dir("partial");
        std::fs::write(dir.join("block_flags.json"), "[]").unwrap();
        std::fs::write(dir.join("biomes.json"), "{}").unwrap();
        // Wrong top-level shape: object where the array file
        // belongs and vice versa both count as unusable.
        std::fs::write(dir.join("block_tags.json"), "[]").unwrap();
        std::fs::write(dir.join("rules.json"), "  ").unwrap();
        let (open, audit) = Live::open(
            &dir,
            Path::new("/nonexistent-velors-resources"),
        );
        assert!(audit.is_none());
        let expected: Vec<&'static str> =
            super::super::generator::REQUIRED_BUNDLE_FILES
                .iter()
                .copied()
                .filter(|name| {
                    *name != "block_flags.json"
                        && *name != "biomes.json"
                })
                .collect();
        assert_eq!(open.missing_files(), expected.as_slice());
        assert!(open.missing_files().contains(&"block_tags.json"));
        assert!(open.missing_files().contains(&"rules.json"));
        assert_eq!(open.error(), None);
        let described = open.describe();
        assert!(described.contains("block_tags.json"));
        assert!(!described.contains("biomes.json"), "{described}");
        assert_non_ready_keeps_local_growers(open);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unpromotable_registry_is_bundle_error_not_panic() {
        // Regression: `open` promoted through the panicking
        // `leak_registry`, so a loadable-but-unusable registry
        // (here: no `minecraft:air` default, which promotion
        // validation refuses before any leak) crashed the
        // production caller instead of returning a named
        // `BundleError` keeping the local growers. The bundle
        // is shape-complete only; nothing is fabricated valid.
        let base = temp_bundle_dir("unpromotable");
        let bundle = base.join("bundle");
        let resources = base.join("resources");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        for name in super::super::generator::REQUIRED_BUNDLE_FILES {
            let body =
                if name == "block_flags.json" { "[]" } else { "{}" };
            std::fs::write(bundle.join(name), body).unwrap();
        }
        std::fs::write(
            resources.join("facts.json"),
            r#"{"states":[["minecraft:stone",false,false,null,"minecraft:stone"]],"defaults":{"minecraft:stone":0}}"#,
        )
        .unwrap();
        let (open, audit) = Live::open(&bundle, &resources);
        assert!(audit.is_none());
        match &open {
            LiveOpen::BundleError(e) => {
                assert!(e.contains("registry promotion"), "{e}");
                assert!(e.contains("minecraft:air"), "{e}");
            }
            _ => panic!("expected BundleError at promotion stage"),
        }
        assert!(!open.is_ready());
        assert!(open.keep_local_growers());
        assert!(open.into_live().is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn wrongly_sized_block_flags_fail_before_promotion() {
        // Regression: `open` promoted (leaked) the registry
        // before `GeneratorData::load` checked block_flags
        // sizing, so a bundle sized against another registry
        // -- or with malformed flag elements, which the
        // first-byte probe cannot see -- poisoned the process
        // for a corrected retry. Both must now fail at the
        // named pre-promotion stage with a usable registry
        // (air/cave_air/void_air present, so promotion
        // validation itself would pass), keeping growers.
        // No successful promotion is attempted here: that
        // would leak a tiny registry into the shared test
        // process; the distinct stage name is the proof the
        // gate runs before the promotion call.
        let facts = r#"{"states":[["minecraft:air",false,false,null,"minecraft:air"],["minecraft:cave_air",false,false,null,"minecraft:cave_air"],["minecraft:void_air",false,false,null,"minecraft:void_air"],["minecraft:stone",false,false,null,"minecraft:stone"]],"defaults":{"minecraft:air":0,"minecraft:cave_air":1,"minecraft:void_air":2,"minecraft:stone":3}}"#;
        for (tag, flags, named) in [
            (
                "flags-short",
                "[[true,false]]",
                "has 1 entries",
            ),
            (
                "flags-malformed",
                "[1,2,3,4]",
                "not an array of [is_air, has_fluid] pairs",
            ),
        ] {
            let base = temp_bundle_dir(tag);
            let bundle = base.join("bundle");
            let resources = base.join("resources");
            std::fs::create_dir_all(&bundle).unwrap();
            std::fs::create_dir_all(&resources).unwrap();
            for name in
                super::super::generator::REQUIRED_BUNDLE_FILES
            {
                let body = if name == "block_flags.json" {
                    flags
                } else {
                    "{}"
                };
                std::fs::write(bundle.join(name), body).unwrap();
            }
            std::fs::write(resources.join("facts.json"), facts)
                .unwrap();
            let (open, audit) = Live::open(&bundle, &resources);
            assert!(audit.is_none());
            match &open {
                LiveOpen::BundleError(e) => {
                    assert!(
                        e.contains("pre-promotion"),
                        "{tag}: {e}"
                    );
                    assert!(
                        e.contains("block_flags.json"),
                        "{tag}: {e}"
                    );
                    assert!(e.contains(named), "{tag}: {e}");
                    assert!(
                        !e.contains("GeneratorData::load"),
                        "{tag}: {e}"
                    );
                    assert!(
                        !e.contains("registry promotion"),
                        "{tag}: {e}"
                    );
                }
                _ => panic!(
                    "{tag}: expected BundleError at \
                     pre-promotion stage"
                ),
            }
            assert_non_ready_keeps_local_growers(open);
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn bundle_error_preserves_stage_and_keeps_growers() {
        let open = LiveOpen::BundleError(
            "registry from /nowhere: boom".to_string(),
        );
        assert!(open.missing_files().is_empty());
        assert_eq!(
            open.error(),
            Some("registry from /nowhere: boom")
        );
        assert!(open
            .describe()
            .contains("registry from /nowhere: boom"));
        assert_non_ready_keeps_local_growers(open);
    }

    #[test]
    fn empty_variant_payloads_describe_honestly() {
        // `open` never returns these, but the variants are
        // `pub`: an empty payload must not log as
        // "missing , ..." or "failed to open ()".
        let open = LiveOpen::BundleMissing(Vec::new());
        assert!(open.missing_files().is_empty());
        let described = open.describe();
        assert!(described.contains("no files named"), "{described}");
        assert!(!described.contains("missing ,"), "{described}");
        assert_non_ready_keeps_local_growers(open);

        let open = LiveOpen::BundleError(String::new());
        let described = open.describe();
        assert!(
            described.contains("no reason recorded"),
            "{described}"
        );
        assert!(!described.contains("open ()"), "{described}");
        assert_non_ready_keeps_local_growers(open);
    }

    #[test]
    fn blank_variant_payloads_describe_honestly() {
        // Regression: the empty-payload guard only caught
        // `vec![]`, so blank names still logged "missing , ..."
        // and a whitespace-only error read as a recorded
        // reason through `error()` while `describe()` said
        // none was recorded.
        let open = LiveOpen::BundleMissing(vec!["", "  "]);
        let described = open.describe();
        assert!(described.contains("no files named"), "{described}");
        assert!(!described.contains("missing ,"), "{described}");
        assert_non_ready_keeps_local_growers(open);

        let open =
            LiveOpen::BundleMissing(vec!["", " biomes.json ", ""]);
        let described = open.describe();
        assert!(
            described.contains("missing biomes.json,"),
            "{described}"
        );
        assert!(!described.contains(", ,"), "{described}");
        assert_non_ready_keeps_local_growers(open);

        let open = LiveOpen::BundleError("   ".to_string());
        assert_eq!(open.error(), None);
        assert!(open
            .describe()
            .contains("no reason recorded"));
        assert_non_ready_keeps_local_growers(open);

        let open = LiveOpen::BundleError("  boom  ".to_string());
        assert_eq!(open.error(), Some("  boom  "));
        let described = open.describe();
        assert!(described.contains("open (boom)"), "{described}");
        assert_non_ready_keeps_local_growers(open);
    }

    #[test]
    fn no_feature_resources_keeps_growers() {
        let open = LiveOpen::NoFeatureResources;
        assert!(open.describe().contains("no feature resources"));
        assert!(open.missing_files().is_empty());
        assert_eq!(open.error(), None);
        assert_non_ready_keeps_local_growers(open);
    }
}

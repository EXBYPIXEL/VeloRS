//! live48 lane: Bedrock boundary wrapper over vendored Horizon
//! `worldgen::biome` (`crates/horizon-world/src/worldgen/biome.rs`:
//! `MultiNoiseBiomeSource`, `BiomeResolver`, `BiomeError`,
//! `BiomeId`).
//!
//! Status (grep re-verified 2026-12-17, live tree excl.
//! docs/snapshots; no cargo in this lane, snapshot
//! snap-20261217-143047 checking in parallel — no
//! compile/live/phone/PASS claim here): the Horizon
//! climate-target search IS consumed in production,
//! through adapters — `worldgen::Gen` does not name this
//! module for search:
//!
//! * mount: `src/lib.rs:227` `pub mod live48;`,
//!   `src/live48/mod.rs:34` `pub mod biome;`;
//! * adapter: `src/biome_params.rs:1748`
//!   `BiomeSearcher { searcher: Option<live48::biome::
//!   BedrockBiomeSearcher<'static>> }` — no retained
//!   local entry list / chunked `ClimateIndex` (grep:
//!   no `build_chunks`/`overworld_chunks`/`struct Entry`
//!   in `biome_params.rs`); construction via
//!   `from_bedrock_points` (1814),
//!   `from_horizon_entries` (1871), `overworld()`
//!   (1956); delegates `source_ref` (1944),
//!   `point_count` (1965), `on_cache_trim` (2009),
//!   `find_target_report` (2041), `find_climate`
//!   (2063). `reset_previous` is `pub(crate)` now: its
//!   only external caller is `biome_params.rs:1985`
//!   under `#[cfg(all(test, feature = "core-tests"))]`;
//!   production reset is `on_cache_trim`.
//! * generation: `Gen` holds two
//!   `live48::biome_source::BedrockBiomeSource`s
//!   (`src/worldgen.rs:1964` surface, `:1999` cave;
//!   both `::overworld()` at 2157/2162), whose
//!   overworld arm holds `BiomeSearcher::overworld()`
//!   (`src/live48/biome_source.rs:3503`) and thus this
//!   module. Surface: `Gen::column_with_height`
//!   (`worldgen.rs:2761`) -> `sample_climate(climate,
//!   0.0)` (2809, depth 0 literal) ->
//!   `try_sample_climate` (`biome_source.rs:3704`) ->
//!   `BiomeSearcher::find_climate` -> here. Cave:
//!   `Gen::cave_biome_at` (`worldgen.rs:2879`) ->
//!   `sample_cave_climate(climate, depth)` (2917,
//!   real depth) -> `try_sample_cave_climate`
//!   (`biome_source.rs:3756`), which re-filters the
//!   winner with `is_cave_biome` (3762; `biome_params`
//!   delegate to this module's predicate) — production
//!   cave does NOT route through this module's
//!   `cave_bedrock_id_at_climate`: that entry's only
//!   caller is `biome_params.rs:2115`
//!   (`find_cave_density_climate`), reached only via
//!   the stateless `cave_biome_at_climate` helper
//!   (2142), which grep shows has no production
//!   caller (tests only). Duplicate status: one
//!   search owner (Horizon index via here); the cave
//!   *filter* exists twice (here and `biome_source`
//!   3762) — collapsing it is integrator-owned
//!   (shared caller files), not this lane. Surface
//!   and cave stay separate searchers: Horizon's
//!   previous-result tie state makes query order
//!   observable, as in vanilla.
//! * nether: five preset points
//!   (`biome_params::nether_points()`): nether_wastes
//!   8, soul_sand_valley 178, crimson_forest 179,
//!   warped_forest 180, basalt_deltas 181, named via
//!   `biome_params::NETHER_BIOME_NAMES`. Production
//!   caller `dimensions::nether_biome_at_climate`
//!   (`src/dimensions.rs:2369`) builds a fresh
//!   `BedrockBiomeSource::nether().searcher()` per
//!   cache miss and calls
//!   `find_climate([temp, humid, 0, 0, 0, 0])`; no
//!   `NetherBiomeSearcher` holder remains (grep:
//!   comments only). Winners resolve through the
//!   nether table only (pinned by test below).
//! * NOT LIVE: `surface_bedrock_id_at_climate` has
//!   zero callers outside this file's tests (grep
//!   `src`+`crates`); demoted 2026-12-17 to
//!   `#[cfg(all(test, feature = "g1-tests"))]` private
//!   — absent from production build. Promoting it
//!   requires removing the cfg in the same change as
//!   an integrator routing `Gen::column_with_height`
//!   (via `biome_source`/`biome_params`) through it
//!   with real surface depth instead of the 0.0
//!   literal at `worldgen.rs:2809`.
//!
//! Deleted (supervisor FAIL fix, 2026-12-16): the whole
//! quart resolver cluster (`BedrockBiomeSource::resolver`,
//! `BedrockBiomeResolver`, `GuardedClimateSampler`,
//! `FiniteDepthSampler`, `climate_sampler_for_seed`,
//! `constant_depth_sampler`, `sample_quart_at_depth`) and
//! its tests. Grep over `src`+`crates` showed zero
//! production callers (comments only in
//! `vanilla_noise.rs`/`density.rs`/`router.rs`); the
//! equivalent live path is the single-owner scalar
//! searcher above (surface depth-0 and cave real-depth
//! routes in Status) — so the cluster was
//! dead copied code, not an integrator boundary in use.
//! Re-adding quart sampling requires a real production
//! caller replacing the depth-0 surface site (or another
//! real quart caller), a vanilla depth sampler (terrain
//! offset spline, Blocked below), the all-lane finite
//! guard, and updating this header in the same change;
//! sampling a bound router tree would still not by
//! itself be a vanilla-depth claim.
//! NOT LIVE — scoped out of the G1 claim:
//! `from_quantized_json`, demoted to
//! `#[cfg(test)]` only and absent from the production
//! build (this file's tests only), kept solely as the
//! import boundary for future preset/datapack
//! data and as the fixture/validation path retained tests
//! exercise; and the preset audit cluster
//! (`OverworldPresetProvenance` /
//! `OVERWORLD_PRESET_PROVENANCE` /
//! `VANILLA_PRESET_TRANSCRIBED` /
//! `VANILLA_OFFSETS_TRANSCRIBED` / `PresetBlockerAudit` /
//! `overworld_preset_blocker_audit` plus its
//! `preset_claim_has_offset_evidence` /
//! `offset_claim_matches_searched_offsets` /
//! `audit_counts_producible` predicates and compile-time
//! pins), demoted to `#[cfg(test)]` — grep-verified zero
//! production callers in `src`+`crates`, pinned only by
//! this file's tests, absent from the production build
//! (its pins therefore run in the test build only); no
//! `dead_code` allowance remains on it. Its sole-use
//! audit hooks `BedrockBiomeSource::offset_range_quantized`
//! / `nonzero_offset_count` / `point_count` are likewise
//! `#[cfg(test)]` (the last also has one `biome_params`
//! test caller; production reads the searcher's
//! `point_count`). `cave_biome_id` is likewise
//! `#[cfg(test)]`: zero production callers in
//! `src`+`crates`, this file's tests only (its inverse
//! `cave_biome_name` does have production callers in
//! `worldgen`). Promoting any of these requires removing
//! the cfg in the same change as a real production
//! caller. Other zero-production-caller `pub` items
//! demoted earlier (grep-verified, behaviour unchanged):
//! `from_bedrock_points_with_names` and
//! `BedrockBiomeSearcher::find_target` to private
//! (internal / own-test callers only).
//! `BedrockBiomeError` stays `pub` despite no caller naming
//! it: it is the error type in the `pub` signatures
//! production does call, so demoting it would not compile.
//! (`cave_bedrock_id_at_climate` stays `pub`: called
//! at `biome_params.rs:2115`, though that path has no
//! production caller today — see Status.) None of the
//! NOT LIVE items
//! may be counted toward G1 completeness. Dead sub-paths
//! with no such boundary role were deleted in this pass:
//! `horizon_source` (zero callers anywhere, escape hatch
//! bypassing this module's bound checks),
//! `bedrock_id_at_climate` (thin one-shot wrapper; retained
//! tests now call `searcher().find_climate(..)` directly),
//! and the `bedrock_id_for_horizon_name` /
//! `horizon_name_for_bedrock_id` helpers (zero callers in
//! `src`+`crates` outside this file's own tests; thin
//! duplicates of `biome_params::bedrock_id_for_java_name` /
//! `java_name_for_bedrock_id`, which retained tests now
//! exercise through `bedrock_id_in` directly).
//!
//! What this wrapper does: construction goes through Horizon's
//! `MultiNoiseBiomeSource::new` (and, cfg(test) only, its
//! `from_quantized_json`),
//! climate-target queries through
//! `MultiNoiseBiomeSource::parameters().searcher()` (Horizon
//! `ClimateSearch`, previous-result tie state included).
//! The only local logic is the boundary
//! translation Horizon cannot know: Bedrock numeric biome id
//! <-> `minecraft:<java_name>` (via the source's own name
//! table: `BEDROCK_BIOME_NAMES` overworld,
//! `NETHER_BIOME_NAMES` nether) and
//! rejecting names/ids with no Bedrock 1.21.50 equivalent
//! instead of silently substituting plains/ocean. Behaviour
//! note from adopting Horizon's source: a list over Horizon's
//! 65,536-entry index limit now fails construction
//! (`IndexError::TooManyEntries`) where the deleted local
//! searcher chunked it; the overworld list is far below the
//! limit (pinned by test here), but a future >65,536-point
//! datapack list would need Horizon-side chunking, not a
//! revived local searcher. The `expect`s in
//! `biome_params::BiomeSearcher` on this module's `Result`s are
//! sound only for `overworld()` / `nether()` /
//! `from_bedrock_points` / `from_bedrock_points_with_names` /
//! `from_horizon_entries` sources validated at construction;
//! do not copy them onto a `from_quantized_json` source fed by
//! untrusted data without handling the error.
//!
//! Blocked / version issues (grep-proven 2026-12-16, this lane;
//! none of these is papered over in the code below):
//!
//! - Horizon ships no biome preset table to adopt:
//!   `biome.rs` itself says "Vanilla biome JSON codecs and
//!   built-in preset builders remain separate work" and
//!   `from_quantized_json` is "Horizon's quantized import
//!   format... Built-in numeric tables stay private".
//!   `grep -rn OverworldBiomeBuilder crates/horizon-world/src/
//!   worldgen/biome.rs src/biome_params.rs` finds only comments
//!   in `biome_params.rs` recording its absence. So the point
//!   list still comes from our generated
//!   `biome_params::overworld_points()` (published bands/
//!   category tables, every offset the unverified 0.0; see
//!   `docs/BIOME_PRESET_DATA_GAP.md`). Wrapping the search in
//!   `MultiNoiseBiomeSource` does not close that data gap and
//!   must not be reported as vanilla preset adoption.
//! - Version mismatch: vendored Horizon is Java 26.3
//!   (`crates/horizon-core/src/version.rs`: `VERSION_ID =
//!   "26.3"`, `PROTOCOL_VERSION = 777`, `DATA_VERSION =
//!   5023`); this server is Bedrock 1.21.50 / protocol 766.
//!   The multi-noise search mechanics are version-agnostic,
//!   but biome *names* are not: a 26.3 datapack/quantized
//!   table can name biomes with no Bedrock 1.21.50 id. Hence
//!   construction-time validation here —
//!   `from_quantized_json` / `from_horizon_entries` reject any
//!   entry whose name is absent from `BEDROCK_BIOME_NAMES`
//!   (`UnknownBedrockBiome`), and `from_bedrock_points`
//!   rejects Bedrock hill/mutated variant ids the builder
//!   never targets and the name table does not carry (e.g.
//!   17 `desert_hills`) as `UnmappedBedrockId`. No fallback
//!   biome is ever substituted.
//! - No quart/`ClimateSampler` resolver exists in this
//!   module (deleted above, zero production callers): it
//!   would need six Horizon `DensitySampler`s, and the
//!   depth axis must be vanilla depth = y-gradient +
//!   terrain offset spline. Today depth is computed per
//!   column as a scalar (`biome_params::depth_at(qy,
//!   offset)` with the offset from
//!   `density::column_from_climate`); no offset-spline
//!   `DensitySampler` is exposed to this lane, so `Gen`
//!   keeps the climate-target searcher path above (the
//!   real `MultiNoiseBiomeSource` index). A bare
//!   y-gradient depth sampler would silently drop the
//!   offset term — do not wire one as "vanilla depth".
//! - `horizon_world::worldgen::biome::BiomeId(pub u32)` is a
//!   Java registry-snapshot identity used by other Horizon
//!   modules; `MultiNoiseBiomeSource`/`BiomeResolver` never
//!   produce or consume it, and it is not a Bedrock biome id.
//!   It is deliberately not mapped here.

use std::sync::OnceLock;

use horizon_world::worldgen::biome::{BiomeError, MultiNoiseBiomeSource};
use horizon_world::worldgen::climate::{
    BEDROCK_MAX_QUANTIZED_CLIMATE_MAGNITUDE as MAX_QUANTIZED_CLIMATE_MAGNITUDE, ClimateSearch,
    IndexError, MAX_CLIMATE_INDEX_ENTRIES as MAX_HORIZON_INDEX_ENTRIES,
    ParameterPoint as HorizonParameterPoint, TargetPoint as HorizonTargetPoint,
    bedrock_quantized_within_bound as quantized_within_bound, bedrock_target_within_bound,
};

use crate::biome_params;

// ---------------------------------------------------------------------
// Cave biome constants — single owner (G1 wave2;
// `CAVE_BIOMES`/`is_cave_biome`/`cave_biome_name` are
// `pub(crate)`, the `BIOME_*`/`CAVE_BIOME_IDS` constants
// private since 2026-12-17: zero qualified external
// callers, external code derives from `CAVE_BIOMES`).
//
// The three cave biomes that compete on the depth axis, in
// builder order (lush, dripstone, deep dark). [`CAVE_BIOMES`]
// is the single cave id<->name owner in this module: the
// cave filter (`cave_bedrock_id_at_climate`; production
// cave re-filters in `biome_source` — see Status),
// [`CAVE_BIOME_IDS`], [`is_cave_biome`], [`cave_biome_name`]
// and `cave_biome_id` (cfg(test)) derive from that table.
// `biome_params` is already re-pointed here (G1 integrator):
// its `BIOME_LUSH_CAVES` / `BIOME_DRIPSTONE_CAVES` /
// `BIOME_DEEP_DARK`, its `CAVE_BIOME_IDS`, its
// `is_cave_biome` delegate and the cave rows of its
// `BEDROCK_BIOME_NAMES` / `BEDROCK_DEFINITION_BIOMES` all
// derive from [`CAVE_BIOMES`] — no literal cave pair is
// restated there. Every cave fixture/test in this file
// likewise names this table (or the constants).
//
// `src/worldgen.rs`'s three `BIOME_*` cave constants now
// derive from [`CAVE_BIOMES`] (grep-verified), so no
// literal cave pair is restated there either.
// [`cave_biome_name`] is live: production callers in
// `worldgen` (`biome_name`, `require_known_biome_name`,
// `cave_material_biome_names`). `cave_biome_id` is not:
// grep over `src`+`crates` outside this file finds zero
// callers, so it is `#[cfg(test)]` only, absent from the
// production build; promoting it requires removing the
// cfg in the same change as a real production caller.

/// Bedrock id of `lush_caves`.
const BIOME_LUSH_CAVES: i32 = 187;
/// Bedrock id of `dripstone_caves`.
const BIOME_DRIPSTONE_CAVES: i32 = 188;
/// Bedrock id of `deep_dark`.
const BIOME_DEEP_DARK: i32 = 190;

/// The cave biomes, `(Bedrock id, bare name)`, in builder
/// order — the single cave id<->name owner in this module
/// (section above). [`CAVE_BIOME_IDS`], [`is_cave_biome`],
/// [`cave_biome_name`] and `cave_biome_id` (cfg(test))
/// derive from
/// this table and from nothing else; do not restate a cave
/// pair elsewhere in this module.
pub(crate) const CAVE_BIOMES: [(i32, &str); 3] = [
    (BIOME_LUSH_CAVES, "lush_caves"),
    (BIOME_DRIPSTONE_CAVES, "dripstone_caves"),
    (BIOME_DEEP_DARK, "deep_dark"),
];

/// The cave-id set, in builder order, derived from
/// [`CAVE_BIOMES`] (not a second table).
const CAVE_BIOME_IDS: [i32; 3] = [
    CAVE_BIOMES[0].0,
    CAVE_BIOMES[1].0,
    CAVE_BIOMES[2].0,
];

/// True for exactly the three cave biomes in
/// [`CAVE_BIOMES`]. `const` (manual scan of the one table
/// above, no restated membership list) so the predicate's
/// exact truth table is pinned at compile time below, not
/// only by the runtime tests over named biome ids.
#[inline]
pub(crate) const fn is_cave_biome(biome: i32) -> bool {
    let mut i = 0;
    while i < CAVE_BIOMES.len() {
        if CAVE_BIOMES[i].0 == biome {
            return true;
        }
        i += 1;
    }
    false
}

/// Bare cave-biome name for `id`, from [`CAVE_BIOMES`]
/// only; `None` — never a substituted fallback — for any
/// non-cave id. This is the cave-scoped id->name lookup:
/// unlike [`surface_biome_name`] it names no surface,
/// hill, nether or End biome.
///
/// Live (section above): production callers in
/// `worldgen`, plus the compile-time pin below.
#[inline]
pub(crate) const fn cave_biome_name(id: i32) -> Option<&'static str> {
    let mut i = 0;
    while i < CAVE_BIOMES.len() {
        if CAVE_BIOMES[i].0 == id {
            return Some(CAVE_BIOMES[i].1);
        }
        i += 1;
    }
    None
}

/// Cave Bedrock id for a cave-biome name, bare or with
/// exactly one `minecraft:` prefix, from [`CAVE_BIOMES`]
/// only; `None` for every non-cave or unknown name.
/// Strict like [`bedrock_id_in`]: no case, whitespace,
/// foreign-namespace or repeated-prefix normalisation.
///
/// The exact inverse of [`cave_biome_name`] over
/// [`CAVE_BIOMES`]. `#[cfg(test)]` / NOT LIVE (section
/// above): zero production callers in `src`+`crates`,
/// this file's tests only, absent from the production
/// build; promoting it requires removing the cfg in the
/// same change as a real production caller.
#[cfg(all(test, feature = "g1-tests"))]
#[inline]
pub(crate) fn cave_biome_id(name: &str) -> Option<i32> {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    CAVE_BIOMES
        .iter()
        .find(|(_, entry_name)| *entry_name == bare)
        .map(|(id, _)| *id)
}

// The set is three distinct ids in builder order; pinned at
// compile time so a duplicated/reordered entry fails here,
// not in generation. The predicate pin additionally covers
// the ids runtime tests over the name table cannot reach:
// the `-1` no-biome sentinel and the `i32` extremes must
// never read as cave (a range/`>=` rewrite of the predicate
// would admit them), and the non-cave ids flanking/between
// the cave ids (`BIOME_LUSH_CAVES - 1` meadow,
// `BIOME_DEEP_DARK - 1` stony peaks, `BIOME_DEEP_DARK + 1`
// mangrove swamp) stay out — in particular the set is not
// the contiguous range lush..=deep_dark.
const _: () = {
    // Exact name check, byte-wise so the pin stays const
    // on any toolchain (same pattern as bamboo's soil pin):
    // `is_some()` alone would let a swapped/misspelled cave
    // name in CAVE_BIOMES pass the compile-time pin.
    const fn cave_name_is(actual: Option<&str>, expected: &str) -> bool {
        let actual = match actual {
            Some(name) => name.as_bytes(),
            None => return false,
        };
        let expected = expected.as_bytes();
        if actual.len() != expected.len() {
            return false;
        }
        let mut i = 0;
        while i < actual.len() {
            if actual[i] != expected[i] {
                return false;
            }
            i += 1;
        }
        true
    }
    assert!(
    // Exact ids, not only builder order: an id drift that
    // preserved ordering (e.g. deep_dark 190 -> 191) must
    // fail here, not only in the runtime literal-table pin.
    BIOME_LUSH_CAVES == 187
        && BIOME_DRIPSTONE_CAVES == 188
        && BIOME_DEEP_DARK == 190
        && CAVE_BIOME_IDS[0] == 187
        && CAVE_BIOME_IDS[1] == 188
        && CAVE_BIOME_IDS[2] == 190
        && CAVE_BIOME_IDS[0] < CAVE_BIOME_IDS[1]
        && CAVE_BIOME_IDS[1] < CAVE_BIOME_IDS[2]
        // Literal ids stated directly, not only via the
        // named constants, the derived id array, or flank
        // arithmetic: the owner-table rows, the predicate
        // and the name lookup must answer for 187/188/190
        // themselves, and the literal flanking/between
        // ids 186/189/191 must stay out (the cave set is
        // not the contiguous 187..=190 range).
        && CAVE_BIOMES[0].0 == 187
        && CAVE_BIOMES[1].0 == 188
        && CAVE_BIOMES[2].0 == 190
        && is_cave_biome(187)
        && is_cave_biome(188)
        && is_cave_biome(190)
        && !is_cave_biome(186)
        && !is_cave_biome(189)
        && !is_cave_biome(191)
        && cave_name_is(cave_biome_name(187), "lush_caves")
        && cave_name_is(cave_biome_name(188), "dripstone_caves")
        && cave_name_is(cave_biome_name(190), "deep_dark")
        && cave_biome_name(186).is_none()
        && cave_biome_name(189).is_none()
        && cave_biome_name(191).is_none()
        && is_cave_biome(BIOME_LUSH_CAVES)
        && is_cave_biome(BIOME_DRIPSTONE_CAVES)
        && is_cave_biome(BIOME_DEEP_DARK)
        && !is_cave_biome(BIOME_LUSH_CAVES - 1)
        && !is_cave_biome(BIOME_DEEP_DARK - 1)
        && !is_cave_biome(BIOME_DEEP_DARK + 1)
        && !is_cave_biome(-1)
        && !is_cave_biome(i32::MIN)
        && !is_cave_biome(i32::MAX)
        && cave_name_is(cave_biome_name(BIOME_LUSH_CAVES), "lush_caves")
        && cave_name_is(
            cave_biome_name(BIOME_DRIPSTONE_CAVES),
            "dripstone_caves",
        )
        && cave_name_is(cave_biome_name(BIOME_DEEP_DARK), "deep_dark")
        && cave_biome_name(BIOME_LUSH_CAVES - 1).is_none()
        && cave_biome_name(BIOME_DEEP_DARK - 1).is_none()
        && cave_biome_name(BIOME_DEEP_DARK + 1).is_none()
        && cave_biome_name(-1).is_none()
        && cave_biome_name(i32::MIN).is_none()
        && cave_biome_name(i32::MAX).is_none()
    );
};

/// Exhaustive `cave_biome_id` <-> `cave_biome_name`
/// round-trip for the production-caller prep above: the
/// literal table, both directions composed, every id in
/// and around the plausible range, and every name in
/// every biome name table the crate carries — a name
/// resolves through the cave lookup exactly when it is a
/// cave name, bare or with one `minecraft:` prefix, and
/// strictness mutations never resolve.
#[cfg(all(test, feature = "g1-tests"))]
mod cave_biome_id_name_tests {
    use super::{
        cave_biome_id, cave_biome_name, is_cave_biome, CAVE_BIOME_IDS,
        CAVE_BIOMES,
    };
    use crate::biome_params;

    #[test]
    fn cave_biome_id_name_round_trip_is_exhaustive() {
        // Literal owner table: id/name drift in CAVE_BIOMES
        // itself (which biome_params now derives from, so
        // agreement tests alone cannot catch it) fails here.
        assert_eq!(
            CAVE_BIOMES,
            [
                (187, "lush_caves"),
                (188, "dripstone_caves"),
                (190, "deep_dark"),
            ]
        );
        assert_eq!(CAVE_BIOME_IDS, [187, 188, 190]);
        for (id, name) in CAVE_BIOMES {
            assert_eq!(cave_biome_name(id), Some(name), "id {id}");
            assert_eq!(cave_biome_id(name), Some(id), "{name}");
            assert_eq!(
                cave_biome_id(&format!("minecraft:{name}")),
                Some(id),
                "minecraft:{name}"
            );
            assert_eq!(
                cave_biome_id(cave_biome_name(id).unwrap()),
                Some(id),
                "{name} id->name->id"
            );
            assert_eq!(
                cave_biome_name(cave_biome_id(name).unwrap()),
                Some(name),
                "{name} name->id->name"
            );
            for bad in [
                format!("minecraft:minecraft:{name}"),
                format!("foo:{name}"),
                format!(" {name}"),
                format!("{name} "),
                format!("{name}s"),
                name.to_uppercase(),
                format!("Minecraft:{name}"),
            ] {
                assert_eq!(cave_biome_id(&bad), None, "{bad:?}");
            }
        }
        // Every id: name present exactly for cave ids, and
        // any name yielded resolves back to its id.
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            assert_eq!(
                cave_biome_name(id).is_some(),
                is_cave_biome(id),
                "id {id}"
            );
            assert_eq!(
                cave_biome_name(id),
                CAVE_BIOMES
                    .iter()
                    .find(|(entry_id, _)| *entry_id == id)
                    .map(|(_, name)| *name),
                "id {id}"
            );
            if let Some(name) = cave_biome_name(id) {
                assert_eq!(cave_biome_id(name), Some(id), "id {id}");
                assert_eq!(
                    cave_biome_id(&format!("minecraft:{name}")),
                    Some(id),
                    "id {id}"
                );
            }
        }
        // Every name in every carried table: resolves
        // exactly when its row is a cave row. Covers the
        // 87 definition identifiers, the overworld Java
        // names, the nether names and the Java aliases
        // (none of which is a cave name).
        for table in [
            biome_params::BEDROCK_DEFINITION_BIOMES,
            biome_params::BEDROCK_BIOME_NAMES,
            biome_params::NETHER_BIOME_NAMES,
        ] {
            for (id, name) in table {
                let expected = is_cave_biome(*id).then_some(*id);
                assert_eq!(cave_biome_id(name), expected, "{name}");
                assert_eq!(
                    cave_biome_id(&format!("minecraft:{name}")),
                    expected,
                    "minecraft:{name}"
                );
                if expected.is_some() {
                    assert_eq!(cave_biome_name(*id), Some(*name), "{name}");
                }
            }
        }
        for (alias, id) in biome_params::JAVA_BIOME_ALIASES {
            assert_eq!(
                cave_biome_id(alias),
                is_cave_biome(*id).then_some(*id),
                "alias {alias}"
            );
        }
        for bad in ["", "minecraft:", "cave", "lush_cave", "deepdark"] {
            assert_eq!(cave_biome_id(bad), None, "{bad:?}");
        }
    }

    /// Production `worldgen::biome_name` pin, cave-scoped:
    /// its cave-first precedence (`cave_biome_name` before
    /// the definition lookup) must never mask drift -- the
    /// cave ids answer verbatim their rows of the 87-entry
    /// definition table, no Java alias is ever emitted
    /// (none targets a cave id, and none is emitted for
    /// its own id either), and over the whole plausible
    /// domain plus the `i32` extremes the emitted set is
    /// exactly the 87 definition spellings, `None`
    /// elsewhere, never a substituted fallback.
    #[test]
    fn production_biome_name_cave_rows_verbatim_never_alias() {
        use crate::worldgen::biome_name;
        let definitions =
            biome_params::BEDROCK_DEFINITION_BIOMES;
        assert_eq!(definitions.len(), 87);
        // Literal cave rows, stated independently of
        // CAVE_BIOMES (which the definition table derives
        // its cave rows from, so agreement alone is
        // tautological): each occurs exactly once in the
        // 87, and both the cave owner and the production
        // lookup answer it verbatim.
        for (id, name) in [
            (187, "lush_caves"),
            (188, "dripstone_caves"),
            (190, "deep_dark"),
        ] {
            assert_eq!(
                definitions
                    .iter()
                    .filter(|row| **row == (id, name))
                    .count(),
                1,
                "cave row ({id}, {name}) in the 87"
            );
            assert_eq!(cave_biome_name(id), Some(name));
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                Some(name),
                "definition id {id}"
            );
            assert_eq!(biome_name(id), Some(name), "cave id {id}");
        }
        // Aliases never emitted: no alias row targets a
        // cave id (a cave Java alias would be shadowed by
        // the cave-first precedence and must fail here,
        // not silently), and for every alias row the
        // production name is the definition spelling.
        assert_eq!(biome_params::JAVA_BIOME_ALIASES.len(), 27);
        for (alias, id) in biome_params::JAVA_BIOME_ALIASES {
            assert!(
                !is_cave_biome(*id),
                "alias {alias} targets cave id {id}"
            );
            assert_ne!(
                biome_name(*id),
                Some(*alias),
                "alias {alias} emitted for id {id}"
            );
            assert_eq!(
                biome_name(*id),
                biome_params::bedrock_definition_name(*id),
                "id {id} ({alias})"
            );
        }
        // Exhaustive domain plus extremes: `Some` exactly
        // for the 87 definition ids, always that row's
        // spelling; the emitted set is exactly those 87
        // names, carrying all three cave names and no
        // alias.
        let mut emitted: Vec<&str> = Vec::new();
        for id in (-5..=210)
            .chain([i32::MIN, -1, 194, 1_000, i32::MAX])
        {
            let expected = definitions
                .iter()
                .find(|(entry_id, _)| *entry_id == id)
                .map(|(_, name)| *name);
            assert_eq!(biome_name(id), expected, "id {id}");
            if let Some(name) = biome_name(id) {
                if !emitted.contains(&name) {
                    emitted.push(name);
                }
            }
        }
        assert_eq!(emitted.len(), 87, "emitted {emitted:?}");
        for (alias, _) in biome_params::JAVA_BIOME_ALIASES {
            assert!(
                !emitted.contains(&alias),
                "alias {alias} emitted"
            );
        }
        for (_, name) in CAVE_BIOMES {
            assert!(emitted.contains(&name), "{name} not emitted");
        }
        // Flanking non-cave ids and the extremes, literal:
        // the cave set is not the contiguous 187..=190
        // range, and no extreme reads as a biome.
        assert_eq!(biome_name(186), Some("meadow"));
        assert_eq!(biome_name(189), Some("stony_peaks"));
        assert_eq!(biome_name(191), Some("mangrove_swamp"));
        assert_eq!(biome_name(-1), None);
        assert_eq!(biome_name(i32::MIN), None);
        assert_eq!(biome_name(i32::MAX), None);
    }

    #[test]
    fn cave_roundtrip_namespaced_pairwise_and_strict_pins() {
        // The named constants themselves, not only the
        // table built from them, carry the literal ids.
        assert_eq!(
            (
                super::BIOME_LUSH_CAVES,
                super::BIOME_DRIPSTONE_CAVES,
                super::BIOME_DEEP_DARK,
            ),
            (187, 188, 190)
        );
        // Bijectivity as sets against literals, not only
        // CAVE_BIOMES against itself: bare names, namespaced
        // names and ids each map onto exactly the other
        // literal set, with no duplicate collapsing the
        // image (cardinality 3 preserved in both directions).
        let literal = [
            (187, "lush_caves"),
            (188, "dripstone_caves"),
            (190, "deep_dark"),
        ];
        assert_eq!(CAVE_BIOMES, literal);
        let mut ids_from_bare: Vec<i32> = literal
            .iter()
            .map(|(_, name)| cave_biome_id(name).unwrap())
            .collect();
        assert_eq!(ids_from_bare.len(), 3);
        ids_from_bare.sort_unstable();
        assert_eq!(ids_from_bare, [187, 188, 190]);
        let mut ids_from_namespaced: Vec<i32> = literal
            .iter()
            .map(|(_, name)| {
                cave_biome_id(&format!("minecraft:{name}")).unwrap()
            })
            .collect();
        assert_eq!(ids_from_namespaced.len(), 3);
        ids_from_namespaced.sort_unstable();
        assert_eq!(ids_from_namespaced, [187, 188, 190]);
        let mut names_from_ids: Vec<&str> = literal
            .iter()
            .map(|(id, _)| cave_biome_name(*id).unwrap())
            .collect();
        assert_eq!(names_from_ids.len(), 3);
        names_from_ids.sort_unstable();
        assert_eq!(
            names_from_ids,
            ["deep_dark", "dripstone_caves", "lush_caves"]
        );
        let mut namespaced_from_ids: Vec<String> = literal
            .iter()
            .map(|(id, _)| {
                format!("minecraft:{}", cave_biome_name(*id).unwrap())
            })
            .collect();
        namespaced_from_ids.sort_unstable();
        let mut namespaced_deduped = namespaced_from_ids.clone();
        namespaced_deduped.dedup();
        assert_eq!(
            namespaced_deduped.len(),
            3,
            "namespaced image must not collapse: {namespaced_from_ids:?}"
        );
        assert_eq!(
            namespaced_from_ids,
            [
                "minecraft:deep_dark".to_string(),
                "minecraft:dripstone_caves".to_string(),
                "minecraft:lush_caves".to_string(),
            ]
        );
        for (id, name) in CAVE_BIOMES {
            let namespaced = format!("minecraft:{name}");
            // Namespaced composition, both ways: the
            // exhaustive pin above composes only the bare
            // name, so a prefix-strip that resolved to a
            // neighbouring cave id would slip past it.
            assert_eq!(
                cave_biome_name(cave_biome_id(&namespaced).unwrap()),
                Some(name),
                "{namespaced} name->id->name"
            );
            assert_eq!(
                cave_biome_id(&format!(
                    "minecraft:{}",
                    cave_biome_name(id).unwrap()
                )),
                Some(id),
                "{name} id->name->namespaced->id"
            );
            // Output is always bare (never namespaced), and
            // re-namespacing it reproduces the input exactly:
            // exactly one prefix is stripped, none is added
            // by the id->name direction.
            assert!(
                !cave_biome_name(id).unwrap().contains(':'),
                "id {id} name must be bare"
            );
            assert_eq!(
                format!(
                    "minecraft:{}",
                    cave_biome_name(
                        cave_biome_id(&namespaced).unwrap()
                    )
                    .unwrap()
                ),
                namespaced,
                "{namespaced} reconstruction"
            );
            // Pairwise: no cave name/id ever answers as a
            // different cave biome (injectivity, stated
            // directly rather than via table equality).
            for (other_id, other_name) in CAVE_BIOMES {
                if other_id != id {
                    assert_ne!(cave_biome_id(name), Some(other_id), "{name}");
                    assert_ne!(
                        cave_biome_id(&namespaced),
                        Some(other_id),
                        "{namespaced}"
                    );
                    assert_ne!(
                        cave_biome_name(id),
                        Some(other_name),
                        "id {id}"
                    );
                    // Namespacing itself is injective: one
                    // cave's namespaced spelling is neither
                    // another cave's bare name nor its
                    // namespaced spelling.
                    assert_ne!(namespaced, other_name, "{namespaced}");
                    assert_ne!(
                        namespaced,
                        format!("minecraft:{other_name}"),
                        "{namespaced}"
                    );
                }
            }
            // Strictness shapes the exhaustive pin does not
            // mutate: suffix/prefix punctuation, tab or
            // newline padding, path forms, unicode
            // lookalikes/padding, mixed case and a doubled
            // separator never resolve.
            for bad in [
                format!("minecraft:{name}:extra"),
                format!("minecraft{name}"),
                format!("{name}:"),
                format!("\t{name}"),
                format!("{name}\n"),
                format!("minecraft:/{name}"),
                format!("minecraft:minecraft:{name}"),
                format!("MINECRAFT:{name}"),
                format!("minecraft:{}", name.to_uppercase()),
                format!(":{name}"),
                format!("minecraft::{name}"),
                format!("minecraft: {name}"),
                format!("minecraft:{name} "),
                format!(" minecraft:{name}"),
                format!("_{name}"),
                format!("{name}_"),
                name.replace('_', "-"),
                format!("minecraft:{}", name.replace('_', "-")),
                format!("\u{feff}{name}"),
                format!("{name}\0"),
                format!("minecraft://{name}"),
                format!("minecraft:./{name}"),
                format!("./minecraft:{name}"),
                format!("minecraft:biome/{name}"),
                format!("minecraft:{name}/"),
                format!("minecraft:{name}.json"),
                format!("minecraft\u{ff1a}{name}"),
                format!("minecraft:{}", name.replace('_', "\u{ff3f}")),
                format!("\u{00a0}{name}"),
                format!("minecraft:{name}\u{200b}"),
                format!("minecraft:{name}\r"),
                format!("\r\nminecraft:{name}"),
                format!("{}{}", name[..1].to_uppercase(), &name[1..]),
                format!(
                    "minecraft:{}{}",
                    name[..1].to_uppercase(),
                    &name[1..]
                ),
                name.replace('_', "__"),
                format!("minecraft:{}", name.replace('_', "__")),
            ] {
                assert_eq!(cave_biome_id(&bad), None, "{bad:?}");
            }
        }
        // Combined-domain cardinality/injectivity: the
        // accepted domain is exactly six spellings (three
        // bare + three namespaced), pairwise distinct and
        // bare/namespaced-disjoint, mapping onto exactly
        // three ids with each id's preimage exactly its
        // two spellings -- no third spelling of any cave,
        // and no spelling shared between caves.
        let mut spellings: Vec<String> = Vec::new();
        for (_, name) in literal {
            spellings.push(name.to_string());
            spellings.push(format!("minecraft:{name}"));
        }
        assert_eq!(spellings.len(), 6);
        let mut spellings_sorted = spellings.clone();
        spellings_sorted.sort_unstable();
        let mut spellings_deduped = spellings_sorted.clone();
        spellings_deduped.dedup();
        assert_eq!(
            spellings_deduped.len(),
            6,
            "accepted spellings must not collapse: {spellings_sorted:?}"
        );
        assert_eq!(
            spellings_sorted,
            [
                "deep_dark".to_string(),
                "dripstone_caves".to_string(),
                "lush_caves".to_string(),
                "minecraft:deep_dark".to_string(),
                "minecraft:dripstone_caves".to_string(),
                "minecraft:lush_caves".to_string(),
            ]
        );
        for (id, name) in literal {
            let preimage: Vec<&String> = spellings
                .iter()
                .filter(|spelling| cave_biome_id(spelling) == Some(id))
                .collect();
            assert_eq!(preimage.len(), 2, "id {id} preimage {preimage:?}");
            assert!(preimage.contains(&&name.to_string()), "id {id}");
            assert!(
                preimage.contains(&&format!("minecraft:{name}")),
                "id {id}"
            );
            // Namespaced shape, stated directly: exactly
            // one colon, prefix exactly `minecraft`, suffix
            // exactly the bare name in `[a-z_]` with no
            // separator, and total length prefix+1+bare.
            let namespaced = format!("minecraft:{name}");
            assert_eq!(namespaced.matches(':').count(), 1, "{namespaced}");
            let (prefix, suffix) = namespaced.split_once(':').unwrap();
            assert_eq!(prefix, "minecraft", "{namespaced}");
            assert_eq!(suffix, name, "{namespaced}");
            assert_eq!(namespaced.len(), 10 + name.len(), "{namespaced}");
            assert!(
                suffix
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{namespaced} suffix charset"
            );
            assert_ne!(namespaced, name, "{namespaced} vs its bare name");
            // Further strict shapes: namespace spelling/
            // spacing mutations, tab padding inside the
            // prefix, path/backslash/dot/hyphen decoration,
            // trailing separators, and unicode homoglyphs
            // or zero-width/NBSP intrusions never resolve.
            for bad in [
                format!("minecraf:{name}"),
                format!("minecrafts:{name}"),
                format!("minecraft :{name}"),
                format!("minecraft:\t{name}"),
                format!("mine-craft:{name}"),
                format!("minecraft:{name}\t"),
                format!("{name}/"),
                format!("minecraft:{name}\\"),
                format!("minecraft:.{name}"),
                format!("minecraft:-{name}"),
                format!("minecraft:{name}-"),
                format!("minecraft:{name}::"),
                format!("minecraft:{}", name.replace('a', "\u{0430}")),
                format!("minecraft:{}", name.replace('e', "\u{0435}")),
                format!("minecraft:{}\u{200b}", &name[..2]),
                format!("minecraft:\u{00a0}{name}"),
            ] {
                assert_eq!(cave_biome_id(&bad), None, "{bad:?}");
            }
        }
        // Namespaced-only cardinality/injectivity, isolated
        // from the bare spellings above: the three
        // `minecraft:` spellings are pairwise distinct, map
        // injectively onto exactly the three cave ids (image
        // cardinality equals domain cardinality, so no two
        // namespaced spellings collapse onto one cave), each
        // cave id has exactly one namespaced preimage -- its
        // own `minecraft:<bare name>` -- and reconstructing
        // the namespaced spelling from the image id returns
        // the original spelling verbatim.
        let namespaced_domain = [
            "minecraft:lush_caves",
            "minecraft:dripstone_caves",
            "minecraft:deep_dark",
        ];
        assert_eq!(namespaced_domain.len(), 3);
        assert_eq!(namespaced_domain.len(), CAVE_BIOMES.len());
        let mut namespaced_sorted = namespaced_domain.to_vec();
        namespaced_sorted.sort_unstable();
        namespaced_sorted.dedup();
        assert_eq!(
            namespaced_sorted.len(),
            namespaced_domain.len(),
            "namespaced cave spellings must not collapse: \
             {namespaced_domain:?}"
        );
        let mut namespaced_image: Vec<i32> = namespaced_domain
            .iter()
            .map(|spelling| cave_biome_id(spelling).unwrap())
            .collect();
        assert_eq!(namespaced_image.len(), namespaced_domain.len());
        namespaced_image.sort_unstable();
        namespaced_image.dedup();
        assert_eq!(
            namespaced_image.len(),
            namespaced_domain.len(),
            "namespaced cave lookup must be injective"
        );
        assert_eq!(namespaced_image, CAVE_BIOME_IDS);
        for (id, name) in literal {
            let preimage: Vec<&&str> = namespaced_domain
                .iter()
                .filter(|spelling| cave_biome_id(spelling) == Some(id))
                .collect();
            assert_eq!(
                preimage.len(),
                1,
                "id {id} namespaced preimage {preimage:?}"
            );
            assert_eq!(
                preimage[0].to_string(),
                format!("minecraft:{name}"),
                "id {id} sole namespaced preimage"
            );
        }
        for (i, spelling) in namespaced_domain.iter().enumerate() {
            for other in &namespaced_domain[i + 1..] {
                assert_ne!(spelling, other);
                assert_ne!(
                    cave_biome_id(spelling),
                    cave_biome_id(other),
                    "{spelling} vs {other} must not share a cave id"
                );
            }
            let id = cave_biome_id(spelling).unwrap();
            assert!(is_cave_biome(id), "{spelling} -> {id}");
            assert_eq!(
                format!("minecraft:{}", cave_biome_name(id).unwrap()),
                *spelling,
                "{spelling} namespaced reconstruction"
            );
        }
        // Surjectivity boundary: non-cave names -- including
        // the flanking/between biomes (meadow 186,
        // stony_peaks 189, mangrove_swamp 191) -- resolve in
        // neither spelling, so the bijection's domain is
        // exactly the three cave names, not a wider set.
        for non_cave in [
            "plains",
            "meadow",
            "stony_peaks",
            "mangrove_swamp",
            "cave",
            "deep_dark2",
        ] {
            assert_eq!(cave_biome_id(non_cave), None, "{non_cave}");
            assert_eq!(
                cave_biome_id(&format!("minecraft:{non_cave}")),
                None,
                "minecraft:{non_cave}"
            );
        }
    }

    #[test]
    fn possible_biomes_include_exactly_the_cave_biomes() {
        // Horizon's multi-noise `possible_biomes` is the
        // set of its entry names; `BedrockBiomeSource`
        // carries no such method, so read that same set
        // off its Horizon index entries. The overworld
        // possible set must carry all three cave names
        // (the depth competition can emit them), each
        // round-tripping id<->name through the cave
        // owner, and no fourth cave name; the nether
        // possible set carries none.
        // Raw entry names first: collecting straight
        // into the `possible_biomes` BTreeSet would
        // silently dedup a duplicated cave entry, so
        // multiplicity is pinned on the raw list below
        // before the set is derived from it.
        let raw_possible: Vec<&str> =
            super::BedrockBiomeSource::overworld()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
        let possible: std::collections::BTreeSet<&str> =
            raw_possible.iter().copied().collect();
        // No duplicates, cave-scoped: the builder emits
        // exactly one underground/bottom point per cave
        // biome (surface biomes repeat legitimately over
        // their parameter boxes and depth copies, so the
        // whole raw list is not duplicate-free). Every
        // raw cave or cave-like entry, sorted, is exactly
        // the three cave names once each -- a second
        // lush/dripstone/deep-dark point, or a cave-like
        // misspelling beside them, fails here even though
        // the BTreeSet above would hide it.
        let mut cave_raw: Vec<&str> = raw_possible
            .iter()
            .copied()
            .filter(|name| {
                cave_biome_id(name).is_some()
                    || name.contains("cave")
                    || *name == "minecraft:deep_dark"
            })
            .collect();
        cave_raw.sort_unstable();
        assert_eq!(
            cave_raw,
            [
                "minecraft:deep_dark",
                "minecraft:dripstone_caves",
                "minecraft:lush_caves",
            ],
            "duplicate or extra cave entry in raw \
             overworld entries: {cave_raw:?}"
        );
        for (id, name) in CAVE_BIOMES {
            let namespaced = format!("minecraft:{name}");
            assert_eq!(
                raw_possible
                    .iter()
                    .filter(|entry| **entry == namespaced)
                    .count(),
                1,
                "{namespaced} (id {id}) must occur exactly \
                 once in raw overworld entries"
            );
        }
        for (id, name) in CAVE_BIOMES {
            let namespaced = format!("minecraft:{name}");
            assert!(
                possible.contains(namespaced.as_str()),
                "{namespaced} not in overworld possible_biomes"
            );
            assert_eq!(
                cave_biome_id(&namespaced),
                Some(id),
                "{namespaced}"
            );
            assert_eq!(cave_biome_name(id), Some(name), "id {id}");
        }
        let cave_possible: Vec<&str> = possible
            .iter()
            .copied()
            .filter(|name| cave_biome_id(name).is_some())
            .collect();
        assert_eq!(
            cave_possible,
            [
                "minecraft:deep_dark",
                "minecraft:dripstone_caves",
                "minecraft:lush_caves",
            ]
        );
        let mut cave_ids: Vec<i32> = cave_possible
            .iter()
            .map(|name| cave_biome_id(name).unwrap())
            .collect();
        cave_ids.sort_unstable();
        assert_eq!(cave_ids, CAVE_BIOME_IDS);
        assert_eq!(cave_ids, [187, 188, 190]);
        // Independent of `cave_biome_id` (which by
        // construction recognises only the three owner
        // names, so filtering through it alone could not
        // see a fourth cave-like entry such as a
        // misspelled `lush_cave`): every possible name
        // that even reads as a cave biome -- carrying
        // `cave`, or the deep dark -- is exactly the
        // same literal three, in set order.
        let cave_like_possible: Vec<&str> = possible
            .iter()
            .copied()
            .filter(|name| {
                name.contains("cave") || *name == "minecraft:deep_dark"
            })
            .collect();
        assert_eq!(
            cave_like_possible,
            [
                "minecraft:deep_dark",
                "minecraft:dripstone_caves",
                "minecraft:lush_caves",
            ]
        );
        // Multiplicity, normalization-proof: the
        // exact-string raw/set pins above cannot see a second
        // cave point entered under a variant spelling
        // (different case, surrounding whitespace, `-`
        // for `_`, or bare beside namespaced) -- it
        // would neither match `cave_raw` nor dedup
        // against the namespaced entry in the set, so
        // the cave count would silently be wrong.
        // Normalized (trim, lowercase, namespace
        // stripped, `-` -> `_`), every raw cave-like
        // entry is still exactly the three cave names
        // once each, and the raw cave count equals the
        // set cave count: no dedup hid a cave point.
        let mut cave_raw_normalized: Vec<String> = raw_possible
            .iter()
            .map(|name| {
                let lowered = name.trim().to_ascii_lowercase();
                let bare: &str = lowered
                    .strip_prefix("minecraft:")
                    .unwrap_or(lowered.as_str());
                bare.replace('-', "_")
            })
            .filter(|name| {
                name.contains("cave")
                    || name.contains("deep_dark")
                    || name.contains("deepdark")
            })
            .collect();
        cave_raw_normalized.sort_unstable();
        assert_eq!(
            cave_raw_normalized,
            vec![
                "deep_dark".to_string(),
                "dripstone_caves".to_string(),
                "lush_caves".to_string(),
            ],
            "duplicate or variant-spelled cave entry in \
             raw overworld entries: {cave_raw_normalized:?}"
        );
        for (id, name) in CAVE_BIOMES {
            assert_eq!(
                cave_raw_normalized
                    .iter()
                    .filter(|entry| entry.as_str() == name)
                    .count(),
                1,
                "{name} (id {id}) must occur exactly once \
                 in normalized raw overworld entries"
            );
        }
        assert_eq!(
            cave_raw.len(),
            cave_possible.len(),
            "cave multiplicity changed raw -> possible_biomes \
             set: dedup hid a cave entry"
        );
        assert_eq!(cave_raw.len(), 3, "raw cave multiplicity");
        // Nether: no cave biome, pinned as the exact
        // possible set (the five preset names in set
        // order), not merely "none recognised as cave"
        // -- so a cave name, cave-like misspelling, or
        // any sixth biome entering the nether source
        // fails here by name.
        // Raw nether entries first, same reason as the
        // overworld list above: the BTreeSet would hide
        // a duplicated nether point. Sorted raw entries
        // are exactly the five preset names once each,
        // and raw/set lengths agree (no dedup happened).
        let nether_raw: Vec<&str> =
            super::BedrockBiomeSource::nether()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
        let mut nether_raw_sorted = nether_raw.clone();
        nether_raw_sorted.sort_unstable();
        assert_eq!(
            nether_raw_sorted,
            [
                "minecraft:basalt_deltas",
                "minecraft:crimson_forest",
                "minecraft:nether_wastes",
                "minecraft:soul_sand_valley",
                "minecraft:warped_forest",
            ],
            "duplicate or extra entry in raw nether \
             entries: {nether_raw_sorted:?}"
        );
        let nether_possible: std::collections::BTreeSet<&str> =
            nether_raw.iter().copied().collect();
        assert_eq!(
            nether_raw.len(),
            nether_possible.len(),
            "duplicate entry deduped out of nether \
             possible_biomes"
        );
        assert!(
            nether_possible
                .iter()
                .all(|name| cave_biome_id(name).is_none()),
            "nether possible_biomes carries a cave biome"
        );
        assert!(
            nether_possible.iter().all(|name| {
                !name.contains("cave") && *name != "minecraft:deep_dark"
            }),
            "nether possible_biomes carries a cave-like biome"
        );
        assert_eq!(
            nether_possible,
            [
                "minecraft:basalt_deltas",
                "minecraft:crimson_forest",
                "minecraft:nether_wastes",
                "minecraft:soul_sand_valley",
                "minecraft:warped_forest",
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<&str>>()
        );
        // Raw cave-in-nether multiplicity, as a set:
        // the exact five-name raw/set pins above imply
        // it, but state it directly so a cave entry
        // entering (or duplicating in) the raw nether
        // list fails by cave name/count, not only as a
        // sixth sorted entry. Cave-filtered raw nether
        // entries are exactly the empty list and empty
        // set (raw/set lengths agree at zero: no dedup
        // hid one), every cave name occurs zero times
        // raw in either spelling, and the normalized
        // (trim, lowercase, namespace stripped,
        // `-` -> `_`) cave list is likewise empty with
        // zero per-name multiplicity -- a variant-
        // spelled cave point cannot slip past.
        // Symmetrically each nether preset name occurs
        // exactly once raw, so the raw list and its
        // possible set both have multiplicity five.
        let cave_nether_raw: Vec<&str> = nether_raw
            .iter()
            .copied()
            .filter(|name| {
                cave_biome_id(name).is_some()
                    || name.contains("cave")
                    || *name == "minecraft:deep_dark"
            })
            .collect();
        assert_eq!(
            cave_nether_raw,
            Vec::<&str>::new(),
            "cave entry in raw nether entries: \
             {cave_nether_raw:?}"
        );
        let cave_nether_set: std::collections::BTreeSet<&str> =
            cave_nether_raw.iter().copied().collect();
        assert_eq!(
            cave_nether_set,
            std::collections::BTreeSet::<&str>::new(),
            "cave entry in nether possible_biomes set"
        );
        assert_eq!(cave_nether_raw.len(), 0, "raw cave nether count");
        assert_eq!(
            cave_nether_raw.len(),
            cave_nether_set.len(),
            "cave multiplicity changed raw nether -> set"
        );
        for (id, name) in CAVE_BIOMES {
            let namespaced = format!("minecraft:{name}");
            assert_eq!(
                nether_raw
                    .iter()
                    .filter(|entry| **entry == namespaced)
                    .count(),
                0,
                "{namespaced} (id {id}) in raw nether entries"
            );
            assert_eq!(
                nether_raw
                    .iter()
                    .filter(|entry| **entry == name)
                    .count(),
                0,
                "bare {name} (id {id}) in raw nether entries"
            );
        }
        let cave_nether_normalized: Vec<String> = nether_raw
            .iter()
            .map(|name| {
                let lowered = name.trim().to_ascii_lowercase();
                let bare: &str = lowered
                    .strip_prefix("minecraft:")
                    .unwrap_or(lowered.as_str());
                bare.replace('-', "_")
            })
            .filter(|name| {
                name.contains("cave")
                    || name.contains("deep_dark")
                    || name.contains("deepdark")
            })
            .collect();
        assert_eq!(
            cave_nether_normalized,
            Vec::<String>::new(),
            "variant-spelled cave entry in raw nether \
             entries: {cave_nether_normalized:?}"
        );
        for (id, name) in CAVE_BIOMES {
            assert_eq!(
                cave_nether_normalized
                    .iter()
                    .filter(|entry| entry.as_str() == name)
                    .count(),
                0,
                "{name} (id {id}) normalized in raw nether"
            );
        }
        for name in [
            "minecraft:basalt_deltas",
            "minecraft:crimson_forest",
            "minecraft:nether_wastes",
            "minecraft:soul_sand_valley",
            "minecraft:warped_forest",
        ] {
            assert_eq!(
                nether_raw
                    .iter()
                    .filter(|entry| **entry == name)
                    .count(),
                1,
                "{name} must occur exactly once in raw \
                 nether entries"
            );
        }
        assert_eq!(nether_raw.len(), 5, "raw nether multiplicity");
        assert_eq!(
            nether_possible.len(),
            5,
            "nether possible_biomes set multiplicity"
        );
        // Disjointness, stated so an overlap fails by
        // name and cannot hide behind spelling: the raw
        // intersection is empty (not just `is_disjoint`),
        // the namespace-stripped intersection is empty
        // (a bare `lush_caves` / `plains` row in the
        // nether source would slip past raw-string
        // disjointness against `minecraft:lush_caves`),
        // no cave name in either spelling is nether
        // possible, and at id level the nether table is
        // exactly its five ids, none of them cave -- a
        // nether row reusing a cave id under a nether
        // name would pass every name check above.
        let overlap: Vec<&str> = possible
            .intersection(&nether_possible)
            .copied()
            .collect();
        assert!(
            overlap.is_empty(),
            "nether/overworld possible_biomes overlap: {overlap:?}"
        );
        assert_eq!(
            possible.union(&nether_possible).count(),
            possible.len() + nether_possible.len(),
            "possible_biomes union shrank: overlap present"
        );
        let bare: fn(&str) -> &str = |name| {
            name.strip_prefix("minecraft:").unwrap_or(name)
        };
        let possible_bare: std::collections::BTreeSet<&str> =
            possible.iter().copied().map(bare).collect();
        let nether_bare: std::collections::BTreeSet<&str> =
            nether_possible.iter().copied().map(bare).collect();
        let bare_overlap: Vec<&str> = possible_bare
            .intersection(&nether_bare)
            .copied()
            .collect();
        assert!(
            bare_overlap.is_empty(),
            "nether/overworld possible_biomes overlap \
             namespace-stripped: {bare_overlap:?}"
        );
        for (id, name) in CAVE_BIOMES {
            assert!(
                !nether_possible.contains(name)
                    && !nether_bare.contains(name),
                "cave biome {name} (id {id}) is nether possible"
            );
        }
        let nether_ids: std::collections::BTreeSet<i32> =
            biome_params::NETHER_BIOME_NAMES
                .iter()
                .map(|(id, _)| *id)
                .collect();
        assert_eq!(
            nether_ids,
            [8, 178, 179, 180, 181]
                .into_iter()
                .collect::<std::collections::BTreeSet<i32>>()
        );
        let cave_id_set: std::collections::BTreeSet<i32> =
            cave_ids.iter().copied().collect();
        let id_overlap: Vec<i32> = nether_ids
            .intersection(&cave_id_set)
            .copied()
            .collect();
        assert!(
            id_overlap.is_empty(),
            "nether table reuses cave biome ids: {id_overlap:?}"
        );
        // Every nether possible name resolves through the
        // nether table to a non-cave id in that exact set.
        for name in &nether_bare {
            let id = biome_params::NETHER_BIOME_NAMES
                .iter()
                .find(|(_, entry_name)| entry_name == name)
                .map(|(id, _)| *id)
                .unwrap_or_else(|| {
                    panic!("{name} not in NETHER_BIOME_NAMES")
                });
            assert!(
                nether_ids.contains(&id) && !is_cave_biome(id),
                "nether possible {name} resolves to cave id {id}"
            );
        }
    }

    #[test]
    fn cave_possible_names_multiplicity_exhaustive() {
        // Frequency-map pin, exhaustive over every
        // distinct possible name of both carried sources:
        // the vec/set equalities above state WHICH cave
        // names are possible; this states HOW MANY TIMES
        // each one occurs, raw and after the
        // `possible_biomes` set dedup, so a duplicated
        // cave point (hidden by the set) or a cave name
        // entering the nether source fails by name and
        // count. Bare spellings occur zero times in
        // either source: possible cave names are exactly
        // the namespaced three, once each (overworld) or
        // not at all (nether).
        let is_cave_name = |name: &str| {
            cave_biome_id(name).is_some()
                || name.contains("cave")
                || name == "minecraft:deep_dark"
        };
        let raw_overworld: Vec<&str> =
            super::BedrockBiomeSource::overworld()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
        let raw_nether: Vec<&str> =
            super::BedrockBiomeSource::nether()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
        for (label, raw, expected_each) in [
            ("overworld", raw_overworld, 1usize),
            ("nether", raw_nether, 0usize),
        ] {
            let possible: std::collections::BTreeSet<&str> =
                raw.iter().copied().collect();
            let mut raw_cave_freq: std::collections::BTreeMap<
                &str,
                usize,
            > = std::collections::BTreeMap::new();
            for name in
                raw.iter().copied().filter(|name| is_cave_name(*name))
            {
                *raw_cave_freq.entry(name).or_insert(0) += 1;
            }
            let mut set_cave_freq: std::collections::BTreeMap<
                &str,
                usize,
            > = std::collections::BTreeMap::new();
            for name in possible
                .iter()
                .copied()
                .filter(|name| is_cave_name(*name))
            {
                *set_cave_freq.entry(name).or_insert(0) += 1;
            }
            let expected_freq: std::collections::BTreeMap<
                &str,
                usize,
            > = if expected_each == 0 {
                std::collections::BTreeMap::new()
            } else {
                [
                    ("minecraft:deep_dark", 1),
                    ("minecraft:dripstone_caves", 1),
                    ("minecraft:lush_caves", 1),
                ]
                .into_iter()
                .collect()
            };
            assert_eq!(
                raw_cave_freq, expected_freq,
                "{label} raw cave-name frequency"
            );
            assert_eq!(
                set_cave_freq, raw_cave_freq,
                "{label} possible_biomes dedup changed cave \
                 multiplicity"
            );
            assert_eq!(
                raw_cave_freq.values().sum::<usize>(),
                3 * expected_each,
                "{label} total raw cave multiplicity"
            );
            assert_eq!(
                raw_cave_freq.len(),
                3 * expected_each,
                "{label} distinct raw cave names"
            );
            assert!(
                raw_cave_freq
                    .values()
                    .all(|count| *count == expected_each),
                "{label} per-name cave multiplicity: \
                 {raw_cave_freq:?}"
            );
            // Id multiplicity follows name multiplicity:
            // each cave id is carried by exactly
            // `expected_each` possible names, no id twice
            // under two names.
            let mut cave_ids: Vec<i32> = raw_cave_freq
                .keys()
                .map(|name| cave_biome_id(name).unwrap())
                .collect();
            cave_ids.sort_unstable();
            assert_eq!(
                cave_ids,
                if expected_each == 1 {
                    vec![187, 188, 190]
                } else {
                    Vec::new()
                },
                "{label} cave id multiplicity"
            );
            for (id, name) in CAVE_BIOMES {
                let namespaced = format!("minecraft:{name}");
                assert_eq!(
                    raw.iter()
                        .filter(|entry| **entry == namespaced)
                        .count(),
                    expected_each,
                    "{label} {namespaced} (id {id}) raw count"
                );
                assert_eq!(
                    raw.iter().filter(|entry| **entry == name).count(),
                    0,
                    "{label} bare {name} (id {id}) raw count"
                );
                assert_eq!(
                    possible.contains(namespaced.as_str()),
                    expected_each == 1,
                    "{label} {namespaced} (id {id}) possible"
                );
                assert!(
                    !possible.contains(name),
                    "{label} bare {name} (id {id}) possible"
                );
                assert_eq!(
                    raw_cave_freq
                        .get(namespaced.as_str())
                        .copied()
                        .unwrap_or(0),
                    expected_each,
                    "{label} {namespaced} (id {id}) frequency"
                );
            }
            // Exhaustive partition: EVERY distinct
            // possible name is counted exactly once as
            // cave or non-cave (none both, none neither),
            // every cave one occurs exactly once raw, and
            // no non-cave one resolves through the cave
            // lookup. Same partition over the raw list,
            // where surface names may legitimately repeat
            // but cave names may not.
            let mut cave_distinct = 0usize;
            let mut non_cave_distinct = 0usize;
            for name in possible.iter().copied() {
                let raw_count = raw
                    .iter()
                    .filter(|entry| **entry == name)
                    .count();
                assert!(
                    raw_count >= 1,
                    "{label} possible {name} absent from raw"
                );
                if is_cave_name(name) {
                    cave_distinct += 1;
                    assert_eq!(
                        expected_each, 1,
                        "{label} cave {name} in zero-cave source"
                    );
                    assert_eq!(
                        raw_count, 1,
                        "{label} cave {name} raw multiplicity"
                    );
                } else {
                    non_cave_distinct += 1;
                    assert_eq!(
                        cave_biome_id(name),
                        None,
                        "{label} non-cave {name} resolves as cave"
                    );
                }
            }
            assert_eq!(
                cave_distinct,
                3 * expected_each,
                "{label} distinct possible cave names"
            );
            assert_eq!(
                cave_distinct + non_cave_distinct,
                possible.len(),
                "{label} possible-name partition not exhaustive"
            );
            let raw_cave_total = raw
                .iter()
                .copied()
                .filter(|name| is_cave_name(*name))
                .count();
            let raw_non_cave_total = raw
                .iter()
                .copied()
                .filter(|name| !is_cave_name(*name))
                .count();
            assert_eq!(
                raw_cave_total,
                3 * expected_each,
                "{label} raw cave entries"
            );
            assert_eq!(
                raw_cave_total + raw_non_cave_total,
                raw.len(),
                "{label} raw-name partition not exhaustive"
            );
        }
    }

    #[test]
    fn cave_possible_multiplicity_names_table_and_repeated_access_exact() {
        // The frequency pins above read the possible set
        // off the builder entries only. They do not state
        // the cave multiplicity of the name table each
        // source is actually bound to (`source.names`,
        // the table winner resolution reads): a source
        // bound to a table carrying a cave row twice, a
        // cave-like variant row beside the three, or no
        // cave row at all (entries still naming caves
        // through another table) would pass every entry
        // pin while resolving cave winners wrongly or
        // not at all. Nor do they state that repeated
        // access to the shared sources keeps the same
        // multiplicity -- an accumulating rebuild would
        // grow the possible cave count per call. Pin
        // both, plus the cross-source combined total:
        // overworld names+entries carry each cave biome
        // exactly once per surface, nether neither, and
        // the two sources together still total three.
        let literal_rows = [
            (187, "lush_caves"),
            (188, "dripstone_caves"),
            (190, "deep_dark"),
        ];
        let cave_like = |name: &str| {
            cave_biome_id(name).is_some()
                || name.contains("cave")
                || name == "deep_dark"
                || name == "minecraft:deep_dark"
        };
        let mut combined_entry_freq: std::collections::BTreeMap<
            &str,
            usize,
        > = std::collections::BTreeMap::new();
        let mut combined_name_freq: std::collections::BTreeMap<
            &str,
            usize,
        > = std::collections::BTreeMap::new();
        for (label, source, expected_each) in [
            (
                "overworld",
                super::BedrockBiomeSource::overworld
                    as fn() -> &'static super::BedrockBiomeSource,
                1usize,
            ),
            (
                "nether",
                super::BedrockBiomeSource::nether
                    as fn() -> &'static super::BedrockBiomeSource,
                0usize,
            ),
        ] {
            let first = source();
            for round in 0..4 {
                let shared = source();
                assert!(
                    std::ptr::eq(first, shared),
                    "{label} round {round}: not the shared source"
                );
                let mut name_rows: Vec<(i32, &str)> = shared
                    .names
                    .iter()
                    .copied()
                    .filter(|(_, name)| cave_like(name))
                    .collect();
                name_rows.sort_unstable();
                assert_eq!(
                    name_rows,
                    if expected_each == 1 {
                        literal_rows.to_vec()
                    } else {
                        Vec::new()
                    },
                    "{label} round {round} names-table cave rows"
                );
                let entries: Vec<&str> = shared
                    .inner
                    .parameters()
                    .entries()
                    .iter()
                    .map(|(_, name)| name.as_str())
                    .collect();
                let mut entry_cave: Vec<&str> = entries
                    .iter()
                    .copied()
                    .filter(|name| cave_like(name))
                    .collect();
                entry_cave.sort_unstable();
                assert_eq!(
                    entry_cave,
                    if expected_each == 1 {
                        vec![
                            "minecraft:deep_dark",
                            "minecraft:dripstone_caves",
                            "minecraft:lush_caves",
                        ]
                    } else {
                        Vec::new()
                    },
                    "{label} round {round} entry cave names"
                );
                let name_set: std::collections::BTreeSet<&str> =
                    name_rows.iter().map(|(_, name)| *name).collect();
                let entry_bare_set: std::collections::BTreeSet<
                    &str,
                > = entry_cave
                    .iter()
                    .map(|name| {
                        name.strip_prefix("minecraft:")
                            .unwrap_or(name)
                    })
                    .collect();
                assert_eq!(
                    name_set, entry_bare_set,
                    "{label} round {round} names/entries cave set"
                );
                assert_eq!(
                    name_rows.len() + entry_cave.len(),
                    6 * expected_each,
                    "{label} round {round} combined cave rows"
                );
                for (id, name) in literal_rows {
                    let namespaced = format!("minecraft:{name}");
                    assert_eq!(
                        shared
                            .names
                            .iter()
                            .filter(|(entry_id, entry_name)| {
                                *entry_id == id
                                    && *entry_name == name
                            })
                            .count(),
                        expected_each,
                        "{label} round {round} names ({id}, {name})"
                    );
                    assert_eq!(
                        shared
                            .names
                            .iter()
                            .filter(|(entry_id, _)| *entry_id == id)
                            .count(),
                        expected_each,
                        "{label} round {round} names id {id} rows"
                    );
                    assert_eq!(
                        shared
                            .names
                            .iter()
                            .filter(|(_, entry_name)| {
                                *entry_name == namespaced
                            })
                            .count(),
                        0,
                        "{label} round {round} names {namespaced}"
                    );
                    assert_eq!(
                        entries
                            .iter()
                            .filter(|entry| **entry == namespaced)
                            .count(),
                        expected_each,
                        "{label} round {round} entries {namespaced}"
                    );
                    assert_eq!(
                        entries
                            .iter()
                            .filter(|entry| **entry == name)
                            .count(),
                        0,
                        "{label} round {round} entries bare {name}"
                    );
                }
            }
            for name in first
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .filter(|name| cave_like(name))
            {
                *combined_entry_freq.entry(name).or_insert(0) += 1;
            }
            for (_, name) in first
                .names
                .iter()
                .copied()
                .filter(|(_, name)| cave_like(name))
            {
                *combined_name_freq.entry(name).or_insert(0) += 1;
            }
        }
        assert_eq!(
            combined_entry_freq,
            [
                ("minecraft:deep_dark", 1),
                ("minecraft:dripstone_caves", 1),
                ("minecraft:lush_caves", 1),
            ]
            .into_iter()
            .collect::<std::collections::BTreeMap<&str, usize>>(),
            "combined entry cave multiplicity"
        );
        assert_eq!(
            combined_name_freq,
            [
                ("deep_dark", 1),
                ("dripstone_caves", 1),
                ("lush_caves", 1),
            ]
            .into_iter()
            .collect::<std::collections::BTreeMap<&str, usize>>(),
            "combined names-table cave multiplicity"
        );
        assert_eq!(
            combined_entry_freq.values().sum::<usize>(),
            3,
            "combined entry cave total"
        );
        assert_eq!(
            combined_name_freq.values().sum::<usize>(),
            3,
            "combined names-table cave total"
        );
    }

    #[test]
    fn cave_variant_spelling_multiplicity_normalized_exact() {
        // The exact-string pins above cannot see a second
        // cave entry entered under a variant spelling in a
        // name table: `Lush_Caves`, `lush-caves`,
        // `minecraft:lush_caves` beside the bare row, or
        // `deep dark` neither matches the literal cave row
        // nor resolves through `cave_biome_id`, so the
        // cave multiplicity would silently be wrong.
        // Normalized to an alphanumeric skeleton (case,
        // padding and every separator dropped, one
        // `minecraft` namespace stripped), every cave-like
        // entry of every carried source is exactly the
        // three cave names once each -- or, for the nether
        // and alias sources, none -- and the surviving
        // rows still carry the exact literal spelling/id,
        // so a sole entry drifting to a variant fails too.
        let canonical = |name: &str| -> String {
            let skeleton: String = name
                .to_ascii_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            skeleton
                .strip_prefix("minecraft")
                .unwrap_or(skeleton.as_str())
                .to_string()
        };
        // Cave-like on the skeleton, not the exact name:
        // a foreign or repeated namespace still reads as
        // cave here (and then fails the exact-key pin
        // below), and `dark_deep`-style reorderings are
        // caught by the deep+dark pair, which no legit
        // biome carries (`dark_forest` has no deep, the
        // `deep_*_ocean` rows have no dark).
        let cave_like = |name: &str| {
            let key = canonical(name);
            key.contains("cave")
                || (key.contains("deep") && key.contains("dark"))
        };
        // Normalization is not vacuous: every variant
        // shape collapses onto its cave name's key, while
        // foreign/repeated namespaces stay cave-like but
        // never collapse onto it.
        for (_, name) in CAVE_BIOMES {
            for variant in [
                name.to_ascii_uppercase(),
                name.replace('_', "-"),
                name.replace('_', " "),
                name.replace('_', "."),
                name.replace('_', "__"),
                name.replace('_', ""),
                format!(" minecraft:{name} "),
                format!(
                    "MINECRAFT:{}",
                    name.to_ascii_uppercase()
                ),
                // Invisible separators/padding collapse
                // too: BOM, zero-width space, tab/newline.
                format!("\u{feff}{name}"),
                format!("{name}\u{200b}"),
                format!("\t{name}\n"),
            ] {
                assert!(cave_like(&variant), "{variant:?}");
                assert_eq!(
                    canonical(&variant),
                    canonical(name),
                    "{variant:?}"
                );
            }
            for foreign in [
                format!("foo:{name}"),
                format!("minecraft:minecraft:{name}"),
            ] {
                assert!(cave_like(&foreign), "{foreign:?}");
                assert_ne!(
                    canonical(&foreign),
                    canonical(name),
                    "{foreign:?}"
                );
            }
        }
        let literal_rows = [
            (187, "lush_caves"),
            (188, "dripstone_caves"),
            (190, "deep_dark"),
        ];
        let literal_keys =
            ["deepdark", "dripstonecaves", "lushcaves"];
        // Positive id tables: normalized cave multiplicity
        // is exactly one per cave biome, on the exact
        // literal rows.
        for (label, table) in [
            ("CAVE_BIOMES", &CAVE_BIOMES[..]),
            (
                "BEDROCK_DEFINITION_BIOMES",
                biome_params::BEDROCK_DEFINITION_BIOMES,
            ),
            (
                "BEDROCK_BIOME_NAMES",
                biome_params::BEDROCK_BIOME_NAMES,
            ),
        ] {
            let cave_rows: Vec<(i32, &str)> = table
                .iter()
                .copied()
                .filter(|(_, name)| cave_like(name))
                .collect();
            let mut keys: Vec<String> = cave_rows
                .iter()
                .map(|(_, name)| canonical(name))
                .collect();
            keys.sort_unstable();
            assert_eq!(
                keys, literal_keys,
                "{label} normalized cave multiplicity: \
                 {cave_rows:?}"
            );
            for key in literal_keys {
                assert_eq!(
                    keys.iter()
                        .filter(|entry| entry.as_str() == key)
                        .count(),
                    1,
                    "{label} {key} multiplicity"
                );
            }
            let mut rows = cave_rows.clone();
            rows.sort_unstable();
            assert_eq!(
                rows, literal_rows,
                "{label} cave rows exact spelling/id"
            );
        }
        // Zero sources: no cave name in any spelling.
        for (label, names) in [
            (
                "NETHER_BIOME_NAMES",
                biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .map(|(_, name)| *name)
                    .collect::<Vec<_>>(),
            ),
            (
                "JAVA_BIOME_ALIASES",
                biome_params::JAVA_BIOME_ALIASES
                    .iter()
                    .map(|(name, _)| *name)
                    .collect::<Vec<_>>(),
            ),
        ] {
            let found: Vec<&str> = names
                .iter()
                .copied()
                .filter(|name| cave_like(name))
                .collect();
            assert!(
                found.is_empty(),
                "{label} carries cave variant(s): {found:?}"
            );
        }
        // Raw builder entries, same pin: the overworld
        // source carries each cave biome exactly once
        // normalized and once verbatim namespaced; the
        // nether source carries no cave variant at all.
        let raw_overworld: Vec<&str> =
            super::BedrockBiomeSource::overworld()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
        let mut raw_cave: Vec<&str> = raw_overworld
            .iter()
            .copied()
            .filter(|name| cave_like(name))
            .collect();
        let mut raw_keys: Vec<String> = raw_cave
            .iter()
            .map(|name| canonical(name))
            .collect();
        raw_keys.sort_unstable();
        assert_eq!(
            raw_keys, literal_keys,
            "raw overworld normalized cave multiplicity: \
             {raw_cave:?}"
        );
        for key in literal_keys {
            assert_eq!(
                raw_keys
                    .iter()
                    .filter(|entry| entry.as_str() == key)
                    .count(),
                1,
                "raw overworld {key} multiplicity"
            );
        }
        raw_cave.sort_unstable();
        assert_eq!(
            raw_cave,
            [
                "minecraft:deep_dark",
                "minecraft:dripstone_caves",
                "minecraft:lush_caves",
            ],
            "raw overworld cave exact spelling"
        );
        let raw_nether_found: Vec<&str> =
            super::BedrockBiomeSource::nether()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .filter(|name| cave_like(name))
                .collect();
        assert!(
            raw_nether_found.is_empty(),
            "raw nether carries cave variant(s): \
             {raw_nether_found:?}"
        );
        // Near-miss multiplicity: the skeleton pin above
        // still cannot see a cave variant whose skeleton
        // breaks the `cave` / deep+dark substrings -- a
        // transposed `lush_caevs`, truncated `deep_dar`,
        // singular `dripstone_cave`, or a homoglyph /
        // fullwidth spelling entered BESIDE the correct
        // rows (a sole drift already fails the exact-row
        // pin). Fold homoglyphs/fullwidth/accents onto
        // ASCII, skeletonize as above, and call an entry
        // near-cave when its key is within edit distance
        // 2 of a cave key (or cave-like above): every
        // source's near-cave multiplicity is then still
        // exactly the three cave keys once each, or none.
        // No legit biome is that close (nearest carried
        // names, `dark_forest` / `deep_ocean`, are pinned
        // not-near below), so this cannot false-fire.
        let near_key = |name: &str| -> String {
            let mut folded = String::new();
            for c in name.chars() {
                let mapped = match c {
                    '\u{ff41}'..='\u{ff5a}' => char::from_u32(
                        c as u32 - 0xff41 + u32::from(b'a'),
                    )
                    .unwrap(),
                    '\u{ff21}'..='\u{ff3a}' => char::from_u32(
                        c as u32 - 0xff21 + u32::from(b'a'),
                    )
                    .unwrap(),
                    '\u{0430}' | '\u{0410}' | '\u{00e0}'
                    | '\u{00e1}' | '\u{00e2}' | '\u{00e4}' => 'a',
                    '\u{0435}' | '\u{0415}' | '\u{00e8}'
                    | '\u{00e9}' | '\u{00ea}' | '\u{00eb}' => 'e',
                    '\u{043e}' | '\u{041e}' | '\u{00f2}'
                    | '\u{00f3}' | '\u{00f4}' | '\u{00f6}' => 'o',
                    '\u{0440}' | '\u{0420}' => 'p',
                    '\u{0441}' | '\u{0421}' => 'c',
                    '\u{0443}' | '\u{0423}' => 'y',
                    '\u{0445}' | '\u{0425}' => 'x',
                    '\u{0456}' | '\u{0406}' | '\u{00ec}'
                    | '\u{00ed}' | '\u{00ee}' | '\u{00ef}' => 'i',
                    '\u{00f9}' | '\u{00fa}' | '\u{00fb}'
                    | '\u{00fc}' => 'u',
                    _ => c.to_ascii_lowercase(),
                };
                if mapped.is_ascii_alphanumeric() {
                    folded.push(mapped);
                }
            }
            folded
                .strip_prefix("minecraft")
                .unwrap_or(folded.as_str())
                .to_string()
        };
        let edit_distance = |a: &str, b: &str| -> usize {
            let (a, b) = (a.as_bytes(), b.as_bytes());
            let mut prev: Vec<usize> = (0..=b.len()).collect();
            for (i, ca) in a.iter().enumerate() {
                let mut cur = vec![i + 1];
                for (j, cb) in b.iter().enumerate() {
                    cur.push(
                        (cur[j] + 1)
                            .min(prev[j + 1] + 1)
                            .min(prev[j] + usize::from(ca != cb)),
                    );
                }
                prev = cur;
            }
            prev[b.len()]
        };
        let near_cave = |name: &str| {
            cave_like(name)
                || literal_keys.iter().any(|key| {
                    edit_distance(&near_key(name), key) <= 2
                })
        };
        // Detection is not vacuous, and legit neighbours
        // do not trip it.
        for variant in [
            "lush_cave",
            "lush_caevs",
            "lush_cav\u{0435}s",
            "dripstone_cave",
            "dripstone_caevs",
            "deep_dar",
            "deep_drak",
            "deep_darkk",
            "minecraft:lush_cave",
            "\u{ff4c}\u{ff55}\u{ff53}\u{ff48}_\u{ff43}\u{ff41}\u{ff56}\u{ff45}\u{ff53}",
        ] {
            assert!(near_cave(variant), "{variant:?} not near-cave");
        }
        for legit in [
            "dark_forest",
            "deep_ocean",
            "deep_frozen_ocean",
            "meadow",
            "stony_peaks",
            "mangrove_swamp",
            "minecraft:dark_forest",
            "minecraft:deep_ocean",
        ] {
            assert!(!near_cave(legit), "{legit:?} reads near-cave");
        }
        // Positive id tables: near-cave multiplicity is
        // exactly one per cave key, and each cave id is
        // carried by exactly one row (a variant row
        // reusing a cave id under a non-cave name would
        // pass every name pin above).
        for (label, table) in [
            ("CAVE_BIOMES", &CAVE_BIOMES[..]),
            (
                "BEDROCK_DEFINITION_BIOMES",
                biome_params::BEDROCK_DEFINITION_BIOMES,
            ),
            (
                "BEDROCK_BIOME_NAMES",
                biome_params::BEDROCK_BIOME_NAMES,
            ),
        ] {
            let mut near_keys: Vec<String> = table
                .iter()
                .map(|(_, name)| *name)
                .filter(|name| near_cave(name))
                .map(|name| near_key(name))
                .collect();
            near_keys.sort_unstable();
            assert_eq!(
                near_keys, literal_keys,
                "{label} near-cave normalized multiplicity"
            );
            for (id, name) in literal_rows {
                assert_eq!(
                    table
                        .iter()
                        .filter(|(entry_id, _)| *entry_id == id)
                        .count(),
                    1,
                    "{label} cave id {id} ({name}) row count"
                );
            }
        }
        // Zero sources, near-cave and id level: no
        // near-cave name, and no row/alias carries a
        // cave id under any name.
        for (label, names) in [
            (
                "NETHER_BIOME_NAMES",
                biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .map(|(_, name)| *name)
                    .collect::<Vec<_>>(),
            ),
            (
                "JAVA_BIOME_ALIASES",
                biome_params::JAVA_BIOME_ALIASES
                    .iter()
                    .map(|(name, _)| *name)
                    .collect::<Vec<_>>(),
            ),
        ] {
            let found: Vec<&str> = names
                .iter()
                .copied()
                .filter(|name| near_cave(name))
                .collect();
            assert!(
                found.is_empty(),
                "{label} carries near-cave variant(s): {found:?}"
            );
        }
        for (id, name) in literal_rows {
            assert_eq!(
                biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .filter(|(entry_id, _)| *entry_id == id)
                    .count(),
                0,
                "nether table carries cave id {id} ({name})"
            );
            assert_eq!(
                biome_params::JAVA_BIOME_ALIASES
                    .iter()
                    .filter(|(_, entry_id)| *entry_id == id)
                    .count(),
                0,
                "alias targets cave id {id} ({name})"
            );
        }
        // Raw builder entries, same near-cave pin.
        let mut raw_near: Vec<&str> = raw_overworld
            .iter()
            .copied()
            .filter(|name| near_cave(name))
            .collect();
        let mut raw_near_keys: Vec<String> =
            raw_near.iter().map(|name| near_key(name)).collect();
        raw_near_keys.sort_unstable();
        assert_eq!(
            raw_near_keys, literal_keys,
            "raw overworld near-cave multiplicity: {raw_near:?}"
        );
        raw_near.sort_unstable();
        assert_eq!(
            raw_near,
            [
                "minecraft:deep_dark",
                "minecraft:dripstone_caves",
                "minecraft:lush_caves",
            ],
            "raw overworld near-cave exact spelling"
        );
        let raw_nether_near: Vec<&str> =
            super::BedrockBiomeSource::nether()
                .inner
                .parameters()
                .entries()
                .iter()
                .map(|(_, name)| name.as_str())
                .filter(|name| near_cave(name))
                .collect();
        assert!(
            raw_nether_near.is_empty(),
            "raw nether carries near-cave variant(s): \
             {raw_nether_near:?}"
        );
        // Emitted-name multiplicity: the table/raw pins
        // above state which cave rows exist; they do not
        // state what the two production id -> name
        // lookups actually emit over their whole domain.
        // A lookup answering a cave variant (or the exact
        // cave name) for a second, non-cave id -- or
        // answering one cave biome under two spellings
        // across the domain -- would leave every table
        // pin green while painting a cave biome where
        // none is. Over -512..=512 plus the i32 extremes,
        // each lookup's cave-like and near-cave emissions
        // are exactly the three literal cave rows once
        // each: the frequency map on the normalized key
        // is one per key, exact spellings/ids match, and
        // no non-cave id emits a cave variant at all.
        for (label, lookup) in [
            (
                "worldgen::biome_name",
                crate::worldgen::biome_name
                    as fn(i32) -> Option<&'static str>,
            ),
            (
                "surface_biome_name",
                super::surface_biome_name
                    as fn(i32) -> Option<&'static str>,
            ),
        ] {
            let emitted: Vec<(i32, &str)> = (-512..=512)
                .chain([i32::MIN, i32::MAX])
                .filter_map(|id| {
                    lookup(id).map(|name| (id, name))
                })
                .collect();
            for (kind, rows) in [
                (
                    "cave-like",
                    emitted
                        .iter()
                        .copied()
                        .filter(|(_, name)| cave_like(name))
                        .collect::<Vec<_>>(),
                ),
                (
                    "near-cave",
                    emitted
                        .iter()
                        .copied()
                        .filter(|(_, name)| near_cave(name))
                        .collect::<Vec<_>>(),
                ),
            ] {
                let mut freq: std::collections::BTreeMap<
                    String,
                    usize,
                > = std::collections::BTreeMap::new();
                for (_, name) in &rows {
                    *freq.entry(canonical(name)).or_insert(0) +=
                        1;
                }
                assert_eq!(
                    freq,
                    literal_keys
                        .iter()
                        .map(|key| (key.to_string(), 1usize))
                        .collect::<
                            std::collections::BTreeMap<
                                String,
                                usize,
                            >,
                        >(),
                    "{label} emitted {kind} cave variant \
                     multiplicity: {rows:?}"
                );
                let mut sorted_rows = rows.clone();
                sorted_rows.sort_unstable();
                assert_eq!(
                    sorted_rows, literal_rows,
                    "{label} emitted {kind} cave rows exact \
                     spelling/id"
                );
                assert!(
                    rows.iter()
                        .all(|(id, _)| is_cave_biome(*id)),
                    "{label} emitted {kind} cave variant \
                     for a non-cave id: {rows:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------
// Surface biome lookup — Java names for material rules.
//
// Horizon's material-rule `Biome` conditions name biomes by
// their Java identifiers (`minecraft:windswept_hills`,
// `minecraft:nether_wastes`, `minecraft:mushroom_fields`,
// ...), so [`surface_biome_name`] must answer the Java name,
// never the shipped Bedrock identifier (`extreme_hills`,
// `hell`, `mushroom_island`) a column's Bedrock id carries in
// the definition table. The single naming owner is now
// `biome_params`: its 87-entry
// `biome_params::BEDROCK_DEFINITION_BIOMES` (shipped Bedrock
// identifiers) plus `biome_params::JAVA_BIOME_ALIASES` (Java
// name -> id, only where the spellings differ). The staging
// copies that lived in this file are deleted; this lookup
// holds no table of its own. It answers, for exactly the 87
// definition ids: the Java alias where one exists (reverse
// alias lookup — alias ids are unique except 32, carried
// twice and first-entry-resolved, pinned below), else
// the definition identifier itself, which is then also the
// Java name (or, for ids modern Java has no biome for —
// 20 `extreme_hills_edge`, the hill/mutated variants,
// 10 `legacy_frozen_ocean`, 41 `deep_warm_ocean` — the only
// name there is; no material rule matches it, and inventing
// a Java name would be worse). In particular
// `windswept_gravelly_hills` is answered for 131, never 20.
// An id with no shipped definition is `None`, never a
// substituted fallback biome.
//
// It is deliberately NOT
// `biome_params::java_name_for_bedrock_id`: that helper
// resolves through the 55-entry overworld-producible subset
// and returns `None` for the hill/deep/mutated/nether/End
// ids this lookup still names (8 `nether_wastes`,
// 15 `mushroom_field_shore`, 17 `desert_hills`,
// 41 `deep_warm_ocean`, 178 `soul_sand_valley`); swapping
// the subset helper in would silently drop such columns to
// the unknown-biome fallback. Where the subset does carry
// an id, the two agree exactly (pinned below).
//
// There is deliberately no prefixed-identifier wrapper
// over [`surface_biome_name`]: production callers prefix
// `minecraft:` themselves (below), so a one-prefix helper
// would be dead code kept alive only by its own tests.
//
// Honest state: production-called. `worldgen` now calls
// [`surface_biome_name`] at five material sites (grep-
// verified this pass): the material context's `biome()`,
// the material-rule `Biome` condition builder, the surface
// profile's material-biome slot, the underground-features
// carving biome grid, and `generate`'s walk-biome grid —
// each prefixing `minecraft:` itself. The `dead_code`
// allowances are therefore removed, and the former
// one-prefix wrapper (no production caller outside this
// file's tests, grep-verified) is deleted rather than
// allowance-kept; its tests now pin [`surface_biome_name`]
// directly, including that the name stays bare. Non-material
// naming still runs through `worldgen::biome_name`, which
// answers Bedrock definition identifiers. This lookup alone
// is not a completeness/live claim.

/// Canonical bare Java biome name (no namespace) for a
/// surface column's Bedrock biome id, for Horizon's
/// material-rule `Biome` conditions (section above): the
/// `biome_params::JAVA_BIOME_ALIASES` reverse lookup over
/// the 87 `biome_params::BEDROCK_DEFINITION_BIOMES` ids,
/// falling back to the definition identifier only where no
/// differing Java name exists. `None` — never a substituted
/// fallback — for an id with no shipped definition.
pub(crate) fn surface_biome_name(id: i32) -> Option<&'static str> {
    let name = surface_biome_name_in(
        biome_params::BEDROCK_DEFINITION_BIOMES,
        biome_params::JAVA_BIOME_ALIASES,
        id,
    )?;
    // Cave-owner agreement, fail closed: a cave id whose
    // definition/alias name drifted from [`CAVE_BIOMES`], or
    // a non-cave id emitting a cave name (possible only if
    // the definition table dropped the cave row, defeating
    // the carried-by-other check in
    // [`surface_biome_name_in`]), answers `None` here
    // instead of silently diverging from
    // [`cave_biome_name`] -- the material/carving
    // require-known composition prefers the cave name
    // while `surface_profile` reads this lookup, so a
    // divergent name would paint two biomes for one id.
    if cave_biome_name(id).is_some_and(|cave| cave != name)
        || CAVE_BIOMES
            .iter()
            .any(|(cave_id, cave)| *cave_id != id && *cave == name)
    {
        return None;
    }
    Some(name)
}

/// [`surface_biome_name`] over explicit tables, fail-closed
/// on ambiguity instead of first-entry-resolving it: a
/// duplicated definition id or name, a duplicated alias
/// name, more than one alias for an id, or an emitted name
/// carried by another id in either vocabulary (an alias
/// equal to another definition identifier, or a definition
/// identifier equal to another id's alias -- either would
/// answer one Java name for two distinct column biomes)
/// all answer `None`, never whichever entry `find`
/// reaches first.
/// The one sanctioned multi-alias id is 32, carried twice
/// in exactly the canonical-then-legacy order
/// (`old_growth_pine_taiga`, then `redwood_taiga`); any
/// other pair/order for 32 is likewise `None`, as is a
/// sanctioned pair whose legacy name is also carried by
/// another id in either vocabulary (the duplicated alias
/// name would make name->id resolution ambiguous even
/// though only the canonical name is emitted). A
/// malformed emitted name -- empty, namespaced,
/// upper-case, whitespace-bearing, or otherwise not the
/// bare/plain shape (lowercase words, single
/// underscores) production callers prefix `minecraft:`
/// onto -- is likewise `None`, never a name that would
/// double-prefix or silently match no material rule.
/// With no alias the definition identifier itself is
/// the answer
/// (section above); an unknown id is `None`.
fn surface_biome_name_in<'a>(
    definitions: &[(i32, &'a str)],
    aliases: &[(&'a str, i32)],
    id: i32,
) -> Option<&'a str> {
    let mut matching = definitions.iter().filter(|(entry_id, _)| *entry_id == id);
    let definition = matching.next()?.1;
    if matching.next().is_some()
        || definitions
            .iter()
            .filter(|(_, name)| *name == definition)
            .count()
            != 1
    {
        return None;
    }
    let mut matching = aliases.iter().filter(|(_, alias_id)| *alias_id == id);
    let (emitted, legacy) =
        match (matching.next(), matching.next(), matching.next()) {
            (None, None, None) => (definition, None),
            (Some((alias, _)), None, None) => (*alias, None),
            (
                Some(("old_growth_pine_taiga", _)),
                Some(("redwood_taiga", _)),
                None,
            ) if id == 32 => {
                ("old_growth_pine_taiga", Some("redwood_taiga"))
            }
            _ => return None,
        };
    // Bare/plain shape only (section above): callers
    // prefix `minecraft:` themselves, so an empty,
    // namespaced, upper-case or otherwise malformed
    // emitted name would double-prefix or match no
    // material rule; fail closed instead.
    let bytes = emitted.as_bytes();
    if !bytes.first().is_some_and(|b| b.is_ascii_lowercase())
        || !bytes.last().is_some_and(|b| b.is_ascii_lowercase())
        || !bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || *b == b'_')
        || emitted.contains("__")
    {
        return None;
    }
    // The emitted name must be carried by no other id in
    // either vocabulary: another id's alias (including an
    // alias whose own id has no definition) or another
    // definition identifier would conflate two column
    // biomes under one Java name. The sanctioned legacy
    // alias for 32 is not emitted, but it is still a
    // carried name for this id, so another id carrying
    // it in either vocabulary is the same duplicated-name
    // ambiguity and likewise fails closed.
    let carried_by_other = |carried: &str| {
        aliases
            .iter()
            .any(|(name, alias_id)| *alias_id != id && *name == carried)
            || definitions.iter().any(|(entry_id, name)| {
                *entry_id != id && *name == carried
            })
    };
    if carried_by_other(emitted)
        || legacy.is_some_and(carried_by_other)
    {
        return None;
    }
    Some(emitted)
}

#[cfg(all(test, feature = "g1-tests"))]
mod surface_biome_lookup_tests {
    use super::{
        cave_biome_name, is_cave_biome, surface_biome_name,
        CAVE_BIOMES,
    };
    use crate::biome_params;

    /// Unknown id fails closed on every owner lookup the
    /// generation routes consume, exhaustively: surface /
    /// material-rule / carving-grid naming
    /// ([`surface_biome_name`]), the material/carving
    /// require-known composition (`cave_biome_name` else
    /// `surface_biome_name`, as `worldgen` composes them
    /// before panicking), decoration feature-sort keys
    /// (`cave_biome_name` else
    /// `bedrock_definition_name`, as `worldgen::
    /// biome_name` composes them for
    /// `decoration_biome_key` -- definition spelling,
    /// never the material Java alias), and cave
    /// naming/membership ([`cave_biome_name`] /
    /// [`is_cave_biome`]). No route substitutes a fallback
    /// biome for an id with no shipped definition; known
    /// controls prove the pin is not vacuous. Downstream
    /// panic sites live in `worldgen` (integrator-owned);
    /// this pins the owner answers they fail closed on.
    #[test]
    fn unknown_id_fails_closed_on_every_owner_lookup() {
        // Known controls: plains (surface/material/
        // decoration) and lush caves (cave + surface).
        assert_eq!(surface_biome_name(1), Some("plains"));
        assert_eq!(
            biome_params::bedrock_definition_name(1),
            Some("plains")
        );
        assert_eq!(cave_biome_name(187), Some("lush_caves"));
        assert_eq!(surface_biome_name(187), Some("lush_caves"));
        assert!(is_cave_biome(187));
        // Aliased control (3): surface/material/carving
        // answer the Java name, decoration the definition
        // spelling -- neither route borrows the other's
        // name, so an unknown id cannot slip through one
        // vocabulary while failing the other. Cave control
        // through the decoration composition too.
        assert_eq!(
            surface_biome_name(3),
            Some("windswept_hills")
        );
        assert_eq!(
            cave_biome_name(3)
                .or_else(|| surface_biome_name(3)),
            Some("windswept_hills"),
            "material/carving composition for aliased id 3"
        );
        assert_eq!(
            cave_biome_name(3).or_else(|| {
                biome_params::bedrock_definition_name(3)
            }),
            Some("extreme_hills"),
            "decoration composition for aliased id 3"
        );
        assert_eq!(
            cave_biome_name(187).or_else(|| {
                biome_params::bedrock_definition_name(187)
            }),
            Some("lush_caves"),
            "decoration composition for cave id 187"
        );
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            let known = biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .any(|(entry_id, _)| *entry_id == id);
            assert_eq!(
                cave_biome_name(id).is_some(),
                is_cave_biome(id),
                "cave membership/name disagree for id {id}"
            );
            if known {
                assert!(
                    surface_biome_name(id).is_some(),
                    "known id {id} lost its surface name"
                );
                assert!(
                    biome_params::bedrock_definition_name(id).is_some(),
                    "known id {id} lost its decoration key"
                );
                assert_eq!(
                    cave_biome_name(id).or_else(|| {
                        biome_params::bedrock_definition_name(id)
                    }),
                    biome_params::bedrock_definition_name(id),
                    "known id {id} decoration composition drifted \
                     from its definition spelling"
                );
            } else {
                assert_eq!(surface_biome_name(id), None, "surface id {id}");
                assert_eq!(
                    cave_biome_name(id).or_else(|| surface_biome_name(id)),
                    None,
                    "material/carving require-known id {id}"
                );
                assert_eq!(
                    biome_params::bedrock_definition_name(id),
                    None,
                    "decoration id {id}"
                );
                assert_eq!(
                    cave_biome_name(id).or_else(|| {
                        biome_params::bedrock_definition_name(id)
                    }),
                    None,
                    "decoration composition id {id} must fail \
                     closed, not resolve through either owner"
                );
                assert_eq!(cave_biome_name(id), None, "cave id {id}");
                assert!(!is_cave_biome(id), "cave membership id {id}");
            }
        }
    }

    /// Decoration-only fail-closed pin beyond the shipped
    /// id window: `worldgen::decoration_biome_key` keys
    /// feature_sort rows through `cave_biome_name` else
    /// `bedrock_definition_name` (definition spelling,
    /// never the material Java alias), and
    /// `decoration_sorted_rows` panics on `None` instead
    /// of collapsing unknown ids onto a shared row. The
    /// exhaustive pin above covers -5..=210 plus extremes;
    /// this covers the ids just outside that window and
    /// far past the table, where a range-clamp or
    /// fallback substitution would otherwise hide, and
    /// proves no unknown id borrows a known decoration
    /// key (plains fallback, an aliased definition
    /// spelling, a cave name, or an "unknown" sentinel).
    /// Known controls prove the pin is not vacuous; the
    /// panic site is integrator-owned in `worldgen`.
    #[test]
    fn unknown_id_decoration_key_fails_closed_outside_shipped_window(
    ) {
        let decoration_key = |id: i32| {
            cave_biome_name(id).or_else(|| {
                biome_params::bedrock_definition_name(id)
            })
        };
        // Known controls, definition spelling only.
        assert_eq!(decoration_key(1), Some("plains"));
        assert_eq!(decoration_key(3), Some("extreme_hills"));
        assert_eq!(decoration_key(187), Some("lush_caves"));
        let mut checked = 0usize;
        for id in (-512..=-6).chain(211..=512).chain([
            i32::MIN,
            i32::MIN + 1,
            -9_999,
            9_999,
            i32::MAX - 1,
            i32::MAX,
        ]) {
            checked += 1;
            assert!(
                !biome_params::BEDROCK_DEFINITION_BIOMES
                    .iter()
                    .any(|(entry_id, _)| *entry_id == id),
                "id {id} unexpectedly shipped; \
                 move it to the known controls"
            );
            assert_eq!(cave_biome_name(id), None, "cave id {id}");
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                None,
                "decoration definition id {id}"
            );
            assert_eq!(
                decoration_key(id),
                None,
                "unknown decoration id {id} must fail \
                 closed, not borrow a fallback/aliased/\
                 cave/sentinel key"
            );
            assert!(
                !is_cave_biome(id),
                "cave membership id {id}"
            );
        }
        assert_eq!(checked, 507 + 302 + 6);
    }

    /// Cave names reaching the material walk, exact:
    /// `worldgen::cave_material_biome_names` prefixes
    /// `minecraft:` onto [`cave_biome_name`] for a cave
    /// quart winner and hands that string to the walk's
    /// `Biome` conditions, so each cave id must answer
    /// its literal bare name here -- and the same name
    /// through [`surface_biome_name`] / the require-known
    /// composition (`cave_biome_name` else
    /// `surface_biome_name`), never an alias, a swapped
    /// cave name, or a double prefix. A known non-cave
    /// quart id (the ids flanking/between the cave ids)
    /// is not a cave winner: cave name `None`, but the
    /// composition still resolves, which is exactly the
    /// surface-column fallback the walk takes. An
    /// unknown quart id resolves through neither owner,
    /// so the composition is `None` and `worldgen`'s
    /// require-known check panics (fail closed) instead
    /// of falling back to the surface name. The panic
    /// site itself is integrator-owned in `worldgen`;
    /// this pins the owner answers it branches on.
    #[test]
    fn cave_material_walk_names_exact_unknown_fails_closed() {
        assert_eq!(
            CAVE_BIOMES,
            [
                (187, "lush_caves"),
                (188, "dripstone_caves"),
                (190, "deep_dark"),
            ]
        );
        for (id, bare, prefixed) in [
            (187, "lush_caves", "minecraft:lush_caves"),
            (
                188,
                "dripstone_caves",
                "minecraft:dripstone_caves",
            ),
            (190, "deep_dark", "minecraft:deep_dark"),
        ] {
            assert!(is_cave_biome(id), "cave id {id}");
            assert_eq!(cave_biome_name(id), Some(bare), "id {id}");
            assert_eq!(
                format!("minecraft:{}", cave_biome_name(id).unwrap()),
                prefixed,
                "material-walk cave name for id {id}"
            );
            assert_eq!(
                surface_biome_name(id),
                Some(bare),
                "surface/material name for cave id {id}"
            );
            assert_eq!(
                cave_biome_name(id)
                    .or_else(|| surface_biome_name(id)),
                Some(bare),
                "require-known composition for cave id {id}"
            );
        }
        // Known non-cave quart ids: no cave name reaches
        // the walk, yet the id is known, so this is the
        // surface fallback -- not the fail-closed branch.
        for (id, bare) in [
            (1, "plains"),
            (186, "meadow"),
            (189, "stony_peaks"),
            (191, "mangrove_swamp"),
        ] {
            assert!(!is_cave_biome(id), "non-cave id {id}");
            assert_eq!(cave_biome_name(id), None, "cave name id {id}");
            assert_eq!(
                cave_biome_name(id)
                    .or_else(|| surface_biome_name(id)),
                Some(bare),
                "known non-cave quart id {id} must fall back, not fail"
            );
        }
        // Unknown quart ids -- including 194, the first
        // id past the shipped definitions, and the
        // no-biome sentinel -- answer through neither
        // owner: no cave name, no fallback, fail closed.
        for id in [194, 9999, -1, i32::MIN, i32::MAX] {
            assert!(!is_cave_biome(id), "unknown id {id}");
            assert_eq!(cave_biome_name(id), None, "cave name id {id}");
            assert_eq!(
                surface_biome_name(id),
                None,
                "surface name unknown id {id}"
            );
            assert_eq!(
                cave_biome_name(id)
                    .or_else(|| surface_biome_name(id)),
                None,
                "unknown quart id {id} must fail closed, not fall back"
            );
        }
    }

    /// `surface_profile`'s material-biome slot, exact:
    /// `worldgen::surface_profile` reads ONLY
    /// [`surface_biome_name`] (no cave-first fallback)
    /// and stores `minecraft:{name}` as the material
    /// biome, panicking on `None` rather than painting
    /// silent grass/dirt. So a cave id reaching it as a
    /// surface column must answer its cave name here --
    /// the same prefixed string the cave-first material
    /// walk builds -- or the two routes would paint two
    /// biomes for one id; a known aliased id answers its
    /// Java name, never its Bedrock identifier; and an
    /// unknown id (in-range gap, past-the-table,
    /// sentinel, extremes) answers through neither
    /// owner, so the slot is `None` and the panic
    /// branch is taken -- never a substituted
    /// `minecraft:plains` slot. The panic/cache sites
    /// are integrator-owned in `worldgen`; this pins
    /// the owner answers and the slot composition they
    /// branch on.
    #[test]
    fn surface_profile_material_slot_unknown_fails_closed_cave_agrees() {
        let slot = |id: i32| {
            surface_biome_name(id)
                .map(|name| format!("minecraft:{name}"))
        };
        let cave_first_slot = |id: i32| {
            cave_biome_name(id)
                .or_else(|| surface_biome_name(id))
                .map(|name| format!("minecraft:{name}"))
        };
        // Cave ids as surface columns: the surface-only
        // slot equals the cave-first material slot.
        for (id, prefixed) in [
            (187, "minecraft:lush_caves"),
            (188, "minecraft:dripstone_caves"),
            (190, "minecraft:deep_dark"),
        ] {
            assert!(is_cave_biome(id), "cave id {id}");
            assert_eq!(
                slot(id).as_deref(),
                Some(prefixed),
                "surface_profile slot for cave id {id}"
            );
            assert_eq!(
                slot(id),
                cave_first_slot(id),
                "surface/cave material slots diverge for id {id}"
            );
        }
        // Known controls: plains, and aliased 3 answering
        // its Java name in the slot, not `extreme_hills`.
        assert_eq!(slot(1).as_deref(), Some("minecraft:plains"));
        assert_eq!(cave_biome_name(3), None);
        assert_eq!(
            slot(3).as_deref(),
            Some("minecraft:windswept_hills")
        );
        assert_eq!(slot(3), cave_first_slot(3));
        // Unknown surface ids fail closed: no surface
        // name, no cave name, no material slot at all.
        for id in [50, 194, 9999, -1, i32::MIN, i32::MAX] {
            assert!(!is_cave_biome(id), "unknown id {id}");
            assert_eq!(
                surface_biome_name(id),
                None,
                "surface name unknown id {id}"
            );
            assert_eq!(
                cave_biome_name(id),
                None,
                "cave name unknown id {id}"
            );
            assert_eq!(
                slot(id),
                None,
                "unknown surface id {id} must yield no \
                 material slot, not a fallback biome"
            );
            assert_eq!(
                cave_first_slot(id),
                None,
                "unknown id {id} cave-first slot must fail closed"
            );
        }
        // Exhaustive, not just the samples above: over
        // every plausible id and the extremes, the
        // surface-only material slot equals the cave-first
        // slot, a slot exists exactly when the surface
        // owner answers, and an unknown surface id is
        // unknown to the cave owner too -- so no id can
        // take the panic branch in one route and paint a
        // biome in the other.
        for id in (-2..=512).chain([i32::MIN, -9999, 9999, i32::MAX]) {
            assert_eq!(
                slot(id),
                cave_first_slot(id),
                "material slot divergence for id {id}"
            );
            assert_eq!(
                slot(id).is_some(),
                surface_biome_name(id).is_some(),
                "material slot presence for id {id}"
            );
            if surface_biome_name(id).is_none() {
                assert_eq!(
                    cave_biome_name(id),
                    None,
                    "unknown surface id {id} named by cave owner"
                );
                assert_eq!(slot(id), None, "unknown id {id} slot");
            }
            if let Some(cave) = cave_biome_name(id) {
                let expected = format!("minecraft:{cave}");
                assert_eq!(
                    slot(id).as_deref(),
                    Some(expected.as_str()),
                    "cave id {id} surface material slot"
                );
            }
        }
    }

    /// Java-name pin on every plausible id plus the
    /// extremes: the surface lookup resolves exactly the
    /// 87 definition ids, answers the Java alias where one
    /// exists and the definition identifier otherwise, and
    /// the name stays bare (no namespace) so production
    /// callers can prefix `minecraft:` exactly once. Alias
    /// names are unique; alias ids are unique except 32,
    /// carried twice -- canonical `old_growth_pine_taiga`
    /// first, then legacy pre-rename `redwood_taiga` -- so
    /// the reverse lookup first-entry-resolves 32 to the
    /// canonical name while both names forward-resolve to
    /// 32.
    #[test]
    fn surface_answers_java_names_for_exactly_the_87_definitions() {
        assert_eq!(biome_params::BEDROCK_DEFINITION_BIOMES.len(), 87);
        assert_eq!(biome_params::JAVA_BIOME_ALIASES.len(), 27);
        for (alias, id) in biome_params::JAVA_BIOME_ALIASES {
            assert_eq!(
                biome_params::JAVA_BIOME_ALIASES
                    .iter()
                    .filter(|(name, _)| name == alias)
                    .count(),
                1,
                "alias name {alias} carried more than once"
            );
            assert_eq!(
                biome_params::JAVA_BIOME_ALIASES
                    .iter()
                    .filter(|(_, alias_id)| alias_id == id)
                    .count(),
                if *id == 32 { 2 } else { 1 },
                "alias id {id} ({alias}) carried an unexpected number of times"
            );
            // Reverse lookup answers the first (canonical)
            // alias for the id: for 32 that is
            // `old_growth_pine_taiga`, never the legacy
            // `redwood_taiga` carried after it.
            let canonical = biome_params::JAVA_BIOME_ALIASES
                .iter()
                .find(|(_, alias_id)| alias_id == id)
                .map(|(name, _)| *name);
            assert_eq!(surface_biome_name(*id), canonical, "id {id}");
            assert_eq!(
                biome_params::java_alias_bedrock_id(alias),
                Some(*id),
                "{alias}"
            );
        }
        assert_eq!(
            surface_biome_name(32),
            Some("old_growth_pine_taiga")
        );
        assert_eq!(
            biome_params::java_alias_bedrock_id("redwood_taiga"),
            Some(32)
        );
        // Exact literal id -> emitted Java name for all
        // 87 definitions, written out rather than derived
        // from the tables under test: deriving `expected`
        // from `BEDROCK_DEFINITION_BIOMES` /
        // `JAVA_BIOME_ALIASES` with the same first-alias
        // lookup production uses would pass even if a
        // table row's id or spelling were swapped.
        const EXPECTED: [(i32, &str); 87] = [
            (0, "ocean"), (1, "plains"), (2, "desert"),
            (3, "windswept_hills"), (4, "forest"), (5, "taiga"),
            (6, "swamp"), (7, "river"), (8, "nether_wastes"),
            (9, "the_end"), (10, "legacy_frozen_ocean"), (11, "frozen_river"),
            (12, "snowy_plains"), (13, "snowy_mountains"), (14, "mushroom_fields"),
            (15, "mushroom_field_shore"), (16, "beach"), (17, "desert_hills"),
            (18, "forest_hills"), (19, "taiga_hills"), (20, "extreme_hills_edge"),
            (21, "jungle"), (22, "jungle_hills"), (23, "sparse_jungle"),
            (24, "deep_ocean"), (25, "stony_shore"), (26, "snowy_beach"),
            (27, "birch_forest"), (28, "birch_forest_hills"), (29, "dark_forest"),
            (30, "snowy_taiga"), (31, "snowy_taiga_hills"), (32, "old_growth_pine_taiga"),
            (33, "old_growth_pine_hills"), (34, "windswept_forest"), (35, "savanna"),
            (36, "savanna_plateau"), (37, "badlands"), (38, "wooded_badlands"),
            (39, "badlands_plateau"), (40, "warm_ocean"), (41, "deep_warm_ocean"),
            (42, "lukewarm_ocean"), (43, "deep_lukewarm_ocean"), (44, "cold_ocean"),
            (45, "deep_cold_ocean"), (46, "frozen_ocean"), (47, "deep_frozen_ocean"),
            (48, "bamboo_jungle"), (49, "bamboo_jungle_hills"), (129, "sunflower_plains"),
            (130, "desert_mutated"), (131, "windswept_gravelly_hills"), (132, "flower_forest"),
            (133, "taiga_mutated"), (134, "swampland_mutated"), (140, "ice_spikes"),
            (149, "jungle_mutated"), (151, "jungle_edge_mutated"), (155, "old_growth_birch_forest"),
            (156, "birch_forest_hills_mutated"), (157, "roofed_forest_mutated"), (158, "cold_taiga_mutated"),
            (160, "old_growth_spruce_taiga"), (161, "redwood_taiga_hills_mutated"), (162, "extreme_hills_plus_trees_mutated"),
            (163, "windswept_savanna"), (164, "savanna_plateau_mutated"), (165, "eroded_badlands"),
            (166, "mesa_plateau_stone_mutated"), (167, "mesa_plateau_mutated"), (178, "soul_sand_valley"),
            (179, "crimson_forest"), (180, "warped_forest"), (181, "basalt_deltas"),
            (182, "jagged_peaks"), (183, "frozen_peaks"), (184, "snowy_slopes"),
            (185, "grove"), (186, "meadow"), (187, "lush_caves"),
            (188, "dripstone_caves"), (189, "stony_peaks"), (190, "deep_dark"),
            (191, "mangrove_swamp"), (192, "cherry_grove"), (193, "pale_garden"),
        ];
        let mut named = 0usize;
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            let expected = EXPECTED
                .iter()
                .find(|(entry_id, _)| *entry_id == id)
                .map(|(_, name)| *name);
            assert_eq!(surface_biome_name(id), expected, "id {id}");
            assert!(
                surface_biome_name(id)
                    .map_or(true, |name| !name.contains(':')),
                "id {id} name must stay bare for caller prefixing"
            );
            if expected.is_some() {
                named += 1;
            }
        }
        assert_eq!(named, 87, "exactly the shipped definitions resolve");
    }

    /// Ambiguous tables fail closed, never first-entry:
    /// duplicated definition id/name, duplicated alias
    /// name, and a second alias for an id (outside the
    /// sanctioned canonical 32 pair, in that exact order)
    /// all answer `None`; the unambiguous shapes keep
    /// answering alias-then-definition as before.
    #[test]
    fn surface_ambiguous_tables_answer_none_not_first_entry() {
        use super::surface_biome_name_in;
        let definitions: &[(i32, &str)] = &[(1, "plains"), (2, "desert")];
        assert_eq!(surface_biome_name_in(definitions, &[], 1), Some("plains"));
        assert_eq!(
            surface_biome_name_in(definitions, &[("java_plains", 1)], 1),
            Some("java_plains")
        );
        assert_eq!(surface_biome_name_in(definitions, &[], 3), None);
        // Duplicate definition id / name.
        assert_eq!(
            surface_biome_name_in(&[(1, "plains"), (1, "desert")], &[], 1),
            None
        );
        assert_eq!(
            surface_biome_name_in(&[(1, "plains"), (2, "plains")], &[], 1),
            None
        );
        // Two aliases for one id, and one alias name for
        // two ids: neither first entry wins.
        assert_eq!(
            surface_biome_name_in(
                definitions,
                &[("java_plains", 1), ("other_plains", 1)],
                1
            ),
            None
        );
        assert_eq!(
            surface_biome_name_in(
                definitions,
                &[("shared", 1), ("shared", 2)],
                1
            ),
            None
        );
        // Cross-vocabulary collisions: an alias equal to
        // another id's definition identifier, and a
        // definition identifier equal to another id's
        // alias, would each answer one Java name for two
        // ids -- both fail closed, from either side.
        assert_eq!(
            surface_biome_name_in(definitions, &[("desert", 1)], 1),
            None
        );
        assert_eq!(
            surface_biome_name_in(definitions, &[("desert", 1)], 2),
            None
        );
        assert_eq!(
            surface_biome_name_in(definitions, &[("plains", 2)], 1),
            None
        );
        assert_eq!(
            surface_biome_name_in(definitions, &[("plains", 2)], 2),
            None
        );
        // 20/131 distinct, and fail-closed if their
        // vocabularies ever collide: baseline 20 keeps
        // `extreme_hills_edge` (no alias) while 131 alone
        // answers `windswept_gravelly_hills`; carrying
        // that Java name for 20 too, or either id's
        // Bedrock identifier as the other's alias, makes
        // both ids answer `None`, never one name for two
        // column biomes.
        let defs_20_131: &[(i32, &str)] = &[
            (20, "extreme_hills_edge"),
            (131, "extreme_hills_mutated"),
        ];
        let alias_131: &[(&str, i32)] =
            &[("windswept_gravelly_hills", 131)];
        assert_eq!(
            surface_biome_name_in(defs_20_131, alias_131, 20),
            Some("extreme_hills_edge")
        );
        assert_eq!(
            surface_biome_name_in(defs_20_131, alias_131, 131),
            Some("windswept_gravelly_hills")
        );
        assert_ne!(
            surface_biome_name_in(defs_20_131, alias_131, 20),
            surface_biome_name_in(defs_20_131, alias_131, 131)
        );
        for aliases in [
            &[
                ("windswept_gravelly_hills", 131),
                ("windswept_gravelly_hills", 20),
            ][..],
            &[("extreme_hills_edge", 131)][..],
            &[("extreme_hills_mutated", 20)][..],
        ] {
            assert_eq!(
                surface_biome_name_in(defs_20_131, aliases, 20),
                None,
                "20 under colliding aliases {aliases:?}"
            );
            assert_eq!(
                surface_biome_name_in(defs_20_131, aliases, 131),
                None,
                "131 under colliding aliases {aliases:?}"
            );
        }
        // An alias for an id with no definition still
        // blocks the name it carries, and that missing id
        // itself answers `None`, never its alias.
        assert_eq!(
            surface_biome_name_in(definitions, &[("plains", 99)], 1),
            None
        );
        assert_eq!(
            surface_biome_name_in(definitions, &[("ghost", 99)], 99),
            None
        );
        // 32: only the exact canonical-then-legacy pair
        // resolves (to the canonical name); reversed,
        // substituted, or tripled aliases do not.
        let def32: &[(i32, &str)] = &[(32, "mega_taiga")];
        assert_eq!(
            surface_biome_name_in(
                def32,
                &[("old_growth_pine_taiga", 32), ("redwood_taiga", 32)],
                32
            ),
            Some("old_growth_pine_taiga")
        );
        for aliases in [
            &[("redwood_taiga", 32), ("old_growth_pine_taiga", 32)][..],
            &[("old_growth_pine_taiga", 32), ("other_taiga", 32)][..],
            &[
                ("old_growth_pine_taiga", 32),
                ("redwood_taiga", 32),
                ("third_taiga", 32),
            ][..],
        ] {
            assert_eq!(surface_biome_name_in(def32, aliases, 32), None);
        }
        // The sanctioned pair still fails closed when the
        // legacy name is carried by another id, as an
        // alias or as a definition identifier: the
        // duplicated name is ambiguous even though only
        // the canonical name would be emitted.
        let pair: &[(&str, i32)] = &[
            ("old_growth_pine_taiga", 32),
            ("redwood_taiga", 32),
        ];
        assert_eq!(
            surface_biome_name_in(
                &[(32, "mega_taiga"), (99, "other_biome")],
                &[
                    ("old_growth_pine_taiga", 32),
                    ("redwood_taiga", 32),
                    ("redwood_taiga", 99),
                ],
                32
            ),
            None
        );
        assert_eq!(
            surface_biome_name_in(
                &[(32, "mega_taiga"), (99, "redwood_taiga")],
                pair,
                32
            ),
            None
        );
        // Malformed emitted names fail closed, whether
        // they arrive as the definition identifier or as
        // the alias: empty, namespaced (callers prefix
        // `minecraft:` themselves), upper-case,
        // whitespace-bearing, or underscore-malformed
        // names match no material rule and must not be
        // answered as if they were Java names.
        for bad in [
            "",
            "minecraft:plains",
            "Plains",
            " plains",
            "plains ",
            "_plains",
            "plains_",
            "pla__ins",
            "plains2",
        ] {
            assert_eq!(
                surface_biome_name_in(&[(1, bad)], &[], 1),
                None,
                "definition {bad:?}"
            );
            assert_eq!(
                surface_biome_name_in(definitions, &[(bad, 1)], 1),
                None,
                "alias {bad:?}"
            );
        }
    }

    /// The 20/131 split and the cave rows, by literal:
    /// 20 is `extreme_hills_edge` (no Java alias; never
    /// `windswept_gravelly_hills`), 131 answers that Java
    /// name while its Bedrock identifier stays
    /// `extreme_hills_mutated`. Each cave id answers its
    /// `CAVE_BIOMES` name here and through
    /// `cave_biome_name`, bare; the non-cave
    /// neighbours framing them name their surface biomes
    /// without reading as cave.
    #[test]
    fn surface_pins_20_131_and_cave() {
        assert_eq!(surface_biome_name(20), Some("extreme_hills_edge"));
        assert_eq!(biome_params::java_name_for_bedrock_id(20), None);
        assert_ne!(
            surface_biome_name(20),
            Some("windswept_gravelly_hills"),
            "20 must never answer the Java name of 131"
        );
        assert_eq!(
            surface_biome_name(131),
            Some("windswept_gravelly_hills")
        );
        assert_eq!(
            biome_params::bedrock_definition_name(131),
            Some("extreme_hills_mutated")
        );
        assert_eq!(
            biome_params::java_name_for_bedrock_id(131),
            Some("windswept_gravelly_hills")
        );
        // Distinct in both vocabularies, not merely each
        // pinned separately: no name answers for both ids.
        assert_ne!(surface_biome_name(20), surface_biome_name(131));
        assert_ne!(
            biome_params::bedrock_definition_name(20),
            biome_params::bedrock_definition_name(131)
        );
        assert_eq!(
            biome_params::bedrock_definition_name(20),
            Some("extreme_hills_edge")
        );
        for (id, name) in CAVE_BIOMES {
            assert!(is_cave_biome(id), "id {id}");
            assert_eq!(surface_biome_name(id), Some(name), "id {id}");
            assert_eq!(cave_biome_name(id), Some(name), "id {id}");
        }
        for (id, name) in [
            (186, "meadow"),
            (189, "stony_peaks"),
            (191, "mangrove_swamp"),
        ] {
            assert!(!is_cave_biome(id), "id {id} is not cave");
            assert_eq!(cave_biome_name(id), None, "id {id}");
            assert_eq!(surface_biome_name(id), Some(name), "id {id}");
        }
    }

    /// Every definition entry is reachable under its own
    /// id, carried exactly once by id and by Bedrock name,
    /// and the Java name answered for it is likewise
    /// unique across the 87 (two ids answering one Java
    /// name would conflate distinct column biomes in a
    /// material-rule condition) and bare/plain (lowercase
    /// words, single underscores — a namespaced name would
    /// double-prefix the identifier). The exact 87-id set
    /// is pinned so a dropped entry cannot hide behind
    /// agreement between delegates of the same table.
    #[test]
    fn every_definition_entry_is_reachable_under_its_own_id() {
        let ids: Vec<i32> = biome_params::BEDROCK_DEFINITION_BIOMES
            .iter()
            .map(|(id, _)| *id)
            .collect();
        let expected: Vec<i32> = (0..=49)
            .chain([
                129, 130, 131, 132, 133, 134, 140, 149, 151,
                155, 156, 157, 158, 160, 161, 162, 163, 164,
                165, 166, 167,
            ])
            .chain(178..=193)
            .collect();
        assert_eq!(ids, expected, "definition id set drifted");
        for (id, name) in biome_params::BEDROCK_DEFINITION_BIOMES {
            assert_eq!(
                biome_params::BEDROCK_DEFINITION_BIOMES
                    .iter()
                    .filter(|(entry_id, _)| entry_id == id)
                    .count(),
                1,
                "id {id} carried more than once"
            );
            assert_eq!(
                biome_params::BEDROCK_DEFINITION_BIOMES
                    .iter()
                    .filter(|(_, entry_name)| entry_name == name)
                    .count(),
                1,
                "name {name:?} carried more than once"
            );
            let java = surface_biome_name(*id).unwrap();
            assert_eq!(
                biome_params::BEDROCK_DEFINITION_BIOMES
                    .iter()
                    .filter(|(other_id, _)| {
                        surface_biome_name(*other_id) == Some(java)
                    })
                    .count(),
                1,
                "Java name {java:?} answered for more than one id"
            );
            let bytes = java.as_bytes();
            assert!(
                bytes.first().is_some_and(|b| b.is_ascii_lowercase())
                    && bytes.last().is_some_and(|b| b.is_ascii_lowercase())
                    && bytes
                        .iter()
                        .all(|b| b.is_ascii_lowercase() || *b == b'_')
                    && !java.contains("__"),
                "id {id} Java name {java:?} must stay bare and plain"
            );
        }
    }

    /// Full definition table, not the producible subset:
    /// hill/deep/mutated/nether/End ids the 55-entry subset
    /// cannot name still resolve here under their Java
    /// names (10/15 included — shipped definitions, not
    /// gaps), every subset id resolves here to exactly the
    /// subset's Java name, and gap/sentinel/extreme ids
    /// stay `None` — no substituted fallback.
    #[test]
    fn surface_is_full_definition_not_producible_subset() {
        for (id, name) in [
            (10, "legacy_frozen_ocean"),
            (15, "mushroom_field_shore"),
            (17, "desert_hills"),
            (20, "extreme_hills_edge"),
            (39, "badlands_plateau"),
            (41, "deep_warm_ocean"),
            (8, "nether_wastes"),
            (9, "the_end"),
            (178, "soul_sand_valley"),
            (181, "basalt_deltas"),
        ] {
            assert_eq!(surface_biome_name(id), Some(name), "id {id}");
            assert_eq!(
                biome_params::java_name_for_bedrock_id(id),
                None,
                "id {id} must stay outside the producible subset"
            );
        }
        assert_eq!(
            biome_params::BEDROCK_BIOME_NAMES.len(),
            55,
            "producible subset size drifted"
        );
        for (id, java_name) in biome_params::BEDROCK_BIOME_NAMES {
            assert_eq!(
                surface_biome_name(*id),
                Some(*java_name),
                "subset id {id} must answer its Java name"
            );
            assert_eq!(
                biome_params::java_name_for_bedrock_id(*id),
                Some(*java_name),
                "id {id}"
            );
        }
        // Renamed pairs: surface answers Java, the
        // definition table answers Bedrock, same id.
        for (id, bedrock, java) in [
            (3, "extreme_hills", "windswept_hills"),
            (6, "swampland", "swamp"),
            (8, "hell", "nether_wastes"),
            (14, "mushroom_island", "mushroom_fields"),
            (23, "jungle_edge", "sparse_jungle"),
            (131, "extreme_hills_mutated", "windswept_gravelly_hills"),
            (178, "soulsand_valley", "soul_sand_valley"),
        ] {
            assert_eq!(surface_biome_name(id), Some(java), "id {id}");
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                Some(bedrock),
                "id {id}"
            );
        }
        for id in [50, 128, 135, 168, 177, 194, -1, i32::MIN, i32::MAX] {
            assert_eq!(surface_biome_name(id), None, "id {id}");
        }
    }

    /// Exhaustive emitted-name pin over the 87 definition
    /// ids: every definition id resolves, no other id in
    /// the plausible range (or at the extremes) does, the
    /// 87 emitted Java names are unique, and an aliased
    /// id's shipped Bedrock identifier is never emitted
    /// in place of its Java name -- nor is the legacy
    /// second alias `redwood_taiga` (32) emitted for any
    /// id. The five historically conflated ids are pinned
    /// by literal in both vocabularies: 131 (never 20)
    /// answers `windswept_gravelly_hills`, 20 keeps its
    /// own `extreme_hills_edge`, and 8/14/178 answer
    /// `nether_wastes`/`mushroom_fields`/`soul_sand_valley`,
    /// never `hell`/`mushroom_island`/`soulsand_valley`.
    #[test]
    fn surface_emitted_names_never_carry_bedrock_or_legacy_aliases() {
        for (id, bedrock, java) in [
            (131, "extreme_hills_mutated", "windswept_gravelly_hills"),
            (20, "extreme_hills_edge", "extreme_hills_edge"),
            (8, "hell", "nether_wastes"),
            (14, "mushroom_island", "mushroom_fields"),
            (178, "soulsand_valley", "soul_sand_valley"),
        ] {
            assert_eq!(surface_biome_name(id), Some(java), "id {id}");
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                Some(bedrock),
                "id {id}"
            );
        }
        assert_ne!(
            surface_biome_name(20),
            Some("windswept_gravelly_hills"),
            "20 must never answer the Java name of 131"
        );
        let emitted: std::collections::BTreeSet<&str> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .map(|(id, _)| {
                    surface_biome_name(*id)
                        .unwrap_or_else(|| panic!("definition id {id} unresolved"))
                })
                .collect();
        assert_eq!(emitted.len(), 87, "emitted Java names not unique");
        for (alias, id) in biome_params::JAVA_BIOME_ALIASES {
            let bedrock = biome_params::bedrock_definition_name(*id)
                .unwrap_or_else(|| panic!("alias {alias} id {id} has no definition"));
            assert_ne!(*alias, bedrock, "alias {alias} shadows its Bedrock name");
            assert!(
                !emitted.contains(bedrock),
                "aliased Bedrock identifier {bedrock} emitted for some id"
            );
            if *alias == "redwood_taiga" {
                assert!(
                    !emitted.contains(alias),
                    "legacy alias redwood_taiga must never be emitted"
                );
            } else {
                assert_eq!(surface_biome_name(*id), Some(*alias), "id {id}");
                assert!(emitted.contains(alias), "alias {alias} not emitted");
            }
        }
        let mut resolved = 0usize;
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            assert_eq!(
                surface_biome_name(id).is_some(),
                biome_params::bedrock_definition_name(id).is_some(),
                "id {id}"
            );
            if surface_biome_name(id).is_some() {
                resolved += 1;
            }
        }
        assert_eq!(resolved, 87, "exactly the 87 definition ids resolve");
    }

    /// Literal exhaustive pin of all 87 definition ids, in
    /// table order: `(id, shipped Bedrock identifier, Java
    /// name answered by [`surface_biome_name`])`. Unlike
    /// the pins above, the expected values here are NOT
    /// derived from `biome_params` tables, so a renamed,
    /// swapped, dropped, or reordered entry there (or a
    /// changed alias) fails here instead of agreeing with
    /// itself. Every row also round-trips both ways:
    /// Bedrock name -> id (bare and `minecraft:`-prefixed)
    /// and, where the Java name differs, Java alias -> id
    /// while the Java name itself never resolves as a
    /// Bedrock identifier; where they agree, no alias row
    /// may exist for the name. No id outside the literal
    /// 87 resolves.
    #[test]
    fn all_87_definition_ids_pinned_by_literal() {
        const EXPECTED: [(i32, &str, &str); 87] = [
            (0, "ocean", "ocean"),
            (1, "plains", "plains"),
            (2, "desert", "desert"),
            (3, "extreme_hills", "windswept_hills"),
            (4, "forest", "forest"),
            (5, "taiga", "taiga"),
            (6, "swampland", "swamp"),
            (7, "river", "river"),
            (8, "hell", "nether_wastes"),
            (9, "the_end", "the_end"),
            (10, "legacy_frozen_ocean", "legacy_frozen_ocean"),
            (11, "frozen_river", "frozen_river"),
            (12, "ice_plains", "snowy_plains"),
            (13, "ice_mountains", "snowy_mountains"),
            (14, "mushroom_island", "mushroom_fields"),
            (15, "mushroom_island_shore", "mushroom_field_shore"),
            (16, "beach", "beach"),
            (17, "desert_hills", "desert_hills"),
            (18, "forest_hills", "forest_hills"),
            (19, "taiga_hills", "taiga_hills"),
            (20, "extreme_hills_edge", "extreme_hills_edge"),
            (21, "jungle", "jungle"),
            (22, "jungle_hills", "jungle_hills"),
            (23, "jungle_edge", "sparse_jungle"),
            (24, "deep_ocean", "deep_ocean"),
            (25, "stone_beach", "stony_shore"),
            (26, "cold_beach", "snowy_beach"),
            (27, "birch_forest", "birch_forest"),
            (28, "birch_forest_hills", "birch_forest_hills"),
            (29, "roofed_forest", "dark_forest"),
            (30, "cold_taiga", "snowy_taiga"),
            (31, "cold_taiga_hills", "snowy_taiga_hills"),
            (32, "mega_taiga", "old_growth_pine_taiga"),
            (33, "mega_taiga_hills", "old_growth_pine_hills"),
            (34, "extreme_hills_plus_trees", "windswept_forest"),
            (35, "savanna", "savanna"),
            (36, "savanna_plateau", "savanna_plateau"),
            (37, "mesa", "badlands"),
            (38, "mesa_plateau_stone", "wooded_badlands"),
            (39, "mesa_plateau", "badlands_plateau"),
            (40, "warm_ocean", "warm_ocean"),
            (41, "deep_warm_ocean", "deep_warm_ocean"),
            (42, "lukewarm_ocean", "lukewarm_ocean"),
            (43, "deep_lukewarm_ocean", "deep_lukewarm_ocean"),
            (44, "cold_ocean", "cold_ocean"),
            (45, "deep_cold_ocean", "deep_cold_ocean"),
            (46, "frozen_ocean", "frozen_ocean"),
            (47, "deep_frozen_ocean", "deep_frozen_ocean"),
            (48, "bamboo_jungle", "bamboo_jungle"),
            (49, "bamboo_jungle_hills", "bamboo_jungle_hills"),
            (129, "sunflower_plains", "sunflower_plains"),
            (130, "desert_mutated", "desert_mutated"),
            (131, "extreme_hills_mutated", "windswept_gravelly_hills"),
            (132, "flower_forest", "flower_forest"),
            (133, "taiga_mutated", "taiga_mutated"),
            (134, "swampland_mutated", "swampland_mutated"),
            (140, "ice_plains_spikes", "ice_spikes"),
            (149, "jungle_mutated", "jungle_mutated"),
            (151, "jungle_edge_mutated", "jungle_edge_mutated"),
            (155, "birch_forest_mutated", "old_growth_birch_forest"),
            (156, "birch_forest_hills_mutated", "birch_forest_hills_mutated"),
            (157, "roofed_forest_mutated", "roofed_forest_mutated"),
            (158, "cold_taiga_mutated", "cold_taiga_mutated"),
            (160, "redwood_taiga_mutated", "old_growth_spruce_taiga"),
            (161, "redwood_taiga_hills_mutated", "redwood_taiga_hills_mutated"),
            (162, "extreme_hills_plus_trees_mutated", "extreme_hills_plus_trees_mutated"),
            (163, "savanna_mutated", "windswept_savanna"),
            (164, "savanna_plateau_mutated", "savanna_plateau_mutated"),
            (165, "mesa_bryce", "eroded_badlands"),
            (166, "mesa_plateau_stone_mutated", "mesa_plateau_stone_mutated"),
            (167, "mesa_plateau_mutated", "mesa_plateau_mutated"),
            (178, "soulsand_valley", "soul_sand_valley"),
            (179, "crimson_forest", "crimson_forest"),
            (180, "warped_forest", "warped_forest"),
            (181, "basalt_deltas", "basalt_deltas"),
            (182, "jagged_peaks", "jagged_peaks"),
            (183, "frozen_peaks", "frozen_peaks"),
            (184, "snowy_slopes", "snowy_slopes"),
            (185, "grove", "grove"),
            (186, "meadow", "meadow"),
            (187, "lush_caves", "lush_caves"),
            (188, "dripstone_caves", "dripstone_caves"),
            (189, "stony_peaks", "stony_peaks"),
            (190, "deep_dark", "deep_dark"),
            (191, "mangrove_swamp", "mangrove_swamp"),
            (192, "cherry_grove", "cherry_grove"),
            (193, "pale_garden", "pale_garden"),
        ];
        assert_eq!(biome_params::BEDROCK_DEFINITION_BIOMES.len(), 87);
        // Exact table, exact order.
        for (entry, expected) in biome_params::BEDROCK_DEFINITION_BIOMES
            .iter()
            .zip(EXPECTED.iter())
        {
            assert_eq!((entry.0, entry.1), (expected.0, expected.1));
        }
        let bedrock: std::collections::BTreeSet<&str> =
            EXPECTED.iter().map(|(_, name, _)| *name).collect();
        let java: std::collections::BTreeSet<&str> =
            EXPECTED.iter().map(|(_, _, name)| *name).collect();
        assert_eq!(bedrock.len(), 87, "Bedrock names not unique");
        assert_eq!(java.len(), 87, "Java names not unique");
        for (id, bedrock_name, java_name) in EXPECTED {
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                Some(bedrock_name),
                "id {id}"
            );
            assert_eq!(
                biome_params::bedrock_definition_id(bedrock_name),
                Some(id),
                "{bedrock_name}"
            );
            let prefixed = format!("minecraft:{bedrock_name}");
            assert_eq!(
                biome_params::bedrock_definition_id(&prefixed),
                Some(id),
                "{prefixed}"
            );
            assert_eq!(surface_biome_name(id), Some(java_name), "id {id}");
            if java_name == bedrock_name {
                assert_eq!(
                    biome_params::java_alias_bedrock_id(java_name),
                    None,
                    "id {id} {java_name} must carry no alias row"
                );
            } else {
                assert_eq!(
                    biome_params::java_alias_bedrock_id(java_name),
                    Some(id),
                    "{java_name}"
                );
                assert_eq!(
                    biome_params::bedrock_definition_id(java_name),
                    None,
                    "Java name {java_name} must not resolve as Bedrock"
                );
                assert_ne!(
                    surface_biome_name(id),
                    Some(bedrock_name),
                    "id {id} must answer Java, never Bedrock"
                );
            }
        }
        let mut resolved = 0usize;
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            let literal = EXPECTED.iter().any(|(entry_id, _, _)| *entry_id == id);
            assert_eq!(surface_biome_name(id).is_some(), literal, "id {id}");
            assert_eq!(
                biome_params::bedrock_definition_name(id).is_some(),
                literal,
                "id {id}"
            );
            if surface_biome_name(id).is_some() {
                resolved += 1;
            }
        }
        assert_eq!(resolved, 87, "exactly the literal 87 ids resolve");
    }

    /// Strict name->id pins over all 87 definition ids,
    /// the direction the literal pin above covers only
    /// bare/prefixed: no normalisation beyond exactly one
    /// `minecraft:` prefix (double prefix, foreign
    /// namespace, case, whitespace, suffix punctuation
    /// never resolve), and the either-vocabulary resolver
    /// `bedrock_biome_id_for_name` answers every one of
    /// the 87 ids under BOTH its shipped Bedrock
    /// identifier and its Java name, bare and prefixed --
    /// including the legacy second alias `redwood_taiga`
    /// for 32, which resolves as a name even though it is
    /// never the emitted Java name (pinned above) and
    /// never a Bedrock identifier.
    #[test]
    fn definition_87_ids_strict_either_vocabulary_name_pins() {
        assert_eq!(biome_params::BEDROCK_DEFINITION_BIOMES.len(), 87);
        let mut resolved_ids = std::collections::BTreeSet::new();
        for (id, bedrock) in biome_params::BEDROCK_DEFINITION_BIOMES {
            let java = surface_biome_name(*id)
                .unwrap_or_else(|| panic!("definition id {id} unresolved"));
            for name in [bedrock, &java] {
                assert_eq!(
                    biome_params::bedrock_biome_id_for_name(name),
                    Some(*id),
                    "{name}"
                );
                assert_eq!(
                    biome_params::bedrock_biome_id_for_name(
                        &format!("minecraft:{name}")
                    ),
                    Some(*id),
                    "minecraft:{name}"
                );
            }
            if java != *bedrock {
                // Prefixed Java alias (the literal pin
                // covers the bare alias only).
                assert_eq!(
                    biome_params::java_alias_bedrock_id(
                        &format!("minecraft:{java}")
                    ),
                    Some(*id),
                    "minecraft:{java}"
                );
            }
            resolved_ids.insert(
                biome_params::bedrock_biome_id_for_name(bedrock)
                    .unwrap_or_else(|| panic!("{bedrock} unresolved")),
            );
            for bad in [
                format!("minecraft:minecraft:{bedrock}"),
                format!("foo:{bedrock}"),
                format!(" {bedrock}"),
                format!("{bedrock} "),
                format!("\t{bedrock}"),
                format!("{bedrock}\n"),
                bedrock.to_uppercase(),
                format!("Minecraft:{bedrock}"),
                format!("minecraft{bedrock}"),
                format!("minecraft:{bedrock}:extra"),
                format!("{bedrock}:"),
            ] {
                assert_eq!(
                    biome_params::bedrock_definition_id(&bad),
                    None,
                    "{bad:?}"
                );
                assert_eq!(
                    biome_params::bedrock_biome_id_for_name(&bad),
                    None,
                    "{bad:?}"
                );
            }
            if java != *bedrock {
                for bad in [
                    format!("minecraft:minecraft:{java}"),
                    format!("foo:{java}"),
                    format!("{java} "),
                    java.to_uppercase(),
                ] {
                    assert_eq!(
                        biome_params::bedrock_biome_id_for_name(&bad),
                        None,
                        "{bad:?}"
                    );
                    assert_eq!(
                        biome_params::java_alias_bedrock_id(&bad),
                        None,
                        "{bad:?}"
                    );
                }
            }
        }
        assert_eq!(resolved_ids.len(), 87, "87 distinct ids resolve by name");
        // Legacy second alias for 32: name-resolvable in
        // the either-vocabulary and alias resolvers, bare
        // and prefixed, never a Bedrock identifier.
        assert_eq!(
            biome_params::bedrock_biome_id_for_name("redwood_taiga"),
            Some(32)
        );
        assert_eq!(
            biome_params::bedrock_biome_id_for_name(
                "minecraft:redwood_taiga"
            ),
            Some(32)
        );
        assert_eq!(
            biome_params::bedrock_definition_id("redwood_taiga"),
            None
        );
        for bad in ["", "minecraft:", "minecraft", "not_a_biome",
                    "minecraft:not_a_biome"] {
            assert_eq!(
                biome_params::bedrock_definition_id(bad),
                None,
                "{bad:?}"
            );
            assert_eq!(
                biome_params::bedrock_biome_id_for_name(bad),
                None,
                "{bad:?}"
            );
        }
    }

    /// Literal pin of the alias side of the 87: exactly
    /// 27 `JAVA_BIOME_ALIASES` rows in table order over
    /// 26 distinct definition ids (32 twice, canonical
    /// then legacy), so the remaining 61 of the 87 ids
    /// answer their shipped Bedrock identifier as their
    /// Java name and carry no alias row. Expected rows
    /// are literals, not derived from `biome_params`, so
    /// a renamed/reordered/retargeted alias fails here
    /// even where agreement pins would still pass.
    #[test]
    fn definition_87_alias_rows_pinned_by_literal() {
        const ALIASES: [(&str, i32); 27] = [
            ("windswept_hills", 3),
            ("swamp", 6),
            ("nether_wastes", 8),
            ("snowy_plains", 12),
            ("snowy_mountains", 13),
            ("mushroom_fields", 14),
            ("mushroom_field_shore", 15),
            ("sparse_jungle", 23),
            ("stony_shore", 25),
            ("snowy_beach", 26),
            ("dark_forest", 29),
            ("snowy_taiga", 30),
            ("snowy_taiga_hills", 31),
            ("old_growth_pine_taiga", 32),
            ("redwood_taiga", 32),
            ("old_growth_pine_hills", 33),
            ("windswept_forest", 34),
            ("badlands", 37),
            ("wooded_badlands", 38),
            ("badlands_plateau", 39),
            ("windswept_gravelly_hills", 131),
            ("ice_spikes", 140),
            ("old_growth_birch_forest", 155),
            ("old_growth_spruce_taiga", 160),
            ("windswept_savanna", 163),
            ("eroded_badlands", 165),
            ("soul_sand_valley", 178),
        ];
        assert_eq!(biome_params::JAVA_BIOME_ALIASES, &ALIASES[..]);
        // Length/redwood pin: 27 alias rows (not the stale
        // 26-row count from before the legacy row), and
        // `redwood_taiga` is the legacy second alias for 32
        // -- never 160, which is `old_growth_spruce_taiga`
        // (Bedrock `redwood_taiga_mutated`).
        assert_eq!(biome_params::JAVA_BIOME_ALIASES.len(), 27);
        assert_eq!(
            biome_params::java_alias_bedrock_id("redwood_taiga"),
            Some(32)
        );
        assert_ne!(
            biome_params::java_alias_bedrock_id("redwood_taiga"),
            Some(160)
        );
        // redwood alias id32 position pin: the legacy
        // `redwood_taiga` row sits immediately after the
        // canonical `old_growth_pine_taiga` row for id 32
        // (indices 13/14), occurs exactly once, and is
        // never the emitted surface name for 32.
        assert_eq!(
            biome_params::JAVA_BIOME_ALIASES[13],
            ("old_growth_pine_taiga", 32)
        );
        assert_eq!(
            biome_params::JAVA_BIOME_ALIASES[14],
            ("redwood_taiga", 32)
        );
        assert_eq!(
            biome_params::JAVA_BIOME_ALIASES
                .iter()
                .filter(|(name, _)| *name == "redwood_taiga")
                .count(),
            1
        );
        assert_eq!(
            surface_biome_name(32),
            Some("old_growth_pine_taiga")
        );
        assert_ne!(surface_biome_name(32), Some("redwood_taiga"));
        assert_eq!(
            biome_params::java_alias_bedrock_id(
                "old_growth_spruce_taiga"
            ),
            Some(160)
        );
        let aliased: std::collections::BTreeSet<i32> =
            ALIASES.iter().map(|(_, id)| *id).collect();
        assert_eq!(aliased.len(), 26, "27 rows over 26 ids");
        assert_eq!(biome_params::BEDROCK_DEFINITION_BIOMES.len(), 87);
        let mut same_name = 0usize;
        for (id, bedrock) in biome_params::BEDROCK_DEFINITION_BIOMES {
            if aliased.contains(id) {
                // First (canonical) alias row wins emission.
                let canonical = ALIASES
                    .iter()
                    .find(|(_, alias_id)| alias_id == id)
                    .map(|(alias, _)| *alias);
                assert_eq!(surface_biome_name(*id), canonical, "id {id}");
                assert_ne!(canonical, Some(*bedrock), "id {id}");
            } else {
                same_name += 1;
                assert_eq!(surface_biome_name(*id), Some(*bedrock), "id {id}");
                assert_eq!(
                    biome_params::java_alias_bedrock_id(bedrock),
                    None,
                    "id {id} {bedrock} must carry no alias row"
                );
            }
        }
        assert_eq!(same_name, 61, "87 - 26 aliased ids keep their name");
        // No alias row targets an id outside the 87.
        for (alias, id) in ALIASES {
            assert!(
                biome_params::bedrock_definition_name(id).is_some(),
                "alias {alias} targets non-definition id {id}"
            );
        }
    }

    /// Cross-vocabulary collision pin over the 87: no Java
    /// alias name equals any shipped Bedrock identifier
    /// (its own id's or another's), so the either-vocabulary
    /// resolver `bedrock_biome_id_for_name` — Bedrock table
    /// first, alias table second — can never shadow an alias
    /// behind a different biome's Bedrock name. The union
    /// vocabulary is therefore exactly 87 + 27 = 114
    /// distinct names, and every one of them resolves,
    /// bare and `minecraft:`-prefixed, to exactly its own
    /// id.
    #[test]
    fn definition_87_vocabularies_never_collide() {
        assert_eq!(biome_params::BEDROCK_DEFINITION_BIOMES.len(), 87);
        assert_eq!(biome_params::JAVA_BIOME_ALIASES.len(), 27);
        let bedrock_names: std::collections::BTreeSet<&str> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .map(|(_, name)| *name)
                .collect();
        assert_eq!(bedrock_names.len(), 87);
        let mut vocabulary: std::collections::BTreeMap<&str, i32> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .map(|(id, name)| (*name, *id))
                .collect();
        for (alias, id) in biome_params::JAVA_BIOME_ALIASES {
            assert!(
                !bedrock_names.contains(alias),
                "alias {alias} collides with a Bedrock identifier"
            );
            assert_eq!(
                biome_params::bedrock_definition_id(alias),
                None,
                "alias {alias} must not resolve as Bedrock"
            );
            assert!(
                vocabulary.insert(alias, *id).is_none(),
                "alias {alias} carried more than once"
            );
        }
        assert_eq!(vocabulary.len(), 114, "87 Bedrock + 27 alias names");
        for (name, id) in vocabulary {
            assert_eq!(
                biome_params::bedrock_biome_id_for_name(name),
                Some(id),
                "{name}"
            );
            assert_eq!(
                biome_params::bedrock_biome_id_for_name(
                    &format!("minecraft:{name}")
                ),
                Some(id),
                "minecraft:{name}"
            );
        }
    }

    /// Emitted-Java vs shipped-Bedrock vocabulary pin over
    /// the 87 (companion to the alias-collision pin above,
    /// which covers the alias rows): the names
    /// `surface_biome_name` actually emits share with the
    /// Bedrock identifiers exactly the 61 unaliased names
    /// -- set equality, not just a count -- so no emitted
    /// Java name is another id's Bedrock identifier, and
    /// the two vocabularies span 113 distinct names
    /// (87 + 26 renamed). Bedrock identifiers themselves
    /// stay bare/plain (lowercase words, single
    /// underscores), like the emitted Java names pinned
    /// above, so caller-side `minecraft:` prefixing can
    /// never double a namespace or carry stray casing.
    #[test]
    fn definition_87_emitted_java_shares_exactly_unaliased_names() {
        assert_eq!(biome_params::BEDROCK_DEFINITION_BIOMES.len(), 87);
        let bedrock: std::collections::BTreeSet<&str> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .map(|(_, name)| *name)
                .collect();
        let emitted: std::collections::BTreeSet<&str> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .map(|(id, _)| surface_biome_name(*id).unwrap())
                .collect();
        assert_eq!(bedrock.len(), 87);
        assert_eq!(emitted.len(), 87);
        let shared: std::collections::BTreeSet<&str> =
            bedrock.intersection(&emitted).copied().collect();
        let unaliased: std::collections::BTreeSet<&str> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .filter(|(id, name)| surface_biome_name(*id) == Some(*name))
                .map(|(_, name)| *name)
                .collect();
        assert_eq!(shared.len(), 61, "87 - 26 renamed ids");
        assert_eq!(shared, unaliased);
        // Literal intersection pin (not derived from the
        // owner tables): exactly these 61 names are both
        // a shipped Bedrock identifier and an emitted
        // Java name. A count-preserving swap of an
        // unaliased name for a renamed side fails here.
        const SHARED_61: [&str; 61] = [
            "ocean", "plains", "desert", "forest",
            "taiga", "river", "the_end", "legacy_frozen_ocean",
            "frozen_river", "beach", "desert_hills", "forest_hills",
            "taiga_hills", "extreme_hills_edge", "jungle", "jungle_hills",
            "deep_ocean", "birch_forest", "birch_forest_hills", "savanna",
            "savanna_plateau", "warm_ocean", "deep_warm_ocean", "lukewarm_ocean",
            "deep_lukewarm_ocean", "cold_ocean", "deep_cold_ocean", "frozen_ocean",
            "deep_frozen_ocean", "bamboo_jungle", "bamboo_jungle_hills", "sunflower_plains",
            "desert_mutated", "flower_forest", "taiga_mutated", "swampland_mutated",
            "jungle_mutated", "jungle_edge_mutated", "birch_forest_hills_mutated", "roofed_forest_mutated",
            "cold_taiga_mutated", "redwood_taiga_hills_mutated", "extreme_hills_plus_trees_mutated", "savanna_plateau_mutated",
            "mesa_plateau_stone_mutated", "mesa_plateau_mutated", "crimson_forest", "warped_forest",
            "basalt_deltas", "jagged_peaks", "frozen_peaks", "snowy_slopes",
            "grove", "meadow", "lush_caves", "dripstone_caves",
            "stony_peaks", "deep_dark", "mangrove_swamp", "cherry_grove",
            "pale_garden",
        ];
        let shared_literal: std::collections::BTreeSet<&str> =
            SHARED_61.iter().copied().collect();
        assert_eq!(shared_literal.len(), 61, "SHARED_61 not unique");
        assert_eq!(shared, shared_literal, "Java/Bedrock intersection drifted");
        // Renamed ids are exactly the symmetric
        // difference: 26 Bedrock-only identifiers and
        // 26 Java-only emitted names, disjoint, so the
        // union is 61 + 26 + 26 = 113.
        let bedrock_only: std::collections::BTreeSet<&str> =
            bedrock.difference(&emitted).copied().collect();
        let java_only: std::collections::BTreeSet<&str> =
            emitted.difference(&bedrock).copied().collect();
        assert_eq!(bedrock_only.len(), 26, "renamed Bedrock sides");
        assert_eq!(java_only.len(), 26, "renamed Java sides");
        assert!(bedrock_only.is_disjoint(&java_only));
        assert!(bedrock_only.is_disjoint(&shared));
        assert!(java_only.is_disjoint(&shared));
        // Literal exact sets for both renamed sides (not
        // counts only): a count-preserving substitution
        // on either side, or a name migrating between
        // shared / Bedrock-only / Java-only, fails here.
        // With SHARED_61 above and the disjointness
        // asserts, this pins the union composition
        // exactly: 61 + 26 + 26 = 113 distinct names.
        const BEDROCK_ONLY_26: [&str; 26] = [
            "extreme_hills", "swampland", "hell", "ice_plains",
            "ice_mountains", "mushroom_island", "mushroom_island_shore", "jungle_edge",
            "stone_beach", "cold_beach", "roofed_forest", "cold_taiga",
            "cold_taiga_hills", "mega_taiga", "mega_taiga_hills", "extreme_hills_plus_trees",
            "mesa", "mesa_plateau_stone", "mesa_plateau", "extreme_hills_mutated",
            "ice_plains_spikes", "birch_forest_mutated", "redwood_taiga_mutated", "savanna_mutated",
            "mesa_bryce", "soulsand_valley",
        ];
        const JAVA_ONLY_26: [&str; 26] = [
            "windswept_hills", "swamp", "nether_wastes", "snowy_plains",
            "snowy_mountains", "mushroom_fields", "mushroom_field_shore", "sparse_jungle",
            "stony_shore", "snowy_beach", "dark_forest", "snowy_taiga",
            "snowy_taiga_hills", "old_growth_pine_taiga", "old_growth_pine_hills", "windswept_forest",
            "badlands", "wooded_badlands", "badlands_plateau", "windswept_gravelly_hills",
            "ice_spikes", "old_growth_birch_forest", "old_growth_spruce_taiga", "windswept_savanna",
            "eroded_badlands", "soul_sand_valley",
        ];
        assert_eq!(
            bedrock_only,
            BEDROCK_ONLY_26.iter().copied().collect(),
            "renamed Bedrock-only 26 drifted"
        );
        assert_eq!(
            java_only,
            JAVA_ONLY_26.iter().copied().collect(),
            "renamed Java-only 26 drifted"
        );
        // Literal arrays themselves are duplicate-free, and
        // their union with SHARED_61 is exactly the live
        // Bedrock/Java vocabulary union (113 names).
        assert_eq!(
            BEDROCK_ONLY_26
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            26,
            "BEDROCK_ONLY_26 not unique"
        );
        assert_eq!(
            JAVA_ONLY_26
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            26,
            "JAVA_ONLY_26 not unique"
        );
        let literal_union: std::collections::BTreeSet<&str> = SHARED_61
            .iter()
            .chain(BEDROCK_ONLY_26.iter())
            .chain(JAVA_ONLY_26.iter())
            .copied()
            .collect();
        assert_eq!(literal_union.len(), 113, "literal vocab union");
        assert_eq!(
            bedrock
                .union(&emitted)
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
            literal_union,
            "live vocab union drifted from literal 61+26+26"
        );
        let renamed_ids = biome_params::BEDROCK_DEFINITION_BIOMES
            .iter()
            .filter(|(id, name)| surface_biome_name(*id) != Some(*name))
            .count();
        assert_eq!(renamed_ids, 26, "renamed definition ids");
        assert_eq!(bedrock.union(&emitted).count(), 113);
        assert_eq!(
            bedrock.union(&emitted).count(),
            shared.len() + bedrock_only.len() + java_only.len()
        );
        for (id, name) in biome_params::BEDROCK_DEFINITION_BIOMES {
            let bytes = name.as_bytes();
            assert!(
                bytes.first().is_some_and(|b| b.is_ascii_lowercase())
                    && bytes.last().is_some_and(|b| b.is_ascii_lowercase())
                    && bytes
                        .iter()
                        .all(|b| b.is_ascii_lowercase() || *b == b'_')
                    && !name.contains("__"),
                "id {id} Bedrock identifier {name:?} must stay bare and plain"
            );
        }
    }

    /// Exact-list pin of the 26 renamed definition ids
    /// as `(id, shipped Bedrock identifier, canonical
    /// Java name)` triples, in id order. The 87-row and
    /// 27-alias-row literal pins above state the two
    /// vocabularies separately; this states the renamed
    /// subset itself, derived from the owner tables
    /// (definition rows whose emitted Java name differs
    /// from the Bedrock identifier) and compared to the
    /// literal list as a whole, so a 27th renamed id, a
    /// dropped rename, a swapped Java/Bedrock side, or a
    /// pair retargeted to a neighbouring id fails here
    /// by name. Each pair also resolves in its own
    /// vocabulary only: the Bedrock identifier never
    /// resolves as a Java alias and the Java name never
    /// resolves as a Bedrock identifier, while the
    /// either-vocabulary resolver answers both, bare and
    /// `minecraft:`-prefixed. The legacy second alias
    /// `redwood_taiga` (32) is not a 27th pair: the
    /// canonical Java side of 32 is
    /// `old_growth_pine_taiga`.
    #[test]
    fn definition_renamed_26_ids_exact_java_bedrock_pairs() {
        const RENAMED: [(i32, &str, &str); 26] = [
            (3, "extreme_hills", "windswept_hills"),
            (6, "swampland", "swamp"),
            (8, "hell", "nether_wastes"),
            (12, "ice_plains", "snowy_plains"),
            (13, "ice_mountains", "snowy_mountains"),
            (14, "mushroom_island", "mushroom_fields"),
            (15, "mushroom_island_shore", "mushroom_field_shore"),
            (23, "jungle_edge", "sparse_jungle"),
            (25, "stone_beach", "stony_shore"),
            (26, "cold_beach", "snowy_beach"),
            (29, "roofed_forest", "dark_forest"),
            (30, "cold_taiga", "snowy_taiga"),
            (31, "cold_taiga_hills", "snowy_taiga_hills"),
            (32, "mega_taiga", "old_growth_pine_taiga"),
            (33, "mega_taiga_hills", "old_growth_pine_hills"),
            (34, "extreme_hills_plus_trees", "windswept_forest"),
            (37, "mesa", "badlands"),
            (38, "mesa_plateau_stone", "wooded_badlands"),
            (39, "mesa_plateau", "badlands_plateau"),
            (131, "extreme_hills_mutated", "windswept_gravelly_hills"),
            (140, "ice_plains_spikes", "ice_spikes"),
            (155, "birch_forest_mutated", "old_growth_birch_forest"),
            (160, "redwood_taiga_mutated", "old_growth_spruce_taiga"),
            (163, "savanna_mutated", "windswept_savanna"),
            (165, "mesa_bryce", "eroded_badlands"),
            (178, "soulsand_valley", "soul_sand_valley"),
        ];
        // The renamed subset derived from the owner
        // tables is exactly the literal list, in order:
        // no more, no fewer, no pair altered.
        let derived: Vec<(i32, &str, &str)> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .filter_map(|(id, bedrock)| {
                    let java = surface_biome_name(*id)?;
                    (java != *bedrock).then_some((*id, *bedrock, java))
                })
                .collect();
        assert_eq!(derived, RENAMED.to_vec(), "renamed 26 pairs drifted");
        // Ids strictly increase; ids and both name sides
        // are pairwise unique, and every pair really is
        // a rename (the two sides differ).
        assert!(RENAMED.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (pick, label) in [
            (0usize, "id"),
            (1usize, "Bedrock identifier"),
            (2usize, "Java name"),
        ] {
            let mut seen = std::collections::BTreeSet::new();
            for row in RENAMED {
                let key = match pick {
                    0 => row.0.to_string(),
                    1 => row.1.to_string(),
                    _ => row.2.to_string(),
                };
                assert!(seen.insert(key), "duplicate {label} in RENAMED");
            }
        }
        for (id, bedrock, java) in RENAMED {
            assert_ne!(bedrock, java, "id {id} is not renamed");
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                Some(bedrock),
                "id {id} Bedrock side"
            );
            assert_eq!(surface_biome_name(id), Some(java), "id {id} Java side");
            // Each side resolves only in its own
            // vocabulary; the either-vocabulary resolver
            // answers both, bare and prefixed.
            assert_eq!(biome_params::bedrock_definition_id(bedrock), Some(id));
            assert_eq!(biome_params::bedrock_definition_id(java), None, "{java}");
            assert_eq!(biome_params::java_alias_bedrock_id(java), Some(id));
            assert_eq!(
                biome_params::java_alias_bedrock_id(bedrock),
                None,
                "{bedrock}"
            );
            for name in [bedrock, java] {
                assert_eq!(
                    biome_params::bedrock_biome_id_for_name(name),
                    Some(id),
                    "{name}"
                );
                assert_eq!(
                    biome_params::bedrock_biome_id_for_name(
                        &format!("minecraft:{name}")
                    ),
                    Some(id),
                    "minecraft:{name}"
                );
            }
        }
        // Legacy `redwood_taiga` stays a name-only alias
        // for 32, never the canonical pair side.
        assert!(
            RENAMED
                .iter()
                .all(|(_, bedrock, java)| *bedrock != "redwood_taiga"
                    && *java != "redwood_taiga"),
            "legacy redwood_taiga must not be a renamed pair"
        );
        assert_eq!(surface_biome_name(32), Some("old_growth_pine_taiga"));
        assert_eq!(
            biome_params::java_alias_bedrock_id("redwood_taiga"),
            Some(32)
        );
    }

    /// Windswept-family census over all 87 emitted Java
    /// names: exactly four ids answer a `windswept_*`
    /// name -- 3, 34, 131 and 163, by literal -- and
    /// exactly two answer an `extreme_hills*` name, 20
    /// (`extreme_hills_edge`, no Java alias) and the
    /// mutated 162. In particular 131 alone answers
    /// `windswept_gravelly_hills` and 20 never joins the
    /// windswept family, so a material rule naming any
    /// windswept biome can never match an edge column
    /// (or vice versa) through this lookup.
    #[test]
    fn surface_windswept_family_exact_20_edge_not_windswept() {
        let emitted: Vec<(i32, &str)> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .map(|(id, _)| {
                    (*id, surface_biome_name(*id).unwrap())
                })
                .collect();
        assert_eq!(emitted.len(), 87, "87 definition ids");
        let windswept: Vec<(i32, &str)> = emitted
            .iter()
            .copied()
            .filter(|(_, name)| name.starts_with("windswept_"))
            .collect();
        assert_eq!(
            windswept,
            vec![
                (3, "windswept_hills"),
                (34, "windswept_forest"),
                (131, "windswept_gravelly_hills"),
                (163, "windswept_savanna"),
            ],
            "windswept family over the 87 drifted"
        );
        let extreme: Vec<(i32, &str)> = emitted
            .iter()
            .copied()
            .filter(|(_, name)| name.starts_with("extreme_hills"))
            .collect();
        assert_eq!(
            extreme,
            vec![
                (20, "extreme_hills_edge"),
                (162, "extreme_hills_plus_trees_mutated"),
            ],
            "extreme_hills family over the 87 drifted"
        );
        assert_eq!(surface_biome_name(20), Some("extreme_hills_edge"));
        assert_eq!(
            surface_biome_name(131),
            Some("windswept_gravelly_hills")
        );
        assert!(
            windswept.iter().all(|(id, _)| *id != 20),
            "20 edge must never answer a windswept name"
        );
        assert!(
            extreme.iter().all(|(id, _)| *id != 131),
            "131 must never answer an extreme_hills name"
        );
    }
}

// Preset-blocker audit cluster — `#[cfg(test)]` / NOT
// LIVE (module header): every item from here to
// `overworld_preset_blocker_audit` (provenance, claims,
// evidence, predicates, compile-time pins, audit
// snapshot) has zero production callers in `src`+`crates`
// and is absent from the production build; the pins run
// in the test build only. No `dead_code` allowance: in
// the test build every item is exercised by this file's
// tests. Promoting any of it requires removing the cfg
// in the same change as a real production caller, and a
// real preset landing must still satisfy the coupling
// the pins enforce (provenance + offsets + evidence
// together).
//
/// Where [`BedrockBiomeSource::overworld`]'s point list came
/// from — the single source of truth for the preset claim
/// below (pass6 contract). `#[cfg(test)]` / NOT LIVE
/// (module header): zero production callers, pinned by
/// this file's tests only. The claim follows provenance, never
/// data shape: a list that merely *looks* preset-like (nonzero
/// offsets, plausible spans) does not flip it, and flipping it
/// requires naming a lawful in-repo preset source here plus a
/// test proving point-for-point transcription.
#[cfg(all(test, feature = "g1-tests"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverworldPresetProvenance {
    /// Our generated `biome_params::overworld_points()`
    /// (published bands/category tables, every offset the
    /// unverified `BUILDER_OFFSET = 0.0`). Vendored Horizon
    /// ships no preset builder/table to adopt (module docs),
    /// so this is the current — and blocked — state.
    GeneratedLocalPoints,
    /// A lawful transcription of vanilla's built-in overworld
    /// preset, point-for-point including offsets. Not current;
    /// selecting this variant without that source and its
    /// transcription test is a false claim, and the tests
    /// below pin the current variant so it cannot drift in
    /// silently.
    TranscribedVanillaPreset,
}

/// Current provenance of the overworld point list. Pinned to
/// [`OverworldPresetProvenance::GeneratedLocalPoints`] by test
/// together with the all-zero offset range actually searched.
#[cfg(all(test, feature = "g1-tests"))]
const OVERWORLD_PRESET_PROVENANCE: OverworldPresetProvenance =
    OverworldPresetProvenance::GeneratedLocalPoints;

/// Whether [`BedrockBiomeSource::overworld`]'s point list is a
/// transcription of vanilla's built-in overworld preset. It is
/// NOT (see [`OVERWORLD_PRESET_PROVENANCE`]). Derived from the
/// provenance, not a free-standing flag, so nobody can
/// mistake adopting Horizon's search mechanics — or a
/// future list with nonzero offsets — for adopting vanilla
/// preset data.
#[cfg(all(test, feature = "g1-tests"))]
const VANILLA_PRESET_TRANSCRIBED: bool = matches!(
    OVERWORLD_PRESET_PROVENANCE,
    OverworldPresetProvenance::TranscribedVanillaPreset
);

/// Whether the overworld points' offsets were transcribed from
/// vanilla's preset list. They were not: every offset is the
/// unverified local `BUILDER_OFFSET = 0.0` (not a claim that
/// vanilla's offsets are all zero). Private mirror of the
/// `biome_params` value (itself re-exported from
/// `live48::biome_source`, the chain's origin) so this lane and
/// the point-list owner cannot drift apart; pinned `false`,
/// with the all-zero overworld offset range, by test below.
#[cfg(all(test, feature = "g1-tests"))]
const VANILLA_OFFSETS_TRANSCRIBED: bool =
    biome_params::VANILLA_OFFSETS_TRANSCRIBED;

/// Citation of the lawful source the overworld offsets were
/// transcribed from, once they are. `None` today: every
/// offset is the unverified local `BUILDER_OFFSET = 0.0`
/// (see [`VANILLA_OFFSETS_TRANSCRIBED`]), so there is
/// nothing lawful to cite and nothing transcribed. This is
/// the offset-side pin in this file, mirroring
/// `biome_params`' (private) pin at the point-list owner:
/// flipping [`VANILLA_OFFSETS_TRANSCRIBED`] (at its
/// `live48::biome_source` origin, through `biome_params`)
/// while this stays `None` breaks compilation via
/// [`offset_claim_has_transcription_evidence`] below,
/// independently of the current-state pin further down —
/// a real offsets landing must cite its lawful source
/// here (and in `biome_params`) in the same change that
/// flips the claim and lands the transcribed values.
#[cfg(all(test, feature = "g1-tests"))]
const OFFSET_TRANSCRIPTION_EVIDENCE: Option<&str> = None;

/// Whether an offset claim carries its required support:
/// a `true` claim requires a non-blank citation in
/// [`OFFSET_TRANSCRIPTION_EVIDENCE`] — `None` (or a blank
/// citation) blocks flipping
/// [`VANILLA_OFFSETS_TRANSCRIBED`] to `true`; a `false`
/// claim requires no citation, so evidence cannot be
/// parked here ahead of the flip it would justify.
/// Presence only, never correctness — correctness is the
/// point-for-point transcription test a real landing must
/// add, exactly as with the preset-evidence pin below.
/// `const fn` so the compile-time pins judge by one
/// definition.
#[cfg(all(test, feature = "g1-tests"))]
const fn offset_claim_has_transcription_evidence(
    offsets_transcribed: bool,
    evidence: Option<&str>,
) -> bool {
    if !offsets_transcribed {
        return matches!(evidence, None);
    }
    match evidence {
        Some(citation) => {
            let bytes = citation.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if !matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
                    return true;
                }
                i += 1;
            }
            false
        }
        None => false,
    }
}

// Offset-evidence coupling, compile time: the current
// `false` claim with `None` evidence is the only honest
// state today, and `None`/blank evidence blocks a `true`
// claim outright — flipping the origin flag without
// citing a lawful source here does not compile, even if
// the current-state pin below is updated. Synthetic
// citations pin the truth table only; none of them is
// vanilla evidence.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_has_transcription_evidence(
    VANILLA_OFFSETS_TRANSCRIBED,
    OFFSET_TRANSCRIPTION_EVIDENCE
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_has_transcription_evidence(true, None));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_has_transcription_evidence(true, Some("")));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_has_transcription_evidence(
    true,
    Some(" \t")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_has_transcription_evidence(
    true,
    Some("cited-source")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_has_transcription_evidence(false, None));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_has_transcription_evidence(
    false,
    Some("cited-source")
));

/// Citation of the lawful source the overworld preset was
/// transcribed from, once it is. `None` today: no vanilla
/// preset list exists in-repo (module docs), so there is
/// nothing lawful to cite and nothing transcribed. This is
/// the preset-side counterpart of `biome_params`'
/// (private) offset-evidence pin: that pin guards the
/// offsets claim at the point-list owner, this one guards
/// the preset claim here, and the preset => offsets
/// coupling below means the preset cannot flip without
/// the offsets — a preset landing must cite its source here
/// *and* flip the offsets claim with its own cited source
/// in `biome_params`, in the same change.
#[cfg(all(test, feature = "g1-tests"))]
const PRESET_TRANSCRIPTION_EVIDENCE: Option<&str> = None;

/// Whether a preset-transcribed claim carries its required
/// support: a `true` claim requires the offsets claim
/// (preset transcription includes its offsets) plus a
/// non-blank citation in [`PRESET_TRANSCRIPTION_EVIDENCE`];
/// a `false` claim requires no citation, so evidence
/// cannot be parked here ahead of the flip it would
/// justify (offsets alone may still flip first: `false`
/// preset over `true` offsets with no citation is the
/// honest intermediate state). Presence only, never
/// correctness — correctness is the point-for-point
/// transcription test a real landing must add, exactly as
/// with the `biome_params` offset-evidence pin this
/// mirrors. `const fn` so the compile-time pins below and
/// the test beside the audit judge by one definition.
#[cfg(all(test, feature = "g1-tests"))]
const fn preset_claim_has_offset_evidence(
    preset_transcribed: bool,
    offsets_transcribed: bool,
    evidence: Option<&str>,
) -> bool {
    if !preset_transcribed {
        return matches!(evidence, None);
    }
    if !offsets_transcribed {
        return false;
    }
    match evidence {
        Some(citation) => {
            let bytes = citation.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if !matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
                    return true;
                }
                i += 1;
            }
            false
        }
        None => false,
    }
}

/// Whether an offset claim is consistent with the offsets
/// actually searched (quantized range + nonzero count read
/// back from the constructed Horizon index). The coupling
/// this enforces, in both directions:
///
/// * `offsets_transcribed == false` permits only the
///   unverified all-zero placeholder: any nonzero searched
///   offset under a `false` claim is either invented data
///   hiding under the unverified label or a transcription
///   that forgot to flip the claim — either way it must not
///   pass as honest. (This is the direction a bare
///   `preset => offsets` implication cannot see: nonzero
///   offsets can appear in the generated list without the
///   preset claim ever moving.)
/// * The count and the range must agree with each other
///   whatever the claim: `nonzero == 0` iff the range is
///   exactly `(0, 0)`, and an empty/inverted range vouches
///   for nothing. A flipped `true` claim therefore cannot
///   paper over an inconsistent audit either. In
///   particular one nonzero offset can only produce a
///   singleton range or a range with `0` as one endpoint
///   (the remaining offsets being zero): a range
///   straddling `0` (`lo < 0 < hi`), or lying wholly on
///   one side with distinct endpoints, needs at least two
///   distinct nonzero offsets, so reporting it with
///   `nonzero == 1` is a count/range pair no searched
///   index could have produced.
///
/// `true` with consistent nonzero offsets returns `true`
/// only in the weak sense "no contradiction": this predicate
/// proves nothing about transcription (no vanilla offset
/// list exists in-repo to check against, and none is
/// invented here) — provenance plus a point-for-point
/// transcription test remain the evidence. Likewise `true`
/// over all-zero offsets is not rejected here, since a
/// transcribed list could in principle be all-zero; the
/// blocker pin below is what forbids that combination
/// today. `const fn` so the truth table is pinned at
/// compile time below and the same predicate judges the
/// runtime audit — one definition, no drift between the
/// compile-time and runtime halves.
#[cfg(all(test, feature = "g1-tests"))]
const fn offset_claim_matches_searched_offsets(
    offsets_transcribed: bool,
    nonzero_offset_count: usize,
    offset_range_quantized: Option<(i64, i64)>,
) -> bool {
    match offset_range_quantized {
        Some((lo, hi)) => {
            lo <= hi
                && (nonzero_offset_count == 0) == (lo == 0 && hi == 0)
                && (offsets_transcribed || nonzero_offset_count == 0)
                // One nonzero offset cannot span two distinct
                // nonzero values (see docs above).
                && (nonzero_offset_count != 1
                    || lo == hi
                    || lo == 0
                    || hi == 0)
        }
        None => false,
    }
}

// Preset transcription includes its offsets: the preset claim
// may never be true while the offset claim is false. Checked
// at compile time so the two halves of the blocker cannot be
// flipped independently.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!VANILLA_PRESET_TRANSCRIBED || VANILLA_OFFSETS_TRANSCRIBED);

// Provenance/claim coupling, compile time: the preset claim
// is exactly "provenance is the transcribed variant", never
// a free-standing flag. If the derivation above is ever
// replaced by a literal, or the provenance flips without
// the claim following, this breaks compilation instead of
// letting the two halves of the blocker disagree silently
// (the runtime snapshot judges the same coupling in
// `PresetBlockerAudit::offset_honesty_holds`).
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(
    VANILLA_PRESET_TRANSCRIBED
        == matches!(
            OVERWORLD_PRESET_PROVENANCE,
            OverworldPresetProvenance::TranscribedVanillaPreset
        )
);
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(
    !matches!(
        OVERWORLD_PRESET_PROVENANCE,
        OverworldPresetProvenance::GeneratedLocalPoints
    ) || !VANILLA_PRESET_TRANSCRIBED
);

// Evidence coupling, compile time, mirroring the
// `biome_params` offset-evidence pin: flipping the
// provenance above to `TranscribedVanillaPreset` without
// the offsets claim and a cited source here does not
// compile, and the offsets claim itself cannot flip
// without its own citation there — so a preset flip
// requires offsets + evidence on both sides in the same
// change. Synthetic citations below pin the truth table
// only; none of them is vanilla evidence.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(preset_claim_has_offset_evidence(
    VANILLA_PRESET_TRANSCRIBED,
    VANILLA_OFFSETS_TRANSCRIBED,
    PRESET_TRANSCRIPTION_EVIDENCE
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(true, true, None));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(true, true, Some("")));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    true,
    true,
    Some(" \t")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    true,
    false,
    Some("cited-source")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(preset_claim_has_offset_evidence(
    true,
    true,
    Some("cited-source")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(preset_claim_has_offset_evidence(false, false, None));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(preset_claim_has_offset_evidence(false, true, None));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    false,
    false,
    Some("cited-source")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    false,
    true,
    Some("cited-source")
));

// Current-state pin, also compile time: generated provenance
// with both claims false and no evidence cited. Flipping the
// origin flag in `live48::biome_source` (which
// `VANILLA_OFFSETS_TRANSCRIBED` mirrors through
// `biome_params`), the provenance here, or parking a
// citation in `PRESET_TRANSCRIPTION_EVIDENCE` alone now
// breaks compilation instead of silently relabelling the
// same generated, all-zero list; a real preset landing must
// update this pin deliberately, in the same change that
// flips the offsets claim with its cited source and
// transcribed values in `biome_params`, cites the lawful
// preset source here, and adds the point-for-point
// transcription test.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(
    matches!(
        OVERWORLD_PRESET_PROVENANCE,
        OverworldPresetProvenance::GeneratedLocalPoints
    ) && !VANILLA_PRESET_TRANSCRIBED
        && !VANILLA_OFFSETS_TRANSCRIBED
        && matches!(OFFSET_TRANSCRIPTION_EVIDENCE, None)
        && matches!(PRESET_TRANSCRIPTION_EVIDENCE, None)
);

// Truth table of the offset coupling, pinned at compile time
// with the current `false` claim: all-zero searched offsets
// are the only honest state under it; a nonzero offset (of
// either sign), or a count/range pair that disagrees with
// itself, is not — and a `true` claim does not rescue an
// inconsistent count/range pair. Synthetic counts/ranges
// only; no preset data is asserted or invented here. The
// runtime half — that the overworld index really is the
// all-zero row — is `overworld_preset_blocker_audit` below,
// judged by this same predicate.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(
    VANILLA_OFFSETS_TRANSCRIBED,
    0,
    Some((0, 0))
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(false, 1, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(false, 1, Some((-1, 0))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(false, 0, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 1, Some((0, 0))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 0, None));
// One nonzero offset cannot produce a range spanning two
// distinct nonzero values, under either claim; two can, and
// the one-nonzero shapes that are producible (singleton, or
// zero at one endpoint) stay admitted under a `true` claim.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 1, Some((-1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 1, Some((1, 2))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 1, Some((-2, -1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(true, 2, Some((-1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(true, 1, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(true, 1, Some((-1, 0))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(true, 1, Some((1, 1))));
// Inverted ranges vouch for nothing under this predicate
// alone (the audit predicate's inverted pin cannot vouch
// for this clause): with two nonzero offsets and a `true`
// claim every other clause passes, so only `lo <= hi`
// rejects these. Likewise the `false`-claim pins above use
// a single nonzero offset; several nonzero offsets under a
// `false` claim are equally dishonest, while a zero
// endpoint with two nonzero offsets (e.g. searched offsets
// 0, 1, 1) is a producible shape a `true` claim admits.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 2, Some((1, -1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(true, 2, Some((2, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_matches_searched_offsets(false, 2, Some((-1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(true, 2, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_matches_searched_offsets(true, 2, Some((-1, 0))));

/// Whether `point_count` can physically produce the reported
/// nonzero count and quantized offset range. The claim
/// predicate above has no point count, so without this an
/// audit could vouch for impossible snapshots: more nonzero
/// offsets than points, a range from an empty index, a
/// zero-to-nonzero range from a single point (that range
/// needs at least one zero and one nonzero point), or a
/// range excluding zero while some point is counted zero
/// (every searched offset lies inside the range, so then
/// all points are nonzero). Distinct endpoints likewise
/// need at least two points, and a range straddling zero
/// needs at least two nonzero offsets. Symmetrically, a
/// zero nonzero count means every searched offset is zero,
/// so the only producible range is exactly `(0, 0)` — a
/// zero-endpoint range like `(0, 1)` under `nonzero == 0`
/// is impossible even though a zero point exists.
#[cfg(all(test, feature = "g1-tests"))]
const fn audit_counts_producible(
    point_count: usize,
    nonzero_offset_count: usize,
    offset_range_quantized: Option<(i64, i64)>,
) -> bool {
    match offset_range_quantized {
        Some((lo, hi)) => {
            point_count > 0
                && nonzero_offset_count <= point_count
                && lo <= hi
                && (lo == hi || point_count >= 2)
                && ((lo != 0 || hi != 0) || nonzero_offset_count == 0)
                // No nonzero offsets: range is exactly (0, 0).
                && (nonzero_offset_count != 0 || (lo == 0 && hi == 0))
                // Range excludes zero: every point is nonzero.
                && ((lo <= 0 && hi >= 0)
                    || nonzero_offset_count == point_count)
                // Zero at one endpoint of a distinct-endpoint
                // range: a zero point exists alongside the
                // nonzero one(s).
                && (((lo != 0 && hi != 0) || lo == hi)
                    || nonzero_offset_count < point_count)
                // Straddling zero needs a nonzero offset on
                // each side.
                && ((lo >= 0 || hi <= 0) || nonzero_offset_count >= 2)
        }
        None => false,
    }
}

#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(2, 1, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(1, 1, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(0, 0, Some((0, 0))));
// Shapes the pins above do not reach: no range at all and an
// inverted range vouch for nothing; a zero endpoint with
// every point nonzero is impossible (the zero endpoint would
// need a zero point), as is a zero-excluding range while a
// zero point exists; but an all-nonzero list may straddle
// zero (endpoints attained on both sides, no point at zero),
// and a single point produces exactly its singleton range.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 1, None));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 2, Some((2, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 2, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(3, 2, Some((1, 2))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(3, 3, Some((-1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(1, 0, Some((0, 0))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(1, 1, Some((5, 5))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 3, Some((1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 1, Some((1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(2, 2, Some((1, 2))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(1, 1, Some((1, 2))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 1, Some((-1, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(2, 2, Some((-1, 1))));
// Zero nonzero offsets produce only the exact (0, 0) range.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(audit_counts_producible(2, 0, Some((0, 0))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 0, Some((0, 1))));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!audit_counts_producible(2, 0, Some((-1, 0))));

/// Machine-readable snapshot of the preset blocker, so the
/// claim is never restated from memory (`#[cfg(test)]` /
/// NOT LIVE, module header — this file's tests only):
/// provenance + both derived claims + what the constructed
/// Horizon index actually searches (point count, quantized
/// offset range, nonzero-offset count).
#[cfg(all(test, feature = "g1-tests"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PresetBlockerAudit {
    provenance: OverworldPresetProvenance,
    preset_transcribed: bool,
    offsets_transcribed: bool,
    point_count: usize,
    offset_range_quantized: Option<(i64, i64)>,
    nonzero_offset_count: usize,
    /// Raw builder offsets all bitwise `+0.0` (`to_bits() == 0`):
    /// quantized `(0, 0)` alone cannot see `-0.0` or a sub-quantum
    /// offset, both of which quantize to 0.
    all_offsets_bitwise_zero: bool,
    preset_evidence: Option<&'static str>,
    offset_evidence: Option<&'static str>,
}

#[cfg(all(test, feature = "g1-tests"))]
impl PresetBlockerAudit {
    /// Whether this snapshot's offset claim is consistent
    /// with the offsets it reports searching, per
    /// [`offset_claim_matches_searched_offsets`] — in
    /// particular, a `false` claim over any nonzero searched
    /// offset is dishonest drift, never progress. The
    /// snapshot's counts must also be producible by its
    /// `point_count` ([`audit_counts_producible`]), so an
    /// impossible count/range pair cannot pass on the claim
    /// predicate alone. The two claims must also agree
    /// with each other: preset transcription includes its
    /// offsets (the compile-time coupling above), so a
    /// hand-built snapshot claiming the preset while
    /// denying its offsets is dishonest even over all-zero
    /// searched offsets, where the claim predicate alone
    /// sees nothing wrong. The preset claim must likewise
    /// agree with provenance, exactly as
    /// `VANILLA_PRESET_TRANSCRIBED` is derived from it:
    /// `TranscribedVanillaPreset` provenance denying preset
    /// transcription, or generated provenance claiming it,
    /// is a self-contradicting snapshot, not an honest one.
    /// Weaker than
    /// [`Self::blocker_holds`]: a consistent `true` claim
    /// over nonzero offsets passes here without proving
    /// transcription (see the predicate's docs).
    const fn offset_honesty_holds(&self) -> bool {
        self.preset_transcribed
            == matches!(
                self.provenance,
                OverworldPresetProvenance::TranscribedVanillaPreset
            )
            && (!self.preset_transcribed || self.offsets_transcribed)
            && preset_claim_has_offset_evidence(
                self.preset_transcribed,
                self.offsets_transcribed,
                self.preset_evidence,
            )
            && offset_claim_has_transcription_evidence(
                self.offsets_transcribed,
                self.offset_evidence,
            )
            // A `false` offset claim permits only bitwise +0.0 raw
            // offsets, not merely offsets quantizing to 0.
            && (self.offsets_transcribed || self.all_offsets_bitwise_zero)
            // Bitwise +0.0 raw offsets quantize to 0, so a
            // nonzero searched count contradicts them under
            // either claim. The converse does not hold: -0.0
            // or sub-quantum raw offsets are bitwise nonzero
            // yet quantize to 0, so they stay admitted here.
            && (!self.all_offsets_bitwise_zero
                || self.nonzero_offset_count == 0)
            && offset_claim_matches_searched_offsets(
                self.offsets_transcribed,
                self.nonzero_offset_count,
                self.offset_range_quantized,
            )
            && audit_counts_producible(
                self.point_count,
                self.nonzero_offset_count,
                self.offset_range_quantized,
            )
    }

    /// Whether the blocker still holds exactly as documented:
    /// generated local points, neither claim transcribed, and
    /// every searched offset quantized 0. A real preset landing
    /// must make this `false` by changing provenance, claims
    /// and data together — any partial change (e.g. nonzero
    /// offsets under generated provenance, or a flipped claim
    /// over all-zero data) also reads `false` here and fails
    /// the pinning test, instead of passing as progress.
    const fn blocker_holds(&self) -> bool {
        // `!offsets_transcribed` plus `offset_honesty_holds`
        // together force the searched offsets all-zero (the
        // compile-time truth table above); stating the range
        // and count again here would be a second, driftable
        // copy of that coupling.
        matches!(
            self.provenance,
            OverworldPresetProvenance::GeneratedLocalPoints
        ) && !self.preset_transcribed
            && !self.offsets_transcribed
            && self.all_offsets_bitwise_zero
            && matches!(self.preset_evidence, None)
            && matches!(self.offset_evidence, None)
            && self.point_count > 0
            && self.offset_honesty_holds()
    }
}

// Preset coupling, pinned at compile time on whole
// snapshots (the runtime tests below judge the same
// couplings; these const asserts make a drifted coupling
// fail the test build itself, not just a test run).
// Synthetic citations only; none is vanilla evidence.
// Admitted states: the current blocker, a fully
// transcribed preset (honest, no longer the blocker),
// offsets transcribed ahead of the preset, and
// sub-quantum raw offsets under a cited offsets claim.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = {
    let blocker = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: false,
        offsets_transcribed: false,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: true,
        preset_evidence: None,
        offset_evidence: None,
    };
    assert!(blocker.offset_honesty_holds());
    assert!(blocker.blocker_holds());
    let transcribed = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::TranscribedVanillaPreset,
        preset_transcribed: true,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 2500)),
        nonzero_offset_count: 1,
        all_offsets_bitwise_zero: false,
        preset_evidence: Some("cited-source"),
        offset_evidence: Some("cited-source"),
    };
    assert!(transcribed.offset_honesty_holds());
    assert!(!transcribed.blocker_holds());
    let offsets_only = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: false,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 1)),
        nonzero_offset_count: 1,
        all_offsets_bitwise_zero: false,
        preset_evidence: None,
        offset_evidence: Some("cited-source"),
    };
    assert!(offsets_only.offset_honesty_holds());
    assert!(!offsets_only.blocker_holds());
    let subquantum = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: false,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: false,
        preset_evidence: None,
        offset_evidence: Some("cited-source"),
    };
    assert!(subquantum.offset_honesty_holds());
    assert!(!subquantum.blocker_holds());
};
// Rejected couplings: each snapshot below breaks exactly
// the coupling named, so no clause can be deleted or
// weakened without breaking compilation of the test
// build -- preset without its offsets, provenance/claim
// disagreement in either direction, a transcribed claim
// missing either citation, evidence parked under a
// `false` claim, raw offsets only quantizing to zero
// under the blocker, and bitwise-zero raw offsets
// coexisting with a nonzero searched count.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = {
    let preset_without_offsets = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::TranscribedVanillaPreset,
        preset_transcribed: true,
        offsets_transcribed: false,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: true,
        preset_evidence: Some("cited-source"),
        offset_evidence: None,
    };
    assert!(!preset_without_offsets.offset_honesty_holds());
    assert!(!preset_without_offsets.blocker_holds());
    let generated_claiming_preset = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: true,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 2500)),
        nonzero_offset_count: 1,
        all_offsets_bitwise_zero: false,
        preset_evidence: Some("cited-source"),
        offset_evidence: Some("cited-source"),
    };
    assert!(!generated_claiming_preset.offset_honesty_holds());
    assert!(!generated_claiming_preset.blocker_holds());
    let transcribed_denying_preset = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::TranscribedVanillaPreset,
        preset_transcribed: false,
        offsets_transcribed: false,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: true,
        preset_evidence: None,
        offset_evidence: None,
    };
    assert!(!transcribed_denying_preset.offset_honesty_holds());
    assert!(!transcribed_denying_preset.blocker_holds());
    let missing_preset_evidence = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::TranscribedVanillaPreset,
        preset_transcribed: true,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 2500)),
        nonzero_offset_count: 1,
        all_offsets_bitwise_zero: false,
        preset_evidence: None,
        offset_evidence: Some("cited-source"),
    };
    assert!(!missing_preset_evidence.offset_honesty_holds());
    let missing_offset_evidence = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::TranscribedVanillaPreset,
        preset_transcribed: true,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 2500)),
        nonzero_offset_count: 1,
        all_offsets_bitwise_zero: false,
        preset_evidence: Some("cited-source"),
        offset_evidence: None,
    };
    assert!(!missing_offset_evidence.offset_honesty_holds());
    let parked_preset_evidence = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: false,
        offsets_transcribed: false,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: true,
        preset_evidence: Some("cited-source"),
        offset_evidence: None,
    };
    assert!(!parked_preset_evidence.offset_honesty_holds());
    assert!(!parked_preset_evidence.blocker_holds());
    let parked_offset_evidence = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: false,
        offsets_transcribed: false,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: true,
        preset_evidence: None,
        offset_evidence: Some("cited-source"),
    };
    assert!(!parked_offset_evidence.offset_honesty_holds());
    assert!(!parked_offset_evidence.blocker_holds());
    let quantizing_only_zero = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::GeneratedLocalPoints,
        preset_transcribed: false,
        offsets_transcribed: false,
        point_count: 2,
        offset_range_quantized: Some((0, 0)),
        nonzero_offset_count: 0,
        all_offsets_bitwise_zero: false,
        preset_evidence: None,
        offset_evidence: None,
    };
    assert!(!quantizing_only_zero.offset_honesty_holds());
    assert!(!quantizing_only_zero.blocker_holds());
    let bitwise_zero_nonzero_searched = PresetBlockerAudit {
        provenance: OverworldPresetProvenance::TranscribedVanillaPreset,
        preset_transcribed: true,
        offsets_transcribed: true,
        point_count: 2,
        offset_range_quantized: Some((0, 1)),
        nonzero_offset_count: 1,
        all_offsets_bitwise_zero: true,
        preset_evidence: Some("cited-source"),
        offset_evidence: Some("cited-source"),
    };
    assert!(!bitwise_zero_nonzero_searched.offset_honesty_holds());
    assert!(!bitwise_zero_nonzero_searched.blocker_holds());
};
// Offset-honesty exhaustive pin: every snapshot in a
// finite domain spanning each field's honest and drifted
// shapes (2 provenances x preset/offsets flags x point
// counts 0..=3 x 8 range shapes incl. none/inverted x
// nonzero counts 0..=3 x bitwise flag x 4 evidence shapes
// per side = 32,768 snapshots) is judged here, at
// compile time. Exactly 43 are honest and exactly 3 are
// the blocker (the blocker fields with point count
// 1/2/3); the counts were derived independently of this
// predicate, so weakening or deleting a load-bearing
// clause -- provenance agreement, either evidence
// coupling, either bitwise clause, or producibility --
// changes the honest count and breaks the test build.
// (Preset=>offsets and the searched-offset match are
// defence-in-depth, already pinned directly above; they
// are implied by the remaining clauses over this domain.)
// The per-snapshot implications pin the guard's meaning,
// not just its size: blocker implies honest, and an
// honest snapshot denying the offsets claim is exactly
// the all-zero, citation-free state -- no nonzero offset,
// parked citation, or preset claim can hide under it.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = {
    let provenances = [
        OverworldPresetProvenance::GeneratedLocalPoints,
        OverworldPresetProvenance::TranscribedVanillaPreset,
    ];
    let ranges = [
        None,
        Some((0, 0)),
        Some((0, 1)),
        Some((-1, 0)),
        Some((-1, 1)),
        Some((1, 1)),
        Some((1, 2)),
        Some((2, 1)),
    ];
    let evidences = [None, Some(""), Some(" \t"), Some("cited-source")];
    let mut total = 0usize;
    let mut honest = 0usize;
    let mut blocker = 0usize;
    let mut pi = 0;
    while pi < 2 {
        let mut preset = 0;
        while preset < 2 {
            let mut offsets = 0;
            while offsets < 2 {
                let mut point_count = 0;
                while point_count < 4 {
                    let mut ri = 0;
                    while ri < 8 {
                        let mut nonzero = 0;
                        while nonzero < 4 {
                            let mut bitwise = 0;
                            while bitwise < 2 {
                                let mut pei = 0;
                                while pei < 4 {
                                    let mut oei = 0;
                                    while oei < 4 {
                                        let audit = PresetBlockerAudit {
                                            provenance: provenances[pi],
                                            preset_transcribed: preset == 1,
                                            offsets_transcribed: offsets == 1,
                                            point_count,
                                            offset_range_quantized: ranges[ri],
                                            nonzero_offset_count: nonzero,
                                            all_offsets_bitwise_zero: bitwise == 1,
                                            preset_evidence: evidences[pei],
                                            offset_evidence: evidences[oei],
                                        };
                                        total += 1;
                                        if audit.blocker_holds() {
                                            blocker += 1;
                                            assert!(audit.offset_honesty_holds());
                                        }
                                        if audit.offset_honesty_holds() {
                                            honest += 1;
                                            if !audit.offsets_transcribed {
                                                assert!(!audit.preset_transcribed);
                                                assert!(audit.nonzero_offset_count == 0);
                                                assert!(matches!(
                                                    audit.offset_range_quantized,
                                                    Some((0, 0))
                                                ));
                                                assert!(audit.all_offsets_bitwise_zero);
                                                assert!(audit.preset_evidence.is_none());
                                                assert!(audit.offset_evidence.is_none());
                                            }
                                            if audit.preset_transcribed {
                                                assert!(audit.offsets_transcribed);
                                                assert!(audit.preset_evidence.is_some());
                                                assert!(audit.offset_evidence.is_some());
                                            }
                                        }
                                        oei += 1;
                                    }
                                    pei += 1;
                                }
                                bitwise += 1;
                            }
                            nonzero += 1;
                        }
                        ri += 1;
                    }
                    point_count += 1;
                }
                offsets += 1;
            }
            preset += 1;
        }
        pi += 1;
    }
    assert!(total == 32_768);
    assert!(honest == 43);
    assert!(blocker == 3);
};
// Preset-blocker coupling partition, compile time
// (`preset_blocker_coupling_partition`): over the same
// finite domain as the exhaustive pin above, honest
// snapshots fall in exactly three claim shapes -- the
// blocker (generated provenance, neither claim), offsets
// transcribed ahead of the preset (generated, offsets
// only), and a fully transcribed preset (transcribed
// provenance, both claims) -- 3 + 20 + 20 = 43, counts
// derived independently of the predicate. The other five
// provenance/preset/offsets combinations contribute
// zero: preset-without-offsets and provenance/claim
// disagreement have no honest snapshot at any point
// count, range, nonzero count, bitwise flag, or evidence
// shape. Per snapshot, the blocker is exactly the honest
// state denying the offsets claim, so no honest snapshot
// can sit beside the blocker sharing its claims and no
// blocker snapshot is dishonest; the offsets-only shape
// carries offset evidence alone, the transcribed shape
// both citations, the blocker neither.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = {
    let provenances = [
        OverworldPresetProvenance::GeneratedLocalPoints,
        OverworldPresetProvenance::TranscribedVanillaPreset,
    ];
    let ranges = [
        None,
        Some((0, 0)),
        Some((0, 1)),
        Some((-1, 0)),
        Some((-1, 1)),
        Some((1, 1)),
        Some((1, 2)),
        Some((2, 1)),
    ];
    let evidences = [None, Some(""), Some(" \t"), Some("cited-source")];
    let mut generated_no_claim = 0usize;
    let mut generated_offsets_only = 0usize;
    let mut transcribed_both = 0usize;
    let mut other_honest = 0usize;
    let mut pi = 0;
    while pi < 2 {
        let mut preset = 0;
        while preset < 2 {
            let mut offsets = 0;
            while offsets < 2 {
                let mut point_count = 0;
                while point_count < 4 {
                    let mut ri = 0;
                    while ri < 8 {
                        let mut nonzero = 0;
                        while nonzero < 4 {
                            let mut bitwise = 0;
                            while bitwise < 2 {
                                let mut pei = 0;
                                while pei < 4 {
                                    let mut oei = 0;
                                    while oei < 4 {
                                        let audit = PresetBlockerAudit {
                                            provenance: provenances[pi],
                                            preset_transcribed: preset == 1,
                                            offsets_transcribed: offsets == 1,
                                            point_count,
                                            offset_range_quantized: ranges[ri],
                                            nonzero_offset_count: nonzero,
                                            all_offsets_bitwise_zero: bitwise == 1,
                                            preset_evidence: evidences[pei],
                                            offset_evidence: evidences[oei],
                                        };
                                        assert!(
                                            audit.blocker_holds()
                                                == (audit.offset_honesty_holds()
                                                    && !audit.offsets_transcribed)
                                        );
                                        if audit.offset_honesty_holds() {
                                            if pi == 0 && preset == 0 && offsets == 0 {
                                                generated_no_claim += 1;
                                                assert!(audit.blocker_holds());
                                                assert!(audit.preset_evidence.is_none());
                                                assert!(audit.offset_evidence.is_none());
                                            } else if pi == 0
                                                && preset == 0
                                                && offsets == 1
                                            {
                                                generated_offsets_only += 1;
                                                assert!(!audit.blocker_holds());
                                                assert!(audit.preset_evidence.is_none());
                                                assert!(audit.offset_evidence.is_some());
                                            } else if pi == 1
                                                && preset == 1
                                                && offsets == 1
                                            {
                                                transcribed_both += 1;
                                                assert!(!audit.blocker_holds());
                                                assert!(audit.preset_evidence.is_some());
                                                assert!(audit.offset_evidence.is_some());
                                            } else {
                                                other_honest += 1;
                                            }
                                        }
                                        oei += 1;
                                    }
                                    pei += 1;
                                }
                                bitwise += 1;
                            }
                            nonzero += 1;
                        }
                        ri += 1;
                    }
                    point_count += 1;
                }
                offsets += 1;
            }
            preset += 1;
        }
        pi += 1;
    }
    assert!(generated_no_claim == 3);
    assert!(generated_offsets_only == 20);
    assert!(transcribed_both == 20);
    assert!(other_honest == 0);
};
// Evidence truth-table rows the pins above do not reach:
// blank evidence parked under a `false` claim is still
// parked (empty and every whitespace byte, either side),
// a newline/CR-only citation does not support a `true`
// preset claim, and a citation with leading whitespace
// before real text does support a `true` offsets claim.
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_has_transcription_evidence(
    false,
    Some("")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!offset_claim_has_transcription_evidence(
    false,
    Some(" \t\n\r")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    false,
    false,
    Some("")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    false,
    true,
    Some(" \n")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(!preset_claim_has_offset_evidence(
    true,
    true,
    Some("\n\r")
));
#[cfg(all(test, feature = "g1-tests"))]
const _: () = assert!(offset_claim_has_transcription_evidence(
    true,
    Some("\n cited-source")
));

/// Audit the shared overworld source against the preset
/// blocker contract above. `#[cfg(test)]` / NOT LIVE
/// (module header): zero production callers, tests only.
#[cfg(all(test, feature = "g1-tests"))]
fn overworld_preset_blocker_audit() -> PresetBlockerAudit {
    let source = BedrockBiomeSource::overworld();
    PresetBlockerAudit {
        provenance: OVERWORLD_PRESET_PROVENANCE,
        preset_transcribed: VANILLA_PRESET_TRANSCRIBED,
        offsets_transcribed: VANILLA_OFFSETS_TRANSCRIBED,
        point_count: source.point_count(),
        offset_range_quantized: source.offset_range_quantized(),
        nonzero_offset_count: source.nonzero_offset_count(),
        all_offsets_bitwise_zero: biome_params::overworld_points()
            .iter()
            .all(|point| point.offset.to_bits() == 0),
        preset_evidence: PRESET_TRANSCRIPTION_EVIDENCE,
        offset_evidence: OFFSET_TRANSCRIPTION_EVIDENCE,
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod preset_blocker_audit_tests {
    use super::*;

    fn snapshot(
        provenance: OverworldPresetProvenance,
        preset_transcribed: bool,
        offsets_transcribed: bool,
        range: Option<(i64, i64)>,
        nonzero_offset_count: usize,
    ) -> PresetBlockerAudit {
        PresetBlockerAudit {
            provenance,
            preset_transcribed,
            offsets_transcribed,
            point_count: 2,
            offset_range_quantized: range,
            nonzero_offset_count,
            all_offsets_bitwise_zero: nonzero_offset_count == 0,
            preset_evidence: preset_transcribed.then_some("cited-source"),
            offset_evidence: offsets_transcribed.then_some("cited-source"),
        }
    }

    #[test]
    fn preset_claim_must_agree_with_provenance() {
        use OverworldPresetProvenance::{GeneratedLocalPoints, TranscribedVanillaPreset};
        // Each mismatch below passes every other clause
        // (claim predicate + producible counts), so only the
        // provenance/claim agreement can reject it.
        for dishonest in [
            // Transcribed provenance, both claims denied,
            // all-zero offsets.
            snapshot(TranscribedVanillaPreset, false, false, Some((0, 0)), 0),
            // Generated provenance claiming the preset (and
            // its offsets) over consistent nonzero offsets.
            snapshot(GeneratedLocalPoints, true, true, Some((0, 2500)), 1),
        ] {
            assert!(!dishonest.offset_honesty_holds(), "{dishonest:?}");
            assert!(!dishonest.blocker_holds(), "{dishonest:?}");
        }
        // Matching pairs stay admitted by honesty: the
        // current generated/all-zero blocker state, and a
        // transcribed claim over nonzero offsets (honest,
        // but by definition no longer the blocker state).
        let blocker = snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0);
        assert!(blocker.offset_honesty_holds() && blocker.blocker_holds());
        let transcribed = snapshot(TranscribedVanillaPreset, true, true, Some((0, 2500)), 1);
        assert!(transcribed.offset_honesty_holds());
        assert!(!transcribed.blocker_holds());
    }

    #[test]
    fn preset_flip_requires_offsets_and_evidence() {
        // Runtime half of the compile-time evidence pins
        // above, mirroring the `biome_params`
        // offset-evidence guard: the current state is
        // preset `false`, offsets `false`, no citation.
        // Synthetic citations only, NOT vanilla data.
        assert!(!VANILLA_PRESET_TRANSCRIBED);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert_eq!(PRESET_TRANSCRIPTION_EVIDENCE, None);
        assert_eq!(OFFSET_TRANSCRIPTION_EVIDENCE, None);
        assert!(offset_claim_has_transcription_evidence(
            VANILLA_OFFSETS_TRANSCRIBED,
            OFFSET_TRANSCRIPTION_EVIDENCE
        ));
        assert!(preset_claim_has_offset_evidence(
            VANILLA_PRESET_TRANSCRIBED,
            VANILLA_OFFSETS_TRANSCRIBED,
            PRESET_TRANSCRIPTION_EVIDENCE
        ));
        // A preset flip needs both halves: offsets alone,
        // evidence alone, and a blank citation all fail.
        assert!(!preset_claim_has_offset_evidence(true, true, None));
        assert!(!preset_claim_has_offset_evidence(true, true, Some("")));
        assert!(!preset_claim_has_offset_evidence(
            true,
            true,
            Some(" \t")
        ));
        assert!(!preset_claim_has_offset_evidence(
            true,
            false,
            Some("cited-source")
        ));
        assert!(preset_claim_has_offset_evidence(
            true,
            true,
            Some("cited-source")
        ));
        // No parked evidence under a `false` preset claim,
        // whether or not offsets have flipped first.
        assert!(preset_claim_has_offset_evidence(false, false, None));
        assert!(preset_claim_has_offset_evidence(false, true, None));
        assert!(!preset_claim_has_offset_evidence(
            false,
            false,
            Some("cited-source")
        ));
        assert!(!preset_claim_has_offset_evidence(
            false,
            true,
            Some("cited-source")
        ));
    }

    #[test]
    fn blocker_snapshot_pins_flags_bitwise_zero_and_no_evidence() {
        use OverworldPresetProvenance::{
            GeneratedLocalPoints, TranscribedVanillaPreset,
        };
        let audit = overworld_preset_blocker_audit();
        // Whole snapshot, field by field: generated
        // provenance, both flags false, every raw offset
        // bitwise +0.0, no evidence either side, and the
        // searched index is exactly the builder list at
        // quantized range (0, 0) with zero nonzero offsets.
        // `blocker_holds` alone only forces point_count > 0,
        // so a constructor reporting a wrong-but-positive
        // count (or a lying range/count pair the honesty
        // clauses happen to admit) would pass it; the exact
        // pins below cannot drift with the constructor.
        assert_eq!(audit.provenance, GeneratedLocalPoints);
        assert_eq!(audit.preset_transcribed, false);
        assert_eq!(audit.offsets_transcribed, false);
        assert_eq!(audit.all_offsets_bitwise_zero, true);
        assert_eq!(audit.preset_evidence, None);
        assert_eq!(audit.offset_evidence, None);
        assert_eq!(
            audit.point_count,
            biome_params::overworld_points().len()
        );
        assert_eq!(audit.offset_range_quantized, Some((0, 0)));
        assert_eq!(audit.nonzero_offset_count, 0);
        assert_eq!(
            audit,
            PresetBlockerAudit {
                provenance: GeneratedLocalPoints,
                preset_transcribed: false,
                offsets_transcribed: false,
                point_count: biome_params::overworld_points().len(),
                offset_range_quantized: Some((0, 0)),
                nonzero_offset_count: 0,
                all_offsets_bitwise_zero: true,
                preset_evidence: None,
                offset_evidence: None,
            }
        );
        assert!(audit.blocker_holds(), "{audit:?}");
        assert!(audit.offset_honesty_holds(), "{audit:?}");
        // Each single drift breaks the blocker AND honesty:
        // provenance flipped alone, either flag flipped,
        // parked evidence (cited or blank) on either side,
        // a raw offset only quantizing to zero (bitwise
        // nonzero, e.g. -0.0), an empty point count, or a
        // nonzero count / range / missing range appearing
        // under the still-false claims.
        let base = snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0);
        assert!(base.blocker_holds());
        assert!(base.offset_honesty_holds());
        for drifted in [
            PresetBlockerAudit { provenance: TranscribedVanillaPreset, ..base },
            PresetBlockerAudit { preset_transcribed: true, ..base },
            PresetBlockerAudit { offsets_transcribed: true, ..base },
            PresetBlockerAudit { preset_evidence: Some("cited-source"), ..base },
            PresetBlockerAudit { offset_evidence: Some("cited-source"), ..base },
            PresetBlockerAudit { preset_evidence: Some(""), ..base },
            PresetBlockerAudit { offset_evidence: Some(""), ..base },
            PresetBlockerAudit { all_offsets_bitwise_zero: false, ..base },
            PresetBlockerAudit { point_count: 0, ..base },
            PresetBlockerAudit { nonzero_offset_count: 1, ..base },
            PresetBlockerAudit { offset_range_quantized: Some((0, 1)), ..base },
            PresetBlockerAudit { offset_range_quantized: None, ..base },
        ] {
            assert!(!drifted.blocker_holds(), "{drifted:?}");
            assert!(!drifted.offset_honesty_holds(), "{drifted:?}");
        }
    }

    #[test]
    fn bitwise_zero_offsets_cannot_coexist_with_nonzero_searched() {
        use OverworldPresetProvenance::GeneratedLocalPoints;
        // Generated provenance, preset flag still `false`, but
        // the offsets flag flipped with cited evidence and a
        // consistent nonzero searched count/range: every
        // clause except the bitwise-zero one admits this, so
        // only that contradiction can reject it. Raw offsets
        // that are all bitwise +0.0 cannot search as nonzero.
        let impossible = PresetBlockerAudit {
            offsets_transcribed: true,
            offset_evidence: Some("cited-source"),
            nonzero_offset_count: 1,
            offset_range_quantized: Some((0, 1)),
            all_offsets_bitwise_zero: true,
            ..snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0)
        };
        assert!(!impossible.offset_honesty_holds(), "{impossible:?}");
        assert!(!impossible.blocker_holds(), "{impossible:?}");
        // Converse admitted: bitwise-nonzero raw offsets
        // (-0.0 / sub-quantum) quantizing to a searched
        // (0, 0) with zero nonzero count are producible, so
        // honesty holds; the blocker still does not, because
        // the offsets flag/evidence moved and the raw offsets
        // are not bitwise +0.0.
        let subquantum = PresetBlockerAudit {
            offsets_transcribed: true,
            offset_evidence: Some("cited-source"),
            all_offsets_bitwise_zero: false,
            ..snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0)
        };
        assert!(subquantum.offset_honesty_holds(), "{subquantum:?}");
        assert!(!subquantum.blocker_holds(), "{subquantum:?}");
    }

    #[test]
    fn preset_blocker_single_field_drift_controls() {
        use OverworldPresetProvenance::{
            GeneratedLocalPoints, TranscribedVanillaPreset,
        };
        // Controls for the single-drift list above, which
        // only shows drifts from the blocker state
        // breaking both predicates. Here every field is
        // drifted alone (struct-update syntax, asserted
        // `!=` its base so no case is a no-op copy) from
        // three bases, with the exact verdict pair pinned
        // per case: the blocker state (blocker + honest),
        // a transcribed state (honest, not blocker), and
        // the honest intermediate (generated provenance,
        // offsets flipped first). Benign drifts (point
        // count magnitude, citation wording, range
        // magnitude) must keep their verdicts, proving
        // the predicates are not trivially always-false
        // or always coupled; every other single-field
        // drift must break honesty, and no single drift
        // from either non-blocker base may read as the
        // blocker. Exact point count / range for the
        // real audit stay pinned in the snapshot test
        // above; these controls pin predicate behaviour.
        let blocker_base =
            snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0);
        let transcribed_base = snapshot(
            TranscribedVanillaPreset,
            true,
            true,
            Some((0, 2500)),
            1,
        );
        let intermediate_base =
            snapshot(GeneratedLocalPoints, false, true, Some((0, 2500)), 1);
        assert!(blocker_base.blocker_holds());
        assert!(blocker_base.offset_honesty_holds());
        assert!(!transcribed_base.blocker_holds());
        assert!(transcribed_base.offset_honesty_holds());
        assert!(!intermediate_base.blocker_holds());
        assert!(intermediate_base.offset_honesty_holds());
        // (label, base, drifted, blocker_holds, honesty)
        let cases: [(
            &str,
            PresetBlockerAudit,
            PresetBlockerAudit,
            bool,
            bool,
        ); 47] = [
            // Blocker base: count magnitude alone is
            // benign; blank parked evidence, any nonzero
            // / inverted / missing-shape range, and any
            // nonzero count break both predicates.
            ("blocker point_count 1", blocker_base,
             PresetBlockerAudit { point_count: 1, ..blocker_base },
             true, true),
            ("blocker point_count 3", blocker_base,
             PresetBlockerAudit { point_count: 3, ..blocker_base },
             true, true),
            ("blocker point_count MAX", blocker_base,
             PresetBlockerAudit { point_count: usize::MAX, ..blocker_base },
             true, true),
            ("blocker preset_evidence blank", blocker_base,
             PresetBlockerAudit { preset_evidence: Some(" \t"), ..blocker_base },
             false, false),
            ("blocker offset_evidence blank", blocker_base,
             PresetBlockerAudit { offset_evidence: Some(" \t"), ..blocker_base },
             false, false),
            ("blocker range (-1, 0)", blocker_base,
             PresetBlockerAudit { offset_range_quantized: Some((-1, 0)), ..blocker_base },
             false, false),
            ("blocker range inverted (0, -1)", blocker_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, -1)), ..blocker_base },
             false, false),
            ("blocker range (1, 1)", blocker_base,
             PresetBlockerAudit { offset_range_quantized: Some((1, 1)), ..blocker_base },
             false, false),
            ("blocker range (-1, -1)", blocker_base,
             PresetBlockerAudit { offset_range_quantized: Some((-1, -1)), ..blocker_base },
             false, false),
            ("blocker nonzero 2", blocker_base,
             PresetBlockerAudit { nonzero_offset_count: 2, ..blocker_base },
             false, false),
            ("blocker nonzero past point_count", blocker_base,
             PresetBlockerAudit { nonzero_offset_count: 3, ..blocker_base },
             false, false),
            // Transcribed base: never the blocker; only
            // citation wording, larger point count, and
            // producible range magnitude/sign keep
            // honesty. Singleton zero-excluding range
            // (2500, 2500) fails producibility (a zero
            // point is counted), straddling range fails
            // the one-nonzero shape, nonzero == point
            // count fails the zero-endpoint shape.
            ("transcribed provenance generated", transcribed_base,
             PresetBlockerAudit { provenance: GeneratedLocalPoints, ..transcribed_base },
             false, false),
            ("transcribed preset denied", transcribed_base,
             PresetBlockerAudit { preset_transcribed: false, ..transcribed_base },
             false, false),
            ("transcribed offsets denied", transcribed_base,
             PresetBlockerAudit { offsets_transcribed: false, ..transcribed_base },
             false, false),
            ("transcribed preset_evidence none", transcribed_base,
             PresetBlockerAudit { preset_evidence: None, ..transcribed_base },
             false, false),
            ("transcribed preset_evidence empty", transcribed_base,
             PresetBlockerAudit { preset_evidence: Some(""), ..transcribed_base },
             false, false),
            ("transcribed preset_evidence blank", transcribed_base,
             PresetBlockerAudit { preset_evidence: Some(" \t"), ..transcribed_base },
             false, false),
            ("transcribed preset_evidence reworded", transcribed_base,
             PresetBlockerAudit { preset_evidence: Some("other-source"), ..transcribed_base },
             false, true),
            ("transcribed offset_evidence none", transcribed_base,
             PresetBlockerAudit { offset_evidence: None, ..transcribed_base },
             false, false),
            ("transcribed offset_evidence empty", transcribed_base,
             PresetBlockerAudit { offset_evidence: Some(""), ..transcribed_base },
             false, false),
            ("transcribed offset_evidence blank", transcribed_base,
             PresetBlockerAudit { offset_evidence: Some(" \t"), ..transcribed_base },
             false, false),
            ("transcribed offset_evidence reworded", transcribed_base,
             PresetBlockerAudit { offset_evidence: Some("other-source"), ..transcribed_base },
             false, true),
            ("transcribed bitwise zero claimed", transcribed_base,
             PresetBlockerAudit { all_offsets_bitwise_zero: true, ..transcribed_base },
             false, false),
            ("transcribed point_count 0", transcribed_base,
             PresetBlockerAudit { point_count: 0, ..transcribed_base },
             false, false),
            ("transcribed point_count 1", transcribed_base,
             PresetBlockerAudit { point_count: 1, ..transcribed_base },
             false, false),
            ("transcribed point_count 3", transcribed_base,
             PresetBlockerAudit { point_count: 3, ..transcribed_base },
             false, true),
            ("transcribed point_count MAX", transcribed_base,
             PresetBlockerAudit { point_count: usize::MAX, ..transcribed_base },
             false, true),
            ("transcribed nonzero 0", transcribed_base,
             PresetBlockerAudit { nonzero_offset_count: 0, ..transcribed_base },
             false, false),
            ("transcribed nonzero all points", transcribed_base,
             PresetBlockerAudit { nonzero_offset_count: 2, ..transcribed_base },
             false, false),
            ("transcribed nonzero past point_count", transcribed_base,
             PresetBlockerAudit { nonzero_offset_count: 3, ..transcribed_base },
             false, false),
            ("transcribed range (0, 0)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, 0)), ..transcribed_base },
             false, false),
            ("transcribed range none", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: None, ..transcribed_base },
             false, false),
            ("transcribed range inverted", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((2500, 0)), ..transcribed_base },
             false, false),
            ("transcribed range (1, 2500)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((1, 2500)), ..transcribed_base },
             false, false),
            ("transcribed range singleton nonzero", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((2500, 2500)), ..transcribed_base },
             false, false),
            ("transcribed range (-2500, 0)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((-2500, 0)), ..transcribed_base },
             false, true),
            ("transcribed range (0, 1)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, 1)), ..transcribed_base },
             false, true),
            ("transcribed range (0, MAX)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, i64::MAX)), ..transcribed_base },
             false, true),
            ("transcribed range straddling", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((-1, 2500)), ..transcribed_base },
             false, false),
            // Intermediate base: flipping preset or
            // provenance alone, parking preset evidence,
            // or denying offsets / offset evidence /
            // bitwise-nonzero breaks honesty; benign
            // count/range drifts stay honest, never
            // blocker.
            ("intermediate preset claimed", intermediate_base,
             PresetBlockerAudit { preset_transcribed: true, ..intermediate_base },
             false, false),
            ("intermediate provenance transcribed", intermediate_base,
             PresetBlockerAudit { provenance: TranscribedVanillaPreset, ..intermediate_base },
             false, false),
            ("intermediate preset_evidence parked", intermediate_base,
             PresetBlockerAudit { preset_evidence: Some("cited-source"), ..intermediate_base },
             false, false),
            ("intermediate offsets denied", intermediate_base,
             PresetBlockerAudit { offsets_transcribed: false, ..intermediate_base },
             false, false),
            ("intermediate bitwise zero claimed", intermediate_base,
             PresetBlockerAudit { all_offsets_bitwise_zero: true, ..intermediate_base },
             false, false),
            ("intermediate offset_evidence none", intermediate_base,
             PresetBlockerAudit { offset_evidence: None, ..intermediate_base },
             false, false),
            ("intermediate point_count 3", intermediate_base,
             PresetBlockerAudit { point_count: 3, ..intermediate_base },
             false, true),
            ("intermediate range (0, 1)", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, 1)), ..intermediate_base },
             false, true),
        ];
        for (label, base, drifted, blocker, honesty) in cases {
            assert_ne!(drifted, base, "{label}: drift is a no-op");
            assert_eq!(
                drifted.blocker_holds(),
                blocker,
                "{label}: {drifted:?}"
            );
            assert_eq!(
                drifted.offset_honesty_holds(),
                honesty,
                "{label}: {drifted:?}"
            );
        }
    }

    #[test]
    fn preset_blocker_paired_drift_and_extreme_controls() {
        use OverworldPresetProvenance::{
            GeneratedLocalPoints, TranscribedVanillaPreset,
        };
        // Drift controls the single-field list above and
        // the compile-time exhaustive pin do not reach:
        // the intermediate base's remaining single-field
        // drifts, extreme magnitudes (usize::MAX counts,
        // i64::MIN/MAX range endpoints, newline/CR-only
        // and whitespace-padded citations), and paired /
        // coordinated drifts. The paired rows pin that no
        // partial relabel fakes a state: advancing or
        // retreating between blocker, intermediate, and
        // transcribed is honest only when provenance,
        // claims, evidence, and searched data move
        // together, and only a full revert to generated
        // provenance, denied claims, no evidence, and
        // bitwise-zero all-zero data reads as the blocker
        // again. Exact verdict pair per case, each drift
        // asserted != its base, plus honest/blocker
        // tallies so a case cannot be silently dropped.
        let blocker_base =
            snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0);
        let transcribed_base = snapshot(
            TranscribedVanillaPreset,
            true,
            true,
            Some((0, 2500)),
            1,
        );
        let intermediate_base =
            snapshot(GeneratedLocalPoints, false, true, Some((0, 2500)), 1);
        let cases: &[(
            &str,
            PresetBlockerAudit,
            PresetBlockerAudit,
            bool,
            bool,
        )] = &[
            // Intermediate base, remaining single drifts.
            ("intermediate preset_evidence empty", intermediate_base,
             PresetBlockerAudit { preset_evidence: Some(""), ..intermediate_base },
             false, false),
            ("intermediate preset_evidence blank", intermediate_base,
             PresetBlockerAudit { preset_evidence: Some(" \t\n\r"), ..intermediate_base },
             false, false),
            ("intermediate offset_evidence empty", intermediate_base,
             PresetBlockerAudit { offset_evidence: Some(""), ..intermediate_base },
             false, false),
            ("intermediate offset_evidence blank", intermediate_base,
             PresetBlockerAudit { offset_evidence: Some(" \t\n\r"), ..intermediate_base },
             false, false),
            ("intermediate offset_evidence reworded", intermediate_base,
             PresetBlockerAudit { offset_evidence: Some("other-source"), ..intermediate_base },
             false, true),
            ("intermediate point_count 0", intermediate_base,
             PresetBlockerAudit { point_count: 0, ..intermediate_base },
             false, false),
            ("intermediate point_count 1", intermediate_base,
             PresetBlockerAudit { point_count: 1, ..intermediate_base },
             false, false),
            ("intermediate point_count MAX", intermediate_base,
             PresetBlockerAudit { point_count: usize::MAX, ..intermediate_base },
             false, true),
            ("intermediate nonzero 0", intermediate_base,
             PresetBlockerAudit { nonzero_offset_count: 0, ..intermediate_base },
             false, false),
            ("intermediate nonzero all points", intermediate_base,
             PresetBlockerAudit { nonzero_offset_count: 2, ..intermediate_base },
             false, false),
            ("intermediate nonzero past point_count", intermediate_base,
             PresetBlockerAudit { nonzero_offset_count: 3, ..intermediate_base },
             false, false),
            ("intermediate nonzero MAX", intermediate_base,
             PresetBlockerAudit { nonzero_offset_count: usize::MAX, ..intermediate_base },
             false, false),
            ("intermediate range (0, 0)", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, 0)), ..intermediate_base },
             false, false),
            ("intermediate range none", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: None, ..intermediate_base },
             false, false),
            ("intermediate range inverted", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((2500, 0)), ..intermediate_base },
             false, false),
            ("intermediate range straddling", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((-1, 2500)), ..intermediate_base },
             false, false),
            ("intermediate range singleton nonzero", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((2500, 2500)), ..intermediate_base },
             false, false),
            ("intermediate range (-2500, 0)", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((-2500, 0)), ..intermediate_base },
             false, true),
            ("intermediate range (0, MAX)", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, i64::MAX)), ..intermediate_base },
             false, true),
            ("intermediate range (MIN, 0)", intermediate_base,
             PresetBlockerAudit { offset_range_quantized: Some((i64::MIN, 0)), ..intermediate_base },
             false, true),
            // Extreme magnitudes on the other bases.
            ("blocker nonzero MAX", blocker_base,
             PresetBlockerAudit { nonzero_offset_count: usize::MAX, ..blocker_base },
             false, false),
            ("blocker range (MIN, 0)", blocker_base,
             PresetBlockerAudit { offset_range_quantized: Some((i64::MIN, 0)), ..blocker_base },
             false, false),
            ("blocker range (0, MAX)", blocker_base,
             PresetBlockerAudit { offset_range_quantized: Some((0, i64::MAX)), ..blocker_base },
             false, false),
            ("blocker preset_evidence newline-cr", blocker_base,
             PresetBlockerAudit { preset_evidence: Some("\n\r"), ..blocker_base },
             false, false),
            ("blocker offset_evidence newline-cr", blocker_base,
             PresetBlockerAudit { offset_evidence: Some("\n\r"), ..blocker_base },
             false, false),
            ("transcribed range (MIN, 0)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((i64::MIN, 0)), ..transcribed_base },
             false, true),
            ("transcribed range (MIN, MAX)", transcribed_base,
             PresetBlockerAudit { offset_range_quantized: Some((i64::MIN, i64::MAX)), ..transcribed_base },
             false, false),
            ("transcribed nonzero MAX", transcribed_base,
             PresetBlockerAudit { nonzero_offset_count: usize::MAX, ..transcribed_base },
             false, false),
            ("transcribed preset_evidence newline-cr", transcribed_base,
             PresetBlockerAudit { preset_evidence: Some("\n\r"), ..transcribed_base },
             false, false),
            ("transcribed offset_evidence newline-cr", transcribed_base,
             PresetBlockerAudit { offset_evidence: Some("\n\r"), ..transcribed_base },
             false, false),
            ("transcribed preset_evidence padded", transcribed_base,
             PresetBlockerAudit { preset_evidence: Some(" \t cited-source \n"), ..transcribed_base },
             false, true),
            ("transcribed offset_evidence padded", transcribed_base,
             PresetBlockerAudit { offset_evidence: Some("\r cited-source \t"), ..transcribed_base },
             false, true),
            // Paired / coordinated drifts: partial
            // relabels stay dishonest, only moving every
            // coupled field together changes state.
            ("transcribed retreat to intermediate", transcribed_base,
             PresetBlockerAudit {
                 provenance: GeneratedLocalPoints,
                 preset_transcribed: false,
                 preset_evidence: None,
                 ..transcribed_base
             },
             false, true),
            ("intermediate advance provenance+preset, no evidence",
             intermediate_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 ..intermediate_base
             },
             false, false),
            ("intermediate advance preset+evidence, no provenance",
             intermediate_base,
             PresetBlockerAudit {
                 preset_transcribed: true,
                 preset_evidence: Some("cited-source"),
                 ..intermediate_base
             },
             false, false),
            ("intermediate advance to transcribed", intermediate_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 preset_evidence: Some("cited-source"),
                 ..intermediate_base
             },
             false, true),
            ("blocker offsets+evidence over all-zero bitwise",
             blocker_base,
             PresetBlockerAudit {
                 offsets_transcribed: true,
                 offset_evidence: Some("cited-source"),
                 ..blocker_base
             },
             false, true),
            ("blocker offsets+evidence+bitwise-nonzero", blocker_base,
             PresetBlockerAudit {
                 offsets_transcribed: true,
                 offset_evidence: Some("cited-source"),
                 all_offsets_bitwise_zero: false,
                 ..blocker_base
             },
             false, true),
            ("blocker provenance+preset only", blocker_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 ..blocker_base
             },
             false, false),
            ("blocker provenance+preset+evidence, offsets denied",
             blocker_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 preset_evidence: Some("cited-source"),
                 ..blocker_base
             },
             false, false),
            ("transcribed relabel claims only, data stays",
             transcribed_base,
             PresetBlockerAudit {
                 provenance: GeneratedLocalPoints,
                 preset_transcribed: false,
                 offsets_transcribed: false,
                 preset_evidence: None,
                 offset_evidence: None,
                 ..transcribed_base
             },
             false, false),
            ("transcribed full revert to blocker", transcribed_base,
             PresetBlockerAudit {
                 provenance: GeneratedLocalPoints,
                 preset_transcribed: false,
                 offsets_transcribed: false,
                 offset_range_quantized: Some((0, 0)),
                 nonzero_offset_count: 0,
                 all_offsets_bitwise_zero: true,
                 preset_evidence: None,
                 offset_evidence: None,
                 ..transcribed_base
             },
             true, true),
            ("intermediate deny offsets+evidence, data stays",
             intermediate_base,
             PresetBlockerAudit {
                 offsets_transcribed: false,
                 offset_evidence: None,
                 ..intermediate_base
             },
             false, false),
            ("intermediate full revert to blocker", intermediate_base,
             PresetBlockerAudit {
                 offsets_transcribed: false,
                 offset_evidence: None,
                 offset_range_quantized: Some((0, 0)),
                 nonzero_offset_count: 0,
                 all_offsets_bitwise_zero: true,
                 ..intermediate_base
             },
             true, true),
            ("blocker data moves, claims stay", blocker_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((0, 2500)),
                 nonzero_offset_count: 1,
                 all_offsets_bitwise_zero: false,
                 ..blocker_base
             },
             false, false),
            ("blocker data+offsets+evidence to intermediate",
             blocker_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((0, 2500)),
                 nonzero_offset_count: 1,
                 all_offsets_bitwise_zero: false,
                 offsets_transcribed: true,
                 offset_evidence: Some("cited-source"),
                 ..blocker_base
             },
             false, true),
        ];
        let mut honest = 0usize;
        let mut blocker = 0usize;
        for &(label, base, drifted, want_blocker, want_honesty) in cases {
            assert_ne!(drifted, base, "{label}: drift is a no-op");
            assert_eq!(
                drifted.blocker_holds(),
                want_blocker,
                "{label}: {drifted:?}"
            );
            assert_eq!(
                drifted.offset_honesty_holds(),
                want_honesty,
                "{label}: {drifted:?}"
            );
            honest += usize::from(drifted.offset_honesty_holds());
            blocker += usize::from(drifted.blocker_holds());
        }
        assert_eq!(cases.len(), 46);
        assert_eq!(honest, 15);
        assert_eq!(blocker, 2);
    }

    #[test]
    fn preset_blocker_paired_drift_at_extremes() {
        use OverworldPresetProvenance::{
            GeneratedLocalPoints, TranscribedVanillaPreset,
        };
        // Paired drifts AT the extremes: the controls
        // above pin extreme magnitudes only as
        // single-field drifts and paired drifts only
        // at ordinary magnitudes, so a clause that
        // special-cases an endpoint (saturating
        // `i64::MIN`, treating `usize::MAX` counts as
        // unbounded, trimming citations before the
        // blank check) could pass both while paired
        // extreme states lied. Here the coupled
        // fields move together at the extremes:
        // a straddling `(MIN, MAX)` range is honest
        // only once a second nonzero offset exists
        // to attain both endpoints, singleton
        // `(MAX, MAX)` / `(MIN, MIN)` only once
        // every point is nonzero, and a zero
        // endpoint at either extreme still needs a
        // zero point however large both counts grow
        // together. Full advances/reverts at count
        // and range extremes change state only when
        // provenance, claims, evidence, and data
        // all move; one extreme leftover (data,
        // parked citation, blank citation) keeps
        // the snapshot dishonest and never blocker.
        // Exact verdict pair per case, each drift
        // asserted != its base, plus tallies.
        let blocker_base =
            snapshot(GeneratedLocalPoints, false, false, Some((0, 0)), 0);
        let transcribed_base = snapshot(
            TranscribedVanillaPreset,
            true,
            true,
            Some((0, 2500)),
            1,
        );
        let intermediate_base =
            snapshot(GeneratedLocalPoints, false, true, Some((0, 2500)), 1);
        let cases: &[(
            &str,
            PresetBlockerAudit,
            PresetBlockerAudit,
            bool,
            bool,
        )] = &[
            // Transcribed: extreme range + count move
            // together; producibility, not magnitude,
            // decides.
            ("transcribed straddle (MIN, MAX) + nonzero 2",
             transcribed_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MIN, i64::MAX)),
                 nonzero_offset_count: 2,
                 ..transcribed_base
             },
             false, true),
            ("transcribed counts MAX + straddle (MIN, MAX)",
             transcribed_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 nonzero_offset_count: usize::MAX,
                 offset_range_quantized: Some((i64::MIN, i64::MAX)),
                 ..transcribed_base
             },
             false, true),
            ("transcribed counts MAX + range (0, MAX)",
             transcribed_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 nonzero_offset_count: usize::MAX,
                 offset_range_quantized: Some((0, i64::MAX)),
                 ..transcribed_base
             },
             false, false),
            ("transcribed counts MAX + range (MIN, 0)",
             transcribed_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 nonzero_offset_count: usize::MAX,
                 offset_range_quantized: Some((i64::MIN, 0)),
                 ..transcribed_base
             },
             false, false),
            ("transcribed singleton (MAX, MAX) + nonzero 2",
             transcribed_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MAX, i64::MAX)),
                 nonzero_offset_count: 2,
                 ..transcribed_base
             },
             false, true),
            ("transcribed singleton (MIN, MIN) + nonzero 2",
             transcribed_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MIN, i64::MIN)),
                 nonzero_offset_count: 2,
                 ..transcribed_base
             },
             false, true),
            ("transcribed inverted (MAX, MIN) + nonzero 2",
             transcribed_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MAX, i64::MIN)),
                 nonzero_offset_count: 2,
                 ..transcribed_base
             },
             false, false),
            ("transcribed counts MAX, range stays (0, 2500)",
             transcribed_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 nonzero_offset_count: usize::MAX,
                 ..transcribed_base
             },
             false, false),
            ("transcribed range (0, MAX) + nonzero 2",
             transcribed_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((0, i64::MAX)),
                 nonzero_offset_count: 2,
                 ..transcribed_base
             },
             false, false),
            // Transcribed: both citations move
            // together; padding is benign on both
            // sides, blankness on either is not
            // rescued by the other.
            ("transcribed both evidence padded",
             transcribed_base,
             PresetBlockerAudit {
                 preset_evidence: Some(" \t cited-source \n"),
                 offset_evidence: Some("\r cited-source \t"),
                 ..transcribed_base
             },
             false, true),
            ("transcribed both evidence newline-cr",
             transcribed_base,
             PresetBlockerAudit {
                 preset_evidence: Some("\n\r"),
                 offset_evidence: Some("\n\r"),
                 ..transcribed_base
             },
             false, false),
            ("transcribed preset padded + offset blank",
             transcribed_base,
             PresetBlockerAudit {
                 preset_evidence: Some(" cited-source "),
                 offset_evidence: Some(" \t\n\r"),
                 ..transcribed_base
             },
             false, false),
            // Intermediate: advance at an extreme
            // range needs the citation too; extreme
            // counts + straddle stay honest.
            ("intermediate advance (MIN, 0) + padded evidence",
             intermediate_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 preset_evidence: Some(" cited-source "),
                 offset_range_quantized: Some((i64::MIN, 0)),
                 ..intermediate_base
             },
             false, true),
            ("intermediate advance (0, MAX), no evidence",
             intermediate_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 offset_range_quantized: Some((0, i64::MAX)),
                 ..intermediate_base
             },
             false, false),
            ("intermediate counts MAX + straddle (MIN, MAX)",
             intermediate_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 nonzero_offset_count: usize::MAX,
                 offset_range_quantized: Some((i64::MIN, i64::MAX)),
                 ..intermediate_base
             },
             false, true),
            // Blocker: extreme data is honest only
            // with the offsets claim and a real
            // citation moving with it; extreme
            // counts under denied claims, or one
            // parked citation beside a benign count
            // extreme, stay dishonest.
            ("blocker data (MIN, 0) + offsets + evidence",
             blocker_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MIN, 0)),
                 nonzero_offset_count: 1,
                 all_offsets_bitwise_zero: false,
                 offsets_transcribed: true,
                 offset_evidence: Some("cited-source"),
                 ..blocker_base
             },
             false, true),
            ("blocker data (MIN, 0) + offsets + blank evidence",
             blocker_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MIN, 0)),
                 nonzero_offset_count: 1,
                 all_offsets_bitwise_zero: false,
                 offsets_transcribed: true,
                 offset_evidence: Some(" \t\n\r"),
                 ..blocker_base
             },
             false, false),
            ("blocker counts MAX under denied claims",
             blocker_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 nonzero_offset_count: usize::MAX,
                 ..blocker_base
             },
             false, false),
            ("blocker straddle (MIN, MAX) + nonzero 2, claims stay",
             blocker_base,
             PresetBlockerAudit {
                 offset_range_quantized: Some((i64::MIN, i64::MAX)),
                 nonzero_offset_count: 2,
                 all_offsets_bitwise_zero: false,
                 ..blocker_base
             },
             false, false),
            ("blocker point_count MAX + parked padded evidence",
             blocker_base,
             PresetBlockerAudit {
                 point_count: usize::MAX,
                 preset_evidence: Some(" cited-source "),
                 ..blocker_base
             },
             false, false),
            // Whole-state moves at the extremes:
            // full advance and full revert are the
            // only honest endpoints; reverting
            // everything except extreme data is not
            // the blocker.
            ("blocker full advance at extremes",
             blocker_base,
             PresetBlockerAudit {
                 provenance: TranscribedVanillaPreset,
                 preset_transcribed: true,
                 offsets_transcribed: true,
                 preset_evidence: Some(" cited-source "),
                 offset_evidence: Some(" cited-source "),
                 offset_range_quantized: Some((0, i64::MAX)),
                 nonzero_offset_count: 1,
                 all_offsets_bitwise_zero: false,
                 point_count: usize::MAX,
                 ..blocker_base
             },
             false, true),
            ("transcribed revert except extreme data (MIN, 0)",
             transcribed_base,
             PresetBlockerAudit {
                 provenance: GeneratedLocalPoints,
                 preset_transcribed: false,
                 offsets_transcribed: false,
                 preset_evidence: None,
                 offset_evidence: None,
                 all_offsets_bitwise_zero: true,
                 offset_range_quantized: Some((i64::MIN, 0)),
                 nonzero_offset_count: 1,
                 ..transcribed_base
             },
             false, false),
            ("transcribed full revert + point_count MAX",
             transcribed_base,
             PresetBlockerAudit {
                 provenance: GeneratedLocalPoints,
                 preset_transcribed: false,
                 offsets_transcribed: false,
                 preset_evidence: None,
                 offset_evidence: None,
                 all_offsets_bitwise_zero: true,
                 offset_range_quantized: Some((0, 0)),
                 nonzero_offset_count: 0,
                 point_count: usize::MAX,
                 ..transcribed_base
             },
             true, true),
        ];
        let mut honest = 0usize;
        let mut blocker = 0usize;
        for &(label, base, drifted, want_blocker, want_honesty) in cases {
            assert_ne!(drifted, base, "{label}: drift is a no-op");
            assert_eq!(
                drifted.blocker_holds(),
                want_blocker,
                "{label}: {drifted:?}"
            );
            assert_eq!(
                drifted.offset_honesty_holds(),
                want_honesty,
                "{label}: {drifted:?}"
            );
            honest += usize::from(drifted.offset_honesty_holds());
            blocker += usize::from(drifted.blocker_holds());
        }
        assert_eq!(cases.len(), 23);
        assert_eq!(honest, 10);
        assert_eq!(blocker, 1);
    }
}

/// Boundary error: Horizon's own error, or a name/id with no
/// Bedrock 1.21.50 equivalent. Never a substituted biome.
#[derive(Debug)]
pub enum BedrockBiomeError {
    /// Directly from `MultiNoiseBiomeSource` construction or
    /// `BiomeResolver` sampling (decode, index, sample,
    /// outside-volume).
    Horizon(BiomeError),
    /// Climate search failure from
    /// `parameters().searcher().find(..)`.
    Index(IndexError),
    /// A Horizon biome name (e.g. from a Java 26.3 table) with
    /// no Bedrock 1.21.50 id in `BEDROCK_BIOME_NAMES`.
    UnknownBedrockBiome(String),
    /// A Bedrock biome id with no Java name in
    /// `BEDROCK_BIOME_NAMES` (hill/mutated variants the
    /// multi-noise builder never targets).
    UnmappedBedrockId(i32),
    /// A point endpoint/offset or query lane that is
    /// non-finite or quantizes past the fitness bound
    /// (±500,000,000, i.e. ±50,000.0 unquantized — the same
    /// arithmetic bound `biome_params` enforces on its side).
    /// Without it Horizon's wrapping fitness silently makes
    /// corrupt values competitive: NaN quantizes to a 0 claim
    /// at the climate centre, a huge offset squares negative.
    /// `biome_params::BiomeSearcher` already guards its own
    /// inputs; this closes the same hole on this module's
    /// other paths (notably the private, NOT LIVE
    /// `from_quantized_json` import path, whose i64 lanes
    /// Horizon itself does not bound, before any future
    /// caller is wired to it).
    ClimateOutOfBound,
    /// A quantized point (`from_horizon_entries` /
    /// `from_quantized_json`) outside the whole vanilla
    /// codec range those paths claim to carry: an inverted
    /// span (`min > max`, which Horizon's index does not
    /// reject and whose distance is never 0), an endpoint
    /// outside quantized [-20_000, 20_000] (codec [-2, 2]),
    /// or an offset outside [0, 10_000] (codec [0, 1] —
    /// squared in fitness, a negative offset would silently
    /// search as its positive twin, and one past 10_000 is
    /// a point no datapack could produce). Values past the
    /// wider fitness bound report `ClimateOutOfBound`
    /// instead, which `validate` checks first. The
    /// `from_bedrock_points` path deliberately does not
    /// reject these: `biome_params::BiomeSearcher::
    /// from_points` documents finite inverted spans and
    /// out-of-codec endpoints/offsets as accepted there,
    /// and this lane must not change that production
    /// contract.
    InvalidParameterPoint,
    /// A Bedrock id<->name table that is not bijective
    /// (duplicate id or duplicate name) or whose entries are
    /// not Java-name pairs for ids in the canonical
    /// `biome_params::BEDROCK_DEFINITION_BIOMES` table (see
    /// `surface_biome_name`). Returned
    /// by the release-active construction guard
    /// (`validate_name_table_bijective`) instead of panicking
    /// or silently first-entry-resolving a duplicate in
    /// either lookup direction; no fallback biome is
    /// substituted. The string names the offending pair.
    InvalidNameTable(String),
}

/// The quantized fitness bound, its per-lane check, and the index entry
/// limit are owned by Horizon's climate index module
/// (`BEDROCK_MAX_QUANTIZED_CLIMATE_MAGNITUDE` /
/// `bedrock_quantized_within_bound` / `MAX_CLIMATE_INDEX_ENTRIES`,
/// imported above under their local names); the restated copies that
/// lived here are deleted so the two sides of the boundary cannot drift.

/// Single owner of the quantized-target bound check: every
/// search entry point (`find_target` and
/// `find_target_report`) rejects through here, before
/// Horizon's search runs, so a corrupt target cannot wrap
/// fitness or advance the previous-result tie state. The
/// per-entry-point copies of this check are deleted.
fn check_target_within_bound(
    target: HorizonTargetPoint,
) -> Result<(), BedrockBiomeError> {
    if !bedrock_target_within_bound(target) {
        return Err(BedrockBiomeError::ClimateOutOfBound);
    }
    Ok(())
}

/// Single owner of the over-limit guard all three
/// construction paths (`from_bedrock_points_with_names`,
/// `from_horizon_entries`, and the cfg(test)
/// `from_quantized_json`) run before any per-entry work:
/// an over-limit list fails as Horizon's own
/// `TooManyEntries`, never masked by a corrupt, unmapped,
/// or malformed entry in a list that could never be
/// indexed. The per-path copies of this guard are deleted.
fn reject_over_horizon_index_limit(
    len: usize,
) -> Result<(), BedrockBiomeError> {
    if len > MAX_HORIZON_INDEX_ENTRIES {
        return Err(BedrockBiomeError::Horizon(BiomeError::Index(
            IndexError::TooManyEntries,
        )));
    }
    Ok(())
}

/// Finite (after the f32 narrowing vanilla applies) and
/// quantizing inside the bound. The finite check must come
/// first: NaN quantizes to 0, inside the bound.
fn unquantized_within_bound(value: f32) -> bool {
    value.is_finite()
        && quantized_within_bound(
            horizon_world::worldgen::climate::quantize(value),
        )
}

#[cfg(all(test, feature = "g1-tests"))]
mod climate_bound_helper_tests {
    use super::*;

    #[test]
    fn bound_helpers_exact_at_edges_and_saturation() {
        // Exact literal bound, not the constant compared
        // against itself: a symbolic pin would follow a
        // drifted constant (the +-50_000.0 ULP pins below
        // only confine it to [500_000_000, 500_000_038]).
        assert_eq!(MAX_QUANTIZED_CLIMATE_MAGNITUDE, 500_000_000);
        // Quantized helper: both endpoints inclusive, one
        // past either end (and the i64 extremes, which a
        // wrapping abs() check would admit) rejected.
        for value in [0, 500_000_000, -500_000_000] {
            assert!(quantized_within_bound(value), "{value}");
        }
        for value in [
            500_000_001,
            -500_000_001,
            i64::MAX,
            i64::MIN,
        ] {
            assert!(!quantized_within_bound(value), "{value}");
        }
        // Unquantized helper: exactly ±50_000.0 quantizes to
        // exactly the bound and passes; one f32 ULP farther
        // from zero quantizes 39 past it and fails, one ULP
        // nearer passes. An off-by-one (exclusive) bound or
        // a pre-quantize magnitude compare with slack would
        // flip one of these.
        for value in [0.0, -0.0, 50_000.0, -50_000.0] {
            assert!(unquantized_within_bound(value), "{value}");
        }
        for value in [
            f32::from_bits(50_000.0_f32.to_bits() + 1),
            f32::from_bits((-50_000.0_f32).to_bits() + 1),
        ] {
            assert!(!unquantized_within_bound(value), "{value}");
        }
        for value in [
            f32::from_bits(50_000.0_f32.to_bits() - 1),
            f32::from_bits((-50_000.0_f32).to_bits() - 1),
        ] {
            assert!(unquantized_within_bound(value), "{value}");
        }
        // NaN quantizes to 0, inside the bound, so only the
        // finite check rejects it; infinities and huge
        // finite values saturate the quantize cast to the
        // i64 extremes and must fail, never wrap inside.
        for value in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            1.0e30,
            -1.0e30,
            f32::MAX,
            f32::MIN,
        ] {
            assert!(!unquantized_within_bound(value), "{value}");
        }
        // Subnormals quantize to 0 and are ordinary in-bound
        // lanes, not corrupt values.
        assert!(unquantized_within_bound(f32::from_bits(1)));
        assert!(unquantized_within_bound(f32::from_bits(
            0x8000_0001
        )));
    }

    #[test]
    fn bound_helpers_sign_symmetric_and_monotone() {
        // Sign must never matter: an asymmetric range typo
        // (e.g. `-MAX + 1..=MAX`) or a negative-side
        // saturation wrap would admit one sign only. Covers
        // values the edge test does not: non-canonical NaN
        // payloads (signaling and negative quiet NaNs, which
        // a bit-pattern NaN check could miss), just-inside
        // magnitudes, and i64 extremes short of MIN (whose
        // negation overflows; covered above).
        for value in [
            1,
            19_999,
            MAX_QUANTIZED_CLIMATE_MAGNITUDE - 1,
            MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1,
            1_000_000_000,
            i64::MAX,
        ] {
            assert_eq!(
                quantized_within_bound(value),
                quantized_within_bound(-value),
                "{value}"
            );
        }
        for bits in [
            0x0000_0001, // smallest subnormal
            0x3f80_0000, // 1.0
            0x4742_0000, // 49_664.0, just inside
            0x4743_5000, // 50_000.0, exactly the bound
            0x4743_5001, // one ULP past the bound
            0x7f80_0000, // +inf
            0x7f80_0001, // signaling NaN payload
            0x7fc0_0000, // quiet NaN
            0x7f7f_ffff, // f32::MAX
        ] {
            let value = f32::from_bits(bits);
            assert_eq!(
                unquantized_within_bound(value),
                unquantized_within_bound(-value),
                "{value} bits={bits:#010x}"
            );
            if value.is_nan() {
                assert!(!unquantized_within_bound(value));
                assert!(!unquantized_within_bound(-value));
            }
        }
        // Monotone in magnitude across every exponent, with
        // both zero and all-ones mantissas: once a magnitude
        // is rejected, no larger one may pass again. A
        // saturating/wrapping quantize regression that
        // brought huge values back inside the bound (the
        // failure the finite+bound pair exists to prevent)
        // would flip a later exponent back to accepted.
        // Exponent 255 is inf (zero mantissa) / NaN (ones).
        for mantissa in [0, 0x007f_ffff] {
            let mut rejected = false;
            for exponent in 0..=255_u32 {
                let value =
                    f32::from_bits((exponent << 23) | mantissa);
                if unquantized_within_bound(value) {
                    assert!(
                        !rejected,
                        "magnitude {value} accepted after a \
                         smaller magnitude was rejected"
                    );
                } else {
                    rejected = true;
                }
            }
            assert!(rejected, "bound never rejected");
        }
    }
}

impl std::fmt::Display for BedrockBiomeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Horizon(e) => e.fmt(f),
            Self::Index(e) => e.fmt(f),
            Self::UnknownBedrockBiome(name) => {
                write!(f, "no Bedrock 1.21.50 biome id for {name}")
            }
            Self::UnmappedBedrockId(id) => {
                write!(f, "no Java biome name for Bedrock biome id {id}")
            }
            Self::ClimateOutOfBound => f.write_str(
                "biome climate value non-finite or past the \
                 ±500000000 quantized fitness bound",
            ),
            Self::InvalidParameterPoint => f.write_str(
                "quantized biome parameter point outside the \
                 vanilla codec range (inverted span, endpoint \
                 outside [-20000, 20000], or offset outside \
                 [0, 10000])",
            ),
            Self::InvalidNameTable(detail) => {
                write!(f, "biome name table is not bijective: {detail}")
            }
        }
    }
}
impl std::error::Error for BedrockBiomeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Horizon(e) => Some(e),
            Self::Index(e) => Some(e),
            Self::UnknownBedrockBiome(_)
            | Self::UnmappedBedrockId(_)
            | Self::ClimateOutOfBound
            | Self::InvalidParameterPoint
            | Self::InvalidNameTable(_) => None,
        }
    }
}
impl From<BiomeError> for BedrockBiomeError {
    fn from(e: BiomeError) -> Self {
        Self::Horizon(e)
    }
}
impl From<IndexError> for BedrockBiomeError {
    fn from(e: IndexError) -> Self {
        Self::Index(e)
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_biome_error_display_tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn every_variant_display_and_source_arm_exact() {
        // Wrapped Horizon/Index errors delegate Display and
        // expose the inner error as `source()`; swapping the
        // two arms (or dropping the source) must not pass.
        let horizon = BedrockBiomeError::from(BiomeError::OutsideVolume);
        assert!(matches!(horizon, BedrockBiomeError::Horizon(_)));
        assert_eq!(
            horizon.to_string(),
            BiomeError::OutsideVolume.to_string()
        );
        assert_eq!(
            horizon.source().map(ToString::to_string),
            Some(BiomeError::OutsideVolume.to_string())
        );
        let index = BedrockBiomeError::from(IndexError::Empty);
        assert!(matches!(index, BedrockBiomeError::Index(_)));
        assert_eq!(index.to_string(), IndexError::Empty.to_string());
        assert_eq!(
            index.source().map(ToString::to_string),
            Some(IndexError::Empty.to_string())
        );
        // Native refusal arms: exact message (the offending
        // name/id/detail carried through, never a substituted
        // biome) and no source. Unknown-name vs unmapped-id
        // messages are mirror images; pinning both exact
        // strings keeps a swapped arm from sending the caller
        // to fix the wrong side of the table.
        let natives: [(BedrockBiomeError, &str); 5] = [
            (
                BedrockBiomeError::UnknownBedrockBiome(
                    "minecraft:pale_garden".to_owned(),
                ),
                "no Bedrock 1.21.50 biome id for minecraft:pale_garden",
            ),
            (
                BedrockBiomeError::UnmappedBedrockId(17),
                "no Java biome name for Bedrock biome id 17",
            ),
            (
                BedrockBiomeError::ClimateOutOfBound,
                "biome climate value non-finite or past the \
                 ±500000000 quantized fitness bound",
            ),
            (
                BedrockBiomeError::InvalidParameterPoint,
                "quantized biome parameter point outside the \
                 vanilla codec range (inverted span, endpoint \
                 outside [-20000, 20000], or offset outside \
                 [0, 10000])",
            ),
            (
                BedrockBiomeError::InvalidNameTable(
                    "duplicate id 1".to_owned(),
                ),
                "biome name table is not bijective: duplicate id 1",
            ),
        ];
        for (error, expected) in natives {
            assert_eq!(error.to_string(), expected);
            assert!(error.source().is_none(), "{error}");
        }
    }

    #[test]
    fn from_conversions_preserve_payload_variant_and_layer() {
        use horizon_core::density::SampleError;
        use horizon_world::worldgen::DecodeError;

        // Every IndexError variant (not just Empty above)
        // survives From<IndexError> as itself: same variant,
        // same Display, and source() downcasts to that exact
        // inner error. A conversion collapsing variants to a
        // default, or a Display arm aliasing two variants,
        // fails here; the six messages must stay distinct so
        // the caller can tell e.g. Empty from NoResult.
        let variants = [
            IndexError::Empty,
            IndexError::TooManyEntries,
            IndexError::InvalidBranching,
            IndexError::InvertedSpan,
            IndexError::NoSplit,
            IndexError::NoResult,
        ];
        let mut messages: Vec<String> = Vec::new();
        for variant in variants {
            let error = BedrockBiomeError::from(variant);
            assert!(
                matches!(error, BedrockBiomeError::Index(e) if e == variant),
                "{variant:?}"
            );
            assert_eq!(error.to_string(), variant.to_string());
            assert_eq!(
                error
                    .source()
                    .and_then(|s| s.downcast_ref::<IndexError>()),
                Some(&variant)
            );
            messages.push(error.to_string());
        }
        messages.sort();
        messages.dedup();
        assert_eq!(messages.len(), variants.len());

        // Payload-carrying BiomeError variants (not just the
        // unit OutsideVolume above) keep their payload and
        // their layer: BiomeError::Index stays nested under
        // Horizon, never flattened into the direct Index arm
        // (the two mean different call sites), and the
        // Decode field name / Sample variant reach Display
        // and source() unchanged.
        let nested = BedrockBiomeError::from(BiomeError::Index(
            IndexError::TooManyEntries,
        ));
        assert!(matches!(
            nested,
            BedrockBiomeError::Horizon(BiomeError::Index(
                IndexError::TooManyEntries
            ))
        ));
        assert!(!matches!(nested, BedrockBiomeError::Index(_)));
        assert_eq!(
            nested.to_string(),
            "climate search is limited to 65536 entries"
        );
        assert!(matches!(
            nested
                .source()
                .and_then(|s| s.downcast_ref::<BiomeError>()),
            Some(BiomeError::Index(IndexError::TooManyEntries))
        ));
        let decode = BedrockBiomeError::from(BiomeError::Decode(
            DecodeError::Field("climate coordinates"),
        ));
        assert!(matches!(
            decode,
            BedrockBiomeError::Horizon(BiomeError::Decode(
                DecodeError::Field("climate coordinates")
            ))
        ));
        assert_eq!(
            decode.to_string(),
            "invalid world generation field: climate coordinates"
        );
        let sample = BedrockBiomeError::from(BiomeError::Sample(
            SampleError::RecursiveCache,
        ));
        assert!(matches!(
            sample,
            BedrockBiomeError::Horizon(BiomeError::Sample(
                SampleError::RecursiveCache
            ))
        ));
        assert_eq!(
            sample.to_string(),
            SampleError::RecursiveCache.to_string()
        );
    }
}

/// Guard the id<->name bijectivity both lookup directions
/// rely on: name->id ([`bedrock_id_in`]) and id->name
/// (`from_bedrock_points_with_names`) each resolve with
/// `find`, so a duplicate id or duplicate name in the table
/// would silently first-entry-resolve and emit the wrong
/// biome. The tables are static, programmer-supplied
/// (`BEDROCK_BIOME_NAMES` / `NETHER_BIOME_NAMES` — the
/// latter exactly nether_wastes 8 / soul_sand_valley 178 /
/// crimson_forest 179 / warped_forest 180 / basalt_deltas
/// 181), so a duplicate is a programming error, not bad
/// input — but it is reported fallibly
/// ([`BedrockBiomeError::InvalidNameTable`]) at
/// construction, never by panicking and never by
/// substituting a fallback biome. The check is ordinary
/// control flow propagated with `?`, so it is active in
/// release builds exactly as in debug (no `debug_assert!`
/// / `cfg(debug_assertions)` anywhere on this path).
/// Checked once per source construction in [`validate`] —
/// and at the top of `from_bedrock_points_with_names`,
/// whose id->name lookup runs before `validate` — never
/// per lookup; searchers inherit the checked
/// table from their source. No effect on a valid table.
///
/// Dedup vs the canonical owner: the dimension subsets
/// restate Java-name pairs for ids whose shipped Bedrock
/// identifiers live in
/// `biome_params::BEDROCK_DEFINITION_BIOMES` (the one full
/// 87-entry table, with `biome_params::JAVA_BIOME_ALIASES`
/// carrying the differing Java spellings). The subsets
/// cannot be deleted or replaced by a filtered view of
/// that table from this file — they are defined in
/// `biome_params.rs`, stored here as `&'static` slices, and
/// their restriction is the point (an overworld source must
/// not emit hill/nether/End ids the definition table
/// carries) — so this guard instead pins them against the
/// owner: the definition table must itself be bijective,
/// and every subset entry must be exactly the Java name
/// [`surface_biome_name`] answers for its id. A subset edit
/// that redefines an id, or spells it with the Bedrock
/// identifier (`hell` for 8, `extreme_hills` for 3) where
/// Horizon/material rules expect the Java name, then fails
/// construction with `InvalidNameTable` instead of silently
/// disagreeing with the canonical table.
fn validate_name_table_bijective(
    names: &'static [(i32, &'static str)],
) -> Result<(), BedrockBiomeError> {
    fn check_bijective(
        table: &'static [(i32, &'static str)],
    ) -> Result<(), BedrockBiomeError> {
        for (index, (id, name)) in table.iter().enumerate() {
            if table[index + 1..]
                .iter()
                .any(|(other_id, other_name)| other_id == id || other_name == name)
            {
                return Err(BedrockBiomeError::InvalidNameTable(format!(
                    "duplicate id or name for ({id}, {name:?})"
                )));
            }
        }
        Ok(())
    }
    // Subset first, so a duplicate in the caller's own
    // table reports as before; then the canonical table
    // the subset is checked against.
    check_bijective(names)?;
    check_bijective(biome_params::BEDROCK_DEFINITION_BIOMES)?;
    for (id, name) in names {
        if surface_biome_name(*id) != Some(*name) {
            return Err(BedrockBiomeError::InvalidNameTable(format!(
                "entry ({id}, {name:?}) is not the Java name for a \
                 BEDROCK_DEFINITION_BIOMES id: subset tables must \
                 not redefine the canonical table"
            )));
        }
    }
    Ok(())
}

/// Bedrock id for a Horizon biome name in one dimension's
/// name table (`minecraft:plains` or bare `plains`); the
/// table is the source's own (`BEDROCK_BIOME_NAMES` for the
/// overworld, `NETHER_BIOME_NAMES` for the nether), so a
/// nether winner never resolves through the overworld table
/// or vice versa. Strict like
/// `biome_params::bedrock_id_for_java_name`: exactly one
/// optional `minecraft:` prefix, no case/whitespace/
/// foreign-namespace normalisation. The `find` cannot
/// first-entry-resolve a duplicate: the table was checked
/// bijective at source construction
/// ([`validate_name_table_bijective`]).
fn bedrock_id_in(
    names: &'static [(i32, &'static str)],
    name: &str,
) -> Result<i32, BedrockBiomeError> {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    let mut matching = names.iter().filter(|(_, n)| *n == bare);
    let id = matching
        .next()
        .map(|(id, _)| *id)
        .ok_or_else(|| BedrockBiomeError::UnknownBedrockBiome(name.to_owned()))?;
    // Fail closed on a duplicated name instead of
    // first-entry-resolving it, even if a future caller
    // reaches this lookup without the construction guard
    // (`validate_name_table_bijective`) having run.
    if matching.next().is_some() {
        return Err(BedrockBiomeError::InvalidNameTable(format!(
            "duplicate name {bare:?} in biome name table"
        )));
    }
    // Same for a duplicated id under another name: two
    // biome names resolving to one id would silently
    // conflate them in material/decoration selection.
    if names.iter().filter(|(entry_id, _)| *entry_id == id).count() != 1 {
        return Err(BedrockBiomeError::InvalidNameTable(format!(
            "duplicate id {id} in biome name table"
        )));
    }
    Ok(id)
}

#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_id_in_strict_spelling_tests {
    use super::*;

    #[test]
    fn only_bare_or_one_minecraft_prefix_resolves_and_error_keeps_input() {
        // The documented contract is exactly one optional
        // `minecraft:` prefix, with no case, whitespace, or
        // repeated-prefix normalisation. Existing pins cover
        // a foreign namespace; these spellings would silently
        // start resolving if the lookup ever grew a trim,
        // lowercase, or strip-until-bare step, emitting a
        // biome for a name Horizon never produced.
        let names = biome_params::BEDROCK_BIOME_NAMES;
        assert_eq!(bedrock_id_in(names, "plains").unwrap(), 1);
        assert_eq!(bedrock_id_in(names, "minecraft:plains").unwrap(), 1);
        // A duplicated name in the table itself fails
        // closed as InvalidNameTable, never first-entry.
        let duplicated: &'static [(i32, &'static str)] =
            &[(1, "plains"), (2, "plains")];
        assert!(matches!(
            bedrock_id_in(duplicated, "plains"),
            Err(BedrockBiomeError::InvalidNameTable(_))
        ));
        assert!(matches!(
            bedrock_id_in(duplicated, "minecraft:plains"),
            Err(BedrockBiomeError::InvalidNameTable(_))
        ));
        // A duplicated id under another name likewise fails
        // closed: neither name resolves to the shared id.
        let duplicated_id: &'static [(i32, &'static str)] =
            &[(1, "plains"), (1, "desert")];
        for name in ["plains", "desert", "minecraft:desert"] {
            assert!(matches!(
                bedrock_id_in(duplicated_id, name),
                Err(BedrockBiomeError::InvalidNameTable(_))
            ), "{name}");
        }
        for bad in [
            "minecraft:minecraft:plains",
            "Minecraft:plains",
            "MINECRAFT:plains",
            "minecraft:Plains",
            "PLAINS",
            " plains",
            "plains ",
            "minecraft: plains",
            "minecraft:",
            "",
            ":plains",
            "minecraft:/plains",
        ] {
            // The error carries the caller's exact input, not
            // the stripped/normalised form, so the reported
            // defect is the spelling that must be fixed.
            assert!(
                matches!(
                    bedrock_id_in(names, bad),
                    Err(BedrockBiomeError::UnknownBedrockBiome(name))
                        if name == bad
                ),
                "{bad:?}"
            );
        }
    }
}

/// Reject a constructed source naming any biome its name
/// table cannot emit as a Bedrock 1.21.50 id, at
/// construction rather than at first chunk. Entry names are
/// already identifier-normalised by Horizon (`identifier()`
/// in `MultiNoiseBiomeSource::new`).
fn validate(
    inner: MultiNoiseBiomeSource,
    strict_quantized: bool,
    names: &'static [(i32, &'static str)],
) -> Result<BedrockBiomeSource, BedrockBiomeError> {
    // Before any name->id lookup below (and before the
    // table is stored for searcher lookups).
    // Release-active: plain `?` propagation, not a
    // debug-only assert.
    validate_name_table_bijective(names)?;
    for (point, name) in inner.parameters().entries() {
        bedrock_id_in(names, name)?;
        if !quantized_within_bound(point.offset)
            || point.coordinates.iter().any(|span| {
                !quantized_within_bound(span.min) || !quantized_within_bound(span.max)
            })
        {
            return Err(BedrockBiomeError::ClimateOutOfBound);
        }
        // Strict (quantized) points claim vanilla codec
        // shape, so enforce the whole codec range Horizon
        // decodes (`climate::decode_parameter_point`:
        // endpoints in [-2, 2], offset in [0, 1]), not just
        // span order / offset sign: a hand-built point with
        // e.g. offset 20_000 (2.0) or an endpoint at 30_000
        // (3.0) is a point no datapack could produce, and
        // the live caller (`biome_params::BiomeSearcher::
        // from_horizon_points`) already asserts exactly
        // this range before delegating here — the public
        // constructor must not be the bypass around it.
        // The non-strict Bedrock-points path keeps its
        // documented wider contract.
        if strict_quantized
            && (!(0..=10_000).contains(&point.offset)
                || point.coordinates.iter().any(|span| {
                    span.min > span.max
                        || !(-20_000..=20_000).contains(&span.min)
                        || !(-20_000..=20_000).contains(&span.max)
                }))
        {
            return Err(BedrockBiomeError::InvalidParameterPoint);
        }
    }
    Ok(BedrockBiomeSource { inner, names })
}

#[cfg(all(test, feature = "g1-tests"))]
mod strict_codec_range_tests {
    use super::*;
    use horizon_world::worldgen::climate::Parameter;

    fn entry(min: i64, max: i64, offset: i64) -> (HorizonParameterPoint, String) {
        (
            HorizonParameterPoint {
                coordinates: [Parameter::new(min, max); 6],
                offset,
            },
            "minecraft:plains".to_owned(),
        )
    }

    #[test]
    fn quantized_points_reject_out_of_codec_range() {
        // Codec boundary itself is accepted.
        assert!(
            BedrockBiomeSource::from_horizon_entries(vec![entry(-20_000, 20_000, 10_000)])
                .is_ok()
        );
        // One step past it is not a point the
        // vanilla/Horizon codec could have produced. The
        // negative offset is the lower codec edge: Horizon
        // itself accepts it (fitness squares it, so it
        // would silently search as its positive twin), so
        // only this lane's strict check rejects it — a
        // range written `..=10_000` would pass every other
        // case here.
        for bad in [
            entry(-20_000, 20_000, 10_001),
            entry(-20_000, 20_000, -1),
            entry(-20_001, 0, 0),
            entry(0, 20_001, 0),
        ] {
            assert!(matches!(
                BedrockBiomeSource::from_horizon_entries(vec![bad]),
                Err(BedrockBiomeError::InvalidParameterPoint)
            ));
        }
    }

    #[test]
    fn quantized_points_reject_last_lane_only_violations() {
        // The cases above put the same span on all six
        // lanes, so they would still pass if `validate`
        // only inspected the first coordinate. Pin the
        // last lane alone: boundary accepted, one step
        // past either endpoint or an inverted span there
        // rejected, with every other lane in range.
        let (mut point, name) = entry(0, 0, 0);
        point.coordinates[5] = Parameter::new(-20_000, 20_000);
        assert!(
            BedrockBiomeSource::from_horizon_entries(vec![(point, name)]).is_ok()
        );
        for bad_span in [
            Parameter::new(-20_001, 0),
            Parameter::new(0, 20_001),
            Parameter::new(1, -1),
        ] {
            let (mut point, name) = entry(0, 0, 0);
            point.coordinates[5] = bad_span;
            assert!(matches!(
                BedrockBiomeSource::from_horizon_entries(vec![(point, name)]),
                Err(BedrockBiomeError::InvalidParameterPoint)
            ));
        }
    }

    #[test]
    fn quantized_points_reject_violation_on_each_lane_alone() {
        // All-lane and last-lane cases above would still
        // pass if `validate` inspected only lanes 0 and 5
        // (e.g. a hand-unrolled check that dropped a middle
        // climate axis). Pin every lane alone: the codec
        // boundary on that lane is accepted, and one step
        // past either endpoint or an inverted span on that
        // lane alone rejects, all other lanes at 0.
        for lane in 0..6 {
            let (mut point, name) = entry(0, 0, 0);
            point.coordinates[lane] = Parameter::new(-20_000, 20_000);
            assert!(
                BedrockBiomeSource::from_horizon_entries(vec![(point, name)])
                    .is_ok(),
                "lane {lane} boundary"
            );
            for bad_span in [
                Parameter::new(-20_001, 0),
                Parameter::new(0, 20_001),
                Parameter::new(1, -1),
            ] {
                let (mut point, name) = entry(0, 0, 0);
                point.coordinates[lane] = bad_span;
                assert!(
                    matches!(
                        BedrockBiomeSource::from_horizon_entries(vec![
                            (point, name)
                        ]),
                        Err(BedrockBiomeError::InvalidParameterPoint)
                    ),
                    "lane {lane} span {bad_span:?}"
                );
            }
        }
    }

    #[test]
    fn quantized_validation_covers_every_entry_and_error_precedence() {
        // The cases above are all single-entry, so they
        // would still pass if `validate` stopped after the
        // first point. A bad second entry must reject the
        // whole construction, whatever is wrong with it.
        let good = entry(0, 0, 0);
        for bad in [
            entry(0, 0, 10_001),
            entry(0, 20_001, 0),
            entry(1, -1, 0),
        ] {
            assert!(matches!(
                BedrockBiomeSource::from_horizon_entries(vec![good.clone(), bad]),
                Err(BedrockBiomeError::InvalidParameterPoint)
            ));
        }
        let (point, _) = entry(0, 0, 0);
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(vec![
                good.clone(),
                (point, "minecraft:not_a_bedrock_biome".to_owned()),
            ]),
            Err(BedrockBiomeError::UnknownBedrockBiome(name))
                if name == "minecraft:not_a_bedrock_biome"
        ));
        // Error precedence at the fitness bound (documented
        // on `InvalidParameterPoint`): exactly at the bound
        // is merely out of codec range, one step past it is
        // `ClimateOutOfBound` even though it is also out of
        // codec range — for the offset and for an endpoint.
        for at_bound in [
            entry(0, 0, MAX_QUANTIZED_CLIMATE_MAGNITUDE),
            entry(0, MAX_QUANTIZED_CLIMATE_MAGNITUDE, 0),
            entry(-MAX_QUANTIZED_CLIMATE_MAGNITUDE, 0, 0),
        ] {
            assert!(matches!(
                BedrockBiomeSource::from_horizon_entries(vec![good.clone(), at_bound]),
                Err(BedrockBiomeError::InvalidParameterPoint)
            ));
        }
        for past_bound in [
            entry(0, 0, MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1),
            entry(0, MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1, 0),
            entry(-MAX_QUANTIZED_CLIMATE_MAGNITUDE - 1, 0, 0),
        ] {
            assert!(matches!(
                BedrockBiomeSource::from_horizon_entries(vec![good.clone(), past_bound]),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ));
        }
    }

    #[test]
    fn quantized_validation_name_and_entry_order_precedence() {
        // Within one entry the name is resolved before the
        // fitness bound and the strict codec range, so an
        // entry that is wrong in both ways reports the
        // unmapped biome — the fix the caller must make
        // first — not a range error on a point that could
        // never be emitted anyway. Across entries the
        // first bad entry in list order decides, so the
        // reported defect is stable for a given input.
        let unknown = |min: i64, max: i64, offset: i64| {
            let (point, _) = entry(min, max, offset);
            (point, "minecraft:not_a_bedrock_biome".to_owned())
        };
        for bad in [
            unknown(0, 0, 10_001),
            unknown(1, -1, 0),
            unknown(0, 0, MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1),
        ] {
            assert!(matches!(
                BedrockBiomeSource::from_horizon_entries(vec![bad]),
                Err(BedrockBiomeError::UnknownBedrockBiome(name))
                    if name == "minecraft:not_a_bedrock_biome"
            ));
        }
        let past_bound = entry(0, 0, MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1);
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(vec![
                past_bound.clone(),
                unknown(0, 0, 0),
            ]),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(vec![
                unknown(0, 0, 0),
                past_bound,
            ]),
            Err(BedrockBiomeError::UnknownBedrockBiome(_))
        ));
    }
}

/// Bedrock-facing multi-noise biome source: Horizon's
/// `MultiNoiseBiomeSource` plus id translation through the
/// source's own name table (`names`: overworld
/// `BEDROCK_BIOME_NAMES` unless built by
/// `from_bedrock_points_with_names` (private) /
/// [`Self::nether`]).
/// Immutable and shareable; per-worker state lives in
/// [`BedrockBiomeSearcher`], which inherits the same
/// table.
#[derive(Debug)]
pub struct BedrockBiomeSource {
    inner: MultiNoiseBiomeSource,
    names: &'static [(i32, &'static str)],
}

/// The nine overworld-producible ocean biome ids (the
/// wave7 ocean pin above): `deep_warm_ocean` 41 is absent
/// by design — there is no deep warm ocean point.
/// Test-only: the generator now emits ocean weirdness
/// ±1.0 directly, so no production cap needs this list.
#[cfg(all(test, feature = "g1-tests"))]
const OCEAN_BIOME_IDS: [i32; 9] = [
    biome_params::BIOME_OCEAN,
    biome_params::BIOME_DEEP_OCEAN,
    biome_params::BIOME_WARM_OCEAN,
    biome_params::BIOME_LUKEWARM_OCEAN,
    biome_params::BIOME_DEEP_LUKEWARM_OCEAN,
    biome_params::BIOME_COLD_OCEAN,
    biome_params::BIOME_DEEP_COLD_OCEAN,
    biome_params::BIOME_FROZEN_OCEAN,
    biome_params::BIOME_DEEP_FROZEN_OCEAN,
];

/// Production honesty guard for the overworld preset
/// offsets, run by [`BedrockBiomeSource::overworld`] on
/// every build (not `cfg(test)`): no vanilla/Horizon
/// preset offset list exists in-repo to transcribe
/// (module docs, `docs/BIOME_PRESET_DATA_GAP.md`), so
/// while `biome_params::VANILLA_OFFSETS_TRANSCRIBED` is
/// `false` every searched overworld offset must be
/// exactly `+0.0` by bit pattern. That `0.0` is an
/// unverified placeholder, NOT a claim that vanilla's
/// offsets are zero; a nonzero (or `-0.0`) value under
/// the `false` claim would be invented vanilla data
/// reaching Horizon's fitness search, so construction
/// fails closed here at the consuming boundary instead
/// of shipping it. Landing real offsets requires
/// transcribing them from a cited lawful source,
/// flipping the flag at its owner, and updating the
/// cfg(test) preset audit in the same change; this
/// guard then permits the transcribed values. The
/// nether preset is deliberately not guarded here: its
/// published warped/basalt offsets are nonzero data,
/// carried by `biome_params::nether_points()`.
fn assert_overworld_offsets_match_transcription_claim(
    points: &[biome_params::ParameterPoint],
) {
    assert!(
        !points.is_empty(),
        "overworld preset point list must not be empty"
    );
    assert!(
        biome_params::VANILLA_OFFSETS_TRANSCRIBED
            || points.iter().all(|p| p.offset.to_bits() == 0),
        "overworld preset offsets are unverified \
         (VANILLA_OFFSETS_TRANSCRIBED = false): every \
         offset must stay exactly +0.0 until transcribed \
         from a cited vanilla/Horizon source"
    );
}

#[cfg(all(test, feature = "g1-tests"))]
mod overworld_offset_honesty_guard_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    fn point(offset: f32) -> ParameterPoint {
        ParameterPoint {
            spans: [Span::full(); 6],
            offset,
            biome: biome_params::BIOME_PLAINS,
        }
    }

    #[test]
    fn unverified_zero_offsets_pass_and_flag_stays_false() {
        assert!(!biome_params::VANILLA_OFFSETS_TRANSCRIBED);
        assert_overworld_offsets_match_transcription_claim(&[
            point(0.0),
        ]);
        assert_overworld_offsets_match_transcription_claim(
            biome_params::overworld_points(),
        );
    }

    #[test]
    #[should_panic(expected = "unverified")]
    fn invented_nonzero_offset_fails_closed() {
        assert_overworld_offsets_match_transcription_claim(&[
            point(0.0),
            point(0.25),
        ]);
    }

    #[test]
    #[should_panic(expected = "unverified")]
    fn negative_zero_offset_fails_closed() {
        assert_overworld_offsets_match_transcription_claim(&[
            point(-0.0),
        ]);
    }
}

impl BedrockBiomeSource {
    /// Shared overworld source over the existing generated
    /// point list (`biome_params::overworld_points()` — our
    /// data, not a Horizon preset; see module docs). The
    /// generator now emits ocean (and mushroom) weirdness
    /// at vanilla's full-range ±1.0 directly, so no span
    /// cap is applied here. That does not transcribe the
    /// preset: `VANILLA_PRESET_TRANSCRIBED` stays `false`
    /// and every offset stays the unverified `0.0`,
    /// enforced in production by
    /// `assert_overworld_offsets_match_transcription_claim`
    /// below (a nonzero offset under the untranscribed
    /// claim fails construction, never reaches the
    /// search). Built once; every entry name is
    /// validated, so searches on it cannot return an
    /// unmapped biome.
    pub fn overworld() -> &'static Self {
        static OVERWORLD: OnceLock<BedrockBiomeSource> = OnceLock::new();
        OVERWORLD.get_or_init(|| {
            let points = biome_params::overworld_points();
            assert_overworld_offsets_match_transcription_claim(points);
            Self::from_bedrock_points(points)
                .expect("overworld biome points all map to Bedrock ids")
        })
    }

    /// Shared nether source over the published vanilla nether
    /// preset points (`biome_params::nether_points()`: the
    /// five points nether_wastes 8, soul_sand_valley 178,
    /// crimson_forest 179, warped_forest 180, basalt_deltas
    /// 181), translated through
    /// `biome_params::NETHER_BIOME_NAMES` (exactly those five
    /// pairs) — deliberately not merged into the overworld
    /// table, so neither source can emit the other
    /// dimension's biomes. Built once; construction is the
    /// fallible `from_bedrock_points_with_names`, whose
    /// release-active name-table guard and per-entry name
    /// validation mean searches on it cannot return an
    /// unmapped biome. Live: `dimensions::nether_biome_at`
    /// (cite by symbol) queries a fresh searcher from this
    /// source directly per cache miss (the former
    /// `biome_params` holder is deleted) for nether column
    /// generation (module header).
    pub fn nether() -> &'static Self {
        static NETHER: OnceLock<BedrockBiomeSource> = OnceLock::new();
        NETHER.get_or_init(|| {
            Self::from_bedrock_points_with_names(
                biome_params::nether_points(),
                biome_params::NETHER_BIOME_NAMES,
            )
            .expect("nether biome points all map to Bedrock ids")
        })
    }

    /// Source over Bedrock parameter points (spans + offset +
    /// Bedrock id), converted through Horizon's own point
    /// quantization (`horizon_adapter::horizon_climate_point`,
    /// i.e. `Parameter::span`/`quantize`) and constructed by
    /// `MultiNoiseBiomeSource::new`. Fails on an unmapped
    /// Bedrock id, an empty list, or >65,536 points
    /// (Horizon's index limit; the local chunking searcher
    /// this replaces had no such failure — see module docs).
    pub fn from_bedrock_points(
        points: &[biome_params::ParameterPoint],
    ) -> Result<Self, BedrockBiomeError> {
        Self::from_bedrock_points_with_names(
            points,
            biome_params::BEDROCK_BIOME_NAMES,
        )
    }

    /// [`Self::from_bedrock_points`] over a caller-supplied
    /// Bedrock id <-> Java name table (the nether's
    /// `NETHER_BIOME_NAMES` for [`Self::nether`]): point ids
    /// are named through `names`, construction validates
    /// every entry name against `names`, and the resulting
    /// source/searcher resolve winners through
    /// `names` only — an id absent from `names` fails as
    /// `UnmappedBedrockId` even if another dimension's table
    /// carries it. `names` must be a bijective id<->name
    /// table like the two `biome_params` tables: a duplicate
    /// id or name (or a pair redefining the canonical table)
    /// fails construction with
    /// [`BedrockBiomeError::InvalidNameTable`]
    /// ([`validate_name_table_bijective`], checked in release
    /// builds too) instead of panicking or silently
    /// first-entry-resolving in either lookup direction.
    fn from_bedrock_points_with_names(
        points: &[biome_params::ParameterPoint],
        names: &'static [(i32, &'static str)],
    ) -> Result<Self, BedrockBiomeError> {
        // Before the id->name lookup below, which runs ahead
        // of `validate`'s own check.
        validate_name_table_bijective(names)?;
        // Horizon's index limit, checked before the loop
        // below allocates a formatted name per point: an
        // over-limit list must fail as the same
        // `TooManyEntries` Horizon construction would
        // return, not after proportional allocation (and
        // not masked by a corrupt/unmapped point late in a
        // list that could never be indexed anyway).
        reject_over_horizon_index_limit(points.len())?;
        let mut entries = Vec::with_capacity(points.len());
        for point in points {
            if !unquantized_within_bound(point.offset)
                || point
                    .spans
                    .iter()
                    .any(|span| {
                        !unquantized_within_bound(span.min)
                            || !unquantized_within_bound(span.max)
                    })
            {
                return Err(BedrockBiomeError::ClimateOutOfBound);
            }
            let name = names
                .iter()
                .find(|(id, _)| *id == point.biome)
                .map(|(_, name)| format!("minecraft:{name}"))
                .ok_or(BedrockBiomeError::UnmappedBedrockId(point.biome))?;
            entries.push((
                crate::horizon_adapter::horizon_climate_point(
                    point.spans.map(|span| (span.min, span.max)),
                    point.offset,
                ),
                name,
            ));
        }
        validate(MultiNoiseBiomeSource::new(entries)?, false, names)
    }

    /// Source over already-quantized Horizon points paired
    /// with biome names, constructed by
    /// `MultiNoiseBiomeSource::new` (identifier validation is
    /// Horizon's) and then Bedrock-name-validated here.
    /// Points outside the vanilla codec range are rejected
    /// (`InvalidParameterPoint`): inverted spans, endpoints
    /// outside quantized [-20_000, 20_000] (codec [-2, 2]),
    /// or an offset outside [0, 10_000] (codec [0, 1]) —
    /// quantized points claim to be codec-shaped, unlike
    /// `from_bedrock_points`. Lists over Horizon's 65,536
    /// index limit fail as `TooManyEntries` before Horizon
    /// construction: `MultiNoiseBiomeSource::new`
    /// identifier-normalises (allocating) every name before
    /// its index checks the length, so without this guard a
    /// malformed identifier late in an unindexable list
    /// would mask the limit as a decode error — the same
    /// masking `from_bedrock_points_with_names` guards.
    pub fn from_horizon_entries(
        entries: Vec<(HorizonParameterPoint, String)>,
    ) -> Result<Self, BedrockBiomeError> {
        reject_over_horizon_index_limit(entries.len())?;
        // Horizon's `identifier()` silently rewrites an
        // empty namespace (`:plains`) to `minecraft:plains`
        // before `validate` can see the caller's spelling;
        // the strict contract here is bare or exactly one
        // `minecraft:` prefix, so reject the empty-namespace
        // spelling with the exact input instead of letting
        // it resolve as plains.
        if let Some((_, name)) =
            entries.iter().find(|(_, name)| name.starts_with(':'))
        {
            return Err(BedrockBiomeError::UnknownBedrockBiome(
                name.clone(),
            ));
        }
        validate(
            MultiNoiseBiomeSource::new(entries)?,
            true,
            biome_params::BEDROCK_BIOME_NAMES,
        )
    }

    /// Source from Horizon's quantized import JSON
    /// (`[{"coordinates":[[min,max];6],"offset":long,
    /// "biome":id}]`) via
    /// `MultiNoiseBiomeSource::from_quantized_json`, then
    /// Bedrock-name-validated. NOT LIVE / scoped out of the
    /// G1 claim (module header): `#[cfg(test)]` only, absent
    /// from the production build, zero production callers,
    /// this file's tests only; future preset/datapack import
    /// boundary only, and promoting it requires removing the
    /// cfg in the same change as a real production caller.
    /// This is an
    /// import format, not
    /// a vanilla preset: whoever supplies the JSON supplies
    /// the data, and post-1.21.50 names are rejected.
    #[cfg(all(test, feature = "g1-tests"))] // NOT LIVE: retained body, tests only (header)
    fn from_quantized_json(json: &str) -> Result<Self, BedrockBiomeError> {
        // Same over-limit guard as the other construction
        // paths, before the empty-namespace scan below and
        // before Horizon construction identifier-normalises
        // every name: an over-limit list fails as Horizon's
        // own `TooManyEntries`, never masked by a malformed
        // or empty-namespace entry late in a list that
        // could never be indexed. (The JSON text itself is
        // already materialised by the caller; this bounds
        // the per-entry work after the parse.)
        // Same empty-namespace guard as
        // `from_horizon_entries`: Horizon's identifier
        // normalisation would rewrite `:plains` to
        // `minecraft:plains` unseen. Unparseable JSON is
        // left for Horizon's own decode error below.
        if let Ok(serde_json::Value::Array(entries)) =
            serde_json::from_str::<serde_json::Value>(json)
        {
            reject_over_horizon_index_limit(entries.len())?;
            for entry in &entries {
                if let Some(name) =
                    entry.get("biome").and_then(|v| v.as_str())
                {
                    if name.starts_with(':') {
                        return Err(
                            BedrockBiomeError::UnknownBedrockBiome(
                                name.to_owned(),
                            ),
                        );
                    }
                }
            }
        }
        validate(
            MultiNoiseBiomeSource::from_quantized_json(json)?,
            true,
            biome_params::BEDROCK_BIOME_NAMES,
        )
    }

    /// Number of parameter points in Horizon's index.
    /// `#[cfg(test)]`: zero production callers (the preset
    /// audit and tests only, incl. one `biome_params` test
    /// caller; production reads the searcher's
    /// `point_count`).
    #[cfg(all(test, feature = "g1-tests"))]
    pub(crate) fn point_count(&self) -> usize {
        self.inner.parameters().entries().len()
    }

    /// `(min, max)` of the points' offsets in Horizon's
    /// quantized units (offset x 10,000), read back from the
    /// constructed Horizon index — i.e. the offsets the search
    /// actually matches against 0, not the pre-conversion
    /// inputs. `None` only for an empty index, which
    /// construction already rejects. Audit hook for the
    /// preset/offset blocker: today
    /// `overworld().offset_range_quantized() == Some((0, 0))`
    /// because every generated point carries the unverified
    /// `BUILDER_OFFSET = 0.0` (see
    /// [`VANILLA_OFFSETS_TRANSCRIBED`]); a real preset landing
    /// must move this range and flip that constant together.
    /// `#[cfg(test)]`: sole caller is the cfg(test) preset
    /// audit (plus tests); zero production callers.
    #[cfg(all(test, feature = "g1-tests"))]
    fn offset_range_quantized(&self) -> Option<(i64, i64)> {
        let mut offsets = self
            .inner
            .parameters()
            .entries()
            .iter()
            .map(|(point, _)| point.offset);
        let first = offsets.next()?;
        Some(offsets.fold((first, first), |(lo, hi), offset| {
            (lo.min(offset), hi.max(offset))
        }))
    }

    /// How many points carry a nonzero quantized offset in
    /// Horizon's index. Zero for today's generated overworld
    /// list (blocker above); nonzero for a caller-supplied
    /// list whose offsets survived construction — offsets are
    /// preserved and searched, never dropped at this boundary
    /// (pinned by test). `#[cfg(test)]`: sole caller is the
    /// cfg(test) preset audit (plus tests); zero production
    /// callers.
    #[cfg(all(test, feature = "g1-tests"))]
    fn nonzero_offset_count(&self) -> usize {
        self.inner
            .parameters()
            .entries()
            .iter()
            .filter(|(point, _)| point.offset != 0)
            .count()
    }

    /// Per-worker climate-target searcher (Horizon
    /// `ClimateSearch`). Like vanilla's `Climate.RTree` and
    /// Horizon's search, it carries previous-result tie
    /// state across queries on this searcher: at an
    /// exact-fitness tie the previous winner holds (only a
    /// strictly smaller fitness replaces it), so query order
    /// on one searcher is observable exactly as in vanilla.
    /// Callers that must not carry tie state between walks
    /// use a fresh searcher or
    /// `BedrockBiomeSearcher::reset_previous`.
    pub fn searcher(&self) -> BedrockBiomeSearcher<'_> {
        BedrockBiomeSearcher {
            source: self,
            search: self.inner.parameters().searcher(),
        }
    }
}

/// Over-limit Bedrock point lists fail before per-point
/// work (G1): the length guard in
/// `from_bedrock_points_with_names` returns Horizon's own
/// `TooManyEntries`, so a corrupt or unmapped point late
/// in an unindexable list cannot mask it (and no formatted
/// name is allocated per point first).
#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_points_limit_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn over_limit_points_fail_as_too_many_entries_first() {
        let plains = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let mut points = vec![plains; 65_537];
        // Both defects would win if the per-point loop ran
        // first: NaN offset (ClimateOutOfBound is checked
        // before the id lookup) on an unmapped id.
        points[65_536].offset = f32::NAN;
        points[65_536].biome = i32::MAX;
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points(&points),
            Err(BedrockBiomeError::Horizon(BiomeError::Index(
                IndexError::TooManyEntries
            )))
        ));
    }

    #[test]
    fn over_limit_horizon_entries_fail_as_too_many_entries_before_validation() {
        // The pin above covers the Bedrock-points path.
        // The quantized Horizon-entries path needs its own
        // local guard: `MultiNoiseBiomeSource::new`
        // identifier-normalises every name before its index
        // checks the length, and `validate` runs only after
        // construction, so an over-limit list must fail as
        // Horizon's `TooManyEntries` even when its last
        // entry would fail validation twice over (unknown
        // Bedrock name and an offset past the fitness
        // bound) — and, below, even when that name is not a
        // well-formed identifier at all, which Horizon
        // construction alone would report as a decode error
        // masking the limit for a list that could never be
        // indexed anyway.
        let plains = (
            HorizonParameterPoint {
                coordinates: [horizon_world::worldgen::climate::Parameter::new(0, 0); 6],
                offset: 0,
            },
            "minecraft:plains".to_owned(),
        );
        let mut entries = vec![plains; 65_537];
        entries[65_536].0.offset = MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1;
        entries[65_536].1 = "minecraft:not_a_bedrock_biome".to_owned();
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(entries.clone()),
            Err(BedrockBiomeError::Horizon(BiomeError::Index(
                IndexError::TooManyEntries
            )))
        ));
        // Uppercase/space: not a valid registry identifier,
        // so Horizon's per-entry normalisation rejects it
        // before the index length check it precedes.
        entries[65_536].1 = "Minecraft:Not A Biome".to_owned();
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(entries),
            Err(BedrockBiomeError::Horizon(BiomeError::Index(
                IndexError::TooManyEntries
            )))
        ));
    }

    #[test]
    fn over_limit_quantized_json_fails_as_too_many_entries_first() {
        // The quantized-JSON import path is the third
        // construction path and needs the same guard: it
        // parses the entry array itself, so the limit is
        // checked on that array before the empty-namespace
        // scan and before Horizon construction
        // identifier-normalises every name. An over-limit
        // list must fail as `TooManyEntries` even when its
        // last entry is not a well-formed identifier at
        // all (Horizon construction alone would report a
        // decode error masking the limit) and even when
        // that entry uses the empty-namespace spelling
        // (the pre-scan alone would report it as
        // `UnknownBedrockBiome` masking the limit).
        let entry = "{\"coordinates\":[[0,0],[0,0],[0,0],[0,0],\
                     [0,0],[0,0]],\"offset\":0,\
                     \"biome\":\"minecraft:plains\"}";
        let mut json = String::with_capacity(entry.len() * 65_537 + 2);
        json.push('[');
        for i in 0..65_537 {
            if i > 0 {
                json.push(',');
            }
            json.push_str(entry);
        }
        json.push(']');
        for bad_name in ["Minecraft:Not A Biome", ":plains"] {
            let bad = format!(
                "{}{}]",
                &json[..json.len() - entry.len() - 1],
                entry.replace("minecraft:plains", bad_name)
            );
            assert!(matches!(
                BedrockBiomeSource::from_quantized_json(&bad),
                Err(BedrockBiomeError::Horizon(BiomeError::Index(
                    IndexError::TooManyEntries
                )))
            ), "last entry {bad_name:?}");
        }
        // Exactly at the limit the guard does not fire:
        // the same list one entry shorter constructs.
        let at_limit = format!("{}]", &json[..json.len() - entry.len() - 2]);
        let source =
            BedrockBiomeSource::from_quantized_json(&at_limit).unwrap();
        assert_eq!(source.point_count(), 65_536);
    }

    #[test]
    fn exactly_at_limit_points_construct_and_last_entry_searches() {
        // The pin above only proves 65_537 is rejected; an
        // off-by-one guard (`>=`) would pass it while
        // rejecting the largest list Horizon's index
        // accepts ("limited to 65536 entries", inclusive).
        // Exactly at the limit must construct with every
        // entry retained, and the last entry must be
        // searchable — not truncated to fit.
        let plains = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 1.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let mut points = vec![plains; 65_536];
        points[65_535] = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_DESERT,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&points).unwrap();
        assert_eq!(source.point_count(), 65_536);
        // Desert is the unique zero-fitness winner; every
        // plains point pays offset^2, so this only passes
        // if entry 65_535 survived construction.
        assert_eq!(
            source.searcher().find_climate([0.0; 6]).unwrap(),
            biome_params::BIOME_DESERT
        );
    }
}

/// `find_target_report` bound pins (G1): the report path
/// rejects an out-of-bound lane in ANY of the six lanes
/// (not just temperature, the only lane the corrupt-input
/// pin sets on a raw target) before searching, so the
/// primed previous-result tie state survives every
/// rejection; a lane exactly at the bound is searched.
#[cfg(all(test, feature = "g1-tests"))]
mod find_target_report_bound_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn report_rejects_each_lane_past_bound_and_keeps_primed_tie() {
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        // Desert index 0, plains index 1; temperature 0 is
        // an exact fitness tie (25_000_000 each).
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let set_lane = |target: &mut HorizonTargetPoint, lane: usize, value: i64| {
            match lane {
                0 => target.temperature = value,
                1 => target.humidity = value,
                2 => target.continentalness = value,
                3 => target.erosion = value,
                4 => target.depth = value,
                _ => target.weirdness = value,
            }
        };
        // Prime each winner in turn: after every rejected
        // report the tie must still follow the primed side,
        // so a search-then-reject (or reset-on-error) report
        // path cannot pass by tree order.
        for (prime_temp, winner, index) in [
            (-0.75, biome_params::BIOME_PLAINS, 1),
            (0.75, biome_params::BIOME_DESERT, 0),
        ] {
            let mut searcher = source.searcher();
            assert_eq!(
                searcher
                    .find_target_report(HorizonTargetPoint::from_values(
                        [prime_temp, 0.0, 0.0, 0.0, 0.0, 0.0],
                    ))
                    .unwrap()
                    .0,
                winner
            );
            for lane in 0..6 {
                for past in [
                    MAX_QUANTIZED_CLIMATE_MAGNITUDE + 1,
                    -MAX_QUANTIZED_CLIMATE_MAGNITUDE - 1,
                ] {
                    let mut bad = HorizonTargetPoint::from_values([0.0; 6]);
                    set_lane(&mut bad, lane, past);
                    assert!(
                        matches!(
                            searcher.find_target_report(bad),
                            Err(BedrockBiomeError::ClimateOutOfBound)
                        ),
                        "lane {lane} value {past}"
                    );
                    assert_eq!(
                        searcher
                            .find_target_report(
                                HorizonTargetPoint::from_values([0.0; 6]),
                            )
                            .unwrap(),
                        (winner, 25_000_000, index),
                        "tie after lane {lane} value {past}"
                    );
                }
            }
        }
        // Exactly at the bound is searched, not rejected:
        // distance 500_000_000 - 10_000 from the nearer span
        // edge, squared, on each side.
        let mut searcher = source.searcher();
        for (temp, winner, index) in [
            (MAX_QUANTIZED_CLIMATE_MAGNITUDE, biome_params::BIOME_DESERT, 0),
            (-MAX_QUANTIZED_CLIMATE_MAGNITUDE, biome_params::BIOME_PLAINS, 1),
        ] {
            let mut edge = HorizonTargetPoint::from_values([0.0; 6]);
            edge.temperature = temp;
            assert_eq!(
                searcher.find_target_report(edge).unwrap(),
                (winner, 249_990_000_100_000_000, index)
            );
        }
    }

    #[test]
    fn report_at_bound_is_inclusive_in_every_lane() {
        // The pin above proves past-bound rejection in all
        // six lanes but at-bound acceptance only for
        // temperature. The bound is one inclusive range for
        // every lane: a lane exactly at either edge must be
        // searched (not rejected by a stricter per-lane
        // check), with the edge lane's squared distance in
        // the reported fitness. Both points share the
        // full [-1, 1] span in lanes 1..6, so an at-bound
        // non-temperature lane adds the same
        // (500_000_000 - 10_000)^2 to both and the
        // temperature tie at 0 still decides by priming.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let set_lane = |target: &mut HorizonTargetPoint, lane: usize, value: i64| {
            match lane {
                0 => target.temperature = value,
                1 => target.humidity = value,
                2 => target.continentalness = value,
                3 => target.erosion = value,
                4 => target.depth = value,
                _ => target.weirdness = value,
            }
        };
        let edge_fitness = 249_990_000_100_000_000 + 25_000_000;
        for lane in 1..6 {
            for edge in [
                MAX_QUANTIZED_CLIMATE_MAGNITUDE,
                -MAX_QUANTIZED_CLIMATE_MAGNITUDE,
            ] {
                // Prime plains, then the at-bound lane must
                // search and keep the primed tie winner at
                // the exact shared fitness.
                let mut searcher = source.searcher();
                assert_eq!(
                    searcher
                        .find_target_report(HorizonTargetPoint::from_values(
                            [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0],
                        ))
                        .unwrap()
                        .0,
                    biome_params::BIOME_PLAINS
                );
                let mut target = HorizonTargetPoint::from_values([0.0; 6]);
                set_lane(&mut target, lane, edge);
                assert_eq!(
                    searcher.find_target_report(target).unwrap(),
                    (biome_params::BIOME_PLAINS, edge_fitness, 1),
                    "lane {lane} at bound {edge}"
                );
            }
        }
    }

    #[test]
    fn report_at_bound_corner_all_lanes_searches_exactly() {
        // At-bound acceptance above sets one lane at a
        // time. The bound is per lane, not an aggregate
        // magnitude cap, so the corner with ALL six lanes
        // at the bound must also search — and it is the
        // largest fitness the bound admits: every lane is
        // 500_000_000 - 10_000 from the winner's nearer
        // span edge, so fitness is exactly
        // 6 * 249_990_000_100_000_000 with no overflow or
        // saturation. Temperature's sign alone picks the
        // winner (the other five spans are shared full
        // spans), at its own index.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let hi = MAX_QUANTIZED_CLIMATE_MAGNITUDE;
        for (lanes, winner, index) in [
            ([hi; 6], biome_params::BIOME_DESERT, 0),
            ([-hi; 6], biome_params::BIOME_PLAINS, 1),
            ([hi, -hi, -hi, -hi, -hi, -hi],
             biome_params::BIOME_DESERT, 0),
            ([-hi, hi, hi, hi, hi, hi],
             biome_params::BIOME_PLAINS, 1),
        ] {
            let mut target = HorizonTargetPoint::from_values([0.0; 6]);
            target.temperature = lanes[0];
            target.humidity = lanes[1];
            target.continentalness = lanes[2];
            target.erosion = lanes[3];
            target.depth = lanes[4];
            target.weirdness = lanes[5];
            let mut searcher = source.searcher();
            assert_eq!(searcher.point_count(), 2);
            assert_eq!(
                searcher.find_target_report(target).unwrap(),
                (winner, 1_499_940_000_600_000_000, index),
                "corner {lanes:?}"
            );
        }
    }
}

/// Per-worker searcher: Horizon `ClimateSearch<String>` with
/// Bedrock id translation on the winner. Holds Horizon's own
/// index (not a copied entry list) so fitness/index reporting
/// and previous-result reset need no duplicate entries in the
/// caller: `biome_params::BiomeSearcher`'s retained
/// `Arc<[(HorizonParameterPoint, i32)]>` copy and its reporting
/// loop are deleted (G1 integrator wiring); it delegates to
/// [`Self::find_target_report`] / `Self::reset_previous` /
/// [`Self::point_count`], so Horizon's index is the sole entry
/// list on this path — no duplicate remains in the caller
/// (module header for the grep-verified line refs).
#[derive(Debug)]
pub struct BedrockBiomeSearcher<'a> {
    /// Sole owner of the index and the name table (G1
    /// single-owner): the searcher holds no duplicate
    /// `index`/`names` fields of its own — winners resolve
    /// through `source.names` only (a nether searcher's
    /// source is [`BedrockBiomeSource::nether`], so it can
    /// never consult the overworld table), and reporting /
    /// reset read `source.inner.parameters()`.
    source: &'a BedrockBiomeSource,
    search: ClimateSearch<'a, String>,
}

impl<'a> BedrockBiomeSearcher<'a> {
    /// The shared source this searcher answers from, for
    /// building a fresh searcher (own tie state) over the
    /// same index — the cached-definition seam in
    /// `biome_params::BiomeSearcher::
    /// from_horizon_points_cached`.
    pub fn source_ref(&self) -> &'a BedrockBiomeSource {
        self.source
    }

    /// Winning Bedrock biome id for a quantized Horizon
    /// target. Horizon's `ClimateSearch` previous-result
    /// leaf is preserved across queries (vanilla
    /// `Climate.RTree` behaviour, and the contract the live
    /// `biome_params::BiomeSearcher` caller documents and
    /// pins: primed winners hold exact ties, a cave `None`
    /// still advances the state, `reset_previous` clears
    /// it). Resetting here before every query silently
    /// changed tie winners versus vanilla/Horizon — real
    /// exact ties exist in the generated list (cave
    /// depth/erosion crossovers) — so no reset happens on
    /// the query path; only an explicit
    /// `Self::reset_previous` clears the state. This is
    /// the one place `find_climate` / quart / cave queries
    /// funnel through; `find_target_report` likewise.
    fn find_target(&mut self, target: HorizonTargetPoint) -> Result<i32, BedrockBiomeError> {
        // Rejected before the search, so a bad target
        // leaves the previous-result tie state untouched.
        check_target_within_bound(target)?;
        bedrock_id_in(self.source.names, self.search.find(target)?)
    }

    /// Winning `(Bedrock biome id, fitness, point index)` for a
    /// quantized Horizon target — the exact reporting contract
    /// `biome_params::BiomeSearcher::find` exposes today, served
    /// from Horizon's own index entries instead of a caller-side
    /// copy: the winner decision is Horizon's search with
    /// its previous-result tie state intact, as in vanilla
    /// (see the private `find_target`); fitness/index are
    /// then the minimum
    /// `(fitness, index)` among entries naming the winning biome
    /// (equal to the global minimum fitness the search found;
    /// the index names a point of the returned biome at that
    /// fitness, not necessarily the exact leaf Horizon picked).
    /// Entry names were validated at construction and are
    /// identifier-normalised, so name equality is biome-id
    /// equality. Out-of-bound targets are rejected before
    /// the search, leaving tie state untouched, as in
    /// `find_target`.
    pub fn find_target_report(
        &mut self,
        target: HorizonTargetPoint,
    ) -> Result<(i32, i64, usize), BedrockBiomeError> {
        check_target_within_bound(target)?;
        let winner_name = self.search.find(target)?.clone();
        let winner = bedrock_id_in(self.source.names, &winner_name)?;
        let (fitness, index) = self
            .source
            .inner
            .parameters()
            .winning_point_report(&winner_name, target)
            .map_err(BedrockBiomeError::Index)?;
        Ok((winner, fitness, index))
    }

    /// Clear the previous-result tie state (fresh Horizon
    /// searcher over the same index), so the next
    /// equal-fitness tie resolves in Horizon's tree order
    /// exactly as a brand-new searcher would. Queries do
    /// NOT do this themselves — vanilla/Horizon tie state
    /// carries across queries until this explicit reset
    /// (`biome_params` delegates to it).
    ///
    /// Per-chunk / trim contract for the integrator (this
    /// lane does not wire the caller): callable at any chunk
    /// or trim boundary — before the first query, between
    /// chunks, repeatedly (idempotent), and after a rejected
    /// out-of-bound query. It touches only the tie state:
    /// the index, name table and `point_count` are unchanged,
    /// non-tie winners are unchanged, and the next query
    /// answers exactly as a brand-new
    /// [`BedrockBiomeSource::searcher`] would. Pinned by
    /// `reset_previous_is_idempotent_per_chunk_trim_boundary`
    /// and, under every cache-insertion permutation of a
    /// three-way tie, by
    /// `reset_previous_makes_three_way_tie_permuted_insertion_invariant`.
    /// Mixed reset/trim boundaries across repeated permuted
    /// epochs are pinned by
    /// `reset_previous_and_trim_idempotent_across_permuted_insertion_epochs`.
    pub(crate) fn reset_previous(&mut self) {
        self.search.reset_previous();
    }

    /// Reset-on-trim hook: the caller MUST call this, in the
    /// same operation that trims/clears a result cache this
    /// searcher fed, on every such searcher (surface and cave
    /// searchers are separate instances — trimming one cache
    /// does not reset the other). Without it, the first
    /// post-trim cache miss inherits the previous-result tie
    /// state primed by whatever pre-trim queries happened to
    /// run last, so the same quart can resolve an exact tie
    /// differently depending on pre-trim insertion/query
    /// order or which thread primed the searcher. With it,
    /// post-trim answers equal a brand-new searcher's,
    /// regardless of pre-trim order; within the new cache
    /// epoch vanilla previous-result tie behaviour is
    /// unchanged. Idempotent; touches only the tie state.
    /// Pinned by
    /// `cache_trim_reset_makes_tie_permuted_insertion_invariant`
    /// and, for the surface+cave pair, by
    /// `on_cache_trim_resets_surface_and_cave_searchers_idempotently`.
    /// Interleaving it with `reset_previous` at repeated
    /// boundaries stays idempotent under every permuted
    /// insertion epoch (same mixed-boundary pin as above).
    /// Priming through any entry point (`find_climate`,
    /// `find_target_report`, quart, cave) in any order is
    /// likewise erased: post-trim answers through every
    /// entry point equal a fresh searcher's, pinned by
    /// `on_cache_trim_invariant_across_entry_point_priming_permutations`.
    pub fn on_cache_trim(&mut self) {
        self.reset_previous();
    }

    /// Number of parameter points in Horizon's index.
    pub fn point_count(&self) -> usize {
        self.source.inner.parameters().entries().len()
    }

    /// Winning Bedrock biome id for raw 6-D climate
    /// `[temperature, humidity, continentalness, erosion,
    /// depth, weirdness]` (see
    /// `biome_params::climate_target`). The f64 -> f32
    /// narrowing is the one vanilla does before Horizon's
    /// `TargetPoint::from_values` quantization, matching the
    /// deleted local searcher this replaced. Exact-fitness
    /// ties follow Horizon's previous-result state, as in
    /// vanilla (see `find_target`); a rejected lane leaves
    /// that state untouched.
    pub fn find_climate(&mut self, climate: [f64; 6]) -> Result<i32, BedrockBiomeError> {
        // Finite check before quantization: a NaN lane would
        // otherwise quantize to a 0 centre claim and silently
        // answer some biome for a corrupt sample.
        if climate.iter().any(|v| !unquantized_within_bound(*v as f32)) {
            return Err(BedrockBiomeError::ClimateOutOfBound);
        }
        self.find_target(HorizonTargetPoint::from_values(climate.map(|v| v as f32)))
    }

    /// Winning Bedrock biome id at a climate/depth, cave or
    /// surface — the biome vanilla tells for that quart cell:
    /// the winner *at that depth*, which for an arbitrary
    /// point list need not be the depth-0 surface winner
    /// `worldgen::ChunkData::biome_at_y` falls back to on a
    /// `None` `cave_quarts` cell. Honest scope: with today's
    /// generated overworld list that fallback is already
    /// output-equivalent — every surface point is duplicated
    /// at depth 0 and 1 with identical other spans/offset
    /// (`biome_params::add_surface_biome`), so the depth term
    /// is the same additive constant for every surface biome
    /// and surface ordering at any depth equals depth-0
    /// ordering (pinned in
    /// `cave_quart_cells_decode_to_winner_at_depth_not_surface_at_zero`).
    /// This API is therefore the correct general decode, not
    /// a proven production-output fix. NOT LIVE yet: no
    /// production caller in this lane (edit scope is this
    /// file only), so this is private — only
    /// `cave_bedrock_id_at_climate` below and this file's
    /// tests call it; re-`pub`-ing requires the integrator
    /// wiring a real caller in the same change. The
    /// integrator routes the cave-quarts
    /// fill / `biome_at_y` fallback through this (via
    /// `biome_params`) before claiming it live; until then
    /// `cave_bedrock_id_at_climate` below keeps its exact
    /// cave-only contract for feature gating. Non-finite /
    /// out-of-bound climate or depth lanes error via
    /// `find_climate`, never decode as depth 0.
    fn quart_bedrock_id_at_climate(
        &mut self,
        climate5: [f64; 5],
        depth: f64,
    ) -> Result<i32, BedrockBiomeError> {
        self.find_climate(biome_params::climate_target(climate5, depth))
    }

    /// Cave biome id at a climate/depth, or `None` when the
    /// winning point is a surface biome — the same vanilla
    /// depth competition `Gen::cave_biome_at` filters today.
    /// `None` means "no cave winner", never "tell the
    /// depth-0 surface biome": the told biome for the cell
    /// is [`Self::quart_bedrock_id_at_climate`] at the same
    /// climate/depth.
    pub fn cave_bedrock_id_at_climate(
        &mut self,
        climate5: [f64; 5],
        depth: f64,
    ) -> Result<Option<i32>, BedrockBiomeError> {
        let winner = self.quart_bedrock_id_at_climate(climate5, depth)?;
        Ok(is_cave_biome(winner).then_some(winner))
    }

    /// Surface-column biome id at a climate and the
    /// caller-computed surface depth — the module entry
    /// for `Gen::column_with_height`, replacing its
    /// hardcoded depth `0.0`: `depth` is required, with
    /// no default, and must be the real vanilla depth at
    /// the surface quart
    /// (`biome_params::depth_at(surface_y, offset)`, the
    /// offset from the density column, as the cave entry
    /// above already receives). Depth `0.0` is searched
    /// only when the caller actually computed it, never
    /// substituted here. The winner is the biome vanilla
    /// tells at that depth (cave competition included,
    /// as in [`Self::quart_bedrock_id_at_climate`]); use
    /// [`Self::cave_bedrock_id_at_climate`] for the
    /// cave-only filter. Non-finite / out-of-bound
    /// climate or depth lanes error via `find_climate`
    /// and leave the previous-result tie state
    /// untouched. NOT LIVE until the integrator routes
    /// the column query (via `biome_params`) through
    /// this entry with the real depth in place of the
    /// `0.0` literal; this lane edits this file only.
    /// Demoted 2026-12-17 to cfg(test) private (zero
    /// callers outside this file's tests).
    #[cfg(all(test, feature = "g1-tests"))]
    fn surface_bedrock_id_at_climate(
        &mut self,
        climate5: [f64; 5],
        depth: f64,
    ) -> Result<i32, BedrockBiomeError> {
        self.quart_bedrock_id_at_climate(climate5, depth)
    }
}

/// Surface-entry depth-forwarding pin (G1): the surface
/// entry searches at the caller's depth, never a
/// hardcoded `0.0`, and rejects a non-finite depth
/// instead of decoding it as depth `0`.
#[cfg(all(test, feature = "g1-tests"))]
mod surface_bedrock_id_at_climate_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn surface_entry_forwards_caller_depth_not_hardcoded_zero() {
        // Depth alone splits the two points: plains claims
        // depth 0, desert depth 1, every other axis full.
        // A surface entry that dropped the caller's depth
        // for a hardcoded 0.0 would answer plains at both
        // depths; forwarding answers desert at depth 1.
        let mk = |depth: Span, biome: i32| ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(),
                    Span::full(), depth, Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::point(0.0), biome_params::BIOME_PLAINS),
            mk(Span::point(1.0), biome_params::BIOME_DESERT),
        ]).unwrap();
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.surface_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.surface_bedrock_id_at_climate([0.0; 5], 1.0).unwrap(),
            biome_params::BIOME_DESERT
        );
        // A corrupt depth errors; it never reads as the
        // depth-0 surface winner, and the searcher stays
        // usable afterwards.
        assert!(matches!(
            searcher.surface_bedrock_id_at_climate([0.0; 5], f64::NAN),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        assert_eq!(
            searcher.surface_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_PLAINS
        );
    }
}

/// The minimum-`(fitness, index)` winning-point report is owned by
/// Horizon's climate index (`ClimateIndex::winning_point_report`,
/// fail-closed as `IndexError::NoResult`); the rescan that lived here
/// is deleted.

/// Cross-API tie-state pins for [`BedrockBiomeSearcher`]
/// (G1): every entry point shares the one Horizon
/// previous-result state, in both directions.
#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_biome_searcher_shared_tie_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn report_and_cave_priming_carry_into_other_entry_points() {
        // Desert is listed first, so a fresh searcher gives
        // it the temperature-0 exact tie; plains primed as
        // the unique winner at -0.75 must then hold that
        // tie through whichever entry point asks next. The
        // existing pins prime via `find_climate` and read
        // the tie via `find_target_report`; this pins the
        // reverse directions, so a `find_target_report` (or
        // cave query) that searched on a throwaway fresh
        // searcher instead of the shared state would fail.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ]).unwrap();
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        assert_eq!(
            source.searcher().find_climate([0.0; 6]).unwrap(),
            biome_params::BIOME_DESERT
        );
        // Prime via the report API; the plain climate query
        // and the cave query (surface winner, so `None`)
        // must both observe plains holding the tie.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_target_report(
                HorizonTargetPoint::from_values([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0])
            ).unwrap(),
            (biome_params::BIOME_PLAINS, 0, 1)
        );
        assert_eq!(
            searcher.find_climate([0.0; 6]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            None
        );
        // Prime via a cave `None` (plains unique winner);
        // the report API must name plains at the tie.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.cave_bedrock_id_at_climate(
                [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0
            ).unwrap(),
            None
        );
        assert_eq!(
            searcher.find_target_report(tie).unwrap(),
            (biome_params::BIOME_PLAINS, 25_000_000, 1)
        );
        // One reset clears the shared state for every
        // entry point: the tie is desert's again.
        searcher.reset_previous();
        assert_eq!(
            searcher.find_target_report(tie).unwrap(),
            (biome_params::BIOME_DESERT, 25_000_000, 0)
        );
        assert_eq!(
            searcher.find_climate([0.0; 6]).unwrap(),
            biome_params::BIOME_DESERT
        );
    }
}

/// `find_target_report` index pins (G1): the reported
/// index is the minimum `(fitness, index)` among points
/// naming the winning biome, not that biome's first entry.
#[cfg(all(test, feature = "g1-tests"))]
mod find_target_report_index_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn report_absent_winner_fails_closed_not_panic_or_substitute() {
        // The winner always comes from the same index, so
        // absence is unreachable through the searcher; the
        // index-owned reporting method itself must still
        // fail closed (Index/NoResult) on a list naming
        // only other biomes, never panic and never report
        // another biome's point.
        let target = HorizonTargetPoint::from_values([0.0; 6]);
        use horizon_world::worldgen::climate::{ClimateIndex, Parameter};
        let desert_only = ClimateIndex::new(vec![(
            HorizonParameterPoint {
                coordinates: [Parameter::new(0, 0); 6],
                offset: 0,
            },
            "minecraft:desert".to_owned(),
        )])
        .unwrap();
        assert_eq!(
            desert_only.winning_point_report(&"minecraft:plains".to_owned(), target),
            Err(IndexError::NoResult)
        );
        assert_eq!(
            desert_only.winning_point_report(&"minecraft:desert".to_owned(), target),
            Ok((0, 0))
        );
    }

    #[test]
    fn report_index_is_best_point_of_winning_biome_not_its_first() {
        // Plains appears three times: first far from the
        // target, then twice exactly on it (indices 2 and
        // 3), with a nearer-but-not-exact desert interleaved
        // at index 1. At temperature 0 plains is the unique
        // winning biome at fitness 0, so the report must
        // name index 2 — the smallest index among plains
        // points at that fitness. A first-entry-of-biome
        // report would name index 0 at fitness 25_000_000,
        // and a last-best report would name index 3.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_PLAINS),
            mk(Span::new(0.1, 0.2), biome_params::BIOME_DESERT),
            mk(Span::new(0.0, 0.0), biome_params::BIOME_PLAINS),
            mk(Span::new(0.0, 0.0), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        assert_eq!(
            source
                .searcher()
                .find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_PLAINS, 0, 2)
        );
    }

    #[test]
    fn report_at_exact_tie_names_primed_winner_and_its_best_point() {
        // The index pin above has a unique winning biome.
        // At an exact cross-biome tie the report must name
        // the biome Horizon's previous-result state picks,
        // and that biome's own best point — not the global
        // minimum `(fitness, index)` across biomes (index 0
        // here) and not the winning biome's first entry
        // (index 1, fitness 225_000_000). Desert index 0
        // and plains index 2 are both 5000 quantized units
        // from temperature 0; plains index 1 is 15000 away.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-2.0, -1.5), biome_params::BIOME_PLAINS),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        // Fresh searcher: tree order picks desert at the tie.
        assert_eq!(
            source.searcher().find_target_report(tie).unwrap(),
            (biome_params::BIOME_DESERT, 25_000_000, 0)
        );
        // Prime plains as the unique winner at -0.75 (its
        // index-2 point is exact there); the same tie now
        // reports plains at its best point, index 2, with
        // the shared tie fitness.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.find_target_report(tie).unwrap(),
            (biome_params::BIOME_PLAINS, 25_000_000, 2)
        );
    }

    #[test]
    fn report_index_ranks_by_offset_inclusive_fitness() {
        // Fitness is span distance squared PLUS offset
        // squared, so the winning biome's reported point
        // need not be its span-nearest point: plains index
        // 0 sits exactly on temperature 0 but carries
        // offset 0.3 (fitness 3000^2), while plains index 1
        // is 0.1 off in temperature with no offset
        // (fitness 1000^2). Desert is farther still, so
        // plains wins uniquely and the report must name
        // index 1; a span-only ranking would name index 0.
        let mk = |temp: Span, offset: f32, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset,
            biome,
        };
        let target = HorizonTargetPoint::from_values([0.0; 6]);
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.0, 0.0), 0.3, biome_params::BIOME_PLAINS),
            mk(Span::new(0.1, 0.2), 0.0, biome_params::BIOME_PLAINS),
            mk(Span::new(0.5, 1.0), 0.0, biome_params::BIOME_DESERT),
        ])
        .unwrap();
        assert_eq!(
            source.searcher().find_target_report(target).unwrap(),
            (biome_params::BIOME_PLAINS, 1_000_000, 1)
        );
        // Equal totals reached differently — exact span
        // with offset 0.1 vs 0.1 span distance with no
        // offset, both fitness 1000^2 — break by index
        // alone, whichever composition comes first; no
        // preference for the exact-span point.
        for plains in [
            [mk(Span::new(0.0, 0.0), 0.1, biome_params::BIOME_PLAINS),
             mk(Span::new(0.1, 0.2), 0.0, biome_params::BIOME_PLAINS)],
            [mk(Span::new(0.1, 0.2), 0.0, biome_params::BIOME_PLAINS),
             mk(Span::new(0.0, 0.0), 0.1, biome_params::BIOME_PLAINS)],
        ] {
            let source = BedrockBiomeSource::from_bedrock_points(&[
                plains[0],
                mk(Span::new(0.5, 1.0), 0.0, biome_params::BIOME_DESERT),
                plains[1],
            ])
            .unwrap();
            assert_eq!(
                source.searcher().find_target_report(target).unwrap(),
                (biome_params::BIOME_PLAINS, 1_000_000, 0)
            );
        }
    }

    #[test]
    fn cave_primed_searcher_surface_tie_has_no_stale_cave_leak() {
        // Cave-to-surface transition on one primed searcher:
        // lush caves (listed first, humidity [0.8, 1.0]) wins
        // uniquely at humidity 0.9, but at temperature 0 /
        // humidity 0 it is strictly worse (8000^2) than the
        // desert/plains exact surface tie (5000^2 each), so
        // Horizon's previous-result leaf must not leak the
        // stale cave winner into that tie: it resolves
        // exactly as a fresh searcher's surface tie, through
        // both the report and cave-filter entry points. The
        // state must then have advanced to that surface
        // winner: at humidity 0.3 all three points tie
        // exactly (5000^2 each; lush is 0.5 from its span),
        // and the surface winner -- not the earlier cave
        // prime -- holds it, so the cave filter answers
        // `None` there too.
        let mk = |temp: Span, humidity: Span, biome: i32| ParameterPoint {
            spans: [temp, humidity, Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::full(), Span::new(0.8, 1.0), BIOME_LUSH_CAVES),
            mk(Span::new(0.5, 1.0), Span::full(),
               biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), Span::full(),
               biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let surface_tie = HorizonTargetPoint::from_values([0.0; 6]);
        let fresh = source.searcher().find_target_report(surface_tie).unwrap();
        assert_eq!(fresh.1, 5000 * 5000);
        assert!(
            fresh.0 == biome_params::BIOME_DESERT
                || fresh.0 == biome_params::BIOME_PLAINS,
            "fresh surface tie must not name the cave: {fresh:?}"
        );
        assert!(!is_cave_biome(fresh.0));

        let mut searcher = source.searcher();
        for round in 0..2 {
            // Prime with the cave winner itself (unique,
            // fitness 0 against the surfaces' 5000^2).
            assert_eq!(
                searcher
                    .cave_bedrock_id_at_climate([0.0, 0.9, 0.0, 0.0, 0.0], 0.0)
                    .unwrap(),
                Some(BIOME_LUSH_CAVES),
                "round {round} cave prime"
            );
            assert_eq!(
                searcher
                    .quart_bedrock_id_at_climate([0.0, 0.9, 0.0, 0.0, 0.0], 0.0)
                    .unwrap(),
                BIOME_LUSH_CAVES,
                "round {round} cave prime quart"
            );
            // The surface tie picks the fresh surface winner,
            // identically (id, fitness, index) -- no stale
            // cave leak -- and repeats stably.
            assert_eq!(
                searcher.find_target_report(surface_tie).unwrap(),
                fresh,
                "round {round} surface tie after cave prime"
            );
            assert_eq!(
                searcher.find_climate([0.0; 6]).unwrap(),
                fresh.0,
                "round {round} surface tie repeat"
            );
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                None,
                "round {round} cave filter at surface tie"
            );
            // State advanced past the cave: the exact
            // cave-inclusive tie at humidity 0.3 is held by
            // the surface winner, not the earlier cave prime.
            assert_eq!(
                searcher
                    .cave_bedrock_id_at_climate([0.0, 0.3, 0.0, 0.0, 0.0], 0.0)
                    .unwrap(),
                None,
                "round {round} cave-inclusive tie after surface tie"
            );
            assert_eq!(
                searcher
                    .quart_bedrock_id_at_climate([0.0, 0.3, 0.0, 0.0, 0.0], 0.0)
                    .unwrap(),
                fresh.0,
                "round {round} cave-inclusive tie winner"
            );
        }

        // Exactness controls on a separate searcher, so the
        // pins above cannot be a surface-priority band: one
        // quantized humidity unit short of the tie the cave
        // still loses to the surface tie after a cave prime,
        // and one unit past it the cave wins strictly even
        // though the surfaces still tie each other.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher
                .cave_bedrock_id_at_climate([0.0, 0.9, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(
            searcher
                .cave_bedrock_id_at_climate([0.0, 0.2999, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            None,
            "one unit short of the tie: surface tie, no cave leak"
        );
        assert_eq!(
            searcher
                .quart_bedrock_id_at_climate([0.0, 0.2999, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            fresh.0
        );
        assert_eq!(
            searcher
                .cave_bedrock_id_at_climate([0.0, 0.9, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(
            searcher
                .cave_bedrock_id_at_climate([0.0, 0.3001, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            Some(BIOME_LUSH_CAVES),
            "one unit past the tie: cave wins strictly"
        );
    }

}

/// Cave id<->name round-trip pins for the cave searcher
/// above (G1 wave3). Scope, honestly: these pin only that
/// each cave Bedrock id and its Java name resolve to each
/// other through every table/helper the cave chain touches
/// and through the searcher itself (id -> `minecraft:<name>`
/// entry -> Horizon winner name -> id, and the reverse via
/// a Horizon entry named directly). They add no gameplay
/// spawning and do not merge the separate surface/cave
/// searchers (module header) — a cave winner naming
/// correctly is not a claim that anything spawns in it.
#[cfg(all(test, feature = "g1-tests"))]
mod cave_searcher_round_trip_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};
    use horizon_world::worldgen::climate::Parameter;

    /// Single-owner pin: `CAVE_BIOMES` is the one cave
    /// id<->name table in this module, so it must be
    /// bijective (each id and each bare name exactly
    /// once), round-trip in both directions through
    /// `cave_biome_name` / `cave_biome_id` (bare and one
    /// `minecraft:` prefix, strict otherwise), and agree
    /// pair-for-pair with every other table/helper the
    /// cave chain touches — the still-duplicated
    /// `biome_params` / `worldgen` copies included, which
    /// this lane cannot delete (section at the top of the
    /// file). The predicate, the derived id set and the
    /// name lookup must also be the same set on every id,
    /// not just the three cave ids.
    #[test]
    fn cave_biomes_single_owner_round_trip_and_bijectivity() {
        assert_eq!(CAVE_BIOMES.len(), 3);
        assert_eq!(
            CAVE_BIOME_IDS,
            [CAVE_BIOMES[0].0, CAVE_BIOMES[1].0, CAVE_BIOMES[2].0],
            "derived id set must be the owner table's ids, in order"
        );
        for (id, name) in CAVE_BIOMES {
            // Bijectivity within the owner table.
            assert_eq!(
                CAVE_BIOMES.iter().filter(|(entry_id, _)| *entry_id == id).count(),
                1,
                "cave id {id} carried more than once"
            );
            assert_eq!(
                CAVE_BIOMES
                    .iter()
                    .filter(|(_, entry_name)| *entry_name == name)
                    .count(),
                1,
                "cave name {name:?} carried more than once"
            );
            assert!(!name.is_empty() && !name.contains(':'), "{name:?} must be bare");
            // Round trip through the owner lookups, both
            // directions and composed, bare and prefixed.
            assert_eq!(cave_biome_name(id), Some(name), "{name}");
            assert_eq!(cave_biome_id(name), Some(id), "{name}");
            assert_eq!(
                cave_biome_id(&format!("minecraft:{name}")),
                Some(id),
                "minecraft:{name}"
            );
            assert_eq!(
                cave_biome_id(cave_biome_name(id).unwrap()),
                Some(id),
                "{name} id->name->id"
            );
            assert_eq!(
                cave_biome_name(cave_biome_id(name).unwrap()),
                Some(name),
                "{name} name->id->name"
            );
            // Strictness: no normalisation beyond one prefix.
            for bad in [
                format!("minecraft:minecraft:{name}"),
                format!("{name} "),
                format!(" {name}"),
                name.to_uppercase(),
                format!("foo:{name}"),
            ] {
                assert_eq!(cave_biome_id(&bad), None, "{bad:?}");
            }
            // Agreement with every other cave table/helper:
            // exactly this pair, exactly once, each way.
            for table in [
                biome_params::BEDROCK_BIOME_NAMES,
                biome_params::BEDROCK_DEFINITION_BIOMES,
            ] {
                assert_eq!(
                    table.iter().filter(|pair| **pair == (id, name)).count(),
                    1,
                    "{name} exact pair"
                );
                assert_eq!(
                    table.iter().filter(|(entry_id, _)| *entry_id == id).count(),
                    1,
                    "{name} id entries"
                );
                assert_eq!(
                    table.iter().filter(|(_, entry_name)| *entry_name == name).count(),
                    1,
                    "{name} name entries"
                );
            }
            assert_eq!(
                biome_params::bedrock_definition_name(id),
                Some(name),
                "{name}"
            );
            assert_eq!(
                biome_params::bedrock_definition_id(name),
                Some(id),
                "{name}"
            );
            assert_eq!(surface_biome_name(id), Some(name), "{name}");
            assert_eq!(biome_params::java_name_for_bedrock_id(id), Some(name));
            assert_eq!(biome_params::bedrock_id_for_java_name(name), Some(id));
            assert_eq!(crate::worldgen::biome_name(id), Some(name), "{name}");
            assert!(
                !biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .any(|(entry_id, entry_name)| *entry_id == id || *entry_name == name),
                "{name} must not be in the nether table"
            );
        }
        // The cave rows of the wider tables are exactly the
        // owner table, in order — no fourth cave row, none
        // missing, none renamed.
        for table in [
            biome_params::BEDROCK_BIOME_NAMES,
            biome_params::BEDROCK_DEFINITION_BIOMES,
        ] {
            let cave_rows: Vec<(i32, &str)> = table
                .iter()
                .copied()
                .filter(|(id, _)| is_cave_biome(*id))
                .collect();
            assert_eq!(cave_rows, CAVE_BIOMES.to_vec(), "cave rows drifted");
        }
        // Predicate / derived set / name lookup are one set
        // on every plausible id plus the extremes, and any
        // name the lookup yields resolves back to its id.
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            assert_eq!(
                is_cave_biome(id),
                cave_biome_name(id).is_some(),
                "predicate vs name lookup on id {id}"
            );
            assert_eq!(
                is_cave_biome(id),
                CAVE_BIOME_IDS.contains(&id),
                "predicate vs derived set on id {id}"
            );
            if let Some(name) = cave_biome_name(id) {
                assert_eq!(cave_biome_id(name), Some(id), "id {id} name {name}");
            }
        }
        // Non-cave names never resolve through the cave
        // lookup, prefixed or not.
        for name in ["plains", "minecraft:plains", "meadow", "stony_peaks",
                     "mangrove_swamp", "", "minecraft:"] {
            assert_eq!(cave_biome_id(name), None, "{name:?}");
        }
    }

    #[test]
    fn rejected_quart_and_cave_lanes_leave_primed_tie_untouched() {
        // Lane-by-lane rejection pin for the quart/cave API:
        // existing pins cover a NaN depth and a NaN
        // temperature only, so a bound check that skipped
        // e.g. the ridges lane (climate5[4] -> weirdness)
        // would silently decode that corrupt sample as a
        // centre claim. Every climate5 lane and the depth
        // argument must error on BOTH entry points (a cave
        // `Ok(None)` would mask the corruption as "no cave
        // winner"), and none of the rejected queries may
        // search: the primed previous-result tie state must
        // survive them all.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        // Desert listed first wins the temperature-0 exact
        // tie on a fresh searcher; plains primed as unique
        // winner holds that tie (vanilla previous-result).
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ]).unwrap();
        assert_eq!(
            source.searcher().quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_DESERT
        );
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([-0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            None,
            "plains unique winner primes the tie state"
        );
        for lane in 0..5 {
            for bad in [f64::NAN, f64::INFINITY, 1e30] {
                let mut climate5 = [0.0; 5];
                climate5[lane] = bad;
                assert!(matches!(
                    searcher.quart_bedrock_id_at_climate(climate5, 0.0),
                    Err(BedrockBiomeError::ClimateOutOfBound)
                ), "quart lane {lane} value {bad}");
                assert!(matches!(
                    searcher.cave_bedrock_id_at_climate(climate5, 0.0),
                    Err(BedrockBiomeError::ClimateOutOfBound)
                ), "cave lane {lane} value {bad}");
            }
        }
        for bad_depth in [f64::NAN, f64::NEG_INFINITY, -1e30] {
            assert!(matches!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], bad_depth),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "quart depth {bad_depth}");
            assert!(matches!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], bad_depth),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "cave depth {bad_depth}");
        }
        // No rejected query searched, so plains still holds
        // the exact tie it was primed with.
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_PLAINS
        );
    }

    #[test]
    fn cave_biome_id_name_round_trip_through_tables_and_helpers() {
        for (id, name) in CAVE_BIOMES {
            assert!(is_cave_biome(id), "{name}");
            assert!(CAVE_BIOME_IDS.contains(&id), "{name}");
            // Exactly one exact pair in each table, in both
            // lookup directions — a second entry for the id
            // or the name would first-entry-resolve wrongly.
            for table in [
                biome_params::BEDROCK_BIOME_NAMES,
                biome_params::BEDROCK_DEFINITION_BIOMES,
            ] {
                assert_eq!(
                    table.iter().filter(|pair| **pair == (id, name)).count(),
                    1,
                    "{name} exact pair"
                );
                assert_eq!(
                    table.iter().filter(|(entry_id, _)| *entry_id == id).count(),
                    1,
                    "{name} id entries"
                );
                assert_eq!(
                    table.iter().filter(|(_, entry_name)| *entry_name == name).count(),
                    1,
                    "{name} name entries"
                );
                // Name -> id through this module's lookup,
                // bare and with exactly one `minecraft:`.
                assert_eq!(bedrock_id_in(table, name).unwrap(), id, "{name}");
                assert_eq!(
                    bedrock_id_in(table, &format!("minecraft:{name}")).unwrap(),
                    id,
                    "{name}"
                );
            }
            // Id -> name and name -> id through the
            // `biome_params` helpers, composed both ways.
            assert_eq!(biome_params::java_name_for_bedrock_id(id), Some(name));
            assert_eq!(crate::worldgen::biome_name(id), Some(name), "{name}");
            assert_eq!(biome_params::bedrock_id_for_java_name(name), Some(id));
            assert_eq!(
                biome_params::bedrock_id_for_java_name(&format!("minecraft:{name}")),
                Some(id),
                "{name}"
            );
            assert_eq!(
                biome_params::bedrock_id_for_java_name(
                    biome_params::java_name_for_bedrock_id(id).unwrap()
                ),
                Some(id),
                "{name} id->name->id"
            );
            assert_eq!(
                biome_params::java_name_for_bedrock_id(
                    biome_params::bedrock_id_for_java_name(name).unwrap()
                ),
                Some(name),
                "{name} name->id->name"
            );
            // Climate sources stay split: no cave pair leaks
            // into the nether table, by id or by name.
            assert!(
                !biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .any(|(entry_id, entry_name)| *entry_id == id || *entry_name == name),
                "{name} must not be in the nether table"
            );
            assert!(matches!(
                bedrock_id_in(biome_params::NETHER_BIOME_NAMES, name),
                Err(BedrockBiomeError::UnknownBedrockBiome(_))
            ), "{name}");
            // Strictness is part of the round trip: a double
            // prefix or trailing space is not the same name.
            let double_prefixed = format!("minecraft:minecraft:{name}");
            assert_eq!(
                biome_params::bedrock_id_for_java_name(&double_prefixed),
                None,
                "{name}"
            );
            assert!(bedrock_id_in(
                biome_params::BEDROCK_BIOME_NAMES,
                &double_prefixed
            )
            .is_err(), "{name}");
            assert_eq!(
                biome_params::bedrock_id_for_java_name(&format!("{name} ")),
                None,
                "{name}"
            );
        }
    }

    #[test]
    fn cave_biome_id_name_round_trip_through_cave_searcher() {
        // Production overworld source at a climate inside
        // each cave point's spans (lush humidity, dripstone
        // continentalness, deep-dark erosion at bottom
        // depth): the cave searcher must return the id that
        // names back to the cave biome, and vice versa.
        let production_climates: [([f64; 5], f64); 3] = [
            ([0.0, 0.85, 0.0, 0.0, 0.0], 0.5),
            ([0.0, 0.0, 0.9, 0.0, 0.0], 0.5),
            ([0.0, 0.0, 0.0, -0.7, 0.0], 1.1),
        ];
        let mut production = BedrockBiomeSource::overworld().searcher();
        for ((id, name), (climate5, depth)) in
            CAVE_BIOMES.iter().zip(production_climates)
        {
            let winner = production
                .cave_bedrock_id_at_climate(climate5, depth)
                .unwrap();
            assert_eq!(winner, Some(*id), "{name} production cave winner");
            assert_eq!(
                biome_params::java_name_for_bedrock_id(winner.unwrap()),
                Some(*name),
                "{name} winner id->name"
            );
            assert_eq!(
                production.quart_bedrock_id_at_climate(climate5, depth).unwrap(),
                *id,
                "{name} quart winner"
            );
        }

        for (id, name) in CAVE_BIOMES {
            // Id -> name -> id: a Bedrock point carrying the
            // cave id is named `minecraft:<name>` at
            // construction, and the cave searcher resolves
            // Horizon's winning name back to the same id
            // (surface point wins at depth 0, cave at 0.5).
            let cave = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::new(0.2, 0.9), Span::full()],
                offset: 0.0,
                biome: id,
            };
            let surface = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::point(0.0), Span::full()],
                offset: 0.0,
                biome: biome_params::BIOME_PLAINS,
            };
            let source =
                BedrockBiomeSource::from_bedrock_points(&[surface, cave]).unwrap();
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                Some(id),
                "{name} id->name->id"
            );
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                None,
                "{name} surface depth is not a cave winner"
            );

            // Name -> id: a Horizon entry named directly
            // `minecraft:<name>` (the shape
            // `from_bedrock_points` produces) must be
            // accepted at construction and win as the cave
            // id — an id/name mismatch in either table would
            // reject it or resolve it to a different biome.
            let entry = (
                HorizonParameterPoint {
                    coordinates: [Parameter::new(-20_000, 20_000); 6],
                    offset: 0,
                },
                format!("minecraft:{name}"),
            );
            let named =
                BedrockBiomeSource::from_horizon_entries(vec![entry]).unwrap();
            assert_eq!(
                named
                    .searcher()
                    .cave_bedrock_id_at_climate([0.0; 5], 0.5)
                    .unwrap(),
                Some(id),
                "{name} name->id"
            );
        }
    }

    #[test]
    fn cave_vs_cave_exact_tie_keeps_primed_cave_id() {
        // Existing tie pins are surface-vs-surface and
        // surface-vs-cave. A cave-vs-cave exact tie must
        // neither collapse to `None` ("no cave winner") nor
        // resolve by a fixed cave priority: Horizon's
        // previous-result state picks the primed cave, and
        // that id must round-trip to its own name. Lush
        // [0.5, 1.0] and deep-dark [-1.0, -0.5] temperature
        // spans are both 5000 quantized units from 0.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), BIOME_LUSH_CAVES),
            mk(Span::new(-1.0, -0.5), BIOME_DEEP_DARK),
        ])
        .unwrap();
        for (prime_temp, primed, name) in [
            (0.75, BIOME_LUSH_CAVES, cave_biome_name(BIOME_LUSH_CAVES).unwrap()),
            (-0.75, BIOME_DEEP_DARK, cave_biome_name(BIOME_DEEP_DARK).unwrap()),
        ] {
            let mut searcher = source.searcher();
            assert_eq!(
                searcher
                    .cave_bedrock_id_at_climate(
                        [prime_temp, 0.0, 0.0, 0.0, 0.0],
                        0.5,
                    )
                    .unwrap(),
                Some(primed),
                "{name} unique prime"
            );
            let tie = searcher
                .cave_bedrock_id_at_climate([0.0; 5], 0.5)
                .unwrap();
            assert_eq!(tie, Some(primed), "{name} must hold the tie");
            assert_eq!(
                biome_params::java_name_for_bedrock_id(tie.unwrap()),
                Some(name),
                "{name} tie winner id->name"
            );
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                primed,
                "{name} quart agrees at the tie"
            );
        }
        // One quantized unit either side of 0 is a unique
        // win for the nearer cave, so the tie is exact,
        // not a band around the midpoint.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher
                .cave_bedrock_id_at_climate([0.0001, 0.0, 0.0, 0.0, 0.0], 0.5)
                .unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(
            searcher
                .cave_bedrock_id_at_climate([-0.0001, 0.0, 0.0, 0.0, 0.0], 0.5)
                .unwrap(),
            Some(BIOME_DEEP_DARK)
        );
    }
}

/// Previous-result tie-state pins for the searcher above:
/// vanilla `Climate.RTree` / Horizon `ClimateSearch` keep
/// the previous winner at an exact-fitness tie, and the
/// live `biome_params` caller relies on that (primed tie
/// holds, explicit reset clears, rejected query preserves).
#[cfg(all(test, feature = "g1-tests"))]
mod searcher_tie_state_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn primed_winner_holds_exact_tie_until_explicit_reset() {
        // Desert [0.5, 1.0] listed first, plains [-1.0, -0.5]:
        // temperature 0 is an exact tie (both 5000 quantized
        // units away); a fresh searcher answers desert (tree
        // order), but after plains wins uniquely the tie must
        // stay plains — per-query reset broke this.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let tie = [0.0; 6];
        let mut searcher = source.searcher();
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "primed winner must hold the exact tie");
        // Reporting path shares the same tie state.
        assert_eq!(
            searcher.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_PLAINS, 5000 * 5000, 1));
        // A rejected query preserves the primed state.
        assert!(matches!(searcher.find_climate([f64::NAN; 6]),
                         Err(BedrockBiomeError::ClimateOutOfBound)));
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS);
        // Only the explicit reset restores fresh tree order.
        searcher.reset_previous();
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
    }

    #[test]
    fn offset_fitness_is_squared_and_breaks_span_ties_exactly() {
        // Offset enters vanilla/Horizon fitness as
        // offset^2, on the same quantized scale as span
        // distance^2. Existing pins only show a nonzero
        // offset losing to zero on identical boxes; they
        // cannot distinguish squared from linear/ignored
        // offset, nor show it outweighing previous-result
        // tie state. One pair pins both: desert
        // [0.5, 1.0] offset 0 vs plains
        //    [-1.0, -0.5] offset 0.1: temperature 0 is a
        //    span-distance tie (5000 units each), but
        //    plains carries 1000^2 extra fitness, so desert
        //    wins there even after plains was primed as the
        //    unique winner at -0.75.
        let mk = |temp: Span, offset: f32, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), 0.0, biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), 0.1, biome_params::BIOME_PLAINS),
        ]).unwrap();
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS,
            "plains primes uniquely inside its span"
        );
        assert_eq!(
            searcher.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_DESERT, 5000 * 5000, 0),
            "offset^2 must outweigh the primed span tie"
        );

        // Exact crossover on the same pair, distinguishing
        // squared from linear/ignored offset: at quantized
        // temperature -50, desert distance is 5050 and
        // plains distance 4950, and
        // 5050^2 == 4950^2 + 1000^2, so fitnesses are
        // exactly equal only if plains' 0.1 offset enters
        // squared. The primed winner must hold that tie in
        // both directions, at the shared reported fitness.
        let mut crossover = HorizonTargetPoint::from_values([0.0; 6]);
        crossover.temperature = -50;
        assert_eq!(
            searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.find_target_report(crossover).unwrap(),
            (biome_params::BIOME_PLAINS, 5050 * 5050, 1),
            "primed plains holds the offset crossover tie"
        );
        assert_eq!(
            searcher.find_climate([0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT
        );
        assert_eq!(
            searcher.find_target_report(crossover).unwrap(),
            (biome_params::BIOME_DESERT, 5050 * 5050, 0),
            "primed desert holds the same crossover tie"
        );
    }

    #[test]
    fn tie_state_is_per_searcher_and_reprimable_both_ways() {
        // Same exact tie as above (desert first, plains
        // second, temperature 0 equidistant). Regression
        // pin: tie state must live on each searcher, not
        // on the shared source/index — priming one worker
        // must not flip another worker's tie, repeated tie
        // queries must be stable, and a later unique win
        // must re-prime the tie in the opposite direction
        // (not latch the first primed winner forever).
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let tie = [0.0; 6];
        let desert_only = [0.75, 0.0, 0.0, 0.0, 0.0, 0.0];
        let plains_only = [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut a = source.searcher();
        let mut b = source.searcher();

        // Prime A with plains; its tie holds plains on
        // repeat, while still-fresh B answers tree order.
        assert_eq!(a.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        for _ in 0..3 {
            assert_eq!(a.find_climate(tie).unwrap(),
                       biome_params::BIOME_PLAINS,
                       "primed tie must be stable on repeat");
        }
        assert_eq!(b.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT,
                   "priming A must not leak into B");

        // Re-prime A the other way and B with plains: the
        // two searchers now hold opposite tie winners, and
        // the reporting path reports each searcher's own
        // winner/index at the same tie fitness.
        assert_eq!(a.find_climate(desert_only).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(b.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(
            a.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_DESERT, 5000 * 5000, 0));
        assert_eq!(
            b.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_PLAINS, 5000 * 5000, 1));
        // Report queries advance/keep the same state, so
        // plain tie queries afterwards still diverge.
        assert_eq!(a.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(b.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS);
    }

    #[test]
    fn reset_previous_clears_tie_primed_via_quart_and_cave() {
        // The reset pin above primes through `find_climate`
        // only. The integrator's chunk-trim reset must also
        // clear tie state primed through the quart/cave
        // entry points — if either grew its own searcher,
        // a trim would leave the previous chunk's winner
        // holding ties in the next chunk. Desert listed
        // first wins the temperature-0 tie fresh; plains
        // primed uniquely at -0.75 holds it until reset.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let mut searcher = source.searcher();
        assert_eq!(searcher.point_count(), 2);

        // Prime via the cave entry point (surface winner,
        // so `None`), confirm the tie is held through the
        // quart entry point, then reset: fresh tree order
        // must answer the same tie.
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([-0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            None);
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_PLAINS,
            "cave-primed winner must hold the quart tie");
        searcher.reset_previous();
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_DESERT,
            "reset must clear cave-primed tie state");

        // Same in the other direction: prime via quart,
        // reset twice (idempotent), and the plain climate
        // entry point answers fresh tree order again.
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([-0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            biome_params::BIOME_PLAINS);
        searcher.reset_previous();
        searcher.reset_previous();
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT,
                   "reset must clear quart-primed tie state");
        assert_eq!(searcher.point_count(), 2,
                   "queries and resets must not change point_count");
    }

    #[test]
    fn three_way_exact_tie_follows_primed_winner_not_pairwise_order() {
        // Existing pins are two-way ties. Three points are
        // each exactly 5000 quantized units from the origin
        // (desert/plains on temperature, meadow on humidity),
        // so previous-result state — not a pairwise
        // first-vs-second rule or last-listed priority —
        // must select whichever of the three was primed.
        let mk = |temp: Span, humidity: Span, biome: i32| ParameterPoint {
            spans: [temp, humidity, Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), Span::full(),
               biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), Span::full(),
               biome_params::BIOME_PLAINS),
            mk(Span::full(), Span::new(0.5, 1.0),
               biome_params::BIOME_MEADOW),
        ]).unwrap();
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        let mut searcher = source.searcher();

        // Prime the third-listed point uniquely (humidity
        // inside its span, temperature equidistant from the
        // other two); it must hold the three-way tie.
        assert_eq!(
            searcher.find_climate([0.0, 0.75, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_MEADOW);
        assert_eq!(searcher.find_target_report(tie).unwrap(),
                   (biome_params::BIOME_MEADOW, 5000 * 5000, 2));

        // Re-priming with plains moves the same tie to
        // plains: the earlier meadow prime does not latch.
        assert_eq!(
            searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(searcher.find_target_report(tie).unwrap(),
                   (biome_params::BIOME_PLAINS, 5000 * 5000, 1));

        // Tie state is exact, not hysteresis: with meadow
        // primed again, one quantized unit toward desert
        // (4999 vs plains 5001 vs meadow sqrt(5000^2+1))
        // is a strict desert win, and the origin tie then
        // follows desert as the new previous result.
        assert_eq!(
            searcher.find_climate([0.0, 0.75, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_MEADOW);
        assert_eq!(
            searcher.find_climate([0.0001, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT,
            "strictly nearer point must override primed tie state");
        assert_eq!(searcher.find_target_report(tie).unwrap(),
                   (biome_params::BIOME_DESERT, 5000 * 5000, 0));
    }

    #[test]
    fn cache_trim_reset_makes_tie_permuted_insertion_invariant() {
        // Caller-cache trim contract (`on_cache_trim`): a
        // result cache is filled by searching on miss, in
        // whatever order quarts arrive (thread-dependent),
        // then trimmed wholesale. The first post-trim miss
        // must answer as a brand-new searcher would for
        // EVERY pre-trim insertion permutation — otherwise
        // the primed previous-result tie state makes the
        // same quart's biome depend on pre-trim order.
        // Desert listed first wins the temperature-0 tie
        // fresh; plains/desert each win uniquely at -/+0.75.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        // (cache key, climate) entries a caller would insert.
        let entries: [((i32, i32), [f64; 6]); 3] = [
            ((0, 0), [0.0; 6]),
            ((-1, 0), [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]),
            ((1, 0), [0.75, 0.0, 0.0, 0.0, 0.0, 0.0]),
        ];
        let fresh_tie = source.searcher().find_climate([0.0; 6]).unwrap();
        assert_eq!(fresh_tie, biome_params::BIOME_DESERT);
        // Control: without the trim reset the defect is
        // real — plains primed last holds the tie, so the
        // assertions below cannot pass by tree order alone.
        let mut unreset = source.searcher();
        assert_eq!(unreset.find_climate(entries[1].1).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(unreset.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "control: unreset searcher keeps primed tie");
        // All six insertion permutations of the same cache.
        for perm in [[0, 1, 2], [0, 2, 1], [1, 0, 2],
                     [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let mut searcher = source.searcher();
            let mut cache: std::collections::HashMap<(i32, i32), i32> =
                std::collections::HashMap::new();
            for i in perm {
                let (key, climate) = entries[i];
                cache.entry(key)
                    .or_insert_with(|| searcher.find_climate(climate).unwrap());
            }
            assert_eq!(cache.len(), 3, "perm {perm:?}");
            // Trim: cache cleared and searcher reset in the
            // same operation, as the integrator must wire it.
            cache.clear();
            searcher.on_cache_trim();
            searcher.on_cache_trim(); // idempotent
            // First post-trim miss: same tie result for
            // every permutation, equal to a fresh searcher.
            assert_eq!(searcher.find_climate([0.0; 6]).unwrap(), fresh_tie,
                       "post-trim tie after perm {perm:?}");
            // A fixed post-trim query sequence then answers
            // identically regardless of pre-trim order, with
            // vanilla primed-tie behaviour inside the epoch.
            let sequence = [entries[1].1, [0.0; 6], entries[2].1, [0.0; 6]];
            let got: Vec<i32> = sequence
                .iter()
                .map(|climate| searcher.find_climate(*climate).unwrap())
                .collect();
            assert_eq!(got, [biome_params::BIOME_PLAINS,
                             biome_params::BIOME_PLAINS,
                             biome_params::BIOME_DESERT,
                             biome_params::BIOME_DESERT],
                       "post-trim sequence after perm {perm:?}");
            assert_eq!(searcher.point_count(), 2, "perm {perm:?}");
        }
    }

    #[test]
    fn reset_previous_makes_three_way_tie_permuted_insertion_invariant() {
        // Direct `reset_previous` counterpart of the
        // cache-trim pin above, which covers a two-way tie
        // through the `on_cache_trim` alias only. Here the
        // reset itself must make the tie invariant under
        // EVERY insertion permutation of a cache whose
        // entries can prime any of three exact-tie winners
        // (desert/plains on temperature, meadow on
        // humidity, each 5000 quantized units from the
        // origin): whichever unique winner was inserted
        // last holds the tie until the reset, so a reset
        // that cleared only some entry point's state, or
        // latched the first-primed winner, would diverge
        // on some permutation below.
        let mk = |temp: Span, humidity: Span, biome: i32| ParameterPoint {
            spans: [temp, humidity, Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), Span::full(),
               biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), Span::full(),
               biome_params::BIOME_PLAINS),
            mk(Span::full(), Span::new(0.5, 1.0),
               biome_params::BIOME_MEADOW),
        ])
        .unwrap();
        // (cache key, climate, unique winner if any); the
        // tie entry's cached value depends on insertion
        // order, so it carries no fixed expectation.
        let entries: [((i32, i32), [f64; 6], Option<i32>); 4] = [
            ((1, 0), [0.75, 0.0, 0.0, 0.0, 0.0, 0.0],
             Some(biome_params::BIOME_DESERT)),
            ((-1, 0), [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0],
             Some(biome_params::BIOME_PLAINS)),
            ((0, 1), [0.0, 0.75, 0.0, 0.0, 0.0, 0.0],
             Some(biome_params::BIOME_MEADOW)),
            ((0, 0), [0.0; 6], None),
        ];
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        let fresh = source.searcher().find_target_report(tie).unwrap();
        // Exact fresh winner, not just membership: all three
        // points have equal |centre| sums (7500; full spans
        // centre on 0), Horizon's small-branch build
        // stable-sorts on that key, so leaf order stays
        // desert/plains/meadow and the first leaf wins the
        // exact tie (the others only match its fitness).
        assert_eq!(fresh,
                   (biome_params::BIOME_DESERT, 5000 * 5000, 0),
                   "fresh three-way tie winner");
        // Controls: without the reset each unique prime
        // holds the three-way tie, so the invariance below
        // cannot pass by tree order alone.
        for (_, climate, winner) in entries {
            if let Some(winner) = winner {
                let mut unreset = source.searcher();
                assert_eq!(unreset.find_climate(climate).unwrap(), winner);
                assert_eq!(unreset.find_climate([0.0; 6]).unwrap(), winner,
                           "control: unreset searcher keeps primed tie");
            }
        }
        // All 24 insertion permutations of the same cache.
        let mut seen = 0;
        let mut primed_nonfresh = 0;
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        let perm = [a, b, c, d];
                        let mut sorted = perm;
                        sorted.sort_unstable();
                        if sorted != [0, 1, 2, 3] {
                            continue;
                        }
                        seen += 1;
                        // Previous-result winner the cache
                        // fill leaves primed: each search
                        // result becomes it (a unique winner,
                        // or the held/fresh winner at the tie).
                        let mut primed = None;
                        let mut searcher = source.searcher();
                        let mut cache: std::collections::HashMap<
                            (i32, i32), i32> =
                            std::collections::HashMap::new();
                        for i in perm {
                            let (key, climate, winner) = entries[i];
                            let got = *cache.entry(key).or_insert_with(
                                || searcher.find_climate(climate).unwrap());
                            if let Some(winner) = winner {
                                assert_eq!(got, winner,
                                           "perm {perm:?} entry {i}");
                            } else {
                                // Tie entry: held primed winner,
                                // or fresh desert if it came first.
                                assert_eq!(got,
                                           primed.unwrap_or(fresh.0),
                                           "perm {perm:?} tie entry");
                            }
                            primed = Some(got);
                        }
                        assert_eq!(cache.len(), 4, "perm {perm:?}");
                        // Pre-reset control, per permutation:
                        // the tie really is primed as tracked
                        // (last unique winner inserted), so a
                        // no-op reset would fail below on
                        // every non-desert-primed permutation.
                        let primed = primed.unwrap();
                        if primed != fresh.0 {
                            primed_nonfresh += 1;
                        }
                        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                                   primed,
                                   "pre-reset tie perm {perm:?}");
                        // Trim + direct reset in the same
                        // operation: one call must suffice
                        // (odd permutations), a second is an
                        // idempotent no-op (even ones).
                        cache.clear();
                        searcher.reset_previous();
                        if seen % 2 == 0 {
                            searcher.reset_previous();
                        }
                        // First post-reset tie: winner, fitness
                        // and index identical for every
                        // permutation, equal to a fresh searcher.
                        assert_eq!(searcher.find_target_report(tie).unwrap(),
                                   fresh, "post-reset tie perm {perm:?}");
                        // A fixed post-reset sequence then
                        // answers identically regardless of
                        // pre-reset order, with vanilla
                        // primed-tie behaviour inside the epoch.
                        let sequence = [entries[1].1, [0.0; 6],
                                        entries[2].1, [0.0; 6],
                                        entries[0].1, [0.0; 6]];
                        let got: Vec<i32> = sequence
                            .iter()
                            .map(|climate| {
                                searcher.find_climate(*climate).unwrap()
                            })
                            .collect();
                        assert_eq!(got, [biome_params::BIOME_PLAINS,
                                         biome_params::BIOME_PLAINS,
                                         biome_params::BIOME_MEADOW,
                                         biome_params::BIOME_MEADOW,
                                         biome_params::BIOME_DESERT,
                                         biome_params::BIOME_DESERT],
                                   "post-reset sequence perm {perm:?}");
                        assert_eq!(searcher.point_count(), 3,
                                   "perm {perm:?}");
                    }
                }
            }
        }
        assert_eq!(seen, 24);
        // Each unique winner is last-inserted in 8 of the
        // 24 permutations; the 16 plains/meadow-primed ones
        // are where reset must change the tie answer.
        assert_eq!(primed_nonfresh, 16);
    }

    #[test]
    fn on_cache_trim_resets_surface_and_cave_searchers_idempotently() {
        // Production pair pin: `worldgen::Gen` holds surface
        // and cave as SEPARATE searchers over the same source
        // and must `on_cache_trim` BOTH in the trim operation.
        // The single-searcher pin above cannot catch a missing
        // cave (or surface) reset: resetting one instance must
        // leave the other's primed tie untouched (control),
        // and trimming both -- repeatedly, interleaved -- must
        // restore fresh tree order on both. Desert listed
        // first wins the temperature-0 tie fresh; plains wins
        // uniquely at -0.75 and then holds the tie.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let mut surface = source.searcher();
        let mut cave = source.searcher();

        // Trim before any query, twice on each: idempotent
        // no-op, both still answer fresh tree order.
        surface.on_cache_trim();
        cave.on_cache_trim();
        surface.on_cache_trim();
        cave.on_cache_trim();
        assert_eq!(surface.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(cave.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                   biome_params::BIOME_DESERT);

        // Prime both with plains through their production
        // entry points (surface climate; cave filter, whose
        // `None` surface winner still advances tie state);
        // both then hold the tie as plains.
        assert_eq!(
            surface.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(
            cave.cave_bedrock_id_at_climate([-0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            None);
        assert_eq!(surface.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "surface prime must hold its tie");
        assert_eq!(cave.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "cave prime must hold its tie");

        // Control / missing-reset defect: trimming ONLY the
        // surface searcher (twice) resets surface but must
        // NOT reset cave -- a caller that forgets the cave
        // reset keeps serving the primed cave tie.
        surface.on_cache_trim();
        surface.on_cache_trim();
        assert_eq!(surface.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT,
                   "trimmed surface answers fresh tree order");
        assert_eq!(cave.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "untrimmed cave keeps primed tie: reset is per-searcher");

        // Symmetric missing-reset control: re-prime surface
        // (cave is still primed plains from above), then
        // trimming ONLY the
        // cave searcher (twice) resets cave but must NOT
        // reset surface -- a caller that forgets the surface
        // reset keeps serving the primed surface tie. The
        // surface-only control above cannot catch a shared/
        // global reset that only this direction exposes if
        // the cave hook were wired to both instances.
        assert_eq!(
            surface.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS);
        cave.on_cache_trim();
        cave.on_cache_trim();
        assert_eq!(cave.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                   biome_params::BIOME_DESERT,
                   "trimmed cave answers fresh tree order");
        assert_eq!(surface.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "untrimmed surface keeps primed tie: reset is per-searcher");

        // Re-prime cave, then trim BOTH interleaved and
        // repeatedly (as when biome and cave caches trim in
        // one `trim_caches` call): both restore fresh order,
        // through surface and cave entry points alike.
        assert_eq!(
            cave.cave_bedrock_id_at_climate([-0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                .unwrap(),
            None);
        surface.on_cache_trim();
        cave.on_cache_trim();
        surface.on_cache_trim();
        cave.on_cache_trim();
        assert_eq!(surface.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT,
                   "post-trim surface tie is fresh tree order");
        assert_eq!(cave.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                   biome_params::BIOME_DESERT,
                   "post-trim cave tie is fresh tree order");
        assert_eq!(
            cave.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            None,
            "post-trim cave winner is the surface biome, filtered");
        assert_eq!(surface.point_count(), 2);
        assert_eq!(cave.point_count(), 2);
    }

    #[test]
    fn reset_previous_and_trim_idempotent_across_permuted_insertion_epochs() {
        // Mixed-boundary counterpart of the pins above: those
        // cover `reset_previous` alone and `on_cache_trim`
        // alone, each for a single cache epoch. A caller may
        // fire both hooks at one boundary (chunk reset plus
        // cache trim, possibly duplicated), then refill the
        // cache in a different insertion order and trim
        // again. Every such epoch must stay invariant: the
        // first post-boundary tie equals a fresh searcher's
        // regardless of that epoch's insertion permutation
        // and of how many redundant reset/trim calls the
        // boundary made, in either order. Three-way tie
        // fixture as above (desert/plains/meadow each 5000
        // quantized units from the origin, desert fresh).
        let mk = |temp: Span, humidity: Span, biome: i32| ParameterPoint {
            spans: [temp, humidity, Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), Span::full(),
               biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), Span::full(),
               biome_params::BIOME_PLAINS),
            mk(Span::full(), Span::new(0.5, 1.0),
               biome_params::BIOME_MEADOW),
        ])
        .unwrap();
        let entries: [((i32, i32), [f64; 6], Option<i32>); 4] = [
            ((1, 0), [0.75, 0.0, 0.0, 0.0, 0.0, 0.0],
             Some(biome_params::BIOME_DESERT)),
            ((-1, 0), [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0],
             Some(biome_params::BIOME_PLAINS)),
            ((0, 1), [0.0, 0.75, 0.0, 0.0, 0.0, 0.0],
             Some(biome_params::BIOME_MEADOW)),
            ((0, 0), [0.0; 6], None),
        ];
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        let fresh = source.searcher().find_target_report(tie).unwrap();
        assert_eq!(fresh,
                   (biome_params::BIOME_DESERT, 5000 * 5000, 0),
                   "fresh three-way tie winner");
        // All 24 insertion permutations, three epochs each;
        // epoch e refills in the permutation rotated by e,
        // so successive epochs insert in different orders.
        let mut seen = 0;
        let mut epochs = 0;
        let mut primed_nonfresh = 0;
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        let perm = [a, b, c, d];
                        let mut sorted = perm;
                        sorted.sort_unstable();
                        if sorted != [0, 1, 2, 3] {
                            continue;
                        }
                        seen += 1;
                        let mut searcher = source.searcher();
                        // Both hooks before the first query,
                        // duplicated: idempotent no-op. The
                        // tie check then primes fresh desert,
                        // the state epoch 0 inserts from.
                        searcher.reset_previous();
                        searcher.on_cache_trim();
                        searcher.reset_previous();
                        assert_eq!(
                            searcher.find_target_report(tie).unwrap(),
                            fresh, "pre-query boundary perm {perm:?}");
                        for epoch in 0..3 {
                            epochs += 1;
                            // Previous-result winner entering
                            // this epoch: fresh desert, primed
                            // by the boundary tie check above
                            // (or the previous epoch's).
                            let mut primed = fresh.0;
                            let mut cache: std::collections::HashMap<
                                (i32, i32), i32> =
                                std::collections::HashMap::new();
                            for slot in 0..4 {
                                let i = perm[(slot + epoch) % 4];
                                let (key, climate, winner) = entries[i];
                                let got = *cache.entry(key)
                                    .or_insert_with(|| {
                                        searcher.find_climate(climate)
                                            .unwrap()
                                    });
                                if let Some(winner) = winner {
                                    assert_eq!(got, winner,
                                               "perm {perm:?} epoch {epoch} entry {i}");
                                } else {
                                    assert_eq!(got, primed,
                                               "perm {perm:?} epoch {epoch} tie entry");
                                }
                                primed = got;
                            }
                            assert_eq!(cache.len(), 4,
                                       "perm {perm:?} epoch {epoch}");
                            if primed != fresh.0 {
                                primed_nonfresh += 1;
                            }
                            // Pre-boundary control: the tie is
                            // really primed as tracked, so a
                            // boundary that cleared nothing (or
                            // only one hook's state) would fail
                            // below on non-fresh-primed epochs.
                            assert_eq!(
                                searcher.find_climate([0.0; 6]).unwrap(),
                                primed,
                                "pre-boundary tie perm {perm:?} epoch {epoch}");
                            // Trim + mixed redundant hooks, in
                            // a different order/count per epoch:
                            // one effective reset must suffice
                            // and every extra call is a no-op.
                            cache.clear();
                            match epoch {
                                0 => {
                                    searcher.reset_previous();
                                    searcher.on_cache_trim();
                                    searcher.reset_previous();
                                }
                                1 => {
                                    searcher.on_cache_trim();
                                    searcher.on_cache_trim();
                                    searcher.reset_previous();
                                    searcher.on_cache_trim();
                                }
                                _ => {
                                    searcher.reset_previous();
                                    searcher.reset_previous();
                                    searcher.on_cache_trim();
                                }
                            }
                            assert_eq!(
                                searcher.find_target_report(tie).unwrap(),
                                fresh,
                                "post-boundary tie perm {perm:?} epoch {epoch}");
                            assert_eq!(searcher.point_count(), 3,
                                       "perm {perm:?} epoch {epoch}");
                        }
                    }
                }
            }
        }
        assert_eq!(seen, 24);
        assert_eq!(epochs, 72);
        // Non-vacuous: in 48 of the 72 epochs the refill
        // leaves a non-fresh winner primed (plains/meadow
        // last effective insert), where the boundary must
        // actually change the tie answer back to desert.
        assert_eq!(primed_nonfresh, 48);
    }

    #[test]
    fn on_cache_trim_invariant_across_entry_point_priming_permutations() {
        // Cross-entry-point trim invariance: the pins above
        // prime pre-trim state through `find_climate` (the
        // surface/cave pair pin primes each instance once,
        // in one order). A caller cache can equally be
        // filled through the report, quart or cave entry
        // points, in any arrival order, and the first
        // post-trim miss can arrive through any of them.
        // Every permutation of four priming operations --
        // two leaving plains primed, two desert -- must
        // therefore answer post-trim exactly as a fresh
        // searcher through every entry point, or a trim
        // that cleared only one entry point's share of the
        // shared tie state would leak pre-trim order into
        // the new epoch. Desert listed first wins the
        // temperature-0 tie fresh; plains/desert each win
        // uniquely at -/+0.75.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ])
        .unwrap();
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        let fresh_report = (biome_params::BIOME_DESERT, 25_000_000, 0);
        assert_eq!(source.searcher().find_target_report(tie).unwrap(),
                   fresh_report, "fresh tie report");
        // Winner each priming operation leaves primed:
        // 0 climate-plains, 1 report-desert, 2 cave-plains
        // (surface winner filtered to `None`, state still
        // advances), 3 quart-desert.
        let primed_by = [biome_params::BIOME_PLAINS,
                         biome_params::BIOME_DESERT,
                         biome_params::BIOME_PLAINS,
                         biome_params::BIOME_DESERT];
        let mut seen = 0;
        let mut primed_nonfresh = 0;
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        let perm = [a, b, c, d];
                        let mut sorted = perm;
                        sorted.sort_unstable();
                        if sorted != [0, 1, 2, 3] {
                            continue;
                        }
                        seen += 1;
                        let mut searcher = source.searcher();
                        for op in perm {
                            match op {
                                0 => assert_eq!(
                                    searcher.find_climate(
                                        [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0])
                                        .unwrap(),
                                    biome_params::BIOME_PLAINS,
                                    "perm {perm:?} climate prime"),
                                1 => assert_eq!(
                                    searcher.find_target_report(
                                        HorizonTargetPoint::from_values(
                                            [0.75, 0.0, 0.0, 0.0, 0.0, 0.0]))
                                        .unwrap(),
                                    (biome_params::BIOME_DESERT, 0, 0),
                                    "perm {perm:?} report prime"),
                                2 => assert_eq!(
                                    searcher.cave_bedrock_id_at_climate(
                                        [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                                        .unwrap(),
                                    None,
                                    "perm {perm:?} cave prime"),
                                _ => assert_eq!(
                                    searcher.quart_bedrock_id_at_climate(
                                        [0.75, 0.0, 0.0, 0.0, 0.0], 0.0)
                                        .unwrap(),
                                    biome_params::BIOME_DESERT,
                                    "perm {perm:?} quart prime"),
                            }
                        }
                        // Pre-trim control: the tie really is
                        // held by the last operation's winner,
                        // so a no-op trim would fail below on
                        // every plains-primed permutation.
                        let primed = primed_by[perm[3]];
                        if primed != fresh_report.0 {
                            primed_nonfresh += 1;
                        }
                        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                                   primed, "pre-trim tie perm {perm:?}");
                        searcher.on_cache_trim();
                        // A rejected post-trim query must not
                        // disturb the reset state either.
                        assert!(matches!(
                            searcher.find_climate([f64::NAN; 6]),
                            Err(BedrockBiomeError::ClimateOutOfBound)),
                            "perm {perm:?} rejected post-trim query");
                        // First post-trim tie read rotates
                        // through the entry points; whichever
                        // asks first, it and every following
                        // entry point answer fresh desert.
                        // (The cave read alone is `None` for
                        // either surface winner; the report
                        // read after it is what exposes a
                        // plains prime surviving the trim.)
                        match seen % 4 {
                            0 => assert_eq!(
                                searcher.find_climate([0.0; 6]).unwrap(),
                                biome_params::BIOME_DESERT,
                                "post-trim climate tie perm {perm:?}"),
                            1 => assert_eq!(
                                searcher.find_target_report(tie).unwrap(),
                                fresh_report,
                                "post-trim report tie perm {perm:?}"),
                            2 => assert_eq!(
                                searcher.quart_bedrock_id_at_climate(
                                    [0.0; 5], 0.0).unwrap(),
                                biome_params::BIOME_DESERT,
                                "post-trim quart tie perm {perm:?}"),
                            _ => assert_eq!(
                                searcher.cave_bedrock_id_at_climate(
                                    [0.0; 5], 0.0).unwrap(),
                                None,
                                "post-trim cave tie perm {perm:?}"),
                        }
                        assert_eq!(searcher.find_target_report(tie).unwrap(),
                                   fresh_report,
                                   "post-trim tie perm {perm:?}");
                        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                                   biome_params::BIOME_DESERT,
                                   "post-trim climate perm {perm:?}");
                        // Vanilla primed-tie behaviour inside
                        // the new epoch is unchanged, through
                        // the cave and quart entry points:
                        // cave-prime plains and it holds the
                        // report tie; quart-prime desert and
                        // it holds the climate tie.
                        assert_eq!(
                            searcher.cave_bedrock_id_at_climate(
                                [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
                            None, "perm {perm:?} epoch cave prime");
                        assert_eq!(
                            searcher.find_target_report(tie).unwrap(),
                            (biome_params::BIOME_PLAINS, 25_000_000, 1),
                            "perm {perm:?} epoch plains tie");
                        assert_eq!(
                            searcher.quart_bedrock_id_at_climate(
                                [0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
                            biome_params::BIOME_DESERT,
                            "perm {perm:?} epoch quart prime");
                        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                                   biome_params::BIOME_DESERT,
                                   "perm {perm:?} epoch desert tie");
                        assert_eq!(searcher.point_count(), 2,
                                   "perm {perm:?}");
                    }
                }
            }
        }
        assert_eq!(seen, 24);
        // Half the permutations end on a plains prime
        // (operations 0/2 last), where the trim must
        // actually change the tie answer back to desert.
        assert_eq!(primed_nonfresh, 12);
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    fn two_biome_json() -> &'static str {
        // Plains for temperature < 0, desert above; every
        // other axis full-range, offsets 0 (quantized units).
        r#"[
          {"coordinates":[[-10000,0],[-10000,10000],[-10000,10000],
                          [-10000,10000],[-10000,10000],[-10000,10000]],
           "offset":0,"biome":"minecraft:plains"},
          {"coordinates":[[0,10000],[-10000,10000],[-10000,10000],
                          [-10000,10000],[-10000,10000],[-10000,10000]],
           "offset":0,"biome":"minecraft:desert"}
        ]"#
    }

    #[test]
    fn quantized_json_source_searches_by_climate() {
        let source = BedrockBiomeSource::from_quantized_json(two_biome_json()).unwrap();
        assert_eq!(source.point_count(), 2);
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([-0.5, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.find_climate([0.5, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT
        );
    }

    #[test]
    fn quantized_json_shared_temperature_edge_is_exact_tie_not_gap() {
        // Regression: the two JSON spans share the temperature
        // edge 0 (plains [-10000, 0], desert [0, 10000]), so
        // temperature 0 is inside both spans at fitness 0, not
        // in a one-quantized-unit gap between them. An endpoint
        // shift on import would leave both points at fitness 1
        // there; a per-query reset would also lose the primed
        // winner at this exact tie. One quantized step either
        // side of the edge must already be a unique winner.
        let source = BedrockBiomeSource::from_quantized_json(two_biome_json()).unwrap();
        let edge = HorizonTargetPoint::from_values([0.0; 6]);
        // Fresh searcher: either biome may win the tie in tree
        // order, but the winning point must be at fitness 0 and
        // the reported index must name that biome's point.
        let (winner, fitness, index) = source.searcher().find_target_report(edge).unwrap();
        assert_eq!(fitness, 0, "shared edge must be inside a span");
        assert!(
            (winner == biome_params::BIOME_PLAINS && index == 0)
                || (winner == biome_params::BIOME_DESERT && index == 1),
            "edge winner {winner} at index {index}"
        );
        let mut searcher = source.searcher();
        // Primed with desert, the edge tie holds desert.
        assert_eq!(
            searcher.find_climate([0.5, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT
        );
        assert_eq!(
            searcher.find_target_report(edge).unwrap(),
            (biome_params::BIOME_DESERT, 0, 1)
        );
        // Primed with plains, the same edge holds plains.
        assert_eq!(
            searcher.find_climate([-0.5, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.find_target_report(edge).unwrap(),
            (biome_params::BIOME_PLAINS, 0, 0)
        );
        // One quantized unit (0.0001) either side is unique.
        assert_eq!(
            searcher.find_climate([-0.0001, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.find_climate([0.0001, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT
        );
    }

    #[test]
    fn unknown_and_invalid_biome_names_are_rejected_not_substituted() {
        // Valid identifier, no Bedrock 1.21.50 id (the Java
        // 26.3-table hazard): rejected at construction.
        let json = two_biome_json().replace("minecraft:desert", "minecraft:does_not_exist");
        assert!(matches!(
            BedrockBiomeSource::from_quantized_json(&json),
            Err(BedrockBiomeError::UnknownBedrockBiome(name))
                if name == "minecraft:does_not_exist"
        ));
        // Invalid identifier: Horizon's own decode error.
        let json = two_biome_json().replace("minecraft:desert", "Minecraft:Desert");
        assert!(matches!(
            BedrockBiomeSource::from_quantized_json(&json),
            Err(BedrockBiomeError::Horizon(BiomeError::Decode(_)))
        ));
        // Empty namespace: Horizon's identifier() would
        // silently rewrite `:desert` to `minecraft:desert`;
        // construction rejects the exact spelling instead,
        // on both quantized paths, while the documented
        // bare spelling still resolves.
        use horizon_world::worldgen::climate::Parameter;
        let point = HorizonParameterPoint {
            coordinates: [Parameter::new(0, 0); 6],
            offset: 0,
        };
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(vec![(
                point,
                ":plains".to_owned()
            )]),
            Err(BedrockBiomeError::UnknownBedrockBiome(name))
                if name == ":plains"
        ));
        assert!(
            BedrockBiomeSource::from_horizon_entries(vec![(
                point,
                "plains".to_owned()
            )])
            .is_ok()
        );
        let json = two_biome_json().replace("minecraft:desert", ":desert");
        assert!(matches!(
            BedrockBiomeSource::from_quantized_json(&json),
            Err(BedrockBiomeError::UnknownBedrockBiome(name))
                if name == ":desert"
        ));
        let json = two_biome_json().replace("minecraft:desert", "desert");
        assert!(BedrockBiomeSource::from_quantized_json(&json).is_ok());
        // Empty entry list: Horizon's index error.
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(Vec::new()),
            Err(BedrockBiomeError::Horizon(BiomeError::Index(IndexError::Empty)))
        ));
    }

    #[test]
    fn unmapped_bedrock_variant_id_is_rejected() {
        // 17 = desert_hills: a real Bedrock id the builder
        // never targets and the name table does not carry.
        let point = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: 17,
        };
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points(&[point]),
            Err(BedrockBiomeError::UnmappedBedrockId(17))
        ));
        assert_eq!(
            bedrock_id_in(biome_params::BEDROCK_BIOME_NAMES, "minecraft:plains")
                .unwrap(),
            1
        );
        assert_eq!(
            bedrock_id_in(biome_params::BEDROCK_BIOME_NAMES, "plains").unwrap(),
            1
        );
        assert!(bedrock_id_in(
            biome_params::BEDROCK_BIOME_NAMES,
            "desert_hills"
        )
        .is_err());
    }

    #[test]
    fn overworld_source_matches_production_searcher_and_brute_force() {
        // Pass3 honesty note: `biome_params::BiomeSearcher` is
        // no longer an independent local searcher — it delegates
        // its winner decision to this module (module docs), so
        // equality with it only pins adapter consistency, same
        // points/query order/fresh previous-result state. The
        // independent check is the brute-force one below: the
        // winner's fitness must equal the minimum fitness over
        // every overworld point (previous-result ties can pick
        // a different point, never a worse fitness).
        let source = BedrockBiomeSource::overworld();
        assert_eq!(source.point_count(), biome_params::overworld_points().len());
        assert!(source.point_count() > 500 && source.point_count() <= 65_536);
        let mut ours = source.searcher();
        let mut local = biome_params::BiomeSearcher::overworld();
        let climates: [[f64; 6]; 8] = [
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [-0.8, 0.4, 0.2, -0.3, 0.0, 0.5],
            [0.9, -0.6, 0.4, 0.1, 0.0, -0.2],
            [0.2, 0.9, -0.8, 0.3, 0.0, 0.1],
            [-0.4, -0.2, -0.6, -0.6, 0.0, 0.8],
            [0.0, 0.9, 0.5, 0.0, 0.5, 0.0],
            [0.0, 0.0, 0.9, 0.0, 0.5, 0.0],
            [0.0, 0.0, 0.0, -0.9, 1.1, 0.0],
        ];
        for climate in climates {
            let winner = ours.find_climate(climate).unwrap();
            assert_eq!(winner, local.find_climate(climate), "climate {climate:?}");
            let target = biome_params::TargetPoint::new(climate);
            let points = biome_params::overworld_points();
            let global_min = points
                .iter()
                .map(|point| biome_params::fitness(point, &target))
                .min()
                .unwrap();
            let winner_min = points
                .iter()
                .filter(|point| point.biome == winner)
                .map(|point| biome_params::fitness(point, &target))
                .min()
                .unwrap();
            assert_eq!(winner_min, global_min, "climate {climate:?}");
        }
    }

    #[test]
    fn cave_filter_keeps_only_cave_winners() {
        let surface = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    Span::point(0.0), Span::full()],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let cave = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    Span::new(0.2, 0.9), Span::full()],
            offset: 0.0,
            biome: BIOME_LUSH_CAVES,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[surface, cave]).unwrap();
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(), None);
    }

    #[test]
    fn cave_filter_is_winner_based_not_a_depth_cutoff() {
        // Regression: the cave filter must follow the search
        // winner, not a hard-coded depth threshold. Each cave
        // id passes when it wins; a cave span that still wins
        // past its far endpoint (depth 1.0, nearer the span
        // than the depth-0 surface point) stays `Some`, and
        // the same cave point loses at negative depth, where
        // the surface point is nearer. A depth-gated filter
        // (e.g. only inside 0.2..=0.9) would fail the 1.0 row.
        for cave_id in [BIOME_LUSH_CAVES, BIOME_DRIPSTONE_CAVES, BIOME_DEEP_DARK] {
            let surface = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::point(0.0), Span::full()],
                offset: 0.0,
                biome: biome_params::BIOME_PLAINS,
            };
            let cave = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::new(0.2, 0.9), Span::full()],
                offset: 0.0,
                biome: cave_id,
            };
            let source =
                BedrockBiomeSource::from_bedrock_points(&[surface, cave]).unwrap();
            let mut searcher = source.searcher();
            for (depth, expected) in [
                (-0.5, None),
                (0.0, None),
                (0.2, Some(cave_id)),
                (0.9, Some(cave_id)),
                (1.0, Some(cave_id)),
            ] {
                assert_eq!(
                    searcher.cave_bedrock_id_at_climate([0.0; 5], depth).unwrap(),
                    expected,
                    "cave {cave_id} depth {depth}"
                );
                // Quart decode agrees: cave id exactly when the
                // filter passes, surface id when it does not.
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate([0.0; 5], depth).unwrap(),
                    expected.unwrap_or(biome_params::BIOME_PLAINS),
                    "quart cave {cave_id} depth {depth}"
                );
            }
        }
    }

    #[test]
    fn cave_filter_exact_depth_tie_follows_previous_winner() {
        // The winner-based rows above never hit an exact
        // fitness tie: surface depth point 0.0 vs cave span
        // 0.2..=0.9 are equidistant (0.1) at depth 0.1. The
        // cave filter must inherit Horizon's previous-result
        // tie state through the quart search — a cave-priority
        // or surface-priority shortcut, or a depth cutoff at
        // the span edge, would answer the same way in both
        // priming directions and fail one arm here.
        let surface = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    Span::point(0.0), Span::full()],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let cave = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    Span::new(0.2, 0.9), Span::full()],
            offset: 0.0,
            biome: BIOME_LUSH_CAVES,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[surface, cave]).unwrap();

        // Primed with the surface winner at depth 0, the
        // equidistant depth keeps plains: no cave winner.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.1).unwrap(),
            None
        );
        // One quantized unit past the midpoint is a unique
        // cave win, so the tie above is exact, not a band.
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.1001).unwrap(),
            Some(BIOME_LUSH_CAVES)
        );

        // Primed with the cave winner inside its span, the
        // same equidistant depth keeps lush caves.
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.1).unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0999).unwrap(),
            biome_params::BIOME_PLAINS
        );

        // A corrupt lane errors through the cave API itself;
        // it must not be swallowed into the `None` ("no cave
        // winner") answer a surface winner produces.
        assert!(matches!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], f64::NAN),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        assert!(matches!(
            searcher.cave_bedrock_id_at_climate(
                [f64::INFINITY, 0.0, 0.0, 0.0, 0.0], 0.5),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
    }

    #[test]
    fn quart_climate_lanes_land_on_their_vanilla_axes() {
        // Axis-order pin for the live quart/cave path
        // (`quart_bedrock_id_at_climate` ->
        // `biome_params::climate_target` -> Horizon search):
        // the test below pins only the depth<->weirdness
        // swap, so a temperature/humidity/continentalness/
        // erosion permutation would silently move every
        // cave/surface winner and no test here would fail.
        // For each of the six vanilla axes
        // [temperature, humidity, continentalness, erosion,
        // depth, weirdness], split two points on that axis
        // alone (plains at -0.5, desert at +0.5, full-range
        // elsewhere) and query with the tested lane at one
        // sign and every other lane/depth at the opposite
        // sign: any lane permutation feeds the split axis
        // the opposite sign and flips the winner.
        for axis in 0..6 {
            let point = |value: f32, biome: i32| {
                let mut spans = [Span::full(); 6];
                spans[axis] = Span::point(value);
                ParameterPoint { spans, offset: 0.0, biome }
            };
            let source = BedrockBiomeSource::from_bedrock_points(&[
                point(-0.5, biome_params::BIOME_PLAINS),
                point(0.5, biome_params::BIOME_DESERT),
            ]).unwrap();
            let mut searcher = source.searcher();
            // climate5 lane for this axis; depth (axis 4) is
            // the separate argument, weirdness (axis 5) is
            // climate5[4].
            let lane = if axis < 4 { Some(axis) } else if axis == 5 { Some(4) } else { None };
            for (tested, other, expected) in [
                (-0.5, 0.5, biome_params::BIOME_PLAINS),
                (0.5, -0.5, biome_params::BIOME_DESERT),
            ] {
                let mut climate5 = [other; 5];
                if let Some(lane) = lane {
                    climate5[lane] = tested;
                }
                let depth = if axis == 4 { tested } else { other };
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate(climate5, depth).unwrap(),
                    expected,
                    "axis {axis} tested {tested} climate5 {climate5:?} depth {depth}"
                );
            }
        }
    }

    #[test]
    fn cave_quart_cells_decode_to_winner_at_depth_not_surface_at_zero() {
        // Per-cell decode pin: synthetic points split on
        // depth, with desert also pinned to weirdness 0.9
        // and the query carrying weirdness 0.9 in
        // climate5[4] — so a depth<->weirdness axis swap in
        // the quart API (depth read as 0.9, weirdness as the
        // cell depth) would decode the middle cell as lush
        // caves, not desert, and fail here. The middle cell
        // is the regression shape: cave filter `None`, yet
        // the winner at that depth (desert) is not the
        // depth-0 winner (plains). This shape is synthetic:
        // today's builder never emits a lone surface point
        // at depth 0.5 (see the overworld pin below).
        let point = |depth: Span, weirdness: Span, biome: i32| ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    depth, weirdness],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            point(Span::point(0.0), Span::full(),
                  biome_params::BIOME_PLAINS),
            point(Span::point(0.5), Span::point(0.9),
                  biome_params::BIOME_DESERT),
            point(Span::new(0.8, 0.9), Span::full(), BIOME_LUSH_CAVES),
        ]).unwrap();
        let mut searcher = source.searcher();
        let climate5 = [0.0, 0.0, 0.0, 0.0, 0.9];
        // (cell depth, cave-filter decode, told biome).
        for (depth, cave, told) in [
            (0.0, None, biome_params::BIOME_PLAINS),
            (0.5, None, biome_params::BIOME_DESERT),
            (0.85, Some(BIOME_LUSH_CAVES),
             BIOME_LUSH_CAVES),
        ] {
            assert_eq!(
                searcher.cave_bedrock_id_at_climate(climate5, depth).unwrap(),
                cave, "cave decode at depth {depth}");
            assert_eq!(
                searcher.quart_bedrock_id_at_climate(climate5, depth).unwrap(),
                told, "told biome at depth {depth}");
        }
        // Corrupt lanes error on the quart API itself, never
        // decode as a depth-0 / centre-claim biome.
        for (climate5, depth) in [
            ([0.0; 5], f64::NAN),
            ([0.0; 5], f64::INFINITY),
            ([f64::NAN, 0.0, 0.0, 0.0, 0.0], 0.5),
        ] {
            assert!(matches!(
                searcher.quart_bedrock_id_at_climate(climate5, depth),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "climate {climate5:?} depth {depth}");
        }
        // Real overworld list: surface points duplicated at
        // depth 0/1 (identical other spans/offset) make the
        // depth term a common additive constant, so the
        // current `cave_quarts` decode — cave winner, else
        // depth-0 surface biome — already equals the
        // winner-at-depth on every cell sampled here. If a
        // future preset breaks the duplication, this fails
        // and the integrator must wire the quart decode.
        let overworld = BedrockBiomeSource::overworld();
        let mut searcher = overworld.searcher();
        for climate5 in [
            [0.0; 5],
            [-0.8, 0.4, 0.2, -0.3, 0.5],
            [0.0, 0.9, 0.5, 0.0, 0.0],
            [0.0, 0.0, 0.0, -0.9, 0.0],
        ] {
            let surface_at_zero =
                searcher.quart_bedrock_id_at_climate(climate5, 0.0).unwrap();
            for depth in [-1.0, 0.5, 0.85, 1.1, 1.5] {
                let told =
                    searcher.quart_bedrock_id_at_climate(climate5, depth).unwrap();
                let decoded = searcher
                    .cave_bedrock_id_at_climate(climate5, depth).unwrap()
                    .unwrap_or(surface_at_zero);
                assert_eq!(told, decoded,
                           "climate {climate5:?} depth {depth}");
            }
        }
    }

    #[test]
    fn preset_and_offset_blocker_is_pinned_not_papered_over() {
        // Pass4 honesty pin, pass6 contract form: Horizon's
        // search is adopted, its (nonexistent) preset is not.
        // If a lawful vanilla preset/offset source ever lands,
        // this test must be rewritten together with changing
        // the provenance, both claims and the data — it must
        // never be "fixed" by flipping one piece alone while
        // the rest is still generated/zero.
        assert_eq!(
            OVERWORLD_PRESET_PROVENANCE,
            OverworldPresetProvenance::GeneratedLocalPoints
        );
        assert!(!VANILLA_PRESET_TRANSCRIBED);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert_eq!(
            VANILLA_OFFSETS_TRANSCRIBED,
            biome_params::VANILLA_OFFSETS_TRANSCRIBED
        );
        // Joint pin with the flags above and the builder-zero
        // check below: no offset evidence is cited, because
        // nothing was transcribed -- evidence must not be
        // parked here ahead of a real offsets landing (the
        // compile-time pin cannot see the runtime builder
        // offsets, so this runtime test is the one place all
        // three -- evidence `None`, builder zero, flags
        // `false` -- are pinned together).
        assert_eq!(OFFSET_TRANSCRIPTION_EVIDENCE, None);
        // Every generated overworld point still carries the
        // unverified builder offset +0.0 — explicitly not a
        // claim that vanilla's offsets are all zero. Bitwise,
        // not `== 0.0`: -0.0 == 0.0 and quantizes to 0, so
        // equality would let a negative-zero builder offset
        // drift in unseen; bits must be exactly 0
        // (+0.0; -0.0 is 0x8000_0000).
        assert!(biome_params::overworld_points()
            .iter()
            .all(|point| point.offset.to_bits() == 0));
        // And the constructed Horizon index agrees: the
        // offsets actually searched are all quantized 0.
        let source = BedrockBiomeSource::overworld();
        assert_eq!(source.offset_range_quantized(), Some((0, 0)));
        assert_eq!(source.nonzero_offset_count(), 0);
        // The audit snapshot reports the same blocker, whole.
        let audit = overworld_preset_blocker_audit();
        assert!(audit.blocker_holds(), "{audit:?}");
        assert_eq!(audit.point_count, source.point_count());
        assert_eq!(audit.provenance, OVERWORLD_PRESET_PROVENANCE);
        assert_eq!(audit.preset_transcribed, VANILLA_PRESET_TRANSCRIBED);
        assert_eq!(audit.offsets_transcribed, VANILLA_OFFSETS_TRANSCRIBED);
        assert_eq!(audit.offset_evidence, None);
    }

    #[test]
    fn ocean_weirdness_span_is_vanilla_pm_one_not_merged_union() {
        // Ocean/mushroom span pin: the generator now
        // emits every ocean box and the mushroom-fields
        // box at vanilla's full-range weirdness ±1.0
        // directly (not the former merged-cell union
        // ±1.5), so `BedrockBiomeSource::overworld`
        // searches the generated list uncapped. Every
        // ocean point (18: nine ocean ids at depth
        // points 0 and 1) and every mushroom-fields
        // point (2: depth points 0 and 1) must carry
        // exactly ±1.0 raw (Span::new(-1.0, 1.0),
        // i.e. Span::full()).
        // This span does not transcribe the preset:
        // `VANILLA_PRESET_TRANSCRIBED` stays `false` and
        // offsets stay the unverified `0.0`.
        let raw = biome_params::overworld_points();
        assert_eq!(
            BedrockBiomeSource::overworld().point_count(),
            raw.len()
        );
        // Literal ocean-id pin: the loops below key off
        // OCEAN_BIOME_IDS / the BIOME_* constants, so a
        // constant drifting to another Bedrock id would
        // move the pin with it. Pin the nine ids as
        // literals (deep_warm_ocean 41 absent: no deep
        // warm point), and per literal id exactly one
        // point at each depth point 0 / 1 (quantized
        // depth 0 / 10000, depth endpoints bitwise
        // +0.0 bits 0 / 1.0 bits 0x3F80_0000 -- the
        // Span::point equality filter cannot see a
        // signed-zero shallow depth) whose weirdness
        // is exactly Span::full() -- endpoints -1.0 /
        // 1.0 bitwise (0xBF80_0000 / 0x3F80_0000),
        // quantized -10000 / 10000, never the former
        // merged union +-1.5.
        assert_eq!(
            OCEAN_BIOME_IDS,
            [0, 24, 40, 42, 43, 44, 45, 46, 47]
        );
        assert!(!OCEAN_BIOME_IDS.contains(&41));
        for id in [0, 24, 40, 42, 43, 44, 45, 46, 47] {
            for (depth, depth_q, depth_bits) in [
                (0.0f32, 0i64, 0u32),
                (1.0, 10_000, 0x3F80_0000),
            ] {
                let at_depth: Vec<_> = raw
                    .iter()
                    .filter(|point| {
                        point.biome == id
                            && point.spans[biome_params::AXIS_DEPTH]
                                == Span::point(depth)
                    })
                    .collect();
                assert_eq!(
                    at_depth.len(),
                    1,
                    "ocean {id} must appear once at depth {depth}"
                );
                let point = at_depth[0];
                assert_eq!(
                    (
                        biome_params::quantize_coord(
                            point.spans[biome_params::AXIS_DEPTH].min
                        ),
                        biome_params::quantize_coord(
                            point.spans[biome_params::AXIS_DEPTH].max
                        ),
                    ),
                    (depth_q, depth_q),
                    "ocean {id} quantized depth {depth}"
                );
                let depth_span =
                    point.spans[biome_params::AXIS_DEPTH];
                assert_eq!(
                    (
                        depth_span.min.to_bits(),
                        depth_span.max.to_bits(),
                    ),
                    (depth_bits, depth_bits),
                    "ocean {id} depth {depth} bits"
                );
                let weirdness =
                    point.spans[biome_params::AXIS_WEIRDNESS];
                assert_eq!(
                    weirdness,
                    Span::full(),
                    "ocean {id} depth {depth} weirdness"
                );
                assert_eq!(
                    (weirdness.min.to_bits(), weirdness.max.to_bits()),
                    (0xBF80_0000, 0x3F80_0000),
                    "ocean {id} depth {depth} weirdness bits"
                );
                assert_eq!(
                    (
                        biome_params::quantize_coord(weirdness.min),
                        biome_params::quantize_coord(weirdness.max),
                    ),
                    (-10_000, 10_000),
                    "ocean {id} depth {depth} quantized weirdness"
                );
            }
        }
        let mut ocean_points = 0usize;
        let mut mushroom_points = 0usize;
        let mut offset_checked_points = 0usize;
        for (index, raw) in raw.iter().enumerate() {
            // Offset is bitwise +0.0 on EVERY point, not
            // just `== 0.0`: -0.0 == 0.0 and quantizes
            // to 0, so equality (and the searched offset
            // range) would let a negative-zero builder
            // offset drift in unseen. Bits must be
            // exactly 0 (+0.0; -0.0 is 0x8000_0000), the
            // quantized offset the searcher compares
            // must be 0, and the visited count below
            // must equal the whole list, so this pin
            // cannot pass by checking only a prefix or
            // only the ocean/mushroom depth copies
            // (which repeat it by name below).
            assert_eq!(
                raw.offset.to_bits(),
                0,
                "point {index} biome {} offset must be \
                 +0.0 (bits 0), not -0.0",
                raw.biome
            );
            assert_eq!(
                biome_params::quantize_coord(raw.offset),
                0,
                "point {index} biome {} quantized offset",
                raw.biome
            );
            offset_checked_points += 1;
            let is_ocean = OCEAN_BIOME_IDS.contains(&raw.biome);
            let is_mushroom =
                raw.biome == biome_params::BIOME_MUSHROOM_FIELDS;
            if is_ocean {
                ocean_points += 1;
            }
            if is_mushroom {
                mushroom_points += 1;
            }
            if is_ocean || is_mushroom {
                assert_eq!(
                    raw.spans[biome_params::AXIS_WEIRDNESS],
                    Span::new(-1.0, 1.0),
                    "ocean/mushroom {} weirdness must be vanilla ±1.0",
                    raw.biome
                );
            }
        }
        assert_eq!(
            offset_checked_points,
            raw.len(),
            "all-points offset pin must visit every \
             overworld point"
        );
        assert_eq!(ocean_points, 18);
        assert_eq!(mushroom_points, 2);
        // Mushroom, per depth like the oceans below:
        // exactly one point at each depth, and that
        // point's weirdness is exactly the vanilla
        // full range Span::full() (endpoints +-1.0,
        // quantized +-10000) -- never the former
        // merged-cell union +-1.5 (quantized +-15000).
        // The aggregate loop above pins the raw span;
        // this pins each depth copy by name, so one
        // copy drifting to the merged union fails here
        // even if the other copy stays full-range.
        for depth in [0.0, 1.0] {
            let at_depth: Vec<_> = raw
                .iter()
                .filter(|point| {
                    point.biome
                        == biome_params::BIOME_MUSHROOM_FIELDS
                        && point.spans[biome_params::AXIS_DEPTH]
                            == Span::point(depth)
                })
                .collect();
            assert_eq!(
                at_depth.len(),
                1,
                "mushroom_fields must appear once at depth {depth}"
            );
            let weirdness =
                at_depth[0].spans[biome_params::AXIS_WEIRDNESS];
            assert_eq!(
                weirdness,
                Span::full(),
                "mushroom_fields depth {depth} weirdness"
            );
            assert_eq!(
                (
                    biome_params::quantize_coord(weirdness.min),
                    biome_params::quantize_coord(weirdness.max),
                ),
                (-10_000, 10_000),
                "mushroom_fields depth {depth} quantized weirdness"
            );
        }
        for id in OCEAN_BIOME_IDS {
            assert_eq!(
                raw.iter().filter(|point| point.biome == id).count(),
                2,
                "ocean {id} must appear at depth 0 and 1 only"
            );
            // Per-depth, not just total: exactly one point
            // at each depth (a duplicated depth-0 copy with
            // depth 1 missing would pass the total above),
            // and that point's weirdness is exactly the
            // vanilla full range, endpoints included --
            // quantized +-10000, never the former merged
            // union's +-15000.
            for depth in [0.0, 1.0] {
                let at_depth: Vec<_> = raw
                    .iter()
                    .filter(|point| {
                        point.biome == id
                            && point.spans[biome_params::AXIS_DEPTH]
                                == Span::point(depth)
                    })
                    .collect();
                assert_eq!(
                    at_depth.len(),
                    1,
                    "ocean {id} must appear once at depth {depth}"
                );
                let weirdness =
                    at_depth[0].spans[biome_params::AXIS_WEIRDNESS];
                assert_eq!(
                    weirdness,
                    Span::full(),
                    "ocean {id} depth {depth} weirdness"
                );
                assert_eq!(
                    (
                        biome_params::quantize_coord(weirdness.min),
                        biome_params::quantize_coord(weirdness.max),
                    ),
                    (-10_000, 10_000),
                    "ocean {id} depth {depth} quantized weirdness"
                );
            }
        }
        // Ocean temperature/continentalness boxes are exact,
        // not just weirdness/depth: each temperature band's
        // shallow ocean sits in the ocean continentalness
        // band (-0.455..=-0.19), its deep partner in the
        // deep band (-1.05..=-0.455), and warm ocean (no
        // deep partner) spans both (-1.05..=-0.19) at the
        // hottest temperature band. Humidity and erosion
        // stay full-range on every ocean point, so a band
        // swap or a narrowed humidity/erosion span cannot
        // pass on the weirdness pin alone. Both depth
        // copies must carry the identical box.
        let ocean_boxes: [(i32, Span, Span); 9] = [
            (
                biome_params::BIOME_FROZEN_OCEAN,
                Span::new(-1.0, -0.45),
                Span::new(-0.455, -0.19),
            ),
            (
                biome_params::BIOME_DEEP_FROZEN_OCEAN,
                Span::new(-1.0, -0.45),
                Span::new(-1.05, -0.455),
            ),
            (
                biome_params::BIOME_COLD_OCEAN,
                Span::new(-0.45, -0.15),
                Span::new(-0.455, -0.19),
            ),
            (
                biome_params::BIOME_DEEP_COLD_OCEAN,
                Span::new(-0.45, -0.15),
                Span::new(-1.05, -0.455),
            ),
            (
                biome_params::BIOME_OCEAN,
                Span::new(-0.15, 0.2),
                Span::new(-0.455, -0.19),
            ),
            (
                biome_params::BIOME_DEEP_OCEAN,
                Span::new(-0.15, 0.2),
                Span::new(-1.05, -0.455),
            ),
            (
                biome_params::BIOME_LUKEWARM_OCEAN,
                Span::new(0.2, 0.55),
                Span::new(-0.455, -0.19),
            ),
            (
                biome_params::BIOME_DEEP_LUKEWARM_OCEAN,
                Span::new(0.2, 0.55),
                Span::new(-1.05, -0.455),
            ),
            (
                biome_params::BIOME_WARM_OCEAN,
                Span::new(0.55, 1.0),
                Span::new(-1.05, -0.19),
            ),
        ];
        // Literal ocean-box id set pin: ocean_boxes is
        // keyed by BIOME_* constants, so duplicating one
        // ocean entry (and dropping another) would check
        // the duplicated box twice and leave the dropped
        // ocean's temperature/continentalness box
        // unchecked, even though OCEAN_BIOME_IDS itself
        // is literal-pinned above. Pin the box ids in
        // table order as literals, and as a sorted set
        // exactly the nine producible oceans
        // (deep_warm_ocean 41 absent), so a duplicate,
        // omission, substitution, or reorder fails here.
        assert_eq!(
            ocean_boxes.map(|(id, _, _)| id),
            [46, 47, 44, 45, 0, 24, 42, 43, 40],
            "ocean box ids in table order"
        );
        let mut ocean_box_ids =
            ocean_boxes.map(|(id, _, _)| id);
        ocean_box_ids.sort_unstable();
        assert_eq!(
            ocean_box_ids,
            [0, 24, 40, 42, 43, 44, 45, 46, 47],
            "ocean box ids as a literal set"
        );
        assert!(!ocean_box_ids.contains(&41));
        for (id, temperature, continentalness) in ocean_boxes {
            let points: Vec<_> =
                raw.iter().filter(|point| point.biome == id).collect();
            assert_eq!(points.len(), 2, "ocean {id} depth copies");
            for point in points {
                assert_eq!(
                    point.spans[biome_params::AXIS_TEMPERATURE],
                    temperature,
                    "ocean {id} temperature"
                );
                assert_eq!(
                    point.spans[biome_params::AXIS_CONTINENTALNESS],
                    continentalness,
                    "ocean {id} continentalness"
                );
                assert_eq!(
                    point.spans[biome_params::AXIS_HUMIDITY],
                    Span::full(),
                    "ocean {id} humidity"
                );
                assert_eq!(
                    point.spans[biome_params::AXIS_EROSION],
                    Span::full(),
                    "ocean {id} erosion"
                );
            }
        }
        // Depth-copy identity, pairwise and all-axes:
        // for each ocean id the depth-0 and depth-1
        // points must be the same point except depth
        // itself -- identical biome, offset, and span
        // on temperature, humidity, continentalness,
        // erosion, and weirdness. The per-axis boxes
        // above pin the values; this pins the copies
        // to each other, so one copy drifting on any
        // non-depth axis (or offset) fails by name.
        for id in OCEAN_BIOME_IDS {
            let at = |depth: f32| {
                let found: Vec<_> = raw
                    .iter()
                    .filter(|point| {
                        point.biome == id
                            && point.spans[biome_params::AXIS_DEPTH]
                                == Span::point(depth)
                    })
                    .collect();
                assert_eq!(
                    found.len(),
                    1,
                    "ocean {id} must appear once at depth {depth}"
                );
                found[0]
            };
            let shallow_copy = at(0.0);
            let deep_copy = at(1.0);
            assert_eq!(shallow_copy.biome, deep_copy.biome);
            assert_eq!(
                shallow_copy.offset, deep_copy.offset,
                "ocean {id} depth-copy offset"
            );
            // Offset identity is bitwise, not just `==`:
            // -0.0 == 0.0, so equality alone would let one
            // depth copy drift to negative zero. Both
            // copies must carry exactly +0.0 (the
            // unverified builder offset; offsets are not
            // transcribed, see the claim pins below), and
            // the quantized offset the searcher actually
            // compares must be identically 0 on both.
            assert_eq!(
                shallow_copy.offset.to_bits(),
                deep_copy.offset.to_bits(),
                "ocean {id} depth-copy offset bits"
            );
            for copy in [shallow_copy, deep_copy] {
                assert_eq!(
                    copy.offset.to_bits(),
                    0.0f32.to_bits(),
                    "ocean {id} depth-copy offset must be +0.0"
                );
                assert_eq!(
                    biome_params::quantize_coord(copy.offset),
                    0,
                    "ocean {id} depth-copy quantized offset"
                );
            }
            assert_eq!(
                shallow_copy.spans[biome_params::AXIS_DEPTH],
                Span::point(0.0),
                "ocean {id} shallow depth"
            );
            assert_eq!(
                deep_copy.spans[biome_params::AXIS_DEPTH],
                Span::point(1.0),
                "ocean {id} deep depth"
            );
            for axis in [
                biome_params::AXIS_TEMPERATURE,
                biome_params::AXIS_HUMIDITY,
                biome_params::AXIS_CONTINENTALNESS,
                biome_params::AXIS_EROSION,
                biome_params::AXIS_WEIRDNESS,
            ] {
                assert_eq!(
                    shallow_copy.spans[axis], deep_copy.spans[axis],
                    "ocean {id} depth copies differ on axis {axis}"
                );
                // Identity is bitwise on every axis, not
                // just `==` (which equates -0.0 with +0.0):
                // both endpoint bit patterns must match
                // exactly between the copies, and their
                // quantized endpoints -- the values the
                // searcher actually compares -- must too.
                assert_eq!(
                    (
                        shallow_copy.spans[axis].min.to_bits(),
                        shallow_copy.spans[axis].max.to_bits(),
                    ),
                    (
                        deep_copy.spans[axis].min.to_bits(),
                        deep_copy.spans[axis].max.to_bits(),
                    ),
                    "ocean {id} depth copies differ bitwise on axis {axis}"
                );
                assert_eq!(
                    (
                        biome_params::quantize_coord(
                            shallow_copy.spans[axis].min
                        ),
                        biome_params::quantize_coord(
                            shallow_copy.spans[axis].max
                        ),
                    ),
                    (
                        biome_params::quantize_coord(
                            deep_copy.spans[axis].min
                        ),
                        biome_params::quantize_coord(
                            deep_copy.spans[axis].max
                        ),
                    ),
                    "ocean {id} depth copies differ quantized on axis {axis}"
                );
            }
            // Depth itself is pinned bitwise too: the
            // shallow copy is exactly +0.0..=+0.0 (bits
            // 0,0 -- never -0.0) and the deep copy
            // exactly 1.0..=1.0, quantized 0 / 10_000.
            // `Span::point` equality above cannot see a
            // signed-zero shallow depth.
            assert_eq!(
                (
                    shallow_copy.spans[biome_params::AXIS_DEPTH]
                        .min
                        .to_bits(),
                    shallow_copy.spans[biome_params::AXIS_DEPTH]
                        .max
                        .to_bits(),
                ),
                (0, 0),
                "ocean {id} shallow depth must be +0.0 bitwise"
            );
            assert_eq!(
                (
                    deep_copy.spans[biome_params::AXIS_DEPTH]
                        .min
                        .to_bits(),
                    deep_copy.spans[biome_params::AXIS_DEPTH]
                        .max
                        .to_bits(),
                ),
                (1.0f32.to_bits(), 1.0f32.to_bits()),
                "ocean {id} deep depth must be 1.0 bitwise"
            );
            assert_eq!(
                biome_params::quantize_coord(
                    shallow_copy.spans[biome_params::AXIS_DEPTH].min
                ),
                0,
                "ocean {id} shallow quantized depth"
            );
            assert_eq!(
                biome_params::quantize_coord(
                    deep_copy.spans[biome_params::AXIS_DEPTH].min
                ),
                10_000,
                "ocean {id} deep quantized depth"
            );
            // Whole-point identity except depth, as one
            // ParameterPoint equality -- not only the
            // per-axis list above: normalizing the
            // shallow copy's depth span to the deep
            // copy's must reproduce the deep copy
            // exactly (biome, offset, every span), and
            // vice versa, so no field or axis can drift
            // between the copies unseen by a named-axis
            // list. PartialEq still equates -0.0 with
            // +0.0, so offset plus every non-depth
            // endpoint are also compared bitwise as a
            // single tuple, and the depth endpoints'
            // quantized maxima (only the minima are
            // pinned above) are exact, with the copies
            // separated by exactly 10_000 quantized.
            let mut shallow_as_deep = *shallow_copy;
            shallow_as_deep.spans[biome_params::AXIS_DEPTH] =
                deep_copy.spans[biome_params::AXIS_DEPTH];
            assert_eq!(
                shallow_as_deep, *deep_copy,
                "ocean {id} shallow copy normalized to \
                 deep depth must equal deep copy whole"
            );
            let mut deep_as_shallow = *deep_copy;
            deep_as_shallow.spans[biome_params::AXIS_DEPTH] =
                shallow_copy.spans[biome_params::AXIS_DEPTH];
            assert_eq!(
                deep_as_shallow, *shallow_copy,
                "ocean {id} deep copy normalized to \
                 shallow depth must equal shallow copy whole"
            );
            let copy_bits = |copy: &ParameterPoint| {
                [
                    copy.offset.to_bits(),
                    copy.spans[biome_params::AXIS_TEMPERATURE]
                        .min
                        .to_bits(),
                    copy.spans[biome_params::AXIS_TEMPERATURE]
                        .max
                        .to_bits(),
                    copy.spans[biome_params::AXIS_HUMIDITY]
                        .min
                        .to_bits(),
                    copy.spans[biome_params::AXIS_HUMIDITY]
                        .max
                        .to_bits(),
                    copy.spans[biome_params::AXIS_CONTINENTALNESS]
                        .min
                        .to_bits(),
                    copy.spans[biome_params::AXIS_CONTINENTALNESS]
                        .max
                        .to_bits(),
                    copy.spans[biome_params::AXIS_EROSION]
                        .min
                        .to_bits(),
                    copy.spans[biome_params::AXIS_EROSION]
                        .max
                        .to_bits(),
                    copy.spans[biome_params::AXIS_WEIRDNESS]
                        .min
                        .to_bits(),
                    copy.spans[biome_params::AXIS_WEIRDNESS]
                        .max
                        .to_bits(),
                ]
            };
            assert_eq!(
                copy_bits(shallow_copy),
                copy_bits(deep_copy),
                "ocean {id} depth copies differ bitwise \
                 in offset/non-depth endpoints"
            );
            assert_eq!(
                biome_params::quantize_coord(
                    shallow_copy.spans[biome_params::AXIS_DEPTH].max
                ),
                0,
                "ocean {id} shallow quantized depth max"
            );
            assert_eq!(
                biome_params::quantize_coord(
                    deep_copy.spans[biome_params::AXIS_DEPTH].max
                ),
                10_000,
                "ocean {id} deep quantized depth max"
            );
            assert_eq!(
                biome_params::quantize_coord(
                    deep_copy.spans[biome_params::AXIS_DEPTH].min
                ) - biome_params::quantize_coord(
                    shallow_copy.spans[biome_params::AXIS_DEPTH].min
                ),
                10_000,
                "ocean {id} depth copies quantized separation"
            );
        }
        // Mushroom depth-copy identity, pairwise and
        // all-axes, like the oceans above: the depth-0
        // and depth-1 mushroom_fields points must be
        // the same point except depth itself --
        // identical biome, offset, and span on
        // temperature, humidity, continentalness,
        // erosion, and weirdness. The per-depth
        // weirdness pin above names one axis; this
        // pins the copies to each other, so one copy
        // drifting on any non-depth axis (or offset)
        // fails by name. Exact box values are pinned
        // too, so both copies drifting together
        // cannot pass on identity alone: full-range
        // temperature/humidity/erosion/weirdness and
        // mushroom continentalness -1.2..=-1.05.
        {
            let at = |depth: f32| {
                let found: Vec<_> = raw
                    .iter()
                    .filter(|point| {
                        point.biome
                            == biome_params::BIOME_MUSHROOM_FIELDS
                            && point.spans[biome_params::AXIS_DEPTH]
                                == Span::point(depth)
                    })
                    .collect();
                assert_eq!(
                    found.len(),
                    1,
                    "mushroom_fields must appear once at \
                     depth {depth}"
                );
                found[0]
            };
            let shallow_copy = at(0.0);
            let deep_copy = at(1.0);
            assert_eq!(shallow_copy.biome, deep_copy.biome);
            assert_eq!(
                shallow_copy.offset, deep_copy.offset,
                "mushroom_fields depth-copy offset"
            );
            // Offset identity is bitwise, not just `==`:
            // -0.0 == 0.0, so equality alone would let
            // one depth copy drift to negative zero.
            // Both copies must carry exactly +0.0 (the
            // unverified builder offset; offsets are
            // not transcribed), and the quantized
            // offset the searcher actually compares
            // must be identically 0 on both.
            assert_eq!(
                shallow_copy.offset.to_bits(),
                deep_copy.offset.to_bits(),
                "mushroom_fields depth-copy offset bits"
            );
            for copy in [shallow_copy, deep_copy] {
                assert_eq!(
                    copy.offset.to_bits(),
                    0.0f32.to_bits(),
                    "mushroom_fields depth-copy offset \
                     must be +0.0"
                );
                assert_eq!(
                    biome_params::quantize_coord(copy.offset),
                    0,
                    "mushroom_fields depth-copy quantized \
                     offset"
                );
                assert_eq!(
                    copy.spans[biome_params::AXIS_TEMPERATURE],
                    Span::full(),
                    "mushroom_fields temperature"
                );
                assert_eq!(
                    copy.spans[biome_params::AXIS_HUMIDITY],
                    Span::full(),
                    "mushroom_fields humidity"
                );
                assert_eq!(
                    copy.spans
                        [biome_params::AXIS_CONTINENTALNESS],
                    Span::new(-1.2, -1.05),
                    "mushroom_fields continentalness"
                );
                assert_eq!(
                    copy.spans[biome_params::AXIS_EROSION],
                    Span::full(),
                    "mushroom_fields erosion"
                );
                assert_eq!(
                    copy.spans[biome_params::AXIS_WEIRDNESS],
                    Span::full(),
                    "mushroom_fields weirdness"
                );
            }
            assert_eq!(
                shallow_copy.spans[biome_params::AXIS_DEPTH],
                Span::point(0.0),
                "mushroom_fields shallow depth"
            );
            assert_eq!(
                deep_copy.spans[biome_params::AXIS_DEPTH],
                Span::point(1.0),
                "mushroom_fields deep depth"
            );
            for axis in [
                biome_params::AXIS_TEMPERATURE,
                biome_params::AXIS_HUMIDITY,
                biome_params::AXIS_CONTINENTALNESS,
                biome_params::AXIS_EROSION,
                biome_params::AXIS_WEIRDNESS,
            ] {
                assert_eq!(
                    shallow_copy.spans[axis], deep_copy.spans[axis],
                    "mushroom_fields depth copies differ \
                     on axis {axis}"
                );
                // Span identity is bitwise on both
                // endpoints too: Span equality alone
                // would let a -0.0 endpoint pass as
                // +0.0 on one copy.
                assert_eq!(
                    (
                        shallow_copy.spans[axis].min.to_bits(),
                        shallow_copy.spans[axis].max.to_bits(),
                    ),
                    (
                        deep_copy.spans[axis].min.to_bits(),
                        deep_copy.spans[axis].max.to_bits(),
                    ),
                    "mushroom_fields depth copies differ \
                     in endpoint bits on axis {axis}"
                );
            }
            // Whole-box exact pin: each depth copy is
            // exactly this ParameterPoint in axis order
            // [temperature, humidity, continentalness,
            // erosion, depth, weirdness] -- biome id 14
            // itself, not just the named constant, and
            // offset +0.0. Endpoint bits are compared
            // against the expected box too, so a -0.0
            // depth endpoint (== +0.0) cannot pass, and
            // the quantized box the searcher compares
            // is exact on every axis, continentalness
            // -12000..=-10500 included.
            for (copy, depth) in
                [(shallow_copy, 0.0f32), (deep_copy, 1.0f32)]
            {
                let expected = ParameterPoint {
                    spans: [
                        Span::full(),
                        Span::full(),
                        Span::new(-1.2, -1.05),
                        Span::full(),
                        Span::point(depth),
                        Span::full(),
                    ],
                    offset: 0.0,
                    biome: 14,
                };
                assert_eq!(
                    *copy, expected,
                    "mushroom_fields depth {depth} exact box"
                );
                for axis in 0..6 {
                    assert_eq!(
                        (
                            copy.spans[axis].min.to_bits(),
                            copy.spans[axis].max.to_bits(),
                        ),
                        (
                            expected.spans[axis].min.to_bits(),
                            expected.spans[axis].max.to_bits(),
                        ),
                        "mushroom_fields depth {depth} endpoint bits axis {axis}"
                    );
                }
                let depth_q = if depth == 0.0 {
                    (0, 0)
                } else {
                    (10_000, 10_000)
                };
                let quantized: Vec<_> = copy
                    .spans
                    .iter()
                    .map(|span| {
                        (
                            biome_params::quantize_coord(span.min),
                            biome_params::quantize_coord(span.max),
                        )
                    })
                    .collect();
                assert_eq!(
                    quantized,
                    vec![
                        (-10_000, 10_000),
                        (-10_000, 10_000),
                        (-12_000, -10_500),
                        (-10_000, 10_000),
                        depth_q,
                        (-10_000, 10_000),
                    ],
                    "mushroom_fields depth {depth} quantized exact box"
                );
            }
            // Searched quantized box pin: the raw-box
            // pin above quantizes the generator's spans
            // locally, so a drift in the production
            // conversion into Horizon's index
            // (`horizon_climate_point`: axis order,
            // span quantization, offset) would pass it
            // unseen. Read the mushroom entries back
            // from the constructed overworld index the
            // searcher actually matches: exactly two
            // `minecraft:mushroom_fields` entries (never
            // the Bedrock alias `mushroom_island`),
            // offset quantized 0, coordinates exact in
            // axis order [temperature, humidity,
            // continentalness, erosion, depth,
            // weirdness] -- full-range except
            // continentalness -12000..=-10500 and the
            // depth point (0 shallow, 10000 deep).
            let searched: Vec<_> = BedrockBiomeSource::overworld()
                .inner
                .parameters()
                .entries()
                .iter()
                .filter(|(_, name)| {
                    name == "minecraft:mushroom_fields"
                })
                .collect();
            assert_eq!(
                searched.len(),
                2,
                "searched mushroom_fields entry count"
            );
            for depth_q in [0i64, 10_000] {
                let at_depth: Vec<_> = searched
                    .iter()
                    .filter(|(point, _)| {
                        point.coordinates
                            [biome_params::AXIS_DEPTH]
                            .min
                            == depth_q
                            && point.coordinates
                                [biome_params::AXIS_DEPTH]
                                .max
                                == depth_q
                    })
                    .collect();
                assert_eq!(
                    at_depth.len(),
                    1,
                    "searched mushroom_fields must appear \
                     once at quantized depth {depth_q}"
                );
                let point = at_depth[0].0;
                assert_eq!(
                    point.offset, 0,
                    "searched mushroom_fields depth \
                     {depth_q} quantized offset"
                );
                let coordinates: Vec<_> = point
                    .coordinates
                    .iter()
                    .map(|span| (span.min, span.max))
                    .collect();
                assert_eq!(
                    coordinates,
                    vec![
                        (-10_000, 10_000),
                        (-10_000, 10_000),
                        (-12_000, -10_500),
                        (-10_000, 10_000),
                        (depth_q, depth_q),
                        (-10_000, 10_000),
                    ],
                    "mushroom_fields searched quantized \
                     exact box depth {depth_q}"
                );
            }
            // Literal-bitwise raw-to-searched tie: the
            // pins above compare endpoints against
            // `Span::full()` / `Span::point(depth)`
            // themselves, so a one-ulp drift inside
            // those shared constructors (quantizing to
            // the same -10000..=10000) would pass every
            // equality, bit, and quantized check. Pin
            // the endpoint bit patterns as literals
            // (full = -1.0/1.0, continentalness =
            // -1.2/-1.05), pin the axis constants to
            // their literal positions, and tie each
            // raw depth copy to its searched entry:
            // biome 14, offset bits +0.0, quantized
            // offset 0, and searched offset 0 as one
            // tuple, with every searched coordinate
            // equal both to the quantized raw span and
            // to quantizing the literal endpoint bits
            // (so -1.05 must quantize to exactly
            // -10500 through the production quantizer,
            // not merely sit in a span that does).
            // No alias entry may hide elsewhere in the
            // index either: the count above only
            // filters `minecraft:mushroom_fields`, so
            // an extra `mushroom_island` entry would
            // pass it unseen.
            assert_eq!(
                (
                    biome_params::AXIS_TEMPERATURE,
                    biome_params::AXIS_HUMIDITY,
                    biome_params::AXIS_CONTINENTALNESS,
                    biome_params::AXIS_EROSION,
                    biome_params::AXIS_DEPTH,
                    biome_params::AXIS_WEIRDNESS,
                ),
                (0, 1, 2, 3, 4, 5),
                "mushroom_fields axis order literals"
            );
            // Exhaustive mushroom-name census, not
            // just exact alias spellings: any entry
            // whose name mentions mushroom at all --
            // `mushroom_island` or
            // `mushroom_island_shore`, bare,
            // `minecraft:`-prefixed, in another
            // namespace, or in another casing, a bare
            // `mushroom_fields`, or a shore entry --
            // must be one of the two searched
            // `minecraft:mushroom_fields` depth
            // copies counted above. The shore biome
            // 15 has no climate producer, so no
            // searched shore entry may exist either:
            // the census is exactly those two names.
            let alias_source =
                BedrockBiomeSource::overworld();
            let mushroom_named: Vec<_> = alias_source
                .inner
                .parameters()
                .entries()
                .iter()
                .filter(|(_, name)| {
                    name.to_ascii_lowercase()
                        .contains("mushroom")
                })
                .map(|(_, name)| name.as_str())
                .collect();
            assert_eq!(
                mushroom_named,
                vec![
                    "minecraft:mushroom_fields",
                    "minecraft:mushroom_fields",
                ],
                "searched mushroom-named entries must \
                 be exactly the two mushroom_fields \
                 copies, no mushroom_island entry"
            );
            // Census literal-bits pin: the name census
            // above cannot tell its two identical names
            // apart, so a depth-order swap, a move of
            // either copy in the entry list, or a
            // coordinate/offset drift that the
            // find-by-depth pins below re-sort away
            // would pass it. Pin the census itself, in
            // entry order, as literals: entry index
            // (mushroom is built first, shallow then
            // deep, so indices 0 and 1), name length
            // and bytes, offset bits, and every
            // quantized coordinate endpoint as its
            // exact u64 bit pattern (-10000 =
            // 0xffff_ffff_ffff_d8f0, 10000 = 0x2710,
            // -12000 = 0xffff_ffff_ffff_d120, -10500 =
            // 0xffff_ffff_ffff_d6fc) in axis order.
            let mushroom_census_bits: Vec<_> = alias_source
                .inner
                .parameters()
                .entries()
                .iter()
                .enumerate()
                .filter(|(_, (_, name))| {
                    name.to_ascii_lowercase()
                        .contains("mushroom")
                })
                .map(|(index, (point, name))| {
                    (
                        index,
                        name.len(),
                        name.as_bytes(),
                        point.offset as u64,
                        point.coordinates.map(|span| {
                            (span.min as u64, span.max as u64)
                        }),
                    )
                })
                .collect();
            assert_eq!(
                mushroom_census_bits,
                vec![
                    (
                        0usize,
                        25usize,
                        b"minecraft:mushroom_fields" as &[u8],
                        0u64,
                        [
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                            (
                                0xffff_ffff_ffff_d120u64,
                                0xffff_ffff_ffff_d6fcu64,
                            ),
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                            (0u64, 0u64),
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                        ],
                    ),
                    (
                        1usize,
                        25usize,
                        b"minecraft:mushroom_fields" as &[u8],
                        0u64,
                        [
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                            (
                                0xffff_ffff_ffff_d120u64,
                                0xffff_ffff_ffff_d6fcu64,
                            ),
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                            (0x2710u64, 0x2710u64),
                            (
                                0xffff_ffff_ffff_d8f0u64,
                                0x2710u64,
                            ),
                        ],
                    ),
                ],
                "searched mushroom census literal bits \
                 in entry order"
            );
            for (copy, depth_q, depth_bits) in [
                (shallow_copy, 0i64, (0u32, 0u32)),
                (
                    deep_copy,
                    10_000i64,
                    (0x3f80_0000u32, 0x3f80_0000u32),
                ),
            ] {
                let point = searched
                    .iter()
                    .find(|(point, _)| {
                        point.coordinates
                            [biome_params::AXIS_DEPTH]
                            .min
                            == depth_q
                            && point.coordinates
                                [biome_params::AXIS_DEPTH]
                                .max
                                == depth_q
                    })
                    .map(|(point, _)| *point)
                    .expect("searched mushroom depth copy");
                // Exact quantized offset, bitwise:
                // beside biome 14i32 and raw offset
                // bits 0u32 (+0.0, never -0.0), the
                // raw quantized offset and the
                // searched offset are each pinned as
                // typed i64 0 and as their exact
                // eight-byte bit pattern, so a type,
                // sign, or value drift in either
                // quantized offset fails here by name
                // at both mushroom depth copies.
                assert_eq!(
                    (
                        copy.biome,
                        copy.offset.to_bits(),
                        biome_params::quantize_coord(
                            copy.offset
                        ),
                        point.offset,
                        biome_params::quantize_coord(
                            copy.offset
                        )
                        .to_ne_bytes(),
                        point.offset.to_ne_bytes(),
                    ),
                    (
                        14i32,
                        0u32,
                        0i64,
                        0i64,
                        [0u8; 8],
                        [0u8; 8],
                    ),
                    "mushroom_fields depth {depth_q} \
                     exact quantized offset bitwise"
                );
                let literal_bits = [
                    (0xbf80_0000u32, 0x3f80_0000u32),
                    (0xbf80_0000u32, 0x3f80_0000u32),
                    (0xbf99_999au32, 0xbf86_6666u32),
                    (0xbf80_0000u32, 0x3f80_0000u32),
                    depth_bits,
                    (0xbf80_0000u32, 0x3f80_0000u32),
                ];
                assert_eq!(
                    (
                        literal_bits
                            [biome_params::AXIS_TEMPERATURE],
                        literal_bits
                            [biome_params::AXIS_HUMIDITY],
                        literal_bits
                            [biome_params::AXIS_CONTINENTALNESS],
                        literal_bits
                            [biome_params::AXIS_EROSION],
                        literal_bits
                            [biome_params::AXIS_DEPTH],
                        literal_bits
                            [biome_params::AXIS_WEIRDNESS],
                    ),
                    (
                        (0xbf80_0000u32, 0x3f80_0000u32),
                        (0xbf80_0000u32, 0x3f80_0000u32),
                        (0xbf99_999au32, 0xbf86_6666u32),
                        (0xbf80_0000u32, 0x3f80_0000u32),
                        depth_bits,
                        (0xbf80_0000u32, 0x3f80_0000u32),
                    ),
                    "mushroom_fields literal endpoint \
                     bits at axis positions depth \
                     {depth_q}"
                );
                for axis in 0..6 {
                    assert_eq!(
                        (
                            copy.spans[axis].min.to_bits(),
                            copy.spans[axis].max.to_bits(),
                        ),
                        literal_bits[axis],
                        "mushroom_fields literal endpoint \
                         bits depth {depth_q} axis {axis}"
                    );
                    let searched_span =
                        point.coordinates[axis];
                    assert_eq!(
                        (searched_span.min, searched_span.max),
                        (
                            biome_params::quantize_coord(
                                copy.spans[axis].min
                            ),
                            biome_params::quantize_coord(
                                copy.spans[axis].max
                            ),
                        ),
                        "mushroom_fields raw-to-searched \
                         quantized depth {depth_q} \
                         axis {axis}"
                    );
                    assert_eq!(
                        (searched_span.min, searched_span.max),
                        (
                            biome_params::quantize_coord(
                                f32::from_bits(
                                    literal_bits[axis].0
                                )
                            ),
                            biome_params::quantize_coord(
                                f32::from_bits(
                                    literal_bits[axis].1
                                )
                            ),
                        ),
                        "mushroom_fields literal-bits-to-\
                         quantized depth {depth_q} \
                         axis {axis}"
                    );
                }
            }
            // Searcher resolution per depth copy: the
            // box pins above prove both copies are
            // stored and indexed, not that either one
            // actually wins a search. At the
            // continentalness centre -1.125 (midpoint
            // of -1.2..=-1.05, inside no other box:
            // the nearest ocean band starts at -1.05)
            // each depth copy is the unique
            // zero-fitness point at its own depth, so
            // a fresh searcher (no previous-result tie
            // priming) must resolve mushroom_fields
            // 14 there -- at depth 1 as well as depth
            // 0, since a missing deep copy would lose
            // that query to a depth-1 deep ocean.
            // The full-range axes are probed at both
            // extremes too, so temperature, humidity,
            // erosion, and weirdness must be searched
            // full-range on both copies, not merely
            // stored that way.
            assert_eq!(
                biome_params::BIOME_MUSHROOM_FIELDS, 14
            );
            let resolve_source =
                BedrockBiomeSource::overworld();
            for depth in [0.0f64, 1.0] {
                for climate in [
                    [0.0, 0.0, -1.125, 0.0, depth, 0.0],
                    [-1.0, 1.0, -1.125, 1.0, depth, -1.0],
                    [1.0, -1.0, -1.125, -1.0, depth, 1.0],
                ] {
                    assert_eq!(
                        resolve_source
                            .searcher()
                            .find_climate(climate)
                            .unwrap(),
                        14,
                        "mushroom_fields depth {depth} \
                         climate {climate:?} must resolve"
                    );
                }
            }
        }
        assert!(
            !raw.iter().any(|point| point.biome == 41),
            "deep_warm_ocean 41 must stay absent"
        );
        assert!(!VANILLA_PRESET_TRANSCRIBED);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn ocean_box_centres_resolve_to_their_ocean() {
        // Ocean search pin: the box-data pin above does
        // not prove the production searcher actually
        // returns each ocean. At every ocean box centre
        // (temperature/continentalness band midpoints,
        // humidity/erosion/weirdness 0, depth 0) that
        // ocean is the unique zero-fitness point, so a
        // fresh overworld searcher must resolve exactly
        // it -- including warm ocean at both the deep
        // and shallow continentalness centres (there is
        // no deep warm ocean to win the deep centre).
        // Fresh searcher per query: no previous-result
        // tie priming can mask a wrong winner.
        use biome_params::{
            BIOME_COLD_OCEAN, BIOME_DEEP_COLD_OCEAN,
            BIOME_DEEP_FROZEN_OCEAN, BIOME_DEEP_LUKEWARM_OCEAN,
            BIOME_DEEP_OCEAN, BIOME_FROZEN_OCEAN,
            BIOME_LUKEWARM_OCEAN, BIOME_OCEAN, BIOME_WARM_OCEAN,
        };
        let shallow = -0.3225; // midpoint of [-0.455, -0.19]
        let deep = -0.7525; // midpoint of [-1.05, -0.455]
        // (temperature centre, continentalness centre, id)
        let centres = [
            (-0.725, shallow, BIOME_FROZEN_OCEAN),
            (-0.725, deep, BIOME_DEEP_FROZEN_OCEAN),
            (-0.3, shallow, BIOME_COLD_OCEAN),
            (-0.3, deep, BIOME_DEEP_COLD_OCEAN),
            (0.025, shallow, BIOME_OCEAN),
            (0.025, deep, BIOME_DEEP_OCEAN),
            (0.375, shallow, BIOME_LUKEWARM_OCEAN),
            (0.375, deep, BIOME_DEEP_LUKEWARM_OCEAN),
            (0.775, shallow, BIOME_WARM_OCEAN),
            (0.775, deep, BIOME_WARM_OCEAN),
        ];
        let source = BedrockBiomeSource::overworld();
        for (temperature, continentalness, id) in centres {
            assert_eq!(
                source
                    .searcher()
                    .find_climate([
                        temperature,
                        0.0,
                        continentalness,
                        0.0,
                        0.0,
                        0.0,
                    ])
                    .unwrap(),
                id,
                "ocean centre temp {temperature} cont {continentalness}"
            );
        }
    }

    #[test]
    fn preset_claim_follows_provenance_not_data_shape() {
        // Invented preset-*shaped* data (nonzero offset, NOT
        // vanilla data) searched through this boundary must
        // not move the overworld claim: provenance is the
        // contract, data shape is not evidence of
        // transcription. Guards against a future generated
        // list with plausible offsets being reported as the
        // vanilla preset.
        let points = [ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.25,
            biome: biome_params::BIOME_PLAINS,
        }];
        let source = BedrockBiomeSource::from_bedrock_points(&points).unwrap();
        assert_eq!(source.nonzero_offset_count(), 1);
        assert_eq!(
            OVERWORLD_PRESET_PROVENANCE,
            OverworldPresetProvenance::GeneratedLocalPoints
        );
        assert!(!VANILLA_PRESET_TRANSCRIBED);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(overworld_preset_blocker_audit().blocker_holds());
        // A partial-change audit (nonzero offsets under
        // generated provenance) must not read as blocker-held
        // or as transcribed: it is exactly the drift the
        // contract exists to catch.
        let drifted = PresetBlockerAudit {
            provenance: OverworldPresetProvenance::GeneratedLocalPoints,
            preset_transcribed: false,
            offsets_transcribed: false,
            point_count: 1,
            offset_range_quantized: Some((0, 2500)),
            nonzero_offset_count: 1,
            all_offsets_bitwise_zero: false,
            preset_evidence: None,
            offset_evidence: None,
        };
        assert!(!drifted.blocker_holds());
    }

    #[test]
    fn offset_honesty_coupling_rejects_nonzero_under_false_claim() {
        // Runtime half of the compile-time truth table above,
        // judged through the audit snapshot: synthetic
        // counts/ranges only, no preset data. The current
        // overworld audit is the one honest `false` row.
        let audit = overworld_preset_blocker_audit();
        assert!(audit.offset_honesty_holds(), "{audit:?}");
        assert!(audit.blocker_holds(), "{audit:?}");

        let snapshot = |offsets_transcribed, nonzero_offset_count, range| {
            // `audit_counts_producible`: a range spanning two
            // distinct offsets (e.g. the uncontradicted
            // `(0, 2500)` below) needs `point_count >= 2` —
            // one point cannot produce both endpoints.
            let point_count = match range {
                Some((lo, hi)) if lo != hi => 2,
                _ => 1,
            };
            PresetBlockerAudit {
                provenance: OverworldPresetProvenance::GeneratedLocalPoints,
                preset_transcribed: false,
                offsets_transcribed,
                point_count,
                offset_range_quantized: range,
                nonzero_offset_count,
                all_offsets_bitwise_zero: nonzero_offset_count == 0,
                preset_evidence: None,
                offset_evidence: offsets_transcribed.then_some("cited-source"),
            }
        };
        // `false` claim: nonzero searched offsets of either
        // sign are invented-or-unlabelled drift, and a
        // count/range pair disagreeing with itself vouches
        // for nothing. None may read as blocker-held.
        for drifted in [
            snapshot(false, 1, Some((0, 2500))),
            snapshot(false, 1, Some((-2500, 0))),
            snapshot(false, 0, Some((0, 2500))),
            snapshot(false, 1, Some((0, 0))),
            snapshot(false, 0, None),
            snapshot(false, 0, Some((1, 0))),
        ] {
            assert!(!drifted.offset_honesty_holds(), "{drifted:?}");
            assert!(!drifted.blocker_holds(), "{drifted:?}");
        }
        // A flipped `true` claim does not rescue an
        // inconsistent count/range pair either.
        for inconsistent in [
            snapshot(true, 1, Some((0, 0))),
            snapshot(true, 0, Some((0, 2500))),
            snapshot(true, 0, None),
        ] {
            assert!(!inconsistent.offset_honesty_holds(), "{inconsistent:?}");
            assert!(!inconsistent.blocker_holds(), "{inconsistent:?}");
        }
        // Consistent `true` over nonzero offsets is merely
        // uncontradicted, not proven transcribed — and with
        // generated provenance it still is not the blocker
        // state, so it cannot pass as either claim today.
        let uncontradicted = snapshot(true, 1, Some((0, 2500)));
        assert!(uncontradicted.offset_honesty_holds());
        assert!(!uncontradicted.blocker_holds());
        // The predicate itself, direct: the current claim
        // admits exactly the all-zero row.
        assert!(offset_claim_matches_searched_offsets(
            VANILLA_OFFSETS_TRANSCRIBED,
            0,
            Some((0, 0))
        ));
        assert!(!offset_claim_matches_searched_offsets(
            VANILLA_OFFSETS_TRANSCRIBED,
            1,
            Some((0, 2500))
        ));
    }

    #[test]
    fn nonzero_offsets_survive_construction_and_decide_winner() {
        // Invented points (NOT vanilla preset data): identical
        // full-range boxes differing only by offset. The
        // zero-offset point must win (fitness = offset^2,
        // matched against 0) whichever order they are listed
        // in, proving offsets are neither dropped nor zeroed
        // at this boundary — so when real preset offsets do
        // land, this lane will search them as-is.
        let mk = |offset: f32, biome: i32| ParameterPoint {
            spans: [Span::full(); 6],
            offset,
            biome,
        };
        for points in [
            [mk(0.25, biome_params::BIOME_PLAINS), mk(0.0, biome_params::BIOME_DESERT)],
            [mk(0.0, biome_params::BIOME_DESERT), mk(0.25, biome_params::BIOME_PLAINS)],
        ] {
            let source = BedrockBiomeSource::from_bedrock_points(&points).unwrap();
            assert_eq!(source.offset_range_quantized(), Some((0, 2500)));
            assert_eq!(source.nonzero_offset_count(), 1);
            assert_eq!(
                source.searcher().find_climate([0.0; 6]).unwrap(),
                biome_params::BIOME_DESERT
            );
        }
        // Same through the quantized-JSON import path: an
        // imported nonzero offset is searched, not normalised
        // away (import format only — still no preset claim).
        let json = two_biome_json().replace(
            "\"offset\":0,\"biome\":\"minecraft:plains\"",
            "\"offset\":2500,\"biome\":\"minecraft:plains\"",
        );
        let source = BedrockBiomeSource::from_quantized_json(&json).unwrap();
        assert_eq!(source.offset_range_quantized(), Some((0, 2500)));
        assert_eq!(source.nonzero_offset_count(), 1);
    }

    #[test]
    fn preset_offset_snapshot_through_production_sources() {
        // Snapshot of the offsets the production entry
        // points actually search today (defect-list-1945:
        // overworld preset offsets unverified). Overworld:
        // every generated point still carries the
        // unverified 0.0, so the searched range is exactly
        // (0, 0) with no nonzero offset — this pins the
        // current state, it is NOT a vanilla-preset claim;
        // a real preset landing must move this snapshot
        // together with VANILLA_OFFSETS_TRANSCRIBED.
        // Nether: the five published preset points carry
        // warped 0.375 / basalt 0.175 and 0 elsewhere, so
        // the searched range is (0, 3750) with 2 nonzero.
        let overworld = BedrockBiomeSource::overworld();
        assert_eq!(overworld.offset_range_quantized(), Some((0, 0)));
        assert_eq!(overworld.nonzero_offset_count(), 0);
        let nether = BedrockBiomeSource::nether();
        assert_eq!(nether.searcher().point_count(), 5);
        assert_eq!(nether.offset_range_quantized(), Some((0, 3750)));
        assert_eq!(nether.nonzero_offset_count(), 2);
    }

    #[test]
    fn corrupt_climate_values_are_rejected_not_competitive() {
        // Direct-caller hole biome_params already guards on its
        // side: NaN/huge values must error here too, on every
        // construction and query path, never win a search.
        let mk = |offset: f32| ParameterPoint {
            spans: [Span::full(); 6],
            offset,
            biome: biome_params::BIOME_PLAINS,
        };
        for bad in [f32::NAN, f32::INFINITY, 400_000.0, -50_001.0] {
            assert!(matches!(
                BedrockBiomeSource::from_bedrock_points(&[mk(bad)]),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "offset {bad}");
        }
        let nan_span = ParameterPoint {
            spans: [Span::new(f32::NAN, 1.0); 6],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points(&[nan_span]),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        // Quantized paths: i64 lanes Horizon does not bound.
        let json = two_biome_json().replace(
            "\"offset\":0,\"biome\":\"minecraft:plains\"",
            "\"offset\":9223372036854775807,\"biome\":\"minecraft:plains\"",
        );
        assert!(matches!(
            BedrockBiomeSource::from_quantized_json(&json),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        // Query paths, and rejection leaves the searcher usable
        // with its previous-result state untouched.
        let source = BedrockBiomeSource::from_quantized_json(two_biome_json()).unwrap();
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([-0.5, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        for bad in [[f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0, 0.0, f64::INFINITY, 0.0],
                    [1e30, 0.0, 0.0, 0.0, 0.0, 0.0]] {
            assert!(matches!(
                searcher.find_climate(bad),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "climate {bad:?}");
        }
        assert!(matches!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], f64::NAN),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        let mut target = HorizonTargetPoint::from_values([0.5; 6]);
        target.temperature = i64::MAX;
        assert!(matches!(
            searcher.find_target(target),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        assert_eq!(
            searcher.find_climate([0.5, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT
        );
        // Bound itself is accepted and searched (output effect).
        let edge = BedrockBiomeSource::from_bedrock_points(&[mk(50_000.0)]).unwrap();
        assert_eq!(edge.offset_range_quantized(), Some((500_000_000, 500_000_000)));
        assert_eq!(
            edge.searcher().find_climate([50_000.0; 6]).unwrap(),
            biome_params::BIOME_PLAINS
        );
    }

    #[test]
    fn quantized_points_reject_inverted_spans_and_negative_offsets() {
        // Horizon's index accepts both shapes silently: an
        // inverted span's distance is never 0, and a negative
        // offset squares to its positive twin. Quantized
        // points claim codec shape, so this boundary rejects
        // them on both quantized entry paths.
        let json = two_biome_json().replace("[-10000,0]", "[0,-10000]");
        assert!(matches!(
            BedrockBiomeSource::from_quantized_json(&json),
            Err(BedrockBiomeError::InvalidParameterPoint)
        ));
        let json = two_biome_json().replace(
            "\"offset\":0,\"biome\":\"minecraft:plains\"",
            "\"offset\":-2500,\"biome\":\"minecraft:plains\"",
        );
        assert!(matches!(
            BedrockBiomeSource::from_quantized_json(&json),
            Err(BedrockBiomeError::InvalidParameterPoint)
        ));
        use horizon_world::worldgen::climate::Parameter;
        let inverted = HorizonParameterPoint {
            coordinates: [Parameter::new(10, -10); 6],
            offset: 0,
        };
        assert!(matches!(
            BedrockBiomeSource::from_horizon_entries(vec![(
                inverted,
                "minecraft:plains".to_owned()
            )]),
            Err(BedrockBiomeError::InvalidParameterPoint)
        ));
        // The Bedrock-points path keeps the production
        // contract biome_params documents (finite inverted
        // spans / out-of-codec offsets accepted), so the
        // asymmetry is pinned, not accidental.
        let point = ParameterPoint {
            spans: [Span::new(1.0, -1.0); 6],
            offset: -0.25,
            biome: biome_params::BIOME_PLAINS,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[point]).unwrap();
        assert_eq!(
            source.searcher().find_climate([0.0; 6]).unwrap(),
            biome_params::BIOME_PLAINS
        );
    }

    #[test]
    fn error_source_and_name_resolution_edges() {
        use std::error::Error as _;
        let horizon = BedrockBiomeError::Index(IndexError::Empty);
        assert!(horizon.source().is_some());
        assert!(BedrockBiomeError::ClimateOutOfBound.source().is_none());
        assert!(BedrockBiomeError::InvalidParameterPoint
            .to_string()
            .contains("inverted span"));
        // Only bare or minecraft:-prefixed exact names map;
        // no namespace guessing, case folding, or trimming.
        for name in ["other:plains", "Minecraft:plains", " plains", "",
                     "minecraft:minecraft:plains"] {
            assert!(
                bedrock_id_in(biome_params::BEDROCK_BIOME_NAMES, name).is_err(),
                "{name:?}"
            );
        }
    }

    #[test]
    fn find_target_report_matches_biome_params_find_and_reset() {
        // The reporting contract biome_params::BiomeSearcher::find
        // serves by delegating here (its retained entry copy is
        // deleted; Horizon's own index is the sole entry list)
        // must match a direct searcher. Same query sequence on
        // both (previous-result state evolves in lockstep).
        let source = BedrockBiomeSource::overworld();
        let mut ours = source.searcher();
        let mut local = biome_params::BiomeSearcher::overworld();
        assert_eq!(ours.point_count(), local.point_count());
        assert_eq!(ours.point_count(), source.point_count());
        for climate in [[0.0; 6], [-0.8, 0.4, 0.2, -0.3, 0.0, 0.5],
                        [0.9, -0.6, 0.4, 0.1, 0.0, -0.2],
                        [0.0, 0.0, 0.9, 0.0, 0.5, 0.0]] {
            let report = ours
                .find_target_report(HorizonTargetPoint::from_values(
                    climate.map(|v| v as f32)))
                .unwrap();
            assert_eq!(report, local.find(&biome_params::TargetPoint::new(climate)),
                       "climate {climate:?}");
            // Index names a point of the winning biome at the
            // reported fitness (global-minimum check is in the
            // brute-force test above).
            let points = biome_params::overworld_points();
            assert_eq!(points[report.2].biome, report.0);
            assert_eq!(
                biome_params::fitness(&points[report.2],
                                      &biome_params::TargetPoint::new(climate)),
                report.1);
        }
        // Deterministic tie, mirroring biome_params' fixture:
        // desert listed first wins the exact tie at 0 on a
        // fresh searcher, but Horizon's previous-result state
        // is preserved across queries (vanilla contract), so
        // after plains was the unique winner plains holds the
        // tie until an explicit reset restores tree order.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let mut searcher = source.searcher();
        assert_eq!(searcher.point_count(), 2);
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(
            searcher.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_PLAINS, 5000 * 5000, 1));
        searcher.reset_previous();
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT);
        // Out-of-bound report target: rejected before the
        // search, leaving the primed previous-result state
        // untouched, so plains still holds the next tie.
        assert_eq!(searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
                   biome_params::BIOME_PLAINS);
        let mut bad = HorizonTargetPoint::from_values([0.0; 6]);
        bad.temperature = i64::MAX;
        assert!(matches!(searcher.find_target_report(bad),
                         Err(BedrockBiomeError::ClimateOutOfBound)));
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS);
    }

    #[test]
    fn exact_tie_winner_follows_previous_result() {
        // Desert [0.5, 1.0] listed first, plains [-1.0, -0.5]:
        // at temperature 0 both are exactly 0.5 away — an
        // exact-fitness tie Horizon's previous-result leaf
        // breaks by whichever biome won the previous query
        // on that searcher (vanilla Climate.RTree contract;
        // no per-query reset). Only a fresh searcher or an
        // explicit reset_previous resolves it in tree order.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let tie = [0.0; 6];
        let plains_only = [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0];
        let desert_only = [0.75, 0.0, 0.0, 0.0, 0.0, 0.0];
        // Two searchers primed with opposite unique winners,
        // then interleaved tie/unique queries on both, via
        // find_climate and find_target_report alike.
        let mut a = source.searcher();
        let mut b = source.searcher();
        assert_eq!(a.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(b.find_climate(desert_only).unwrap(),
                   biome_params::BIOME_DESERT);
        for round in 0..4 {
            // a/b start primed plains/desert and flip each
            // round; each holds its own primed winner at the
            // tie, via find_climate and find_target_report.
            let (a_winner, a_index, b_winner, b_index) = if round % 2 == 0 {
                (biome_params::BIOME_PLAINS, 1, biome_params::BIOME_DESERT, 0)
            } else {
                (biome_params::BIOME_DESERT, 0, biome_params::BIOME_PLAINS, 1)
            };
            assert_eq!(a.find_climate(tie).unwrap(), a_winner, "round {round}");
            assert_eq!(
                a.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                    .unwrap(),
                (a_winner, 5000 * 5000, a_index), "round {round}");
            assert_eq!(b.find_climate(tie).unwrap(), b_winner, "round {round}");
            assert_eq!(
                b.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                    .unwrap(),
                (b_winner, 5000 * 5000, b_index), "round {round}");
            // Re-prime each with the opposite unique winner;
            // the next tie follows the new previous result.
            let (a_prime, b_prime) = if round % 2 == 0 {
                (desert_only, plains_only)
            } else {
                (plains_only, desert_only)
            };
            assert_eq!(a.find_climate(a_prime).unwrap(), b_winner, "round {round}");
            assert_eq!(b.find_climate(b_prime).unwrap(), a_winner, "round {round}");
            assert_eq!(a.find_climate(tie).unwrap(), b_winner, "round {round}");
            assert_eq!(b.find_climate(tie).unwrap(), a_winner, "round {round}");
        }
        // A brand-new searcher has no previous result, so
        // the tie resolves in fresh tree order (desert).
        assert_eq!(source.searcher().find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
    }

    #[test]
    fn exact_tie_ignores_previous_winner_outside_the_tie() {
        // Previous-result state only breaks a tie it is
        // part of: a primed winner that is strictly worse
        // at the tie point must neither hold nor block it —
        // the tie resolves exactly as a fresh searcher's.
        // Desert/plains tie at the origin (5000 units each
        // on temperature); meadow (humidity [0.5, 1.0],
        // offset 0.1) is 5000^2 + 1000^2 there, strictly
        // worse, but primes uniquely at humidity 0.75
        // (1000^2 against the pair's 5000^2).
        let mk = |temp: Span, humidity: Span, offset: f32, biome: i32| {
            ParameterPoint {
                spans: [temp, humidity, Span::full(), Span::full(),
                        Span::full(), Span::full()],
                offset,
                biome,
            }
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), Span::full(), 0.0,
               biome_params::BIOME_DESERT),
            mk(Span::new(-1.0, -0.5), Span::full(), 0.0,
               biome_params::BIOME_PLAINS),
            mk(Span::full(), Span::new(0.5, 1.0), 0.1,
               biome_params::BIOME_MEADOW),
        ]).unwrap();
        let tie = HorizonTargetPoint::from_values([0.0; 6]);
        // Fresh tree-order winner of the pair (never meadow).
        let fresh = source.searcher().find_target_report(tie).unwrap();
        assert_eq!(fresh.1, 5000 * 5000);
        assert!(fresh == (biome_params::BIOME_DESERT, 5000 * 5000, 0)
                || fresh == (biome_params::BIOME_PLAINS, 5000 * 5000, 1),
                "fresh tie report {fresh:?}");
        let mut searcher = source.searcher();
        for round in 0..2 {
            // Prime the outsider, then the tie must match
            // fresh exactly — and repeating it holds that
            // winner (state advanced past meadow), while
            // re-priming meadow never latches it either.
            assert_eq!(
                searcher.find_climate([0.0, 0.75, 0.0, 0.0, 0.0, 0.0]).unwrap(),
                biome_params::BIOME_MEADOW, "round {round}");
            assert_eq!(searcher.find_target_report(tie).unwrap(), fresh,
                       "round {round}");
            assert_eq!(searcher.find_climate([0.0; 6]).unwrap(), fresh.0,
                       "round {round}");
        }
    }

    #[test]
    fn reset_previous_is_idempotent_per_chunk_trim_boundary() {
        // Same exact-tie fixture as above. The integrator may
        // call reset_previous at per-chunk/trim boundaries;
        // pin that contract directly. Queries do NOT
        // auto-reset: without the explicit call a primed
        // plains winner would keep holding the tie, so every
        // post-reset desert tie below proves the reset ran.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let tie = [0.0; 6];
        let plains_only = [-0.75, 0.0, 0.0, 0.0, 0.0, 0.0];
        let desert_only = [0.75, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut searcher = source.searcher();
        // Before any query, and repeatedly: no-op, no panic.
        searcher.reset_previous();
        searcher.reset_previous();
        assert_eq!(searcher.point_count(), 2);
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        // Prime with the opposite unique winner, reset at the
        // chunk boundary: next answers equal a fresh searcher
        // for tie and non-tie alike, point_count untouched.
        for chunk in 0..3 {
            assert_eq!(searcher.find_climate(plains_only).unwrap(),
                       biome_params::BIOME_PLAINS, "chunk {chunk}");
            searcher.reset_previous();
            searcher.reset_previous();
            let mut fresh = source.searcher();
            for climate in [tie, plains_only, desert_only] {
                assert_eq!(searcher.find_climate(climate).unwrap(),
                           fresh.find_climate(climate).unwrap(),
                           "chunk {chunk} climate {climate:?}");
            }
            assert_eq!(searcher.point_count(), fresh.point_count());
        }
        // Prime plains first (the loop above ends desert-
        // primed, where a fresh tie is desert anyway and
        // would prove nothing): a rejected query leaves the
        // primed state untouched, then reset still clears
        // it — tie, fitness and index all as fresh.
        assert_eq!(searcher.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert!(matches!(searcher.find_climate([f64::NAN; 6]),
                         Err(BedrockBiomeError::ClimateOutOfBound)));
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS);
        searcher.reset_previous();
        searcher.reset_previous();
        assert_eq!(
            searcher.find_target_report(HorizonTargetPoint::from_values([0.0; 6]))
                .unwrap(),
            (biome_params::BIOME_DESERT, 25_000_000, 0));
        assert_eq!(searcher.point_count(), 2);
        // Reset is per-searcher, not source-global: clearing
        // one searcher must not clear another searcher over
        // the same source, in either direction.
        let mut other = source.searcher();
        assert_eq!(searcher.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(other.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        searcher.reset_previous();
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(other.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS);
        assert_eq!(searcher.find_climate(plains_only).unwrap(),
                   biome_params::BIOME_PLAINS);
        other.reset_previous();
        assert_eq!(other.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS);
    }

    #[test]
    fn cave_biome_constants_pin_biome_params_and_worldgen_duplicates() {
        // This module is the `pub(crate)` owner of the cave
        // constants (section at the top of the file); the
        // literal definitions still present in the shared
        // `biome_params` / `worldgen` files are integrator-
        // owned duplicates, not deleted in this lane. Pin
        // every copy equal so they cannot drift before the
        // integrator re-points those files here.
        assert_eq!(CAVE_BIOME_IDS, [187, 188, 190]);
        assert_eq!(
            CAVE_BIOME_IDS,
            [BIOME_LUSH_CAVES, BIOME_DRIPSTONE_CAVES, BIOME_DEEP_DARK]
        );
        assert_eq!(BIOME_LUSH_CAVES, biome_params::BIOME_LUSH_CAVES);
        assert_eq!(BIOME_DRIPSTONE_CAVES, biome_params::BIOME_DRIPSTONE_CAVES);
        assert_eq!(BIOME_DEEP_DARK, biome_params::BIOME_DEEP_DARK);
        assert_eq!(CAVE_BIOME_IDS, biome_params::CAVE_BIOME_IDS);
        assert_eq!(BIOME_LUSH_CAVES, crate::worldgen::BIOME_LUSH_CAVES);
        assert_eq!(
            BIOME_DRIPSTONE_CAVES,
            crate::worldgen::BIOME_DRIPSTONE_CAVES
        );
        assert_eq!(BIOME_DEEP_DARK, crate::worldgen::BIOME_DEEP_DARK);
        // Distinct ids (also compile-time pinned above).
        for (i, id) in CAVE_BIOME_IDS.iter().enumerate() {
            assert!(!CAVE_BIOME_IDS[..i].contains(id), "duplicate cave id {id}");
        }
        // The predicate is exactly the set: it agrees with
        // `biome_params::is_cave_biome` on every named
        // overworld biome, and the ids flanking the cave
        // range (meadow / stony peaks / mangrove swamp) are
        // not cave biomes.
        for (id, _name) in biome_params::BEDROCK_BIOME_NAMES {
            assert_eq!(
                is_cave_biome(*id),
                biome_params::is_cave_biome(*id),
                "cave predicate disagrees on id {id}"
            );
            assert_eq!(is_cave_biome(*id), CAVE_BIOME_IDS.contains(id));
        }
        for neighbour in [
            biome_params::BIOME_MEADOW,
            biome_params::BIOME_STONY_PEAKS,
            biome_params::BIOME_MANGROVE_SWAMP,
            biome_params::BIOME_PLAINS,
        ] {
            assert!(!is_cave_biome(neighbour), "id {neighbour} is not a cave");
        }
        // Each cave id names its biome exactly once in the
        // overworld name table the searcher resolves through.
        for (id, name) in CAVE_BIOMES {
            let hits: Vec<_> = biome_params::BEDROCK_BIOME_NAMES
                .iter()
                .filter(|(entry_id, _)| *entry_id == id)
                .collect();
            assert_eq!(hits.len(), 1, "cave id {id} in name table");
            assert_eq!(hits[0].1, name);
        }
    }

    #[test]
    fn surface_biome_lookup_answers_java_names_on_every_id() {
        // Canonical surface lookup (section at the top of
        // the file): exactly the 87 definition ids resolve,
        // each to its Java name (alias where the spellings
        // differ, definition identifier otherwise) — the
        // name Horizon's material rules match — never the
        // Bedrock identifier (`hell`, `ice_plains`,
        // `extreme_hills_mutated`). Sweep well past the
        // table on both sides, plus the extremes a
        // range/`>=` rewrite would admit. (`worldgen::
        // biome_name` still answers Bedrock identifiers;
        // re-pointing its material-rule sites here is
        // integrator work, so agreement with it is
        // deliberately not pinned.)
        let mut named = 0usize;
        for id in (-5..=210).chain([i32::MIN, -1, 194, 1_000, i32::MAX]) {
            let expected =
                biome_params::bedrock_definition_name(id).map(|def| {
                    biome_params::JAVA_BIOME_ALIASES
                        .iter()
                        .find(|(_, alias_id)| *alias_id == id)
                        .map(|(alias, _)| *alias)
                        .unwrap_or(def)
                });
            assert_eq!(surface_biome_name(id), expected, "id {id}");
            assert!(
                surface_biome_name(id)
                    .map_or(true, |name| !name.contains(':')),
                "id {id} name must stay bare for caller prefixing"
            );
            if expected.is_some() {
                named += 1;
            }
        }
        assert_eq!(
            named,
            biome_params::BEDROCK_DEFINITION_BIOMES.len()
        );
        assert_eq!(named, 87);
        // Renamed ids answer Java, by literal.
        for (id, java) in [
            (3, "windswept_hills"),
            (6, "swamp"),
            (8, "nether_wastes"),
            (12, "snowy_plains"),
            (14, "mushroom_fields"),
            (15, "mushroom_field_shore"),
            (23, "sparse_jungle"),
            (25, "stony_shore"),
            (29, "dark_forest"),
            (37, "badlands"),
            (131, "windswept_gravelly_hills"),
            (178, "soul_sand_valley"),
        ] {
            assert_eq!(surface_biome_name(id), Some(java), "id {id}");
            assert!(!java.contains(':'), "{java} must be bare");
        }
    }

    #[test]
    fn surface_biome_lookup_is_full_table_not_overworld_subset() {
        // The trap this section exists to prevent: swapping
        // in `biome_params::java_name_for_bedrock_id` (the
        // overworld-producible subset) for the surface
        // lookup. Hill/deep/mutated/nether/End ids resolve
        // through the full 87-entry definition table, under
        // their Java names, and must keep resolving, or
        // such a column silently falls into the
        // unknown-biome grass/dirt fallback.
        for (id, name) in [
            (17, "desert_hills"),
            (22, "jungle_hills"),
            (39, "badlands_plateau"),
            (41, "deep_warm_ocean"),
            (49, "bamboo_jungle_hills"),
            (20, "extreme_hills_edge"),
            (8, "nether_wastes"),
            (9, "the_end"),
            (178, "soul_sand_valley"),
            (181, "basalt_deltas"),
        ] {
            assert_eq!(surface_biome_name(id), Some(name), "{name}");
            assert_eq!(
                biome_params::java_name_for_bedrock_id(id),
                None,
                "{name} is outside the overworld subset"
            );
        }
        // 131 answers its Java name here, as in the subset;
        // its Bedrock identifier is never the surface name.
        assert_eq!(
            surface_biome_name(131),
            Some("windswept_gravelly_hills")
        );
        assert_eq!(
            biome_params::java_name_for_bedrock_id(131),
            Some("windswept_gravelly_hills")
        );
        // Where the subset does carry the biome, both
        // helpers agree exactly — the surface lookup widens
        // the subset, it never renames within it. Cave ids
        // included: naming is not the cave filter.
        for (id, name) in biome_params::BEDROCK_BIOME_NAMES {
            assert_eq!(surface_biome_name(*id), Some(*name), "{name}");
            assert_eq!(
                surface_biome_name(*id),
                biome_params::java_name_for_bedrock_id(*id),
                "{name}"
            );
        }
        for (id, name) in CAVE_BIOMES {
            assert_eq!(surface_biome_name(id), Some(name), "cave id {id}");
        }
        // Unknown ids stay unknown: no plains/ocean
        // substitution, no fabricated name for the rule's
        // `Biome` condition.
        for unknown in [i32::MIN, -1, 50, 128, 135, 194, 1_000, i32::MAX] {
            assert_eq!(surface_biome_name(unknown), None, "id {unknown}");
        }
    }

    #[test]
    fn cave_filter_keeps_all_three_cave_biomes_only() {
        // Production cave route (module header) delegates to
        // cave_bedrock_id_at_climate; pin that it keeps every
        // cave winner (exactly these three ids) and no
        // surface winner.
        for cave_biome in CAVE_BIOME_IDS {
            assert!(is_cave_biome(cave_biome));
            let cave = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::new(0.2, 0.9), Span::full()],
                offset: 0.0,
                biome: cave_biome,
            };
            let surface = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::point(0.0), Span::full()],
                offset: 0.0,
                biome: biome_params::BIOME_PLAINS,
            };
            let source =
                BedrockBiomeSource::from_bedrock_points(&[surface, cave]).unwrap();
            let mut searcher = source.searcher();
            assert_eq!(searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                       Some(cave_biome));
            assert_eq!(searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                       None);
        }
        // "Only" must also hold for the surface ids flanking /
        // interleaved with the cave ids (meadow 186, stony
        // peaks 189, mangrove swamp 191): give each the cave
        // depth span so it is the unique winner at depth 0.5
        // (the quart read proves it won), yet the filter must
        // still answer `None`. A contiguous-range rewrite
        // (187..=190) would pass the plains arm above and
        // wrongly keep stony peaks here.
        for neighbour in [biome_params::BIOME_MEADOW,
                          biome_params::BIOME_STONY_PEAKS,
                          biome_params::BIOME_MANGROVE_SWAMP] {
            assert!(!is_cave_biome(neighbour));
            let surface = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::point(0.0), Span::full()],
                offset: 0.0,
                biome: biome_params::BIOME_PLAINS,
            };
            let flank = ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                        Span::new(0.2, 0.9), Span::full()],
                offset: 0.0,
                biome: neighbour,
            };
            let source =
                BedrockBiomeSource::from_bedrock_points(&[surface, flank]).unwrap();
            let mut searcher = source.searcher();
            assert_eq!(searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                       None, "neighbour {neighbour} is not a cave winner");
            assert_eq!(searcher.quart_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                       neighbour, "neighbour {neighbour} must be the winner");
        }
    }

    #[test]
    fn nether_source_searches_through_nether_names_only() {
        // The names-parameterised path production nether
        // search runs through (dimensions::nether_biome_at
        // querying a fresh BedrockBiomeSource::nether()
        // searcher directly per cache miss): the
        // shared nether source searches the five preset
        // points and resolves winners through
        // NETHER_BIOME_NAMES (ids the overworld table does
        // not carry), with the preset offsets searched.
        let source = BedrockBiomeSource::nether();
        assert_eq!(source.point_count(), biome_params::nether_points().len());
        assert_eq!(source.point_count(), 5);
        // warped 0.375 / basalt 0.175, quantized x10000.
        assert_eq!(source.offset_range_quantized(), Some((0, 3750)));
        assert_eq!(source.nonzero_offset_count(), 2);
        let mut searcher = source.searcher();
        assert_eq!(searcher.point_count(), 5);
        // (temperature, humidity) at each preset point; the
        // other axes are 0, matching the points. Warped/
        // basalt still win at their own points despite their
        // offset penalties — pinned exactly, not just by the
        // winner: at a point centre the reported fitness is
        // the squared quantized offset alone (3750^2 warped,
        // 1750^2 basalt, 0 elsewhere), so a dropped, linear,
        // or warped/basalt-swapped offset fails here even
        // though every centre winner above would be unchanged.
        for (climate, biome, fitness) in [
            ([0.0, 0.0], biome_params::BIOME_NETHER_WASTES, 0),
            ([0.0, -0.5], biome_params::BIOME_SOUL_SAND_VALLEY, 0),
            ([0.4, 0.0], biome_params::BIOME_CRIMSON_FOREST, 0),
            ([0.0, 0.5], biome_params::BIOME_WARPED_FOREST, 14_062_500),
            ([-0.5, 0.0], biome_params::BIOME_BASALT_DELTAS, 3_062_500),
        ] {
            let target = [climate[0], climate[1], 0.0, 0.0, 0.0, 0.0];
            assert_eq!(searcher.find_climate(target).unwrap(), biome,
                       "climate {climate:?}");
            let report = searcher
                .find_target_report(HorizonTargetPoint::from_values(
                    target.map(|v| v as f32)))
                .unwrap();
            assert_eq!(report.0, biome, "climate {climate:?}");
            assert_eq!(report.1, fitness, "climate {climate:?}");
            assert_eq!(biome_params::nether_points()[report.2].biome, biome);
        }
        // The offsets also move the territory boundary off
        // the geometric midpoint, which a nearest-point
        // search ignoring them would get wrong: warped only
        // beats wastes above humidity 0.390625
        // (h^2 = (0.5-h)^2 + 0.375^2), so at 0.35 — nearer
        // warped's centre — wastes still wins, while 0.45
        // is warped's; basalt only beats wastes below
        // temperature -0.280625, so the equidistant -0.25
        // is wastes' and -0.35 is basalt's. A swapped pair
        // of offsets flips both 0.35 and -0.35.
        for (climate, biome) in [
            ([0.0, 0.35], biome_params::BIOME_NETHER_WASTES),
            ([0.0, 0.45], biome_params::BIOME_WARPED_FOREST),
            ([-0.25, 0.0], biome_params::BIOME_NETHER_WASTES),
            ([-0.35, 0.0], biome_params::BIOME_BASALT_DELTAS),
        ] {
            let target = [climate[0], climate[1], 0.0, 0.0, 0.0, 0.0];
            assert_eq!(source.searcher().find_climate(target).unwrap(), biome,
                       "climate {climate:?}");
        }
        searcher.reset_previous();
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_NETHER_WASTES);
        // Tables stay separate in both directions: nether
        // points are unmapped under the overworld table
        // (unchanged overworld behaviour), and an overworld
        // point is unmapped under the nether table — no
        // cross-dimension fallback.
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points(
                biome_params::nether_points()),
            Err(BedrockBiomeError::UnmappedBedrockId(
                biome_params::BIOME_NETHER_WASTES))
        ));
        let plains = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points_with_names(
                &[plains], biome_params::NETHER_BIOME_NAMES),
            Err(BedrockBiomeError::UnmappedBedrockId(
                biome_params::BIOME_PLAINS))
        ));
        // bedrock_id_in strictness matches the overworld
        // helper: bare or one minecraft: prefix only.
        assert_eq!(
            bedrock_id_in(biome_params::NETHER_BIOME_NAMES,
                          "minecraft:crimson_forest").unwrap(),
            biome_params::BIOME_CRIMSON_FOREST);
        assert!(bedrock_id_in(biome_params::NETHER_BIOME_NAMES,
                              "plains").is_err());
        assert!(bedrock_id_in(biome_params::NETHER_BIOME_NAMES,
                              "other:crimson_forest").is_err());
    }

    #[test]
    fn nether_searcher_nearest_point_ties_hold_previous_winner() {
        // Production nether routing queries a
        // fresh `BedrockBiomeSource::nether().searcher()`
        // per cache miss (`dimensions::nether_biome_at`),
        // so the fresh-searcher tie winner is the
        // production-visible one, and a reused searcher's
        // previous winner must hold an exact nearest-point
        // tie (vanilla/Horizon previous-result semantics:
        // only a strictly smaller fitness replaces it).
        // The five points sit in the tree in the order
        // wastes, crimson, soul, basalt, warped (stable
        // sort by summed |centre| over the seven axes: 0,
        // 4000, 5000, 6750, 8750 quantized), so a fresh
        // searcher resolves every tie below to wastes, the
        // earliest tied leaf; priming with any tied side
        // holds that side instead, and `reset_previous`
        // restores the fresh winner. Fitnesses are exact
        // quantized squared distances (offsets included);
        // the remaining points are strictly farther at
        // each lane. Warped/basalt take part in no exact
        // wastes tie: their offset boundaries sit between
        // quantized steps (humidity 3906.25, temperature
        // -2806.25), as the boundary lanes in
        // `nether_source_searches_through_nether_names_only`
        // already pin.
        let source = BedrockBiomeSource::nether();
        let wastes = biome_params::BIOME_NETHER_WASTES;
        let check = |label: &str,
                     tie: [f64; 2],
                     fitness: i64,
                     primes: &[([f64; 2], i32, usize)]| {
            let target = |climate: [f64; 2]| {
                [climate[0], climate[1], 0.0, 0.0, 0.0, 0.0]
            };
            // Fresh searcher: earliest tied leaf wins, and
            // the report names wastes' point (index 0) at
            // the tied fitness.
            assert_eq!(
                source.searcher().find_climate(target(tie)).unwrap(),
                wastes,
                "fresh {label} tie"
            );
            assert_eq!(
                source
                    .searcher()
                    .find_target_report(HorizonTargetPoint::from_values(
                        target(tie).map(|v| v as f32),
                    ))
                    .unwrap(),
                (wastes, fitness, 0),
                "fresh {label} tie report"
            );
            for (centre, primed, index) in primes {
                let mut searcher = source.searcher();
                assert_eq!(
                    searcher.find_climate(target(*centre)).unwrap(),
                    *primed,
                    "{label} prime"
                );
                // The primed side holds the tie, repeatedly:
                // the tie query itself re-primes the same
                // leaf, so it cannot flip on a second ask.
                for _ in 0..2 {
                    assert_eq!(
                        searcher.find_climate(target(tie)).unwrap(),
                        *primed,
                        "{label} tie after prime {primed}"
                    );
                }
                assert_eq!(
                    searcher
                        .find_target_report(
                            HorizonTargetPoint::from_values(
                                target(tie).map(|v| v as f32),
                            ),
                        )
                        .unwrap(),
                    (*primed, fitness, *index),
                    "{label} tie report after prime {primed}"
                );
                searcher.reset_previous();
                assert_eq!(
                    searcher.find_climate(target(tie)).unwrap(),
                    wastes,
                    "{label} tie after reset"
                );
            }
        };
        // Wastes/soul: humidity -0.25, 2500^2 each.
        check(
            "wastes/soul",
            [0.0, -0.25],
            6_250_000,
            &[
                ([0.0, 0.0], wastes, 0),
                ([0.0, -0.5], biome_params::BIOME_SOUL_SAND_VALLEY, 1),
            ],
        );
        // Wastes/crimson: temperature 0.2, 2000^2 each.
        check(
            "wastes/crimson",
            [0.2, 0.0],
            4_000_000,
            &[
                ([0.0, 0.0], wastes, 0),
                ([0.4, 0.0], biome_params::BIOME_CRIMSON_FOREST, 2),
            ],
        );
        // Three-way wastes/soul/crimson at (0.2, -0.25):
        // 2000^2 + 2500^2 for all three, so each primed
        // side holds against both others, not just wastes.
        check(
            "wastes/soul/crimson",
            [0.2, -0.25],
            10_250_000,
            &[
                ([0.0, 0.0], wastes, 0),
                ([0.0, -0.5], biome_params::BIOME_SOUL_SAND_VALLEY, 1),
                ([0.4, 0.0], biome_params::BIOME_CRIMSON_FOREST, 2),
            ],
        );
        // A prime that is not itself tied-nearest does not
        // stick: warped/basalt centres primed, the
        // wastes/soul tie still resolves fresh (their
        // fitness there is strictly larger, offsets
        // included).
        for centre in [[0.0, 0.5], [-0.5, 0.0]] {
            let mut searcher = source.searcher();
            searcher
                .find_climate([centre[0], centre[1], 0.0, 0.0, 0.0, 0.0])
                .unwrap();
            assert_eq!(
                searcher
                    .find_climate([0.0, -0.25, 0.0, 0.0, 0.0, 0.0])
                    .unwrap(),
                wastes,
                "wastes/soul tie after far prime {centre:?}"
            );
        }
        // Off the tie, a strictly nearer point replaces
        // the prime: the hold is exact-tie only. The step
        // is 0.0002, not 0.0001: quantization truncates
        // toward zero, so humidity -0.2501 would quantize
        // back to the -2500 tie lane itself.
        let mut searcher = source.searcher();
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(), wastes);
        assert_eq!(
            searcher
                .find_climate([0.0, -0.2502, 0.0, 0.0, 0.0, 0.0])
                .unwrap(),
            biome_params::BIOME_SOUL_SAND_VALLEY,
            "soul side replaces wastes prime"
        );
        assert_eq!(
            searcher
                .find_climate([0.0, -0.2498, 0.0, 0.0, 0.0, 0.0])
                .unwrap(),
            wastes,
            "wastes side replaces soul prime"
        );
        // Tie state is per-searcher: priming one searcher
        // leaves a fresh searcher (the production shape)
        // resolving the same tie in tree order.
        let mut primed = source.searcher();
        primed
            .find_climate([0.0, -0.5, 0.0, 0.0, 0.0, 0.0])
            .unwrap();
        assert_eq!(
            source
                .searcher()
                .find_climate([0.0, -0.25, 0.0, 0.0, 0.0, 0.0])
                .unwrap(),
            wastes,
            "fresh searcher unaffected by primed searcher"
        );
        assert_eq!(
            primed
                .find_climate([0.0, -0.25, 0.0, 0.0, 0.0, 0.0])
                .unwrap(),
            biome_params::BIOME_SOUL_SAND_VALLEY,
            "primed searcher still holds its tie"
        );
    }

    #[test]
    fn biome_name_tables_have_unique_ids_and_names() {
        // Both lookup directions resolve with `find`, so the
        // tables must be bijective: a duplicate id or name
        // would silently first-entry-resolve. Pin uniqueness
        // for all three production tables (the two dimension
        // Java-name subsets and the canonical 87-entry
        // definition table), that every entry round-trips
        // name->id bare and with exactly one `minecraft:`
        // prefix, and that the surface lookup answers the
        // Java name for every id in any of them (the subset
        // spelling itself; for definition entries, the
        // alias where one exists).
        for names in [biome_params::BEDROCK_BIOME_NAMES,
                      biome_params::NETHER_BIOME_NAMES,
                      biome_params::BEDROCK_DEFINITION_BIOMES] {
            assert!(!names.is_empty());
            for (index, (id, name)) in names.iter().enumerate() {
                for (other_id, other_name) in &names[index + 1..] {
                    assert_ne!(other_id, id, "duplicate biome id {id}");
                    assert_ne!(other_name, name, "duplicate biome name {name:?}");
                }
                assert_eq!(bedrock_id_in(names, name).unwrap(), *id, "{name}");
                assert_eq!(
                    bedrock_id_in(names, &format!("minecraft:{name}")).unwrap(),
                    *id,
                    "minecraft:{name}"
                );
                assert!(surface_biome_name(*id).is_some(), "id {id}");
            }
        }
        // The construction guard accepts the two Java-name
        // dimension subsets, and rejects Bedrock spellings
        // where the Java name is expected — the definition
        // table itself is not a valid subset table.
        validate_name_table_bijective(biome_params::BEDROCK_BIOME_NAMES)
            .unwrap();
        validate_name_table_bijective(biome_params::NETHER_BIOME_NAMES)
            .unwrap();
        for bad in [&[(3, "extreme_hills")][..], &[(8, "hell")][..],
                    biome_params::BEDROCK_DEFINITION_BIOMES] {
            assert!(matches!(
                validate_name_table_bijective(bad),
                Err(BedrockBiomeError::InvalidNameTable(_))
            ));
        }
        for (id, name) in biome_params::BEDROCK_BIOME_NAMES
            .iter()
            .chain(biome_params::NETHER_BIOME_NAMES)
        {
            assert_eq!(surface_biome_name(*id), Some(*name), "id {id}");
        }
        // Dimension separation is generic, not just the five
        // nether literals pinned below: the overworld and
        // nether subsets share no id and no name, so neither
        // dimension's table can resolve the other's biome.
        // Their union is 55 + 5 of the 87 definition ids;
        // the 27-id remainder is exactly the hill/deep/
        // mutated variants plus the End — a same-size swap
        // of a subset entry for a remainder entry (which
        // keeps every uniqueness pin above green) changes
        // this remainder and fails here.
        for (id, name) in biome_params::NETHER_BIOME_NAMES {
            assert!(
                !biome_params::BEDROCK_BIOME_NAMES
                    .iter()
                    .any(|(other_id, other_name)| other_id == id
                        || other_name == name),
                "nether ({id}, {name:?}) must not appear in the overworld table"
            );
        }
        let mut remainder: Vec<(i32, &str)> =
            biome_params::BEDROCK_DEFINITION_BIOMES
                .iter()
                .copied()
                .filter(|(id, _)| {
                    !biome_params::BEDROCK_BIOME_NAMES
                        .iter()
                        .any(|(other_id, _)| other_id == id)
                        && !biome_params::NETHER_BIOME_NAMES
                            .iter()
                            .any(|(other_id, _)| other_id == id)
                })
                .collect();
        remainder.sort_unstable();
        assert_eq!(
            remainder,
            vec![
                (9, "the_end"),
                (10, "legacy_frozen_ocean"),
                (15, "mushroom_island_shore"),
                (17, "desert_hills"),
                (18, "forest_hills"),
                (19, "taiga_hills"),
                (20, "extreme_hills_edge"),
                (22, "jungle_hills"),
                (28, "birch_forest_hills"),
                (31, "cold_taiga_hills"),
                (33, "mega_taiga_hills"),
                (39, "mesa_plateau"),
                (41, "deep_warm_ocean"),
                (49, "bamboo_jungle_hills"),
                (130, "desert_mutated"),
                (133, "taiga_mutated"),
                (134, "swampland_mutated"),
                (149, "jungle_mutated"),
                (151, "jungle_edge_mutated"),
                (156, "birch_forest_hills_mutated"),
                (157, "roofed_forest_mutated"),
                (158, "cold_taiga_mutated"),
                (161, "redwood_taiga_hills_mutated"),
                (162, "extreme_hills_plus_trees_mutated"),
                (164, "savanna_plateau_mutated"),
                (166, "mesa_plateau_stone_mutated"),
                (167, "mesa_plateau_mutated"),
            ],
            "definition ids in neither dimension subset drifted"
        );
    }

    #[test]
    fn nether_table_and_points_are_exactly_the_five_landed_ids() {
        // Pin the landed nether set the docs name, in both
        // the name table and the preset points, so a table /
        // point edit cannot drift from 8/178/179/180/181
        // silently. The fallible guard accepts the table.
        assert_eq!(
            biome_params::NETHER_BIOME_NAMES,
            &[
                (8, "nether_wastes"),
                (178, "soul_sand_valley"),
                (179, "crimson_forest"),
                (180, "warped_forest"),
                (181, "basalt_deltas"),
            ]
        );
        assert_eq!(
            biome_params::nether_points()
                .iter()
                .map(|point| point.biome)
                .collect::<Vec<_>>(),
            vec![8, 178, 179, 180, 181]
        );
        // Exact-set disjointness at the points level, not
        // just table-vs-table: the nether point ids are
        // exactly the five landed ids with no duplicate
        // point, and that set shares no id with the cave
        // set or with the surface (non-cave overworld)
        // point set. The cave/surface anchors below keep
        // both comparisons non-vacuous: the cave ids are
        // the literal three and really occur among the
        // overworld points, and the surface set really
        // carries plains (1) while carrying no cave id.
        let nether_point_ids: std::collections::BTreeSet<i32> =
            biome_params::nether_points()
                .iter()
                .map(|point| point.biome)
                .collect();
        assert_eq!(
            nether_point_ids.len(),
            biome_params::nether_points().len(),
            "duplicate biome id among nether points"
        );
        assert_eq!(
            nether_point_ids,
            [8, 178, 179, 180, 181]
                .into_iter()
                .collect::<std::collections::BTreeSet<i32>>()
        );
        let cave_ids: std::collections::BTreeSet<i32> =
            CAVE_BIOMES.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            cave_ids,
            [187, 188, 190]
                .into_iter()
                .collect::<std::collections::BTreeSet<i32>>()
        );
        let overworld_point_ids: std::collections::BTreeSet<i32> =
            biome_params::overworld_points()
                .iter()
                .map(|point| point.biome)
                .collect();
        assert!(
            cave_ids.is_subset(&overworld_point_ids),
            "cave ids missing from overworld points: {cave_ids:?}"
        );
        let surface_point_ids: std::collections::BTreeSet<i32> =
            overworld_point_ids
                .iter()
                .copied()
                .filter(|id| !is_cave_biome(*id))
                .collect();
        assert!(surface_point_ids.contains(&1), "plains missing from surface points");
        assert!(surface_point_ids.is_disjoint(&cave_ids));
        for (label, other) in [("cave", &cave_ids), ("surface", &surface_point_ids)] {
            let overlap: Vec<i32> = nether_point_ids
                .intersection(other)
                .copied()
                .collect();
            assert!(
                overlap.is_empty(),
                "nether points overlap {label} point ids: {overlap:?}"
            );
        }
        for id in &nether_point_ids {
            assert!(!is_cave_biome(*id), "nether point id {id} is cave");
            assert_eq!(cave_biome_name(*id), None, "nether point id {id}");
        }
        // Same disjointness by name: the exact five nether
        // names share no name with the cave names or with
        // the overworld (surface) name table, so a nether
        // row renamed onto a cave/surface name -- which
        // every id check above would miss -- fails here.
        let nether_names: std::collections::BTreeSet<&str> =
            biome_params::NETHER_BIOME_NAMES
                .iter()
                .map(|(_, name)| *name)
                .collect();
        assert_eq!(
            nether_names,
            [
                "basalt_deltas",
                "crimson_forest",
                "nether_wastes",
                "soul_sand_valley",
                "warped_forest",
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<&str>>()
        );
        let cave_names: std::collections::BTreeSet<&str> =
            CAVE_BIOMES.iter().map(|(_, name)| *name).collect();
        let surface_names: std::collections::BTreeSet<&str> =
            biome_params::BEDROCK_BIOME_NAMES
                .iter()
                .map(|(_, name)| *name)
                .collect();
        assert!(nether_names.is_disjoint(&cave_names));
        assert!(nether_names.is_disjoint(&surface_names));
        validate_name_table_bijective(biome_params::NETHER_BIOME_NAMES).unwrap();
    }

    #[test]
    fn nether_biome_id_constants_and_name_round_trips_are_pinned() {
        // The exact-table pin above reaches the constants
        // only transitively (the table and points are built
        // from them), and the surface-lookup pin names only
        // 8/178/181 of the five. Pin each `BIOME_*` constant
        // to its literal Bedrock id and round-trip every
        // pair in both directions, so a constant edit or a
        // 179/180 (crimson/warped) swap cannot hide behind
        // the shared construction.
        for (constant, id, name, bedrock_name) in [
            (biome_params::BIOME_NETHER_WASTES, 8, "nether_wastes", "hell"),
            (biome_params::BIOME_SOUL_SAND_VALLEY, 178, "soul_sand_valley", "soulsand_valley"),
            (biome_params::BIOME_CRIMSON_FOREST, 179, "crimson_forest", "crimson_forest"),
            (biome_params::BIOME_WARPED_FOREST, 180, "warped_forest", "warped_forest"),
            (biome_params::BIOME_BASALT_DELTAS, 181, "basalt_deltas", "basalt_deltas"),
        ] {
            assert_eq!(constant, id, "{name} constant");
            // Exactly one exact pair in the nether table
            // (Java spelling) and in the definition table
            // (Bedrock spelling) — a duplicate would
            // first-entry-resolve.
            assert_eq!(
                biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .filter(|pair| **pair == (id, name))
                    .count(),
                1,
                "{name} exact pair in nether table"
            );
            assert_eq!(
                biome_params::BEDROCK_DEFINITION_BIOMES
                    .iter()
                    .filter(|pair| **pair == (id, bedrock_name))
                    .count(),
                1,
                "{bedrock_name} exact pair in definition table"
            );
            // Name -> id through the nether table, bare and
            // with exactly one `minecraft:` prefix; id ->
            // name through the full-table surface lookup.
            assert_eq!(
                bedrock_id_in(biome_params::NETHER_BIOME_NAMES, name).unwrap(),
                id,
                "{name}"
            );
            assert_eq!(
                bedrock_id_in(
                    biome_params::NETHER_BIOME_NAMES,
                    &format!("minecraft:{name}")
                )
                .unwrap(),
                id,
                "{name}"
            );
            assert_eq!(surface_biome_name(id), Some(name), "{name}");
            // The overworld table carries neither the id nor
            // the name: no cross-dimension resolution, and
            // the error keeps the caller's exact spelling.
            assert!(
                !biome_params::BEDROCK_BIOME_NAMES
                    .iter()
                    .any(|(entry_id, entry_name)| *entry_id == id
                        || *entry_name == name),
                "{name} must not be in the overworld table"
            );
            assert_eq!(
                biome_params::java_name_for_bedrock_id(id),
                None,
                "{name} is outside the overworld subset"
            );
            assert!(matches!(
                bedrock_id_in(biome_params::BEDROCK_BIOME_NAMES, name),
                Err(BedrockBiomeError::UnknownBedrockBiome(got)) if got == name
            ), "{name}");
        }
        // Neighbouring non-nether ids stay outside the
        // nether table by id and by name, even though the
        // full table names them: 9 is the End, and 182
        // (jagged_peaks) sits directly above the 178..=181
        // nether block, so an off-by-one range edit to the
        // table would be caught here.
        for (id, name) in [(9, "the_end"), (182, "jagged_peaks")] {
            assert_eq!(surface_biome_name(id), Some(name), "{name}");
            assert!(
                !biome_params::NETHER_BIOME_NAMES
                    .iter()
                    .any(|(entry_id, entry_name)| *entry_id == id
                        || *entry_name == name),
                "{name} must not be in the nether table"
            );
            assert!(matches!(
                bedrock_id_in(biome_params::NETHER_BIOME_NAMES, name),
                Err(BedrockBiomeError::UnknownBedrockBiome(got)) if got == name
            ), "{name}");
        }
    }

    #[test]
    fn duplicate_id_in_name_table_errors_not_first_entry_resolves() {
        // Fallible, release-active guard: plain `?`
        // propagation, so this holds in release builds too —
        // no panic, no debug-only assert, no substituted
        // biome. Duplicate id: id->name must not silently
        // pick "plains" (the first entry) for biome 1.
        let plains = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points_with_names(
                &[plains], &[(1, "plains"), (1, "desert")]),
            Err(BedrockBiomeError::InvalidNameTable(_))
        ));
    }

    #[test]
    fn duplicate_name_in_name_table_errors_not_first_entry_resolves() {
        let plains = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        // Duplicate name: name->id must not silently pick
        // id 1 (the first entry) for "plains".
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points_with_names(
                &[plains], &[(1, "plains"), (2, "plains")]),
            Err(BedrockBiomeError::InvalidNameTable(_))
        ));
        // Bijective but redefining the canonical table
        // (desert is not the Java name of id 1) likewise
        // errors instead of disagreeing silently.
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points_with_names(
                &[plains], &[(1, "desert")]),
            Err(BedrockBiomeError::InvalidNameTable(_))
        ));
        assert!(matches!(
            validate_name_table_bijective(&[(8, "crimson_forest")]),
            Err(BedrockBiomeError::InvalidNameTable(_))
        ));
    }

    #[test]
    fn nonadjacent_exact_and_unused_duplicates_still_error() {
        // The guard scans the whole table, not just adjacent
        // entries, and fires at construction even when the
        // supplied points never touch the duplicated pair —
        // so no lookup order can first-entry-resolve it.
        let tables: [&'static [(i32, &'static str)]; 3] = [
            // Duplicate id, separated by a valid entry.
            &[(1, "plains"), (2, "desert"), (1, "forest")],
            // Duplicate name, separated by a valid entry.
            &[(1, "plains"), (2, "desert"), (3, "plains")],
            // Exact duplicate pair.
            &[(1, "plains"), (2, "desert"), (1, "plains")],
        ];
        // Desert (2) is in every table exactly once: the
        // duplicate is unused by this point, yet construction
        // must still fail, with the offending pair named.
        let desert = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_DESERT,
        };
        for names in tables {
            assert!(matches!(
                validate_name_table_bijective(names),
                Err(BedrockBiomeError::InvalidNameTable(detail))
                    if detail.contains("duplicate")
                        && detail.contains("(1, \"plains\")")
            ));
            assert!(matches!(
                BedrockBiomeSource::from_bedrock_points_with_names(
                    &[desert], names),
                Err(BedrockBiomeError::InvalidNameTable(_))
            ));
            // Guard precedes even the empty-list index error.
            assert!(matches!(
                BedrockBiomeSource::from_bedrock_points_with_names(
                    &[], names),
                Err(BedrockBiomeError::InvalidNameTable(_))
            ));
        }
    }

    #[test]
    fn unknown_bedrock_id_lookup_errors_with_exact_id() {
        // A valid one-entry subset table: the known id
        // constructs and searches, every other id fails as
        // UnmappedBedrockId carrying that exact id — never a
        // fallback to the table's sole entry. 2 (desert) is
        // a definition id but absent from this subset, so
        // the restriction itself is what rejects it; 0
        // (ocean) is likewise a definition id but absent —
        // and is the default/sentinel value a
        // fallback would most plausibly substitute; 17 is
        // a hill variant, and the negative/extreme ids
        // (both i32 ends) have no name anywhere.
        let names: &'static [(i32, &'static str)] = &[(1, "plains")];
        let point = |biome| ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points_with_names(
            &[point(biome_params::BIOME_PLAINS)],
            names,
        )
        .unwrap();
        assert_eq!(
            source.searcher().find_climate([0.0; 6]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        for id in [
            biome_params::BIOME_DESERT,
            biome_params::BIOME_OCEAN,
            17,
            -1,
            i32::MIN,
            i32::MAX,
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::from_bedrock_points_with_names(
                        &[point(id)], names),
                    Err(BedrockBiomeError::UnmappedBedrockId(got))
                        if got == id
                ),
                "id {id}"
            );
        }
        // Mixed lists fail whole: a valid point neither
        // rescues a later unknown (no partial source built
        // by skipping it) nor masks an earlier one, and
        // with two unknowns the first in list order is the
        // exact id reported — not the last, not a sorted
        // or substituted one.
        for (points, expected) in [
            (
                [
                    point(biome_params::BIOME_PLAINS),
                    point(biome_params::BIOME_DESERT),
                ],
                biome_params::BIOME_DESERT,
            ),
            (
                [
                    point(biome_params::BIOME_DESERT),
                    point(biome_params::BIOME_PLAINS),
                ],
                biome_params::BIOME_DESERT,
            ),
            (
                [point(17), point(biome_params::BIOME_DESERT)],
                17,
            ),
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::from_bedrock_points_with_names(
                        &points, names),
                    Err(BedrockBiomeError::UnmappedBedrockId(got))
                        if got == expected
                ),
                "expected first unknown {expected}"
            );
        }
    }

    #[test]
    fn unknown_biome_name_lookup_errors_with_exact_name() {
        // Mirror image: bare and one `minecraft:` prefix
        // resolve; everything else fails as
        // UnknownBedrockBiome carrying the caller's exact
        // string (prefix not stripped, case/whitespace not
        // normalised) — never the subset's sole entry.
        // "desert" is a Java biome name but absent from
        // this subset.
        let names: &'static [(i32, &'static str)] = &[(1, "plains")];
        assert_eq!(bedrock_id_in(names, "plains").unwrap(), 1);
        assert_eq!(bedrock_id_in(names, "minecraft:plains").unwrap(), 1);
        for name in [
            "desert",
            "does_not_exist",
            "minecraft:does_not_exist",
            "minecraft:minecraft:plains",
            "other:plains",
            "Plains",
            "plains ",
            " plains",
            "",
            "minecraft:",
        ] {
            assert!(matches!(
                bedrock_id_in(names, name),
                Err(BedrockBiomeError::UnknownBedrockBiome(got))
                    if got == name
            ));
        }
        // Whole-table exact match, not first-entry or
        // prefix/substring: a later entry resolves to its
        // own id, near-miss spellings of it do not, and an
        // empty table resolves nothing (no default biome).
        let multi: &'static [(i32, &'static str)] =
            &[(1, "plains"), (2, "desert")];
        assert_eq!(bedrock_id_in(multi, "desert").unwrap(), 2);
        assert_eq!(
            bedrock_id_in(multi, "minecraft:desert").unwrap(),
            2
        );
        for name in [
            "deser",
            "deserts",
            "minecraft:deser",
            "desert\t",
            "desert\n",
            "minecraft:desert:extra",
        ] {
            assert!(
                matches!(
                    bedrock_id_in(multi, name),
                    Err(BedrockBiomeError::UnknownBedrockBiome(got))
                        if got == name
                ),
                "{name:?}"
            );
        }
        for name in ["plains", "minecraft:plains"] {
            assert!(
                matches!(
                    bedrock_id_in(&[], name),
                    Err(BedrockBiomeError::UnknownBedrockBiome(got))
                        if got == name
                ),
                "empty table {name:?}"
            );
        }
    }

    #[test]
    fn negative_bound_empty_inputs_and_cave_depth_endpoints() {
        // The fitness bound is symmetric: the positive edge
        // is pinned above, so pin the negative edge on both
        // construction (span + offset read back from the
        // index) and query, plus one step past it.
        let edge = ParameterPoint {
            spans: [Span::new(-50_000.0, -50_000.0); 6],
            offset: -50_000.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[edge]).unwrap();
        assert_eq!(
            source.offset_range_quantized(),
            Some((-500_000_000, -500_000_000))
        );
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([-50_000.0; 6]).unwrap(),
            biome_params::BIOME_PLAINS
        );
        assert!(matches!(
            searcher.find_climate([-50_001.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        // Empty inputs fail at construction, never as a
        // substituted biome: no points is Horizon's index
        // error, and an empty name table cannot name the
        // point's id.
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points(&[]),
            Err(BedrockBiomeError::Horizon(BiomeError::Index(
                IndexError::Empty
            )))
        ));
        let plains = ParameterPoint {
            spans: [Span::full(); 6],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        assert!(matches!(
            BedrockBiomeSource::from_bedrock_points_with_names(&[plains], &[]),
            Err(BedrockBiomeError::UnmappedBedrockId(id))
                if id == biome_params::BIOME_PLAINS
        ));
        // Cave depth span endpoints are inclusive winners
        // (distance 0 at both ends), while a depth nearer
        // the surface point's depth 0 stays surface/None.
        let cave = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    Span::new(0.2, 0.9), Span::full()],
            offset: 0.0,
            biome: BIOME_LUSH_CAVES,
        };
        let surface = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(), Span::full(),
                    Span::point(0.0), Span::full()],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let source =
            BedrockBiomeSource::from_bedrock_points(&[surface, cave]).unwrap();
        let mut searcher = source.searcher();
        for depth in [0.2, 0.9] {
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], depth).unwrap(),
                Some(BIOME_LUSH_CAVES),
                "depth endpoint {depth}"
            );
        }
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.05).unwrap(),
            None
        );
    }

    #[test]
    fn cave_none_still_advances_previous_result_tie_state() {
        // Regression: a cave query whose winner is a surface
        // biome returns `None`, but the search still ran, so
        // Horizon's previous-result leaf must advance to
        // that surface winner (the contract `find_target`
        // documents). A filter that short-circuited, reset,
        // or searched on a throwaway searcher for the `None`
        // case would leave the next exact tie resolving in
        // fresh tree order instead. Desert [0.5, 1.0] is
        // listed first, plains [-1.0, -0.5]: temperature 0
        // is an exact tie a fresh searcher gives to desert.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let tie = [0.0; 6];
        assert_eq!(source.searcher().find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        let mut searcher = source.searcher();
        // Plains wins uniquely at temperature -0.75, but it
        // is a surface biome, so the cave filter says `None`
        // — and that `None` query primes plains for the tie.
        assert_eq!(
            searcher.cave_bedrock_id_at_climate(
                [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
            None
        );
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "cave None must prime the surface winner");
        // A rejected cave query, by contrast, never searches
        // and must not disturb the primed state.
        assert!(matches!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], f64::NAN),
            Err(BedrockBiomeError::ClimateOutOfBound)
        ));
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_PLAINS);
        // Priming the other way through another cave `None`
        // (desert unique winner at 0.75) flips the tie back,
        // and only the explicit reset restores tree order
        // after a plains prime.
        assert_eq!(
            searcher.cave_bedrock_id_at_climate(
                [0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
            None
        );
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        assert_eq!(
            searcher.cave_bedrock_id_at_climate(
                [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
            None
        );
        searcher.reset_previous();
        assert_eq!(searcher.find_climate(tie).unwrap(),
                   biome_params::BIOME_DESERT);
        // Same spans, but the first-listed contender is a
        // cave biome, so the cave API itself can observe
        // the tie flip: fresh, lush caves hold the tie and
        // the cave query answers `Some`; after a plains
        // cave `None` prime, the identical cave tie query
        // must answer `None` (plains holds it) — a `None`
        // prime that failed to advance the state would
        // leave `Some(BIOME_LUSH_CAVES)` here, which the
        // `find_climate` reads above cannot distinguish
        // from a cave filter that special-cases its own
        // entry point. The tie `None` itself must also
        // keep plains primed (not reset to lush), and
        // priming lush uniquely flips the cave tie back.
        let mixed = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(0.5, 1.0), BIOME_LUSH_CAVES),
            mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS),
        ]).unwrap();
        assert_eq!(
            mixed.searcher().cave_bedrock_id_at_climate([0.0; 5], 0.0)
                .unwrap(),
            Some(BIOME_LUSH_CAVES),
            "fresh cave tie goes to first-listed lush caves"
        );
        let mut searcher = mixed.searcher();
        assert_eq!(
            searcher.cave_bedrock_id_at_climate(
                [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
            None
        );
        for _ in 0..2 {
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                None,
                "cave None prime must flip the cave tie to plains"
            );
        }
        assert_eq!(
            searcher.cave_bedrock_id_at_climate(
                [0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
            Some(BIOME_LUSH_CAVES)
        );
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            Some(BIOME_LUSH_CAVES),
            "lush prime must flip the cave tie back"
        );
    }

    #[test]
    fn offset_fitness_is_squared_term_trading_against_span_distance() {
        // `nonzero_offsets_survive_construction_and_decide_winner`
        // only pits offset 0 against 0.25 on identical boxes,
        // which a linear, capped, or merely-nonzero-penalty
        // offset term would also pass. Vanilla/Horizon fitness
        // is span-distance^2 + offset^2 (offset matched
        // against 0), so pin the trade-off against a real span
        // distance: desert's temperature span starts at 0.3,
        // so at temperature 0 its fitness is quantize(0.3)^2,
        // while full-box plains pays exactly offset^2.
        let mk = |offset: f32| {
            let plains = ParameterPoint {
                spans: [Span::full(); 6],
                offset,
                biome: biome_params::BIOME_PLAINS,
            };
            let desert = ParameterPoint {
                spans: [Span::new(0.3, 1.0), Span::full(), Span::full(),
                        Span::full(), Span::full(), Span::full()],
                offset: 0.0,
                biome: biome_params::BIOME_DESERT,
            };
            BedrockBiomeSource::from_bedrock_points(&[plains, desert])
                .unwrap()
        };
        // Offset 0.4 > span distance 0.3: the point the query
        // is *outside* of wins over the full-box point.
        assert_eq!(mk(0.4).searcher().find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT);
        // Offset 0.2 < 0.3: full-box plains wins instead.
        assert_eq!(mk(0.2).searcher().find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS);
        // Offset exactly 0.3: fitnesses are exactly equal
        // (same quantized value squared on both sides), so
        // the previous-result leaf decides — prime each way
        // with a unique winner, then the tie must follow.
        // Desert unique at 0.65 (inside its span, fitness 0
        // vs plains offset^2); plains unique at -0.1 (desert
        // distance 0.4 > plains offset 0.3).
        let source = mk(0.3);
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([0.65, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT);
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT,
                   "exact offset/distance tie must hold primed desert");
        assert_eq!(
            searcher.find_climate([-0.1, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "exact offset/distance tie must hold primed plains");

        // The ordering above alone cannot separate squared
        // from linear (one term per side, monotonic either
        // way), so pin the exact reported fitnesses, then a
        // sum: plains offset 0.5 against desert span
        // distance 0.3 plus offset 0.4 is a 3-4-5 tie only
        // under sum-of-squares (5000^2 == 3000^2 + 4000^2).
        // A linear sum (0.7 > 0.5) or max-term (0.4 < 0.5)
        // fitness would make one side win outright and
        // break one primed direction below.
        let origin = HorizonTargetPoint::from_values([0.0; 6]);
        assert_eq!(mk(0.4).searcher().find_target_report(origin).unwrap(),
                   (biome_params::BIOME_DESERT, 3000 * 3000, 1));
        assert_eq!(mk(0.2).searcher().find_target_report(origin).unwrap(),
                   (biome_params::BIOME_PLAINS, 2000 * 2000, 0));
        let source = BedrockBiomeSource::from_bedrock_points(&[
            ParameterPoint {
                spans: [Span::full(); 6],
                offset: 0.5,
                biome: biome_params::BIOME_PLAINS,
            },
            ParameterPoint {
                spans: [Span::new(0.3, 1.0), Span::full(), Span::full(),
                        Span::full(), Span::full(), Span::full()],
                offset: 0.4,
                biome: biome_params::BIOME_DESERT,
            },
        ]).unwrap();
        let mut searcher = source.searcher();
        // Desert unique at 0.65 (0.4^2 < 0.5^2); plains
        // unique at -0.2 (desert 0.5^2 + 0.4^2 > 0.5^2).
        assert_eq!(
            searcher.find_climate([0.65, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT);
        assert_eq!(searcher.find_target_report(origin).unwrap(),
                   (biome_params::BIOME_DESERT, 5000 * 5000, 1),
                   "3-4-5 sum-of-squares tie must hold primed desert");
        assert_eq!(
            searcher.find_climate([-0.2, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(searcher.find_target_report(origin).unwrap(),
                   (biome_params::BIOME_PLAINS, 5000 * 5000, 0),
                   "3-4-5 sum-of-squares tie must hold primed plains");
    }

    #[test]
    fn negative_offset_is_squared_penalty_not_a_bonus() {
        // Offset fitness is offset^2 matched against 0, so a
        // negative offset must penalise exactly like its
        // positive mirror — never reward (a signed/linear
        // term would make -0.25 beat a zero-offset point and
        // break the -0.25/+0.25 tie below). Existing pins
        // cover positive offsets and a lone negative edge
        // value, not the sign symmetry of the penalty.
        let mk = |temp: Span, offset: f32, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset,
            biome,
        };
        // Zero-offset full-box desert beats negative-offset
        // full-box plains at the centre.
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::full(), -0.25, biome_params::BIOME_PLAINS),
            mk(Span::full(), 0.0, biome_params::BIOME_DESERT),
        ]).unwrap();
        assert_eq!(source.offset_range_quantized(), Some((-2500, 0)));
        assert_eq!(source.nonzero_offset_count(), 1);
        assert_eq!(source.searcher().find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT);
        // Mirror offsets on mirrored temperature spans tie
        // exactly at temperature 0 (equal span distance,
        // equal offset^2), so the primed winner holds both
        // ways; a signed term would hand the tie to the
        // negative-offset plains regardless of priming.
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::new(-1.0, -0.5), -0.25, biome_params::BIOME_PLAINS),
            mk(Span::new(0.5, 1.0), 0.25, biome_params::BIOME_DESERT),
        ]).unwrap();
        assert_eq!(source.offset_range_quantized(), Some((-2500, 2500)));
        assert_eq!(source.nonzero_offset_count(), 2);
        let mut searcher = source.searcher();
        assert_eq!(
            searcher.find_climate([0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_DESERT);
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_DESERT,
                   "mirror-offset tie must hold primed desert");
        assert_eq!(
            searcher.find_climate([-0.75, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                   biome_params::BIOME_PLAINS,
                   "mirror-offset tie must hold primed plains");
        // Sign symmetry is not a 0.25/temperature accident:
        // sweep magnitudes from the smallest nonzero
        // quantized offset (0.0001 -> 1) to the codec max
        // 1.0, mirrored on every climate lane in turn. At
        // lane value 0 both points are 0.5 from their span
        // and pay mag^2, so the primed winner must hold
        // either way; a signed term, an abs() applied only
        // above some magnitude, or a lane that drops or
        // misroutes the offset breaks one of these ties.
        for (mag, quantized) in [(0.0001f32, 1i64), (0.01, 100),
                                 (0.5, 5_000), (1.0, 10_000)] {
            for lane in 0..6 {
                let mut plains_spans = [Span::full(); 6];
                plains_spans[lane] = Span::new(-1.0, -0.5);
                let mut desert_spans = [Span::full(); 6];
                desert_spans[lane] = Span::new(0.5, 1.0);
                let source = BedrockBiomeSource::from_bedrock_points(&[
                    ParameterPoint { spans: plains_spans, offset: -mag,
                                     biome: biome_params::BIOME_PLAINS },
                    ParameterPoint { spans: desert_spans, offset: mag,
                                     biome: biome_params::BIOME_DESERT },
                ]).unwrap();
                assert_eq!(source.offset_range_quantized(),
                           Some((-quantized, quantized)),
                           "mag {mag} lane {lane}");
                assert_eq!(source.nonzero_offset_count(), 2,
                           "mag {mag} lane {lane}");
                let mut searcher = source.searcher();
                for (prime, winner) in
                    [(0.75, biome_params::BIOME_DESERT),
                     (-0.75, biome_params::BIOME_PLAINS)]
                {
                    let mut query = [0.0; 6];
                    query[lane] = prime;
                    assert_eq!(searcher.find_climate(query).unwrap(),
                               winner, "prime mag {mag} lane {lane}");
                    assert_eq!(searcher.find_climate([0.0; 6]).unwrap(),
                               winner,
                               "tie mag {mag} lane {lane} prime {prime}");
                }
            }
        }
    }

    #[test]
    fn cave_offset_penalty_can_outweigh_depth_span_membership() {
        // Cave pins above all use offset 0, so a cave filter
        // that answered from depth-span membership alone
        // (ignoring the searched offset^2 term) would pass
        // them. Here the surface point sits at depth 0 and
        // each cave point spans depth 0.2..=0.9: at depth
        // 0.5 the cave point is inside its span (distance
        // 0, fitness = offset^2) while plains pays the
        // 0.5 depth distance (5000^2). Offset 0.4 keeps the
        // cave winner; offset 0.6 makes plains the winner
        // at a depth squarely inside the cave span, so the
        // cave answer must be `None`, not `Some`.
        let mk = |offset: f32, cave_id: i32| {
            BedrockBiomeSource::from_bedrock_points(&[
                ParameterPoint {
                    spans: [Span::full(), Span::full(), Span::full(),
                            Span::full(), Span::point(0.0), Span::full()],
                    offset: 0.0,
                    biome: biome_params::BIOME_PLAINS,
                },
                ParameterPoint {
                    spans: [Span::full(), Span::full(), Span::full(),
                            Span::full(), Span::new(0.2, 0.9),
                            Span::full()],
                    offset,
                    biome: cave_id,
                },
            ]).unwrap()
        };
        for cave_id in CAVE_BIOME_IDS {
            let source = mk(0.4, cave_id);
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                Some(cave_id),
                "cave {cave_id} offset 0.4 inside span"
            );
            let source = mk(0.6, cave_id);
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                None,
                "cave {cave_id} offset 0.6 must lose inside its span"
            );
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                biome_params::BIOME_PLAINS,
                "cave {cave_id} quart winner is the surface biome"
            );
        }
        // Offset exactly 0.5 ties the surface depth distance
        // at depth 0.5 (5000^2 both sides), for either sign
        // of the offset: the primed winner holds the cave
        // answer both ways. Cave primes uniquely at depth
        // 0.9 (plains pays 0.9^2); plains primes uniquely at
        // depth 0 (cave pays 0.2^2 + 0.5^2).
        for offset in [0.5f32, -0.5] {
            let source = mk(offset, BIOME_LUSH_CAVES);
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.9).unwrap(),
                Some(BIOME_LUSH_CAVES),
                "offset {offset} cave prime"
            );
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                Some(BIOME_LUSH_CAVES),
                "offset {offset} tie must hold primed cave"
            );
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                None,
                "offset {offset} surface prime"
            );
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                None,
                "offset {offset} tie must hold primed surface"
            );
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], 0.5).unwrap(),
                biome_params::BIOME_PLAINS,
                "offset {offset} quart tie winner"
            );
        }
    }

    #[test]
    fn quart_and_cave_reject_every_corrupt_lane_without_disturbing_tie() {
        // Existing corrupt-lane pins cover depth NaN/+inf and
        // climate5[0] NaN on the quart API only. Every lane
        // (incl. weirdness climate5[4], the lane a depth<->
        // weirdness swap would misroute) and depth itself
        // must reject NaN, both infinities, one f32 step past
        // the bound (not just a coarse 50_001, which a bound
        // loosened by a fraction would still reject), and a
        // finite f64 that overflows the f32 narrowing to
        // infinity, on BOTH quart and cave APIs — and a
        // rejection must not search, so the primed previous-
        // result winner still holds the exact tie afterwards.
        let mk = |temp: Span, biome: i32| ParameterPoint {
            spans: [temp, Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::full()],
            offset: 0.0,
            biome,
        };
        let pts = [mk(Span::new(0.5, 1.0), biome_params::BIOME_DESERT),
                   mk(Span::new(-1.0, -0.5), biome_params::BIOME_PLAINS)];
        let source = BedrockBiomeSource::from_bedrock_points(&pts).unwrap();
        let mut searcher = source.searcher();
        // Prime plains (unique winner at temperature -0.75);
        // a fresh searcher gives the temperature-0 tie to
        // desert (listed first), so plains holding it proves
        // the primed state survived each rejection below.
        assert_eq!(
            searcher.quart_bedrock_id_at_climate(
                [-0.75, 0.0, 0.0, 0.0, 0.0], 0.0).unwrap(),
            biome_params::BIOME_PLAINS);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY,
                    50_001.0, -50_001.0,
                    f64::from(f32::from_bits(
                        50_000.0_f32.to_bits() + 1)),
                    f64::from(f32::from_bits(
                        (-50_000.0_f32).to_bits() + 1)),
                    1e300, -1e300] {
            for lane in 0..5 {
                let mut climate5 = [0.0; 5];
                climate5[lane] = bad;
                assert!(matches!(
                    searcher.quart_bedrock_id_at_climate(climate5, 0.0),
                    Err(BedrockBiomeError::ClimateOutOfBound)
                ), "quart lane {lane} bad {bad}");
                assert!(matches!(
                    searcher.cave_bedrock_id_at_climate(climate5, 0.0),
                    Err(BedrockBiomeError::ClimateOutOfBound)
                ), "cave lane {lane} bad {bad}");
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0)
                        .unwrap(),
                    biome_params::BIOME_PLAINS,
                    "tie after lane {lane} bad {bad}");
            }
            assert!(matches!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], bad),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "quart depth bad {bad}");
            assert!(matches!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], bad),
                Err(BedrockBiomeError::ClimateOutOfBound)
            ), "cave depth bad {bad}");
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
                biome_params::BIOME_PLAINS,
                "tie after depth bad {bad}");
        }
        // The bound itself is accepted on the quart API in
        // every lane and depth (single point wins regardless
        // of distance), so the rejections above are the
        // bound, not a narrower quart-only limit.
        let lone = BedrockBiomeSource::from_bedrock_points(&[
            mk(Span::full(), biome_params::BIOME_PLAINS),
        ]).unwrap();
        let mut searcher = lone.searcher();
        assert_eq!(
            searcher.quart_bedrock_id_at_climate([50_000.0; 5], -50_000.0)
                .unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(
            searcher.cave_bedrock_id_at_climate([-50_000.0; 5], 50_000.0)
                .unwrap(),
            None);
        // Mirror edge: an f64 just past the bound that
        // narrows onto exactly ±50_000.0_f32 is accepted in
        // every lane and depth on both APIs, pinning the
        // vanilla f64 -> f32 narrowing *before* the bound
        // check (checking the raw f64 first would reject
        // these while still passing every case above).
        for edge in [50_000.001, -50_000.001] {
            for lane in 0..5 {
                let mut climate5 = [0.0; 5];
                climate5[lane] = edge;
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate(climate5, 0.0)
                        .unwrap(),
                    biome_params::BIOME_PLAINS,
                    "quart lane {lane} edge {edge}");
                assert_eq!(
                    searcher.cave_bedrock_id_at_climate(climate5, 0.0)
                        .unwrap(),
                    None,
                    "cave lane {lane} edge {edge}");
            }
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], edge)
                    .unwrap(),
                biome_params::BIOME_PLAINS,
                "quart depth edge {edge}");
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], edge)
                    .unwrap(),
                None,
                "cave depth edge {edge}");
        }
    }

    #[test]
    fn quart_depth_sign_mirror_tie_and_quantum_flip() {
        // Depth-axis sign pin: two points identical on every
        // axis except mirrored depth points (-0.4 plains,
        // +0.4 desert). Existing depth pins use one-sided
        // (surface 0 vs cave >0) spans, so a depth lane that
        // took |depth|, clamped negatives to 0, or swapped
        // depth with a symmetric lane could pass them. Here
        // the winner must flip with the sign, depth 0 is an
        // exact fitness tie resolved by previous-result
        // state (fresh: first listed), and one quantum
        // (0.0001) either side of 0 flips uniquely even
        // against the primed winner.
        let mk = |depth: f32, biome: i32| ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::point(depth), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(-0.4, biome_params::BIOME_PLAINS),
            mk(0.4, biome_params::BIOME_DESERT),
        ]).unwrap();
        // Unique winners at the mirrored points; neither is
        // a cave biome at any depth here.
        let mut searcher = source.searcher();
        for (depth, expected) in [
            (-0.4, biome_params::BIOME_PLAINS),
            (0.4, biome_params::BIOME_DESERT),
        ] {
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], depth)
                    .unwrap(),
                expected, "depth {depth}");
            assert_eq!(
                searcher.cave_bedrock_id_at_climate([0.0; 5], depth)
                    .unwrap(),
                None, "cave depth {depth}");
        }
        // Fresh searcher at the exact midpoint tie: first
        // listed (plains) wins; -0.0 is the same tie.
        assert_eq!(
            source.searcher()
                .quart_bedrock_id_at_climate([0.0; 5], 0.0).unwrap(),
            biome_params::BIOME_PLAINS);
        assert_eq!(
            source.searcher()
                .quart_bedrock_id_at_climate([0.0; 5], -0.0).unwrap(),
            biome_params::BIOME_PLAINS);
        // Primed either way, the midpoint tie holds the
        // primed winner, but one quantum past it flips.
        for (prime, held, flip_depth, flipped) in [
            (0.4, biome_params::BIOME_DESERT,
             -0.0001, biome_params::BIOME_PLAINS),
            (-0.4, biome_params::BIOME_PLAINS,
             0.0001, biome_params::BIOME_DESERT),
        ] {
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], prime)
                    .unwrap(),
                held, "prime depth {prime}");
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], 0.0)
                    .unwrap(),
                held, "midpoint tie after prime {prime}");
            assert_eq!(
                searcher.quart_bedrock_id_at_climate(
                    [0.0; 5], flip_depth).unwrap(),
                flipped, "quantum flip depth {flip_depth}");
        }
        // Mirror the biome assignment across zero and probe
        // sub-quantum depths on the quart API itself: the
        // cases above fix plains-negative/desert-positive
        // and jump from 0 to one quantum, so a quart depth
        // lane that hardcoded that pairing, rounded instead
        // of truncating, or won ties by raw sign could pass
        // them. With desert negative / plains positive the
        // winners must mirror; +/-0.00009 quantize to 0, so
        // a primed winner holds that exact tie against
        // either sign, while +/-0.0001 still flips strictly.
        let mirrored = BedrockBiomeSource::from_bedrock_points(&[
            mk(-0.4, biome_params::BIOME_DESERT),
            mk(0.4, biome_params::BIOME_PLAINS),
        ]).unwrap();
        for (prime, held, flip_depth, flipped) in [
            (-0.4, biome_params::BIOME_DESERT,
             0.0001, biome_params::BIOME_PLAINS),
            (0.4, biome_params::BIOME_PLAINS,
             -0.0001, biome_params::BIOME_DESERT),
        ] {
            let mut searcher = mirrored.searcher();
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], prime)
                    .unwrap(),
                held, "mirrored prime depth {prime}");
            for depth in [-0.00009, -0.0, 0.00009] {
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate(
                        [0.0; 5], depth).unwrap(),
                    held,
                    "mirrored sub-quantum tie depth {depth} \
                     after prime {prime}");
            }
            assert_eq!(
                searcher.quart_bedrock_id_at_climate(
                    [0.0; 5], flip_depth).unwrap(),
                flipped, "mirrored quantum flip depth {flip_depth}");
            assert_eq!(
                searcher.cave_bedrock_id_at_climate(
                    [0.0; 5], flip_depth).unwrap(),
                None, "mirrored cave depth {flip_depth}");
        }
        // Fresh mirrored tie: first listed (desert, the
        // negative side this time) wins at 0 and -0.0.
        for depth in [0.0, -0.0] {
            assert_eq!(
                mirrored.searcher()
                    .quart_bedrock_id_at_climate([0.0; 5], depth)
                    .unwrap(),
                biome_params::BIOME_DESERT,
                "mirrored fresh tie depth {depth}");
        }
    }

    #[test]
    fn quart_depth_tie_quantum_ulp_narrowing_and_nonzero_midpoint() {
        // Quantum-edge pin: the sign-mirror pin above probes
        // +-0.00009 (tie) and +-0.0001 (flip) around zero, but
        // not the exact f32 boundary of the quantum, the
        // f64 -> f32 narrowing crossing it, or a tie whose
        // midpoint is itself one quantum from zero. Pin all
        // three: (1) the largest sub-quantum f32, one ulp
        // below 0.0001_f32, quantizes to 0 and holds a primed
        // tie against its own sign; (2) the f64 9.9999999e-5,
        // below the decimal quantum, narrows up to exactly
        // 0.0001_f32 -- whose f32 product with 10_000 is
        // exactly 1.0 -- so it quantizes to one unit and
        // flips, where quantizing the raw f64 (truncating
        // 0.99999999) would leave the tie held; (3) between
        // depth points 0 and +-0.0002 (quantized 0 and +-2)
        // every depth quantizing to +-1 is an exact fitness
        // tie holding the primed winner, while the depths
        // quantizing to 0 and +-2 win outright against it.
        assert_eq!(
            (0.000099999999_f64 as f32).to_bits(),
            0.0001_f32.to_bits(),
            "premise: 9.9999999e-5 narrows onto the quantum"
        );
        let sub_quantum_ulp =
            f64::from(f32::from_bits(0.0001_f32.to_bits() - 1));
        assert!(sub_quantum_ulp < 0.0001);
        let mk = |depth: f32, biome: i32| ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::point(depth), Span::full()],
            offset: 0.0,
            biome,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            mk(-0.4, biome_params::BIOME_PLAINS),
            mk(0.4, biome_params::BIOME_DESERT),
        ]).unwrap();
        for (prime, held, flipped, opposite) in [
            (0.4, biome_params::BIOME_DESERT,
             biome_params::BIOME_PLAINS, -1.0),
            (-0.4, biome_params::BIOME_PLAINS,
             biome_params::BIOME_DESERT, 1.0),
        ] {
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.quart_bedrock_id_at_climate([0.0; 5], prime)
                    .unwrap(),
                held, "prime depth {prime}");
            assert_eq!(
                searcher.quart_bedrock_id_at_climate(
                    [0.0; 5], opposite * sub_quantum_ulp).unwrap(),
                held,
                "largest sub-quantum f32 must hold the tie \
                 after prime {prime}");
            assert_eq!(
                searcher.quart_bedrock_id_at_climate(
                    [0.0; 5], opposite * 0.000099999999).unwrap(),
                flipped,
                "narrowing-crossed quantum must flip \
                 after prime {prime}");
        }
        // Nonzero midpoint, both signs with the biome
        // assignment mirrored: the tie interval is the whole
        // truncating quantum [0.0001, 0.0002), not just its
        // endpoints -- 0.00015/0.00019 would round to two
        // units and break the zero-primed tie, and 0.00009
        // would round to one unit and hold the far-primed
        // tie instead of winning for the zero point.
        for (sign, zero_biome, far_biome) in [
            (1.0, biome_params::BIOME_PLAINS,
             biome_params::BIOME_DESERT),
            (-1.0, biome_params::BIOME_DESERT,
             biome_params::BIOME_PLAINS),
        ] {
            let source = BedrockBiomeSource::from_bedrock_points(&[
                mk(0.0, zero_biome),
                mk(sign as f32 * 0.0002, far_biome),
            ]).unwrap();
            assert_eq!(
                source.searcher()
                    .quart_bedrock_id_at_climate(
                        [0.0; 5], sign * 0.0001).unwrap(),
                zero_biome,
                "fresh nonzero-midpoint tie, sign {sign}");
            for (prime_depth, held, break_depth, broken) in [
                (sign * 0.0002, far_biome, sign * 0.00009, zero_biome),
                (0.0, zero_biome, sign * 0.0002, far_biome),
            ] {
                let mut searcher = source.searcher();
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate(
                        [0.0; 5], prime_depth).unwrap(),
                    held, "midpoint prime depth {prime_depth}");
                for tie_depth in
                    [0.0001, 0.00015, 0.00019, 0.00019999]
                {
                    assert_eq!(
                        searcher.quart_bedrock_id_at_climate(
                            [0.0; 5], sign * tie_depth).unwrap(),
                        held,
                        "quantized-one tie depth {} after \
                         prime {prime_depth}",
                        sign * tie_depth);
                }
                assert_eq!(
                    searcher.quart_bedrock_id_at_climate(
                        [0.0; 5], break_depth).unwrap(),
                    broken,
                    "break depth {break_depth} after \
                     prime {prime_depth}");
            }
        }
    }

    #[test]
    fn all_three_cave_biomes_compete_on_their_own_climate_lane() {
        // Existing cave pins isolate one cave biome at a
        // time (or pit two against each other), so a cave
        // filter with a fixed cave priority, or one that
        // read a cave's gating lane from the wrong climate
        // slot, could pass them. Here all three cave points
        // compete in one source on their vanilla gating
        // lanes -- lush humidity [0.7, 1.0], dripstone
        // continentalness [0.8, 1.0], deep-dark erosion
        // [-1.0, -0.7] -- at a shared synthetic depth span
        // [0.2, 0.9] so only the lane decides, against a
        // depth-0 surface point. Spans are
        // [temperature, humidity, continentalness, erosion,
        // depth, weirdness]; climate5 drops depth.
        let cave = |lane: usize, span: Span, biome: i32| {
            let mut spans = [Span::full(); 6];
            spans[lane] = span;
            spans[4] = Span::new(0.2, 0.9);
            ParameterPoint { spans, offset: 0.0, biome }
        };
        let surface = ParameterPoint {
            spans: [Span::full(), Span::full(), Span::full(),
                    Span::full(), Span::point(0.0), Span::full()],
            offset: 0.0,
            biome: biome_params::BIOME_PLAINS,
        };
        let source = BedrockBiomeSource::from_bedrock_points(&[
            surface,
            cave(1, Span::new(0.7, 1.0), BIOME_LUSH_CAVES),
            cave(2, Span::new(0.8, 1.0), BIOME_DRIPSTONE_CAVES),
            cave(3, Span::new(-1.0, -0.7), BIOME_DEEP_DARK),
        ]).unwrap();
        // Exactly one gating lane satisfied at depth 0.5:
        // that cave point is at fitness 0, the other caves
        // pay their unsatisfied lane (>= 0.7^2) and plains
        // pays the 0.5 depth distance, so the satisfied
        // cave must win outright on a fresh searcher.
        for (climate5, expected) in [
            ([0.0, 0.85, 0.0, 0.0, 0.0], BIOME_LUSH_CAVES),
            ([0.0, 0.0, 0.9, 0.0, 0.0], BIOME_DRIPSTONE_CAVES),
            ([0.0, 0.0, 0.0, -0.85, 0.0], BIOME_DEEP_DARK),
        ] {
            assert_eq!(
                source.searcher()
                    .cave_bedrock_id_at_climate(climate5, 0.5).unwrap(),
                Some(expected),
                "climate {climate5:?}"
            );
        }
        // No gating lane satisfied: every cave pays at
        // least 0.7^2 on its lane, plains only 0.5^2 on
        // depth, so depth inside the cave span alone must
        // not emit a cave biome. The same value on the
        // wrong lane (temperature, which gates no cave)
        // likewise satisfies nothing.
        for climate5 in [[0.0; 5], [0.85, 0.0, 0.0, 0.0, 0.0]] {
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate(climate5, 0.5).unwrap(),
                None,
                "climate {climate5:?} must stay surface"
            );
            assert_eq!(
                searcher.quart_bedrock_id_at_climate(climate5, 0.5).unwrap(),
                biome_params::BIOME_PLAINS,
                "climate {climate5:?} quart winner"
            );
        }
        // All three lanes satisfied at once is an exact
        // three-way cave tie at fitness 0: Horizon's
        // previous-result state, primed by each cave's
        // unique win above, must hold that cave -- no
        // fixed lush > dripstone > deep-dark priority.
        let overlap = [0.0, 0.85, 0.9, -0.85, 0.0];
        for (prime, expected) in [
            ([0.0, 0.85, 0.0, 0.0, 0.0], BIOME_LUSH_CAVES),
            ([0.0, 0.0, 0.9, 0.0, 0.0], BIOME_DRIPSTONE_CAVES),
            ([0.0, 0.0, 0.0, -0.85, 0.0], BIOME_DEEP_DARK),
        ] {
            let mut searcher = source.searcher();
            assert_eq!(
                searcher.cave_bedrock_id_at_climate(prime, 0.5).unwrap(),
                Some(expected),
                "prime {prime:?}"
            );
            assert_eq!(
                searcher.cave_bedrock_id_at_climate(overlap, 0.5).unwrap(),
                Some(expected),
                "three-way cave tie must hold primed {expected}"
            );
        }
    }
}

/// Cave climate-lane forwarding pin (G1): the cave query
/// must forward every `climate5` lane to its own axis.
#[cfg(all(test, feature = "g1-tests"))]
mod cave_climate_lane_forwarding_tests {
    use super::*;
    use crate::biome_params::{ParameterPoint, Span};

    #[test]
    fn cave_filter_forwards_every_climate5_lane_to_its_axis() {
        // Existing cave pins decide on depth, or on one of
        // temperature/humidity/continentalness/erosion at a
        // production climate; none makes weirdness
        // (`climate5[4]`, span axis 5, after depth axis 4)
        // the deciding lane. A cave path that dropped,
        // zeroed, or depth-swapped a lane would pass those
        // pins yet answer the wrong cave biome in game.
        // Here each lane in turn is the only split between
        // a surface point ([-1.0, -0.5] on that axis) and a
        // lush-caves point ([0.5, 1.0]); depth is held at
        // 0.5 in both arms, so a depth<->weirdness swap
        // (effective weirdness 0.5, inside the cave span)
        // fails the -0.75 arm, and a dropped lane ties and
        // keeps the primed winner instead of flipping.
        for (climate_lane, span_axis) in
            [(0usize, 0usize), (1, 1), (2, 2), (3, 3), (4, 5)]
        {
            let mut cave_spans = [Span::full(); 6];
            cave_spans[span_axis] = Span::new(0.5, 1.0);
            let mut surface_spans = [Span::full(); 6];
            surface_spans[span_axis] = Span::new(-1.0, -0.5);
            let source = BedrockBiomeSource::from_bedrock_points(&[
                ParameterPoint {
                    spans: surface_spans,
                    offset: 0.0,
                    biome: biome_params::BIOME_PLAINS,
                },
                ParameterPoint {
                    spans: cave_spans,
                    offset: 0.0,
                    biome: BIOME_LUSH_CAVES,
                },
            ])
            .unwrap();
            let mut searcher = source.searcher();
            for (value, expected_cave, expected_quart) in [
                (0.75, Some(BIOME_LUSH_CAVES), BIOME_LUSH_CAVES),
                (-0.75, None, biome_params::BIOME_PLAINS),
                (0.75, Some(BIOME_LUSH_CAVES), BIOME_LUSH_CAVES),
            ] {
                let mut climate5 = [0.0; 5];
                climate5[climate_lane] = value;
                assert_eq!(
                    searcher
                        .cave_bedrock_id_at_climate(climate5, 0.5)
                        .unwrap(),
                    expected_cave,
                    "cave climate lane {climate_lane} value {value}"
                );
                assert_eq!(
                    searcher
                        .quart_bedrock_id_at_climate(climate5, 0.5)
                        .unwrap(),
                    expected_quart,
                    "quart climate lane {climate_lane} value {value}"
                );
            }
        }
    }

    #[test]
    fn cave_weirdness_and_depth_axes_decide_independently() {
        // 2x2 depth x weirdness pin: the lane-forwarding
        // pin above splits on weirdness alone with a
        // full-range depth span, so it cannot show the two
        // axes deciding independently inside a realistic
        // cave depth span. Here lush caves claim depth
        // [0.2, 0.9] and weirdness [0.5, 1.0]; plains
        // claims depth 0 and weirdness [-1.0, -0.5].
        // At cave depth 0.5, weirdness alone flips the
        // winner (0.75: cave fitness 0; -0.75: cave pays
        // 1.25 on weirdness, plains only 0.5 on depth).
        // At surface depth 0, weirdness -0.75 is plains
        // fitness 0. A depth<->weirdness swap feeds the
        // depth axis -0.75 in the second arm (cave pays
        // 0.95 there, 0 on the swapped weirdness 0.5;
        // plains pays 0.75 + 1.0), so the swapped path
        // wrongly answers lush caves and fails here.
        let source = BedrockBiomeSource::from_bedrock_points(&[
            ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(),
                        Span::full(), Span::point(0.0),
                        Span::new(-1.0, -0.5)],
                offset: 0.0,
                biome: biome_params::BIOME_PLAINS,
            },
            ParameterPoint {
                spans: [Span::full(), Span::full(), Span::full(),
                        Span::full(), Span::new(0.2, 0.9),
                        Span::new(0.5, 1.0)],
                offset: 0.0,
                biome: BIOME_LUSH_CAVES,
            },
        ])
        .unwrap();
        let mut searcher = source.searcher();
        for (weirdness, depth, expected_cave, expected_quart) in [
            (0.75, 0.5, Some(BIOME_LUSH_CAVES), BIOME_LUSH_CAVES),
            (-0.75, 0.5, None, biome_params::BIOME_PLAINS),
            (0.75, 0.5, Some(BIOME_LUSH_CAVES), BIOME_LUSH_CAVES),
            (-0.75, 0.0, None, biome_params::BIOME_PLAINS),
        ] {
            let climate5 = [0.0, 0.0, 0.0, 0.0, weirdness];
            assert_eq!(
                searcher
                    .cave_bedrock_id_at_climate(climate5, depth)
                    .unwrap(),
                expected_cave,
                "cave weirdness {weirdness} depth {depth}"
            );
            assert_eq!(
                searcher
                    .quart_bedrock_id_at_climate(climate5, depth)
                    .unwrap(),
                expected_quart,
                "quart weirdness {weirdness} depth {depth}"
            );
        }
    }

    #[test]
    fn cave_forwarding_holds_with_all_lanes_at_distinct_sentinels() {
        // The per-lane pin above decides each lane with
        // every other lane at 0 and lush caves as the only
        // cave winner, so cross-talk that only appears
        // under simultaneous load (a lane overwritten by,
        // summed with, or clamped to a neighbour) and a
        // cave filter answering lush for every cave winner
        // could pass it. Here all five climate lanes sit
        // at distinct sentinels at once
        // [-0.75, -0.35, 0.05, 0.45, 0.85] (spacing 0.4),
        // the cave point claims a +-0.1 span around each
        // sentinel plus depth [0.2, 0.9], and plains
        // claims full climate spans with depth point 0.1.
        // Base (depth 0.5): cave fitness 0, plains pays
        // 0.4^2 on depth, so the cave biome must win --
        // for each of the three cave ids in turn.
        // Perturbing any one lane by 0.9 puts it 0.8
        // outside its cave span (pays 0.64 > 0.16), so
        // that lane alone must flip the winner to plains
        // while the other four sentinels stay loaded; a
        // dropped lane either already loses the base arm
        // (temperature/weirdness) or leaves cave fitness
        // at most 0.1225 in its perturbed arm and wrongly
        // holds the cave winner, as does a lane duplicated
        // from a neighbour (0.09). Depth 0.0 likewise
        // flips to plains (cave pays 0.2^2, plains 0.1^2), pinning
        // depth deciding under the same sentinel load.
        // Returning to base after every arm re-primes the
        // cave winner, so an exact tie in a perturbed arm
        // also fails instead of passing as plains.
        let sentinels = [-0.75, -0.35, 0.05, 0.45, 0.85];
        let perturbed = [0.15, 0.55, 0.95, -0.45, -0.05];
        for cave_id in CAVE_BIOME_IDS {
            let source = BedrockBiomeSource::from_bedrock_points(&[
                ParameterPoint {
                    spans: [Span::full(), Span::full(), Span::full(),
                            Span::full(), Span::point(0.1),
                            Span::full()],
                    offset: 0.0,
                    biome: biome_params::BIOME_PLAINS,
                },
                ParameterPoint {
                    spans: [Span::new(-0.85, -0.65),
                            Span::new(-0.45, -0.25),
                            Span::new(-0.05, 0.15),
                            Span::new(0.35, 0.55),
                            Span::new(0.2, 0.9),
                            Span::new(0.75, 0.95)],
                    offset: 0.0,
                    biome: cave_id,
                },
            ])
            .unwrap();
            let mut searcher = source.searcher();
            // (climate5, depth, expected cave, expected quart)
            let base = (sentinels, 0.5, Some(cave_id), cave_id);
            let mut arms = vec![base];
            for lane in 0..5 {
                let mut climate5 = sentinels;
                climate5[lane] = perturbed[lane];
                arms.push((climate5, 0.5, None,
                           biome_params::BIOME_PLAINS));
                arms.push(base);
            }
            arms.push((sentinels, 0.0, None,
                       biome_params::BIOME_PLAINS));
            arms.push(base);
            for (climate5, depth, expected_cave, expected_quart)
                in arms
            {
                assert_eq!(
                    searcher
                        .cave_bedrock_id_at_climate(climate5, depth)
                        .unwrap(),
                    expected_cave,
                    "cave {cave_id} climate {climate5:?} depth {depth}"
                );
                assert_eq!(
                    searcher
                        .quart_bedrock_id_at_climate(climate5, depth)
                        .unwrap(),
                    expected_quart,
                    "quart {cave_id} climate {climate5:?} depth {depth}"
                );
            }
        }
    }
}

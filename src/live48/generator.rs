//! live48 lane: vendored Velors `worldgen::generator`
//! (`crates/velors-world/src/worldgen/generator.rs`
//! + `generator/` submodules).
//!
//! TRIPWIRE / SINGLE OWNER OF THE DECISION, NOT A LIVE GENERATOR.
//! This file is the sole owner of *whether* the vendored
//! generator may run (`verdict` / `owner` / `SOLE_OWNER` below)
//! and of the exact list of what a sole-generator flip needs
//! (`AdoptionFacts` + `FlipRequirement`). Since 2026-12-17 it
//! also holds the flip prerequisites (bundle probe,
//! registry promotion, mapping audit, the one `ProtoChunk` ->
//! `ChunkData` adapter, 3x3 scheduler, `load_wholesale`).
//! Grep audit 2026-12-18 (live tree, excl. docs/snapshots):
//! the probe/promotion leg IS production-called --
//! `server.rs` opens `live48::live::Live::open`
//! (`BH_WORLGEN_BUNDLE` else `<data_dir>/worldgen-bundle`),
//! which calls `missing_bundle_files` + `try_leak_registry`
//! here (fallible: a bad bundle/registry pair keeps the
//! local growers instead of panicking `Game::new`)
//! and then `GeneratorData::load`; output effect today is the
//! `[live48]` startup log + stored `live_features` /
//! `keep_local_growers`. The bundle itself is now fetched
//! fetch-at-install from Mojang's official source by
//! `crate::bundle_fetch` (EXBY decision 2026-12-18; never
//! redistributed in the repo), with the pinned GeyserMC
//! mappings beside it; `load_wholesale` below consumes those
//! Geyser tables as the fact-3 mapping authority. With no
//! bundle on disk the probe still names the missing files
//! and nothing is leaked or loaded. Since 2026-12-19 the
//! mapping-audit leg also runs in production as measurement
//! only: `Live::open`, after `GeneratorData::load` succeeds,
//! calls `startup_mapping_audit` here over the fetched
//! bundle's Geyser tables + promoted registry + bundle
//! biomes, and `Game::new` logs the census line; it flips no
//! fact, builds no table, and a failed/non-total audit keeps
//! current generation unchanged. The rest of the wholesale
//! leg (`load_wholesale`, `WholesaleScheduler`,
//! `adapt_proto_chunk`, `build_mapping_table`) still has
//! zero callers outside this file, and no production caller
//! constructs `OverworldGenerator`.
//! Running that leg beside the live Bedrock
//! pipeline would be the duplicate this module exists to block
//! (`Verdict::BlockedDeleteDuplicate`). Do not wire
//! `OverworldGenerator` from anywhere else, and do not grow a
//! second decision point (another bool/flag/enum deciding
//! adoption) outside this file; `owner()` is derived from
//! `verdict()` alone so the two can never disagree.
//! Visibility (2026-12-18 demote): only surfaces with a real
//! caller outside this file stay `pub(crate)` --
//! `verdict`/`CURRENT_FACTS`/`Verdict`/`AdoptionFacts` (the
//! `src/lib.rs` tripwire test; fields stay private),
//! `assert_live_pipeline_sole_owner` (`worldgen`), and
//! `REQUIRED_BUNDLE_FILES`/`missing_bundle_files`
//! (`live48::live` + `live48::generator_structures` bundle
//! probe), `try_leak_registry` and `startup_mapping_audit`
//! (`live48::live`). The
//! panicking `leak_registry` wrapper has no caller outside
//! this file (only parked `load_wholesale`) and is private.
//! Everything else is private to this module (its tests
//! included); re-promote
//! only together with a real caller, never speculatively.
//!
//! Current state (grep audit re-run 2026-12-18, this lane):
//! - Mounted once: `src/live48/mod.rs` `pub mod generator;`.
//! - Only live callers outside `src/live48/`: the
//!   probe/promotion leg via `src/server.rs` ->
//!   `live48::live::Live::open` (above), plus
//!   `src/worldgen.rs` in `with_cached_gen` (the one
//!   generation choke point; calls
//!   `assert_live_pipeline_sole_owner` -- output effect today
//!   is exactly: no-op while blocked, panic on `WholesaleOnly`
//!   while the live pipeline still exists; it generates
//!   nothing) and a test in `src/lib.rs:2170` asserting the
//!   verdict stays `BlockedDeleteDuplicate`. The parked
//!   wholesale pieces below have zero callers anywhere.
//! - Zero live callers of the vendored generator proper:
//!   `OverworldGenerator` / `ProtoChunk` construction outside
//!   this file occurs only in doc comments; the one
//!   production `GeneratorData::load` is `live48::live`'s,
//!   behind this file's probe/promotion, and it feeds live
//!   features, not chunk generation. That is a grep result, not proof no
//!   caller can be added tomorrow (see TRIPWIRE LIMITS).
//! - The live Bedrock pipeline is therefore the sole generator
//!   today (`SOLE_OWNER == GeneratorOwner::LiveBedrockPipeline`).
//!   It is already a full generator and already calls vendored
//!   Velors piecemeal where the boundary is expressible
//!   (`src/worldgen.rs` + `src/density.rs` + `src/features.rs`
//!   + `src/structures.rs` + `src/jigsaw.rs` +
//!   `src/biome_params.rs` + `src/dimensions.rs`; line counts
//!   omitted, they drift as lanes land, the duplication does
//!   not).
//!   Running `OverworldGenerator` next to it creates a second
//!   terrain/biome/feature/structure authority: double cost and
//!   inconsistent chunks wherever the two meet. There is no
//!   partial-adoption seam: vendored `generate_proto` +
//!   `decorate` own biomes, terrain, surface, carvers, features
//!   and structures as one stateful pipeline (`decorate`
//!   mutates a 3x3 `ProtoChunk` neighbourhood, centre index 4),
//!   while live `worldgen::generate_chunk(cx, cz, seed) ->
//!   ChunkData` is a pure per-chunk function with overlay
//!   caches and edits.
//!
//! Version check first (the decisive mismatch):
//! - Vendored Velors is Java Edition 26.3:
//!   `crates/velors-core/src/version.rs` — `VERSION_ID = "26.3"`,
//!   `PROTOCOL_VERSION = 777`, `DATA_VERSION = 5023`.
//! - This server targets Bedrock 1.21.50, protocol 766
//!   (`Cargo.toml` description; `src/packets.rs`).
//! Wholesale adoption therefore generates a Java 26.3 world for
//! a Bedrock 1.21.50 client: post-1.21 blocks, biomes, features
//! and structures in the 26.3 datapack have no Bedrock 1.21.50
//! runtime id and no client texture/state, and terrain
//! constants that changed after 1.21 would move generation away
//! from the BDS 1.21.50 target by design. That contradicts the
//! vanilla-1.21.50 goal; a BDS diff would fail because the
//! versions differ, not because of a bug.
//!
//! What the sole-generator path needs (encoded in code below,
//! one `AdoptionFacts` field + one `FlipRequirement` bit each;
//! ALL must hold, as one wholesale change, not a lane):
//! 1. `bundle_shipped` — a worldgen bundle shipped in repo/APK
//!    and loadable at startup. Fetch-at-install now exists
//!    (`crate::bundle_fetch`: official Mojang jar, pinned
//!    sha1, converted locally; GeyserMC mappings pinned by
//!    sha256), and an on-disk bundle was measured 2026-12-18,
//!    but nothing ships in the repo/APK and the fact is not
//!    flipped by this lane: the integrator flips it only with
//!    the reroute/delete/BDS legs. Yet
//!    `GeneratorData::load(dir: &Path, registry: &'static
//!    BlockRegistry)` (`worldgen/generator/data.rs:185` at
//!    audit time) requires a bundle directory of JSON maps
//!    (`noises`, `densities`, `rules`, `conditions`, `settings`,
//!    `carvers`, `biomes`, `biome_tags`, `block_tags`,
//!    `world_presets`, `block_flags.json` whose length must
//!    equal the Java registry length, plus optional `blocks/`
//!    behaviours and structure templates).
//! 2. `java_registry_available` — a `&'static BlockRegistry`
//!    source the server actually owns and initialises once
//!    (the bundle's `block_flags.json` is sized against it).
//!    Partial registries exist but none qualifies:
//!    `block_tick::VelorsBridge` holds an
//!    `Arc<BlockRegistry>` loaded from per-player prepared
//!    Java 26.3 resources (explicitly NOT bundled in the APK),
//!    and `features::velors_feature_registry` builds a
//!    4-state (air/stone/cave_air/void_air) registry for
//!    feature-binding decode only. Neither is `&'static` nor
//!    sized against a shipped bundle. The promotion mechanism
//!    itself now exists in this file (`try_leak_registry`,
//!    one
//!    `OnceLock`/`Box::leak` per process) and `live48::live`
//!    calls it, but only after the bundle probe passes; this
//!    lane does not flip the fact (see 1), so it stays false.
//! 3. `content_pinned_to_target` — content pinned to 1.21-era
//!    data, or a proven filter+mapping translating every
//!    post-1.21.50 Java block state / quart biome / feature /
//!    structure to a Bedrock 1.21.50 equivalent (or dropping
//!    it provably). The mapping authority is now the official
//!    bundle's GeyserMC tables (`geyser_block_mapping.json` /
//!    `geyser_biomes.json`, parsed strictly in this file and
//!    audited state-by-state below; the local
//!    `java_to_bedrock` derivation no longer feeds this
//!    audit). Measured 2026-12-19 over the on-disk fetched
//!    bundle (same audit logic, run against the bundle's
//!    tables + 26.3 registry + Bedrock 1.21.50 registry;
//!    the production startup line now re-measures it on
//!    every boot with a bundle): was NOT total --
//!    18575/35723 strict-mapped (52.00%), 7650 unmapped
//!    (188 post-1.21.50 blocks), 9498 unresolved (130
//!    blocks; newer Bedrock keys 1.21.50 lacks). Since
//!    2026-12-19 the audit runs through
//!    `translate_geyser_view` (client-recomputed keys drop,
//!    cardinal_direction -> direction, creaking heart ->
//!    active, documented substitutes for post-1.21.50
//!    blocks): re-measured over the same bundle tables +
//!    registries (python mirror of the audit logic):
//!    35723/35723 mapped (100%), 9498 key-translated,
//!    7650 substituted (188 blocks), 0 unmapped, 0
//!    unresolved, 67/67 biomes. The java engine now routes
//!    through the wholesale scheduler/adapter when the
//!    bundle is present (loud local fallback otherwise);
//!    duplicate local generation is NOT deleted (bedrock
//!    default, flat/checkerboard, Android no-bundle), and
//!    BDS diff + phone test are still owed, so the fact
//!    stays false and no PASS is claimed yet.
//! 4. `protochunk_adapter_sole` — the one `ProtoChunk` ->
//!    `ChunkData` conversion, owned by THIS module at flip
//!    time: Java `TerrainChunk` of `BlockStateId`s + quart
//!    `BiomeId`s + Java NBT `block_entities`/`entities` +
//!    structure starts in; `ChunkData` out (`cx`/`cz`/`seed`,
//!    Bedrock runtime `i32` ids, column `heights`, Bedrock
//!    `biomes` + `cave_biomes`, `top_y`) — plus a decision for
//!    the Java block-entity/entity NBT and structure starts,
//!    which `ChunkData` has no field for today. Built parked
//!    in this file (`adapt_proto_chunk`, zero callers outside
//!    it, demoted private below): built is not sole, and
//!    running it beside the live pipeline is the duplicate
//!    this module blocks.
//! 5. `neighbourhood_scheduler` — generation reworked onto the
//!    stateful model: shared seed-bound `OverworldGenerator`
//!    (`new` / `for_dimension` / `for_world`, preset +
//!    dimension + structures toggle chosen from server config),
//!    one `GeneratorWorker` per thread (`worker()`), 3x3
//!    `generate_proto` neighbourhoods feeding `decorate`
//!    (centre = requested chunk), and persistence / edits /
//!    overlay caches reworked so neighbour writes, saved
//!    structure starts and chunk caching stay consistent.
//!    The current pure per-chunk entry points
//!    (`worldgen::generate_chunk`, `generate_chunk_options`,
//!    `generate_chunk_with`, `generate_chunks`,
//!    `structures::generate_chunk_with_structures`,
//!    `structures::generate_chunk_with_options`) must all be
//!    rerouted through it (`ChunkCache::get_or_generate` /
//!    `generate_many` follow via `generate_chunk`, but their
//!    cache key `(cx, cz, seed)` must gain whatever preset /
//!    dimension / structures-toggle identity the scheduler
//!    introduces, or stale-authority chunks survive the flip)
//!    — today none of them reroutes here; they pass only the
//!    `with_cached_gen` tripwire check.
//! 6. `replaces_live_pipeline` — the same change deletes the
//!    duplicate live generation authorities (the seven files
//!    above, or their generation parts) instead of running
//!    both. Until they are gone, `WholesaleOnly` panicking in
//!    `with_cached_gen` is correct behaviour.
//! 7. `bds_diff_passed` — a BDS 1.21.50 black-box diff passes
//!    (and, per project rule, the user's phone test; internal
//!    tests alone never prove generation).
//!
//! Integrator flip (exact, shared files — NOT done by this
//! lane; return-to-integrator patch):
//! a. Land 1-5 above with the adapter/scheduler in this file
//!    as the only constructor of `GeneratorData` /
//!    `OverworldGenerator`; delete the seven live generation
//!    authorities (6) in the same change.
//! Prerequisites built 2026-12-17 (bundle probe, registry
//! promotion, mapping audit, ProtoChunk adapter, 3x3 scheduler:
//! see HONEST STATUS at `REQUIRED_BUNDLE_FILES` below); facts
//! stay all-false until bundle+mapping+reroute+delete+BDS diff.
//!
//! b. In `src/worldgen.rs`: replace the tripwire call in
//!    `with_cached_gen` with a call into this module's
//!    sole entry point, and reroute `generate_chunk`,
//!    `generate_chunk_with`, `generate_chunks` through it
//!    (same for `structures::generate_chunk_with_structures` /
//!    `generate_chunk_with_options` in `src/structures.rs`, or
//!    delete those wrappers).
//! c. Flip `CURRENT_FACTS` field-by-field only as each fact is
//!    proven, `SOLE_OWNER` follows automatically via `owner()`;
//!    update the `src/lib.rs` tripwire test to assert
//!    `WholesaleOnly` + `VendoredVelorsWholesale` instead of
//!    blocked. If the integrator does not want the guard kept
//!    after the flip, delete the guard code in this file in
//!    that same change — never before it.
//! Until then the piecemeal Velors calls already live in the
//! pipeline above remain the correct adoption route.
//!
//! TRIPWIRE LIMITS (audit 2026-12-16, do not oversell):
//! - `CURRENT_FACTS` is hardcoded `false` x7. The startup
//!   probe (`live48::live` -> `missing_bundle_files`) does
//!   check the disk for a bundle, but its result flips no
//!   fact here; the startup mapping audit (above) measures
//!   fact 3 in production but flips nothing, and nothing
//!   detects an actual `OverworldGenerator`
//!   call. Someone
//!   wiring the vendored generator elsewhere without flipping
//!   these constants trips nothing; the grep above, repeated,
//!   is the only detection. The guard fires only if an
//!   integrator flips all seven facts to `true` while the live
//!   pipeline still exists (production panic in
//!   `with_cached_gen`, compile-time assert below on
//!   `CURRENT_FACTS` itself) or flips the recorded versions.
//! - Coverage: the check sits in `worldgen::with_cached_gen`,
//!   the choke point every chunk entry point passes through
//!   (`generate_chunk`, `generate_chunk_options`,
//!   `generate_chunk_with`, `generate_chunks`,
//!   `ChunkCache::get_or_generate`/`generate_many`, the
//!   checkerboard/flat-biome variants, the structures
//!   wrappers delegating to them, and the server chunk
//!   path). Direct `Gen::new` construction outside that
//!   choke point (tests, structure internals) is not
//!   checked; it does not wire the vendored generator.
//! - Tests below cover only the pure `verdict` / `owner` /
//!   `missing_mask` / `missing_count` / `first_missing` /
//!   `is_met` truth tables and the recorded version
//!   constants. They prove nothing about generation output,
//!   bundle absence, or BDS parity. Lanes here run no cargo (v5 snapshot
//!   model); compile/test status comes only from the
//!   snapshot check bound to its SNAPSHOT id. The vendored generator is NOT
//!   live and nothing here claims fully-live or vanilla.

/// Vendored Velors version: single owner is
/// `velors_core::version::VANILLA_VERSION` (no local copy).
#[allow(dead_code)] // recorded version pin: test-only, no production caller
const VENDORED_JAVA_VERSION: &str = velors_core::version::VANILLA_VERSION;
/// Vendored Velors Java protocol: single owner is
/// `velors_core::version::JAVA_PROTOCOL_VERSION` (no local copy).
#[allow(dead_code)] // recorded version pin: test-only, no production caller
const VENDORED_JAVA_PROTOCOL: i32 = velors_core::version::JAVA_PROTOCOL_VERSION;
/// This server's Bedrock version (`Cargo.toml`).
#[allow(dead_code)] // recorded version pin: test-only, no production caller
const TARGET_BEDROCK_VERSION: &str = "1.21.50";
/// This server's Bedrock protocol (`src/packets.rs`).
#[allow(dead_code)] // recorded version pin: test-only, no production caller
const TARGET_BEDROCK_PROTOCOL: i32 = 766;

/// Facts an integrator must establish before wholesale adoption.
/// One field per sole-generator requirement (header list 1-7);
/// this struct is the single place those facts are recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AdoptionFacts {
    /// 1. Worldgen bundle shipped in repo/APK and loadable.
    bundle_shipped: bool,
    /// 2. `&'static BlockRegistry` owned/initialised by server.
    java_registry_available: bool,
    /// 3. Post-1.21.50 Java content filtered/mapped to Bedrock.
    content_pinned_to_target: bool,
    /// 4. Sole `ProtoChunk` -> `ChunkData` adapter in this file.
    protochunk_adapter_sole: bool,
    /// 5. 3x3 `generate_proto`/`decorate` scheduler + workers,
    /// persistence/edits/overlays reworked, entry points rerouted.
    neighbourhood_scheduler: bool,
    /// 6. Same change deletes the duplicate live pipeline.
    replaces_live_pipeline: bool,
    /// 7. BDS 1.21.50 black-box diff passed.
    bds_diff_passed: bool,
}

/// Adoption verdict for `worldgen::generator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Wholesale adoption may proceed (all facts proven).
    WholesaleOnly,
    /// Blocked; keep the live pipeline, delete any duplicate.
    BlockedDeleteDuplicate,
}

/// The one generator authority. Derived from `verdict` only —
/// never stored or decided anywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratorOwner {
    /// Live Bedrock pipeline (`src/worldgen.rs` et al.).
    LiveBedrockPipeline,
    /// Vendored Velors generator, wholesale, after the flip.
    VendoredVelorsWholesale,
}

/// One unmet sole-generator requirement (header list 1-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlipRequirement {
    BundleShipped,
    JavaRegistryAvailable,
    ContentPinnedToTarget,
    ProtoChunkAdapterSole,
    NeighbourhoodScheduler,
    ReplacesLivePipeline,
    BdsDiffPassed,
}

/// Every requirement, in flip order.
const ALL_REQUIREMENTS: [FlipRequirement; 7] = [
    FlipRequirement::BundleShipped,
    FlipRequirement::JavaRegistryAvailable,
    FlipRequirement::ContentPinnedToTarget,
    FlipRequirement::ProtoChunkAdapterSole,
    FlipRequirement::NeighbourhoodScheduler,
    FlipRequirement::ReplacesLivePipeline,
    FlipRequirement::BdsDiffPassed,
];

impl FlipRequirement {
    /// Bit for this requirement in `missing_mask`.
    const fn bit(self) -> u16 {
        match self {
            FlipRequirement::BundleShipped => 1 << 0,
            FlipRequirement::JavaRegistryAvailable => 1 << 1,
            FlipRequirement::ContentPinnedToTarget => 1 << 2,
            FlipRequirement::ProtoChunkAdapterSole => 1 << 3,
            FlipRequirement::NeighbourhoodScheduler => 1 << 4,
            FlipRequirement::ReplacesLivePipeline => 1 << 5,
            FlipRequirement::BdsDiffPassed => 1 << 6,
        }
    }

    /// The one fact<->requirement mapping. `missing_mask` and
    /// everything derived from it go through here, so a field
    /// rename/reorder cannot silently desync the mask from
    /// the requirement list.
    const fn is_met(self, facts: AdoptionFacts) -> bool {
        match self {
            FlipRequirement::BundleShipped => facts.bundle_shipped,
            FlipRequirement::JavaRegistryAvailable => {
                facts.java_registry_available
            }
            FlipRequirement::ContentPinnedToTarget => {
                facts.content_pinned_to_target
            }
            FlipRequirement::ProtoChunkAdapterSole => {
                facts.protochunk_adapter_sole
            }
            FlipRequirement::NeighbourhoodScheduler => {
                facts.neighbourhood_scheduler
            }
            FlipRequirement::ReplacesLivePipeline => {
                facts.replaces_live_pipeline
            }
            FlipRequirement::BdsDiffPassed => facts.bds_diff_passed,
        }
    }

    /// Short stable name for reports/logs.
    #[allow(dead_code)] // report name: test-only today, no production caller
    const fn name(self) -> &'static str {
        match self {
            FlipRequirement::BundleShipped => "bundle_shipped",
            FlipRequirement::JavaRegistryAvailable => {
                "java_registry_available"
            }
            FlipRequirement::ContentPinnedToTarget => {
                "content_pinned_to_target"
            }
            FlipRequirement::ProtoChunkAdapterSole => {
                "protochunk_adapter_sole"
            }
            FlipRequirement::NeighbourhoodScheduler => {
                "neighbourhood_scheduler"
            }
            FlipRequirement::ReplacesLivePipeline => {
                "replaces_live_pipeline"
            }
            FlipRequirement::BdsDiffPassed => "bds_diff_passed",
        }
    }
}

/// Current facts (see header): bundle fetch-at-install and
/// the Geyser mapping leg now exist, but no fact is flipped
/// by this lane -- no shipped bundle, no total mapping proof
/// over the fetched registry, no reroute/replacement, no
/// diff. All seven false — no fake flip.
pub(crate) const CURRENT_FACTS: AdoptionFacts = AdoptionFacts {
    bundle_shipped: false,
    java_registry_available: false,
    content_pinned_to_target: false,
    protochunk_adapter_sole: false,
    neighbourhood_scheduler: false,
    replaces_live_pipeline: false,
    bds_diff_passed: false,
};

/// Bitmask of requirements still missing under `facts`
/// (`FlipRequirement::bit` each); 0 means the flip may proceed.
const fn missing_mask(facts: AdoptionFacts) -> u16 {
    let mut mask = 0u16;
    let mut i = 0;
    while i < ALL_REQUIREMENTS.len() {
        let requirement = ALL_REQUIREMENTS[i];
        if !requirement.is_met(facts) {
            mask |= requirement.bit();
        }
        i += 1;
    }
    mask
}

/// How many requirements are still missing under `facts`
/// (0..=7); derived from `missing_mask`, never counted
/// separately.
const fn missing_count(facts: AdoptionFacts) -> u32 {
    let mask = missing_mask(facts);
    let mut count = 0u32;
    let mut i = 0;
    while i < ALL_REQUIREMENTS.len() {
        if mask & ALL_REQUIREMENTS[i].bit() != 0 {
            count += 1;
        }
        i += 1;
    }
    count
}

/// First missing requirement in flip order, for panic/report
/// messages (`None` iff the flip may proceed). Derived from
/// `missing_mask` + `ALL_REQUIREMENTS` order alone.
const fn first_missing(
    facts: AdoptionFacts,
) -> Option<FlipRequirement> {
    let mask = missing_mask(facts);
    let mut i = 0;
    while i < ALL_REQUIREMENTS.len() {
        let requirement = ALL_REQUIREMENTS[i];
        if mask & requirement.bit() != 0 {
            return Some(requirement);
        }
        i += 1;
    }
    None
}

/// The generator is adoptable only wholesale and only when
/// every blocker is cleared; anything else is a duplicate.
pub(crate) const fn verdict(facts: AdoptionFacts) -> Verdict {
    if missing_mask(facts) == 0 {
        Verdict::WholesaleOnly
    } else {
        Verdict::BlockedDeleteDuplicate
    }
}

/// Sole generator authority under `facts`. Single decision
/// point: derived from `verdict`, never decided separately.
const fn owner(facts: AdoptionFacts) -> GeneratorOwner {
    match verdict(facts) {
        Verdict::WholesaleOnly => {
            GeneratorOwner::VendoredVelorsWholesale
        }
        Verdict::BlockedDeleteDuplicate => {
            GeneratorOwner::LiveBedrockPipeline
        }
    }
}

/// Sole generator authority today.
const SOLE_OWNER: GeneratorOwner = owner(CURRENT_FACTS);

/// Production tripwire, called by the one generation choke
/// point (`worldgen::with_cached_gen`, through which every
/// chunk entry point and the server chunk path pass).
/// While adoption facts are blocked this is a no-op and the
/// live Bedrock pipeline is the sole generator; if the facts
/// ever flip, adoption is wholesale (delete the live
/// pipeline in the same change), so fail loudly naming the
/// first missing requirement instead of silently running
/// both generators. This is the only runtime check; the
/// decision itself stays in `verdict`/`owner` above.
pub(crate) fn assert_live_pipeline_sole_owner() {
    match verdict(CURRENT_FACTS) {
        Verdict::BlockedDeleteDuplicate => {}
        Verdict::WholesaleOnly => panic!(
            "live48 generator facts claim wholesale adoption is ready, but the live Bedrock pipeline still exists; delete it in the same change, do not run both"),
    }
}

// Compile-time pin: flipping CURRENT_FACTS to all-true without
// deleting this guard (and the duplicate live pipeline) fails
// the build, not just a test run. This does not detect wiring
// the vendored generator elsewhere; see TRIPWIRE LIMITS above.
const _: () = assert!(matches!(
    verdict(CURRENT_FACTS),
    Verdict::BlockedDeleteDuplicate
));
const _: () = assert!(matches!(
    SOLE_OWNER,
    GeneratorOwner::LiveBedrockPipeline
));
const _: () = assert!(missing_mask(CURRENT_FACTS) == 0b111_1111);
const _: () = assert!(missing_count(CURRENT_FACTS) == 7);
const _: () = assert!(matches!(
    first_missing(CURRENT_FACTS),
    Some(FlipRequirement::BundleShipped)
));


// ---------------------------------------------------------------------
// Wholesale-flip prerequisites, built 2026-12-17 (EXBY order: bring
// the incomplete parts, no trace of old local generation, piece by
// piece from Velors). These are the sole-owner pieces the header
// list 1-5 names -- bundle probe, `&'static` registry promotion,
// Java 26.3 -> Bedrock 1.21.50 mapping audit, the one
// `ProtoChunk` -> `ChunkData` adapter, and the 3x3 neighbourhood
// scheduler -- built here, in this file, from the vendored Velors
// generator (`OverworldGenerator` / `GeneratorData` / `ProtoChunk`)
// and the official bundle's GeyserMC mapping tables
// (`geyser_block_mapping.json` / `geyser_biomes.json`, fetched
// by `crate::bundle_fetch`; strict-resolved against this
// server's Bedrock registry). No local generation
// logic is restated here: terrain, biomes, carvers, features and
// structures all come from the vendored pipeline; this code only
// loads it, schedules its 3x3 neighbourhoods and translates its
// output states/biomes to Bedrock runtime ids.
//
// HONEST STATUS: built is not live. Production calls only the
// probe/promotion leg (header); nothing calls `load_wholesale`
// yet, `CURRENT_FACTS` stays all-false, and the
// live Bedrock pipeline remains sole owner until the flip change
// (a) ships/fetches a bundle + prepared resources, (b) proves
// mapping totality over the fetched registry (`load_wholesale`
// now parses the bundle's Geyser tables before the registry
// leak, builds the mapping table from them + the loaded
// bundle's biome names, and refuses a non-total audit before
// constructing the generator; the scheduler/adapter consume
// only that table; it has still not been run in production
// over the fetched 26.3 registry -- parked, no caller, and
// this lane ran no cargo), (c) reroutes every chunk entry point
// through `WholesaleScheduler` and deletes the local generation
// authorities in the same change, and (d) passes the BDS diff +
// EXBY phone test. Adapter limits, parked not fabricated:
// block-entity/entity Java NBT and structure starts are carried
// out beside `ChunkData` (which has no field for them) for the
// flip to persist; `ProtoChunk::saved_root` (unmodelled root
// keys of a saved proto) is NOT carried yet -- it is
// `pub(crate)` inside velors-world, so this cross-crate
// adapter cannot read it, and `AdaptedChunk::saved_root` is
// `None` (not carried), never a fabricated empty compound;
// fresh `generate_proto` protos construct it empty today, so
// scheduler centres lose nothing, but a restored saved proto
// would lose those keys until the integrator promotes the
// field/accessor together with the persistence caller and
// this becomes `Some(..)`; the adapter column is the overworld
// -64..320 shape `ChunkData` has today, so nether/end proto
// ranges outside it are clipped and named in `AdaptedChunk`;
// state-level strictness: the audit strict-resolves every
// mapped state (no lenient default-state fallback) and blocks
// default-filled poses, and the adapter now reads runtimes
// only from that proven table instead of re-deriving a
// per-chunk mapping that could pass a default-filled pose
// the audit refused; the exact pose is still not proven
// until run over the shipped registry.

/// Bundle files `GeneratorData::load` requires (its `read_bundle`
/// set + `block_flags.json`); decoration/structure bundles are
/// optional in the loader and stay optional here.
pub(crate) const REQUIRED_BUNDLE_FILES: [&str; 11] = [
    "block_flags.json",
    "block_tags.json",
    "biomes.json",
    "biome_tags.json",
    "conditions.json",
    "carvers.json",
    "noises.json",
    "densities.json",
    "rules.json",
    "settings.json",
    "world_presets.json",
];

/// Which required bundle files are absent or unusable under
/// `dir`, without attempting a load (same probe shape as
/// `VelorsBridge::missing_resources`). Empty = load can be
/// attempted; contents are still validated by Velors itself.
/// Unusable counts as missing, named here, because the loader's
/// serde errors do not name the file (`read_bundle` and the
/// `block_flags.json` read propagate them bare): absent, a
/// directory or other non-regular file, unreadable,
/// empty/whitespace-only (truncated
/// bundle), or the wrong top-level JSON shape -- every required
/// file is a JSON object map except `block_flags.json`, an
/// array sized against the registry, so a first significant
/// byte other than `{` / `[` respectively can never load.
/// Only that first byte is read (normal files stop there);
/// this is a probe, not a second parser.
pub(crate) fn missing_bundle_files(
    dir: &std::path::Path,
) -> Vec<&'static str> {
    REQUIRED_BUNDLE_FILES
        .iter()
        .copied()
        .filter(|name| {
            let want = if *name == "block_flags.json" {
                b'['
            } else {
                b'{'
            };
            !bundle_file_starts_with(&dir.join(name), want)
        })
        .collect()
}

/// `path` is a readable regular file whose first JSON
/// significant byte is `want`. JSON whitespace is exactly
/// space/tab/CR/LF -- a form feed or BOM before the opener is
/// a serde error in the loader, so it is unusable here too.
fn bundle_file_starts_with(path: &std::path::Path, want: u8) -> bool {
    use std::io::Read;
    // Regular-file check BEFORE opening: opening a FIFO (or
    // device) wearing a required bundle name blocks until a
    // writer appears, hanging the startup probe instead of
    // naming the entry missing. `metadata` follows symlinks,
    // so a symlink to a regular file still probes normally
    // and a symlink to a FIFO is refused unopened.
    if !matches!(std::fs::metadata(path), Ok(meta) if meta.is_file())
    {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 512];
    loop {
        match file.read(&mut buf) {
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                for &byte in &buf[..n] {
                    if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                        continue;
                    }
                    return byte == want;
                }
            }
        }
    }
}

/// The one promoted registry (fact 2's single owner). Set by
/// the first `try_leak_registry` call; never replaced, so two
/// `&'static` registries sized against different bundles can
/// never both be bound in one process.
static PROMOTED_REGISTRY: std::sync::OnceLock<
    &'static velors_world::registry::BlockRegistry,
> = std::sync::OnceLock::new();

/// Deterministic identity of a Java registry: FNV-1a over the
/// state count and, per state id in order, the block name and
/// its property pairs (a missing id mixes a distinct marker,
/// so a holed registry cannot alias a dense one), then per
/// block in sorted name order its default state id. Defaults
/// are identity too -- the generator unwraps
/// `default_state(...)`, so two registries with identical
/// states but a different default for some block behave
/// differently and must not alias here (the second
/// `try_leak_registry` call would silently return the first
/// registry, and a mapping table would bind to the wrong
/// defaults). This binds
/// fact 2 (the promoted registry), fact 3 (the mapping audit /
/// table below) and the bundle's `block_flags.json` sizing to
/// *the same* registry: an audit run over registry A carries
/// A's fingerprint and proves nothing about registry B, even
/// at equal length. Not cryptographic -- a binding check
/// against accidental substitution, not against forgery.
/// Never 0, so `0` can mean "no registry audited" in
/// `MappingAudit`.
fn registry_fingerprint(
    registry: &velors_world::registry::BlockRegistry,
) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(&(registry.len() as u64).to_le_bytes());
    for raw in 0..registry.len() {
        mix(&(raw as u64).to_le_bytes());
        match registry
            .state(velors_world::registry::BlockStateId(raw as u32))
        {
            Some(state) => {
                mix(state.name.as_bytes());
                mix(&[0xff]);
                for (key, value) in &state.properties {
                    mix(key.as_str().as_bytes());
                    mix(&[0xfe]);
                    mix(value.as_str().as_bytes());
                    mix(&[0xfd]);
                }
            }
            None => mix(&[0xfc]),
        }
    }
    // Defaults section (see doc): `block_names` iterates the
    // sorted defaults map, so this order is deterministic.
    mix(&[0xfb]);
    for name in registry.block_names() {
        mix(name.as_bytes());
        mix(&[0xff]);
        match registry.default_state(name) {
            Some(id) => mix(&u64::from(id.0).to_le_bytes()),
            None => mix(&[0xfa]),
        }
    }
    if hash == 0 { 1 } else { hash }
}

/// Refuse a registry the vendored generator cannot run on,
/// before it is leaked for the process lifetime: non-empty,
/// a default state for the air variants the generator
/// unwraps (`default_state("minecraft:air")` and friends in
/// `worldgen/`), every state id dense and round-tripping
/// through `registry.id`, and every block name's default
/// resolving back to that same name. `BlockRegistry`
/// construction already enforces most of this; re-checking
/// here is what lets promotion fail *before* the leak instead
/// of poisoning the process with a registry a retry can
/// never replace.
fn validate_registry_for_promotion(
    registry: &velors_world::registry::BlockRegistry,
) -> Result<(), String> {
    if registry.is_empty() {
        return Err("java block registry is empty".to_string());
    }
    for name in
        ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"]
    {
        if registry.default_state(name).is_none() {
            return Err(format!(
                "java block registry has no default state for                  {name}; the vendored generator unwraps it"
            ));
        }
    }
    for raw in 0..registry.len() {
        let id = velors_world::registry::BlockStateId(raw as u32);
        let Some(state) = registry.state(id) else {
            return Err(format!(
                "java block registry state id {raw} is missing"
            ));
        };
        if registry.id(state) != Some(id) {
            return Err(format!(
                "java block registry state id {raw} ({}) does                  not round-trip through registry.id",
                state.name
            ));
        }
    }
    for name in registry.block_names() {
        let resolves = registry
            .default_state(name)
            .and_then(|id| registry.state(id))
            .is_some_and(|state| state.name == name);
        if !resolves {
            return Err(format!(
                "java block registry default for {name} does                  not resolve to that block"
            ));
        }
    }
    Ok(())
}

/// The bundle-sizing half of fact 2, checkable before any
/// load is attempted: `GeneratorData::load` rejects a
/// `block_flags.json` whose length differs from the registry
/// it is bound to, but only after the registry has been
/// promoted. Naming both lengths here lets the flip probe a
/// bundle/registry pair without leaking either.
fn validate_block_flags_len(
    registry: &velors_world::registry::BlockRegistry,
    flags_len: usize,
) -> Result<(), String> {
    if flags_len == registry.len() {
        Ok(())
    } else {
        Err(format!(
            "block_flags.json has {flags_len} entries but the              java block registry has {} states; they must be              sized against each other",
            registry.len()
        ))
    }
}

/// Check the bundle's `block_flags.json` against the owned
/// registry *before* promotion: `GeneratorData::load` rejects
/// a length mismatch only after `leak_registry` has bound the
/// registry for the process lifetime, so a bundle sized
/// against another registry used to poison a corrected retry
/// (a different registry is refused by `try_leak_registry`).
/// Same element type the loader parses (`[is_air, has_fluid]`
/// pairs), so a malformed file is named here, pre-leak,
/// instead of surfacing as the loader's bare serde error
/// post-leak. This is a sizing probe, not a second loader:
/// contents are still validated by Velors itself.
fn validate_bundle_block_flags(
    bundle_dir: &std::path::Path,
    registry: &velors_world::registry::BlockRegistry,
) -> Result<(), String> {
    let path = bundle_dir.join("block_flags.json");
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!("block_flags.json in {}: {e}", bundle_dir.display())
    })?;
    let flags: Vec<(bool, bool)> =
        serde_json::from_str(&text).map_err(|e| {
            format!(
                "block_flags.json in {} is not an array of                  [is_air, has_fluid] pairs: {e}",
                bundle_dir.display()
            )
        })?;
    validate_block_flags_len(registry, flags.len())
}

/// Promote an owned Java block registry to the `&'static` the
/// vendored generator binds for its whole life. One leak per
/// process is the intended cost (the registry is immutable and
/// sized against the bundle's `block_flags.json`), enforced
/// here rather than by caller discipline. Validation runs
/// before the leak, so an unusable registry fails without
/// poisoning the process. A second call with the *same*
/// registry (equal fingerprint) is an idempotent retry and
/// returns the promoted one; a second call with a *different*
/// registry is an error naming both -- silently returning the
/// first would bind the generator to a registry sized
/// against another bundle. Loading a different registry
/// needs a process restart, by design. `pub(crate)` for
/// its one production caller, `live48::live::Live::open`.
pub(crate) fn try_leak_registry(
    registry: velors_world::registry::BlockRegistry,
) -> Result<
    &'static velors_world::registry::BlockRegistry,
    String,
> {
    validate_registry_for_promotion(&registry)?;
    let fingerprint = registry_fingerprint(&registry);
    let promoted = *PROMOTED_REGISTRY
        .get_or_init(|| Box::leak(Box::new(registry)));
    let promoted_fingerprint = registry_fingerprint(promoted);
    if promoted_fingerprint == fingerprint {
        Ok(promoted)
    } else {
        Err(format!(
            "a different java block registry is already              promoted ({} states, fingerprint              {promoted_fingerprint:#018x}); refusing to bind              this one (fingerprint {fingerprint:#018x}) --              restart the process to load another registry",
            promoted.len()
        ))
    }
}

/// `try_leak_registry` for the flip loader, which has no
/// recovery from a mismatched/invalid registry: fail loudly
/// naming it instead of generating against the wrong one.
/// Private: only parked `load_wholesale` calls it; the live
/// caller uses fallible `try_leak_registry` directly.
#[allow(dead_code)] // parked, see header
fn leak_registry(
    registry: velors_world::registry::BlockRegistry,
) -> &'static velors_world::registry::BlockRegistry {
    try_leak_registry(registry)
        .unwrap_or_else(|e| panic!("leak_registry: {e}"))
}

#[cfg(all(test, feature = "g3-tests"))]
mod section_a_tests {
    use super::*;

    fn probe_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-generator-probe-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn bundle_probe_rejects_empty_and_directory_entries() {
        let dir = probe_dir("empty");
        for name in REQUIRED_BUNDLE_FILES {
            let shape: &[u8] = if name == "block_flags.json" {
                b"[]"
            } else {
                b"{}"
            };
            std::fs::write(dir.join(name), shape).unwrap();
        }
        assert!(missing_bundle_files(&dir).is_empty());
        // Zero-length (truncated bundle) is missing, named.
        std::fs::write(dir.join("biomes.json"), b"").unwrap();
        assert_eq!(missing_bundle_files(&dir), ["biomes.json"]);
        // A directory wearing a required name is missing too.
        std::fs::remove_file(dir.join("biomes.json")).unwrap();
        std::fs::create_dir(dir.join("biomes.json")).unwrap();
        std::fs::remove_file(dir.join("rules.json")).unwrap();
        assert_eq!(
            missing_bundle_files(&dir),
            ["biomes.json", "rules.json"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn bundle_probe_refuses_fifo_without_opening_it() {
        // A FIFO wearing a required name must be named
        // missing, not opened: `File::open` on a FIFO blocks
        // until a writer appears, so probing it the old way
        // (open, then metadata) hung startup instead of
        // falling back to the local growers.
        let dir = probe_dir("fifo");
        for name in REQUIRED_BUNDLE_FILES {
            let shape: &[u8] = if name == "block_flags.json" {
                b"[]"
            } else {
                b"{}"
            };
            std::fs::write(dir.join(name), shape).unwrap();
        }
        std::fs::remove_file(dir.join("biomes.json")).unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(dir.join("biomes.json"))
            .status()
            .unwrap();
        assert!(status.success(), "mkfifo failed: {status}");
        assert_eq!(missing_bundle_files(&dir), ["biomes.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn required_bundle_files_match_loader_set() {
        // Exactly the `GeneratorData::load` required set
        // (data.rs: block_flags + ten read_bundle names),
        // unique, all `.json`; drift here silently green-lights
        // a bundle the loader then rejects unnamed.
        let mut sorted = REQUIRED_BUNDLE_FILES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), REQUIRED_BUNDLE_FILES.len());
        assert!(sorted.iter().all(|n| n.ends_with(".json")));
        assert_eq!(
            sorted,
            [
                "biome_tags.json",
                "biomes.json",
                "block_flags.json",
                "block_tags.json",
                "carvers.json",
                "conditions.json",
                "densities.json",
                "noises.json",
                "rules.json",
                "settings.json",
                "world_presets.json",
            ]
        );
    }

    #[test]
    fn bundle_probe_rejects_whitespace_and_wrong_shape() {
        let dir = probe_dir("shape");
        for name in REQUIRED_BUNDLE_FILES {
            let shape: &[u8] = if name == "block_flags.json" {
                b" [ ]"
            } else {
                b"\n {}"
            };
            std::fs::write(dir.join(name), shape).unwrap();
        }
        assert!(missing_bundle_files(&dir).is_empty());
        // Whitespace-only (truncated) and wrong top-level
        // shape can never load; both are named, not left to
        // the loader's unnamed serde error.
        std::fs::write(dir.join("biomes.json"), b"  \n\t").unwrap();
        std::fs::write(dir.join("rules.json"), b"[]").unwrap();
        std::fs::write(dir.join("block_flags.json"), b"{}").unwrap();
        assert_eq!(
            missing_bundle_files(&dir),
            ["block_flags.json", "biomes.json", "rules.json"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mapping_audit_totality_is_never_vacuous() {
        // An audit that audited nothing proves nothing about
        // fact 3, however empty its unmapped sets are.
        assert!(!MappingAudit::default().is_total());
        let complete = MappingAudit {
            states: 2,
            registry_states: 2,
            biomes: 1,
            geyser_entries: 2,
            registry_fingerprint: 1,
            ..Default::default()
        };
        assert!(complete.is_total());
        for broken in [
            MappingAudit { states: 1, ..complete.clone() },
            // A Geyser table sized against another registry
            // (short or long) is not totality over this one.
            MappingAudit { geyser_entries: 1, ..complete.clone() },
            MappingAudit { geyser_entries: 3, ..complete.clone() },
            MappingAudit { biomes: 0, ..complete.clone() },
            MappingAudit {
                missing_state_ids: 1,
                ..complete.clone()
            },
            // An audit bound to no registry, and one whose
            // mapped states default-fill Bedrock keys (pose
            // not proven), are not totality either.
            MappingAudit {
                registry_fingerprint: 0,
                ..complete.clone()
            },
            MappingAudit {
                default_filled_states: [(
                    "minecraft:torch".to_string(),
                    "missing torch_facing_direction".to_string(),
                )]
                .into_iter()
                .collect(),
                ..complete.clone()
            },
            MappingAudit {
                unresolved_states: [(
                    "minecraft:stone".to_string(),
                    "example".to_string(),
                )]
                .into_iter()
                .collect(),
                ..complete
            },
        ] {
            assert!(!broken.is_total(), "{broken:?}");
        }
    }

    #[test]
    fn audit_mapping_counts_every_state_and_biome() {
        use velors_core::nbt::Tag;
        let state = |id: &str| {
            Tag::compound([("id", Tag::String(id.into()))])
        };
        let registry =
            velors_world::registry::BlockRegistry::from_nbt(
                &Tag::compound([
                    (
                        "DataVersion",
                        Tag::Int(velors_world::DATA_VERSION),
                    ),
                    (
                        "states",
                        Tag::List(vec![
                            state("minecraft:air"),
                            state("minecraft:stone"),
                        ]),
                    ),
                    (
                        "defaults",
                        Tag::compound([
                            ("minecraft:air", Tag::Int(0)),
                            ("minecraft:stone", Tag::Int(1)),
                        ]),
                    ),
                ]),
            )
            .unwrap();
        let biomes: Vec<std::sync::Arc<str>> = [
            "minecraft:plains",
            "minecraft:plains",
            "minecraft:not_a_biome_xyz",
        ]
        .iter()
        .map(|name| std::sync::Arc::from(*name))
        .collect();
        let geyser = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let audit = audit_mapping(&registry, &biomes, &geyser);
        assert_eq!(audit.geyser_entries, 2);
        assert_eq!(audit.states, 2);
        assert_eq!(audit.registry_states, 2);
        assert_eq!(
            audit.registry_fingerprint,
            registry_fingerprint(&registry)
        );
        assert_ne!(audit.registry_fingerprint, 0);
        assert!(audit.default_filled_states.is_empty(), "{audit:?}");
        assert_eq!(audit.missing_state_ids, 0);
        // Duplicate biome names are audited (and counted) once.
        assert_eq!(audit.biomes, 2);
        assert!(audit.unmapped_blocks.is_empty(), "{audit:?}");
        assert!(audit.unresolved_states.is_empty(), "{audit:?}");
        assert_eq!(
            audit.unmapped_biomes,
            ["minecraft:not_a_biome_xyz".to_string()]
                .into_iter()
                .collect()
        );
        assert!(!audit.is_total());
        // No biomes audited: not total even with clean blocks.
        assert!(!audit_mapping(&registry, &[], &geyser).is_total());
    }

    fn tiny_registry(
        names: &[&str],
    ) -> velors_world::registry::BlockRegistry {
        use velors_core::nbt::Tag;
        velors_world::registry::BlockRegistry::from_nbt(
            &Tag::compound([
                (
                    "DataVersion",
                    Tag::Int(velors_world::DATA_VERSION),
                ),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| {
                                Tag::compound([(
                                    "id",
                                    Tag::String((*name).into()),
                                )])
                            })
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names.iter().enumerate().map(|(i, name)| {
                            (*name, Tag::Int(i as i32))
                        }),
                    ),
                ),
            ]),
        )
        .unwrap()
    }

    #[test]
    fn registry_fingerprint_binds_identity_and_order() {
        let a = tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let b = tiny_registry(&["minecraft:air", "minecraft:stone"]);
        assert_eq!(registry_fingerprint(&a), registry_fingerprint(&b));
        assert_ne!(registry_fingerprint(&a), 0);
        // Same blocks, swapped ids: a different registry for
        // every state-id consumer (block_flags, proto chunks).
        let swapped =
            tiny_registry(&["minecraft:stone", "minecraft:air"]);
        assert_ne!(
            registry_fingerprint(&a),
            registry_fingerprint(&swapped)
        );
        let longer = tiny_registry(&[
            "minecraft:air",
            "minecraft:stone",
            "minecraft:dirt",
        ]);
        assert_ne!(
            registry_fingerprint(&a),
            registry_fingerprint(&longer)
        );
    }

    #[test]
    fn registry_fingerprint_binds_block_defaults() {
        // Identical states in identical order, only the stone
        // default differs (level=0 vs level=1). The generator
        // unwraps `default_state`, so these are different
        // registries: equal fingerprints would let a second
        // `try_leak_registry` silently return the first
        // registry and bind a mapping table to wrong defaults.
        use velors_core::nbt::Tag;
        fn registry_with_stone_default(
            stone_default: i32,
        ) -> velors_world::registry::BlockRegistry {
            let stone = |level: &str| {
                Tag::compound([
                    ("id", Tag::String("minecraft:stone".into())),
                    (
                        "properties",
                        Tag::compound([(
                            "level",
                            Tag::String(level.into()),
                        )]),
                    ),
                ])
            };
            velors_world::registry::BlockRegistry::from_nbt(
                &Tag::compound([
                    (
                        "DataVersion",
                        Tag::Int(velors_world::DATA_VERSION),
                    ),
                    (
                        "states",
                        Tag::List(vec![
                            Tag::compound([(
                                "id",
                                Tag::String(
                                    "minecraft:air".into(),
                                ),
                            )]),
                            stone("0"),
                            stone("1"),
                        ]),
                    ),
                    (
                        "defaults",
                        Tag::compound([
                            ("minecraft:air", Tag::Int(0)),
                            (
                                "minecraft:stone",
                                Tag::Int(stone_default),
                            ),
                        ]),
                    ),
                ]),
            )
            .unwrap()
        }
        let level0 = registry_with_stone_default(1);
        let level0_again = registry_with_stone_default(1);
        let level1 = registry_with_stone_default(2);
        assert_eq!(level0.len(), level1.len());
        assert_ne!(
            level0.default_state("minecraft:stone"),
            level1.default_state("minecraft:stone")
        );
        assert_eq!(
            registry_fingerprint(&level0),
            registry_fingerprint(&level0_again)
        );
        assert_ne!(
            registry_fingerprint(&level0),
            registry_fingerprint(&level1)
        );
    }

    #[test]
    fn promotion_validation_refuses_unusable_registries() {
        let usable = tiny_registry(&[
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:stone",
        ]);
        assert!(validate_registry_for_promotion(&usable).is_ok());
        assert!(validate_block_flags_len(&usable, 4).is_ok());
        let err = validate_block_flags_len(&usable, 3).unwrap_err();
        assert!(err.contains('3') && err.contains('4'), "{err}");
        // No air default: the generator unwraps it, so this
        // must fail before the leak, naming the block.
        let no_air = tiny_registry(&["minecraft:stone"]);
        let err =
            validate_registry_for_promotion(&no_air).unwrap_err();
        assert!(err.contains("minecraft:air"), "{err}");
    }

    #[test]
    fn bundle_block_flags_checked_before_promotion() {
        // The pre-leak probe: matching length passes, a bundle
        // sized against another registry and a malformed file
        // both fail naming block_flags.json -- before any
        // registry is promoted, so a corrected retry is not
        // poisoned by the process-lifetime leak.
        let registry = tiny_registry(&[
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:stone",
        ]);
        let dir = probe_dir("flags");
        std::fs::write(
            dir.join("block_flags.json"),
            "[[true,false],[true,false],[true,false],[false,false]]",
        )
        .unwrap();
        assert!(validate_bundle_block_flags(&dir, &registry).is_ok());
        std::fs::write(
            dir.join("block_flags.json"),
            "[[true,false]]",
        )
        .unwrap();
        let err =
            validate_bundle_block_flags(&dir, &registry).unwrap_err();
        assert!(err.contains("block_flags.json"), "{err}");
        assert!(err.contains('1') && err.contains('4'), "{err}");
        std::fs::write(dir.join("block_flags.json"), "[1,2]").unwrap();
        let err =
            validate_bundle_block_flags(&dir, &registry).unwrap_err();
        assert!(err.contains("block_flags.json"), "{err}");
        std::fs::remove_file(dir.join("block_flags.json")).unwrap();
        assert!(validate_bundle_block_flags(&dir, &registry).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mapping_table_is_strict_total_and_bound() {
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let plains: Vec<std::sync::Arc<str>> =
            vec![std::sync::Arc::from("minecraft:plains")];
        let geyser = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let table =
            build_mapping_table(&registry, &plains, &geyser)
                .unwrap();
        assert_eq!(table.len(), 2);
        assert!(!table.is_empty());
        assert_eq!(
            table.registry_fingerprint,
            registry_fingerprint(&registry)
        );
        use velors_world::registry::BlockStateId;
        assert!(table.runtime_for(BlockStateId(0)).is_some());
        assert!(table.runtime_for(BlockStateId(1)).is_some());
        assert_ne!(
            table.runtime_for(BlockStateId(0)),
            table.runtime_for(BlockStateId(1))
        );
        // Out-of-registry ids and unaudited biomes are None,
        // never a substituted runtime/id.
        assert_eq!(table.runtime_for(BlockStateId(2)), None);
        assert!(table.biome_id("minecraft:plains").is_some());
        assert_eq!(table.biome_id("minecraft:not_a_biome_xyz"), None);
        // A non-total audit yields no table at all.
        let bad: Vec<std::sync::Arc<str>> =
            vec![std::sync::Arc::from("minecraft:not_a_biome_xyz")];
        let audit = build_mapping_table(&registry, &bad, &geyser)
            .err()
            .expect("non-total audit must refuse a table");
        assert!(!audit.is_total());
        assert_eq!(
            audit.registry_fingerprint,
            registry_fingerprint(&registry)
        );
    }

    #[test]
    fn missing_state_keys_names_default_fill() {
        // Bedrock torch carries torch_facing_direction; a
        // view without it would default-fill that key.
        let missing = missing_bedrock_state_keys(
            &crate::block_tick::BlockView::new("minecraft:torch"),
        )
        .unwrap();
        assert!(
            missing.iter().any(|k| k == "torch_facing_direction"),
            "{missing:?}"
        );
        assert_eq!(
            missing_bedrock_state_keys(
                &crate::block_tick::BlockView::new("minecraft:stone")
            ),
            Some(Vec::new())
        );
        assert_eq!(
            missing_bedrock_state_keys(
                &crate::block_tick::BlockView::new(
                    "minecraft:not_a_block_xyz"
                )
            ),
            None
        );
    }

    #[test]
    fn strict_runtime_refuses_lenient_fallbacks() {
        // The adapter's lenient lookup would default-state
        // both of these; the audit's strict one must refuse.
        assert!(strict_bedrock_runtime(
            &crate::block_tick::BlockView::new("minecraft:stone")
        )
        .is_some());
        let mut bogus =
            crate::block_tick::BlockView::new("minecraft:stone");
        bogus.states.push((
            "not_a_state".to_string(),
            crate::block_tick::StateVal::Int(1),
        ));
        assert_eq!(strict_bedrock_runtime(&bogus), None);
        // A duplicated state key is ambiguous (the lenient
        // lookup is last-one-wins); strict refuses it.
        let mut dup =
            crate::block_tick::BlockView::new("minecraft:torch");
        for value in ["top", "north"] {
            dup.states.push((
                "torch_facing_direction".to_string(),
                crate::block_tick::StateVal::Str(value.to_string()),
            ));
        }
        assert_eq!(strict_bedrock_runtime(&dup), None);
        assert_eq!(
            strict_bedrock_runtime(
                &crate::block_tick::BlockView::new(
                    "minecraft:not_a_block_xyz"
                )
            ),
            None
        );
    }
}


/// GeyserMC mapping files in the official bundle (fetched
/// fetch-at-install by `crate::bundle_fetch` from the pinned
/// GeyserMC/mappings revision, MIT; converted there, consumed
/// only here). `geyser_block_mapping.json` is one entry per
/// Java block state id, in registry order; `geyser_biomes.json`
/// maps Java biome names to Bedrock ids. These two files are
/// the Java -> Bedrock translation authority for the wholesale
/// flip (fact 3): this module no longer derives the mapping
/// from the local `java_to_bedrock` / biome tables, so the
/// audit below proves the shipped official mapping, not a
/// local restatement of it. Measured on the on-disk bundle
/// 2026-12-18 (python, not a cargo run): 35723 block entries,
/// exactly the `block_flags.json` / registry state count, and
/// 67 biome entries covering every bundle biome name. That
/// sizing is re-checked against the actual registry at load
/// (`validate_geyser_mapping_len` + the audit census); the
/// numbers above prove nothing about a future bundle.
const GEYSER_BLOCK_MAPPING_FILE: &str = "geyser_block_mapping.json";
const GEYSER_BIOMES_FILE: &str = "geyser_biomes.json";

/// One Geyser block entry: the Bedrock identifier when it
/// differs from the Java block name (absent = same identifier;
/// measured on the shipped table: a present identifier never
/// equals the Java short name), plus the Bedrock state pose.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
struct GeyserBlockEntry {
    bedrock_identifier: Option<String>,
    state: Vec<(String, crate::block_tick::StateVal)>,
}

#[allow(dead_code)] // parked, see header
impl GeyserBlockEntry {
    /// This entry as the Bedrock view the strict audit
    /// resolves: identifier prefixed to `minecraft:` when
    /// bare (Geyser ships bare names), Java name kept when
    /// the entry carries no identifier.
    fn view(&self, java_name: &str) -> crate::block_tick::BlockView {
        let name = match &self.bedrock_identifier {
            Some(id) if id.contains(':') => id.clone(),
            Some(id) => format!("minecraft:{id}"),
            None => java_name.to_string(),
        };
        crate::block_tick::BlockView {
            name,
            states: self.state.clone(),
        }
    }
}

/// How a Geyser view reached a Bedrock 1.21.50 pose: strict
/// as shipped, key-translated (newer Bedrock state keys the
/// 1.21.50 registry lacks, converted/dropped with the client
/// recomputing them), or substituted (post-1.21.50 block shown
/// as the documented closest 1.21.50 block). Recorded in the
/// audit census so totality never hides the lossy legs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewProvenance {
    Strict,
    Translated,
    Substituted,
}

/// Name-level substitutes for post-1.21.50 blocks, shared with
/// the Bedrock downgrade table (shape+colour preserving, picks
/// follow GeyserMC WildernessBoundConverter, MIT). One table,
/// two consumers: creative menu (packets.rs) and this audit.
const SUBSTITUTE_NAMES_TSV: &str = include_str!(
    "../../tools/bedrock-sidecar/substitutes/block-substitutes-1.26.70-to-1.21.50-names.tsv");

fn substitute_name(java_name: &str) -> Option<&'static str> {
    use std::sync::OnceLock;
    static TABLE: OnceLock<
        std::collections::HashMap<&'static str, &'static str>,
    > = OnceLock::new();
    TABLE
        .get_or_init(|| {
            SUBSTITUTE_NAMES_TSV
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split_once('\t'))
                .filter(|(a, _)| *a != "new_block")
                .collect()
        })
        .get(java_name)
        .copied()
}

/// State keys newer Bedrock carries that 1.21.50 lacks and the
/// 1.21.50 client recomputes from neighbours/pose, so dropping
/// them loses nothing on the wire: stair `corner` (shape from
/// adjacent stairs), fence/pane/chorus/fire/tripwire
/// `connection_*`, redstone wire connection sides, repeater
/// `locked` (recomputed from side diodes), scaffolding
/// `bottom` (from the block below), lightning-rod
/// `powered_bit` (no 1.21.50 state; strike pose only).
const CLIENT_RECOMPUTED_KEYS: &[&str] = &[
    "minecraft:corner",
    "minecraft:connection_east",
    "minecraft:connection_north",
    "minecraft:connection_south",
    "minecraft:connection_west",
    "minecraft:connection_up",
    "minecraft:connection_down",
    "redstone_east",
    "redstone_north",
    "redstone_south",
    "redstone_west",
    "locked",
    "bottom",
    "powered_bit",
];

/// Translate one Geyser view to a Bedrock 1.21.50 pose.
/// Returns `None` only when no documented route exists (the
/// audit then counts it unmapped/unresolved, never silently
/// substituted). `cardinal_direction` becomes the numeric
/// `direction` (0 south, 1 west, 2 north, 3 east; doors carry
/// it rotated 90 degrees clockwise from Java facing in newer
/// Bedrock, fence gates direct -- measured over the shipped
/// table 2026-12-19), `creaking_heart_state` becomes `active`
/// (awake only), client-recomputed keys drop, and a block the
/// 1.21.50 registry lacks takes its documented substitute with
/// the pose derived from the Java properties (facing/half/
/// axis/open/hinge/rotation) and any remaining key filled
/// from the substitute's default state, counted by the audit.
fn translate_geyser_view(
    java_state: &velors_world::chunk::BlockState,
    entry: &GeyserBlockEntry,
) -> Option<(crate::block_tick::BlockView, ViewProvenance, bool)> {
    use crate::block_tick::{BlockView, StateVal};
    let registry = crate::registry::registry();
    let raw = entry.view(&java_state.name);
    let (name, substituted) = if registry.block(&raw.name).is_some() {
        (raw.name.clone(), false)
    } else {
        (substitute_name(&java_state.name)?.to_string(), true)
    };
    let def = registry.block(&name)?;
    let has = |k: &str| def.state_keys.iter().any(|x| x == k);
    let mut provenance = if substituted {
        ViewProvenance::Substituted
    } else {
        ViewProvenance::Strict
    };
    let mut states: Vec<(String, StateVal)> = Vec::new();
    let mut push = |states: &mut Vec<(String, StateVal)>,
                    key: &str,
                    value: StateVal| {
        if let Some(slot) =
            states.iter_mut().find(|(k, _)| k == key)
        {
            slot.1 = value;
        } else {
            states.push((key.to_string(), value));
        }
    };
    for (key, value) in &raw.states {
        if let Some(nk) = normalized_state_key(def, key) {
            push(&mut states, &nk, value.clone());
            continue;
        }
        if CLIENT_RECOMPUTED_KEYS.contains(&key.as_str()) {
            if !substituted {
                provenance = ViewProvenance::Translated;
            }
            continue;
        }
        match key.as_str() {
            "minecraft:cardinal_direction" => {
                let StateVal::Str(card) = value else {
                    return None;
                };
                if has("direction") {
                    let facing =
                        if java_state.name.ends_with("_door") {
                            match card.as_str() {
                                "east" => "north",
                                "north" => "west",
                                "west" => "south",
                                "south" => "east",
                                _ => return None,
                            }
                        } else {
                            card.as_str()
                        };
                    let d = match facing {
                        "south" => 0,
                        "west" => 1,
                        "north" => 2,
                        "east" => 3,
                        _ => return None,
                    };
                    push(&mut states, "direction", StateVal::Int(d));
                    if !substituted {
                        provenance = ViewProvenance::Translated;
                    }
                } else if substituted {
                    // Substitute has no direction pose (shelf ->
                    // slab): documented pose loss, counted as
                    // substituted, never silent.
                    continue;
                } else {
                    return None;
                }
            }
            "creaking_heart_state" if has("active") => {
                let awake = matches!(
                    value,
                    StateVal::Str(s) if s == "awake"
                );
                push(
                    &mut states,
                    "active",
                    StateVal::Int(awake as i64),
                );
                if !substituted {
                    provenance = ViewProvenance::Translated;
                }
            }
            _ if substituted => {
                // Pose key of the newer block with no substitute
                // equivalent (powered_shelf_type, ...): dropped
                // under the documented substitution.
                continue;
            }
            _ => return None,
        }
    }
    if substituted {
        let props = &java_state.properties;
        let get = |k: &str| props.get(k).map(String::as_str);
        let missing = |states: &Vec<(String, StateVal)>, k: &str| {
            has(k) && !states.iter().any(|(seen, _)| seen == k)
        };
        if missing(&states, "weirdo_direction") {
            if let Some(d) = match get("facing") {
                Some("east") => Some(0),
                Some("west") => Some(1),
                Some("south") => Some(2),
                Some("north") => Some(3),
                _ => None,
            } {
                push(
                    &mut states,
                    "weirdo_direction",
                    StateVal::Int(d),
                );
            }
        }
        if missing(&states, "upside_down_bit") {
            if let Some(half) = get("half") {
                push(
                    &mut states,
                    "upside_down_bit",
                    StateVal::Int((half == "top") as i64),
                );
            }
        }
        if missing(&states, "minecraft:vertical_half") {
            // Shelf has no half; a slab substitute sits bottom.
            let half = get("half").unwrap_or("bottom");
            push(
                &mut states,
                "minecraft:vertical_half",
                StateVal::Str(half.to_string()),
            );
        }
        if missing(&states, "direction") {
            if let Some(d) = match get("facing") {
                Some("south") => Some(0),
                Some("west") => Some(1),
                Some("north") => Some(2),
                Some("east") => Some(3),
                _ => None,
            } {
                push(&mut states, "direction", StateVal::Int(d));
            }
        }
        if missing(&states, "minecraft:cardinal_direction") {
            if let Some(f) = get("facing") {
                push(
                    &mut states,
                    "minecraft:cardinal_direction",
                    StateVal::Str(f.to_string()),
                );
            }
        }
        if missing(&states, "facing_direction") {
            if let Some(d) = match get("facing") {
                Some("down") => Some(0),
                Some("up") => Some(1),
                Some("north") => Some(2),
                Some("south") => Some(3),
                Some("west") => Some(4),
                Some("east") => Some(5),
                _ => None,
            } {
                push(
                    &mut states,
                    "facing_direction",
                    StateVal::Int(d),
                );
            }
        }
        if missing(&states, "pillar_axis") {
            if let Some(axis) = get("axis") {
                push(
                    &mut states,
                    "pillar_axis",
                    StateVal::Str(axis.to_string()),
                );
            }
        }
        if missing(&states, "open_bit") {
            if let Some(open) = get("open") {
                push(
                    &mut states,
                    "open_bit",
                    StateVal::Int((open == "true") as i64),
                );
            }
        }
        if missing(&states, "upper_block_bit") {
            if let Some(half) = get("half") {
                push(
                    &mut states,
                    "upper_block_bit",
                    StateVal::Int((half == "upper") as i64),
                );
            }
        }
        if missing(&states, "door_hinge_bit") {
            if let Some(hinge) = get("hinge") {
                push(
                    &mut states,
                    "door_hinge_bit",
                    StateVal::Int((hinge == "right") as i64),
                );
            }
        }
        if missing(&states, "ground_sign_direction") {
            if let Some(rot) =
                get("rotation").and_then(|r| r.parse::<i64>().ok())
            {
                push(
                    &mut states,
                    "ground_sign_direction",
                    StateVal::Int(rot),
                );
            }
        }
        if missing(&states, "hanging") {
            if let Some(h) = get("hanging") {
                push(
                    &mut states,
                    "hanging",
                    StateVal::Int((h == "true") as i64),
                );
            }
        }
        if missing(&states, "attached_bit") {
            if let Some(a) = get("attached") {
                push(
                    &mut states,
                    "attached_bit",
                    StateVal::Int((a == "true") as i64),
                );
            }
        }
    }
    // Explicit default fill for any key still missing, so the
    // pose is complete and the audit can count it instead of
    // the wire silently defaulting it.
    let mut default_filled = false;
    for (key, value) in def.default_states() {
        if !states.iter().any(|(seen, _)| *seen == key) {
            default_filled = true;
            push(
                &mut states,
                &key,
                match value {
                    crate::registry::StateValue::Int(i) => {
                        StateVal::Int(i)
                    }
                    crate::registry::StateValue::Str(s) => {
                        StateVal::Str(s)
                    }
                },
            );
        }
    }
    Some((
        BlockView { name, states },
        provenance,
        default_filled,
    ))
}

/// The parsed Geyser tables, sized/bound by the audit census
/// (`MappingAudit::geyser_entries`) and the registry
/// fingerprint, never trusted by shape alone.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
struct GeyserMapping {
    blocks: Vec<GeyserBlockEntry>,
    biomes: std::collections::BTreeMap<String, i32>,
}

#[allow(dead_code)] // parked, see header
impl GeyserMapping {
    /// Bedrock biome id for a bundle biome name, exact or
    /// with the one `minecraft:` prefix added (bundle names
    /// are prefixed; a bare spelling folds onto the same id
    /// and the audit records the fold). No other
    /// normalization, no substituted id.
    fn biome_id(&self, name: &str) -> Option<i32> {
        self.biomes.get(name).copied().or_else(|| {
            if name.contains(':') {
                None
            } else {
                self.biomes
                    .get(&format!("minecraft:{name}"))
                    .copied()
            }
        })
    }
}

/// Parse both Geyser files strictly: exact shapes the pinned
/// conversion writes, unknown keys / wrong value types named
/// instead of silently dropped (a dropped key would re-pose
/// states the audit then proved against the wrong mapping).
#[allow(dead_code)] // parked, see header
fn parse_geyser_mapping(
    blocks_json: &str,
    biomes_json: &str,
) -> Result<GeyserMapping, String> {
    use crate::block_tick::StateVal;
    let raw_blocks: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_str(blocks_json).map_err(|e| {
            format!("{GEYSER_BLOCK_MAPPING_FILE}: {e}")
        })?;
    let mut blocks = Vec::with_capacity(raw_blocks.len());
    for (raw, entry) in raw_blocks.into_iter().enumerate() {
        let mut parsed = GeyserBlockEntry::default();
        for (key, value) in entry {
            match key.as_str() {
                "bedrock_identifier" => {
                    let id = value.as_str().filter(|id| {
                        !id.is_empty()
                            && match id.strip_prefix("minecraft:") {
                                Some(rest) => {
                                    !rest.is_empty()
                                        && !rest.contains(':')
                                }
                                None => !id.contains(':'),
                            }
                    });
                    let Some(id) = id else {
                        return Err(format!(
                            "{GEYSER_BLOCK_MAPPING_FILE} entry {raw}: bedrock_identifier {value} is not a bare or minecraft: name"
                        ));
                    };
                    parsed.bedrock_identifier =
                        Some(id.to_string());
                }
                "state" => {
                    let state = value.as_object().ok_or_else(|| {
                        format!(
                            "{GEYSER_BLOCK_MAPPING_FILE} entry {raw}: state is not an object"
                        )
                    })?;
                    for (state_key, state_value) in state {
                        let value = match state_value {
                            serde_json::Value::Bool(b) => {
                                StateVal::Bool(*b)
                            }
                            serde_json::Value::Number(n) => {
                                n.as_i64()
                                    .map(StateVal::Int)
                                    .ok_or_else(|| {
                                        format!(
                                            "{GEYSER_BLOCK_MAPPING_FILE} entry {raw}: state {state_key}={n} is not an integer"
                                        )
                                    })?
                            }
                            serde_json::Value::String(v) => {
                                StateVal::Str(v.clone())
                            }
                            other => {
                                return Err(format!(
                                    "{GEYSER_BLOCK_MAPPING_FILE} entry {raw}: state {state_key}={other} is not int/string/bool"
                                ));
                            }
                        };
                        parsed
                            .state
                            .push((state_key.clone(), value));
                    }
                }
                other => {
                    return Err(format!(
                        "{GEYSER_BLOCK_MAPPING_FILE} entry {raw}: unknown key {other}"
                    ));
                }
            }
        }
        blocks.push(parsed);
    }
    let raw_biomes: std::collections::BTreeMap<
        String,
        serde_json::Map<String, serde_json::Value>,
    > = serde_json::from_str(biomes_json)
        .map_err(|e| format!("{GEYSER_BIOMES_FILE}: {e}"))?;
    let mut biomes = std::collections::BTreeMap::new();
    for (name, entry) in raw_biomes {
        for key in entry.keys() {
            if key != "bedrock_id" {
                return Err(format!(
                    "{GEYSER_BIOMES_FILE} {name}: unknown key {key}"
                ));
            }
        }
        let id = entry
            .get("bedrock_id")
            .and_then(serde_json::Value::as_i64)
            .filter(|id| *id >= 0 && *id <= i64::from(i32::MAX))
            .ok_or_else(|| {
                format!(
                    "{GEYSER_BIOMES_FILE} {name}: bedrock_id is not a non-negative integer"
                )
            })?;
        biomes.insert(name, id as i32);
    }
    Ok(GeyserMapping { blocks, biomes })
}

/// Load the Geyser tables from the bundle directory, naming
/// the absent/malformed file. Called by `load_wholesale`
/// before the registry leak, so a bundle without its official
/// mappings fails while a corrected retry can still promote.
#[allow(dead_code)] // parked, see header
fn load_geyser_mapping(
    bundle_dir: &std::path::Path,
) -> Result<GeyserMapping, String> {
    let read = |name: &str| {
        std::fs::read_to_string(bundle_dir.join(name)).map_err(
            |e| {
                format!(
                    "{name} in {}: {e}",
                    bundle_dir.display()
                )
            },
        )
    };
    parse_geyser_mapping(
        &read(GEYSER_BLOCK_MAPPING_FILE)?,
        &read(GEYSER_BIOMES_FILE)?,
    )
}

/// The Geyser sizing half of fact 3, checkable before any
/// load: one block entry per registry state (the table is
/// indexed by Java state id, so any other length was sized
/// against another registry) and a non-empty biome table.
#[allow(dead_code)] // parked, see header
fn validate_geyser_mapping_len(
    mapping: &GeyserMapping,
    registry: &velors_world::registry::BlockRegistry,
) -> Result<(), String> {
    if mapping.blocks.len() != registry.len() {
        return Err(format!(
            "{GEYSER_BLOCK_MAPPING_FILE} has {} entries but the java block registry has {} states; they must be sized against each other",
            mapping.blocks.len(),
            registry.len()
        ));
    }
    if mapping.biomes.is_empty() {
        return Err(format!(
            "{GEYSER_BIOMES_FILE} maps no biomes; refusing wholesale load"
        ));
    }
    Ok(())
}

/// Test fixture in the shipped Geyser shape: `Some(id)` =
/// renamed Bedrock identifier, `None` = same identifier, no
/// state pose; biome ids as given.
#[cfg(test)]
#[allow(dead_code)] // only the g3-tests modules call it
fn geyser_fixture(
    blocks: Vec<Option<&str>>,
    biomes: &[(&str, i32)],
) -> GeyserMapping {
    GeyserMapping {
        blocks: blocks
            .into_iter()
            .map(|id| GeyserBlockEntry {
                bedrock_identifier: id.map(str::to_string),
                state: Vec::new(),
            })
            .collect(),
        biomes: biomes
            .iter()
            .map(|(name, id)| (name.to_string(), *id))
            .collect(),
    }
}

/// Mapping totality audit over a loaded Java registry + bundle
/// biome names: every Java state must land on a Bedrock block
/// the 1.21.50 registry knows *and* strict-resolve to a real
/// Bedrock state, every bundle biome on a Bedrock biome id.
/// This is the check fact 3 (`content_pinned_to_target`)
/// needs; it proves nothing until run over the shipped bundle,
/// and `is_total` refuses vacuous/partial audits (empty
/// registry, no biomes, skipped state ids) so an audit that
/// audited nothing can never be read as totality.
///
/// Fields are private with read-only accessors: outside this
/// module an audit can be inspected but not fabricated or
/// edited into totality (clearing a failure set, rebinding
/// the fingerprint). The failure sets/maps below stay
/// block-bounded for reports; the `*_state_count` census
/// counts states, so flip progress is measurable (one broken
/// block can hide thousands of broken states, and vice
/// versa). Folding -- several Java states/biome names landing
/// on one Bedrock runtime/id, e.g. `cave_air`/`void_air` ->
/// `air` -- is recorded (`folded_*`), not blocked: some
/// folding is the correct Bedrock equivalence, and this
/// audit does not prove any particular fold safe; the flip
/// must review the census instead of folding silently.
#[derive(Debug, Default, Clone)]
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
struct MappingAudit {
    /// Java states actually audited.
    states: usize,
    /// States the registry claims (`registry.len()`); totality
    /// requires `states == registry_states > 0`.
    registry_states: usize,
    /// State ids in `0..registry.len()` with no state behind
    /// them -- skipped ids are a hole in the proof, not air.
    missing_state_ids: usize,
    /// Distinct biome names actually audited.
    biomes: usize,
    /// Geyser block entries the audit ran against; totality
    /// requires exactly one per registry state, so a table
    /// sized against another registry (short or long) can
    /// never read as total over this one.
    geyser_entries: usize,
    /// `registry_fingerprint` of the registry audited; 0 =
    /// bound to no registry, never total.
    registry_fingerprint: u64,
    /// States that strict-resolved to a Bedrock runtime
    /// (including default-filled ones). Invariant of a real
    /// audit: `mapped_states + unmapped_state_count +
    /// unresolved_state_count == states` and
    /// `states + missing_state_ids == registry_states`.
    mapped_states: usize,
    /// States whose mapped Bedrock block is unknown
    /// (`unmapped_blocks` is the block-bounded view).
    unmapped_state_count: usize,
    /// States whose mapped view did not strict-resolve
    /// (`unresolved_states` is the block-bounded view).
    unresolved_state_count: usize,
    /// Mapped states omitting Bedrock state keys
    /// (`default_filled_states` is the block-bounded view).
    default_filled_state_count: usize,
    /// Mapped states that needed newer-key translation
    /// (`translate_geyser_view`); recorded, not blocked --
    /// the lossy legs stay visible in the census.
    translated_state_count: usize,
    /// Mapped states shown as a documented substitute block
    /// (`substituted_blocks` is the block-bounded view).
    substituted_state_count: usize,
    /// Substituted states whose pose needed explicit default
    /// fill for keys neither Geyser nor the Java properties
    /// carry; recorded, not blocked.
    substituted_default_filled_state_count: usize,
    /// Distinct Bedrock runtimes among `mapped_states`.
    distinct_runtimes: usize,
    /// Mapped states beyond the first per runtime
    /// (`mapped_states - distinct_runtimes`); recorded, not
    /// blocked -- see the struct doc.
    folded_states: usize,
    /// Distinct Bedrock ids among the mapped biome names.
    distinct_biome_ids: usize,
    /// Mapped biome names beyond the first per Bedrock id
    /// (aliases / bare-vs-prefixed spellings); recorded, not
    /// blocked -- see the struct doc.
    folded_biomes: usize,
    /// Java blocks whose mapped Bedrock view omits Bedrock
    /// state keys, so the wire pose would default-fill them
    /// (one example missing-key list per block). The exact
    /// pose is not proven for these, so they block totality
    /// until the mapping emits the keys or the flip records
    /// an explicit decision for them.
    default_filled_states:
        std::collections::BTreeMap<String, String>,
    /// Java blocks with no Bedrock 1.21.50 block at all.
    unmapped_blocks: std::collections::BTreeSet<String>,
    /// Java blocks whose mapped Bedrock state does not
    /// strict-resolve (the lenient adapter lookup would
    /// silently substitute the default state), one example
    /// mapped view per block so the set stays block-bounded.
    unresolved_states:
        std::collections::BTreeMap<String, String>,
    /// Java blocks mapped through a documented substitute.
    substituted_blocks: std::collections::BTreeSet<String>,
    unmapped_biomes: std::collections::BTreeSet<String>,
}

#[allow(dead_code)] // parked, see header
impl MappingAudit {
    fn is_total(&self) -> bool {
        self.registry_states > 0
            && self.geyser_entries == self.registry_states
            && self.states == self.registry_states
            && self.missing_state_ids == 0
            && self.biomes > 0
            && self.registry_fingerprint != 0
            && self.unmapped_blocks.is_empty()
            && self.unresolved_states.is_empty()
            && self.default_filled_states.is_empty()
            && self.unmapped_biomes.is_empty()
            // Census counts gate too, so a block-bounded set
            // can never read emptier than the states behind it.
            && self.unmapped_state_count == 0
            && self.unresolved_state_count == 0
            && self.default_filled_state_count == 0
    }

    fn states(&self) -> usize { self.states }
    fn registry_states(&self) -> usize {
        self.registry_states
    }
    fn missing_state_ids(&self) -> usize {
        self.missing_state_ids
    }
    fn biomes(&self) -> usize { self.biomes }
    fn geyser_entries(&self) -> usize { self.geyser_entries }
    fn registry_fingerprint(&self) -> u64 {
        self.registry_fingerprint
    }
    fn mapped_states(&self) -> usize {
        self.mapped_states
    }
    fn unmapped_state_count(&self) -> usize {
        self.unmapped_state_count
    }
    fn unresolved_state_count(&self) -> usize {
        self.unresolved_state_count
    }
    fn default_filled_state_count(&self) -> usize {
        self.default_filled_state_count
    }
    fn translated_state_count(&self) -> usize {
        self.translated_state_count
    }
    fn substituted_state_count(&self) -> usize {
        self.substituted_state_count
    }
    fn substituted_default_filled_state_count(&self) -> usize {
        self.substituted_default_filled_state_count
    }
    fn substituted_blocks(
        &self,
    ) -> &std::collections::BTreeSet<String> {
        &self.substituted_blocks
    }
    fn distinct_runtimes(&self) -> usize {
        self.distinct_runtimes
    }
    fn folded_states(&self) -> usize {
        self.folded_states
    }
    fn distinct_biome_ids(&self) -> usize {
        self.distinct_biome_ids
    }
    fn folded_biomes(&self) -> usize {
        self.folded_biomes
    }
    fn default_filled_states(
        &self,
    ) -> &std::collections::BTreeMap<String, String> {
        &self.default_filled_states
    }
    fn unmapped_blocks(
        &self,
    ) -> &std::collections::BTreeSet<String> {
        &self.unmapped_blocks
    }
    fn unresolved_states(
        &self,
    ) -> &std::collections::BTreeMap<String, String> {
        &self.unresolved_states
    }
    fn unmapped_biomes(
        &self,
    ) -> &std::collections::BTreeSet<String> {
        &self.unmapped_biomes
    }
}

/// Strict Bedrock runtime for a mapped view: the adapter's
/// coercions (state-key `minecraft:` prefix either way,
/// bool->int, direction name<->facing id via the same
/// `velors_world::level::states` owners `block_runtime_for`
/// uses) but `runtime_id_strict`, never the lenient
/// default-state/bare-name-hash fallback -- an audit that
/// passed states the wire would silently re-pose would be
/// proving the wrong thing. Partial state sets still
/// default-fill missing keys (see HONEST STATUS).
#[allow(dead_code)] // parked, see header
fn strict_bedrock_runtime(
    view: &crate::block_tick::BlockView,
) -> Option<i32> {
    use crate::block_tick::StateVal;
    use crate::registry::StateValue;
    let registry = crate::registry::registry();
    let def = registry.block(&view.name)?;
    let mut plain: Vec<(String, StateValue)> =
        Vec::with_capacity(view.states.len());
    for (key, value) in &view.states {
        let key = normalized_state_key(def, key)?;
        // Duplicated keys (after normalization) are ambiguous:
        // the lenient lookup resolves them last-one-wins, an
        // audit must not pass a pose chosen by key order.
        if plain.iter().any(|(seen, _)| *seen == key) {
            return None;
        }
        let mut value = match value {
            StateVal::Int(i) => StateValue::Int(*i),
            StateVal::Bool(b) => StateValue::Int(*b as i64),
            StateVal::Str(s) => StateValue::Str(s.clone()),
        };
        if let Some(i) =
            def.state_keys.iter().position(|k| *k == key)
        {
            match (&def.states[def.default_index][i], &value) {
                (StateValue::Int(_), StateValue::Str(name)) => {
                    if let Some(id) =
                        velors_world::level::states::
                            direction_from_name(name).map(
                                velors_world::level::states::
                                    bedrock_facing_id,
                            )
                    {
                        value = StateValue::Int(id);
                    }
                }
                (StateValue::Str(_), StateValue::Int(id)) => {
                    if let Some(name) =
                        velors_world::level::states::
                            bedrock_direction_from_facing_id(*id)
                            .map(
                                velors_world::level::states::
                                    direction_name,
                            )
                    {
                        value = StateValue::Str(name.into());
                    }
                }
                _ => {}
            }
        }
        plain.push((key, value));
    }
    registry.runtime_id_strict(&view.name, &plain)
}

/// A mapped view's state key in the Bedrock definition's own
/// spelling (`minecraft:` prefix either way), or `None` for a
/// key the definition does not carry. Single owner of the
/// coercion, shared by the strict runtime and the
/// default-fill check so they cannot disagree on coverage.
#[allow(dead_code)] // parked, see header
fn normalized_state_key(
    def: &crate::registry::BlockDef,
    key: &str,
) -> Option<String> {
    if def.state_keys.iter().any(|k| k.as_str() == key) {
        return Some(key.to_string());
    }
    let stripped = key.strip_prefix("minecraft:").unwrap_or(key);
    if def.state_keys.iter().any(|k| k.as_str() == stripped) {
        return Some(stripped.to_string());
    }
    let prefixed = format!("minecraft:{stripped}");
    if def.state_keys.contains(&prefixed) {
        return Some(prefixed);
    }
    None
}

/// Bedrock state keys `view` omits -- the keys the wire pose
/// would default-fill. `None` if the block is unknown or a
/// supplied key is not one the definition carries (both
/// already unresolved, not merely default-filled).
#[allow(dead_code)] // parked, see header
fn missing_bedrock_state_keys(
    view: &crate::block_tick::BlockView,
) -> Option<Vec<String>> {
    let def = crate::registry::registry().block(&view.name)?;
    let mut present: std::collections::BTreeSet<String> =
        Default::default();
    for (key, _) in &view.states {
        present.insert(normalized_state_key(def, key)?);
    }
    Some(
        def.state_keys
            .iter()
            .filter(|key| !present.contains(*key))
            .cloned()
            .collect(),
    )
}

/// The precomputed Java -> Bedrock mapping the flip's adapter
/// consumes: one strict Bedrock runtime per Java state id,
/// one Bedrock id per audited biome name, bound to the
/// registry fingerprint it was proven over. Built only from
/// a total audit (`build_mapping_table`), so a lookup miss
/// means "outside the proven registry/biome set", never a
/// state the audit skipped -- and the adapter needs no
/// per-chunk lenient `block_runtime_for` fallback, whose
/// default-state substitution is exactly what the audit
/// refuses.
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
struct BedrockMappingTable {
    /// Private: a proven table must not be rebindable to a
    /// different registry after the audit; read via
    /// `registry_fingerprint()`.
    registry_fingerprint: u64,
    state_runtimes: Box<[i32]>,
    biome_ids: std::collections::BTreeMap<String, i32>,
}

impl BedrockMappingTable {
    #[allow(dead_code)] // parked, see header
    fn registry_fingerprint(&self) -> u64 {
        self.registry_fingerprint
    }

    #[allow(dead_code)] // parked, see header
    fn runtime_for(
        &self,
        id: velors_world::registry::BlockStateId,
    ) -> Option<i32> {
        self.state_runtimes.get(id.0 as usize).copied()
    }

    #[allow(dead_code)] // parked, see header
    fn biome_id(&self, name: &str) -> Option<i32> {
        self.biome_ids.get(name).copied()
    }

    #[allow(dead_code)] // parked, see header
    fn len(&self) -> usize {
        self.state_runtimes.len()
    }

    #[allow(dead_code)] // parked, see header
    fn is_empty(&self) -> bool {
        self.state_runtimes.is_empty()
    }
}

/// One mapping pass producing both the audit and the table
/// entries, so the table can never diverge from the audit
/// that proved it (no second `java_to_bedrock` sweep).
#[allow(dead_code)] // parked, see header
struct MappingPass {
    audit: MappingAudit,
    runtimes: Vec<Option<i32>>,
    biome_ids: std::collections::BTreeMap<String, i32>,
}

#[allow(dead_code)] // parked, see header
fn mapping_pass(
    registry: &velors_world::registry::BlockRegistry,
    biome_names: &[std::sync::Arc<str>],
    geyser: &GeyserMapping,
) -> MappingPass {
    let mut audit = MappingAudit {
        registry_states: registry.len(),
        registry_fingerprint: registry_fingerprint(registry),
        geyser_entries: geyser.blocks.len(),
        ..Default::default()
    };
    let mut runtimes: Vec<Option<i32>> =
        vec![None; registry.len()];
    for raw in 0..registry.len() {
        let Some(state) = registry
            .state(velors_world::registry::BlockStateId(raw as u32))
        else {
            audit.missing_state_ids += 1;
            continue;
        };
        audit.states += 1;
        // The Geyser entry for exactly this Java state id is
        // the mapping; a short table leaves the tail states
        // unmapped (counted, never substituted), and a long
        // one fails `is_total` on `geyser_entries` -- either
        // way a table sized against another registry cannot
        // pass as total over this one.
        let Some(entry) = geyser.blocks.get(raw) else {
            audit.unmapped_state_count += 1;
            audit.unmapped_blocks.insert(state.name.clone());
            continue;
        };
        // Newer-key translation + documented substitutes
        // (2026-12-19): Geyser targets current Bedrock, so its
        // poses carry keys 1.21.50 lacks and post-1.21.50
        // blocks have no 1.21.50 block at all. Both legs are
        // counted in the census, never silent.
        let Some((view, provenance, default_filled)) =
            translate_geyser_view(state, entry)
        else {
            audit.unmapped_state_count += 1;
            audit.unmapped_blocks.insert(state.name.clone());
            continue;
        };
        if let Some(runtime) = strict_bedrock_runtime(&view) {
            audit.mapped_states += 1;
            runtimes[raw] = Some(runtime);
            match provenance {
                ViewProvenance::Strict => {}
                ViewProvenance::Translated => {
                    audit.translated_state_count += 1;
                }
                ViewProvenance::Substituted => {
                    audit.substituted_state_count += 1;
                    audit
                        .substituted_blocks
                        .insert(state.name.clone());
                    if default_filled {
                        audit
                            .substituted_default_filled_state_count +=
                            1;
                    }
                }
            }
            if provenance != ViewProvenance::Substituted {
                if let Some(missing) =
                    missing_bedrock_state_keys(&view)
                {
                    if !missing.is_empty() {
                        audit.default_filled_state_count += 1;
                        audit
                            .default_filled_states
                            .entry(state.name.clone())
                            .or_insert_with(|| {
                                format!(
                                    "{} missing {}",
                                    view.name,
                                    missing.join(", ")
                                )
                            });
                    }
                }
            }
        } else {
            audit.unresolved_state_count += 1;
            audit
                .unresolved_states
                .entry(state.name.clone())
                .or_insert_with(|| {
                    format!("{} {:?}", view.name, view.states)
                });
        }
    }
    let distinct: std::collections::BTreeSet<&str> =
        biome_names.iter().map(|name| &**name).collect();
    audit.biomes = distinct.len();
    let mut biome_ids: std::collections::BTreeMap<String, i32> =
        Default::default();
    for name in distinct {
        match geyser.biome_id(name) {
            Some(id) => {
                biome_ids.insert(name.to_string(), id);
            }
            None => {
                audit.unmapped_biomes.insert(name.to_string());
            }
        }
    }
    // Folding census, derived from the very entries the
    // table will carry so it cannot diverge from them.
    // `mapped_states` counts exactly the `Some` runtimes and
    // `biome_ids` holds exactly the mapped names, so both
    // subtractions are exact, never saturating guesses.
    let distinct_runtime_set: std::collections::BTreeSet<i32> =
        runtimes.iter().flatten().copied().collect();
    audit.distinct_runtimes = distinct_runtime_set.len();
    audit.folded_states =
        audit.mapped_states - audit.distinct_runtimes;
    let distinct_biome_id_set: std::collections::BTreeSet<i32> =
        biome_ids.values().copied().collect();
    audit.distinct_biome_ids = distinct_biome_id_set.len();
    audit.folded_biomes =
        biome_ids.len() - audit.distinct_biome_ids;
    MappingPass { audit, runtimes, biome_ids }
}

/// Build the mapping table, or return the audit that refused
/// it. Fail-closed: a non-total audit (unmapped, unresolved,
/// default-filled, holed, vacuous, unbound) yields no table,
/// so the flip cannot generate from a partial mapping.
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
fn build_mapping_table(
    registry: &velors_world::registry::BlockRegistry,
    biome_names: &[std::sync::Arc<str>],
    geyser: &GeyserMapping,
) -> Result<BedrockMappingTable, MappingAudit> {
    let pass = mapping_pass(registry, biome_names, geyser);
    if !pass.audit.is_total() {
        return Err(pass.audit);
    }
    let fingerprint = pass.audit.registry_fingerprint;
    // Total means every state strict-resolved, so every slot
    // is filled; collect through Option anyway rather than
    // unwrap a proof obligation into a panic.
    let Some(state_runtimes) =
        pass.runtimes.into_iter().collect::<Option<Vec<i32>>>()
    else {
        return Err(pass.audit);
    };
    Ok(BedrockMappingTable {
        registry_fingerprint: fingerprint,
        state_runtimes: state_runtimes.into_boxed_slice(),
        biome_ids: pass.biome_ids,
    })
}

#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
fn audit_mapping(
    registry: &velors_world::registry::BlockRegistry,
    biome_names: &[std::sync::Arc<str>],
    geyser: &GeyserMapping,
) -> MappingAudit {
    mapping_pass(registry, biome_names, geyser).audit
}

/// Startup fact-3 measurement (2026-12-19): run the full
/// Geyser mapping audit in production over the fetched
/// bundle's own tables, the promoted registry and the
/// bundle's biome names, and render the census as one log
/// line for `Game::new`. This is measurement only: it flips
/// no `CURRENT_FACTS` field (the flip stays the integrator's
/// wholesale change), builds no mapping table, and never
/// fails the caller -- a missing/malformed Geyser table or a
/// non-total audit is named in the line and the current
/// bedrock/Bedrock generation + local growers stay exactly as
/// they were. `pub(crate)` for its one production caller,
/// `live48::live::Live::open`, which runs it only after
/// `GeneratorData::load` succeeded on a `Ready`-shaped
/// bundle, so the audited registry/biomes are the fetched
/// ones, never a fixture.
pub(crate) fn startup_mapping_audit(
    bundle_dir: &std::path::Path,
    registry: &velors_world::registry::BlockRegistry,
    biome_names: &[std::sync::Arc<str>],
) -> String {
    let geyser = match load_geyser_mapping(bundle_dir) {
        Ok(geyser) => geyser,
        Err(e) => {
            return format!(
                "Geyser mapping audit could not run ({e}); \
                 content_pinned_to_target unmeasured, \
                 current generation unchanged"
            );
        }
    };
    let audit = audit_mapping(registry, biome_names, &geyser);
    fn sample<'a>(names: impl Iterator<Item = &'a String>) -> String {
        let shown: Vec<&str> =
            names.take(8).map(String::as_str).collect();
        if shown.is_empty() {
            "-".to_string()
        } else {
            shown.join(", ")
        }
    }
    let coverage = if audit.states > 0 {
        audit.mapped_states as f64 * 100.0 / audit.states as f64
    } else {
        0.0
    };
    let verdict = if audit.is_total() {
        "TOTAL"
    } else {
        "NOT TOTAL"
    };
    format!(
        "Geyser mapping audit {verdict}: {}/{} java states \
         mapped to Bedrock 1.21.50 ({coverage:.2}%; {} \
         key-translated, {} substituted ({} blocks, {} \
         substitute-default-filled)), \
         {} unmapped states ({} blocks), {} unresolved \
         states ({} blocks), {} default-filled states \
         ({} blocks), {} missing state ids, {}/{} biomes \
         mapped, {} geyser entries, {} distinct bedrock \
         runtimes ({} folded), registry fingerprint \
         {:#018x}; unmapped blocks [{}], unresolved [{}], \
         default-filled [{}], unmapped biomes [{}]; \
         content_pinned_to_target stays false until the \
         wholesale flip, current generation unchanged",
        audit.mapped_states,
        audit.states,
        audit.translated_state_count,
        audit.substituted_state_count,
        audit.substituted_blocks.len(),
        audit.substituted_default_filled_state_count,
        audit.unmapped_state_count,
        audit.unmapped_blocks.len(),
        audit.unresolved_state_count,
        audit.unresolved_states.len(),
        audit.default_filled_state_count,
        audit.default_filled_states.len(),
        audit.missing_state_ids,
        audit.biomes - audit.unmapped_biomes.len(),
        audit.biomes,
        audit.geyser_entries,
        audit.distinct_runtimes,
        audit.folded_states,
        audit.registry_fingerprint,
        sample(audit.unmapped_blocks.iter()),
        sample(audit.unresolved_states.keys()),
        sample(audit.default_filled_states.keys()),
        sample(audit.unmapped_biomes.iter()),
    )
}

/// Why a non-total audit refused the flip, as one load-time
/// error: census counts first (one broken block can hide
/// thousands of broken states), then a bounded, deterministic
/// (BTree-ordered) sample of the block/biome names behind
/// them. `load_wholesale` returns this instead of building a
/// generator that would only fail -- or silently re-pose a
/// default-filled state -- chunk by chunk at generation time.
#[allow(dead_code)] // parked, see header
fn mapping_refusal_error(audit: &MappingAudit) -> String {
    fn sample<'a>(names: impl Iterator<Item = &'a String>) -> String {
        let shown: Vec<&str> =
            names.take(8).map(String::as_str).collect();
        if shown.is_empty() {
            "-".to_string()
        } else {
            shown.join(", ")
        }
    }
    format!(
        "Java 26.3 -> Bedrock 1.21.50 Geyser mapping is not total; refusing wholesale load: {}/{} states audited ({} missing ids, {} geyser entries), {} unmapped / {} unresolved / {} default-filled states, {}/{} biomes mapped; unmapped blocks [{}], unresolved [{}], default-filled [{}], unmapped biomes [{}]",
        audit.states,
        audit.registry_states,
        audit.missing_state_ids,
        audit.geyser_entries,
        audit.unmapped_state_count,
        audit.unresolved_state_count,
        audit.default_filled_state_count,
        audit.biomes - audit.unmapped_biomes.len(),
        audit.biomes,
        sample(audit.unmapped_blocks.iter()),
        sample(audit.unresolved_states.keys()),
        sample(audit.default_filled_states.keys()),
        sample(audit.unmapped_biomes.iter()),
    )
}

/// A mapping table may only drive generation for the exact
/// registry it was proven over: same fingerprint (identity +
/// state order, not just length) and same state count. The
/// scheduler checks this once at construction, so the
/// per-chunk adapter can trust table lookups instead of
/// re-auditing (or re-deriving) the mapping per chunk.
#[allow(dead_code)] // parked, see header
fn validate_mapping_binding(
    table: &BedrockMappingTable,
    registry: &velors_world::registry::BlockRegistry,
) -> Result<(), String> {
    let fingerprint = registry_fingerprint(registry);
    if table.registry_fingerprint != fingerprint
        || table.len() != registry.len()
    {
        return Err(format!(
            "mapping table is bound to registry fingerprint {:#018x} ({} states) but the generator registry is {fingerprint:#018x} ({} states); refusing to adapt one registry's chunks with another's mapping",
            table.registry_fingerprint,
            table.len(),
            registry.len(),
        ));
    }
    Ok(())
}

#[cfg(all(test, feature = "g3-tests"))]
mod mapping_totality_tests {
    use super::*;

    fn tiny_registry(
        names: &[&str],
    ) -> velors_world::registry::BlockRegistry {
        use velors_core::nbt::Tag;
        velors_world::registry::BlockRegistry::from_nbt(
            &Tag::compound([
                (
                    "DataVersion",
                    Tag::Int(velors_world::DATA_VERSION),
                ),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| {
                                Tag::compound([(
                                    "id",
                                    Tag::String((*name).into()),
                                )])
                            })
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names.iter().enumerate().map(|(i, name)| {
                            (*name, Tag::Int(i as i32))
                        }),
                    ),
                ),
            ]),
        )
        .unwrap()
    }

    fn biome_names(
        names: &[&str],
    ) -> Vec<std::sync::Arc<str>> {
        names.iter().map(|name| std::sync::Arc::from(*name)).collect()
    }

    #[test]
    fn newer_key_translation_and_substitutes_resolve() {
        use crate::block_tick::StateVal;
        let java = |name: &str, props: &[(&str, &str)]| {
            let mut properties =
                velors_world::block_state_properties::BlockProperties::new();
            for (k, v) in props {
                properties.insert(k.to_string(), v.to_string());
            }
            velors_world::chunk::BlockState {
                name: name.to_string(),
                properties,
            }
        };
        let entry = |id: Option<&str>, state: Vec<(&str, StateVal)>| {
            GeyserBlockEntry {
                bedrock_identifier: id.map(str::to_string),
                state: state
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            }
        };
        // Stairs: corner drops (client recomputes shape).
        let (view, prov, _) = translate_geyser_view(
            &java(
                "minecraft:oak_stairs",
                &[("facing", "north"), ("half", "top")],
            ),
            &entry(
                None,
                vec![
                    (
                        "minecraft:corner",
                        StateVal::Str("inner_left".into()),
                    ),
                    ("upside_down_bit", StateVal::Int(1)),
                    ("weirdo_direction", StateVal::Int(3)),
                ],
            ),
        )
        .unwrap();
        assert_eq!(prov, ViewProvenance::Translated);
        assert!(strict_bedrock_runtime(&view).is_some());
        // Door: cardinal east = Java facing north -> direction 2.
        let (view, prov, _) = translate_geyser_view(
            &java("minecraft:oak_door", &[("facing", "north")]),
            &entry(
                Some("wooden_door"),
                vec![
                    (
                        "minecraft:cardinal_direction",
                        StateVal::Str("east".into()),
                    ),
                    ("door_hinge_bit", StateVal::Int(0)),
                    ("open_bit", StateVal::Int(0)),
                    ("upper_block_bit", StateVal::Int(0)),
                ],
            ),
        )
        .unwrap();
        assert_eq!(prov, ViewProvenance::Translated);
        assert!(view.states.contains(&(
            "direction".to_string(),
            StateVal::Int(2)
        )));
        assert!(strict_bedrock_runtime(&view).is_some());
        // Fence: connections drop (client recomputes).
        let (view, prov, _) = translate_geyser_view(
            &java("minecraft:oak_fence", &[]),
            &entry(
                None,
                vec![(
                    "minecraft:connection_east",
                    StateVal::Int(1),
                )],
            ),
        )
        .unwrap();
        assert_eq!(prov, ViewProvenance::Translated);
        assert!(strict_bedrock_runtime(&view).is_some());
        // Shelf (post-1.21.50): documented slab substitute.
        let (view, prov, _) = translate_geyser_view(
            &java("minecraft:oak_shelf", &[("facing", "north")]),
            &entry(
                None,
                vec![
                    (
                        "minecraft:cardinal_direction",
                        StateVal::Str("north".into()),
                    ),
                    ("powered_shelf_type", StateVal::Int(0)),
                ],
            ),
        )
        .unwrap();
        assert_eq!(prov, ViewProvenance::Substituted);
        assert_eq!(view.name, "minecraft:oak_slab");
        assert!(strict_bedrock_runtime(&view).is_some());
        // Unknown block with no substitute: refused, not silent.
        assert!(translate_geyser_view(
            &java("minecraft:not_a_block_xyz", &[]),
            &entry(None, vec![]),
        )
        .is_none());
    }

    #[test]
    #[test]
    fn startup_audit_line_measures_and_never_fails() {
        // Missing Geyser tables: named in the line, no
        // panic, fact explicitly unmeasured -- the startup
        // caller keeps current generation either way.
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let line = startup_mapping_audit(
            std::path::Path::new(
                "/nonexistent-velors-worldgen-bundle",
            ),
            &registry,
            &biome_names(&["minecraft:plains"]),
        );
        assert!(line.contains("could not run"), "{line}");
        assert!(
            line.contains("geyser_block_mapping.json"),
            "{line}"
        );
        assert!(line.contains("unmeasured"), "{line}");
        // Present tables over the tiny registry: census in
        // the line, verdict keyed to the real audit (stone
        // + air strict-map, plains maps -> TOTAL here; the
        // line still keeps the fact false until the flip).
        let dir = std::env::temp_dir().join(format!(
            "velors-startup-audit-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(GEYSER_BLOCK_MAPPING_FILE),
            "[{},{}]",
        )
        .unwrap();
        std::fs::write(
            dir.join(GEYSER_BIOMES_FILE),
            r#"{"minecraft:plains":{"bedrock_id":1}}"#,
        )
        .unwrap();
        let line = startup_mapping_audit(
            &dir,
            &registry,
            &biome_names(&["minecraft:plains"]),
        );
        assert!(line.contains("audit TOTAL"), "{line}");
        assert!(line.contains("2/2 java states"), "{line}");
        assert!(line.contains("(100.00%)"), "{line}");
        assert!(line.contains("1/1 biomes"), "{line}");
        assert!(
            line.contains("content_pinned_to_target stays false"),
            "{line}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn census_counts_states_and_records_folding() {
        // cave_air/void_air fold onto the single Bedrock air
        // runtime (registry-proven equivalence); the census
        // must show that fold instead of hiding it, and the
        // unknown block must count as a state, not only as a
        // block-bounded set entry.
        let registry = tiny_registry(&[
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:stone",
            "minecraft:not_a_block_xyz",
        ]);
        let biomes = biome_names(&[
            "minecraft:plains",
            "plains",
            "minecraft:not_a_biome_xyz",
        ]);
        // Shipped-shape Geyser entries: cave_air/void_air
        // rename to air, the rest keep their identifier.
        let geyser = geyser_fixture(
            vec![None, Some("air"), Some("air"), None, None],
            &[("minecraft:plains", 1)],
        );
        let audit = audit_mapping(&registry, &biomes, &geyser);
        assert_eq!(audit.geyser_entries(), 5);
        assert_eq!(audit.states(), 5);
        assert_eq!(audit.registry_states(), 5);
        assert_eq!(audit.missing_state_ids(), 0);
        assert_eq!(audit.mapped_states(), 4);
        assert_eq!(audit.unmapped_state_count(), 1);
        assert_eq!(audit.unresolved_state_count(), 0);
        assert_eq!(audit.default_filled_state_count(), 0);
        assert_eq!(
            audit.mapped_states()
                + audit.unmapped_state_count()
                + audit.unresolved_state_count(),
            audit.states()
        );
        assert_eq!(audit.distinct_runtimes(), 2);
        assert_eq!(audit.folded_states(), 2);
        assert_eq!(
            audit.distinct_runtimes() + audit.folded_states(),
            audit.mapped_states()
        );
        // Bare and prefixed plains are two audited names
        // folding onto one Bedrock id; the unknown biome
        // still blocks totality and yields no table.
        assert_eq!(audit.biomes(), 3);
        assert_eq!(audit.distinct_biome_ids(), 1);
        assert_eq!(audit.folded_biomes(), 1);
        assert_eq!(audit.unmapped_biomes().len(), 1);
        assert!(!audit.is_total());
        let refused =
            build_mapping_table(&registry, &biomes, &geyser)
            .err()
            .expect("non-total audit must refuse a table");
        assert_eq!(refused.unmapped_state_count(), 1);
        assert_eq!(refused.folded_states(), 2);
        assert_eq!(
            refused.registry_fingerprint(),
            registry_fingerprint(&registry)
        );
    }

    #[test]
    fn total_census_is_exact_and_table_stays_bound() {
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let biomes = biome_names(&["minecraft:plains", "plains"]);
        let geyser = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let audit = audit_mapping(&registry, &biomes, &geyser);
        assert!(audit.is_total(), "{audit:?}");
        assert_eq!(audit.mapped_states(), 2);
        assert_eq!(audit.distinct_runtimes(), 2);
        assert_eq!(audit.folded_states(), 0);
        // Biome-name folding is recorded, not blocked: both
        // spellings resolve to the one proven id.
        assert_eq!(audit.folded_biomes(), 1);
        let table =
            build_mapping_table(&registry, &biomes, &geyser)
                .unwrap();
        assert_eq!(
            table.registry_fingerprint(),
            registry_fingerprint(&registry)
        );
        assert_eq!(
            table.biome_id("minecraft:plains"),
            table.biome_id("plains")
        );
        assert!(table.biome_id("plains").is_some());
    }

    #[test]
    fn duplicate_biome_inputs_do_not_inflate_census() {
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let biomes =
            biome_names(&["minecraft:plains", "minecraft:plains"]);
        let geyser = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let audit = audit_mapping(&registry, &biomes, &geyser);
        assert!(audit.is_total(), "{audit:?}");
        assert_eq!(audit.biomes(), 1);
        assert_eq!(audit.distinct_biome_ids(), 1);
        assert_eq!(audit.folded_biomes(), 0);
    }

    #[test]
    fn failure_counts_block_totality_even_with_empty_sets() {
        // A census count with an empty block-bounded set is
        // still a failure: totality reads both views.
        let complete = MappingAudit {
            states: 2,
            registry_states: 2,
            biomes: 1,
            geyser_entries: 2,
            registry_fingerprint: 1,
            ..Default::default()
        };
        assert!(complete.is_total());
        for broken in [
            MappingAudit {
                unmapped_state_count: 1,
                ..complete.clone()
            },
            MappingAudit {
                unresolved_state_count: 1,
                ..complete.clone()
            },
            MappingAudit {
                default_filled_state_count: 1,
                ..complete
            },
        ] {
            assert!(!broken.is_total(), "{broken:?}");
        }
    }

    #[test]
    fn mapping_binding_rejects_another_registry() {
        // Same length, swapped state ids: length alone would
        // bind, fingerprint must refuse -- adapting swapped
        // chunks with this table would emit stone for air.
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let biomes = biome_names(&["minecraft:plains"]);
        let geyser = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let table =
            build_mapping_table(&registry, &biomes, &geyser)
                .unwrap();
        assert!(validate_mapping_binding(&table, &registry).is_ok());
        let swapped =
            tiny_registry(&["minecraft:stone", "minecraft:air"]);
        let err = validate_mapping_binding(&table, &swapped)
            .unwrap_err();
        assert!(err.contains("fingerprint"), "{err}");
        assert!(err.contains("refusing"), "{err}");
        let longer = tiny_registry(&[
            "minecraft:air",
            "minecraft:stone",
            "minecraft:dirt",
        ]);
        assert!(validate_mapping_binding(&table, &longer).is_err());
    }

    #[test]
    fn mapping_refusal_names_census_and_offenders() {
        // The load-time refusal must carry the state census
        // (not just block names) and the offending biome, so
        // a bundle/registry mismatch is diagnosable from the
        // error alone.
        let registry = tiny_registry(&[
            "minecraft:air",
            "minecraft:not_a_block_xyz",
        ]);
        let biomes = biome_names(&[
            "minecraft:plains",
            "minecraft:not_a_biome_xyz",
        ]);
        let geyser = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let audit =
            build_mapping_table(&registry, &biomes, &geyser)
            .err()
            .expect("non-total audit must refuse a table");
        let err = mapping_refusal_error(&audit);
        assert!(err.contains("not total"), "{err}");
        assert!(err.contains("2/2 states audited"), "{err}");
        assert!(err.contains("1 unmapped"), "{err}");
        assert!(err.contains("1/2 biomes mapped"), "{err}");
        assert!(err.contains("minecraft:not_a_block_xyz"), "{err}");
        assert!(err.contains("minecraft:not_a_biome_xyz"), "{err}");
    }

    #[test]
    fn geyser_parse_is_strict_and_named() {
        // Shipped shape: empty entry = same identifier, a
        // rename, and a state pose (int + string values).
        let mapping = parse_geyser_mapping(
            r#"[{},{"bedrock_identifier":"flowing_water","state":{"liquid_depth":1}},{"state":{"torch_facing_direction":"top"}}]"#,
            r#"{"minecraft:plains":{"bedrock_id":1}}"#,
        )
        .unwrap();
        assert_eq!(mapping.blocks.len(), 3);
        assert_eq!(
            mapping.blocks[0].view("minecraft:air").name,
            "minecraft:air"
        );
        assert_eq!(
            mapping.blocks[1].view("minecraft:water").name,
            "minecraft:flowing_water"
        );
        assert_eq!(mapping.biome_id("minecraft:plains"), Some(1));
        assert_eq!(mapping.biome_id("plains"), Some(1));
        assert_eq!(mapping.biome_id("minecraft:desert"), None);
        // Unknown keys / wrong types fail naming the file,
        // never silently drop part of the official mapping.
        for (blocks, biomes) in [
            (r#"[{"bedrock_id":"stone"}]"#, r#"{}"#),
            (r#"[{"state":{"liquid_depth":1.5}}]"#, r#"{}"#),
            (r#"[{"bedrock_identifier":"other:stone"}]"#, r#"{}"#),
            (r#"{}"#, r#"{}"#),
            (r#"[]"#, r#"{"minecraft:plains":{"bedrock_id":-1}}"#),
            (r#"[]"#, r#"{"minecraft:plains":{"id":1}}"#),
        ] {
            let err =
                parse_geyser_mapping(blocks, biomes).unwrap_err();
            assert!(err.contains("geyser_"), "{err}");
        }
        // Absent files are named before any registry leak.
        let err = load_geyser_mapping(std::path::Path::new(
            "/nonexistent-velors-bundle",
        ))
        .unwrap_err();
        assert!(
            err.contains("geyser_block_mapping.json"),
            "{err}"
        );
    }

    #[test]
    fn geyser_length_mismatch_refuses_table() {
        // One entry per Java state id: short leaves the tail
        // unmapped, long fails the census -- neither yields a
        // table, and the pre-leak validator names both counts.
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:stone"]);
        let biomes = biome_names(&["minecraft:plains"]);
        for blocks in [vec![None], vec![None, None, None]] {
            let geyser = geyser_fixture(
                blocks,
                &[("minecraft:plains", 1)],
            );
            let audit =
                audit_mapping(&registry, &biomes, &geyser);
            assert!(!audit.is_total(), "{audit:?}");
            assert!(
                build_mapping_table(&registry, &biomes, &geyser)
                    .is_err()
            );
            let err =
                validate_geyser_mapping_len(&geyser, &registry)
                    .unwrap_err();
            assert!(err.contains("geyser_block_mapping"), "{err}");
        }
        let exact = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        assert!(
            validate_geyser_mapping_len(&exact, &registry).is_ok()
        );
        let no_biomes = geyser_fixture(vec![None, None], &[]);
        assert!(
            validate_geyser_mapping_len(&no_biomes, &registry)
                .is_err()
        );
    }

    #[test]
    fn geyser_state_pose_is_audited_not_default_filled() {
        // Torch with the shipped pose strict-resolves clean;
        // the same entry without its state default-fills
        // torch_facing_direction and blocks totality.
        let registry =
            tiny_registry(&["minecraft:air", "minecraft:torch"]);
        let biomes = biome_names(&["minecraft:plains"]);
        let posed = parse_geyser_mapping(
            r#"[{},{"state":{"torch_facing_direction":"top"}}]"#,
            r#"{"minecraft:plains":{"bedrock_id":1}}"#,
        )
        .unwrap();
        let audit = audit_mapping(&registry, &biomes, &posed);
        assert!(audit.is_total(), "{audit:?}");
        let bare = geyser_fixture(
            vec![None, None],
            &[("minecraft:plains", 1)],
        );
        let audit = audit_mapping(&registry, &biomes, &bare);
        assert!(!audit.is_total(), "{audit:?}");
        assert_eq!(audit.default_filled_state_count(), 1);
    }
}


/// One adapted centre chunk plus everything `ChunkData` cannot
/// hold yet (Java block-entity/entity NBT, structure starts,
/// the saved-proto root record below) and the honest clipping
/// record.
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
struct AdaptedChunk {
    data: crate::worldgen::ChunkData,
    block_entities: Vec<(
        [i32; 3],
        velors_core::nbt::Compound,
    )>,
    entities: Vec<velors_core::nbt::Compound>,
    structures: Vec<(String, [i32; 3], [i32; 3])>,
    /// Unmodelled root keys of a saved proto chunk
    /// (`ProtoChunk::saved_root`), for the flip's persistence
    /// leg to write back beside `ChunkData`. `None` means NOT
    /// carried: the source field is `pub(crate)` inside
    /// velors-world and this adapter is cross-crate, so it
    /// cannot read it today. `None` must never be read as an
    /// empty root -- `Some(empty)` is the only proof the proto
    /// had no unmodelled keys, and default-filling an empty
    /// compound here would fabricate exactly that proof.
    /// Fresh scheduler protos construct `saved_root` empty
    /// (both `generate_proto` constructions), so nothing is
    /// lost for generated centres today; a restored saved
    /// proto (persistence, header list 5) would lose its
    /// unmodelled keys at adaptation until the integrator
    /// promotes the field/accessor with that caller and
    /// `saved_root_carry` returns `Some(proto.saved_root)`.
    saved_root: Option<velors_core::nbt::Compound>,
    /// Original proto y-range whenever it is not exactly the
    /// full Bedrock overworld column (nether/end shapes inside
    /// it, or a taller range clipped by it); `None` only for an
    /// exact full-column proto. Cells beyond the column were
    /// clipped and column cells beyond the proto are padded
    /// air with `None` quart rows in `data.cave_quarts`, never
    /// silently remapped or edge-biome copies -- this record
    /// is what keeps a padded nether/end adaptation from
    /// passing as a full overworld chunk.
    clipped_y: Option<(i32, i32)>,
}

/// Overlap of a proto y-range with the Bedrock column:
/// `(lo, hi, clipped_y)`. A range with no overlap (or a
/// non-positive / overflowing height) is an error naming it --
/// the old `clamp(lo, hi)` with `lo > hi` panicked there, and
/// adapting a disjoint range would fabricate an all-air chunk
/// wearing another dimension's biomes.
#[allow(dead_code)] // parked, see header
fn proto_overlap(
    min_y: i32,
    height: i32,
) -> Result<(i32, i32, Option<(i32, i32)>), String> {
    let max_y = height
        .checked_sub(1)
        .filter(|top| *top >= 0)
        .and_then(|top| min_y.checked_add(top))
        .ok_or_else(|| {
            format!("proto chunk y range min {min_y} height {height} is empty or overflows")
        })?;
    let lo = min_y.max(crate::worldgen::MIN_Y);
    let hi = max_y.min(crate::worldgen::MAX_Y);
    if lo > hi {
        return Err(format!(
            "proto chunk y range {min_y}..={max_y} does not overlap Bedrock column {}..={}",
            crate::worldgen::MIN_Y,
            crate::worldgen::MAX_Y
        ));
    }
    // Record the proto range unless it is exactly the full
    // column: a nether/end range inside the column clips no
    // cell, but the adaptation pads the rest of the column
    // with air/None quarts, and returning None there would
    // pass that padded chunk off as a full overworld chunk.
    let clipped = if min_y != crate::worldgen::MIN_Y
        || max_y != crate::worldgen::MAX_Y
    {
        Some((min_y, max_y))
    } else {
        None
    };
    Ok((lo, hi, clipped))
}

/// World block origin of chunk coordinate `c` on `axis`,
/// checked: `c * 16` wraps/panics at the i32 edge, which would
/// adapt a chunk at the opposite side of the world.
#[allow(dead_code)] // parked, see header
fn chunk_origin(c: i32, axis: char) -> Result<i32, String> {
    c.checked_mul(16)
        .ok_or_else(|| format!("chunk {axis} origin overflow at {c}"))
}

/// `ChunkData` column height from the adapted blocks
/// themselves: highest non-air y placed, `MIN_Y` for an empty
/// column (the live pipeline's empty-column floor). Derived
/// during the scan, not read from the proto heightmap, so
/// heights/`top_y` can never name a clipped-away cell above
/// `MAX_Y`, a cell below `MIN_Y` (`surface_height() - 1` on an
/// empty overworld column), or a stale heightmap entry.
#[allow(dead_code)] // parked, see header
fn adapted_column_height(highest_non_air: Option<i32>) -> i32 {
    highest_non_air.unwrap_or(crate::worldgen::MIN_Y)
}

/// Whether the quart row starting at `y` (spanning `y..=y+3`)
/// intersects the adapted overlap `lo..=hi`; rows outside it
/// stay `None` rather than copying the edge biome across
/// y the proto chunk never had.
#[allow(dead_code)] // parked, see header
fn quart_row_in_overlap(y: i32, lo: i32, hi: i32) -> bool {
    y + 3 >= lo && y <= hi
}

/// The saved-root carry for one adapted centre: `None` =
/// not carried (see `AdaptedChunk::saved_root`), the single
/// place the integrator flips to `Some(..)` once
/// `ProtoChunk::saved_root` is readable cross-crate together
/// with a real persistence caller. Never an empty compound:
/// that would claim a saved proto had no unmodelled root
/// keys when this adapter cannot see them at all.
#[allow(dead_code)] // parked, see header
fn saved_root_carry(
) -> Option<velors_core::nbt::Compound> {
    None
}

/// The one `ProtoChunk` -> `ChunkData` conversion (header list 4).
/// Runtimes/biome ids come only from the proven
/// `BedrockMappingTable` (built from a total audit: strict
/// resolution, no default-filled poses, bound to the
/// generator registry by `validate_mapping_binding` at
/// scheduler construction) -- never a per-chunk re-derivation
/// through `java_to_bedrock`/`strict_bedrock_runtime`, which
/// passed default-filled poses the audit blocks and could
/// drift from the audited mapping. A state/biome outside the
/// proven set (proto from another registry/bundle than the
/// table) is an error naming it, never a substituted id.
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
fn adapt_proto_chunk(
    proto: &velors_world::worldgen::generator::ProtoChunk,
    mapping: &BedrockMappingTable,
    seed: i64,
) -> Result<AdaptedChunk, String> {
    let pos = proto.position();
    let (cx, cz) = (pos.x, pos.z);
    let (origin_x, origin_z) =
        (chunk_origin(cx, 'x')?, chunk_origin(cz, 'z')?);
    let (lo, hi, clipped_y) =
        proto_overlap(proto.terrain.min_y(), proto.terrain.height())?;
    let air = crate::registry::air_hash();
    let mut data = crate::worldgen::ChunkData {
        cx,
        cz,
        seed,
        blocks: vec![air; 24 * 4096],
        heights: [crate::worldgen::MIN_Y; 256],
        biomes: [0; 256],
        cave_quarts: Box::new([None; 1536]),
        top_y: crate::worldgen::MIN_Y,
    };
    // State ids outside the proven table, named once.
    let mut unmapped: std::collections::BTreeSet<String> =
        Default::default();
    for lx in 0..16 {
        for lz in 0..16 {
            let (wx, wz) = (origin_x + lx, origin_z + lz);
            let mut highest_non_air: Option<i32> = None;
            for y in lo..=hi {
                let id = proto.block(wx, y, wz);
                match mapping.runtime_for(id) {
                    Some(rt) if rt != air => {
                        data.set_block(lx, y, lz, rt);
                        highest_non_air = Some(y);
                    }
                    Some(_) => {}
                    None => {
                        unmapped.insert(format!("state {}", id.0));
                    }
                }
            }
            let surface = proto.surface_height(lx, lz);
            let height = adapted_column_height(highest_non_air);
            data.heights[(lx * 16 + lz) as usize] = height;
            if height > data.top_y {
                data.top_y = height;
            }
            let biome_name =
                proto.biome_at(wx, surface.clamp(lo, hi), wz);
            match mapping.biome_id(biome_name) {
                Some(id) => {
                    data.biomes[(lx * 16 + lz) as usize] = id;
                }
                None => {
                    unmapped
                        .insert(format!("biome {biome_name}"));
                }
            }
        }
    }
    // Quart biomes straight from the proto chunk's stored quarts
    // (no local cave-biome algorithm restated here).
    for sub in 0..24 {
        for lyq in 0..4 {
            let y = crate::worldgen::MIN_Y + (sub * 16 + lyq * 4) as i32;
            if !quart_row_in_overlap(y, lo, hi) {
                continue;
            }
            for qx in 0..4 {
                for qz in 0..4 {
                    let name = proto.biome_at(
                        origin_x + qx * 4,
                        y.clamp(lo, hi),
                        origin_z + qz * 4,
                    );
                    let id = mapping.biome_id(name);
                    if id.is_none() {
                        unmapped.insert(format!("biome {name}"));
                    }
                    data.cave_quarts
                        [(sub * 64 + (lyq * 4 + qx) * 4 + qz) as usize] =
                        id;
                }
            }
        }
    }
    if !unmapped.is_empty() {
        return Err(format!(
            "Java 26.3 content outside the proven Bedrock 1.21.50 \
             mapping in chunk ({cx}, {cz}): {}",
            unmapped.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    data.truncate();
    Ok(AdaptedChunk {
        data,
        block_entities: proto.block_entities.clone(),
        entities: proto.entities.clone(),
        structures: proto
            .structures()
            .into_iter()
            .map(|(name, _chunk, min, max)| {
                (name.to_string(), min, max)
            })
            .collect(),
        // Not carried, never fabricated empty: see
        // `AdaptedChunk::saved_root` / `saved_root_carry`.
        saved_root: saved_root_carry(),
        clipped_y,
    })
}

#[cfg(all(test, feature = "g3-tests"))]
mod section_proto_tests {
    use super::*;

    #[test]
    fn proto_overlap_full_clipped_and_disjoint() {
        // Full overworld shape: no clipping.
        assert_eq!(
            proto_overlap(-64, 384).unwrap(),
            (-64, 319, None)
        );
        // Nether shape: inside the column, so no cell is
        // clipped, but the padded column is not a full
        // overworld chunk -- the proto range is named.
        assert_eq!(
            proto_overlap(0, 128).unwrap(),
            (0, 127, Some((0, 127)))
        );
        // End shape: same, taller inside range.
        assert_eq!(
            proto_overlap(0, 256).unwrap(),
            (0, 255, Some((0, 255)))
        );
        // Taller than the column: hi clamps, range named.
        assert_eq!(
            proto_overlap(-64, 512).unwrap(),
            (-64, 319, Some((-64, 447)))
        );
        // Disjoint above/below: error, never the old clamp panic
        // or a fabricated all-air chunk.
        assert!(proto_overlap(320, 16)
            .unwrap_err()
            .contains("does not overlap"));
        assert!(proto_overlap(-128, 64)
            .unwrap_err()
            .contains("does not overlap"));
        // Empty / overflowing heights are errors too.
        assert!(proto_overlap(0, 0).is_err());
        assert!(proto_overlap(0, -16).is_err());
        assert!(proto_overlap(i32::MAX - 8, 16).is_err());
    }

    #[test]
    fn chunk_origin_checked_at_i32_edge() {
        assert_eq!(chunk_origin(0, 'x').unwrap(), 0);
        assert_eq!(chunk_origin(-3, 'z').unwrap(), -48);
        // Largest/smallest chunk coords whose origin fits.
        assert_eq!(
            chunk_origin(134_217_727, 'x').unwrap(),
            2_147_483_632
        );
        assert_eq!(
            chunk_origin(-134_217_728, 'x').unwrap(),
            i32::MIN
        );
        assert!(chunk_origin(134_217_728, 'x')
            .unwrap_err()
            .contains('x'));
        assert!(chunk_origin(-134_217_729, 'z')
            .unwrap_err()
            .contains('z'));
    }

    #[test]
    fn adapted_height_and_quart_overlap_bounds() {
        // Empty column floors at MIN_Y (never MIN_Y - 1);
        // placed cells report their own y.
        assert_eq!(
            adapted_column_height(None),
            crate::worldgen::MIN_Y
        );
        assert_eq!(adapted_column_height(Some(319)), 319);
        assert_eq!(adapted_column_height(Some(-64)), -64);
        // Quart rows: only rows intersecting the overlap
        // sample. Row -4 spans -4..=-1, disjoint from
        // 0..=127 (it must stay None, not an edge copy of
        // the y=0 biome); a row partially inside samples.
        assert!(!quart_row_in_overlap(-4, 0, 127));
        assert!(!quart_row_in_overlap(-8, 0, 127));
        assert!(quart_row_in_overlap(0, 1, 127));
        assert!(quart_row_in_overlap(124, 0, 127));
        assert!(!quart_row_in_overlap(128, 0, 127));
        assert!(quart_row_in_overlap(-64, -64, 319));
        assert!(quart_row_in_overlap(316, -64, 319));
    }

    #[test]
    fn saved_root_not_carried_is_none_not_empty() {
        // The gap stays explicit: `None` (not carried, source
        // unreadable cross-crate) is distinct from
        // `Some(empty)` (proven no unmodelled root keys).
        // Default-filling an empty compound would fabricate
        // that proof for a restored saved proto.
        assert_eq!(saved_root_carry(), None);
        assert_ne!(
            saved_root_carry(),
            Some(velors_core::nbt::Compound::default())
        );
    }
}

/// Row-major 3x3 slot keys around `(cx, cz)`, centre index 4.
/// Checked arithmetic: a centre at the i32 edge is an error
/// naming it, never a wrapped neighbour on the far side of
/// the world (release) or a panic (debug).
#[allow(dead_code)] // parked, see header
fn region_keys(
    cx: i32,
    cz: i32,
) -> Result<[(i32, i32); 9], String> {
    let mut keys = [(0, 0); 9];
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            let key = (
                cx.checked_add(dx).ok_or_else(|| {
                    format!("3x3 centre x overflow at {cx}")
                })?,
                cz.checked_add(dz).ok_or_else(|| {
                    format!("3x3 centre z overflow at {cz}")
                })?,
            );
            keys[((dz + 1) * 3 + (dx + 1)) as usize] = key;
        }
    }
    Ok(keys)
}

/// Put region protos back into the cache under their slot
/// keys (zip-truncated to the shorter side, so a partially
/// assembled region restores exactly what was taken out).
#[allow(dead_code)] // parked, see header
fn restore_region<T>(
    protos: &mut std::collections::HashMap<(i32, i32), T>,
    keys: &[(i32, i32)],
    region: impl IntoIterator<Item = T>,
) {
    for (key, proto) in keys.iter().zip(region) {
        protos.insert(*key, proto);
    }
}

/// A proto cap below one full 3x3 region can never assemble a
/// centre; reject it at construction instead of failing every
/// `generate_center` later. The cap itself is the integrator's
/// config choice (memory budget / view distance) -- no default
/// is invented here.
#[allow(dead_code)] // parked, see header
fn validate_proto_cap(proto_cap: usize) -> Result<usize, String> {
    if proto_cap < 9 {
        return Err(format!(
            "proto cache cap {proto_cap} is below one 3x3 region (9)"
        ));
    }
    Ok(proto_cap)
}

/// Fail-closed capacity gate, checked before any proto leaves
/// the cache: assembling this centre would cache `missing`
/// new protos beside the `cached` already held. There is no
/// safe eviction yet (dropping an undecorated neighbour loses
/// feature writes into it; dropping a decorated centre loses
/// the neighbour writes it received, and regenerating it
/// cannot reproduce them), so over-cap is an error naming the
/// numbers, never a silent drop or unbounded growth.
/// Persistence-backed eviction stays flip work (header list 5).
#[allow(dead_code)] // parked, see header
fn ensure_proto_capacity(
    cached: usize,
    missing: usize,
    proto_cap: usize,
    centre: (i32, i32),
) -> Result<(), String> {
    if cached > proto_cap || missing > proto_cap - cached {
        return Err(format!(
            "proto cache cap {proto_cap} would be exceeded assembling centre ({}, {}): {cached} cached + {missing} new; eviction needs persistence (header list 5), refusing to drop neighbour writes",
            centre.0, centre.1
        ));
    }
    Ok(())
}

/// Evict already-served centres (decorated, adapted and handed
/// to the world, which persists them) farthest from `centre`
/// first, never touching the current 3x3 `keep` region or any
/// undecorated neighbour still holding feature writes. A
/// served centre's proto is only needed if the world asks to
/// regenerate that exact chunk, which the persisted world
/// copy makes unnecessary; keeping every served proto forever
/// made the cap a hard crash after ~512 chunks of exploration
/// or warmup on an existing world.
fn evict_served_protos<V>(
    protos: &mut std::collections::HashMap<(i32, i32), V>,
    served: &mut std::collections::HashSet<(i32, i32)>,
    keep: &[(i32, i32); 9],
    centre: (i32, i32),
    need: usize,
) -> usize {
    if need == 0 {
        return 0;
    }
    let mut candidates: Vec<(i64, (i32, i32))> = served
        .iter()
        .filter(|key| !keep.contains(key) && protos.contains_key(key))
        .map(|key| {
            let dx = i64::from(key.0 - centre.0);
            let dz = i64::from(key.1 - centre.1);
            (dx * dx + dz * dz, *key)
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    let mut evicted = 0;
    for (_, key) in candidates.into_iter().take(need) {
        protos.remove(&key);
        served.remove(&key);
        evicted += 1;
    }
    evicted
}

/// Error for a centre whose decorate already failed once with
/// partial writes kept in the cached region: re-decorating
/// would double-apply features, so the scheduler poisons the
/// centre and refuses, instead of relying on caller discipline.
#[allow(dead_code)] // parked, see header
fn decorate_poison_error(centre: (i32, i32)) -> String {
    format!(
        "centre ({}, {}) is poisoned: an earlier decorate          failed with partial writes kept in the cached 3x3          region; refusing to decorate twice",
        centre.0, centre.1
    )
}

/// The 3x3 neighbourhood scheduler (header list 5): one shared
/// seed-bound vendored generator, one worker, proto chunks cached
/// so feature writes into neighbours survive until each neighbour
/// is itself the centre. The cache is capped fail-closed
/// (`ensure_proto_capacity`); eviction/persistence/edits are
/// flip work (header list 5), so a long-running flip still
/// needs persistence-backed eviction before this can serve
/// unbounded exploration -- the cap makes that blocker loud
/// instead of an OOM or silently dropped neighbour writes.
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
struct WholesaleScheduler {
    worker:
        velors_world::worldgen::generator::GeneratorWorker,
    /// Proven Java -> Bedrock mapping, bound to the generator
    /// registry at construction (`validate_mapping_binding`);
    /// the adapter reads only this, never the raw registry.
    mapping: BedrockMappingTable,
    seed: i64,
    proto_cap: usize,
    protos: std::collections::HashMap<
        (i32, i32),
        velors_world::worldgen::generator::ProtoChunk,
    >,
    /// Centres whose decorate failed with the centre still
    /// undecorated (partial writes in the cached region).
    poisoned: std::collections::HashSet<(i32, i32)>,
    /// Centres already decorated, adapted and served to the
    /// world; their protos are evictable under cap pressure
    /// (`evict_served_protos`).
    served: std::collections::HashSet<(i32, i32)>,
}

impl WholesaleScheduler {
    #[allow(dead_code)] // parked, see header
    fn new(
        generator: velors_world::worldgen::generator::OverworldGenerator,
        registry: &'static velors_world::registry::BlockRegistry,
        mapping: BedrockMappingTable,
        seed: i64,
        proto_cap: usize,
    ) -> Result<Self, String> {
        // Binding before cap/worker: a scheduler adapting with
        // another registry's mapping must not exist at all.
        validate_mapping_binding(&mapping, registry)?;
        Ok(Self {
            worker: generator.worker(),
            mapping,
            seed,
            proto_cap: validate_proto_cap(proto_cap)?,
            protos: Default::default(),
            poisoned: Default::default(),
            served: Default::default(),
        })
    }

    /// Generate + decorate the 3x3 neighbourhood around
    /// `(cx, cz)` (centre index 4, vanilla FEATURES order) and
    /// adapt the centre. Neighbours stay cached with their
    /// feature writes; an already-decorated centre is adapted
    /// as-is, never decorated twice.
    ///
    /// Failure is cache-preserving: protos already taken out of
    /// the cache are put back on every error path (neighbour
    /// generation, slot mismatch, decorate), never dropped --
    /// dropping them silently lost earlier centres' feature
    /// writes into those neighbours and a retry regenerated
    /// clean protos that no longer matched the served world.
    /// A decorate error keeps the vendor's partial writes in
    /// the restored region; if the centre is still undecorated
    /// it is poisoned and any retry is refused
    /// (`decorate_poison_error`) rather than double-applying
    /// features. An adapt error is different: the centre is
    /// already decorated and cached, so a retry re-adapts
    /// as-is and never re-decorates.
    #[allow(dead_code)] // parked, see header
    fn generate_center(
        &mut self,
        cx: i32,
        cz: i32,
    ) -> Result<AdaptedChunk, String> {
        if self.poisoned.contains(&(cx, cz)) {
            return Err(decorate_poison_error((cx, cz)));
        }
        let keys = region_keys(cx, cz)?;
        let missing =
            keys.iter().filter(|key| !self.protos.contains_key(key)).count();
        let over = (self.protos.len() + missing)
            .saturating_sub(self.proto_cap);
        if over > 0 {
            evict_served_protos(
                &mut self.protos,
                &mut self.served,
                &keys,
                (cx, cz),
                over,
            );
        }
        ensure_proto_capacity(
            self.protos.len(),
            missing,
            self.proto_cap,
            (cx, cz),
        )?;
        let mut region: Vec<
            velors_world::worldgen::generator::ProtoChunk,
        > = Vec::with_capacity(9);
        for key in keys {
            let proto = match self.protos.remove(&key) {
                Some(proto) => proto,
                None => match self.worker.generate_proto(
                    velors_core::position::ChunkPos::new(
                        key.0, key.1,
                    ),
                ) {
                    Ok(proto) => proto,
                    Err(e) => {
                        restore_region(
                            &mut self.protos,
                            &keys[..region.len()],
                            region,
                        );
                        return Err(e.to_string());
                    }
                },
            };
            region.push(proto);
        }
        // Slot integrity: decorate assumes row-major slots
        // around the centre; a cached proto whose own position
        // disagrees with its slot would take/receive feature
        // writes for the wrong chunk. Fail closed, cache intact.
        for (key, proto) in keys.iter().zip(&region) {
            let pos = proto.position();
            if (pos.x, pos.z) != *key {
                let err = format!(
                    "3x3 slot ({}, {}) holds proto for ({}, {})",
                    key.0, key.1, pos.x, pos.z
                );
                restore_region(&mut self.protos, &keys, region);
                return Err(err);
            }
        }
        let mut region: [_; 9] = match region.try_into() {
            Ok(region) => region,
            Err(region) => {
                restore_region(&mut self.protos, &keys, region);
                return Err("3x3 region".to_string());
            }
        };
        if !region[4].is_decorated() {
            if let Err(e) = self.worker.decorate(&mut region) {
                // Partial writes stay in the restored region.
                // Poison only a still-undecorated centre: if
                // the vendor marked it decorated before
                // failing, a retry adapts as-is and is safe.
                if !region[4].is_decorated() {
                    self.poisoned.insert((cx, cz));
                }
                restore_region(&mut self.protos, &keys, region);
                return Err(e.to_string());
            }
        }
        let adapted =
            adapt_proto_chunk(&region[4], &self.mapping, self.seed);
        restore_region(&mut self.protos, &keys, region);
        if adapted.is_ok() {
            self.served.insert((cx, cz));
        }
        adapted
    }
}

/// A Bedrock dimension id the flip can actually bind
/// (0 overworld, 1 nether, 2 end), checked through the single
/// owner (`velors_core::dimension::Dimension::from_bedrock_id`)
/// rather than a restated id table. `load_wholesale` runs this
/// before touching disk or promoting the one registry: an
/// unknown id used to fail only inside
/// `for_bedrock_dimension`, after the bundle load and the
/// process-lifetime registry leak, so one bad config value
/// poisoned the process against a corrected retry.
#[allow(dead_code)] // parked, see header
fn validate_bedrock_dimension(
    bedrock_dimension: i32,
) -> Result<i32, String> {
    velors_core::dimension::Dimension::from_bedrock_id(
        bedrock_dimension,
    )
    .map(|_| bedrock_dimension)
    .ok_or_else(|| {
        format!(
            "unknown Bedrock dimension id {bedrock_dimension}; refusing wholesale load before touching the bundle or promoting the registry"
        )
    })
}

/// Load the wholesale generator from a shipped bundle +
/// prepared resources (header lists 1+2+3): probe first
/// (missing files named, nothing half-loaded), promote the
/// registry to `&'static`, load `GeneratorData`, prove the
/// Java -> Bedrock mapping total over that registry + the
/// bundle's own biome names (refusing the load, census named,
/// if not), then bind the Bedrock dimension and hand the
/// proven table to the scheduler/adapter. Not called by
/// production yet -- see HONEST STATUS above.
#[allow(dead_code)] // parked flip prerequisite: no production caller yet (header)
fn load_wholesale(
    bundle_dir: &std::path::Path,
    resources_dir: &std::path::Path,
    seed: i64,
    bedrock_dimension: i32,
    structures: bool,
    proto_cap: usize,
) -> Result<WholesaleScheduler, String> {
    // Validate before touching disk/registry: a cap that can
    // never assemble a centre, or a dimension id Bedrock does
    // not have, must not half-load a bundle or promote the
    // one registry first (the leak cannot be undone, so a
    // late failure there poisons a corrected retry).
    let bedrock_dimension =
        validate_bedrock_dimension(bedrock_dimension)?;
    let proto_cap = validate_proto_cap(proto_cap)?;
    let missing = missing_bundle_files(bundle_dir);
    if !missing.is_empty() {
        return Err(format!(
            "missing worldgen bundle files in {}: {}",
            bundle_dir.display(),
            missing.join(", ")
        ));
    }
    let owned_registry =
        velors_world::level::data::load_registry(resources_dir)
            .map_err(|e| e.to_string())?;
    // Flags sizing before the leak (see
    // `validate_bundle_block_flags`): a bundle sized against
    // another registry must fail while a corrected retry can
    // still promote its own registry.
    validate_bundle_block_flags(bundle_dir, &owned_registry)?;
    // Official Geyser mappings, parsed and sized against the
    // owned registry before the leak for the same reason: a
    // bundle missing its mappings (or sized against another
    // registry) must fail while a corrected retry can still
    // promote its own registry.
    let geyser = load_geyser_mapping(bundle_dir)?;
    validate_geyser_mapping_len(&geyser, &owned_registry)?;
    let registry = leak_registry(owned_registry);
    let data =
        velors_world::worldgen::generator::GeneratorData::load_with_resources(
            bundle_dir,
            resources_dir,
            registry,
        )
    .map_err(|e| e.to_string())?;
    // Fact 3 gate at load, not per chunk: every state in the
    // promoted registry and every biome the bundle can emit
    // must strict-map to Bedrock 1.21.50, or no generator is
    // built at all.
    let mapping =
        build_mapping_table(registry, data.biome_names(), &geyser)
            .map_err(|audit| mapping_refusal_error(&audit))?;
    let generator =
        velors_world::worldgen::generator::OverworldGenerator::
            for_bedrock_dimension(data, seed, bedrock_dimension, structures)
            .map_err(|e| e.to_string())?;
    WholesaleScheduler::new(
        generator, registry, mapping, seed, proto_cap,
    )
}

/// Proto extras carried into the server's materialise path
/// (flip carry, 2026-12-19): block-entities and entities
/// converted to the same record shapes the Bedrock sidecar
/// extras use, so one drain applies loot/spawner/sign/
/// spawn records for either engine; structure starts as
/// (name, bbox min, bbox max) for the chunk source record.
pub(crate) struct WholesaleExtras {
    pub block_entities: Vec<crate::bedrock_sidecar::BlockEntity>,
    pub entities: Vec<crate::bedrock_sidecar::EntitySpawn>,
    pub structures: Vec<(String, [i32; 3], [i32; 3])>,
}

fn nbt_json(tag: &velors_core::nbt::Tag) -> serde_json::Value {
    use velors_core::nbt::Tag;
    match tag {
        Tag::End => serde_json::Value::Null,
        Tag::Byte(v) => serde_json::json!(*v),
        Tag::Short(v) => serde_json::json!(*v),
        Tag::Int(v) => serde_json::json!(*v),
        Tag::Long(v) => serde_json::json!(*v),
        Tag::Float(bits) => {
            let v = f32::from_bits(*bits);
            if v.is_finite() { serde_json::json!(v) }
            else { serde_json::Value::Null }
        }
        Tag::Double(bits) => {
            let v = f64::from_bits(*bits);
            if v.is_finite() { serde_json::json!(v) }
            else { serde_json::Value::Null }
        }
        Tag::ByteArray(v) => serde_json::json!(v),
        Tag::String(v) => {
            serde_json::json!(String::from_utf16_lossy(&v.0))
        }
        Tag::List(v) => {
            serde_json::Value::Array(v.iter().map(nbt_json).collect())
        }
        Tag::Compound(map) => compound_json(map),
        Tag::IntArray(v) => serde_json::json!(v),
        Tag::LongArray(v) => serde_json::json!(v),
    }
}

fn compound_json(
    map: &velors_core::nbt::Compound,
) -> serde_json::Value {
    serde_json::Value::Object(
        map.iter()
            .map(|(k, v)| {
                (String::from_utf16_lossy(&k.0), nbt_json(v))
            })
            .collect(),
    )
}

fn nbt_str<'a>(
    map: &'a velors_core::nbt::Compound,
    key: &str,
) -> Option<String> {
    use velors_core::nbt::CompoundExt;
    match map.get_str(key) {
        Some(velors_core::nbt::Tag::String(v)) => {
            Some(String::from_utf16_lossy(&v.0))
        }
        _ => None,
    }
}

/// Java text component (JSON string or plain) -> plain text
/// for sign lines / custom names the drain reads.
fn plain_text(raw: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
        if let Some(t) = v.get("text").and_then(|t| t.as_str()) {
            return t.to_string();
        }
        if let Some(t) = v.as_str() {
            return t.to_string();
        }
    }
    raw.to_string()
}

fn convert_block_entity(
    pos: [i32; 3],
    map: &velors_core::nbt::Compound,
) -> crate::bedrock_sidecar::BlockEntity {
    use velors_core::nbt::CompoundExt;
    let loot_table = nbt_str(map, "LootTable")
        .map(|t| {
            let t = t.strip_prefix("minecraft:")
                .unwrap_or(&t).to_string();
            if t.starts_with("loot_tables/") { t }
            else { format!("loot_tables/{t}") }
        })
        .unwrap_or_default();
    let loot_seed = map.get_str("LootTableSeed")
        .and_then(|t| t.as_i64());
    let mut data = compound_json(map);
    if let Some(obj) = data.as_object_mut() {
        // Spawner: Java SpawnData.entity.id -> the
        // SpawnData.identifier the drain reads.
        if let Some(id) = obj.get("SpawnData")
            .and_then(|d| d.get("entity"))
            .and_then(|e| e.get("id"))
            .and_then(|i| i.as_str())
            .map(str::to_string)
        {
            if let Some(sd) = obj.get_mut("SpawnData")
                .and_then(|d| d.as_object_mut())
            {
                sd.insert("identifier".into(),
                          serde_json::json!(id));
            }
        }
        // CustomName: Java JSON text -> plain.
        if let Some(name) = obj.get("CustomName")
            .and_then(|n| n.as_str()).map(plain_text)
        {
            obj.insert("CustomName".into(),
                       serde_json::json!(name));
        }
        // Sign: Java front_text.messages -> Text1..Text4.
        let messages: Vec<String> = obj.get("front_text")
            .and_then(|f| f.get("messages"))
            .and_then(|m| m.as_array())
            .map(|a| a.iter()
                .filter_map(|m| m.as_str().map(plain_text))
                .collect())
            .unwrap_or_default();
        for (i, line) in messages.iter().take(4).enumerate() {
            obj.insert(format!("Text{}", i + 1),
                       serde_json::json!(line));
        }
    }
    crate::bedrock_sidecar::BlockEntity {
        x: pos[0], y: pos[1], z: pos[2],
        loot_table,
        loot_seed,
        data_json: data.to_string(),
    }
}

fn convert_entity(
    map: &velors_core::nbt::Compound,
) -> Option<crate::bedrock_sidecar::EntitySpawn> {
    use velors_core::nbt::CompoundExt;
    let identifier = nbt_str(map, "id")?;
    let pos: Vec<f64> = map.get_str("Pos")
        .and_then(|t| t.as_list())
        .map(|l| l.iter()
            .filter_map(|t| t.as_f64()).collect())
        .unwrap_or_default();
    if pos.len() < 3 {
        return None;
    }
    let rot: Vec<f64> = map.get_str("Rotation")
        .and_then(|t| t.as_list())
        .map(|l| l.iter()
            .filter_map(|t| t.as_f64()).collect())
        .unwrap_or_default();
    let persistent = map.get_str("PersistenceRequired")
        .and_then(|t| t.as_bool()).unwrap_or(false);
    Some(crate::bedrock_sidecar::EntitySpawn {
        x: pos[0], y: pos[1], z: pos[2],
        yaw: rot.first().copied().unwrap_or(0.0) as f32,
        pitch: rot.get(1).copied().unwrap_or(0.0) as f32,
        identifier,
        event: String::new(),
        persistent,
        source: "velors".to_string(),
        one_in: 1,
        loot_table: nbt_str(map, "LootTable")
            .unwrap_or_default(),
        nbt_json: compound_json(map).to_string(),
    })
}

/// Production entry for the java (Velors) generation engine
/// (flip, 2026-12-19): lazily loads one wholesale scheduler
/// per Bedrock dimension from the fetched bundle + prepared
/// resources and generates centre chunks through the 3x3
/// scheduler + adapter. Mapping totality is proven at load
/// (`build_mapping_table` over the translated/substituted
/// audit); any load/generate failure is an `Err` the caller
/// logs loudly before falling back -- never a silent local
/// chunk under a java selection. Block-entity/entity NBT and
/// structure starts from the proto are carried in
/// `WholesaleExtras` for the caller's materialise drain.
pub(crate) struct VelorsWholesale {
    bundle_dir: std::path::PathBuf,
    resources_dir: std::path::PathBuf,
    seed: i64,
    structures: bool,
    schedulers: [std::sync::Mutex<Option<WholesaleScheduler>>; 3],
}

impl VelorsWholesale {
    pub(crate) fn new(
        bundle_dir: std::path::PathBuf,
        resources_dir: std::path::PathBuf,
        seed: i64,
        structures: bool,
    ) -> Self {
        Self {
            bundle_dir,
            resources_dir,
            seed,
            structures,
            schedulers: Default::default(),
        }
    }

    /// Generate one centre chunk for a Bedrock dimension.
    /// Returns the adapted chunk plus the proto extras
    /// (block-entities/entities/structure starts) converted
    /// for materialise.
    pub(crate) fn generate(
        &self,
        dim: i32,
        cx: i32,
        cz: i32,
    ) -> Result<(crate::worldgen::ChunkData, WholesaleExtras), String>
    {
        let slot = match dim {
            0 | 1 | 2 => dim as usize,
            other => {
                return Err(format!(
                    "dimension {other} has no Velors generator"
                ))
            }
        };
        let mut guard = self.schedulers[slot]
            .lock()
            .map_err(|_| "velors scheduler lock poisoned".to_string())?;
        if guard.is_none() {
            *guard = Some(load_wholesale(
                &self.bundle_dir,
                &self.resources_dir,
                self.seed,
                dim,
                self.structures,
                512,
            )?);
        }
        let adapted = guard
            .as_mut()
            .expect("scheduler just loaded")
            .generate_center(cx, cz)?;
        Ok((adapted.data, WholesaleExtras {
            block_entities: adapted.block_entities.iter()
                .map(|(pos, map)| convert_block_entity(*pos, map))
                .collect(),
            entities: adapted.entities.iter()
                .filter_map(convert_entity)
                .collect(),
            structures: adapted.structures,
        }))
    }
}


#[cfg(test)]
mod wholesale_carry_tests {
    use super::*;
    use velors_core::nbt::Tag;

    fn compound(
        entries: Vec<(&str, Tag)>,
    ) -> velors_core::nbt::Compound {
        entries.into_iter()
            .map(|(k, v)| (k.into(), v)).collect()
    }

    #[test]
    fn chest_loot_table_and_seed_carry() {
        let be = convert_block_entity([3, 64, -5], &compound(vec![
            ("id", Tag::String("minecraft:chest".into())),
            ("LootTable", Tag::String(
                "minecraft:chests/simple_dungeon".into())),
            ("LootTableSeed", Tag::Long(42)),
        ]));
        assert_eq!((be.x, be.y, be.z), (3, 64, -5));
        assert_eq!(be.loot_table,
                   "loot_tables/chests/simple_dungeon");
        assert_eq!(be.loot_seed, Some(42));
    }

    #[test]
    fn spawner_and_sign_keys_translate() {
        let be = convert_block_entity([0, 30, 0], &compound(vec![
            ("SpawnData", Tag::compound(vec![
                ("entity", Tag::compound(vec![
                    ("id", Tag::String(
                        "minecraft:zombie".into())),
                ])),
            ])),
            ("front_text", Tag::compound(vec![
                ("messages", Tag::List(vec![
                    Tag::String(
                        "{\"text\":\"hello\" }".into()),
                    Tag::String("plain".into()),
                ])),
            ])),
        ]));
        let data: serde_json::Value =
            serde_json::from_str(&be.data_json).unwrap();
        assert_eq!(data["SpawnData"]["identifier"],
                   "minecraft:zombie");
        assert_eq!(data["Text1"], "hello");
        assert_eq!(data["Text2"], "plain");
    }

    #[test]
    fn entity_pos_rotation_persistence_carry() {
        let ent = convert_entity(&compound(vec![
            ("id", Tag::String("minecraft:villager".into())),
            ("Pos", Tag::List(vec![
                Tag::Double(1.5f64.to_bits()),
                Tag::Double(64.0f64.to_bits()),
                Tag::Double((-2.5f64).to_bits()),
            ])),
            ("Rotation", Tag::List(vec![
                Tag::Float(90.0f32.to_bits()),
                Tag::Float(0.0f32.to_bits()),
            ])),
            ("PersistenceRequired", Tag::Byte(1)),
        ])).expect("entity converts");
        assert_eq!(ent.identifier, "minecraft:villager");
        assert_eq!((ent.x, ent.y, ent.z), (1.5, 64.0, -2.5));
        assert_eq!(ent.yaw, 90.0);
        assert!(ent.persistent);
        // No Pos -> no spawn record, never a fabricated one.
        assert!(convert_entity(&compound(vec![
            ("id", Tag::String("minecraft:pig".into())),
        ])).is_none());
    }
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;

    const ALL_TRUE: AdoptionFacts = AdoptionFacts {
        bundle_shipped: true,
        java_registry_available: true,
        content_pinned_to_target: true,
        protochunk_adapter_sole: true,
        neighbourhood_scheduler: true,
        replaces_live_pipeline: true,
        bds_diff_passed: true,
    };

    #[test]
    fn bundle_probe_names_every_missing_file() {
        // No bundle ships in this repo today: the probe must
        // name all eleven required files, never a subset.
        let missing = missing_bundle_files(
            std::path::Path::new("/nonexistent-velors-bundle"));
        assert_eq!(missing, REQUIRED_BUNDLE_FILES.to_vec());
        assert!(!MappingAudit::default().is_total());
    }

    #[test]
    fn version_mismatch_is_the_recorded_one() {
        assert_eq!(VENDORED_JAVA_VERSION, "26.3");
        assert_eq!(VENDORED_JAVA_PROTOCOL, 777);
        assert_eq!(TARGET_BEDROCK_VERSION, "1.21.50");
        assert_eq!(TARGET_BEDROCK_PROTOCOL, 766);
        assert_ne!(VENDORED_JAVA_PROTOCOL, TARGET_BEDROCK_PROTOCOL);
    }

    #[test]
    fn current_facts_are_blocked_and_live_pipeline_owns() {
        // Each recorded fact is false by name: flipping any one
        // without proving it (header list 1-7) fails here first.
        assert!(!CURRENT_FACTS.bundle_shipped);
        assert!(!CURRENT_FACTS.java_registry_available);
        assert!(!CURRENT_FACTS.content_pinned_to_target);
        assert!(!CURRENT_FACTS.protochunk_adapter_sole);
        assert!(!CURRENT_FACTS.neighbourhood_scheduler);
        assert!(!CURRENT_FACTS.replaces_live_pipeline);
        assert!(!CURRENT_FACTS.bds_diff_passed);
        assert_eq!(verdict(CURRENT_FACTS), Verdict::BlockedDeleteDuplicate);
        assert_eq!(owner(CURRENT_FACTS), GeneratorOwner::LiveBedrockPipeline);
        assert_eq!(SOLE_OWNER, GeneratorOwner::LiveBedrockPipeline);
        // Every requirement is missing today, none silently met.
        let all_bits = ALL_REQUIREMENTS.iter().fold(0u16, |m, r| m | r.bit());
        assert_eq!(missing_mask(CURRENT_FACTS), all_bits);
        assert_eq!(all_bits, 0b111_1111);
    }

    #[test]
    fn all_facts_proven_is_the_only_wholesale_path() {
        assert_eq!(missing_mask(ALL_TRUE), 0);
        assert_eq!(verdict(ALL_TRUE), Verdict::WholesaleOnly);
        assert_eq!(
            owner(ALL_TRUE),
            GeneratorOwner::VendoredVelorsWholesale
        );
    }

    #[test]
    fn any_single_blocker_keeps_it_blocked_with_exact_bit() {
        let cases = [
            (
                AdoptionFacts { bundle_shipped: false, ..ALL_TRUE },
                FlipRequirement::BundleShipped,
            ),
            (
                AdoptionFacts { java_registry_available: false, ..ALL_TRUE },
                FlipRequirement::JavaRegistryAvailable,
            ),
            (
                AdoptionFacts { content_pinned_to_target: false, ..ALL_TRUE },
                FlipRequirement::ContentPinnedToTarget,
            ),
            (
                AdoptionFacts { protochunk_adapter_sole: false, ..ALL_TRUE },
                FlipRequirement::ProtoChunkAdapterSole,
            ),
            (
                AdoptionFacts { neighbourhood_scheduler: false, ..ALL_TRUE },
                FlipRequirement::NeighbourhoodScheduler,
            ),
            (
                AdoptionFacts { replaces_live_pipeline: false, ..ALL_TRUE },
                FlipRequirement::ReplacesLivePipeline,
            ),
            (
                AdoptionFacts { bds_diff_passed: false, ..ALL_TRUE },
                FlipRequirement::BdsDiffPassed,
            ),
        ];
        for (facts, requirement) in cases {
            assert_eq!(verdict(facts), Verdict::BlockedDeleteDuplicate);
            assert_eq!(owner(facts), GeneratorOwner::LiveBedrockPipeline);
            assert_eq!(missing_mask(facts), requirement.bit());
        }
    }

    #[test]
    fn exhaustive_truth_table_only_all_true_unblocks() {
        // All 2^7 fact combinations: missing_mask is exactly
        // the complement of the proven bits, and verdict/owner
        // flip only at all-true. No partial combination — in
        // particular no single fact — unblocks adoption.
        for proven in 0u16..128 {
            let facts = AdoptionFacts {
                bundle_shipped: proven & (1 << 0) != 0,
                java_registry_available: proven & (1 << 1) != 0,
                content_pinned_to_target: proven & (1 << 2) != 0,
                protochunk_adapter_sole: proven & (1 << 3) != 0,
                neighbourhood_scheduler: proven & (1 << 4) != 0,
                replaces_live_pipeline: proven & (1 << 5) != 0,
                bds_diff_passed: proven & (1 << 6) != 0,
            };
            assert_eq!(missing_mask(facts), !proven & 0b111_1111);
            // Derived views agree with the mask for every
            // combination: count, first-missing (flip order),
            // and each requirement's own is_met bit.
            assert_eq!(
                missing_count(facts),
                7 - proven.count_ones()
            );
            let expect_first = ALL_REQUIREMENTS
                .iter()
                .copied()
                .find(|r| missing_mask(facts) & r.bit() != 0);
            assert_eq!(first_missing(facts), expect_first);
            for (i, requirement) in
                ALL_REQUIREMENTS.iter().enumerate()
            {
                assert_eq!(
                    requirement.is_met(facts),
                    proven & (1u16 << i) != 0
                );
            }
            if proven == 0b111_1111 {
                assert_eq!(verdict(facts), Verdict::WholesaleOnly);
                assert_eq!(
                    owner(facts),
                    GeneratorOwner::VendoredVelorsWholesale
                );
            } else {
                assert_eq!(
                    verdict(facts),
                    Verdict::BlockedDeleteDuplicate
                );
                assert_eq!(
                    owner(facts),
                    GeneratorOwner::LiveBedrockPipeline
                );
            }
        }
    }

    #[test]
    fn requirement_bits_and_names_are_unique_and_stable() {
        let mut seen_bits = 0u16;
        for (i, requirement) in ALL_REQUIREMENTS.iter().enumerate() {
            assert_eq!(requirement.bit(), 1u16 << i);
            assert_eq!(seen_bits & requirement.bit(), 0);
            seen_bits |= requirement.bit();
            assert!(!requirement.name().is_empty());
        }
        assert_eq!(FlipRequirement::BundleShipped.name(), "bundle_shipped");
        assert_eq!(FlipRequirement::BdsDiffPassed.name(), "bds_diff_passed");
        // Every name exact, in flip order, none duplicated:
        // reports/panics keyed on these strings must not drift
        // from the AdoptionFacts field names they record.
        let names: Vec<&str> =
            ALL_REQUIREMENTS.iter().map(|r| r.name()).collect();
        assert_eq!(
            names,
            [
                "bundle_shipped",
                "java_registry_available",
                "content_pinned_to_target",
                "protochunk_adapter_sole",
                "neighbourhood_scheduler",
                "replaces_live_pipeline",
                "bds_diff_passed",
            ]
        );
        let mut deduped = names.clone();
        deduped.sort_unstable();
        deduped.dedup();
        assert_eq!(deduped.len(), names.len());
    }

    #[test]
    fn current_missing_views_name_every_blocker() {
        assert_eq!(missing_count(CURRENT_FACTS), 7);
        assert_eq!(
            first_missing(CURRENT_FACTS),
            Some(FlipRequirement::BundleShipped)
        );
        assert_eq!(missing_count(ALL_TRUE), 0);
        assert_eq!(first_missing(ALL_TRUE), None);
        // Proving facts in flip order advances first_missing
        // one step at a time; it never skips or sticks.
        let mut facts = CURRENT_FACTS;
        facts.bundle_shipped = true;
        assert_eq!(
            first_missing(facts),
            Some(FlipRequirement::JavaRegistryAvailable)
        );
        facts.java_registry_available = true;
        facts.content_pinned_to_target = true;
        facts.protochunk_adapter_sole = true;
        facts.neighbourhood_scheduler = true;
        facts.replaces_live_pipeline = true;
        assert_eq!(
            first_missing(facts),
            Some(FlipRequirement::BdsDiffPassed)
        );
        assert_eq!(missing_count(facts), 1);
        assert_eq!(verdict(facts), Verdict::BlockedDeleteDuplicate);
    }

    #[test]
    fn region_keys_are_row_major_centre_index_4() {
        assert_eq!(
            region_keys(10, -3).unwrap(),
            [
                (9, -4), (10, -4), (11, -4),
                (9, -3), (10, -3), (11, -3),
                (9, -2), (10, -2), (11, -2),
            ]
        );
        // i32-edge centres error by axis, never wrap/panic.
        assert!(region_keys(i32::MAX, 0).unwrap_err().contains('x'));
        assert!(region_keys(i32::MIN, 0).unwrap_err().contains('x'));
        assert!(region_keys(0, i32::MAX).unwrap_err().contains('z'));
        assert!(region_keys(0, i32::MIN).unwrap_err().contains('z'));
    }

    #[test]
    fn restore_region_puts_back_exactly_what_was_taken() {
        // Partial region (neighbour generation failed at slot
        // 5): only the assembled slots return, under their own
        // keys; unrelated cached neighbours are untouched.
        let keys = region_keys(0, 0).unwrap();
        let mut protos: std::collections::HashMap<(i32, i32), i32> =
            [((99, 99), 7)].into_iter().collect();
        restore_region(&mut protos, &keys[..5], [0, 1, 2, 3, 4]);
        assert_eq!(protos.len(), 6);
        for (i, key) in keys[..5].iter().enumerate() {
            assert_eq!(protos[key], i as i32);
        }
        assert_eq!(protos[&(99, 99)], 7);
        // Full region restores all nine slots.
        restore_region(&mut protos, &keys, 0..9);
        assert_eq!(protos.len(), 10);
        assert_eq!(protos[&keys[4]], 4);
        assert_eq!(protos[&keys[8]], 8);
    }

    #[test]
    fn proto_cap_must_hold_one_full_region() {
        for cap in [0, 1, 8] {
            let err = validate_proto_cap(cap).unwrap_err();
            assert!(err.contains("3x3"), "{err}");
        }
        assert_eq!(validate_proto_cap(9).unwrap(), 9);
        assert_eq!(validate_proto_cap(usize::MAX).unwrap(), usize::MAX);
    }

    #[test]
    fn proto_capacity_gate_is_exact_and_fail_closed() {
        // Exact fit assembles; one over refuses, naming centre
        // and numbers, before any proto leaves the cache.
        assert!(ensure_proto_capacity(0, 9, 9, (0, 0)).is_ok());
        assert!(ensure_proto_capacity(9, 0, 9, (0, 0)).is_ok());
        assert!(ensure_proto_capacity(5, 4, 9, (0, 0)).is_ok());
        let err = ensure_proto_capacity(5, 5, 9, (3, -2)).unwrap_err();
        // Exact message, not substrings: a collapsed wrapped
        // literal once left runs of spaces in this error
        // ("5 cached +              5 new", g3 snap-160107),
        // which substring checks only partly caught. Pin the
        // whole single-spaced string so that cannot return.
        assert_eq!(
            err,
            "proto cache cap 9 would be exceeded assembling centre (3, -2): 5 cached + 5 new; eviction needs persistence (header list 5), refusing to drop neighbour writes"
        );
        // Saturating: absurd counts refuse, never wrap to fit.
        assert!(
            ensure_proto_capacity(usize::MAX, 9, usize::MAX, (0, 0))
                .is_err()
        );
    }

    #[test]
    fn decorate_poison_error_names_centre_and_reason() {
        let err = decorate_poison_error((-4, 7));
        assert!(err.contains("(-4, 7)"), "{err}");
        assert!(err.contains("poisoned"), "{err}");
        assert!(err.contains("twice"), "{err}");
    }

    #[test]
    fn unknown_dimension_refused_before_bundle_or_registry() {
        // The three Bedrock ids bind; every other id is
        // refused by name, never guessed as the overworld.
        for id in [0, 1, 2] {
            assert_eq!(validate_bedrock_dimension(id).unwrap(), id);
        }
        for id in [-1, 3, i32::MIN, i32::MAX] {
            let err = validate_bedrock_dimension(id).unwrap_err();
            assert!(err.contains(&id.to_string()), "{err}");
        }
        // Ordering is the defect: with a nonexistent bundle
        // AND an unknown dimension, the dimension error wins,
        // proving refusal happens before the bundle probe --
        // and therefore before the registry leak a late
        // `for_bedrock_dimension` failure used to follow.
        let err = load_wholesale(
            std::path::Path::new("/nonexistent-velors-bundle"),
            std::path::Path::new("/nonexistent-velors-resources"),
            0,
            3,
            true,
            9,
        )
        .err()
        .expect("unknown dimension must refuse the load");
        assert!(err.contains("unknown Bedrock dimension id 3"), "{err}");
        assert!(!err.contains("missing worldgen bundle"), "{err}");
        // Facts stay honest: this slice proves no flip fact.
        assert!(!CURRENT_FACTS.bundle_shipped);
        assert_eq!(missing_count(CURRENT_FACTS), 7);
    }
}

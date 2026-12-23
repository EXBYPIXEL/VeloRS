//! Lane `generator_structures` — transitive-live design + adapter.
//!
//! # Status: pure cores LIVE, adapter + prep clusters test-only
//!
//! Output state (re-grep 2026-12-18 Tehran; no cargo in this lane,
//! snapshot owed): the pure cores of this file ARE on the
//! production stamp path — `structures::structure_decoration_step`
//! (`src/structures.rs:12914`) resolves step indices through
//! `step_name` (`:12931`), `structure_placement_order` (`:12949`)
//! calls `group_by_step` (`:12950`), `structure_references_chunk`
//! (`:12971`) calls `box_references_chunk` (`:12978`),
//! `stamp_structure_cells` (`:12988`) clips to
//! `writable_chunk_box` (`:12993`), and `stamp_structures`
//! (reached per decoration step via `apply_decoration_step` /
//! `OverworldStructures` `:13196`) evaluates `adapter_gate`
//! (`:13074`) over `generator_structures_contract()` (`:13019`)
//! on every chunk: while the contract is blocked the adapted
//! body stamps as sole authority; a satisfied contract panics
//! instead of double-stamping, forcing the integrator to replace
//! the body with [`apply_adapter_chunk`] in the same change. So
//! decoration-step order in live chunk generation is this
//! file's code; the horizontal references predicate and the
//! writable-box clip are `ChunkPos` adapters delegating to the
//! canonical `horizon_core::bounding_box::BoundingBox` owners
//! (`intersects_chunk` / `writable_chunk_box`, i64-exact/clamped
//! at the i32 edge) — the wrapping `chunk * 16` duplicates that
//! used to live here were deleted 2026-12-18, so this file no
//! longer re-derives either box. Those five cores are
//! `pub(crate)` with real production callers; nothing else in
//! this file is live.
//!
//! Caller-less clusters are demoted to
//! `#[cfg(all(test, feature = "g3-tests"))]` — no dead
//! production surface: (a) the adapter body
//! (`GeneratorStructures`, `apply_adapter_chunk`,
//! `AdapterOutcome`, `OverlayWorld`, start cache), NOT LIVE
//! because B2 (no 1.21-era Java bundle/registry/resources/
//! bindings) and B3 (no production `StartContext` sampler over
//! Bedrock terrain) are open — data blockers, not wiring gaps in
//! this file; (b) the B2/B3 prep cluster demoted 2026-12-18
//! (`bedrock_biome_snapshot` + biome-id resolvers,
//! `structure_biome_set`, `audit_structure_registry`,
//! `build_structure_registry`, `BedrockTerrainSampler`,
//! `BedrockStartContext` and friends): zero callers outside
//! this file (re-grep 2026-12-18), referenced only by each
//! other and this file's tests, so it no longer compiles into
//! production pretending to be a biome/start-context path.
//! Promoting either cluster back is part of the B2/B3 wiring
//! change, together with replacing the adapted stamp body.
//! The step-name table is single-owner: vendored `start::STEPS`,
//! re-exported as [`DECORATION_STEPS`], re-exported again at
//! `src/features.rs:1222`; `live48::decoration` reads it via
//! `features::` — no duplicate table. `apply_structures` stays
//! the sole structure authority until B2/B3 clear. Do not quote
//! the pure-core wiring as adapter liveness.
//!
//! The bundle probe (`BundleProbe` / `probe_bundle_dir` /
//! `cached_bundle_probe`, 2026-12-18 slice) is production
//! since the integrator slice the same day:
//! `structures::generator_structures_contract()` returns
//! `cached_bundle_probe().contract` (the per-chunk gate
//! evaluates the disk-derived era) and `server.rs` logs
//! `probe_bundle_dir(&bundle_dir).describe()` beside the
//! `live48::live` startup probe. The probe only derives the
//! era from disk state; every `*_supplied` flag stays false,
//! so the adapter gate stays blocked (B2/B3 open) and the
//! adapted stamp body remains the sole authority.
//!
//! Visibility pin (not liveness): `BundleContract` and
//! [`DECORATION_STEPS`] stay `pub` only because shared files
//! expose them publicly — `pub fn generator_structures_contract`
//! in `pub mod structures` (`src/structures.rs:13019`,
//! `src/lib.rs:239`) returns `BundleContract`, and
//! `src/features.rs:1222` `pub use`s `DECORATION_STEPS`;
//! `BundleEra` / `RingPolicy` / `BundleBlocker` stay `pub` as
//! its field/return types. Demoting any of them needs the
//! integrator to demote those shared-file surfaces in the same
//! change; this lane owns only this file.
//!
//! Audit 2026-12-16, probe slice 2026-12-18 — the contract the
//! gate evaluates was all-blocked by construction
//! (`BundleContract::default()` in `src/structures.rs`), a
//! tripwire, not proof any blocker was evaluated against real
//! inputs. [`probe_bundle_dir`] / [`cached_bundle_probe`] now
//! derive the era from the actual disk state through the
//! generator lane's single-owner probe
//! (`live48::generator::missing_bundle_files`, the same probe
//! `live48::live` opens with): absent/incomplete files keep
//! [`BundleEra::Missing`] with the files named; a
//! complete-shaped bundle only proves presence, so it reads
//! [`BundleEra::Java26_3Unfiltered`] — the format
//! `GeneratorData::load` expects is 26.3-shaped and no 1.21
//! filter, load, registry/resources/bindings construction or
//! `StartContext` is proven by files existing, so every
//! `*_supplied` flag stays false and the gate stays blocked.
//! Nothing here fabricates a bundle or a context. The
//! integrator shared patch landed 2026-12-18 (contract from
//! the cached probe, startup log in `server.rs`, probe
//! cluster promoted out of its test-only cfg), so the
//! production gate evaluates the disk-derived era — still
//! blocked, because presence proves no load/registry/
//! context. The remaining fields are claims (`*_supplied` /
//! `*_accepted`, incl. the "proven" 1.21 filter era), not
//! verified facts.
//!
//! The module is mounted (`src/lib.rs:227` `pub mod live48;`,
//! `src/live48/mod.rs:69` `pub mod generator_structures;`) —
//! mounted is not live. Adapter-entry lane (2026-12-16): added
//! [`apply_adapter_chunk`] + [`adapter_gate`] + [`AdapterOutcome`]
//! as the single caller entry, so the integrator wires one call
//! instead of assembling references/placement/overlay by hand.
//! The gate is the anti-fake: while any blocker stands (today
//! B2/B3 at minimum) the entry returns
//! [`AdapterOutcome::Blocked`] having touched neither overlay,
//! context nor random — it stamps nothing, so a caller may then
//! run the adapted path as the chunk's sole authority, and the
//! two paths can never double-stamp. Only a satisfied contract
//! (real bundle + real `StartContext` supplied by the caller;
//! the fields remain claims, see audit above) reaches
//! `references` + `place_references_in_chunk` over
//! [`OverlayWorld`]. No cargo was run for this lane; tests at
//! the bottom are unexecuted here.
//!
//! # Caller wiring (gate done in `src/structures.rs`; adapter
//! # entry still for the integrator when B2/B3 inputs exist)
//!
//! Flip `generator_structures_contract()` to a real contract and
//! replace the adapted `apply_structures` body with this entry,
//! built once (bundle/registry/resources/bindings are B2
//! inputs):
//!
//! ```ignore
//! // once, when B2 inputs exist:
//! static ADAPTER: OnceLock<GeneratorStructures> = OnceLock::new();
//! let contract = BundleContract { era: BundleEra::Pinned121Era,
//!     structure_registry_supplied: true, /* …all true only when
//!     actually supplied… */ production_caller_wired: true };
//! match apply_adapter_chunk(adapter, &contract, &mut start_context,
//!         overlay, java_registry, &solid_render, &mut random,
//!         decoration_seed, ChunkPos::new(cx, cz), MIN_Y,
//!         MAX_Y - MIN_Y + 1, SEA_LEVEL, seed, &mut place_feature) {
//!     AdapterOutcome::Blocked { .. } => { /* stamped nothing:
//!         run the adapted apply_structures body as sole path */ }
//!     AdapterOutcome::Placed { report, untranslated_writes, .. } => {
//!         // adapter stamped (possibly partially on errors):
//!         // do NOT also run the adapted body for this chunk;
//!         // surface report.errors / untranslated_writes.
//!     }
//! }
//! ```
//!
//! Until B2/B3 supply those inputs this snippet cannot be
//! instantiated honestly — that is the remaining work, in the
//! caller's files, not a reason to fake a bundle/context here.
//!
//! # Proof the vendored module cannot be called from `src/`
//!
//! Grep snapshot 2026-12-16 (Tehran), re-run at claim time:
//!
//! ```text
//! $ grep -n generator_structures crates/horizon-world/src/worldgen.rs
//! 47:mod generator_structures;
//! 48:pub(crate) use generator_structures::tag_json;
//! $ grep -rn generator_structures src/          # before this file
//! src/structures.rs:8794:// generator_structures.rs (LGPL-3.0-or-later, …)
//! $ grep -rn "generator_structures::" crates/horizon-world/src
//! crates/horizon-world/src/worldgen/generator.rs:27:    generator_structures::Starts,
//! crates/horizon-world/src/worldgen/generator.rs:413:    pub(super) structures: Option<…::StructureState>,
//! crates/horizon-world/src/worldgen/generator.rs:817:    …::StructureState::new(&pipeline.data, &possible, rings)?;
//! crates/horizon-world/src/worldgen/generator.rs:856:    fn placement_structures(…)
//! crates/horizon-world/src/worldgen/generator_decoration.rs:411:  structures: Option<&…::StructureState>,
//! crates/horizon-world/src/worldgen/structure/monument.rs:1509:  generator_structures::read_saved_start,
//! crates/horizon-world/src/worldgen/structure/saved_legacy.rs:102: …::read_saved_start,
//! crates/horizon-world/src/worldgen/structure/saved_templates.rs:37/194: …
//! … (every caller is inside the `horizon-world` crate itself)
//! ```
//!
//! It is doubly sealed: the module is private (`mod generator_structures;`,
//! `worldgen.rs:47`; the only re-export, `tag_json`, is `pub(crate)`) *and*
//! its surface is `pub(super)` — `Starts` (`generator_structures.rs:32`),
//! `StructureState` (`:39`) and its methods `new` (`:362`),
//! `restrict_to` (`:416`), `ring_positions` (`:441`), `starts_at` (`:587`),
//! `cached_starts_at` (`:597`), `references` (`:1113`), `beardifier`
//! (`:1245`), `locate` (`:978`), `forget_starts` (`:581`) — with
//! `read_saved_start` also `pub(super)` (`:1322`) and `saved_piece_name` /
//! `tag_json` only `pub(crate)` (`:1412`/`:1424`). `pub(super)` means
//! "visible in `worldgen`", `pub(crate)` means "visible in
//! `horizon-world`"; `src/` is a different crate (`pocketrust`), so
//! `horizon_world::worldgen::generator_structures::StructureState` is a
//! compile error (E0603), not a wiring option. This lane did not edit
//! `crates/` to change that (see the proposal below).
//!
//! # What the vendored module actually does (2,866 lines)
//!
//! STRUCTURE_STARTS / STRUCTURE_REFERENCES for the chunk generator
//! (`generator_structures.rs:1`): it owns the `StructureRegistry`, the
//! template `StructureResources` and the `FeatureBlockBindings`, filters
//! structure sets to those whose biomes intersect the dimension's possible
//! biomes, groups structures by decoration step, caches starts per chunk
//! behind sharded work locks (with contention helping), resolves
//! concentric-ring (stronghold) positions lazily, replaces generation
//! with saved starts from old chunks, trims pieces through a chunk
//! shaper, answers `references` over a 17×17 chunk window reordered by
//! vanilla's `LongOpenHashSet` iteration order, and exposes the
//! beardifier over those references. Placement itself is *not* here: the
//! decoration stage calls `place_in_chunk` per step
//! (`generator_decoration.rs:564`), and start creation delegates to
//! `structure::start::create_starts_with_saved`
//! (`generator_structures.rs:885`, plus `create_starts` at `:662` for the
//! saved-start fallback). That delegation is the seam this lane uses.
//!
//! # Route A (chosen): transitive-live via the public `structure::start` API
//!
//! `worldgen::structure` is public (`worldgen.rs`: `pub mod structure;`),
//! `structure::start` is public, and the two entry points that carry the
//! output-affecting behaviour are public functions:
//!
//! - `start::create_starts(registry, resources, bindings, context,
//!   possible_sets, rings, chunk) -> Vec<StructureStart>`
//!   (`structure/start.rs:1189`) — vanilla `ChunkGenerator.createStructures`
//!   for one chunk: placement checks, weighted set choice, jigsaw/legacy
//!   piece generation.
//! - `start::place_in_chunk(start, world, resources, blocks, random,
//!   chunk_box, place_feature)` (`structure/start.rs:1955`) — vanilla
//!   `StructureStart.placeInChunk` for pieces intersecting the writable
//!   box.
//! - `start::beardifier(registry, starts, chunk) -> Option<Beardifier>`
//!   (`structure/start.rs:1848`), `start::STEPS` (`:39`),
//!   `StructureRegistry::new` (`:375`-ish, public), `StructureDef::{name,
//!   biomes, step}` and `StructureStart::{structure, name, chunk, pieces,
//!   bounding_box}` are all public, as are `StructureResources::new`,
//!   `FeatureBlockBindings`, the `StartContext` / `JigsawContext` traits
//!   (`start.rs:1133`, `jigsaw.rs:883`), `FeatureWorld`
//!   (`feature.rs:30`), `PlacementContext` (`placement/context.rs:30`)
//!   and `legacy::SolidRender` (`structure/legacy.rs:200`).
//!
//! So the Bedrock side re-expresses only what `StructureState` *owned*
//! (set filtering, step grouping, the start cache, the 17×17 references
//! window, the per-step placement loop mirroring
//! `generator_decoration.rs:540-585`) and lets Horizon own start creation,
//! piece layout and placement. That is [`GeneratorStructures`] below.
//! [`OverlayWorld`] is the Bedrock boundary for `place_in_chunk`: a
//! `FeatureWorld + PlacementContext` over the live
//! `crate::worldgen::Overlay` (`(x, y, z) -> Bedrock runtime hash`),
//! translating Java `BlockStateId` ⇄ Bedrock runtime through the existing
//! strict translator (`registry::Registry::horizon_block_state_to_bedrock`
//! / `bedrock_runtime_to_horizon`). Untranslatable writes are counted and
//! refused, never silently stamped as stone (the `src/structures.rs`
//! template fallback stays that file's policy, not this one's).
//!
//! # What Route A does NOT make live (the honest blocked list)
//!
//! B1. **Caller (shared files, not this lane).** Mounting is done
//!     (see Status), but no production caller replaces/augments
//!     `OverworldStructures` in `src/structures.rs` /
//!     `src/worldgen.rs`. "No cargo" in this lane also means the code
//!     below is signature-reviewed against the vendored tree, not
//!     compile-proven here; the integrator's build is the proof.
//! B2. **The Java datapack bundle.** `StructureRegistry::new` needs the
//!     structure/set/pool JSON maps plus a biome-tag resolver;
//!     `StructureResources::new` needs a `&'static` Java `BlockRegistry`,
//!     `StateTransforms`, a template directory of gzip-NBT
//!     `structure/<ns>/<path>.nbt`, processor lists and block tags;
//!     `FeatureBlockBindings` needs the same Java registry with its
//!     tag/property bindings. None of that bundle is in this repo or the
//!     APK (`datapacks/` holds only a README; `data/` holds Bedrock
//!     templates/registries; every Java `BlockRegistry` built in
//!     `src/` is a small synthetic `from_nbt` registry for feature
//!     lanes, and the one `StructureRegistry::new` in
//!     `src/structures.rs` (`horizon_structure_set`) is a synthetic
//!     one-set registry with zero structure entries, for placement
//!     math only; the only `OverworldGenerator` /
//!     `GeneratorData::load` mentions in `src/` are the "NOT what runs
//!     here" comment in `src/dimensions.rs:49-51` and sibling live48
//!     lane docs). Vendored Horizon is also Java 26.3-shaped, while this
//!     server targets Bedrock 1.21.50: a 26.3 bundle would generate
//!     post-1.21 structures/blocks with no Bedrock runtime id. The
//!     integrator must ship/pin a 1.21-era bundle (or a proven filter)
//!     before any constructor here can be fed real data.
//!     [`build_structure_registry`] is the prep seam (test-only
//!     until B2 wiring, see Status): it builds the
//!     registry from caller-supplied structure/set/pool JSON maps
//!     paired with the snapshot biome resolver and audits the result
//!     (empty-biome structures and jigsaw structures whose
//!     `start_pool` was not supplied named, never hidden), but it ships no
//!     bundle data and refuses empty maps, so today it can only
//!     report the bundle missing. `resources`/`bindings` remain
//!     caller-built parameters; this file builds neither.
//! B3. **`StartContext` over Bedrock terrain.** `create_starts` needs a
//!     caller `StartContext`: seed, sea level, min/max Y, base heights
//!     and base columns per heightmap kind, noise columns, snow
//!     temperature, `WorldGenerationContext`, and noise biomes at quart
//!     positions as Horizon `BiomeId`s, with a valid-biome set. The
//!     Bedrock→Horizon `BiomeId` map sub-gap is now closed in this
//!     file from existing tree data ([`bedrock_biome_snapshot`] and
//!     friends, over the single-owner `BEDROCK_BIOME_IDS` table), and
//!     [`structure_biome_set`] mirrors the vendored biome-set resolver
//!     so a `StructureRegistry` can be built against that snapshot.
//!     What remains open: no quart climate sampler wired to structure
//!     starts, no heightmap-opacity base column, and no biome-tag data
//!     in the tree (tags are caller-supplied to the resolver; a
//!     `#minecraft:has_structure/…` set resolves empty until real tag
//!     data lands — never fabricated here). The sampler-independent
//!     cores are prepped below (`horizon_core::biome::noise_quart_at_block`,
//!     [`column_has_valid_biome_with`], [`first_free_height`],
//!     [`noise_biome_from_bedrock`]) mirroring the vendored
//!     `StructureQueries` shapes, so the integrator supplies only the
//!     actual climate/opacity sampling. [`BedrockStartContext`]
//!     (test-only until B3 wiring, see Status) implements the
//!     trait over a caller [`BedrockTerrainSampler`]
//!     (snapshot-id pairing, unknown/failed biome samples recorded,
//!     never fabricated), but no production sampler exists yet, so
//!     B3 stays open until the integrator supplies real terrain
//!     sampling; faking it (constant biome/height) would generate
//!     wrong starts.
//! B4. **Concentric rings.** `create_starts` takes `&Rings`; with an
//!     empty map, ring-placed sets (stronghold) never start. Upstream
//!     computes them in the private `RingWork` (`generator_structures.rs:85`)
//!     from `StructureRegistry::ring_searches` (public, `start.rs:620`)
//!     + `stronghold::RingSearch::find` over noise biomes — reimplementable
//!     in principle, but it needs B3's biome source and the lazy/partial
//!     resolution semantics (nearby-only vs full table, exclusion-zone
//!     reach) are easy to get subtly wrong. [`GeneratorStructures`]
//!     accepts injected `Rings` and defaults to empty = no ring starts,
//!     documented, not hidden. (The live stronghold path in
//!     `src/structures.rs` already calls Horizon's ring search directly;
//!     replacing it is the caller's decision under B1.)
//! B5. **Saved starts, trimming, `may_start`.**
//!     `create_starts_with_saved`, `trim_starts`, `try_generate` and
//!     `may_start` are `pub(crate)` (`start.rs:1215/1292/1345/1366`), and
//!     `read_saved_start` is `pub(super)`. So Route A always generates
//!     fresh starts: old-chunk saved starts cannot replace generation,
//!     a chunk shaper cannot trim pieces, and `may_start` answers are
//!     not reproduced. [`GeneratorStructures::locate`] now mirrors
//!     upstream's ring/sector search over the public placement API,
//!     but without the `may_start` pre-check it builds candidate
//!     chunks' starts where upstream would skip them (same answer,
//!     more work; old chunks are not special-cased). Persistence of starts
//!     (`StructureStart::save` is public) has no Bedrock-side store wired
//!     here either. Worlds generated before this lands would regenerate
//!     starts from seed — same layout only if B2/B3 data matches.
//! B6. **Reference ordering — RESOLVED (lane group D).** Upstream
//!     reorders each structure's references by
//!     `long_set::iteration_order` (vanilla `LongOpenHashSet`
//!     order; vendored `generator_structures.rs` `references`).
//!     The vendored module was private, so this adapter kept scan
//!     order; the blocker was visibility and is now cleared at
//!     the owner by the narrow re-export
//!     `long_set_iteration_order` in
//!     `crates/horizon-world/src/worldgen.rs`, delegated through
//!     `crate::live48::long_set` (no copied algorithm).
//!     [`GeneratorStructures::references`] now reorders each
//!     structure's starts within their own slots exactly as
//!     upstream does, so B6 is retired from [`BundleContract`]
//!     below — it is no longer a divergence to accept. This does
//!     not make the module live: B1/B2/B3 still stand.
//! B7. **Side channels `Overlay` cannot carry.** `Overlay` is
//!     `(x, y, z) -> i32` runtime hashes: no block entities, loot tables,
//!     spawner configuration, beehive occupants, end-gateway exits,
//!     entities or POI. `place_in_chunk` asks for those through
//!     `PlacementContext` (`set_block_entity_loot_table`,
//!     `configure_spawner`, `store_beehive_occupants`,
//!     `configure_end_gateway`, …); [`OverlayWorld`] inherits the trait
//!     defaults (no-op / `Unavailable`) and counts nothing it cannot
//!     see. Chest loot, trial/vault state, villagers and similar must be
//!     side-channeled by the integrator (as `src/structures.rs` records
//!     do today) or they are silently absent — a further reason this is
//!     not a drop-in replacement for the live path. Likewise
//!     `SolidRender` (tree-blocks table) is `pub(crate)` on the bindings,
//!     so the caller must supply `&dyn SolidRender`;
//!     [`SolidRenderByName`] is an explicit approximation, not the
//!     vanilla `isSolidRender` table.
//! B8. **Concurrency.** Upstream's `StartCache` + sharded `ChunkWork`
//!     build each chunk's starts once and let neighbours help instead of
//!     queueing. The cache below now mirrors upstream `StartCache`
//!     (vendored `:179-296`): 64 `RwLock` shards, two generations per
//!     shard, bounded at 262,144 cached chunks / 2,048 start-holding
//!     chunks, old-generation hits promoted back to new, first build
//!     wins. What remains divergent is `ChunkWork`: builds happen
//!     outside any lock, so two workers can still build the same chunk
//!     twice (wasted work, and the dropped duplicate's pieces are not
//!     guaranteed identical), though every caller then sees the one
//!     cached start set. Still not vanilla-grade under parallel chunk
//!     generation. `forget_starts` mirrors upstream's cache clear.
//!
//! Pass 4 adds [`BundleContract`]: a pure, testable checklist of the
//! B1–B8 blockers above (B6 resolved, see above). It supplies no bundle, wires no caller and
//! proves nothing about chunk generation; it only stops an integrator
//! from mistaking "the adapter type exists" for "the prerequisites
//! are met". Even a satisfied contract is not a live/vanilla claim —
//! that still needs the integrator's build, a BDS 1.21.50 diff and
//! EXBY's phone test.
//!
//! # Route B (rejected): transitive via the public generator API
//!
//! `worldgen::generator` is public and `OverworldGenerator` reaches
//! `StructureState` internally (`generator.rs:817`, references at
//! `:1179`, beardifier at `:1242`, decoration placement via
//! `generator_decoration.rs:564`). Rejected for the reasons already
//! recorded by the sibling `generator` / `generator_decoration` lanes:
//! the prepared Java bundle is not on this disk, output is Java-shaped
//! `ProtoChunk`s, adoption is all-or-nothing wholesale replacement of
//! the live Bedrock pipeline, and the content version (Java 26.3) does
//! not match the Bedrock 1.21.50 target. Offline oracle only.
//!
//! # Route C (proposal only, NOT applied): vendored visibility change
//!
//! If EXBY/coordinator ever wants `StructureState` itself callable, the
//! minimal diff is in `VISIBILITY_PROPOSAL` (test-only below). It is a proposal for a
//! `crates/`-owning lane, not done here — and it is necessary but not
//! sufficient: `StructureState::new` still needs `Arc<GeneratorData>`
//! (whose structure fields are crate-internal and `None` without the
//! B2 bundle), a `StartContext` (B3), and its `references`/`starts_at`
//! would still return Java-shaped starts needing the B7 boundary.
//! Visibility alone buys a callable constructor that returns `Ok(None)`
//! on this disk.
//!
//! # Integration checklist for the coordinator (shared files, not done)
//!
//! 1. Ship/pin the 1.21-era structure bundle + Java registry (B2) and
//!    decide the post-1.21 filter; build `StructureRegistry`,
//!    `StructureResources`, `FeatureBlockBindings<'static>` once.
//! 2. Implement `StartContext` over the live generator (B3) and ring
//!    resolution (B4), or accept empty rings explicitly.
//! 3. Wire the caller through [`apply_adapter_chunk`] (mounted
//!    already; snippet in the Status section) behind a flag,
//!    side-channel block
//!    entities/loot/entities (B7), then diff against BDS 1.21.50 and
//!    EXBY's phone test before deleting any adapted logic in
//!    `src/structures.rs`. Internal tests passing is not the claim.
//!
//! Attribution: the set-filtering, step-grouping, references-window and
//! per-step placement shapes below are adapted from Horizon
//! `crates/horizon-world/src/worldgen/generator_structures.rs` and
//! `generator_decoration.rs` (LGPL-3.0-or-later, see NOTICE.md),
//! harmonised to the public `structure::start` boundary; not a verbatim
//! transplant, and the divergences are B5/B8 above (B6 resolved).

#[cfg(all(test, feature = "g3-tests"))]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(all(test, feature = "g3-tests"))]
use std::collections::HashMap;
#[cfg(all(test, feature = "g3-tests"))]
use std::sync::{Arc, RwLock};

use horizon_core::bounding_box::BoundingBox;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_core::density::Beardifier;
use horizon_core::position::ChunkPos;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_core::random::{RandomSource, WorldgenRandom, XoroshiroRandom};
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::registry::{BlockRegistry, BlockStateId};
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::biome::{BEDROCK_BIOME_IDS, BiomeId};
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::block_feature::FeatureBlockBindings;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::feature::FeatureWorld;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::heightmap::HeightmapType;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::anchor::WorldGenerationContext;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::placement::{PlacementContext, PlacementQueryError};
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::structure::legacy::SolidRender;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::structure::jigsaw::JigsawContext;
use horizon_world::worldgen::structure::start::STEPS;
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::structure::start::{
    NoiseColumn, NoiseColumnTarget, StartContext, StructureRegistry,
};
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::structure::start::{
    beardifier, create_starts, place_in_chunk, Rings, StructureStart,
};
#[cfg(all(test, feature = "g3-tests"))]
use horizon_world::worldgen::structure::StructureResources;

/// Route C proposal text (see module docs). Not applied anywhere;
/// test-only so no dead production surface remains.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) const VISIBILITY_PROPOSAL: &str = "\
crates/horizon-world/src/worldgen.rs:
- mod generator_structures;
- pub(crate) use generator_structures::tag_json;
+ pub mod generator_structures;
+ pub use generator_structures::tag_json;
crates/horizon-world/src/worldgen/generator_structures.rs:
- pub(super) type Starts / pub(super) struct StructureState / pub(super) fn …
+ pub type Starts / pub struct StructureState / pub fn …
(necessary, not sufficient: still needs GeneratorData bundle + StartContext)";

/// Which Java datapack bundle the integrator can actually feed the
/// constructors below (B2). The vendored Horizon tree is Java
/// 26.3-shaped and this server targets Bedrock 1.21.50, so an
/// unfiltered 26.3 bundle is a blocker, not a shortcut: it would
/// generate post-1.21 structures/blocks with no Bedrock runtime id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BundleEra {
    /// No structure/set/pool JSON, templates or Java registry on
    /// disk — the state of this repo today.
    #[default]
    Missing,
    /// A Java 26.3-shaped bundle with no proven 1.21 filter.
    Java26_3Unfiltered,
    /// A Java 26.3-shaped bundle behind a filter proven to drop
    /// every post-1.21 structure/block (proof is the integrator's;
    /// this type only records the claim).
    Java26_3WithProven121Filter,
    /// A bundle pinned to the 1.21 era.
    Pinned121Era,
}

/// How concentric-ring (stronghold) positions are provided (B4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RingPolicy {
    /// Nobody has decided; ring-placed sets silently never start.
    #[default]
    Undecided,
    /// The caller injects a resolved ring table via `set_rings`.
    InjectedTable,
    /// The caller explicitly accepts empty rings: no ring-placed
    /// set ever starts through this adapter.
    ExplicitlyEmptyNoRingStarts,
}

/// One unmet prerequisite from the B1–B8 list in the module docs
/// (B6, reference ordering, is resolved and has no variant).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BundleBlocker {
    /// B1: no production caller beside/behind `OverworldStructures`.
    NoProductionCaller,
    /// B2: bundle missing, or 26.3-shaped without a proven filter.
    BundleEra,
    /// B2: no `StructureRegistry` built from real bundle data.
    StructureRegistry,
    /// B2: no `StructureResources` (templates/processors/tags).
    StructureResources,
    /// B2: no `FeatureBlockBindings<'static>` over a Java registry.
    FeatureBindings,
    /// B3: no `StartContext` over Bedrock terrain (incl. the
    /// Bedrock→Horizon `BiomeId` map and quart climate sampler).
    StartContext,
    /// B4: ring policy undecided.
    RingPolicy,
    /// B5: saved-start/trim/`may_start`/locate divergence neither
    /// resolved nor explicitly accepted.
    SavedStartDivergence,
    /// B7: block-entity loot/spawner/beehive/gateway/entity/POI
    /// side channels (and a real `SolidRender` table) not supplied.
    SideChannels,
    /// B8: single-mutex cache / duplicate concurrent builds
    /// neither resolved nor explicitly accepted.
    ConcurrencyDivergence,
}

impl BundleBlocker {
    /// The module-doc blocker code (`"B1"` … `"B8"`).
    pub fn code(self) -> &'static str {
        match self {
            Self::NoProductionCaller => "B1",
            Self::BundleEra
            | Self::StructureRegistry
            | Self::StructureResources
            | Self::FeatureBindings => "B2",
            Self::StartContext => "B3",
            Self::RingPolicy => "B4",
            Self::SavedStartDivergence => "B5",
            Self::SideChannels => "B7",
            Self::ConcurrencyDivergence => "B8",
        }
    }
}

/// The bundle-blocker contract: every prerequisite an integrator
/// must meet before [`GeneratorStructures`] can be fed real data
/// and wired into chunk generation. The default is the honest
/// state of this repo — everything blocked. Filling every field
/// only means the prerequisites are *claimed* met; it is not a
/// live, vanilla or phone-proven claim (see module docs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BundleContract {
    pub era: BundleEra,
    pub structure_registry_supplied: bool,
    pub structure_resources_supplied: bool,
    pub feature_bindings_supplied: bool,
    pub start_context_supplied: bool,
    pub ring_policy: RingPolicy,
    pub saved_start_divergence_accepted: bool,
    pub side_channels_supplied: bool,
    pub concurrency_divergence_accepted: bool,
    pub production_caller_wired: bool,
}

impl BundleContract {
    /// Every unmet prerequisite, in B1–B8 order (B6 resolved).
    pub fn blockers(&self) -> Vec<BundleBlocker> {
        let mut out = Vec::new();
        if !self.production_caller_wired {
            out.push(BundleBlocker::NoProductionCaller);
        }
        if matches!(self.era, BundleEra::Missing | BundleEra::Java26_3Unfiltered) {
            out.push(BundleBlocker::BundleEra);
        }
        if !self.structure_registry_supplied {
            out.push(BundleBlocker::StructureRegistry);
        }
        if !self.structure_resources_supplied {
            out.push(BundleBlocker::StructureResources);
        }
        if !self.feature_bindings_supplied {
            out.push(BundleBlocker::FeatureBindings);
        }
        if !self.start_context_supplied {
            out.push(BundleBlocker::StartContext);
        }
        if self.ring_policy == RingPolicy::Undecided {
            out.push(BundleBlocker::RingPolicy);
        }
        if !self.saved_start_divergence_accepted {
            out.push(BundleBlocker::SavedStartDivergence);
        }
        if !self.side_channels_supplied {
            out.push(BundleBlocker::SideChannels);
        }
        if !self.concurrency_divergence_accepted {
            out.push(BundleBlocker::ConcurrencyDivergence);
        }
        out
    }

    /// True only when no blocker remains. Satisfied ≠ live: the
    /// integrator's build, a BDS 1.21.50 diff and EXBY's phone
    /// test are still the proof.
    pub fn is_satisfied(&self) -> bool {
        self.blockers().is_empty()
    }
}

/// Result of evaluating the bundle prerequisite against the
/// actual disk state (B2), through the generator lane's
/// single-owner probe. `contract` is derived, never claimed:
/// missing/incomplete files keep [`BundleEra::Missing`]; a
/// complete-shaped bundle proves presence only, so it reads
/// [`BundleEra::Java26_3Unfiltered`] with every `*_supplied`
/// flag still false — no load was attempted, no registry /
/// resources / bindings were built, and no `StartContext`
/// (B3) exists. Either way [`adapter_gate`] refuses and the
/// adapted structure path stays the chunk's sole authority.
/// Production: `structures::generator_structures_contract`
/// reads the cached probe's contract and `server.rs` logs
/// `probe_bundle_dir(..).describe()` at startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BundleProbe {
    /// Directory probed; `None` only for the env-cached probe
    /// when `BH_WORLGEN_BUNDLE` is unset (the `<data_dir>`
    /// default is the caller's to pass to [`probe_bundle_dir`];
    /// guessing it here could probe the wrong tree, and the
    /// safe direction is blocked).
    pub dir: Option<std::path::PathBuf>,
    /// Required bundle files absent or unusable, named by the
    /// generator lane's probe. Empty = complete-shaped only.
    pub missing_files: Vec<&'static str>,
    pub contract: BundleContract,
}

impl BundleProbe {
    /// One-line startup/gate log text, keyed to the same
    /// contract the gate evaluates so the text can never claim
    /// more than the gate allows.
    pub fn describe(&self) -> String {
        let dir = self.dir.as_ref().map_or_else(
            || "<BH_WORLGEN_BUNDLE unset>".to_string(),
            |dir| dir.display().to_string(),
        );
        if self.missing_files.is_empty() {
            format!(
                "generator_structures bundle complete-shaped at \
                 {dir} but Java 26.3 unfiltered and unloaded \
                 (B2/B3 open), adapted structures kept"
            )
        } else {
            format!(
                "generator_structures bundle missing {} ({dir}), \
                 adapted structures kept",
                self.missing_files.join(", ")
            )
        }
    }
}

/// Probe `dir` for the worldgen bundle and derive the honest
/// contract from what is actually there. Read-only: no load,
/// no registry promotion, nothing half-built.
pub(crate) fn probe_bundle_dir(dir: &std::path::Path) -> BundleProbe {
    let missing_files = super::generator::missing_bundle_files(dir);
    let era = if missing_files.is_empty() {
        BundleEra::Java26_3Unfiltered
    } else {
        BundleEra::Missing
    };
    BundleProbe {
        dir: Some(dir.to_path_buf()),
        missing_files,
        contract: BundleContract { era, ..BundleContract::default() },
    }
}

/// Process-cached probe of `BH_WORLGEN_BUNDLE` (the same env
/// the `live48::live` startup probe honours), so the per-chunk
/// gate in `stamp_structures` never touches the filesystem.
/// Unset env = every required file named missing, era
/// `Missing`: blocked is the safe direction, and a bundle
/// placed under `<data_dir>/worldgen-bundle` without the env
/// is reported by the caller's [`probe_bundle_dir`] startup
/// log instead of being guessed at here.
pub(crate) fn cached_bundle_probe() -> &'static BundleProbe {
    static PROBE: std::sync::OnceLock<BundleProbe> =
        std::sync::OnceLock::new();
    PROBE.get_or_init(|| match std::env::var_os("BH_WORLGEN_BUNDLE") {
        Some(dir) => probe_bundle_dir(std::path::Path::new(&dir)),
        None => BundleProbe {
            dir: None,
            missing_files:
                super::generator::REQUIRED_BUNDLE_FILES.to_vec(),
            contract: BundleContract::default(),
        },
    })
}

/// The starts one chunk owns, shared like upstream `Starts`
/// (`generator_structures.rs:32`).
#[cfg(all(test, feature = "g3-tests"))]
pub type Starts = Arc<Vec<Arc<StructureStart>>>;

/// Vendored bounds (`generator_structures.rs:179-186`): cached
/// chunks, start-holding chunks kept per generation, shards.
#[cfg(all(test, feature = "g3-tests"))]
const START_CACHE_LIMIT: usize = 262_144;
#[cfg(all(test, feature = "g3-tests"))]
const START_HELD_LIMIT: usize = 2_048;
#[cfg(all(test, feature = "g3-tests"))]
const START_SHARDS: usize = 64;

/// Shard of `key` among `shards` (a power of two) — vendored
/// `generator.rs:461` `shard_of`, copied formula (pub(super) there).
#[cfg(all(test, feature = "g3-tests"))]
fn start_shard_of(key: (i32, i32), shards: usize) -> usize {
    // The vendored formula assumes the production shard count
    // (64): with one shard `trailing_zeros` is 0 and the shift
    // would be 32, which panics on a `u32` in debug/test builds
    // (the unit tests below build a one-shard cache). One shard
    // has only one answer; return it instead of shifting.
    if shards <= 1 {
        return 0;
    }
    let hash = (key.0 as u32).wrapping_mul(0x9E37_79B9)
        ^ (key.1 as u32).wrapping_mul(0x85EB_CA6B);
    (hash >> (32 - shards.trailing_zeros())) as usize
}

#[cfg(all(test, feature = "g3-tests"))]
struct StartShard<V> {
    new: HashMap<(i32, i32), (V, bool)>,
    old: HashMap<(i32, i32), (V, bool)>,
    /// Entries in `new` holding at least one start.
    new_held: usize,
}

/// Manual impl: `#[derive(Default)]` would add an imperfect
/// `V: Default` bound even though every field defaults without
/// one (empty maps, zero count), breaking `RwLock::default()`
/// and `StartShard::default()` for non-`Default` values.
#[cfg(all(test, feature = "g3-tests"))]
impl<V> Default for StartShard<V> {
    fn default() -> Self {
        Self {
            new: HashMap::default(),
            old: HashMap::default(),
            new_held: 0,
        }
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl<V> StartShard<V> {
    fn take(&mut self, key: (i32, i32)) -> Option<(V, bool)> {
        if let Some(found) = self.new.remove(&key) {
            self.new_held -= usize::from(found.1);
            return Some(found);
        }
        self.old.remove(&key)
    }

    /// Put `key` (in neither generation) into `new`, rotating
    /// `new` to `old` first when either per-shard bound is full —
    /// vendored `StartShard::put` (`:220`), bounds parameterised
    /// so unit tests can exercise rotation without 262k entries.
    fn put(&mut self, key: (i32, i32), value: V, held: bool, limit: usize, held_limit: usize) {
        if self.new.len() >= limit || (held && self.new_held >= held_limit) {
            self.old = std::mem::take(&mut self.new);
            self.new_held = 0;
        }
        self.new_held += usize::from(held);
        self.new.insert(key, (value, held));
    }
}

/// Bounded two-generation sharded start cache, mirroring vendored
/// `StartCache` (`:199-296`) so a long-lived adapter cannot grow
/// without bound the way the previous single `Mutex<HashMap>` did
/// (upstream's comment: ~6,000 held starts ≈ 400 MB). Generic over
/// the value so rotation/promotion are unit-testable without a
/// bundle; production instantiates it with [`Starts`], `held` =
/// non-empty. Poisoned locks are recovered (`into_inner`), not
/// unwrapped as upstream does, so one panicking worker cannot
/// wedge every later chunk.
#[cfg(all(test, feature = "g3-tests"))]
struct StartCache<V> {
    shards: Box<[RwLock<StartShard<V>>]>,
    /// Per-shard bounds (vendored totals / [`START_SHARDS`]).
    limit: usize,
    held_limit: usize,
}

#[cfg(all(test, feature = "g3-tests"))]
impl<V: Clone> StartCache<V> {
    fn new() -> Self {
        Self::with_limits(
            START_SHARDS,
            START_CACHE_LIMIT / START_SHARDS,
            START_HELD_LIMIT / START_SHARDS,
        )
    }

    fn with_limits(shards: usize, limit: usize, held_limit: usize) -> Self {
        debug_assert!(shards.is_power_of_two());
        Self {
            shards: (0..shards).map(|_| RwLock::default()).collect(),
            limit,
            held_limit,
        }
    }

    fn shard(&self, key: (i32, i32)) -> &RwLock<StartShard<V>> {
        &self.shards[start_shard_of(key, self.shards.len())]
    }

    /// Cached value for `key`; an old-generation hit is promoted
    /// back to the new generation (vendored `get`, `:241`).
    fn get(&self, key: (i32, i32)) -> Option<V> {
        let shard = self.shard(key);
        {
            let read = shard.read().unwrap_or_else(|e| e.into_inner());
            if let Some(found) = read.new.get(&key) {
                return Some(found.0.clone());
            }
            if !read.old.contains_key(&key) {
                return None;
            }
        }
        let mut write = shard.write().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = write.new.get(&key) {
            return Some(found.0.clone());
        }
        let (value, held) = write.old.remove(&key)?;
        write.put(key, value.clone(), held, self.limit, self.held_limit);
        Some(value)
    }

    /// Keep `value` unless another worker cached `key` first;
    /// everyone gets the first build (vendored `insert_first`).
    fn insert_first(&self, key: (i32, i32), value: V, held: bool) -> V {
        let mut shard = self.shard(key).write().unwrap_or_else(|e| e.into_inner());
        let (kept, kept_held) = shard.take(key).unwrap_or((value, held));
        shard.put(key, kept.clone(), kept_held, self.limit, self.held_limit);
        kept
    }

    /// `(cached chunks, chunks holding a start)` — vendored
    /// `census` (`:269`). Note the second number is *not* a start
    /// count; the previous adapter returned total starts here.
    fn census(&self) -> (usize, usize) {
        let mut census = (0, 0);
        for shard in &self.shards {
            let shard = shard.read().unwrap_or_else(|e| e.into_inner());
            census.0 += shard.new.len() + shard.old.len();
            census.1 += shard
                .new
                .values()
                .chain(shard.old.values())
                .filter(|(_, held)| *held)
                .count();
        }
        census
    }

    fn clear(&self) {
        for shard in &self.shards {
            *shard.write().unwrap_or_else(|e| e.into_inner()) = StartShard::default();
        }
    }
}

/// Vendored name boundary (`generator_structures.rs:44-62`):
/// `Identifier.parse` fills a missing/empty namespace with
/// `minecraft`, so a bare `village_plains` query names the stored
/// `minecraft:village_plains`; invalid spellings name nothing.
#[cfg(all(test, feature = "g3-tests"))]
fn canonical_structure_name(name: &str) -> Option<String> {
    horizon_core::identifier::Identifier::try_parse(name).map(|id| id.to_string())
}

/// Whether `query` names the stored registry entry `stored`:
/// exact spelling always matches (even a non-identifier mod
/// name), otherwise both sides must canonicalise to the same
/// identifier, so `custom:village` never matches
/// `minecraft:village`. Vendored `name_matches`, copied shape.
#[cfg(all(test, feature = "g3-tests"))]
fn structure_name_matches(stored: &str, query: &str) -> bool {
    stored == query
        || matches!(
            (canonical_structure_name(stored), canonical_structure_name(query)),
            (Some(stored), Some(query)) if stored == query
        )
}

/// Bedrock-side owner of what upstream `StructureState` owned, minus
/// everything B2–B8 (B6 resolved) say cannot be reproduced through the public API.
/// Constructing one requires the integrator to supply the registry,
/// resources and bindings (B2); this type builds none of them.
#[cfg(all(test, feature = "g3-tests"))]
pub struct GeneratorStructures {
    registry: StructureRegistry,
    resources: Arc<StructureResources>,
    bindings: FeatureBlockBindings<'static>,
    /// Structure-set indices whose biomes intersect the dimension's
    /// possible biomes, in registry order (upstream `possible_sets`).
    possible_sets: Vec<usize>,
    /// Structure indices of each decoration step, in registry order
    /// (upstream `by_step`, `STEPS.len()` entries).
    by_step: Vec<Vec<usize>>,
    /// Concentric-ring positions by set name. Empty (the default the
    /// caller gets by passing `Rings::new()`) means ring-placed sets
    /// never start — see B4. Injected, never computed here.
    rings: Rings,
    /// Bounded sharded two-generation start cache (vendored
    /// `StartCache` shape); builds still happen outside it: B8.
    cache: StartCache<Starts>,
}

#[cfg(all(test, feature = "g3-tests"))]
impl GeneratorStructures {
    /// Mirror of `StructureState::new`'s filtering/grouping
    /// (`generator_structures.rs:372-388`), with the bundle-derived
    /// inputs passed in instead of read from `GeneratorData` (B2).
    pub fn new(
        registry: StructureRegistry,
        resources: Arc<StructureResources>,
        bindings: FeatureBlockBindings<'static>,
        possible_biomes: &BTreeSet<BiomeId>,
        rings: Rings,
    ) -> Self {
        // Single owners: the pure cores below (also the live
        // production path in `structures::structure_placement_order`
        // for `group_by_step`), never inline duplicates here.
        let set_biomes: Vec<Vec<BTreeSet<BiomeId>>> = registry
            .sets
            .iter()
            .map(|set| {
                set.structures
                    .iter()
                    .map(|(s, _)| registry.structures[*s].biomes.clone())
                    .collect()
            })
            .collect();
        let possible_sets = possible_set_indices(&set_biomes, possible_biomes);
        let by_step = group_by_step(
            registry
                .structures
                .iter()
                .map(|def| (def.name.as_str(), def.step)),
        );
        Self {
            registry,
            resources,
            bindings,
            possible_sets,
            by_step,
            rings,
            cache: StartCache::new(),
        }
    }

    pub fn registry(&self) -> &StructureRegistry {
        &self.registry
    }

    pub fn resources(&self) -> &Arc<StructureResources> {
        &self.resources
    }

    pub fn possible_sets(&self) -> &[usize] {
        &self.possible_sets
    }

    pub fn by_step(&self) -> &[Vec<usize>] {
        &self.by_step
    }

    /// Flat-world `structureOverrides`: only the named sets may
    /// generate. Mirrors `StructureState::restrict_to`
    /// (`generator_structures.rs:416-439`), including its lenient
    /// rule: a list naming a set that does not exist counts as the
    /// key being absent, so every set generates.
    pub fn restrict_to(&mut self, names: &[String]) {
        let bare = |name: &str| name.strip_prefix("minecraft:").unwrap_or(name).to_owned();
        if names.iter().any(|name| {
            !self
                .registry
                .sets
                .iter()
                .any(|set| bare(&set.name) == bare(name))
        }) {
            return;
        }
        let wanted: BTreeSet<String> = names.iter().map(|n| bare(n)).collect();
        let registry = &self.registry;
        self.possible_sets
            .retain(|&set| wanted.contains(&bare(&registry.sets[set].name)));
    }

    /// Replace the injected ring table (B4). Existing cached starts
    /// are *not* invalidated, matching upstream's compute-once rings;
    /// call [`Self::forget_starts`] first if that is not wanted.
    pub fn set_rings(&mut self, rings: Rings) {
        self.rings = rings;
    }

    pub fn rings(&self) -> &Rings {
        &self.rings
    }

    /// Drop cached starts so later chunks build fresh pieces
    /// (upstream `forget_starts`, `generator_structures.rs:581`).
    pub fn forget_starts(&self) {
        self.cache.clear();
    }

    /// `(cached chunks, chunks holding a start)` — upstream
    /// `start_census` / `StartCache::census` semantics exactly
    /// (the second number counts chunks, not starts).
    pub fn start_census(&self) -> (usize, usize) {
        self.cache.census()
    }

    /// The starts a chunk owns when already cached, else `None`:
    /// nothing is built (upstream `cached_starts_at`, `:597`).
    /// An old-generation hit is promoted, as upstream.
    pub fn cached_starts_at(&self, chunk: ChunkPos) -> Option<Starts> {
        self.cache.get((chunk.x, chunk.z))
    }

    /// The (cached) structure starts owned by a chunk, via the public
    /// `create_starts`. Divergence from upstream `starts_at` (`:587`):
    /// no saved-start replacement and no piece-filter trim (B5), no
    /// ring resolution beyond the injected table (B4), and duplicate
    /// concurrent builds are possible (B8).
    pub fn starts_at(&self, context: &mut impl StartContext, chunk: ChunkPos) -> Starts {
        if let Some(hit) = self.cached_starts_at(chunk) {
            return hit;
        }
        let built: Starts = Arc::new(
            create_starts(
                &self.registry,
                &self.resources,
                &self.bindings,
                context,
                &self.possible_sets,
                &self.rings,
                chunk,
            )
            .into_iter()
            .map(Arc::new)
            .collect(),
        );
        // First cached build wins: a duplicate concurrent build
        // (B8) must not replace the starts neighbours may already
        // hold, or the same chunk would present two different
        // piece states. The duplicate is dropped, not merged.
        let held = !built.is_empty();
        self.cache
            .insert_first((chunk.x, chunk.z), built, held)
    }

    /// Starts whose bounding box intersects `chunk`, gathered over the
    /// 17×17 window upstream uses, then reordered per structure
    /// into vanilla `LongOpenHashSet` iteration order via
    /// `crate::live48::long_set` (B6 resolved; upstream
    /// `references` does the same reorder within each
    /// structure's own slots).
    pub fn references(&self, context: &mut impl StartContext, chunk: ChunkPos) -> Vec<Arc<StructureStart>> {
        let mut out = Vec::new();
        // Offset loop + wrapping: `chunk.x - 8..=chunk.x + 8` panics
        // (debug) / inverts (release) at i32 extremes; Java int
        // arithmetic wraps, and chunk coords that extreme are
        // unreachable in practice but must not crash a worker.
        for dx in -8..=8 {
            for dz in -8..=8 {
                let at = ChunkPos::new(
                    chunk.x.wrapping_add(dx),
                    chunk.z.wrapping_add(dz),
                );
                let starts = self.starts_at(context, at);
                for start in starts.iter() {
                    if box_references_chunk(&start.bounding_box, chunk) {
                        out.push(start.clone());
                    }
                }
            }
        }
        reorder_references_vanilla(&mut out);
        out
    }

    /// Concentric-ring positions of a structure set from the
    /// injected table (upstream `ring_positions`, `:441`, computes
    /// them on demand; here B4 means `None` until the caller
    /// injects via [`Self::set_rings`] — never a fabricated table).
    pub fn ring_positions(&self, set: &str) -> Option<Vec<ChunkPos>> {
        self.rings.get(set).cloned()
    }

    /// Whether any set is placed by the dimension-origin chunk
    /// alone (upstream `needs_dimension_origin`, `:572`).
    pub fn needs_dimension_origin(&self) -> bool {
        self.registry.needs_dimension_origin()
    }

    /// Tell the registry the dimension-origin chunk (upstream
    /// `set_dimension_origin`, `:576`); call before `starts_at`
    /// for origin-placed sets, as upstream's generator does.
    pub fn set_dimension_origin(&mut self, origin: ChunkPos) {
        self.registry.set_dimension_origin(origin);
    }

    /// Nearest start of one of `names` from block `from`, within
    /// `radius` sectors — mirror of upstream `locate` (`:978`,
    /// vanilla `findNearestMapStructure`): ring sets by nearest
    /// ring chunk, random-spread sets expanding sector ring by
    /// ring, first hit per set per ring, nearest locate position
    /// wins. `skip(name, chunk)` excludes unreferenceable starts.
    /// Divergences (B4/B5): rings come only from the injected
    /// table (empty table = ring sets never found), and there is
    /// no `may_start` pre-check, so candidate chunks' starts are
    /// built (and cached) where upstream would skip building —
    /// same answer, more work. Exclusion checks always see the
    /// injected ring table (upstream resolves it only when a zone
    /// can reach a ring; an already-injected table needs no
    /// resolution, so passing it is strictly more accurate).
    pub fn locate(
        &self,
        context: &mut impl StartContext,
        names: &[String],
        from: [i32; 3],
        radius: i32,
        skip: &dyn Fn(&str, ChunkPos) -> bool,
    ) -> Option<(String, [i32; 3])> {
        let seed = context.seed();
        // Vendored `locate` matches names through `name_matches`,
        // not exact spelling: a bare/empty-namespace query must
        // find the stored `minecraft:` entry (exact-only here
        // silently located nothing for such queries).
        let wanted = |s: usize| {
            names
                .iter()
                .any(|n| structure_name_matches(&self.registry.structures[s].name, n))
        };
        let dist = |p: [i32; 3]| {
            let (dx, dz) = (
                f64::from(p[0].wrapping_sub(from[0])),
                f64::from(p[2].wrapping_sub(from[2])),
            );
            dx * dx + dz * dz
        };
        let mut best: Option<(f64, String, [i32; 3])> = None;
        let consider = |best: &mut Option<(f64, String, [i32; 3])>,
                            name: String,
                            pos: [i32; 3]| {
            let d = dist(pos);
            if best.as_ref().is_none_or(|(b, ..)| d < *b) {
                *best = Some((d, name, pos));
            }
        };
        let mut spaced_sets = Vec::new();
        for &si in &self.possible_sets {
            let set = &self.registry.sets[si];
            if !set.structures.iter().any(|(s, _)| wanted(*s)) {
                continue;
            }
            match set.spacing() {
                None => {
                    let Some(chunks) = self.rings.get(&set.name) else {
                        continue;
                    };
                    let mut nearest: Option<(f64, ChunkPos, String)> = None;
                    for &c in chunks {
                        let d = dist([
                            c.x.wrapping_mul(16).wrapping_add(8),
                            32,
                            c.z.wrapping_mul(16).wrapping_add(8),
                        ]);
                        if nearest.as_ref().is_none_or(|(n, ..)| d < *n)
                            && self.registry.is_structure_chunk(
                                set,
                                seed,
                                c.x,
                                c.z,
                                &self.rings,
                            )
                        {
                            let name = {
                                let starts = self.starts_at(context, c);
                                starts
                                    .iter()
                                    .find(|s| {
                                        wanted(s.structure) && !skip(&s.name, c)
                                    })
                                    .map(|s| s.name.clone())
                            };
                            if let Some(name) = name {
                                nearest = Some((d, c, name));
                            }
                        }
                    }
                    if let Some((_, c, name)) = nearest {
                        let pos = set.locate_pos(c);
                        consider(&mut best, name, pos);
                    }
                }
                Some(spacing) if spacing > 0 => spaced_sets.push((si, spacing)),
                Some(_) => {}
            }
        }
        if !spaced_sets.is_empty() && radius >= 0 {
            let (cx, cz) = (from[0] >> 4, from[2] >> 4);
            for r in 0..=radius {
                let mut found_in_ring = false;
                for &(si, spacing) in &spaced_sets {
                    let set = &self.registry.sets[si];
                    'ring: for dx in -r..=r {
                        let x_edge = dx == -r || dx == r;
                        for dz in -r..=r {
                            if !(x_edge || dz == -r || dz == r) {
                                continue;
                            }
                            let (sx, sz) = (
                                cx.wrapping_add(spacing.wrapping_mul(dx)),
                                cz.wrapping_add(spacing.wrapping_mul(dz)),
                            );
                            let Some(c) = StructureRegistry::potential_chunk(
                                set, seed, sx, sz,
                            ) else {
                                continue;
                            };
                            if !self.registry.is_structure_chunk(
                                set,
                                seed,
                                c.x,
                                c.z,
                                &self.rings,
                            ) {
                                continue;
                            }
                            // No may_start gate (B5): build/reuse
                            // the candidate chunk's starts.
                            let starts = self.starts_at(context, c);
                            let name = starts
                                .iter()
                                .find(|s| {
                                    wanted(s.structure) && !skip(&s.name, c)
                                })
                                .map(|s| s.name.clone());
                            if let Some(name) = name {
                                let pos = set.locate_pos(c);
                                consider(&mut best, name, pos);
                                found_in_ring = true;
                                break 'ring;
                            }
                        }
                    }
                }
                if found_in_ring {
                    break;
                }
            }
        }
        best.map(|(_, name, pos)| (name, pos))
    }

    /// Beardifier over `references` for `chunk`, via the public
    /// `start::beardifier` (upstream `StructureState::beardifier`,
    /// `:1245`, is exactly this delegation).
    pub fn beardifier(
        &self,
        references: &[Arc<StructureStart>],
        chunk: ChunkPos,
    ) -> Option<Beardifier> {
        beardifier(&self.registry, references, chunk)
    }

    /// Place every referencing start's pieces into `world` for
    /// `chunk`, in decoration-step order, reseeding per structure
    /// exactly as the vendored decoration stage does
    /// (`generator_decoration.rs:551-585`):
    /// `set_feature_seed(decoration_seed, index_in_step, step)`, then
    /// the public `place_in_chunk` per start of that structure.
    ///
    /// `decoration_seed` is the caller's (upstream derives it in the
    /// decoration plan via `set_decoration_seed(seed, chunk_x*16,
    /// chunk_z*16)`); `place_feature` resolves named placed features
    /// for pool elements — pass a closure returning `Ok(false)` only
    /// if feature pool elements are known absent, since that silently
    /// drops them. Errors are counted, not swallowed silently:
    /// upstream counts `structure_errors` the same way.
    #[allow(clippy::too_many_arguments)]
    pub fn place_references_in_chunk<W, R>(
        &self,
        references: &[Arc<StructureStart>],
        world: &mut W,
        blocks: &dyn SolidRender,
        random: &mut R,
        decoration_seed: i64,
        chunk: ChunkPos,
        min_y: i32,
        height: i32,
        place_feature: &mut dyn FnMut(&mut W, &mut R, &str, [i32; 3]) -> Result<bool, PlacementQueryError>,
    ) -> PlaceReport
    where
        W: FeatureWorld + PlacementContext,
        R: RandomSource + 'static,
    {
        let chunk_box = writable_chunk_box(chunk, min_y, height);
        let mut report = PlaceReport::default();
        // A referencing start whose structure is in no step (its
        // def step was out of range and dropped in `new`, where
        // upstream would have panicked) must not vanish silently:
        // count it as an error, never as placed.
        let covered: BTreeSet<usize> = self.by_step.iter().flatten().copied().collect();
        report.errors += references
            .iter()
            .filter(|s| !covered.contains(&s.structure))
            .count();
        for (step, in_step) in self.by_step.iter().enumerate() {
            for (index, &structure) in in_step.iter().enumerate() {
                // WorldgenRandom reseeding is the vendored shape; for a
                // generic RandomSource the caller owns the stream, so
                // only the concrete worldgen stream is reseeded here.
                reseed_feature(random, decoration_seed, index as i32, step as i32);
                for start in references.iter().filter(|s| s.structure == structure) {
                    match place_in_chunk(
                        start,
                        world,
                        &self.resources,
                        blocks,
                        random,
                        chunk_box,
                        place_feature,
                    ) {
                        Ok(()) => report.placed += 1,
                        Err(_) => report.errors += 1,
                    }
                }
            }
        }
        report
    }
}

/// Reorder each structure's starts within the slots they already
/// occupy into vanilla `LongOpenHashSet` iteration order,
/// mirroring vendored `generator_structures.rs` `references`.
/// Delegated to `live48::long_set::reorder_grouped` (itself
/// delegated to vendored Horizon; no local algorithm): group
/// slot indices by `start.structure` and permute each group by
/// its starts' chunk keys. Duplicate `(structure, chunk)` pairs
/// — not expected from `starts_at`, but not impossible if two
/// sets ever yield the same structure in one chunk — must not
/// reach `iteration_order`, whose contract requires distinct
/// keys (debug builds assert, release permutation is undefined);
/// `reorder_grouped` keeps later duplicates in their slots and
/// drops nothing, mirroring vanilla set semantics.
#[cfg(all(test, feature = "g3-tests"))]
fn reorder_references_vanilla(out: &mut Vec<Arc<StructureStart>>) {
    reorder_by_long_set(out, |s| s.structure, |s| (s.chunk.x, s.chunk.z));
}

/// Generic core of [`reorder_references_vanilla`] so the slot
/// permutation is unit-testable without constructing a
/// `StructureStart` (its `has_piece_beardifier` field is
/// `pub(crate)` in the vendored crate).
#[cfg(all(test, feature = "g3-tests"))]
fn reorder_by_long_set<T: Clone>(
    out: &mut Vec<T>,
    structure: impl Fn(&T) -> usize,
    chunk: impl Fn(&T) -> (i32, i32),
) {
    crate::live48::long_set::reorder_grouped(out, structure, chunk);
}

/// Outcome of [`GeneratorStructures::place_references_in_chunk`].
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaceReport {
    /// Starts whose `place_in_chunk` returned `Ok`.
    pub placed: usize,
    /// Starts whose placement errored (counted like upstream's
    /// `structure_errors`; the error itself is not retained), plus
    /// referencing starts whose structure is in no decoration step
    /// and therefore could not be placed at all.
    pub errors: usize,
}

/// The gate every adapter stamp must pass: `Ok(())` only when
/// the contract has no blockers. Pure and bundle-free so the
/// blocked state is unit-testable today, while B2/B3 are open.
/// A satisfied contract is still only *claimed* prerequisites
/// (see module docs) — this gate stops known-blocked wiring
/// from stamping, it does not verify the caller's bundle.
pub(crate) fn adapter_gate(contract: &BundleContract) -> Result<(), Vec<BundleBlocker>> {
    let blockers = contract.blockers();
    if blockers.is_empty() {
        Ok(())
    } else {
        Err(blockers)
    }
}

/// Output state of [`apply_adapter_chunk`]: exactly one of
/// "stamped nothing, here is why" or "stamped through Horizon
/// `place_in_chunk`, here are the counts". There is no third
/// state where a blocked adapter partially stamps.
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdapterOutcome {
    /// Gate refused: overlay, context and random were not
    /// touched and nothing was stamped. The caller may run the
    /// adapted structure path as this chunk's sole authority.
    Blocked { blockers: Vec<BundleBlocker> },
    /// Gate passed and placement ran over the overlay. Even
    /// with `report.errors > 0` or untranslated writes the
    /// adapter may have stamped partially, so the caller must
    /// NOT also run the adapted path for this chunk.
    Placed {
        /// Referencing starts gathered over the 17×17 window.
        references: usize,
        report: PlaceReport,
        /// Java states refused at the Bedrock boundary (B7).
        untranslated_writes: usize,
        /// Bedrock runtimes that read back as air (B7).
        untranslated_reads: usize,
    },
}

#[cfg(all(test, feature = "g3-tests"))]
impl AdapterOutcome {
    /// True only when Horizon placement actually ran. A
    /// `Blocked` outcome is never a live stamp, however the
    /// caller logs it.
    pub fn stamped(&self) -> bool {
        matches!(self, Self::Placed { .. })
    }

    /// Blocker codes (`"B2"`, `"B3"`, …) for caller logging;
    /// empty when placement ran.
    pub fn blocker_codes(&self) -> Vec<&'static str> {
        match self {
            Self::Blocked { blockers } => blockers.iter().map(|b| b.code()).collect(),
            Self::Placed { .. } => Vec::new(),
        }
    }
}

/// Single caller entry for the adapter: gate on `contract`,
/// then (only when satisfied) gather references for `chunk`
/// through the caller's `StartContext` (B3 input) and place
/// them into `overlay` through [`OverlayWorld`] in
/// decoration-step order. `adapter` itself carries the B2
/// inputs (registry/resources/bindings) the caller built from
/// a real bundle; this entry builds none of them and fakes
/// none of them. While B2/B3 are open the honest contract is
/// unsatisfied and this returns [`AdapterOutcome::Blocked`]
/// without touching `overlay`, `context` or `random`.
///
/// `decoration_seed` / `place_feature` carry the same meaning
/// (and the same silent-drop warning for `Ok(false)`) as in
/// [`GeneratorStructures::place_references_in_chunk`].
#[cfg(all(test, feature = "g3-tests"))]
#[allow(clippy::too_many_arguments)]
pub fn apply_adapter_chunk<'o, R>(
    adapter: &GeneratorStructures,
    contract: &BundleContract,
    context: &mut impl StartContext,
    overlay: &'o mut crate::worldgen::Overlay,
    java: &'static BlockRegistry,
    blocks: &dyn SolidRender,
    random: &mut R,
    decoration_seed: i64,
    chunk: ChunkPos,
    min_y: i32,
    height: i32,
    sea_level: i32,
    seed: i64,
    place_feature: &mut dyn FnMut(
        &mut OverlayWorld<'o>,
        &mut R,
        &str,
        [i32; 3],
    ) -> Result<bool, PlacementQueryError>,
) -> AdapterOutcome
where
    R: RandomSource + 'static,
{
    if let Err(blockers) = adapter_gate(contract) {
        return AdapterOutcome::Blocked { blockers };
    }
    let references = adapter.references(context, chunk);
    let max_y = min_y.wrapping_add(height).wrapping_sub(1);
    let mut world = OverlayWorld::new(overlay, java, seed, sea_level, min_y, max_y);
    let report = adapter.place_references_in_chunk(
        &references,
        &mut world,
        blocks,
        random,
        decoration_seed,
        chunk,
        min_y,
        height,
        place_feature,
    );
    AdapterOutcome::Placed {
        references: references.len(),
        report,
        untranslated_writes: world.untranslated_writes,
        untranslated_reads: world.untranslated_reads,
    }
}

/// `ChunkGenerator.getWritableArea`: the chunk's minimum Y + 1 to its
/// maximum Y (`generator_decoration.rs:532-536`). `ChunkPos` adapter
/// only — the box arithmetic is owned by
/// [`BoundingBox::writable_chunk_box`] (i64 faces clamped once);
/// the wrapping duplicate formerly here flipped a past-edge chunk
/// column into a near-full-range box through the ordering
/// constructor. Identical for every in-range chunk/height.
pub(crate) fn writable_chunk_box(chunk: ChunkPos, min_y: i32, height: i32) -> BoundingBox {
    BoundingBox::writable_chunk_box([chunk.x, chunk.z], min_y, height)
}

/// Reseed the concrete worldgen stream per (index, step); other
/// `RandomSource`s are left to their owner. This asymmetry is real:
/// upstream's decoration random *is* `WorldgenRandom<XoroshiroRandom>`,
/// and pretending a generic stream reseeds the same way would be a
/// false claim. Callers should pass that concrete type.
#[cfg(all(test, feature = "g3-tests"))]
fn reseed_feature<R: RandomSource + 'static>(
    random: &mut R,
    decoration_seed: i64,
    index: i32,
    step: i32,
) {
    let any = random as &mut dyn std::any::Any;
    if let Some(worldgen) = any.downcast_mut::<WorldgenRandom<XoroshiroRandom>>() {
        worldgen.set_feature_seed(decoration_seed, index, step);
    }
}

/// Approximation of `BlockState.isSolidRender` by block name, for
/// callers who cannot supply the real table (B7). The vanilla table
/// is `pub(crate)` on `FeatureBlockBindings` (`tree_blocks`), so this
/// is explicitly *not* it: names not in the set read as non-solid,
/// which changes legacy-piece reorientation for any solid block the
/// integrator forgot to list.
#[cfg(all(test, feature = "g3-tests"))]
pub struct SolidRenderByName {
    java: &'static BlockRegistry,
    solid_names: BTreeSet<String>,
}

#[cfg(all(test, feature = "g3-tests"))]
impl SolidRenderByName {
    pub fn new(java: &'static BlockRegistry, solid_names: BTreeSet<String>) -> Self {
        Self { java, solid_names }
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl SolidRender for SolidRenderByName {
    fn solid_render(&self, state: BlockStateId) -> bool {
        self.java
            .state(state)
            .is_some_and(|s| self.solid_names.contains(&s.name))
    }
}

/// Bedrock boundary for `place_in_chunk`: a `FeatureWorld +
/// PlacementContext` over the live chunk overlay. Reads translate
/// Bedrock runtime → Java state, writes translate Java state →
/// Bedrock runtime, both through the strict registry translator.
/// Positions absent from the overlay read as air — the overlay is a
/// sparse stamp map, not terrain, so pieces that read the ground
/// they sit on will see air unless the caller pre-seeds the overlay
/// or supplies a terrain-backed world instead. That limitation is
/// part of B7, stated here rather than papered over.
#[cfg(all(test, feature = "g3-tests"))]
pub struct OverlayWorld<'a> {
    pub overlay: &'a mut crate::worldgen::Overlay,
    java: &'static BlockRegistry,
    seed: i64,
    sea_level: i32,
    min_y: i32,
    max_y: i32,
    /// Writes refused because the Java state has no Bedrock
    /// equivalent (strict translator returned `None`) or the Java
    /// registry did not know the id. Never stamped as a fallback.
    pub untranslated_writes: usize,
    /// Reads whose Bedrock runtime had no Java equivalent; those
    /// read as air and are counted here.
    pub untranslated_reads: usize,
}

#[cfg(all(test, feature = "g3-tests"))]
impl<'a> OverlayWorld<'a> {
    pub fn new(
        overlay: &'a mut crate::worldgen::Overlay,
        java: &'static BlockRegistry,
        seed: i64,
        sea_level: i32,
        min_y: i32,
        max_y: i32,
    ) -> Self {
        Self {
            overlay,
            java,
            seed,
            sea_level,
            min_y,
            max_y,
            untranslated_writes: 0,
            untranslated_reads: 0,
        }
    }

    fn air(&self) -> BlockStateId {
        self.java
            .default_state("minecraft:air")
            .unwrap_or(BlockStateId(0))
    }

    fn read(&mut self, position: [i32; 3]) -> BlockStateId {
        let Some(&runtime) = self.overlay.get(&(position[0], position[1], position[2])) else {
            return self.air();
        };
        let Some(horizon) = crate::registry::registry().bedrock_runtime_to_horizon(runtime)
        else {
            self.untranslated_reads += 1;
            return self.air();
        };
        let mut properties = horizon_world::block_state_properties::BlockProperties::new();
        for (k, v) in horizon.props {
            properties.insert(k, v);
        }
        let state = horizon_world::chunk::BlockState {
            name: horizon.name,
            properties,
        };
        match self.java.id(&state) {
            Some(id) => id,
            None => {
                self.untranslated_reads += 1;
                self.air()
            }
        }
    }

    fn write(&mut self, position: [i32; 3], state: BlockStateId) -> bool {
        let Some(java_state) = self.java.state(state) else {
            self.untranslated_writes += 1;
            return false;
        };
        let horizon = crate::registry::HorizonBlockState {
            name: java_state.name.clone(),
            props: java_state
                .properties
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        };
        match crate::registry::registry().horizon_block_state_to_bedrock(&horizon) {
            Some(bedrock) => {
                self.overlay
                    .insert((position[0], position[1], position[2]), bedrock.runtime_id);
                true
            }
            None => {
                self.untranslated_writes += 1;
                false
            }
        }
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl FeatureWorld for OverlayWorld<'_> {
    type Error = PlacementQueryError;

    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
        Ok(self.read(position))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        // Flags (neighbour updates, shape updates) have no overlay
        // meaning; the live pipeline derives them at stamp time.
        Ok(self.write(position, state))
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl PlacementContext for OverlayWorld<'_> {
    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.read(position))
    }

    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        if self.write(position, state) {
            Ok(())
        } else {
            Err(PlacementQueryError::Failed(
                "java state has no bedrock equivalent".to_owned(),
            ))
        }
    }

    fn outside_build_height(&mut self, y: i32) -> Result<bool, PlacementQueryError> {
        Ok(y < self.min_y || y > self.max_y)
    }

    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        Ok(self.seed)
    }

    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.sea_level)
    }

    fn generation(&self) -> WorldGenerationContext {
        WorldGenerationContext::from_inclusive_bounds(
            self.min_y,
            self.max_y,
            self.sea_level,
        )
    }

    fn block_registry(&self) -> Option<&BlockRegistry> {
        // The ids this world reads/writes belong to `java`; without
        // this, placement code that resolves state names/tags
        // through the world gets `None` and degrades silently.
        Some(self.java)
    }

    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        // Trait default is `Unavailable`, which also breaks the
        // default `inside_build_height` (it calls `max_y()?`) even
        // though this world knows its ceiling exactly.
        Ok(self.max_y)
    }

    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.min_y)
    }

    fn height(
        &mut self,
        _kind: HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<i32, PlacementQueryError> {
        // Sparse stamp overlay: no terrain heightmap exists here
        // (B7). Unavailable, never a fabricated surface height.
        Err(PlacementQueryError::Unavailable)
    }
    // Everything else (loot tables, spawner/beehive/end-gateway
    // configuration, shape updates, fluid ticks, freeze/snow queries)
    // keeps the trait default: no-op or `Unavailable`. See B7 — those
    // side channels do not exist on an `Overlay`, and inheriting a
    // default is not the same as implementing them.
}

/// The vanilla decoration steps in order — single owner is the
/// vendored Horizon table (`start::STEPS`); `features` and
/// `live48::decoration` re-export/delegate here, no local copy.
pub const DECORATION_STEPS: &[&str] = &STEPS;

/// Step name for a decoration step index, for caller logging.
pub(crate) fn step_name(step: usize) -> Option<&'static str> {
    STEPS.get(step).copied()
}

/// Group structure indices by step from `(name, step)` pairs — the
/// pure core of the `by_step` construction, separated so it can be
/// tested without a bundle (B2). Out-of-range steps are dropped,
/// matching [`GeneratorStructures::new`].
pub(crate) fn group_by_step<'a>(defs: impl IntoIterator<Item = (&'a str, usize)>) -> Vec<Vec<usize>> {
    let mut by_step = vec![Vec::new(); STEPS.len()];
    for (i, (_name, step)) in defs.into_iter().enumerate() {
        if step < by_step.len() {
            by_step[step].push(i);
        }
    }
    by_step
}

/// Possible-set filter core: keep sets (by index) with at least one
/// structure whose biome set intersects `possible`. Single owner:
/// [`GeneratorStructures::new`] delegates here; testable without a
/// bundle.
#[cfg(all(test, feature = "g3-tests"))]
pub fn possible_set_indices(
    sets: &[Vec<BTreeSet<BiomeId>>],
    possible: &BTreeSet<BiomeId>,
) -> Vec<usize> {
    sets.iter()
        .enumerate()
        .filter(|(_, structures)| {
            structures
                .iter()
                .any(|biomes| !biomes.is_disjoint(possible))
        })
        .map(|(i, _)| i)
        .collect()
}

/// References-window core: does a start box intersect `chunk`
/// horizontally (upstream's exact predicate, `:1123-1125`)?
/// `ChunkPos` adapter only — the predicate is owned by
/// [`BoundingBox::intersects_chunk`] (i64 column bounds, exact at
/// the i32 edge); the wrapping duplicate formerly here pulled a
/// past-edge chunk column back into range and reported far-away
/// boxes as referencing it. Identical for in-range chunks.
pub(crate) fn box_references_chunk(b: &BoundingBox, chunk: ChunkPos) -> bool {
    b.intersects_chunk([chunk.x, chunk.z])
}

/// Bedrock-side `BiomeId` snapshot: every `(bedrock_id, horizon_name)`
/// row of the single-owner `BEDROCK_BIOME_IDS` table
/// (`crates/horizon-world/src/worldgen/biome.rs`, 61 rows), sorted by
/// Horizon name. `BiomeId(i)` is the index into this slice.
///
/// Why sorted-by-name: vendored `GeneratorData` assigns `BiomeId`s by
/// iterating its biome bundle `BTreeMap` in identifier order
/// (`generator/data.rs`: `biome_ids.insert(name, BiomeId(len))`), so a
/// registry snapshot's ids are name-sorted indices, never Bedrock
/// numeric ids. This snapshot applies the same assignment rule to the
/// only biome table this tree actually ships. It is therefore a
/// self-consistent pairing — [`structure_biome_set`] resolves
/// structure `biomes` fields into these ids, and a future
/// `StartContext::noise_biome` must answer these ids — but it is NOT
/// the id space of a Java bundle loaded through `GeneratorData`: that
/// bundle carries Java-only biomes absent here (`end_highlands`,
/// `the_void`, …), which shift every later index. Mixing the two id
/// spaces would silently test structures against wrong biomes, so
/// whichever resolver builds the `StructureRegistry` owns the ids the
/// context must return. Unknown Bedrock ids (Bedrock-only hill/mutated
/// definitions, `extreme_hills_edge` 20, …) have no row and resolve to
/// `None`, never to a substituted biome.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn bedrock_biome_snapshot() -> &'static [(i32, &'static str)] {
    static SNAPSHOT: std::sync::OnceLock<Vec<(i32, &'static str)>> =
        std::sync::OnceLock::new();
    SNAPSHOT.get_or_init(|| {
        let mut rows: Vec<(i32, &'static str)> = BEDROCK_BIOME_IDS.to_vec();
        rows.sort_unstable_by_key(|(_, name)| *name);
        rows
    })
}

/// Snapshot `BiomeId` for a Horizon biome name, bare (`plains`) or
/// with exactly one `minecraft:` prefix; `None` for names with no
/// Bedrock row (Java-only End names included), mirroring vendored
/// `GeneratorData::biome_id` answering `None` off-registry.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn horizon_biome_id_named(name: &str) -> Option<BiomeId> {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    bedrock_biome_snapshot()
        .binary_search_by_key(&bare, |(_, n)| *n)
        .ok()
        .map(|i| BiomeId(i as u32))
}

/// Snapshot `BiomeId` for a live Bedrock biome `i32`; `None` when the
/// id has no Horizon counterpart in the table.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn horizon_biome_id_for_bedrock(bedrock_id: i32) -> Option<BiomeId> {
    bedrock_biome_snapshot()
        .iter()
        .position(|(id, _)| *id == bedrock_id)
        .map(|i| BiomeId(i as u32))
}

/// Bedrock numeric id a snapshot `BiomeId` stands for; `None` for ids
/// outside the snapshot (e.g. minted by a bundle registry — see
/// [`bedrock_biome_snapshot`] on not mixing id spaces).
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn bedrock_id_for_horizon_biome(id: BiomeId) -> Option<i32> {
    bedrock_biome_snapshot()
        .get(id.0 as usize)
        .map(|(bedrock, _)| *bedrock)
}

/// Horizon (bare) name a snapshot `BiomeId` stands for.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn horizon_biome_name(id: BiomeId) -> Option<&'static str> {
    bedrock_biome_snapshot()
        .get(id.0 as usize)
        .map(|(_, name)| *name)
}

/// `possible_biomes` for `GeneratorStructures::new` /
/// `possible_set_indices`, from the live generator's Bedrock ids.
/// Any id with no snapshot row is an error naming every such id
/// (sorted, deduplicated): silently dropping one would filter out
/// every structure set that needs that biome, with no trace.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn possible_biome_ids(
    bedrock_ids: impl IntoIterator<Item = i32>,
) -> Result<BTreeSet<BiomeId>, Vec<i32>> {
    let mut out = BTreeSet::new();
    let mut unknown = BTreeSet::new();
    for bedrock_id in bedrock_ids {
        match horizon_biome_id_for_bedrock(bedrock_id) {
            Some(id) => {
                out.insert(id);
            }
            None => {
                unknown.insert(bedrock_id);
            }
        }
    }
    if unknown.is_empty() {
        Ok(out)
    } else {
        Err(unknown.into_iter().collect())
    }
}

/// Holder lookup over the Bedrock snapshot plus caller-supplied biome
/// tags — the Bedrock counterpart of vendored `StructureBiomes`
/// (`generator_structures.rs`), which reads `GeneratorData`'s bundle
/// registry and `biome_tags`. Tag keys are full ids without `#`
/// (`minecraft:has_structure/village_plains`), values pre-flattened
/// member names exactly as vendored `build_tags` produces; nested
/// `#tag` members are not expanded here and resolve to nothing.
/// This tree ships no biome-tag data, so callers pass an empty map
/// today and every `#tag` set resolves empty — stated, not filled
/// with invented memberships.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) struct BedrockBiomeLookup<'a> {
    pub tags: &'a BTreeMap<String, Vec<String>>,
}

#[cfg(all(test, feature = "g3-tests"))]
impl horizon_world::holder_set::HolderLookup for BedrockBiomeLookup<'_> {
    type Id = BiomeId;

    fn what(&self) -> &str {
        "biome"
    }

    fn entry(&self, id: &str) -> Result<Vec<BiomeId>, String> {
        // Vendored: an unknown biome names nothing, not an error.
        Ok(horizon_biome_id_named(id).into_iter().collect())
    }

    fn tag(&self, tag: &str) -> Result<Vec<BiomeId>, String> {
        let members = self.tags.get(tag).into_iter().flatten();
        Ok(members
            .filter_map(|biome| horizon_biome_id_named(biome))
            .collect())
    }

    fn all(&self) -> Result<Vec<BiomeId>, String> {
        Ok((0..bedrock_biome_snapshot().len() as u32)
            .map(BiomeId)
            .collect())
    }
}

/// A structure's `biomes` holder set resolved into snapshot
/// `BiomeId`s — vendored `biome_set` (`generator_structures.rs`)
/// shape for shape: a list folds its string members (tags included),
/// a bare string/object resolves as one holder set, anything else
/// (absent field included) names nothing. This is the
/// `biome_set` closure `StructureRegistry::new` takes, paired with
/// the snapshot id space; see [`bedrock_biome_snapshot`].
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn structure_biome_set(
    value: &serde_json::Value,
    tags: &BTreeMap<String, Vec<String>>,
) -> Result<BTreeSet<BiomeId>, horizon_world::worldgen::DecodeError> {
    let lookup = BedrockBiomeLookup { tags };
    let resolve = |set: &serde_json::Value| {
        horizon_world::holder_set::resolve(set, &lookup)
            .map(|ids| ids.into_iter().collect::<BTreeSet<_>>())
            .map_err(horizon_world::worldgen::DecodeError::Registry)
    };
    match value {
        serde_json::Value::Array(list) => list
            .iter()
            .filter(|value| value.is_string())
            .try_fold(BTreeSet::new(), |mut out, set| {
                out.extend(resolve(set)?);
                Ok::<_, horizon_world::worldgen::DecodeError>(out)
            }),
        set @ (serde_json::Value::String(_) | serde_json::Value::Object(_)) => {
            resolve(set)
        }
        _ => Ok(BTreeSet::new()),
    }
}

/// Why [`build_structure_registry`] refused the caller's maps.
/// Every variant means `structure_registry_supplied` must stay
/// false in [`BundleContract`]: a refused build is the bundle
/// still missing/broken (B2), not a registry to stamp from.
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BundlePrepError {
    /// No structure JSON at all: the `Missing` era state of this
    /// repo today. An empty registry would place nothing while
    /// looking supplied, so it is refused, not built.
    NoStructures,
    /// Structures without any structure set: nothing can start.
    NoStructureSets,
    /// Vendored decode refused the maps (message retained).
    Decode(String),
}

#[cfg(all(test, feature = "g3-tests"))]
impl std::fmt::Display for BundlePrepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoStructures => f.write_str("bundle supplies no structures"),
            Self::NoStructureSets => f.write_str("bundle supplies no structure sets"),
            Self::Decode(message) => write!(f, "structure bundle decode: {message}"),
        }
    }
}

/// What a built registry actually contains, for the integrator's
/// B2 judgement. Counts are the caller's input maps; the name
/// lists are the defects that would otherwise fail silently in
/// generation. A clean audit is still not an era claim: whether
/// the maps are 1.21-era (or proven-filtered 26.3) is provenance
/// this code cannot see, so [`BundleContract::era`] stays the
/// caller's claim.
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RegistryAudit {
    pub structures: usize,
    pub sets: usize,
    /// Pool JSON maps supplied (jigsaw start pools live here; a
    /// legacy-only bundle legitimately supplies none).
    pub pools_supplied: usize,
    /// Structures whose `biomes` resolved empty — with real tag
    /// data absent (this tree today) every `#minecraft:has_structure/…`
    /// structure lands here and can never start. Named so the
    /// integrator sees the missing tags, not a silent no-spawn.
    pub empty_biome_structures: Vec<String>,
    /// Structures whose `step` is outside [`DECORATION_STEPS`];
    /// `group_by_step` drops them from placement. Vendored decode
    /// defaults an unknown step name to 4 (`surface_structures`),
    /// so this audit cannot detect a misspelled step — stated,
    /// not papered over.
    pub out_of_range_step_structures: Vec<String>,
    /// Structures decoded as vendored `Unsupported` (unknown or
    /// mod type with no registered handler, out-of-range jigsaw):
    /// they occupy registry/set slots and place nothing.
    pub unsupported_structures: Vec<String>,
    /// Sets naming no structures: they occupy a placement slot
    /// and start nothing.
    pub empty_sets: Vec<String>,
    /// Decoded jigsaw structures whose `start_pool` (vendored
    /// decode defaults an absent/non-string field to `""`) is
    /// not an exact key of the supplied pool map. Vendored
    /// `Pools::get` is an exact-name lookup with no
    /// canonicalisation, so a bare `village/plains/town_centers`
    /// key does not satisfy `minecraft:village/plains/town_centers`,
    /// and a miss makes start creation produce no pieces: the
    /// structure occupies its set slot and silently never
    /// generates. Named here so a bundle shipped without its
    /// template pools cannot audit clean.
    pub missing_start_pool_structures: Vec<String>,
}

#[cfg(all(test, feature = "g3-tests"))]
impl RegistryAudit {
    /// No silent-failure defect found. Era/provenance and the
    /// resources/bindings halves of B2 are not covered (above).
    pub fn is_clean(&self) -> bool {
        self.empty_biome_structures.is_empty()
            && self.out_of_range_step_structures.is_empty()
            && self.unsupported_structures.is_empty()
            && self.empty_sets.is_empty()
            && self.missing_start_pool_structures.is_empty()
    }
}

/// Audit a built registry against the structure map it was
/// built from and the pool-map keys it was fed (vendored
/// `Pools` keeps its raw map private and `JigsawDef`'s
/// `start_pool` is private, so both are the caller's inputs,
/// recorded as such; `structures` must be the map the registry
/// was decoded from, or the start-pool check reads the wrong
/// JSON).
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn audit_structure_registry(
    registry: &StructureRegistry,
    structures: &BTreeMap<String, String>,
    pool_names: &BTreeSet<String>,
) -> RegistryAudit {
    RegistryAudit {
        structures: registry.structures.len(),
        sets: registry.sets.len(),
        pools_supplied: pool_names.len(),
        empty_biome_structures: registry
            .structures
            .iter()
            .filter(|def| def.biomes.is_empty())
            .map(|def| def.name.clone())
            .collect(),
        out_of_range_step_structures: registry
            .structures
            .iter()
            .filter(|def| def.step >= STEPS.len())
            .map(|def| def.name.clone())
            .collect(),
        unsupported_structures: registry
            .structures
            .iter()
            .filter(|def| {
                matches!(
                    def.kind,
                    horizon_world::worldgen::structure::start::StructureKind::Unsupported(_)
                )
            })
            .map(|def| def.name.clone())
            .collect(),
        empty_sets: registry
            .sets
            .iter()
            .filter(|set| set.structures.is_empty())
            .map(|set| set.name.clone())
            .collect(),
        missing_start_pool_structures: registry
            .structures
            .iter()
            .filter(|def| {
                matches!(
                    def.kind,
                    horizon_world::worldgen::structure::start::StructureKind::Jigsaw(_)
                )
            })
            .filter(|def| {
                // Mirror vendored decode: absent/non-string
                // `start_pool` defaults to `""`, then
                // `Pools::get` looks that exact name up.
                let start_pool = structures
                    .get(&def.name)
                    .and_then(|json| {
                        serde_json::from_str::<serde_json::Value>(json).ok()
                    })
                    .and_then(|value| {
                        value["start_pool"].as_str().map(str::to_owned)
                    })
                    .unwrap_or_default();
                !pool_names.contains(&start_pool)
            })
            .map(|def| def.name.clone())
            .collect(),
    }
}

/// Build the adapter's `StructureRegistry` from caller-supplied
/// bundle maps (identifier → JSON text, the vendored
/// `GeneratorData` shape), resolving `biomes` into the Bedrock
/// snapshot id space via [`structure_biome_set`] and the caller's
/// biome tags. No mod structure types are registered: a bundle
/// naming one decodes as vendored `Unsupported` and the audit
/// names it in `unsupported_structures`. This ships no bundle: with this repo's empty maps it
/// returns [`BundlePrepError::NoStructures`], which is the honest
/// B2 state. Resources/bindings (templates, Java registry) remain
/// separate B2 inputs this builder does not touch.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn build_structure_registry(
    structures: &BTreeMap<String, String>,
    sets: &BTreeMap<String, String>,
    pools: BTreeMap<String, String>,
    biome_tags: &BTreeMap<String, Vec<String>>,
) -> Result<(StructureRegistry, RegistryAudit), BundlePrepError> {
    if structures.is_empty() {
        return Err(BundlePrepError::NoStructures);
    }
    if sets.is_empty() {
        return Err(BundlePrepError::NoStructureSets);
    }
    let pool_names: BTreeSet<String> = pools.keys().cloned().collect();
    let registry = StructureRegistry::new(
        structures,
        sets,
        pools,
        &|value| structure_biome_set(value, biome_tags),
        &horizon_world::worldgen::structure::mod_types::ModStructureTypes::new(),
    )
    .map_err(|error| BundlePrepError::Decode(error.to_string()))?;
    let audit = audit_structure_registry(&registry, structures, &pool_names);
    Ok((registry, audit))
}

/// Snapshot `BiomeId` for a Bedrock biome id sampled at a quart,
/// or the unknown id itself as the error. Deliberately unlike
/// vendored `noise_biomes`, which fabricates `BiomeId(0)` on a
/// failed sample (its own tripwire says so): a Bedrock id with
/// no snapshot row must surface to the integrator, because
/// substituting any biome would start structures in wrong
/// terrain. The future `StartContext::noise_biome` owner decides
/// how to fail; this core only refuses to invent the answer.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn noise_biome_from_bedrock(bedrock_id: i32) -> Result<BiomeId, i32> {
    horizon_biome_id_for_bedrock(bedrock_id).ok_or(bedrock_id)
}

/// `JigsawPlacement.couldStructureExistInColumn` core, mirroring
/// vendored `StructureQueries::column_has_valid_biome`: quart
/// column at `(x, z)`, every quart from `noise_quart_axis(min_y)`
/// to `noise_quart_axis(max_y)` inclusive, inverted range false.
/// `sample` is the integrator's climate sampler (B3's open half)
/// answering snapshot ids; a failed sample (`None`) counts as
/// not valid, exactly as vendored — never as a fabricated hit.
/// `valid: None` is the trait's `/place structure` predicate
/// (every biome valid), so any successful sample answers true;
/// `Some(set)` is `set_valid_biomes`' explicit set.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn column_has_valid_biome_with(
    valid: Option<&BTreeSet<BiomeId>>,
    mut sample: impl FnMut([i32; 3]) -> Option<BiomeId>,
    x: i32,
    z: i32,
    min_y: i32,
    max_y: i32,
) -> bool {
    // Quart conversion single owner: horizon-core biome (the
    // open-coded `>> 2` quart_pos/scan duplicates were deleted).
    let q = horizon_core::biome::noise_quart_axis;
    let (qx, qz, qmin, qmax) = (q(x), q(z), q(min_y), q(max_y));
    if qmin > qmax {
        return false;
    }
    (qmin..=qmax).any(|qy| match sample([qx, qy, qz]) {
        Some(id) => valid.is_none_or(|set| set.contains(&id)),
        None => false,
    })
}

/// `ChunkGenerator.getBaseHeight` over an already-sampled
/// heightmap-opacity column (`base_column`, indexed from
/// `min_y`): first free Y above the highest opaque cell, or
/// `min_y` itself when nothing counts — vendored
/// `Pipeline::base_height`'s contract, including answering the
/// level minimum (not one above it) for an empty column. The
/// opacity sampling itself (which blocks count per
/// `HeightmapType`) stays the integrator's B3 input.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) fn first_free_height(min_y: i32, opacity: &[bool]) -> i32 {
    match opacity.iter().rposition(|opaque| *opaque) {
        Some(index) => min_y.saturating_add(index as i32).saturating_add(1),
        None => min_y,
    }
}


/// Caller terrain sampling a [`BedrockStartContext`] needs (B3's
/// open half). Every answer is the live generator's real data:
/// this tree ships no quart climate sampler, heightmap-opacity
/// column, noise column or snow-temperature table wired to
/// structure starts, so none is invented here. `None` from
/// `bedrock_biome_at_quart` is a failed sample, and a Bedrock id
/// with no snapshot row is unknown data — both surface (see
/// [`BedrockStartContext`]), neither becomes a substituted biome.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) trait BedrockTerrainSampler {
    /// Live Bedrock biome id at a quart position, if sampled.
    fn bedrock_biome_at_quart(&mut self, quart: [i32; 3]) -> Option<i32>;
    /// Heightmap-opacity column indexed from the params
    /// `column_min_y`, exactly `column_height` cells (vendored
    /// `Pipeline::column_range`: the noise range, or the level
    /// range for flat — not necessarily the level `min_y`).
    /// A wrong length is a sampler defect the context panics
    /// on: padding/truncating would invent opacity.
    fn base_opacity_column(&mut self, x: i32, z: i32, kind: HeightmapType) -> Vec<bool>;
    /// Noise column blocks from `column_min_y` up, exactly
    /// `column_height` of them (same vendored `column_range`);
    /// a mismatched `min`/length panics in the context.
    fn noise_column(&mut self, x: i32, z: i32) -> NoiseColumn;
    /// `Biome.coldEnoughToSnow` for a snapshot biome at `pos`;
    /// the temperature table is the sampler owner's data.
    fn cold_enough_to_snow(&mut self, biome: BiomeId, pos: [i32; 3]) -> bool;
}

/// Scalar `StartContext` inputs, all caller-supplied dimension
/// facts (seed/sea/Y bounds differ per dimension; nothing here
/// defaults to overworld values).
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BedrockStartContextParams {
    pub seed: i64,
    pub sea_level: i32,
    pub min_y: i32,
    pub max_y: i32,
    /// `ChunkGenerator.getMinY` (superflat answers 0, not the
    /// level minimum — vendored trait doc).
    pub generator_min_y: i32,
    pub generation: WorldGenerationContext,
    /// Vendored `Pipeline::column_range` origin: noise minimum
    /// Y (level minimum for flat). Distinct from level `min_y`
    /// — a data pack's noise may start above the dimension
    /// floor — so the caller states it, never derived here.
    pub column_min_y: i32,
    /// `column_range` height: exact length of every opacity /
    /// noise column the sampler answers.
    pub column_height: i32,
}

/// Why [`BedrockStartContext::new`] refused its params. A refused
/// context is B3 still open, not a context with repaired bounds:
/// silently swapping/clamping Y would start structures against
/// a dimension that does not exist.
#[cfg(all(test, feature = "g3-tests"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StartContextPrepError {
    InvertedYRange { min_y: i32, max_y: i32 },
    NonPositiveGenerationHeight { height: i32 },
    /// `generation.sea_level` and `sea_level` are one vendored
    /// source (`settings.sea_level`); two values would anchor
    /// structures against two seas.
    GenerationSeaLevelMismatch { sea_level: i32, generation_sea_level: i32 },
    GenerationTopOverflow { min_y: i32, height: i32 },
    NonPositiveColumnHeight { height: i32 },
    ColumnTopOverflow { min_y: i32, height: i32 },
}

#[cfg(all(test, feature = "g3-tests"))]
impl std::fmt::Display for StartContextPrepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvertedYRange { min_y, max_y } => {
                write!(f, "start context min_y {min_y} above max_y {max_y}")
            }
            Self::NonPositiveGenerationHeight { height } => {
                write!(f, "start context generation height {height} not positive")
            }
            Self::GenerationSeaLevelMismatch { sea_level, generation_sea_level } => write!(
                f,
                "start context sea_level {sea_level} != generation sea_level {generation_sea_level}"
            ),
            Self::GenerationTopOverflow { min_y, height } => {
                write!(f, "start context generation top overflows: min_y {min_y} height {height}")
            }
            Self::NonPositiveColumnHeight { height } => {
                write!(f, "start context column height {height} not positive")
            }
            Self::ColumnTopOverflow { min_y, height } => {
                write!(f, "start context column top overflows: min_y {min_y} height {height}")
            }
        }
    }
}

/// `StartContext` + `JigsawContext` over a caller
/// [`BedrockTerrainSampler`], answering snapshot [`BiomeId`]s
/// (the pairing [`bedrock_biome_snapshot`] documents: the
/// registry must be the one [`build_structure_registry`] built
/// against the same snapshot, never a Java-bundle registry).
///
/// Failure policy, deliberately unlike vendored
/// `StructureQueries::noise_biomes` (which fabricates
/// `BiomeId(0)` on a failed sample): `noise_biome`/
/// `noise_biomes` panic naming the quart and Bedrock id, because
/// the trait has no error channel and any returned id would be
/// invented terrain. `column_has_valid_biome` can answer
/// honestly, so there a failed/unknown sample counts as not
/// valid (vendored shape) and is recorded instead.
/// [`Self::unknown_bedrock_ids`] / [`Self::failed_biome_samples`]
/// expose what sampling actually hit, for the integrator's B3
/// judgement. The same recording applies to the other direction
/// of the pairing: a `set_valid_biomes` id outside the snapshot
/// (e.g. minted by a Java-bundle registry — the id-space mixing
/// [`bedrock_biome_snapshot`] warns against) can never match a
/// sampled snapshot id, so accepting it silently would be a
/// silent no-spawn; it is recorded in
/// [`Self::out_of_snapshot_valid_biome_ids`] instead of dropped
/// without trace. Old-chunk saved starts keep the trait defaults
/// (fresh generation only, B5). No production sampler exists
/// yet, so constructing this in tests proves the adapter shape,
/// not B3 closure.
#[cfg(all(test, feature = "g3-tests"))]
pub(crate) struct BedrockStartContext<S> {
    sampler: S,
    params: BedrockStartContextParams,
    /// Vendored `StructureQueries` starts with an EMPTY valid
    /// set; only `set_valid_biomes` installs a structure's set
    /// (`None` there = `/place structure`, every biome valid).
    /// Defaulting to all-valid here would let a column check
    /// that runs before any set is installed pass in any biome.
    valid: Option<BTreeSet<BiomeId>>,
    unknown_bedrock_ids: BTreeSet<i32>,
    failed_biome_samples: usize,
    /// Valid-set ids with no snapshot row, cumulative across
    /// `set_valid_biomes` calls (see the failure policy above).
    out_of_snapshot_valid_biome_ids: BTreeSet<BiomeId>,
}

#[cfg(all(test, feature = "g3-tests"))]
impl<S: BedrockTerrainSampler> BedrockStartContext<S> {
    pub fn new(
        sampler: S,
        params: BedrockStartContextParams,
    ) -> Result<Self, StartContextPrepError> {
        if params.min_y > params.max_y {
            return Err(StartContextPrepError::InvertedYRange {
                min_y: params.min_y,
                max_y: params.max_y,
            });
        }
        if params.generation.height <= 0 {
            return Err(StartContextPrepError::NonPositiveGenerationHeight {
                height: params.generation.height,
            });
        }
        if params.generation.sea_level != params.sea_level {
            return Err(StartContextPrepError::GenerationSeaLevelMismatch {
                sea_level: params.sea_level,
                generation_sea_level: params.generation.sea_level,
            });
        }
        if params
            .generation
            .min_y
            .checked_add(params.generation.height - 1)
            .is_none()
        {
            return Err(StartContextPrepError::GenerationTopOverflow {
                min_y: params.generation.min_y,
                height: params.generation.height,
            });
        }
        if params.column_height <= 0 {
            return Err(StartContextPrepError::NonPositiveColumnHeight {
                height: params.column_height,
            });
        }
        if params
            .column_min_y
            .checked_add(params.column_height - 1)
            .is_none()
        {
            return Err(StartContextPrepError::ColumnTopOverflow {
                min_y: params.column_min_y,
                height: params.column_height,
            });
        }
        Ok(Self {
            sampler,
            params,
            valid: Some(BTreeSet::new()),
            unknown_bedrock_ids: BTreeSet::new(),
            failed_biome_samples: 0,
            out_of_snapshot_valid_biome_ids: BTreeSet::new(),
        })
    }

    /// Bedrock ids sampled with no snapshot row, sorted.
    pub fn unknown_bedrock_ids(&self) -> &BTreeSet<i32> {
        &self.unknown_bedrock_ids
    }

    /// Quart samples the sampler could not answer at all.
    pub fn failed_biome_samples(&self) -> usize {
        self.failed_biome_samples
    }

    /// `set_valid_biomes` ids outside the snapshot id space,
    /// sorted. Non-empty means the registry that minted the
    /// valid set is not the snapshot-paired one (B2/B3 pairing
    /// defect): those ids can never match a sampled biome, so
    /// any structure gated on them alone silently never starts
    /// until the pairing is fixed — named here, not hidden.
    pub fn out_of_snapshot_valid_biome_ids(&self) -> &BTreeSet<BiomeId> {
        &self.out_of_snapshot_valid_biome_ids
    }

    pub fn sampler_mut(&mut self) -> &mut S {
        &mut self.sampler
    }

    /// Sampler opacity column, length-checked against the
    /// declared `column_height`. The trait has no error
    /// channel and a padded/truncated column invents opacity,
    /// so a mismatch panics naming both lengths (same policy
    /// as `noise_biome`).
    fn checked_opacity_column(
        &mut self,
        x: i32,
        z: i32,
        kind: HeightmapType,
    ) -> Vec<bool> {
        let column = self.sampler.base_opacity_column(x, z, kind);
        assert_eq!(
            column.len(),
            self.params.column_height as usize,
            "BedrockStartContext: opacity column at ({x}, {z}) has {} cells, declared column_height is {} (B3 sampler gap); refusing to pad/truncate",
            column.len(),
            self.params.column_height
        );
        column
    }

    /// One quart sample as a snapshot id, recording the defect
    /// and answering `None` for failed/unknown samples. Callers
    /// that cannot answer `None` (the trait's `noise_biome`)
    /// turn it into the documented panic.
    fn sample_biome(&mut self, quart: [i32; 3]) -> Option<BiomeId> {
        match self.sampler.bedrock_biome_at_quart(quart) {
            Some(bedrock_id) => match noise_biome_from_bedrock(bedrock_id) {
                Ok(id) => Some(id),
                Err(unknown) => {
                    self.unknown_bedrock_ids.insert(unknown);
                    None
                }
            },
            None => {
                self.failed_biome_samples += 1;
                None
            }
        }
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl<S: BedrockTerrainSampler> JigsawContext for BedrockStartContext<S> {
    fn min_y(&self) -> i32 {
        self.params.min_y
    }

    fn max_y(&self) -> i32 {
        self.params.max_y
    }

    fn base_height(&mut self, x: i32, z: i32, kind: HeightmapType) -> i32 {
        let column = self.checked_opacity_column(x, z, kind);
        // Indexed from `column_min_y` (noise range), but a
        // column with nothing opaque answers the LEVEL minimum,
        // not the column minimum (vendored `Pipeline::base_height`).
        match column.iter().rposition(|opaque| *opaque) {
            Some(index) => self
                .params
                .column_min_y
                .saturating_add(index as i32)
                .saturating_add(1),
            None => self.params.min_y,
        }
    }

    fn column_has_valid_biome(&mut self, x: i32, z: i32, min_y: i32, max_y: i32) -> bool {
        // Split borrows: the scan closure samples through the
        // same recording path as `noise_biome`, minus the panic.
        let valid = self.valid.clone();
        column_has_valid_biome_with(
            valid.as_ref(),
            |quart| self.sample_biome(quart),
            x,
            z,
            min_y,
            max_y,
        )
    }
}

#[cfg(all(test, feature = "g3-tests"))]
impl<S: BedrockTerrainSampler> StartContext for BedrockStartContext<S> {
    fn seed(&self) -> i64 {
        self.params.seed
    }

    fn sea_level(&self) -> i32 {
        self.params.sea_level
    }

    fn generator_min_y(&self) -> i32 {
        self.params.generator_min_y
    }

    fn base_column(&mut self, x: i32, z: i32, kind: HeightmapType) -> Vec<bool> {
        self.checked_opacity_column(x, z, kind)
    }

    fn base_columns_by(
        &mut self,
        x: i32,
        z: i32,
        count: usize,
        kind: &dyn Fn(usize) -> HeightmapType,
    ) -> Vec<Vec<bool>> {
        (0..count)
            .map(|index| self.checked_opacity_column(x, z, kind(index)))
            .collect()
    }

    fn noise_column_into(&mut self, x: i32, z: i32, column: &mut dyn NoiseColumnTarget) {
        let sampled = self.sampler.noise_column(x, z);
        assert_eq!(
            (sampled.min, sampled.blocks.len()),
            (
                self.params.column_min_y,
                self.params.column_height as usize
            ),
            "BedrockStartContext: noise column at ({x}, {z}) is min {} len {}, declared column range is min {} height {} (B3 sampler gap); refusing to rebase/pad/truncate",
            sampled.min,
            sampled.blocks.len(),
            self.params.column_min_y,
            self.params.column_height
        );
        column.resize(sampled.min, sampled.blocks.len());
        for (index, block) in sampled.blocks.into_iter().enumerate() {
            column.set(index, block);
        }
    }

    fn cold_enough_to_snow(&mut self, biome: BiomeId, pos: [i32; 3]) -> bool {
        self.sampler.cold_enough_to_snow(biome, pos)
    }

    fn generation(&self) -> WorldGenerationContext {
        self.params.generation
    }

    fn noise_biome(&mut self, quart: [i32; 3]) -> BiomeId {
        let bedrock = self.sampler.bedrock_biome_at_quart(quart);
        match bedrock {
            Some(bedrock_id) => match noise_biome_from_bedrock(bedrock_id) {
                Ok(id) => id,
                Err(unknown) => {
                    self.unknown_bedrock_ids.insert(unknown);
                    panic!(
                        "BedrockStartContext: no snapshot BiomeId for Bedrock biome {unknown} at quart {quart:?}; refusing to fabricate a biome (B3 sampler/table gap)"
                    )
                }
            },
            None => {
                self.failed_biome_samples += 1;
                panic!(
                    "BedrockStartContext: biome sample failed at quart {quart:?}; refusing to fabricate BiomeId(0) (B3 sampler gap)"
                )
            }
        }
    }

    fn noise_biomes(&mut self, quarts: &[[i32; 3]]) -> Vec<BiomeId> {
        quarts.iter().map(|quart| self.noise_biome(*quart)).collect()
    }

    fn set_valid_biomes(&mut self, biomes: Option<&BTreeSet<BiomeId>>) {
        if let Some(biomes) = biomes {
            // Record ids this context can never answer (outside
            // the snapshot): keeping them in `valid` is harmless
            // (they never match a sample), dropping the evidence
            // would hide a registry/context id-space mismatch.
            self.out_of_snapshot_valid_biome_ids.extend(
                biomes
                    .iter()
                    .copied()
                    .filter(|id| bedrock_id_for_horizon_biome(*id).is_none()),
            );
        }
        self.valid = biomes.cloned();
    }
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;

    // NOTE: unexecuted in this lane (no cargo); module is mounted
    // (lib.rs:220 / mod.rs:70) so the integrator's build runs them.
    // They pin only the pure cores; bundle-backed behaviour (B2/B3)
    // has no test here because there is no bundle to test against.

    #[test]
    fn locate_name_matching_fills_missing_namespace_like_vendored() {
        // Bare and empty-namespace queries name the stored
        // `minecraft:` entry (vendored `name_matches`); a foreign
        // namespace is never guessed to be vanilla, and exact
        // spelling still matches even for non-identifier names.
        assert!(structure_name_matches("minecraft:village_plains", "village_plains"));
        assert!(structure_name_matches("minecraft:village_plains", ":village_plains"));
        assert!(structure_name_matches("minecraft:village_plains", "minecraft:village_plains"));
        assert!(!structure_name_matches("minecraft:village_plains", "custom:village_plains"));
        assert!(!structure_name_matches("minecraft:village_plains", "village_desert"));
        assert!(structure_name_matches("Not An Id", "Not An Id"));
        assert!(!structure_name_matches("Not An Id", "not an id"));
    }

    #[test]
    fn writable_box_matches_vendored_shape() {
        let b = writable_chunk_box(ChunkPos::new(2, -3), -64, 384);
        assert_eq!(b.min, [32, -63, -48]);
        assert_eq!(b.max, [47, 319, -33]);
    }

    #[test]
    fn group_by_step_preserves_registry_order_and_drops_out_of_range() {
        let by_step = group_by_step([("a", 4), ("b", 4), ("c", 3), ("d", 99)]);
        assert_eq!(by_step.len(), STEPS.len());
        assert_eq!(by_step[4], vec![0, 1]);
        assert_eq!(by_step[3], vec![2]);
        assert_eq!(by_step.iter().map(|s| s.len()).sum::<usize>(), 3);
    }

    #[test]
    fn possible_sets_need_a_biome_intersection() {
        let sets = vec![
            vec![BTreeSet::from([BiomeId(1)])],
            vec![BTreeSet::from([BiomeId(2)]), BTreeSet::from([BiomeId(3)])],
            vec![],
        ];
        assert_eq!(
            possible_set_indices(&sets, &BTreeSet::from([BiomeId(3)])),
            vec![1]
        );
        assert!(possible_set_indices(&sets, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn reference_predicate_is_horizontal_only() {
        let b = BoundingBox::new([-20, -64, 0], [-1, 320, 15]);
        assert!(box_references_chunk(&b, ChunkPos::new(-1, 0)));
        assert!(!box_references_chunk(&b, ChunkPos::new(0, 0)));
        assert!(!box_references_chunk(&b, ChunkPos::new(-1, 1)));
    }

    #[test]
    fn extreme_chunk_coords_clamp_instead_of_wrapping() {
        // Canonical-owner semantics: faces clamp at the i32 edge
        // instead of wrapping (the old local duplicate flipped a
        // past-edge column into a near-full-range box and wrapped
        // min_y + 1 to i32::MIN).
        let b = writable_chunk_box(ChunkPos::new(i32::MAX, i32::MIN), i32::MAX, 384);
        assert_eq!(b.min, [i32::MAX, i32::MAX, i32::MIN]);
        assert_eq!(b.max, [i32::MAX, i32::MAX, i32::MIN]);
        // A box on the last representable block column references
        // the last in-range chunk (bx + 15 == i32::MAX) but not
        // the first past-edge chunk, whose column starts at
        // i32::MAX + 1 (wrapping used to report it as referencing).
        let edge = BoundingBox::new([i32::MAX, 0, 0], [i32::MAX, 0, 15]);
        assert!(box_references_chunk(&edge, ChunkPos::new(134_217_727, 0)));
        assert!(!box_references_chunk(&edge, ChunkPos::new(134_217_728, 0)));
        assert!(!box_references_chunk(&b, ChunkPos::new(i32::MAX, i32::MIN)));
    }

    #[test]
    fn overlay_world_answers_max_y_registry_and_inside_height() {
        use horizon_core::nbt::Tag;
        let state = |name: &str| {
            Tag::compound([("id", Tag::String(name.into()))])
        };
        let java: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![state("minecraft:air"), state("minecraft:stone")]),
                ),
                (
                    "defaults",
                    Tag::compound([
                        ("minecraft:air", Tag::Int(0)),
                        ("minecraft:stone", Tag::Int(1)),
                    ]),
                ),
            ]))
            .expect("synthetic registry"),
        ));
        let mut overlay = crate::worldgen::Overlay::default();
        let mut world = OverlayWorld::new(&mut overlay, java, 42, 63, -64, 319);
        assert_eq!(world.max_y(), Ok(319));
        assert_eq!(world.min_y(), Ok(-64));
        assert_eq!(world.inside_build_height([0, 319, 0]), Ok(true));
        assert_eq!(world.inside_build_height([0, 320, 0]), Ok(false));
        assert!(world.block_registry().is_some());
        assert_eq!(world.generation().height, 384);
        // Sparse overlay reads air; unknown Java id write is refused
        // and counted, never stamped.
        assert_eq!(
            world.block([5, 64, 5]),
            Ok(java.default_state("minecraft:air").unwrap())
        );
        assert_eq!(world.set_block([5, 64, 5], BlockStateId(9999), 0), Ok(false));
        assert_eq!(world.untranslated_writes, 1);
        assert!(world.overlay.is_empty());
    }

    #[test]
    fn step_names_are_the_vanilla_eleven() {
        assert_eq!(step_name(0), Some("raw_generation"));
        assert_eq!(step_name(4), Some("surface_structures"));
        assert_eq!(step_name(10), Some("top_layer_modification"));
        assert_eq!(step_name(11), None);
    }

    fn satisfied_contract() -> BundleContract {
        BundleContract {
            era: BundleEra::Pinned121Era,
            structure_registry_supplied: true,
            structure_resources_supplied: true,
            feature_bindings_supplied: true,
            start_context_supplied: true,
            ring_policy: RingPolicy::InjectedTable,
            saved_start_divergence_accepted: true,
            side_channels_supplied: true,
            concurrency_divergence_accepted: true,
            production_caller_wired: true,
        }
    }

    #[test]
    fn default_contract_is_fully_blocked_b1_through_b8_except_resolved_b6() {
        // The honest state of this repo: no bundle, no caller.
        let contract = BundleContract::default();
        assert!(!contract.is_satisfied());
        let codes: BTreeSet<&str> =
            contract.blockers().iter().map(|b| b.code()).collect();
        assert_eq!(
            codes,
            BTreeSet::from(["B1", "B2", "B3", "B4", "B5", "B7", "B8"])
        );
    }

    #[test]
    fn satisfied_contract_has_no_blockers() {
        let contract = satisfied_contract();
        assert!(contract.blockers().is_empty());
        assert!(contract.is_satisfied());
    }

    #[test]
    fn unfiltered_26_3_bundle_blocks_even_when_rest_is_supplied() {
        let mut contract = satisfied_contract();
        contract.era = BundleEra::Java26_3Unfiltered;
        assert_eq!(contract.blockers(), vec![BundleBlocker::BundleEra]);
        // The same bundle behind a proven 1.21 filter unblocks B2.
        contract.era = BundleEra::Java26_3WithProven121Filter;
        assert!(contract.is_satisfied());
    }

    #[test]
    fn missing_bundle_blocks_even_if_pieces_claim_supplied() {
        // Claiming registry/resources/bindings without a bundle era
        // they could have come from is incoherent, not satisfied.
        let mut contract = satisfied_contract();
        contract.era = BundleEra::Missing;
        assert_eq!(contract.blockers(), vec![BundleBlocker::BundleEra]);
        assert!(!contract.is_satisfied());
    }

    #[test]
    fn ring_policy_must_be_decided_not_defaulted() {
        let mut contract = satisfied_contract();
        contract.ring_policy = RingPolicy::Undecided;
        assert_eq!(contract.blockers(), vec![BundleBlocker::RingPolicy]);
        // Explicitly accepting no ring starts is a decision.
        contract.ring_policy = RingPolicy::ExplicitlyEmptyNoRingStarts;
        assert!(contract.is_satisfied());
    }

    #[test]
    fn references_reorder_is_long_set_order_within_structure_slots() {
        // (structure, chunk) items in scan order; structure 1's
        // slots are 0,2,3 and structure 2's are 1,4. The zero
        // chunk key (0,0) iterates first within its structure
        // (vanilla set order), and no item crosses structures.
        let mut items = vec![
            (1usize, (3, 4)),
            (2usize, (5, 5)),
            (1usize, (0, 0)),
            (1usize, (-2, 7)),
            (2usize, (0, 0)),
        ];
        let before = items.clone();
        reorder_by_long_set(&mut items, |i| i.0, |i| i.1);
        // Same multiset, structure slots preserved.
        let mut sorted = items.clone();
        sorted.sort_unstable();
        let mut want = before.clone();
        want.sort_unstable();
        assert_eq!(sorted, want);
        for (i, item) in items.iter().enumerate() {
            assert_eq!(item.0, before[i].0, "slot {i} changed structure");
        }
        // Zero key first in each structure's slots.
        assert_eq!(items[0], (1, (0, 0)));
        assert_eq!(items[1], (2, (0, 0)));
        // Singletons / empty are untouched.
        let mut one = vec![(9usize, (1, 1))];
        reorder_by_long_set(&mut one, |i| i.0, |i| i.1);
        assert_eq!(one, vec![(9, (1, 1))]);
    }

    #[test]
    fn references_reorder_duplicate_chunk_keeps_slot_and_drops_nothing() {
        // Two starts of one structure in one chunk would feed a
        // duplicate key to `iteration_order` (its contract forbids
        // it; debug builds assert). The later duplicate keeps its
        // slot, the first occurrences permute among theirs, and
        // no start is dropped. Tags make the items distinguishable.
        let mut items = vec![
            (1usize, (3, 4), "a"),
            (1usize, (3, 4), "dup"),
            (1usize, (0, 0), "zero"),
        ];
        reorder_by_long_set(&mut items, |i| i.0, |i| i.1);
        assert_eq!(items.len(), 3);
        assert_eq!(items[1], (1, (3, 4), "dup"), "duplicate moved");
        // Zero key iterates first among the participating slots.
        assert_eq!(items[0], (1, (0, 0), "zero"));
        assert_eq!(items[2], (1, (3, 4), "a"));
    }

    #[test]
    fn adapter_gate_refuses_default_contract_with_b2_b3_open() {
        // Today's honest state: gate refuses, so apply_adapter_chunk
        // returns Blocked before touching overlay/context/random.
        let blockers = adapter_gate(&BundleContract::default())
            .expect_err("default contract must not pass the gate");
        let codes: BTreeSet<&str> = blockers.iter().map(|b| b.code()).collect();
        assert!(codes.contains("B2"), "bundle blocker missing: {codes:?}");
        assert!(codes.contains("B3"), "start-context blocker missing: {codes:?}");
        let outcome = AdapterOutcome::Blocked { blockers };
        assert!(!outcome.stamped());
        assert!(outcome.blocker_codes().contains(&"B2"));
        assert!(outcome.blocker_codes().contains(&"B3"));
    }

    #[test]
    fn adapter_gate_b2_b3_are_each_independently_blocking() {
        // Supplying everything except the bundle (B2) still blocks…
        let mut contract = satisfied_contract();
        contract.era = BundleEra::Missing;
        assert_eq!(
            adapter_gate(&contract),
            Err(vec![BundleBlocker::BundleEra])
        );
        // …and supplying everything except StartContext (B3) still blocks.
        let mut contract = satisfied_contract();
        contract.start_context_supplied = false;
        assert_eq!(
            adapter_gate(&contract),
            Err(vec![BundleBlocker::StartContext])
        );
        // Only the fully-claimed contract passes; passing is not a
        // live claim (bundle truth is the caller's, see header).
        assert_eq!(adapter_gate(&satisfied_contract()), Ok(()));
    }

    #[test]
    fn placed_outcome_reports_stamp_and_no_blockers() {
        let outcome = AdapterOutcome::Placed {
            references: 2,
            report: PlaceReport { placed: 2, errors: 0 },
            untranslated_writes: 1,
            untranslated_reads: 0,
        };
        assert!(outcome.stamped());
        assert!(outcome.blocker_codes().is_empty());
    }

    #[test]
    fn start_shard_of_single_shard_is_zero_not_a_32_bit_shift() {
        // Regression: the vendored shift is `32 - trailing_zeros`,
        // i.e. 32 for one shard — a debug/test panic on `u32`.
        // Every key lands on the only shard.
        for key in [(0, 0), (1, -1), (i32::MAX, i32::MIN), (-8, 8)] {
            assert_eq!(start_shard_of(key, 1), 0);
            assert!(start_shard_of(key, START_SHARDS) < START_SHARDS);
        }
    }

    #[test]
    fn start_cache_rotates_generations_and_promotes_old_hits() {
        // One shard, room for 2 chunks per generation.
        let cache: StartCache<i32> = StartCache::with_limits(1, 2, 100);
        assert_eq!(cache.census(), (0, 0));
        cache.insert_first((0, 0), 10, true);
        cache.insert_first((1, 0), 11, false);
        // Third insert rotates {0,1} to old; nothing is lost yet.
        cache.insert_first((2, 0), 12, true);
        assert_eq!(cache.census(), (3, 2));
        // Old-generation hit promotes back to new.
        assert_eq!(cache.get((0, 0)), Some(10));
        assert_eq!(cache.census(), (3, 2));
        // New is full again ({2,0}); next insert rotates it to old,
        // evicting the previous old generation ({1}) entirely.
        cache.insert_first((3, 0), 13, false);
        assert_eq!(cache.get((1, 0)), None);
        assert_eq!(cache.get((2, 0)), Some(12));
        assert_eq!(cache.get((3, 0)), Some(13));
        cache.clear();
        assert_eq!(cache.census(), (0, 0));
        assert_eq!(cache.get((3, 0)), None);
    }

    #[test]
    fn start_cache_held_limit_rotates_only_on_start_holding_chunks() {
        // Generous chunk limit, one held chunk per generation:
        // empty chunks never trigger rotation (vendored `put`).
        let cache: StartCache<i32> = StartCache::with_limits(1, 100, 1);
        cache.insert_first((0, 0), 10, true);
        cache.insert_first((1, 0), 11, false);
        cache.insert_first((2, 0), 12, false);
        assert_eq!(cache.census(), (3, 1));
        // A second held chunk rotates the whole new generation.
        cache.insert_first((3, 0), 13, true);
        assert_eq!(cache.census(), (4, 2));
        assert_eq!(cache.get((0, 0)), Some(10));
    }

    #[test]
    fn start_cache_first_build_wins() {
        let cache: StartCache<i32> = StartCache::with_limits(1, 10, 10);
        assert_eq!(cache.insert_first((4, 4), 1, true), 1);
        // Duplicate concurrent build is dropped, not merged.
        assert_eq!(cache.insert_first((4, 4), 2, true), 1);
        assert_eq!(cache.get((4, 4)), Some(1));
        assert_eq!(cache.census(), (1, 1));
    }

    #[test]
    fn start_cache_production_bounds_match_vendored() {
        assert_eq!(START_CACHE_LIMIT, 262_144);
        assert_eq!(START_HELD_LIMIT, 2_048);
        assert_eq!(START_SHARDS, 64);
        let cache: StartCache<i32> = StartCache::new();
        assert_eq!(cache.limit, START_CACHE_LIMIT / START_SHARDS);
        assert_eq!(cache.held_limit, START_HELD_LIMIT / START_SHARDS);
        // Neighbouring chunks spread across shards (vendored hash).
        let shards: BTreeSet<usize> = (0..64)
            .map(|x| start_shard_of((x, 0), START_SHARDS))
            .collect();
        assert!(shards.len() > 32, "only {} shards used", shards.len());
    }

    #[test]
    fn each_missing_piece_reports_its_own_blocker() {
        let mut contract = satisfied_contract();
        contract.structure_resources_supplied = false;
        contract.side_channels_supplied = false;
        contract.production_caller_wired = false;
        assert_eq!(
            contract.blockers(),
            vec![
                BundleBlocker::NoProductionCaller,
                BundleBlocker::StructureResources,
                BundleBlocker::SideChannels,
            ]
        );
    }

    #[test]
    fn biome_snapshot_is_name_sorted_and_round_trips_every_row() {
        let snapshot = bedrock_biome_snapshot();
        assert_eq!(snapshot.len(), BEDROCK_BIOME_IDS.len());
        assert!(snapshot.windows(2).all(|w| w[0].1 < w[1].1));
        for (i, (bedrock, name)) in snapshot.iter().enumerate() {
            let id = BiomeId(i as u32);
            assert_eq!(horizon_biome_id_named(name), Some(id));
            assert_eq!(
                horizon_biome_id_named(&format!("minecraft:{name}")),
                Some(id)
            );
            assert_eq!(horizon_biome_id_for_bedrock(*bedrock), Some(id));
            assert_eq!(bedrock_id_for_horizon_biome(id), Some(*bedrock));
            assert_eq!(horizon_biome_name(id), Some(*name));
        }
        // Snapshot ids are name-order indices, not Bedrock ids:
        // plains is Bedrock 1 but must not read back as BiomeId(1)
        // unless the sorted table really puts it there.
        let plains = horizon_biome_id_named("minecraft:plains").unwrap();
        assert_eq!(bedrock_id_for_horizon_biome(plains), Some(1));
        assert_eq!(horizon_biome_name(plains), Some("plains"));
    }

    #[test]
    fn biome_snapshot_unknowns_resolve_to_none_never_substituted() {
        // 20 = extreme_hills_edge, deliberately no Horizon row.
        assert_eq!(horizon_biome_id_for_bedrock(20), None);
        assert_eq!(horizon_biome_id_for_bedrock(999), None);
        assert_eq!(horizon_biome_id_named("minecraft:end_highlands"), None);
        assert_eq!(horizon_biome_id_named("minecraft:the_void"), None);
        assert_eq!(bedrock_id_for_horizon_biome(BiomeId(u32::MAX)), None);
        assert_eq!(horizon_biome_name(BiomeId(u32::MAX)), None);
    }

    #[test]
    fn possible_biome_ids_refuses_unknown_bedrock_ids_loudly() {
        let ok = possible_biome_ids([1, 2, 1]).unwrap();
        assert_eq!(ok.len(), 2);
        assert!(ok.contains(&horizon_biome_id_named("plains").unwrap()));
        // Unknowns are named (sorted, deduplicated), not dropped:
        // dropping one would silently filter its structure sets.
        assert_eq!(possible_biome_ids([1, 999, 20, 999]), Err(vec![20, 999]));
    }

    #[test]
    fn structure_biome_set_mirrors_vendored_holder_forms() {
        let tags = BTreeMap::from([(
            "minecraft:has_structure/village_plains".to_owned(),
            vec![
                "minecraft:plains".to_owned(),
                "minecraft:sunflower_plains".to_owned(),
                // Unknown member names nothing, as vendored.
                "minecraft:end_highlands".to_owned(),
            ],
        )]);
        let plains = horizon_biome_id_named("plains").unwrap();
        let sunflower = horizon_biome_id_named("sunflower_plains").unwrap();
        let desert = horizon_biome_id_named("desert").unwrap();
        // Bare tag string.
        assert_eq!(
            structure_biome_set(
                &serde_json::json!("#minecraft:has_structure/village_plains"),
                &tags
            )
            .unwrap(),
            BTreeSet::from([plains, sunflower])
        );
        // List mixing names and tags; non-strings skipped (vendored).
        assert_eq!(
            structure_biome_set(
                &serde_json::json!([
                    "minecraft:desert",
                    "#minecraft:has_structure/village_plains",
                    7
                ]),
                &tags
            )
            .unwrap(),
            BTreeSet::from([desert, plains, sunflower])
        );
        // Absent/unknown names nothing; unshipped tag data = empty,
        // never invented membership.
        assert!(structure_biome_set(&serde_json::Value::Null, &tags)
            .unwrap()
            .is_empty());
        assert!(structure_biome_set(
            &serde_json::json!("minecraft:end_highlands"),
            &tags
        )
        .unwrap()
        .is_empty());
        assert!(structure_biome_set(
            &serde_json::json!("#minecraft:has_structure/village_plains"),
            &BTreeMap::new()
        )
        .unwrap()
        .is_empty());
        // neoforge:any is the whole snapshot (holder_set combinator).
        assert_eq!(
            structure_biome_set(
                &serde_json::json!({"type": "neoforge:any"}),
                &tags
            )
            .unwrap()
            .len(),
            bedrock_biome_snapshot().len()
        );
    }

    fn bundle_maps(
        structures: &[(&str, serde_json::Value)],
        sets: &[(&str, serde_json::Value)],
    ) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        let text = |l: &[(&str, serde_json::Value)]| {
            l.iter()
                .map(|(k, v)| ((*k).to_owned(), v.to_string()))
                .collect()
        };
        (text(structures), text(sets))
    }

    /// The one igloo structure fixture shared by the registry
    /// tests below (single owner; was duplicated per test).
    fn igloo_structure() -> (&'static str, serde_json::Value) {
        (
            "minecraft:igloo",
            serde_json::json!({"type": "minecraft:igloo",
                "biomes": "#minecraft:has_structure/igloo",
                "step": "surface_structures"}),
        )
    }

    #[test]
    fn build_registry_refuses_the_missing_bundle_of_this_repo() {
        // Empty maps are today's honest state: refused, so nobody
        // can flip structure_registry_supplied on an empty build.
        assert_eq!(
            build_structure_registry(
                &BTreeMap::new(),
                &BTreeMap::new(),
                BTreeMap::new(),
                &BTreeMap::new()
            )
            .unwrap_err(),
            BundlePrepError::NoStructures
        );
        let (structures, _) = bundle_maps(
            &[igloo_structure()],
            &[],
        );
        assert_eq!(
            build_structure_registry(
                &structures,
                &BTreeMap::new(),
                BTreeMap::new(),
                &BTreeMap::new()
            )
            .unwrap_err(),
            BundlePrepError::NoStructureSets
        );
    }

    #[test]
    fn build_registry_audits_empty_biomes_until_tag_data_lands() {
        let (structures, sets) = bundle_maps(
            &[igloo_structure()],
            &[(
                "minecraft:igloos",
                serde_json::json!({"structures": [
                    {"structure": "minecraft:igloo", "weight": 1}],
                    "placement": {"type": "minecraft:random_spread",
                        "spacing": 32, "separation": 8, "salt": 14357617}}),
            )],
        );
        // No tag data (this tree today): builds, but the audit
        // names the structure that can never start.
        let (registry, audit) = build_structure_registry(
            &structures,
            &sets,
            BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!((audit.structures, audit.sets, audit.pools_supplied), (1, 1, 0));
        assert_eq!(audit.empty_biome_structures, vec!["minecraft:igloo"]);
        assert!(!audit.is_clean());
        assert!(registry.structures[0].biomes.is_empty());
        // Caller-supplied tag data resolves into snapshot ids and
        // the audit goes clean — prep only, era still unclaimed.
        let tags = BTreeMap::from([(
            "minecraft:has_structure/igloo".to_owned(),
            vec!["minecraft:snowy_plains".to_owned()],
        )]);
        let (registry, audit) =
            build_structure_registry(&structures, &sets, BTreeMap::new(), &tags)
                .unwrap();
        assert!(audit.is_clean(), "{audit:?}");
        assert_eq!(
            registry.structures[0].biomes,
            BTreeSet::from([horizon_biome_id_named("snowy_plains").unwrap()])
        );
        assert_eq!(registry.structures[0].step, 4);
    }

    #[test]
    fn build_registry_names_unsupported_and_empty_sets() {
        let (structures, sets) = bundle_maps(
            &[(
                "example:tower",
                serde_json::json!({"type": "example:tower",
                    "biomes": "minecraft:plains",
                    "step": "surface_structures"}),
            )],
            &[
                (
                    "example:towers",
                    serde_json::json!({"structures": [
                        {"structure": "example:tower", "weight": 1}],
                        "placement": {"type": "minecraft:random_spread",
                            "spacing": 32, "separation": 8, "salt": 1}}),
                ),
                (
                    "example:empty",
                    serde_json::json!({"structures": [],
                        "placement": {"type": "minecraft:random_spread",
                            "spacing": 32, "separation": 8, "salt": 2}}),
                ),
            ],
        );
        let (_, audit) = build_structure_registry(
            &structures,
            &sets,
            BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(audit.unsupported_structures, vec!["example:tower"]);
        assert_eq!(audit.empty_sets, vec!["example:empty"]);
        assert!(!audit.is_clean());
        // Malformed JSON is a decode refusal, not a panic/empty.
        let bad = BTreeMap::from([("x:y".to_owned(), "{".to_owned())]);
        assert!(matches!(
            build_structure_registry(&bad, &sets, BTreeMap::new(), &BTreeMap::new()),
            Err(BundlePrepError::Decode(_))
        ));
    }

    #[test]
    fn build_registry_names_jigsaw_whose_start_pool_was_not_supplied() {
        // A jigsaw structure with resolvable biomes audited clean
        // even when its template pool was never supplied: vendored
        // `Pools::get` then misses and the start produces no
        // pieces, silently. The audit must name it (and a jigsaw
        // with no `start_pool` field at all, which vendored
        // decode defaults to `""`).
        let (structures, sets) = bundle_maps(
            &[
                (
                    "minecraft:village_plains",
                    serde_json::json!({"type": "minecraft:jigsaw",
                        "biomes": "minecraft:plains",
                        "step": "surface_structures", "size": 6,
                        "start_pool":
                            "minecraft:village/plains/town_centers",
                        "start_height": {"absolute": 0}}),
                ),
                (
                    "minecraft:pillager_outpost",
                    serde_json::json!({"type": "minecraft:jigsaw",
                        "biomes": "minecraft:plains",
                        "step": "surface_structures", "size": 1,
                        "start_height": {"absolute": 0}}),
                ),
            ],
            &[(
                "minecraft:villages",
                serde_json::json!({"structures": [
                    {"structure": "minecraft:village_plains",
                     "weight": 1},
                    {"structure": "minecraft:pillager_outpost",
                     "weight": 1}],
                    "placement": {"type": "minecraft:random_spread",
                        "spacing": 32, "separation": 8, "salt": 10387312}}),
            )],
        );
        let (_, audit) = build_structure_registry(
            &structures,
            &sets,
            BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(audit.empty_biome_structures.is_empty(), "{audit:?}");
        assert!(audit.unsupported_structures.is_empty(), "{audit:?}");
        assert_eq!(
            audit.missing_start_pool_structures,
            vec!["minecraft:pillager_outpost", "minecraft:village_plains"]
        );
        assert!(!audit.is_clean());
        // A bare (un-namespaced) pool key does not satisfy the
        // exact-name vendored lookup: still missing, not clean.
        let bare = BTreeMap::from([(
            "village/plains/town_centers".to_owned(),
            "{}".to_owned(),
        )]);
        let (_, audit) =
            build_structure_registry(&structures, &sets, bare, &BTreeMap::new())
                .unwrap();
        assert_eq!(audit.missing_start_pool_structures.len(), 2);
        assert!(!audit.is_clean());
        // Exact start_pool supplied for the village; the outpost
        // still has none, so only it remains named. Pool JSON is
        // decoded lazily by vendored `Pools`, so presence of the
        // key is all this audit can honestly check.
        let pools = BTreeMap::from([(
            "minecraft:village/plains/town_centers".to_owned(),
            "{}".to_owned(),
        )]);
        let (_, audit) =
            build_structure_registry(&structures, &sets, pools, &BTreeMap::new())
                .unwrap();
        assert_eq!(
            audit.missing_start_pool_structures,
            vec!["minecraft:pillager_outpost"]
        );
        assert!(!audit.is_clean());
    }

    #[test]
    fn quart_and_noise_biome_cores_floor_and_refuse_unknowns() {
        // Quart positions route through the horizon-core biome
        // owner (local quart_pos duplicate deleted): negatives
        // floor, never truncate.
        let quart_pos = |b: [i32; 3]| {
            horizon_core::biome::noise_quart_at_block(
                horizon_core::position::BlockPos::new(b[0], b[1], b[2]),
            )
        };
        assert_eq!(quart_pos([0, 63, -1]), [0, 15, -1]);
        assert_eq!(quart_pos([-5, -64, 7]), [-2, -16, 1]);
        // Plains (Bedrock 1) maps to its snapshot id; an id with
        // no row errors by name instead of fabricating BiomeId(0).
        assert_eq!(
            noise_biome_from_bedrock(1),
            Ok(horizon_biome_id_named("plains").unwrap())
        );
        assert_eq!(noise_biome_from_bedrock(20), Err(20));
    }

    #[test]
    fn column_valid_biome_mirrors_vendored_quart_scan() {
        let plains = horizon_biome_id_named("plains").unwrap();
        let desert = horizon_biome_id_named("desert").unwrap();
        let valid = BTreeSet::from([plains]);
        // Hit only at quart y = 2 (block 8..=11); scan reaches it.
        let mut seen = Vec::new();
        assert!(column_has_valid_biome_with(
            Some(&valid),
            |q| {
                seen.push(q);
                Some(if q[1] == 2 { plains } else { desert })
            },
            5,
            -9,
            0,
            15
        ));
        assert_eq!(seen, vec![[1, 0, -3], [1, 1, -3], [1, 2, -3]]);
        // Failed samples never count, even under the all-valid
        // predicate; a successful sample under it always counts.
        assert!(!column_has_valid_biome_with(None, |_| None, 0, 0, 0, 63));
        assert!(column_has_valid_biome_with(
            None,
            |_| Some(desert),
            0,
            0,
            0,
            63
        ));
        // Inverted range: false without sampling (vendored shape).
        assert!(!column_has_valid_biome_with(
            Some(&valid),
            |_| panic!("must not sample"),
            0,
            0,
            64,
            0
        ));
        // Negative Y floors: -64..=-1 is quarts -16..=-1.
        let mut count = 0;
        assert!(!column_has_valid_biome_with(
            Some(&valid),
            |q| {
                count += 1;
                assert!((-16..=-1).contains(&q[1]));
                Some(desert)
            },
            0,
            0,
            -64,
            -1
        ));
        assert_eq!(count, 16);
    }

    #[test]
    fn first_free_height_is_above_highest_opaque_or_min_y() {
        // Indexed from min_y: opaque at -64 and -62, free above.
        assert_eq!(first_free_height(-64, &[true, false, true, false]), -61);
        // Nothing counts: level min_y itself (vendored contract).
        assert_eq!(first_free_height(-64, &[false, false]), -64);
        assert_eq!(first_free_height(-64, &[]), -64);
        assert_eq!(first_free_height(0, &[true]), 1);
    }
    /// Test sampler: plains (Bedrock 1) at quart y >= 0, desert
    /// (Bedrock 2) below, unknown 20 at quart x = 99, failed
    /// sample at quart x = 98. Opacity/noise/cold are fixed
    /// shapes pinning delegation, not terrain claims.
    struct FakeSampler;

    impl BedrockTerrainSampler for FakeSampler {
        fn bedrock_biome_at_quart(&mut self, quart: [i32; 3]) -> Option<i32> {
            match quart[0] {
                99 => Some(20),
                98 => None,
                _ => Some(if quart[1] >= 0 { 1 } else { 2 }),
            }
        }
        fn base_opacity_column(
            &mut self,
            _x: i32,
            _z: i32,
            _kind: HeightmapType,
        ) -> Vec<bool> {
            vec![true, false, true]
        }
        fn noise_column(&mut self, _x: i32, _z: i32) -> NoiseColumn {
            NoiseColumn {
                min: -64,
                blocks: vec![
                    horizon_world::worldgen::structure::start::NoiseBlock::Solid,
                    horizon_world::worldgen::structure::start::NoiseBlock::Air,
                    horizon_world::worldgen::structure::start::NoiseBlock::Solid,
                ],
            }
        }
        fn cold_enough_to_snow(&mut self, biome: BiomeId, pos: [i32; 3]) -> bool {
            biome == horizon_biome_id_named("snowy_plains").unwrap() && pos[1] > 64
        }
    }

    /// The one fake start-context parameter set shared by
    /// `fake_context` / `bad_column_context` (single owner; was
    /// duplicated verbatim in both).
    fn fake_params() -> BedrockStartContextParams {
        BedrockStartContextParams {
            seed: 42,
            sea_level: 63,
            min_y: -64,
            max_y: 319,
            generator_min_y: -64,
            generation: WorldGenerationContext::new(-64, 384, 63),
            // Fake columns are 3 cells from -64 (delegation
            // shape, not a dimension claim).
            column_min_y: -64,
            column_height: 3,
        }
    }

    fn fake_context() -> BedrockStartContext<FakeSampler> {
        BedrockStartContext::new(FakeSampler, fake_params()).unwrap()
    }

    #[test]
    fn start_context_refuses_inverted_or_empty_bounds() {
        let params = BedrockStartContextParams {
            seed: 0,
            sea_level: 63,
            min_y: 10,
            max_y: -10,
            generator_min_y: 10,
            generation: WorldGenerationContext::new(-64, 384, 63),
            column_min_y: -64,
            column_height: 3,
        };
        assert!(matches!(
            BedrockStartContext::new(FakeSampler, params),
            Err(StartContextPrepError::InvertedYRange {
                min_y: 10,
                max_y: -10
            })
        ));
        let params = BedrockStartContextParams {
            min_y: -64,
            max_y: 319,
            generation: WorldGenerationContext::new(-64, 0, 63),
            ..params
        };
        assert!(matches!(
            BedrockStartContext::new(FakeSampler, params),
            Err(StartContextPrepError::NonPositiveGenerationHeight { height: 0 })
        ));
        // Two seas / overflowing tops / empty column range are
        // refused, never repaired.
        let base = BedrockStartContextParams {
            min_y: -64,
            max_y: 319,
            generation: WorldGenerationContext::new(-64, 384, 63),
            ..params
        };
        assert!(matches!(
            BedrockStartContext::new(
                FakeSampler,
                BedrockStartContextParams {
                    generation: WorldGenerationContext::new(-64, 384, 62),
                    ..base
                }
            ),
            Err(StartContextPrepError::GenerationSeaLevelMismatch {
                sea_level: 63,
                generation_sea_level: 62
            })
        ));
        assert!(matches!(
            BedrockStartContext::new(
                FakeSampler,
                BedrockStartContextParams {
                    generation: WorldGenerationContext::new(i32::MAX - 1, 384, 63),
                    ..base
                }
            ),
            Err(StartContextPrepError::GenerationTopOverflow { .. })
        ));
        assert!(matches!(
            BedrockStartContext::new(
                FakeSampler,
                BedrockStartContextParams { column_height: 0, ..base }
            ),
            Err(StartContextPrepError::NonPositiveColumnHeight { height: 0 })
        ));
        assert!(matches!(
            BedrockStartContext::new(
                FakeSampler,
                BedrockStartContextParams {
                    column_min_y: i32::MAX - 1,
                    ..base
                }
            ),
            Err(StartContextPrepError::ColumnTopOverflow { .. })
        ));
    }

    #[test]
    fn start_context_answers_snapshot_ids_and_delegates_columns() {
        let mut context = fake_context();
        assert_eq!(
            (context.seed(), context.sea_level(), context.min_y(), context.max_y()),
            (42, 63, -64, 319)
        );
        assert_eq!(context.generator_min_y(), -64);
        assert_eq!(
            context.generation(),
            WorldGenerationContext::new(-64, 384, 63)
        );
        let plains = horizon_biome_id_named("plains").unwrap();
        let desert = horizon_biome_id_named("desert").unwrap();
        assert_eq!(context.noise_biome([0, 0, 0]), plains);
        assert_eq!(
            context.noise_biomes(&[[0, -1, 0], [1, 2, 3]]),
            vec![desert, plains]
        );
        // Opacity [true, false, true] from min_y -64: free at -61.
        assert_eq!(
            context.base_height(0, 0, HeightmapType::WorldSurfaceWg),
            -61
        );
        assert_eq!(
            context.base_columns_by(0, 0, 2, &|_| HeightmapType::OceanFloorWg),
            vec![vec![true, false, true]; 2]
        );
        let column = context.noise_column(0, 0);
        assert_eq!(column.min, -64);
        assert_eq!(
            column.get(-64),
            horizon_world::worldgen::structure::start::NoiseBlock::Solid
        );
        let snowy = horizon_biome_id_named("snowy_plains").unwrap();
        assert!(context.cold_enough_to_snow(snowy, [0, 100, 0]));
        assert!(!context.cold_enough_to_snow(plains, [0, 100, 0]));
        assert!(context.unknown_bedrock_ids().is_empty());
        assert_eq!(context.failed_biome_samples(), 0);
    }

    #[test]
    fn start_context_column_scan_records_unknowns_without_fabricating() {
        let mut context = fake_context();
        let plains = horizon_biome_id_named("plains").unwrap();
        // Vendored default valid set is EMPTY: no column hits
        // until `set_valid_biomes` installs a set.
        assert!(!context.column_has_valid_biome(0, 0, -64, 63));
        context.set_valid_biomes(None);
        assert!(context.column_has_valid_biome(0, 0, -64, -1));
        // Narrowed to plains: below-0 quarts are desert, no hit.
        context.set_valid_biomes(Some(&BTreeSet::from([plains])));
        assert!(!context.column_has_valid_biome(0, 0, -64, -1));
        assert!(context.column_has_valid_biome(0, 0, 0, 63));
        // Unknown Bedrock 20 / failed samples count as not valid
        // and are recorded, never substituted with a real biome.
        context.set_valid_biomes(None);
        assert!(!context.column_has_valid_biome(99 * 4, 0, 0, 15));
        assert!(!context.column_has_valid_biome(98 * 4, 0, 0, 15));
        assert_eq!(
            context.unknown_bedrock_ids(),
            &BTreeSet::from([20])
        );
        assert_eq!(context.failed_biome_samples(), 4);
    }

    #[test]
    fn start_context_records_out_of_snapshot_valid_biome_ids() {
        let mut context = fake_context();
        let plains = horizon_biome_id_named("plains").unwrap();
        // First id past the snapshot: the shape a Java-bundle
        // registry (a different id space) would mint. It can
        // never match a sampled snapshot id.
        let foreign = BiomeId(bedrock_biome_snapshot().len() as u32);
        assert!(bedrock_id_for_horizon_biome(foreign).is_none());
        assert!(context.out_of_snapshot_valid_biome_ids().is_empty());
        // Mixed set: the snapshot member still gates the scan
        // (plains at quart y >= 0), the foreign id is recorded,
        // not silently dropped.
        context.set_valid_biomes(Some(&BTreeSet::from([plains, foreign])));
        assert!(context.column_has_valid_biome(0, 0, 0, 63));
        assert_eq!(
            context.out_of_snapshot_valid_biome_ids(),
            &BTreeSet::from([foreign])
        );
        // Foreign-only set: no column can hit, and the record
        // (cumulative) names why instead of a silent no-spawn.
        context.set_valid_biomes(Some(&BTreeSet::from([foreign])));
        assert!(!context.column_has_valid_biome(0, 0, 0, 63));
        // `None` (every biome valid) records nothing new and
        // does not erase the earlier pairing defect.
        context.set_valid_biomes(None);
        assert!(context.column_has_valid_biome(0, 0, 0, 63));
        assert_eq!(
            context.out_of_snapshot_valid_biome_ids(),
            &BTreeSet::from([foreign])
        );
    }

    #[test]
    #[should_panic(expected = "no snapshot BiomeId for Bedrock biome 20")]
    fn start_context_noise_biome_panics_on_unknown_bedrock_id() {
        fake_context().noise_biome([99, 0, 0]);
    }

    #[test]
    #[should_panic(expected = "biome sample failed")]
    fn start_context_noise_biome_panics_on_failed_sample() {
        fake_context().noise_biome([98, 0, 0]);
    }

    /// Sampler whose columns disagree with the declared range.
    struct BadColumnSampler {
        opacity: Vec<bool>,
        noise_min: i32,
        noise_len: usize,
    }
    impl BedrockTerrainSampler for BadColumnSampler {
        fn bedrock_biome_at_quart(&mut self, _quart: [i32; 3]) -> Option<i32> {
            Some(1)
        }
        fn base_opacity_column(&mut self, _x: i32, _z: i32, _k: HeightmapType) -> Vec<bool> {
            self.opacity.clone()
        }
        fn noise_column(&mut self, _x: i32, _z: i32) -> NoiseColumn {
            NoiseColumn {
                min: self.noise_min,
                blocks: vec![
                    horizon_world::worldgen::structure::start::NoiseBlock::Air;
                    self.noise_len
                ],
            }
        }
        fn cold_enough_to_snow(&mut self, _b: BiomeId, _p: [i32; 3]) -> bool {
            false
        }
    }
    fn bad_column_context(sampler: BadColumnSampler) -> BedrockStartContext<BadColumnSampler> {
        BedrockStartContext::new(sampler, fake_params()).unwrap()
    }

    #[test]
    fn start_context_base_height_uses_column_min_but_level_min_when_empty() {
        // Noise range starts above the level floor: opaque top
        // cell answers above column_min_y; nothing opaque
        // answers the level min_y, not column_min_y.
        let mut context = BedrockStartContext::new(
            BadColumnSampler {
                opacity: vec![false, false, true],
                noise_min: 0,
                noise_len: 3,
            },
            BedrockStartContextParams {
                seed: 42,
                sea_level: 63,
                min_y: -64,
                max_y: 319,
                generator_min_y: 0,
                generation: WorldGenerationContext::new(0, 320, 63),
                column_min_y: 0,
                column_height: 3,
            },
        )
        .unwrap();
        assert_eq!(context.base_height(0, 0, HeightmapType::WorldSurfaceWg), 3);
        context.sampler_mut().opacity = vec![false; 3];
        assert_eq!(context.base_height(0, 0, HeightmapType::WorldSurfaceWg), -64);
    }

    #[test]
    #[should_panic(expected = "refusing to pad/truncate")]
    fn start_context_panics_on_wrong_opacity_length() {
        bad_column_context(BadColumnSampler {
            opacity: vec![true; 2],
            noise_min: -64,
            noise_len: 3,
        })
        .base_column(0, 0, HeightmapType::WorldSurfaceWg);
    }

    #[test]
    #[should_panic(expected = "refusing to rebase/pad/truncate")]
    fn start_context_panics_on_wrong_noise_column_range() {
        bad_column_context(BadColumnSampler {
            opacity: vec![true; 3],
            noise_min: -63,
            noise_len: 3,
        })
        .noise_column(0, 0);
    }

    fn probe_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-generator-structures-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn bundle_probe_missing_dir_names_files_and_stays_blocked() {
        let dir = probe_temp_dir("missing");
        let probe = probe_bundle_dir(&dir);
        assert_eq!(probe.contract.era, BundleEra::Missing);
        assert_eq!(
            probe.missing_files,
            super::super::generator::REQUIRED_BUNDLE_FILES.to_vec()
        );
        assert!(!probe.contract.structure_registry_supplied);
        assert!(!probe.contract.start_context_supplied);
        assert!(adapter_gate(&probe.contract).is_err());
        assert!(probe.describe().contains("adapted structures kept"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundle_probe_complete_shaped_is_unfiltered_not_supplied() {
        // Presence is not a load, a 1.21 filter, or a
        // StartContext: complete-shaped files must still gate
        // blocked with every supplied flag false.
        let dir = probe_temp_dir("complete");
        for name in super::super::generator::REQUIRED_BUNDLE_FILES {
            let body = if name == "block_flags.json" { "[]" } else { "{}" };
            std::fs::write(dir.join(name), body).unwrap();
        }
        let probe = probe_bundle_dir(&dir);
        assert!(probe.missing_files.is_empty());
        assert_eq!(probe.contract.era, BundleEra::Java26_3Unfiltered);
        assert!(!probe.contract.structure_registry_supplied);
        assert!(!probe.contract.structure_resources_supplied);
        assert!(!probe.contract.feature_bindings_supplied);
        assert!(!probe.contract.start_context_supplied);
        assert!(!probe.contract.production_caller_wired);
        let blockers = adapter_gate(&probe.contract).unwrap_err();
        assert!(blockers.contains(&BundleBlocker::BundleEra));
        assert!(blockers.contains(&BundleBlocker::StartContext));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundle_probe_partial_names_only_absent_files() {
        let dir = probe_temp_dir("partial");
        std::fs::write(dir.join("biomes.json"), "{}").unwrap();
        let probe = probe_bundle_dir(&dir);
        assert_eq!(probe.contract.era, BundleEra::Missing);
        assert!(!probe.missing_files.contains(&"biomes.json"));
        assert!(probe.missing_files.contains(&"settings.json"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

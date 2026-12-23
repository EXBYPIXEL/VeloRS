//! live48 lane (directory name only):
//! `minecraft:block_blob` (forest rock /
//! mossy boulder), wrapping Horizon's real
//! `horizon_world::worldgen::block_blob::BlockBlobFeature`
//! (`from_json` + `place`) directly — no local blob
//! geometry, no adapted sphere walk. Bedrock adaptation is
//! only the boundary Horizon needs: a four-state synthetic
//! Java registry (air/stone/cave_air/void_air) so the
//! configured feature decodes, and a virtual
//! `FeatureWorld`/`PlacementContext` that reads synthetic
//! stone exactly on the caller's ground cells and records
//! Horizon's writes as Bedrock cells. Support descent,
//! the three overlapping randomized blobs, radii and RNG
//! draw order are Horizon's own `place` body.
//!
//! PRODUCTION-CALLED (not six-rule complete;
//! build/tests, BDS density diff and phone test are
//! still owed): `decoration_feature_table` in
//! `src/worldgen.rs` pushes
//! `"bedrock_horizon:forest_rock"` into step 9 when
//! `forest_rock_biome(biome)` (decoration gate; later
//! in the old-growth rows than sugar_cane, not
//! immediately after it), the plan dispatch
//! arm calls `decorate_forest_rock`, and that body calls
//! `forest_rock_chunk_attempt` (its ground closure calls
//! `forest_rock_ground_y_overlay`, only after the
//! biome pass) and stamps every cell of the `Ok` list with
//! `FOREST_ROCK_BLOCK` via `put` (which clips to bounds
//! and `MIN_Y..=MAX_Y`). So the caller-ready output is
//! exactly that stamp list: deduplicated, first-write
//! order, unconditional against terrain once support
//! is found (vanilla `setBlock` shape, including cells
//! below the support surface), but guarded against
//! earlier step-9 overlay cells: a cell an earlier
//! body already stamped with a non-replaceable block
//! (log, leaves, podzol disc, flower, mushroom, …)
//! is dropped from the list, so the mossy stamp never
//! overwrites it; earlier replaceable cells (air,
//! water, snow layer, grass/fern, …) and cells with
//! no earlier overlay stamp as before. The filtering
//! is Horizon's own `can_replace` predicate inside
//! `BlockBlobFeature::place` (synthetic config below):
//! the virtual world reads a non-replaceable earlier
//! cell as a synthetic state outside `can_replace`,
//! driven by the caller's `earlier` overlay lookup
//! (`decorate_forest_rock` in `src/worldgen.rs`
//! passes its overlay's `overlay_short` lookup);
//! empty means stamp nothing. A Horizon
//! `place` error is NOT swallowed into that list: it
//! returns `Err(BlockBlobPlacementError)` whose
//! `partial_cells` are the writes recorded before the
//! error, explicitly marked partial — the caller
//! stamps none of them (`decorate_forest_rock`
//! matches on the `Result`, logs the partial count
//! and stamps only `Ok`). Stream shape is
//! owned by `forest_rock_chunk_attempt` (rarity 1-in-3,
//! in-square, landed-column biome filter, ground
//! snapshot only after both pass, cell RNG only with
//! support) — callers must not re-compose it by hand.
//! Origin is the air cell above the surface; Horizon
//! descends only the origin column to the first matching
//! cell, so the snapshot is the one highest usable
//! support `MIN_Y + 3 <= y <= col.height`
//! (`forest_rock_ground_y_overlay`; lower support can
//! never place, see there). Honest
//! limits: support need not be exposed to air — a
//! dirt-family cell buried under a solid cap (stone
//! cliff/slab over dirt filler) is support, and the
//! blob can centre inside, or under a thick cap
//! wholly below, that cap; there is deliberately no
//! support-visibility check, because vendored
//! Horizon descent has none (see
//! `forest_rock_ground_y_overlay`). The production
//! snapshot
//! is overlay- and carve-aware: the ground closure in
//! `decorate_forest_rock` (`src/worldgen.rs`) calls
//! `forest_rock_ground_y_overlay` with a real entry
//! lookup on the overlay map itself (outer `None` =
//! no entry, `Some(None)` = explicit air — including
//! an entry whose runtime id has no registry name —
//! `Some(Some(name))` = stamped short name; not
//! `overlay_short`, which conflates absent with
//! unknown-hash), carved-set membership for the
//! landed column (Horizon carving-mask range plus
//! density-cave air at/below the column height, both
//! caves-gated; the mask is the shared
//! `Gen::carving_mask` cache entry, bounded
//! wholesale at 512 chunks: a miss at the bound
//! clears every entry before inserting, a hit at
//! the bound clears nothing. A generation failure
//! is cached as `None` for that residency --
//! logged once on the miss, then served as
//! carves-nothing to both passes with no
//! regeneration or re-log until the 512 clear
//! evicts it, after which the next ask may
//! regenerate (re-logging only on a fresh
//! failure). That bound/residency behaviour is
//! pinned in `src/worldgen.rs`
//! (`forest_rock_mask_cache_tests::
//! carving_mask_bound_clear_regenerates_identical`
//! and `carving_mask_failure_none_cached_per_
//! residency`); this lane owns no second mask
//! cache and must not add one -- the carved
//! closure is the only mask input here), and the
//! terrain name as fallback. So an
//! earlier step-9 overlay entry wins outright
//! (dirt-family entry is support, explicit air / any
//! other entry is not), a carved cell with no entry
//! is not support, and only then does terrain decide
//! — a terrain dirt cell an earlier body or carver
//! already turned to air no longer reads as support.
//! Non-replaceable earlier cells stay guarded against
//! overwrite (above); replaceable ones can still be
//! overwritten. Build/tests for this wiring are
//! still owed (below) — production-called is not
//! six-rule complete. A submerged old-growth
//! column can stamp on lake-bed dirt (no sea-level gate;
//! no census proof in tree justifies adding one);
//! rarity is Java placed-feature data; the biome
//! gate is currently exactly mega_taiga (32),
//! mega_taiga_hills (33) and redwood_taiga_mutated
//! (160). UNPROVEN: redwood_taiga_hills_mutated
//! (id 161) is missing from that gate and its
//! forest_rock membership is not proven in this
//! lane — do NOT add 161 until a supervisor-verified
//! BDS definition/census in tree proves it carries
//! the required tags/feature. The tests pin 161
//! excluded. BDS density/order and phone proof of
//! the stamped output are still owed (below).
//! Build/tests, BDS density/order diff and phone test
//! are still owed — do not claim six-rule complete,
//! vanilla-counted or phone-verified. No cargo run in
//! this lane (integrator builds/tests).
//!
//! Only the consumed surface is `pub(crate)`
//! (`FOREST_ROCK_BLOCK`, `forest_rock_biome`,
//! `forest_rock_ground_y_overlay`
//! (production-called, above),
//! `forest_rock_chunk_attempt`
//! and its error type `BlockBlobPlacementError`, whose
//! `partial_cells` the caller reads to log-and-skip;
//! its `source` field is private — callers see the
//! Horizon error only via `Display`/`Error::source`).
//! There is no terrain-only duplicate scan and no
//! no-earlier wrapper mirror: tests exercise the
//! same production scan/placement owners with an
//! empty overlay, nothing carved and no earlier
//! stamp. Every other
//! helper below is private, so no second
//! recomposition entry point can drift from the
//! production-called one. This module is the sole
//! block-blob owner, including the 4096-cell i32-edge
//! origin margin. The shared
//! `HorizonCellWorld`/synthetic-registry helpers in
//! `src/features.rs` stay — ore, scattered-ore and
//! replace-blobs use them.
//! Underground stone blobs (granite/diorite/andesite/
//! tuff/dirt/gravel) are vanilla `minecraft:ore`,
//! production-called via `features::ore_blob_cells`;
//! never reroute them through this module.
use std::cell::RefCell;
use crate::features::LegacyRandomExt as _;
use horizon_core::random::RandomSource as _;
// Test-only: `HashSet` is used solely by the
// g1-tests below; ungated it warns unused in
// production builds.
#[cfg(all(test, feature = "g1-tests"))]
use std::collections::HashSet;

use crate::features::{bedrock_carver_context, LegacyRandom};
use crate::worldgen::{
    BIOME_OLD_GROWTH_PINE, BIOME_OLD_GROWTH_PINE_HILLS,
    BIOME_OLD_GROWTH_SPRUCE, MAX_Y, MIN_Y,
};

/// Block the vanilla `forest_rock` configured feature
/// stamps. The caller writes this Bedrock name; Horizon
/// only computes the cells (its decoded state is the
/// synthetic stone below).
pub(crate) const FOREST_ROCK_BLOCK: &str = "minecraft:mossy_cobblestone";

// Compile-time regression pin: the stamp name is the
// vanilla forest-rock state, byte for byte — a rename
// here would silently change every stamped cell.
const _: () = {
    let expected = b"minecraft:mossy_cobblestone";
    assert!(FOREST_ROCK_BLOCK.len() == expected.len());
    let mut i = 0;
    while i < expected.len() {
        assert!(FOREST_ROCK_BLOCK.as_bytes()[i] == expected[i]);
        i += 1;
    }
};

/// Vanilla `forest_rock` `can_place_on` set
/// (`matching_blocks`): dirt, grass block, podzol,
/// coarse dirt. Names are Bedrock names as worldgen's
/// `terrain_block_name` returns them.
fn forest_rock_can_place_on(name: &str) -> bool {
    matches!(
        name,
        "minecraft:dirt"
            | "minecraft:grass_block"
            | "minecraft:podzol"
            | "minecraft:coarse_dirt"
    )
}

/// Vanilla `forest_rock` biome filter, in this
/// codebase's Bedrock biome ids: currently exactly
/// mega_taiga (32), mega_taiga_hills (33) and
/// redwood_taiga_mutated (160). One authority so
/// the decoration table, the per-column filter and
/// these tests cannot drift apart.
///
/// UNPROVEN — do NOT add id 161
/// (`redwood_taiga_hills_mutated`): it is missing
/// from this gate, and its forest_rock membership
/// is unproven in this lane. Add it only with a
/// supervisor-verified BDS definition/census in
/// tree proving it carries the required
/// tags/feature; until then the tests pin 161
/// excluded, so a silent widening fails.
pub(crate) const fn forest_rock_biome(biome: i32) -> bool {
    matches!(
        biome,
        BIOME_OLD_GROWTH_PINE
            | BIOME_OLD_GROWTH_PINE_HILLS
            | BIOME_OLD_GROWTH_SPRUCE
    )
}

// Compile-time gate pins: exactly 32/33/160, checked
// at build time so a renumbered biome constant or a
// widened gate fails compilation even when the
// runtime tests below are not run. Exhaustive over
// -32768..=32767, not just neighbours: widening the
// gate to any other id in that range (e.g. 5 or
// 155) fails here too, as does any masking/truncation
// of the id to u8/i16 before matching (the shifted
// aliases below would pass such a gate). The i32
// extremes and the negated gate ids fail as well —
// including 161 (redwood_taiga_hills_mutated), whose
// membership is UNPROVEN (see above) and must stay
// excluded until the supervisor-verified proof
// named there.
const _: () = {
    assert!(BIOME_OLD_GROWTH_PINE == 32);
    assert!(BIOME_OLD_GROWTH_PINE_HILLS == 33);
    assert!(BIOME_OLD_GROWTH_SPRUCE == 160);
    // Explicit headline pins (also covered by the
    // exhaustive sweep below): the gate admits
    // exactly 32/33/160, and 161
    // (redwood_taiga_hills_mutated, UNPROVEN above)
    // is excluded at compile time, as are the
    // immediate neighbours of every admitted id.
    assert!(forest_rock_biome(32));
    assert!(forest_rock_biome(33));
    assert!(forest_rock_biome(160));
    assert!(!forest_rock_biome(31));
    assert!(!forest_rock_biome(34));
    assert!(!forest_rock_biome(159));
    assert!(!forest_rock_biome(161));
    // Far side of excluded 161: a range/off-by-one
    // widening past 160/161 fails here explicitly.
    assert!(!forest_rock_biome(162));
    let mut biome = -32768;
    while biome <= 32767 {
        assert!(
            forest_rock_biome(biome)
                == (biome == 32 || biome == 33
                    || biome == 160)
        );
        biome += 1;
    }
    // No truncation aliasing: ids congruent to a gate
    // id modulo 256 or 65536 (either sign of shift)
    // are different biomes and must not pass.
    assert!(!forest_rock_biome(32 + 256));
    assert!(!forest_rock_biome(33 + 256));
    assert!(!forest_rock_biome(160 + 256));
    assert!(!forest_rock_biome(32 - 256));
    assert!(!forest_rock_biome(33 - 256));
    assert!(!forest_rock_biome(160 - 256));
    assert!(!forest_rock_biome(32 + 65536));
    assert!(!forest_rock_biome(33 + 65536));
    assert!(!forest_rock_biome(160 + 65536));
    assert!(!forest_rock_biome(32 - 65536));
    assert!(!forest_rock_biome(33 - 65536));
    assert!(!forest_rock_biome(160 - 65536));
    assert!(!forest_rock_biome(i32::MIN));
    assert!(!forest_rock_biome(i32::MIN + 1));
    assert!(!forest_rock_biome(i32::MIN + 32));
    assert!(!forest_rock_biome(i32::MIN + 33));
    assert!(!forest_rock_biome(i32::MIN + 160));
    assert!(!forest_rock_biome(-32));
    assert!(!forest_rock_biome(-33));
    assert!(!forest_rock_biome(-160));
    assert!(!forest_rock_biome(-161));
    assert!(!forest_rock_biome(i32::MAX - 160));
    assert!(!forest_rock_biome(i32::MAX - 33));
    assert!(!forest_rock_biome(i32::MAX - 32));
    assert!(!forest_rock_biome(i32::MAX - 1));
    assert!(!forest_rock_biome(i32::MAX));
    // 162, the far side of unproven 161, in every
    // aliasing form: plain 162 above is inside the
    // sweep, but its out-of-sweep forms are not, so
    // pin them explicitly -- truncation aliases
    // (congruent to 162 modulo 256/65536, either
    // sign of shift), the negated id, and the i32
    // extreme offsets must all stay excluded. A
    // gate widened past 161, or one matching on a
    // truncated/sign-folded id, fails here even if
    // it special-cased plain 162 to pass the sweep.
    assert!(!forest_rock_biome(162 + 256));
    assert!(!forest_rock_biome(162 - 256));
    assert!(!forest_rock_biome(162 + 65536));
    assert!(!forest_rock_biome(162 - 65536));
    assert!(!forest_rock_biome(-162));
    assert!(!forest_rock_biome(i32::MIN + 162));
    assert!(!forest_rock_biome(i32::MAX - 162));
    // Every immediate neighbour of a gate id --
    // 31/34 beside 32/33, 159/161 beside 160 --
    // in every aliasing form, exhaustively: plain
    // neighbours are inside the sweep above, but
    // their out-of-sweep forms are not, so pin
    // truncation aliases (congruent modulo 256 or
    // 65536, either sign of shift), the negated
    // id (negated 161 is pinned above), and the
    // i32 extreme offsets for each neighbour.
    // A gate widened by one id on either side of
    // 32/33/160, or one matching a truncated or
    // sign-folded neighbour, fails here even if
    // it special-cased the plain neighbours to
    // pass the sweep. (161 stays UNPROVEN/excluded
    // in all forms, per the note above.)
    assert!(!forest_rock_biome(31 + 256));
    assert!(!forest_rock_biome(31 - 256));
    assert!(!forest_rock_biome(31 + 65536));
    assert!(!forest_rock_biome(31 - 65536));
    assert!(!forest_rock_biome(-31));
    assert!(!forest_rock_biome(i32::MIN + 31));
    assert!(!forest_rock_biome(i32::MAX - 31));
    assert!(!forest_rock_biome(34 + 256));
    assert!(!forest_rock_biome(34 - 256));
    assert!(!forest_rock_biome(34 + 65536));
    assert!(!forest_rock_biome(34 - 65536));
    assert!(!forest_rock_biome(-34));
    assert!(!forest_rock_biome(i32::MIN + 34));
    assert!(!forest_rock_biome(i32::MAX - 34));
    assert!(!forest_rock_biome(159 + 256));
    assert!(!forest_rock_biome(159 - 256));
    assert!(!forest_rock_biome(159 + 65536));
    assert!(!forest_rock_biome(159 - 65536));
    assert!(!forest_rock_biome(-159));
    assert!(!forest_rock_biome(i32::MIN + 159));
    assert!(!forest_rock_biome(i32::MAX - 159));
    assert!(!forest_rock_biome(161 + 256));
    assert!(!forest_rock_biome(161 - 256));
    assert!(!forest_rock_biome(161 + 65536));
    assert!(!forest_rock_biome(161 - 65536));
    assert!(!forest_rock_biome(i32::MIN + 161));
    assert!(!forest_rock_biome(i32::MAX - 161));
};

/// Synthetic-registry ids (states built in
/// air/stone/cave_air/void_air order, as in features.rs).
const SYNTHETIC_AIR: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(0);
const SYNTHETIC_STONE: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(1);
/// Blocked-support synthetic state, probed directly
/// by tests: in `can_place_on` (descent stops) but
/// outside `can_replace` (Horizon never stamps it).
/// Production `state_at` no longer returns it (the
/// blob phase refuses a blocked support cell as
/// `SYNTHETIC_BLOCKED`), so it is test-only.
#[cfg(all(test, feature = "g1-tests"))]
const SYNTHETIC_BLOCKED_SUPPORT:
    horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(2);
/// Earlier non-replaceable non-support cell: outside
/// both `can_place_on` and `can_replace`.
const SYNTHETIC_BLOCKED: horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(3);

/// The four-state Java registry Horizon's feature
/// bindings require. No Bedrock name resolves through
/// it; it only lets `BlockBlobFeature::from_json`
/// decode `state`/`can_place_on` (both synthetic stone:
/// the virtual world reads stone exactly on the
/// caller's ground cells).
fn synthetic_registry() -> horizon_world::registry::BlockRegistry {
    use horizon_core::nbt::Tag;
    let state = |id: &str| {
        Tag::compound([("id", Tag::String(id.into()))])
    };
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            ("DataVersion",
             Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(vec![
                state("minecraft:air"),
                state("minecraft:stone"),
                state("minecraft:cave_air"),
                state("minecraft:void_air"),
            ])),
            ("defaults", Tag::compound([
                ("minecraft:air", Tag::Int(0)),
                ("minecraft:stone", Tag::Int(1)),
                ("minecraft:cave_air", Tag::Int(2)),
                ("minecraft:void_air", Tag::Int(3)),
            ])),
        ]))
        .expect("synthetic block-blob registry is valid")
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn synthetic_registry_ids_match_the_virtual_world() {
    // The virtual world speaks raw ids (SYNTHETIC_AIR
    // 0, SYNTHETIC_STONE 1) while Horizon decodes
    // `state`/`can_place_on` by name through this
    // registry: if the state order or a default ever
    // drifted (stone and cave_air swapped, say), the
    // decoded feature would stamp and match a state
    // the world never reads as stone, and every
    // placement would silently place nothing — no
    // other pin in this file resolves a name through
    // the registry. Pin the whole four-state table:
    // length, each name's default id, and the name
    // behind each id the world and the feature use.
    use horizon_world::registry::BlockStateId;
    let registry = synthetic_registry();
    assert_eq!(registry.len(), 4);
    assert!(!registry.is_empty());
    // The two ids the virtual world actually speaks
    // must be distinct states: if air and stone ever
    // aliased, every ground cell would read as air
    // (or every air cell as ground) and the blob
    // would stamp everywhere or nowhere.
    assert_ne!(SYNTHETIC_AIR, SYNTHETIC_STONE);
    // Exact registered-name set (BTreeMap order):
    // `FeatureBlockBindings` is built from this
    // registry, so a fifth name appearing here is a
    // state the bindings could decode but the
    // virtual world cannot read back.
    assert_eq!(
        registry.block_names().collect::<Vec<_>>(),
        ["minecraft:air", "minecraft:cave_air",
         "minecraft:stone", "minecraft:void_air"]);
    for (name, id) in [
        ("minecraft:air", SYNTHETIC_AIR),
        ("minecraft:stone", SYNTHETIC_STONE),
        ("minecraft:cave_air", BlockStateId(2)),
        ("minecraft:void_air", BlockStateId(3)),
    ] {
        assert_eq!(registry.default_state(name), Some(id),
                   "{name}");
        assert_eq!(
            registry.state(id).map(|s| s.name.as_str()),
            Some(name), "{name}");
        // Inverse lookups agree with the defaults:
        // the state behind each id resolves back to
        // that same id (by identity and by exact
        // name+no-properties), and carries no
        // properties a decoded `state` could mismatch.
        let state = registry.state(id).expect(name);
        assert!(state.properties.is_empty(), "{name}");
        assert_eq!(registry.id(state), Some(id), "{name}");
        assert_eq!(registry.id_by_properties(name, &[]),
                   Some(id), "{name}");
    }
    // Nothing else resolves: a fifth name gaining a
    // default would let a future feature JSON decode
    // a state this world cannot read back. Re-pinned
    // from actuals (g1 snap-20261217-145611): the
    // registry's intentional Bedrock bare-name
    // harmonization (`registry/data.rs`
    // `bedrock_canonical_name`, pinned there by
    // `bare_bedrock_names_resolve_without_shadowing_
    // exact_names`) resolves a bare or
    // empty-namespace spelling to the same
    // `minecraft:` state — here `SYNTHETIC_STONE`,
    // the id the virtual world already speaks, not
    // a fifth state. A foreign namespace is never
    // guessed as vanilla.
    for name in ["minecraft:dirt", "custom:stone", ""] {
        assert_eq!(registry.default_state(name), None,
                   "{name}");
    }
    for name in ["stone", ":stone"] {
        assert_eq!(registry.default_state(name),
                   Some(SYNTHETIC_STONE), "{name}");
        assert_eq!(registry.id_by_properties(name, &[]),
                   Some(SYNTHETIC_STONE), "{name}");
    }
    assert!(registry.state(BlockStateId(4)).is_none());
}

thread_local! {
    /// Decoded Horizon feature, cached per generation
    /// thread; bindings/registry rebuilt only on a miss.
    static BLOCK_BLOB_FEATURE: RefCell<
        Option<horizon_world::worldgen::block_blob::
            BlockBlobFeature>> = RefCell::new(None);
}

fn block_blob_feature()
    -> horizon_world::worldgen::block_blob::BlockBlobFeature
{
    BLOCK_BLOB_FEATURE.with(|cache| {
        if let Some(feature) = cache.borrow().as_ref() {
            return feature.clone();
        }
        let registry = synthetic_registry();
        let bindings =
            horizon_world::worldgen::block_feature::
                FeatureBlockBindings::new(
                    &registry,
                    std::collections::BTreeSet::new())
                .expect("synthetic feature bindings are valid");
        let feature =
            horizon_world::worldgen::block_blob::
                BlockBlobFeature::from_json(
                    "{\"state\":{\"id\":\"minecraft:stone\"},\
                      \"can_place_on\":{\"type\":\
                      \"minecraft:matching_blocks\",\
                      \"blocks\":[\"minecraft:stone\",\
                      \"minecraft:cave_air\"]},\
                      \"can_replace\":{\"type\":\
                      \"minecraft:matching_blocks\",\
                      \"blocks\":[\"minecraft:air\",\
                      \"minecraft:stone\"]}}",
                    &bindings)
                .expect("block blob feature JSON is valid");
        *cache.borrow_mut() = Some(feature.clone());
        feature
    })
}

/// Test world reading one fixed state everywhere and
/// recording every write with its state, so the
/// decoded feature's `state`/`can_place_on` contract
/// can be probed with states `BlobWorld` never
/// returns (cave_air, void_air, out-of-registry).
#[cfg(all(test, feature = "g1-tests"))]
struct FixedStateBlobWorld {
    state: horizon_world::registry::BlockStateId,
    writes: Vec<horizon_world::registry::BlockStateId>,
}

#[cfg(all(test, feature = "g1-tests"))]
impl horizon_world::worldgen::feature::FeatureWorld
    for FixedStateBlobWorld
{
    type Error = std::convert::Infallible;
    fn block(&mut self, _position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId, Self::Error>
    {
        Ok(self.state)
    }
    fn set_block(
        &mut self, _position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.writes.push(state);
        Ok(true)
    }
}

#[cfg(all(test, feature = "g1-tests"))]
impl horizon_world::worldgen::placement::PlacementContext
    for FixedStateBlobWorld
{
    fn generation(&self)
        -> horizon_world::worldgen::anchor::
            WorldGenerationContext
    {
        bedrock_carver_context()
    }
    fn min_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(MIN_Y)
    }
    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32, _z: i32,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Err(horizon_world::worldgen::placement::
            PlacementQueryError::Unavailable)
    }
    fn block_state(&mut self, _position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.state)
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn decoded_feature_matches_and_stamps_only_stone() {
    use horizon_world::registry::BlockStateId;
    // The feature JSON above decodes `state` and
    // `can_place_on` as synthetic stone only, but
    // `BlobWorld` only ever reads stone/air, so a
    // JSON edit widening `can_place_on` to cave_air
    // or void_air (or stamping one of them) would
    // pass every BlobWorld test while breaking the
    // contract this module's header states — and
    // would bite the moment the virtual world reads
    // real overlay cells. Probe the decoded feature
    // directly: on a world of any non-stone state
    // the descent finds no support, places nothing
    // and draws no RNG; on stone it places, and
    // every write carries exactly SYNTHETIC_STONE.
    // Fetching the feature per case also exercises
    // the thread-local cache-hit clone after the
    // first (miss) decode.
    for state in [SYNTHETIC_AIR,
                  BlockStateId(3), BlockStateId(99)]
    {
        let mut world = FixedStateBlobWorld {
            state, writes: Vec::new(),
        };
        let mut rng = LegacyRandom::new(5);
        assert!(!block_blob_feature()
            .place(&mut world, &mut rng, [10, 64, 10])
            .unwrap(), "state {state:?}");
        assert!(world.writes.is_empty(), "state {state:?}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long(),
                   "state {state:?}");
    }
    // Cave air is the blocked-support synthetic
    // state: `can_place_on` matches it (descent stops,
    // placement runs and draws) but `can_replace`
    // does not, so Horizon writes nothing.
    let mut world = FixedStateBlobWorld {
        state: SYNTHETIC_BLOCKED_SUPPORT,
        writes: Vec::new(),
    };
    let mut rng = LegacyRandom::new(5);
    assert!(block_blob_feature()
        .place(&mut world, &mut rng, [10, 64, 10])
        .unwrap());
    assert!(world.writes.is_empty());
    let mut world = FixedStateBlobWorld {
        state: SYNTHETIC_STONE, writes: Vec::new(),
    };
    let mut rng = LegacyRandom::new(5);
    assert!(block_blob_feature()
        .place(&mut world, &mut rng, [10, 64, 10])
        .unwrap());
    assert!(!world.writes.is_empty());
    assert!(world.writes.iter()
        .all(|&state| state == SYNTHETIC_STONE));
}

/// Virtual world recording Horizon's writes. Its
/// placement bounds are worldgen's own `MIN_Y..=MAX_Y`
/// (single authority — no hardcoded height, so a
/// settings change cannot drift the virtual world
/// from the caller's `put` clip). A cell
/// reads as synthetic stone where the caller's
/// `can_place_on` predicate holds or Horizon has
/// already stamped it (read-after-write, as in a real
/// world), and as air elsewhere, so Horizon's own
/// support descent runs against real terrain shape
/// without this module reimplementing it. Only the
/// decoded synthetic-stone state is recorded: any
/// other write is not a mossy stamp and must never
/// enter the caller's stamp list.
struct BlobWorld<'a> {
    placed: Vec<(i32, i32, i32)>,
    can_place_on: &'a dyn Fn(i32, i32, i32) -> bool,
    /// Earlier step-9 overlay lookup (short name,
    /// `None` = no earlier stamp). Consulted at most
    /// once per cell (memoised in `blocked`), and
    /// only once support is found, so a boulder that
    /// never places consults it zero times.
    earlier: &'a dyn Fn(i32, i32, i32)
        -> Option<&'static str>,
    blocked: RefCell<std::collections::HashMap<
        (i32, i32, i32), bool>>,
    /// Cell Horizon's descent stopped on (`None`
    /// until found): in the blob phase that one
    /// cell keeps reading as stone (unless the
    /// earlier guard blocks it), without
    /// re-consulting `can_place_on`; every other
    /// predicate cell reads as blob-phase air/
    /// blocked, exactly as before.
    support_found: std::cell::Cell<
        Option<(i32, i32, i32)>>,
}

impl BlobWorld<'_> {
    /// Non-replaceable earlier stamp at this cell?
    /// The Bedrock-name classification stays at this
    /// boundary; the filtering itself is Horizon's
    /// `can_replace` test against the synthetic
    /// state `state_at` returns for a blocked cell.
    fn blocked(&self, cell: (i32, i32, i32)) -> bool {
        if let Some(&blocked) =
            self.blocked.borrow().get(&cell)
        {
            return blocked;
        }
        let blocked = match (self.earlier)(
            cell.0, cell.1, cell.2)
        {
            None => false,
            Some(name) =>
                !forest_rock_replaceable_earlier(name),
        };
        self.blocked.borrow_mut().insert(cell, blocked);
        blocked
    }

    fn state_at(&self, position: [i32; 3])
        -> horizon_world::registry::BlockStateId
    {
        let cell = (position[0], position[1], position[2]);
        if self.placed.contains(&cell) {
            return SYNTHETIC_STONE;
        }
        if self.support_found.get().is_none() {
            // Descent phase: only the support predicate
            // is consulted, exactly as before. The
            // earlier guard is NOT consulted here: the
            // support cell is only a potential blob
            // target, and if a blob actually reaches
            // it the blob phase below re-reads it and
            // `blocked` refuses a non-replaceable
            // earlier stamp there. Consulting it at
            // descent time charged one earlier lookup
            // for a cell no blob ever targeted.
            if (self.can_place_on)(cell.0, cell.1, cell.2) {
                self.support_found.set(Some(cell));
                return SYNTHETIC_STONE;
            }
            return SYNTHETIC_AIR;
        }
        // Blob phase: Horizon's `can_replace`
        // (air/stone) decides; blocked earlier cells
        // read outside it, everything else as air --
        // except the support cell descent stopped
        // on, which keeps reading as the stone
        // descent saw (a real world does not flip it
        // to air when the blob phase starts, and a
        // refused non-stone write must not erase
        // it). The blocked check still runs first,
        // so a non-replaceable earlier stamp on the
        // support cell is refused exactly as on any
        // other cell; stone vs air is
        // indistinguishable to `can_replace`, so
        // stamp output is unchanged.
        if self.blocked(cell) {
            SYNTHETIC_BLOCKED
        } else if self.support_found.get() == Some(cell) {
            SYNTHETIC_STONE
        } else {
            SYNTHETIC_AIR
        }
    }

    /// Record a stone stamp once, first-write order:
    /// Horizon's three overlapping blobs rewrite the
    /// same cell, and `placed` is the stamp list (or,
    /// on error, `partial_cells`) — a duplicate entry
    /// would inflate both. This is the sole dedupe
    /// owner in the module: no consumer (including
    /// `finish_blob_placement`) re-dedupes `placed`.
    /// Re-stamping still reports success
    /// to the caller; only the recording is idempotent.
    fn record(&mut self, position: [i32; 3]) {
        let cell = (position[0], position[1], position[2]);
        if !self.placed.contains(&cell) {
            self.placed.push(cell);
        }
    }
}

impl horizon_world::worldgen::feature::FeatureWorld
    for BlobWorld<'_>
{
    type Error = std::convert::Infallible;
    fn block(&mut self, position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId, Self::Error>
    {
        Ok(self.state_at(position))
    }
    fn set_block(
        &mut self, position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        if state != SYNTHETIC_STONE {
            return Ok(false);
        }
        self.record(position);
        Ok(true)
    }
}

impl horizon_world::worldgen::placement::PlacementContext
    for BlobWorld<'_>
{
    fn generation(&self)
        -> horizon_world::worldgen::anchor::
            WorldGenerationContext
    {
        bedrock_carver_context()
    }
    fn min_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(MIN_Y)
    }
    fn max_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(MAX_Y)
    }
    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32, _z: i32,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        // No heightmap is modelled: this world knows
        // only the caller's support cells and its own
        // stamps, so any height would be fabricated
        // (the old `Ok(MAX_Y)` claimed every column
        // tops out at the build limit, contradicting
        // `state_at`). Horizon's blob `place` never
        // asks; a future caller that does must get
        // `Unavailable`, not a passing height.
        Err(horizon_world::worldgen::placement::
            PlacementQueryError::Unavailable)
    }
    fn any_height_at_least(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _corner: [i32; 2], _size: i32, _y: i32,
    ) -> Result<Option<bool>,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        // Same fabrication, squared: `Some(true)`
        // passed every height gate at every `y`,
        // even above `MAX_Y`. `None` is the trait's
        // "cannot answer fast" signal; callers then
        // ask `height` per column and get
        // `Unavailable` above.
        Ok(None)
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.state_at(position))
    }
    fn set_section_block(
        &mut self, position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
    ) -> Result<(),
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        if state == SYNTHETIC_STONE {
            self.record(position);
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn blob_world_records_out_of_bounds_stamps_for_caller_clip() {
    use horizon_world::worldgen::feature::
        FeatureWorld as _;
    use horizon_world::worldgen::placement::
        PlacementContext as _;
    // The reported `MIN_Y..=MAX_Y` bounds are not a
    // recording clip: support at `MAX_Y` centres the
    // blob at `MAX_Y + 1` and its reach stamps above
    // the build limit, and the caller drops those
    // cells (vanilla `setBlock` there is a no-op).
    // `BlobWorld` must still record and read back
    // such stamps — deduped, first-write order — or
    // the stamp list (and `partial_cells` on error)
    // silently loses cells Horizon wrote, while a
    // clip added to `record` would pass every
    // in-bounds pin. Support exactly at either bound
    // reads as stone; one past either bound reads
    // as air until stamped.
    let mut world = BlobWorld {
        placed: Vec::new(),
        earlier: &|_, _, _| None,
        blocked: RefCell::new(std::collections::HashMap::new()),
        support_found: std::cell::Cell::new(None),
        can_place_on: &|x, y, z| {
            (x, y, z) == (1, MAX_Y, 2)
                || (x, y, z) == (1, MIN_Y, 2)
        },
    };
    assert_eq!(world.block([1, MAX_Y, 2]).unwrap(),
               SYNTHETIC_STONE);
    // Support found: blob-phase reads no longer
    // consult the support predicate (descent query
    // pins stay exact); a predicate cell descent
    // did not stop on reads as blob-phase air,
    // which `can_replace` stamps over exactly as
    // it stamps over the found support cell's
    // stone.
    assert_eq!(world.block_state([1, MIN_Y, 2]).unwrap(),
               SYNTHETIC_AIR);
    assert_eq!(world.block_state([1, MAX_Y + 1, 2])
                   .unwrap(),
               SYNTHETIC_AIR);
    assert_eq!(world.block([1, MIN_Y - 1, 2]).unwrap(),
               SYNTHETIC_AIR);
    assert!(world
        .set_block([1, MAX_Y + 1, 2], SYNTHETIC_STONE, 3)
        .unwrap());
    world.set_section_block([1, MAX_Y + 2, 2],
                            SYNTHETIC_STONE)
        .unwrap();
    assert!(world
        .set_block([1, MIN_Y - 1, 2], SYNTHETIC_STONE, 3)
        .unwrap());
    // Overlapping blobs re-stamp the out-of-bounds
    // cell too: still one entry, at first-write spot.
    world.set_section_block([1, MAX_Y + 1, 2],
                            SYNTHETIC_STONE)
        .unwrap();
    assert_eq!(world.placed, vec![
        (1, MAX_Y + 1, 2),
        (1, MAX_Y + 2, 2),
        (1, MIN_Y - 1, 2),
    ]);
    assert_eq!(world.block([1, MAX_Y + 1, 2]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(world.block_state([1, MIN_Y - 1, 2])
                   .unwrap(),
               SYNTHETIC_STONE);
    // Out-of-bounds does not widen what counts as a
    // stamp: non-stone past either bound is refused
    // and unrecorded, exactly as in bounds.
    assert!(!world
        .set_block([1, MAX_Y + 3, 2], SYNTHETIC_AIR, 3)
        .unwrap());
    world.set_section_block([1, MIN_Y - 2, 2],
                            SYNTHETIC_AIR)
        .unwrap();
    assert_eq!(world.placed.len(), 3);
    assert_eq!(world.block_state([1, MAX_Y + 3, 2])
                   .unwrap(),
               SYNTHETIC_AIR);
    assert_eq!(world.block_state([1, MIN_Y - 2, 2])
                   .unwrap(),
               SYNTHETIC_AIR);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn blob_world_reads_back_only_stone_writes() {
    use horizon_world::worldgen::feature::
        FeatureWorld as _;
    use horizon_world::worldgen::placement::
        PlacementContext as _;
    // Support predicate holds only at (1, 63, 2).
    let mut world = BlobWorld {
        placed: Vec::new(),
        earlier: &|_, _, _| None,
        blocked: RefCell::new(std::collections::HashMap::new()),
        support_found: std::cell::Cell::new(None),
        can_place_on: &|x, y, z| (x, y, z) == (1, 63, 2),
    };
    assert_eq!(world.block_state([1, 63, 2]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(world.block([1, 64, 2]).unwrap(),
               SYNTHETIC_AIR);
    // No heightmap is modelled, so height queries
    // must not fabricate one: `height` is
    // `Unavailable` (not `MAX_Y` for a column whose
    // only solid cell is y=63) and the fast
    // any-column probe answers `None` (not `true`
    // even above the build limit).
    assert!(matches!(
        world.height(
            horizon_world::heightmap::HeightmapType::
                WorldSurface, 1, 2),
        Err(horizon_world::worldgen::placement::
            PlacementQueryError::Unavailable)));
    assert_eq!(
        world.any_height_at_least(
            horizon_world::heightmap::HeightmapType::
                WorldSurface, [0, 0], 15, MAX_Y + 1)
            .unwrap(),
        None);
    // A stamped cell reads back as stone through both
    // read paths, not as the air it replaced.
    assert!(world.set_block([1, 64, 2], SYNTHETIC_STONE, 3)
        .unwrap());
    assert_eq!(world.block([1, 64, 2]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(world.block_state([1, 64, 2]).unwrap(),
               SYNTHETIC_STONE);
    // Overlapping blobs rewrite the same cell:
    // re-stamping through either write path reports
    // success but records the cell only once, so
    // `placed` (and any partial list built from it)
    // never carries duplicates.
    assert!(world.set_block([1, 64, 2], SYNTHETIC_STONE, 3)
        .unwrap());
    world.set_section_block([1, 64, 2], SYNTHETIC_STONE)
        .unwrap();
    assert_eq!(world.placed, vec![(1, 64, 2)]);
    // Placement bounds are worldgen's own, unclamped
    // copies: a drift here would let Horizon descend
    // or stamp outside the caller's `put` clip.
    assert_eq!(world.min_y().unwrap(), MIN_Y);
    assert_eq!(world.max_y().unwrap(), MAX_Y);
    world.set_section_block([2, 64, 2], SYNTHETIC_STONE)
        .unwrap();
    assert_eq!(world.block_state([2, 64, 2]).unwrap(),
               SYNTHETIC_STONE);
    // A non-stone write is not a mossy stamp: not
    // recorded, reported unplaced, and reads as air.
    assert!(!world.set_block([3, 64, 2], SYNTHETIC_AIR, 3)
        .unwrap());
    world.set_section_block([4, 64, 2], SYNTHETIC_AIR)
        .unwrap();
    assert_eq!(world.placed, vec![(1, 64, 2), (2, 64, 2)]);
    assert_eq!(world.block_state([3, 64, 2]).unwrap(),
               SYNTHETIC_AIR);
    assert_eq!(world.block_state([4, 64, 2]).unwrap(),
               SYNTHETIC_AIR);
    // Only the decoded synthetic-stone state is a
    // stamp — not merely "anything but air": the
    // registry's other states (cave_air 2, void_air 3)
    // and an out-of-registry id must be refused by
    // both write paths, unrecorded, and read as air.
    // A `state != SYNTHETIC_AIR` refactor would stamp
    // all three as mossy cobblestone.
    for (i, state) in [2, 3, 99].into_iter().enumerate() {
        let state =
            horizon_world::registry::BlockStateId(state);
        let x = 5 + i as i32;
        assert!(!world.set_block([x, 64, 2], state, 3)
            .unwrap(), "state {state:?}");
        world.set_section_block([x, 65, 2], state)
            .unwrap();
        assert_eq!(world.block_state([x, 64, 2]).unwrap(),
                   SYNTHETIC_AIR, "state {state:?}");
        assert_eq!(world.block_state([x, 65, 2]).unwrap(),
                   SYNTHETIC_AIR, "state {state:?}");
    }
    assert_eq!(world.placed, vec![(1, 64, 2), (2, 64, 2)]);
    // A refused non-stone write must not erase what
    // is already there: on a stamped cell it leaves
    // the stamp recorded and reading as stone, and
    // on the support cell it records nothing (the
    // pins above only refuse
    // non-stone writes on fresh air cells, so an
    // erase-on-refuse refactor would pass them
    // while dropping a boulder cell Horizon already
    // wrote). Conversely a stone stamp landing on
    // the support cell itself is recorded like any
    // other — vanilla stamps at/below the support
    // surface, so `record` must not skip predicate
    // cells as "already stone".
    assert!(!world.set_block([1, 64, 2], SYNTHETIC_AIR, 3)
        .unwrap());
    world.set_section_block([2, 64, 2], SYNTHETIC_AIR)
        .unwrap();
    assert!(!world.set_block([1, 63, 2], SYNTHETIC_AIR, 3)
        .unwrap());
    assert_eq!(world.placed, vec![(1, 64, 2), (2, 64, 2)]);
    assert_eq!(world.block_state([1, 64, 2]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(world.block_state([2, 64, 2]).unwrap(),
               SYNTHETIC_STONE);
    // Blob-phase read of the un-stamped support
    // cell is still stone: descent stopped on it,
    // and a real support cell does not flip to air
    // when the blob phase starts (the refused
    // non-stone write above must not erase it;
    // predicate not re-consulted once support is
    // found, and only this found cell keeps stone
    // -- other predicate cells read as blob-phase
    // air, pinned in
    // `blob_world_records_out_of_bounds_stamps_for_
    // caller_clip`). `can_replace` stamps over
    // stone exactly as over air, below.
    assert_eq!(world.block_state([1, 63, 2]).unwrap(),
               SYNTHETIC_STONE);
    assert!(world.set_block([1, 63, 2], SYNTHETIC_STONE, 3)
        .unwrap());
    assert_eq!(world.placed,
               vec![(1, 64, 2), (2, 64, 2), (1, 63, 2)]);
    // First-write order is across BOTH write paths,
    // not per path: interleaved section/set_block
    // stamps and re-stamps keep each cell at its
    // first occurrence (a per-path dedupe or a
    // move-to-back on re-stamp would reorder the
    // caller's stamp list).
    let mut order = BlobWorld {
        placed: Vec::new(),
        earlier: &|_, _, _| None,
        blocked: RefCell::new(std::collections::HashMap::new()),
        support_found: std::cell::Cell::new(None),
        can_place_on: &|_, _, _| false,
    };
    order.set_section_block([8, 64, 8], SYNTHETIC_STONE)
        .unwrap();
    assert!(order.set_block([9, 64, 8], SYNTHETIC_STONE, 3)
        .unwrap());
    assert!(order.set_block([8, 64, 8], SYNTHETIC_STONE, 3)
        .unwrap());
    order.set_section_block([9, 64, 8], SYNTHETIC_STONE)
        .unwrap();
    assert_eq!(order.placed, vec![(8, 64, 8), (9, 64, 8)]);
    // A stamped cell reads back without consulting
    // the support predicate at all: Horizon's
    // `can_place_on` test reads through `state_at`,
    // and the predicate is the caller's terrain
    // snapshot — re-asking it for a cell Horizon
    // already stamped would let a snapshot that
    // disagrees with the stamp report air for it.
    let consulted = std::cell::Cell::new(0);
    let mut counted = BlobWorld {
        placed: vec![(7, 64, 7)],
        earlier: &|_, _, _| None,
        blocked: RefCell::new(std::collections::HashMap::new()),
        support_found: std::cell::Cell::new(None),
        can_place_on: &|x, y, z| {
            consulted.set(consulted.get() + 1);
            (x, y, z) == (7, 63, 7)
        },
    };
    assert_eq!(counted.block_state([7, 64, 7]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(counted.block([7, 64, 7]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(consulted.get(), 0);
    assert_eq!(counted.block_state([7, 63, 7]).unwrap(),
               SYNTHETIC_STONE);
    assert_eq!(consulted.get(), 1);
    assert_eq!(counted.block_state([7, 65, 7]).unwrap(),
               SYNTHETIC_AIR);
    // Support already found above: blob-phase reads
    // consult `earlier`/`can_replace`, not the
    // support predicate again.
    assert_eq!(consulted.get(), 1);
    // The generation context Horizon anchors against
    // must be the same overworld bounds `min_y` /
    // `max_y` report above: a context swapped for
    // another dimension's (or a stale literal height)
    // would let Horizon's descent/anchor math run
    // against bounds the caller's `put` clip does
    // not share, while every pin above still passed.
    let generation = world.generation();
    assert_eq!(generation.min_y, MIN_Y);
    assert_eq!(generation.height, MAX_Y - MIN_Y + 1);
    assert_eq!(generation.min_y + generation.height - 1,
               MAX_Y);
    assert_eq!(generation.sea_level,
               crate::config::SEA_LEVEL);
    // Stamps do not create a heightmap either: the
    // pins near the top ask only `WorldSurface`
    // before any stamp, so a height derived from
    // `placed` (or answering only some kinds) would
    // pass them while fabricating a column top
    // Horizon could anchor against. Every kind, at
    // a stamped column, stays `Unavailable`, and
    // the fast probe stays `None` even at/below the
    // stamped cells — not `Some(true)`.
    for kind in horizon_world::heightmap::
        HeightmapType::ALL
    {
        assert!(matches!(
            world.height(kind, 1, 2),
            Err(horizon_world::worldgen::placement::
                PlacementQueryError::Unavailable)),
            "{kind:?}");
        for y in [MIN_Y, 63, 64] {
            assert_eq!(
                world.any_height_at_least(
                    kind, [0, 0], 15, y).unwrap(),
                None, "{kind:?} y={y}");
        }
    }
}

/// Horizon `place` failed part-way. `partial_cells`
/// are the writes recorded before the error
/// (deduplicated, first-write order) and are marked
/// partial precisely so no caller stamps them as a
/// complete boulder; they are diagnostic only.
/// `source` is Horizon's own error, propagated
/// unchanged (with this module's infallible virtual
/// world it can only be Horizon's work limit or a
/// random/query failure, never a world write error).
#[derive(Debug)]
pub(crate) struct BlockBlobPlacementError<
    E = std::convert::Infallible,
> {
    pub(crate) partial_cells: Vec<(i32, i32, i32)>,
    // Private: no caller reads this field directly;
    // it is exposed via `Display` and
    // `Error::source` below.
    source:
        horizon_world::worldgen::block_blob::
            BlockBlobError<E>,
}

impl<E: std::fmt::Display> std::fmt::Display
    for BlockBlobPlacementError<E>
{
    fn fmt(
        &self, f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(
            f,
            concat!(
                "block blob placement failed after {} ",
                "partial cell(s) (not stamped): {}"),
            self.partial_cells.len(),
            self.source)
    }
}

impl<E: std::error::Error + 'static> std::error::Error
    for BlockBlobPlacementError<E>
{
    // Expose Horizon's error as the cause: without
    // this, `Error::source` defaults to `None` and
    // chain-reporting callers (`{:#}`, `anyhow`) lose
    // the propagated Horizon failure even though the
    // struct holds it unchanged in `source`.
    fn source(
        &self,
    ) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn placement_error_exposes_horizon_source() {
    use std::error::Error as _;
    let err = BlockBlobPlacementError {
        partial_cells: vec![(1, 64, 1)],
        source: horizon_world::worldgen::block_blob::
            BlockBlobError::<
                std::convert::Infallible>::WorkLimit,
    };
    let cause = err.source()
        .expect("Horizon error must be the cause");
    assert_eq!(cause.to_string(),
               "block blob work limit exceeded");
    assert!(cause.source().is_none());
    // Display is the log line a caller prints when it
    // skips the partial boulder: it must carry the
    // exact partial count (not a hardcoded or
    // deduplicated-away figure), the not-stamped
    // warning and Horizon's own message. Pin the
    // whole string at several counts so a format
    // refactor cannot silently drop any of the three.
    assert_eq!(
        err.to_string(),
        "block blob placement failed after 1 \
         partial cell(s) (not stamped): \
         block blob work limit exceeded");
    for (cells, count) in [
        (Vec::new(), 0),
        (vec![(1, 64, 1), (2, 64, 1)], 2),
    ] {
        let err = BlockBlobPlacementError {
            partial_cells: cells,
            source: horizon_world::worldgen::
                block_blob::BlockBlobError::<
                    std::convert::Infallible>::WorkLimit,
        };
        assert_eq!(
            err.to_string(),
            format!(
                "block blob placement failed after \
                 {count} partial cell(s) \
                 (not stamped): block blob work \
                 limit exceeded"));
    }
    // The forwarding is generic, not WorkLimit-only:
    // a wrapped world error's own message reaches
    // both Display and the `source()` cause verbatim
    // (the production world is infallible today, but
    // `finish_blob_placement` is generic over `E`, so
    // a future fallible world must not lose its
    // message at this boundary).
    let err = BlockBlobPlacementError {
        partial_cells: vec![(1, 64, 1), (2, 64, 1)],
        source: horizon_world::worldgen::block_blob::
            BlockBlobError::World(std::io::Error::new(
                std::io::ErrorKind::Other, "disk gone")),
    };
    assert_eq!(
        err.to_string(),
        "block blob placement failed after 2 \
         partial cell(s) (not stamped): disk gone");
    assert_eq!(
        err.source().expect("cause").to_string(),
        "disk gone");
    // The variants production can actually produce
    // (infallible world: only Horizon's random/query
    // failures beside the work limit above) forward
    // the same way — pinning only `WorkLimit` and
    // the impossible `World` would let a Display or
    // `source()` refactor that special-cases those
    // two drop the real failure's message. The
    // cause must also downcast to Horizon's own
    // error type, not a fabricated string error
    // with the same text.
    for (source, message) in [
        (horizon_world::worldgen::block_blob::
            BlockBlobError::<
                std::convert::Infallible>::Query(
                horizon_world::worldgen::placement::
                    PlacementQueryError::Unavailable),
         "placement world query is unavailable"),
        (horizon_world::worldgen::block_blob::
            BlockBlobError::<
                std::convert::Infallible>::Random(
                horizon_core::random::InvalidBound),
         "bound must be positive"),
    ] {
        let err = BlockBlobPlacementError {
            partial_cells: vec![(1, 64, 1)],
            source,
        };
        assert_eq!(
            err.to_string(),
            format!(
                "block blob placement failed after \
                 1 partial cell(s) (not stamped): \
                 {message}"));
        let cause = err.source().expect("cause");
        assert_eq!(cause.to_string(), message);
        assert!(cause.downcast_ref::<
            horizon_world::worldgen::block_blob::
                BlockBlobError<
                    std::convert::Infallible>>()
            .is_some(), "{message}");
    }
}

/// Sole error boundary for Horizon's `place`: `Ok`
/// yields the stamp list; `Err`
/// propagates Horizon's error with the writes so far
/// attached as `partial_cells`, never as stamp-ready
/// output. `placed` arrives already deduplicated
/// first-write by its sole owner, `BlobWorld::record`
/// — this boundary does not re-dedupe. Factored out
/// so the error path is testable
/// (the production virtual world is infallible and
/// bounded, so `place` cannot be made to fail through
/// `block_blob_cells_on_earlier` in a test).
fn finish_blob_placement<E>(
    placed: Vec<(i32, i32, i32)>,
    outcome: Result<
        bool,
        horizon_world::worldgen::block_blob::
            BlockBlobError<E>>,
) -> Result<Vec<(i32, i32, i32)>, BlockBlobPlacementError<E>>
{
    match outcome {
        Ok(_) => Ok(placed),
        Err(source) => Err(BlockBlobPlacementError {
            partial_cells: placed,
            source,
        }),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn error_propagation_partial_dedupes_across_refused_writes() {
    use horizon_world::worldgen::block_blob::
        BlockBlobError;
    use horizon_world::worldgen::feature::
        FeatureWorld as _;
    use horizon_world::worldgen::placement::
        PlacementContext as _;
    // Combined shape the separate pins miss:
    // cross-path stone repeats are deduped on the
    // error path, and non-stone writes are refused
    // in bounds, but neither pin interleaves the
    // two. A refused write that cleared the dedupe
    // memory (or entered `placed` itself) would
    // pass both while the real partial list --
    // Horizon stamps, a refused state, then a
    // re-stamp of an earlier cell -- carried a
    // duplicate or a non-mossy cell, inflating the
    // logged count. Refused states here are air on
    // an already-stamped cell, both blocked
    // synthetics and an out-of-registry id, each
    // landing between a first write and its repeat
    // on the other write path.
    let recorded = || {
        let mut world = BlobWorld {
            placed: Vec::new(),
            earlier: &|_, _, _| None,
            blocked: RefCell::new(
                std::collections::HashMap::new()),
            support_found:
                std::cell::Cell::new(None),
            can_place_on: &|_, _, _| false,
        };
        world.set_section_block(
            [-11, 64, 10], SYNTHETIC_STONE).unwrap();
        assert!(!world.set_block(
            [-11, 64, 10], SYNTHETIC_AIR, 3).unwrap());
        assert!(world.set_block(
            [11, 64, 10], SYNTHETIC_STONE, 3).unwrap());
        world.set_section_block(
            [-11, 65, 10], SYNTHETIC_BLOCKED_SUPPORT)
            .unwrap();
        assert!(world.set_block(
            [-11, 64, 10], SYNTHETIC_STONE, 3).unwrap());
        world.set_section_block(
            [-11, 65, 10], SYNTHETIC_STONE).unwrap();
        assert!(!world.set_block(
            [11, 64, 10], SYNTHETIC_BLOCKED, 3)
            .unwrap());
        world.set_section_block(
            [-11, 64, -10],
            horizon_world::registry::BlockStateId(99))
            .unwrap();
        assert!(world.set_block(
            [-11, 64, -10], SYNTHETIC_STONE, 3)
            .unwrap());
        world.set_section_block(
            [11, 64, 10], SYNTHETIC_STONE).unwrap();
        assert!(world.set_block(
            [-11, 65, 10], SYNTHETIC_STONE, 3).unwrap());
        world.placed
    };
    let expect = vec![
        (-11, 64, 10), (11, 64, 10),
        (-11, 65, 10), (-11, 64, -10)];
    assert_eq!(recorded(), expect);
    // Propagation carries that exact deduped list
    // (4 cells, not the 11 raw writes) inside
    // `Err`, variant and message unchanged, for
    // more than the work-limit failure.
    for (source, message) in [
        (BlockBlobError::<
            std::convert::Infallible>::WorkLimit,
         "block blob work limit exceeded"),
        (BlockBlobError::Query(
            horizon_world::worldgen::placement::
                PlacementQueryError::Unavailable),
         "placement world query is unavailable"),
    ] {
        let err = finish_blob_placement(
            recorded(), Err(source))
            .expect_err("place error must propagate");
        assert_eq!(err.partial_cells, expect,
                   "{message}");
        assert_eq!(err.source.to_string(), message);
        assert_eq!(
            err.to_string(),
            format!(
                "block blob placement failed after \
                 4 partial cell(s) (not stamped): \
                 {message}"));
    }
    // The same recorded list is the stamp list on
    // success, either `Ok` flag: dedupe happened
    // once, at `record`, not per outcome.
    for flag in [true, false] {
        assert_eq!(
            finish_blob_placement::<
                std::convert::Infallible>(
                recorded(), Ok(flag)).unwrap(),
            expect);
    }
}

/// Vanilla `minecraft:block_blob` cells, computed by
/// Horizon's own `BlockBlobFeature::place` against real
/// support: Horizon descends from `origin` until the
/// cell below satisfies `can_place_on`, then stamps its
/// three overlapping blobs unconditionally, exactly as
/// vanilla `setBlock` does. Returned cells are
/// stamp-ready (deduplicated, first-write order); the
/// caller only clips to its chunk/overlay bounds and
/// writes its block name (forest rock:
/// `FOREST_ROCK_BLOCK`). No support above `MIN_Y + 3`
/// places nothing and consumes no RNG (Horizon returns
/// before drawing). An origin within 4096 of an i32
/// extreme likewise places nothing, consumes no RNG
/// and never calls `can_place_on`, preserving the
/// former duplicate's guard so output at the edge is
/// unchanged by its deletion (Horizon's descent/shell
/// walks are unchecked `origin +- reach`). An origin
/// above `MAX_Y + 1` (past the edge guard) is clamped
/// to `MAX_Y + 1` before Horizon sees it — the same
/// clamp `forest_rock_cells_at_earlier` applies to
/// `height + 1`: support at or below `MAX_Y` centres
/// identically and descent draws no RNG, so cells and
/// stream are unchanged, while `can_place_on` is
/// never queried above the build ceiling (support
/// there cannot exist in worldgen) and the descent
/// stays within the world height. Without the clamp
/// an origin more than Horizon's 1,048,576 work
/// budget above its support (or above the floor with
/// no support) made `place` fail `WorkLimit` after
/// ~1M predicate queries instead of stamping /
/// placing nothing as documented above.
fn block_blob_cells_on_earlier(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    can_place_on: &dyn Fn(i32, i32, i32) -> bool,
    earlier: &dyn Fn(i32, i32, i32)
        -> Option<&'static str>,
) -> Result<Vec<(i32, i32, i32)>, BlockBlobPlacementError> {
    const ORIGIN_EDGE_MARGIN: i32 = 4096;
    let lo = i32::MIN + ORIGIN_EDGE_MARGIN;
    let hi = i32::MAX - ORIGIN_EDGE_MARGIN;
    if [origin.0, origin.1, origin.2]
        .iter()
        .any(|c| !(lo..=hi).contains(c))
    {
        return Ok(Vec::new());
    }
    // After the edge guard, so an origin within 4096
    // of `i32::MAX` still refuses above instead of
    // clamping into a stamp; see the doc comment.
    let origin = (
        origin.0, origin.1.min(MAX_Y + 1), origin.2);
    let feature = block_blob_feature();
    let mut world = BlobWorld {
        placed: Vec::new(),
        earlier,
        blocked: RefCell::new(std::collections::HashMap::new()),
        support_found: std::cell::Cell::new(None),
        can_place_on,
    };
    // The virtual world is infallible and the bounded
    // descent/blob sizes keep Horizon's work limit out
    // of reach, but an error is still propagated with
    // its partial writes marked, never stamped as a
    // complete (partial) boulder.
    let outcome = feature.place(
        &mut world, rng, [origin.0, origin.1, origin.2]);
    finish_blob_placement(world.placed, outcome)
}

/// One vanilla `forest_rock` placed-feature attempt draw:
/// rarity 1-in-3 first, with Horizon's `rarity_filter`
/// semantics (`next_float() < 1/3`, one float draw — not
/// a bounded-int draw), and only on a pass the in-square
/// `lx`/`lz` (in that order). A rarity miss consumes
/// exactly the rarity draw — no position draws — so the
/// caller's stream position never depends on terrain.
/// The caller then applies `forest_rock_biome` to the
/// column at `(lx, lz)`; drawing position before that
/// filter is deliberate (placed-feature order).
fn forest_rock_attempt(
    rng: &mut LegacyRandom,
) -> Option<(i32, i32)> {
    if rng.next_float() >= 1.0 / 3.0 {
        return None;
    }
    Some((rng.next_int_bound_panic(16), rng.next_int_bound_panic(16)))
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn forest_rock_attempt_draws_rarity_then_lx_lz_only_on_pass() {
    // Stream shape is load-bearing: every later draw in
    // the chunk depends on exactly how many values this
    // attempt consumed. Replay each seed independently:
    // a rarity miss (>= 1/3) must consume the float and
    // nothing else, while a pass must consume the float
    // followed by lx then lz (in that order, each in
    // 0..16). Swapping lx/lz, drawing position before
    // rarity, or drawing position on a miss would all
    // desynchronise the caller while still returning
    // plausible-looking columns.
    let mut saw_pass = false;
    let mut saw_miss = false;
    // Spread the seeds: consecutive small seeds cluster
    // the first `next_float` of the legacy LCG around
    // 0.72..0.74, so 0..256 raw would never pass rarity
    // and the pass branch would go untested.
    for seed in (0..256i64)
        .map(|s| s.wrapping_mul(2_654_435_761))
    {
        let mut replay = LegacyRandom::new(seed);
        let rarity = replay.next_float();
        let expected = if rarity >= 1.0 / 3.0 {
            saw_miss = true;
            None
        } else {
            saw_pass = true;
            Some((
                replay.next_int_bound_panic(16),
                replay.next_int_bound_panic(16),
            ))
        };
        let mut rng = LegacyRandom::new(seed);
        let attempt = forest_rock_attempt(&mut rng);
        assert_eq!(attempt, expected, "seed {seed}");
        if let Some((lx, lz)) = attempt {
            assert!((0..16).contains(&lx), "seed {seed}");
            assert!((0..16).contains(&lz), "seed {seed}");
        }
        // The next draw after the attempt must land at
        // exactly the replayed stream position.
        assert_eq!(rng.next_long(), replay.next_long(),
                   "seed {seed}");
    }
    assert!(saw_pass && saw_miss,
            "seed range must cover both rarity outcomes");
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn block_blob_origin_above_ceiling_clamps_descent() {
    // Regression: an origin far above `MAX_Y + 1`
    // used to hand Horizon an unbounded descent —
    // past its 1,048,576 work budget `place` failed
    // `WorkLimit` (after ~1M `can_place_on` queries)
    // even with real support below, and likewise
    // with no support instead of placing nothing.
    // The clamp must make every such origin behave
    // exactly as `MAX_Y + 1`: same cells, same RNG
    // stream, predicate queried only at or below
    // `MAX_Y`, in descending order.
    for origin_y in [MAX_Y + 2, 2_000_000] {
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = block_blob_cells_on_earlier(
            (10, origin_y, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                x == 10 && z == 10 && y == 63
            }, &|_, _, _| None)
            .expect("clamped descent succeeds");
        assert_eq!(
            *queried.borrow(),
            (63..=MAX_Y).rev()
                .map(|y| (10, y, 10))
                .collect::<Vec<_>>(),
            "origin_y {origin_y}");
        let mut expect = LegacyRandom::new(5);
        assert_eq!(
            cells,
            block_blob_cells_on_earlier(
                (10, 64, 10), &mut expect,
                &|_, y, _| y == 63, &|_, _, _| None)
                .expect("resolved support succeeds"),
            "origin_y {origin_y}");
        assert!(!cells.is_empty(), "origin_y {origin_y}");
        assert_eq!(rng.next_long(), expect.next_long(),
                   "origin_y {origin_y}");
    }
    // No support from a far-above origin: `Ok` empty
    // and no RNG, querying down to the `MIN_Y + 3`
    // floor and no deeper — not a `WorkLimit` error.
    let queried = RefCell::new(Vec::new());
    let mut rng = LegacyRandom::new(5);
    assert!(block_blob_cells_on_earlier(
        (10, 2_000_000, 10), &mut rng,
        &|x, y, z| {
            queried.borrow_mut().push((x, y, z));
            false
        }, &|_, _, _| None)
        .expect("no support is not an error")
        .is_empty());
    assert_eq!(
        *queried.borrow(),
        (MIN_Y + 3..=MAX_Y).rev()
            .map(|y| (10, y, 10))
            .collect::<Vec<_>>());
    assert_eq!(rng.next_long(),
               LegacyRandom::new(5).next_long());
    // Support only above the build ceiling is not
    // support: it is never queried, so nothing
    // stamps and no RNG is drawn (before the clamp
    // this centred a boulder at `MAX_Y + 2`).
    let queried = RefCell::new(Vec::new());
    let mut rng = LegacyRandom::new(5);
    assert!(block_blob_cells_on_earlier(
        (10, MAX_Y + 2, 10), &mut rng,
        &|x, y, z| {
            queried.borrow_mut().push((x, y, z));
            y > MAX_Y
        }, &|_, _, _| None)
        .expect("above-ceiling support succeeds")
        .is_empty());
    assert!(queried.borrow().iter()
        .all(|&(_, y, _)| y <= MAX_Y),
        "{:?}", queried.borrow());
    assert_eq!(rng.next_long(),
               LegacyRandom::new(5).next_long());
}

/// Sea-level policy for the forest-rock ground
/// gate. The placed-feature shape this mirrors
/// (rarity, in-square, heightmap origin, biome,
/// then Horizon's descent to `can_place_on`)
/// carries no sea-level predicate, and no
/// census/BDS proof in tree justifies inventing
/// one, so the policy is explicitly
/// `NoSeaLevelGate`: submerged lake-bed dirt is
/// support exactly as dry dirt is. This is a
/// named policy, not an absence: the sole ground
/// scan below consults it once through
/// `forest_rock_sea_level_gate_rejects` before
/// scanning, so a future proven gate has exactly
/// one place to land. Adding a gating variant
/// requires census/BDS evidence in tree plus its
/// RNG stream position specified (a rejection
/// here spends the attempt draw but no cell RNG
/// and queries no ground closure); never add a
/// silent local sea-level check in a scan, the
/// caller or `forest_rock_cells_at_earlier` instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ForestRockSeaLevelPolicy {
    NoSeaLevelGate,
}

/// The one sea-level policy authority for the
/// ground gate (see `ForestRockSeaLevelPolicy`).
const FOREST_ROCK_SEA_LEVEL_POLICY:
    ForestRockSeaLevelPolicy =
    ForestRockSeaLevelPolicy::NoSeaLevelGate;

impl ForestRockSeaLevelPolicy {
    /// Whether this policy rejects a column of
    /// `height` at the ground-scan head.
    /// `NoSeaLevelGate` rejects no height, so the
    /// scan proceeds submerged exactly as dry; a
    /// future proven variant predicates on
    /// `height` here and nowhere else.
    fn rejects(self, height: i32) -> bool {
        // Consultation is counted here, inside the
        // method itself -- not in the wrapper below --
        // so the consulted-once pin cannot pass with
        // this method dead or bypassed by a wrapper
        // returning a literal `false`. Compiled out
        // of production entirely.
        #[cfg(all(test, feature = "g1-tests"))]
        {
            FOREST_ROCK_SEA_LEVEL_POLICY_CONSULTS.with(
                |consults| {
                    consults.set(consults.get() + 1);
                });
        }
        match self {
            ForestRockSeaLevelPolicy::NoSeaLevelGate => {
                let _ = height;
                false
            }
        }
    }
}

// Test-only consultation counter: `NoSeaLevelGate`
// rejects nothing, so behaviour alone cannot prove
// the sole ground scan still consults the policy --
// deleting the call would pass every behavioural
// pin. The counter lives inside `rejects` itself
// (above), so it also cannot pass with that method
// dead or bypassed. It makes consultation itself
// observable to `support_has_no_sea_level_gate`
// (exactly one consultation per scan, before
// scanning). Thread-local so parallel tests on
// other threads cannot perturb the count; compiled
// out of production entirely.
#[cfg(all(test, feature = "g1-tests"))]
thread_local! {
    static FOREST_ROCK_SEA_LEVEL_POLICY_CONSULTS:
        std::cell::Cell<usize> =
        std::cell::Cell::new(0);
}

#[cfg(all(test, feature = "g1-tests"))]
fn forest_rock_sea_level_policy_consults() -> usize {
    FOREST_ROCK_SEA_LEVEL_POLICY_CONSULTS
        .with(|consults| consults.get())
}

/// Whether the sea-level policy rejects a column
/// of this `height` before the ground scan.
/// Under `NoSeaLevelGate` it rejects nothing at
/// any height — dry, at the datum, submerged or
/// far below it — so consulting it changes no
/// behaviour: same support, same cells, same RNG
/// stream, same closure queries as the ungated
/// scan. `height` is the seam a proven future
/// variant would predicate on.
fn forest_rock_sea_level_gate_rejects(
    height: i32,
) -> bool {
    // Sole delegation, no literal fallback: the
    // consultation count lives in `rejects`, so
    // bypassing it is observable to the pin.
    FOREST_ROCK_SEA_LEVEL_POLICY.rejects(height)
}

/// Overlay spelling of the ground set: earlier
/// step-9 bodies stamp Bedrock names the caller
/// reads back short (`overlay_short`: `dirt`,
/// `podzol`, …), while the terrain snapshot reports
/// `minecraft:`-prefixed names. An overlay entry is
/// support under either spelling of exactly the
/// `forest_rock_can_place_on` set — no wider: air
/// family, logs, leaves, stone-family and near-miss
/// spellings are not support. The terrain branch
/// deliberately keeps the strict prefixed test, so
/// a bare terrain name stays rejected as before.
fn forest_rock_can_place_on_overlay(name: &str) -> bool {
    forest_rock_can_place_on(name)
        || matches!(
            name,
            "dirt" | "grass_block" | "podzol"
                | "coarse_dirt"
        )
}

/// Highest usable support cell at or below `height`
/// in one column — the sole ground scan, production
/// and tests alike (tests pass an empty overlay and
/// nothing carved; there is no terrain-only mirror).
/// Scans downward from `height` (clamped to `MAX_Y`,
/// so an absurd direct-caller height cannot scan
/// billions of cells; `column_with_height` already
/// clamps `col.height` to `MIN_Y..=MAX_Y`) to
/// `MIN_Y + 3`, returning the first support `y`.
/// This is the only support Horizon's origin-column
/// descent can stop on and place from, so the
/// snapshot is just this one; no hit is `None`: no
/// placement, no further RNG. Support at or below
/// `MIN_Y + 2` is unusable (Horizon places only
/// while its origin, `ground_y + 1`, is above
/// `MIN_Y + 3`), so when `height < MIN_Y + 3` no
/// closure is queried at all. Above that floor the
/// scan is deliberately unbounded down to it:
/// vanilla descent passes a non-matching cap (stone,
/// snow) to dirt filler beneath, so bounding higher
/// would change placement; the cost is one column
/// walk per accepted attempt in-biome. In particular
/// there is NO support-visibility check: vendored
/// Horizon `BlockBlobFeature::place`
/// (`crates/horizon-world/src/worldgen/
/// block_blob.rs`) tests only whether the cell
/// *below* the descending origin satisfies
/// `can_place_on`, otherwise moving down through
/// whatever is there, solid cap included; buried
/// dirt is support, the centre (`ground_y + 1`) can
/// sit inside the cap, and under a thick cap the
/// whole blob stamps below the surface. An
/// air-exposure gate would reject support Horizon
/// accepts, changing stamped cells and the cell-RNG
/// stream; that divergence is not taken (pinned by
/// `buried_support_under_solid_cap_centres_blob`).
/// No sea-level gate, by design: the named policy
/// (`FOREST_ROCK_SEA_LEVEL_POLICY` =
/// `NoSeaLevelGate`) is consulted exactly once,
/// here, via `forest_rock_sea_level_gate_rejects`
/// before scanning. The placed-feature shape
/// (rarity, in-square, heightmap origin, biome,
/// then descent to `can_place_on`) carries no
/// sea-level predicate and no census/BDS proof in
/// tree justifies inventing one — in particular a
/// `height < SEA_LEVEL - 1` rejection is unproven;
/// do not add it (or any variant) on speculation.
/// Water above lake-bed dirt is just another
/// non-matching cell descended through, and
/// submerged dirt-family support below the datum
/// (63, top water block 62 — `features::SEA_LEVEL`)
/// is support exactly as dry dirt is. If proof
/// ever establishes a vanilla gate it must arrive
/// with its RNG stream position specified (a gate
/// here returning `None` spends the attempt draw
/// but no cell RNG and queries no closure), and
/// this doc, the header and the pinning test must
/// change together — never a silent local gate.
///
/// Each cell reads the world as earlier bodies left
/// it, not the idealized terrain snapshot:
///
/// - An overlay entry at `y` wins outright over both
///   terrain and the carved set: the cell is support
///   iff the entry is dirt-family (either spelling,
///   see `forest_rock_can_place_on_overlay`). That
///   includes explicit air — `Some(None)` (snapshot
///   shape) or `Some(Some("air"))` / cave/void air
///   (short-name shape) — which is never support
///   even over terrain dirt, so a cell an earlier
///   body cleared cannot centre the blob. A dirt/
///   podzol disc an earlier body stamped over stone
///   (or over a carved cell) IS support.
/// - With no overlay entry, a carved cell is not
///   support whatever the terrain snapshot says:
///   the carver already turned it to air, so terrain
///   dirt there must not centre the blob in a cave.
/// - Otherwise the terrain name decides, under the
///   strict `minecraft:`-prefixed test (a bare
///   terrain `dirt` is not support).
///
/// Closures are queried only where they can decide:
/// an overlay entry suppresses the carved/terrain
/// queries at that `y`, a carved cell suppresses
/// the terrain query, and no closure is queried
/// outside the scan range. Production-called
/// (see module header): `decorate_forest_rock`'s
/// ground closure in `src/worldgen.rs` calls this
/// with the landed column's overlay-entry lookup
/// (outer `None` = no entry, `Some(None)` =
/// explicit air, `Some(Some(name))` = stamped
/// short name), carved-set membership and the
/// terrain name.
pub(crate) fn forest_rock_ground_y_overlay<'a>(
    height: i32,
    mut overlay_at: impl FnMut(i32)
        -> Option<Option<&'a str>>,
    mut carved_at: impl FnMut(i32) -> bool,
    mut terrain_name_at: impl FnMut(i32) -> &'a str,
) -> Option<i32> {
    if forest_rock_sea_level_gate_rejects(height) {
        return None;
    }
    // Both scan bounds explicit and symmetric: the
    // ceiling clamps an over-ceiling height to
    // `MAX_Y`, the floor rejects a below-floor
    // height outright -- neither end relies on
    // empty-range semantics, and no closure is
    // queried outside `MIN_Y + 3..=MAX_Y`.
    let top = height.min(MAX_Y);
    let bottom = MIN_Y + 3;
    if top < bottom {
        return None;
    }
    (bottom..=top).rev().find(|&y| {
        match overlay_at(y) {
            Some(entry) => entry
                .is_some_and(forest_rock_can_place_on_overlay),
            None => !carved_at(y)
                && forest_rock_can_place_on(
                    terrain_name_at(y)),
        }
    })
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_integrator_contract_signature() {
    // Integrator contract pin (production-called,
    // see module header): `decorate_forest_rock`'s
    // ground closure calls exactly this shape —
    // height, overlay-entry lookup (outer `None` =
    // no entry, `Some(None)` = explicit air,
    // `Some(Some(name))` = stamped short name),
    // carved-set membership, terrain-name lookup —
    // returning the support `y`. Any drift in arg
    // order/types or the return type breaks this
    // fn-pointer assignment at compile time, before
    // production wiring drifts against a moved target.
    let pinned: fn(
        i32,
        fn(i32) -> Option<Option<&'static str>>,
        fn(i32) -> bool,
        fn(i32) -> &'static str,
    ) -> Option<i32> = forest_rock_ground_y_overlay;
    // Explicit-air entry over terrain dirt is passed
    // over; the carved cell below it (no entry) is
    // passed over; untouched terrain dirt supports.
    assert_eq!(
        pinned(
            70,
            |y| (y == 70).then_some(None),
            |y| y == 69,
            |_| "minecraft:dirt"),
        Some(68));
    // A stamped dirt-family entry supports even over
    // carved stone terrain (entry wins outright).
    assert_eq!(
        pinned(
            70,
            |y| (y == 69).then_some(Some("podzol")),
            |_| true,
            |_| "minecraft:stone"),
        Some(69));
    // No entry, nothing carved, no dirt-family
    // terrain: no support.
    assert_eq!(
        pinned(70, |_| None, |_| false,
               |_| "minecraft:stone"),
        None);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_shared_mask_failure_carves_nothing() {
    // Consumer half of the shared-mask pin (module
    // header): the 512-chunk wholesale bound and
    // failure-cached-per-residency behaviour live
    // in `Gen::carving_mask` and are pinned in
    // `src/worldgen.rs`
    // (`forest_rock_mask_cache_tests::
    // carving_mask_bound_clear_regenerates_
    // identical` / `carving_mask_failure_none_
    // cached_per_residency`). What this lane must
    // guarantee is the input shape that cached
    // `None` produces here: carved membership is
    // false at every cell, so terrain alone
    // decides, identically on every repeat ask
    // within the residency -- never carves-all,
    // never no-support. A generated mask carving
    // the dirt cell instead moves support below
    // it, proving the failure input is exactly
    // carves-nothing.
    for _ in 0..3 {
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                70,
                |_| None,
                |y| { carved_q.push(y); false },
                |y| {
                    terrain_q.push(y);
                    if (68..=69).contains(&y) {
                        "minecraft:dirt"
                    } else {
                        "minecraft:stone"
                    }
                }),
            Some(69));
        assert_eq!(carved_q, vec![70, 69]);
        assert_eq!(terrain_q, vec![70, 69]);
    }
    // Contrast on identical terrain (dirt at 69
    // and 68): a present mask carving 69 (the
    // post-eviction regenerated shape) descends
    // past the carved dirt to dirt at 68, on
    // every repeat ask, with the carved cell
    // suppressing its terrain query.
    for _ in 0..2 {
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                70,
                |_| None,
                |y| {
                    carved_q.push(y);
                    y == 69
                },
                |y| {
                    terrain_q.push(y);
                    if (68..=69).contains(&y) {
                        "minecraft:dirt"
                    } else {
                        "minecraft:stone"
                    }
                }),
            Some(68));
        assert_eq!(carved_q, vec![70, 69, 68]);
        assert_eq!(terrain_q, vec![70, 68]);
    }
    // No sticky second cache in this lane: a
    // failure (carves-nothing) ask after the
    // present-mask asks returns to support at
    // 69 immediately, and a present ask after
    // it returns to 68 -- each ask is decided
    // solely by the carved closure it is handed,
    // never by a mask this module remembered.
    for (carved_69, expected) in
        [(false, 69), (true, 68), (false, 69)]
    {
        assert_eq!(
            forest_rock_ground_y_overlay(
                70,
                |_| None,
                |y| carved_69 && y == 69,
                |y| if (68..=69).contains(&y) {
                    "minecraft:dirt"
                } else {
                    "minecraft:stone"
                }),
            Some(expected),
            "carved_69 {carved_69}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_mask_cache_residency_lifecycle_identical() {
    // Consumer lifecycle pin for the shared
    // `Gen::carving_mask` cache (module header):
    // the 512 bound, wholesale clear and
    // failure-`None` residency are pinned at the
    // cache owner in `src/worldgen.rs`; here each
    // residency shape that cache can hand this
    // lane must produce a byte-identical consumer
    // tuple (support + overlay/carved/terrain
    // query logs) on every repeat, across the
    // clear, and after a cached failure is
    // evicted. Explicit air at 70 (overlay wins,
    // carved/terrain unqueried there), terrain
    // dirt at 69/68: a present mask carving 69
    // supports at 68; a cached failure
    // (carves-nothing) supports at 69.
    let ask = |carved_69: bool| {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        let ground = forest_rock_ground_y_overlay(
            70,
            |y| {
                overlay_q.push(y);
                (y == 70).then_some(None)
            },
            |y| {
                carved_q.push(y);
                carved_69 && y == 69
            },
            |y| {
                terrain_q.push(y);
                if y >= 68 {
                    "minecraft:dirt"
                } else {
                    "minecraft:stone"
                }
            });
        (ground, overlay_q, carved_q, terrain_q)
    };
    // Present-mask residency: first ask, a repeat
    // hit (a hit at the 512 bound clears
    // nothing), and the ask after a bound-clear
    // eviction plus identical regeneration are
    // all the same tuple, not merely the same
    // support cell.
    let present = ask(true);
    assert_eq!(
        present,
        (Some(68), vec![70, 69, 68],
         vec![69, 68], vec![68]));
    assert_eq!(ask(true), present,
               "repeat hit diverged");
    assert_eq!(ask(true), present,
               "post-clear regeneration diverged");
    // Next residency regenerates as a failure:
    // cached `None` is carves-nothing on every
    // repeat within the residency (no
    // regeneration, no drift), while the overlay
    // explicit air at 70 still wins outright.
    let failure = ask(false);
    assert_eq!(
        failure,
        (Some(69), vec![70, 69],
         vec![69], vec![69]));
    assert_ne!(failure, present);
    for _ in 0..2 {
        assert_eq!(ask(false), failure,
                   "cached failure repeat diverged");
    }
    // The bound clear evicts the cached failure
    // with everything else; a regenerated present
    // mask restores the present tuple exactly --
    // no sticky failure remembered by this lane.
    assert_eq!(ask(true), present,
               "cached failure stuck after clear");
    // Deeper present mask (carving 69 and 68,
    // dirt at 69/68/67) under the same lifecycle:
    // support drops to 67 with the full query
    // tuple, while its cached-failure residency
    // is exactly the failure tuple above -- the
    // failure shape does not depend on how deep
    // the mask it replaced carved.
    let ask_cells = |carved_cells: &[i32]| {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        let ground = forest_rock_ground_y_overlay(
            70,
            |y| {
                overlay_q.push(y);
                (y == 70).then_some(None)
            },
            |y| {
                carved_q.push(y);
                carved_cells.contains(&y)
            },
            |y| {
                terrain_q.push(y);
                if y >= 67 {
                    "minecraft:dirt"
                } else {
                    "minecraft:stone"
                }
            });
        (ground, overlay_q, carved_q, terrain_q)
    };
    let deep = ask_cells(&[69, 68]);
    assert_eq!(
        deep,
        (Some(67), vec![70, 69, 68, 67],
         vec![69, 68, 67], vec![67]));
    assert_eq!(ask_cells(&[69]), present,
               "single-cell mask diverged");
    assert_eq!(ask_cells(&[]), failure,
               "empty mask is not failure shape");
    // Repeated full lifecycles, alternating every
    // residency shape: present hit, post-clear
    // identical regeneration, cached failure and
    // its repeat, deeper present and its repeat,
    // failure again after eviction, present
    // restored. Every ask in every cycle must be
    // byte-identical to its canonical tuple -- a
    // sticky present, sticky failure, sticky
    // depth, or drift accumulating over clears
    // fails here, not just on the first cycle.
    for cycle in 0..4 {
        for (label, got, want) in [
            ("present hit", ask(true), &present),
            ("present regen", ask(true), &present),
            ("failure", ask(false), &failure),
            ("failure repeat", ask(false), &failure),
            ("deep present", ask_cells(&[69, 68]),
             &deep),
            ("deep repeat", ask_cells(&[69, 68]),
             &deep),
            ("failure again", ask_cells(&[]),
             &failure),
            ("present restored", ask(true), &present),
        ] {
            assert_eq!(&got, want,
                       "cycle {cycle} {label} diverged");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_carved_mask_bound_lifecycle_512_hits_clear_regen() {
    // Bound-scale consumer pin for the shared
    // `Gen::carving_mask` lifecycle (module
    // header; cache owner pinned in
    // `src/worldgen.rs`): the residency test
    // above repeats each shape only a few times
    // for one column, so drift or stickiness
    // appearing only over bound-scale repeats,
    // or leaking between two columns sharing
    // the 512-chunk cache, would pass it. Two
    // columns, explicit-air overlay at 70,
    // terrain dirt at 69/68/67: column A carves
    // 69 (support 68), column B carves 69/68
    // (support 67), a cached failure carves
    // nothing (support 69) for either.
    let ask = |carved_cells: &[i32]| {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        let ground = forest_rock_ground_y_overlay(
            70,
            |y| {
                overlay_q.push(y);
                (y == 70).then_some(None)
            },
            |y| {
                carved_q.push(y);
                carved_cells.contains(&y)
            },
            |y| {
                terrain_q.push(y);
                if y >= 67 {
                    "minecraft:dirt"
                } else {
                    "minecraft:stone"
                }
            });
        (ground, overlay_q, carved_q, terrain_q)
    };
    let col_a = ask(&[69]);
    assert_eq!(
        col_a,
        (Some(68), vec![70, 69, 68],
         vec![69, 68], vec![68]));
    let col_b = ask(&[69, 68]);
    assert_eq!(
        col_b,
        (Some(67), vec![70, 69, 68, 67],
         vec![69, 68, 67], vec![67]));
    let failure = ask(&[]);
    assert_eq!(
        failure,
        (Some(69), vec![70, 69],
         vec![69], vec![69]));
    assert_ne!(col_a, col_b);
    assert_ne!(failure, col_a);
    assert_ne!(failure, col_b);
    // Residency up to and at the 512 bound:
    // 512 interleaved hit rounds clear nothing
    // and neither column drifts into the other
    // column's mask or into carves-nothing.
    for round in 0..512 {
        assert_eq!(ask(&[69]), col_a,
                   "bound hit A round {round}");
        assert_eq!(ask(&[69, 68]), col_b,
                   "bound hit B round {round}");
    }
    // A miss at the bound clears wholesale;
    // both columns regenerate identical tuples
    // on the first ask after the clear and on
    // the repeat after it -- no column keeps a
    // pre-clear mask this lane remembered.
    assert_eq!(ask(&[69]), col_a,
               "post-clear regen A diverged");
    assert_eq!(ask(&[69, 68]), col_b,
               "post-clear regen B diverged");
    assert_eq!(ask(&[69]), col_a,
               "post-clear repeat A diverged");
    assert_eq!(ask(&[69, 68]), col_b,
               "post-clear repeat B diverged");
    // Next residency both regenerate as cached
    // failures: carves-nothing for 512 repeat
    // rounds, explicit air at 70 still winning
    // (overlay log starts at 70, carved and
    // terrain unqueried there) throughout.
    for round in 0..512 {
        assert_eq!(ask(&[]), failure,
                   "cached failure A round {round}");
        assert_eq!(ask(&[]), failure,
                   "cached failure B round {round}");
    }
    // The next bound clear evicts the cached
    // failures with everything else: present
    // masks restore each column's exact tuple,
    // and a second full bound of interleaved
    // hits stays identical -- no sticky failure
    // and no second-cycle drift.
    assert_eq!(ask(&[69]), col_a,
               "failure stuck in A after clear");
    assert_eq!(ask(&[69, 68]), col_b,
               "failure stuck in B after clear");
    for round in 0..512 {
        assert_eq!(ask(&[69, 68]), col_b,
                   "second bound B round {round}");
        assert_eq!(ask(&[69]), col_a,
                   "second bound A round {round}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_entry_wins_over_terrain_and_carved() {
    // Overlay log over terrain dirt is not support
    // (terrain alone would stop there);
    // the scan continues to an overlay podzol disc
    // over terrain stone in a carved cell, which IS
    // support. Neither lower cell may consult the
    // closures its overlay entry already decided.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    let ground = forest_rock_ground_y_overlay(
        70,
        |y| {
            overlay_q.push(y);
            match y {
                69 => Some(Some("spruce_log")),
                68 => Some(Some("podzol")),
                _ => None,
            }
        },
        |y| {
            carved_q.push(y);
            y == 68
        },
        |y| {
            terrain_q.push(y);
            if y == 69 { "minecraft:dirt" }
            else { "minecraft:stone" }
        },
    );
    assert_eq!(ground, Some(68));
    assert_eq!(overlay_q, vec![70, 69, 68]);
    assert_eq!(carved_q, vec![70]);
    assert_eq!(terrain_q, vec![70]);
    // Every dirt-family entry is support under both
    // the short overlay spelling and the prefixed
    // terrain spelling, over stone terrain; anything
    // else an earlier body stamped is not, and the
    // scan falls through to real terrain support.
    for name in ["dirt", "grass_block", "podzol",
                 "coarse_dirt", "minecraft:dirt",
                 "minecraft:grass_block",
                 "minecraft:podzol",
                 "minecraft:coarse_dirt"]
    {
        assert_eq!(
            forest_rock_ground_y_overlay(
                70,
                |y| (y == 69).then_some(Some(name)),
                |_| false,
                |_| "minecraft:stone"),
            Some(69), "{name}");
    }
    for name in ["spruce_log", "spruce_leaves",
                 "stone", "minecraft:stone", "Dirt",
                 "dirt ", "minecraft:dirt_block"]
    {
        assert_eq!(
            forest_rock_ground_y_overlay(
                70,
                |y| (y == 69).then_some(Some(name)),
                |_| false,
                |y| if y == 68 { "minecraft:dirt" }
                    else { "minecraft:stone" }),
            Some(68), "{name}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_explicit_air_and_carved_cells_not_support() {
    // Terrain dirt at every level, but the top cells
    // were cleared/carved before forest_rock ran:
    // explicit air in both entry shapes (`Some(None)`
    // and named air family) and a carved cell with
    // no entry are all passed over; the first
    // untouched terrain dirt below them is support.
    // Terrain is never queried where overlay/carved
    // already decided the cell.
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    let ground = forest_rock_ground_y_overlay(
        69,
        |y| match y {
            69 => Some(None),
            68 => Some(Some("air")),
            67 => Some(Some("minecraft:cave_air")),
            66 => Some(Some("void_air")),
            _ => None,
        },
        |y| {
            carved_q.push(y);
            y == 65
        },
        |y| {
            terrain_q.push(y);
            "minecraft:dirt"
        },
    );
    assert_eq!(ground, Some(64));
    assert_eq!(carved_q, vec![65, 64]);
    assert_eq!(terrain_q, vec![64]);
    // Nothing but explicit air / carved cells down
    // to the usable floor: `None`, terrain dirt
    // underneath never queried, scan stops at
    // `MIN_Y + 3` at the usable floor.
    let mut overlay_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 5,
            |y| {
                overlay_q.push(y);
                (y > MIN_Y + 3).then_some(None)
            },
            |y| y <= MIN_Y + 3,
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    assert_eq!(overlay_q,
               vec![MIN_Y + 5, MIN_Y + 4, MIN_Y + 3]);
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    // Bounds: below the
    // usable floor no closure is queried at all, and
    // an absurd height clamps the scan top to
    // `MAX_Y` (overlay support there is first hit).
    for height in [MIN_Y + 2, i32::MIN] {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height,
                |y| { overlay_q.push(y); Some(None) },
                |y| { carved_q.push(y); true },
                |y| { terrain_q.push(y);
                      "minecraft:dirt" }),
            None, "height {height}");
        assert!(overlay_q.is_empty()
            && carved_q.is_empty()
            && terrain_q.is_empty(),
            "height {height}");
    }
    let mut overlay_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            i32::MAX,
            |y| {
                overlay_q.push(y);
                (y == MAX_Y).then_some(Some("dirt"))
            },
            |_| true,
            |_| "minecraft:stone"),
        Some(MAX_Y));
    assert_eq!(overlay_q, vec![MAX_Y]);
    // With no overlay entries and nothing carved
    // the terrain name alone decides, including its
    // strict prefixed-name test (a bare terrain
    // `dirt` is still not support, below).
    for (height, dirt_at, expected) in [
        (70, 68, Some(68)),
        (70, MIN_Y + 3, Some(MIN_Y + 3)),
        (64, 63, Some(63)),
    ] {
        let name = |y: i32| {
            if y == dirt_at { "minecraft:dirt" }
            else { "minecraft:stone" }
        };
        assert_eq!(
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, name),
            expected,
            "height {height} dirt_at {dirt_at}");
    }
    assert_eq!(
        forest_rock_ground_y_overlay(
            70, |_| None, |_| false, |_| "dirt"),
        None);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_explicit_air_or_carved_never_support_exhaustive(
) {
    // Exhaustive never-support pin. The mixed-column
    // pin above samples some air shapes in one column
    // and the full-range pin uses only `Some(None)`,
    // so cross every explicit-air entry shape with
    // every dirt-family terrain name and both carved
    // states: at the scan top over that terrain the
    // entry is passed over (never returned, and the
    // scan does not abort) for real support below.
    // Likewise a carved cell with no overlay entry
    // over every dirt-family terrain name. If either
    // ever counted as support, the top cell would win
    // and centre the blob in cleared/carved air.
    let air_entries: [Option<&str>; 7] = [
        None,
        Some("air"),
        Some("minecraft:air"),
        Some("cave_air"),
        Some("minecraft:cave_air"),
        Some("void_air"),
        Some("minecraft:void_air"),
    ];
    let dirt_terrain = [
        "minecraft:dirt",
        "minecraft:grass_block",
        "minecraft:podzol",
        "minecraft:coarse_dirt",
    ];
    for entry in air_entries {
        for terrain in dirt_terrain {
            for carved in [false, true] {
                assert_eq!(
                    forest_rock_ground_y_overlay(
                        70,
                        |y| (y == 70).then_some(entry),
                        |y| carved && y == 70,
                        |y| if y == 70 { terrain }
                            else { "minecraft:dirt" }),
                    Some(69),
                    "entry {entry:?} terrain {terrain} \
                     carved {carved}");
            }
        }
        // That shape at every cell: no support at
        // any height, whatever the terrain, and the
        // composed attempt stamps nothing and draws
        // no cell RNG.
        let ground = forest_rock_ground_y_overlay(
            70,
            |_| Some(entry),
            |_| false,
            |_| "minecraft:dirt");
        assert_eq!(ground, None, "entry {entry:?}");
        let mut rng = LegacyRandom::new(5);
        assert!(forest_rock_cells_at_earlier(
            10, 70, 10, ground, &mut rng, &|_, _, _| None)
            .expect("explicit-air attempt succeeds")
            .is_empty(),
            "entry {entry:?}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long(),
                   "entry {entry:?}");
    }
    for terrain in dirt_terrain {
        assert_eq!(
            forest_rock_ground_y_overlay(
                70,
                |_| None,
                |y| y == 70,
                |y| if y == 70 { terrain }
                    else { "minecraft:dirt" }),
            Some(69), "carved terrain {terrain}");
    }
    // Carved at every cell with no overlay entry:
    // no support, no stamp, no cell RNG, even over
    // dirt-family terrain throughout.
    for terrain in dirt_terrain {
        let ground = forest_rock_ground_y_overlay(
            70, |_| None, |_| true, |_| terrain);
        assert_eq!(ground, None,
                   "all-carved terrain {terrain}");
        let mut rng = LegacyRandom::new(5);
        assert!(forest_rock_cells_at_earlier(
            10, 70, 10, ground, &mut rng, &|_, _, _| None)
            .expect("all-carved attempt succeeds")
            .is_empty(),
            "all-carved terrain {terrain}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long(),
                   "all-carved terrain {terrain}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_wins_explicit_air_carved_never_support() {
    // Combined precedence pin, one column: explicit
    // air (both entry shapes) over terrain dirt is
    // never support and suppresses the carved and
    // terrain readers at its cell; a carved cell
    // with no entry over terrain dirt is never
    // support and suppresses terrain; then a
    // dirt-family overlay entry over carved stone
    // terrain IS support (overlay wins in the
    // positive direction too), again with both
    // lower readers suppressed at that cell. The
    // exact query logs prove no layer is consulted
    // where a higher layer already decided.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    let ground = forest_rock_ground_y_overlay(
        72,
        |y| {
            overlay_q.push(y);
            match y {
                72 => Some(None),
                71 => Some(Some("minecraft:void_air")),
                68 => Some(Some("podzol")),
                _ => None,
            }
        },
        |y| {
            carved_q.push(y);
            y == 70 || y == 68
        },
        |y| {
            terrain_q.push(y);
            if y == 69 || y == 68 {
                "minecraft:stone"
            } else { "minecraft:dirt" }
        },
    );
    assert_eq!(ground, Some(68));
    assert_eq!(overlay_q, vec![72, 71, 70, 69, 68]);
    assert_eq!(carved_q, vec![70, 69]);
    assert_eq!(terrain_q, vec![69]);
    // Same layers with no rescuing overlay dirt:
    // explicit air, carved dirt and named air down
    // to the usable floor yield `None`, terrain
    // dirt is never queried, and the scan stops
    // at `MIN_Y + 3`.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 5,
            |y| {
                overlay_q.push(y);
                match y {
                    y if y == MIN_Y + 5 => Some(None),
                    y if y == MIN_Y + 3 =>
                        Some(Some("air")),
                    _ => None,
                }
            },
            |y| {
                carved_q.push(y);
                y == MIN_Y + 4
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    assert_eq!(overlay_q,
               vec![MIN_Y + 5, MIN_Y + 4, MIN_Y + 3]);
    assert_eq!(carved_q, vec![MIN_Y + 4]);
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_precedence_interleaved_query_order() {
    // One shared log, not per-closure logs: the
    // separate logs above cannot prove the layers
    // are consulted in precedence order *within*
    // each cell (overlay, then carved, then
    // terrain) rather than e.g. terrain being
    // pre-read for the whole column. One column
    // walks every precedence outcome top-down:
    // overlay non-support over carved dirt (74),
    // carved dirt with no entry (73), plain
    // non-support terrain (72), explicit-air
    // overlay over dirt (71), then overlay podzol
    // over carved stone (70) is support and stops
    // the scan -- the dirt decoy at 69 is never
    // queried by any layer.
    let log = RefCell::new(Vec::new());
    let ground = forest_rock_ground_y_overlay(
        74,
        |y| {
            log.borrow_mut().push(("overlay", y));
            match y {
                74 => Some(Some("spruce_log")),
                71 => Some(None),
                70 => Some(Some("podzol")),
                _ => None,
            }
        },
        |y| {
            log.borrow_mut().push(("carved", y));
            matches!(y, 74 | 73 | 70)
        },
        |y| {
            log.borrow_mut().push(("terrain", y));
            if y == 72 || y == 70 {
                "minecraft:stone"
            } else {
                "minecraft:dirt"
            }
        },
    );
    assert_eq!(ground, Some(70));
    assert_eq!(
        *log.borrow(),
        vec![
            ("overlay", 74),
            ("overlay", 73), ("carved", 73),
            ("overlay", 72), ("carved", 72),
            ("terrain", 72),
            ("overlay", 71),
            ("overlay", 70),
        ]);
    // Terrain-decided support at the scan top:
    // exactly overlay -> carved -> terrain at
    // that one cell, nothing below it.
    let log = RefCell::new(Vec::new());
    assert_eq!(
        forest_rock_ground_y_overlay(
            70,
            |y| {
                log.borrow_mut().push(("overlay", y));
                None
            },
            |y| {
                log.borrow_mut().push(("carved", y));
                false
            },
            |y| {
                log.borrow_mut().push(("terrain", y));
                "minecraft:dirt"
            }),
        Some(70));
    assert_eq!(
        *log.borrow(),
        vec![("overlay", 70), ("carved", 70),
             ("terrain", 70)]);
    // Overlay-decided support at the scan top
    // over a carved cell: the overlay query is
    // the only query in the whole scan.
    let log = RefCell::new(Vec::new());
    assert_eq!(
        forest_rock_ground_y_overlay(
            70,
            |y| {
                log.borrow_mut().push(("overlay", y));
                Some(Some("dirt"))
            },
            |y| {
                log.borrow_mut().push(("carved", y));
                true
            },
            |y| {
                log.borrow_mut().push(("terrain", y));
                "minecraft:stone"
            }),
        Some(70));
    assert_eq!(*log.borrow(), vec![("overlay", 70)]);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_reader_precedence_per_cell_not_global_or_cached() {
    // Reader precedence is per cell during the
    // descent, not a global layer priority, and
    // it is re-read on every call: the exhaustive
    // pins below fix one column shape per call,
    // so a scan that searched the whole overlay
    // layer before terrain (letting a lower
    // overlay support beat higher terrain
    // support), or one that cached a column's
    // ground across calls (missing an earlier
    // body stamping/clearing the top cell
    // between attempts), would pass them. Same
    // readers, same height, top cell (72) mutated
    // between calls; 71 always holds overlay
    // podzol over terrain dirt as the decoy /
    // fallback. Each call's exact interleaved
    // query log is pinned.
    let state: RefCell<(
        Option<Option<&'static str>>,
        bool,
        &'static str,
    )> = RefCell::new((None, false, "minecraft:dirt"));
    let log = RefCell::new(Vec::new());
    let ask = || {
        log.borrow_mut().clear();
        let ground = forest_rock_ground_y_overlay(
            72,
            |y| {
                log.borrow_mut().push(("overlay", y));
                if y == 72 {
                    state.borrow().0
                } else if y == 71 {
                    Some(Some("podzol"))
                } else {
                    None
                }
            },
            |y| {
                log.borrow_mut().push(("carved", y));
                y == 72 && state.borrow().1
            },
            |y| {
                log.borrow_mut().push(("terrain", y));
                if y == 72 {
                    state.borrow().2
                } else {
                    "minecraft:dirt"
                }
            },
        );
        (ground, log.borrow().clone())
    };
    // Terrain support at 72 beats the overlay
    // support below it: precedence never promotes
    // a lower overlay cell over a higher decided
    // cell, and 71 is never queried.
    assert_eq!(
        ask(),
        (Some(72), vec![
            ("overlay", 72), ("carved", 72),
            ("terrain", 72)]));
    // An earlier body clears 72 (explicit air):
    // the next call re-reads the overlay and
    // falls to the podzol at 71, lower readers
    // suppressed at both cells -- no cached 72.
    *state.borrow_mut() =
        (Some(None), false, "minecraft:dirt");
    assert_eq!(
        ask(),
        (Some(71), vec![
            ("overlay", 72), ("overlay", 71)]));
    // The body then stamps dirt at 72 over a
    // carved stone cell: overlay wins outright
    // again on re-read, sole query, no cached 71.
    *state.borrow_mut() = (
        Some(Some("dirt")), true, "minecraft:stone");
    assert_eq!(
        ask(),
        (Some(72), vec![("overlay", 72)]));
    // Stamp removed but the cell is carved:
    // carved beats terrain dirt at 72, descent
    // reaches the overlay podzol at 71.
    *state.borrow_mut() =
        (None, true, "minecraft:dirt");
    assert_eq!(
        ask(),
        (Some(71), vec![
            ("overlay", 72), ("carved", 72),
            ("overlay", 71)]));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_precedence_column_exhaustive() {
    // Exhaustive precedence truth table, column by
    // column. Earlier pins cross explicit air with
    // dirt terrain, sample dirt-family overlay
    // names over stone, and walk one hand-built
    // interleaved column; none crosses EVERY
    // overlay class with BOTH carved states and
    // every terrain class (prefixed dirt-family,
    // prefixed non-support, bare dirt) while also
    // pinning which lower readers each cell
    // consults. Here each combination sits at the
    // scan top (70) over a known terrain-dirt
    // sentinel (69): support at 70 iff the overlay
    // entry is dirt-family (either spelling) --
    // carved/terrain then irrelevant and unread --
    // or, with no entry, the cell is uncarved and
    // the terrain is prefixed dirt-family. Every
    // other combination (explicit air in either
    // shape, named non-support overlay, carved
    // dirt, bare-dirt terrain) must fall through
    // to the sentinel, consulting carved only
    // when no entry decided the cell and terrain
    // only when neither entry nor carving did.
    // `overlay_decides`: `None` = no entry (fall
    // through), `Some(support)` = entry decides.
    let overlays: [(&str, Option<Option<&str>>,
                    Option<bool>); 7] = [
        ("absent", None, None),
        ("explicit-air", Some(None), Some(false)),
        ("named-air", Some(Some("air")),
         Some(false)),
        ("named-cave-air",
         Some(Some("minecraft:cave_air")),
         Some(false)),
        ("dirt-short", Some(Some("podzol")),
         Some(true)),
        ("dirt-prefixed",
         Some(Some("minecraft:coarse_dirt")),
         Some(true)),
        ("non-support", Some(Some("spruce_log")),
         Some(false)),
    ];
    let terrains: [(&str, bool); 3] = [
        ("minecraft:dirt", true),
        ("minecraft:stone", false),
        ("dirt", false),
    ];
    let mut combos = 0usize;
    for (o_name, overlay, decides) in overlays {
        for carved in [false, true] {
            for (terrain, terrain_support)
                in terrains
            {
                combos += 1;
                let support = decides.unwrap_or(
                    !carved && terrain_support);
                let log = RefCell::new(Vec::new());
                let ground =
                    forest_rock_ground_y_overlay(
                        70,
                        |y| {
                            log.borrow_mut()
                                .push(("overlay", y));
                            if y == 70 { overlay }
                            else { None }
                        },
                        |y| {
                            log.borrow_mut()
                                .push(("carved", y));
                            y == 70 && carved
                        },
                        |y| {
                            log.borrow_mut()
                                .push(("terrain", y));
                            if y == 70 { terrain }
                            else { "minecraft:dirt" }
                        },
                    );
                assert_eq!(
                    ground,
                    Some(if support { 70 } else { 69 }),
                    "overlay {o_name} carved {carved} \
                     terrain {terrain}");
                let mut expected =
                    vec![("overlay", 70)];
                if decides.is_none() {
                    expected.push(("carved", 70));
                    if !carved {
                        expected.push(("terrain", 70));
                    }
                }
                if !support {
                    expected.extend([
                        ("overlay", 69),
                        ("carved", 69),
                        ("terrain", 69),
                    ]);
                }
                assert_eq!(
                    *log.borrow(), expected,
                    "overlay {o_name} carved {carved} \
                     terrain {terrain}");
            }
        }
    }
    assert_eq!(combos, 7 * 2 * 3);
    // All non-support combinations stacked in ONE
    // column above the sentinel: none may stop
    // the descent early, and the interleaved log
    // must show overlay first at every cell,
    // carved only where no entry decided, terrain
    // only where neither entry nor carving did,
    // ending with the sentinel's full triple.
    let mut stack: Vec<(Option<Option<&str>>, bool,
                        &str, Option<bool>)> =
        Vec::new();
    for (_, overlay, decides) in overlays {
        for carved in [false, true] {
            for (terrain, terrain_support)
                in terrains
            {
                if !decides.unwrap_or(
                    !carved && terrain_support)
                {
                    stack.push((overlay, carved,
                                terrain, decides));
                }
            }
        }
    }
    // 42 combinations, support only from the two
    // dirt overlay classes (2*2*3) and uncarved
    // absent-over-dirt (1): 42 - 13 = 29 stacked.
    assert_eq!(stack.len(), 29);
    let top = 69 + stack.len() as i32;
    let cell = |y: i32| {
        usize::try_from(top - y).ok()
            .and_then(|i| stack.get(i))
    };
    let log = RefCell::new(Vec::new());
    let ground = forest_rock_ground_y_overlay(
        top,
        |y| {
            log.borrow_mut().push(("overlay", y));
            cell(y).map_or(None, |c| c.0)
        },
        |y| {
            log.borrow_mut().push(("carved", y));
            cell(y).is_some_and(|c| c.1)
        },
        |y| {
            log.borrow_mut().push(("terrain", y));
            cell(y).map_or("minecraft:dirt",
                           |c| c.2)
        },
    );
    assert_eq!(ground, Some(69));
    let mut expected = Vec::new();
    for (i, (_, carved, _, decides))
        in stack.iter().enumerate()
    {
        let y = top - i as i32;
        expected.push(("overlay", y));
        if decides.is_none() {
            expected.push(("carved", y));
            if !carved {
                expected.push(("terrain", y));
            }
        }
    }
    expected.extend([("overlay", 69),
                     ("carved", 69),
                     ("terrain", 69)]);
    assert_eq!(*log.borrow(), expected);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_precedence_truth_table_support_stacked() {
    // Stacked complement of the exhaustive truth
    // table above: that pin stacks only the 29
    // non-support combinations over a terrain
    // sentinel. Here every one of the 13 support
    // combinations (two dirt-family overlay
    // classes x both carved states x three
    // terrain classes, plus uncarved absent-over-
    // prefixed-dirt) is buried under the full
    // 29-cell non-support stack, in both stack
    // orders, with a support decoy directly
    // below it. The descent must pass every
    // non-support cell (consulting carved only
    // where no overlay entry decided, terrain
    // only where neither entry nor carving did),
    // stop exactly on the buried support cell
    // with that cell's own precedence queries,
    // and never query the decoy below -- so no
    // support class is shadowed by the stack
    // above it and none lets the scan run past.
    type Combo = (Option<Option<&'static str>>,
                  bool, &'static str, Option<bool>);
    let overlays: [(Option<Option<&str>>,
                    Option<bool>); 7] = [
        (None, None),
        (Some(None), Some(false)),
        (Some(Some("air")), Some(false)),
        (Some(Some("minecraft:cave_air")),
         Some(false)),
        (Some(Some("podzol")), Some(true)),
        (Some(Some("minecraft:coarse_dirt")),
         Some(true)),
        (Some(Some("spruce_log")), Some(false)),
    ];
    let terrains: [(&str, bool); 3] = [
        ("minecraft:dirt", true),
        ("minecraft:stone", false),
        ("dirt", false),
    ];
    let mut support_combos: Vec<Combo> = Vec::new();
    let mut nonsupport: Vec<Combo> = Vec::new();
    for (overlay, decides) in overlays {
        for carved in [false, true] {
            for (terrain, terrain_support)
                in terrains
            {
                let combo =
                    (overlay, carved, terrain, decides);
                if decides.unwrap_or(
                    !carved && terrain_support)
                {
                    support_combos.push(combo);
                } else {
                    nonsupport.push(combo);
                }
            }
        }
    }
    assert_eq!(support_combos.len(), 13);
    assert_eq!(nonsupport.len(), 29);
    for support in &support_combos {
        for reversed in [false, true] {
            let stack: Vec<Combo> = if reversed {
                nonsupport.iter().rev().copied()
                    .collect()
            } else {
                nonsupport.clone()
            };
            // Non-support at 70..=98, buried
            // support at 69, decoy support at 68.
            let top = 69 + stack.len() as i32;
            let cell = |y: i32| -> Option<Combo> {
                if y > 69 {
                    stack.get(
                        usize::try_from(top - y).ok()?)
                        .copied()
                } else if y == 69 {
                    Some(*support)
                } else if y == 68 {
                    Some((Some(Some("dirt")), false,
                          "minecraft:stone",
                          Some(true)))
                } else {
                    None
                }
            };
            let log = RefCell::new(Vec::new());
            let ground =
                forest_rock_ground_y_overlay(
                    top,
                    |y| {
                        log.borrow_mut()
                            .push(("overlay", y));
                        cell(y).map_or(None, |c| c.0)
                    },
                    |y| {
                        log.borrow_mut()
                            .push(("carved", y));
                        cell(y).is_some_and(|c| c.1)
                    },
                    |y| {
                        log.borrow_mut()
                            .push(("terrain", y));
                        cell(y).map_or(
                            "minecraft:stone",
                            |c| c.2)
                    },
                );
            assert_eq!(ground, Some(69),
                "support {support:?}                  reversed {reversed}");
            let mut expected = Vec::new();
            for (i, (_, carved, _, decides))
                in stack.iter().enumerate()
            {
                let y = top - i as i32;
                expected.push(("overlay", y));
                if decides.is_none() {
                    expected.push(("carved", y));
                    if !carved {
                        expected.push(("terrain", y));
                    }
                }
            }
            expected.push(("overlay", 69));
            if support.3.is_none() {
                expected.push(("carved", 69));
                if !support.1 {
                    expected.push(("terrain", 69));
                }
            }
            assert_eq!(*log.borrow(), expected,
                "support {support:?}                  reversed {reversed}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_below_build_floor_queries_nothing() {
    // A column height below the lowest usable
    // support (`MIN_Y + 3`) has no scannable cells:
    // `None`, and the terrain closure is never
    // called — not
    // below the build floor (support there is above
    // the reported surface, so returning it would
    // centre the blob over a column whose top is
    // below the world), not at `MIN_Y..=MIN_Y + 2`
    // (support there can never place: Horizon's
    // origin would not clear `MIN_Y + 3`, so it is
    // `None`'s no-stamp/no-RNG outcome without the
    // scan), and never at an absurd `i32::MIN`
    // height (no wrapping scan upward).
    for height in [MIN_Y - 1, i32::MIN, MIN_Y,
                   MIN_Y + 2] {
        // Record every reader, not just terrain:
        // the contract is no closure queried at
        // all. The overlay decoy is support-valued,
        // so any spurious overlay query (e.g. a
        // pre-scan probe) would also flip the
        // result to `Some(..)`, not merely log.
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height,
                |y| {
                    overlay_q.push(y);
                    Some(Some("dirt"))
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            None, "height {height}");
        assert!(overlay_q.is_empty()
            && carved_q.is_empty()
            && terrain_q.is_empty(),
            "height {height}: {overlay_q:?} \
             {carved_q:?} {terrain_q:?}");
    }
    // Exactly at the usable floor the scan is the
    // single `MIN_Y + 3` cell: each reader is
    // queried exactly once, at exactly that `y`
    // (terrain branch: no overlay entry, not
    // carved, podzol support).
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 3,
            |y| {
                overlay_q.push(y);
                None
            },
            |y| {
                carved_q.push(y);
                false
            },
            |y| {
                terrain_q.push(y);
                "minecraft:podzol"
            }),
        Some(MIN_Y + 3));
    assert_eq!(overlay_q, vec![MIN_Y + 3]);
    assert_eq!(carved_q, vec![MIN_Y + 3]);
    assert_eq!(terrain_q, vec![MIN_Y + 3]);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_scan_bounds_at_build_ceiling_and_floor() {
    // Ceiling: the scan top is `MAX_Y` itself, not
    // the caller's `height`, however far above the
    // build limit that height sits. Support above
    // `MAX_Y` is never queried, let alone returned:
    // a column whose only dirt is above the ceiling
    // is a no-hit scan of exactly `MAX_Y` down to
    // `MIN_Y + 3`, in that order, identical for a
    // height at, just above, or absurdly above the
    // ceiling (the absurd-height pin elsewhere only
    // checks the highest query on an immediate hit).
    for height in [MAX_Y, MAX_Y + 1, i32::MAX] {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, |y| {
                queried.push(y);
                if y > MAX_Y { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            None, "height {height}");
        assert_eq!(queried,
            (MIN_Y + 3..=MAX_Y).rev().collect::<Vec<_>>(),
            "height {height}");
    }
    // Support exactly at the ceiling under an
    // over-ceiling height is the first query, not
    // reached after descending from `height`.
    for height in [MAX_Y + 1, i32::MAX] {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, |y| {
                queried.push(y);
                if y == MAX_Y { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            Some(MAX_Y), "height {height}");
        assert_eq!(queried, vec![MAX_Y],
                   "height {height}");
    }
    // Floor: at `MIN_Y + 3` a miss still queries
    // that single cell once before `None` (the pin
    // above covers only the hit), and one cell
    // higher the scan is exactly the two cells in
    // descending order — the higher support wins,
    // the lower is reached only past a miss above
    // it, and a double miss stops at the floor.
    let mut queried = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 3, |_| None, |_| false, |y| {
            queried.push(y);
            "minecraft:stone"
        }),
        None);
    assert_eq!(queried, vec![MIN_Y + 3]);
    for (dirt_at, expected, queries) in [
        (MIN_Y + 4, Some(MIN_Y + 4), vec![MIN_Y + 4]),
        (MIN_Y + 3, Some(MIN_Y + 3),
         vec![MIN_Y + 4, MIN_Y + 3]),
        (MIN_Y + 2, None, vec![MIN_Y + 4, MIN_Y + 3]),
    ] {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y + 4, |_| None, |_| false, |y| {
                queried.push(y);
                if y == dirt_at { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            expected, "dirt_at {dirt_at}");
        assert_eq!(queried, queries,
                   "dirt_at {dirt_at}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_floor_support_stops_descent_below_floor_decoys_ignored(
) {
    // Support exactly at the usable floor
    // (`MIN_Y + 3`) in a taller column stops the
    // descent there: dirt decoys below the floor
    // (`MIN_Y + 2`, `MIN_Y`, `MIN_Y - 1`, in both
    // overlay and terrain spelling) are never
    // queried by any reader. With no floor support
    // the same decoys are likewise ignored: the
    // scan ends after querying `MIN_Y + 3` and
    // returns `None`, rather than descending to
    // support Horizon can never place from.
    for floor_support in [true, false] {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y + 5,
                |y| {
                    overlay_q.push(y);
                    (y < MIN_Y + 3)
                        .then_some(Some("dirt"))
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    if y < MIN_Y + 3
                        || (floor_support
                            && y == MIN_Y + 3)
                    {
                        "minecraft:dirt"
                    } else {
                        "minecraft:stone"
                    }
                }),
            floor_support.then_some(MIN_Y + 3),
            "floor_support {floor_support}");
        let expected: Vec<_> =
            (MIN_Y + 3..=MIN_Y + 5).rev().collect();
        assert_eq!(overlay_q, expected,
                   "floor_support {floor_support}");
        assert_eq!(carved_q, expected,
                   "floor_support {floor_support}");
        assert_eq!(terrain_q, expected,
                   "floor_support {floor_support}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_rejection_scan_dirt_family_only_within_bounds() {
    // Combined rejection pin: the predicate pins
    // below check near-miss names off-scan and the
    // bounds pins reject with plain stone, so pin
    // the composed scan -- a column whose every
    // in-bounds cell is a dirt-like non-member
    // (rooted/mud/mycelium/path/farmland family,
    // bare unprefixed `dirt`, suffixed near-miss)
    // is rejected outright, even with true dirt
    // decoys immediately above `height` and below
    // the usable floor. The scan queries exactly
    // `MIN_Y + 3..=height`, descending, through all
    // three readers: no decoy outside the bounds
    // is queried, let alone returned as support.
    let near_miss = [
        "minecraft:rooted_dirt",
        "minecraft:dirt_with_roots",
        "minecraft:mud",
        "minecraft:mycelium",
        "minecraft:grass_path",
        "minecraft:dirt_path",
        "minecraft:farmland",
        "dirt",
        "minecraft:dirt_block",
    ];
    let height = MIN_Y + 11;
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            height,
            |y| {
                overlay_q.push(y);
                (y > height || y < MIN_Y + 3)
                    .then_some(Some("dirt"))
            },
            |y| {
                carved_q.push(y);
                false
            },
            |y| {
                terrain_q.push(y);
                if y > height || y < MIN_Y + 3 {
                    "minecraft:dirt"
                } else {
                    near_miss[((y - (MIN_Y + 3))
                        as usize)
                        % near_miss.len()]
                }
            }),
        None);
    let expected: Vec<_> =
        (MIN_Y + 3..=height).rev().collect();
    assert_eq!(overlay_q, expected);
    assert_eq!(carved_q, expected);
    assert_eq!(terrain_q, expected);
    // Acceptance is exactly the dirt family, no
    // wider and no narrower: each member alone at
    // the usable floor, under near-miss cells and
    // beside out-of-bounds dirt decoys, is support
    // there, reached only after querying the whole
    // in-bounds column above it.
    for name in ["minecraft:dirt",
                 "minecraft:grass_block",
                 "minecraft:podzol",
                 "minecraft:coarse_dirt"]
    {
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y + 5,
                |_| None,
                |_| false,
                |y| {
                    terrain_q.push(y);
                    if y == MIN_Y + 3 {
                        name
                    } else if y > MIN_Y + 5
                        || y < MIN_Y + 3
                    {
                        "minecraft:dirt"
                    } else {
                        "minecraft:rooted_dirt"
                    }
                }),
            Some(MIN_Y + 3), "{name}");
        assert_eq!(
            terrain_q,
            vec![MIN_Y + 5, MIN_Y + 4, MIN_Y + 3],
            "{name}");
    }
    // Overlay branch, composed the same way: the
    // terrain half above leaves overlay entries
    // in-bounds absent, and the overlay predicate
    // pin is off-scan, so pin a column whose every
    // in-bounds cell carries a dirt-like non-member
    // overlay entry (rooted/path/mud/mycelium/
    // farmland family under either spelling, plus
    // case/padding/suffix near-misses). Each entry
    // wins outright, so the scan is rejected even
    // though terrain is true dirt at every cell:
    // the overlay reader alone is queried, exactly
    // `MIN_Y + 3..=height` descending, the carved
    // and terrain readers are never queried, and
    // true-dirt decoys immediately above `height`
    // and below the usable floor (overlay and
    // terrain spelling alike) are never queried,
    // let alone returned as support.
    let overlay_near_miss = [
        "rooted_dirt",
        "minecraft:rooted_dirt",
        "dirt_with_roots",
        "minecraft:dirt_with_roots",
        "mud",
        "minecraft:mud",
        "mycelium",
        "minecraft:mycelium",
        "grass_path",
        "minecraft:grass_path",
        "dirt_path",
        "farmland",
        "minecraft:farmland",
        "Dirt",
        "dirt ",
        "minecraft:dirt_block",
    ];
    let height = MIN_Y + 18;
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            height,
            |y| {
                overlay_q.push(y);
                if y > height || y < MIN_Y + 3 {
                    Some(Some("dirt"))
                } else {
                    Some(Some(overlay_near_miss
                        [((y - (MIN_Y + 3)) as usize)
                            % overlay_near_miss.len()]))
                }
            },
            |y| {
                carved_q.push(y);
                false
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    let expected: Vec<_> =
        (MIN_Y + 3..=height).rev().collect();
    assert_eq!(overlay_q, expected);
    assert_eq!(carved_q, Vec::<i32>::new());
    assert_eq!(terrain_q, Vec::<i32>::new());
    // Acceptance is exactly the dirt family under
    // either overlay spelling, no wider and no
    // narrower: each of the eight names alone as
    // an overlay entry at the usable floor, under
    // near-miss overlay entries and beside
    // out-of-bounds dirt decoys, is support there,
    // reached only after querying the whole
    // in-bounds column above it through the overlay
    // reader alone.
    for name in ["dirt", "grass_block", "podzol",
                 "coarse_dirt", "minecraft:dirt",
                 "minecraft:grass_block",
                 "minecraft:podzol",
                 "minecraft:coarse_dirt"]
    {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y + 5,
                |y| {
                    overlay_q.push(y);
                    if y == MIN_Y + 3 {
                        Some(Some(name))
                    } else if y > MIN_Y + 5
                        || y < MIN_Y + 3
                    {
                        Some(Some("dirt"))
                    } else {
                        Some(Some("rooted_dirt"))
                    }
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            Some(MIN_Y + 3), "{name}");
        assert_eq!(
            overlay_q,
            vec![MIN_Y + 5, MIN_Y + 4, MIN_Y + 3],
            "{name}");
        assert_eq!(carved_q, Vec::<i32>::new(),
                   "{name}");
        assert_eq!(terrain_q, Vec::<i32>::new(),
                   "{name}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_rejection_mixed_mechanism_query_log() {
    // Full-rejection shared-log pin: the rejection
    // pin above rejects a column by one mechanism
    // at a time under per-reader logs, and the
    // interleaved precedence pin stops at support,
    // so neither proves the exact cross-reader
    // query sequence when *every* cell is rejected,
    // each by a different layer, all the way to
    // the usable floor. One shared log here: cells
    // rotate overlay non-support over dirt terrain,
    // explicit-air overlay over dirt, carved dirt
    // with no entry, and near-miss terrain with no
    // entry and no carve. Overlay decides alone
    // where an entry exists, carved suppresses the
    // terrain query, terrain is read only where
    // both upper layers pass -- strictly descending,
    // no cell read twice or skipped, and true-dirt
    // decoys above `height` and below the floor
    // are never queried, let alone returned.
    let floor = MIN_Y + 3;
    let height = floor + 8;
    let mechanism = |y: i32| (y - floor) % 4;
    let ask = || {
        let log = RefCell::new(Vec::new());
        let ground = forest_rock_ground_y_overlay(
            height,
            |y| {
                log.borrow_mut().push(("overlay", y));
                if y > height || y < floor {
                    Some(Some("dirt"))
                } else {
                    match mechanism(y) {
                        0 => Some(Some("spruce_log")),
                        1 => Some(None),
                        _ => None,
                    }
                }
            },
            |y| {
                log.borrow_mut().push(("carved", y));
                mechanism(y) == 2
            },
            |y| {
                log.borrow_mut().push(("terrain", y));
                if mechanism(y) == 3 {
                    "minecraft:rooted_dirt"
                } else {
                    "minecraft:dirt"
                }
            });
        (ground, log.into_inner())
    };
    let mut expected = Vec::new();
    for y in (floor..=height).rev() {
        expected.push(("overlay", y));
        if mechanism(y) >= 2 {
            expected.push(("carved", y));
        }
        if mechanism(y) == 3 {
            expected.push(("terrain", y));
        }
    }
    // Every mechanism occurs in the column, so the
    // log really is the mixed sequence, and the
    // whole column rejecting is `None` -- no
    // support, hence no stamp and no cell RNG in
    // the composed attempt.
    assert_eq!(
        (floor..=height)
            .map(|y| mechanism(y))
            .collect::<std::collections::BTreeSet<_>>(),
        [0, 1, 2, 3].into_iter().collect());
    assert_eq!(ask(), (None, expected.clone()));
    // No sticky state: a repeat ask on the same
    // rejected column replays the identical log
    // and result, byte for byte.
    assert_eq!(ask(), (None, expected));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_rejection_is_final_for_every_biome_gate_id() {
    // Composed ground-rejection x biome pin: the
    // rejection pins above exercise the scan alone
    // and the biome pins stub `ground` with
    // `Some(..)`/`None`, so neither proves a real
    // rejecting scan is final for every gate id.
    // A biome-specific rescue (support widened for
    // pine/hills/spruce only, a fallback ground on
    // rejection, cell RNG or an `earlier` consult
    // spent before giving up) or a disallowed id
    // reaching the scan at all would pass both.
    // Here the production composition runs the
    // real `forest_rock_ground_y_overlay` over two
    // fully rejecting columns -- near-miss terrain
    // at every in-bounds cell, and explicit-air
    // overlay over true dirt -- with true-dirt
    // decoys above `height` and below the usable
    // floor. Allowed 32/33/160 each scan exactly
    // once, byte-identical query log (the scan is
    // biome-blind), stamp nothing, consult no
    // `earlier` and spend only the attempt draw;
    // near-miss 31/34/159/161 never scan. The
    // accepting control below (dirt at 63, same
    // seed/height) stamps for allowed ids and
    // still never scans for near-miss ids, so the
    // emptiness above is the ground rejection,
    // not a dead seed, height or gate.
    use std::cell::Cell;
    let pass_seed = (0..100i64)
        .map(|s| s.wrapping_mul(2_654_435_761))
        .find(|&seed| {
            forest_rock_attempt(
                &mut LegacyRandom::new(seed)).is_some()
        }).expect("a passing seed exists");
    let height = 71;
    let floor = MIN_Y + 3;
    for mechanism in [0, 1] {
        for (biome, allowed) in [
            (32, true), (33, true), (160, true),
            (31, false), (34, false),
            (159, false), (161, false),
        ] {
            assert_eq!(forest_rock_biome(biome),
                       allowed, "{biome}");
            let log = RefCell::new(Vec::new());
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let mut rng =
                LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (height, biome),
                |_, _, h| {
                    assert_eq!(h, height, "{biome}");
                    grounds.set(grounds.get() + 1);
                    forest_rock_ground_y_overlay(
                        h,
                        |y| {
                            log.borrow_mut()
                                .push(("overlay", y));
                            if y > height || y < floor {
                                Some(Some("dirt"))
                            } else if mechanism == 1 {
                                Some(None)
                            } else {
                                None
                            }
                        },
                        |y| {
                            log.borrow_mut()
                                .push(("carved", y));
                            false
                        },
                        |y| {
                            log.borrow_mut()
                                .push(("terrain", y));
                            if y > height || y < floor
                                || mechanism == 1
                            {
                                "minecraft:dirt"
                            } else {
                                "minecraft:rooted_dirt"
                            }
                        })
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("spruce_log")
                })
                .expect("rejected attempt succeeds");
            assert!(cells.is_empty(),
                    "{mechanism} {biome}");
            assert_eq!(grounds.get(),
                       usize::from(allowed),
                       "{mechanism} {biome}");
            assert_eq!(earliers.get(), 0,
                       "{mechanism} {biome}");
            let mut expected = Vec::new();
            if allowed {
                for y in (floor..=height).rev() {
                    expected.push(("overlay", y));
                    if mechanism == 0 {
                        expected.push(("carved", y));
                        expected.push(("terrain", y));
                    }
                }
            }
            assert_eq!(*log.borrow(), expected,
                       "{mechanism} {biome}");
            let mut expect =
                LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some(), "{mechanism} {biome}");
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "{mechanism} {biome}");
        }
    }
    // Accepting control: only the ground changes
    // (true dirt at 63 under stone), so allowed
    // ids stamp through the same real scan and
    // near-miss ids still never reach it.
    for (biome, allowed) in [
        (32, true), (33, true), (160, true),
        (31, false), (34, false),
        (159, false), (161, false),
    ] {
        let grounds = Cell::new(0);
        let earliers = Cell::new(0);
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (height, biome),
            |_, _, h| {
                grounds.set(grounds.get() + 1);
                forest_rock_ground_y_overlay(
                    h, |_| None, |_| false,
                    |y| {
                        if y == 63 {
                            "minecraft:dirt"
                        } else {
                            "minecraft:stone"
                        }
                    })
            },
            |_, _, _| {
                earliers.set(earliers.get() + 1);
                None
            })
            .expect("control attempt succeeds");
        assert_eq!(!cells.is_empty(), allowed,
                   "control {biome}");
        assert_eq!(grounds.get(),
                   usize::from(allowed),
                   "control {biome}");
        if !allowed {
            assert_eq!(earliers.get(), 0,
                       "control {biome}");
            let mut expect =
                LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some(), "control {biome}");
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "control {biome}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_scan_top_is_height_not_ceiling() {
    // Below the ceiling the scan top is the column
    // `height`, not `MAX_Y`: support floating above
    // the surface (at `height + 1`, or anywhere up
    // to `MAX_Y`) is never queried, so it cannot
    // shadow valid support at/below the surface —
    // returning it would make `forest_rock_cells_at_earlier`
    // reject the snapshot as above-surface and lose
    // the stamp (and its RNG draws) entirely. The
    // ceiling pin above only covers `height >= MAX_Y`,
    // where the two tops coincide.
    let mut queried = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            70, |_| None, |_| false, |y| {
            queried.push(y);
            if y > 70 || y == 68 { "minecraft:dirt" }
            else { "minecraft:stone" }
        }),
        Some(68));
    assert_eq!(queried, vec![70, 69, 68]);
    // Support only above the surface is no valid
    // ground: `None` after querying exactly
    // `height` down to `MIN_Y + 3`, and the composed
    // attempt stamps nothing and draws no cell RNG.
    let mut queried = Vec::new();
    let ground = forest_rock_ground_y_overlay(
        70, |_| None, |_| false, |y| {
        queried.push(y);
        if y > 70 { "minecraft:dirt" }
        else { "minecraft:stone" }
    });
    assert_eq!(ground, None);
    assert_eq!(queried,
        (MIN_Y + 3..=70).rev().collect::<Vec<_>>());
    let mut rng = LegacyRandom::new(5);
    assert!(forest_rock_cells_at_earlier(
        10, 70, 10, ground, &mut rng, &|_, _, _| None)
        .expect("above-surface-only attempt succeeds")
        .is_empty());
    let mut expect = LegacyRandom::new(5);
    assert_eq!(rng.next_long(), expect.next_long());
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_reader_query_suppression_at_bounds() {
    // Combined reader pin: the existing bounds pins
    // record only terrain queries and the suppression
    // pins sit mid-column, so pin all three readers'
    // exact query sequences where suppression meets
    // the scan bounds. Ceiling: an over-ceiling
    // height starts at `MAX_Y` (never above it);
    // explicit-air overlay there suppresses the
    // carved/terrain readers, a carved cell below
    // suppresses terrain, and only the first
    // undecided cell reaches the terrain reader.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            i32::MAX,
            |y| {
                overlay_q.push(y);
                (y == MAX_Y).then_some(None)
            },
            |y| {
                carved_q.push(y);
                y == MAX_Y - 1
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        Some(MAX_Y - 2));
    assert_eq!(overlay_q,
               vec![MAX_Y, MAX_Y - 1, MAX_Y - 2]);
    assert_eq!(carved_q, vec![MAX_Y - 1, MAX_Y - 2]);
    assert_eq!(terrain_q, vec![MAX_Y - 2]);
    // Floor: a non-support overlay entry at
    // `MIN_Y + 4` suppresses both lower readers, a
    // carved `MIN_Y + 3` suppresses terrain dirt,
    // and the scan stops there -- `MIN_Y + 2` is
    // never queried by any reader.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 4,
            |y| {
                overlay_q.push(y);
                (y == MIN_Y + 4)
                    .then_some(Some("stone"))
            },
            |y| {
                carved_q.push(y);
                y == MIN_Y + 3
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    assert_eq!(overlay_q, vec![MIN_Y + 4, MIN_Y + 3]);
    assert_eq!(carved_q, vec![MIN_Y + 3]);
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    // Support exactly at the floor via an overlay
    // entry is the sole query: carved/terrain are
    // suppressed even though both would also
    // decide that cell.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 3,
            |y| {
                overlay_q.push(y);
                Some(Some("dirt"))
            },
            |y| {
                carved_q.push(y);
                true
            },
            |y| {
                terrain_q.push(y);
                "minecraft:stone"
            }),
        Some(MIN_Y + 3));
    assert_eq!(overlay_q, vec![MIN_Y + 3]);
    assert!(carved_q.is_empty(), "{carved_q:?}");
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    // Ceiling-hit / floor-miss symmetry (the cases
    // above pin ceiling-miss and floor-hit): support
    // overlay exactly at `MAX_Y` is the sole query
    // for a height at, just above, or absurdly above
    // the ceiling -- carved/terrain suppressed even
    // though both would decide that cell, and no
    // reader is queried above `MAX_Y`. A non-support
    // overlay entry (explicit air, named air, stone)
    // exactly at the floor `MIN_Y + 3` is likewise
    // the sole query and yields `None`: lower readers
    // suppressed, `MIN_Y + 2` never queried, terrain
    // dirt underneath cannot rescue the scan.
    for height in [MAX_Y, MAX_Y + 1, i32::MAX] {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height,
                |y| {
                    overlay_q.push(y);
                    Some(Some("podzol"))
                },
                |y| {
                    carved_q.push(y);
                    true
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:stone"
                }),
            Some(MAX_Y), "height {height}");
        assert_eq!(overlay_q, vec![MAX_Y],
                   "height {height}");
        assert!(carved_q.is_empty(),
                "height {height}: {carved_q:?}");
        assert!(terrain_q.is_empty(),
                "height {height}: {terrain_q:?}");
    }
    for entry in [None, Some("air"), Some("stone")] {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y + 3,
                |y| {
                    overlay_q.push(y);
                    Some(entry)
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            None, "entry {entry:?}");
        assert_eq!(overlay_q, vec![MIN_Y + 3],
                   "entry {entry:?}");
        assert!(carved_q.is_empty(),
                "entry {entry:?}: {carved_q:?}");
        assert!(terrain_q.is_empty(),
                "entry {entry:?}: {terrain_q:?}");
    }
    // Full-range suppression, both shapes: explicit
    // air at every cell queries overlay exactly
    // `MAX_Y` down to `MIN_Y + 3` and neither lower
    // reader at all; carved at every cell (no
    // overlay entry) queries overlay and carved over
    // that same range and terrain never. Neither
    // shape queries outside the bounds, and terrain
    // dirt underneath cannot rescue either scan.
    let full: Vec<i32> =
        (MIN_Y + 3..=MAX_Y).rev().collect();
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MAX_Y + 1,
            |y| {
                overlay_q.push(y);
                Some(None)
            },
            |y| {
                carved_q.push(y);
                false
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    assert_eq!(overlay_q, full);
    assert!(carved_q.is_empty(), "{carved_q:?}");
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MAX_Y + 1,
            |y| {
                overlay_q.push(y);
                None
            },
            |y| {
                carved_q.push(y);
                true
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    assert_eq!(overlay_q, full);
    assert_eq!(carved_q, full);
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    // Bound-cell symmetry, remaining reader shapes.
    // Carved exactly at a bound suppresses terrain
    // dirt there, at both ends: at the ceiling the
    // scan falls to terrain support one cell below
    // (terrain queried only there), at the floor
    // the carved cell is the sole query pair and
    // the scan ends `None` -- `MIN_Y + 2` is never
    // queried and terrain dirt cannot rescue it.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            i32::MAX,
            |y| {
                overlay_q.push(y);
                None
            },
            |y| {
                carved_q.push(y);
                y == MAX_Y
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        Some(MAX_Y - 1));
    assert_eq!(overlay_q, vec![MAX_Y, MAX_Y - 1]);
    assert_eq!(carved_q, vec![MAX_Y, MAX_Y - 1]);
    assert_eq!(terrain_q, vec![MAX_Y - 1]);
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 3,
            |y| {
                overlay_q.push(y);
                None
            },
            |y| {
                carved_q.push(y);
                true
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        None);
    assert_eq!(overlay_q, vec![MIN_Y + 3]);
    assert_eq!(carved_q, vec![MIN_Y + 3]);
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    // Non-support overlay variants at the ceiling
    // mirror the floor-sole variants above: explicit
    // air, named air and stone exactly at `MAX_Y`
    // each suppress both lower readers there, and
    // only the undecided cell below reaches them.
    for entry in [None, Some("air"), Some("stone")] {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    (y == MAX_Y).then_some(entry)
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            Some(MAX_Y - 1), "entry {entry:?}");
        assert_eq!(overlay_q, vec![MAX_Y, MAX_Y - 1],
                   "entry {entry:?}");
        assert_eq!(carved_q, vec![MAX_Y - 1],
                   "entry {entry:?}");
        assert_eq!(terrain_q, vec![MAX_Y - 1],
                   "entry {entry:?}");
    }
    // Every support spelling (bare and prefixed) is
    // the sole query at BOTH bounds: a support entry
    // at the ceiling or the floor suppresses carved
    // and terrain even when both would decide that
    // cell the other way. The ceiling case runs at
    // every height shape (exact, one over, absurd):
    // only `podzol` was pinned at exact/absurd
    // heights above, so a clamp that special-cased
    // one spelling or one height shape would pass
    // the other seven spellings at `MAX_Y + 1` only.
    for entry in ["dirt", "grass_block", "podzol",
                  "coarse_dirt", "minecraft:dirt",
                  "minecraft:grass_block",
                  "minecraft:podzol",
                  "minecraft:coarse_dirt"] {
        for (height, bound) in
            [(MAX_Y, MAX_Y), (MAX_Y + 1, MAX_Y),
             (i32::MAX, MAX_Y), (MIN_Y + 3, MIN_Y + 3)]
        {
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height,
                    |y| {
                        overlay_q.push(y);
                        Some(Some(entry))
                    },
                    |y| {
                        carved_q.push(y);
                        true
                    },
                    |y| {
                        terrain_q.push(y);
                        "minecraft:stone"
                    }),
                Some(bound), "{entry} height {height}");
            assert_eq!(overlay_q, vec![bound],
                       "{entry} height {height}");
            assert!(carved_q.is_empty(),
                    "{entry} height {height}: {carved_q:?}");
            assert!(terrain_q.is_empty(),
                    "{entry} height {height}: {terrain_q:?}");
        }
    }
    // No reader is skipped at a bound when terrain
    // decides: terrain dirt exactly at the ceiling
    // and exactly at the floor is reached through
    // all three readers, each queried once, there.
    for (height, bound) in
        [(MAX_Y + 1, MAX_Y), (MIN_Y + 3, MIN_Y + 3)]
    {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height,
                |y| {
                    overlay_q.push(y);
                    None
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            Some(bound), "height {height}");
        assert_eq!(overlay_q, vec![bound],
                   "height {height}");
        assert_eq!(carved_q, vec![bound],
                   "height {height}");
        assert_eq!(terrain_q, vec![bound],
                   "height {height}");
    }
    // Support spellings x bounds x terrain-decides
    // x parity: terrain-decides at the bounds above
    // is pinned only for `minecraft:dirt`, and the
    // parity partitions below hand terrain only
    // dirt/stone, so a terrain branch that
    // special-cased one spelling at a bound, or
    // admitted a bare spelling on one parity,
    // would pass both. Every prefixed spelling as
    // terrain supports at both bounds under both
    // parities of carved suppression: at the
    // ceiling the hit is the first non-carved cell
    // (`MAX_Y`, or one below it when the ceiling
    // cell itself is carved) and terrain is queried
    // only there; at the floor the scan runs the
    // full range (stone above) and terrain is
    // queried exactly on the non-carved partition
    // plus the floor cell itself.
    for spelling in ["minecraft:dirt",
                     "minecraft:grass_block",
                     "minecraft:podzol",
                     "minecraft:coarse_dirt"] {
        for parity in [0, 1] {
            let hit = if (MAX_Y & 1) != parity {
                MAX_Y
            } else {
                MAX_Y - 1
            };
            let scanned: Vec<i32> =
                (hit..=MAX_Y).rev().collect();
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    MAX_Y + 1,
                    |y| {
                        overlay_q.push(y);
                        None
                    },
                    |y| {
                        carved_q.push(y);
                        (y & 1) == parity
                    },
                    |y| {
                        terrain_q.push(y);
                        spelling
                    }),
                Some(hit),
                "{spelling} ceiling {parity}");
            assert_eq!(overlay_q, scanned,
                       "{spelling} ceiling {parity}");
            assert_eq!(carved_q, scanned,
                       "{spelling} ceiling {parity}");
            assert_eq!(terrain_q, vec![hit],
                       "{spelling} ceiling {parity}");
            let decided: Vec<i32> = full
                .iter()
                .copied()
                .filter(|&y| {
                    y == MIN_Y + 3 || (y & 1) != parity
                })
                .collect();
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    MAX_Y + 1,
                    |y| {
                        overlay_q.push(y);
                        None
                    },
                    |y| {
                        carved_q.push(y);
                        y != MIN_Y + 3
                            && (y & 1) == parity
                    },
                    |y| {
                        terrain_q.push(y);
                        if y == MIN_Y + 3 {
                            spelling
                        } else {
                            "minecraft:stone"
                        }
                    }),
                Some(MIN_Y + 3),
                "{spelling} floor {parity}");
            assert_eq!(overlay_q, full,
                       "{spelling} floor {parity}");
            assert_eq!(carved_q, full,
                       "{spelling} floor {parity}");
            assert_eq!(terrain_q, decided,
                       "{spelling} floor {parity}");
        }
    }
    // The bare spellings as terrain never support
    // at either bound under either parity: handed
    // bare terrain at every cell (ceiling shape)
    // or bare at the floor under stone (floor
    // shape), the scan runs the full range to
    // `None`, terrain queried exactly on the
    // non-carved partition (plus the floor cell
    // in the floor shape) -- the strict prefixed
    // terrain test does not widen at a bound or
    // on one parity, unlike the overlay branch
    // pinned above.
    for spelling in ["dirt", "grass_block", "podzol",
                     "coarse_dirt"] {
        for parity in [0, 1] {
            let complement: Vec<i32> = full
                .iter()
                .copied()
                .filter(|y| (y & 1) != parity)
                .collect();
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    MAX_Y + 1,
                    |y| {
                        overlay_q.push(y);
                        None
                    },
                    |y| {
                        carved_q.push(y);
                        (y & 1) == parity
                    },
                    |y| {
                        terrain_q.push(y);
                        spelling
                    }),
                None, "bare {spelling} ceiling {parity}");
            assert_eq!(overlay_q, full,
                       "bare {spelling} ceiling {parity}");
            assert_eq!(carved_q, full,
                       "bare {spelling} ceiling {parity}");
            assert_eq!(terrain_q, complement,
                       "bare {spelling} ceiling {parity}");
            let decided: Vec<i32> = full
                .iter()
                .copied()
                .filter(|&y| {
                    y == MIN_Y + 3 || (y & 1) != parity
                })
                .collect();
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    MAX_Y + 1,
                    |y| {
                        overlay_q.push(y);
                        None
                    },
                    |y| {
                        carved_q.push(y);
                        y != MIN_Y + 3
                            && (y & 1) == parity
                    },
                    |y| {
                        terrain_q.push(y);
                        if y == MIN_Y + 3 {
                            spelling
                        } else {
                            "minecraft:stone"
                        }
                    }),
                None, "bare {spelling} floor {parity}");
            assert_eq!(overlay_q, full,
                       "bare {spelling} floor {parity}");
            assert_eq!(carved_q, full,
                       "bare {spelling} floor {parity}");
            assert_eq!(terrain_q, decided,
                       "bare {spelling} floor {parity}");
        }
    }
    // Alternating full-range partition, both
    // parities: overlay explicit-air decides one
    // parity, carved decides the other, terrain is
    // never reached. Across the two runs each bound
    // cell is overlay-decided once and
    // carved-decided once, and the carved queries
    // are exactly the complement of the overlay
    // entries within `full` -- no cell is decided
    // twice, skipped, or queried out of bounds.
    for parity in [0, 1] {
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    ((y & 1) == parity).then_some(None)
                },
                |y| {
                    carved_q.push(y);
                    (y & 1) != parity
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            None, "parity {parity}");
        assert_eq!(overlay_q, full, "parity {parity}");
        assert_eq!(
            carved_q,
            full.iter().copied()
                .filter(|y| (y & 1) != parity)
                .collect::<Vec<_>>(),
            "parity {parity}");
        assert!(terrain_q.is_empty(),
                "parity {parity}: {terrain_q:?}");
    }
    // Suppression above, hit exactly at the floor
    // (mirror of the ceiling sole hit): explicit
    // air at every cell above a floor dirt entry
    // queries overlay over the whole range and
    // neither lower reader anywhere; carved at
    // every cell above the floor suppresses terrain
    // until the floor cell itself, the sole terrain
    // query, supports.
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MAX_Y + 1,
            |y| {
                overlay_q.push(y);
                if y == MIN_Y + 3 {
                    Some(Some("dirt"))
                } else {
                    Some(None)
                }
            },
            |y| {
                carved_q.push(y);
                true
            },
            |y| {
                terrain_q.push(y);
                "minecraft:stone"
            }),
        Some(MIN_Y + 3));
    assert_eq!(overlay_q, full);
    assert!(carved_q.is_empty(), "{carved_q:?}");
    assert!(terrain_q.is_empty(), "{terrain_q:?}");
    let mut overlay_q = Vec::new();
    let mut carved_q = Vec::new();
    let mut terrain_q = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MAX_Y + 1,
            |y| {
                overlay_q.push(y);
                None
            },
            |y| {
                carved_q.push(y);
                y != MIN_Y + 3
            },
            |y| {
                terrain_q.push(y);
                "minecraft:dirt"
            }),
        Some(MIN_Y + 3));
    assert_eq!(overlay_q, full);
    assert_eq!(carved_q, full);
    assert_eq!(terrain_q, vec![MIN_Y + 3]);
    // Alternating partition with terrain as the
    // decider on the complement parity, both
    // parities and both suppressors: explicit-air
    // overlay on one parity suppresses both lower
    // readers there while the other parity reaches
    // terrain (stone, so the scan runs full range);
    // carved on one parity suppresses terrain there
    // while the other parity reaches it. Terrain
    // queries are exactly the complement partition:
    // across the two parities each bound cell is
    // terrain-decided once and suppressed once,
    // never both and never skipped.
    for parity in [0, 1] {
        let complement: Vec<i32> = full
            .iter()
            .copied()
            .filter(|y| (y & 1) != parity)
            .collect();
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    ((y & 1) == parity).then_some(None)
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:stone"
                }),
            None, "overlay parity {parity}");
        assert_eq!(overlay_q, full,
                   "overlay parity {parity}");
        assert_eq!(carved_q, complement,
                   "overlay parity {parity}");
        assert_eq!(terrain_q, complement,
                   "overlay parity {parity}");
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    None
                },
                |y| {
                    carved_q.push(y);
                    (y & 1) == parity
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:stone"
                }),
            None, "carved parity {parity}");
        assert_eq!(overlay_q, full,
                   "carved parity {parity}");
        assert_eq!(carved_q, full,
                   "carved parity {parity}");
        assert_eq!(terrain_q, complement,
                   "carved parity {parity}");
    }
    // Alternating suppression into a bound hit,
    // both parities and both suppressors: terrain
    // dirt on the complement parity hits at the
    // ceiling itself when the ceiling cell is
    // terrain-decided, else one cell below it after
    // exactly one suppressed cell. At the floor,
    // alternating suppression above it (terrain
    // stone there) still lands on floor dirt.
    for parity in [0, 1] {
        let hit = if (MAX_Y & 1) != parity {
            MAX_Y
        } else {
            MAX_Y - 1
        };
        let scanned: Vec<i32> =
            (hit..=MAX_Y).rev().collect();
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    ((y & 1) == parity).then_some(None)
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            Some(hit), "overlay ceiling {parity}");
        assert_eq!(overlay_q, scanned,
                   "overlay ceiling {parity}");
        assert_eq!(carved_q, vec![hit],
                   "overlay ceiling {parity}");
        assert_eq!(terrain_q, vec![hit],
                   "overlay ceiling {parity}");
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    None
                },
                |y| {
                    carved_q.push(y);
                    (y & 1) == parity
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            Some(hit), "carved ceiling {parity}");
        assert_eq!(overlay_q, scanned,
                   "carved ceiling {parity}");
        assert_eq!(carved_q, scanned,
                   "carved ceiling {parity}");
        assert_eq!(terrain_q, vec![hit],
                   "carved ceiling {parity}");
        // Floor hit under alternating suppression
        // above the floor, both suppressors: the
        // terrain-decided cells are the complement
        // parity plus the floor cell itself.
        let decided: Vec<i32> = full
            .iter()
            .copied()
            .filter(|&y| {
                y == MIN_Y + 3 || (y & 1) != parity
            })
            .collect();
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    if y == MIN_Y + 3 {
                        None
                    } else {
                        ((y & 1) == parity)
                            .then_some(None)
                    }
                },
                |y| {
                    carved_q.push(y);
                    false
                },
                |y| {
                    terrain_q.push(y);
                    if y == MIN_Y + 3 {
                        "minecraft:dirt"
                    } else {
                        "minecraft:stone"
                    }
                }),
            Some(MIN_Y + 3),
            "overlay floor {parity}");
        assert_eq!(overlay_q, full,
                   "overlay floor {parity}");
        assert_eq!(carved_q, decided,
                   "overlay floor {parity}");
        assert_eq!(terrain_q, decided,
                   "overlay floor {parity}");
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    None
                },
                |y| {
                    carved_q.push(y);
                    y != MIN_Y + 3
                        && (y & 1) == parity
                },
                |y| {
                    terrain_q.push(y);
                    if y == MIN_Y + 3 {
                        "minecraft:dirt"
                    } else {
                        "minecraft:stone"
                    }
                }),
            Some(MIN_Y + 3),
            "carved floor {parity}");
        assert_eq!(overlay_q, full,
                   "carved floor {parity}");
        assert_eq!(carved_q, full,
                   "carved floor {parity}");
        assert_eq!(terrain_q, decided,
                   "carved floor {parity}");
    }
    // Symmetric alternating-partition hits: the
    // alternating pins above run only at height
    // `MAX_Y + 1`, decide only through terrain, and
    // exempt the floor cell from suppression, so a
    // clamp special-casing that one height shape,
    // an overlay branch that ignored the partition
    // at a bound, or a floor cell that could never
    // itself be suppressed would pass. Mirror both
    // bounds with no exemption: at the ceiling the
    // hit is `MAX_Y` when it is terrain/overlay
    // decided, else `MAX_Y - 1`, identically for a
    // height at, just over, or absurdly over the
    // ceiling; in the two-cell floor column the
    // hit is `MIN_Y + 4` when it is decided, else
    // the floor `MIN_Y + 3` -- and when the floor
    // cell is the suppressed one it is never even
    // queried, exactly as a suppressed ceiling
    // cell falls through to the cell below.
    let floor = MIN_Y + 3;
    for parity in [0, 1] {
        let ceiling_hit = if (MAX_Y & 1) != parity {
            MAX_Y
        } else {
            MAX_Y - 1
        };
        let floor_hit =
            if ((floor + 1) & 1) != parity {
                floor + 1
            } else {
                floor
            };
        // The hit is always on the decided
        // partition, one cell from its bound at
        // most, at both ends.
        assert_ne!(ceiling_hit & 1, parity);
        assert_ne!(floor_hit & 1, parity);
        assert!(ceiling_hit >= MAX_Y - 1);
        assert!(floor_hit <= floor + 1);
        let ceiling_scanned: Vec<i32> =
            (ceiling_hit..=MAX_Y).rev().collect();
        let floor_scanned: Vec<i32> =
            (floor_hit..=floor + 1).rev().collect();
        // Terrain-decided partition, both
        // suppressors, both bounds, every ceiling
        // height shape: overlay-air suppression
        // keeps carved/terrain to the hit cell
        // alone, carved suppression queries carved
        // on every scanned cell and terrain only
        // at the hit.
        for (height, hit, scanned) in [
            (MAX_Y, ceiling_hit, &ceiling_scanned),
            (MAX_Y + 1, ceiling_hit,
             &ceiling_scanned),
            (i32::MAX, ceiling_hit,
             &ceiling_scanned),
            (floor + 1, floor_hit, &floor_scanned),
        ] {
            for overlay_suppresses in [true, false] {
                let mut overlay_q = Vec::new();
                let mut carved_q = Vec::new();
                let mut terrain_q = Vec::new();
                assert_eq!(
                    forest_rock_ground_y_overlay(
                        height,
                        |y| {
                            overlay_q.push(y);
                            (overlay_suppresses
                                && (y & 1) == parity)
                                .then_some(None)
                        },
                        |y| {
                            carved_q.push(y);
                            !overlay_suppresses
                                && (y & 1) == parity
                        },
                        |y| {
                            terrain_q.push(y);
                            "minecraft:dirt"
                        }),
                    Some(hit),
                    "terrain height {height}                      parity {parity}                      overlay {overlay_suppresses}");
                assert_eq!(overlay_q, *scanned,
                    "terrain height {height}                      parity {parity}                      overlay {overlay_suppresses}");
                assert_eq!(
                    carved_q,
                    if overlay_suppresses {
                        vec![hit]
                    } else {
                        scanned.clone()
                    },
                    "terrain height {height}                      parity {parity}                      overlay {overlay_suppresses}");
                assert_eq!(terrain_q, vec![hit],
                    "terrain height {height}                      parity {parity}                      overlay {overlay_suppresses}");
            }
            // Overlay-decided partition at the
            // same bound: explicit air on the
            // suppressed parity, a dirt entry on
            // the decided parity. The hit is the
            // same cell as the terrain shape, and
            // neither lower reader is queried
            // anywhere -- carved `true` and stone
            // terrain would both decide against
            // support if either were consulted.
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height,
                    |y| {
                        overlay_q.push(y);
                        Some(if (y & 1) == parity {
                            None
                        } else {
                            Some("dirt")
                        })
                    },
                    |y| {
                        carved_q.push(y);
                        true
                    },
                    |y| {
                        terrain_q.push(y);
                        "minecraft:stone"
                    }),
                Some(hit),
                "overlay height {height}                  parity {parity}");
            assert_eq!(overlay_q, *scanned,
                "overlay height {height}                  parity {parity}");
            assert!(carved_q.is_empty(),
                "overlay height {height}                  parity {parity}: {carved_q:?}");
            assert!(terrain_q.is_empty(),
                "overlay height {height}                  parity {parity}: {terrain_q:?}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_air_suppression_ceiling_floor_exhaustive(
) {
    // Exhaustive air-shape suppression at both scan
    // bounds. The bound pins above sample only
    // `Some(None)`, `Some("air")` and stone at a
    // bound, and the exhaustive air pin sits
    // mid-column without query logs: a bound-only
    // special case (ceiling/floor cell falling
    // through to carved/terrain, or one air
    // spelling -- cave/void, bare or prefixed --
    // read as support or as no entry there) would
    // pass both. Cross every explicit-air entry
    // shape with every dirt-family terrain name
    // and both carved states at the bound cell:
    // the entry alone decides that cell, neither
    // lower reader is queried there, and the scan
    // neither stops early nor queries out of bounds.
    let air_entries: [Option<&str>; 7] = [
        None,
        Some("air"),
        Some("minecraft:air"),
        Some("cave_air"),
        Some("minecraft:cave_air"),
        Some("void_air"),
        Some("minecraft:void_air"),
    ];
    let dirt_terrain = [
        "minecraft:dirt",
        "minecraft:grass_block",
        "minecraft:podzol",
        "minecraft:coarse_dirt",
    ];
    let floor = MIN_Y + 3;
    for entry in air_entries {
        for terrain in dirt_terrain {
            for carved_at_bound in [false, true] {
                // Ceiling, at / just over / absurdly
                // over the build limit: air at
                // `MAX_Y` suppresses carved/terrain
                // there (terrain dirt would support,
                // carved would suppress -- neither
                // may be asked), and the first
                // undecided cell below supports.
                for height in [MAX_Y, MAX_Y + 1, i32::MAX]
                {
                    let mut overlay_q = Vec::new();
                    let mut carved_q = Vec::new();
                    let mut terrain_q = Vec::new();
                    assert_eq!(
                        forest_rock_ground_y_overlay(
                            height,
                            |y| {
                                overlay_q.push(y);
                                (y == MAX_Y)
                                    .then_some(entry)
                            },
                            |y| {
                                carved_q.push(y);
                                carved_at_bound
                                    && y == MAX_Y
                            },
                            |y| {
                                terrain_q.push(y);
                                terrain
                            }),
                        Some(MAX_Y - 1),
                        "ceiling entry {entry:?}                          terrain {terrain}                          carved {carved_at_bound}                          height {height}");
                    assert_eq!(
                        overlay_q,
                        vec![MAX_Y, MAX_Y - 1],
                        "ceiling entry {entry:?}                          height {height}");
                    assert_eq!(
                        carved_q, vec![MAX_Y - 1],
                        "ceiling entry {entry:?}                          height {height}");
                    assert_eq!(
                        terrain_q, vec![MAX_Y - 1],
                        "ceiling entry {entry:?}                          height {height}");
                }
                // Floor as the sole scannable cell:
                // air there is the only query and
                // yields `None` -- terrain dirt
                // cannot rescue it, `MIN_Y + 2` is
                // never queried.
                let mut overlay_q = Vec::new();
                let mut carved_q = Vec::new();
                let mut terrain_q = Vec::new();
                assert_eq!(
                    forest_rock_ground_y_overlay(
                        floor,
                        |y| {
                            overlay_q.push(y);
                            Some(entry)
                        },
                        |y| {
                            carved_q.push(y);
                            carved_at_bound
                        },
                        |y| {
                            terrain_q.push(y);
                            terrain
                        }),
                    None,
                    "floor entry {entry:?}                      terrain {terrain}                      carved {carved_at_bound}");
                assert_eq!(overlay_q, vec![floor],
                           "floor entry {entry:?}");
                assert!(carved_q.is_empty(),
                        "floor entry {entry:?}:                          {carved_q:?}");
                assert!(terrain_q.is_empty(),
                        "floor entry {entry:?}:                          {terrain_q:?}");
                // Floor reached past one undecided
                // stone cell: that cell reaches all
                // three readers, the floor air entry
                // then suppresses both lower readers
                // and ends the scan `None`.
                let mut overlay_q = Vec::new();
                let mut carved_q = Vec::new();
                let mut terrain_q = Vec::new();
                assert_eq!(
                    forest_rock_ground_y_overlay(
                        floor + 1,
                        |y| {
                            overlay_q.push(y);
                            (y == floor).then_some(entry)
                        },
                        |y| {
                            carved_q.push(y);
                            carved_at_bound && y == floor
                        },
                        |y| {
                            terrain_q.push(y);
                            if y == floor {
                                terrain
                            } else {
                                "minecraft:stone"
                            }
                        }),
                    None,
                    "floor-reached entry {entry:?}                      terrain {terrain}                      carved {carved_at_bound}");
                assert_eq!(
                    overlay_q, vec![floor + 1, floor],
                    "floor-reached entry {entry:?}");
                assert_eq!(
                    carved_q, vec![floor + 1],
                    "floor-reached entry {entry:?}");
                assert_eq!(
                    terrain_q, vec![floor + 1],
                    "floor-reached entry {entry:?}");
            }
        }
        // Full range in this shape, at every ceiling
        // height shape: overlay queried exactly
        // `MAX_Y` down to the floor, neither lower
        // reader anywhere, `None` over dirt terrain.
        let full: Vec<i32> = (floor..=MAX_Y).rev().collect();
        for height in [MAX_Y, MAX_Y + 1, i32::MAX] {
            let mut overlay_q = Vec::new();
            let mut carved_q = Vec::new();
            let mut terrain_q = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height,
                    |y| {
                        overlay_q.push(y);
                        Some(entry)
                    },
                    |y| {
                        carved_q.push(y);
                        false
                    },
                    |y| {
                        terrain_q.push(y);
                        "minecraft:dirt"
                    }),
                None,
                "full entry {entry:?} height {height}");
            assert_eq!(overlay_q, full,
                       "full entry {entry:?}                         height {height}");
            assert!(carved_q.is_empty(),
                    "full entry {entry:?}: {carved_q:?}");
            assert!(terrain_q.is_empty(),
                    "full entry {entry:?}: {terrain_q:?}");
        }
        // Both bounds in one scan: air at the
        // ceiling and the floor with terrain dirt
        // between hits one below the ceiling and
        // never queries the floor; air at every
        // cell above a dirt floor entry suppresses
        // both lower readers over the whole range
        // and still lands on the floor support.
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                i32::MAX,
                |y| {
                    overlay_q.push(y);
                    (y == MAX_Y || y == floor)
                        .then_some(entry)
                },
                |y| {
                    carved_q.push(y);
                    y == MAX_Y || y == floor
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:dirt"
                }),
            Some(MAX_Y - 1), "both entry {entry:?}");
        assert_eq!(overlay_q, vec![MAX_Y, MAX_Y - 1],
                   "both entry {entry:?}");
        assert_eq!(carved_q, vec![MAX_Y - 1],
                   "both entry {entry:?}");
        assert_eq!(terrain_q, vec![MAX_Y - 1],
                   "both entry {entry:?}");
        let mut overlay_q = Vec::new();
        let mut carved_q = Vec::new();
        let mut terrain_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                i32::MAX,
                |y| {
                    overlay_q.push(y);
                    if y == floor {
                        Some(Some("dirt"))
                    } else {
                        Some(entry)
                    }
                },
                |y| {
                    carved_q.push(y);
                    true
                },
                |y| {
                    terrain_q.push(y);
                    "minecraft:stone"
                }),
            Some(floor), "above-floor entry {entry:?}");
        assert_eq!(overlay_q, full,
                   "above-floor entry {entry:?}");
        assert!(carved_q.is_empty(),
                "above-floor entry {entry:?}:                  {carved_q:?}");
        assert!(terrain_q.is_empty(),
                "above-floor entry {entry:?}:                  {terrain_q:?}");
        // Suppression does not abort the scan at
        // either bound, and a bound air cell past
        // a hit is never pre-queried: air ceiling
        // over a dirt entry below hits there with
        // no lower reader anywhere; a dirt entry
        // one above an air floor hits without
        // querying the floor at all.
        let mut overlay_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    overlay_q.push(y);
                    if y == MAX_Y {
                        Some(entry)
                    } else {
                        Some(Some("dirt"))
                    }
                },
                |_| panic!("carved under overlay entry"),
                |_| panic!("terrain under overlay entry")),
            Some(MAX_Y - 1),
            "ceiling-above-hit entry {entry:?}");
        assert_eq!(overlay_q, vec![MAX_Y, MAX_Y - 1],
                   "ceiling-above-hit entry {entry:?}");
        let mut overlay_q = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                floor + 1,
                |y| {
                    overlay_q.push(y);
                    if y == floor {
                        Some(entry)
                    } else {
                        Some(Some("dirt"))
                    }
                },
                |_| panic!("carved under overlay entry"),
                |_| panic!("terrain under overlay entry")),
            Some(floor + 1),
            "floor-below-hit entry {entry:?}");
        assert_eq!(overlay_q, vec![floor + 1],
                   "floor-below-hit entry {entry:?}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn ground_y_overlay_air_suppression_query_interleaving() {
    // Shared-log sequence pin: the bound pins above
    // log each reader separately, so they cannot see
    // cross-reader order -- e.g. carved for the cell
    // below an air ceiling queried before that
    // cell's overlay entry, or the floor entry
    // pre-queried before the cell above it is
    // decided. One log for all three readers pins
    // the exact interleaving where explicit-air
    // suppression meets both scan bounds, for every
    // air entry shape: overlay first at each cell,
    // carved/terrain only where no entry decides,
    // strictly descending, nothing out of bounds and
    // nothing past the deciding cell.
    let air_entries: [Option<&str>; 7] = [
        None,
        Some("air"),
        Some("minecraft:air"),
        Some("cave_air"),
        Some("minecraft:cave_air"),
        Some("void_air"),
        Some("minecraft:void_air"),
    ];
    let floor = MIN_Y + 3;
    for entry in air_entries {
        // Ceiling: air at `MAX_Y` under an absurd
        // height suppresses both lower readers
        // there; the undecided cell below is then
        // read overlay, carved, terrain in that
        // order and supports -- no reader touches
        // `MAX_Y - 2` or anything above `MAX_Y`.
        let log = std::cell::RefCell::new(Vec::new());
        assert_eq!(
            forest_rock_ground_y_overlay(
                i32::MAX,
                |y| {
                    log.borrow_mut().push(("overlay", y));
                    match y {
                        y if y == MAX_Y => Some(entry),
                        y if y == MAX_Y - 1 => None,
                        y => panic!("overlay past hit {y}"),
                    }
                },
                |y| {
                    log.borrow_mut().push(("carved", y));
                    assert_eq!(y, MAX_Y - 1);
                    false
                },
                |y| {
                    log.borrow_mut().push(("terrain", y));
                    assert_eq!(y, MAX_Y - 1);
                    "minecraft:dirt"
                }),
            Some(MAX_Y - 1), "ceiling entry {entry:?}");
        assert_eq!(
            *log.borrow(),
            vec![
                ("overlay", MAX_Y),
                ("overlay", MAX_Y - 1),
                ("carved", MAX_Y - 1),
                ("terrain", MAX_Y - 1),
            ],
            "ceiling entry {entry:?}");
        // Floor: the stone cell above the floor is
        // read overlay, carved, terrain in that
        // order; only then is the floor air entry
        // queried, suppressing both lower readers
        // there and ending the scan `None` --
        // `MIN_Y + 2` is never reached.
        let log = std::cell::RefCell::new(Vec::new());
        assert_eq!(
            forest_rock_ground_y_overlay(
                floor + 1,
                |y| {
                    log.borrow_mut().push(("overlay", y));
                    match y {
                        y if y == floor + 1 => None,
                        y if y == floor => Some(entry),
                        y => panic!("overlay out of scan {y}"),
                    }
                },
                |y| {
                    log.borrow_mut().push(("carved", y));
                    assert_eq!(y, floor + 1);
                    false
                },
                |y| {
                    log.borrow_mut().push(("terrain", y));
                    assert_eq!(y, floor + 1);
                    "minecraft:stone"
                }),
            None, "floor entry {entry:?}");
        assert_eq!(
            *log.borrow(),
            vec![
                ("overlay", floor + 1),
                ("carved", floor + 1),
                ("terrain", floor + 1),
                ("overlay", floor),
            ],
            "floor entry {entry:?}");
        // Both bounds in one full scan: air at the
        // ceiling and at the floor, every cell
        // between undecided stone. The log is
        // exactly overlay at `MAX_Y`, then
        // overlay/carved/terrain per descending
        // cell, then overlay alone at the floor:
        // neither bound entry is pre-queried, no
        // cell is read twice or skipped, and dirt
        // terrain under the bound air cannot rescue
        // either end.
        let log = std::cell::RefCell::new(Vec::new());
        assert_eq!(
            forest_rock_ground_y_overlay(
                MAX_Y + 1,
                |y| {
                    log.borrow_mut().push(("overlay", y));
                    (y == MAX_Y || y == floor)
                        .then_some(entry)
                },
                |y| {
                    log.borrow_mut().push(("carved", y));
                    false
                },
                |y| {
                    log.borrow_mut().push(("terrain", y));
                    "minecraft:stone"
                }),
            None, "both entry {entry:?}");
        let mut expected = vec![("overlay", MAX_Y)];
        for y in (floor + 1..MAX_Y).rev() {
            expected.push(("overlay", y));
            expected.push(("carved", y));
            expected.push(("terrain", y));
        }
        expected.push(("overlay", floor));
        assert_eq!(*log.borrow(), expected,
                   "both entry {entry:?}");
    }
    // Carved sandwich at each bound, shared log:
    // the ceiling case above goes air -> terrain
    // hit directly (absurd height only) and the
    // floor case stone -> air, so neither
    // interleaves a carved cell -- which itself
    // suppresses the terrain reader -- adjacent
    // to bound air. A reader order that pre-read
    // carved/terrain for the cell below an air
    // ceiling, or queried terrain at a carved
    // cell before reaching floor air, would pass
    // the separate-log bound pins. Pin the exact
    // sequence at every ceiling height shape and
    // mirrored at the floor, for every air shape.
    for entry in air_entries {
        for height in [MAX_Y, MAX_Y + 1, i32::MAX] {
            let log =
                std::cell::RefCell::new(Vec::new());
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height,
                    |y| {
                        log.borrow_mut()
                            .push(("overlay", y));
                        match y {
                            y if y == MAX_Y =>
                                Some(entry),
                            y if y == MAX_Y - 1
                                || y == MAX_Y - 2 =>
                                None,
                            y => panic!(
                                "overlay past hit {y}"),
                        }
                    },
                    |y| {
                        log.borrow_mut()
                            .push(("carved", y));
                        y == MAX_Y - 1
                    },
                    |y| {
                        log.borrow_mut()
                            .push(("terrain", y));
                        assert_eq!(y, MAX_Y - 2);
                        "minecraft:dirt"
                    }),
                Some(MAX_Y - 2),
                "ceiling carved entry {entry:?} \
                 height {height}");
            assert_eq!(
                *log.borrow(),
                vec![
                    ("overlay", MAX_Y),
                    ("overlay", MAX_Y - 1),
                    ("carved", MAX_Y - 1),
                    ("overlay", MAX_Y - 2),
                    ("carved", MAX_Y - 2),
                    ("terrain", MAX_Y - 2),
                ],
                "ceiling carved entry {entry:?} \
                 height {height}");
        }
        // Floor mirror: terrain stone, then a
        // carved cell (terrain suppressed there),
        // then floor air alone ending `None`.
        let log = std::cell::RefCell::new(Vec::new());
        assert_eq!(
            forest_rock_ground_y_overlay(
                floor + 2,
                |y| {
                    log.borrow_mut()
                        .push(("overlay", y));
                    match y {
                        y if y == floor => Some(entry),
                        y if y == floor + 1
                            || y == floor + 2 => None,
                        y => panic!(
                            "overlay out of scan {y}"),
                    }
                },
                |y| {
                    log.borrow_mut()
                        .push(("carved", y));
                    y == floor + 1
                },
                |y| {
                    log.borrow_mut()
                        .push(("terrain", y));
                    assert_eq!(y, floor + 2);
                    "minecraft:stone"
                }),
            None, "floor carved entry {entry:?}");
        assert_eq!(
            *log.borrow(),
            vec![
                ("overlay", floor + 2),
                ("carved", floor + 2),
                ("terrain", floor + 2),
                ("overlay", floor + 1),
                ("carved", floor + 1),
                ("overlay", floor),
            ],
            "floor carved entry {entry:?}");
        // Sole floor cell and below-floor heights
        // in the shared log: at `floor` the air
        // entry is the only query of any reader;
        // below it no reader is queried at all --
        // the bound is not crossed downward to
        // find the air entry or terrain dirt.
        for height in
            [floor, floor - 1, MIN_Y, i32::MIN]
        {
            let log =
                std::cell::RefCell::new(Vec::new());
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height,
                    |y| {
                        log.borrow_mut()
                            .push(("overlay", y));
                        assert_eq!(y, floor);
                        Some(entry)
                    },
                    |y| panic!(
                        "carved under air {y}"),
                    |y| panic!(
                        "terrain under air {y}")),
                None,
                "sole floor entry {entry:?} \
                 height {height}");
            assert_eq!(
                *log.borrow(),
                if height == floor {
                    vec![("overlay", floor)]
                } else {
                    Vec::new()
                },
                "sole floor entry {entry:?} \
                 height {height}");
        }
    }
    // Distinct air shapes at the two bounds in
    // one scan: the both-bounds case above uses
    // the same entry at ceiling and floor, so a
    // shape-pair special case (one spelling
    // suppressing only when the other bound
    // carries the same spelling) would pass.
    // Cross every ceiling shape with every floor
    // shape over the full range: exact shared
    // log, `None` over stone between.
    for ceiling_entry in air_entries {
        for floor_entry in air_entries {
            let log =
                std::cell::RefCell::new(Vec::new());
            assert_eq!(
                forest_rock_ground_y_overlay(
                    MAX_Y + 1,
                    |y| {
                        log.borrow_mut()
                            .push(("overlay", y));
                        if y == MAX_Y {
                            Some(ceiling_entry)
                        } else if y == floor {
                            Some(floor_entry)
                        } else {
                            None
                        }
                    },
                    |y| {
                        log.borrow_mut()
                            .push(("carved", y));
                        false
                    },
                    |y| {
                        log.borrow_mut()
                            .push(("terrain", y));
                        "minecraft:stone"
                    }),
                None,
                "pair ceiling {ceiling_entry:?} \
                 floor {floor_entry:?}");
            let mut expected =
                vec![("overlay", MAX_Y)];
            for y in (floor + 1..MAX_Y).rev() {
                expected.push(("overlay", y));
                expected.push(("carved", y));
                expected.push(("terrain", y));
            }
            expected.push(("overlay", floor));
            assert_eq!(
                *log.borrow(), expected,
                "pair ceiling {ceiling_entry:?} \
                 floor {floor_entry:?}");
        }
    }
    // Carved sandwich at BOTH bounds in one scan:
    // the pins above sandwich a carved cell against
    // bound air at the ceiling alone (then a hit)
    // and at the floor alone, and cross distinct
    // bound-air shapes only with nothing carved.
    // None of them can see a scan that pre-queries
    // the floor carved/air cells while still near
    // the ceiling, reads terrain at a carved cell
    // next to either bound, or lets one bound's
    // air shape change suppression at the other.
    // Cross every ceiling air shape with every
    // floor air shape at every ceiling height
    // shape, carved cells immediately inside both
    // bounds over dirt terrain (support if the
    // carve were ignored), stone between: `None`,
    // and the shared log is exactly overlay at
    // `MAX_Y`, overlay/carved at `MAX_Y - 1`,
    // overlay/carved/terrain per descending middle
    // cell, overlay/carved at `floor + 1`, then
    // overlay alone at the floor -- no terrain at
    // any bound or carved cell, no reader above
    // `MAX_Y` or below the floor, nothing read
    // twice, skipped, or out of order.
    for ceiling_entry in air_entries {
        for floor_entry in air_entries {
            for height in
                [MAX_Y, MAX_Y + 1, i32::MAX]
            {
                let log = std::cell::RefCell::new(
                    Vec::new());
                assert_eq!(
                    forest_rock_ground_y_overlay(
                        height,
                        |y| {
                            log.borrow_mut()
                                .push(("overlay", y));
                            if y == MAX_Y {
                                Some(ceiling_entry)
                            } else if y == floor {
                                Some(floor_entry)
                            } else {
                                None
                            }
                        },
                        |y| {
                            log.borrow_mut()
                                .push(("carved", y));
                            y == MAX_Y - 1
                                || y == floor + 1
                        },
                        |y| {
                            log.borrow_mut()
                                .push(("terrain", y));
                            if y == MAX_Y - 1
                                || y == floor + 1
                            {
                                "minecraft:dirt"
                            } else {
                                "minecraft:stone"
                            }
                        }),
                    None,
                    "sandwich ceiling \
                     {ceiling_entry:?} floor \
                     {floor_entry:?} height \
                     {height}");
                let mut expected = vec![
                    ("overlay", MAX_Y),
                    ("overlay", MAX_Y - 1),
                    ("carved", MAX_Y - 1),
                ];
                for y in
                    (floor + 2..MAX_Y - 1).rev()
                {
                    expected.push(("overlay", y));
                    expected.push(("carved", y));
                    expected.push(("terrain", y));
                }
                expected.push(("overlay", floor + 1));
                expected.push(("carved", floor + 1));
                expected.push(("overlay", floor));
                assert_eq!(
                    *log.borrow(), expected,
                    "sandwich ceiling \
                     {ceiling_entry:?} floor \
                     {floor_entry:?} height \
                     {height}");
            }
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_at_horizon_limits_scan_bounds_mossy() {
    // Buried-centre limit pin, both ends of the
    // Horizon descent range: support under a solid
    // stone cap at the lowest usable ground
    // (`MIN_Y + 3`, origin `MIN_Y + 4` clearing
    // Horizon's `origin > MIN_Y + 3` floor) and
    // near the ceiling (`MAX_Y - 5` under a cap
    // reaching `MAX_Y`) centres exactly as exposed
    // support at the same ground -- same cells,
    // same stream, extent `ground - 2..=ground + 2`
    // (centre `ground + 1`, drift -2..=0, reach
    // one), wholly below the cap surface. The scan
    // queries exactly `ground..=height` descending
    // and stops at the support. One cell lower at
    // the floor (`MIN_Y + 2` buried) is past the
    // Horizon limit: the scan stops at `MIN_Y + 3`
    // without querying it, returns `None`, and the
    // composed attempt stamps nothing, draws no
    // cell RNG. Every cell stamped across these
    // buried-limit cases is mossy: ratio 100:0,
    // no plain cobblestone, no other state.
    let (mut mossy, mut plain, mut other) =
        (0usize, 0usize, 0usize);
    for (height, ground) in
        [(MIN_Y + 8, MIN_Y + 3), (MAX_Y, MAX_Y - 5)]
    {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, |y| {
                queried.push(y);
                if y == ground { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            Some(ground), "{height} {ground}");
        assert_eq!(queried,
            (ground..=height).rev().collect::<Vec<_>>(),
            "{height} {ground}");
        for seed in [5i64, 12_345, -987_654] {
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_cells_at_earlier(
                10, height, 10, Some(ground), &mut rng, &|_, _, _| None)
                .expect("buried-limit placement succeeds");
            let mut exposed_rng = LegacyRandom::new(seed);
            assert_eq!(cells, forest_rock_cells_at_earlier(
                10, ground, 10, Some(ground),
                &mut exposed_rng, &|_, _, _| None)
                .expect("exposed placement succeeds"),
                "{height} {ground} {seed}");
            assert_eq!(rng.next_long(),
                       exposed_rng.next_long(),
                       "{height} {ground} {seed}");
            assert!(!cells.is_empty(),
                    "{height} {ground} {seed}");
            assert!(cells.iter().all(|c|
                (ground - 2..=ground + 2).contains(&c.1)
                    && c.1 < height - 2),
                "{height} {ground} {seed}: {cells:?}");
            for _cell in &cells {
                match FOREST_ROCK_BLOCK {
                    "minecraft:mossy_cobblestone" =>
                        mossy += 1,
                    "minecraft:cobblestone" => plain += 1,
                    _ => other += 1,
                }
            }
        }
    }
    // Past the floor limit, buried: never queried,
    // no support, no stamp, no cell RNG.
    let mut queried = Vec::new();
    let ground = forest_rock_ground_y_overlay(
        MIN_Y + 8, |_| None, |_| false, |y| {
        queried.push(y);
        if y == MIN_Y + 2 { "minecraft:dirt" }
        else { "minecraft:stone" }
    });
    assert_eq!(ground, None);
    assert_eq!(queried,
        (MIN_Y + 3..=MIN_Y + 8).rev().collect::<Vec<_>>());
    let mut rng = LegacyRandom::new(5);
    assert!(forest_rock_cells_at_earlier(
        10, MIN_Y + 8, 10, ground, &mut rng, &|_, _, _| None)
        .expect("below-limit attempt succeeds")
        .is_empty());
    assert_eq!(rng.next_long(),
               LegacyRandom::new(5).next_long());
    // Mossy ratio over every buried-limit stamp.
    assert!(mossy > 0);
    assert_eq!((plain, other), (0, 0));
    assert_eq!(mossy * 100 / (mossy + plain + other),
               100);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_mossy_ratio_multi_seed_all_mossy() {
    // Multi-seed buried-centre mossy ratio pin.
    // The buried-limit pin above tallies only
    // three seeds at the two Horizon extremes,
    // and the stamp-ratio sweep in the chunk
    // tests is exposed support, so neither
    // covers an ordinary centre inside a solid
    // cap across the seed space: a buried-only
    // plain-cobblestone mix (or a visibility
    // gate quietly shrinking buried stamps)
    // could pass both. Sweep one-cell and
    // thick caps at varied ground depths:
    // the scan must resolve the buried dirt,
    // every seed must stamp exactly the exposed
    // cells/stream at the same ground, and the
    // caller-visible stamp name tallied per
    // cell must be 100:0 mossy:plain per
    // boulder and in aggregate -- vanilla
    // `forest_rock` is single-state
    // mossy_cobblestone however deep its
    // centre sits under the cap.
    let (mut mossy, mut plain, mut other) =
        (0usize, 0usize, 0usize);
    let mut placements = 0usize;
    for (height, ground) in
        [(70, 69), (74, 69), (64, 58), (80, 71)]
    {
        // Stone cap over dirt: support is buried,
        // centre `ground + 1` inside the cap.
        assert_eq!(
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, |y| {
                if y == ground { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            Some(ground), "{height} {ground}");
        for seed in (0..120i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_cells_at_earlier(
                10, height, 10, Some(ground), &mut rng, &|_, _, _| None)
                .expect("buried placement succeeds");
            let mut exposed_rng =
                LegacyRandom::new(seed);
            assert_eq!(cells, forest_rock_cells_at_earlier(
                10, ground, 10, Some(ground),
                &mut exposed_rng, &|_, _, _| None)
                .expect("exposed placement succeeds"),
                "{height} {ground} {seed}");
            assert_eq!(rng.next_long(),
                       exposed_rng.next_long(),
                       "{height} {ground} {seed}");
            assert!(!cells.is_empty(),
                    "{height} {ground} {seed}");
            assert!(cells.iter().all(|c|
                (ground - 2..=ground + 2)
                    .contains(&c.1)),
                "{height} {ground} {seed}: {cells:?}");
            if height - ground >= 5 {
                // Thick cap: whole blob buried
                // below the surface top.
                assert!(cells.iter()
                    .all(|c| c.1 < height - 2),
                    "{height} {ground} {seed}: {cells:?}");
            }
            let (mut m, mut pl, mut o) =
                (0usize, 0usize, 0usize);
            for _cell in &cells {
                match FOREST_ROCK_BLOCK {
                    "minecraft:mossy_cobblestone" =>
                        m += 1,
                    "minecraft:cobblestone" =>
                        pl += 1,
                    _ => o += 1,
                }
            }
            // Per-boulder ratio exactly 100:0.
            assert_eq!((m, pl, o),
                       (cells.len(), 0, 0),
                       "{height} {ground} {seed}");
            mossy += m;
            plain += pl;
            other += o;
            placements += 1;
        }
    }
    // Non-vacuous: 480 buried placements,
    // well over a thousand stamped cells.
    assert_eq!(placements, 480);
    assert!(mossy > 1_200, "{mossy}");
    assert_eq!((plain, other), (0, 0));
    assert_eq!(mossy * 100 / (mossy + plain + other),
               100);
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_overlay_cap_no_visibility_gate_limits() {
    // Buried-centre pin, overlay half: the terrain
    // pins above bury dirt under a stone terrain
    // cap, but production support usually arrives
    // as an earlier step-9 overlay entry, where a
    // support-visibility gate could hide instead
    // (require air/replaceable above the entry, or
    // treat a solid overlay cap as no support).
    // Horizon has no such gate: descent tests only
    // `can_place_on` below the moving origin. So a
    // dirt-family overlay entry under solid overlay
    // entries centres exactly as exposed support --
    // ordinary depth, lowest usable ground
    // (`MIN_Y + 3`) and one below the ceiling
    // (centre `MAX_Y`, inside the cap) alike --
    // same cells, same stream, scan stopping at
    // the entry without consulting carved/terrain.
    // One cell past the floor limit the buried
    // entry is never queried and places nothing.
    for (height, ground, support, cap) in [
        (70, 69, "podzol", "spruce_log"),
        (MIN_Y + 8, MIN_Y + 3, "dirt", "stone"),
        (MAX_Y, MAX_Y - 1, "grass_block", "stone"),
    ] {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height,
                |y| {
                    queried.push(y);
                    Some(Some(
                        if y == ground { support }
                        else { cap }))
                },
                |_| panic!("carved under overlay entry"),
                |_| panic!("terrain under overlay entry")),
            Some(ground), "{height} {ground}");
        assert_eq!(queried,
            (ground..=height).rev().collect::<Vec<_>>(),
            "{height} {ground}");
        for seed in [5i64, 12_345, -987_654] {
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_cells_at_earlier(
                10, height, 10, Some(ground), &mut rng, &|_, _, _| None)
                .expect("buried overlay placement");
            let mut exposed_rng = LegacyRandom::new(seed);
            assert_eq!(cells, forest_rock_cells_at_earlier(
                10, ground, 10, Some(ground),
                &mut exposed_rng, &|_, _, _| None)
                .expect("exposed placement succeeds"),
                "{height} {ground} {seed}");
            assert_eq!(rng.next_long(),
                       exposed_rng.next_long(),
                       "{height} {ground} {seed}");
            assert!(!cells.is_empty(),
                    "{height} {ground} {seed}");
            assert!(cells.iter().all(|c|
                (ground - 2..=ground + 2).contains(&c.1)),
                "{height} {ground} {seed}: {cells:?}");
        }
    }
    // Cap material is irrelevant on the terrain
    // branch too: descent passes any non-support
    // solid (log, leaves, snow block, bedrock),
    // not only stone -- a gate keyed to one cap
    // spelling would diverge from Horizon.
    for cap in ["minecraft:spruce_log",
                "minecraft:spruce_leaves",
                "minecraft:snow_block",
                "minecraft:bedrock"] {
        assert_eq!(
            forest_rock_ground_y_overlay(
                74, |_| None, |_| false, |y| {
                if y == 69 { "minecraft:dirt" }
                else { cap }
            }),
            Some(69), "{cap}");
    }
    // Past the floor limit, overlay-buried: the
    // entry at `MIN_Y + 2` is never queried.
    let mut queried = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MIN_Y + 8,
            |y| {
                queried.push(y);
                Some(Some(
                    if y == MIN_Y + 2 { "dirt" }
                    else { "stone" }))
            },
            |_| panic!("carved under overlay entry"),
            |_| panic!("terrain under overlay entry")),
        None);
    assert_eq!(queried,
        (MIN_Y + 3..=MIN_Y + 8).rev().collect::<Vec<_>>());
    // Earlier-cap guard is not a visibility gate:
    // a non-replaceable earlier cap above buried
    // support only drops the stamp cells inside
    // it (Horizon `can_replace`); support still
    // centres, cell RNG is still spent, and the
    // surviving cells are exactly the exposed
    // cells at/below the support, in order.
    for seed in [5i64, 12_345, -987_654] {
        let mut exposed_rng = LegacyRandom::new(seed);
        let exposed = forest_rock_cells_at_earlier(
            10, 69, 10, Some(69), &mut exposed_rng, &|_, _, _| None)
            .expect("exposed placement succeeds");
        let mut rng = LegacyRandom::new(seed);
        let guarded = forest_rock_cells_at_earlier(
            10, 74, 10, Some(69), &mut rng,
            &|_, y, _| (y > 69).then_some("stone"))
            .expect("buried guarded placement");
        assert_eq!(guarded,
            exposed.iter().copied()
                .filter(|c| c.1 <= 69)
                .collect::<Vec<_>>(),
            "{seed}");
        assert_eq!(rng.next_long(),
                   exposed_rng.next_long(), "{seed}");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_ceiling_terrain_cap_clamped_height() {
    // Buried-centre pin, terrain ceiling: the
    // overlay pin above centres buried support
    // one below the ceiling, and the terrain
    // limit pin stops five below it, so the
    // exact-ceiling terrain case is unpinned --
    // ground `MAX_Y - 1` under a stone cap at
    // `MAX_Y`, centre `MAX_Y` inside the cap
    // itself. Horizon descent has no visibility
    // gate there either: the scan resolves the
    // buried dirt, and an over-ceiling height
    // (direct caller) clamps the scan top to
    // `MAX_Y` instead of querying above the
    // world or refusing the buried support.
    // Cells and stream match exposed support at
    // the same ground; extent stays
    // `ground - 2..=ground + 2`, so only the
    // top reach crosses `MAX_Y` for the
    // caller's clip, exactly as exposed.
    let ground = MAX_Y - 1;
    for height in [MAX_Y, MAX_Y + 1, i32::MAX] {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, |y| {
                queried.push(y);
                if y == ground { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            Some(ground), "height {height}");
        assert_eq!(queried, vec![MAX_Y, ground],
                   "height {height}");
        for seed in [5i64, 12_345, -987_654] {
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_cells_at_earlier(
                10, height, 10, Some(ground),
                &mut rng, &|_, _, _| None)
                .expect("buried ceiling placement");
            let mut exposed_rng =
                LegacyRandom::new(seed);
            assert_eq!(cells,
                forest_rock_cells_at_earlier(
                    10, ground, 10, Some(ground),
                    &mut exposed_rng,
                    &|_, _, _| None)
                    .expect("exposed placement"),
                "height {height} seed {seed}");
            assert_eq!(rng.next_long(),
                       exposed_rng.next_long(),
                       "height {height} seed {seed}");
            assert!(!cells.is_empty(),
                    "height {height} seed {seed}");
            assert!(cells.iter().all(|c|
                (ground - 2..=ground + 2)
                    .contains(&c.1)),
                "height {height} seed {seed}: {cells:?}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_ceiling_overlay_cap_clamped_height() {
    // Buried-centre pin, overlay ceiling with a
    // clamped height: the terrain pin above
    // clamps an over-ceiling height over a
    // terrain cap, and the overlay pin centres
    // buried support one below the ceiling only
    // at height exactly `MAX_Y`, so the overlay
    // half of the clamped case is unpinned -- a
    // dirt-family overlay entry at `MAX_Y - 1`
    // under a solid overlay cap at `MAX_Y`
    // (centre `MAX_Y`, inside the cap) reached
    // from an over-ceiling height. The scan top
    // must clamp to `MAX_Y`: exactly the cap
    // then the entry are queried, nothing above
    // the world, and the entry wins outright
    // (carved/terrain never consulted). Cells
    // and stream match exposed support at the
    // same ground; extent stays
    // `ground - 2..=ground + 2`, only the top
    // reach crossing `MAX_Y` for caller clip.
    let ground = MAX_Y - 1;
    for height in [MAX_Y, MAX_Y + 1, i32::MAX] {
        let mut queried = Vec::new();
        assert_eq!(
            forest_rock_ground_y_overlay(
                height,
                |y| {
                    queried.push(y);
                    Some(Some(
                        if y == ground { "grass_block" }
                        else { "stone" }))
                },
                |_| panic!("carved under overlay entry"),
                |_| panic!("terrain under overlay entry")),
            Some(ground), "height {height}");
        assert_eq!(queried, vec![MAX_Y, ground],
                   "height {height}");
        for seed in [5i64, 12_345, -987_654] {
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_cells_at_earlier(
                10, height, 10, Some(ground),
                &mut rng, &|_, _, _| None)
                .expect("buried overlay ceiling placement");
            let mut exposed_rng =
                LegacyRandom::new(seed);
            assert_eq!(cells,
                forest_rock_cells_at_earlier(
                    10, ground, 10, Some(ground),
                    &mut exposed_rng,
                    &|_, _, _| None)
                    .expect("exposed placement"),
                "height {height} seed {seed}");
            assert_eq!(rng.next_long(),
                       exposed_rng.next_long(),
                       "height {height} seed {seed}");
            assert!(!cells.is_empty(),
                    "height {height} seed {seed}");
            assert!(cells.iter().all(|c|
                (ground - 2..=ground + 2)
                    .contains(&c.1)),
                "height {height} seed {seed}: {cells:?}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_ceiling_overlay_cap_clamped_height_guarded() {
    // Guarded half of the clamped overlay pin
    // above: it reaches buried support under an
    // overlay cap from an over-ceiling height,
    // but stamps with no earlier overlay, so a
    // clamp that also dropped the earlier-cap
    // guard (or a guard that refused the buried
    // support outright at the ceiling) would
    // pass. Here the cap cell itself is the
    // non-replaceable earlier stamp: support
    // still centres at `MAX_Y` inside it, cell
    // RNG is still spent, and exactly the
    // exposed cells at/below the support
    // survive, in order -- for every dirt-family
    // overlay spelling and every over-ceiling
    // height. A three-cell cap over support at
    // `MAX_Y - 3` pins the same clamp/guard
    // pair when the scan must walk the whole
    // cap from `i32::MAX` without querying
    // above `MAX_Y`.
    for (ground, heights) in [
        (MAX_Y - 1, [MAX_Y + 1, MAX_Y + 2, i32::MAX]),
        (MAX_Y - 3, [i32::MAX, i32::MAX, i32::MAX]),
    ] {
        for support in
            ["dirt", "grass_block", "podzol", "coarse_dirt"]
        {
            for height in heights {
                let mut queried = Vec::new();
                assert_eq!(
                    forest_rock_ground_y_overlay(
                        height,
                        |y| {
                            queried.push(y);
                            Some(Some(
                                if y == ground { support }
                                else { "stone" }))
                        },
                        |_| panic!(
                            "carved under overlay entry"),
                        |_| panic!(
                            "terrain under overlay entry")),
                    Some(ground),
                    "ground {ground} {support} height {height}");
                assert_eq!(queried,
                    (ground..=MAX_Y).rev()
                        .collect::<Vec<_>>(),
                    "ground {ground} {support} height {height}");
                for seed in [5i64, 12_345, -987_654] {
                    let mut exposed_rng =
                        LegacyRandom::new(seed);
                    let exposed =
                        forest_rock_cells_at_earlier(
                            10, ground, 10, Some(ground),
                            &mut exposed_rng,
                            &|_, _, _| None)
                            .expect("exposed placement");
                    let mut rng = LegacyRandom::new(seed);
                    let guarded =
                        forest_rock_cells_at_earlier(
                            10, height, 10, Some(ground),
                            &mut rng,
                            &|_, y, _| (y > ground)
                                .then_some("stone"))
                            .expect(
                                "buried guarded placement");
                    assert_eq!(guarded,
                        exposed.iter().copied()
                            .filter(|c| c.1 <= ground)
                            .collect::<Vec<_>>(),
                        "ground {ground} {support} \
                         height {height} seed {seed}");
                    assert_eq!(rng.next_long(),
                               exposed_rng.next_long(),
                        "ground {ground} {support} \
                         height {height} seed {seed}");
                    // Guard bites (centre cell is in
                    // the cap) but never empties.
                    assert!(!guarded.is_empty()
                            && guarded.len() < exposed.len(),
                        "ground {ground} {support} \
                         height {height} seed {seed}");
                    assert!(guarded.iter().all(|c|
                        (ground - 2..=ground)
                            .contains(&c.1)),
                        "ground {ground} {support} \
                         height {height} seed {seed}: \
                         {guarded:?}");
                }
            }
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn buried_centre_maximal_depth_full_column_cap_limit() {
    // Buried-centre limit pin, maximal depth: the
    // buried pins above bury support under caps of
    // at most a few cells (floor ground reached
    // from `MIN_Y + 8`, ceiling ground a few cells
    // below `MAX_Y`, ordinary caps likewise), so a
    // descent-depth bound -- scan or Horizon walk
    // giving up after some fixed number of solid
    // cells -- would pass every one of them while
    // refusing the deepest support Horizon accepts.
    // Horizon descent has no depth limit inside the
    // world: dirt at the lowest usable ground
    // (`MIN_Y + 3`) under a solid cap spanning the
    // whole remaining column to `MAX_Y` is support,
    // the scan queries every cell `MAX_Y` down to
    // the ground exactly once in order, and the
    // blob centres at `MIN_Y + 4`, wholly buried,
    // with cells and stream identical to exposed
    // support at the same ground. The overlay half
    // reaches the same ground from an over-ceiling
    // height (clamped scan top, entry wins outright
    // at every cap cell), the earlier-cap guard at
    // maximal depth still only drops stamp cells
    // inside the cap, and one cell past the floor
    // limit under the same full-column cap is never
    // queried: no support, no stamp, no cell RNG.
    let ground = MIN_Y + 3;
    let full_scan: Vec<i32> =
        (ground..=MAX_Y).rev().collect();
    assert_eq!(full_scan.len(),
               (MAX_Y - ground + 1) as usize);
    let mut queried = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            MAX_Y, |_| None, |_| false, |y| {
            queried.push(y);
            if y == ground { "minecraft:dirt" }
            else { "minecraft:stone" }
        }),
        Some(ground));
    assert_eq!(queried, full_scan);
    let mut queried = Vec::new();
    assert_eq!(
        forest_rock_ground_y_overlay(
            i32::MAX,
            |y| {
                queried.push(y);
                Some(Some(
                    if y == ground { "dirt" }
                    else { "stone" }))
            },
            |_| panic!("carved under overlay entry"),
            |_| panic!("terrain under overlay entry")),
        Some(ground));
    assert_eq!(queried, full_scan);
    for seed in [5i64, 12_345, -987_654] {
        let mut exposed_rng = LegacyRandom::new(seed);
        let exposed = forest_rock_cells_at_earlier(
            10, ground, 10, Some(ground),
            &mut exposed_rng, &|_, _, _| None)
            .expect("exposed placement succeeds");
        let mut rng = LegacyRandom::new(seed);
        let cells = forest_rock_cells_at_earlier(
            10, MAX_Y, 10, Some(ground),
            &mut rng, &|_, _, _| None)
            .expect("maximally buried placement");
        assert_eq!(cells, exposed, "{seed}");
        assert_eq!(rng.next_long(),
                   exposed_rng.next_long(), "{seed}");
        assert!(!cells.is_empty(), "{seed}");
        assert!(cells.iter().all(|c|
            (ground - 2..=ground + 2).contains(&c.1)
                && c.1 < MAX_Y - 2),
            "{seed}: {cells:?}");
        let mut rng = LegacyRandom::new(seed);
        let guarded = forest_rock_cells_at_earlier(
            10, MAX_Y, 10, Some(ground), &mut rng,
            &|_, y, _| (y > ground).then_some("stone"))
            .expect("maximally buried guarded placement");
        assert_eq!(guarded,
            exposed.iter().copied()
                .filter(|c| c.1 <= ground)
                .collect::<Vec<_>>(),
            "{seed}");
        assert!(!guarded.is_empty()
                && guarded.len() < exposed.len(),
            "{seed}");
        let mut expect_rng = LegacyRandom::new(seed);
        let _ = forest_rock_cells_at_earlier(
            10, ground, 10, Some(ground),
            &mut expect_rng, &|_, _, _| None)
            .expect("exposed placement succeeds");
        assert_eq!(rng.next_long(),
                   expect_rng.next_long(), "{seed}");
    }
    let mut queried = Vec::new();
    let below = forest_rock_ground_y_overlay(
        MAX_Y, |_| None, |_| false, |y| {
        queried.push(y);
        if y == MIN_Y + 2 { "minecraft:dirt" }
        else { "minecraft:stone" }
    });
    assert_eq!(below, None);
    assert_eq!(queried, full_scan);
    let mut rng = LegacyRandom::new(5);
    assert!(forest_rock_cells_at_earlier(
        10, MAX_Y, 10, below, &mut rng, &|_, _, _| None)
        .expect("below-limit attempt succeeds")
        .is_empty());
    assert_eq!(rng.next_long(),
               LegacyRandom::new(5).next_long());
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn no_valid_ground_exits_early_without_rng() {
    // Dirt only at/below `MIN_Y + 2` under a tall
    // stone column is not valid ground: the scan
    // stops at `MIN_Y + 3` without querying the
    // dirt, and the composed attempt stamps nothing
    // and draws no cell RNG — the same outcome the
    // old full scan + Horizon descent produced,
    // minus both walks.
    let mut queried = Vec::new();
    let ground = forest_rock_ground_y_overlay(
        71, |_| None, |_| false, |y| {
        queried.push(y);
        if y <= MIN_Y + 2 { "minecraft:dirt" }
        else { "minecraft:stone" }
    });
    assert_eq!(ground, None);
    assert_eq!(queried.last(), Some(&(MIN_Y + 3)));
    let mut rng = LegacyRandom::new(5);
    assert!(forest_rock_cells_at_earlier(
        10, 71, 10, ground, &mut rng, &|_, _, _| None)
        .expect("no-ground attempt succeeds")
        .is_empty());
    // A direct caller bypassing the scan with an
    // unusable snapshot gets the same early exit,
    // not a Horizon descent to the floor.
    for low in [MIN_Y + 2, MIN_Y, MIN_Y - 1] {
        assert!(forest_rock_cells_at_earlier(
            10, 71, 10, Some(low), &mut rng, &|_, _, _| None)
            .expect("low-ground attempt succeeds")
            .is_empty(), "ground {low}");
    }
    let mut expect = LegacyRandom::new(5);
    assert_eq!(rng.next_long(), expect.next_long());
}

/// Stamp-ready forest-rock cells for one accepted
/// attempt: `height` is the column height, `ground_y`
/// the `forest_rock_ground_y_overlay` snapshot
/// (`None` = no
/// support). Origin is the air cell above the surface
/// (`height + 1`, clamped to `MAX_Y + 1` so an absurd
/// direct-caller `height` cannot overflow or make
/// Horizon descend from outside the world; descent to
/// the same `ground_y` centres identically). Missing,
/// above-surface or above-`MAX_Y` support places
/// nothing and draws no RNG; support at or below
/// `MIN_Y + 2` likewise, rejected here before any
/// Horizon descent scan (Horizon's
/// `origin > MIN_Y + 3` floor, origin being
/// `ground_y + 1`, would refuse it only after
/// descending the whole column). Support at
/// `MAX_Y` itself stamps, and its top cells can sit
/// above `MAX_Y` (centre `MAX_Y + 1` plus blob reach);
/// the caller's clip drops those, as vanilla
/// `setBlock` above the build limit is a no-op.
/// Symmetrically there is no sea-level floor or clip:
/// support below the datum stamps the whole blob
/// there, every cell potentially submerged, identical
/// in cells and stream to resolved support at that
/// depth (see `forest_rock_ground_y_overlay`).
/// Caller stamps `FOREST_ROCK_BLOCK` at each `Ok`
/// cell (clipping to its bounds, e.g. worldgen
/// `put`); on `Err` it stamps nothing —
/// `partial_cells` are marked partial, not output.
fn forest_rock_cells_at_earlier(
    x: i32,
    height: i32,
    z: i32,
    ground_y: Option<i32>,
    rng: &mut LegacyRandom,
    earlier: &dyn Fn(i32, i32, i32)
        -> Option<&'static str>,
) -> Result<Vec<(i32, i32, i32)>, BlockBlobPlacementError> {
    let Some(ground_y) = ground_y else {
        return Ok(Vec::new());
    };
    if ground_y < MIN_Y + 3 || ground_y > height
        || ground_y > MAX_Y {
        return Ok(Vec::new());
    }
    block_blob_cells_on_earlier(
        (x, height.min(MAX_Y) + 1, z), rng,
        &|_, y, _| y == ground_y, earlier)
}

/// Earlier step-9 overlay cells the mossy stamp may
/// overwrite: the vanilla `#minecraft:replaceable`
/// shape in Bedrock short names (air family, fluids,
/// snow layer and soft ground cover), plus the
/// Bedrock spellings worldgen actually stamps
/// (`flowing_water`, `flowing_lava`, `snow_layer`,
/// `deadbush`, `grass`, `tallgrass`, and Java
/// `light` as `light_block_0`..=`light_block_15`,
/// the level-in-name forms `java_to_bedrock`
/// stamps — bare `light_block` alone never
/// arrives from that path).
/// Bedrock `snow` is deliberately absent: in the
/// Bedrock short-name namespace (`overlay_short`) it
/// is the full snow block (Java `snow_block`), not
/// the replaceable layer — Java's `snow` arrives
/// here spelled `snow_layer`. Everything else an earlier body stamped
/// — logs, leaves, podzol/dirt discs, flowers,
/// mushrooms, saplings, sugar cane, stone-family —
/// is non-replaceable here and guarded. Deliberately
/// NOT `replaceable_by_trees`: leaves/flowers are
/// tree-replaceable but must survive the boulder.
/// Names may arrive short (`overlay_short` shape) or
/// `minecraft:`-prefixed; both read the same, and
/// Bedrock aliases are canonicalised to the single
/// spelling matched below before the set test.
fn forest_rock_replaceable_earlier(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:")
        .unwrap_or(name);
    // Canonicalise Bedrock aliases to the one
    // canonical spelling the set below matches, so
    // alias and canonical can never drift apart:
    // flowing fluids, Bedrock `grass`/`tallgrass`
    // (short grass), `deadbush`, and `light_block`
    // with or without its canonical level suffix.
    // Deliberately no `snow` arm: bare Bedrock
    // `snow` is the full snow block and stays
    // guarded; only `snow_layer` is cover. Near-miss
    // spellings (zero-padded/out-of-range light
    // levels, case/space variants) fall through
    // uncanonicalised and stay guarded.
    let canonical = match short {
        "flowing_water" => "water",
        "flowing_lava" => "lava",
        "grass" | "tallgrass" => "short_grass",
        "deadbush" => "dead_bush",
        "light_block" => "light",
        _ if matches!(
            short.strip_prefix("light_block_"),
            Some("0" | "1" | "2" | "3" | "4" | "5"
                | "6" | "7" | "8" | "9" | "10" | "11"
                | "12" | "13" | "14" | "15")) => "light",
        other => other,
    };
    matches!(
        canonical,
        "air" | "cave_air" | "void_air"
            | "water" | "lava"
            | "snow_layer"
            | "short_grass" | "tall_grass"
            | "fern" | "large_fern"
            | "dead_bush" | "bush" | "red_shrub"
            | "firefly_bush" | "cactus_flower"
            | "short_dry_grass" | "tall_dry_grass"
            | "vine" | "glow_lichen" | "resin_clump"
            | "hanging_roots"
            | "pale_hanging_moss" | "moss_carpet"
            | "pale_moss_carpet" | "pink_petals"
            | "leaf_litter" | "wildflowers"
            | "seagrass" | "tall_seagrass"
            | "kelp" | "kelp_plant"
            | "fire" | "soul_fire" | "light"
            | "structure_void" | "bubble_column"
            | "nether_sprouts" | "crimson_roots"
            | "warped_roots" | "mangrove_propagule"
    )
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_lava_fluid_cells() {
    // Regression: vanilla `#minecraft:replaceable`
    // includes lava (step-8 fluid springs stamp it into
    // the overlay before forest_rock), so the guard
    // must not protect lava cells the way it protects
    // a log; water already passed, lava did not.
    assert!(forest_rock_replaceable_earlier(
        "lava"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:flowing_lava"));
    assert!(forest_rock_replaceable_earlier(
        "flowing_water"));
    assert!(!forest_rock_replaceable_earlier(
        "spruce_log"));
    // Fluid-adjacent solids an earlier body can
    // stamp beside lava (Bedrock `magma`, Java
    // `magma_block`; obsidian where lava met
    // water) are not fluids: widening the guard
    // by fluid family instead of the exact
    // `#minecraft:replaceable` members would
    // silently overwrite them, and the log
    // negative above cannot catch that.
    assert!(!forest_rock_replaceable_earlier(
        "magma"));
    assert!(!forest_rock_replaceable_earlier(
        "minecraft:obsidian"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_red_shrub_cells() {
    // Regression: vanilla `#minecraft:replaceable`
    // in the in-tree worldgen bundle
    // (`worldgen-bundle/block_tags.json`) includes
    // `red_shrub` beside `bush`/`dead_bush`, which
    // were already listed, so the guard must not
    // protect an earlier red shrub the way it
    // protects a log. Near-miss spellings stay
    // guarded.
    assert!(forest_rock_replaceable_earlier(
        "red_shrub"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:red_shrub"));
    assert!(!forest_rock_replaceable_earlier(
        "red_shrub_block"));
    assert!(!forest_rock_replaceable_earlier(
        "spruce_log"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_protects_bedrock_snow_block() {
    // Regression: earlier names are Bedrock short
    // names (`overlay_short`), where `snow` is the
    // full snow block (Java `snow_block`, registry
    // bedrock->java `minecraft:snow` ->
    // `minecraft:snow_block`) and only `snow_layer`
    // is the replaceable layer (Java `snow`). The
    // guard must protect an earlier snow block the
    // way it protects a log, while still passing the
    // layer and the other Bedrock spellings of
    // replaceable cover (`tallgrass` = short grass,
    // `light_block` = light).
    assert!(!forest_rock_replaceable_earlier(
        "snow"));
    assert!(!forest_rock_replaceable_earlier(
        "minecraft:snow"));
    assert!(forest_rock_replaceable_earlier(
        "snow_layer"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:snow_layer"));
    assert!(forest_rock_replaceable_earlier(
        "tallgrass"));
    assert!(forest_rock_replaceable_earlier(
        "light_block"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_resin_clump_cells() {
    // Regression: vanilla `#minecraft:replaceable`
    // includes `resin_clump` (the multiface soft
    // cover added beside `glow_lichen`, which was
    // already listed), so the guard must not protect
    // an earlier resin clump the way it protects a
    // log; the near-miss solid resin block stays
    // guarded.
    assert!(forest_rock_replaceable_earlier(
        "resin_clump"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:resin_clump"));
    assert!(forest_rock_replaceable_earlier(
        "glow_lichen"));
    assert!(!forest_rock_replaceable_earlier(
        "resin_block"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_protects_sculk_vein_cells() {
    // Verify: `sculk_vein` is the multiface sibling
    // of `glow_lichen`/`resin_clump` and shares their
    // replaceable property (features.rs
    // `VEG_REPLACEABLE`), but vanilla
    // `#minecraft:replaceable` -- the tag shape this
    // guard follows -- explicitly excludes sculk
    // veins. An earlier sculk vein must survive the
    // mossy stamp like solid `sculk` does; widening
    // the set by multiface analogy would silently
    // overwrite it.
    assert!(!forest_rock_replaceable_earlier(
        "sculk_vein"));
    assert!(!forest_rock_replaceable_earlier(
        "minecraft:sculk_vein"));
    assert!(forest_rock_replaceable_earlier(
        "glow_lichen"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:resin_clump"));
    assert!(!forest_rock_replaceable_earlier(
        "sculk"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_wildflowers_cells() {
    // Regression: `wildflowers` is the flowerbed
    // soft cover in vanilla `#minecraft:replaceable`
    // beside its already-listed siblings
    // `pink_petals`/`leaf_litter` (same
    // facing/flower_amount shape, classified
    // VEG_REPLACEABLE in features.rs), so the guard
    // must not protect an earlier wildflowers cell
    // the way it protects a log; a plain flower
    // (tree-replaceable only) stays guarded.
    assert!(forest_rock_replaceable_earlier(
        "wildflowers"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:wildflowers"));
    assert!(forest_rock_replaceable_earlier(
        "pink_petals"));
    assert!(!forest_rock_replaceable_earlier(
        "dandelion"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_firefly_bush_cells() {
    // Regression: `firefly_bush`/`cactus_flower`
    // are the soft-cover siblings of the
    // already-listed `bush`/dry grasses/
    // `wildflowers` in vanilla
    // `#minecraft:replaceable` (classified
    // VEG_REPLACEABLE beside them in features.rs),
    // so the guard must not protect an earlier
    // firefly bush or cactus flower the way it
    // protects a log; the near-miss solid cactus
    // it grows on and a plain flower
    // (tree-replaceable only) stay guarded.
    assert!(forest_rock_replaceable_earlier(
        "firefly_bush"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:firefly_bush"));
    assert!(forest_rock_replaceable_earlier(
        "cactus_flower"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:cactus_flower"));
    assert!(!forest_rock_replaceable_earlier(
        "cactus"));
    assert!(!forest_rock_replaceable_earlier(
        "dandelion"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_kelp_cells() {
    // Regression: vanilla `#minecraft:replaceable`
    // includes `kelp`/`kelp_plant` beside the
    // already-listed `seagrass`/`tall_seagrass`
    // (all four classified VEG_REPLACEABLE in
    // features.rs), so the guard must not protect
    // an earlier kelp stalk the way it protects a
    // log; the near-miss solid dried kelp block
    // stays guarded.
    assert!(forest_rock_replaceable_earlier(
        "kelp"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:kelp_plant"));
    assert!(forest_rock_replaceable_earlier(
        "seagrass"));
    assert!(!forest_rock_replaceable_earlier(
        "dried_kelp_block"));
    assert!(!forest_rock_replaceable_earlier(
        "spruce_log"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_keeps_light_block_level_cells() {
    // Regression: Bedrock light blocks carry the
    // level in the name (`light_block_0`..=
    // `light_block_15`, as `java_to_bedrock`
    // stamps; registry bedrock->java maps each to
    // Java `light`, a `#minecraft:replaceable`
    // member), so the guard must not protect an
    // earlier light block the way it protects a
    // log. Only the canonical level spellings
    // pass: out-of-range, zero-padded and
    // non-numeric suffixes no stamper emits stay
    // guarded.
    assert!(forest_rock_replaceable_earlier(
        "light_block_0"));
    assert!(forest_rock_replaceable_earlier(
        "minecraft:light_block_7"));
    assert!(forest_rock_replaceable_earlier(
        "light_block_15"));
    assert!(!forest_rock_replaceable_earlier(
        "light_block_16"));
    assert!(!forest_rock_replaceable_earlier(
        "light_block_07"));
    assert!(!forest_rock_replaceable_earlier(
        "light_block_"));
    assert!(!forest_rock_replaceable_earlier(
        "light_blocks"));
    assert!(!forest_rock_replaceable_earlier(
        "spruce_log"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn earlier_replaceable_preserves_order_and_duplicates() {
    // The post-hoc guard is deleted: Horizon
    // `can_replace` filters, this classifier only
    // translates the earlier Bedrock name at the
    // boundary. Its set edges stay pinned here.
    assert!(!forest_rock_replaceable_earlier(
        "spruce_log"));
    assert!(forest_rock_replaceable_earlier(
        "snow_layer"));
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn chunk_attempt_negative_edge_spends_only_attempt() {
    // The smallest mul-valid chunk (`i32::MIN / 16`,
    // block origin exactly `i32::MIN`) is inside
    // representability but inside the 4096-cell
    // i32-edge margin on the negative side: the
    // composition still spends exactly the attempt
    // draw, consults `column` then `ground` once
    // each in that order, stamps nothing, draws no
    // cell RNG and never consults `earlier`. Only
    // the positive edge chunk and the negative
    // overflow chunk were pinned before, so a margin
    // guard that only refused the positive side (or
    // a composition that skipped the closures at
    // the negative edge, shifting caller state)
    // would have passed.
    let seed = (0..120i64)
        .map(|s| s.wrapping_mul(2_654_435_761))
        .find(|&seed| forest_rock_attempt(
            &mut LegacyRandom::new(seed)).is_some())
        .expect("rarity pass in seed sweep");
    for (cx, cz) in
        [(i32::MIN / 16, 0), (0, i32::MIN / 16)]
    {
        let calls = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(seed);
        let cells = forest_rock_chunk_attempt(
            cx, cz, &mut rng,
            |_, _| {
                calls.borrow_mut().push("column");
                (63, BIOME_OLD_GROWTH_PINE)
            },
            |_, _, _| {
                calls.borrow_mut().push("ground");
                Some(63)
            },
            |_, _, _| panic!(
                "earlier consulted on empty"))
            .expect("negative edge attempt succeeds");
        assert!(cells.is_empty(), "chunk ({cx}, {cz})");
        assert_eq!(*calls.borrow(),
                   vec!["column", "ground"],
                   "chunk ({cx}, {cz})");
        let mut expect = LegacyRandom::new(seed);
        assert!(forest_rock_attempt(&mut expect)
            .is_some(), "seed {seed}");
        assert_eq!(rng.next_long(), expect.next_long(),
                   "chunk ({cx}, {cz})");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn chunk_attempt_edge_margin_boundary_is_exact() {
    // The 4096-cell i32-edge margin boundary was
    // pinned only directly on `block_blob_cells_on_earlier`,
    // and the composed chunk attempt only at the
    // extreme mul-valid chunks (landed origin far
    // past the margin). The composed boundary itself
    // — landed origin `chunk * 16 + local` exactly at
    // `i32::MIN + 4096` / `i32::MAX - 4096` stamps,
    // one cell past either bound stamps nothing —
    // was unpinned, so an off-by-one in the chunk
    // origin/local composition at the margin (or a
    // margin applied to the chunk origin instead of
    // the landed cell) would have passed. Past the
    // bound the attempt draw and both closures are
    // still spent, no cell RNG is drawn and `earlier`
    // is never consulted; on the bound the exact
    // `forest_rock_cells_at_earlier` list at the landed
    // origin stamps and `earlier` sees it in order.
    let lo = i32::MIN + 4096;
    let hi = i32::MAX - 4096;
    // `lo` is chunk-aligned and `hi` sits at local
    // 15, so each bound and one cell past it are
    // reachable landed origins on either axis.
    assert_eq!(lo.rem_euclid(16), 0);
    assert_eq!(hi.rem_euclid(16), 15);
    let seed_for = |want: i32, z_axis: bool| {
        (0..100_000i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| matches!(
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)),
                Some((lx, lz))
                    if (if z_axis { lz } else { lx })
                        == want))
            .expect("local-coord seed in sweep")
    };
    // (cx, cz, seed, stamps)
    let cases = [
        ((hi - 15) / 16, 0, seed_for(15, false), true),
        ((hi + 1) / 16, 0, seed_for(0, false), false),
        (lo / 16, 0, seed_for(0, false), true),
        ((lo - 16) / 16, 0, seed_for(15, false), false),
        (0, (hi - 15) / 16, seed_for(15, true), true),
        (0, (hi + 1) / 16, seed_for(0, true), false),
        (0, lo / 16, seed_for(0, true), true),
        (0, (lo - 16) / 16, seed_for(15, true), false),
    ];
    for (cx, cz, seed, stamps) in cases {
        let calls = RefCell::new(Vec::new());
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(seed);
        let cells = forest_rock_chunk_attempt(
            cx, cz, &mut rng,
            |_, _| {
                calls.borrow_mut().push("column");
                (63, BIOME_OLD_GROWTH_PINE)
            },
            |_, _, _| {
                calls.borrow_mut().push("ground");
                Some(63)
            },
            |x, y, z| {
                queried.borrow_mut().push((x, y, z));
                None
            })
            .expect("margin boundary attempt succeeds");
        assert_eq!(*calls.borrow(),
                   vec!["column", "ground"],
                   "chunk ({cx}, {cz})");
        // Replay: the attempt draw, then — only when
        // the landed origin is inside the margin —
        // the exact cells at that origin.
        let mut expect = LegacyRandom::new(seed);
        let (lx, lz) = forest_rock_attempt(&mut expect)
            .expect("seed passes rarity");
        let landed = (cx * 16 + lx, cz * 16 + lz);
        if stamps {
            assert!(landed.0 == lo || landed.0 == hi
                    || landed.1 == lo || landed.1 == hi,
                    "landed {landed:?}");
            let want = forest_rock_cells_at_earlier(
                landed.0, 63, landed.1, Some(63),
                &mut expect, &|_, _, _| None)
                .expect("boundary placement succeeds");
            assert!(!want.is_empty(),
                    "landed {landed:?}");
            assert_eq!(cells, want, "landed {landed:?}");
            assert!(cells.iter().all(|c| queried.borrow().contains(c)),
                       "landed {landed:?}");
        } else {
            assert!(landed.0 == lo - 1
                    || landed.0 == hi + 1
                    || landed.1 == lo - 1
                    || landed.1 == hi + 1,
                    "landed {landed:?}");
            assert!(cells.is_empty(), "landed {landed:?}");
            assert!(queried.borrow().is_empty(),
                    "landed {landed:?}");
        }
        assert_eq!(rng.next_long(), expect.next_long(),
                   "chunk ({cx}, {cz})");
    }
}

/// One whole vanilla `forest_rock` placed-feature
/// attempt for chunk `(cx, cz)`, composition owned here
/// so the integrator cannot reorder it: rarity +
/// in-square draw (`forest_rock_attempt`) FIRST, then
/// `column(lx, lz) -> (height, biome)` and the
/// per-column `forest_rock_biome` filter, then — only
/// on a biome pass — `ground(lx, lz, height)`, the
/// caller's `forest_rock_ground_y_overlay`
/// snapshot, then
/// Horizon's cells: `earlier(x, y, z)` is the
/// caller's earlier step-9 overlay lookup (short
/// name, `None` = no earlier stamp), consulted at
/// most once per cell by the virtual world, and
/// Horizon's own `can_replace` predicate refuses
/// cells over a non-replaceable earlier stamp so
/// the mossy stamp cannot overwrite earlier bodies.
/// A rarity or biome miss calls neither `ground` nor
/// `earlier`; no support draws no cell RNG and
/// consults no `earlier` cell. Stream consumption
/// therefore never depends on terrain beyond the
/// placed-feature shape itself. Chunk coords whose
/// block origin — or any in-square cell of it
/// (`origin + 15`) — would overflow `i32` place
/// nothing and draw nothing (worldgen chunk coords
/// never do; this only hardens direct callers, and
/// the check runs before the attempt draw so the
/// no-draw promise holds at the edge too). A chunk
/// whose landed origin falls within the 4096-cell
/// i32-edge margin still spends the attempt draw,
/// then stamps nothing (the `block_blob_cells_on_earlier`
/// guard). Returned `Ok` cells are stamp-ready
/// exactly the `forest_rock_cells_at_earlier` stamp
/// list with guarded earlier cells dropped; an
/// `Err` propagates
/// Horizon's error with partial cells marked and
/// must stamp nothing.
pub(crate) fn forest_rock_chunk_attempt(
    cx: i32,
    cz: i32,
    rng: &mut LegacyRandom,
    mut column: impl FnMut(i32, i32) -> (i32, i32),
    mut ground: impl FnMut(i32, i32, i32) -> Option<i32>,
    earlier: impl FnMut(i32, i32, i32)
        -> Option<&'static str>,
) -> Result<Vec<(i32, i32, i32)>, BlockBlobPlacementError> {
    let (Some(origin_x), Some(origin_z)) =
        (cx.checked_mul(16), cz.checked_mul(16))
    else {
        return Ok(Vec::new());
    };
    // `origin + lx`/`origin + lz` below cannot
    // overflow once the multiply passed: the largest
    // mul-valid origin is `(i32::MAX / 16) * 16`,
    // whose last in-square cell is exactly
    // `i32::MAX`. Such an edge chunk still spends
    // the attempt draw below, then stamps nothing
    // via the 4096 margin in `block_blob_cells_on_earlier`.
    let Some((lx, lz)) = forest_rock_attempt(rng) else {
        return Ok(Vec::new());
    };
    let (height, biome) = column(lx, lz);
    if !forest_rock_biome(biome) {
        return Ok(Vec::new());
    }
    let ground_y = ground(lx, lz, height);
    let earlier = RefCell::new(earlier);
    forest_rock_cells_at_earlier(
        origin_x + lx, height, origin_z + lz, ground_y,
        rng, &|x, y, z| earlier.borrow_mut()(x, y, z))
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;

    /// Resolved-support shorthand for tests only: the
    /// production duplicate entry point was deleted so
    /// `forest_rock_chunk_attempt` is the sole
    /// production-called composition; `origin` is the
    /// air cell directly above ground.
    fn block_blob_cells(
        origin: (i32, i32, i32),
        rng: &mut LegacyRandom,
    ) -> Vec<(i32, i32, i32)> {
        cells_on(origin, rng, &|_, _, _| true)
    }

    // Production entry points return `Result` (error
    // propagation); these shorthands unwrap for the
    // stamp-contract tests below. The error path
    // itself is pinned by
    // `place_error_propagates_with_partial_cells_marked`.
    fn cells_on(
        origin: (i32, i32, i32),
        rng: &mut LegacyRandom,
        can_place_on: &dyn Fn(i32, i32, i32) -> bool,
    ) -> Vec<(i32, i32, i32)> {
        block_blob_cells_on_earlier(
            origin, rng, can_place_on,
            &|_, _, _| None)
            .expect("block blob placement succeeds")
    }

    fn cells_at(
        x: i32,
        height: i32,
        z: i32,
        ground_y: Option<i32>,
        rng: &mut LegacyRandom,
    ) -> Vec<(i32, i32, i32)> {
        forest_rock_cells_at_earlier(
            x, height, z, ground_y, rng,
            &|_, _, _| None)
            .expect("forest rock placement succeeds")
    }

    fn chunk_attempt(
        cx: i32,
        cz: i32,
        rng: &mut LegacyRandom,
        column: impl FnMut(i32, i32) -> (i32, i32),
        ground: impl FnMut(i32, i32, i32) -> Option<i32>,
    ) -> Vec<(i32, i32, i32)> {
        // No earlier overlay: the unguarded stamp list
        // every pre-guard contract test below pins.
        // The guard itself is pinned by
        // `earlier_non_replaceable_cells_are_guarded`.
        forest_rock_chunk_attempt(
            cx, cz, rng, column, ground, |_, _, _| None)
            .expect("forest rock attempt succeeds")
    }

    #[test]
    fn place_error_propagates_with_partial_cells_marked() {
        use horizon_world::worldgen::block_blob::
            BlockBlobError;
        // Writes recorded before the error come back
        // only inside `Err`, explicitly as
        // `partial_cells` — never as an
        // `Ok` stamp list (the old `let _ = place(..)`
        // stamped exactly this partial boulder). The
        // list is `BlobWorld::record` output, already
        // deduplicated first-write by that sole owner;
        // this boundary passes it through unchanged
        // (dedupe itself is pinned at the owner in
        // `blob_cell_dedupe_keeps_first_write_full_tuple`).
        let err = finish_blob_placement::<
            std::convert::Infallible>(
            vec![(10, 64, 10), (11, 64, 10)],
            Err(BlockBlobError::WorkLimit))
            .expect_err("place error must propagate");
        assert_eq!(err.partial_cells,
                   vec![(10, 64, 10), (11, 64, 10)]);
        assert!(matches!(err.source,
                         BlockBlobError::WorkLimit));
        assert!(err.to_string().contains("partial"),
                "{err}");
        // Error before any write: still `Err`, with an
        // empty (not stamp-ready-by-success) partial.
        let err = finish_blob_placement::<
            std::convert::Infallible>(
            Vec::new(), Err(BlockBlobError::WorkLimit))
            .expect_err("place error must propagate");
        assert!(err.partial_cells.is_empty());
        // Success path unchanged: `Ok` (placed or not)
        // yields the owner's stamp list as recorded.
        for placed in [true, false] {
            assert_eq!(
                finish_blob_placement::<
                    std::convert::Infallible>(
                    vec![(1, 2, 3), (4, 5, 6)],
                    Ok(placed)).unwrap(),
                vec![(1, 2, 3), (4, 5, 6)]);
        }
        // The production composition surfaces the same
        // `Result` type (compile-time pin; the bounded
        // infallible world cannot fail at runtime):
        // a supported attempt is `Ok` with cells.
        let cells: Result<Vec<(i32, i32, i32)>,
                          BlockBlobPlacementError> =
            forest_rock_cells_at_earlier(
                10, 63, 10, Some(63),
                &mut LegacyRandom::new(5), &|_, _, _| None);
        assert!(!cells.unwrap().is_empty());
        // Propagation is not WorkLimit-only: every
        // Horizon error variant reaches `Err` with the
        // deduped partial list attached, variant
        // unchanged. A boundary that propagated only
        // `WorkLimit`, swallowed query/random/world
        // failures into `Ok(partial)`, or remapped
        // them to another variant would pass every
        // pin above. The partial list is built through
        // its sole dedupe owner, `BlobWorld::record`
        // (raw overlapping-blob writes, repeats and
        // all): `finish_blob_placement` does not
        // re-dedupe, so feeding it duplicates directly
        // would pin behaviour it never promised.
        // First-write order is deliberately unsorted
        // so a sorting boundary also fails here.
        let recorded_partial = || {
            let mut world = BlobWorld {
                placed: Vec::new(),
                earlier: &|_, _, _| None,
                blocked: RefCell::new(std::collections::HashMap::new()),
                support_found: std::cell::Cell::new(None),
                can_place_on: &|_, _, _| false,
            };
            for cell in [(11, 64, 10), (10, 64, 10),
                         (11, 64, 10)] {
                world.record([cell.0, cell.1, cell.2]);
            }
            world.placed
        };
        assert_eq!(recorded_partial(),
                   vec![(11, 64, 10), (10, 64, 10)]);
        for (source, is_query) in [
            (BlockBlobError::<std::convert::Infallible>::
                Query(horizon_world::worldgen::
                    placement::PlacementQueryError::
                    Unavailable), true),
            (BlockBlobError::Random(
                horizon_core::random::InvalidBound),
             false),
        ] {
            let err = finish_blob_placement(
                recorded_partial(), Err(source))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells,
                       vec![(11, 64, 10), (10, 64, 10)]);
            if is_query {
                assert!(matches!(err.source,
                    BlockBlobError::Query(_)));
            } else {
                assert!(matches!(err.source,
                    BlockBlobError::Random(_)));
            }
        }
        let err = finish_blob_placement::<std::io::Error>(
            recorded_partial(),
            Err(BlockBlobError::World(
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "disk gone"))))
            .expect_err("place error must propagate");
        assert_eq!(err.partial_cells,
                   vec![(11, 64, 10), (10, 64, 10)]);
        assert!(matches!(&err.source,
                         BlockBlobError::World(_)));
        // The wrapped world error itself, not a
        // substitute, reaches the caller.
        assert_eq!(err.source.to_string(), "disk gone");
        // Dedupe order on the error path across BOTH
        // production write paths: the pins above feed
        // `record` directly, so a per-path dedupe (or
        // one path bypassing `record`) would pass them
        // while the real partial list — written by
        // Horizon through `set_block` and
        // `set_section_block` interleaved — carried
        // duplicates or moved repeats to the back.
        // Raw writes are unsorted with non-adjacent
        // repeats crossing paths; `partial_cells` must
        // keep each cell once, at its first write, and
        // the logged count must be that deduped length
        // (3, not the 5 raw writes).
        {
            use horizon_world::worldgen::feature::
                FeatureWorld as _;
            use horizon_world::worldgen::placement::
                PlacementContext as _;
            let mut world = BlobWorld {
                placed: Vec::new(),
                earlier: &|_, _, _| None,
                blocked: RefCell::new(
                    std::collections::HashMap::new()),
                support_found:
                    std::cell::Cell::new(None),
                can_place_on: &|_, _, _| false,
            };
            world.set_section_block(
                [11, 64, 10], SYNTHETIC_STONE).unwrap();
            assert!(world.set_block(
                [9, 64, 10], SYNTHETIC_STONE, 3).unwrap());
            assert!(world.set_block(
                [11, 64, 10], SYNTHETIC_STONE, 3).unwrap());
            world.set_section_block(
                [10, 64, 10], SYNTHETIC_STONE).unwrap();
            world.set_section_block(
                [9, 64, 10], SYNTHETIC_STONE).unwrap();
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                world.placed,
                Err(BlockBlobError::WorkLimit))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, vec![
                (11, 64, 10), (9, 64, 10), (10, 64, 10)]);
            assert!(err.to_string()
                .contains("after 3 partial cell(s)"),
                "{err}");
            // Same cross-path pin, full tuple: the
            // cells above differ only in x, so a
            // per-path dedupe keyed on a column or
            // axis pair would pass them while
            // dropping a stamp that differs only in
            // y or only in z. Here B differs from A
            // only in y and D only in z, every repeat
            // crosses to the other write path, and
            // first-write order is unsorted on every
            // axis, so sorted, last-write, adjacent-
            // only, and axis-collapsed dedupes all
            // change the partial list or its count
            // (4, not the 8 raw writes).
            let mut world = BlobWorld {
                placed: Vec::new(),
                earlier: &|_, _, _| None,
                blocked: RefCell::new(
                    std::collections::HashMap::new()),
                support_found:
                    std::cell::Cell::new(None),
                can_place_on: &|_, _, _| false,
            };
            world.set_section_block(
                [11, 64, 10], SYNTHETIC_STONE).unwrap();
            assert!(world.set_block(
                [11, 65, 10], SYNTHETIC_STONE, 3).unwrap());
            world.set_section_block(
                [10, 64, 10], SYNTHETIC_STONE).unwrap();
            assert!(world.set_block(
                [11, 64, 10], SYNTHETIC_STONE, 3).unwrap());
            world.set_section_block(
                [11, 65, 10], SYNTHETIC_STONE).unwrap();
            assert!(world.set_block(
                [11, 64, 9], SYNTHETIC_STONE, 3).unwrap());
            assert!(world.set_block(
                [10, 64, 10], SYNTHETIC_STONE, 3).unwrap());
            world.set_section_block(
                [11, 64, 9], SYNTHETIC_STONE).unwrap();
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                world.placed,
                Err(BlockBlobError::WorkLimit))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, vec![
                (11, 64, 10), (11, 65, 10),
                (10, 64, 10), (11, 64, 9)]);
            assert!(err.to_string()
                .contains("after 4 partial cell(s)"),
                "{err}");
            // Y/Z transposition is a different cell,
            // not an axis-collapsed duplicate: A and
            // B share x and the unordered {y, z} pair
            // (and y + z), so a dedupe key that sorts
            // axes, swaps y/z, or keys on their sum
            // would drop B while passing the y-only /
            // z-only pin above. Repeats cross write
            // paths; C is the x-distinct control.
            let mut world = BlobWorld {
                placed: Vec::new(),
                earlier: &|_, _, _| None,
                blocked: RefCell::new(
                    std::collections::HashMap::new()),
                support_found:
                    std::cell::Cell::new(None),
                can_place_on: &|_, _, _| false,
            };
            world.set_section_block(
                [11, 64, 62], SYNTHETIC_STONE).unwrap();
            assert!(world.set_block(
                [11, 62, 64], SYNTHETIC_STONE, 3).unwrap());
            assert!(world.set_block(
                [11, 64, 62], SYNTHETIC_STONE, 3).unwrap());
            world.set_section_block(
                [11, 62, 64], SYNTHETIC_STONE).unwrap();
            world.set_section_block(
                [12, 62, 64], SYNTHETIC_STONE).unwrap();
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                world.placed,
                Err(BlockBlobError::WorkLimit))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, vec![
                (11, 64, 62), (11, 62, 64),
                (12, 62, 64)]);
            assert!(err.to_string()
                .contains("after 3 partial cell(s)"),
                "{err}");
        }
        // Variant identity on a cross-path
        // axis/sign-distinct partial: the variant
        // pins above feed `record` directly with
        // x-only cells, and the cross-path pins
        // above all carry `WorkLimit`, so a boundary
        // that remapped Query/Random/World (or a
        // per-path dedupe) only on the real
        // interleaved write sequence would pass
        // them. B differs from A only in x sign,
        // C only in y, D only in z sign and E only
        // in y sign: an abs-value, axis-pair or
        // column dedupe key collapses them, while
        // sorted/last-write/adjacent-only dedupes
        // reorder or retain the non-adjacent
        // repeats, every one crossing write paths.
        // Each Horizon variant must reach `Err`
        // unchanged, payload included, with the
        // same 5-cell first-write partial (not the
        // 10 raw writes).
        {
            use horizon_world::worldgen::feature::
                FeatureWorld as _;
            use horizon_world::worldgen::placement::
                PlacementContext as _;
            let cross_path_partial = || {
                let mut world = BlobWorld {
                    placed: Vec::new(),
                    earlier: &|_, _, _| None,
                    blocked: RefCell::new(
                        std::collections::HashMap::new()),
                    support_found:
                        std::cell::Cell::new(None),
                    can_place_on: &|_, _, _| false,
                };
                world.set_section_block(
                    [-11, 64, 10], SYNTHETIC_STONE)
                    .unwrap();
                assert!(world.set_block(
                    [11, 64, 10], SYNTHETIC_STONE, 3)
                    .unwrap());
                world.set_section_block(
                    [-11, 65, 10], SYNTHETIC_STONE)
                    .unwrap();
                assert!(world.set_block(
                    [-11, 64, 10], SYNTHETIC_STONE, 3)
                    .unwrap());
                world.set_section_block(
                    [11, 64, 10], SYNTHETIC_STONE)
                    .unwrap();
                assert!(world.set_block(
                    [-11, 64, -10], SYNTHETIC_STONE, 3)
                    .unwrap());
                world.set_section_block(
                    [-11, -64, 10], SYNTHETIC_STONE)
                    .unwrap();
                assert!(world.set_block(
                    [-11, 65, 10], SYNTHETIC_STONE, 3)
                    .unwrap());
                world.set_section_block(
                    [-11, 64, -10], SYNTHETIC_STONE)
                    .unwrap();
                assert!(world.set_block(
                    [-11, -64, 10], SYNTHETIC_STONE, 3)
                    .unwrap());
                world.placed
            };
            let expect = vec![
                (-11, 64, 10), (11, 64, 10),
                (-11, 65, 10), (-11, 64, -10),
                (-11, -64, 10)];
            assert_eq!(cross_path_partial(), expect);
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                cross_path_partial(),
                Err(BlockBlobError::WorkLimit))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, expect);
            assert!(matches!(err.source,
                BlockBlobError::WorkLimit));
            assert!(err.to_string()
                .contains("after 5 partial cell(s)"),
                "{err}");
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                cross_path_partial(),
                Err(BlockBlobError::Query(
                    horizon_world::worldgen::
                        placement::PlacementQueryError::
                        Unavailable)))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, expect);
            assert!(matches!(err.source,
                BlockBlobError::Query(
                    horizon_world::worldgen::
                        placement::PlacementQueryError::
                        Unavailable)));
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                cross_path_partial(),
                Err(BlockBlobError::Random(
                    horizon_core::random::InvalidBound)))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, expect);
            assert!(matches!(err.source,
                BlockBlobError::Random(
                    horizon_core::random::InvalidBound)));
            let err = finish_blob_placement::<
                std::io::Error>(
                cross_path_partial(),
                Err(BlockBlobError::World(
                    std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "cross-path variant identity"))))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, expect);
            assert!(matches!(&err.source,
                BlockBlobError::World(_)));
            assert_eq!(err.source.to_string(),
                       "cross-path variant identity");
            // Query sub-variants, identical partial:
            // the Query pin above carries only
            // `Unavailable`, so a boundary that
            // remapped, swallowed, or rebuilt the
            // partial for the other query failures
            // would pass it. Each remaining
            // `PlacementQueryError` must reach `Err`
            // as `Query` with its own message and
            // the same axis/sign-distinct,
            // cross-path, first-write 5-cell partial
            // (identical to `expect` above, not a
            // re-deduped or axis-collapsed list).
            for (query, message) in [
                (horizon_world::worldgen::placement::
                    PlacementQueryError::
                    MissingTopFeature,
                 "biome filter requires a top feature"),
                (horizon_world::worldgen::placement::
                    PlacementQueryError::WorkLimit,
                 "predicate work limit exceeded"),
                (horizon_world::worldgen::placement::
                    PlacementQueryError::Failed(
                        "cross-path query failure"
                            .to_string()),
                 "cross-path query failure"),
            ] {
                let err = finish_blob_placement::<
                    std::convert::Infallible>(
                    cross_path_partial(),
                    Err(BlockBlobError::Query(query)))
                    .expect_err(
                        "place error must propagate");
                assert_eq!(err.partial_cells, expect,
                           "{message}");
                assert!(matches!(&err.source,
                    BlockBlobError::Query(_)),
                    "{message}");
                assert_eq!(err.source.to_string(),
                           message);
                assert_eq!(
                    err.to_string(),
                    format!(
                        "block blob placement failed \
                         after 5 partial cell(s) \
                         (not stamped): {message}"));
            }
            // Identical-cell partial, every variant:
            // the pins above repeat cells among
            // distinct neighbours, so a dedupe (or
            // variant remap) that only behaves on a
            // partial with distinct cells would pass
            // them. Here all six raw writes are the
            // same cell, alternating write paths:
            // the deduped partial is that one cell,
            // identical for WorkLimit, every Query
            // sub-variant, Random and World, with
            // variant identity, message and logged
            // count (1, not 6) unchanged.
            let identical_partial = || {
                let mut world = BlobWorld {
                    placed: Vec::new(),
                    earlier: &|_, _, _| None,
                    blocked: RefCell::new(
                        std::collections::HashMap::new()),
                    support_found:
                        std::cell::Cell::new(None),
                    can_place_on: &|_, _, _| false,
                };
                for _ in 0..3 {
                    world.set_section_block(
                        [-11, 64, 10], SYNTHETIC_STONE)
                        .unwrap();
                    assert!(world.set_block(
                        [-11, 64, 10], SYNTHETIC_STONE, 3)
                        .unwrap());
                }
                world.placed
            };
            assert_eq!(identical_partial(),
                       vec![(-11, 64, 10)]);
            let mut partials = Vec::new();
            for (source, want_tag, message) in [
                (BlockBlobError::<
                    std::convert::Infallible>::WorkLimit,
                 "work-limit",
                 "block blob work limit exceeded"),
                (BlockBlobError::Query(
                    horizon_world::worldgen::placement::
                        PlacementQueryError::Unavailable),
                 "query-unavailable",
                 "placement world query is unavailable"),
                (BlockBlobError::Query(
                    horizon_world::worldgen::placement::
                        PlacementQueryError::
                        MissingTopFeature),
                 "query-missing-top-feature",
                 "biome filter requires a top feature"),
                (BlockBlobError::Query(
                    horizon_world::worldgen::placement::
                        PlacementQueryError::WorkLimit),
                 "query-work-limit",
                 "predicate work limit exceeded"),
                (BlockBlobError::Query(
                    horizon_world::worldgen::placement::
                        PlacementQueryError::Failed(
                            "identical-cell query failure"
                                .to_string())),
                 "query-failed",
                 "identical-cell query failure"),
                (BlockBlobError::Random(
                    horizon_core::random::InvalidBound),
                 "random", "bound must be positive"),
            ] {
                let err = finish_blob_placement(
                    identical_partial(), Err(source))
                    .expect_err(
                        "place error must propagate");
                assert_eq!(err.partial_cells,
                           vec![(-11, 64, 10)],
                           "{message}");
                let tag = match &err.source {
                    BlockBlobError::WorkLimit =>
                        "work-limit",
                    BlockBlobError::Query(
                        horizon_world::worldgen::
                            placement::
                            PlacementQueryError::
                            Unavailable) =>
                        "query-unavailable",
                    BlockBlobError::Query(
                        horizon_world::worldgen::
                            placement::
                            PlacementQueryError::
                            MissingTopFeature) =>
                        "query-missing-top-feature",
                    BlockBlobError::Query(
                        horizon_world::worldgen::
                            placement::
                            PlacementQueryError::
                            WorkLimit) =>
                        "query-work-limit",
                    BlockBlobError::Query(
                        horizon_world::worldgen::
                            placement::
                            PlacementQueryError::
                            Failed(_)) => "query-failed",
                    BlockBlobError::Random(_) =>
                        "random",
                    _ => "other",
                };
                assert_eq!(tag, want_tag, "{message}");
                assert_eq!(err.source.to_string(),
                           message);
                assert_eq!(
                    err.to_string(),
                    format!(
                        "block blob placement failed \
                         after 1 partial cell(s) \
                         (not stamped): {message}"));
                partials.push(err.partial_cells);
            }
            let err = finish_blob_placement::<
                std::io::Error>(
                identical_partial(),
                Err(BlockBlobError::World(
                    std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "identical-cell world failure"))))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells,
                       vec![(-11, 64, 10)]);
            assert!(matches!(&err.source,
                             BlockBlobError::World(_)));
            assert_eq!(err.source.to_string(),
                       "identical-cell world failure");
            assert_eq!(
                err.to_string(),
                "block blob placement failed after 1 \
                 partial cell(s) (not stamped): \
                 identical-cell world failure");
            partials.push(err.partial_cells);
            assert_eq!(partials.len(), 7);
            assert!(partials.windows(2)
                .all(|pair| pair[0] == pair[1]));
        }
        // The exact signatures the worldgen caller
        // matches on (`decorate_forest_rock` stamps
        // only `Ok`, logs/skips `Err` partials): if
        // either entry point regressed to returning
        // bare cells, discarding `place`'s result
        // again, this stops compiling.
        let _: fn((i32, i32, i32), &mut LegacyRandom,
                  &dyn Fn(i32, i32, i32) -> bool,
                  &dyn Fn(i32, i32, i32)
                      -> Option<&'static str>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError> =
            block_blob_cells_on_earlier;
        // Same for the middle link: if
        // `forest_rock_cells_at_earlier` swallowed the `Err`
        // into bare/empty cells, `chunk_attempt`'s
        // `?` would have nothing to propagate and
        // the guard could run on a partial list.
        let _: fn(i32, i32, i32, Option<i32>,
                  &mut LegacyRandom,
                  &dyn Fn(i32, i32, i32)
                      -> Option<&'static str>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError> =
            forest_rock_cells_at_earlier;
        let attempt: Result<Vec<(i32, i32, i32)>,
                            BlockBlobPlacementError> =
            forest_rock_chunk_attempt(
                0, 0, &mut LegacyRandom::new(5),
                |_, _| (63, BIOME_OLD_GROWTH_PINE),
                |_, _, _| Some(63),
                |_, _, _| None);
        // Rarity may miss for this seed; either way
        // the bounded infallible world yields `Ok`,
        // never a partial-as-success `Err` in disguise.
        assert!(attempt.is_ok());
        // Wrapped message through the boundary
        // itself, every variant: the struct-level
        // pins in `placement_error_exposes_horizon_
        // source` construct the error by hand, and
        // the boundary pins above only `contains`
        // the count, so a `finish_blob_placement`
        // that rebuilt the error with a substitute
        // message (or dropped `source()`) while
        // keeping variant + partials would pass.
        // Exact Display (count = deduped partial
        // length, not-stamped warning, Horizon's
        // message verbatim) and the `source()`
        // cause, downcast to Horizon's type.
        {
            use std::error::Error as _;
            let partial = vec![
                (3, 64, -1), (-2, 65, 4), (3, 64, 5)];
            for (source, message) in [
                (BlockBlobError::<
                    std::convert::Infallible>::WorkLimit,
                 "block blob work limit exceeded"),
                (BlockBlobError::Query(
                    horizon_world::worldgen::placement::
                        PlacementQueryError::Unavailable),
                 "placement world query is unavailable"),
                (BlockBlobError::Random(
                    horizon_core::random::InvalidBound),
                 "bound must be positive"),
            ] {
                let err = finish_blob_placement(
                    partial.clone(), Err(source))
                    .expect_err(
                        "place error must propagate");
                assert_eq!(err.partial_cells, partial);
                assert_eq!(
                    err.to_string(),
                    format!(
                        "block blob placement failed \
                         after 3 partial cell(s) \
                         (not stamped): {message}"));
                let cause = err.source()
                    .expect("Horizon error is the cause");
                assert_eq!(cause.to_string(), message);
                assert!(cause.downcast_ref::<
                    BlockBlobError<
                        std::convert::Infallible>>()
                    .is_some(), "{message}");
            }
            let err = finish_blob_placement::<
                std::io::Error>(
                partial.clone(),
                Err(BlockBlobError::World(
                    std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "wrapped world failure"))))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, partial);
            assert_eq!(
                err.to_string(),
                "block blob placement failed after 3 \
                 partial cell(s) (not stamped): \
                 wrapped world failure");
            let cause = err.source()
                .expect("Horizon error is the cause");
            assert_eq!(cause.to_string(),
                       "wrapped world failure");
            assert!(cause.downcast_ref::<
                BlockBlobError<std::io::Error>>()
                .is_some());
        }
        // Remaining links in the chain, signature-
        // pinned like the two above: the `earlier`-
        // guard variants and the production chunk
        // entry itself. If any regressed to bare
        // cells (swallowing `Err` into `Ok`/empty),
        // the caller's log-and-skip would have
        // nothing to match on and this stops
        // compiling.
        let _: fn((i32, i32, i32), &mut LegacyRandom,
                  &dyn Fn(i32, i32, i32) -> bool,
                  &dyn Fn(i32, i32, i32)
                      -> Option<&'static str>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError> =
            block_blob_cells_on_earlier;
        let _: fn(i32, i32, i32, Option<i32>,
                  &mut LegacyRandom,
                  &dyn Fn(i32, i32, i32)
                      -> Option<&'static str>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError> =
            forest_rock_cells_at_earlier;
        let _: fn(i32, i32, &mut LegacyRandom,
                  fn(i32, i32) -> (i32, i32),
                  fn(i32, i32, i32) -> Option<i32>,
                  fn(i32, i32, i32)
                      -> Option<&'static str>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError> =
            forest_rock_chunk_attempt;
        // The boundary itself: `place`'s `Result`
        // in, stamp-list-or-partial-error out.
        let _: fn(Vec<(i32, i32, i32)>,
                  Result<bool, BlockBlobError<
                      std::convert::Infallible>>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError<
                          std::convert::Infallible>> =
            finish_blob_placement;
        // Same boundary at the wrapped-message
        // instantiation: pinning only the infallible
        // signature above would let a refactor
        // special-case `E = Infallible` (e.g. box or
        // stringify the source, or drop
        // `partial_cells` to a count) while the
        // generic wrapped-world path callers log
        // from silently changed shape. Pin the
        // function signature, both field types, the
        // exact partial list and the exact wrapped
        // message together, so any of those
        // regressions stops compiling or fails here.
        let _: fn(Vec<(i32, i32, i32)>,
                  Result<bool, BlockBlobError<
                      std::io::Error>>)
            -> Result<Vec<(i32, i32, i32)>,
                      BlockBlobPlacementError<
                          std::io::Error>> =
            finish_blob_placement;
        let wrapped = finish_blob_placement::<
            std::io::Error>(
            vec![(3, 64, -1)],
            Err(BlockBlobError::World(
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "wrapped world failure"))))
            .expect_err("place error must propagate");
        let _: &Vec<(i32, i32, i32)> =
            &wrapped.partial_cells;
        let _: &BlockBlobError<std::io::Error> =
            &wrapped.source;
        assert_eq!(wrapped.partial_cells,
                   vec![(3, 64, -1)]);
        assert_eq!(
            wrapped.to_string(),
            "block blob placement failed after 1 \
             partial cell(s) (not stamped): \
             wrapped world failure");
    }

    #[test]
    fn blob_cell_dedupe_keeps_first_write_full_tuple() {
        // The three overlapping blobs re-stamp cells
        // non-adjacently and out of sorted order, so
        // dedupe must keep each cell's FIRST occurrence
        // in place: a sorted dedupe would reorder the
        // stamp list, a last-write dedupe would move
        // repeated cells to their final stamp, and an
        // adjacent-only dedupe (`Vec::dedup`) would
        // leave the interleaved repeats below in.
        // The key is the full (x, y, z) tuple: cells
        // differing in any single axis are distinct
        // stamps, never column- or axis-collapsed.
        let cases: [(Vec<(i32, i32, i32)>,
                     Vec<(i32, i32, i32)>); 4] = [
            // Interleaved repeats, unsorted, negative.
            (vec![(2, 64, -1), (-3, 60, 5), (2, 64, -1),
                  (0, 64, 0), (-3, 60, 5), (2, 64, -1)],
             vec![(2, 64, -1), (-3, 60, 5), (0, 64, 0)]),
            // Every stamp the same cell collapses to one.
            (vec![(7, 63, 7), (7, 63, 7), (7, 63, 7)],
             vec![(7, 63, 7)]),
            // No stamps stays empty (not an error).
            (Vec::new(), Vec::new()),
            // Near-duplicates differing in x, then y,
            // then z all survive; only the exact repeat
            // of the first cell is dropped.
            (vec![(1, 2, 3), (2, 2, 3), (1, 3, 3),
                  (1, 2, 4), (1, 2, 3)],
             vec![(1, 2, 3), (2, 2, 3), (1, 3, 3),
                  (1, 2, 4)]),
        ];
        for (placed, expect) in cases {
            // Sole dedupe owner: recording the raw
            // overlapping-blob writes through
            // `BlobWorld::record` yields exactly the
            // first-write list.
            let mut world = BlobWorld {
                placed: Vec::new(),
                earlier: &|_, _, _| None,
                blocked: RefCell::new(std::collections::HashMap::new()),
                support_found: std::cell::Cell::new(None),
                can_place_on: &|_, _, _| false,
            };
            for (x, y, z) in &placed {
                world.record([*x, *y, *z]);
            }
            assert_eq!(world.placed, expect,
                       "placed {placed:?}");
            // The error boundary does not re-dedupe:
            // the owner's list passes through unchanged,
            // order included, on either `Ok` flag.
            for flag in [true, false] {
                assert_eq!(
                    finish_blob_placement::<
                        std::convert::Infallible>(
                        world.placed.clone(), Ok(flag))
                        .expect("placement succeeds"),
                    expect, "placed {placed:?}");
            }
            // The `Err` partial list is that same
            // owner-deduped list: a caller
            // logging/skipping the partial boulder
            // sees exactly the cells above.
            let err = finish_blob_placement::<
                std::convert::Infallible>(
                world.placed.clone(),
                Err(horizon_world::worldgen::block_blob::
                    BlockBlobError::WorkLimit))
                .expect_err("place error must propagate");
            assert_eq!(err.partial_cells, expect,
                       "placed {placed:?}");
        }
    }

    #[test]
    fn deterministic_deduped_bounded_boulder() {
        for seed in 0..40i64 {
            let mut a = LegacyRandom::new(seed);
            let cells = block_blob_cells((10, 64, 10), &mut a);
            let mut b = LegacyRandom::new(seed);
            assert_eq!(
                cells,
                block_blob_cells((10, 64, 10), &mut b));
            assert_eq!(a.next_long(), b.next_long());
            assert!(!cells.is_empty(), "seed {seed}");
            // Exact Horizon bound, not a loose cap: each
            // blob's radii are three 0/1 draws, so a blob
            // stamps 1, 5 or 19 cells (radius 0.5/0.833/
            // 1.166/1.499 for radius-sum 0/1/2/3), and
            // the centre drifts by (-1|0, -1|0, -1|0)
            // between blobs. Exhausting every draw
            // combination, three 19-cell blobs centred
            // (0,0,0), (-1,-1,-1), (-2,-2,-2) dedupe to
            // exactly 45 — the maximum. (The old cap of
            // 30 was simply false: seed 4 stamps 32.)
            assert!(cells.len() <= 45, "seed {seed}: {cells:?}");
            if seed == 4 {
                assert_eq!(cells.len(), 32, "{cells:?}");
            }
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len());
            // Drift is only ever negative and a blob
            // reaches at most one cell past its centre,
            // so the exact extent per axis is -3..=+1.
            assert!(cells.iter().all(|c|
                (-3..=1).contains(&(c.0 - 10))
                    && (-3..=1).contains(&(c.1 - 64))
                    && (-3..=1).contains(&(c.2 - 10))),
                "seed {seed}: {cells:?}");
        }
    }

    #[test]
    fn blob_is_translation_invariant_in_all_axes() {
        // Every shape pin above sits at (10, 64, 10):
        // an absolute-coordinate leak (chunk-local
        // masking, sign mishandling in the drift, a
        // y-dependent radius) would pass them while
        // corrupting boulders in far/negative chunks
        // or at other heights. Same seed, support
        // immediately below everywhere, so the centre
        // is the origin and the exact cell list —
        // order included — must be the base list
        // translated, with identical RNG consumption.
        for seed in 0..40i64 {
            let mut base_rng = LegacyRandom::new(seed);
            let base = block_blob_cells((10, 64, 10),
                                        &mut base_rng);
            let base_stream = base_rng.next_long();
            for origin in [(1010, 64, -990),
                           (-100_000, 200, 100_000),
                           (10, MIN_Y + 4, 10)] {
                let mut rng = LegacyRandom::new(seed);
                let cells = block_blob_cells(origin, &mut rng);
                let expect: Vec<_> = base.iter()
                    .map(|c| (c.0 + origin.0 - 10,
                              c.1 + origin.1 - 64,
                              c.2 + origin.2 - 10))
                    .collect();
                assert_eq!(cells, expect,
                           "seed {seed} origin {origin:?}");
                assert_eq!(rng.next_long(), base_stream,
                           "seed {seed} origin {origin:?}");
            }
        }
    }

    #[test]
    fn horizon_place_draw_sequence_offset_sphere_shift() {
        // Pin Horizon's `place` draw sequence exactly,
        // not just determinism/stream length: per blob
        // (three blobs) it draws the radii offsets
        // rx, ry, rz (`next_int_bound(2)` each, x/y/z
        // order), stamps the sphere x-fastest
        // (dz outer, dy, dx inner; distSqr <= radius^2,
        // radius = (rx+ry+rz)*0.333+0.5), then draws
        // the centre shift sx, sy, sz (x/z: draw-1,
        // y: -draw) before the next blob's radii.
        // Grouping all radii or all shifts first, or
        // swapping any axis, still yields a plausible
        // boulder and the same 18-draw stream length,
        // so only this interleaved replay catches it.
        // Descent to resolved support draws nothing,
        // so the replay starts at the first radii draw.
        let mut saw_shift = false;
        for seed in (0..64i64)
            .map(|v| v.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let cells = block_blob_cells((10, 64, 10),
                                         &mut rng);
            let mut replay = LegacyRandom::new(seed);
            let mut centre = [10, 64, 10];
            let mut expect: Vec<(i32, i32, i32)> =
                Vec::new();
            for _ in 0..3 {
                let rx = replay.next_int_bound_panic(2);
                let ry = replay.next_int_bound_panic(2);
                let rz = replay.next_int_bound_panic(2);
                let radius =
                    (rx + ry + rz) as f32 * 0.333 + 0.5;
                for dz in -rz..=rz {
                    for dy in -ry..=ry {
                        for dx in -rx..=rx {
                            if f64::from(
                                dx * dx + dy * dy
                                    + dz * dz)
                                <= f64::from(
                                    radius * radius)
                            {
                                let cell = (
                                    centre[0] + dx,
                                    centre[1] + dy,
                                    centre[2] + dz);
                                if !expect.contains(&cell)
                                {
                                    expect.push(cell);
                                }
                            }
                        }
                    }
                }
                let sx = replay.next_int_bound_panic(2) - 1;
                let sy = -replay.next_int_bound_panic(2);
                let sz = replay.next_int_bound_panic(2) - 1;
                saw_shift |= (sx, sy, sz) != (0, 0, 0);
                centre[0] += sx;
                centre[1] += sy;
                centre[2] += sz;
            }
            assert_eq!(cells, expect, "seed {seed}");
            assert!(!cells.is_empty(), "seed {seed}");
            // Exactly the 18 interleaved draws spent.
            assert_eq!(rng.next_long(),
                       replay.next_long(), "seed {seed}");
        }
        assert!(saw_shift,
                "seed range must exercise centre shift");
    }

    #[test]
    fn guard_alias_canonicalises_to_canonical_spelling() {
        // Every Bedrock alias the guard accepts must
        // read exactly as its canonical spelling, short
        // or `minecraft:`-prefixed; near-miss spellings
        // must not canonicalise into the set.
        for (alias, canonical) in [
            ("flowing_water", "water"),
            ("flowing_lava", "lava"),
            ("grass", "short_grass"),
            ("tallgrass", "short_grass"),
            ("deadbush", "dead_bush"),
            ("light_block", "light"),
            ("light_block_0", "light"),
            ("light_block_15", "light"),
        ] {
            for name in [alias, canonical] {
                assert!(forest_rock_replaceable_earlier(
                    name), "{name}");
                assert!(forest_rock_replaceable_earlier(
                    &format!("minecraft:{name}")), "{name}");
            }
            assert_eq!(
                forest_rock_replaceable_earlier(alias),
                forest_rock_replaceable_earlier(canonical),
                "{alias} vs {canonical}");
        }
        for name in [
            // Bare Bedrock snow is the full block, never
            // canonicalised to the replaceable layer.
            "snow", "minecraft:snow", "snow_block",
            "grass_block", "tallgrass_block",
            "light_block_16", "light_block_07",
            "light_block_-1", "light_blocks",
            "flowing_waterfall", "deadbushes",
            "Minecraft:grass", "minecraft:minecraft:grass",
            " grass", "grass ",
        ] {
            assert!(!forest_rock_replaceable_earlier(name),
                    "{name}");
        }
    }

    #[test]
    fn horizon_descends_to_real_support() {
        // Heightmap origin above ground at y=63: blob
        // centres on the air cell y=64, not on the
        // origin and not buried in the ground cell.
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, 72, 10), &mut rng, &|_, y, _| y == 63);
        assert!(!cells.is_empty());
        assert!(cells.iter().all(|c| (61..=67).contains(&c.1)),
            "{cells:?}");
        // Same stream position as resolving support
        // first: descent itself draws no RNG.
        let mut expect = LegacyRandom::new(5);
        let resolved = block_blob_cells((10, 64, 10), &mut expect);
        assert_eq!(cells, resolved);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn no_support_places_nothing_and_draws_no_rng() {
        let mut rng = LegacyRandom::new(5);
        assert!(cells_on(
            (10, 72, 10), &mut rng, &|_, _, _| false)
            .is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // At/below MIN_Y + 3 Horizon refuses even with
        // support everywhere, still drawing nothing.
        let mut rng = LegacyRandom::new(5);
        assert!(block_blob_cells((0, MIN_Y + 3, 0), &mut rng)
            .is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn descent_stops_at_first_support_in_origin_column() {
        // Non-matching cells above the support are
        // descended through; support in a neighbouring
        // column is never consulted (Horizon descends
        // only x/z of the origin), and a second matching
        // cell below the first changes nothing.
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, 66, 10), &mut rng,
            &|x, y, z| {
                (x == 11 && y == 65 && z == 10)
                    || (x == 10 && z == 10
                        && (y == 62 || y == 60))
            });
        let mut expect = LegacyRandom::new(5);
        let resolved = block_blob_cells((10, 63, 10), &mut expect);
        assert_eq!(cells, resolved);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn descent_queries_only_below_cells_down_to_floor() {
        // Exact Horizon descent query contract, not
        // just the outcome: only the cell *below* the
        // moving origin is consulted, in descending
        // order, stopping at the first support. A
        // support match at the origin cell itself is
        // never queried and does not stop descent
        // (a `>=`-style rewrite checking the origin
        // would centre one cell too high), and
        // nothing below the first support is read.
        use std::cell::RefCell;
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, 66, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                x == 10 && z == 10 && (y == 66 || y == 62)
            });
        assert_eq!(*queried.borrow(),
                   vec![(10, 65, 10), (10, 64, 10),
                        (10, 63, 10), (10, 62, 10)]);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells,
                   block_blob_cells((10, 63, 10),
                                    &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // Support immediately below: exactly one
        // query, no descent, centre stays the origin.
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, 66, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                y == 65
            });
        assert_eq!(*queried.borrow(), vec![(10, 65, 10)]);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells,
                   block_blob_cells((10, 66, 10),
                                    &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // No support near the floor: descent queries
        // down to `MIN_Y + 3` and no deeper (Horizon's
        // loop guard is `origin > MIN_Y + 3`, so the
        // last origin is `MIN_Y + 4` and its below
        // cell `MIN_Y + 3` is the final query), then
        // places nothing and draws no RNG. An
        // off-by-one guard would either query
        // `MIN_Y + 2` or stop a cell early.
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, MIN_Y + 6, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                false
            });
        assert!(cells.is_empty());
        assert_eq!(*queried.borrow(),
                   vec![(10, MIN_Y + 5, 10),
                        (10, MIN_Y + 4, 10),
                        (10, MIN_Y + 3, 10)]);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn descent_depth_does_not_change_cells_or_rng() {
        // The depth pins above descend at most eight
        // cells, or start already near the floor: a
        // capped/budgeted descent (or one drawing RNG
        // per step) would pass them while stranding
        // boulders whose heightmap origin sits far
        // above their support. Pin the extremes.
        use std::cell::RefCell;
        // Full-height descent: origin `MAX_Y + 1`
        // (the highest `forest_rock_cells_at_earlier` can
        // pass) down to support at y=63 queries every
        // below-cell exactly once, in order, and
        // stamps/RNG-matches resolving support first.
        for seed in [0i64, 5, 39] {
            let queried = RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(seed);
            let cells = cells_on(
                (10, MAX_Y + 1, 10), &mut rng,
                &|x, y, z| {
                    queried.borrow_mut().push((x, y, z));
                    x == 10 && z == 10 && y == 63
                });
            assert_eq!(
                *queried.borrow(),
                (63..=MAX_Y).rev()
                    .map(|y| (10, y, 10))
                    .collect::<Vec<_>>(),
                "seed {seed}");
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(
                cells,
                block_blob_cells((10, 64, 10),
                                 &mut expect),
                "seed {seed}");
            assert_eq!(rng.next_long(),
                       expect.next_long(), "seed {seed}");
        }
        // Deepest usable support from an ordinary
        // origin: `MIN_Y + 3` is reached and stamps
        // centred at `MIN_Y + 4`, however far above
        // it the descent started.
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, 72, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                x == 10 && z == 10 && y == MIN_Y + 3
            });
        assert_eq!(
            *queried.borrow(),
            (MIN_Y + 3..=71).rev()
                .map(|y| (10, y, 10))
                .collect::<Vec<_>>());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(
            cells,
            block_blob_cells((10, MIN_Y + 4, 10),
                             &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // One cell deeper is out of reach at any
        // depth: support only at `MIN_Y + 2` is never
        // even queried from y=72 (same query sequence
        // as the usable case above, but its final
        // `MIN_Y + 3` query does not match), so
        // nothing stamps and no RNG is drawn.
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (10, 72, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                x == 10 && z == 10 && y == MIN_Y + 2
            });
        assert!(cells.is_empty());
        assert_eq!(
            *queried.borrow(),
            (MIN_Y + 3..=71).rev()
                .map(|y| (10, y, 10))
                .collect::<Vec<_>>());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn descent_depth_preserves_in_square_distribution() {
        // Composition pin: the depth pins above all
        // descend one column (x == z == 10), and the
        // in-square distribution pin stops at the
        // `forest_rock_attempt` return. A descent that
        // transposed/clamped the landed column, dropped
        // edge columns (lx/lz 0 or 15) only once it had
        // to descend, capped its scan, or drew RNG per
        // descent step would pass both separately while
        // skewing where boulders actually stamp. Run
        // the same 4800-seed sweep as the distribution
        // pin (1601 passes, per-value counts 81..=112,
        // 255 cells, 120 diagonal) through real
        // descent in an asymmetric chunk, rotating the
        // extra height above the centre by seed index
        // so every depth bucket draws from the whole
        // square: cells, exact query column/order and
        // stream must match resolving support first at
        // every depth, and the landed distribution
        // must stay uniform, edges included, in every
        // bucket.
        use std::cell::RefCell;
        const EXTRA: [i32; 4] = [0, 2, 17, 128];
        let mut passes = 0usize;
        let mut lx_counts = [0usize; 16];
        let mut lz_counts = [0usize; 16];
        let mut covered = [false; 256];
        let mut diagonal = 0usize;
        let mut bucket_passes = [0usize; 4];
        // Per bucket: lx == 0, lx == 15, lz == 0,
        // lz == 15 landings (each ~25 expected).
        let mut bucket_edges = [[0usize; 4]; 4];
        // Per-depth in-square cross-tab: every
        // lx/lz value, covered cell and diagonal
        // hit, split by descent-depth bucket.
        let mut bucket_lx_counts = [[0usize; 16]; 4];
        let mut bucket_lz_counts = [[0usize; 16]; 4];
        let mut bucket_covered = [[false; 256]; 4];
        let mut bucket_diagonal = [0usize; 4];
        for index in 0..4800i64 {
            let seed =
                index.wrapping_mul(2_654_435_761);
            let mut rng = LegacyRandom::new(seed);
            let Some((lx, lz)) =
                forest_rock_attempt(&mut rng)
            else {
                continue;
            };
            assert!((0..16).contains(&lx), "lx {lx}");
            assert!((0..16).contains(&lz), "lz {lz}");
            let bucket = (index % 4) as usize;
            let extra = EXTRA[bucket];
            // Asymmetric chunk (-2, 3): a transposed
            // descent column lands in another chunk.
            let (x, z) = (-32 + lx, 48 + lz);
            let queried = RefCell::new(Vec::new());
            let cells = cells_on(
                (x, 64 + extra, z), &mut rng,
                &|qx, qy, qz| {
                    queried.borrow_mut()
                        .push((qx, qy, qz));
                    (qx, qy, qz) == (x, 63, z)
                });
            assert_eq!(
                *queried.borrow(),
                (63..=63 + extra).rev()
                    .map(|y| (x, y, z))
                    .collect::<Vec<_>>(),
                "seed {seed} extra {extra}");
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(
                forest_rock_attempt(&mut expect),
                Some((lx, lz)), "seed {seed}");
            assert_eq!(
                cells,
                block_blob_cells((x, 64, z),
                                 &mut expect),
                "seed {seed} extra {extra}");
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "seed {seed} extra {extra}");
            // Landed stamp, not just the attempt
            // column: support was found, so every
            // pass stamps, and every stamped cell
            // lies in the exact Horizon extent
            // -3..=+1 around the landed centre
            // (x, 64, z) at every descent depth —
            // a depth-dependent drift/clamp of the
            // stamp itself cannot hide behind the
            // attempt-column counts below.
            assert!(!cells.is_empty(),
                    "seed {seed} extra {extra}");
            assert!(cells.iter().all(|c|
                (-3..=1).contains(&(c.0 - x))
                    && (-3..=1).contains(&(c.1 - 64))
                    && (-3..=1).contains(&(c.2 - z))),
                "seed {seed} extra {extra}: {cells:?}");
            passes += 1;
            lx_counts[lx as usize] += 1;
            lz_counts[lz as usize] += 1;
            covered[(lx * 16 + lz) as usize] = true;
            if lx == lz {
                diagonal += 1;
            }
            bucket_passes[bucket] += 1;
            bucket_lx_counts[bucket][lx as usize] += 1;
            bucket_lz_counts[bucket][lz as usize] += 1;
            bucket_covered[bucket]
                [(lx * 16 + lz) as usize] = true;
            if lx == lz {
                bucket_diagonal[bucket] += 1;
            }
            for (slot, hit) in [
                lx == 0, lx == 15, lz == 0, lz == 15,
            ].into_iter().enumerate() {
                if hit {
                    bucket_edges[bucket][slot] += 1;
                }
            }
        }
        assert!((1500..=1700).contains(&passes),
                "{passes}");
        for (axis, counts) in
            [("lx", lx_counts), ("lz", lz_counts)]
        {
            for (value, count) in
                counts.into_iter().enumerate()
            {
                assert!((70..=130).contains(&count),
                        "{axis} {value}: {count}");
            }
        }
        let cells_covered =
            covered.into_iter().filter(|&h| h).count();
        assert!(cells_covered >= 240,
                "{cells_covered}");
        assert!((70..=170).contains(&diagonal),
                "{diagonal}");
        // Exact deterministic bucket counts (same
        // sweep as above; verified against the
        // legacy LCG stream): no depth may starve
        // or swallow the square, and every edge
        // lands at every depth. Loose bands alone
        // would pass a depth that dropped a
        // quarter of its edge columns.
        assert_eq!(bucket_passes,
                   [408, 391, 390, 412]);
        assert_eq!(bucket_edges, [
            [27, 30, 22, 28],
            [28, 18, 30, 27],
            [33, 31, 23, 26],
            [24, 29, 27, 27],
        ]);
        // Exact per-depth in-square census (same
        // deterministic sweep): every lx/lz value,
        // covered-cell count and diagonal hit at
        // every descent depth, not just the loose
        // bands below. A depth that swapped,
        // clamped or dropped even one interior
        // column/row landing while keeping its
        // pass/edge totals breaks one of these.
        assert_eq!(bucket_lx_counts, [
            [27, 24, 21, 23, 23, 34, 29, 25,
             23, 17, 20, 27, 28, 30, 27, 30],
            [28, 25, 28, 24, 32, 22, 21, 20,
             18, 27, 19, 29, 28, 26, 26, 18],
            [33, 22, 26, 27, 22, 19, 24, 24,
             20, 18, 24, 27, 23, 25, 25, 31],
            [24, 32, 25, 24, 20, 25, 27, 25,
             27, 19, 22, 26, 30, 30, 27, 29],
        ]);
        assert_eq!(bucket_lz_counts, [
            [22, 31, 24, 28, 23, 29, 24, 23,
             31, 28, 29, 20, 21, 26, 21, 28],
            [30, 18, 27, 22, 24, 22, 25, 24,
             25, 25, 22, 19, 25, 23, 33, 27],
            [23, 19, 20, 24, 22, 24, 28, 27,
             27, 25, 33, 24, 26, 20, 22, 26],
            [27, 31, 12, 30, 29, 34, 24, 19,
             25, 24, 26, 22, 28, 28, 26, 27],
        ]);
        assert_eq!(
            bucket_covered.map(|cells| cells
                .into_iter().filter(|&h| h).count()),
            [200, 205, 208, 213]);
        assert_eq!(bucket_diagonal, [29, 30, 30, 31]);
        // Descent-depth x in-square bands: each
        // bucket holds ~400 of the 4800 seeds'
        // passes, so a uniform draw lands ~25
        // times on every lx and lz value at every
        // depth (this sweep: 12..=34), covers
        // ~202 of 256 cells per bucket (here
        // 200..=213) and hits the diagonal ~25
        // times per bucket (here 29..=31). The
        // overall bands and edge counts above
        // would still pass a depth that dropped
        // or doubled an interior column/row, or
        // collapsed onto the diagonal, while
        // another depth compensated; these
        // per-depth bands cannot. Bands stay
        // loose around the means, tight enough
        // that a dropped (0), clamped/doubled
        // (~50) or diagonal-only landing at any
        // single depth breaks one.
        for bucket in 0..4 {
            for (axis, counts) in [
                ("lx", bucket_lx_counts[bucket]),
                ("lz", bucket_lz_counts[bucket]),
            ] {
                for (value, count) in
                    counts.into_iter().enumerate()
                {
                    assert!(
                        (10..=40).contains(&count),
                        "bucket {bucket} {axis} \
                         {value}: {count}");
                }
            }
            let covered = bucket_covered[bucket]
                .into_iter().filter(|&h| h).count();
            assert!((180..=230).contains(&covered),
                    "bucket {bucket} covered {covered}");
            assert!(
                (12..=45)
                    .contains(&bucket_diagonal[bucket]),
                "bucket {bucket} diagonal {}",
                bucket_diagonal[bucket]);
        }
    }

    #[test]
    fn descent_depth_distribution_over_support_heights() {
        // The distribution pin above varies the extra
        // height above a fixed centre (y=64, a chunk
        // section boundary) at only four depths
        // (0/2/17/128): a descent that snapped or
        // quantised the landed centre to a section
        // boundary or sea level, or mishandled the
        // depths between the sampled ones, would pass
        // it while landing boulders at the wrong
        // height on real terrain. Pin the depth
        // distribution itself: same 4800-seed sweep,
        // fixed origin y=72, support cycling through
        // every descent depth 0..=63 by seed index, so
        // landed centres run 72 down to 9 across
        // section boundaries. Every depth must query
        // exactly its below-cells in order, stamp
        // identically to resolving that support first
        // (extent -3..=+1 around the landed centre,
        // not around the origin), and draw no RNG
        // for the descent; the per-depth and
        // per-centre censuses below are exact for
        // this sweep (verified against the legacy LCG
        // stream), so no depth or landed height may
        // starve, swallow or shift into a neighbour.
        use std::cell::RefCell;
        const ORIGIN_Y: i32 = 72;
        let mut passes = 0usize;
        let mut depth_counts = [0usize; 64];
        // Indexed by centre_y - 9: centres 9..=72.
        let mut centre_counts = [0usize; 64];
        let mut depth_sum = 0usize;
        for index in 0..4800i64 {
            let seed =
                index.wrapping_mul(2_654_435_761);
            let mut rng = LegacyRandom::new(seed);
            let Some((lx, lz)) =
                forest_rock_attempt(&mut rng)
            else {
                continue;
            };
            let depth = (index % 64) as usize;
            let support_y =
                ORIGIN_Y - 1 - depth as i32;
            let centre_y = support_y + 1;
            // Asymmetric chunk (-2, 3), as above: a
            // transposed descent column lands in
            // another chunk at every depth.
            let (x, z) = (-32 + lx, 48 + lz);
            let queried = RefCell::new(Vec::new());
            let cells = cells_on(
                (x, ORIGIN_Y, z), &mut rng,
                &|qx, qy, qz| {
                    queried.borrow_mut()
                        .push((qx, qy, qz));
                    (qx, qy, qz) == (x, support_y, z)
                });
            assert_eq!(
                *queried.borrow(),
                (support_y..ORIGIN_Y).rev()
                    .map(|y| (x, y, z))
                    .collect::<Vec<_>>(),
                "seed {seed} depth {depth}");
            assert_eq!(queried.borrow().len(),
                       depth + 1,
                       "seed {seed} depth {depth}");
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(
                forest_rock_attempt(&mut expect),
                Some((lx, lz)), "seed {seed}");
            assert_eq!(
                cells,
                block_blob_cells((x, centre_y, z),
                                 &mut expect),
                "seed {seed} depth {depth}");
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "seed {seed} depth {depth}");
            assert!(!cells.is_empty(),
                    "seed {seed} depth {depth}");
            assert!(cells.iter().all(|c|
                (-3..=1).contains(&(c.0 - x))
                    && (-3..=1)
                        .contains(&(c.1 - centre_y))
                    && (-3..=1).contains(&(c.2 - z))),
                "seed {seed} depth {depth}: {cells:?}");
            passes += 1;
            depth_counts[depth] += 1;
            centre_counts[(centre_y - 9) as usize] += 1;
            depth_sum += depth;
        }
        assert_eq!(passes, 1601);
        // Exact per-depth census, depths 0..=63
        // (75 seeds each, ~25 passes expected; this
        // sweep: 17..=33). A dropped depth (0), a
        // depth folded into its neighbour (~50/0)
        // or a capped scan starving deep depths
        // breaks this even if the total survives.
        assert_eq!(depth_counts, [
             33, 28, 24, 22, 20, 25, 23, 28,
             24, 23, 32, 26, 25, 24, 23, 26,
             21, 17, 22, 25, 25, 23, 28, 26,
             29, 21, 31, 29, 32, 23, 24, 26,
             21, 25, 26, 26, 27, 26, 24, 20,
             27, 28, 20, 24, 23, 24, 23, 20,
             25, 25, 17, 28, 21, 30, 26, 28,
             28, 26, 24, 29, 27, 23, 23, 29,
        ]);
        // Exact landed-centre census, centres
        // 9..=72: the depth census read from the
        // other end, asserted separately so a
        // centre snap/shift cannot hide behind a
        // correct query count.
        assert_eq!(centre_counts, [
             29, 23, 23, 27, 29, 24, 26, 28,
             28, 26, 30, 21, 28, 17, 25, 25,
             20, 23, 24, 23, 24, 20, 28, 27,
             20, 24, 26, 27, 26, 26, 25, 21,
             26, 24, 23, 32, 29, 31, 21, 29,
             26, 28, 23, 25, 25, 22, 17, 21,
             26, 23, 24, 25, 26, 32, 23, 24,
             28, 23, 25, 20, 22, 24, 28, 33,
        ]);
        // Depth-band totals (0..=15, 16..=31,
        // 32..=47, 48..=63) and the depth sum: no
        // band may absorb another's landings.
        assert_eq!(
            depth_counts.chunks(16)
                .map(|band| band.iter().sum::<usize>())
                .collect::<Vec<_>>(),
            vec![406, 402, 384, 409]);
        assert_eq!(depth_sum, 50_467);
        for (depth, count) in
            depth_counts.into_iter().enumerate()
        {
            assert!((10..=40).contains(&count),
                    "depth {depth}: {count}");
        }
    }

    #[test]
    fn descent_column_and_floor_queries_are_exact() {
        // Every descent pin above sits at x == z == 10,
        // so a transposed (z, y, x) descent query (or a
        // centre stamped in the transposed column)
        // would pass them all. Use an asymmetric
        // origin with decoy support in the transposed
        // column and a higher neighbouring column:
        // only the origin column is queried, in
        // descending below-cell order, and the blob
        // centres over the first support there.
        use std::cell::RefCell;
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (-7, 66, 13), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                (x, y, z) == (13, 65, -7)
                    || (x, y, z) == (-6, 65, 13)
                    || (x, y, z) == (-7, 62, 13)
            });
        assert_eq!(*queried.borrow(), vec![
            (-7, 65, 13), (-7, 64, 13),
            (-7, 63, 13), (-7, 62, 13)]);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells,
                   block_blob_cells((-7, 63, 13),
                                    &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // Floor boundary, exact query counts: the
        // lowest usable origin (`MIN_Y + 4`) queries
        // its one below cell (`MIN_Y + 3`) and stamps
        // centred there; one cell lower (and below
        // that) Horizon refuses before querying at
        // all, even with support everywhere, drawing
        // no RNG. The pins above reach `MIN_Y + 3`
        // only from far above, and refuse at
        // `MIN_Y + 3` without counting queries.
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on(
            (-7, MIN_Y + 4, 13), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                (x, y, z) == (-7, MIN_Y + 3, 13)
            });
        assert_eq!(*queried.borrow(),
                   vec![(-7, MIN_Y + 3, 13)]);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells,
                   block_blob_cells(
                       (-7, MIN_Y + 4, 13), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        for origin_y in [MIN_Y + 3, MIN_Y + 2] {
            let queried = RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(5);
            let cells = cells_on(
                (-7, origin_y, 13), &mut rng,
                &|x, y, z| {
                    queried.borrow_mut().push((x, y, z));
                    true
                });
            assert!(cells.is_empty(), "origin {origin_y}");
            assert!(queried.borrow().is_empty(),
                    "origin {origin_y}: {:?}", queried.borrow());
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "origin {origin_y}");
        }
    }

    #[test]
    fn descent_support_at_build_ceiling_centres_above_it() {
        // Ceiling boundary of the descent pins: they
        // descend *from* `MAX_Y + 1` to support far
        // below, and the clamp pin's support is at
        // y=63, so support exactly at `MAX_Y` -- the
        // highest cell worldgen can hold -- is never
        // the first match. It must stop descent after
        // exactly one below-cell query and centre the
        // blob at `MAX_Y + 1` (stamps above the ceiling
        // are recorded for the caller's clip, not
        // dropped here), identically whether the
        // origin starts at `MAX_Y + 1` or above it and
        // is clamped down to it first. Decoy support
        // at the origin cell itself and in transposed
        // / neighbouring columns must not be queried
        // or stop the descent a cell higher.
        use std::cell::RefCell;
        for origin_y in [MAX_Y + 1, MAX_Y + 2, MAX_Y + 100] {
            let queried = RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(5);
            let cells = cells_on(
                (-7, origin_y, 13), &mut rng,
                &|x, y, z| {
                    queried.borrow_mut().push((x, y, z));
                    (x, y, z) == (-7, MAX_Y, 13)
                        || (x, y, z) == (-7, MAX_Y + 1, 13)
                        || (x, y, z) == (13, MAX_Y, -7)
                        || (x, y, z) == (-6, MAX_Y, 13)
                });
            assert_eq!(*queried.borrow(),
                       vec![(-7, MAX_Y, 13)],
                       "origin_y {origin_y}");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(
                cells,
                block_blob_cells(
                    (-7, MAX_Y + 1, 13), &mut expect),
                "origin_y {origin_y}");
            assert!(!cells.is_empty(),
                    "origin_y {origin_y}");
            assert!(cells.iter().all(|c|
                (-10..=-6).contains(&c.0)
                    && (MAX_Y - 2..=MAX_Y + 2)
                        .contains(&c.1)
                    && (10..=14).contains(&c.2)),
                "origin_y {origin_y}: {cells:?}");
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "origin_y {origin_y}");
        }
    }

    #[test]
    fn forest_rock_biome_set_is_exact() {
        // Pin the current gate by constant and raw id:
        // exactly 32/33/160, so a renamed or
        // renumbered constant cannot drift silently.
        assert_eq!(BIOME_OLD_GROWTH_PINE, 32);
        assert_eq!(BIOME_OLD_GROWTH_PINE_HILLS, 33);
        assert_eq!(BIOME_OLD_GROWTH_SPRUCE, 160);
        for biome in [
            BIOME_OLD_GROWTH_PINE,
            BIOME_OLD_GROWTH_PINE_HILLS,
            BIOME_OLD_GROWTH_SPRUCE,
        ] {
            assert!(forest_rock_biome(biome), "{biome}");
        }
        for biome in [32, 33, 160] {
            assert!(forest_rock_biome(biome), "{biome}");
        }
        // Near misses: plain taiga/hills, snowy taiga,
        // old-growth birch (155) and plains get no
        // rock. 161 (redwood_taiga_hills_mutated) is
        // UNPROVEN and deliberately excluded — see
        // the note on `forest_rock_biome`; do not
        // move it into the passing set without the
        // supervisor-verified proof named there.
        for biome in [5, 19, 30, 31, 155, 161, 1, 0, -1] {
            assert!(!forest_rock_biome(biome), "{biome}");
        }
    }

    #[test]
    fn gate_alias_ids_stamp_nothing_in_composition() {
        // The compile-time pin above proves the
        // predicate itself rejects truncation aliases,
        // but not that the production composition
        // consults it on the untruncated column id: a
        // caller-side `as u8`/`as i16` (or a widened
        // match in the composition) would stamp for
        // 288/416/-224 while every predicate pin stayed
        // green. Pin the aliases end to end: on a
        // rarity pass the column is read once, ground
        // and earlier are never consulted, nothing
        // stamps, and only the attempt draw is spent.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        for biome in [
            32 + 256, 33 + 256, 160 + 256,
            32 - 256, 33 - 256, 160 - 256,
            32 + 65536, 33 + 65536, 160 + 65536,
            32 - 65536, 33 - 65536, 160 - 65536,
            -32, -33, -160, -161,
            i32::MIN + 32, i32::MIN + 160,
            i32::MAX - 160, i32::MAX - 32,
        ] {
            assert!(!forest_rock_biome(biome), "{biome}");
            let cols = Cell::new(0);
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| {
                    cols.set(cols.get() + 1);
                    (71, biome)
                },
                |_, _, _| {
                    grounds.set(grounds.get() + 1);
                    Some(63)
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("spruce_log")
                })
                .expect("alias attempt succeeds empty");
            assert!(cells.is_empty(), "{biome}");
            assert_eq!(cols.get(), 1, "{biome}");
            assert_eq!(grounds.get(), 0, "{biome}");
            assert_eq!(earliers.get(), 0, "{biome}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{biome}");
        }
        // Same-seed control: the exact gate ids stamp
        // through the same composition, so the empty
        // alias results are the gate, not rarity,
        // support or geometry.
        for biome in [32, 33, 160] {
            let cells = chunk_attempt(
                -2, 3, &mut LegacyRandom::new(pass_seed),
                |_, _| (71, biome),
                |_, _, _| Some(63));
            assert!(!cells.is_empty(), "{biome}");
        }
    }

    #[test]
    fn chunk_origin_overflow_draws_and_calls_nothing() {
        // The overflow guard runs before the attempt
        // draw: a chunk whose block origin cannot be
        // represented stamps nothing, spends no RNG,
        // and consults none of the caller's closures
        // (a guard moved after `forest_rock_attempt`
        // would silently shift the feature stream).
        // Both axes and both signs, just past the
        // largest/smallest representable origin.
        for (cx, cz) in [
            (i32::MAX / 16 + 1, 0),
            (0, i32::MAX / 16 + 1),
            (i32::MIN / 16 - 1, 0),
            (0, i32::MIN / 16 - 1),
        ] {
            let mut rng = LegacyRandom::new(5);
            let cells = forest_rock_chunk_attempt(
                cx, cz, &mut rng,
                |_, _| panic!("column consulted on overflow"),
                |_, _, _| panic!("ground consulted on overflow"),
                |_, _, _| panic!("earlier consulted on overflow"))
                .expect("overflow attempt succeeds empty");
            assert!(cells.is_empty(), "chunk ({cx}, {cz})");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "chunk ({cx}, {cz}) drew RNG");
        }
        // Boundary just inside representability: the
        // largest mul-valid origin still spends exactly
        // the attempt draw (no cell RNG), then stamps
        // nothing via the i32-edge margin — and the
        // earlier guard is never consulted on the
        // empty cell list. Pin both axes: a margin
        // check that only guarded x would let the
        // z-edge blob overflow/wrap its cell coords.
        let mut checked_pass = false;
        for seed in (0..120i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            if forest_rock_attempt(
                &mut LegacyRandom::new(seed)).is_none()
            {
                continue;
            }
            checked_pass = true;
            for (cx, cz) in
                [(i32::MAX / 16, 0), (0, i32::MAX / 16)]
            {
                let mut expect = LegacyRandom::new(seed);
                assert!(forest_rock_attempt(&mut expect)
                    .is_some(), "seed {seed}");
                let mut rng = LegacyRandom::new(seed);
                let cells = forest_rock_chunk_attempt(
                    cx, cz, &mut rng,
                    |_, _| (71, BIOME_OLD_GROWTH_PINE),
                    |_, _, _| Some(63),
                    |_, _, _| panic!(
                        "earlier consulted on empty"))
                    .expect("edge attempt succeeds empty");
                assert!(cells.is_empty(),
                        "seed {seed} chunk ({cx}, {cz})");
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "seed {seed} chunk ({cx}, {cz})");
            }
            break;
        }
        assert!(checked_pass, "no rarity pass in seed sweep");
    }

    #[test]
    fn biome_161_unproven_excluded_and_neighbours_gated() {
        // 161 (redwood_taiga_hills_mutated) is OUT:
        // its forest_rock membership is UNPROVEN in
        // this lane (see the note on
        // `forest_rock_biome`) and must not be added
        // without supervisor-verified BDS proof in
        // tree. It sits directly beside old-growth
        // spruce (160), so pin the adjacency: 160
        // passes, 159/161/162 fail — an off-by-one
        // or a widened range fails here.
        assert_eq!(BIOME_OLD_GROWTH_SPRUCE, 160);
        assert!(forest_rock_biome(160));
        for biome in [159, 161, 162] {
            assert!(!forest_rock_biome(biome), "{biome}");
        }
        // Exhaustive exactness, not samples: over a
        // wide id range only 32/33/160 pass, and the
        // i32 extremes / negated 161 fail too (no
        // wrap or sign aliasing).
        for biome in -1024..=1024 {
            assert_eq!(
                forest_rock_biome(biome),
                matches!(biome, 32 | 33 | 160),
                "{biome}");
        }
        for biome in
            [i32::MIN, i32::MIN + 1, -161, i32::MAX - 1, i32::MAX]
        {
            assert!(!forest_rock_biome(biome), "{biome}");
        }
        // Production composition, not just the
        // predicate: on biome 161 a rarity pass reads
        // the column once, never scans ground and
        // stamps nothing, spending only the attempt
        // draw; a rarity miss reads neither closure.
        use std::cell::Cell;
        let mut passes = 0;
        // Knuth-spread seeds: consecutive small seeds'
        // first `next_float` is ~0.73 for all of them
        // (Java LCG), so a plain 0..120 sweep would
        // never pass float rarity (see attempt test).
        for seed in (0..120i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let cols = Cell::new(0);
            let grounds = Cell::new(0);
            let mut rng = LegacyRandom::new(seed);
            let cells = chunk_attempt(
                -2, 3, &mut rng,
                |_, _| { cols.set(cols.get() + 1); (71, 161) },
                |_, _, _| { grounds.set(grounds.get() + 1);
                             Some(63) });
            let mut expect = LegacyRandom::new(seed);
            let attempt = forest_rock_attempt(&mut expect);
            if attempt.is_some() {
                passes += 1;
            }
            assert_eq!(cols.get(),
                       usize::from(attempt.is_some()),
                       "seed {seed}");
            assert_eq!(grounds.get(), 0, "seed {seed}");
            assert!(cells.is_empty(), "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
        }
        assert!(passes > 0);
        // Same-seed control: spruce (160) stamps with
        // one ground scan, while 161 stamps nothing
        // with no ground scan — proving the empty
        // 161 result above is the biome gate, not
        // rarity, support or geometry.
        // Knuth spread, as above: no small seed in
        // 0..100 passes float rarity.
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
            forest_rock_attempt(&mut LegacyRandom::new(seed))
                .is_some()
        }).expect("a passing seed exists");
        let grounds = Cell::new(0);
        let spruce_cells = chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| { grounds.set(grounds.get() + 1);
                         Some(63) });
        assert!(!spruce_cells.is_empty());
        assert_eq!(grounds.get(), 1);
        let grounds = Cell::new(0);
        let cells = chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |_, _| (71, 161),
            |_, _, _| { grounds.set(grounds.get() + 1);
                         Some(63) });
        assert!(cells.is_empty());
        assert_eq!(grounds.get(), 0);
    }

    #[test]
    fn forest_rock_ground_set_is_exact() {
        // Exhaustive allowed set: every vanilla
        // `can_place_on` (`matching_blocks`) member
        // passes, by its exact Bedrock name.
        for name in [
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:podzol",
            "minecraft:coarse_dirt",
        ] {
            assert!(forest_rock_can_place_on(name), "{name}");
        }
        // Representative disallowed ground / non-ground:
        // rock, loose and soil-like blocks outside the
        // set, fluids, air and foliage never support a
        // forest rock, so descent passes through them.
        for name in [
            "minecraft:stone",
            "minecraft:sand",
            "minecraft:gravel",
            "minecraft:mycelium",
            "minecraft:moss_block",
            "minecraft:grass",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:leaves",
            "minecraft:oak_leaves",
            "minecraft:spruce_leaves",
            "minecraft:rooted_dirt",
            "minecraft:mossy_cobblestone",
            "",
        ] {
            assert!(!forest_rock_can_place_on(name), "{name}");
        }
        // Exact-name match only: no un-namespaced,
        // case-folded, padded or prefix/suffix variant
        // of an allowed name slips through.
        for name in [
            "dirt",
            "grass_block",
            "podzol",
            "coarse_dirt",
            "minecraft:Dirt",
            "minecraft:dirt ",
            " minecraft:dirt",
            "minecraft:dirts",
            "minecraft:grass_blocks",
            "minecraft:coarse_dirt_block",
        ] {
            assert!(!forest_rock_can_place_on(name), "{name}");
        }
        // Overlay spelling is exactly the same four
        // blocks under either spelling (8 names), no
        // wider -- the overlay predicate previously
        // had only sampled indirect negatives, so a
        // widening to short air/soil/log names or a
        // dropped short spelling passed unnoticed.
        let overlay_allowed = [
            "dirt",
            "grass_block",
            "podzol",
            "coarse_dirt",
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:podzol",
            "minecraft:coarse_dirt",
        ];
        for name in overlay_allowed {
            assert!(forest_rock_can_place_on_overlay(name),
                    "{name}");
        }
        let overlay_rejected = [
            "",
            "air",
            "minecraft:air",
            "cave_air",
            "void_air",
            "stone",
            "minecraft:stone",
            "spruce_log",
            "spruce_leaves",
            "mud",
            "minecraft:mud",
            "clay",
            "rooted_dirt",
            "dirt_path",
            "grass_path",
            "mycelium",
            "moss_block",
            "Dirt",
            "Podzol",
            "dirt ",
            " podzol",
            "grass_blocks",
            "coarse-dirt",
            "minecraft:dirt_block",
            "minecraft:minecraft:dirt",
        ];
        for name in overlay_rejected {
            assert!(!forest_rock_can_place_on_overlay(name),
                    "{name}");
        }
        // Exact counts over the combined 33-name
        // candidate set (8 allowed + 25 rejected):
        // overlay admits exactly 8, the strict
        // terrain predicate exactly the 4 prefixed
        // names. Widening either predicate to any
        // rejected name, narrowing it by dropping an
        // allowed spelling, or collapsing the
        // strict/overlay divergence changes a count.
        assert_eq!(
            overlay_allowed.iter()
                .chain(&overlay_rejected)
                .filter(|&&name|
                    forest_rock_can_place_on_overlay(name))
                .count(),
            8);
        assert_eq!(
            overlay_allowed.iter()
                .chain(&overlay_rejected)
                .filter(|&&name|
                    forest_rock_can_place_on(name))
                .count(),
            4);
        assert_eq!(FOREST_ROCK_BLOCK, "minecraft:mossy_cobblestone");
    }

    #[test]
    fn ground_name_state_or_double_namespace_never_supports() {
        // The exact-name pin above covers padding,
        // case and prefix/suffix near misses, but not
        // the two spellings a caller could plausibly
        // hand in by mistake: a state-suffixed name
        // (as stored in overlay cells) and a doubly
        // namespaced name. Neither is a registry name
        // the ground snapshot can report, so both must
        // fail closed rather than be normalised into
        // support — a normalising rewrite would let a
        // malformed snapshot centre boulders on cells
        // vanilla descent passes through.
        for name in [
            "minecraft:dirt[dirt_type=normal]",
            "minecraft:grass_block[]",
            "minecraft:podzol[snowy_bit=false]",
            "minecraft:minecraft:dirt",
            "minecraft:/dirt",
            "minecraft:dirt/dirt",
        ] {
            assert!(!forest_rock_can_place_on(name), "{name}");
        }
        // Through the production scan, not just the
        // predicate: a state-suffixed dirt cap is
        // descended through to the plain dirt below,
        // and a column whose only dirt is
        // state-suffixed has no support at all.
        assert_eq!(
            forest_rock_ground_y_overlay(
                64, |_| None, |_| false, |y| match y {
                64 => "minecraft:dirt[dirt_type=normal]",
                63 => "minecraft:dirt",
                _ => "minecraft:stone",
            }),
            Some(63));
        assert_eq!(
            forest_rock_ground_y_overlay(
                64, |_| None, |_| false, |y| match y {
                64 => "minecraft:minecraft:grass_block",
                _ => "minecraft:stone",
            }),
            None);
    }

    #[test]
    fn ground_dirt_family_neighbours_never_support() {
        // The exact-set pin names rock/loose/foliage
        // non-members, but not the closest widening
        // mistake: dirt-family / soil neighbours a
        // terrain snapshot really reports near taiga
        // columns. Vanilla `matching_blocks` is the
        // four names only, so none of these may
        // support — widening to "soil-like" ground
        // would centre boulders on mud/clay/path
        // caps vanilla descent passes through.
        for name in [
            "minecraft:mud",
            "minecraft:packed_mud",
            "minecraft:clay",
            "minecraft:farmland",
            "minecraft:dirt_path",
            "minecraft:muddy_mangrove_roots",
        ] {
            assert!(!forest_rock_can_place_on(name), "{name}");
            // Through the production scan: the
            // neighbour cap is descended through to
            // allowed ground below, and a column
            // whose only soil is the neighbour has
            // no support at all.
            assert_eq!(
                forest_rock_ground_y_overlay(
                    64, |_| None, |_| false, |y| match y {
                    64 => name,
                    63 => "minecraft:coarse_dirt",
                    _ => "minecraft:stone",
                }),
                Some(63), "{name}");
            assert_eq!(
                forest_rock_ground_y_overlay(
                    64, |_| None, |_| false, |y| match y {
                    64 => name,
                    _ => "minecraft:stone",
                }),
                None, "{name}");
        }
        // Spelling complement: the pins above fold
        // neither namespace case nor tab padding
        // nor hyphenated ids — exact match only.
        for name in [
            "Minecraft:dirt",
            "MINECRAFT:dirt",
            "minecraft:dirt\t",
            "minecraft:grass-block",
            "minecraft:coarse-dirt",
        ] {
            assert!(!forest_rock_can_place_on(name), "{name}");
        }
    }

    #[test]
    fn ground_path_and_rooted_aliases_never_support() {
        // Path/rooted-dirt blocks under BOTH spellings:
        // Bedrock `grass_path`/`dirt_with_roots` and
        // Java `dirt_path`/`rooted_dirt`. None is in
        // vanilla `forest_rock` `matching_blocks`
        // (dirt, grass_block, podzol, coarse_dirt), so
        // the ground set must reject every spelling —
        // a terrain snapshot reporting the Bedrock
        // alias must not widen support beyond the
        // Java name the feature data names, or vice
        // versa.
        for name in [
            "minecraft:grass_path",
            "minecraft:dirt_with_roots",
            "minecraft:dirt_path",
            "minecraft:rooted_dirt",
        ] {
            assert!(!forest_rock_can_place_on(name), "{name}");
            // Through the production scan: the cap is
            // descended through to allowed ground
            // below, and a column whose only soil is
            // this block has no support at all.
            assert_eq!(
                forest_rock_ground_y_overlay(
                    64, |_| None, |_| false, |y| match y {
                    64 => name,
                    63 => "minecraft:grass_block",
                    _ => "minecraft:stone",
                }),
                Some(63), "{name}");
            assert_eq!(
                forest_rock_ground_y_overlay(
                    64, |_| None, |_| false, |y| match y {
                    64 => name,
                    _ => "minecraft:stone",
                }),
                None, "{name}");
        }
        // All four stacked: descent passes the whole
        // stack to the allowed ground beneath it.
        assert_eq!(
            forest_rock_ground_y_overlay(
                67, |_| None, |_| false, |y| match y {
                67 => "minecraft:grass_path",
                66 => "minecraft:dirt_with_roots",
                65 => "minecraft:dirt_path",
                64 => "minecraft:rooted_dirt",
                63 => "minecraft:podzol",
                _ => "minecraft:stone",
            }),
            Some(63));
    }

    #[test]
    fn attempt_draw_order_and_rarity_miss_stream() {
        let mut passes = 0;
        let mut float_vs_int = 0;
        // Seeds are spread by a large odd multiplier:
        // consecutive small seeds' first `next_float`
        // is ~0.73 for all of them (Java LCG), so a
        // plain 0..300 sweep would never pass rarity.
        for seed in (0..300i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let attempt = forest_rock_attempt(&mut rng);
            // Manual placed-feature shape on a fresh stream:
            // Horizon `rarity_filter` float draw, then the
            // in-square draws only on a pass.
            let mut expect = LegacyRandom::new(seed);
            let manual = if expect.next_float() < 1.0 / 3.0 {
                Some((expect.next_int_bound_panic(16),
                      expect.next_int_bound_panic(16)))
            } else {
                None
            };
            assert_eq!(attempt, manual, "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                "seed {seed}");
            // Float semantics, pinned against the old
            // hand-rolled defect: Horizon's rarity is
            // `next_float() < 1/3`, NOT
            // `next_int_bound(3) == 0`. The two disagree
            // on many of these seeds, and `attempt`
            // (asserted equal to the float `manual`
            // above) must follow the float on every one.
            let int_pass = LegacyRandom::new(seed)
                .next_int_bound_panic(3) == 0;
            if int_pass != manual.is_some() {
                float_vs_int += 1;
            }
            if let Some((lx, lz)) = attempt {
                passes += 1;
                assert!((0..16).contains(&lx));
                assert!((0..16).contains(&lz));
            }
        }
        // 1-in-3 rarity: loose deterministic band.
        assert!((70..=130).contains(&passes), "{passes}");
        // The sweep really discriminates float rarity
        // from `next_int_bound(3)`: without differing
        // seeds the pin above would be vacuous.
        assert!(float_vs_int > 0, "{float_vs_int}");
    }

    #[test]
    fn attempt_in_square_distribution_bounds() {
        // Distribution pin, independent of the exact
        // stream pin above: containment in `0..16`
        // alone would still pass a bound-15 draw
        // (column/row 15 never landed on), a clamp
        // folding 16 onto 15 (edge column/row at
        // double weight), a masked/shifted draw
        // starving half the square, or `lz` reusing
        // the `lx` draw (uniform marginals, but only
        // the 16 diagonal cells ever landed on).
        // 4800 spread seeds (same multiplier as
        // above) pass rarity ~1600 times, so a
        // uniform in-square draw lands ~100 times
        // on each `lx` and each `lz` value —
        // endpoints 0 and 15 included — covers
        // nearly all 256 cells, and hits the
        // `lx == lz` diagonal ~100 times. Bands are
        // loose around those means (deterministic
        // sweep: 1601 passes, per-value counts
        // 81..=112, 255 cells, 120 diagonal), tight
        // enough that every defect above breaks one.
        let mut passes = 0usize;
        let mut lx_counts = [0usize; 16];
        let mut lz_counts = [0usize; 16];
        let mut cells = [false; 256];
        let mut diagonal = 0usize;
        for seed in (0..4800i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let Some((lx, lz)) = forest_rock_attempt(
                &mut LegacyRandom::new(seed))
            else {
                continue;
            };
            assert!((0..16).contains(&lx), "lx {lx}");
            assert!((0..16).contains(&lz), "lz {lz}");
            passes += 1;
            lx_counts[lx as usize] += 1;
            lz_counts[lz as usize] += 1;
            cells[(lx * 16 + lz) as usize] = true;
            if lx == lz {
                diagonal += 1;
            }
        }
        assert!((1500..=1700).contains(&passes),
                "{passes}");
        for (axis, counts) in
            [("lx", lx_counts), ("lz", lz_counts)]
        {
            for (value, count) in
                counts.into_iter().enumerate()
            {
                assert!((70..=130).contains(&count),
                        "{axis} {value}: {count}");
            }
        }
        let covered =
            cells.into_iter().filter(|&hit| hit).count();
        assert!(covered >= 240, "{covered}");
        assert!((70..=170).contains(&diagonal),
                "{diagonal}");
    }

    #[test]
    fn earlier_not_consulted_on_biome_miss_or_no_support() {
        // Contract pin for the production composition
        // (the `chunk_attempt` helper above always
        // passes `earlier = None`, so it cannot pin
        // this): on a biome miss and on missing /
        // below-floor support the earlier-overlay
        // lookup must never run — the live caller
        // passes its real overlay there, and consulting
        // it for a boulder that will not stamp would
        // break the documented closure gating. Stream
        // stays exactly the attempt draw in all cases.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        // (biome, ground, expected ground scans):
        // biome miss never scans ground; no support
        // and support at/below Horizon's floor
        // (origin would be <= MIN_Y + 3) scan once
        // but stamp nothing.
        for (biome, ground, scans) in [
            (1, Some(63), 0),
            (BIOME_OLD_GROWTH_SPRUCE, None, 1),
            (BIOME_OLD_GROWTH_SPRUCE, Some(MIN_Y + 2), 1),
        ] {
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (71, biome),
                |_, _, _| {
                    grounds.set(grounds.get() + 1);
                    ground
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("spruce_log")
                })
                .expect("forest rock attempt succeeds");
            assert!(cells.is_empty(), "{biome} {ground:?}");
            assert_eq!(grounds.get(), scans,
                       "{biome} {ground:?}");
            assert_eq!(earliers.get(), 0,
                       "{biome} {ground:?}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{biome} {ground:?}");
        }
    }

    #[test]
    fn earlier_not_consulted_on_rarity_miss() {
        // The biome-miss / no-support pin above only
        // runs rarity passes. On a rarity miss the
        // composition must consult none of the three
        // closures — including `earlier`, whose live
        // overlay lookup would otherwise run for a
        // boulder the rarity filter already rejected
        // — and spend exactly the one float draw (no
        // in-square draws either).
        let miss_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_none()
            }).expect("a missing seed exists");
        let mut rng = LegacyRandom::new(miss_seed);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| panic!("column consulted on miss"),
            |_, _, _| panic!("ground consulted on miss"),
            |_, _, _| panic!("earlier consulted on miss"))
            .expect("rarity miss succeeds empty");
        assert!(cells.is_empty());
        let mut expect = LegacyRandom::new(miss_seed);
        assert!(expect.next_float() >= 1.0 / 3.0);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn earlier_not_consulted_when_stamp_list_empty() {
        // The biome/rarity/no-support pins above never
        // reach the guard with an empty stamp list
        // produced *after* the ground scan. Two such
        // paths remain: support the placement layer
        // rejects (above the surface, or above
        // `MAX_Y` under an absurd height) and the
        // i32-edge margin emptying an otherwise
        // supported stamp. The guard must not consult
        // the live overlay for cells that do not
        // exist, and neither path draws cell RNG.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        // (chunk x, column height, support): the
        // first two reject in `forest_rock_cells_at_earlier`,
        // the third stamps nothing via the edge
        // margin in `block_blob_cells_on_earlier`.
        for (cx, height, ground) in [
            (-2, 71, 72),
            (-2, i32::MAX, MAX_Y + 1),
            (i32::MAX / 16, 71, 63),
        ] {
            let earliers = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                cx, 3, &mut rng,
                |_, _| (height, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(ground),
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("spruce_log")
                })
                .expect("empty stamp succeeds");
            assert!(cells.is_empty(),
                    "{cx} {height} {ground}");
            assert_eq!(earliers.get(), 0,
                       "{cx} {height} {ground}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{cx} {height} {ground}");
        }
    }

    #[test]
    fn chunk_attempt_biome_is_gate_only_not_geometry() {
        // Composition pin: all three gated biomes
        // (32/33/160) stamp through the production
        // composition — hills (33) otherwise only
        // appears in the predicate test — and the
        // biome id is a pure gate: same seed, height
        // and support give byte-identical cells and
        // stream for every allowed biome, so a
        // biome-dependent rarity/geometry branch
        // cannot sneak in. That identity must hold
        // at every geometry, not just dry support:
        // the submerged and build-floor pins below
        // run spruce (160) only, so a pine/hills-only
        // sea-level or floor gate would pass them
        // and the dry case here. Cross all three
        // biomes with dry, submerged (height 62,
        // lake-bed support 55) and floor-level
        // (height == support == `MIN_Y + 3`)
        // columns; cells stay in the exact
        // support-relative extent at each. Near-miss
        // ids beside each allowed id stamp nothing
        // and never scan ground, spending only the
        // attempt draw.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        for (height, ground) in
            [(71, 63), (62, 55), (MIN_Y + 3, MIN_Y + 3)]
        {
            let mut baseline = None;
            for biome in [BIOME_OLD_GROWTH_PINE,
                          BIOME_OLD_GROWTH_PINE_HILLS,
                          BIOME_OLD_GROWTH_SPRUCE] {
                let grounds = Cell::new(0);
                let mut rng =
                    LegacyRandom::new(pass_seed);
                let cells = chunk_attempt(
                    -2, 3, &mut rng,
                    |_, _| (height, biome),
                    |_, _, h| {
                        assert_eq!(h, height);
                        grounds.set(grounds.get() + 1);
                        Some(ground)
                    });
                assert!(!cells.is_empty(),
                        "{biome} {height} {ground}");
                assert_eq!(grounds.get(), 1,
                           "{biome} {height} {ground}");
                assert!(cells.iter().all(|c|
                    (ground - 2..=ground + 2)
                        .contains(&c.1)),
                    "{biome} {height} {ground}: {cells:?}");
                match &baseline {
                    None => baseline =
                        Some((cells, rng.next_long())),
                    Some((want, stream)) => {
                        assert_eq!(&cells, want,
                            "{biome} {height} {ground}");
                        assert_eq!(rng.next_long(),
                            *stream,
                            "{biome} {height} {ground}");
                    }
                }
            }
        }
        for biome in [31, 34, 159, 161] {
            let grounds = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (71, biome),
                |_, _, _| {
                    grounds.set(grounds.get() + 1);
                    Some(63)
                });
            assert!(cells.is_empty(), "{biome}");
            assert_eq!(grounds.get(), 0, "{biome}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "{biome}");
        }
    }

    #[test]
    fn allowed_gate_ids_height_independent_submerged_dry_both_stamp_paths(
    ) {
        // Height-independence pin for every allowed
        // gate id (literal 32/33/160, not just the
        // constants): the pin above crosses the
        // biomes dry/submerged but stubs `ground`
        // with `Some(..)`, and the sea-level
        // composition below runs spruce (160) only,
        // so a height/sea gate hiding in the real
        // ground scan, or in the pine/hills rows of
        // either stamp path, would pass both. Here
        // the same lake-bed support (dirt at 55)
        // is reached through the production
        // `forest_rock_ground_y_overlay` scan at
        // submerged (height 62, water above), datum
        // (63), dry (71, air above) and exposed
        // (55) column heights: height may set the
        // descent origin, nothing else, so cells
        // and stream must be byte-identical across
        // heights and biomes on BOTH stamp paths --
        // the unguarded composition and the
        // earlier-guarded one (water earlier cells
        // submerged, air dry: both replaceable, so
        // the guard drops nothing either way) --
        // and equal the direct resolved-support
        // stamp at the landed column.
        use std::cell::Cell;
        use crate::features::SEA_LEVEL;
        assert_eq!(SEA_LEVEL, 63);
        fn scan(height: i32) -> Option<i32> {
            forest_rock_ground_y_overlay(
                height, |_| None, |_| false, |y| {
                    if y == 55 {
                        "minecraft:dirt"
                    } else if y > 55
                        && height < crate::features::SEA_LEVEL
                    {
                        "minecraft:water"
                    } else if y > 55 {
                        "minecraft:air"
                    } else {
                        "minecraft:stone"
                    }
                })
        }
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        let mut baseline = None;
        for biome in [32, 33, 160] {
            assert!(forest_rock_biome(biome), "{biome}");
            for height in
                [SEA_LEVEL - 1, SEA_LEVEL, 71, 55]
            {
                assert_eq!(scan(height), Some(55),
                           "{biome} {height}");
                for guarded in [false, true] {
                    let grounds = Cell::new(0);
                    let earliers = Cell::new(0);
                    let mut rng =
                        LegacyRandom::new(pass_seed);
                    let ground = |_: i32, _: i32,
                                  h: i32| {
                        assert_eq!(h, height);
                        grounds.set(grounds.get() + 1);
                        scan(h)
                    };
                    let cells = if guarded {
                        forest_rock_chunk_attempt(
                            -2, 3, &mut rng,
                            |_, _| (height, biome),
                            ground,
                            |_, _, _| {
                                earliers.set(
                                    earliers.get() + 1);
                                Some(if height < SEA_LEVEL
                                {
                                    "water"
                                } else {
                                    "air"
                                })
                            })
                        .expect("guarded attempt succeeds")
                    } else {
                        chunk_attempt(
                            -2, 3, &mut rng,
                            |_, _| (height, biome),
                            ground)
                    };
                    assert!(!cells.is_empty(),
                            "{biome} {height} {guarded}");
                    assert_eq!(grounds.get(), 1,
                               "{biome} {height} {guarded}");
                    assert_eq!(
                        earliers.get(),
                        if guarded { cells.len() } else { 0 },
                        "{biome} {height} {guarded}");
                    assert!(cells.iter().all(|c|
                        (53..=57).contains(&c.1)),
                        "{biome} {height} {guarded}: {cells:?}");
                    // Direct stamp path, same support:
                    // identical cells and stream.
                    let mut expect =
                        LegacyRandom::new(pass_seed);
                    let (lx, lz) =
                        forest_rock_attempt(&mut expect)
                            .expect("pass seed passes");
                    assert_eq!(cells, cells_at(
                        -32 + lx, height, 48 + lz,
                        Some(55), &mut expect),
                        "{biome} {height} {guarded}");
                    assert_eq!(rng.next_long(),
                               expect.next_long(),
                               "{biome} {height} {guarded}");
                    match &baseline {
                        None => baseline =
                            Some(cells),
                        Some(want) => assert_eq!(
                            &cells, want,
                            "{biome} {height} {guarded}"),
                    }
                }
            }
        }
    }

    #[test]
    fn allowed_ids_submerged_earlier_guard_water_spellings_drop_nothing(
    ) {
        // Submerged earlier-guard water pin for every
        // allowed gate id: the height-independence pin
        // above guards submerged cells with short
        // `water` only, but the production overlay
        // stamps Bedrock `flowing_water` (and callers
        // may hand the guard `minecraft:`-prefixed
        // names), so a guard that dropped any water
        // spelling would silently shrink submerged
        // stamps for 32/33/160 while that pin stayed
        // green. Cross all three literal ids with
        // every water spelling at submerged height
        // 62 over lake-bed support 55: the guard must
        // consult each computed cell once, drop
        // nothing, and leave cells and stream
        // byte-identical to the direct resolved-
        // support stamp and across ids/spellings.
        use std::cell::Cell;
        assert_eq!(crate::features::SEA_LEVEL, 63);
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        let mut baseline = None;
        for biome in [32, 33, 160] {
            assert!(forest_rock_biome(biome), "{biome}");
            for spelling in ["water", "minecraft:water",
                             "flowing_water",
                             "minecraft:flowing_water"] {
                let grounds = Cell::new(0);
                let earliers = Cell::new(0);
                let mut rng =
                    LegacyRandom::new(pass_seed);
                let cells = forest_rock_chunk_attempt(
                    -2, 3, &mut rng,
                    |_, _| (62, biome),
                    |_, _, h| {
                        assert_eq!(h, 62);
                        grounds.set(grounds.get() + 1);
                        Some(55)
                    },
                    |_, _, _| {
                        earliers.set(earliers.get() + 1);
                        Some(spelling)
                    })
                .expect("guarded attempt succeeds");
                assert!(!cells.is_empty(),
                        "{biome} {spelling}");
                assert_eq!(grounds.get(), 1,
                           "{biome} {spelling}");
                assert_eq!(earliers.get(), cells.len(),
                           "{biome} {spelling}");
                assert!(cells.iter().all(|c|
                    (53..=57).contains(&c.1)),
                    "{biome} {spelling}: {cells:?}");
                let mut expect =
                    LegacyRandom::new(pass_seed);
                let (lx, lz) =
                    forest_rock_attempt(&mut expect)
                        .expect("pass seed passes");
                assert_eq!(cells, cells_at(
                    -32 + lx, 62, 48 + lz,
                    Some(55), &mut expect),
                    "{biome} {spelling}");
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "{biome} {spelling}");
                match &baseline {
                    None => baseline = Some(cells),
                    Some(want) => assert_eq!(
                        &cells, want,
                        "{biome} {spelling}"),
                }
            }
        }
    }

    #[test]
    fn allowed_ids_submerged_heights_water_spellings_guard_drop_nothing(
    ) {
        // Cross-product sea-submerged guard pin:
        // the height pin above guards submerged
        // cells with short `water` only, and the
        // spelling pin above stubs `ground` with
        // `Some(55)` at height 62 only, so a guard
        // or scan that behaved differently for a
        // water spelling at a deeper submerged
        // height (e.g. a `height < SEA_LEVEL - 1`
        // gate, or `flowing_water` dropped only
        // below the top water block) would pass
        // both. Cross every allowed gate id with
        // submerged heights 62/61/58/56 (water
        // depth 7/6/3/1 over lake-bed dirt at
        // 55) and every water spelling, with the
        // spelling as BOTH the terrain name the
        // real ground scan descends through and
        // the earlier-stamp name the guard sees:
        // the scan must land on 55, the guard
        // must consult each computed cell once
        // and drop nothing, and cells/stream must
        // stay byte-identical to the direct
        // resolved-support stamp and across all
        // ids, heights and spellings.
        use std::cell::Cell;
        use crate::features::SEA_LEVEL;
        assert_eq!(SEA_LEVEL, 63);
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        let mut baseline = None;
        for biome in [32, 33, 160] {
            assert!(forest_rock_biome(biome), "{biome}");
            for height in
                [SEA_LEVEL - 1, SEA_LEVEL - 2, 58, 56]
            {
                assert!(height < SEA_LEVEL && height > 55,
                        "{height}");
                for spelling in ["water", "minecraft:water",
                                 "flowing_water",
                                 "minecraft:flowing_water"] {
                    assert!(forest_rock_replaceable_earlier(
                        spelling), "{spelling}");
                    let grounds = Cell::new(0);
                    let earliers = Cell::new(0);
                    let mut rng =
                        LegacyRandom::new(pass_seed);
                    let cells = forest_rock_chunk_attempt(
                        -2, 3, &mut rng,
                        |_, _| (height, biome),
                        |_, _, h| {
                            assert_eq!(h, height);
                            grounds.set(grounds.get() + 1);
                            forest_rock_ground_y_overlay(
                                h, |_| None, |_| false,
                                |y| if y == 55 {
                                    "minecraft:dirt"
                                } else if y > 55 {
                                    spelling
                                } else {
                                    "minecraft:stone"
                                })
                        },
                        |_, _, _| {
                            earliers.set(earliers.get() + 1);
                            Some(spelling)
                        })
                    .expect("guarded attempt succeeds");
                    assert!(!cells.is_empty(),
                            "{biome} {height} {spelling}");
                    assert_eq!(grounds.get(), 1,
                               "{biome} {height} {spelling}");
                    assert_eq!(earliers.get(), cells.len(),
                               "{biome} {height} {spelling}");
                    assert!(cells.iter().all(|c|
                        (53..=57).contains(&c.1)),
                        "{biome} {height} {spelling}: {cells:?}");
                    let mut expect =
                        LegacyRandom::new(pass_seed);
                    let (lx, lz) =
                        forest_rock_attempt(&mut expect)
                            .expect("pass seed passes");
                    assert_eq!(cells, cells_at(
                        -32 + lx, height, 48 + lz,
                        Some(55), &mut expect),
                        "{biome} {height} {spelling}");
                    assert_eq!(rng.next_long(),
                               expect.next_long(),
                               "{biome} {height} {spelling}");
                    match &baseline {
                        None => baseline = Some(cells),
                        Some(want) => assert_eq!(
                            &cells, want,
                            "{biome} {height} {spelling}"),
                    }
                }
            }
        }
    }

    #[test]
    fn allowed_ids_earlier_guard_flowing_water_near_miss_spellings_drop_all(
    ) {
        // Spelling-guard pin, inverse of the exact-
        // spelling pin above: only `water` /
        // `flowing_water`, short or with one exact
        // `minecraft:` prefix, are replaceable. A
        // near-miss spelling is an unrecognised
        // earlier stamp, so at submerged height 62
        // over lake-bed support 55 the guard must
        // consult every computed cell once and drop
        // it, for every allowed gate id, spending
        // exactly the unguarded stream. A future
        // normalisation (case/space/prefix folding)
        // widening the guard would silently let the
        // mossy stamp overwrite such cells while
        // the exact-spelling pin stayed green.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        let baseline = chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |_, _| (62, 32), |_, _, _| Some(55));
        assert!(!baseline.is_empty());
        for biome in [32, 33, 160] {
            assert!(forest_rock_biome(biome), "{biome}");
            for spelling in [
                "flowing_waterfall", "Flowing_water",
                "FLOWING_WATER", " flowing_water",
                "flowing_water ", "flowing-water",
                "flowing__water", "flowing_water_",
                "Minecraft:flowing_water",
                "minecraft:Flowing_water",
                "minecraft:minecraft:flowing_water",
                "minecraft: flowing_water",
            ] {
                assert!(!forest_rock_replaceable_earlier(
                    spelling), "{spelling}");
                let grounds = Cell::new(0);
                let earliers = Cell::new(0);
                let mut rng =
                    LegacyRandom::new(pass_seed);
                let cells = forest_rock_chunk_attempt(
                    -2, 3, &mut rng,
                    |_, _| (62, biome),
                    |_, _, h| {
                        assert_eq!(h, 62);
                        grounds.set(grounds.get() + 1);
                        Some(55)
                    },
                    |_, _, _| {
                        earliers.set(earliers.get() + 1);
                        Some(spelling)
                    })
                .expect("guarded attempt succeeds");
                assert!(cells.is_empty(),
                        "{biome} {spelling}: {cells:?}");
                assert_eq!(grounds.get(), 1,
                           "{biome} {spelling}");
                assert_eq!(earliers.get(), baseline.len(),
                           "{biome} {spelling}");
                let mut expect_rng =
                    LegacyRandom::new(pass_seed);
                let _ = chunk_attempt(
                    -2, 3, &mut expect_rng,
                    |_, _| (62, biome), |_, _, _| Some(55));
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{biome} {spelling}");
            }
        }
    }

    #[test]
    fn disallowed_ids_submerged_zero_cells_no_cell_rng(
    ) {
        // Inverse of the allowed-id submerged pins
        // above: disallowed ids at submerged height
        // 62 stamp zero cells and spend no cell RNG
        // (stream is exactly the attempt draw, which
        // precedes both gates in the placed-feature
        // shape). Disallowed biome ids were pinned
        // dry, and 161 submerged only for zero sea-
        // policy consultations; disallowed ground
        // ids were pinned dry through the scan. A
        // submerged-only widening of either gate, or
        // cell draws spent before rejecting, would
        // pass those pins and desync later features.
        use std::cell::Cell;
        assert_eq!(crate::features::SEA_LEVEL, 63);
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        // Disallowed biome ids, near misses beside
        // each allowed id (32/33/160) included: the
        // ground scan and earlier guard never run,
        // so the sea policy is never consulted.
        for biome in [31, 34, 159, 161, 0, 1, -1] {
            assert!(!forest_rock_biome(biome),
                    "{biome}");
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let consults =
                forest_rock_sea_level_policy_consults();
            let mut rng =
                LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (62, biome),
                |_, _, _| {
                    grounds.set(grounds.get() + 1);
                    Some(55)
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("water")
                })
            .expect("biome-miss attempt succeeds");
            assert!(cells.is_empty(), "{biome}");
            assert_eq!(grounds.get(), 0, "{biome}");
            assert_eq!(earliers.get(), 0, "{biome}");
            assert_eq!(
                forest_rock_sea_level_policy_consults(),
                consults, "{biome}");
            let mut expect =
                LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(),
                       expect.next_long(), "{biome}");
        }
        // Disallowed ground ids as the lake bed at
        // 55 under water, through the real scan,
        // rotating the allowed biome ids: scan runs
        // once (one sea-policy consultation), finds
        // no support, guard never runs, zero cells.
        for (i, name) in [
            "minecraft:stone",
            "minecraft:sand",
            "minecraft:gravel",
            "minecraft:mycelium",
            "minecraft:moss_block",
            "minecraft:rooted_dirt",
            "minecraft:mud",
            "minecraft:clay",
            "minecraft:dirt_path",
            "minecraft:grass_path",
            "minecraft:mossy_cobblestone",
            "minecraft:spruce_leaves",
        ].into_iter().enumerate() {
            assert!(!forest_rock_can_place_on(name),
                    "{name}");
            let biome = [32, 33, 160][i % 3];
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let consults =
                forest_rock_sea_level_policy_consults();
            let mut rng =
                LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (62, biome),
                |_, _, h| {
                    assert_eq!(h, 62);
                    grounds.set(grounds.get() + 1);
                    forest_rock_ground_y_overlay(
                        h, |_| None, |_| false,
                        |y| if y == 55 {
                            name
                        } else if y > 55 {
                            "minecraft:water"
                        } else {
                            "minecraft:stone"
                        })
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("water")
                })
            .expect("no-support attempt succeeds");
            assert!(cells.is_empty(),
                    "{biome} {name}: {cells:?}");
            assert_eq!(grounds.get(), 1,
                       "{biome} {name}");
            assert_eq!(earliers.get(), 0,
                       "{biome} {name}");
            assert_eq!(
                forest_rock_sea_level_policy_consults(),
                consults + 1, "{biome} {name}");
            let mut expect =
                LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "{biome} {name}");
        }
        // Same-seed submerged control: allowed lake
        // bed stamps, so the zeroes above are the
        // disallowed ids, not rarity or a sea gate.
        let earliers = Cell::new(0);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |_, _| (62, 160),
            |_, _, h| forest_rock_ground_y_overlay(
                h, |_| None, |_| false,
                |y| if y == 55 {
                    "minecraft:dirt"
                } else if y > 55 {
                    "minecraft:water"
                } else {
                    "minecraft:stone"
                }),
            |_, _, _| {
                earliers.set(earliers.get() + 1);
                Some("water")
            })
        .expect("control attempt succeeds");
        assert!(!cells.is_empty());
        assert_eq!(earliers.get(), cells.len());
    }

    #[test]
    fn disallowed_ids_deeper_submerged_zero_cells_both_guard_paths(
    ) {
        // Depth/path cross-product for the pin
        // above, which covers disallowed ids only
        // at submerged height 62 on the guarded
        // (water earlier-cell) path. The allowed
        // pins cross submerged heights 62/61/58/56
        // and the unguarded (`None` earlier) path,
        // so a gate widening that only triggers
        // deeper than `SEA_LEVEL - 1`, or only when
        // no earlier overlay is handed in, would
        // stamp disallowed submerged cells while
        // every existing pin stayed green. Cross
        // disallowed biome and ground ids with all
        // four submerged heights (lake bed seven
        // below the column, water above it) on
        // both guard paths: zero cells, no cell
        // RNG (stream is exactly the attempt
        // draw), biome misses never scan (zero
        // sea-policy consultations), ground misses
        // scan once (one consultation) and never
        // reach the earlier guard. Same-seed
        // allowed lake-bed controls stamp at every
        // height on both paths, so the zeroes are
        // the disallowed ids, not rarity, depth or
        // a sea gate.
        use std::cell::Cell;
        assert_eq!(crate::features::SEA_LEVEL, 63);
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        fn attempt_stream(seed: i64) -> i64 {
            let mut expect = LegacyRandom::new(seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            expect.next_long()
        }
        for height in [62, 61, 58, 56] {
            assert!(height < crate::features::SEA_LEVEL,
                    "{height}");
            let bed = height - 7;
            // Disallowed biome ids: ground stub
            // would resolve lake-bed support, so a
            // widened biome gate would stamp.
            for biome in [31, 34, 159, 161, 0, -1] {
                assert!(!forest_rock_biome(biome),
                        "{biome}");
                for guarded in [false, true] {
                    let grounds = Cell::new(0);
                    let earliers = Cell::new(0);
                    let consults =
                        forest_rock_sea_level_policy_consults();
                    let mut rng =
                        LegacyRandom::new(pass_seed);
                    let ground = |_: i32, _: i32,
                                  h: i32| {
                        assert_eq!(h, height);
                        grounds.set(grounds.get() + 1);
                        Some(bed)
                    };
                    let cells = if guarded {
                        forest_rock_chunk_attempt(
                            -2, 3, &mut rng,
                            |_, _| (height, biome),
                            ground,
                            |_, _, _| {
                                earliers.set(
                                    earliers.get() + 1);
                                Some("water")
                            })
                        .expect("biome-miss attempt succeeds")
                    } else {
                        chunk_attempt(
                            -2, 3, &mut rng,
                            |_, _| (height, biome),
                            ground)
                    };
                    assert!(cells.is_empty(),
                            "{height} {biome} {guarded}");
                    assert_eq!(grounds.get(), 0,
                               "{height} {biome} {guarded}");
                    assert_eq!(earliers.get(), 0,
                               "{height} {biome} {guarded}");
                    assert_eq!(
                        forest_rock_sea_level_policy_consults(),
                        consults,
                        "{height} {biome} {guarded}");
                    assert_eq!(rng.next_long(),
                               attempt_stream(pass_seed),
                               "{height} {biome} {guarded}");
                }
            }
            // Disallowed ground ids as the lake
            // bed under water, through the real
            // scan, rotating the allowed biomes.
            for (i, name) in [
                "minecraft:stone",
                "minecraft:sand",
                "minecraft:gravel",
                "minecraft:mycelium",
                "minecraft:moss_block",
                "minecraft:rooted_dirt",
                "minecraft:mud",
                "minecraft:clay",
                "minecraft:dirt_path",
                "minecraft:grass_path",
                "minecraft:mossy_cobblestone",
                "minecraft:spruce_leaves",
            ].into_iter().enumerate() {
                assert!(!forest_rock_can_place_on(name),
                        "{name}");
                let biome = [32, 33, 160][i % 3];
                for guarded in [false, true] {
                    let grounds = Cell::new(0);
                    let earliers = Cell::new(0);
                    let consults =
                        forest_rock_sea_level_policy_consults();
                    let mut rng =
                        LegacyRandom::new(pass_seed);
                    let ground = |_: i32, _: i32,
                                  h: i32| {
                        assert_eq!(h, height);
                        grounds.set(grounds.get() + 1);
                        forest_rock_ground_y_overlay(
                            h, |_| None, |_| false,
                            |y| if y == bed {
                                name
                            } else if y > bed {
                                "minecraft:water"
                            } else {
                                "minecraft:stone"
                            })
                    };
                    let cells = if guarded {
                        forest_rock_chunk_attempt(
                            -2, 3, &mut rng,
                            |_, _| (height, biome),
                            ground,
                            |_, _, _| {
                                earliers.set(
                                    earliers.get() + 1);
                                Some("water")
                            })
                        .expect("no-support attempt succeeds")
                    } else {
                        chunk_attempt(
                            -2, 3, &mut rng,
                            |_, _| (height, biome),
                            ground)
                    };
                    assert!(cells.is_empty(),
                            "{height} {biome} {name} {guarded}: {cells:?}");
                    assert_eq!(grounds.get(), 1,
                               "{height} {biome} {name} {guarded}");
                    assert_eq!(earliers.get(), 0,
                               "{height} {biome} {name} {guarded}");
                    assert_eq!(
                        forest_rock_sea_level_policy_consults(),
                        consults + 1,
                        "{height} {biome} {name} {guarded}");
                    assert_eq!(rng.next_long(),
                               attempt_stream(pass_seed),
                               "{height} {biome} {name} {guarded}");
                }
            }
            // Same-seed submerged control at this
            // depth: allowed lake bed stamps fully
            // submerged on both guard paths.
            for guarded in [false, true] {
                let earliers = Cell::new(0);
                let consults =
                    forest_rock_sea_level_policy_consults();
                let ground = |_: i32, _: i32,
                              h: i32| {
                    assert_eq!(h, height);
                    forest_rock_ground_y_overlay(
                        h, |_| None, |_| false,
                        |y| if y == bed {
                            "minecraft:dirt"
                        } else if y > bed {
                            "minecraft:water"
                        } else {
                            "minecraft:stone"
                        })
                };
                let cells = if guarded {
                    forest_rock_chunk_attempt(
                        -2, 3,
                        &mut LegacyRandom::new(pass_seed),
                        |_, _| (height, 160),
                        ground,
                        |_, _, _| {
                            earliers.set(
                                earliers.get() + 1);
                            Some("water")
                        })
                    .expect("control attempt succeeds")
                } else {
                    chunk_attempt(
                        -2, 3,
                        &mut LegacyRandom::new(pass_seed),
                        |_, _| (height, 160),
                        ground)
                };
                assert!(!cells.is_empty(),
                        "{height} {guarded}");
                assert!(cells.iter().all(|c|
                    (bed - 2..=bed + 2).contains(&c.1)
                        && c.1
                            < crate::features::SEA_LEVEL),
                    "{height} {guarded}: {cells:?}");
                // Guard consults: descent does not
                // consult `earlier` for the support
                // cell; the guard is consulted only
                // in the blob phase for actual
                // targets, memoised per cell, so
                // exactly one consult per stamped
                // cell.
                assert_eq!(
                    earliers.get(),
                    if guarded { cells.len() } else { 0 },
                    "{height} {guarded}");
                assert_eq!(
                    forest_rock_sea_level_policy_consults(),
                    consults + 1, "{height} {guarded}");
            }
        }
    }

    #[test]
    fn chunk_attempt_passes_drawn_column_to_closures() {
        // The closures must see the exact in-square
        // column the attempt drew, in (lx, lz) order:
        // existing composition tests ignore the closure
        // arguments, so swapping lx/lz in the `column`
        // or `ground` call would biome-filter and
        // support-scan a different column than the one
        // stamped, undetected. Require lx != lz so a
        // swap cannot pass by symmetry, and pin that
        // `ground` also receives the height `column`
        // reported for that same column.
        use std::cell::RefCell;
        let (pass_seed, lx, lz) = (0..200i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find_map(|seed| {
                let (lx, lz) = forest_rock_attempt(
                    &mut LegacyRandom::new(seed))?;
                (lx != lz).then_some((seed, lx, lz))
            }).expect("a passing asymmetric seed exists");
        let columns = RefCell::new(Vec::new());
        let grounds = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = chunk_attempt(
            -2, 3, &mut rng,
            |x, z| {
                columns.borrow_mut().push((x, z));
                (71, BIOME_OLD_GROWTH_SPRUCE)
            },
            |x, z, h| {
                grounds.borrow_mut().push((x, z, h));
                Some(63)
            });
        assert_eq!(*columns.borrow(), vec![(lx, lz)]);
        assert_eq!(*grounds.borrow(), vec![(lx, lz, 71)]);
        // And the stamp lands on that same column.
        let mut expect = LegacyRandom::new(pass_seed);
        assert_eq!(forest_rock_attempt(&mut expect),
                   Some((lx, lz)));
        assert_eq!(cells, cells_at(
            -32 + lx, 71, 48 + lz, Some(63), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        assert!(!cells.is_empty());
    }

    #[test]
    fn ground_y_is_highest_support_only() {
        // Dirt filler under a stone cap: highest dirt wins,
        // deeper dirt is irrelevant.
        let name = |y: i32| match y {
            70 => "minecraft:stone",
            69 | 68 => "minecraft:dirt",
            _ => "minecraft:stone",
        };
        assert_eq!(forest_rock_ground_y_overlay(
            70, |_| None, |_| false, name), Some(69));
        assert_eq!(
            forest_rock_ground_y_overlay(
                70, |_| None, |_| false, |_| "minecraft:stone"),
            None);
        // Scan stops at the first hit (no deeper queries).
        let mut queried = Vec::new();
        let ground = forest_rock_ground_y_overlay(
            70, |_| None, |_| false, |y| {
            queried.push(y);
            if y == 70 { "minecraft:podzol" }
            else { "minecraft:dirt" }
        });
        assert_eq!(ground, Some(70));
        assert_eq!(queried, vec![70]);
        // Support at the lowest usable cell is found;
        // support only below it (`MIN_Y..=MIN_Y + 2`)
        // is no valid ground: `None`, and those cells
        // are never queried. A no-hit scan queries
        // every cell from the height down to
        // `MIN_Y + 3`, in that order, and nothing
        // below it.
        assert_eq!(
            forest_rock_ground_y_overlay(
                70, |_| None, |_| false, |y| {
                if y == MIN_Y + 3 { "minecraft:dirt" }
                else { "minecraft:stone" }
            }),
            Some(MIN_Y + 3));
        let mut queried = Vec::new();
        assert_eq!(forest_rock_ground_y_overlay(
            70, |_| None, |_| false, |y| {
            queried.push(y);
            if y <= MIN_Y + 2 { "minecraft:dirt" }
            else { "minecraft:stone" }
        }), None);
        assert_eq!(queried,
            (MIN_Y + 3..=70).rev().collect::<Vec<_>>());
    }

    #[test]
    fn ground_y_scan_uses_full_support_set() {
        // Regression: the descent scan must consult
        // the whole `can_place_on` set, not just the
        // dirt/podzol cases above — every allowed
        // name under a stone cap is the support, and
        // the dirt filler beneath it is never queried.
        for allowed in [
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:podzol",
            "minecraft:coarse_dirt",
        ] {
            let mut queried = Vec::new();
            let ground = forest_rock_ground_y_overlay(
                70, |_| None, |_| false, |y| {
                queried.push(y);
                match y {
                    69 => allowed,
                    68 => "minecraft:dirt",
                    _ => "minecraft:stone",
                }
            });
            assert_eq!(ground, Some(69), "{allowed}");
            assert_eq!(queried, vec![70, 69], "{allowed}");
        }
        // Soil-like names outside the set do not stop
        // the scan: descent passes through them to
        // the dirt below, querying each cell in order.
        for passed in [
            "minecraft:mycelium",
            "minecraft:moss_block",
            "minecraft:rooted_dirt",
            "minecraft:sand",
            "minecraft:gravel",
        ] {
            let mut queried = Vec::new();
            let ground = forest_rock_ground_y_overlay(
                70, |_| None, |_| false, |y| {
                queried.push(y);
                match y {
                    69 => passed,
                    68 => "minecraft:dirt",
                    _ => "minecraft:stone",
                }
            });
            assert_eq!(ground, Some(68), "{passed}");
            assert_eq!(queried, vec![70, 69, 68],
                       "{passed}");
        }
    }

    #[test]
    fn buried_support_under_solid_cap_centres_blob() {
        // Documented limit, decided from vendored
        // Horizon `BlockBlobFeature::place`: its
        // descent tests only the cell below the
        // moving origin against `can_place_on` and
        // otherwise steps down through anything —
        // there is no air/exposure (support-
        // visibility) test. So dirt buried under a
        // solid stone cap is support even though
        // the cell above it is stone, not air: the
        // scan returns it, and the blob centres at
        // `ground_y + 1`, inside the cap. A
        // visibility gate would return `None` here
        // and spend no cell RNG — that divergence
        // from Horizon must not be introduced
        // silently; if it ever is, this pin, the
        // `forest_rock_ground_y_overlay` doc and
        // the module
        // header must change together.
        // (height, ground): one-cell cap (centre is
        // the cap cell itself) and a five-cell cap
        // (whole blob below the surface).
        for (height, ground) in [(70, 69), (74, 69)] {
            let name = |y: i32| {
                if y == ground {
                    "minecraft:dirt"
                } else {
                    "minecraft:stone"
                }
            };
            // Support is not exposed: stone directly
            // above it, stone at the surface.
            assert_eq!(name(ground + 1),
                       "minecraft:stone");
            assert_eq!(name(height), "minecraft:stone");
            let mut queried = Vec::new();
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height, |_| None, |_| false, |y| {
                    queried.push(y);
                    name(y)
                }),
                Some(ground), "{height} {ground}");
            assert_eq!(queried,
                (ground..=height).rev()
                    .collect::<Vec<_>>(),
                "{height} {ground}");
            for seed in [5i64, 12_345, -987_654] {
                // Composed stamp: identical cells and
                // stream to exposed support at the
                // same ground (height == ground) and
                // to Horizon's own descent from the
                // surface origin — visibility of the
                // support changes nothing.
                let mut rng = LegacyRandom::new(seed);
                let cells = cells_at(
                    10, height, 10, Some(ground),
                    &mut rng);
                let mut exposed_rng =
                    LegacyRandom::new(seed);
                assert_eq!(cells, cells_at(
                    10, ground, 10, Some(ground),
                    &mut exposed_rng),
                    "{height} {ground} {seed}");
                assert_eq!(rng.next_long(),
                           exposed_rng.next_long(),
                           "{height} {ground} {seed}");
                let mut descent_rng =
                    LegacyRandom::new(seed);
                assert_eq!(cells, cells_on(
                    (10, height + 1, 10),
                    &mut descent_rng,
                    &|_, y, _| y == ground),
                    "{height} {ground} {seed}");
                assert!(!cells.is_empty(),
                        "{height} {ground} {seed}");
                // Centre `ground + 1`, exact extent
                // -3..=+1 around it: no cell reaches
                // above the cap, and under the thick
                // cap every cell is buried below the
                // surface top.
                assert!(cells.iter().all(|c|
                    (ground - 2..=ground + 2)
                        .contains(&c.1)),
                    "{height} {ground} {seed}: {cells:?}");
                if height == 74 {
                    assert!(cells.iter()
                        .all(|c| c.1 < height - 2),
                        "{seed}: {cells:?}");
                }
            }
        }
    }

    #[test]
    fn support_has_no_sea_level_gate() {
        // Design pin, not a vanilla-truth claim beyond
        // the placed-feature shape: no sea-level
        // predicate exists in that shape and no
        // census/BDS proof in tree justifies inventing
        // one. Explicitly unproven and therefore NOT
        // implemented: a `height < SEA_LEVEL - 1`
        // rejection. So a column whose height itself
        // is below that threshold, like support at,
        // just below and far below the datum, must
        // behave exactly as dry support — same scan
        // result, same cells, same stream. A future
        // proven gate must flip this test, the support
        // docs and the header together, with its RNG
        // stream position specified.
        use crate::features::SEA_LEVEL;
        assert_eq!(SEA_LEVEL, 63);
        // The policy is a named constant, consulted
        // once by the sole ground scan, and under
        // `NoSeaLevelGate` it rejects no height:
        // at the build floor, submerged, at the
        // datum, dry and at the build ceiling alike.
        assert_eq!(
            FOREST_ROCK_SEA_LEVEL_POLICY,
            ForestRockSeaLevelPolicy::NoSeaLevelGate);
        for height in [MIN_Y, 50, SEA_LEVEL - 1,
                       SEA_LEVEL, 71, MAX_Y] {
            assert!(
                !forest_rock_sea_level_gate_rejects(
                    height),
                "{height}");
        }
        // Consulted pin: the pins above would still
        // pass if the sole ground scan stopped
        // consulting the policy (it rejects nothing),
        // so count consultations around production
        // scans. Exactly one per scan -- a submerged
        // lake bed, and a below-floor height where
        // the scan range is empty and no closure may
        // be queried (consultation precedes scanning;
        // it is not a per-cell or post-scan check).
        let consults_before =
            forest_rock_sea_level_policy_consults();
        assert_eq!(
            forest_rock_ground_y_overlay(
                SEA_LEVEL - 1,
                |_| {
                    // Scan-head order pin: the one
                    // consultation has already
                    // happened before the first
                    // closure query, and the count
                    // does not grow per scanned cell.
                    assert_eq!(
                        forest_rock_sea_level_policy_consults(),
                        consults_before + 1);
                    None
                },
                |_| false,
                |y| if y == 55 {
                    "minecraft:dirt"
                } else {
                    "minecraft:water"
                }),
            Some(55));
        assert_eq!(
            forest_rock_sea_level_policy_consults(),
            consults_before + 1);
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y + 2,
                |_| panic!("overlay queried below floor"),
                |_| panic!("carved queried below floor"),
                |_| panic!("terrain queried below floor")),
            None);
        assert_eq!(
            forest_rock_sea_level_policy_consults(),
            consults_before + 2);
        // Production overlay scan, submerged
        // lake bed: top-water column (height 62),
        // water terrain 56..=62 over dirt at 55.
        // The scan descends through the water to
        // the lake-bed dirt; no sea-level gate
        // stops it at the datum or rejects the
        // support below it. An earlier-stamped
        // water overlay entry above the dirt is
        // likewise passed over (entry wins, water
        // is not support), never a gate.
        for overlay_water in [false, true] {
            assert_eq!(
                forest_rock_ground_y_overlay(
                    SEA_LEVEL - 1,
                    |y| (overlay_water
                         && (56..=SEA_LEVEL - 1)
                             .contains(&y))
                        .then_some(Some("water")),
                    |_| false,
                    |y| if y == 55 {
                        "minecraft:dirt"
                    } else if y > 55 {
                        "minecraft:water"
                    } else {
                        "minecraft:stone"
                    }),
                Some(55), "{overlay_water}");
        }
        // Same production scan with the column
        // height itself below `SEA_LEVEL - 1`
        // (height 50, lake-bed dirt 45 under
        // water): the unproven gate would return
        // `None` here; current policy finds 45.
        assert_eq!(
            forest_rock_ground_y_overlay(
                50,
                |_| None,
                |_| false,
                |y| if y == 45 {
                    "minecraft:dirt"
                } else if y > 45 {
                    "minecraft:water"
                } else {
                    "minecraft:stone"
                }),
            Some(45));
        // (column height, support y): dry support above
        // and at the datum, support at the top water
        // block (62), just under it, lake-bed depth,
        // heights strictly below `SEA_LEVEL - 1`
        // (61 and 50: the unproven gate above would
        // reject these outright), and far below under
        // a tall column. The scan descends through
        // water (a non-matching name) to the dirt; it
        // neither stops at the datum nor rejects what
        // it finds below it.
        for (height, ground) in [
            (SEA_LEVEL + 1, SEA_LEVEL + 1),
            (SEA_LEVEL, SEA_LEVEL),
            (SEA_LEVEL - 1, SEA_LEVEL - 1),
            (SEA_LEVEL - 1, SEA_LEVEL - 2),
            (SEA_LEVEL - 1, 55),
            (SEA_LEVEL - 2, SEA_LEVEL - 2),
            (SEA_LEVEL - 2, 55),
            (50, 45),
            (71, 20),
        ] {
            assert_eq!(
                forest_rock_ground_y_overlay(
                    height, |_| None, |_| false, |y| {
                    if y == ground {
                        "minecraft:dirt"
                    } else if y > ground && y < SEA_LEVEL {
                        "minecraft:water"
                    } else if y > ground {
                        "minecraft:air"
                    } else {
                        "minecraft:stone"
                    }
                }),
                Some(ground), "{height} {ground}");
            let mut rng = LegacyRandom::new(5);
            let cells = cells_at(
                10, height, 10, Some(ground), &mut rng);
            let mut expect = LegacyRandom::new(5);
            assert_eq!(cells, block_blob_cells(
                (10, ground + 1, 10), &mut expect),
                "{height} {ground}");
            assert!(!cells.is_empty(), "{height} {ground}");
            assert_eq!(rng.next_long(), expect.next_long(),
                "{height} {ground}");
        }
        // Production composition, fully submerged:
        // lake-bed support at y=55 under a top-water
        // column (height 62) stamps the whole blob
        // below the datum — no gate rejects it and no
        // clip trims cells at sea level — spending
        // exactly the attempt + cell draws.
        // Spread seeds so one passes float rarity.
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
            forest_rock_attempt(&mut LegacyRandom::new(seed))
                .is_some()
        }).expect("a passing seed exists");
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (SEA_LEVEL - 1, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| {
                assert_eq!(h, SEA_LEVEL - 1);
                Some(55)
            });
        let mut expect = LegacyRandom::new(pass_seed);
        let (lx, lz) = forest_rock_attempt(&mut expect)
            .expect("pass seed passes");
        assert_eq!(cells, cells_at(
            -32 + lx, SEA_LEVEL - 1, 48 + lz, Some(55),
            &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        assert!(!cells.is_empty());
        // Centre y=56, exact extent -3..=+1: every
        // stamped cell sits below the datum.
        assert!(cells.iter().all(|c|
            (53..=57).contains(&c.1) && c.1 < SEA_LEVEL),
            "{cells:?}");
        // Same submerged stamp, but reached through
        // the real production ground scan as the
        // `ground` closure (not a `Some(55)` stub):
        // the scan head consults `NoSeaLevelGate`
        // exactly once for the whole attempt, finds
        // the lake-bed dirt under the water, and
        // stamps cells identical to the stubbed
        // composition above. A biome miss never
        // reaches the scan head: zero consultations,
        // no stamp.
        let consults_before =
            forest_rock_sea_level_policy_consults();
        let mut rng = LegacyRandom::new(pass_seed);
        let real_scan_cells = chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (SEA_LEVEL - 1, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| forest_rock_ground_y_overlay(
                h, |_| None, |_| false,
                |y| if y == 55 {
                    "minecraft:dirt"
                } else if y > 55 {
                    "minecraft:water"
                } else {
                    "minecraft:stone"
                }));
        assert_eq!(real_scan_cells, cells);
        assert!(!real_scan_cells.is_empty());
        assert!(real_scan_cells.iter()
            .all(|c| c.1 < SEA_LEVEL),
            "{real_scan_cells:?}");
        assert_eq!(
            forest_rock_sea_level_policy_consults(),
            consults_before + 1);
        // Isolated zero-consultation pin for biome
        // 161: capture the count immediately before
        // this attempt (not relative to the earlier
        // submerged scan), so any sea-policy
        // consultation on the biome-miss path --
        // e.g. consulting before the biome gate --
        // fails here even if the +1 above still held.
        let consults_before_161 =
            forest_rock_sea_level_policy_consults();
        assert_eq!(consults_before_161,
                   consults_before + 1);
        let mut rng = LegacyRandom::new(pass_seed);
        assert!(chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (SEA_LEVEL - 1, 161),
            |_, _, _| panic!("ground scanned on biome miss"))
            .is_empty());
        assert_eq!(
            forest_rock_sea_level_policy_consults(),
            consults_before_161);
        // Same production composition with the column
        // height itself below `SEA_LEVEL - 1`
        // (height 50, lake-bed support 45): the
        // unproven gate would stamp nothing here;
        // current behaviour stamps the whole blob,
        // spending exactly the attempt + cell draws.
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (50, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| {
                assert_eq!(h, 50);
                Some(45)
            });
        let mut expect = LegacyRandom::new(pass_seed);
        let (lx, lz) = forest_rock_attempt(&mut expect)
            .expect("pass seed passes");
        assert_eq!(cells, cells_at(
            -32 + lx, 50, 48 + lz, Some(45),
            &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        assert!(!cells.is_empty());
        // Centre y=46, exact extent -3..=+1.
        assert!(cells.iter().all(|c|
            (43..=47).contains(&c.1) && c.1 < SEA_LEVEL - 1),
            "{cells:?}");
    }

    #[test]
    fn cells_at_matches_descent_and_no_support_is_free() {
        let mut rng = LegacyRandom::new(5);
        let cells = cells_at(
            10, 71, 10, Some(63), &mut rng);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells, block_blob_cells((10, 64, 10),
            &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        for ground in [None, Some(72)] {
            let mut rng = LegacyRandom::new(5);
            assert!(cells_at(
                10, 71, 10, ground, &mut rng).is_empty());
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Support exactly at the surface height:
        // centre is the air cell above it, identical
        // to resolved support there.
        let mut rng = LegacyRandom::new(5);
        let cells = cells_at(
            10, 63, 10, Some(63), &mut rng);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells, block_blob_cells((10, 64, 10),
            &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // Support at `MAX_Y` stamps; top cells may
        // exceed `MAX_Y` (centre `MAX_Y + 1`, drift
        // -2..=0, reach one) for the caller to clip,
        // never below `MAX_Y - 2`.
        let mut rng = LegacyRandom::new(5);
        let cells = cells_at(
            10, MAX_Y, 10, Some(MAX_Y), &mut rng);
        assert!(!cells.is_empty());
        assert!(cells.iter().all(|c|
            (MAX_Y - 2..=MAX_Y + 2).contains(&c.1)),
            "{cells:?}");
    }

    #[test]
    fn cells_at_min_y_support_boundary() {
        // Horizon places only while origin > MIN_Y + 3;
        // origin is ground_y + 1, so ground MIN_Y + 2
        // refuses (no RNG) and MIN_Y + 3 is the lowest
        // support that stamps.
        let mut rng = LegacyRandom::new(5);
        assert!(cells_at(
            10, 71, 10, Some(MIN_Y + 2), &mut rng).is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_at(
            10, 71, 10, Some(MIN_Y + 3), &mut rng);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells, block_blob_cells(
            (10, MIN_Y + 4, 10), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // Height below MIN_Y: empty scan, no support.
        assert_eq!(
            forest_rock_ground_y_overlay(
                MIN_Y - 1, |_| None, |_| false,
                |_| "minecraft:dirt"),
            None);
    }

    #[test]
    fn chunk_attempt_draw_order_and_closure_gating() {
        use std::cell::Cell;
        // Find one rarity pass and one miss deterministically
        // (spread seeds: small consecutive seeds never pass
        // the float rarity draw — see attempt test).
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
            forest_rock_attempt(&mut LegacyRandom::new(seed))
                .is_some()
        }).expect("a passing seed exists");
        let miss_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
            forest_rock_attempt(&mut LegacyRandom::new(seed))
                .is_none()
        }).expect("a missing seed exists");
        // Rarity miss: neither closure runs, one draw spent.
        let cols = Cell::new(0);
        let grounds = Cell::new(0);
        let mut rng = LegacyRandom::new(miss_seed);
        assert!(chunk_attempt(
            -2, 3, &mut rng,
            |_, _| { cols.set(cols.get() + 1); (71, 32) },
            |_, _, _| { grounds.set(grounds.get() + 1);
                         Some(63) })
            .is_empty());
        assert_eq!((cols.get(), grounds.get()), (0, 0));
        let mut expect = LegacyRandom::new(miss_seed);
        assert!(forest_rock_attempt(&mut expect).is_none());
        assert_eq!(rng.next_long(), expect.next_long());
        // Biome miss: column read, ground never scanned,
        // no cell RNG beyond the attempt draw.
        let grounds = Cell::new(0);
        let mut rng = LegacyRandom::new(pass_seed);
        assert!(chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (71, 1),
            |_, _, _| { grounds.set(grounds.get() + 1);
                         Some(63) })
            .is_empty());
        assert_eq!(grounds.get(), 0);
        let mut expect = LegacyRandom::new(pass_seed);
        assert!(forest_rock_attempt(&mut expect).is_some());
        assert_eq!(rng.next_long(), expect.next_long());
        // Biome pass but no usable support (`None`,
        // or ground above the column height): both
        // closures run exactly once, column before
        // ground (ground receives its height), yet
        // nothing stamps and no cell RNG is spent
        // beyond the attempt draw. This row of the
        // gating matrix was unpinned: a regression
        // drawing cell RNG before the support check
        // would desync every later feature in chunk.
        for ground_y in [None, Some(72)] {
            let seq = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            assert!(chunk_attempt(
                -2, 3, &mut rng,
                |_, _| {
                    seq.set(seq.get() * 10 + 1);
                    (71, BIOME_OLD_GROWTH_SPRUCE)
                },
                |_, _, h| {
                    assert_eq!(h, 71);
                    seq.set(seq.get() * 10 + 2);
                    ground_y
                }).is_empty(), "ground {ground_y:?}");
            assert_eq!(seq.get(), 12,
                "ground {ground_y:?}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect).is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                "ground {ground_y:?}");
        }
        // Full pass on a negative chunk: identical to the
        // manual composition at cx*16+lx / cz*16+lz.
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| {
                assert_eq!(h, 71);
                Some(63)
            });
        let mut expect = LegacyRandom::new(pass_seed);
        let (lx, lz) = forest_rock_attempt(&mut expect)
            .expect("pass seed passes");
        assert_eq!(cells, cells_at(
            -32 + lx, 71, 48 + lz, Some(63), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        assert!(!cells.is_empty());
        // Overflowing chunk coords: nothing, no draws,
        // neither closure runs.
        for (cx, cz) in [
            (i32::MAX, 0),
            (0, i32::MAX),
            (i32::MIN / 16 - 1, 0),
            (0, i32::MIN / 16 - 1),
        ] {
            let cols = Cell::new(0);
            let grounds = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            assert!(chunk_attempt(
                cx, cz, &mut rng,
                |_, _| { cols.set(cols.get() + 1);
                         (71, BIOME_OLD_GROWTH_SPRUCE) },
                |_, _, _| { grounds.set(grounds.get() + 1);
                            Some(63) }).is_empty(),
                "chunk {cx},{cz}");
            assert_eq!((cols.get(), grounds.get()), (0, 0),
                "chunk {cx},{cz}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert_eq!(rng.next_long(), expect.next_long(),
                "chunk {cx},{cz}");
        }
        // Largest mul-valid chunk (`i32::MAX / 16`):
        // its last in-square cell is exactly
        // `i32::MAX`, so nothing overflows — the
        // attempt draw is spent and both closures
        // run, then the 4096 i32-edge margin in
        // `block_blob_cells_on_earlier` stamps nothing and
        // draws no cell RNG, on either axis.
        for (cx, cz) in
            [(i32::MAX / 16, 0), (0, i32::MAX / 16)]
        {
            let cols = Cell::new(0);
            let grounds = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            assert!(chunk_attempt(
                cx, cz, &mut rng,
                |_, _| { cols.set(cols.get() + 1);
                         (71, BIOME_OLD_GROWTH_SPRUCE) },
                |_, _, _| { grounds.set(grounds.get() + 1);
                            Some(63) }).is_empty(),
                "chunk {cx},{cz}");
            assert_eq!((cols.get(), grounds.get()), (1, 1),
                "chunk {cx},{cz}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect).is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                "chunk {cx},{cz}");
        }
        // Smallest mul-valid chunk (`i32::MIN / 16`):
        // its block origin is exactly `i32::MIN`, so
        // unlike one chunk further out (above, no
        // draws at all) the attempt draw is spent and
        // both closures run; then the 4096 i32-edge
        // margin stamps nothing and draws no cell
        // RNG, on either axis.
        for (cx, cz) in
            [(i32::MIN / 16, 0), (0, i32::MIN / 16)]
        {
            let cols = Cell::new(0);
            let grounds = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            assert!(chunk_attempt(
                cx, cz, &mut rng,
                |_, _| { cols.set(cols.get() + 1);
                         (71, BIOME_OLD_GROWTH_SPRUCE) },
                |_, _, _| { grounds.set(grounds.get() + 1);
                            Some(63) }).is_empty(),
                "chunk {cx},{cz}");
            assert_eq!((cols.get(), grounds.get()), (1, 1),
                "chunk {cx},{cz}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect).is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                "chunk {cx},{cz}");
        }
    }

    #[test]
    fn chunk_attempt_draw_order_sweep_matches_manual_stream() {
        // Chunk-level draw-order pin across a seed sweep,
        // replayed manually (not via `forest_rock_attempt`,
        // so a reorder inside it cannot agree with itself):
        // rarity float first, then lx, then lz, then
        // column -> biome gate -> ground, then the cell
        // RNG inside the placement, then `earlier` once
        // per stamped cell. Existing pins cover one pass
        // and one miss seed at chunk level; a swap of
        // lx/lz, position draws before rarity, cell RNG
        // before the attempt draws, or `earlier` running
        // before ground would desync later chunk features
        // while returning plausible cells on some seeds.
        use std::cell::RefCell;
        let mut passes = 0usize;
        let mut misses = 0usize;
        let mut asymmetric = 0usize;
        for seed in (0..300i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let seq = RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| {
                    seq.borrow_mut().push("column");
                    (71, BIOME_OLD_GROWTH_SPRUCE)
                },
                |_, _, h| {
                    assert_eq!(h, 71, "seed {seed}");
                    seq.borrow_mut().push("ground");
                    Some(63)
                },
                |_, _, _| {
                    seq.borrow_mut().push("earlier");
                    None
                })
                .expect("forest rock attempt succeeds");
            // Independent manual replay of the same stream.
            let mut expect = LegacyRandom::new(seed);
            let want = if expect.next_float() >= 1.0 / 3.0 {
                misses += 1;
                assert!(seq.borrow().is_empty(),
                        "seed {seed}: {:?}", seq.borrow());
                Vec::new()
            } else {
                passes += 1;
                let lx = expect.next_int_bound_panic(16);
                let lz = expect.next_int_bound_panic(16);
                if lx != lz {
                    asymmetric += 1;
                }
                let want = cells_at(
                    -32 + lx, 71, 48 + lz, Some(63),
                    &mut expect);
                let want_seq =
                    vec!["column", "ground"];
                assert_eq!(&seq.borrow()[..2], &want_seq[..],
                           "seed {seed}");
                assert!(seq.borrow()[2..].iter()
                    .all(|e| *e == "earlier"),
                    "seed {seed}: {:?}", seq.borrow());
                assert!(seq.borrow().len() - 2 >= want.len(),
                        "seed {seed}");
                want
            };
            assert_eq!(cells, want, "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
        }
        assert!(passes > 0 && misses > 0,
                "{passes} passes, {misses} misses");
        assert!(asymmetric > 0,
                "sweep must discriminate lx/lz order");
    }

    #[test]
    fn chunk_attempt_full_draw_order_manual_replay() {
        // Fully manual composed replay of the whole
        // production entry: rarity float, lx, lz, then
        // Horizon's three blobs (radii rx/ry/rz, sphere
        // dz/dy/dx, shift sx/sy/sz per blob). The replay
        // calls neither `forest_rock_attempt` nor
        // `cells_at`/`block_blob_cells_on_earlier`, so an extra
        // or reordered draw in any boundary layer
        // between the attempt and `place` cannot agree
        // with itself: the sweep above delegates its
        // blob half to `cells_at`, and the Horizon pin
        // starts at the blob, so neither alone pins
        // this composition. Column/ground draw no RNG;
        // support 63 under height 71 centres the first
        // blob at ground + 1 = 64.
        let mut passes = 0usize;
        let mut misses = 0usize;
        let mut asymmetric = 0usize;
        let mut shifted = false;
        for seed in (0..300i64)
            .map(|v| v.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let cells = chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, h| {
                    assert_eq!(h, 71, "seed {seed}");
                    Some(63)
                });
            let mut replay = LegacyRandom::new(seed);
            let want = if replay.next_float() >= 1.0 / 3.0 {
                misses += 1;
                Vec::new()
            } else {
                passes += 1;
                let lx = replay.next_int_bound_panic(16);
                let lz = replay.next_int_bound_panic(16);
                asymmetric += usize::from(lx != lz);
                let mut centre = [-32 + lx, 64, 48 + lz];
                let mut want: Vec<(i32, i32, i32)> =
                    Vec::new();
                for _ in 0..3 {
                    let rx = replay.next_int_bound_panic(2);
                    let ry = replay.next_int_bound_panic(2);
                    let rz = replay.next_int_bound_panic(2);
                    let radius =
                        (rx + ry + rz) as f32 * 0.333 + 0.5;
                    for dz in -rz..=rz {
                        for dy in -ry..=ry {
                            for dx in -rx..=rx {
                                if f64::from(
                                    dx * dx + dy * dy
                                        + dz * dz)
                                    <= f64::from(
                                        radius * radius)
                                {
                                    let cell = (
                                        centre[0] + dx,
                                        centre[1] + dy,
                                        centre[2] + dz);
                                    if !want.contains(&cell)
                                    {
                                        want.push(cell);
                                    }
                                }
                            }
                        }
                    }
                    let sx = replay.next_int_bound_panic(2) - 1;
                    let sy = -replay.next_int_bound_panic(2);
                    let sz = replay.next_int_bound_panic(2) - 1;
                    shifted |= (sx, sy, sz) != (0, 0, 0);
                    centre[0] += sx;
                    centre[1] += sy;
                    centre[2] += sz;
                }
                want
            };
            assert_eq!(cells, want, "seed {seed}");
            assert_eq!(rng.next_long(),
                       replay.next_long(), "seed {seed}");
        }
        assert!(passes > 0 && misses > 0,
                "{passes} passes, {misses} misses");
        assert!(asymmetric > 0,
                "sweep must discriminate lx/lz order");
        assert!(shifted,
                "sweep must exercise centre shift");
    }

    #[test]
    fn chunk_attempt_draw_order_sweep_replay_across_attempts() {
        // Draw-order sweep replay across attempt
        // boundaries on one shared stream: six
        // consecutive supported chunk attempts per
        // seed, replayed fully manually in lockstep
        // (rarity float, lx, lz, then per blob radii
        // rx/ry/rz, sphere dz/dy/dx, shift sx/sy/sz).
        // The full manual replay above is one attempt
        // on a fresh RNG and the shared-stream pin
        // delegates its blob half to `cells_at`, so
        // neither pins that attempt N's trailing
        // shift draws are spent before attempt N+1's
        // rarity float: a boundary reorder (or a
        // refunded/extra trailing draw) would leave
        // every later attempt's rarity, column and
        // cells desynced while each single attempt
        // still looked plausible. Support 63 under
        // height 71 centres the first blob at 64.
        let mut passes = 0usize;
        let mut misses = 0usize;
        let mut asymmetric = 0usize;
        let mut shifted = false;
        let mut after_pass = 0usize;
        for seed in (0..120i64)
            .map(|v| v.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let mut replay = LegacyRandom::new(seed);
            let mut prev_passed = false;
            for attempt in 0..6usize {
                after_pass += usize::from(prev_passed);
                let cells = chunk_attempt(
                    -2, 3, &mut rng,
                    |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                    |_, _, h| {
                        assert_eq!(h, 71,
                            "seed {seed} attempt {attempt}");
                        Some(63)
                    });
                let want = if replay.next_float()
                    >= 1.0 / 3.0
                {
                    misses += 1;
                    prev_passed = false;
                    Vec::new()
                } else {
                    passes += 1;
                    prev_passed = true;
                    let lx = replay.next_int_bound_panic(16);
                    let lz = replay.next_int_bound_panic(16);
                    asymmetric += usize::from(lx != lz);
                    let mut centre =
                        [-32 + lx, 64, 48 + lz];
                    let mut want: Vec<(i32, i32, i32)> =
                        Vec::new();
                    for _ in 0..3 {
                        let rx = replay.next_int_bound_panic(2);
                        let ry = replay.next_int_bound_panic(2);
                        let rz = replay.next_int_bound_panic(2);
                        let radius = (rx + ry + rz)
                            as f32 * 0.333 + 0.5;
                        for dz in -rz..=rz {
                            for dy in -ry..=ry {
                                for dx in -rx..=rx {
                                    if f64::from(
                                        dx * dx + dy * dy
                                            + dz * dz)
                                        <= f64::from(
                                            radius * radius)
                                    {
                                        let cell = (
                                            centre[0] + dx,
                                            centre[1] + dy,
                                            centre[2] + dz);
                                        if !want
                                            .contains(&cell)
                                        {
                                            want.push(cell);
                                        }
                                    }
                                }
                            }
                        }
                        let sx =
                            replay.next_int_bound_panic(2) - 1;
                        let sy =
                            -replay.next_int_bound_panic(2);
                        let sz =
                            replay.next_int_bound_panic(2) - 1;
                        shifted |=
                            (sx, sy, sz) != (0, 0, 0);
                        centre[0] += sx;
                        centre[1] += sy;
                        centre[2] += sz;
                    }
                    want
                };
                assert_eq!(cells, want,
                    "seed {seed} attempt {attempt}");
            }
            assert_eq!(rng.next_long(),
                replay.next_long(), "seed {seed}");
        }
        assert!(passes > 0 && misses > 0,
            "{passes} passes, {misses} misses");
        assert!(asymmetric > 0,
            "sweep must discriminate lx/lz order");
        assert!(shifted,
            "sweep must exercise centre shift");
        assert!(after_pass > 0,
            "sweep must replay attempts after a pass");
    }

    #[test]
    fn chunk_attempt_guard_outcome_does_not_desync_shared_stream() {
        // Draw-order shared-stream pin, guard arm:
        // the across-attempts replay above runs
        // supported attempts with no earlier overlay,
        // the miss-kinds pin cycles biome/ground
        // misses with `earlier` returning `None`, and
        // the guard pins compare one guarded attempt
        // on a fresh RNG against the unguarded
        // composition. None pins the absolute draw
        // order when the guard outcome itself varies
        // between attempts sharing one stream: a
        // fully guarded attempt stamps nothing yet
        // must still spend rarity, lx, lz and all
        // three blobs' interleaved radii/shift draws
        // before the next attempt's rarity float, a
        // partially guarded attempt must spend
        // identically while dropping only its
        // guarded cells, and a replaceable-overlay
        // attempt must keep every cell on that same
        // stream. Replay nine attempts per seed
        // fully manually (neither `forest_rock_attempt`
        // nor `cells_at`), cycling the guard mode by
        // attempt index; support 63 under height 71
        // centres the first blob at 64.
        use std::cell::Cell;
        let mut rarity_misses = 0usize;
        let mut fully_guarded = 0usize;
        let mut partially_guarded = 0usize;
        let mut replaceable_kept = 0usize;
        let mut after_guarded_pass = 0usize;
        for seed in (0..120i64)
            .map(|v| v.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let mut replay = LegacyRandom::new(seed);
            let mut prev_guarded_pass = false;
            for attempt in 0..9usize {
                after_guarded_pass +=
                    usize::from(prev_guarded_pass);
                // Mode 0: every cell guarded by a log.
                // Mode 1: parity-guarded cells only.
                // Mode 2: replaceable snow layer.
                let mode = attempt % 3;
                let mode_cell = Cell::new(mode);
                let seq = RefCell::new(Vec::new());
                let cells = forest_rock_chunk_attempt(
                    -2, 3, &mut rng,
                    |lx, lz| {
                        seq.borrow_mut()
                            .push(("column", lx, lz));
                        (71, BIOME_OLD_GROWTH_SPRUCE)
                    },
                    |lx, lz, h| {
                        assert_eq!(h, 71,
                            "seed {seed} attempt {attempt}");
                        seq.borrow_mut()
                            .push(("ground", lx, lz));
                        Some(63)
                    },
                    |x, y, z| {
                        seq.borrow_mut()
                            .push(("earlier", x, z));
                        match mode_cell.get() {
                            0 => Some("spruce_log"),
                            1 if (x + y + z) % 2 == 0 =>
                                Some("spruce_log"),
                            1 => None,
                            _ => Some("snow_layer"),
                        }
                    })
                    .expect("forest rock attempt succeeds");
                let seq = seq.into_inner();
                if replay.next_float() >= 1.0 / 3.0 {
                    rarity_misses += 1;
                    prev_guarded_pass = false;
                    assert!(cells.is_empty(),
                        "seed {seed} attempt {attempt}");
                    assert!(seq.is_empty(),
                        "seed {seed} attempt {attempt}: \
                         {seq:?}");
                    continue;
                }
                let lx = replay.next_int_bound_panic(16);
                let lz = replay.next_int_bound_panic(16);
                assert_eq!(&seq[..2],
                    &[("column", lx, lz),
                      ("ground", lx, lz)][..],
                    "seed {seed} attempt {attempt}");
                assert!(seq[2..].iter()
                        .all(|e| e.0 == "earlier"),
                    "seed {seed} attempt {attempt}: \
                     {seq:?}");
                // Manual Horizon blob replay: radii
                // rx/ry/rz, sphere dz/dy/dx, then the
                // centre shift sx/sy/sz, per blob.
                let mut centre = [-32 + lx, 64, 48 + lz];
                let mut blob: Vec<(i32, i32, i32)> =
                    Vec::new();
                for _ in 0..3 {
                    let rx = replay.next_int_bound_panic(2);
                    let ry = replay.next_int_bound_panic(2);
                    let rz = replay.next_int_bound_panic(2);
                    let radius = (rx + ry + rz)
                        as f32 * 0.333 + 0.5;
                    for dz in -rz..=rz {
                        for dy in -ry..=ry {
                            for dx in -rx..=rx {
                                if f64::from(
                                    dx * dx + dy * dy
                                        + dz * dz)
                                    <= f64::from(
                                        radius * radius)
                                {
                                    let cell = (
                                        centre[0] + dx,
                                        centre[1] + dy,
                                        centre[2] + dz);
                                    if !blob.contains(&cell)
                                    {
                                        blob.push(cell);
                                    }
                                }
                            }
                        }
                    }
                    let sx = replay.next_int_bound_panic(2) - 1;
                    let sy = -replay.next_int_bound_panic(2);
                    let sz = replay.next_int_bound_panic(2) - 1;
                    centre[0] += sx;
                    centre[1] += sy;
                    centre[2] += sz;
                }
                assert!(!blob.is_empty(),
                    "seed {seed} attempt {attempt}");
                let want: Vec<(i32, i32, i32)> =
                    match mode {
                        0 => {
                            fully_guarded += 1;
                            Vec::new()
                        }
                        1 => {
                            let want: Vec<_> = blob
                                .iter()
                                .copied()
                                .filter(|c| {
                                    (c.0 + c.1 + c.2)
                                        % 2 != 0
                                })
                                .collect();
                            if !want.is_empty()
                                && want.len() < blob.len()
                            {
                                partially_guarded += 1;
                            }
                            want
                        }
                        _ => {
                            replaceable_kept += 1;
                            blob.clone()
                        }
                    };
                prev_guarded_pass = mode != 2;
                assert_eq!(cells, want,
                    "seed {seed} attempt {attempt} \
                     mode {mode}");
            }
            assert_eq!(rng.next_long(),
                replay.next_long(), "seed {seed}");
        }
        assert!(rarity_misses > 0
                && fully_guarded > 0
                && partially_guarded > 0
                && replaceable_kept > 0
                && after_guarded_pass > 0,
            "{rarity_misses} {fully_guarded} \
             {partially_guarded} {replaceable_kept} \
             {after_guarded_pass}");
    }

    #[test]
    fn chunk_attempt_rarity_before_descent_manual_replay() {
        // Rarity-before-descent/in-square pin, replayed
        // fully manually in one composition: rarity
        // float FIRST, then in-square lx/lz, then
        // column, then ground (the descent snapshot),
        // then Horizon's blob draws. The sweep above
        // delegates its blob half to `cells_at` at a
        // fixed height/support, and the full manual
        // replay above never records what column/ground
        // received, so a reorder that ran the descent
        // before the rarity/in-square draws (or fed it
        // a default column) could still agree with
        // both. Here height depends on lx and support
        // on lz, so descent depth and blob centre vary
        // with the drawn column: on a rarity miss
        // neither closure may run and only the float
        // is spent; on a pass ground must receive
        // exactly the manual (lx, lz, height), and the
        // cells/stream must match the manual blob
        // replay centred at support + 1.
        use std::cell::RefCell;
        let mut passes = 0usize;
        let mut misses = 0usize;
        let mut asymmetric = 0usize;
        let mut shifted = false;
        let mut depths = std::collections::HashSet::new();
        let mut columns = std::collections::HashSet::new();
        for seed in (0..300i64)
            .map(|v| v.wrapping_mul(2_654_435_761))
        {
            let seq = RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(seed);
            let cells = chunk_attempt(
                2, -3, &mut rng,
                |lx, lz| {
                    seq.borrow_mut().push(
                        ("column", lx, lz, 72 + lx));
                    (72 + lx, BIOME_OLD_GROWTH_SPRUCE)
                },
                |lx, lz, h| {
                    seq.borrow_mut().push(
                        ("ground", lx, lz, h));
                    Some(55 + lz)
                });
            let mut replay = LegacyRandom::new(seed);
            let want = if replay.next_float() >= 1.0 / 3.0 {
                misses += 1;
                assert!(seq.borrow().is_empty(),
                        "seed {seed}: {:?}", seq.borrow());
                Vec::new()
            } else {
                passes += 1;
                let lx = replay.next_int_bound_panic(16);
                let lz = replay.next_int_bound_panic(16);
                asymmetric += usize::from(lx != lz);
                depths.insert((72 + lx) - (55 + lz));
                columns.insert((lx, lz));
                assert_eq!(*seq.borrow(), vec![
                    ("column", lx, lz, 72 + lx),
                    ("ground", lx, lz, 72 + lx)],
                    "seed {seed}");
                let mut centre =
                    [32 + lx, 56 + lz, -48 + lz];
                let mut want: Vec<(i32, i32, i32)> =
                    Vec::new();
                for _ in 0..3 {
                    let rx = replay.next_int_bound_panic(2);
                    let ry = replay.next_int_bound_panic(2);
                    let rz = replay.next_int_bound_panic(2);
                    let radius =
                        (rx + ry + rz) as f32 * 0.333 + 0.5;
                    for dz in -rz..=rz {
                        for dy in -ry..=ry {
                            for dx in -rx..=rx {
                                if f64::from(
                                    dx * dx + dy * dy
                                        + dz * dz)
                                    <= f64::from(
                                        radius * radius)
                                {
                                    let cell = (
                                        centre[0] + dx,
                                        centre[1] + dy,
                                        centre[2] + dz);
                                    if !want.contains(&cell)
                                    {
                                        want.push(cell);
                                    }
                                }
                            }
                        }
                    }
                    let sx = replay.next_int_bound_panic(2) - 1;
                    let sy = -replay.next_int_bound_panic(2);
                    let sz = replay.next_int_bound_panic(2) - 1;
                    shifted |= (sx, sy, sz) != (0, 0, 0);
                    centre[0] += sx;
                    centre[1] += sy;
                    centre[2] += sz;
                }
                assert!(!want.is_empty(), "seed {seed}");
                want
            };
            assert_eq!(cells, want, "seed {seed}");
            assert_eq!(rng.next_long(),
                       replay.next_long(), "seed {seed}");
        }
        // Exact rarity-before-descent census of the
        // 300-seed sweep (not just both-outcomes):
        // 98 passes reach ground with 81 distinct
        // drawn columns over 30 descent depths, and
        // 202 misses run neither closure. A sweep
        // that degenerated (seed step, rarity
        // threshold, or in-square bound drifting)
        // could keep passes/misses nonzero while
        // no longer discriminating a descent fed
        // a default or swapped column; the exact
        // counts fail then. 92 of the passes are
        // asymmetric, so lx/lz order is exercised
        // on nearly every landed column.
        assert_eq!((passes, misses), (98, 202));
        assert_eq!(asymmetric, 92,
                "sweep must discriminate lx/lz order");
        assert_eq!(columns.len(), 81,
                "distinct drawn columns fed to ground");
        assert_eq!(depths.len(), 30,
                "sweep must vary descent depth");
        assert!(shifted,
                "sweep must exercise centre shift");
    }

    #[test]
    fn chunk_attempt_rarity_before_ground_miss_exact_column() {
        // Ground-miss row of rarity-before-descent:
        // the manual replay above always finds
        // support, so it cannot pin that a descent
        // miss still spent the rarity float (and
        // in-square draws) before ground ran, fed
        // ground exactly the drawn column, and then
        // spent no cell RNG. Here ground always
        // returns `None`: on a rarity miss neither
        // closure runs and only the float is spent;
        // on a pass column then ground receive
        // exactly the manual (lx, lz, height), no
        // cell stamps, `earlier` is never consulted,
        // and the stream stops after lx/lz. Height
        // varies with lx so a default/swapped column
        // fed to ground cannot agree.
        use std::cell::RefCell;
        let mut passes = 0usize;
        let mut misses = 0usize;
        let mut asymmetric = 0usize;
        let mut columns = std::collections::HashSet::new();
        for seed in (0..300i64)
            .map(|v| v.wrapping_mul(2_654_435_761))
        {
            let seq = RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(seed);
            let cells = forest_rock_chunk_attempt(
                2, -3, &mut rng,
                |lx, lz| {
                    seq.borrow_mut().push(
                        ("column", lx, lz, 72 + lx));
                    (72 + lx, BIOME_OLD_GROWTH_SPRUCE)
                },
                |lx, lz, h| {
                    seq.borrow_mut().push(
                        ("ground", lx, lz, h));
                    None
                },
                |x, y, z| {
                    seq.borrow_mut().push(
                        ("earlier", x, y, z));
                    None
                })
                .expect("forest rock attempt succeeds");
            assert!(cells.is_empty(), "seed {seed}");
            let mut replay = LegacyRandom::new(seed);
            if replay.next_float() >= 1.0 / 3.0 {
                misses += 1;
                assert!(seq.borrow().is_empty(),
                        "seed {seed}: {:?}", seq.borrow());
            } else {
                passes += 1;
                let lx = replay.next_int_bound_panic(16);
                let lz = replay.next_int_bound_panic(16);
                asymmetric += usize::from(lx != lz);
                columns.insert((lx, lz));
                assert_eq!(*seq.borrow(), vec![
                    ("column", lx, lz, 72 + lx),
                    ("ground", lx, lz, 72 + lx)],
                    "seed {seed}");
            }
            assert_eq!(rng.next_long(),
                       replay.next_long(), "seed {seed}");
        }
        // Same exact census as the supported
        // rarity-before-descent sweep: every pass
        // reached ground with its exact column and
        // missed there; every rarity miss spent
        // only its float before any descent.
        assert_eq!((passes, misses), (98, 202));
        assert_eq!(asymmetric, 92,
                "sweep must discriminate lx/lz order");
        assert_eq!(columns.len(), 81,
                "distinct drawn columns fed to ground");
    }

    #[test]
    fn chunk_attempt_output_is_stamp_ready() {
        // The exact contract `decorate_forest_rock`
        // consumes: stamp FOREST_ROCK_BLOCK at every
        // returned cell, no filtering. So output must
        // be non-empty on a supported pass, deduped,
        // within Horizon's exact extent of the landed
        // column's air cell (centre drift -2..=0 plus
        // one cell of blob reach = -3..=+1 per axis),
        // and never above the 45-cell three-blob cap.
        let mut stamped = 0;
        // Spread seeds so some pass float rarity (above).
        for seed in (0..60i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let cells = chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(63));
            let mut expect = LegacyRandom::new(seed);
            let Some((lx, lz)) =
                forest_rock_attempt(&mut expect)
            else {
                assert!(cells.is_empty(), "seed {seed}");
                continue;
            };
            stamped += 1;
            assert!(!cells.is_empty(), "seed {seed}");
            assert!(cells.len() <= 45, "seed {seed}");
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len(),
                "seed {seed}");
            assert!(cells.iter().all(|c|
                (-3..=1).contains(&(c.0 - (-32 + lx)))
                    && (-3..=1).contains(&(c.1 - 64))
                    && (-3..=1).contains(&(c.2 - (48 + lz)))),
                "seed {seed}: {cells:?}");
            // Caller stamps this name verbatim.
            assert_eq!(FOREST_ROCK_BLOCK,
                       "minecraft:mossy_cobblestone");
        }
        assert!(stamped > 0);
    }

    #[test]
    fn stamp_ratio_is_all_mossy_no_plain_cobblestone() {
        // Vanilla `forest_rock` is a single-state
        // feature: every stamped cell is
        // mossy_cobblestone, never a mossy/plain
        // cobblestone mix (that mix belongs to
        // structure processors, not block_blob).
        // Tally the caller-visible stamp name over
        // a rarity sweep, per boulder and in total,
        // so a per-cell state choice creeping into
        // the stamp (e.g. a 50% plain-cobblestone
        // roll) fails on the ratio, not just on
        // the constant's spelling.
        let classify = |name: &str| match name {
            "minecraft:mossy_cobblestone" => (1, 0, 0),
            "minecraft:cobblestone" => (0, 1, 0),
            _ => (0, 0, 1),
        };
        let (mut mossy, mut plain, mut other) =
            (0usize, 0usize, 0usize);
        let mut stamped_attempts = 0usize;
        for seed in (0..300i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let cells = chunk_attempt(
                -2, 3, &mut LegacyRandom::new(seed),
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(63));
            if cells.is_empty() {
                continue;
            }
            stamped_attempts += 1;
            let (mut m, mut p, mut o) =
                (0usize, 0usize, 0usize);
            for _cell in &cells {
                let (dm, dp, do_) =
                    classify(FOREST_ROCK_BLOCK);
                m += dm;
                p += dp;
                o += do_;
            }
            // Per-boulder ratio is exactly 100:0.
            assert_eq!((m, p, o), (cells.len(), 0, 0),
                "seed {seed}");
            mossy += m;
            plain += p;
            other += o;
        }
        // Non-vacuous sweep: ~1-in-3 rarity passes
        // (band pinned by the attempt test) and
        // hundreds of stamped cells in total.
        assert!((70..=130).contains(&stamped_attempts),
            "{stamped_attempts}");
        assert!(mossy > 300, "{mossy}");
        // Aggregate ratio is exactly 100:0 too —
        // no plain cobblestone, no other state.
        assert_eq!((plain, other), (0, 0));
        assert_eq!(mossy * 100 / (mossy + plain + other),
                   100);
    }

    #[test]
    fn earlier_cobble_and_mossy_drop_from_stamp_ratio() {
        // Earlier plain-cobblestone and
        // mossy-cobblestone overlay cells are both
        // non-replaceable stone-family: the guard
        // drops them from the stamp list instead
        // of overwriting/converting them, so they
        // never enter the mossy:plain ratio of
        // what this feature stamps, and the kept
        // cells stay 100% mossy.
        for name in [
            "cobblestone",
            "minecraft:cobblestone",
            "mossy_cobblestone",
            "minecraft:mossy_cobblestone",
        ] {
            assert!(!forest_rock_replaceable_earlier(name),
                    "{name}");
        }
        let (pass_seed, baseline) = (0..200i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find_map(|seed| {
                let cells = chunk_attempt(
                    -2, 3, &mut LegacyRandom::new(seed),
                    |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                    |_, _, _| Some(63));
                (cells.len() >= 6).then_some((seed, cells))
            }).expect("a six-cell passing seed exists");
        // First two cells already plain cobblestone,
        // next two already mossy (mixed spellings);
        // the rest have no earlier overlay.
        let earlier_names: [Option<&'static str>; 4] = [
            Some("cobblestone"),
            Some("minecraft:cobblestone"),
            Some("mossy_cobblestone"),
            Some("minecraft:mossy_cobblestone"),
        ];
        let guarded = forest_rock_chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63),
            |x, y, z| {
                baseline.iter()
                    .position(|c| *c == (x, y, z))
                    .and_then(|i| {
                        earlier_names.get(i).copied()
                    })
                    .flatten()
            })
            .expect("forest rock attempt succeeds");
        // Exactly the 2 plain + 2 mossy earlier
        // cells dropped, order of the rest kept.
        assert_eq!(guarded, baseline[4..]);
        assert_eq!(baseline.len() - guarded.len(), 4);
        // Kept stamps are still all mossy, none
        // plain: ratio 100:0 after the guard.
        assert!(!guarded.is_empty());
        assert_eq!(FOREST_ROCK_BLOCK,
                   "minecraft:mossy_cobblestone");
        assert_ne!(FOREST_ROCK_BLOCK,
                   "minecraft:cobblestone");
    }

    #[test]
    fn mossy_ratio_distribution_over_earlier_stamp_states() {
        // Distribution pin across every earlier-stamp
        // state a baseline cell can carry, not just
        // the single-seed plain/mossy drop above:
        // cycling five states over the baseline list
        // (no overlay, replaceable cover, plain
        // cobblestone, mossy cobblestone, other
        // non-replaceable) over a 300-seed sweep,
        // exactly the first two states survive the
        // guard -- in baseline order, per seed -- and
        // the other three drop, wherever in the blob
        // (support cell included) they land. The
        // surviving stamps are therefore 100:0
        // mossy:plain at every distribution point,
        // and each state is exercised often enough
        // that a guard widening/narrowing for one
        // state cannot hide in an empty category.
        const STATES: [Option<&'static str>; 5] = [
            None,
            Some("minecraft:short_grass"),
            Some("cobblestone"),
            Some("minecraft:mossy_cobblestone"),
            Some("spruce_log"),
        ];
        // State classification itself: only the
        // replaceable cover passes the guard test.
        assert!(forest_rock_replaceable_earlier(
            "minecraft:short_grass"));
        for name in ["cobblestone",
                     "minecraft:mossy_cobblestone",
                     "spruce_log"] {
            assert!(!forest_rock_replaceable_earlier(name),
                    "{name}");
        }
        let mut per_state = [0usize; 5];
        let (mut kept_total, mut baseline_total) =
            (0usize, 0usize);
        for seed in (0..300i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let baseline = chunk_attempt(
                -2, 3, &mut LegacyRandom::new(seed),
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(63));
            if baseline.is_empty() {
                continue;
            }
            for i in 0..baseline.len() {
                per_state[i % STATES.len()] += 1;
            }
            baseline_total += baseline.len();
            let guarded = forest_rock_chunk_attempt(
                -2, 3, &mut LegacyRandom::new(seed),
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(63),
                |x, y, z| {
                    baseline.iter()
                        .position(|c| *c == (x, y, z))
                        .map(|i| STATES[i % STATES.len()])
                        .flatten()
                })
                .expect("forest rock attempt succeeds");
            let want: Vec<_> = baseline.iter()
                .enumerate()
                .filter(|(i, _)| i % STATES.len() < 2)
                .map(|(_, &cell)| cell)
                .collect();
            assert_eq!(guarded, want, "seed {seed}");
            kept_total += guarded.len();
        }
        // Non-vacuous distribution: every state
        // landed on many baseline cells, and kept /
        // dropped split exactly on the state line.
        assert!(per_state.iter().all(|&n| n > 50),
                "{per_state:?}");
        assert_eq!(per_state.iter().sum::<usize>(),
                   baseline_total);
        assert_eq!(kept_total, per_state[0] + per_state[1]);
        assert_eq!(baseline_total - kept_total,
                   per_state[2] + per_state[3]
                       + per_state[4]);
        // Every kept stamp is the single mossy state:
        // ratio 100:0, no plain cobblestone stamped
        // over any earlier-state distribution.
        assert_eq!(FOREST_ROCK_BLOCK,
                   "minecraft:mossy_cobblestone");
        assert_ne!(FOREST_ROCK_BLOCK,
                   "minecraft:cobblestone");
        assert_eq!(kept_total * 100 / kept_total, 100);
    }

    #[test]
    fn mossy_ratio_descent_distribution_over_seeds() {
        // Composition pin: the stamp-ratio sweep
        // above and the earlier-state distribution
        // both sit at one fixed descent (height 71,
        // support 63), while the descent-depth
        // distribution pin counts landed columns
        // and cell extents without ever classifying
        // the stamp name per depth. A depth-gated
        // plain-cobblestone mix (or a deep-descent
        // stamp shrinking to nothing) would pass
        // all three separately. Run the descent
        // pin's exact 4800-seed sweep through the
        // production chunk attempt at the same four
        // extra heights above the centre (column
        // heights 63/65/80/191 over support 63 =
        // descent 0/2/17/128 to centre y=64),
        // rotating depth by seed index so every
        // bucket draws from the whole in-square:
        // per depth, the landed distribution must
        // stay uniform and every stamped cell must
        // tally 100:0 mossy:plain, per boulder,
        // per bucket and in aggregate.
        const HEIGHTS: [i32; 4] = [63, 65, 80, 191];
        let mut bucket_passes = [0usize; 4];
        // Per bucket: mossy, plain, other stamps.
        let mut bucket_stamp = [[0usize; 3]; 4];
        let mut bucket_covered = [[false; 256]; 4];
        let mut bucket_diagonal = [0usize; 4];
        for index in 0..4800i64 {
            let seed =
                index.wrapping_mul(2_654_435_761);
            let bucket = (index % 4) as usize;
            let height = HEIGHTS[bucket];
            // Replay the attempt draw only to learn
            // the landed column; the production call
            // below consumes the identical stream.
            let attempt = forest_rock_attempt(
                &mut LegacyRandom::new(seed));
            let cells = chunk_attempt(
                -2, 3, &mut LegacyRandom::new(seed),
                |_, _| (height, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(63));
            // Support always resolves, so emptiness
            // is exactly the rarity miss at every
            // descent depth: no depth may swallow
            // or invent a boulder.
            assert_eq!(cells.is_empty(),
                       attempt.is_none(),
                       "seed {seed} height {height}");
            let Some((lx, lz)) = attempt else {
                continue;
            };
            assert!((0..16).contains(&lx), "lx {lx}");
            assert!((0..16).contains(&lz), "lz {lz}");
            // Landed stamp extent around the centre
            // (-32 + lx, 64, 48 + lz) at this depth.
            let (x, z) = (-32 + lx, 48 + lz);
            assert!(!cells.is_empty(),
                    "seed {seed} height {height}");
            assert!(cells.iter().all(|c|
                (-3..=1).contains(&(c.0 - x))
                    && (-3..=1).contains(&(c.1 - 64))
                    && (-3..=1).contains(&(c.2 - z))),
                "seed {seed} height {height}: {cells:?}");
            let (mut m, mut pl, mut o) =
                (0usize, 0usize, 0usize);
            for _cell in &cells {
                match FOREST_ROCK_BLOCK {
                    "minecraft:mossy_cobblestone" =>
                        m += 1,
                    "minecraft:cobblestone" =>
                        pl += 1,
                    _ => o += 1,
                }
            }
            // Per-boulder ratio exactly 100:0 at
            // every descent depth.
            assert_eq!((m, pl, o),
                       (cells.len(), 0, 0),
                       "seed {seed} height {height}");
            bucket_stamp[bucket][0] += m;
            bucket_stamp[bucket][1] += pl;
            bucket_stamp[bucket][2] += o;
            bucket_passes[bucket] += 1;
            bucket_covered[bucket]
                [(lx * 16 + lz) as usize] = true;
            if lx == lz {
                bucket_diagonal[bucket] += 1;
            }
        }
        // Exact deterministic bucket counts (same
        // sweep as the descent distribution pin):
        // no depth starves or swallows the square.
        assert_eq!(bucket_passes,
                   [408, 391, 390, 412]);
        let (mut mossy, mut plain, mut other) =
            (0usize, 0usize, 0usize);
        for bucket in 0..4 {
            // Uniform landed distribution per depth
            // (this sweep covers 200..=213 cells and
            // hits the diagonal 29..=31 times per
            // bucket; bands reject a collapsed or
            // diagonal-only landing at any depth).
            let covered = bucket_covered[bucket]
                .into_iter().filter(|&h| h).count();
            assert!((180..=230).contains(&covered),
                    "bucket {bucket} covered {covered}");
            assert!(
                (12..=45)
                    .contains(&bucket_diagonal[bucket]),
                "bucket {bucket} diagonal {}",
                bucket_diagonal[bucket]);
            // Per-depth mossy ratio exactly 100:0,
            // non-vacuous: at least one mossy cell
            // per landed boulder in the bucket.
            let [m, pl, o] = bucket_stamp[bucket];
            assert!(m >= bucket_passes[bucket],
                    "bucket {bucket} mossy {m}");
            assert_eq!((pl, o), (0, 0),
                       "bucket {bucket}");
            assert_eq!(m * 100 / (m + pl + o), 100,
                       "bucket {bucket}");
            mossy += m;
            plain += pl;
            other += o;
        }
        // Aggregate over all depths and seeds:
        // still exactly 100:0, no plain cobble.
        assert!(mossy >= 1601, "{mossy}");
        assert_eq!((plain, other), (0, 0));
        assert_eq!(mossy * 100 / (mossy + plain + other),
                   100);
    }

    #[test]
    fn chunk_attempt_is_translation_invariant_all_axes() {
        // The stamp-ready pin above only exercises
        // chunk (-2, 3) at height 71 / support 63.
        // The same relative terrain in a far chunk
        // at a different height must stamp exactly
        // the base list translated — same order,
        // same RNG stream — so absolute-coordinate
        // leakage (chunk-local masking, sign slips
        // in cx*16 / cz*16, a centre derived from
        // height instead of support) cannot pass.
        // Deltas are asymmetric per axis so an
        // x/z swap cannot pass by symmetry.
        let mut stamped = 0;
        for seed in (0..60i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let base = chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, h| Some(h - 8));
            let base_stream = rng.next_long();
            let mut rng = LegacyRandom::new(seed);
            let shifted = chunk_attempt(
                6250, -6250, &mut rng,
                |_, _| (200, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, h| Some(h - 8));
            assert_eq!(rng.next_long(), base_stream,
                "seed {seed}");
            let want: Vec<_> = base.iter()
                .map(|&(x, y, z)|
                    (x + 100_032, y + 129, z - 100_048))
                .collect();
            assert_eq!(shifted, want, "seed {seed}");
            if !base.is_empty() {
                stamped += 1;
            }
        }
        assert!(stamped > 0);
    }

    #[test]
    fn absurd_heights_clamp_instead_of_overflowing() {
        // Ground scan never queries above MAX_Y, however
        // large the caller's height.
        let mut highest = MIN_Y;
        let ground = forest_rock_ground_y_overlay(
            i32::MAX, |_| None, |_| false, |y| {
            highest = highest.max(y);
            if y == MAX_Y { "minecraft:dirt" }
            else { "minecraft:stone" }
        });
        assert_eq!(ground, Some(MAX_Y));
        assert_eq!(highest, MAX_Y);
        // cells_at with height = i32::MAX centres on the
        // same support as a normal height (no overflow).
        let mut rng = LegacyRandom::new(5);
        let cells = cells_at(
            10, i32::MAX, 10, Some(63), &mut rng);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells, block_blob_cells(
            (10, 64, 10), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // Support above the build limit: nothing, no RNG.
        let mut rng = LegacyRandom::new(5);
        assert!(cells_at(
            10, i32::MAX, 10, Some(MAX_Y + 1), &mut rng)
            .is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn blob_world_bounds_are_worldgen_bounds() {
        // The virtual world's placement bounds must be
        // worldgen's MIN_Y/MAX_Y themselves (the same
        // range the caller's `put` clips to), not a
        // hardcoded height that could drift from
        // settings. Horizon only reads min_y today;
        // max_y is pinned so a future Horizon read
        // cannot silently see a stale ceiling.
        use horizon_world::worldgen::placement::
            PlacementContext as _;
        let mut world = BlobWorld {
            placed: Vec::new(),
            earlier: &|_, _, _| None,
            blocked: RefCell::new(std::collections::HashMap::new()),
            support_found: std::cell::Cell::new(None),
            can_place_on: &|_, _, _| false,
        };
        assert_eq!(world.min_y().unwrap(), MIN_Y);
        assert_eq!(world.max_y().unwrap(), MAX_Y);
        // Regression: no heightmap is modelled, so
        // `height` must not fabricate `MAX_Y` for
        // this empty world — it is `Unavailable`
        // for every heightmap kind (a kind-specific
        // fallback, e.g. answering WorldSurface
        // from the support snapshot, would be just
        // as fabricated), whatever column is asked
        // about, world-edge columns included.
        for kind in horizon_world::heightmap::
            HeightmapType::ALL
        {
            for (x, z) in [(0, 0), (-16, 15),
                           (i32::MAX, i32::MIN)] {
                assert!(matches!(
                    world.height(kind, x, z),
                    Err(horizon_world::worldgen::
                        placement::
                        PlacementQueryError::
                        Unavailable)),
                    "{kind:?} column {x},{z}");
            }
        }
        // Trait-required stubs Horizon does not read
        // today, pinned so a future Horizon read
        // cannot silently see different answers:
        // the any-height probe cannot answer fast
        // (`None`, never a fabricated pass — not at
        // `MAX_Y`, not even at `MIN_Y`, for any
        // kind, and not for absurd corner/size/y
        // either: a size- or y-gated `Some(false)`
        // fast path would still be inventing an
        // answer this world does not have), block
        // state is synthetic stone exactly on
        // predicate cells (air elsewhere), and the
        // section write path records only stone
        // stamps.
        for kind in horizon_world::heightmap::
            HeightmapType::ALL
        {
            for (corner, size, y) in [
                ([0, 0], 16, MIN_Y),
                ([0, 0], 16, MAX_Y),
                ([0, 0], 16, MAX_Y + 1),
                ([i32::MAX, i32::MIN], i32::MAX,
                 i32::MAX),
                ([i32::MIN, i32::MAX], 0, i32::MIN),
                ([-16, -16], -1, 63),
            ] {
                assert_eq!(
                    world.any_height_at_least(
                        kind, corner, size, y)
                        .unwrap(),
                    None, "{kind:?} {corner:?} \
                           size {size} y {y}");
            }
        }
        let mut world = BlobWorld {
            placed: Vec::new(),
            earlier: &|_, _, _| None,
            blocked: RefCell::new(std::collections::HashMap::new()),
            support_found: std::cell::Cell::new(None),
            can_place_on: &|x, y, z| (x, y, z) == (1, 63, 2),
        };
        assert_eq!(world.block_state([1, 63, 2]).unwrap(),
                   SYNTHETIC_STONE);
        assert_eq!(world.block_state([1, 64, 2]).unwrap(),
                   SYNTHETIC_AIR);
        world.set_section_block([3, 64, 5], SYNTHETIC_STONE)
            .unwrap();
        assert_eq!(world.placed, vec![(3, 64, 5)]);
        // A non-stone section write is not a mossy
        // stamp: it must not enter the stamp list.
        world.set_section_block([4, 64, 5], SYNTHETIC_AIR)
            .unwrap();
        assert_eq!(world.placed, vec![(3, 64, 5)]);
        // Stamping must not conjure a heightmap:
        // the queries above ran on a world that had
        // never stamped, so a height derived from
        // `placed` (e.g. the highest stamp in the
        // column) would pass them all. Even with a
        // stamp at the build ceiling in column
        // (3, 5), `height` stays `Unavailable` and
        // the any-height probe stays `None` at and
        // below that stamp, for every kind, and the
        // bounds do not move.
        world.set_section_block([3, MAX_Y, 5],
                                SYNTHETIC_STONE)
            .unwrap();
        assert_eq!(world.placed,
                   vec![(3, 64, 5), (3, MAX_Y, 5)]);
        assert_eq!(world.min_y().unwrap(), MIN_Y);
        assert_eq!(world.max_y().unwrap(), MAX_Y);
        for kind in horizon_world::heightmap::
            HeightmapType::ALL
        {
            assert!(matches!(
                world.height(kind, 3, 5),
                Err(horizon_world::worldgen::
                    placement::PlacementQueryError::
                    Unavailable)),
                "{kind:?} stamped column");
            for y in [64, MAX_Y] {
                assert_eq!(
                    world.any_height_at_least(
                        kind, [0, 0], 16, y).unwrap(),
                    None, "{kind:?} y {y}");
            }
        }
    }

    #[test]
    fn below_min_y_support_is_empty_and_free() {
        // Support below the build floor can never be
        // descended to (Horizon's origin > MIN_Y + 3
        // floor stops first): empty, no cell RNG, for
        // both a normal and a floor-level height.
        for (height, ground) in
            [(71, MIN_Y - 1), (71, i32::MIN), (MIN_Y, MIN_Y - 1)]
        {
            let mut rng = LegacyRandom::new(5);
            assert!(cells_at(
                10, height, 10, Some(ground), &mut rng)
                .is_empty(), "{height} {ground}");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long(),
                "{height} {ground}");
        }
        // Same refusal through the production
        // composition (only `cells_at` was pinned
        // above): a rarity pass over below-floor
        // support — including the exact `MIN_Y + 2`
        // boundary — still runs `column`/`ground`
        // once each, but stamps nothing, consults no
        // earlier-overlay cell, and spends only the
        // attempt draw (no cell RNG). A guard or
        // descent moved ahead of the floor check
        // would break one of these.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        for (height, ground) in [
            (71, MIN_Y - 1),
            (71, i32::MIN),
            (71, MIN_Y + 2),
            (MIN_Y, MIN_Y - 1),
        ] {
            let columns = Cell::new(0);
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| {
                    columns.set(columns.get() + 1);
                    (height, BIOME_OLD_GROWTH_SPRUCE)
                },
                |_, _, h| {
                    grounds.set(grounds.get() + 1);
                    assert_eq!(h, height);
                    Some(ground)
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("spruce_log")
                })
                .expect("forest rock attempt succeeds");
            assert!(cells.is_empty(),
                    "height {height} ground {ground}");
            assert_eq!(
                (columns.get(), grounds.get(),
                 earliers.get()),
                (1, 1, 0),
                "height {height} ground {ground}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "height {height} ground {ground}");
        }
    }

    #[test]
    fn stamp_contract_first_write_unconditional_no_sea_gate() {
        // First-write order: the stamp list is Horizon's
        // raw write sequence deduplicated keeping each
        // cell's FIRST occurrence — the caller stamps
        // in exactly this order, so a last-write or
        // sorted dedupe would be a contract change.
        for seed in 0..40i64 {
            let feature = block_blob_feature();
            let mut world = BlobWorld {
                placed: Vec::new(),
                earlier: &|_, _, _| None,
                blocked: RefCell::new(std::collections::HashMap::new()),
                support_found: std::cell::Cell::new(None),
                can_place_on: &|_, y, _| y == 63,
            };
            let mut raw_rng = LegacyRandom::new(seed);
            feature.place(
                &mut world, &mut raw_rng, [10, 64, 10])
                .expect("raw Horizon place succeeds");
            let mut seen: HashSet<(i32, i32, i32)> =
                HashSet::new();
            let mut first_write = world.placed.clone();
            first_write.retain(|cell| seen.insert(*cell));
            let mut rng = LegacyRandom::new(seed);
            assert_eq!(
                cells_on(
                    (10, 64, 10), &mut rng, &|_, y, _| y == 63),
                first_write, "seed {seed}");
            assert_eq!(rng.next_long(), raw_rng.next_long(),
                "seed {seed}");
        }
        // Unconditional against terrain once support
        // is found: cells at and below the support
        // surface are stamped, not filtered to air
        // (vanilla setBlock shape) — the caller must
        // not re-filter the list either. The only
        // filter is the earlier-overlay guard inside
        // `forest_rock_chunk_attempt`, pinned below.
        let mut saw_at_support = false;
        let mut saw_below_support = false;
        for seed in 0..60i64 {
            let cells = cells_at(
                10, 63, 10, Some(63),
                &mut LegacyRandom::new(seed));
            saw_at_support |= cells.iter().any(|c| c.1 == 63);
            saw_below_support |= cells.iter().any(|c| c.1 < 63);
        }
        assert!(saw_at_support && saw_below_support);
        // No sea-level gate (none is proven in tree, so
        // none may be added silently): support far below
        // the column height — a submerged lake-bed
        // column — stamps exactly as resolved support
        // there, stream included.
        let mut rng = LegacyRandom::new(5);
        let cells = cells_at(
            10, 71, 10, Some(20), &mut rng);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(cells, block_blob_cells((10, 21, 10),
            &mut expect));
        assert!(!cells.is_empty());
        assert_eq!(rng.next_long(), expect.next_long());
        // Argument forwarding the production caller
        // relies on: `column` runs once with the landed
        // in-square coords, `ground` once with those
        // same coords and the height `column` returned.
        // Spread seeds so one passes float rarity (above).
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
            forest_rock_attempt(&mut LegacyRandom::new(seed))
                .is_some()
        }).expect("a passing seed exists");
        let (lx, lz) = forest_rock_attempt(
            &mut LegacyRandom::new(pass_seed))
            .expect("pass seed passes");
        let column_args = RefCell::new(Vec::new());
        let ground_args = RefCell::new(Vec::new());
        let cells = chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |x, z| {
                column_args.borrow_mut().push((x, z));
                (71, BIOME_OLD_GROWTH_PINE)
            },
            |x, z, h| {
                ground_args.borrow_mut().push((x, z, h));
                Some(63)
            });
        assert!(!cells.is_empty());
        assert_eq!(*column_args.borrow(), vec![(lx, lz)]);
        assert_eq!(*ground_args.borrow(), vec![(lx, lz, 71)]);
    }

    #[test]
    fn earlier_non_replaceable_cells_are_guarded() {
        // Supervisor pin: the mossy stamp is correct
        // against terrain but must not overwrite
        // non-replaceable cells earlier step-9 bodies
        // already stamped. Baseline = same attempt
        // with no earlier overlay.
        // A rarity pass whose boulder has at least
        // five cells (three 1-cell blobs can dedupe
        // below that, so search, don't assume).
        let (pass_seed, baseline) = (0..200i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find_map(|seed| {
                let cells = chunk_attempt(
                    -2, 3, &mut LegacyRandom::new(seed),
                    |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                    |_, _, _| Some(63));
                (cells.len() >= 5).then_some((seed, cells))
            }).expect("a five-cell passing seed exists");
        let mut base_rng = LegacyRandom::new(pass_seed);
        assert_eq!(baseline, chunk_attempt(
            -2, 3, &mut base_rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63)));
        // Earlier stamps on the first five blob cells:
        // log/leaves/podzol-disc are protected,
        // snow layer / grass are replaceable and the
        // mossy stamp still overwrites them. Prefixed
        // and short spellings read the same.
        let earlier_names: [Option<&'static str>; 5] = [
            Some("spruce_log"),
            Some("minecraft:spruce_leaves"),
            Some("podzol"),
            Some("snow_layer"),
            Some("minecraft:short_grass"),
        ];
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(pass_seed);
        let guarded = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63),
            |x, y, z| {
                queried.borrow_mut().push((x, y, z));
                baseline.iter().position(|c| *c == (x, y, z))
                    .and_then(|i| earlier_names.get(i).copied())
                    .flatten()
            })
            .expect("forest rock attempt succeeds");
        // Exactly the three protected cells dropped,
        // first-write order of the rest preserved.
        let expect: Vec<_> = baseline.iter().enumerate()
            .filter(|(i, _)| *i >= 3)
            .map(|(_, c)| *c).collect();
        assert_eq!(guarded, expect);
        // Guard consulted once per computed cell, in
        // stamp order, and drew no RNG.
        assert!(baseline.iter().all(|c| queried.borrow().contains(c)));
        assert_eq!(rng.next_long(), base_rng.next_long());
        // Every cell protected: stamps nothing, but
        // the attempt + cell stream is still spent
        // exactly as the unguarded attempt.
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63),
            |_, _, _| Some("spruce_log"))
            .expect("forest rock attempt succeeds");
        assert!(cells.is_empty());
        let mut expect_rng = LegacyRandom::new(pass_seed);
        let _ = chunk_attempt(
            -2, 3, &mut expect_rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63));
        assert_eq!(rng.next_long(), expect_rng.next_long());
        // Rarity miss: `earlier` is never consulted.
        let miss_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
            forest_rock_attempt(&mut LegacyRandom::new(seed))
                .is_none()
        }).expect("a missing seed exists");
        let calls = std::cell::Cell::new(0);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut LegacyRandom::new(miss_seed),
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63),
            |_, _, _| { calls.set(calls.get() + 1);
                         Some("spruce_log") })
            .expect("forest rock attempt succeeds");
        assert!(cells.is_empty());
        assert_eq!(calls.get(), 0);
        // Replaceable set boundary: soft cover passes,
        // earlier-body solids/plants do not — in
        // particular leaves/flowers/mushrooms/saplings
        // (tree-replaceable, not replaceable) guard.
        for name in [
            "air", "water", "flowing_water", "snow_layer",
            "short_grass", "fern", "vine", "moss_carpet",
            "minecraft:snow_layer",
        ] {
            assert!(forest_rock_replaceable_earlier(name),
                    "{name}");
        }
        for name in [
            "spruce_log", "spruce_leaves", "podzol",
            "dirt", "grass_block", "dandelion",
            "brown_mushroom", "spruce_sapling",
            "sugar_cane", "mossy_cobblestone", "stone",
            "minecraft:spruce_log", "",
        ] {
            assert!(!forest_rock_replaceable_earlier(name),
                    "{name}");
        }
    }

    #[test]
    fn earlier_guard_spelling_and_bedrock_alias_edges() {
        // Regression: only the exact short name or one
        // exact `minecraft:` prefix is replaceable.
        // Near-miss spellings must stay guarded, so a
        // future normalisation cannot silently widen
        // what the mossy stamp overwrites; Bedrock
        // aliases worldgen actually stamps (`grass`,
        // `deadbush`, `tallgrass`, `light_block`) must
        // stay replaceable. Bedrock `snow` is the full
        // snow block (Java `snow_block`), not the
        // replaceable layer, so it stays guarded below;
        // only `snow_layer` is replaceable cover.
        for name in [
            "minecraft:air", "cave_air", "void_air",
            "grass", "tall_grass", "large_fern",
            "tallgrass", "light_block",
            "dead_bush", "deadbush", "bush",
            "short_dry_grass", "tall_dry_grass",
            "glow_lichen", "hanging_roots",
            "pale_hanging_moss", "pale_moss_carpet",
            "pink_petals", "leaf_litter", "seagrass",
            "tall_seagrass", "fire", "soul_fire",
            "light", "structure_void", "bubble_column",
            "nether_sprouts", "crimson_roots",
            "warped_roots", "mangrove_propagule",
            "minecraft:deadbush",
        ] {
            assert!(forest_rock_replaceable_earlier(name),
                    "{name}");
        }
        for name in [
            "snow", "minecraft:snow", "snow_block",
            "Minecraft:snow_layer",
            "minecraft:Minecraft:snow_layer",
            "minecraft:minecraft:snow_layer",
            " snow_layer", "snow_layer ",
            "minecraft:", "minecraft", "snow-layer",
            "SNOW_LAYER", "minecraft:snow_layer ",
        ] {
            assert!(!forest_rock_replaceable_earlier(name),
                    "{name}");
        }
        // Empty/unknown spellings are stamped cells,
        // not absent ones: only `None` (no earlier
        // overlay) or a known replaceable name lets
        // Horizon's `can_replace` stamp over the cell.
        for name in ["deadbush", "minecraft:grass"] {
            assert!(forest_rock_replaceable_earlier(name),
                    "{name}");
        }
        for name in ["Minecraft:snow_layer",
                     "minecraft:minecraft:air", ""] {
            assert!(!forest_rock_replaceable_earlier(name),
                    "{name}");
        }
    }

    #[test]
    fn origin_edge_margin_boundary_is_exact() {
        // Regression: the 4096-cell i32-edge margin in
        // `block_blob_cells_on_earlier` is inclusive — an origin
        // exactly at `i32::MIN + 4096` / `i32::MAX - 4096`
        // still stamps (the exact translated boulder,
        // same stream), and one cell past either bound
        // stamps nothing, draws no RNG and never calls
        // `can_place_on`. Only far-out chunk coords were
        // pinned before, so an off-by-one widening or
        // narrowing of the margin would have passed.
        // (The y low side is governed by Horizon's
        // `MIN_Y + 3` floor, pinned separately; the y
        // high bound is asserted below through the
        // ceiling clamp, not as a translation.)
        use std::cell::Cell;
        let lo = i32::MIN + 4096;
        let hi = i32::MAX - 4096;
        let base = block_blob_cells(
            (10, 64, 10), &mut LegacyRandom::new(5));
        assert!(!base.is_empty());
        for origin in [
            (lo, 64, 10), (hi, 64, 10),
            (10, 64, lo), (10, 64, hi),
        ] {
            let calls = Cell::new(0);
            let mut rng = LegacyRandom::new(5);
            let cells = cells_on(origin, &mut rng,
                &|_, _, _| {
                    calls.set(calls.get() + 1);
                    true
                });
            let expect: Vec<_> = base.iter().map(|c| (
                c.0 + (origin.0 - 10),
                c.1 + (origin.1 - 64),
                c.2 + (origin.2 - 10),
            )).collect();
            assert_eq!(cells, expect, "origin {origin:?}");
            assert!(calls.get() > 0, "origin {origin:?}");
            let mut expect_rng = LegacyRandom::new(5);
            let _ = block_blob_cells(
                (10, 64, 10), &mut expect_rng);
            assert_eq!(rng.next_long(),
                       expect_rng.next_long(),
                       "origin {origin:?}");
        }
        // The y high bound itself: `hi` passes the
        // inclusive margin, then the `MAX_Y + 1`
        // ceiling clamp (applied after the margin)
        // descends to real support — the exact boulder
        // and stream of the resolved origin, predicate
        // queried only at or below `MAX_Y`. A strict
        // (`< hi`) y margin would refuse this stamp
        // while every x/z pin above still passed, and
        // clamping before the margin would instead let
        // `hi + 1` stamp in the refusal loop below.
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(5);
        let cells = cells_on((10, hi, 10), &mut rng,
            &|x, y, z| {
                queried.borrow_mut().push((x, y, z));
                x == 10 && z == 10 && y == 63
            });
        assert_eq!(
            *queried.borrow(),
            (63..=MAX_Y).rev()
                .map(|y| (10, y, 10))
                .collect::<Vec<_>>());
        let mut expect_rng = LegacyRandom::new(5);
        assert_eq!(cells, cells_on(
            (10, 64, 10), &mut expect_rng,
            &|_, y, _| y == 63));
        assert!(!cells.is_empty());
        assert_eq!(rng.next_long(),
                   expect_rng.next_long());
        for origin in [
            (lo - 1, 64, 10), (hi + 1, 64, 10),
            (10, lo - 1, 10), (10, hi + 1, 10),
            (10, 64, lo - 1), (10, 64, hi + 1),
        ] {
            let calls = Cell::new(0);
            let mut rng = LegacyRandom::new(5);
            assert!(cells_on(origin, &mut rng,
                &|_, _, _| {
                    calls.set(calls.get() + 1);
                    true
                }).is_empty(), "origin {origin:?}");
            assert_eq!(calls.get(), 0, "origin {origin:?}");
            let mut expect_rng = LegacyRandom::new(5);
            assert_eq!(rng.next_long(),
                       expect_rng.next_long(),
                       "origin {origin:?}");
        }
    }

    #[test]
    fn chunk_attempt_rejects_support_above_surface() {
        // Regression through the production composition,
        // not just `cells_at`: a ground snapshot above
        // the column surface (or above `MAX_Y`, even
        // when an absurd height would otherwise admit
        // it) stamps nothing, consults no earlier
        // overlay cell, and spends only the attempt
        // draw. The ground scan itself still runs once:
        // the rejection is `forest_rock_cells_at_earlier`'s,
        // after the biome pass, not a closure gate.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        for (height, ground) in [
            (71, 72),
            (MAX_Y, MAX_Y + 1),
            (i32::MAX, MAX_Y + 1),
            (i32::MIN, 63),
        ] {
            let columns = Cell::new(0);
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| {
                    columns.set(columns.get() + 1);
                    (height, BIOME_OLD_GROWTH_SPRUCE)
                },
                |_, _, h| {
                    grounds.set(grounds.get() + 1);
                    assert_eq!(h, height);
                    Some(ground)
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    Some("spruce_log")
                })
                .expect("forest rock attempt succeeds");
            assert!(cells.is_empty(),
                    "height {height} ground {ground}");
            assert_eq!(
                (columns.get(), grounds.get(),
                 earliers.get()),
                (1, 1, 0),
                "height {height} ground {ground}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "height {height} ground {ground}");
        }
        // Positive control at the exact boundary the
        // cases above straddle: support at `MAX_Y`
        // under a `MAX_Y` surface stamps through the
        // same composition, and the earlier guard is
        // consulted once per stamped cell.
        let earliers = Cell::new(0);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut LegacyRandom::new(pass_seed),
            |_, _| (MAX_Y, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(MAX_Y),
            |_, _, _| {
                earliers.set(earliers.get() + 1);
                None
            })
            .expect("forest rock attempt succeeds");
        assert!(!cells.is_empty());
        assert!(earliers.get() >= cells.len());
        assert!(cells.iter().all(|c|
            (MAX_Y - 2..=MAX_Y + 2).contains(&c.1)),
            "{cells:?}");
    }

    #[test]
    fn chunk_attempt_absurd_column_height_composition() {
        // Regression at the production composition
        // level (the absurd-height pins above cover
        // `cells_at`/`ground_y` alone): a column
        // height of `i32::MAX` must reach the ground
        // snapshot unclamped — clamping is internal
        // to `forest_rock_cells_at_earlier`/`ground_y`, and a
        // composition that pre-clamped would change
        // what the caller's snapshot scans — yet the
        // stamped cells and stream are identical to
        // the same attempt at a normal height over
        // the same support. Symmetrically, a height
        // below the reported support (`i32::MIN`, or
        // just under the build floor) stamps
        // nothing: column and ground still run once,
        // `earlier` never runs, and only the attempt
        // draw is spent (no overflow, no wrap into a
        // stampable origin).
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        // Absurd-high height: raw height forwarded,
        // output identical to height 71.
        let seen_height = Cell::new(0);
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (i32::MAX, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| {
                seen_height.set(h);
                Some(63)
            },
            |x, y, z| {
                queried.borrow_mut().push((x, y, z));
                None
            })
            .expect("forest rock attempt succeeds");
        assert_eq!(seen_height.get(), i32::MAX);
        assert!(!cells.is_empty());
        assert!(cells.iter().all(|c| queried.borrow().contains(c)));
        let mut expect = LegacyRandom::new(pass_seed);
        let (lx, lz) = forest_rock_attempt(&mut expect)
            .expect("pass seed passes");
        assert_eq!(cells, cells_at(
            -32 + lx, 71, 48 + lz, Some(63), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        // Absurd-low heights: support above the
        // reported surface stamps nothing.
        for height in [i32::MIN, MIN_Y - 1] {
            let grounds = Cell::new(0);
            let earliers = Cell::new(0);
            let mut rng = LegacyRandom::new(pass_seed);
            let cells = forest_rock_chunk_attempt(
                -2, 3, &mut rng,
                |_, _| (height, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, h| {
                    grounds.set(grounds.get() + 1);
                    assert_eq!(h, height);
                    Some(63)
                },
                |_, _, _| {
                    earliers.set(earliers.get() + 1);
                    None
                })
                .expect("forest rock attempt succeeds");
            assert!(cells.is_empty(), "height {height}");
            assert_eq!(
                (grounds.get(), earliers.get()), (1, 0),
                "height {height}");
            let mut expect = LegacyRandom::new(pass_seed);
            assert!(forest_rock_attempt(&mut expect)
                .is_some());
            assert_eq!(rng.next_long(), expect.next_long(),
                       "height {height}");
        }
    }

    #[test]
    fn chunk_attempt_far_chunks_translate_exactly() {
        // Regression at the production composition
        // level: blob geometry is translation-invariant
        // (pinned above), but every composition pin
        // runs on chunk (-2, 3), so a chunk-origin
        // sign/scale slip (masking to chunk-local
        // coords, swapping cx/cz at large magnitudes,
        // or querying the earlier overlay in local
        // coords) would stamp/query the wrong absolute
        // cells in far or negative chunks undetected.
        // Same seed/height/support in far chunks must
        // give the base stamp list translated by the
        // exact chunk delta, query `earlier` with
        // those absolute cells in stamp order, and
        // spend the identical stream.
        let mut stamped = 0;
        for seed in (0..60i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let mut base_rng = LegacyRandom::new(seed);
            let base = chunk_attempt(
                -2, 3, &mut base_rng,
                |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                |_, _, _| Some(63));
            let base_stream = base_rng.next_long();
            if !base.is_empty() {
                stamped += 1;
            }
            for (cx, cz) in
                [(100_000, -100_000), (-100_000, 99_999)]
            {
                let queried = RefCell::new(Vec::new());
                let mut rng = LegacyRandom::new(seed);
                let cells = forest_rock_chunk_attempt(
                    cx, cz, &mut rng,
                    |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                    |_, _, _| Some(63),
                    |x, y, z| {
                        queried.borrow_mut().push((x, y, z));
                        None
                    })
                    .expect("forest rock attempt succeeds");
                let expect: Vec<_> = base.iter().map(|c| (
                    c.0 + (cx + 2) * 16,
                    c.1,
                    c.2 + (cz - 3) * 16,
                )).collect();
                assert_eq!(cells, expect,
                    "seed {seed} chunk ({cx}, {cz})");
                assert!(cells.iter().all(|c| queried.borrow().contains(c)),
                    "seed {seed} chunk ({cx}, {cz})");
                assert_eq!(rng.next_long(), base_stream,
                    "seed {seed} chunk ({cx}, {cz})");
            }
        }
        assert!(stamped > 0);
    }

    #[test]
    fn chunk_attempt_build_floor_boundary_composition() {
        // The floor pins above cover `cells_at` under a
        // tall column and `ground_y` alone; the
        // production composition at a floor-level
        // column (height == support) was unpinned, so
        // an off-by-one in the composed floor check
        // could stamp a boulder centred at/below
        // Horizon's `MIN_Y + 3` origin floor, or refuse
        // the lowest stampable column. Exactly at
        // `MIN_Y + 3` it stamps (earlier guard queried
        // once per cell, attempt + cell stream spent);
        // one cell lower it stamps nothing, never
        // consults `earlier`, and spends only the
        // attempt draw.
        use std::cell::Cell;
        let pass_seed = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find(|&seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed)).is_some()
            }).expect("a passing seed exists");
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (MIN_Y + 3, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| {
                assert_eq!(h, MIN_Y + 3);
                Some(MIN_Y + 3)
            },
            |x, y, z| {
                queried.borrow_mut().push((x, y, z));
                None
            })
            .expect("forest rock attempt succeeds");
        assert!(!cells.is_empty());
        assert!(cells.iter().all(|c| queried.borrow().contains(c)));
        assert!(cells.iter().all(|c|
            (MIN_Y + 1..=MIN_Y + 5).contains(&c.1)),
            "{cells:?}");
        let mut expect = LegacyRandom::new(pass_seed);
        let (lx, lz) = forest_rock_attempt(&mut expect)
            .expect("pass seed passes");
        assert_eq!(cells, cells_at(
            -32 + lx, MIN_Y + 3, 48 + lz,
            Some(MIN_Y + 3), &mut expect));
        assert_eq!(rng.next_long(), expect.next_long());
        let grounds = Cell::new(0);
        let earliers = Cell::new(0);
        let mut rng = LegacyRandom::new(pass_seed);
        let cells = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (MIN_Y + 2, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, h| {
                grounds.set(grounds.get() + 1);
                assert_eq!(h, MIN_Y + 2);
                Some(MIN_Y + 2)
            },
            |_, _, _| {
                earliers.set(earliers.get() + 1);
                None
            })
            .expect("forest rock attempt succeeds");
        assert!(cells.is_empty());
        assert_eq!((grounds.get(), earliers.get()), (1, 0));
        let mut expect = LegacyRandom::new(pass_seed);
        assert!(forest_rock_attempt(&mut expect).is_some());
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn earlier_empty_or_unknown_names_guard_cells() {
        // Edge at the production composition: a caller
        // snapshot that reports an empty name, a bare
        // namespace, or a block this module does not
        // know must not be read as air/replaceable —
        // only `None` (no earlier overlay) or a known
        // replaceable cover lets the mossy stamp land.
        // The predicate alone pins `""`, but nothing
        // pinned that the composed guard drops such
        // cells instead of overwriting an unrecognised
        // earlier stamp, in first-write order, without
        // spending extra RNG.
        let (pass_seed, baseline) = (0..200i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find_map(|seed| {
                let cells = chunk_attempt(
                    -2, 3, &mut LegacyRandom::new(seed),
                    |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
                    |_, _, _| Some(63));
                (cells.len() >= 4).then_some((seed, cells))
            }).expect("a four-cell passing seed exists");
        let earlier_names: [Option<&'static str>; 3] = [
            Some(""),
            Some("minecraft:"),
            Some("unknown_block_xyz"),
        ];
        let queried = RefCell::new(Vec::new());
        let mut rng = LegacyRandom::new(pass_seed);
        let guarded = forest_rock_chunk_attempt(
            -2, 3, &mut rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63),
            |x, y, z| {
                queried.borrow_mut().push((x, y, z));
                baseline.iter()
                    .position(|c| *c == (x, y, z))
                    .and_then(|i| {
                        earlier_names.get(i).copied()
                    })
                    .flatten()
            })
            .expect("forest rock attempt succeeds");
        // Exactly the three unrecognised-name cells
        // dropped; the `None` remainder stamps in
        // first-write order.
        assert_eq!(guarded, baseline[3..]);
        assert!(!guarded.is_empty());
        assert!(baseline.iter().all(|c| queried.borrow().contains(c)));
        let mut expect_rng = LegacyRandom::new(pass_seed);
        let _ = chunk_attempt(
            -2, 3, &mut expect_rng,
            |_, _| (71, BIOME_OLD_GROWTH_SPRUCE),
            |_, _, _| Some(63));
        assert_eq!(rng.next_long(), expect_rng.next_long());
    }

    #[test]
    fn biome_gate_rejection_is_height_independent() {
        // Gate-order pin: the biome gate decides on
        // the landed column alone, before ground or
        // earlier-overlay consultation, at every
        // column height. Existing pins reject near
        // misses (and unproven 161) only at a dry
        // height of 71, so a height- or sea-level-
        // conditioned widening of the gate -- or a
        // ground scan moved ahead of it for submerged
        // / absurd columns -- would pass them. Cross
        // rejected ids beside each allowed id (plus
        // 161 and the i32 extremes) with heights from
        // below the build floor to above the ceiling:
        // each rarity pass reads the drawn column
        // exactly once, consults neither closure,
        // stamps nothing and spends only the attempt
        // draw.
        let (pass_seed, lx, lz) = (0..100i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
            .find_map(|seed| {
                forest_rock_attempt(
                    &mut LegacyRandom::new(seed))
                    .map(|(lx, lz)| (seed, lx, lz))
            }).expect("a passing seed exists");
        for biome in [31, 34, 159, 161,
                      i32::MIN, i32::MAX] {
            assert!(!forest_rock_biome(biome), "{biome}");
            for height in [i32::MIN, MIN_Y, 50, 62,
                           71, MAX_Y, i32::MAX] {
                let columns = RefCell::new(Vec::new());
                let mut rng =
                    LegacyRandom::new(pass_seed);
                let cells = forest_rock_chunk_attempt(
                    -2, 3, &mut rng,
                    |x, z| {
                        columns.borrow_mut().push((x, z));
                        (height, biome)
                    },
                    |_, _, _| panic!(
                        "ground consulted on biome miss"),
                    |_, _, _| panic!(
                        "earlier consulted on biome miss"))
                    .expect("biome miss succeeds empty");
                assert!(cells.is_empty(),
                        "{biome} {height}");
                assert_eq!(*columns.borrow(),
                           vec![(lx, lz)],
                           "{biome} {height}");
                let mut expect =
                    LegacyRandom::new(pass_seed);
                assert_eq!(
                    forest_rock_attempt(&mut expect),
                    Some((lx, lz)));
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "{biome} {height}");
            }
        }
    }

    #[test]
    fn chunk_attempt_miss_kinds_do_not_desync_shared_stream() {
        // Shared-stream miss pin: the rarity, biome and
        // descent-miss pins above each run one attempt
        // per fresh RNG, so a miss path that spent (or
        // refunded) a draw could agree attempt by
        // attempt yet desync the NEXT attempt sharing
        // the stream. Run twelve consecutive chunk
        // attempts on one RNG, cycling the landed
        // column's outcome by attempt index (biome
        // miss / ground miss / supported), with the
        // ground-miss slot rotating its subkind --
        // no support, support above the surface, and
        // support below the build floor -- since
        // each rejects at a different guard yet must
        // spend identically (attempt draw only, no
        // `earlier`, no cell RNG),
        // replayed manually in lockstep: rarity float
        // first, lx/lz only on a pass, column before
        // ground, `earlier` only once support is
        // found, and no cell RNG on any miss -- so
        // each attempt's rarity outcome lands exactly
        // where the previous miss left the stream.
        use std::cell::Cell;
        let mut rarity_misses = 0usize;
        let mut biome_misses = 0usize;
        let mut ground_misses = 0usize;
        let mut no_support_misses = 0usize;
        let mut above_surface_misses = 0usize;
        let mut below_floor_misses = 0usize;
        let mut supported = 0usize;
        for seed in (0..60i64)
            .map(|s| s.wrapping_mul(2_654_435_761))
        {
            let mut rng = LegacyRandom::new(seed);
            let mut replay = LegacyRandom::new(seed);
            for attempt in 0..12usize {
                let mode = attempt % 3;
                // Ground-miss subkind rotates per
                // cycle without moving any attempt:
                // stream alignment and the supported
                // slots are exactly as before.
                let ground_kind = (attempt / 3) % 3;
                let mode_cell = Cell::new(mode);
                let ground_kind_cell =
                    Cell::new(ground_kind);
                let seq = RefCell::new(Vec::new());
                let cells = forest_rock_chunk_attempt(
                    2, -3, &mut rng,
                    |lx, lz| {
                        seq.borrow_mut().push(
                            ("column", lx, lz, 72 + lx));
                        (72 + lx,
                         if mode_cell.get() == 0 {
                             31
                         } else {
                             BIOME_OLD_GROWTH_SPRUCE
                         })
                    },
                    |lx, lz, h| {
                        seq.borrow_mut().push(
                            ("ground", lx, lz, h));
                        match mode_cell.get() {
                            1 => match
                                ground_kind_cell.get()
                            {
                                0 => None,
                                1 => Some(h + 1),
                                _ => Some(MIN_Y + 2),
                            },
                            _ => Some(55 + lz),
                        }
                    },
                    |x, y, z| {
                        seq.borrow_mut().push(
                            ("earlier", x, y, z));
                        None
                    })
                    .expect("forest rock attempt succeeds");
                let seq = seq.into_inner();
                if replay.next_float() >= 1.0 / 3.0 {
                    rarity_misses += 1;
                    assert!(cells.is_empty(),
                            "seed {seed} attempt {attempt}");
                    assert!(seq.is_empty(),
                            "seed {seed} attempt {attempt}: \
                             {seq:?}");
                    continue;
                }
                let lx = replay.next_int_bound_panic(16);
                let lz = replay.next_int_bound_panic(16);
                let head = vec![
                    ("column", lx, lz, 72 + lx),
                    ("ground", lx, lz, 72 + lx)];
                match mode {
                    0 => {
                        biome_misses += 1;
                        assert!(cells.is_empty(),
                                "seed {seed} \
                                 attempt {attempt}");
                        assert_eq!(seq.as_slice(),
                                   &head[..1],
                                   "seed {seed} \
                                    attempt {attempt}");
                    }
                    1 => {
                        ground_misses += 1;
                        match ground_kind {
                            0 => no_support_misses += 1,
                            1 => above_surface_misses
                                += 1,
                            _ => below_floor_misses
                                += 1,
                        }
                        assert!(cells.is_empty(),
                                "seed {seed} \
                                 attempt {attempt}");
                        assert_eq!(seq, head,
                                   "seed {seed} \
                                    attempt {attempt}");
                    }
                    _ => {
                        supported += 1;
                        assert_eq!(&seq[..2],
                                   head.as_slice(),
                                   "seed {seed} \
                                    attempt {attempt}");
                        assert!(seq[2..].iter()
                                    .all(|e| e.0
                                         == "earlier"),
                                "seed {seed} \
                                 attempt {attempt}: \
                                 {seq:?}");
                        let want = cells_at(
                            32 + lx, 72 + lx, -48 + lz,
                            Some(55 + lz), &mut replay);
                        assert!(!want.is_empty(),
                                "seed {seed} \
                                 attempt {attempt}");
                        assert_eq!(cells, want,
                                   "seed {seed} \
                                    attempt {attempt}");
                    }
                }
            }
            assert_eq!(rng.next_long(),
                       replay.next_long(), "seed {seed}");
        }
        assert!(rarity_misses > 0 && biome_misses > 0
                && ground_misses > 0 && supported > 0
                && no_support_misses > 0
                && above_surface_misses > 0
                && below_floor_misses > 0,
                "{rarity_misses} {biome_misses} \
                 {ground_misses} ({no_support_misses} \
                 {above_surface_misses} \
                 {below_floor_misses}) {supported}");
    }
}

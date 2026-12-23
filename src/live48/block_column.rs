//! LIVE (production-called) 2026-12-16: Horizon `minecraft:block_column`
//! (`crates/horizon-world/src/worldgen/block_column.rs`,
//! 293 lines, LGPL-3.0-or-later, same licence as this tree;
//! this note is the attribution), reached — not rewritten —
//! through `feature_graph::FeatureDefinition` arm
//! `"minecraft:block_column"` (feature_graph.rs:532) via
//! `crate::features::horizon_configured_feature_cells{,_in}`,
//! which own the synthetic Java palette registry, the
//! `FeatureBlockBindings::with_state_providers` bindings
//! decode requires, and the name-reading `FeatureWorld` /
//! `PlacementContext` adapter. This file only builds the
//! configured-feature JSON from typed layers and validates
//! inputs before any RNG draw; it reimplements no column
//! walk. Mount: `src/lib.rs:227` `pub mod live48;`,
//! `src/live48/mod.rs:44` `pub mod block_column;`.
//!
//! Production callers (grep-verified 2026-12-16, output
//! stamped into chunk overlays, local loops deleted):
//! * `src/worldgen.rs:9841/9846` badlands/cactus presets
//!   + `remap_preset_cells` -> `stamp_feature_outcome`
//!   (worldgen.rs:3697) into the decoration overlay.
//! * `src/worldgen.rs:10224` `kelp_cells` + remap -> stamp.
//! * `src/worldgen.rs:10382` `sugar_cane_cells` + remap
//!   (stamps Bedrock `minecraft:reeds`) -> stamp.
//! * `src/dimensions.rs:3324` `horizon_block_column_cells_in`
//!   inside `stamp_nether_column`, called for weeping vines
//!   (dimensions.rs:4025, Down), twisting vines (:4035) and
//!   basalt pillars (:4059); cells stamped via `dim_put`
//!   in write order. Basalt-column attempts are NOT this
//!   file: they run Horizon's `stepped_column_cluster`
//!   via `live48::projected` (dimensions.rs:4182).
//! * `src/live48/vines.rs:827` `cave_vine_output` runs
//!   [`CAVE_VINE_LAYERS`] through the provider entry
//!   below (call at vines.rs:865); its production
//!   caller is `src/worldgen.rs:4762`, stamped via
//!   `stamp_cave_vine_placements` into chunk overlays.
//! Dripstone cluster/large production is wired via
//! `live48::dripstone` from
//! `worldgen::place_dripstone_attempts`, which stamps
//! cells into chunk overlays with its own cave-air
//! reader. The single-stack shape additionally routes
//! through this file's provider entry as
//! `dripstone_stack_cells` (below, integrator contract
//! there); until a caller stamps its outcome it is a
//! wired entry, not a live production caller.
//! [`CAVE_VINE_LAYERS`] is
//! production-called via vines/worldgen above, not
//! test-only.
//!
//! Dead-API status (2026-12-16, second pass): the dead
//! `horizon_block_column_provider_cells` (overworld-
//! bounds twin of the live `_in` entry, in-file tests
//! only, no production caller) is deleted; its five
//! test call sites now call
//! `horizon_block_column_provider_cells_in` directly
//! with the old defaults (`&block, None, -64,
//! -64 + 383, 63, 0` = MIN_Y, MIN_Y + 383, SEA_LEVEL,
//! seed 0). Items proven internal-only by grep (no
//! reference outside this file: the `MAX_*` caps,
//! preset height consts, JSON builders,
//! `horizon_block_column_cells`, `bedrock_short_name`,
//! and the `as_str`/`step`/`bounds`/`with_properties`
//! helpers) are private. `HeightProvider` /
//! `StateChoice` / `StateProvider` /
//! `ProviderColumnLayer` are named nowhere outside
//! this file — they only appear in the live provider
//! signature and the [`CAVE_VINE_LAYERS`] type — so
//! they, that entry, and [`CAVE_VINE_LAYERS`] are
//! `pub(crate)` (sole caller `live48::vines`, same
//! crate), not `pub`; their constructors and every
//! struct field in this file (`ColumnLayer`,
//! `StateChoice`, `ProviderColumnLayer` — no outside
//! reader/writer; dimensions builds layers only via
//! `ColumnLayer::new`) are private, so no new layers
//! can be built outside this file. Third pass
//! (2026-12-16): every remaining `pub` item
//! (`ColumnDirection`, `ColumnLayer` + `new`,
//! `AllowedPlacement`, `horizon_block_column_cells_in`,
//! `remap_preset_cells`, `kelp_cells`, `cactus_cells`,
//! `badlands_cactus_cells`, `sugar_cane_cells`) is
//! named only by same-crate production callers
//! (worldgen/dimensions/vines; no bin/tests/examples/
//! other-crate reference), so all are `pub(crate)`, not
//! `pub`. All six `ColumnDirection` variants are
//! production variants matching Horizon's decode table
//! exactly (`down/up/north/south/west/east`), even
//! though current production callers pass Down/Up only;
//! gating the horizontal variants to tests made the
//! wrapper narrower than Horizon `block_column`.
//! `AllowedPlacement::Replaceable` remains test-only,
//! as are the helpers `ColumnDirection::step`,
//! `ColumnLayer::with_properties` and `StateChoice::new`.
//!
//! Vendored semantics callers must know (read from
//! `BlockColumnFeature::place`, not assumed):
//! * Heights are sampled for every layer first; total 0
//!   returns `placed == false`, writes nothing. But a
//!   blocker at `origin + 1` truncates to 0 AFTER that
//!   check and vendored `place` still returns `Ok(true)`.
//!   The wrapper absorbs that quirk on every entry (raw
//!   and preset alike): `placed = !cells.is_empty()`
//!   always, so a zero-cell outcome is never `placed`.
//!   Cells also carry only the properties the layers
//!   set (palette defaults stripped) and a drawn
//!   `randomized_int` value even when the features
//!   bindings leave the integer property unbound —
//!   see `finish_column_outcome`.
//! * Obstruction scan tests `origin+1 ..= origin+total`
//!   (one cell ABOVE the tip: headroom rule — a blocker at
//!   tip+1 cuts the tip; pinned by test). Origin itself is
//!   never tested, but a blocker at `origin + k` truncates
//!   to `k - 1` cells, so `k = 1` writes nothing, origin
//!   included. Kelp therefore allows water OR air (air =
//!   surface clearance; water-only truncated shallow kelp
//!   to zero) and its `y < sea_level` clip is load-bearing:
//!   it removes above-surface writes. Do not remove it.
//! * Writes run from `origin` by direction step, layer by
//!   layer; returned cells are in write order, later wins.
//!   `prioritize_tip` shrinks FIRST layers so the tip
//!   survives; `false` shrinks LAST layers.
//! * Decode rejects negative height bounds; vendored work
//!   budget is 1,048,576 steps. Wrapper caps
//!   ([`MAX_LAYERS`]/[`MAX_TOTAL_HEIGHT`]) error far below
//!   that instead of stamping a runaway column.
//!
//! Bedrock boundary: layer/allowed names are Java names,
//! short or `minecraft:`-prefixed (normalized in JSON;
//! other namespaces rejected before any RNG draw), that
//! must exist in the `features` vegetation palette; a name
//! outside it fails Horizon decode as `Err`, never silently
//! substituted. Existing blocks are read through the
//! caller's `block` closure (short or `minecraft:`-prefixed,
//! `None` = air; unknown names read as stone, i.e. obstruct
//! a matching-air column). Snapshot closures at call sites
//! must cover scan cells `origin+1 ..= origin+total_max`
//! (radius 0 suffices — only the scan line is read); a
//! missing key reads as air. Biome/soil/adjacency/
//! probability gates stay with callers. Preset outcomes
//! must go through `remap_preset_cells` before
//! `stamp_feature_outcome` (renames `sugar_cane`->`reeds`
//! and kelp body `kelp_plant`->`kelp`, translates the
//! kelp head's Java `age` to Bedrock `kelp_age`, clears
//! other Java properties); never run
//! generic outcomes (e.g. dripstone) through the remap.
//! Provider-typed layers ([`ProviderColumnLayer`]) cover
//! the vendored layer shapes the tuple presets cannot:
//! weighted-list / biased / trapezoid heights and
//! weighted / `randomized_int` state providers (the
//! cave-vine column shape, production preset
//! [`CAVE_VINE_LAYERS`] below, live via
//! `live48::vines::cave_vine_output`, and the kelp
//! body/head shape in `KELP_LAYERS` — see production
//! callers above). Vendored
//! `rule_based` / noise / `rotated` / `copy_properties` /
//! `random_block` providers are NOT wrapped: no in-repo
//! column caller uses them, and inventing typed shapes
//! for them would be dead API.
//! On `Err` callers stamp nothing and never fall back to a
//! local column walk. No vanilla block-column JSON exists
//! in-repo (`grep -rln block_column datapacks/ data/` is
//! empty). Preset-height provenance is split, not uniform:
//! cactus / sugar cane mirror the deleted local
//! `src/worldgen.rs` loops they replace — local-loop
//! numbers, NOT transcribed vanilla heights. Kelp is
//! the exception, transcribed vanilla block-column
//! layers: body uniform 0..=10 under one tip, total
//! height uniform 1..=11, provider separated from
//! every cap, while the sea-level clip and
//! obstruction truncation only shorten a sampled
//! column and the caller snapshot extent only bounds
//! scan reads -- no cap sizes the draw (preset
//! section below). Cactus is the
//! one deliberate deviation from those loops: desert
//! and badlands share one uniform 1..=3 height (same
//! BDS `cactus_feature`), not the badlands loop's
//! fixed 2. [`CAVE_VINE_LAYERS`] is the exception:
//! it is not a local-loop mirror — its weighted height
//! (BDS `cave_vine_feature.json` growing-plant total
//! [1..13 w2, 1..2 w3, 1..7 w10] minus the head cell),
//! berries 4:1, and uniform `age` `Uniform(17, 26)`
//! (the BDS 17..=26 draw; see preset doc) are
//! transcribed in `src/live48/vines.rs` and adapted to
//! the body/head layer split here. Tests below pin
//! output cells (positions, names,
//! truncation, remap) through the real wrapper; this lane
//! runs no cargo, the integrator/supervisor runs them.

use crate::features::{
    horizon_configured_feature_cells,
    horizon_configured_feature_cells_in, HorizonFeatureOutcome,
    LegacyRandom, LegacyRandomExt,
};

#[cfg(test)]
use horizon_core::random::RandomSource;

/// Wrapper caps, far below Horizon's internal budgets
/// (8192 predicate nodes, 1,048,576 place steps): a column
/// taller than any vanilla feature is a caller bug.
const MAX_LAYERS: usize = 64;
const MAX_LAYER_HEIGHT: i32 = 512;
const MAX_TOTAL_HEIGHT: i32 = 4096;
/// Input-size caps so a caller bug cannot make the
/// wrapper build unbounded JSON (or run the O(n^2)
/// duplicate/dedupe scans) before Horizon's own decode
/// budgets apply. All far above any vanilla column:
/// block properties per state stay in single digits,
/// `matching_blocks` lists here name 1-2 blocks, and
/// vanilla short names/property values are < 64 bytes.
const MAX_PROPERTIES_PER_LAYER: usize = 32;
const MAX_ALLOWED_BLOCKS: usize = 256;
const MAX_NAME_LEN: usize = 128;
/// Weighted-list entry cap and provider nesting cap
/// (vendored budgets allow 8192 entries / depth 128;
/// vanilla columns use <= 3 entries, depth <= 2).
const MAX_WEIGHTED_ENTRIES: usize = 256;
const MAX_PROVIDER_DEPTH: usize = 8;

/// Column direction; the JSON names are Horizon's decode
/// table (`down/up/north/south/west/east`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ColumnDirection {
    Down,
    Up,
    // Horizontal directions: part of Horizon's decode
    // table, so production variants even though no
    // current caller passes them. Their dead-code
    // allows are NOT stale (verified 2026-12-16):
    // production construction outside this file is
    // Down/Up only (vines/dimensions), horizontal
    // construction is test-only in this file, and
    // this enum/module are pub(crate), so removing
    // an allow would only reintroduce the dead-code
    // warning for a variant Horizon decode requires.
    // Remove an allow only in the same change that
    // adds a production caller passing that variant;
    // pinned by
    // `dead_code_allows_are_exactly_the_horizontal_variants`.
    #[allow(dead_code)]
    North,
    #[allow(dead_code)]
    South,
    #[allow(dead_code)]
    West,
    #[allow(dead_code)]
    East,
}

#[cfg(all(test, feature = "g1-tests"))]
mod production_direction_tests {
    use super::*;

    #[test]
    fn live_caller_directions_match_horizon_decode_and_step() {
        // Production callers pass only Down (weeping/cave
        // vines) and Up (twisting vines, basalt, plants);
        // Horizon's decode table keys on these exact JSON
        // names, and its Direction normals are -y / +y.
        assert_eq!(ColumnDirection::Down.as_str(), "down");
        assert_eq!(ColumnDirection::Down.step(), [0, -1, 0]);
        assert_eq!(ColumnDirection::Up.as_str(), "up");
        assert_eq!(ColumnDirection::Up.step(), [0, 1, 0]);
        // Horizontal variants are production variants
        // (not cfg(test)-gated), pinned per direction:
        // decode name, the exact `direction` field the
        // JSON builder emits for Horizon decode, and
        // the Direction normal step must all agree, so
        // a swapped name/step pair on any one axis
        // fails here even if the others stay correct.
        // North: name "north", normal -z.
        assert_eq!(ColumnDirection::North.as_str(), "north");
        assert_eq!(ColumnDirection::North.step(), [0, 0, -1]);
        let json = block_column_json(
            &[ColumnLayer::new((1, 1), "stone")],
            ColumnDirection::North,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(json.matches("\"direction\":").count(), 1);
        assert!(
            json.contains("\"direction\":\"north\""),
            "{json}"
        );
        // South: name "south", normal +z (north negated).
        assert_eq!(ColumnDirection::South.as_str(), "south");
        assert_eq!(ColumnDirection::South.step(), [0, 0, 1]);
        let json = block_column_json(
            &[ColumnLayer::new((1, 1), "stone")],
            ColumnDirection::South,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(json.matches("\"direction\":").count(), 1);
        assert!(
            json.contains("\"direction\":\"south\""),
            "{json}"
        );
        // West: name "west", normal -x.
        assert_eq!(ColumnDirection::West.as_str(), "west");
        assert_eq!(ColumnDirection::West.step(), [-1, 0, 0]);
        let json = block_column_json(
            &[ColumnLayer::new((1, 1), "stone")],
            ColumnDirection::West,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(json.matches("\"direction\":").count(), 1);
        assert!(
            json.contains("\"direction\":\"west\""),
            "{json}"
        );
        // East: name "east", normal +x (west negated).
        assert_eq!(ColumnDirection::East.as_str(), "east");
        assert_eq!(ColumnDirection::East.step(), [1, 0, 0]);
        let json = block_column_json(
            &[ColumnLayer::new((1, 1), "stone")],
            ColumnDirection::East,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(json.matches("\"direction\":").count(), 1);
        assert!(
            json.contains("\"direction\":\"east\""),
            "{json}"
        );
    }

    #[test]
    fn dead_code_allows_are_exactly_the_horizontal_variants() {
        // Truthful-removal audit (2026-12-16): the only
        // dead-code allows in this file are the four on
        // North/South/West/East above. They are not
        // stale -- no production caller constructs a
        // horizontal variant (Down/Up only), so each
        // allow still suppresses a real warning -- and
        // no other item hides behind one: items whose
        // docs claim a removed allow (kelp_survives,
        // sugar_cane_density_passes_accepted) have
        // production callers and carry no allow. A
        // fifth allow, a dropped horizontal allow
        // without a production caller, or an allow
        // moved onto Down/Up/another item fails here;
        // needles are split so this test's own source
        // does not inflate the count it pins.
        let src = include_str!("block_column.rs");
        let allow = concat!("#[allow(dead", "_code)]");
        assert_eq!(src.matches(allow).count(), 4);
        for variant in ["North", "South", "West", "East"] {
            let pinned = format!("{allow}\n    {variant},");
            assert_eq!(
                src.matches(&pinned).count(),
                1,
                "{variant} allow adjacency"
            );
        }
        for variant in ["Down", "Up"] {
            let pinned = format!("{allow}\n    {variant},");
            assert_eq!(
                src.matches(&pinned).count(),
                0,
                "{variant} is production-constructed"
            );
        }

        // Spelling audit: the exact count above sees
        // only the canonical spelling, so a fifth
        // suppression written with inner spaces, as a
        // later lint in a list, under a conditional
        // attribute, as an inner attribute, or via the
        // blanket unused/warnings lints (both subsume
        // this lint) would slip past it. Whitespace-
        // normalized, every such form still contains
        // one of these needles; needles are split for
        // the same self-count reason as above, and
        // expect-form suppression is pinned too.
        let flat: String = src
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let lint = concat!("dead", "_code");
        assert_eq!(
            flat.matches(&format!("allow({lint}"))
                .count(),
            4,
            "only the horizontal allows, any spelling"
        );
        for needle in [
            format!(",{lint})]"),
            format!(",{lint},"),
            concat!("allow(un", "used)").to_string(),
            concat!("allow(un", "used,").to_string(),
            concat!(",un", "used)]").to_string(),
            concat!(",un", "used,").to_string(),
            concat!("allow(warn", "ings)").to_string(),
            concat!("allow(warn", "ings,").to_string(),
            concat!(",warn", "ings)]").to_string(),
            concat!(",warn", "ings,").to_string(),
            format!("expect({lint}"),
            concat!("expect(un", "used").to_string(),
            concat!("expect(warn", "ings").to_string(),
        ] {
            assert_eq!(
                flat.matches(&needle).count(),
                0,
                "extra suppression {needle}"
            );
        }
        // Enum-shape audit: adjacency alone would pass
        // with a seventh variant inserted between Up
        // and North (or after East) carrying no allow,
        // or with horizontals reordered. The enum body
        // -- up to the first closing brace at column
        // zero after its header -- must declare exactly
        // Down/Up then the four horizontals in
        // decode-table order, holding all four allows.
        let header = "pub(crate) enum ColumnDirection {";
        let start = src.find(header).expect("enum header");
        let rest = &src[start..];
        let end = rest.find("\n}\n").expect("enum close");
        let body = &rest[..end];
        let variants: Vec<&str> = body
            .lines()
            .map(str::trim)
            .filter(|line| {
                line.ends_with(',')
                    && !line.starts_with("//")
                    && line
                        .chars()
                        .next()
                        .is_some_and(|c| {
                            c.is_ascii_uppercase()
                        })
            })
            .collect();
        assert_eq!(
            variants,
            [
                "Down,", "Up,", "North,", "South,",
                "West,", "East,",
            ]
        );
        assert_eq!(body.matches(allow).count(), 4);
    }
}

impl ColumnDirection {
    fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    /// Unit step, matching `Direction::normal()` in
    /// horizon-core (north = -z, south = +z). Test-only:
    /// production writes go through Horizon's place.
    #[cfg(all(test, feature = "g1-tests"))]
    fn step(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }
}

/// The one height-compensation contract shared by the
/// twisting-vine (Up) and weeping-vine (Down) presets,
/// and valid for every direction: Horizon scans
/// `origin + step ..= origin + step * run_height`
/// (one cell past the tip), so to stamp exactly
/// `goal` cells unless a blocker sits within those
/// `goal` cells, run a FIXED height of `goal + 1`
/// and truncate/promote the outcome back to `goal`.
/// A blocker at `origin + step * (goal + 1)` then
/// truncates to exactly `goal`, a blocker at
/// `origin + step * k` (`1 <= k <= goal`) truncates
/// to `k - 1`, and open air writes `goal + 1` cells
/// of which the preset folds/drops the last. Rolling
/// a ranged layer and capping instead is NOT
/// equivalent (it skews the goal distribution; see
/// `twisting_vines_cells` doc). `goal` is a preset
/// goal/total already validated to
/// `1..=MAX_LAYER_HEIGHT`, so `goal + 1` cannot
/// overflow and stays within the layer caps.
fn scan_compensated_height(goal: i32) -> i32 {
    debug_assert!((1..=MAX_LAYER_HEIGHT).contains(&goal));
    goal + 1
}

#[cfg(all(test, feature = "g1-tests"))]
mod scan_compensation_direction_tests {
    use super::*;

    #[test]
    fn compensation_contract_holds_for_every_direction() {
        // Helper values at the live preset edges:
        // twisting goal 1..=8, weeping total (goal + 1
        // caller-side) e.g. 5.
        assert_eq!(scan_compensated_height(1), 2);
        assert_eq!(scan_compensated_height(8), 9);
        assert_eq!(scan_compensated_height(5), 6);
        // Goal 3 => fixed run height 4, every direction:
        // open air writes the extra cell the preset
        // folds away, a blocker one past the tip
        // (k = goal + 1) keeps exactly the goal, a
        // blocker at the tip (k = goal) keeps goal - 1,
        // and a blocker at origin + step keeps nothing
        // (placed == false on the raw entry too).
        let goal = 3;
        let run = scan_compensated_height(goal);
        let origin = (10, 64, 10);
        for direction in [
            ColumnDirection::Down,
            ColumnDirection::Up,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ] {
            let step = direction.step();
            let at = |k: i32| {
                (
                    origin.0 + step[0] * k,
                    origin.1 + step[1] * k,
                    origin.2 + step[2] * k,
                )
            };
            for (blocker_k, want_len) in [
                (None, run as usize),
                (Some(goal + 1), goal as usize),
                (Some(goal), goal as usize - 1),
                (Some(1), 0),
            ] {
                let blocker = blocker_k.map(|k| at(k));
                let mut rng = LegacyRandom::new(42);
                let out = horizon_block_column_cells(
                    &[ColumnLayer::new((run, run), "stone")],
                    direction,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    false,
                    origin,
                    &mut rng,
                    move |x, y, z| {
                        (Some((x, y, z)) == blocker)
                            .then_some("stone")
                    },
                )
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    want_len,
                    "{direction:?} blocker_k={blocker_k:?}"
                );
                assert_eq!(
                    out.placed,
                    want_len > 0,
                    "{direction:?} blocker_k={blocker_k:?}"
                );
                assert_eq!(
                    out.cells
                        .iter()
                        .map(|c| c.pos)
                        .collect::<Vec<_>>(),
                    (0..want_len as i32).map(at).collect::<Vec<_>>(),
                    "{direction:?} blocker_k={blocker_k:?}"
                );
            }
        }
    }
}

/// One column layer: a height provider (fixed when
/// `height.0 == height.1`, else uniform inclusive — the
/// `minecraft:uniform` int provider) and a simple state
/// provider for `block` with optional Java state properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ColumnLayer {
    height: (i32, i32),
    block: &'static str,
    properties: &'static [(&'static str, &'static str)],
}

impl ColumnLayer {
    pub(crate) const fn new(height: (i32, i32), block: &'static str) -> Self {
        Self { height, block, properties: &[] }
    }

    #[cfg(all(test, feature = "g1-tests"))]
    const fn with_properties(
        height: (i32, i32),
        block: &'static str,
        properties: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self { height, block, properties }
    }
}

/// The `allowed_placement` predicate Horizon tests at
/// `origin+1 ..= origin+total` (see module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllowedPlacement {
    /// `minecraft:true` — never obstructed.
    True,
    /// `minecraft:matching_blocks` over short names, e.g.
    /// `&["air"]` on land, `&["water"]` for kelp.
    MatchingBlocks(&'static [&'static str]),
    /// `minecraft:replaceable` (palette replaceable flag).
    /// Test-only: grep 2026-12-16 shows zero use outside
    /// this file's tests (production passes `True` /
    /// `MatchingBlocks` only).
    #[cfg(all(test, feature = "g1-tests"))]
    Replaceable,
}


/// Horizon `IntProvider` shapes a layer height can take
/// (vendored `value_provider.rs` decode table), plus the
/// same shapes for a `randomized_int` property value.
/// `WeightedList` entries are `(provider, weight)` with
/// vendored weight rules: weight >= 0, total in
/// `1..=i32::MAX`, zero-weight entries retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeightProvider {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
    Trapezoid { min: i32, max: i32, plateau: i32 },
    WeightedList(&'static [(HeightProvider, i32)]),
}

impl HeightProvider {
    /// Sample bounds, mirroring vendored
    /// `IntProvider::bounds` (weighted folds entry
    /// bounds). An empty weighted list folds to
    /// `(i32::MAX, i32::MIN)`; validation rejects it
    /// before any JSON is built.
    const fn bounds(self) -> (i32, i32) {
        match self {
            Self::Constant(v) => (v, v),
            Self::Uniform(lo, hi)
            | Self::BiasedToBottom(lo, hi)
            | Self::VeryBiasedToBottom(lo, hi) => (lo, hi),
            Self::Trapezoid { min, max, .. } => (min, max),
            Self::WeightedList(entries) => {
                let mut lo = i32::MAX;
                let mut hi = i32::MIN;
                let mut i = 0;
                while i < entries.len() {
                    let b = entries[i].0.bounds();
                    if b.0 < lo {
                        lo = b.0;
                    }
                    if b.1 > hi {
                        hi = b.1;
                    }
                    i += 1;
                }
                (lo, hi)
            }
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod height_provider_bounds_tests {
    use super::HeightProvider;

    #[test]
    fn bounds_mirror_vendored_int_provider() {
        // Scalar shapes report their decode range
        // verbatim; a trapezoid's plateau shapes the
        // distribution but never widens the range.
        assert_eq!(HeightProvider::Constant(3).bounds(), (3, 3));
        assert_eq!(HeightProvider::Uniform(1, 6).bounds(), (1, 6));
        assert_eq!(
            HeightProvider::BiasedToBottom(0, 4).bounds(),
            (0, 4)
        );
        assert_eq!(
            HeightProvider::VeryBiasedToBottom(2, 9).bounds(),
            (2, 9)
        );
        assert_eq!(
            HeightProvider::Trapezoid {
                min: 1,
                max: 8,
                plateau: 3,
            }
            .bounds(),
            (1, 8)
        );
        // Weighted bounds fold every entry's bounds
        // (vendored `IntProvider::bounds`), including a
        // retained zero-weight entry: sampling can
        // never pick it, but decode-range validation
        // still sees it, unlike `sampled_max_height`.
        assert_eq!(
            HeightProvider::WeightedList(&[
                (HeightProvider::Uniform(2, 5), 1),
                (HeightProvider::Constant(11), 0),
                (HeightProvider::Constant(1), 2),
            ])
            .bounds(),
            (1, 11)
        );
        // Empty weighted list folds to the inverted
        // sentinel validation rejects before JSON.
        assert_eq!(
            HeightProvider::WeightedList(&[]).bounds(),
            (i32::MAX, i32::MIN)
        );
    }
}

/// One bare block state (the vendored weighted-provider
/// entry shape): Java name, short or `minecraft:`-prefixed,
/// plus optional Java state properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StateChoice {
    block: &'static str,
    properties: &'static [(&'static str, &'static str)],
}

impl StateChoice {
    #[cfg(all(test, feature = "g1-tests"))]
    const fn new(block: &'static str) -> Self {
        Self { block, properties: &[] }
    }

    const fn with_properties(
        block: &'static str,
        properties: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self { block, properties }
    }
}

/// Horizon `BlockStateProvider` shapes wrapped here
/// (vendored `state_provider.rs` decode table): `simple`,
/// `weighted` over bare states, and `randomized_int`
/// stamping one integer property drawn from `values`
/// onto the source provider's state. Other vendored
/// shapes are not wrapped (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StateProvider {
    Simple(StateChoice),
    Weighted(&'static [(StateChoice, i32)]),
    RandomizedInt {
        source: &'static StateProvider,
        property: &'static str,
        values: HeightProvider,
    },
}

/// One provider-typed column layer: a [`HeightProvider`]
/// and a [`StateProvider`]. [`ColumnLayer`] is the
/// fixed/uniform + simple special case and delegates to
/// the same JSON builder, so there is one column-JSON
/// owner in this file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProviderColumnLayer {
    height: HeightProvider,
    provider: StateProvider,
}

impl ProviderColumnLayer {
    const fn new(
        height: HeightProvider,
        provider: StateProvider,
    ) -> Self {
        Self { height, provider }
    }
}

/// Property key/value (and `randomized_int` property)
/// name safe to interpolate into configured-feature
/// JSON. No `/`: vanilla property names/values never
/// carry one, so `tip/base` or `age/1` is a caller bug
/// that must error here, not at Horizon decode after
/// the caller captured terrain. Digits stay allowed
/// anywhere: integer property values are bare numbers
/// (`age=25`). No trailing or doubled `_` either (the
/// sibling `simple_block` wrapper's name rule): no Java
/// property name/value is spelled `age_`/`tip__merge`,
/// so those used to pass here and fail only at Horizon
/// decode.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && !name.ends_with('_')
        && !name.contains("__")
        && name.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b == b'_'
        })
}

/// Letter-led [`valid_name`]: the one shape a Java state
/// property name (layer key or `randomized_int`
/// property) and each `/` segment of a block name take.
/// `valid_name` alone admits digit/underscore-led names
/// (bare numeric property *values* need that).
fn valid_property_name(name: &str) -> bool {
    valid_name(name)
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase())
}

/// Java state property *value*: either a bare integer
/// (`age=25`, all digits) or a letter-led enum/bool name
/// (`thickness=tip_merge`, `berries=true`). The flat
/// [`valid_name`] check also admits `_`, `_tip` and
/// `9tip`, which are neither shape and can never match
/// a Java state value; they used to pass here and fail
/// only at Horizon decode. The integer shape must also
/// be canonical: registry values are the decimal
/// spelling of an `i32`, so `007`/`00` match no state
/// and a digit string past `i32::MAX` parses as no
/// integer property at all.
fn valid_property_value(value: &str) -> bool {
    if !valid_name(value) {
        return false;
    }
    if value.bytes().all(|b| b.is_ascii_digit()) {
        return value
            .parse::<i32>()
            .is_ok_and(|parsed| parsed.to_string() == value);
    }
    value
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase())
}

/// Short Java block name, segment-wise like the sibling
/// live48 wrappers (`block_pile`/`disk`/`projected`):
/// `/stone`, `stone/`, `a//b`, `123stone` and `_stone`
/// used to pass the flat character check and only fail
/// downstream at Horizon palette decode. A `/` path
/// segment stays legal (ResourceLocation paths allow
/// it), but every segment must start with a letter and
/// carry no trailing/doubled `_` (`stone_`, `sto__ne`,
/// `a_/b` match no Java block name; same rule as
/// [`valid_name`] and the sibling `simple_block`).
fn valid_block_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name.split('/').all(valid_property_name)
}

/// Short form of a Java block name: strips one optional
/// `minecraft:` prefix (the form caller closures and
/// dimensions terrain names already use), `None` for any
/// other namespace or an invalid short name.
fn strip_minecraft_prefix(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn short_block_name(name: &str) -> Option<&str> {
    let short = strip_minecraft_prefix(name);
    valid_block_name(short).then_some(short)
}

/// Short name of an already-validated layer/choice block,
/// raw name as fallback; the one spelling of the
/// `short_block_name(..).unwrap_or(..)` idiom the outcome
/// finishers used per layer.
fn short_name_or_raw(name: &str) -> &str {
    short_block_name(name).unwrap_or(name)
}

fn validate_state(
    block: &str,
    properties: &[(&str, &str)],
) -> Result<(), String> {
    if short_block_name(block).is_none() {
        return Err(format!(
            "invalid block column block name {block:?}"
        ));
    }
    if properties.len() > MAX_PROPERTIES_PER_LAYER {
        return Err(format!(
            "block column layer {block} has {} properties, \
             max {MAX_PROPERTIES_PER_LAYER}",
            properties.len()
        ));
    }
    for (i, (key, value)) in properties.iter().enumerate() {
        if properties[..i].iter().any(|(prev, _)| prev == key) {
            return Err(format!(
                "duplicate block column property {key:?} \
                 for {block}"
            ));
        }
        // `valid_name` alone admits digit/underscore-led
        // names (bare numeric property *values* need
        // that), but a property *key* must start with a
        // letter like every Java state property;
        // `123age`/`_age` can never match one and used
        // to pass here, failing only at Horizon decode
        // (same rule the `randomized_int` path applies).
        if !valid_property_name(key)
            || !valid_property_value(value)
        {
            return Err(format!(
                "invalid block column property {key:?}={value:?}"
            ));
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "g1-tests"))]
mod validate_state_property_key_tests {
    use super::{
        short_block_name, validate_state,
        MAX_PROPERTIES_PER_LAYER,
    };

    #[test]
    fn trailing_or_doubled_underscore_names_reject_early() {
        // No Java block/property name or enum value is
        // spelled with a trailing or doubled `_`; these
        // passed the flat character check and failed
        // only at Horizon decode (sibling `simple_block`
        // already rejects this shape).
        for bad in ["stone_", "sto__ne", "a_/b", "a/b_"] {
            assert_eq!(short_block_name(bad), None, "{bad}");
            assert!(validate_state(bad, &[]).is_err(), "{bad}");
        }
        for bad in ["age_", "a__ge"] {
            assert!(
                validate_state("kelp", &[(bad, "25")]).is_err(),
                "{bad}"
            );
        }
        for bad in ["tip_", "tip__merge"] {
            assert!(
                validate_state(
                    "pointed_dripstone",
                    &[("thickness", bad)],
                )
                .is_err(),
                "{bad}"
            );
        }
        // Interior single underscores stay valid in
        // block names, property keys and enum values.
        assert_eq!(
            short_block_name("minecraft:cave_vines_plant"),
            Some("cave_vines_plant")
        );
        assert!(validate_state(
            "oak_fence_gate",
            &[("in_wall", "true")],
        )
        .is_ok());
        assert!(validate_state(
            "pointed_dripstone",
            &[("thickness", "tip_merge")],
        )
        .is_ok());
    }

    #[test]
    fn digit_or_underscore_led_property_keys_reject_early() {
        for bad in ["123age", "_age", "9", "_"] {
            assert!(
                validate_state("kelp", &[(bad, "25")]).is_err(),
                "{bad}"
            );
        }
        // Live shapes stay valid: letter-led keys with
        // bare numeric and enum values.
        assert!(validate_state("kelp", &[("age", "25")]).is_ok());
        assert!(validate_state(
            "cave_vines",
            &[("berries", "true")],
        )
        .is_ok());
    }

    #[test]
    fn property_values_are_bare_int_or_letter_led() {
        // Neither an integer nor an enum/bool name:
        // underscore-led and digit-led mixed values can
        // never match a Java state value. Non-canonical
        // integers match none either: registry values
        // are the decimal spelling of an i32, so
        // leading zeros and past-i32 digit strings
        // only failed at Horizon decode.
        for bad in [
            "_", "_tip", "9tip", "9_", "", "007", "00",
            "2147483648", "99999999999999999999",
        ] {
            assert!(
                validate_state(
                    "pointed_dripstone",
                    &[("thickness", bad)],
                )
                .is_err(),
                "{bad:?}"
            );
        }
        // Live shapes stay valid: bare integers
        // (including zero) and letter-led enum values
        // with interior underscores/digits.
        for good in [
            "0", "25", "2147483647", "tip", "tip_merge",
            "false",
        ] {
            assert!(
                validate_state(
                    "pointed_dripstone",
                    &[("thickness", good)],
                )
                .is_ok(),
                "{good}"
            );
        }
    }

    #[test]
    fn property_cap_is_exact_and_duplicate_keys_reject() {
        // The cap is inclusive: exactly
        // MAX_PROPERTIES_PER_LAYER distinct keys pass,
        // one more fails before JSON is built (the
        // over-cap side alone was pinned downstream,
        // so an off-by-one tightening to `<` would
        // have passed silently).
        let keys: Vec<String> = (0..=MAX_PROPERTIES_PER_LAYER)
            .map(|i| format!("p{i}"))
            .collect();
        let at_cap: Vec<(&str, &str)> = keys
            [..MAX_PROPERTIES_PER_LAYER]
            .iter()
            .map(|k| (k.as_str(), "v"))
            .collect();
        assert!(validate_state("stone", &at_cap).is_ok());
        let over_cap: Vec<(&str, &str)> =
            keys.iter().map(|k| (k.as_str(), "v")).collect();
        assert!(validate_state("stone", &over_cap).is_err());
        // A duplicate key anywhere (not just adjacent)
        // would emit duplicate JSON keys whose winner
        // is decode-order dependent; same value under
        // distinct keys stays valid.
        assert!(validate_state(
            "kelp",
            &[("age", "1"), ("berries", "true"), ("age", "2")],
        )
        .is_err());
        assert!(validate_state(
            "kelp",
            &[("age", "1"), ("berries", "1")],
        )
        .is_ok());
    }

    #[test]
    fn namespace_strips_once_and_whitespace_rejects() {
        // Only one exact `minecraft:` prefix strips:
        // a doubled prefix or another namespace must
        // not silently coerce to the minecraft block
        // of the same short name (wrong block placed),
        // and no trimming happens anywhere.
        for bad in [
            "minecraft:minecraft:stone",
            "other:stone",
            "Minecraft:stone",
            ":stone",
            "stone:",
            "minecraft:",
            " stone",
            "stone ",
            "sto ne",
            "stone\n",
            "minecraft: stone",
        ] {
            assert_eq!(short_block_name(bad), None, "{bad:?}");
            assert!(validate_state(bad, &[]).is_err(), "{bad:?}");
        }
        for (key, value) in [
            ("age ", "25"),
            (" age", "25"),
            ("age", "25 "),
            ("age", " 25"),
            ("berries", " true"),
            ("thickness", "tip merge"),
        ] {
            assert!(
                validate_state("kelp", &[(key, value)]).is_err(),
                "{key:?}={value:?}"
            );
        }
        // Live shapes: one prefix (also over a path
        // segment) and the bare short name agree.
        assert_eq!(
            short_block_name("minecraft:a/b2"),
            Some("a/b2")
        );
        assert_eq!(short_block_name("stone"), Some("stone"));
        assert!(validate_state(
            "minecraft:kelp",
            &[("age", "25")],
        )
        .is_ok());
    }
}

fn validate_weights(
    count: usize,
    weights: impl Iterator<Item = i32>,
    what: &str,
) -> Result<(), String> {
    if count == 0 || count > MAX_WEIGHTED_ENTRIES {
        return Err(format!(
            "block column {what} has {count} entries, \
             max {MAX_WEIGHTED_ENTRIES}"
        ));
    }
    let mut total = 0_i64;
    for weight in weights {
        if weight < 0 {
            return Err(format!(
                "block column {what} has negative weight {weight}"
            ));
        }
        total += i64::from(weight);
    }
    if total == 0 || total > i64::from(i32::MAX) {
        return Err(format!(
            "block column {what} total weight {total} \
             outside 1..=i32::MAX"
        ));
    }
    Ok(())
}

#[cfg(all(test, feature = "g1-tests"))]
mod validate_weights_tests {
    use super::{validate_weights, MAX_WEIGHTED_ENTRIES};

    #[test]
    fn weight_count_and_total_boundaries_are_exact() {
        // Entry-count cap: empty and one past the cap
        // reject, exactly at the cap passes. The
        // iterators really yield that many weights (a
        // lone `[1]` under a cap-sized `count` would
        // pin nothing about iterating a full list),
        // and each reject pins its exact reason, so a
        // wrong-reason error cannot pass as the cap.
        assert_eq!(
            validate_weights(0, [].into_iter(), "x")
                .unwrap_err(),
            format!(
                "block column x has 0 entries, max {}",
                MAX_WEIGHTED_ENTRIES
            )
        );
        assert_eq!(
            validate_weights(
                MAX_WEIGHTED_ENTRIES + 1,
                std::iter::repeat(1)
                    .take(MAX_WEIGHTED_ENTRIES + 1),
                "x",
            )
            .unwrap_err(),
            format!(
                "block column x has {} entries, max {}",
                MAX_WEIGHTED_ENTRIES + 1,
                MAX_WEIGHTED_ENTRIES
            )
        );
        assert!(validate_weights(
            MAX_WEIGHTED_ENTRIES,
            std::iter::repeat(1).take(MAX_WEIGHTED_ENTRIES),
            "x",
        )
        .is_ok());
        // A negative weight rejects even when the total
        // would stay positive; zero-weight entries are
        // retained (vendored rule) as long as some entry
        // can be picked.
        assert_eq!(
            validate_weights(2, [5, -1].into_iter(), "x")
                .unwrap_err(),
            "block column x has negative weight -1"
        );
        assert_eq!(
            validate_weights(2, [0, 0].into_iter(), "x")
                .unwrap_err(),
            "block column x total weight 0 outside 1..=i32::MAX"
        );
        assert!(
            validate_weights(2, [0, 1].into_iter(), "x").is_ok()
        );
        // Total cap is exact and overflow-safe: summing
        // in i32 would wrap i32::MAX + 1 negative and
        // could pass a `total < 1` style check. The
        // pinned totals prove the sum is the unwrapped
        // i64 value, not merely some error.
        assert!(validate_weights(
            2,
            [i32::MAX - 1, 1].into_iter(),
            "x",
        )
        .is_ok());
        assert_eq!(
            validate_weights(
                2,
                [i32::MAX, 1].into_iter(),
                "x",
            )
            .unwrap_err(),
            format!(
                "block column x total weight {} outside 1..=i32::MAX",
                i64::from(i32::MAX) + 1
            )
        );
        assert_eq!(
            validate_weights(
                2,
                [i32::MAX, i32::MAX].into_iter(),
                "x",
            )
            .unwrap_err(),
            format!(
                "block column x total weight {} outside 1..=i32::MAX",
                2 * i64::from(i32::MAX)
            )
        );
    }
}

/// Unfolded int-provider node budget per top-level
/// provider. The per-list entry cap and depth cap alone
/// do not bound work: `WeightedList` entries are
/// `&'static`, so one shared nested list can be named
/// 256 times at each of 8 depths and validation (then
/// `sampled_max_height` and the JSON builder, which
/// recurse over the same unfolded tree) would walk
/// 256^8 nodes. Counting every visited node keeps all
/// three walks bounded; 1024 still admits a flat
/// 256-entry list (257 nodes) and any vanilla shape
/// (<= 3 entries, depth <= 2) with wide margin.
const MAX_PROVIDER_NODES: usize = 1024;

/// Structural + bounds validation for one int provider.
/// Layer heights pass `0..=MAX_LAYER_HEIGHT` (vendored
/// decode rejects negative height bounds; the wrapper
/// cap is far below Horizon's work budget);
/// `randomized_int` values pass
/// `-MAX_TOTAL_HEIGHT..=MAX_TOTAL_HEIGHT`.
fn validate_int_provider(
    provider: HeightProvider,
    depth: usize,
    lo_cap: i32,
    hi_cap: i32,
) -> Result<(), String> {
    let mut budget = MAX_PROVIDER_NODES;
    validate_int_provider_budgeted(
        provider, depth, lo_cap, hi_cap, &mut budget,
    )
}

fn validate_int_provider_budgeted(
    provider: HeightProvider,
    depth: usize,
    lo_cap: i32,
    hi_cap: i32,
    budget: &mut usize,
) -> Result<(), String> {
    if *budget == 0 {
        return Err(format!(
            "block column int provider exceeds \
             {MAX_PROVIDER_NODES} nodes"
        ));
    }
    *budget -= 1;
    if depth > MAX_PROVIDER_DEPTH {
        return Err(format!(
            "block column provider nesting exceeds \
             {MAX_PROVIDER_DEPTH}"
        ));
    }
    let ranged = |lo: i32, hi: i32| -> Result<(), String> {
        if lo > hi || lo < lo_cap || hi > hi_cap {
            return Err(format!(
                "invalid block column int provider \
                 bounds ({lo}, {hi}), allowed \
                 {lo_cap}..={hi_cap}"
            ));
        }
        Ok(())
    };
    match provider {
        HeightProvider::Constant(v) => ranged(v, v),
        HeightProvider::Uniform(lo, hi)
        | HeightProvider::BiasedToBottom(lo, hi)
        | HeightProvider::VeryBiasedToBottom(lo, hi) => {
            ranged(lo, hi)
        }
        HeightProvider::Trapezoid { min, max, plateau } => {
            ranged(min, max)?;
            if plateau < 0 || plateau > max - min {
                return Err(format!(
                    "invalid block column trapezoid plateau \
                     {plateau} for ({min}, {max})"
                ));
            }
            Ok(())
        }
        HeightProvider::WeightedList(entries) => {
            validate_weights(
                entries.len(),
                entries.iter().map(|&(_, w)| w),
                "weighted height list",
            )?;
            for &(entry, _) in entries {
                validate_int_provider_budgeted(
                    entry, depth + 1, lo_cap, hi_cap, budget,
                )?;
            }
            Ok(())
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod provider_node_budget_tests {
    use super::*;

    #[test]
    fn shared_nested_weighted_lists_cannot_unfold_unbounded() {
        // Each list is within the entry/depth caps, but
        // naming the shared 256-entry list 256 times
        // unfolds to 65,793 nodes; validation must stop
        // at the node budget instead of walking (and
        // later serializing) the whole tree. A flat
        // at-cap list stays valid.
        static FLAT: &[(HeightProvider, i32)] =
            &[(HeightProvider::Constant(1), 1);
                MAX_WEIGHTED_ENTRIES];
        static NESTED: &[(HeightProvider, i32)] =
            &[(HeightProvider::WeightedList(FLAT), 1);
                MAX_WEIGHTED_ENTRIES];
        assert!(validate_int_provider(
            HeightProvider::WeightedList(FLAT),
            0,
            0,
            MAX_LAYER_HEIGHT,
        )
        .is_ok());
        assert_eq!(
            validate_int_provider(
                HeightProvider::WeightedList(NESTED),
                0,
                0,
                MAX_LAYER_HEIGHT,
            )
            .unwrap_err(),
            format!(
                "block column int provider exceeds \
                 {MAX_PROVIDER_NODES} nodes"
            )
        );
    }

    #[test]
    fn node_budget_and_depth_boundaries_are_exact() {
        // The far-over-budget pin above cannot catch an
        // off-by-one (`>=` for `>` style) that rejects a
        // tree of exactly MAX_PROVIDER_NODES unfolded
        // nodes, nor a depth check that rejects nesting
        // exactly at MAX_PROVIDER_DEPTH. Subtree sizes:
        // a list of 3 constants is 4 nodes, of 4 is 5, so
        // root + 3*5 + 252*4 = 1024 exactly, and swapping
        // one 3-list for a 4-list makes 1025. Pin the
        // literal cap values too: symbolic-only
        // expectations below would still pass if either
        // cap drifted (e.g. depth 8 -> 128).
        assert_eq!(MAX_PROVIDER_NODES, 1024);
        assert_eq!(MAX_PROVIDER_DEPTH, 8);
        static THREE: &[(HeightProvider, i32)] =
            &[(HeightProvider::Constant(1), 1); 3];
        static FOUR: &[(HeightProvider, i32)] =
            &[(HeightProvider::Constant(1), 1); 4];
        let root = |fours: usize| {
            let mut entries: Vec<(HeightProvider, i32)> =
                Vec::new();
            for _ in 0..fours {
                entries.push((
                    HeightProvider::WeightedList(FOUR),
                    1,
                ));
            }
            for _ in fours..255 {
                entries.push((
                    HeightProvider::WeightedList(THREE),
                    1,
                ));
            }
            HeightProvider::WeightedList(
                Box::leak(entries.into_boxed_slice()),
            )
        };
        assert!(validate_int_provider(
            root(3),
            0,
            0,
            MAX_LAYER_HEIGHT,
        )
        .is_ok());
        assert_eq!(
            validate_int_provider(
                root(4),
                0,
                0,
                MAX_LAYER_HEIGHT,
            )
            .unwrap_err(),
            "block column int provider exceeds \
             1024 nodes"
        );
        // Single-entry weighted chains: the leaf sits at
        // depth == wrap count, so 8 wraps stay valid
        // and one more rejects.
        let chain = |wraps: usize| {
            let mut provider = HeightProvider::Constant(1);
            for _ in 0..wraps {
                provider = HeightProvider::WeightedList(
                    Box::leak(
                        vec![(provider, 1)].into_boxed_slice(),
                    ),
                );
            }
            provider
        };
        assert!(validate_int_provider(
            chain(8),
            0,
            0,
            MAX_LAYER_HEIGHT,
        )
        .is_ok());
        assert_eq!(
            validate_int_provider(
                chain(9),
                0,
                0,
                MAX_LAYER_HEIGHT,
            )
            .unwrap_err(),
            "block column provider nesting exceeds 8"
        );
    }

    #[test]
    fn ranged_shapes_and_trapezoid_plateau_boundaries_exact() {
        // Existing pins reject a plateau past the range
        // and bounds past the caps, but never the exact
        // valid edges: an off-by-one (`>=` for `>`)
        // rejecting plateau == max - min, or a ranged
        // check that only tested one endpoint, would
        // silently refuse vanilla shapes / admit
        // inverted ones to Horizon decode.
        let ok = |p: HeightProvider| {
            validate_int_provider(p, 0, 0, MAX_LAYER_HEIGHT)
                .is_ok()
        };
        let err = |p: HeightProvider| {
            validate_int_provider(p, 0, 0, MAX_LAYER_HEIGHT)
                .unwrap_err()
        };
        // Exact cap edges stay valid for every shape.
        for p in [
            HeightProvider::Constant(0),
            HeightProvider::Constant(MAX_LAYER_HEIGHT),
            HeightProvider::Uniform(0, MAX_LAYER_HEIGHT),
            HeightProvider::BiasedToBottom(
                0,
                MAX_LAYER_HEIGHT,
            ),
            HeightProvider::VeryBiasedToBottom(
                0,
                MAX_LAYER_HEIGHT,
            ),
            HeightProvider::Trapezoid {
                min: 0,
                max: MAX_LAYER_HEIGHT,
                plateau: MAX_LAYER_HEIGHT,
            },
            // Degenerate range: only plateau 0 fits.
            HeightProvider::Trapezoid {
                min: 4,
                max: 4,
                plateau: 0,
            },
        ] {
            assert!(ok(p), "{p:?}");
        }
        // Inverted ranges reject for every ranged shape,
        // even with both endpoints inside the caps.
        for p in [
            HeightProvider::Uniform(4, 0),
            HeightProvider::BiasedToBottom(4, 0),
            HeightProvider::VeryBiasedToBottom(4, 0),
            HeightProvider::Trapezoid {
                min: 4,
                max: 0,
                plateau: 0,
            },
        ] {
            assert!(
                err(p).contains("bounds (4, 0)"),
                "{p:?}"
            );
        }
        // Plateau one past the span and negative plateau
        // reject with the plateau message, not bounds.
        for plateau in [5, -1] {
            assert_eq!(
                err(HeightProvider::Trapezoid {
                    min: 0,
                    max: 4,
                    plateau,
                }),
                format!(
                    "invalid block column trapezoid \
                     plateau {plateau} for (0, 4)"
                )
            );
        }
        assert!(err(HeightProvider::Trapezoid {
            min: 4,
            max: 4,
            plateau: 1,
        })
        .contains("plateau 1 for (4, 4)"));
    }

    #[test]
    fn zero_weight_invalid_height_entries_still_reject() {
        // `sampled_max_height` skips zero-weight entries
        // (never sampled), but validation must not: a
        // zero-weight entry is still serialized into the
        // column JSON, so an out-of-bounds one hiding
        // behind weight 0 would fail only at Horizon
        // decode. The weighted state-provider arm pins
        // this for block names; the height arm did not.
        let weighted = |bad: HeightProvider| {
            HeightProvider::WeightedList(Box::leak(
                vec![
                    (bad, 0),
                    (HeightProvider::Constant(1), 1),
                ]
                .into_boxed_slice(),
            ))
        };
        let height_err = |bad: HeightProvider| {
            validate_int_provider(
                weighted(bad),
                0,
                0,
                MAX_LAYER_HEIGHT,
            )
            .unwrap_err()
        };
        // Control: a zero-weight valid tall entry stays
        // retained, so rejection below is the invalid
        // shape, not the zero weight.
        assert!(validate_int_provider(
            weighted(HeightProvider::Constant(
                MAX_LAYER_HEIGHT,
            )),
            0,
            0,
            MAX_LAYER_HEIGHT,
        )
        .is_ok());
        for (bad, needle) in [
            (
                HeightProvider::Constant(-1),
                "bounds (-1, -1)",
            ),
            (
                HeightProvider::Constant(
                    MAX_LAYER_HEIGHT + 1,
                ),
                "bounds (513, 513)",
            ),
            (
                HeightProvider::Uniform(4, 0),
                "bounds (4, 0)",
            ),
            (
                HeightProvider::Trapezoid {
                    min: 0,
                    max: 4,
                    plateau: 5,
                },
                "plateau 5 for (0, 4)",
            ),
            // Invalid entry nested inside a zero-weight
            // inner list rejects at either level.
            (
                HeightProvider::WeightedList(Box::leak(
                    vec![(
                        HeightProvider::Constant(-1),
                        1,
                    )]
                    .into_boxed_slice(),
                )),
                "bounds (-1, -1)",
            ),
        ] {
            assert!(
                height_err(bad).contains(needle),
                "{bad:?}"
            );
        }
        // Same rule under the wider `randomized_int`
        // value caps: the exact negative cap edge at
        // weight 0 passes, one past it rejects.
        assert!(validate_int_provider(
            weighted(HeightProvider::Constant(
                -MAX_TOTAL_HEIGHT,
            )),
            0,
            -MAX_TOTAL_HEIGHT,
            MAX_TOTAL_HEIGHT,
        )
        .is_ok());
        assert!(validate_int_provider(
            weighted(HeightProvider::Constant(
                -MAX_TOTAL_HEIGHT - 1,
            )),
            0,
            -MAX_TOTAL_HEIGHT,
            MAX_TOTAL_HEIGHT,
        )
        .unwrap_err()
        .contains("bounds (-4097, -4097)"));
    }

    #[test]
    fn weighted_height_invalid_plateau_fails_at_layer_validation() {
        // The zero-weight pin above reaches the plateau
        // check only through `validate_int_provider`
        // directly. A live (positive-weight) trapezoid
        // entry -- flat or nested inside another weighted
        // list -- must fail at the layer entry point
        // too, before `sampled_max_height` or JSON
        // building can carry the invalid plateau to
        // Horizon decode; plateau == max - min at
        // positive weight is the valid control.
        let stone =
            StateProvider::Simple(StateChoice::new("stone"));
        let weighted = |entry: HeightProvider, weight: i32| {
            HeightProvider::WeightedList(Box::leak(
                vec![
                    (entry, weight),
                    (HeightProvider::Constant(1), 1),
                ]
                .into_boxed_slice(),
            ))
        };
        let trapezoid = |plateau: i32| HeightProvider::Trapezoid {
            min: 0,
            max: 4,
            plateau,
        };
        let layer = |height: HeightProvider| {
            [ProviderColumnLayer::new(height, stone)]
        };
        assert!(validate_provider_layers(
            &layer(weighted(trapezoid(4), 2)),
            AllowedPlacement::True,
        )
        .is_ok());
        for plateau in [5, -1] {
            assert_eq!(
                validate_provider_layers(
                    &layer(weighted(trapezoid(plateau), 2)),
                    AllowedPlacement::True,
                )
                .unwrap_err(),
                format!(
                    "invalid block column trapezoid \
                     plateau {plateau} for (0, 4)"
                )
            );
        }
        // Nested: the invalid plateau sits one weighted
        // list down, still at positive weight throughout.
        assert_eq!(
            validate_provider_layers(
                &layer(weighted(
                    weighted(trapezoid(5), 1),
                    1,
                )),
                AllowedPlacement::True,
            )
            .unwrap_err(),
            "invalid block column trapezoid plateau 5 \
             for (0, 4)"
        );
    }

    #[test]
    fn out_of_cap_shapes_and_nested_weights_reject() {
        // Exact cap edges and inverted ranges are pinned
        // above, but no ranged shape was ever pushed one
        // past a cap: dropping the `ranged` call from
        // the trapezoid arm (which checks plateau
        // separately) would still pass those pins, since
        // an inverted trapezoid then fails on plateau.
        // Likewise only the outer list's weights were
        // exercised through recursion, never an inner
        // list's own empty/zero/negative weights.
        let err = |p: HeightProvider| {
            validate_int_provider(p, 0, 0, MAX_LAYER_HEIGHT)
                .unwrap_err()
        };
        for p in [
            HeightProvider::Uniform(-1, 0),
            HeightProvider::Uniform(0, MAX_LAYER_HEIGHT + 1),
            HeightProvider::BiasedToBottom(-1, 0),
            HeightProvider::BiasedToBottom(
                0,
                MAX_LAYER_HEIGHT + 1,
            ),
            HeightProvider::VeryBiasedToBottom(-1, 0),
            HeightProvider::VeryBiasedToBottom(
                0,
                MAX_LAYER_HEIGHT + 1,
            ),
            HeightProvider::Trapezoid {
                min: -1,
                max: 0,
                plateau: 0,
            },
            HeightProvider::Trapezoid {
                min: 0,
                max: MAX_LAYER_HEIGHT + 1,
                plateau: 0,
            },
        ] {
            assert!(err(p).contains("bounds"), "{p:?}");
        }
        // Under the wider signed caps a trapezoid span
        // crosses zero: plateau == max - min (8192)
        // passes, one more rejects on plateau, and the
        // biased shapes reject one past either cap.
        let wide = |p: HeightProvider| {
            validate_int_provider(
                p,
                0,
                -MAX_TOTAL_HEIGHT,
                MAX_TOTAL_HEIGHT,
            )
        };
        assert!(wide(HeightProvider::Uniform(
            -MAX_TOTAL_HEIGHT,
            MAX_TOTAL_HEIGHT,
        ))
        .is_ok());
        assert!(wide(HeightProvider::Trapezoid {
            min: -MAX_TOTAL_HEIGHT,
            max: MAX_TOTAL_HEIGHT,
            plateau: 2 * MAX_TOTAL_HEIGHT,
        })
        .is_ok());
        assert_eq!(
            wide(HeightProvider::Trapezoid {
                min: -MAX_TOTAL_HEIGHT,
                max: MAX_TOTAL_HEIGHT,
                plateau: 2 * MAX_TOTAL_HEIGHT + 1,
            })
            .unwrap_err(),
            format!(
                "invalid block column trapezoid plateau \
                 {} for ({}, {})",
                2 * MAX_TOTAL_HEIGHT + 1,
                -MAX_TOTAL_HEIGHT,
                MAX_TOTAL_HEIGHT,
            )
        );
        for p in [
            HeightProvider::BiasedToBottom(
                -MAX_TOTAL_HEIGHT - 1,
                0,
            ),
            HeightProvider::VeryBiasedToBottom(
                0,
                MAX_TOTAL_HEIGHT + 1,
            ),
        ] {
            assert!(
                wide(p).unwrap_err().contains("bounds"),
                "{p:?}"
            );
        }
        // An inner weighted list's own weights validate
        // through recursion, not just its entries'
        // bounds: empty, all-zero, and negative (with a
        // positive total) inner lists all reject.
        let nested = |inner: &'static [(HeightProvider, i32)]| {
            HeightProvider::WeightedList(Box::leak(
                vec![(HeightProvider::WeightedList(inner), 1)]
                    .into_boxed_slice(),
            ))
        };
        assert!(validate_int_provider(
            nested(&[(HeightProvider::Constant(1), 1)]),
            0,
            0,
            MAX_LAYER_HEIGHT,
        )
        .is_ok());
        for (inner, needle) in [
            (&[][..], "has 0 entries"),
            (
                &[
                    (HeightProvider::Constant(1), 0),
                    (HeightProvider::Constant(2), 0),
                ][..],
                "total weight 0",
            ),
            (
                &[
                    (HeightProvider::Constant(1), 5),
                    (HeightProvider::Constant(2), -1),
                ][..],
                "negative weight -1",
            ),
        ] {
            assert!(
                err(nested(inner)).contains(needle),
                "{inner:?}"
            );
        }
    }
}

fn validate_state_provider(
    provider: &StateProvider,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_PROVIDER_DEPTH {
        return Err(format!(
            "block column provider nesting exceeds \
             {MAX_PROVIDER_DEPTH}"
        ));
    }
    match provider {
        StateProvider::Simple(choice) => {
            validate_state(choice.block, choice.properties)
        }
        StateProvider::Weighted(entries) => {
            validate_weights(
                entries.len(),
                entries.iter().map(|&(_, w)| w),
                "weighted state provider",
            )?;
            for &(choice, _) in entries.iter() {
                validate_state(choice.block, choice.properties)?;
            }
            Ok(())
        }
        StateProvider::RandomizedInt {
            source,
            property,
            values,
        } => {
            // `valid_name` alone admits digit/underscore-led
            // names (bare numeric property *values* need
            // that), but a property *name* must start with
            // a letter like every Java state property;
            // `123age`/`_age` can never match one and used
            // to pass here, failing only at Horizon decode.
            if !valid_property_name(property) {
                return Err(format!(
                    "invalid block column randomized_int \
                     property {property:?}"
                ));
            }
            validate_int_provider(
                *values,
                depth + 1,
                -MAX_TOTAL_HEIGHT,
                MAX_TOTAL_HEIGHT,
            )?;
            validate_state_provider(source, depth + 1)
        }
    }
}

fn validate_allowed(
    allowed: AllowedPlacement,
) -> Result<(), String> {
    if let AllowedPlacement::MatchingBlocks(names) = allowed {
        if names.is_empty()
            || names.len() > MAX_ALLOWED_BLOCKS
            || names.iter().any(|n| short_block_name(n).is_none())
        {
            return Err(
                "invalid block column allowed_placement blocks"
                    .into(),
            );
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "g1-tests"))]
mod state_provider_validation_tests {
    use super::*;

    #[test]
    fn randomized_int_nesting_depth_boundary_is_exact() {
        // The int-provider chain boundary is pinned, but
        // the state-provider recursion was not: each
        // `randomized_int` wrapper validates both its
        // values and its source at depth + 1, so exactly
        // MAX_PROVIDER_DEPTH wrappers (leaf and innermost
        // values at depth == cap) stay valid and one more
        // wrapper rejects. An off-by-one here would either
        // refuse a legal nesting or let the JSON builder
        // recurse past the shared depth budget.
        let chain = |wraps: usize| {
            let mut provider = StateProvider::Simple(
                StateChoice::new("kelp"),
            );
            for _ in 0..wraps {
                provider = StateProvider::RandomizedInt {
                    source: Box::leak(Box::new(provider)),
                    property: "age",
                    values: HeightProvider::Constant(1),
                };
            }
            provider
        };
        assert!(validate_state_provider(
            &chain(MAX_PROVIDER_DEPTH),
            0,
        )
        .is_ok());
        assert_eq!(
            validate_state_provider(
                &chain(MAX_PROVIDER_DEPTH + 1),
                0,
            )
            .unwrap_err(),
            format!(
                "block column provider nesting exceeds \
                 {MAX_PROVIDER_DEPTH}"
            )
        );
    }

    #[test]
    fn weighted_state_provider_validates_every_entry() {
        // `validate_weights` boundaries are pinned in
        // isolation, but the weighted state-provider arm
        // itself was not: a zero-weight entry is never
        // sampled, yet it is still serialized into the
        // column JSON, so an invalid block name hiding
        // behind weight 0 must reject here rather than
        // at Horizon decode. Zero-weight valid entries
        // stay retained (vendored rule).
        const ZERO_VALID: &[(StateChoice, i32)] = &[
            (StateChoice::new("dirt"), 0),
            (StateChoice::new("stone"), 1),
        ];
        const ZERO_INVALID: &[(StateChoice, i32)] = &[
            (StateChoice::new("/stone"), 0),
            (StateChoice::new("stone"), 1),
        ];
        const ALL_ZERO: &[(StateChoice, i32)] =
            &[(StateChoice::new("stone"), 0)];
        assert!(validate_state_provider(
            &StateProvider::Weighted(ZERO_VALID),
            0,
        )
        .is_ok());
        assert!(validate_state_provider(
            &StateProvider::Weighted(ZERO_INVALID),
            0,
        )
        .is_err());
        assert!(validate_state_provider(
            &StateProvider::Weighted(ALL_ZERO),
            0,
        )
        .is_err());
        assert!(validate_state_provider(
            &StateProvider::Weighted(&[]),
            0,
        )
        .is_err());
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod name_validation_tests {
    use super::*;

    #[test]
    fn malformed_block_and_property_names_reject_early() {
        // Segment-malformed / digit- or underscore-led
        // block names and slash-bearing property
        // names/values used to pass validation and only
        // fail at Horizon decode.
        for bad in [
            "/stone", "stone/", "a//b", "123stone",
            "_stone", "minecraft:/stone",
        ] {
            assert_eq!(short_block_name(bad), None, "{bad}");
            assert!(validate_state(bad, &[]).is_err(), "{bad}");
        }
        assert!(validate_allowed(
            AllowedPlacement::MatchingBlocks(&["/air"]),
        )
        .is_err());
        assert!(validate_state(
            "pointed_dripstone",
            &[("thickness", "tip/base")],
        )
        .is_err());
        assert!(validate_state(
            "kelp",
            &[("age/1", "25")],
        )
        .is_err());
        // Live shapes stay valid: prefixed/short block
        // names, a legal path segment, bare numeric
        // integer property values.
        assert_eq!(
            short_block_name("minecraft:cave_vines_plant"),
            Some("cave_vines_plant")
        );
        assert_eq!(short_block_name("a/b2"), Some("a/b2"));
        assert!(validate_state("kelp", &[("age", "25")]).is_ok());
        assert!(validate_allowed(
            AllowedPlacement::MatchingBlocks(&[
                "air", "minecraft:cave_air",
            ]),
        )
        .is_ok());
        // Digit/underscore-led `randomized_int` property
        // names reject early too; the live `age` shape
        // stays valid.
        static KELP: StateProvider =
            StateProvider::Simple(StateChoice::new("kelp"));
        let randomized = |property| StateProvider::RandomizedInt {
            source: &KELP,
            property,
            values: HeightProvider::Constant(1),
        };
        for bad in ["123age", "_age"] {
            assert!(
                validate_state_provider(&randomized(bad), 0)
                    .is_err(),
                "{bad}"
            );
        }
        assert!(
            validate_state_provider(&randomized("age"), 0).is_ok()
        );
    }
}

/// Highest height `provider` can actually sample.
/// `HeightProvider::bounds` folds every weighted entry,
/// including zero-weight ones Horizon's weighted sample
/// can never pick (cumulative partition skips them), so
/// summing `bounds().1` over-rejected columns whose
/// tall entries are all zero-weight: nine layers of
/// `[(512, w0), (1, w1)]` can total at most 9, not the
/// 4608 the fold reported against `MAX_TOTAL_HEIGHT`.
/// Call only after `validate_int_provider` has passed
/// (positive weighted total, bounded nesting), so the
/// recursion depth and the empty-fold fallback are safe.
fn sampled_max_height(provider: HeightProvider) -> i32 {
    match provider {
        HeightProvider::WeightedList(entries) => entries
            .iter()
            .filter(|&&(_, weight)| weight > 0)
            .map(|&(entry, _)| sampled_max_height(entry))
            .max()
            .unwrap_or(0),
        _ => provider.bounds().1,
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod sampled_max_height_nested_tests {
    use super::*;

    #[test]
    fn nested_zero_weight_tall_entries_stay_unsampled() {
        // The flat zero-weight pin does not cover nesting:
        // a tall entry can hide behind a zero weight at
        // either level. Horizon's cumulative partition
        // skips zero-weight entries at every list, so
        // neither shape can sample above 1, while the
        // same inner list at positive outer weight can
        // sample the full layer height. Dropping the
        // weight filter at either recursion level (or
        // folding `bounds().1` for a nested list) would
        // report 512 for the first two and over-reject
        // nine such layers against MAX_TOTAL_HEIGHT.
        const INNER_ZERO_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::Constant(MAX_LAYER_HEIGHT), 0),
            (HeightProvider::Constant(1), 1),
        ];
        const INNER_LIVE_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::Constant(MAX_LAYER_HEIGHT), 1),
            (HeightProvider::Constant(1), 1),
        ];
        const OUTER_ZERO_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::WeightedList(INNER_LIVE_TALL), 0),
            (HeightProvider::Constant(1), 1),
        ];
        const OUTER_LIVE_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::WeightedList(INNER_LIVE_TALL), 1),
            (HeightProvider::Constant(1), 1),
        ];
        const INNER_WRAPPED: &[(HeightProvider, i32)] = &[(
            HeightProvider::WeightedList(INNER_ZERO_TALL),
            1,
        )];
        let nested = |entries| {
            HeightProvider::WeightedList(entries)
        };
        assert_eq!(
            sampled_max_height(nested(INNER_WRAPPED)),
            1
        );
        assert_eq!(
            sampled_max_height(nested(OUTER_ZERO_TALL)),
            1
        );
        assert_eq!(
            sampled_max_height(nested(OUTER_LIVE_TALL)),
            MAX_LAYER_HEIGHT
        );
        let stone =
            StateProvider::Simple(StateChoice::new("stone"));
        let layers = |entries| {
            vec![
                ProviderColumnLayer::new(
                    HeightProvider::WeightedList(entries),
                    stone,
                );
                9
            ]
        };
        assert!(validate_provider_layers(
            &layers(OUTER_ZERO_TALL),
            AllowedPlacement::True,
        )
        .is_ok());
        assert!(validate_provider_layers(
            &layers(OUTER_LIVE_TALL),
            AllowedPlacement::True,
        )
        .is_err());
    }
}

fn validate_provider_layers(
    layers: &[ProviderColumnLayer],
    allowed: AllowedPlacement,
) -> Result<(), String> {
    if layers.is_empty() {
        return Err("block column needs at least one layer".into());
    }
    if layers.len() > MAX_LAYERS {
        return Err(format!(
            "block column has {} layers, max {MAX_LAYERS}",
            layers.len()
        ));
    }
    let mut total_max = 0_i32;
    for layer in layers {
        validate_int_provider(
            layer.height, 0, 0, MAX_LAYER_HEIGHT,
        )?;
        total_max += sampled_max_height(layer.height);
        validate_state_provider(&layer.provider, 0)?;
    }
    if total_max > MAX_TOTAL_HEIGHT {
        return Err(format!(
            "block column total height {total_max} exceeds \
             {MAX_TOTAL_HEIGHT}"
        ));
    }
    validate_allowed(allowed)
}

#[cfg(all(test, feature = "g1-tests"))]
mod sampled_max_height_tests {
    use super::*;

    #[test]
    fn zero_weight_tall_entries_do_not_trip_total_cap() {
        // Nine layers whose only tall entry is
        // zero-weight (never sampled) total at most 9;
        // the old `bounds().1` fold reported 9 * 512 and
        // rejected the column against MAX_TOTAL_HEIGHT.
        // The same layers with a positive tall weight
        // really can reach 4608 and must still reject.
        const ZERO_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::Constant(MAX_LAYER_HEIGHT), 0),
            (HeightProvider::Constant(1), 1),
        ];
        const LIVE_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::Constant(MAX_LAYER_HEIGHT), 1),
            (HeightProvider::Constant(1), 1),
        ];
        let stone =
            StateProvider::Simple(StateChoice::new("stone"));
        let layers = |entries| {
            vec![
                ProviderColumnLayer::new(
                    HeightProvider::WeightedList(entries),
                    stone,
                );
                9
            ]
        };
        assert!(validate_provider_layers(
            &layers(ZERO_TALL),
            AllowedPlacement::True,
        )
        .is_ok());
        assert!(validate_provider_layers(
            &layers(LIVE_TALL),
            AllowedPlacement::True,
        )
        .is_err());
    }

    #[test]
    fn every_shape_counts_its_sampled_max_toward_total() {
        // `sampled_max_height` falls through to
        // `bounds().1` for non-weighted shapes; pin
        // that each shape contributes its high end
        // (not lo / plateau / midpoint) to the total
        // cap. Eight mixed-shape layers at sampled
        // max 512 total exactly MAX_TOTAL_HEIGHT and
        // pass; one extra 1-high layer rejects with
        // the exact total in the message. A shape
        // folded by lo or plateau would under-count
        // and let the over-cap column through.
        for provider in [
            HeightProvider::Constant(7),
            HeightProvider::Uniform(3, 7),
            HeightProvider::BiasedToBottom(3, 7),
            HeightProvider::VeryBiasedToBottom(3, 7),
            HeightProvider::Trapezoid {
                min: 3,
                max: 7,
                plateau: 4,
            },
        ] {
            assert_eq!(sampled_max_height(provider), 7);
        }
        const LIVE_TALL: &[(HeightProvider, i32)] = &[
            (HeightProvider::Constant(MAX_LAYER_HEIGHT), 1),
            (HeightProvider::Constant(1), 1),
        ];
        let stone =
            StateProvider::Simple(StateChoice::new("stone"));
        let layer = |height| {
            ProviderColumnLayer::new(height, stone)
        };
        let mut layers = vec![
            layer(HeightProvider::Constant(MAX_LAYER_HEIGHT)),
            layer(HeightProvider::Uniform(0, MAX_LAYER_HEIGHT)),
            layer(HeightProvider::BiasedToBottom(
                1,
                MAX_LAYER_HEIGHT,
            )),
            layer(HeightProvider::VeryBiasedToBottom(
                2,
                MAX_LAYER_HEIGHT,
            )),
            layer(HeightProvider::Trapezoid {
                min: 0,
                max: MAX_LAYER_HEIGHT,
                plateau: 0,
            }),
            layer(HeightProvider::WeightedList(LIVE_TALL)),
            layer(HeightProvider::Constant(MAX_LAYER_HEIGHT)),
            layer(HeightProvider::Uniform(
                MAX_LAYER_HEIGHT,
                MAX_LAYER_HEIGHT,
            )),
        ];
        assert!(validate_provider_layers(
            &layers,
            AllowedPlacement::True,
        )
        .is_ok());
        layers.push(layer(HeightProvider::Constant(1)));
        assert_eq!(
            validate_provider_layers(
                &layers,
                AllowedPlacement::True,
            )
            .unwrap_err(),
            format!(
                "block column total height {} exceeds \
                 {MAX_TOTAL_HEIGHT}",
                MAX_TOTAL_HEIGHT + 1
            )
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod provider_layer_count_tests {
    use super::*;

    #[test]
    fn layer_count_bounds_precede_allowed_validation() {
        // The tuple path pins empty / over-cap layer
        // counts, but the provider path's own guards
        // were untested: exactly MAX_LAYERS zero-height
        // layers pass, and both count errors win over
        // an invalid allowed_placement (the count is
        // judged before any per-layer or allowed scan,
        // so an over-cap column cannot be masked as an
        // allowed-blocks error). The single-layer
        // control proves the same invalid allowed list
        // really is rejected once counts are in range.
        let stone =
            StateProvider::Simple(StateChoice::new("stone"));
        let zero = ProviderColumnLayer::new(
            HeightProvider::Constant(0),
            stone,
        );
        let invalid_allowed =
            AllowedPlacement::MatchingBlocks(&[]);
        assert!(validate_provider_layers(
            &vec![zero; MAX_LAYERS],
            AllowedPlacement::True,
        )
        .is_ok());
        assert_eq!(
            validate_provider_layers(&[], invalid_allowed)
                .unwrap_err(),
            "block column needs at least one layer"
        );
        assert_eq!(
            validate_provider_layers(
                &vec![zero; MAX_LAYERS + 1],
                invalid_allowed,
            )
            .unwrap_err(),
            format!(
                "block column has {} layers, max {MAX_LAYERS}",
                MAX_LAYERS + 1
            )
        );
        assert_eq!(
            validate_provider_layers(&[zero], invalid_allowed)
                .unwrap_err(),
            "invalid block column allowed_placement blocks"
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod allowed_cap_and_total_order_tests {
    use super::*;

    #[test]
    fn allowed_block_cap_boundary_is_exact() {
        // Only empty / malformed allowed lists were
        // pinned; the count cap itself was not. Exactly
        // MAX_ALLOWED_BLOCKS valid names pass and one
        // more rejects, so an off-by-one (`>=` for `>`)
        // cannot refuse a legal list or admit an
        // over-cap one into the column JSON.
        static AT_CAP: &[&str] =
            &["air"; MAX_ALLOWED_BLOCKS];
        static OVER_CAP: &[&str] =
            &["air"; MAX_ALLOWED_BLOCKS + 1];
        assert!(validate_allowed(
            AllowedPlacement::MatchingBlocks(AT_CAP),
        )
        .is_ok());
        assert_eq!(
            validate_allowed(
                AllowedPlacement::MatchingBlocks(OVER_CAP),
            )
            .unwrap_err(),
            "invalid block column allowed_placement blocks"
        );
    }

    #[test]
    fn total_cap_and_layer_state_precede_allowed() {
        // Layer-count vs allowed order is pinned above,
        // but total-cap vs allowed was not: the total
        // is judged after the per-layer loop and before
        // `validate_allowed`, so an over-cap column
        // reports its height (not the also-invalid
        // allowed list), an invalid state in the last
        // layer wins over the over-cap total it would
        // complete, and a column exactly at the total
        // cap still reaches allowed validation.
        let stone =
            StateProvider::Simple(StateChoice::new("stone"));
        let tall = ProviderColumnLayer::new(
            HeightProvider::Constant(MAX_LAYER_HEIGHT),
            stone,
        );
        let invalid_allowed =
            AllowedPlacement::MatchingBlocks(&[]);
        assert_eq!(
            validate_provider_layers(
                &vec![tall; 9],
                invalid_allowed,
            )
            .unwrap_err(),
            format!(
                "block column total height {} exceeds \
                 {MAX_TOTAL_HEIGHT}",
                9 * MAX_LAYER_HEIGHT
            )
        );
        let mut layers = vec![tall; 8];
        layers.push(ProviderColumnLayer::new(
            HeightProvider::Constant(1),
            StateProvider::Simple(StateChoice::new("/stone")),
        ));
        assert_eq!(
            validate_provider_layers(
                &layers,
                AllowedPlacement::True,
            )
            .unwrap_err(),
            "invalid block column block name \"/stone\""
        );
        assert_eq!(
            validate_provider_layers(
                &vec![tall; 8],
                invalid_allowed,
            )
            .unwrap_err(),
            "invalid block column allowed_placement blocks"
        );
    }
}

// The `push_*_json` builders run per placement attempt
// at the live callers (kelp / cactus / sugar cane /
// cave vine / nether columns), so they write straight
// into the output buffer: a `format!` temporary per
// fragment would heap-allocate on every attempt for
// bytes that are then copied once and dropped.
// Writing to a `String` cannot fail, hence `let _ =`.
fn push_state_json(json: &mut String, choice: StateChoice) {
    use std::fmt::Write as _;
    let _ = write!(
        json,
        "{{\"id\":\"minecraft:{}\"",
        short_block_name(choice.block).expect("validated above")
    );
    if !choice.properties.is_empty() {
        json.push_str(",\"properties\":{");
        for (j, (key, value)) in
            choice.properties.iter().enumerate()
        {
            if j > 0 {
                json.push(',');
            }
            let _ = write!(json, "\"{key}\":\"{value}\"");
        }
        json.push('}');
    }
    json.push('}');
}

fn push_int_provider_json(
    json: &mut String,
    provider: HeightProvider,
) {
    use std::fmt::Write as _;
    match provider {
        HeightProvider::Constant(v) => {
            let _ = write!(json, "{v}");
        }
        HeightProvider::Uniform(lo, hi) => {
            let _ = write!(
                json,
                "{{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":{lo},\
                 \"max_inclusive\":{hi}}}"
            );
        }
        HeightProvider::BiasedToBottom(lo, hi) => {
            let _ = write!(
                json,
                "{{\"type\":\"minecraft:biased_to_bottom\",\
                 \"min_inclusive\":{lo},\
                 \"max_inclusive\":{hi}}}"
            );
        }
        HeightProvider::VeryBiasedToBottom(lo, hi) => {
            let _ = write!(
                json,
                "{{\"type\":\
                 \"minecraft:very_biased_to_bottom\",\
                 \"min_inclusive\":{lo},\
                 \"max_inclusive\":{hi}}}"
            );
        }
        HeightProvider::Trapezoid { min, max, plateau } => {
            let _ = write!(
                json,
                "{{\"type\":\"minecraft:trapezoid\",\
                 \"min\":{min},\"max\":{max},\
                 \"plateau\":{plateau}}}"
            );
        }
        HeightProvider::WeightedList(entries) => {
            json.push_str(
                "{\"type\":\"minecraft:weighted_list\",\
                 \"distribution\":[",
            );
            for (i, &(entry, weight)) in
                entries.iter().enumerate()
            {
                if i > 0 {
                    json.push(',');
                }
                json.push_str("{\"data\":");
                push_int_provider_json(json, entry);
                let _ = write!(json, ",\"weight\":{weight}}}");
            }
            json.push_str("]}");
        }
    }
}

fn push_state_provider_json(
    json: &mut String,
    provider: &StateProvider,
) {
    use std::fmt::Write as _;
    match provider {
        StateProvider::Simple(choice) => {
            json.push_str(
                "{\"type\":\"minecraft:simple\",\"state\":",
            );
            push_state_json(json, *choice);
            json.push('}');
        }
        StateProvider::Weighted(entries) => {
            json.push_str(
                "{\"type\":\"minecraft:weighted\",\
                 \"entries\":[",
            );
            for (i, &(choice, weight)) in
                entries.iter().enumerate()
            {
                if i > 0 {
                    json.push(',');
                }
                json.push_str("{\"data\":");
                push_state_json(json, choice);
                let _ = write!(json, ",\"weight\":{weight}}}");
            }
            json.push_str("]}");
        }
        StateProvider::RandomizedInt {
            source,
            property,
            values,
        } => {
            json.push_str(
                "{\"type\":\"minecraft:randomized_int\",\
                 \"source\":",
            );
            push_state_provider_json(json, source);
            let _ = write!(
                json,
                ",\"property\":\"{property}\",\"values\":"
            );
            push_int_provider_json(json, *values);
            json.push('}');
        }
    }
}

fn push_allowed_json(
    json: &mut String,
    allowed: AllowedPlacement,
) {
    match allowed {
        AllowedPlacement::True => {
            json.push_str("{\"type\":\"minecraft:true\"}");
        }
        #[cfg(all(test, feature = "g1-tests"))]
        AllowedPlacement::Replaceable => {
            json.push_str(
                "{\"type\":\"minecraft:replaceable\"}",
            );
        }
        AllowedPlacement::MatchingBlocks(names) => {
            json.push_str(
                "{\"type\":\"minecraft:matching_blocks\",\
                 \"blocks\":[",
            );
            // Holder-set semantics: emit each normalized
            // name once, first-seen order (`air` and
            // `minecraft:air` are the same entry). The
            // already-seen check scans the input prefix
            // instead of collecting emitted names into a
            // fresh `Vec` per attempt (lists here name
            // 1-3 blocks; the cap bounds the scan).
            use std::fmt::Write as _;
            let mut emitted = 0_usize;
            for (i, name) in names.iter().enumerate() {
                let short = short_block_name(name)
                    .expect("validated above");
                if names[..i].iter().any(|prev| {
                    short_block_name(prev) == Some(short)
                }) {
                    continue;
                }
                if emitted > 0 {
                    json.push(',');
                }
                emitted += 1;
                let _ = write!(json, "\"minecraft:{short}\"");
            }
            json.push_str("]}");
        }
    }
}

/// Total unfolded JSON node budget for one column.
/// The per-shape caps alone do not bound the builder:
/// providers are `&'static`, so one shared 256-entry
/// weighted state provider named by all 64 layers
/// unfolds to 16,384 states (524,288 properties at
/// the per-state cap) that validation and the JSON
/// builder would walk on every placement attempt.
/// The int side already has this guard
/// (`MAX_PROVIDER_NODES`); this is the same guard for
/// the whole column, aligned with Horizon's 8192
/// predicate-node budget. Live columns are ~20 nodes.
const MAX_COLUMN_JSON_NODES: usize = 8192;

fn count_int_provider_nodes(
    provider: HeightProvider,
    depth: usize,
    count: &mut usize,
) {
    if *count > MAX_COLUMN_JSON_NODES {
        return;
    }
    *count += 1;
    // Past the nesting cap validation rejects the
    // provider anyway; stop descending so a cyclic
    // `&'static` chain cannot recurse forever here.
    if depth > MAX_PROVIDER_DEPTH {
        return;
    }
    if let HeightProvider::WeightedList(entries) = provider {
        for &(entry, _) in entries {
            count_int_provider_nodes(entry, depth + 1, count);
            if *count > MAX_COLUMN_JSON_NODES {
                return;
            }
        }
    }
}

fn count_state_provider_nodes(
    provider: &StateProvider,
    depth: usize,
    count: &mut usize,
) {
    if *count > MAX_COLUMN_JSON_NODES {
        return;
    }
    match provider {
        StateProvider::Simple(choice) => {
            *count = count
                .saturating_add(1 + choice.properties.len());
        }
        StateProvider::Weighted(entries) => {
            *count += 1;
            for &(choice, _) in *entries {
                *count = count
                    .saturating_add(1 + choice.properties.len());
                if *count > MAX_COLUMN_JSON_NODES {
                    return;
                }
            }
        }
        StateProvider::RandomizedInt {
            source, values, ..
        } => {
            *count += 1;
            if depth > MAX_PROVIDER_DEPTH {
                return;
            }
            count_int_provider_nodes(*values, depth + 1, count);
            count_state_provider_nodes(source, depth + 1, count);
        }
    }
}

/// Reject a column whose unfolded JSON would exceed
/// [`MAX_COLUMN_JSON_NODES`], counted before validation
/// so the validation and builder walks stay bounded
/// too. Counting itself early-stops past the budget:
/// every layer/entry visited adds at least one node.
fn check_column_json_budget(
    layers: &[ProviderColumnLayer],
    allowed: AllowedPlacement,
) -> Result<(), String> {
    let mut count = match allowed {
        AllowedPlacement::MatchingBlocks(names) => names.len(),
        _ => 0,
    };
    let over_budget = || {
        format!(
            "block column exceeds {MAX_COLUMN_JSON_NODES} \
             JSON nodes"
        )
    };
    if count > MAX_COLUMN_JSON_NODES {
        return Err(over_budget());
    }
    for layer in layers {
        count += 1;
        count_int_provider_nodes(layer.height, 0, &mut count);
        count_state_provider_nodes(&layer.provider, 0, &mut count);
        if count > MAX_COLUMN_JSON_NODES {
            return Err(over_budget());
        }
    }
    Ok(())
}

/// Configured-feature JSON for one provider-typed block
/// column, in the exact shape `BlockColumnFeature::decode`
/// reads (`layers[{height, provider}], direction,
/// allowed_placement, prioritize_tip`). The unfolded
/// node budget is counted first, then validation errors
/// return before any JSON is built; no RNG is touched here.
fn block_column_provider_json(
    layers: &[ProviderColumnLayer],
    direction: ColumnDirection,
    allowed: AllowedPlacement,
    prioritize_tip: bool,
) -> Result<String, String> {
    check_column_json_budget(layers, allowed)?;
    validate_provider_layers(layers, allowed)?;
    use std::fmt::Write as _;
    // One up-front reservation sized to the layer
    // count (live columns emit ~200-700 bytes) instead
    // of growing the buffer by doubling per attempt.
    let mut json = String::with_capacity(
        160 + layers.len() * 192,
    );
    json.push_str(
        "{\"type\":\"minecraft:block_column\",\"layers\":[",
    );
    for (i, layer) in layers.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push_str("{\"height\":");
        push_int_provider_json(&mut json, layer.height);
        json.push_str(",\"provider\":");
        push_state_provider_json(&mut json, &layer.provider);
        json.push('}');
    }
    let _ = write!(
        json,
        "],\"direction\":\"{}\",\"allowed_placement\":",
        direction.as_str()
    );
    push_allowed_json(&mut json, allowed);
    let _ = write!(
        json,
        ",\"prioritize_tip\":{prioritize_tip}}}"
    );
    Ok(json)
}

/// Configured-feature JSON for one tuple-layer block
/// column; delegates to [`block_column_provider_json`]
/// (fixed height = `Constant`, range = `Uniform`, block
/// = `Simple` provider), byte-identical to the previous
/// hand-built shape (pinned by test). The layer-count
/// cap is checked before converting, and conversion
/// fills a stack array instead of collecting a heap
/// `Vec` per placement attempt: previously an
/// over-cap slice was fully copied into a fresh `Vec`
/// before `validate_provider_layers` rejected it, and
/// every live tuple-path attempt paid that allocation
/// on top of the JSON buffer.
fn block_column_json(
    layers: &[ColumnLayer],
    direction: ColumnDirection,
    allowed: AllowedPlacement,
    prioritize_tip: bool,
) -> Result<String, String> {
    if layers.is_empty() {
        return Err(
            "block column needs at least one layer".into(),
        );
    }
    if layers.len() > MAX_LAYERS {
        return Err(format!(
            "block column has {} layers, max {MAX_LAYERS}",
            layers.len()
        ));
    }
    // Dummy fill, overwritten for every input layer
    // below; only `converted[..layers.len()]` is read.
    let mut converted = [ProviderColumnLayer::new(
        HeightProvider::Constant(0),
        StateProvider::Simple(
            StateChoice::with_properties("stone", &[]),
        ),
    ); MAX_LAYERS];
    for (slot, layer) in
        converted.iter_mut().zip(layers.iter())
    {
        let (lo, hi) = layer.height;
        *slot = ProviderColumnLayer::new(
            if lo == hi {
                HeightProvider::Constant(lo)
            } else {
                HeightProvider::Uniform(lo, hi)
            },
            StateProvider::Simple(StateChoice {
                block: layer.block,
                properties: layer.properties,
            }),
        );
    }
    block_column_provider_json(
        &converted[..layers.len()],
        direction,
        allowed,
        prioritize_tip,
    )
}

#[cfg(all(test, feature = "g1-tests"))]
mod column_json_budget_tests {
    use super::*;

    /// `n` allowed names (all `air`; the budget counts
    /// raw names, emission dedupes them), used to pad a
    /// column to an exact node count.
    fn allowed(n: usize) -> AllowedPlacement {
        let names: &'static [&'static str] =
            Box::leak(vec!["air"; n].into_boxed_slice());
        AllowedPlacement::MatchingBlocks(names)
    }

    #[test]
    fn shared_weighted_provider_cannot_unfold_past_budget() {
        // One shared 256-entry weighted provider is
        // within every per-shape cap, but naming it in
        // layer after layer unfolds it into the JSON
        // each time. Per layer here: 1 layer + 1 height
        // + 1 weighted + 256 states = 259 nodes, so 31
        // layers (8029) plus 163 allowed names sits
        // exactly at the budget and builds, one more
        // allowed name rejects, and 32 layers reject
        // even with `True` placement -- with the exact
        // budget error, not any validation error, so a
        // bare `is_err` cannot mask a wrong rejection.
        static ENTRIES: &[(StateChoice, i32)] =
            &[(StateChoice::new("stone"), 1);
                MAX_WEIGHTED_ENTRIES];
        let layer = ProviderColumnLayer::new(
            HeightProvider::Constant(0),
            StateProvider::Weighted(ENTRIES),
        );
        let layers = vec![layer; 31];
        assert!(block_column_provider_json(
            &layers,
            ColumnDirection::Up,
            allowed(163),
            false,
        )
        .is_ok());
        assert_eq!(
            block_column_provider_json(
                &layers,
                ColumnDirection::Up,
                allowed(164),
                false,
            )
            .unwrap_err(),
            format!(
                "block column exceeds \
                 {MAX_COLUMN_JSON_NODES} JSON nodes"
            )
        );
        let layers = vec![layer; 32];
        assert_eq!(
            block_column_provider_json(
                &layers,
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
            )
            .unwrap_err(),
            format!(
                "block column exceeds \
                 {MAX_COLUMN_JSON_NODES} JSON nodes"
            )
        );
        // Properties count too: one layer of 256 states
        // at the 32-property cap is 8451 nodes. The
        // budget is counted before validation, so this
        // rejects as over-budget even though the
        // repeated property key would also fail
        // validation on its own.
        static PROP_ENTRIES: &[(StateChoice, i32)] = &[(
            StateChoice::with_properties(
                "stone",
                &[("a", "1"); MAX_PROPERTIES_PER_LAYER],
            ),
            1,
        ); MAX_WEIGHTED_ENTRIES];
        assert_eq!(
            block_column_provider_json(
                &[ProviderColumnLayer::new(
                    HeightProvider::Constant(0),
                    StateProvider::Weighted(PROP_ENTRIES),
                )],
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
            )
            .unwrap_err(),
            format!(
                "block column exceeds \
                 {MAX_COLUMN_JSON_NODES} JSON nodes"
            )
        );
    }

    #[test]
    fn int_and_randomized_subtrees_count_toward_budget() {
        // The pin above only exercises a weighted
        // *state* provider: dropping either int subtree
        // from the count would still pass it while
        // letting shared providers unfold past the
        // budget in the emitted JSON. Both shapes here
        // sit exactly at the budget and build, and one
        // extra allowed name rejects, so every subtree
        // (and the wrapper node itself) must be counted
        // exactly once.
        //
        // Weighted-list height: per layer 1 layer +
        // (1 list + 256 constants) + 1 simple state =
        // 259 nodes; 31 layers (8029) + 163 allowed
        // names is exactly the budget.
        static HEIGHT_ENTRIES: &[(HeightProvider, i32)] =
            &[(HeightProvider::Constant(1), 1);
                MAX_WEIGHTED_ENTRIES];
        let layers = vec![
            ProviderColumnLayer::new(
                HeightProvider::WeightedList(HEIGHT_ENTRIES),
                StateProvider::Simple(
                    StateChoice::new("stone"),
                ),
            );
            31
        ];
        assert!(block_column_provider_json(
            &layers,
            ColumnDirection::Up,
            allowed(163),
            false,
        )
        .is_ok());
        assert_eq!(
            block_column_provider_json(
                &layers,
                ColumnDirection::Up,
                allowed(164),
                false,
            )
            .unwrap_err(),
            format!(
                "block column exceeds \
                 {MAX_COLUMN_JSON_NODES} JSON nodes"
            )
        );
        // `randomized_int`: per layer 1 layer + 1 height
        // + 1 wrapper + (1 list + 128 constants) values
        // + (1 weighted + 128 states) source = 261
        // nodes; 31 layers (8091) + 101 allowed names
        // is exactly the budget. Omitting the wrapper,
        // the values, or the source each under-counts
        // by >= 31 and would let the +1 column build.
        static VALUE_ENTRIES: &[(HeightProvider, i32)] =
            &[(HeightProvider::Constant(1), 1); 128];
        static SOURCE: StateProvider = StateProvider::Weighted(
            &[(StateChoice::new("stone"), 1); 128],
        );
        let layers = vec![
            ProviderColumnLayer::new(
                HeightProvider::Constant(0),
                StateProvider::RandomizedInt {
                    source: &SOURCE,
                    property: "age",
                    values: HeightProvider::WeightedList(
                        VALUE_ENTRIES,
                    ),
                },
            );
            31
        ];
        assert!(block_column_provider_json(
            &layers,
            ColumnDirection::Up,
            allowed(101),
            false,
        )
        .is_ok());
        assert_eq!(
            block_column_provider_json(
                &layers,
                ColumnDirection::Up,
                allowed(102),
                false,
            )
            .unwrap_err(),
            format!(
                "block column exceeds \
                 {MAX_COLUMN_JSON_NODES} JSON nodes"
            )
        );
    }
}

/// Sample a `HeightProvider` exactly as vendored
/// `IntProvider::sample` does (same draws, same order),
/// for the `randomized_int` compensation in
/// [`finish_column_outcome`]. Call only on a validated
/// provider (bounds within the wrapper caps, positive
/// weighted total), so every `next_int_bound` argument
/// is positive and no span overflows.
fn sample_int_provider(
    provider: HeightProvider,
    rng: &mut LegacyRandom,
) -> i32 {
    match provider {
        HeightProvider::Constant(value) => value,
        HeightProvider::Uniform(lo, hi) => {
            lo + rng.next_int_bound_panic(hi - lo + 1)
        }
        HeightProvider::BiasedToBottom(lo, hi) => {
            let value = rng.next_int_bound_panic(hi - lo + 1);
            lo + rng.next_int_bound_panic(value + 1)
        }
        HeightProvider::VeryBiasedToBottom(lo, hi) => {
            let value = rng.next_int_bound_panic(hi - lo + 1);
            let value = rng.next_int_bound_panic(value + 1);
            lo + rng.next_int_bound_panic(value + 1)
        }
        HeightProvider::Trapezoid { min, max, plateau } => {
            if plateau == 0 && max == min.wrapping_neg() {
                let left = rng.next_int_bound_panic(max + 1);
                let right = rng.next_int_bound_panic(max + 1);
                return left - right;
            }
            let range = max - min;
            if plateau == range {
                return min + rng.next_int_bound_panic(range + 1);
            }
            let slope = (range - plateau) / 2;
            let middle = range - slope;
            min + rng.next_int_bound_panic(middle + 1)
                + rng.next_int_bound_panic(slope + 1)
        }
        HeightProvider::WeightedList(entries) => {
            // Vendored weighted sample: one bounded draw
            // over the total weight, cumulative partition
            // (zero-weight entries are never picked), then
            // the picked entry samples itself.
            let total: i32 =
                entries.iter().map(|&(_, weight)| weight).sum();
            let mut index = rng.next_int_bound_panic(total);
            for &(entry, weight) in entries {
                if index < weight {
                    return sample_int_provider(entry, rng);
                }
                index -= weight;
            }
            unreachable!("validated weighted list total")
        }
    }
}

/// Whether `provider` can actually sample `value`.
/// `HeightProvider::bounds` is the wrong test here: it
/// folds every weighted entry, including zero-weight
/// ones sampling can never pick, and it reports one
/// interval, so a value in a gap between disjoint
/// weighted entries (`[(20, w1), (23, w1)]` reporting
/// `20..=23`) also looks sampled. Either shape let a
/// palette-default / never-drawn `randomized_int`
/// value pass `finish_column_outcome`'s kept check
/// with no draw. Scalar shapes sample their whole
/// bounds interval (trapezoid included: its two
/// bounded draws sum over a contiguous range), so
/// only the weighted recursion needs the weight and
/// gap checks. Call only on a validated provider, so
/// nesting is bounded.
fn provider_can_sample(
    provider: HeightProvider,
    value: i32,
) -> bool {
    match provider {
        HeightProvider::WeightedList(entries) => {
            entries.iter().any(|&(entry, weight)| {
                weight > 0
                    && provider_can_sample(entry, value)
            })
        }
        _ => {
            let (lo, hi) = provider.bounds();
            (lo..=hi).contains(&value)
        }
    }
}

/// Intern a drawn integer property value as the
/// `&'static str` cell properties carry. One leak per
/// distinct value ever drawn; validated `randomized_int`
/// values are capped to `+-MAX_TOTAL_HEIGHT`, so the
/// cache is bounded by that range, not by placements.
fn intern_int_property_value(value: i32) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<i32, &'static str>>> =
        OnceLock::new();
    let cache =
        CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .expect("int property value cache poisoned");
    if let Some(&text) = cache.get(&value) {
        return text;
    }
    let text: &'static str =
        Box::leak(value.to_string().into_boxed_str());
    cache.insert(value, text);
    text
}

/// Leaf states a provider can write (through any
/// `randomized_int` wrappers).
fn provider_leaf_choices<'a>(
    provider: &'a StateProvider,
    out: &mut Vec<&'a StateChoice>,
) {
    match provider {
        StateProvider::Simple(choice) => out.push(choice),
        StateProvider::Weighted(entries) => {
            out.extend(entries.iter().map(|(choice, _)| choice));
        }
        StateProvider::RandomizedInt { source, .. } => {
            provider_leaf_choices(source, out);
        }
    }
}

/// Every `randomized_int` node in a provider, with the
/// short block names its source can write.
fn provider_randomized_nodes(
    provider: &StateProvider,
    out: &mut Vec<(
        Vec<&'static str>,
        &'static str,
        HeightProvider,
    )>,
) {
    if let StateProvider::RandomizedInt {
        source,
        property,
        values,
    } = provider
    {
        let mut leaves = Vec::new();
        provider_leaf_choices(source, &mut leaves);
        let names = leaves
            .iter()
            .map(|choice| short_name_or_raw(choice.block))
            .collect();
        out.push((names, property, *values));
        provider_randomized_nodes(source, out);
    }
}

/// Finish a raw column outcome before any caller sees
/// it. Three adapter gaps are closed here, in this
/// file, because the entries below are the only column
/// path and their contract is what callers/tests pin:
///
/// * `placed` is recomputed from the cells. Vendored
///   `place` returns `Ok(true)` even when a blocker at
///   `origin + step` truncated the column to zero cells;
///   no caller may read that as a placed column (the
///   down/horizontal pins require `placed == !cells
///   .is_empty()` on the raw entries too, not only on
///   presets).
/// * Palette-default properties the layers never set
///   are stripped: the features palette reports the
///   full Java state, so a plain `sugar_cane` layer
///   came back carrying `age=0` (and `pointed_dripstone`
///   a default `waterlogged`), which stamps as an
///   explicit state instead of the default. Only keys
///   some layer actually sets for that block name —
///   choice properties plus `randomized_int` property
///   names — survive.
/// * A `randomized_int` property missing entirely, or
///   still holding a value its provider cannot sample
///   (outside the sampled support — zero-weight and
///   disjoint weighted entries do not widen it; see
///   `provider_can_sample` — or unparseable), was
///   never drawn:
///   Horizon's provider silently keeps the source state
///   (and draws nothing) when the integer property is
///   not bound in the features palette bindings, which
///   is how kelp/cave-vine/weeping-vine heads all came
///   back `age=0`. Draw it here, per written cell in
///   write order, with vendored sampling — the draw
///   Horizon would have made at that write, so the RNG
///   stream matches a correctly bound provider. The
///   guard is the samplability check itself: once the
///   bindings bind the property, drawn values are
///   samplable and this draws nothing extra. A missing
///   property is drawn and inserted only when every
///   leaf the provider can write is this cell's block
///   (kelp/cave-vine/weeping-vine heads): if upstream
///   strips the palette-default `age=0` instead of
///   reporting it, the head must still carry the drawn
///   age, never fall back to the default 0 at stamp
///   time; a multi-block weighted source leaves a
///   missing property alone, since not every leaf
///   carries it. Names match on the short form, so a
///   `minecraft:kelp` head (the spelling remap and
///   the kelp clip finish accept) draws exactly like
///   `kelp`; only a canonical samplable spelling is
///   left untouched with no draw (`020`/`+21` parse
///   as samplable but match no Java state, so they
///   redraw), and duplicate entries collapse to the
///   first canonical samplable one, else the single
///   drawn value. (A provider that can sample the
///   palette default cannot be told apart from a
///   legitimate default draw when the property is
///   present, and is left alone; every live preset's
///   age bounds exclude the default 0.)
fn finish_column_outcome(
    mut outcome: HorizonFeatureOutcome,
    layer_names: &[&'static str],
    allowed_keys: &[(&'static str, &'static str)],
    randomized: &[(
        Vec<&'static str>,
        &'static str,
        HeightProvider,
    )],
    rng: &mut LegacyRandom,
) -> HorizonFeatureOutcome {
    for cell in &mut outcome.cells {
        // Provider/layer names are short forms; the
        // outcome may carry the `minecraft:` spelling
        // remap accepts, which must not skip the draw
        // (or the palette-default strip) below.
        let short_name = strip_minecraft_prefix(cell.name);
        for (names, property, values) in randomized {
            if !names.contains(&short_name) {
                continue;
            }
            // First canonical samplable value wins and
            // consumes no RNG; missing, unparseable,
            // unsamplable (zero-weight / gap values
            // included) and non-canonical (`020`,
            // `+21`) values were never drawn.
            let kept = cell.properties.iter().find_map(
                |&(key, value)| {
                    (key == *property
                        && value.parse::<i32>().is_ok_and(
                            |parsed| {
                                provider_can_sample(
                                    *values, parsed,
                                ) && value
                                    == parsed.to_string()
                            },
                        ))
                    .then_some(value)
                },
            );
            let slot = cell
                .properties
                .iter()
                .position(|(key, _)| key == property);
            let value = match (kept, slot) {
                (Some(value), _) => value,
                (None, Some(_)) => {
                    intern_int_property_value(
                        sample_int_provider(*values, rng),
                    )
                }
                (None, None)
                    if names
                        .iter()
                        .all(|name| *name == short_name) =>
                {
                    cell.properties.push((
                        *property,
                        intern_int_property_value(
                            sample_int_provider(*values, rng),
                        ),
                    ));
                    continue;
                }
                (None, None) => continue,
            };
            // Collapse duplicate entries onto the
            // first slot: one property, the kept or
            // single drawn value, never a second age
            // for remap to reject whole.
            let mut seen = false;
            cell.properties.retain(|(key, _)| {
                if key != property {
                    return true;
                }
                let first = !seen;
                seen = true;
                first
            });
            let index = cell
                .properties
                .iter()
                .position(|(key, _)| key == property)
                .expect("slot checked above");
            cell.properties[index].1 = value;
        }
        if layer_names.contains(&short_name) {
            cell.properties.retain(|(key, _)| {
                allowed_keys.contains(&(short_name, *key))
            });
        }
    }
    normalized(outcome)
}

/// Run Horizon's block column at `origin` (the first cell
/// written; see module doc for the scan offset) through the
/// features wrapper, overworld bounds. Invalid inputs error
/// before any RNG draw; a block outside the features
/// palette errors from Horizon's decode.
fn horizon_block_column_cells(
    layers: &[ColumnLayer],
    direction: ColumnDirection,
    allowed: AllowedPlacement,
    prioritize_tip: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json =
        block_column_json(layers, direction, allowed, prioritize_tip)?;
    let outcome =
        horizon_configured_feature_cells(&json, origin, rng, block)?;
    Ok(finish_tuple_outcome(layers, outcome, rng))
}

/// [`finish_column_outcome`] for tuple layers: the
/// only keys a layer sets are its explicit properties.
fn finish_tuple_outcome(
    layers: &[ColumnLayer],
    outcome: HorizonFeatureOutcome,
    rng: &mut LegacyRandom,
) -> HorizonFeatureOutcome {
    let allowed_keys: Vec<(&'static str, &'static str)> = layers
        .iter()
        .flat_map(|layer| {
            let name = short_name_or_raw(layer.block);
            layer
                .properties
                .iter()
                .map(move |&(key, _)| (name, key))
        })
        .collect();
    let layer_names: Vec<&'static str> = layers
        .iter()
        .map(|layer| short_name_or_raw(layer.block))
        .collect();
    finish_column_outcome(
        outcome,
        &layer_names,
        &allowed_keys,
        &[],
        rng,
    )
}

/// `horizon_block_column_cells` with explicit dimension
/// bounds, sea level and world seed (nether/end callers).
#[allow(clippy::too_many_arguments)]
pub(crate) fn horizon_block_column_cells_in(
    layers: &[ColumnLayer],
    direction: ColumnDirection,
    allowed: AllowedPlacement,
    prioritize_tip: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let json =
        block_column_json(layers, direction, allowed, prioritize_tip)?;
    let outcome = horizon_configured_feature_cells_in(
        &json, origin, rng, block, height, min_y, max_y,
        sea_level, world_seed,
    )?;
    Ok(finish_tuple_outcome(layers, outcome, rng))
}

/// Provider-typed column entry: weighted/biased/
/// trapezoid heights and weighted / `randomized_int`
/// providers through the same Horizon decode + place
/// path, with explicit dimension bounds, sea level and
/// world seed. Invalid inputs error before any RNG
/// draw. Live callers: `live48::vines::cave_vine_output`
/// with [`CAVE_VINE_LAYERS`] and [`kelp_cells`] with
/// `KELP_LAYERS` (module doc).
#[allow(clippy::too_many_arguments)]
pub(crate) fn horizon_block_column_provider_cells_in(
    layers: &[ProviderColumnLayer],
    direction: ColumnDirection,
    allowed: AllowedPlacement,
    prioritize_tip: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let json = block_column_provider_json(
        layers, direction, allowed, prioritize_tip,
    )?;
    let outcome = horizon_configured_feature_cells_in(
        &json, origin, rng, block, height, min_y, max_y,
        sea_level, world_seed,
    )?;
    let mut layer_names: Vec<&'static str> = Vec::new();
    let mut allowed_keys: Vec<(&'static str, &'static str)> =
        Vec::new();
    let mut randomized = Vec::new();
    for layer in layers {
        let mut leaves = Vec::new();
        provider_leaf_choices(&layer.provider, &mut leaves);
        for choice in leaves {
            let name = short_name_or_raw(choice.block);
            layer_names.push(name);
            allowed_keys.extend(
                choice
                    .properties
                    .iter()
                    .map(|&(key, _)| (name, key)),
            );
        }
        provider_randomized_nodes(&layer.provider, &mut randomized);
    }
    for (names, property, _) in &randomized {
        allowed_keys.extend(
            names.iter().map(|&name| (name, *property)),
        );
    }
    Ok(finish_column_outcome(
        outcome,
        &layer_names,
        &allowed_keys,
        &randomized,
        rng,
    ))
}

#[cfg(all(test, feature = "g1-tests"))]
mod provider_json_tests {
    use super::*;

    #[test]
    fn provider_arms_emit_exact_vendored_json() {
        // Byte-exact pin for the provider arms the
        // cave-vine exact test does not cover (biased /
        // very-biased / trapezoid heights, weighted
        // states, a weighted-list `randomized_int`
        // value with a retained zero-weight entry, and
        // allowed-name dedupe), so the allocation-free
        // `write!` builders cannot drift a field name
        // or separator from Horizon's decode table.
        static HEAD: StateProvider = StateProvider::Simple(
            StateChoice::with_properties(
                "cave_vines",
                &[("berries", "true")],
            ),
        );
        static WEIGHTED_STATES: &[(StateChoice, i32)] = &[
            (StateChoice::new("stone"), 3),
            (StateChoice::new("dirt"), 1),
        ];
        let json = block_column_provider_json(
            &[
                ProviderColumnLayer::new(
                    HeightProvider::BiasedToBottom(0, 2),
                    StateProvider::Weighted(WEIGHTED_STATES),
                ),
                ProviderColumnLayer::new(
                    HeightProvider::VeryBiasedToBottom(1, 3),
                    StateProvider::Simple(
                        StateChoice::with_properties(
                            "pointed_dripstone",
                            &[("vertical_direction", "down")],
                        ),
                    ),
                ),
                ProviderColumnLayer::new(
                    HeightProvider::Trapezoid {
                        min: 0,
                        max: 4,
                        plateau: 2,
                    },
                    StateProvider::RandomizedInt {
                        source: &HEAD,
                        property: "age",
                        values: HeightProvider::WeightedList(&[
                            (HeightProvider::Uniform(17, 26), 1),
                            (HeightProvider::Constant(25), 0),
                        ]),
                    },
                ),
            ],
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&[
                "air",
                "minecraft:air",
                "cave_air",
            ]),
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:biased_to_bottom\",\
             \"min_inclusive\":0,\"max_inclusive\":2},\
             \"provider\":{\"type\":\"minecraft:weighted\",\
             \"entries\":[\
             {\"data\":{\"id\":\"minecraft:stone\"},\"weight\":3},\
             {\"data\":{\"id\":\"minecraft:dirt\"},\"weight\":1}]}},\
             {\"height\":{\
             \"type\":\"minecraft:very_biased_to_bottom\",\
             \"min_inclusive\":1,\"max_inclusive\":3},\
             \"provider\":{\"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:pointed_dripstone\",\"properties\":\
             {\"vertical_direction\":\"down\"}}}},\
             {\"height\":{\"type\":\"minecraft:trapezoid\",\
             \"min\":0,\"max\":4,\"plateau\":2},\
             \"provider\":{\"type\":\"minecraft:randomized_int\",\
             \"source\":{\"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:cave_vines\",\"properties\":\
             {\"berries\":\"true\"}}},\"property\":\"age\",\
             \"values\":{\"type\":\"minecraft:weighted_list\",\
             \"distribution\":[\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":17,\"max_inclusive\":26},\
             \"weight\":1},{\"data\":25,\"weight\":0}]}}}],\
             \"direction\":\"down\",\"allowed_placement\":\
             {\"type\":\"minecraft:matching_blocks\",\"blocks\":[\
             \"minecraft:air\",\"minecraft:cave_air\"]},\
             \"prioritize_tip\":true}"
        );
        // Multi-property states and interleaved
        // allowed-name duplicates: every other exact
        // pin carries at most one property and only
        // adjacent duplicates, so a missing separator
        // between properties, property reordering, a
        // doubled `minecraft:` prefix on an already
        // namespaced block, or dedupe that keeps the
        // last (not first-seen) position would pass
        // them all. First-seen order here is
        // cave_air then air.
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::Constant(1),
                StateProvider::Simple(
                    StateChoice::with_properties(
                        "minecraft:pointed_dripstone",
                        &[
                            ("vertical_direction", "up"),
                            ("thickness", "tip"),
                            ("waterlogged", "false"),
                        ],
                    ),
                ),
            )],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&[
                "cave_air",
                "minecraft:air",
                "air",
                "minecraft:cave_air",
            ]),
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:pointed_dripstone\",\
             \"properties\":{\
             \"vertical_direction\":\"up\",\
             \"thickness\":\"tip\",\
             \"waterlogged\":\"false\"}}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\"blocks\":[\
             \"minecraft:cave_air\",\"minecraft:air\"]},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn tuple_layer_count_caps_reject_before_conversion() {
        // Empty and over-cap tuple slices reject with
        // the same errors `validate_provider_layers`
        // gives the provider path; the tuple path now
        // checks the count before converting, so an
        // over-cap slice is never copied first. The
        // at-cap boundary building OK is pinned by
        // `input_size_caps_error_before_any_rng_draw`.
        assert_eq!(
            block_column_json(
                &[],
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
            )
            .unwrap_err(),
            "block column needs at least one layer"
        );
        let many = vec![
            ColumnLayer::new((1, 1), "stone");
            MAX_LAYERS + 1
        ];
        assert_eq!(
            block_column_json(
                &many,
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
            )
            .unwrap_err(),
            format!(
                "block column has {} layers, \
                 max {MAX_LAYERS}",
                MAX_LAYERS + 1
            )
        );
    }

    #[test]
    fn weighted_entries_carry_properties_and_allowed_arms_exact() {
        // The exact pins above carry properties only on
        // `simple` states and allowed placement only as
        // `matching_blocks`: a weighted entry dropping
        // its properties (or emitting them after
        // `weight`), and a drifted `minecraft:true` /
        // `minecraft:replaceable` type name, would pass
        // them all and only fail at Horizon decode.
        // Horizontal direction names ride along here
        // too (test-only variants, decode table only).
        static WEIGHTED_STATES: &[(StateChoice, i32)] = &[
            (
                StateChoice::with_properties(
                    "minecraft:pointed_dripstone",
                    &[
                        ("vertical_direction", "down"),
                        ("thickness", "tip"),
                    ],
                ),
                2,
            ),
            (
                StateChoice::with_properties(
                    "cave_vines",
                    &[("berries", "false")],
                ),
                1,
            ),
        ];
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::Uniform(1, 3),
                StateProvider::Weighted(WEIGHTED_STATES),
            )],
            ColumnDirection::East,
            AllowedPlacement::True,
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":1,\"max_inclusive\":3},\
             \"provider\":{\"type\":\"minecraft:weighted\",\
             \"entries\":[\
             {\"data\":{\"id\":\"minecraft:pointed_dripstone\",\
             \"properties\":{\"vertical_direction\":\"down\",\
             \"thickness\":\"tip\"}},\"weight\":2},\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":1}]}}],\
             \"direction\":\"east\",\"allowed_placement\":\
             {\"type\":\"minecraft:true\"},\
             \"prioritize_tip\":true}"
        );
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::Constant(1),
                StateProvider::Simple(
                    StateChoice::new("stone"),
                ),
            )],
            ColumnDirection::Up,
            AllowedPlacement::Replaceable,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:stone\"}}}],\
             \"direction\":\"up\",\"allowed_placement\":\
             {\"type\":\"minecraft:replaceable\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn randomized_int_over_weighted_and_nested_sources_exact() {
        // The exact pins above only randomize over a
        // `simple` source, but the live cave-vine tip
        // randomizes `age` over a `weighted` source:
        // a builder that flattened the source to its
        // first entry (or emitted `property`/`values`
        // inside it) would pass every simple-source
        // pin while changing which state Horizon
        // samples. Nested `randomized_int` (allowed
        // by validation's depth budget) pins the
        // recursion closing each level's braces in
        // order.
        static WEIGHTED: StateProvider =
            StateProvider::Weighted(&[
                (
                    StateChoice::with_properties(
                        "cave_vines",
                        &[("berries", "false")],
                    ),
                    4,
                ),
                (
                    StateChoice::with_properties(
                        "cave_vines",
                        &[("berries", "true")],
                    ),
                    1,
                ),
            ]);
        static SIMPLE: StateProvider = StateProvider::Simple(
            StateChoice::new("stone"),
        );
        static INNER: StateProvider =
            StateProvider::RandomizedInt {
                source: &SIMPLE,
                property: "level",
                values: HeightProvider::Constant(2),
            };
        let json = block_column_provider_json(
            &[
                ProviderColumnLayer::new(
                    HeightProvider::Constant(1),
                    StateProvider::RandomizedInt {
                        source: &WEIGHTED,
                        property: "age",
                        values: HeightProvider::Uniform(0, 25),
                    },
                ),
                ProviderColumnLayer::new(
                    HeightProvider::Constant(1),
                    StateProvider::RandomizedInt {
                        source: &INNER,
                        property: "age",
                        values: HeightProvider::Constant(7),
                    },
                ),
            ],
            ColumnDirection::Down,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\"source\":{\
             \"type\":\"minecraft:weighted\",\"entries\":[\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":4},\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"true\"}},\
             \"weight\":1}]},\"property\":\"age\",\"values\":{\
             \"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0,\"max_inclusive\":25}}},\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\"source\":{\
             \"type\":\"minecraft:randomized_int\",\"source\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:stone\"}},\
             \"property\":\"level\",\"values\":2},\
             \"property\":\"age\",\"values\":7}}],\
             \"direction\":\"down\",\"allowed_placement\":\
             {\"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn nested_weighted_height_and_zero_layer_exact() {
        // Flat weighted-list heights are pinned by the
        // cave-vine preset pin, but a weighted list
        // nested inside another (valid within the
        // depth/node budget) recurses through
        // `push_int_provider_json`: a builder closing
        // the inner `distribution` after the outer
        // entry's `weight`, or flattening the nest,
        // would pass every flat pin while Horizon
        // sampled a different height tree. The
        // zero-height layer and the explicitly empty
        // property list ride along: `height:0` must
        // stay a bare constant (not an omitted layer)
        // and empty properties must omit the
        // `properties` object entirely, as the live
        // kelp layers' `&[]` states rely on.
        let json = block_column_provider_json(
            &[
                ProviderColumnLayer::new(
                    HeightProvider::WeightedList(&[
                        (
                            HeightProvider::WeightedList(&[
                                (HeightProvider::Constant(2), 1),
                                (
                                    HeightProvider::Uniform(3, 4),
                                    2,
                                ),
                            ]),
                            3,
                        ),
                        (HeightProvider::Constant(0), 1),
                    ]),
                    StateProvider::Simple(
                        StateChoice::with_properties(
                            "stone",
                            &[],
                        ),
                    ),
                ),
                ProviderColumnLayer::new(
                    HeightProvider::Constant(0),
                    StateProvider::Simple(
                        StateChoice::new("dirt"),
                    ),
                ),
            ],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:weighted_list\",\
             \"distribution\":[{\"data\":{\
             \"type\":\"minecraft:weighted_list\",\
             \"distribution\":[{\"data\":2,\"weight\":1},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":3,\"max_inclusive\":4},\
             \"weight\":2}]},\"weight\":3},\
             {\"data\":0,\"weight\":1}]},\"provider\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:stone\"}}},\
             {\"height\":0,\"provider\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:dirt\"}}}],\
             \"direction\":\"up\",\"allowed_placement\":\
             {\"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn weighted_height_distribution_shapes_exact() {
        // Every HeightProvider shape as a weighted-
        // distribution entry in one exact JSON pin:
        // constant (zero-weight, retained first --
        // previously only pinned inside
        // `randomized_int` values, so a height builder
        // filtering zero-weight entries would pass),
        // uniform, biased, very-biased, trapezoid,
        // and a nested weighted list. The recursion
        // must emit each entry's own type name and
        // field spelling inside `data`, in entry
        // order with its weight, not flatten entries
        // to constants/uniforms: a swapped biased arm
        // or a trapezoid emitting `min_inclusive`
        // inside a distribution would pass every
        // top-level pin while Horizon sampled a
        // different height distribution.
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::WeightedList(&[
                    (HeightProvider::Constant(6), 0),
                    (HeightProvider::Uniform(0, 3), 5),
                    (HeightProvider::BiasedToBottom(0, 2), 3),
                    (
                        HeightProvider::VeryBiasedToBottom(1, 4),
                        2,
                    ),
                    (
                        HeightProvider::Trapezoid {
                            min: 1,
                            max: 5,
                            plateau: 2,
                        },
                        1,
                    ),
                    (
                        HeightProvider::WeightedList(&[
                            (HeightProvider::Constant(2), 1),
                            (
                                HeightProvider::Uniform(3, 4),
                                2,
                            ),
                        ]),
                        4,
                    ),
                ]),
                StateProvider::Simple(
                    StateChoice::new("stone"),
                ),
            )],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:weighted_list\",\
             \"distribution\":[\
             {\"data\":6,\"weight\":0},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0,\"max_inclusive\":3},\
             \"weight\":5},\
             {\"data\":{\"type\":\"minecraft:biased_to_bottom\",\
             \"min_inclusive\":0,\"max_inclusive\":2},\
             \"weight\":3},\
             {\"data\":{\
             \"type\":\"minecraft:very_biased_to_bottom\",\
             \"min_inclusive\":1,\"max_inclusive\":4},\
             \"weight\":2},\
             {\"data\":{\"type\":\"minecraft:trapezoid\",\
             \"min\":1,\"max\":5,\"plateau\":2},\
             \"weight\":1},\
             {\"data\":{\
             \"type\":\"minecraft:weighted_list\",\
             \"distribution\":[{\"data\":2,\"weight\":1},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":3,\"max_inclusive\":4},\
             \"weight\":2}]},\"weight\":4}]},\"provider\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:stone\"}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn weighted_height_duplicate_entries_and_values_distribution_exact() {
        // The shape pin above uses only distinct
        // distribution entries, so a builder that
        // deduplicated, merged, or sorted entries
        // would pass it while changing the cumulative
        // partition Horizon samples from (merging the
        // non-adjacent duplicates below reorders the
        // pick mapping; dropping the zero-weight
        // duplicate changes the emitted tree). Entry
        // order, duplicates, a multi-digit weight,
        // and the zero-weight tail must survive
        // verbatim. The same distribution shape as
        // `randomized_int` values (previously pinned
        // there only with uniform/constant entries)
        // pins biased/trapezoid spellings and a
        // duplicate entry inside `values`, where the
        // closing braces differ from a layer height.
        static HEAD: StateProvider = StateProvider::Simple(
            StateChoice::with_properties(
                "cave_vines",
                &[("berries", "false")],
            ),
        );
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::WeightedList(&[
                    (HeightProvider::Constant(2), 1),
                    (HeightProvider::Uniform(3, 4), 1234567),
                    (HeightProvider::Constant(2), 3),
                    (HeightProvider::Uniform(3, 4), 0),
                ]),
                StateProvider::RandomizedInt {
                    source: &HEAD,
                    property: "age",
                    values: HeightProvider::WeightedList(&[
                        (
                            HeightProvider::BiasedToBottom(
                                17, 25,
                            ),
                            2,
                        ),
                        (
                            HeightProvider::Trapezoid {
                                min: 17,
                                max: 25,
                                plateau: 0,
                            },
                            1,
                        ),
                        (
                            HeightProvider::BiasedToBottom(
                                17, 25,
                            ),
                            5,
                        ),
                    ]),
                },
            )],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:weighted_list\",\
             \"distribution\":[\
             {\"data\":2,\"weight\":1},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":3,\"max_inclusive\":4},\
             \"weight\":1234567},\
             {\"data\":2,\"weight\":3},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":3,\"max_inclusive\":4},\
             \"weight\":0}]},\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\"source\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:cave_vines\",\"properties\":{\
             \"berries\":\"false\"}}},\"property\":\"age\",\
             \"values\":{\"type\":\"minecraft:weighted_list\",\
             \"distribution\":[\
             {\"data\":{\"type\":\"minecraft:biased_to_bottom\",\
             \"min_inclusive\":17,\"max_inclusive\":25},\
             \"weight\":2},\
             {\"data\":{\"type\":\"minecraft:trapezoid\",\
             \"min\":17,\"max\":25,\"plateau\":0},\
             \"weight\":1},\
             {\"data\":{\"type\":\"minecraft:biased_to_bottom\",\
             \"min_inclusive\":17,\"max_inclusive\":25},\
             \"weight\":5}]}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn weighted_state_duplicate_entries_retained_order_zero_weight_exact() {
        // The duplicate pin above covers only the
        // weighted-list *height* builder; the weighted
        // *state* builder is a separate loop, so a
        // state-side dedupe/merge/sort (or zero-weight
        // filter) would pass it while changing the
        // cumulative partition Horizon samples from.
        // Non-adjacent duplicates must survive in
        // entry order with their own weights, a
        // duplicate that only becomes identical after
        // `minecraft:` normalization must not collapse
        // with its unprefixed twin, and a zero-weight
        // duplicate stays in position (retained, not
        // dropped or moved to the tail) with a
        // positive entry after it.
        static WEIGHTED_STATES: &[(StateChoice, i32)] = &[
            (
                StateChoice::with_properties(
                    "cave_vines",
                    &[("berries", "false")],
                ),
                2,
            ),
            (StateChoice::new("dirt"), 1),
            (
                StateChoice::with_properties(
                    "minecraft:cave_vines",
                    &[("berries", "false")],
                ),
                3,
            ),
            (
                StateChoice::with_properties(
                    "cave_vines",
                    &[("berries", "false")],
                ),
                0,
            ),
            (StateChoice::new("dirt"), 4),
        ];
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::Constant(1),
                StateProvider::Weighted(WEIGHTED_STATES),
            )],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:weighted\",\"entries\":[\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":2},\
             {\"data\":{\"id\":\"minecraft:dirt\"},\
             \"weight\":1},\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":3},\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":0},\
             {\"data\":{\"id\":\"minecraft:dirt\"},\
             \"weight\":4}]}}],\
             \"direction\":\"up\",\"allowed_placement\":\
             {\"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn weighted_height_adjacent_exact_and_nested_duplicates_exact() {
        // The duplicate pin above repeats providers
        // only non-adjacently and always with a
        // different weight, so an adjacent-exact
        // `dedup()` (or a merge keyed on the whole
        // `(provider, weight)` entry) would pass it
        // while halving those entries' share of the
        // cumulative partition Horizon samples from.
        // Pin the shapes it cannot see: adjacent
        // exact duplicates at the top level, inside
        // a nested weighted list, and of the nested
        // list itself, plus adjacent exact duplicates
        // in `randomized_int` values. Every entry
        // must survive verbatim, in order, with its
        // own weight -- no dedupe, merge, or sort at
        // any nesting level or in either position.
        static HEAD: StateProvider = StateProvider::Simple(
            StateChoice::with_properties(
                "cave_vines",
                &[("berries", "false")],
            ),
        );
        const NESTED: HeightProvider =
            HeightProvider::WeightedList(&[
                (HeightProvider::Uniform(1, 2), 2),
                (HeightProvider::Uniform(1, 2), 2),
                (HeightProvider::Constant(0), 1),
            ]);
        let json = block_column_provider_json(
            &[ProviderColumnLayer::new(
                HeightProvider::WeightedList(&[
                    (HeightProvider::Constant(2), 3),
                    (HeightProvider::Constant(2), 3),
                    (NESTED, 4),
                    (NESTED, 4),
                    (HeightProvider::Constant(2), 3),
                ]),
                StateProvider::RandomizedInt {
                    source: &HEAD,
                    property: "age",
                    values: HeightProvider::WeightedList(&[
                        (HeightProvider::Constant(17), 2),
                        (HeightProvider::Constant(17), 2),
                        (HeightProvider::Uniform(17, 25), 1),
                        (HeightProvider::Uniform(17, 25), 1),
                    ]),
                },
            )],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[{\"heig\
             ht\":{\"type\":\"minecraft:weighted_list\",\"distributio\
             n\":[{\"data\":2,\"weight\":3},{\"data\":2,\"weight\":3}\
             ,{\"data\":{\"type\":\"minecraft:weighted_list\",\"distr\
             ibution\":[{\"data\":{\"type\":\"minecraft:uniform\",\"m\
             in_inclusive\":1,\"max_inclusive\":2},\"weight\":2},{\"d\
             ata\":{\"type\":\"minecraft:uniform\",\"min_inclusive\":\
             1,\"max_inclusive\":2},\"weight\":2},{\"data\":0,\"weigh\
             t\":1}]},\"weight\":4},{\"data\":{\"type\":\"minecraft:w\
             eighted_list\",\"distribution\":[{\"data\":{\"type\":\"m\
             inecraft:uniform\",\"min_inclusive\":1,\"max_inclusive\"\
             :2},\"weight\":2},{\"data\":{\"type\":\"minecraft:unifor\
             m\",\"min_inclusive\":1,\"max_inclusive\":2},\"weight\":\
             2},{\"data\":0,\"weight\":1}]},\"weight\":4},{\"data\":2\
             ,\"weight\":3}]},\"provider\":{\"type\":\"minecraft:rand\
             omized_int\",\"source\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:cave_vines\",\"properties\
             \":{\"berries\":\"false\"}}},\"property\":\"age\",\"valu\
             es\":{\"type\":\"minecraft:weighted_list\",\"distributio\
             n\":[{\"data\":17,\"weight\":2},{\"data\":17,\"weight\":\
             2},{\"data\":{\"type\":\"minecraft:uniform\",\"min_inclu\
             sive\":17,\"max_inclusive\":25},\"weight\":1},{\"data\":\
             {\"type\":\"minecraft:uniform\",\"min_inclusive\":17,\"m\
             ax_inclusive\":25},\"weight\":1}]}}}],\"direction\":\"up\
             \",\"allowed_placement\":{\"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
        // Counts restate the pin per duplicate shape,
        // so a failure names which level collapsed:
        // top-level exact pair plus its later repeat,
        // the nested list emitted twice, its inner
        // exact pair in each copy, and both adjacent
        // exact pairs inside `values`.
        assert_eq!(
            json.matches("{\"data\":2,\"weight\":3}").count(),
            3
        );
        assert_eq!(
            json.matches("\"weight\":4}").count(),
            2
        );
        assert_eq!(
            json.matches(
                "{\"data\":{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":1,\"max_inclusive\":2},\
                 \"weight\":2}"
            )
            .count(),
            4
        );
        assert_eq!(
            json.matches("{\"data\":17,\"weight\":2}").count(),
            2
        );
        assert_eq!(
            json.matches(
                "{\"data\":{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":17,\"max_inclusive\":25},\
                 \"weight\":1}"
            )
            .count(),
            2
        );
    }

}

// ---- Live presets (worldgen callers, module doc) --------
//
// Heights mirror the local `src/worldgen.rs` loops they
// replace (read 2026-12-16, not invented vanilla numbers):
// kelp total height 1..=11 is the transcribed
// vanilla block-column layering (body uniform
// 0..=10 plus the tip; not a cap -- the caps are
// the sea-level clip, obstruction truncation and
// caller snapshot extent, none of which sizes the
// draw; see `KELP_BODY_HEIGHT`),
// cactus /
// sugar cane `1..randint(2,4)`
// = 1..=3. Cactus height is UNIFIED across biomes
// (supervisor defect, 2026-12-16): the BDS desert and
// mesa surface rules both place the same terminal
// `minecraft:cactus_feature`, so desert 1..=3 vs
// badlands fixed 2 (the deleted badlands loop's
// `1..3`, a constant with NO height draw where desert
// drew) contradicted that shared feature and made the
// RNG streams asymmetric. Both presets now share the
// one [`CACTUS_HEIGHT`] uniform 1..=3 draw — same
// distribution, same RNG draws per attempt (pinned by
// test below). Caller verified unified too:
// `worldgen::decorate_cactus` is the single entry for
// both biomes, snapshots obstruction to origin+3 for
// both, and calls `cactus_cells` — no per-biome height
// or snapshot split remains in production.
// `badlands_cactus_cells` below is retained only as
// the named alias the distribution/obstruction pins
// run against, so a future split fails those tests.
// No vanilla/BDS
// height claim beyond the shared-feature argument: the
// terminal `cactus_feature` body has no JSON in-repo
// (caller doc), so 1..=3 remains the stated mapping
// until a BDS census re-pins it. Biome, soil,
// adjacency and probability gates stay with the
// caller; only the column walk + obstruction scan move
// to Horizon.
// `origin` is the first cell (surface height + 1 at every
// current site). Run outcomes through
// `remap_preset_cells` before stamping: sugar cane
// stamps `minecraft:reeds`, kelp body/head both stamp
// Bedrock `minecraft:kelp` (head age as `kelp_age`).

/// Kelp BODY height provider: uniform 0..=10
/// `kelp_plant` cells under the single tip/head cell
/// in [`KELP_LAYERS`], so the sampled total height
/// is uniform 1..=11 ([`KELP_TOTAL_HEIGHT`]). This
/// is the vanilla `minecraft:kelp` block-column
/// layering transcribed (body uniform 0..=10, head
/// constant 1 with age uniform 20..=23,
/// prioritize_tip), replacing the deleted local
/// loop's 1..=6 mapping. Provider vs cap, separated
/// truthfully: this provider alone sizes the draw;
/// the caps only shorten or blind the result --
/// the `y < sea_level` clip and obstruction
/// truncation in [`kelp_cells`] shorten a sampled
/// column, and the live caller's snapshot extent
/// ([`KELP_CALLER_SNAPSHOT_TOP_OFFSET`]) bounds
/// which scan cells are read. A cap is truncation,
/// not the height provider, and no cap is folded
/// into these bounds. Pinned by
/// `kelp_preset_range_clip_and_water_scan` (every
/// total 1..=11 occurs through `kelp_cells`, none
/// above) and `kelp_body_tip_height_distribution`
/// (body and head-age frequencies).
const KELP_BODY_HEIGHT: (i32, i32) = (0, 10);
/// Kelp sampled total height: body
/// ([`KELP_BODY_HEIGHT`] 0..=10) plus the one
/// tip/head cell = uniform 1..=11, the vanilla
/// layering above. This provider total -- not any
/// cap -- is the remap ceiling in
/// `remap_preset_cells`.
const KELP_TOTAL_HEIGHT: (i32, i32) =
    (KELP_BODY_HEIGHT.0 + 1, KELP_BODY_HEIGHT.1 + 1);
/// Live caller snapshot top offset:
/// `worldgen::decorate_kelp` snapshots
/// `origin.1 ..= origin.1 + 11`. Scan-extent
/// contract only, NOT a height cap and NOT the
/// provider: it does not size [`KELP_LAYERS`] and
/// [`kelp_cells`] does not truncate the sampled
/// 1..=11 total to it. It matters only because a
/// snapshot ending below the scan line
/// `origin+1 ..= origin+total` would blind the
/// obstruction scan above it (missing keys read
/// as air); at +11 it exactly covers the tallest
/// scan (total 11, tip at origin+10, clearance cell
/// origin+11 = [`KELP_SCAN_TOP_OFFSET`]).
const KELP_CALLER_SNAPSHOT_TOP_OFFSET: i32 = 11;
/// Highest obstruction-scan offset above the kelp
/// origin: the scan tests `origin+1 ..= origin+total`
/// (module doc), so the tallest sampled column
/// (total [`KELP_TOTAL_HEIGHT`].1 = 11, tip at
/// origin+10) scans the clearance cell origin+11.
/// Exported for the live caller:
/// `worldgen::decorate_kelp` must snapshot
/// `origin.1 ..= origin.1 + KELP_SCAN_TOP_OFFSET`
/// (integrator-owned file). Consulted in
/// [`kelp_cells`] as the scan guard.
pub(crate) const KELP_SCAN_TOP_OFFSET: i32 =
    KELP_TOTAL_HEIGHT.1;
// Provider/cap separation guard, compile-time:
// the vanilla total stays pinned at 1..=11 (body
// 0..=10 plus tip), and the caller snapshot extent
// stays a scan contract covering -- never sizing
// or shrinking -- that provider.
const _: () = {
    assert!(KELP_BODY_HEIGHT.0 == 0);
    assert!(KELP_BODY_HEIGHT.1 == 10);
    assert!(KELP_TOTAL_HEIGHT.0 == KELP_BODY_HEIGHT.0 + 1);
    assert!(KELP_TOTAL_HEIGHT.1 == KELP_BODY_HEIGHT.1 + 1);
    assert!(KELP_TOTAL_HEIGHT.0 == 1);
    assert!(KELP_TOTAL_HEIGHT.1 == 11);
    assert!(KELP_SCAN_TOP_OFFSET == KELP_TOTAL_HEIGHT.1);
    assert!(
        KELP_CALLER_SNAPSHOT_TOP_OFFSET
            == KELP_SCAN_TOP_OFFSET
    );
};
/// Kelp head `age` draw: uniform 20..=23, the
/// naturally-generated kelp age range (growth stops
/// at age 25, so a generated head keeps 2..=5 growth
/// steps; a freshly planted kelp instead draws
/// 0..=24). Not a BDS-JSON transcription — no
/// `kelp_feature` body exists in-repo (preset note
/// above) — but the generated-age range itself is
/// the vanilla one, unlike the local-loop height.
/// Pinned by `kelp_body_head_layers_and_age`.
const KELP_HEAD_AGE: (i32, i32) = (20, 23);
/// Kelp column layers, provider-typed (the tuple
/// preset could only stamp head-form `kelp` with no
/// age): `kelp_plant` body (total minus the head
/// cell) under a single `kelp` head whose `age` is a
/// `randomized_int` draw. Run with
/// `prioritize_tip = true` (see [`kelp_cells`]) so
/// obstruction truncation shrinks the body and the
/// aged head survives at the truncated tip; a
/// height-1 column is the head alone.
const KELP_LAYERS: [ProviderColumnLayer; 2] = [
    ProviderColumnLayer::new(
        HeightProvider::Uniform(
            KELP_BODY_HEIGHT.0,
            KELP_BODY_HEIGHT.1,
        ),
        StateProvider::Simple(StateChoice::with_properties(
            "kelp_plant",
            &[],
        )),
    ),
    ProviderColumnLayer::new(
        HeightProvider::Constant(1),
        StateProvider::RandomizedInt {
            source: &StateProvider::Simple(
                StateChoice::with_properties("kelp", &[]),
            ),
            property: "age",
            values: HeightProvider::Uniform(
                KELP_HEAD_AGE.0,
                KELP_HEAD_AGE.1,
            ),
        },
    ),
];
// Provider-shape guard, compile-time (cactus/sugar-cane
// parity): the const guard above pins the height
// consts, but not the production layer value itself,
// so a literal regression in `KELP_LAYERS` -- body
// shrunk back to the deleted local `Uniform(0, 5)`,
// a biased/trapezoid body over the same 0..=10
// bounds, a non-constant head, or a stripped/fixed
// head age -- would pass that guard and only fail a
// runtime test. Pin the exact shape here at the
// source value `kelp_cells` routes through the
// provider entry: two layers, body height exactly
// `Uniform(0, 10)` with state exactly `simple`
// `kelp_plant` and no properties, head height
// exactly `Constant(1)` with state exactly
// `randomized_int` over `simple` `kelp` (no
// properties), property `age`, values exactly
// `Uniform(20, 23)`. Exact shape also pinned at
// runtime by `kelp_body_head_layers_and_age`.
const _: () = {
    assert!(KELP_LAYERS.len() == 2);
    assert!(matches!(
        KELP_LAYERS[0].height,
        HeightProvider::Uniform(0, 10)
    ));
    assert!(matches!(
        KELP_LAYERS[1].height,
        HeightProvider::Constant(1)
    ));
    // Byte compare; `str` equality is not const.
    const fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
        if a.len() != b.len() {
            return false;
        }
        let mut i = 0;
        while i < a.len() {
            if a[i] != b[i] {
                return false;
            }
            i += 1;
        }
        true
    }
    let body_ok = match KELP_LAYERS[0].provider {
        StateProvider::Simple(choice) => {
            choice.properties.is_empty()
                && bytes_eq(
                    choice.block.as_bytes(),
                    b"kelp_plant",
                )
        }
        _ => false,
    };
    assert!(body_ok);
    let head_ok = match KELP_LAYERS[1].provider {
        StateProvider::RandomizedInt {
            source,
            property,
            values,
        } => {
            matches!(
                values,
                HeightProvider::Uniform(20, 23)
            ) && bytes_eq(property.as_bytes(), b"age")
                && match *source {
                    StateProvider::Simple(choice) => {
                        choice.properties.is_empty()
                            && bytes_eq(
                                choice.block.as_bytes(),
                                b"kelp",
                            )
                    }
                    _ => false,
                }
        }
        _ => false,
    };
    assert!(head_ok);
};
/// Cactus height, shared by desert and badlands:
/// uniform 1..=3, one height draw per attempt in
/// either biome. Provenance, labelled plainly: the
/// deleted badlands loop's fixed 2 is UNPROVEN — a
/// local-loop constant only, with no BDS
/// `cactus_feature` body/JSON in-repo to transcribe
/// it from, and it is not retained or claimed as
/// vanilla here; desert and mesa naming the same
/// terminal feature is the argument for one shared
/// provider, while 1..=3 itself remains the stated
/// mapping until a BDS census re-pins it. The tuple
/// range is the Horizon provider shape, not a local walk:
/// `block_column_json` converts a non-degenerate
/// `(lo, hi)` layer to Horizon's
/// `minecraft:uniform` int provider with
/// `min_inclusive = lo`, `max_inclusive = hi`
/// (pinned byte-exact by
/// `cactus_and_sugar_cane_height_distribution_bounds`),
/// so Horizon samples the height; a degenerate
/// `(n, n)` would instead emit a constant and draw
/// nothing.
const CACTUS_HEIGHT: (i32, i32) = (1, 3);
/// Cactus column layers, provider-typed (the kelp
/// [`KELP_LAYERS`] shape): ONE layer whose height is
/// the Horizon `minecraft:uniform` int provider over
/// [`CACTUS_HEIGHT`] 1..=3 — not biased/weighted/
/// trapezoid and not a degenerate constant (which
/// would draw nothing and split the desert/badlands
/// RNG streams) — and whose state provider is
/// `minecraft:simple` `cactus` with no properties
/// (no `randomized_int` age/property draw). This is
/// the exact value `cactus_column` runs for BOTH
/// biomes, so the provider pins below read the
/// production layer itself, not a test-side
/// reconstruction of it.
const CACTUS_LAYERS: [ProviderColumnLayer; 1] =
    [ProviderColumnLayer::new(
        HeightProvider::Uniform(
            CACTUS_HEIGHT.0,
            CACTUS_HEIGHT.1,
        ),
        StateProvider::Simple(
            StateChoice::with_properties("cactus", &[]),
        ),
    )];
// Provider-shape guard, compile-time: shrinking the
// uniform range or making it degenerate (e.g.
// reinstating the deleted badlands loop's fixed 2,
// UNPROVEN as vanilla — see [`CACTUS_HEIGHT`]) fails
// the build instead of silently stamping
// fixed-height cactus in one or both biomes. Bounds
// alone are not the pin: a biased/trapezoid/weighted
// height over the same 1..=3 bounds, or a
// `weighted`/`randomized_int` state provider (an
// extra per-cell draw) or a different block, would
// pass a bounds-only guard and only fail a runtime
// test, so the exact provider shape is pinned here
// at the source value `cactus_column` routes through
// the provider entry for BOTH biomes
// (`horizon_block_column_provider_cells_in
// (&CACTUS_LAYERS, ..)`): one layer, height exactly
// `Uniform(1, 3)`, state exactly `simple` `cactus`
// with no properties. Exact shape also pinned at
// runtime by `cactus_provider_layer_is_pinned_at_
// the_source`; distribution by
// `desert_and_badlands_cactus_share_height_
// distribution`.
const _: () = {
    assert!(CACTUS_HEIGHT.0 == 1);
    assert!(CACTUS_HEIGHT.1 == 3);
    assert!(CACTUS_HEIGHT.0 < CACTUS_HEIGHT.1);
    assert!(CACTUS_LAYERS.len() == 1);
    assert!(
        CACTUS_LAYERS[0].height.bounds().0
            == CACTUS_HEIGHT.0
    );
    assert!(
        CACTUS_LAYERS[0].height.bounds().1
            == CACTUS_HEIGHT.1
    );
    // Exact height variant, not just its bounds.
    assert!(matches!(
        CACTUS_LAYERS[0].height,
        HeightProvider::Uniform(1, 3)
    ));
    // Exact state provider: `simple` `cactus`, no
    // properties (byte compare; `str` equality is
    // not const). Any other arm/block/property fails
    // the build instead of stamping the wrong cactus.
    let provider_ok = match CACTUS_LAYERS[0].provider {
        StateProvider::Simple(choice) => {
            let block = choice.block.as_bytes();
            let want = b"cactus";
            let mut ok = choice.properties.is_empty()
                && block.len() == want.len();
            let mut i = 0;
            while i < block.len() && i < want.len() {
                if block[i] != want[i] {
                    ok = false;
                }
                i += 1;
            }
            ok
        }
        _ => false,
    };
    assert!(provider_ok);
};
/// Sugar-cane height: the same Horizon
/// `minecraft:uniform` 1..=3 provider as cactus
/// (see [`CACTUS_HEIGHT`]), one height draw per
/// attempt, sampled by Horizon's block-column
/// place — not biased/weighted and not a fixed 2.
/// Height is independent of the attempt-density
/// preset [`SUGAR_CANE_DENSITY`] (0.06, unproven):
/// density gates whether an attempt is made at
/// all, this provider only sizes a made attempt.
const SUGAR_CANE_HEIGHT: (i32, i32) = (1, 3);
/// Sugar-cane column layers, provider-typed (the
/// [`CACTUS_LAYERS`] shape): ONE layer whose height is
/// the Horizon `minecraft:uniform` int provider over
/// [`SUGAR_CANE_HEIGHT`] 1..=3 — not biased/weighted/
/// trapezoid and not a degenerate constant (which
/// would draw nothing) — and whose state provider is
/// `minecraft:simple` `sugar_cane` with no properties
/// (no `randomized_int` age/property draw; generated
/// cane is default-state, remapped to Bedrock `reeds`
/// by `remap_preset_cells`). This is the exact value
/// `sugar_cane_cells` runs, so the guard and provider
/// pins below read the production layer itself, not
/// a test-side reconstruction of it. (Before this, the
/// guard pinned only the tuple const while production
/// built its layer inline, so a degenerate inline
/// `(2, 2)` would have passed the guard.)
const SUGAR_CANE_LAYERS: [ProviderColumnLayer; 1] =
    [ProviderColumnLayer::new(
        HeightProvider::Uniform(
            SUGAR_CANE_HEIGHT.0,
            SUGAR_CANE_HEIGHT.1,
        ),
        StateProvider::Simple(
            StateChoice::with_properties("sugar_cane", &[]),
        ),
    )];
// Provider-shape guard, compile-time (cactus parity):
// shrinking the uniform range, making it degenerate
// (fixed height, no draw), drifting it away from
// the shared cactus 1..=3, or sizing the production
// layer from anything but that range fails the build
// instead of silently stamping fixed-height cane.
// Bounds alone are not the pin: a biased/trapezoid/
// weighted height over the same 1..=3 bounds, or a
// `weighted`/`randomized_int` state provider (an extra
// per-cell draw) or a different block, would pass a
// bounds-only guard and only fail a runtime test, so
// the exact provider shape is pinned here at the
// source value `sugar_cane_cells` routes through the
// provider entry (`horizon_block_column_provider_
// cells_in(&SUGAR_CANE_LAYERS, ..)`): one layer,
// height exactly `Uniform(1, 3)`, state exactly
// `simple` `sugar_cane` with no properties.
// Census-pinned by
// `cactus_and_sugar_cane_height_distribution_bounds`;
// exact provider shape also pinned by
// `sugar_cane_provider_layer_is_pinned_at_the_source`.
const _: () = {
    assert!(SUGAR_CANE_HEIGHT.0 == 1);
    assert!(SUGAR_CANE_HEIGHT.1 == 3);
    assert!(SUGAR_CANE_HEIGHT.0 < SUGAR_CANE_HEIGHT.1);
    assert!(SUGAR_CANE_HEIGHT.0 == CACTUS_HEIGHT.0);
    assert!(SUGAR_CANE_HEIGHT.1 == CACTUS_HEIGHT.1);
    assert!(SUGAR_CANE_LAYERS.len() == 1);
    assert!(
        SUGAR_CANE_LAYERS[0].height.bounds().0
            == SUGAR_CANE_HEIGHT.0
    );
    assert!(
        SUGAR_CANE_LAYERS[0].height.bounds().1
            == SUGAR_CANE_HEIGHT.1
    );
    // Exact height variant, not just its bounds.
    assert!(matches!(
        SUGAR_CANE_LAYERS[0].height,
        HeightProvider::Uniform(1, 3)
    ));
    // Exact state provider: `simple` `sugar_cane`,
    // no properties (byte compare; `str` equality is
    // not const). Any other arm/block/property fails
    // the build instead of stamping the wrong cane.
    let provider_ok =
        match SUGAR_CANE_LAYERS[0].provider {
            StateProvider::Simple(choice) => {
                let block = choice.block.as_bytes();
                let want = b"sugar_cane";
                let mut ok = choice.properties.is_empty()
                    && block.len() == want.len();
                let mut i = 0;
                while i < block.len() && i < want.len() {
                    if block[i] != want[i] {
                        ok = false;
                    }
                    i += 1;
                }
                ok
            }
            _ => false,
        };
    assert!(provider_ok);
};

/// Bedrock short name for a preset cell's Java short
/// name; `None` for anything else (never silently
/// substitute a non-preset block).
fn bedrock_short_name(
    java_name: &str,
) -> Option<&'static str> {
    match strip_minecraft_prefix(java_name) {
        // Bedrock has the single `kelp` id: the Java
        // body form `kelp_plant` lands on it too (the
        // head/body split is carried by position and
        // the head's `kelp_age`, see remap below).
        "kelp" | "kelp_plant" => Some("kelp"),
        "cactus" => Some("cactus"),
        "sugar_cane" => Some("reeds"),
        _ => None,
    }
}

/// The rename table is exact-match only: near-miss
/// spellings, an already-Bedrock name (`reeds` — a
/// double remap must error, not pass through), and a
/// double `minecraft:` prefix all reject, so a loosened
/// prefix/substring match can never stamp a non-preset
/// block under a preset name. Bare and single-prefixed
/// forms of every preset still map.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn bedrock_short_name_is_exact_match_only() {
    for (java, bedrock) in [
        ("kelp", "kelp"),
        ("minecraft:kelp", "kelp"),
        ("kelp_plant", "kelp"),
        ("minecraft:kelp_plant", "kelp"),
        ("cactus", "cactus"),
        ("minecraft:cactus", "cactus"),
        ("sugar_cane", "reeds"),
        ("minecraft:sugar_cane", "reeds"),
    ] {
        assert_eq!(bedrock_short_name(java), Some(bedrock));
    }
    for bad in [
        "reeds",
        "minecraft:reeds",
        "kelp_plants",
        "kelp ",
        " kelp",
        "Kelp",
        "cactus_flower",
        "sugar_canes",
        "minecraft:minecraft:kelp",
        "minecraft:",
        "",
    ] {
        assert_eq!(bedrock_short_name(bad), None, "{bad:?}");
    }
}

/// Regression: `i32::from_str` accepts `+21` / `021` /
/// `-0`, and `remap_preset_cells` forwarded the value
/// verbatim as Bedrock `kelp_age`, where a non-canonical
/// string misses in `runtime_id` and collapses to the
/// default state. Canonical ages, bounds included, pass
/// through unchanged.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn remap_preset_cells_rejects_noncanonical_kelp_age() {
    let head = |age| HorizonFeatureOutcome {
        placed: true,
        cells: vec![crate::features::HorizonPlacedCell {
            pos: (0, 50, 0),
            name: "kelp",
            properties: vec![("age", age)],
        }],
    };
    for bad in ["+21", "021", "-0", "00"] {
        assert!(
            remap_preset_cells(head(bad)).is_err(),
            "{bad}"
        );
    }
    for good in ["0", "9", "10", "25"] {
        let out = remap_preset_cells(head(good)).unwrap();
        assert_eq!(
            out.cells[0].properties,
            vec![("kelp_age", good)]
        );
    }
}

/// Make a preset outcome safe for worldgen's
/// `stamp_feature_outcome` / `stamp_feature_cells`, which
/// prefix `minecraft:` onto the short name (special-casing
/// only `melon`) and forward any properties to
/// `put_states`: rename each cell to its Bedrock short
/// name (`sugar_cane` -> `reeds`, `kelp_plant` ->
/// `kelp`) and clear Java palette properties, matching
/// the old loops' plain `put(..)` default states —
/// except the kelp head, whose Java `age` is translated
/// to the Bedrock `kelp_age` state instead of stripped
/// (a Java `age` key would miss in `runtime_id` and
/// collapse to the default state). Kelp cells are
/// validated strictly: a head must carry exactly one
/// `age` in the Bedrock `kelp_age` range 0..=25 and a
/// body no properties at all; anything else errors
/// rather than silently dropping the age. The column
/// shape is validated too (vanilla kelp, and the
/// invariant [`kelp_cells`] promises): a non-empty
/// kelp outcome is `kelp_plant` body cells under
/// exactly one `kelp` head as the last (tip) cell —
/// headless body, a buried/second head, or kelp mixed
/// with another preset errors whole instead of
/// stamping `kelp_age` on a non-tip cell or a column
/// with no aged head. Likewise a non-kelp outcome is
/// one preset only: cactus mixed with sugar cane is
/// no vanilla column and errors whole. Height is
/// capped at the preset maximum too (kelp
/// [`KELP_TOTAL_HEIGHT`], cactus [`CACTUS_HEIGHT`], sugar
/// cane [`SUGAR_CANE_HEIGHT`]; truncation only
/// shortens), so an over-height column errors whole
/// instead of stamping taller than any preset draws.
/// A non-preset
/// cell name likewise errors and nothing is renamed,
/// so the caller stamps nothing. Do NOT run generic
/// `horizon_block_column_cells` outcomes (e.g.
/// dripstone) through this — it rejects them by design
/// and would drop properties they need.
pub(crate) fn remap_preset_cells(
    mut outcome: HorizonFeatureOutcome,
) -> Result<HorizonFeatureOutcome, String> {
    if outcome.cells.iter().any(|cell| {
        matches!(strip_minecraft_prefix(cell.name), "kelp" | "kelp_plant")
    }) {
        // Non-empty (the `any` above), so the split is
        // in range: body cells, then the tip cell.
        let (body, head) = outcome
            .cells
            .split_at(outcome.cells.len() - 1);
        if strip_minecraft_prefix(head[0].name) != "kelp"
            || body
                .iter()
                .any(|cell| strip_minecraft_prefix(cell.name) != "kelp_plant")
        {
            return Err(format!(
                "kelp preset outcome must be kelp_plant \
                 body cells under exactly one kelp head \
                 at the tip, got {:?}",
                outcome
                    .cells
                    .iter()
                    .map(|cell| cell.name)
                    .collect::<Vec<_>>()
            ));
        }
    }
    // One preset per outcome: kelp mixing is rejected
    // above, but cactus + sugar cane slipped through
    // and stamped both species as one column.
    if outcome
        .cells
        .iter()
        .any(|cell| strip_minecraft_prefix(cell.name) == "cactus")
        && outcome
            .cells
            .iter()
            .any(|cell| strip_minecraft_prefix(cell.name) == "sugar_cane")
    {
        return Err(format!(
            "block column preset outcome must be a \
             single preset, got {:?}",
            outcome
                .cells
                .iter()
                .map(|cell| cell.name)
                .collect::<Vec<_>>()
        ));
    }
    // Preset height ceiling: shape/mixed/contiguity
    // checks alone let a 12-cell kelp or 4-cell
    // cactus/sugar-cane column stamp, taller than any
    // preset draw (truncation only shortens the tip,
    // so the drawn maximum is a hard ceiling). The
    // species is unambiguous here — kelp mixing and
    // cactus+sugar mixing already errored above — and
    // is read by short name so prefixed cells count.
    // A non-preset column has no ceiling here; it
    // errors on its stamp name below instead.
    let max_cells =
        outcome.cells.iter().find_map(|cell| {
            match strip_minecraft_prefix(cell.name) {
                "kelp" | "kelp_plant" => Some(KELP_TOTAL_HEIGHT.1),
                "cactus" => Some(CACTUS_HEIGHT.1),
                "sugar_cane" => Some(SUGAR_CANE_HEIGHT.1),
                _ => None,
            }
        });
    if let Some(max_cells) = max_cells {
        if outcome.cells.len() > max_cells as usize {
            return Err(format!(
                "block column preset outcome of {} cells \
                 exceeds the preset height maximum {}, \
                 got {:?}",
                outcome.cells.len(),
                max_cells,
                outcome
                    .cells
                    .iter()
                    .map(|cell| cell.name)
                    .collect::<Vec<_>>()
            ));
        }
    }
    // One vertical column: species/shape checks alone
    // let scattered, duplicated or horizontal cells
    // stamp as a "column" no preset produces. Every
    // preset outcome is contiguous upward from its
    // origin (truncation only shortens the tip), so
    // each cell must sit exactly one above the last.
    for pair in outcome.cells.windows(2) {
        let (x, y, z) = pair[0].pos;
        if y.checked_add(1).map(|above| (x, above, z))
            != Some(pair[1].pos)
        {
            return Err(format!(
                "block column preset outcome must be \
                 one contiguous vertical column, got \
                 {:?} then {:?}",
                pair[0].pos, pair[1].pos
            ));
        }
    }
    for cell in &outcome.cells {
        if bedrock_short_name(cell.name).is_none() {
            return Err(format!(
                "block column preset cell {:?} has no Bedrock stamp name",
                cell.name
            ));
        }
        match strip_minecraft_prefix(cell.name) {
            "kelp" => {
                let age = match cell.properties.as_slice() {
                    // Canonical decimal only: `parse`
                    // also accepts `+21` / `021` / `-0`,
                    // which would forward verbatim as
                    // `kelp_age` and miss in `runtime_id`.
                    [("age", value)] => value.parse::<i32>()
                        .ok()
                        .filter(|age| {
                            (0..=25).contains(age)
                                && !value.starts_with(['+', '-'])
                                && (value.len() == 1
                                    || !value.starts_with('0'))
                        }),
                    _ => None,
                };
                if age.is_none() {
                    return Err(format!(
                        "kelp head cell {:?} at {:?} must \
                         carry exactly one age in 0..=25, \
                         got {:?}",
                        cell.name, cell.pos, cell.properties
                    ));
                }
            }
            "kelp_plant" if !cell.properties.is_empty() => {
                return Err(format!(
                    "kelp body cell at {:?} must carry no \
                     properties, got {:?}",
                    cell.pos, cell.properties
                ));
            }
            _ => {}
        }
    }
    for cell in &mut outcome.cells {
        let java_name = strip_minecraft_prefix(cell.name);
        cell.name = bedrock_short_name(cell.name)
            .expect("validated above");
        if java_name == "kelp" {
            // Validated above: exactly one `age`.
            let age = cell.properties[0].1;
            cell.properties = vec![("kelp_age", age)];
        } else {
            cell.properties.clear();
        }
    }
    Ok(normalized(outcome))
}

/// Regression: per-cell age checks alone let a
/// headless `kelp_plant` column, a buried/second aged
/// head, and kelp mixed with another preset stamp —
/// none is a vanilla kelp column (body under exactly
/// one aged head at the tip). Valid kelp, non-kelp
/// presets and the empty (truncated) outcome pass.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn remap_preset_cells_rejects_misshapen_kelp() {
    // Sequential y: `remap_preset_cells` also requires
    // one contiguous column, so same-pos cells would
    // reject the valid body+head case (and mask the
    // shape errors below behind the contiguity error).
    let next_y = std::cell::Cell::new(50);
    let cell = |name, properties| {
        let y = next_y.get();
        next_y.set(y + 1);
        crate::features::HorizonPlacedCell {
            pos: (0, y, 0),
            name,
            properties,
        }
    };
    let head = || cell("kelp", vec![("age", "21")]);
    let body = || cell("kelp_plant", vec![]);
    let outcome = |cells| HorizonFeatureOutcome {
        placed: true,
        cells,
    };
    for bad in [
        vec![body()],
        vec![body(), body()],
        vec![head(), body()],
        vec![body(), head(), head()],
        vec![cell("cactus", vec![]), head()],
        vec![body(), cell("sugar_cane", vec![])],
    ] {
        assert!(
            remap_preset_cells(outcome(bad)).is_err(),
            "misshapen kelp must error whole"
        );
    }
    let out =
        remap_preset_cells(outcome(vec![body(), head()]))
            .unwrap();
    assert!(out.placed);
    assert_eq!(out.cells[0].name, "kelp");
    assert!(out.cells[0].properties.is_empty());
    assert_eq!(
        out.cells[1].properties,
        vec![("kelp_age", "21")]
    );
    // Non-kelp presets and empty outcomes unchanged.
    assert!(remap_preset_cells(outcome(vec![
        cell("cactus", vec![])
    ]))
    .is_ok());
    let out = remap_preset_cells(outcome(vec![])).unwrap();
    assert!(!out.placed && out.cells.is_empty());
}

/// Regression: kelp mixing was rejected but cactus +
/// sugar cane in one outcome stamped both species as
/// a single column. Homogeneous columns still pass,
/// prefixed names included.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn remap_preset_cells_rejects_mixed_nonkelp_presets() {
    // Sequential y, as above: same-pos cells would
    // fail contiguity instead of the mixed-preset
    // check, and reject the homogeneous columns.
    let next_y = std::cell::Cell::new(50);
    let cell = |name| {
        let y = next_y.get();
        next_y.set(y + 1);
        crate::features::HorizonPlacedCell {
            pos: (0, y, 0),
            name,
            properties: vec![],
        }
    };
    let outcome = |cells| HorizonFeatureOutcome {
        placed: true,
        cells,
    };
    for bad in [
        vec![cell("cactus"), cell("sugar_cane")],
        vec![cell("sugar_cane"), cell("cactus")],
        vec![
            cell("minecraft:cactus"),
            cell("minecraft:sugar_cane"),
        ],
    ] {
        assert!(
            remap_preset_cells(outcome(bad)).is_err(),
            "mixed cactus/sugar cane must error whole"
        );
    }
    for (name, stamped) in
        [("cactus", "cactus"), ("sugar_cane", "reeds")]
    {
        let out = remap_preset_cells(outcome(vec![
            cell(name),
            cell(name),
        ]))
        .unwrap();
        assert!(out.placed);
        assert!(out
            .cells
            .iter()
            .all(|c| c.name == stamped));
    }
}

/// Regression: the single-preset check must compare
/// short names, not raw spellings — a bare cactus beside
/// a prefixed sugar cane (or vice versa) is still two
/// species in one column, while bare + prefixed forms
/// of the same preset are one column and both rename.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn remap_preset_cells_mixed_check_uses_short_names() {
    // Sequential y, as above: same-pos cells would
    // fail contiguity instead of the short-name
    // mixed check, and reject the same-preset pairs.
    let next_y = std::cell::Cell::new(50);
    let cell = |name| {
        let y = next_y.get();
        next_y.set(y + 1);
        crate::features::HorizonPlacedCell {
            pos: (0, y, 0),
            name,
            properties: vec![],
        }
    };
    let outcome = |cells| HorizonFeatureOutcome {
        placed: true,
        cells,
    };
    for bad in [
        vec![cell("cactus"), cell("minecraft:sugar_cane")],
        vec![cell("minecraft:cactus"), cell("sugar_cane")],
        vec![cell("sugar_cane"), cell("minecraft:cactus")],
        vec![cell("minecraft:sugar_cane"), cell("cactus")],
    ] {
        assert!(
            remap_preset_cells(outcome(bad)).is_err(),
            "cross-form mixed presets must error whole"
        );
    }
    for (cells, stamped) in [
        (
            vec![cell("cactus"), cell("minecraft:cactus")],
            "cactus",
        ),
        (
            vec![
                cell("minecraft:sugar_cane"),
                cell("sugar_cane"),
            ],
            "reeds",
        ),
    ] {
        let out = remap_preset_cells(outcome(cells)).unwrap();
        assert!(out.placed);
        assert!(out
            .cells
            .iter()
            .all(|c| c.name == stamped));
    }
}

/// Regression: species/shape checks alone let a
/// scattered, duplicated, descending or horizontal
/// cell list stamp as one preset column. Preset
/// outcomes are contiguous upward, so anything else
/// errors whole; a contiguous column still passes
/// and `placed` is recomputed from its cells.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn remap_preset_cells_requires_contiguous_column() {
    let cell = |name, pos, properties| {
        crate::features::HorizonPlacedCell {
            pos,
            name,
            properties,
        }
    };
    let outcome = |placed, cells| HorizonFeatureOutcome {
        placed,
        cells,
    };
    for bad in [
        // Gap, duplicate, descending, horizontal drift.
        vec![
            cell("cactus", (0, 50, 0), vec![]),
            cell("cactus", (0, 52, 0), vec![]),
        ],
        vec![
            cell("sugar_cane", (0, 50, 0), vec![]),
            cell("sugar_cane", (0, 50, 0), vec![]),
        ],
        vec![
            cell("cactus", (0, 51, 0), vec![]),
            cell("cactus", (0, 50, 0), vec![]),
        ],
        vec![
            cell("kelp_plant", (0, 50, 0), vec![]),
            cell("kelp", (1, 51, 0), vec![("age", "3")]),
        ],
        // Tip above the buildable range cannot wrap
        // into a contiguous successor.
        vec![
            cell("cactus", (0, i32::MAX, 0), vec![]),
            cell("cactus", (0, i32::MIN, 0), vec![]),
        ],
    ] {
        assert!(
            remap_preset_cells(outcome(true, bad)).is_err(),
            "non-contiguous preset cells must error whole"
        );
    }
    let out = remap_preset_cells(outcome(
        false,
        vec![
            cell("kelp_plant", (2, 50, -3), vec![]),
            cell("kelp", (2, 51, -3), vec![("age", "3")]),
        ],
    ))
    .unwrap();
    assert!(out.placed);
    assert_eq!(out.cells[1].properties, vec![("kelp_age", "3")]);
}

/// Regression: shape/mixed/contiguity checks alone
/// let an over-height column stamp — 12-cell kelp
/// (preset max 11, the vanilla 1..=11 total) or 4-cell
/// cactus/sugar cane (max
/// 3), taller than any preset draw, since truncation
/// only shortens. Exactly-maximum columns of each
/// preset still pass and stamp, and the ceiling is
/// read by short name (prefixed cells count).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn remap_preset_cells_rejects_overheight_columns() {
    let cell = |name, y, properties| {
        crate::features::HorizonPlacedCell {
            pos: (0, y, 0),
            name,
            properties,
        }
    };
    let outcome = |cells| HorizonFeatureOutcome {
        placed: true,
        cells,
    };
    let column = |name, height| {
        (0..height)
            .map(|i| cell(name, 50 + i, vec![]))
            .collect::<Vec<_>>()
    };
    // Kelp: body + aged head; 11 body + head = 12 > 11
    // (the vanilla provider total 1..=11), while the
    // full provider maximum 10 body + head = 11 stamps.
    let kelp = |body| {
        let mut cells = column("kelp_plant", body);
        cells.push(cell(
            "kelp",
            50 + body,
            vec![("age", "21")],
        ));
        cells
    };
    assert!(
        remap_preset_cells(outcome(kelp(11))).is_err(),
        "12-cell kelp exceeds the preset maximum 11"
    );
    let out =
        remap_preset_cells(outcome(kelp(10))).unwrap();
    assert!(out.placed && out.cells.len() == 11);
    assert!(out.cells.iter().all(|c| c.name == "kelp"));
    assert_eq!(
        out.cells[10].properties,
        vec![("kelp_age", "21")]
    );
    for (name, stamped) in
        [("cactus", "cactus"), ("sugar_cane", "reeds")]
    {
        assert!(
            remap_preset_cells(outcome(column(name, 4)))
                .is_err(),
            "4-cell {name} exceeds the preset maximum 3"
        );
        let out =
            remap_preset_cells(outcome(column(name, 3)))
                .unwrap();
        assert!(out.placed && out.cells.len() == 3);
        assert!(out
            .cells
            .iter()
            .all(|c| c.name == stamped));
    }
    // Prefixed spelling is the same preset for the
    // ceiling, not a way around it.
    assert!(remap_preset_cells(outcome(column(
        "minecraft:cactus",
        4
    )))
    .is_err());
}

/// `placed` normalization for every entry (raw and
/// preset): vendored `place` returns `Ok(true)` even
/// when a blocker at `origin + 1` truncated the column
/// to zero cells (see module doc).
fn normalized(
    mut outcome: HorizonFeatureOutcome,
) -> HorizonFeatureOutcome {
    outcome.placed = !outcome.cells.is_empty();
    outcome
}

/// Scan-name guard for [`kelp_cells`]: an unknown
/// blocker must obstruct like stone (module doc).
/// Well-formed unknown names and malformed names
/// already do (features adapter: stone / snow-layer
/// sentinel, neither allowed), but a bracket state
/// on an allowed name passed through: the adapter
/// finds no palette state for `water[foo=bar]`,
/// `water[level=16]` or `air[foo=bar]` and falls
/// back to that name's palette default -- allowed
/// water/air -- so the unknown state never
/// truncated the column. Rewrite only that shape
/// to `stone`: bare/prefixed `water` / `air` /
/// `flowing_water` and a canonical water
/// `level=0..=15` state (the palette's only water
/// property) pass unchanged, as does every other
/// name, known or unknown. Pinned by
/// `kelp_unknown_blocker_obstructs_like_stone`.
fn kelp_scan_blocker_name(
    name: &'static str,
) -> &'static str {
    let short = strip_minecraft_prefix(name);
    let Some((base, state)) = short.split_once('[')
    else {
        return name;
    };
    let valid = match base {
        "water" | "flowing_water" => state
            .strip_suffix(']')
            .and_then(|s| s.strip_prefix("level="))
            .is_some_and(|level| {
                level.len() <= 2
                    && level.parse::<i32>().is_ok_and(|n| {
                        (0..=15).contains(&n)
                            && level == n.to_string()
                    })
            }),
        "air" => false,
        _ => return name,
    };
    if valid { name } else { "stone" }
}

/// Kelp column in water, drop-in for the ocean loop:
/// [`KELP_LAYERS`] body `kelp_plant` cells under one
/// `kelp` head carrying its drawn `age`, clipped to
/// `y < sea_level` after Horizon's scan. Live caller:
/// `src/worldgen.rs:10224` (then `remap_preset_cells`,
/// which stamps both forms as Bedrock `kelp`, head age
/// as `kelp_age`). Allowed placement is water OR air:
/// vendored `place` scans one cell above the tip, so
/// water-only would let surface air cut the top cell
/// (origin at `sea_level - 1` => zero cells; the local
/// loop stamps one). The clip is load-bearing — it
/// removes the above-surface writes air lets through;
/// do not also pre-clip the height. The scan is
/// clipped BEFORE truncation, not only the writes
/// after it: cells at/above `sea_level` read as air
/// to Horizon's scan, so a blocker at/above the
/// surface cannot headroom-truncate the below-sea
/// column the write clip would have kept whole
/// (clip-after-truncate order defect: stone at sea
/// level cut an origin-60 column of sampled height
/// >= 3 to 2 cells instead of the clipped 3, and an
/// origin at `sea_level - 1` to zero instead of the
/// one cell the local loop stamps). A blocker below
/// sea level still truncates. When the clip
/// removes the head but body cells survive below sea
/// level, the top surviving body cell is promoted to
/// head and inherits the drawn age, so a non-empty
/// outcome always ends in exactly one aged head (never
/// a headless body, never an age stripped by the
/// clip). Obstruction truncation needs no promotion:
/// `prioritize_tip = true` shrinks the body first, so
/// the head survives at the truncated tip (a blocker
/// at `origin + 2` leaves the head alone at the
/// origin). A non-water/non-air cell (stone, coral,
/// seagrass) below sea level still truncates.
/// `placed` is recomputed
/// after clipping (origin at/above sea level => no
/// cells).
pub(crate) fn kelp_cells(
    origin: (i32, i32, i32),
    sea_level: i32,
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Overworld bounds/seed of the plain entry the
    // tuple preset used (`MIN_Y, MIN_Y + 383, 0` in
    // features.rs), with the caller's sea level.
    // Clip the scan at sea level before Horizon's
    // truncation (preset doc): at/above-surface cells
    // read as allowed air, so only a below-sea blocker
    // can shorten the column; the write clip below
    // still removes every at/above-surface cell.
    // Scan-extent guard, both ends: the scan tests
    // only `origin+1 ..= origin+total`, so at/below
    // the origin (the stone floor/support cell, which
    // a caller snapshot need not cover) read as air
    // without consulting the snapshot -- a blocker
    // below the origin can never truncate -- and it
    // never legitimately reads above `origin +
    // KELP_SCAN_TOP_OFFSET` (11, the clearance cell
    // above the tallest vanilla total 1..=11), so above
    // that read as air without consulting the
    // caller's snapshot. The snapshot extent
    // (`KELP_CALLER_SNAPSHOT_TOP_OFFSET`, also 11) is
    // a scan-read contract, not a height cap: it
    // neither sizes the provider draw nor truncates
    // it here; the only shortening caps are the
    // sea-level clip and obstruction truncation
    // (pinned by `kelp_preset_range_clip_and_water_scan`).
    // Unknown blockers obstruct like stone, bracket
    // states on allowed names included
    // (`kelp_scan_blocker_name`).
    let scan_top =
        origin.1.saturating_add(KELP_SCAN_TOP_OFFSET);
    let scan_block = |x: i32, y: i32, z: i32| {
        if y <= origin.1
            || y >= sea_level
            || y > scan_top
        {
            Some("air")
        } else {
            block(x, y, z).map(kelp_scan_blocker_name)
        }
    };
    let mut outcome = horizon_block_column_provider_cells_in(
        &KELP_LAYERS,
        ColumnDirection::Up,
        AllowedPlacement::MatchingBlocks(&["water", "air"]),
        true,
        origin,
        rng,
        &scan_block,
        None,
        -64,
        -64 + 383,
        sea_level,
        0,
    )?;
    Ok(preserve_kelp_age_through_clip(
        outcome, sea_level, rng,
    ))
}

/// Age-preservation finish for [`kelp_cells`]: the
/// preset output stamps body cells with NO age and
/// exactly one tip head WITH its drawn `age` (remapped
/// to Bedrock `kelp_age`), whatever spelling/extra
/// palette properties the raw outcome carried. The
/// clip used to match exact unprefixed names and copy
/// the clipped head's whole property list, so a
/// `minecraft:kelp` head (a spelling
/// `remap_preset_cells` accepts) was never promoted --
/// headless body, age lost, remap errors whole -- and
/// any extra head property rode onto the promoted tip
/// and likewise failed remap's exactly-one-age check;
/// a body cell carrying a palette `age` also failed
/// remap instead of stamping ageless. Here: body
/// `kelp_plant` properties are cleared (body age
/// absent), the surviving/promoted tip keeps only a
/// valid drawn-range `age` (the clipped head's age
/// when the clip removed the head), and only when no
/// valid age survives anywhere -- missing, palette
/// default `0`, or headless body, all of which
/// `finish_column_outcome` should already prevent --
/// is one drawn from [`KELP_HEAD_AGE`], so the normal
/// path consumes no extra RNG. A buried non-tip `kelp`
/// is left alone: that shape is invalid and remap
/// still rejects it whole.
fn preserve_kelp_age_through_clip(
    mut outcome: HorizonFeatureOutcome,
    sea_level: i32,
    rng: &mut LegacyRandom,
) -> HorizonFeatureOutcome {
    let valid_age = |cell: &crate::features::HorizonPlacedCell| {
        cell.properties.iter().find_map(|&(key, value)| {
            (key == "age"
                && value.len() == 2
                && value.parse::<i32>().is_ok_and(|age| {
                    (KELP_HEAD_AGE.0..=KELP_HEAD_AGE.1)
                        .contains(&age)
                }))
            .then_some(value)
        })
    };
    let clipped_age = outcome
        .cells
        .iter()
        .filter(|c| {
            c.pos.1 >= sea_level
                && strip_minecraft_prefix(c.name) == "kelp"
        })
        .last()
        .and_then(valid_age);
    outcome.cells.retain(|c| c.pos.1 < sea_level);
    let Some((top, body)) = outcome.cells.split_last_mut()
    else {
        return normalized(outcome);
    };
    for cell in body {
        if strip_minecraft_prefix(cell.name) == "kelp_plant" {
            cell.properties.clear();
        }
    }
    match strip_minecraft_prefix(top.name) {
        "kelp" | "kelp_plant" => {
            // A body tip's own `age` is palette noise,
            // never the head age: only a surviving head
            // or the clipped head supplies it.
            let own_age =
                (strip_minecraft_prefix(top.name) == "kelp")
                    .then(|| valid_age(top))
                    .flatten();
            let age = own_age
                .or(clipped_age)
                .unwrap_or_else(|| {
                    intern_int_property_value(
                        sample_int_provider(
                            HeightProvider::Uniform(
                                KELP_HEAD_AGE.0,
                                KELP_HEAD_AGE.1,
                            ),
                            rng,
                        ),
                    )
                });
            top.name = "kelp";
            top.properties = vec![("age", age)];
        }
        _ => {}
    }
    normalized(outcome)
}

#[cfg(all(test, feature = "g1-tests"))]
mod kelp_clip_truncation_tests {
    use super::*;

    // Clip x obstruction interaction (each pinned alone
    // in the main tests): origin 60, sea 63. The scan
    // is clipped at sea level BEFORE truncation, so a
    // blocker AT sea level (63) cannot headroom-cut
    // the below-sea column: sampled heights 1/2 keep
    // 1/2 cells and every height >= 3 clips to the
    // full 3 cells 60..=62 with the aged head promoted
    // to 62 (clip-after-truncate order used to cut
    // height >= 3 to 2 cells, head at 61). The same
    // stone over an origin at sea_level - 1 (62) keeps
    // the one head cell instead of truncating the
    // scan at origin + 1 to zero. A blocker just below
    // sea level (62) still truncates every height
    // >= 2 to the origin cell, and `prioritize_tip`
    // makes that survivor the aged head, never a
    // headless body the clip promotes.
    #[test]
    fn kelp_blocker_at_and_below_sea_level() {
        let mut seen_lens = [false; 4];
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 60, 0), 63, &mut rng,
                |_, y, _| {
                    Some(if y == 63 { "stone" } else { "water" })
                })
                .unwrap();
            assert!(out.placed, "seed {seed}");
            assert!((1..=3).contains(&out.cells.len()),
                "seed {seed}: {} cells", out.cells.len());
            seen_lens[out.cells.len()] = true;
            assert!(out.cells.iter().all(|c| c.pos.1 < 63),
                "seed {seed}: no cell at/above sea level");
            let expected: Vec<(i32, i32, i32)> = (0
                ..out.cells.len() as i32)
                .map(|dy| (0, 60 + dy, 0))
                .collect();
            assert_eq!(
                out.cells.iter().map(|c| c.pos)
                    .collect::<Vec<_>>(),
                expected,
                "seed {seed}"
            );
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| {
                c.name == "kelp_plant"
                    && c.properties.is_empty()
            }), "seed {seed}");
            assert_eq!(head[0].name, "kelp", "seed {seed}");
            assert!(matches!(
                head[0].properties.as_slice(),
                [("age", _)]
            ), "seed {seed}");
        }
        assert!(seen_lens[1] && seen_lens[2] && seen_lens[3],
            "heights 1, 2 and >=3 all occur: {seen_lens:?}");
        // Stone at sea level over origin sea_level - 1:
        // exactly the one aged head at 62 at every
        // sampled height, never truncated to zero.
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 62, 0), 63, &mut rng,
                |_, y, _| {
                    Some(if y == 63 { "stone" } else { "water" })
                })
                .unwrap();
            assert!(out.placed, "seed {seed}");
            assert_eq!(out.cells.len(), 1, "seed {seed}");
            assert_eq!(out.cells[0].pos, (0, 62, 0),
                "seed {seed}");
            assert_eq!(out.cells[0].name, "kelp",
                "seed {seed}");
            assert!(matches!(
                out.cells[0].properties.as_slice(),
                [("age", _)]
            ), "seed {seed}");
        }
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 60, 0), 63, &mut rng,
                |_, y, _| {
                    Some(if y == 62 { "stone" } else { "water" })
                })
                .unwrap();
            assert!(out.placed, "seed {seed}");
            assert_eq!(out.cells.len(), 1, "seed {seed}");
            assert_eq!(out.cells[0].pos, (0, 60, 0),
                "seed {seed}");
            assert_eq!(out.cells[0].name, "kelp",
                "seed {seed}");
            assert!(matches!(
                out.cells[0].properties.as_slice(),
                [("age", _)]
            ), "seed {seed}");
        }
    }

    // Production path end to end under both orders:
    // blocker AT sea level (scan clipped before
    // truncation, so the below-sea column survives
    // whole and the head is promoted by the write
    // clip), blocker just below sea level (truncation
    // shrinks the body, `prioritize_tip` keeps the
    // head), and origin at sea_level - 1 under surface
    // stone. In every case the outcome through
    // `remap_preset_cells` (what worldgen stamps) is
    // `kelp_plant` body cells with no properties under
    // exactly one head whose `kelp_age` is the drawn
    // 20..=23 age -- never the palette-default 0 the
    // head-only preset stamped -- and every drawn age
    // occurs across seeds.
    #[test]
    fn kelp_clip_truncate_body_and_age_through_remap() {
        let mut seen_ages = [false; 24];
        for (origin_y, blocker_y) in
            [(60, 63), (60, 62), (62, 63)]
        {
            for seed in 0..256 {
                let mut rng = LegacyRandom::new(seed);
                let raw = kelp_cells(
                    (0, origin_y, 0),
                    63,
                    &mut rng,
                    |_, y, _| {
                        Some(if y == blocker_y {
                            "stone"
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert!(raw.placed, "seed {seed}");
                assert!(
                    raw.cells.iter().all(|c| c.pos.1 < 63),
                    "seed {seed}: clip kept a surface cell"
                );
                let (body, head) =
                    raw.cells.split_at(raw.cells.len() - 1);
                assert!(body.iter().all(|c| {
                    c.name == "kelp_plant"
                        && c.properties.is_empty()
                }), "seed {seed}: body {body:?}");
                assert_eq!(head[0].name, "kelp",
                    "seed {seed}");
                let [("age", age)] =
                    head[0].properties.as_slice()
                else {
                    panic!(
                        "seed {seed}: head properties {:?}",
                        head[0].properties
                    );
                };
                let age: i32 = age.parse().unwrap();
                assert!((20..=23).contains(&age),
                    "seed {seed}: age {age}");
                seen_ages[age as usize] = true;
                let drawn = head[0].properties[0].1;
                let out = remap_preset_cells(raw).unwrap();
                assert!(out.cells.iter()
                    .all(|c| c.name == "kelp"));
                let (body, head) =
                    out.cells.split_at(out.cells.len() - 1);
                assert!(body.iter()
                    .all(|c| c.properties.is_empty()));
                assert_eq!(head[0].properties,
                    vec![("kelp_age", drawn)],
                    "seed {seed}");
            }
        }
        assert!(seen_ages[20..=23].iter().all(|&seen| seen),
            "drawn ages 20..=23 all occur: {seen_ages:?}");
    }

    // `finish_column_outcome` is the age provider's
    // safety net when the features bindings leave
    // `age` unbound: a head reporting the palette
    // default `age=0`, an unparseable age, or no age
    // property at all (upstream stripped the default)
    // must come back with a drawn 20..=23 age, while
    // an in-bounds drawn age is left byte-identical
    // and consumes no RNG (the bound-provider stream
    // must not gain a second draw). Body cells are
    // untouched: `kelp_plant` carries no age.
    #[test]
    fn kelp_head_age_drawn_when_missing_or_default() {
        let cell = |name, y, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, rng: &mut LegacyRandom| {
            finish_column_outcome(
                HorizonFeatureOutcome {
                    placed: true,
                    cells,
                },
                &["kelp_plant", "kelp"],
                &[("kelp", "age")],
                &[(
                    vec!["kelp"],
                    "age",
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                )],
                rng,
            )
        };
        for properties in
            [vec![], vec![("age", "0")], vec![("age", "x")]]
        {
            let mut seen_ages = [false; 24];
            // Spread seeds: consecutive small seeds are
            // correlated in Java's LCG -- the first
            // nextInt(4) is 2 for every seed in 0..256,
            // so that census could never see 20/21/23.
            for seed in (0..256).map(|seed| seed * 1000) {
                let mut rng = LegacyRandom::new(seed);
                let out = finish(
                    vec![
                        cell("kelp_plant", 50, vec![]),
                        cell("kelp", 51, properties.clone()),
                    ],
                    &mut rng,
                );
                assert!(out.cells[0].properties.is_empty());
                let [("age", age)] =
                    out.cells[1].properties.as_slice()
                else {
                    panic!(
                        "head properties {:?}",
                        out.cells[1].properties
                    );
                };
                let age: i32 = age.parse().unwrap();
                assert!((20..=23).contains(&age),
                    "age {age} from {properties:?}");
                // Exactly one draw: the stamped age is
                // that draw's value and the stream
                // advances by it alone.
                let mut expected_rng =
                    LegacyRandom::new(seed);
                assert_eq!(age, sample_int_provider(
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                    &mut expected_rng,
                ), "seed {seed} from {properties:?}");
                assert_eq!(rng.next_long(),
                    expected_rng.next_long(),
                    "seed {seed}: missing/default age \
                     must consume exactly one draw");
                seen_ages[age as usize] = true;
            }
            assert!(
                seen_ages[20..=23].iter().all(|&seen| seen),
                "ages 20..=23 all drawn from {properties:?}"
            );
        }
        // In-bounds age, bounds included: untouched,
        // no RNG consumed (no second draw on top of
        // the bound provider's).
        for age in ["20", "21", "22", "23"] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(
                vec![cell("kelp", 50, vec![("age", age)])],
                &mut rng,
            );
            assert_eq!(out.cells[0].properties,
                vec![("age", age)]);
            assert_eq!(rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "in-bounds age {age} consumed RNG");
        }
    }

    // The kept check must use the sampled support, not
    // `HeightProvider::bounds`: that interval folds
    // zero-weight entries and fills gaps between
    // disjoint weighted entries, so a palette-default
    // `age=0` hidden behind a zero-weight `Constant(0)`
    // (flat or nested) and a gap value `age=21` under
    // `[(20, w1), (23, w1)]` both looked drawn and
    // stamped with no RNG draw. Each must redraw
    // exactly the provider's sample; a samplable age
    // under the disjoint provider stays untouched and
    // consumes no RNG.
    #[test]
    fn randomized_age_kept_only_when_samplable() {
        let finish = |values, age, rng: &mut LegacyRandom| {
            finish_column_outcome(
                HorizonFeatureOutcome {
                    placed: true,
                    cells: vec![
                        crate::features::HorizonPlacedCell {
                            pos: (0, 51, 0),
                            name: "kelp",
                            properties: vec![("age", age)],
                        },
                    ],
                },
                &["kelp"],
                &[("kelp", "age")],
                &[(vec!["kelp"], "age", values)],
                rng,
            )
        };
        let redraws = [
            (
                HeightProvider::WeightedList(&[
                    (HeightProvider::Constant(0), 0),
                    (HeightProvider::Uniform(20, 23), 1),
                ]),
                "0",
            ),
            (
                HeightProvider::WeightedList(&[
                    (
                        HeightProvider::WeightedList(&[
                            (HeightProvider::Constant(0), 1),
                            (
                                HeightProvider::Uniform(20, 23),
                                1,
                            ),
                        ]),
                        0,
                    ),
                    (HeightProvider::Uniform(20, 23), 1),
                ]),
                "0",
            ),
            (
                HeightProvider::WeightedList(&[
                    (HeightProvider::Constant(20), 1),
                    (HeightProvider::Constant(23), 1),
                ]),
                "21",
            ),
        ];
        for (values, age) in redraws {
            let mut rng = LegacyRandom::new(7);
            let out = finish(values, age, &mut rng);
            let [("age", drawn)] =
                out.cells[0].properties.as_slice()
            else {
                panic!(
                    "head properties {:?}",
                    out.cells[0].properties
                );
            };
            let drawn: i32 = drawn.parse().unwrap();
            let mut expected_rng = LegacyRandom::new(7);
            assert_eq!(
                drawn,
                sample_int_provider(values, &mut expected_rng),
                "age {age} under {values:?} must redraw"
            );
            assert_eq!(
                rng.next_long(),
                expected_rng.next_long(),
                "age {age} under {values:?}: exactly one \
                 provider sample"
            );
        }
        let disjoint = HeightProvider::WeightedList(&[
            (HeightProvider::Constant(20), 1),
            (HeightProvider::Constant(23), 1),
        ]);
        for age in ["20", "23"] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(disjoint, age, &mut rng);
            assert_eq!(
                out.cells[0].properties,
                vec![("age", age)]
            );
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "samplable age {age} consumed RNG"
            );
        }
    }

    // Same safety net under the `minecraft:` spelling
    // remap/preserve accept: exact-name matching used
    // to skip a prefixed head entirely, so a missing
    // or unparseable age stamped the palette default
    // instead of drawing 20..=23. Non-canonical
    // in-bounds spellings (`020`/`+21`) and duplicate
    // ages with no valid entry redraw the same way;
    // a canonical in-bounds age (bounds included) and
    // a duplicate's first valid age stay untouched
    // and consume no RNG.
    #[test]
    fn kelp_prefixed_missing_or_unparseable_age_draws() {
        let cell = |properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, 51, 0),
                name: "minecraft:kelp",
                properties,
            }
        };
        let finish = |properties, rng: &mut LegacyRandom| {
            finish_column_outcome(
                HorizonFeatureOutcome {
                    placed: true,
                    cells: vec![cell(properties)],
                },
                &["kelp_plant", "kelp"],
                &[("kelp", "age")],
                &[(
                    vec!["kelp"],
                    "age",
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                )],
                rng,
            )
        };
        for properties in [
            vec![],
            vec![("age", "x")],
            vec![("age", "0")],
            vec![("age", "020")],
            vec![("age", "+21")],
            vec![("age", "19"), ("age", "x")],
        ] {
            let mut seen_ages = [false; 24];
            // Consecutive small seeds share the high
            // bits of the 48-bit Java LCG state, so
            // their first bounded draw is identical
            // (all age 22 for seeds 0..256); spread
            // the seed into the high bits so the
            // census below can see every age.
            for seed in (0..256).map(|seed| seed << 40) {
                let mut rng = LegacyRandom::new(seed);
                let out =
                    finish(properties.clone(), &mut rng);
                let [("age", age)] =
                    out.cells[0].properties.as_slice()
                else {
                    panic!(
                        "head properties {:?} from {properties:?}",
                        out.cells[0].properties
                    );
                };
                let age: i32 = age.parse().unwrap();
                assert!((20..=23).contains(&age),
                    "age {age} from {properties:?}");
                let mut expected_rng =
                    LegacyRandom::new(seed);
                assert_eq!(age, sample_int_provider(
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                    &mut expected_rng,
                ), "seed {seed} from {properties:?}");
                assert_eq!(rng.next_long(),
                    expected_rng.next_long(),
                    "seed {seed}: {properties:?} must consume exactly one draw");
                seen_ages[age as usize] = true;
            }
            assert!(
                seen_ages[20..=23].iter().all(|&seen| seen),
                "ages 20..=23 all drawn from {properties:?}"
            );
        }
        // In-bounds untouched, no RNG; duplicates keep
        // the first valid age as the single entry.
        for (properties, kept) in [
            (vec![("age", "20")], "20"),
            (vec![("age", "23")], "23"),
            (vec![("age", "x"), ("age", "22")], "22"),
            (vec![("age", "21"), ("age", "x")], "21"),
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(properties.clone(), &mut rng);
            assert_eq!(out.cells[0].properties,
                vec![("age", kept)], "{properties:?}");
            assert_eq!(rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "{properties:?} consumed RNG");
        }
    }

    // Combination pin: prefixed spelling, missing
    // age, and duplicate `age` entries together.
    // The pins above split these apart (prefixed
    // missing/unparseable in `finish_column_outcome`,
    // duplicates mostly unprefixed, prefixed missing
    // only on a clipped head), so a regression that
    // only breaks the combination -- e.g. duplicate
    // collapse keyed on the exact unprefixed name, or
    // last-valid instead of first-valid winning --
    // would pass them. Missing age (extra palette
    // properties only included) draws exactly one
    // 20..=23 age; duplicates collapse to ONE entry:
    // the first canonical in-bounds age when one
    // exists (distinct valid ages pin first, not
    // last/max), else the single drawn value. Same
    // through clip + remap for a surviving prefixed
    // head with no age and a clipped prefixed head
    // carrying duplicates.
    #[test]
    fn kelp_prefixed_missing_age_draws_and_duplicates_collapse(
    ) {
        let finish = |properties, rng: &mut LegacyRandom| {
            finish_column_outcome(
                HorizonFeatureOutcome {
                    placed: true,
                    cells: vec![
                        crate::features::HorizonPlacedCell {
                            pos: (0, 51, 0),
                            name: "minecraft:kelp",
                            properties,
                        },
                    ],
                },
                &["kelp_plant", "kelp"],
                &[("kelp", "age")],
                &[(
                    vec!["kelp"],
                    "age",
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                )],
                rng,
            )
        };
        let drawn_age = |seed, rng: &mut LegacyRandom| {
            let mut expected_rng = LegacyRandom::new(seed);
            let drawn = sample_int_provider(
                HeightProvider::Uniform(
                    KELP_HEAD_AGE.0,
                    KELP_HEAD_AGE.1,
                ),
                &mut expected_rng,
            );
            assert!((20..=23).contains(&drawn));
            assert_eq!(
                rng.next_long(),
                expected_rng.next_long(),
                "seed {seed}: exactly one draw"
            );
            drawn
        };
        // Missing age draws, extra palette property
        // or not; every drawn age occurs. Seeds are
        // spread by a large odd multiplier: consecutive
        // small seeds are correlated in Java's 48-bit
        // LCG (Horizon's LegacyRandom), so seeds
        // 0..256 all draw the same first
        // `nextInt(4)` and could never cover 20..=23.
        for properties in
            [vec![], vec![("berries", "true")]]
        {
            let mut seen_ages = [false; 24];
            for seed in 0..256i64 {
                let seed = seed.wrapping_mul(2_654_435_761);
                let mut rng = LegacyRandom::new(seed);
                let out =
                    finish(properties.clone(), &mut rng);
                let [("age", age)] =
                    out.cells[0].properties.as_slice()
                else {
                    panic!(
                        "head properties {:?} from \
                         {properties:?}",
                        out.cells[0].properties
                    );
                };
                let age: i32 = age.parse().unwrap();
                assert_eq!(age, drawn_age(seed, &mut rng),
                    "seed {seed} from {properties:?}");
                seen_ages[age as usize] = true;
            }
            assert!(
                seen_ages[20..=23].iter().all(|&seen| seen),
                "ages 20..=23 all drawn from {properties:?}"
            );
        }
        // Duplicate distinct valid ages collapse to
        // the FIRST valid entry, no RNG consumed.
        for (properties, kept) in [
            (vec![("age", "21"), ("age", "23")], "21"),
            (vec![("age", "23"), ("age", "21")], "23"),
            (
                vec![
                    ("age", "x"),
                    ("age", "22"),
                    ("age", "20"),
                ],
                "22",
            ),
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(properties.clone(), &mut rng);
            assert_eq!(
                out.cells[0].properties,
                vec![("age", kept)],
                "{properties:?} must collapse to first \
                 valid age"
            );
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "{properties:?} consumed RNG"
            );
        }
        // Duplicates with no valid entry collapse to
        // the single drawn age, exactly one draw.
        for properties in [
            vec![("age", "19"), ("age", "x")],
            vec![("age", "x"), ("age", "24")],
            vec![("age", "020"), ("age", "+21")],
        ] {
            for seed in 0..64 {
                let mut rng = LegacyRandom::new(seed);
                let out =
                    finish(properties.clone(), &mut rng);
                let [("age", age)] =
                    out.cells[0].properties.as_slice()
                else {
                    panic!(
                        "head properties {:?} from \
                         {properties:?}",
                        out.cells[0].properties
                    );
                };
                assert_eq!(
                    age.parse::<i32>().unwrap(),
                    drawn_age(seed, &mut rng),
                    "seed {seed} from {properties:?}"
                );
            }
        }
        // Through clip + remap (what worldgen
        // stamps): surviving prefixed head missing
        // its age draws one; clipped prefixed head
        // duplicates promote the first valid age
        // with no draw, or collapse to the drawn
        // age when none is valid. Body stamps
        // ageless either way.
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let stamp = |cells, rng: &mut LegacyRandom| {
            remap_preset_cells(
                preserve_kelp_age_through_clip(
                    HorizonFeatureOutcome {
                        placed: true,
                        cells,
                    },
                    63,
                    rng,
                ),
            )
            .unwrap()
        };
        let mut rng = LegacyRandom::new(7);
        let out = stamp(
            vec![
                cell(50, "minecraft:kelp_plant", vec![]),
                cell(51, "minecraft:kelp", vec![]),
            ],
            &mut rng,
        );
        let drawn = drawn_age(7, &mut rng).to_string();
        assert!(out.cells[0].properties.is_empty());
        assert_eq!(
            out.cells[1].properties,
            vec![("kelp_age", drawn.as_str())],
            "surviving prefixed missing age must draw"
        );
        for (properties, kept) in [
            (vec![("age", "21"), ("age", "23")], "21"),
            (vec![("age", "23"), ("age", "21")], "23"),
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = stamp(
                vec![
                    cell(
                        62,
                        "minecraft:kelp_plant",
                        vec![],
                    ),
                    cell(63, "minecraft:kelp", properties),
                ],
                &mut rng,
            );
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "clipped duplicate valid age drew RNG"
            );
            assert_eq!(out.cells.len(), 1);
            assert_eq!(
                out.cells[0].properties,
                vec![("kelp_age", kept)],
                "clipped duplicates keep first valid age"
            );
        }
        let mut rng = LegacyRandom::new(7);
        let out = stamp(
            vec![
                cell(62, "minecraft:kelp_plant", vec![]),
                cell(
                    63,
                    "minecraft:kelp",
                    vec![("age", "19"), ("age", "x")],
                ),
            ],
            &mut rng,
        );
        let drawn = drawn_age(7, &mut rng).to_string();
        assert_eq!(out.cells.len(), 1);
        assert_eq!(
            out.cells[0].properties,
            vec![("kelp_age", drawn.as_str())],
            "clipped duplicates with no valid age \
             collapse to the drawn age"
        );
    }

    // Promotion must inherit the DRAWN head age, not
    // just carry some age: existing pins only check an
    // `age` key exists on the promoted tip, so stamping
    // a fixed/default age (or the first cell's empty
    // properties) would pass them while changing the
    // growth state of every clipped column. Same seed,
    // origin 58: sea 100 never clips (sampled total
    // 1..=11, tip at most 68); sea 63 clips a
    // total>=6 head at/above 63, promoting the body cell
    // at 62. That
    // promoted head's properties must equal
    // the unclipped head's byte for byte, the surviving
    // body below it must be untouched, and the clip
    // must not consume or skip any RNG draw.
    #[test]
    fn clipped_head_age_is_inherited_exactly() {
        let mut promoted = 0;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let full = kelp_cells((0, 58, 0), 100, &mut rng,
                |_, _, _| Some("water")).unwrap();
            let mut clipped_rng = LegacyRandom::new(seed);
            let clipped = kelp_cells(
                (0, 58, 0), 63, &mut clipped_rng,
                |_, _, _| Some("water")).unwrap();
            assert_eq!(
                rng.next_long(),
                clipped_rng.next_long(),
                "seed {seed}: clip changed RNG draws"
            );
            if full.cells.len() < 6 {
                // Tip below sea level: no clip, no
                // promotion, outcomes identical.
                assert_eq!(clipped.cells.len(),
                    full.cells.len(), "seed {seed}");
                for (a, b) in clipped.cells.iter()
                    .zip(&full.cells)
                {
                    assert_eq!(
                        (a.pos, a.name, &a.properties),
                        (b.pos, b.name, &b.properties),
                        "seed {seed}"
                    );
                }
                continue;
            }
            promoted += 1;
            assert!(full.cells.last().unwrap().pos.1 >= 63,
                "seed {seed}");
            assert_eq!(clipped.cells.len(), 5,
                "seed {seed}");
            for (a, b) in clipped.cells[..4].iter()
                .zip(&full.cells[..4])
            {
                assert_eq!(
                    (a.pos, a.name, &a.properties),
                    (b.pos, b.name, &b.properties),
                    "seed {seed}: body below promotion"
                );
            }
            let top = &clipped.cells[4];
            assert_eq!(top.pos, (0, 62, 0), "seed {seed}");
            assert_eq!(top.name, "kelp", "seed {seed}");
            assert_eq!(
                top.properties,
                full.cells.last().unwrap().properties,
                "seed {seed}: promoted age must be the \
                 drawn head age"
            );
        }
        assert!(promoted >= 10,
            "total>=6 promotion exercised: {promoted}");
    }

    // The exact-age pin above clips only the head
    // itself, so taking the FIRST clipped cell's
    // properties would pass it. Sea 61 over origin
    // 58 clips body cells too (height >= 5 loses a
    // body cell and the head): the promoted tip at
    // 60 must still inherit the drawn head age, not
    // a clipped body's empty properties. Stone
    // strictly ABOVE sea level (62..=64, not just at
    // 61) must also be masked by the scan clip: the
    // outcome and RNG draws are identical to the
    // all-water clip, so masking only `y == sea`
    // would let that stone truncate the column.
    #[test]
    fn multi_cell_clip_promotes_drawn_age_past_blocker_above_sea() {
        let mut multi_clipped = 0;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let full = kelp_cells((0, 58, 0), 100, &mut rng,
                |_, _, _| Some("water")).unwrap();
            let mut clipped_rng = LegacyRandom::new(seed);
            let clipped = kelp_cells(
                (0, 58, 0), 61, &mut clipped_rng,
                |_, _, _| Some("water")).unwrap();
            let mut stone_rng = LegacyRandom::new(seed);
            let stone = kelp_cells(
                (0, 58, 0), 61, &mut stone_rng,
                |_, y, _| Some(if (62..=64).contains(&y) {
                    "stone"
                } else {
                    "water"
                })).unwrap();
            let next_draw = rng.next_long();
            assert_eq!(next_draw,
                clipped_rng.next_long(), "seed {seed}");
            assert_eq!(clipped.cells.len(),
                stone.cells.len(), "seed {seed}");
            for (a, b) in clipped.cells.iter()
                .zip(&stone.cells)
            {
                assert_eq!(
                    (a.pos, a.name, &a.properties),
                    (b.pos, b.name, &b.properties),
                    "seed {seed}: above-sea stone leaked"
                );
            }
            assert_eq!(next_draw,
                stone_rng.next_long(), "seed {seed}");
            if full.cells.len() <= 3 {
                assert_eq!(clipped.cells.len(),
                    full.cells.len(), "seed {seed}");
                continue;
            }
            if full.cells.len() >= 5 {
                multi_clipped += 1;
            }
            assert_eq!(clipped.cells.len(), 3,
                "seed {seed}");
            for (a, b) in clipped.cells[..2].iter()
                .zip(&full.cells[..2])
            {
                assert_eq!(
                    (a.pos, a.name, &a.properties),
                    (b.pos, b.name, &b.properties),
                    "seed {seed}: body below promotion"
                );
            }
            let top = &clipped.cells[2];
            assert_eq!(top.pos, (0, 60, 0), "seed {seed}");
            assert_eq!(top.name, "kelp", "seed {seed}");
            assert_eq!(top.properties,
                full.cells.last().unwrap().properties,
                "seed {seed}: promoted age must skip \
                 clipped body cells");
        }
        assert!(multi_clipped >= 10,
            "body+head clip exercised: {multi_clipped}");
    }

    // End-to-end age preservation through clip +
    // remap (what worldgen stamps), on synthetic raw
    // outcomes the sampled tests cannot produce:
    // prefixed names (accepted by remap, but the old
    // exact-name clip never promoted them), extra
    // palette properties on body/head, a body carrying
    // `age`, and a missing/default head age. Stamped
    // output must always be: body `kelp` with NO age
    // property at all, tip `kelp` with exactly
    // `kelp_age` = the drawn head age. A valid age is
    // preserved byte-identical and consumes no RNG;
    // only a missing/default/headless age draws one
    // from the generated 20..=23 range.
    #[test]
    fn kelp_age_preserved_body_absent_head_present() {
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, sea, rng: &mut LegacyRandom| {
            remap_preset_cells(preserve_kelp_age_through_clip(
                HorizonFeatureOutcome {
                    placed: true,
                    cells,
                },
                sea,
                rng,
            ))
            .unwrap()
        };
        // Prefixed, extra props, body age: preserved
        // head age, ageless stamped body, no RNG draw.
        let mut rng = LegacyRandom::new(7);
        let out = finish(
            vec![
                cell(50, "minecraft:kelp_plant",
                    vec![("age", "20"),
                        ("berries", "true")]),
                cell(51, "minecraft:kelp",
                    vec![("berries", "true"),
                        ("age", "21")]),
            ],
            63,
            &mut rng,
        );
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long(),
            "valid age must not consume RNG");
        assert!(out.cells.iter().all(|c| c.name == "kelp"));
        assert!(out.cells[0].properties.is_empty(),
            "stamped body carries no age: {:?}",
            out.cells[0].properties);
        assert_eq!(out.cells[1].properties,
            vec![("kelp_age", "21")]);
        // Clipped prefixed head: its age (only) is
        // promoted onto the surviving body tip.
        let mut rng = LegacyRandom::new(7);
        let out = finish(
            vec![
                cell(61, "kelp_plant", vec![("age", "20")]),
                cell(62, "minecraft:kelp_plant", vec![]),
                cell(63, "minecraft:kelp",
                    vec![("age", "22"),
                        ("berries", "true")]),
            ],
            63,
            &mut rng,
        );
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long(),
            "clipped in-bounds age must not consume RNG");
        assert_eq!(out.cells.len(), 2);
        assert!(out.cells[0].properties.is_empty());
        assert_eq!(out.cells[1].pos, (0, 62, 0));
        assert_eq!(out.cells[1].properties,
            vec![("kelp_age", "22")]);
        // Missing / palette-default / headless: a
        // drawn 20..=23 age is stamped, body ageless.
        for cells in [
            vec![
                cell(50, "kelp_plant", vec![("age", "20")]),
                cell(51, "kelp", vec![]),
            ],
            vec![
                cell(50, "kelp_plant", vec![]),
                cell(51, "kelp", vec![("age", "0")]),
            ],
            vec![
                cell(50, "kelp_plant", vec![]),
                cell(51, "kelp_plant", vec![("age", "20")]),
            ],
        ] {
            let mut seen_ages = [false; 24];
            // Seeds spaced by a large odd stride, not
            // consecutive: the drawn age is the FIRST
            // draw of a fresh Java LCG stream with a
            // power-of-two bound (4), so consecutive
            // small seeds are perfectly correlated
            // there -- seeds 0..256 all draw 2 (age
            // 22), which says nothing about the
            // 20..=23 range. Every assert below,
            // including the census, is unchanged.
            for seed in (0..256_i64).map(|i| i * 1_000_003) {
                let mut rng = LegacyRandom::new(seed);
                let out = finish(cells.clone(), 63, &mut rng);
                assert!(out.cells[0].properties.is_empty());
                let [("kelp_age", age)] =
                    out.cells[1].properties.as_slice()
                else {
                    panic!("stamped head {:?}",
                        out.cells[1].properties);
                };
                let age: i32 = age.parse().unwrap();
                assert!((20..=23).contains(&age),
                    "drawn stamped kelp_age {age}");
                // Exactly one draw, and it is the
                // stamped value.
                let mut expected_rng =
                    LegacyRandom::new(seed);
                assert_eq!(age, sample_int_provider(
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                    &mut expected_rng,
                ), "seed {seed}");
                assert_eq!(rng.next_long(),
                    expected_rng.next_long(),
                    "seed {seed}: missing age must \
                     consume exactly one draw");
                seen_ages[age as usize] = true;
            }
            assert!(
                seen_ages[20..=23].iter().all(|&seen| seen),
                "ages 20..=23 all drawn: {seen_ages:?}"
            );
        }
    }

    // Promotion precedence pins the synthetic cases
    // above leave open: the promoted tip is a body
    // cell, so its own palette `age`/extra properties
    // are noise -- the clipped head's drawn age wins
    // byte for byte, every surviving body cell below
    // stamps ageless, and no RNG is consumed. The
    // same holds when the clip leaves a single body
    // cell (promoted alone, no body under it), and
    // when it leaves nothing: empty, not placed, and
    // no age is drawn for a column that stamps zero
    // cells.
    #[test]
    fn kelp_clip_promotion_body_ageless_tip_age() {
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, sea, rng: &mut LegacyRandom| {
            remap_preset_cells(preserve_kelp_age_through_clip(
                HorizonFeatureOutcome {
                    placed: true,
                    cells,
                },
                sea,
                rng,
            ))
            .unwrap()
        };
        // Promoted tip carries its own age 20 plus an
        // extra property; clipped head drew 23.
        let mut rng = LegacyRandom::new(7);
        let out = finish(
            vec![
                cell(60, "kelp_plant",
                    vec![("age", "21"),
                        ("berries", "true")]),
                cell(61, "minecraft:kelp_plant",
                    vec![("age", "22")]),
                cell(62, "kelp_plant",
                    vec![("berries", "true"),
                        ("age", "20")]),
                cell(63, "minecraft:kelp",
                    vec![("age", "23"),
                        ("berries", "true")]),
            ],
            63,
            &mut rng,
        );
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long(),
            "clipped drawn age must not consume RNG");
        assert_eq!(out.cells.len(), 3);
        assert!(out.cells.iter().all(|c| c.name == "kelp"));
        let (body, tip) =
            out.cells.split_at(out.cells.len() - 1);
        assert!(body.iter().all(|c| c.properties.is_empty()),
            "stamped body must be ageless: {body:?}");
        assert_eq!(tip[0].pos, (0, 62, 0));
        assert_eq!(tip[0].properties,
            vec![("kelp_age", "23")],
            "tip age is the clipped head's, not the \
             promoted body's own palette age");
        // Single surviving body cell: promoted alone.
        let mut rng = LegacyRandom::new(7);
        let out = finish(
            vec![
                cell(62, "kelp_plant",
                    vec![("age", "20")]),
                cell(63, "kelp", vec![("age", "21")]),
            ],
            63,
            &mut rng,
        );
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long());
        assert!(out.placed);
        assert_eq!(out.cells.len(), 1);
        assert_eq!(out.cells[0].name, "kelp");
        assert_eq!(out.cells[0].properties,
            vec![("kelp_age", "21")]);
        // Clip removes every cell: nothing promoted,
        // no age drawn, outcome not placed.
        let mut rng = LegacyRandom::new(7);
        let out = finish(
            vec![
                cell(63, "kelp_plant", vec![]),
                cell(64, "kelp", vec![("age", "22")]),
            ],
            63,
            &mut rng,
        );
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long(),
            "empty clip must not draw an age");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
    }

    // Prefixed-promotion pin, the combination the
    // pins above split apart: EVERY cell carries the
    // `minecraft:` spelling and the promoted tip is
    // a `minecraft:kelp_plant` body cell, so no age
    // can come from the tip itself -- not even a
    // valid-range palette `age` it carries. A valid
    // drawn-range age on the clipped
    // `minecraft:kelp` head (bounds included) is
    // promoted byte-identical and consumes NO RNG;
    // an age is drawn ONLY when no valid age
    // survives anywhere -- clipped head missing /
    // palette-default / out-of-range / wrong-key, a
    // headless prefixed body with no clipped head
    // at all, a promoted tip whose own palette age
    // is the only age present, or a single surviving
    // prefixed body cell -- and then exactly one
    // 20..=23 draw,
    // which is the stamped value. Surviving body
    // below the tip stamps ageless either way, its
    // palette `age`/extra properties cleared.
    #[test]
    fn kelp_clip_prefixed_promoted_ageless_tip_draws_only_if_no_valid_age(
    ) {
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, rng: &mut LegacyRandom| {
            remap_preset_cells(
                preserve_kelp_age_through_clip(
                    HorizonFeatureOutcome {
                        placed: true,
                        cells,
                    },
                    63,
                    rng,
                ),
            )
            .unwrap()
        };
        // Ageless prefixed body 60..=62 (noise below
        // the tip) under a clipped prefixed head.
        let body = || {
            vec![
                cell(60, "minecraft:kelp_plant",
                    vec![("age", "21"),
                        ("berries", "true")]),
                cell(61, "minecraft:kelp_plant",
                    vec![("berries", "true")]),
                cell(62, "minecraft:kelp_plant", vec![]),
            ]
        };
        // Valid clipped age survives: promoted, no
        // draw, stamped body ageless.
        for age in ["20", "21", "22", "23"] {
            let mut cells = body();
            cells.push(cell(63, "minecraft:kelp",
                vec![("berries", "true"),
                    ("age", age)]));
            let mut rng = LegacyRandom::new(7);
            let out = finish(cells, &mut rng);
            assert_eq!(rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "valid clipped age {age} consumed RNG");
            assert!(out.placed);
            assert_eq!(out.cells.len(), 3);
            assert!(out.cells.iter()
                .all(|c| c.name == "kelp"));
            let (below, tip) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(below.iter()
                .all(|c| c.properties.is_empty()),
                "stamped body must be ageless: {below:?}");
            assert_eq!(tip[0].pos, (0, 62, 0));
            assert_eq!(tip[0].properties,
                vec![("kelp_age", age)]);
        }
        // No valid age survives: exactly one draw,
        // and it is the stamped tip age.
        let mut no_valid = Vec::new();
        for head in [
            vec![],
            vec![("age", "0")],
            vec![("age", "24")],
            vec![("age", "x")],
            vec![("kelp_age", "22")],
        ] {
            let mut cells = body();
            cells.push(cell(63, "minecraft:kelp", head));
            no_valid.push(cells);
        }
        // Headless: no clipped head at all.
        no_valid.push(body());
        // Single surviving prefixed body cell.
        no_valid.push(vec![
            cell(62, "minecraft:kelp_plant", vec![]),
            cell(63, "minecraft:kelp", vec![]),
        ]);
        // Promoted prefixed body tip carrying its
        // own valid-range palette age (plus an extra
        // property) is still body, not a head: with
        // no valid clipped-head age that age must
        // NOT be promoted -- exactly one draw below
        // supplies the stamped tip age instead.
        let mut tip_aged = body();
        tip_aged[2].properties =
            vec![("age", "20"), ("berries", "true")];
        tip_aged.push(cell(63, "minecraft:kelp", vec![]));
        no_valid.push(tip_aged);
        // Same, single surviving prefixed body cell
        // whose own age is in range, clipped head
        // age out of range.
        no_valid.push(vec![
            cell(62, "minecraft:kelp_plant",
                vec![("age", "23")]),
            cell(63, "minecraft:kelp",
                vec![("age", "24")]),
        ]);
        for cells in no_valid {
            let mut rng = LegacyRandom::new(7);
            let out = finish(cells, &mut rng);
            let mut expected_rng = LegacyRandom::new(7);
            let drawn = sample_int_provider(
                HeightProvider::Uniform(
                    KELP_HEAD_AGE.0,
                    KELP_HEAD_AGE.1,
                ),
                &mut expected_rng,
            );
            assert!((20..=23).contains(&drawn));
            assert_eq!(rng.next_long(),
                expected_rng.next_long(),
                "no valid age must consume exactly                  one draw");
            assert!(out.placed);
            assert!(out.cells.iter()
                .all(|c| c.name == "kelp"));
            let (below, tip) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(below.iter()
                .all(|c| c.properties.is_empty()),
                "stamped body must be ageless: {below:?}");
            assert_eq!(tip[0].pos, (0, 62, 0));
            let drawn = drawn.to_string();
            assert_eq!(tip[0].properties,
                vec![("kelp_age", drawn.as_str())]);
        }
    }

    // Age-validity pin for the clip finish: the
    // synthetic pins above cover a missing age and
    // the palette default `0`, but not ages that are
    // present yet outside the drawn range or
    // non-canonical. `preserve_kelp_age_through_clip`
    // keeps only a canonical drawn-range age
    // (20..=23, two digits): 19/24/25 are legal
    // Bedrock `kelp_age` values remap would accept,
    // yet they are not ages this preset draws, so
    // keeping one would stamp a growth state no
    // sampled column produces; `020`/`+21`/padded/
    // unparseable spellings and an age under the
    // wrong key likewise redraw. Exactly one draw,
    // and it is the stamped value, whether the
    // invalid head survives below sea level or is
    // clipped and its body tip promoted. Duplicate
    // `age` entries resolve to the first VALID one
    // (an invalid first entry does not poison a
    // valid second, a valid first wins), consuming
    // no RNG; duplicates with no valid entry redraw.
    #[test]
    fn kelp_invalid_or_duplicate_head_age_redraws() {
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, rng: &mut LegacyRandom| {
            remap_preset_cells(
                preserve_kelp_age_through_clip(
                    HorizonFeatureOutcome {
                        placed: true,
                        cells,
                    },
                    63,
                    rng,
                ),
            )
            .unwrap()
        };
        // Present-but-invalid head ages redraw,
        // surviving head and clipped head alike.
        for properties in [
            vec![("age", "19")],
            vec![("age", "24")],
            vec![("age", "25")],
            vec![("age", "020")],
            vec![("age", "+21")],
            vec![("age", "21 ")],
            vec![("age", "x")],
            vec![("age", "")],
            vec![("kelp_age", "22")],
            vec![("Age", "22")],
            vec![("age", "19"), ("age", "24")],
        ] {
            for cells in [
                vec![
                    cell(50, "kelp_plant", vec![]),
                    cell(51, "kelp", properties.clone()),
                ],
                vec![
                    cell(62, "kelp_plant", vec![]),
                    cell(63, "kelp", properties.clone()),
                ],
            ] {
                let mut rng = LegacyRandom::new(7);
                let out = finish(cells, &mut rng);
                let mut expected_rng =
                    LegacyRandom::new(7);
                let drawn = sample_int_provider(
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                    &mut expected_rng,
                );
                assert!((20..=23).contains(&drawn));
                let drawn = drawn.to_string();
                assert_eq!(
                    out.cells.last().unwrap().properties,
                    vec![("kelp_age", drawn.as_str())],
                    "{properties:?} must redraw"
                );
                assert_eq!(
                    rng.next_long(),
                    expected_rng.next_long(),
                    "{properties:?}: exactly one draw"
                );
                assert!(out.cells[..out.cells.len() - 1]
                    .iter()
                    .all(|c| c.properties.is_empty()));
            }
        }
        // Duplicate ages: first valid wins, no draw,
        // surviving or clipped/promoted.
        for (properties, kept) in [
            (vec![("age", "19"), ("age", "22")], "22"),
            (vec![("age", "22"), ("age", "19")], "22"),
            (vec![("age", "x"), ("age", "23")], "23"),
        ] {
            for cells in [
                vec![
                    cell(50, "kelp_plant", vec![]),
                    cell(51, "kelp", properties.clone()),
                ],
                vec![
                    cell(62, "kelp_plant", vec![]),
                    cell(63, "kelp", properties.clone()),
                ],
            ] {
                let mut rng = LegacyRandom::new(7);
                let out = finish(cells, &mut rng);
                assert_eq!(
                    out.cells.last().unwrap().properties,
                    vec![("kelp_age", kept)],
                    "{properties:?} keeps first valid age"
                );
                assert_eq!(
                    rng.next_long(),
                    LegacyRandom::new(7).next_long(),
                    "{properties:?} consumed RNG"
                );
            }
        }
    }

    // Duplicate-age precedence ACROSS cells, which
    // the single-head duplicate pins above cannot
    // distinguish: within one head the first valid
    // `age` wins, but when the surviving head, the
    // clipped head, and body cells ALL carry
    // duplicates, the winner is ordered by cell --
    // surviving head first, then the clipped head,
    // never a body cell -- and only the LAST
    // clipped `kelp` cell is consulted for the
    // fallback. Every outcome collapses to exactly
    // one `kelp_age` on the tip and no age on body
    // cells; a kept age consumes no RNG, and when
    // no consulted cell has a valid entry exactly
    // one age is drawn (body duplicates and an
    // earlier clipped head do not rescue it).
    #[test]
    fn kelp_clip_duplicate_age_precedence_across_cells(
    ) {
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, rng: &mut LegacyRandom| {
            remap_preset_cells(
                preserve_kelp_age_through_clip(
                    HorizonFeatureOutcome {
                        placed: true,
                        cells,
                    },
                    63,
                    rng,
                ),
            )
            .unwrap()
        };
        // Kept-age cases: surviving duplicates beat
        // clipped duplicates (body duplicates are
        // cleared, never consulted); surviving
        // duplicates with no valid entry fall back
        // to the clipped head's first valid entry,
        // even non-adjacent among extra properties;
        // a promoted body tip's duplicates lose to
        // the clipped head; and among clipped heads
        // only the last one's duplicates count.
        for (cells, kept) in [
            (
                vec![
                    cell(
                        61,
                        "kelp_plant",
                        vec![("age", "20"), ("age", "23")],
                    ),
                    cell(
                        62,
                        "kelp",
                        vec![("age", "21"), ("age", "23")],
                    ),
                    cell(
                        63,
                        "kelp",
                        vec![("age", "20"), ("age", "22")],
                    ),
                ],
                "21",
            ),
            (
                vec![
                    cell(61, "kelp_plant", vec![]),
                    cell(
                        62,
                        "kelp",
                        vec![("age", "19"), ("age", "x")],
                    ),
                    cell(
                        63,
                        "kelp",
                        vec![
                            ("age", "x"),
                            ("berries", "true"),
                            ("age", "22"),
                            ("age", "20"),
                        ],
                    ),
                ],
                "22",
            ),
            (
                vec![
                    cell(61, "kelp_plant", vec![]),
                    cell(
                        62,
                        "kelp_plant",
                        vec![("age", "23"), ("age", "20")],
                    ),
                    cell(
                        63,
                        "kelp",
                        vec![("age", "21"), ("age", "23")],
                    ),
                ],
                "21",
            ),
            (
                vec![
                    cell(62, "kelp_plant", vec![]),
                    cell(63, "kelp", vec![("age", "20")]),
                    cell(
                        64,
                        "kelp",
                        vec![("age", "23"), ("age", "21")],
                    ),
                ],
                "23",
            ),
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(cells, &mut rng);
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "kept {kept} consumed RNG"
            );
            assert!(
                out.cells[..out.cells.len() - 1]
                    .iter()
                    .all(|c| c.properties.is_empty()),
                "kept {kept}: body must stamp ageless"
            );
            assert_eq!(
                out.cells.last().unwrap().properties,
                vec![("kelp_age", kept)],
                "duplicate-age precedence across cells"
            );
        }
        // No consulted valid entry redraws exactly
        // one age: a promoted tip's valid duplicates
        // do not substitute for the clipped head's
        // invalid duplicates, and an earlier clipped
        // head's valid age does not rescue the last
        // clipped head's invalid duplicates.
        for cells in [
            vec![
                cell(61, "kelp_plant", vec![]),
                cell(
                    62,
                    "kelp_plant",
                    vec![("age", "23"), ("age", "20")],
                ),
                cell(
                    63,
                    "kelp",
                    vec![("age", "19"), ("age", "24")],
                ),
            ],
            vec![
                cell(62, "kelp_plant", vec![]),
                cell(63, "kelp", vec![("age", "22")]),
                cell(
                    64,
                    "kelp",
                    vec![("age", "19"), ("age", "x")],
                ),
            ],
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(cells, &mut rng);
            let mut expected_rng = LegacyRandom::new(7);
            let drawn = sample_int_provider(
                HeightProvider::Uniform(
                    KELP_HEAD_AGE.0,
                    KELP_HEAD_AGE.1,
                ),
                &mut expected_rng,
            )
            .to_string();
            assert!(
                out.cells[..out.cells.len() - 1]
                    .iter()
                    .all(|c| c.properties.is_empty()),
                "redraw: body must stamp ageless"
            );
            assert_eq!(
                out.cells.last().unwrap().properties,
                vec![("kelp_age", drawn.as_str())],
                "no consulted valid duplicate must redraw"
            );
            assert_eq!(
                rng.next_long(),
                expected_rng.next_long(),
                "exactly one draw"
            );
        }
    }

    // Clip pins past the at-sea-level cases above: a
    // blocker strictly ABOVE sea level (not only at
    // it), an unresolved (`None`) cell at/above sea
    // level, origins at/above sea level, and a
    // negative sea level. The scan clip is
    // `y >= sea_level`, so above-surface cells read
    // as air whatever the snapshot holds there and
    // cannot headroom-truncate the below-sea column;
    // narrowing it to `y == sea_level` (or consulting
    // the snapshot above the surface at all) would
    // shorten tall samples here while passing every
    // at-sea-level pin. Same-seed equality with the
    // all-water outcome pins positions, body/head
    // split, and the promoted head's age together.
    #[test]
    fn kelp_clip_above_sea_blockers_and_origins() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let mut clipped = 0;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((0, 58, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            // Origin 58, sea 63: at most the 5 cells
            // 58..=62 survive, `sea_level - 1` (62)
            // included, nothing at/above 63.
            assert!(base.placed, "seed {seed}");
            assert!((1..=5).contains(&base.cells.len()),
                "seed {seed}");
            assert!(base.cells.iter().all(|c| c.pos.1 < 63),
                "seed {seed}");
            clipped += usize::from(base.cells.len() == 5);
            for blocker_y in [64, 65, 69, 70] {
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (0, 58, 0),
                    63,
                    &mut rng,
                    |_, y, _| {
                        Some(if y == blocker_y {
                            "stone"
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(shape(&out), shape(&base),
                    "seed {seed} blocker {blocker_y}");
                assert_eq!(out.placed, base.placed,
                    "seed {seed} blocker {blocker_y}");
            }
            // Unresolved above the surface reads as
            // air too, never as a truncating blocker.
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 58, 0), 63, &mut rng,
                |_, y, _| {
                    if y >= 63 { None } else { Some("water") }
                })
                .unwrap();
            assert_eq!(shape(&out), shape(&base),
                "seed {seed} unresolved above sea");
        }
        assert!(clipped >= 50,
            "clip must actually bind: {clipped}/256 full");
        // Origin at or above sea level: every sampled
        // cell is clipped, `placed` recomputed false,
        // at every height -- not only the single-seed
        // origin == sea_level case in the main tests.
        for origin_y in [63, 64, 74, 100] {
            for seed in 0..64 {
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (0, origin_y, 0),
                    63,
                    &mut rng,
                    |_, y, _| {
                        Some(if y == origin_y + 1 {
                            "stone"
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert!(!out.placed && out.cells.is_empty(),
                    "origin {origin_y} seed {seed}");
            }
        }
        // Negative sea level: the clip follows the
        // caller's `sea_level`, not a hardcoded 63 --
        // origin -5 under sea -3 keeps 1..=2 cells,
        // top at most `sea_level - 1` (-4), aged head.
        let mut seen_lens = [false; 3];
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, -5, 0), -3, &mut rng,
                |_, y, _| {
                    Some(if y == -2 { "stone" } else { "water" })
                })
                .unwrap();
            assert!(out.placed, "seed {seed}");
            assert!((1..=2).contains(&out.cells.len()),
                "seed {seed}");
            seen_lens[out.cells.len()] = true;
            assert!(out.cells.iter().all(|c| c.pos.1 < -3),
                "seed {seed}");
            let head = out.cells.last().unwrap();
            assert_eq!(head.name, "kelp", "seed {seed}");
            assert!(matches!(
                head.properties.as_slice(),
                [("age", _)]
            ), "seed {seed}");
        }
        assert!(seen_lens[1] && seen_lens[2],
            "heights 1 and >=2 both occur: {seen_lens:?}");
    }

    // Above-sea blocker ignored, consultation form:
    // the clip pin above proves outcome equality for
    // stone strictly above sea level, but not that
    // the caller's snapshot is never consulted
    // at/above the surface, that the RNG stream is
    // untouched, or that an origin at sea_level - 1
    // survives a blocker strictly above (not only
    // at) sea level. Origin 58 / sea 63 binds the
    // clip (5 cells kept); stone or an unknown name
    // (which reads as stone if consulted) at
    // 63..=70 -- at sea, above it, at the scan top
    // (58 + 6 = 64), and past it -- must leave shape,
    // `placed`, and the next RNG draw identical to
    // all-water, with no consulted y >= 63. If the
    // scan consulted above-sea cells, the headroom
    // rule would truncate tall samples below the
    // surface the write clip would have kept whole.
    #[test]
    fn kelp_above_sea_blocker_never_consulted() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let mut clipped = 0;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((0, 58, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            let base_next = rng.next_long();
            assert!(base.placed, "seed {seed}");
            assert!((1..=5).contains(&base.cells.len()),
                "seed {seed}");
            clipped += usize::from(base.cells.len() == 5);
            for (blocker_y, blocker) in [
                (63, "stone"),
                (64, "stone"),
                (68, "stone"),
                (69, "not_a_real_block"),
                (70, "stone"),
            ] {
                let consulted_max =
                    std::cell::Cell::new(i32::MIN);
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (0, 58, 0),
                    63,
                    &mut rng,
                    |_, y, _| {
                        consulted_max.set(
                            consulted_max.get().max(y),
                        );
                        Some(if y == blocker_y {
                            blocker
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(shape(&out), shape(&base),
                    "seed {seed} blocker {blocker} \
                     at y={blocker_y} above sea");
                assert_eq!(out.placed, base.placed,
                    "seed {seed} blocker y={blocker_y}");
                assert_eq!(rng.next_long(), base_next,
                    "seed {seed} blocker y={blocker_y} \
                     RNG stream unchanged");
                assert!(consulted_max.get() < 63,
                    "seed {seed} consulted {} at/above \
                     sea level", consulted_max.get());
            }
            // Origin at sea_level - 1 under a blocker
            // strictly above sea level: exactly the
            // one aged head at 62, snapshot never
            // consulted at/above 63, RNG unchanged.
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((0, 62, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            let base_next = rng.next_long();
            assert!(base.placed, "seed {seed}");
            assert_eq!(base.cells.len(), 1, "seed {seed}");
            assert_eq!(base.cells[0].pos, (0, 62, 0),
                "seed {seed}");
            assert_eq!(base.cells[0].name, "kelp",
                "seed {seed}");
            for blocker_y in [64, 65, 73] {
                let consulted_max =
                    std::cell::Cell::new(i32::MIN);
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (0, 62, 0),
                    63,
                    &mut rng,
                    |_, y, _| {
                        consulted_max.set(
                            consulted_max.get().max(y),
                        );
                        Some(if y == blocker_y {
                            "stone"
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(shape(&out), shape(&base),
                    "seed {seed} blocker y={blocker_y} \
                     above origin at sea_level - 1");
                assert_eq!(rng.next_long(), base_next,
                    "seed {seed} blocker y={blocker_y} \
                     RNG stream unchanged");
                assert!(consulted_max.get() < 63,
                    "seed {seed} consulted {} at/above \
                     sea level", consulted_max.get());
            }
        }
        assert!(clipped >= 50,
            "clip must actually bind: {clipped}/256 full");
    }

    // Above-sea snapshot non-consultation, whole-
    // snapshot form: the pin above isolates one
    // blocker at a time and records only the maximum
    // consulted y. Here EVERY at/above-sea cell is
    // hostile at once (stone, unknown-name-reads-as-
    // stone, or unresolved `None`), the full
    // consulted-coordinate list is recorded, and
    // origins at `sea_level - 1`, at, and above sea
    // level plus a negative sea level are included.
    // By the scan guard in `kelp_cells` (`y <= origin
    // || y >= sea_level || y > scan_top` reads as air
    // without consulting the snapshot): an origin at
    // or above `sea_level - 1` consults the snapshot
    // zero times (every scan y is at/above sea
    // level), while a deeper origin consults only
    // its own column strictly between origin and sea
    // level, within the scan top -- non-empty, since
    // the sampled total is at least 1, so
    // `origin + 1` is scanned and lies below sea
    // level. Outcome, `placed`, and the RNG stream
    // stay identical to all-water throughout, and an
    // origin at/above sea level stays empty and
    // unplaced however hostile the snapshot is.
    #[test]
    fn kelp_above_sea_snapshot_never_consulted() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        // (origin_y, sea_level): deep, shallow, at
        // sea_level - 1, at sea level, above it, far
        // above it, negative sea level below and
        // above the origin.
        let cases = [
            (58, 63),
            (60, 63),
            (62, 63),
            (63, 63),
            (64, 63),
            (100, 63),
            (-5, -3),
            (-2, -3),
        ];
        let mut clipped_full = 0;
        for (origin_y, sea_level) in cases {
            for seed in 0..128 {
                let mut rng = LegacyRandom::new(seed);
                let base = kelp_cells(
                    (3, origin_y, -2),
                    sea_level,
                    &mut rng,
                    |_, _, _| Some("water"),
                )
                .unwrap();
                let base_next = rng.next_long();
                if origin_y == 58
                    && base.cells.len() == 5
                {
                    clipped_full += 1;
                }
                if origin_y >= sea_level {
                    assert!(
                        !base.placed
                            && base.cells.is_empty(),
                        "origin {origin_y} sea \
                         {sea_level} seed {seed}"
                    );
                }
                for variant in 0..3 {
                    let consulted =
                        std::cell::RefCell::new(Vec::new());
                    let mut rng =
                        LegacyRandom::new(seed);
                    let out = kelp_cells(
                        (3, origin_y, -2),
                        sea_level,
                        &mut rng,
                        |x, y, z| {
                            consulted
                                .borrow_mut()
                                .push((x, y, z));
                            if y >= sea_level {
                                match variant {
                                    0 => Some("stone"),
                                    1 => Some(
                                        "not_a_real_block",
                                    ),
                                    _ => None,
                                }
                            } else {
                                Some("water")
                            }
                        },
                    )
                    .unwrap();
                    assert_eq!(
                        shape(&out),
                        shape(&base),
                        "origin {origin_y} sea \
                         {sea_level} seed {seed} \
                         variant {variant}"
                    );
                    assert_eq!(
                        out.placed, base.placed,
                        "origin {origin_y} sea \
                         {sea_level} seed {seed} \
                         variant {variant}"
                    );
                    assert_eq!(
                        rng.next_long(),
                        base_next,
                        "origin {origin_y} sea \
                         {sea_level} seed {seed} \
                         variant {variant} RNG stream \
                         unchanged"
                    );
                    let consulted = consulted.borrow();
                    assert!(
                        consulted.iter().all(
                            |&(x, y, z)| {
                                x == 3
                                    && z == -2
                                    && y > origin_y
                                    && y < sea_level
                                    && y <= origin_y
                                        + KELP_SCAN_TOP_OFFSET
                            }
                        ),
                        "origin {origin_y} sea \
                         {sea_level} seed {seed} \
                         variant {variant} consulted \
                         {consulted:?}"
                    );
                    if origin_y >= sea_level - 1 {
                        assert!(
                            consulted.is_empty(),
                            "origin {origin_y} sea \
                             {sea_level} seed {seed} \
                             variant {variant} must \
                             consult zero times, got \
                             {consulted:?}"
                        );
                    } else {
                        assert!(
                            !consulted.is_empty(),
                            "origin {origin_y} sea \
                             {sea_level} seed {seed} \
                             variant {variant} scan \
                             must consult below sea"
                        );
                    }
                }
            }
        }
        assert!(
            clipped_full >= 10,
            "clip must actually bind at origin 58: \
             {clipped_full}/128 full"
        );
    }

    // Scan locality pin (module doc: obstruction scan
    // tests only `origin+1 ..= origin+total` on the
    // origin's own column, radius 0; origin itself is
    // never tested; `None` reads as air; unknown names
    // read as stone). Kelp-specific: stone at/below the
    // origin and stone filling every neighbouring
    // column must not shorten the column, a closure
    // answering `None` everywhere (missing snapshot
    // keys) grows the same column as open water since
    // air is allowed placement, and an unknown name
    // on the scan line obstructs exactly like stone
    // (at origin+1 zero cells, at origin+2 the aged
    // head alone at the origin). Same-seed equality
    // pins positions, names and the drawn head age.
    #[test]
    fn kelp_scan_reads_only_own_column_above_origin() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| (c.pos, c.name, c.properties.clone()))
                .collect::<Vec<_>>()
        };
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((3, 50, -2), 100,
                &mut rng, |_, _, _| Some("water"))
                .unwrap();
            assert!(base.placed, "seed {seed}");
            let mut rng = LegacyRandom::new(seed);
            let local = kelp_cells((3, 50, -2), 100,
                &mut rng, |x, y, z| {
                    Some(if y <= 50 || x != 3 || z != -2 {
                        "stone"
                    } else {
                        "water"
                    })
                })
                .unwrap();
            assert_eq!(shape(&local), shape(&base),
                "seed {seed}: origin/below/neighbour \
                 stone must not truncate kelp");
            let mut rng = LegacyRandom::new(seed);
            let missing = kelp_cells((3, 50, -2), 100,
                &mut rng, |_, _, _| None)
                .unwrap();
            assert_eq!(shape(&missing), shape(&base),
                "seed {seed}: None reads as allowed air");
        }
        for (blocker_y, expected_len) in [(51, 0), (52, 1)] {
            let mut rng = LegacyRandom::new(9);
            let out = kelp_cells((3, 50, -2), 100,
                &mut rng, |_, y, _| {
                    Some(if y == blocker_y {
                        "not_a_real_block"
                    } else {
                        "water"
                    })
                })
                .unwrap();
            assert_eq!(out.cells.len(), expected_len,
                "unknown name at y={blocker_y} obstructs");
            assert_eq!(out.placed, expected_len > 0,
                "unknown name at y={blocker_y}");
            if expected_len == 1 {
                assert_eq!(out.cells[0].pos, (3, 50, -2));
                assert_eq!(out.cells[0].name, "kelp");
                assert!(matches!(
                    out.cells[0].properties.as_slice(),
                    [("age", _)]
                ));
            }
        }
    }

    // Scan-locality exact consulted prefix, deep
    // water: the locality pin above is outcome-only
    // (neighbour/below-origin stone must not
    // truncate), the exact consulted sequence is
    // pinned only where the sea clip masks the scan
    // top (origin 58..=62, sea 63), and the scan-top
    // boundary pin records only the maximum consulted
    // y. With the clip out of the way (origin 50,
    // sea 100, scan top 56) nothing pins the exact
    // read list: Horizon's scan queries `origin+1`
    // upward once per sampled cell, headroom
    // included, and breaks at the first blocker, so
    // unobstructed -- even with stone at/below the
    // origin and in every neighbouring column -- the
    // reads are exactly the contiguous ascending
    // prefix `origin+1 ..= origin+total` on the
    // origin's own column, and a blocker at
    // `origin+k` ends the reads at that cell (never
    // past it, never a duplicate or a neighbour),
    // truncating to `min(total, k-1)` cells; a
    // blocker past `origin+total` is never consulted
    // at all. Shape, `placed`, and the RNG stream
    // stay identical to all-water when unobstructed,
    // and every sampled total 1..=11 plus both
    // blocker regimes occur.
    #[test]
    fn kelp_scan_locality_exact_consulted_prefix_deep() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let prefix = |top: i32| -> Vec<(i32, i32, i32)> {
            (51..=top).map(|y| (3, y, -2)).collect()
        };
        let mut seen_totals = [false; 12];
        let mut truncating = 0usize;
        let mut past_total = 0usize;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((3, 50, -2), 100,
                &mut rng, |_, _, _| Some("water"))
                .unwrap();
            let base_next = rng.next_long();
            assert!(base.placed, "seed {seed}");
            let total = base.cells.len() as i32;
            assert!((1..=11).contains(&total),
                "seed {seed} total {total}");
            seen_totals[total as usize] = true;
            // Hostile off the scan line: stone at and
            // below the origin and in every
            // neighbouring column.
            let consulted =
                std::cell::RefCell::new(Vec::new());
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells(
                (3, 50, -2),
                100,
                &mut rng,
                |x, y, z| {
                    consulted
                        .borrow_mut()
                        .push((x, y, z));
                    Some(if y <= 50 || x != 3 || z != -2 {
                        "stone"
                    } else {
                        "water"
                    })
                },
            )
            .unwrap();
            assert_eq!(shape(&out), shape(&base),
                "seed {seed}: off-line stone must not \
                 truncate kelp");
            assert_eq!(out.placed, base.placed,
                "seed {seed}");
            assert_eq!(rng.next_long(), base_next,
                "seed {seed} RNG stream unchanged");
            assert_eq!(
                *consulted.borrow(),
                prefix(50 + total),
                "seed {seed}: exact consulted prefix \
                 origin+1..=origin+{total}, own column"
            );
            // One blocker on the scan line, swept
            // from the first scanned cell to one past
            // the tallest sample: reads stop at the
            // blocker, and past the sampled total it
            // is never read.
            for k in 1..=12i32 {
                let blocker_y = 50 + k;
                let consulted =
                    std::cell::RefCell::new(Vec::new());
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, 50, -2),
                    100,
                    &mut rng,
                    |x, y, z| {
                        consulted
                            .borrow_mut()
                            .push((x, y, z));
                        Some(if y == blocker_y {
                            "stone"
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                let expected_len =
                    total.min(k - 1) as usize;
                assert_eq!(out.cells.len(), expected_len,
                    "seed {seed} total {total} blocker \
                     at origin+{k}");
                assert_eq!(out.placed, expected_len > 0,
                    "seed {seed} blocker origin+{k}");
                assert_eq!(
                    out.cells
                        .iter()
                        .map(|c| c.pos)
                        .collect::<Vec<_>>(),
                    (0..expected_len as i32)
                        .map(|d| (3, 50 + d, -2))
                        .collect::<Vec<_>>(),
                    "seed {seed} blocker origin+{k}: \
                     contiguous cells from origin"
                );
                if expected_len > 0 {
                    let head = out.cells.last().unwrap();
                    assert_eq!(head.name, "kelp",
                        "seed {seed} blocker origin+{k}");
                    assert!(matches!(
                        head.properties.as_slice(),
                        [("age", _)]
                    ), "seed {seed} blocker origin+{k}");
                }
                assert_eq!(
                    *consulted.borrow(),
                    prefix(50 + total.min(k)),
                    "seed {seed} total {total} blocker \
                     origin+{k}: reads stop at first \
                     blocker, none past it"
                );
                if k <= total {
                    truncating += 1;
                } else {
                    past_total += 1;
                }
            }
        }
        assert!(
            seen_totals[1..=11].iter().all(|&seen| seen),
            "every sampled total 1..=11 occurs: \
             {seen_totals:?}"
        );
        assert!(truncating > 0,
            "blocker inside the scan must occur");
        assert!(past_total > 0,
            "blocker past the sampled total must occur");
    }

    // Unknown-blocker pin: the locality pin above
    // covers one unknown spelling at two heights on
    // one seed. Here every unknown shape -- plain,
    // prefixed, near-miss water/air, malformed,
    // foreign-namespace, and bracket states on
    // allowed names (`water[foo=bar]` /
    // `air[foo=bar]` / non-canonical or out-of-range
    // `level`, which used to pass through as the
    // palette-default water/air;
    // `kelp_scan_blocker_name`)
    // -- must obstruct exactly like stone: same
    // cells, `placed` and RNG stream at origin+1
    // and origin+2, and at the headroom cell
    // origin+total (truncating to total-1). Legit
    // allowed spellings at origin+1 must NOT
    // obstruct (bare/prefixed water/air,
    // `flowing_water`, canonical `level=0..=15`),
    // and the sea clip still masks an unknown
    // blocker at sea level while one just below it
    // truncates like stone.
    #[test]
    fn kelp_unknown_blocker_obstructs_like_stone() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        const UNKNOWN: &[&str] = &[
            "not_a_real_block",
            "minecraft:not_a_real_block",
            "waters",
            "minecraft:waters",
            "airs",
            "Water",
            " water",
            "water ",
            "",
            "foo:water",
            "minecraft:minecraft:water",
            "water[foo=bar]",
            "minecraft:water[foo=bar]",
            "air[foo=bar]",
            "water[level=16]",
            "water[level=00]",
            "flowing_water[foo=bar]",
        ];
        for seed in 0..48 {
            for blocker_y in [51, 52] {
                let mut rng = LegacyRandom::new(seed);
                let stone = kelp_cells(
                    (3, 50, -2), 100, &mut rng,
                    |_, y, _| {
                        Some(if y == blocker_y {
                            "stone"
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                let stone_next = rng.next_long();
                for &unknown in UNKNOWN {
                    let mut rng =
                        LegacyRandom::new(seed);
                    let out = kelp_cells(
                        (3, 50, -2), 100, &mut rng,
                        |_, y, _| {
                            Some(if y == blocker_y {
                                unknown
                            } else {
                                "water"
                            })
                        },
                    )
                    .unwrap();
                    assert_eq!(
                        shape(&out), shape(&stone),
                        "seed {seed} y={blocker_y} \
                         unknown {unknown:?} must \
                         obstruct like stone"
                    );
                    assert_eq!(
                        out.placed, stone.placed,
                        "seed {seed} y={blocker_y} \
                         unknown {unknown:?}"
                    );
                    assert_eq!(
                        rng.next_long(), stone_next,
                        "seed {seed} y={blocker_y} \
                         unknown {unknown:?} RNG"
                    );
                }
            }
            // Headroom cell: blocker at origin+total
            // truncates to total-1, unknown included.
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells(
                (3, 50, -2), 100, &mut rng,
                |_, _, _| Some("water"),
            )
            .unwrap();
            let blocker_y =
                50 + base.cells.len() as i32;
            for &unknown in &[
                "not_a_real_block",
                "water[foo=bar]",
                "air[foo=bar]",
            ] {
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, 50, -2), 100, &mut rng,
                    |_, y, _| {
                        Some(if y == blocker_y {
                            unknown
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    base.cells.len() - 1,
                    "seed {seed} headroom unknown \
                     {unknown:?} at y={blocker_y}"
                );
            }
        }
        // Legit allowed spellings at origin+1 (where
        // a blocker would zero the column) grow the
        // all-water column unchanged.
        for seed in 0..32 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells(
                (3, 50, -2), 100, &mut rng,
                |_, _, _| Some("water"),
            )
            .unwrap();
            let base_next = rng.next_long();
            for &allowed in &[
                "water",
                "minecraft:water",
                "air",
                "minecraft:air",
                "flowing_water",
                "water[level=0]",
                "water[level=15]",
                "minecraft:water[level=8]",
            ] {
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, 50, -2), 100, &mut rng,
                    |_, y, _| {
                        Some(if y == 51 {
                            allowed
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&out), shape(&base),
                    "seed {seed} allowed {allowed:?} \
                     must not obstruct"
                );
                assert_eq!(
                    rng.next_long(), base_next,
                    "seed {seed} allowed {allowed:?} RNG"
                );
            }
        }
        // Sea clip masks an unknown blocker at sea
        // level; just below it, stone-like.
        for seed in 0..32 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells(
                (0, 60, 0), 63, &mut rng,
                |_, _, _| Some("water"),
            )
            .unwrap();
            let mut rng = LegacyRandom::new(seed);
            let stone = kelp_cells(
                (0, 60, 0), 63, &mut rng,
                |_, y, _| {
                    Some(if y == 62 {
                        "stone"
                    } else {
                        "water"
                    })
                },
            )
            .unwrap();
            for &unknown in &[
                "not_a_real_block",
                "water[foo=bar]",
            ] {
                let mut rng = LegacyRandom::new(seed);
                let masked = kelp_cells(
                    (0, 60, 0), 63, &mut rng,
                    |_, y, _| {
                        Some(if y == 63 {
                            unknown
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&masked), shape(&base),
                    "seed {seed} unknown {unknown:?} \
                     at sea level is clipped"
                );
                let mut rng = LegacyRandom::new(seed);
                let below = kelp_cells(
                    (0, 60, 0), 63, &mut rng,
                    |_, y, _| {
                        Some(if y == 62 {
                            unknown
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&below), shape(&stone),
                    "seed {seed} unknown {unknown:?} \
                     below sea level obstructs"
                );
            }
        }
    }

    // Scan-extent boundary: existing pins cover scan
    // locality and blockers masked by the sea clip,
    // but not the exact `KELP_SCAN_TOP_OFFSET` edge
    // with the sea clip out of the way (sea 100). A
    // blocker AT origin+11 must still be consulted
    // and truncate a sampled 11 to 10 (headroom cell
    // above the tip), while one at origin+12 is past
    // the scan extent: never consulted, outcome and
    // RNG stream identical to all-water. Shrinking
    // the scan top by one would mask the origin+11
    // stone and stamp 11; the snapshot extent is a
    // scan contract, not a cap that could do so.
    #[test]
    fn kelp_scan_top_boundary_blocker() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let mut truncated_eleven = 0;
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((0, 50, 0), 100, &mut rng,
                |_, _, _| Some("water")).unwrap();
            assert!((1..=11).contains(&base.cells.len()),
                "seed {seed}");
            let base_next = rng.next_long();
            // At the scan top (50 + 11): consulted,
            // truncates only the tallest sample, and
            // the survivor still ends in the aged head.
            let consulted = std::cell::Cell::new(i32::MIN);
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells(
                (0, 50, 0),
                100,
                &mut rng,
                |_, y, _| {
                    consulted.set(consulted.get().max(y));
                    Some(if y == 61 {
                        "stone"
                    } else {
                        "water"
                    })
                },
            )
            .unwrap();
            assert_eq!(
                out.cells.len(),
                base.cells.len().min(10),
                "seed {seed} blocker at scan top"
            );
            assert!(consulted.get() <= 61,
                "seed {seed} consulted {}",
                consulted.get());
            let head = out.cells.last().unwrap();
            assert_eq!(head.name, "kelp", "seed {seed}");
            assert!(matches!(
                head.properties.as_slice(),
                [("age", _)]
            ), "seed {seed}");
            truncated_eleven += usize::from(
                base.cells.len() == 11
                    && out.cells.len() == 10,
            );
            // Past the scan top: never consulted, so
            // the stone there cannot truncate.
            let consulted = std::cell::Cell::new(i32::MIN);
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells(
                (0, 50, 0),
                100,
                &mut rng,
                |_, y, _| {
                    consulted.set(consulted.get().max(y));
                    Some(if y == 62 {
                        "stone"
                    } else {
                        "water"
                    })
                },
            )
            .unwrap();
            assert_eq!(shape(&out), shape(&base),
                "seed {seed} blocker past scan top");
            assert!(consulted.get() <= 61,
                "seed {seed} consulted {} past scan top",
                consulted.get());
            assert_eq!(rng.next_long(), base_next,
                "seed {seed} RNG stream unchanged");
        }
        assert!(truncated_eleven > 0,
            "sampled 11 must occur and truncate to 10");
    }

    // Scan-top x sea-clip boundary locality: the
    // scan-top pin above runs with the sea clip out
    // of the way (sea 100), and the above-sea pins
    // put the scan top above the surface
    // (origin 58, top 64, sea 63). The exact
    // boundary cases were unpinned: scan top AT sea
    // level (origin 57, top 63) and one cell above
    // it (origin 58, top 64). In both, the top
    // boundary cell sits at/above the surface, so
    // the `y >= sea_level` guard must mask it (and
    // every neighbouring column) without consulting
    // the snapshot there, while a full-height sample
    // must still consult `sea_level - 1` -- the scan
    // reaches just below the surface and stops, it
    // is not over-clipped short of it. Hostile
    // stone fills every at/above-sea and
    // neighbouring cell; outcome, `placed`, and the
    // RNG stream stay identical to all-water.
    #[test]
    fn kelp_scan_top_at_or_above_sea_never_consulted() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        for (origin_y, sea_level) in [(57, 63), (58, 63)] {
            let scan_top =
                origin_y + KELP_SCAN_TOP_OFFSET;
            assert!(
                scan_top >= sea_level,
                "origin {origin_y} top {scan_top} must sit at/above sea {sea_level}"
            );
            let mut full = 0;
            for seed in 0..256 {
                let mut rng = LegacyRandom::new(seed);
                let base = kelp_cells(
                    (3, origin_y, -2),
                    sea_level,
                    &mut rng,
                    |_, _, _| Some("water"),
                )
                .unwrap();
                let base_next = rng.next_long();
                let consulted =
                    std::cell::RefCell::new(Vec::new());
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, origin_y, -2),
                    sea_level,
                    &mut rng,
                    |x, y, z| {
                        consulted
                            .borrow_mut()
                            .push((x, y, z));
                        Some(
                            if y >= sea_level
                                || x != 3
                                || z != -2
                            {
                                "stone"
                            } else {
                                "water"
                            },
                        )
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&out),
                    shape(&base),
                    "origin {origin_y} seed {seed} top boundary above sea"
                );
                assert_eq!(
                    out.placed, base.placed,
                    "origin {origin_y} seed {seed}"
                );
                assert_eq!(
                    rng.next_long(),
                    base_next,
                    "origin {origin_y} seed {seed} RNG"
                );
                let consulted = consulted.borrow();
                assert!(
                    consulted.iter().all(|&(x, y, z)| {
                        x == 3
                            && z == -2
                            && y > origin_y
                            && y < sea_level
                            && y <= scan_top
                            && y != scan_top
                    }),
                    "origin {origin_y} seed {seed} consulted {consulted:?} outside own column below sea / at top {scan_top}"
                );
                if base.cells.len() as i32
                    == sea_level - origin_y
                {
                    full += 1;
                    assert_eq!(
                        consulted
                            .iter()
                            .map(|&(_, y, _)| y)
                            .max(),
                        Some(sea_level - 1),
                        "origin {origin_y} seed {seed} full sample must consult sea_level - 1, not stop short"
                    );
                }
            }
            assert!(
                full > 0,
                "origin {origin_y}: full-height sample must occur in 256 seeds"
            );
        }
    }

    // Scan-locality top blocker above sea, isolated
    // form: the at-or-above-sea pin above puts the
    // scan top AT sea level or one cell above it
    // (origin 57/58, sea 63) with hostile stone
    // everywhere at/above the surface. Here the
    // scan top sits well above the surface (origin
    // 60, sea 63, top 60 + 11 = 71) and the ONLY
    // hostile cells are at that top y: stone, an
    // unknown name (stone if consulted), or
    // unresolved `None` on the origin's own column,
    // stone in every neighbouring column at the
    // same y. Outcome equality alone cannot pin
    // this -- the write clip keeps 60..=62 whether
    // or not a consulted top stone headroom-
    // truncates a sampled column -- so the recorded
    // consulted list is load-bearing: every read
    // stays on the origin's own column strictly
    // between origin and sea level, the top cell
    // and its neighbours are never consulted, and
    // a full clipped sample still consults
    // `sea_level - 1` (62), so the scan is masked
    // at the surface, not over-clipped short of it.
    // Shape, `placed`, and the RNG stream stay
    // identical to all-water throughout.
    #[test]
    fn kelp_scan_top_blocker_above_sea_never_consulted() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let (origin_y, sea_level) = (60, 63);
        let scan_top =
            origin_y + KELP_SCAN_TOP_OFFSET;
        assert!(
            scan_top > sea_level + 1,
            "top {scan_top} must sit well above sea {sea_level}"
        );
        let mut full = 0;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells(
                (3, origin_y, -2),
                sea_level,
                &mut rng,
                |_, _, _| Some("water"),
            )
            .unwrap();
            let base_next = rng.next_long();
            assert!(base.placed, "seed {seed}");
            assert!(
                (1..=3).contains(&base.cells.len()),
                "seed {seed}"
            );
            assert!(
                base.cells
                    .iter()
                    .all(|c| c.pos.1 < sea_level),
                "seed {seed}"
            );
            full +=
                usize::from(base.cells.len() == 3);
            for top in [
                Some("stone"),
                Some("not_a_real_block"),
                None,
            ] {
                let consulted =
                    std::cell::RefCell::new(Vec::new());
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, origin_y, -2),
                    sea_level,
                    &mut rng,
                    |x, y, z| {
                        consulted
                            .borrow_mut()
                            .push((x, y, z));
                        if y == scan_top
                            && x == 3
                            && z == -2
                        {
                            top
                        } else if y == scan_top {
                            Some("stone")
                        } else {
                            Some("water")
                        }
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&out),
                    shape(&base),
                    "seed {seed} top {top:?} at y={scan_top} above sea"
                );
                assert_eq!(
                    out.placed, base.placed,
                    "seed {seed} top {top:?}"
                );
                assert_eq!(
                    rng.next_long(),
                    base_next,
                    "seed {seed} top {top:?} RNG stream unchanged"
                );
                let consulted = consulted.borrow();
                assert!(
                    consulted.iter().all(
                        |&(x, y, z)| {
                            x == 3
                                && z == -2
                                && y > origin_y
                                && y < sea_level
                                && y != scan_top
                        }
                    ),
                    "seed {seed} top {top:?} consulted {consulted:?} outside own column below sea / at top {scan_top}"
                );
                if base.cells.len() == 3 {
                    assert_eq!(
                        consulted
                            .iter()
                            .map(|&(_, y, _)| y)
                            .max(),
                        Some(sea_level - 1),
                        "seed {seed} top {top:?} full sample must consult sea_level - 1, not stop short"
                    );
                }
            }
        }
        assert!(
            full > 0,
            "full clipped sample must occur in 256 seeds"
        );
    }

    // Scan-top-above-sea exact consulted sequence:
    // the pins above bound every consulted cell
    // (own column, below sea, not the top) and pin
    // the maximum for a full sample, at top offsets
    // 0/+1 (origin 57/58) and +3 (origin 60) only.
    // Sweep EVERY strictly-above-sea offset at sea
    // 63 -- origin 58..=62, scan top 64..=68 (1..=5
    // above the surface), depth 5..=1 -- with stone
    // at the scan top, everywhere at/above sea, and
    // in every neighbouring column, and pin the
    // consulted list EXACTLY, not just its bounds:
    // Horizon's scan queries `origin+1` upward once
    // per sampled cell (headroom included), and the
    // `y >= sea_level` guard masks the rest without
    // consulting the snapshot, so the reads are the
    // contiguous ascending prefix
    // `origin+1 ..= min(origin + total, sea - 1)`.
    // From the clipped length alone that prefix ends
    // at `origin + len` when `len < depth` (total ==
    // len, headroom cell included) and at `sea - 1`
    // when `len == depth` (total >= depth; empty at
    // depth 1). A skipped, duplicated, reordered, or
    // top/above-sea consultation -- invisible to the
    // bounds-only pins -- fails here, while shape,
    // `placed`, and the RNG stream stay identical to
    // all-water and every clipped length occurs.
    #[test]
    fn kelp_scan_top_above_sea_exact_consulted_sequence() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let sea_level = 63;
        for origin_y in 58..=62 {
            let scan_top =
                origin_y + KELP_SCAN_TOP_OFFSET;
            assert!(
                scan_top > sea_level,
                "origin {origin_y} top {scan_top} must sit above sea {sea_level}"
            );
            let depth = sea_level - origin_y;
            let mut seen_lens = [false; 6];
            for seed in 0..256 {
                let mut rng = LegacyRandom::new(seed);
                let base = kelp_cells(
                    (3, origin_y, -2),
                    sea_level,
                    &mut rng,
                    |_, _, _| Some("water"),
                )
                .unwrap();
                let base_next = rng.next_long();
                assert!(base.placed, "seed {seed}");
                assert!(
                    (1..=depth as usize)
                        .contains(&base.cells.len()),
                    "origin {origin_y} seed {seed}: {} cells",
                    base.cells.len()
                );
                seen_lens[base.cells.len()] = true;
                let consulted =
                    std::cell::RefCell::new(Vec::new());
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, origin_y, -2),
                    sea_level,
                    &mut rng,
                    |x, y, z| {
                        consulted
                            .borrow_mut()
                            .push((x, y, z));
                        Some(
                            if y >= sea_level
                                || y == scan_top
                                || x != 3
                                || z != -2
                            {
                                "stone"
                            } else {
                                "water"
                            },
                        )
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&out),
                    shape(&base),
                    "origin {origin_y} seed {seed} top {scan_top} above sea"
                );
                assert_eq!(
                    out.placed, base.placed,
                    "origin {origin_y} seed {seed}"
                );
                assert_eq!(
                    rng.next_long(),
                    base_next,
                    "origin {origin_y} seed {seed} RNG stream unchanged"
                );
                let consulted_top =
                    if (base.cells.len() as i32) < depth {
                        origin_y + base.cells.len() as i32
                    } else {
                        sea_level - 1
                    };
                let expected: Vec<(i32, i32, i32)> =
                    (origin_y + 1..=consulted_top)
                        .map(|y| (3, y, -2))
                        .collect();
                assert_eq!(
                    *consulted.borrow(),
                    expected,
                    "origin {origin_y} seed {seed}: exact consulted prefix, top {scan_top} / at-or-above sea {sea_level} never consulted"
                );
            }
            assert!(
                seen_lens[1..=depth as usize]
                    .iter()
                    .all(|&seen| seen),
                "origin {origin_y}: every clipped length 1..={depth} occurs: {seen_lens:?}"
            );
        }
    }

    // Below-origin extent pin: the locality pin above
    // fills origin/below/neighbours with stone at
    // once, so it cannot isolate a single blocker
    // under the origin, nor prove the caller's
    // snapshot is never consulted there (module doc:
    // the scan reads only `origin+1 ..= origin+total`;
    // the floor/support cell under a production
    // origin is stone by construction and a snapshot
    // need not cover below the origin at all). One
    // stone -- or unknown name, which reads as stone
    // if consulted -- at origin-1/-2/-11/far below
    // must leave outcome and RNG identical to
    // all-water with no consulted y at/below the
    // origin, also when the sea clip binds; and it
    // must not mask a real blocker above: stone
    // below plus stone at origin+2 still truncates
    // to the aged head alone at the origin.
    #[test]
    fn kelp_scan_blocker_below_origin_ignored() {
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        for seed in 0..128 {
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((3, 50, -2), 100,
                &mut rng, |_, _, _| Some("water"))
                .unwrap();
            assert!(base.placed, "seed {seed}");
            let base_next = rng.next_long();
            for (blocker_y, blocker) in [
                (49, "stone"),
                (48, "stone"),
                (39, "stone"),
                (0, "stone"),
                (-100, "stone"),
                (49, "not_a_real_block"),
            ] {
                let consulted_min =
                    std::cell::Cell::new(i32::MAX);
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (3, 50, -2),
                    100,
                    &mut rng,
                    |_, y, _| {
                        consulted_min.set(
                            consulted_min.get().min(y),
                        );
                        Some(if y == blocker_y {
                            blocker
                        } else {
                            "water"
                        })
                    },
                )
                .unwrap();
                assert_eq!(shape(&out), shape(&base),
                    "seed {seed} blocker {blocker} \
                     at y={blocker_y} below origin");
                assert_eq!(out.placed, base.placed,
                    "seed {seed} blocker y={blocker_y}");
                assert_eq!(rng.next_long(), base_next,
                    "seed {seed} blocker y={blocker_y} \
                     RNG stream unchanged");
                assert!(consulted_min.get() > 50,
                    "seed {seed} consulted {} at/below \
                     origin", consulted_min.get());
            }
            // Sea clip binding (origin 60, sea 63):
            // stone at origin-1 likewise ignored and
            // never consulted.
            let mut rng = LegacyRandom::new(seed);
            let base = kelp_cells((0, 60, 0), 63,
                &mut rng, |_, _, _| Some("water"))
                .unwrap();
            let consulted_min =
                std::cell::Cell::new(i32::MAX);
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells(
                (0, 60, 0),
                63,
                &mut rng,
                |_, y, _| {
                    consulted_min
                        .set(consulted_min.get().min(y));
                    Some(if y == 59 {
                        "stone"
                    } else {
                        "water"
                    })
                },
            )
            .unwrap();
            assert_eq!(shape(&out), shape(&base),
                "seed {seed} blocker below clipped \
                 origin");
            assert!(consulted_min.get() > 60,
                "seed {seed} consulted {} at/below \
                 clipped origin", consulted_min.get());
        }
        // Below-origin stone does not mask the scan
        // above: blocker at origin+2 still truncates
        // every sampled height to the aged head alone.
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((3, 50, -2), 100,
                &mut rng, |_, y, _| {
                    Some(if y == 49 || y == 52 {
                        "stone"
                    } else {
                        "water"
                    })
                })
                .unwrap();
            assert!(out.placed, "seed {seed}");
            assert_eq!(out.cells.len(), 1, "seed {seed}");
            assert_eq!(out.cells[0].pos, (3, 50, -2),
                "seed {seed}");
            assert_eq!(out.cells[0].name, "kelp",
                "seed {seed}");
            assert!(matches!(
                out.cells[0].properties.as_slice(),
                [("age", _)]
            ), "seed {seed}");
        }
    }

    // Age-validity boundaries the missing/default pin
    // leaves open: remap accepts Bedrock `kelp_age`
    // 0..=25, but a generated head's age is drawn
    // 20..=23, so preserve must NOT keep a canonical
    // 19/24/25 (widening `valid_age` to the remap
    // range would stamp a growth state no generated
    // column draws), nor a non-canonical spelling of
    // an in-range age (`020`/`+21`/padded: dropping
    // the length check would forward it to remap,
    // which rejects it whole). Each redraws exactly
    // one 20..=23 age. A clipped head's invalid age
    // likewise cannot be inherited, and the promoted
    // body tip's own in-range palette age cannot
    // substitute for it; but a surviving head's
    // invalid age falls back to the clipped head's
    // valid age with no draw, and among duplicate
    // `age` properties the valid one wins in either
    // order, also with no draw.
    #[test]
    fn kelp_age_outside_drawn_range_redraws() {
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        let finish = |cells, sea, rng: &mut LegacyRandom| {
            remap_preset_cells(preserve_kelp_age_through_clip(
                HorizonFeatureOutcome {
                    placed: true,
                    cells,
                },
                sea,
                rng,
            ))
            .unwrap()
        };
        let drawn = |seed| {
            let mut rng = LegacyRandom::new(seed);
            sample_int_provider(
                HeightProvider::Uniform(
                    KELP_HEAD_AGE.0,
                    KELP_HEAD_AGE.1,
                ),
                &mut rng,
            )
        };
        for bad in [
            "19", "24", "25", "020", "+21", " 21", "21 ",
            "2", "",
        ] {
            for seed in 0..64 {
                let mut rng = LegacyRandom::new(seed);
                let out = finish(
                    vec![
                        cell(50, "kelp_plant", vec![]),
                        cell(51, "kelp", vec![("age", bad)]),
                    ],
                    63,
                    &mut rng,
                );
                assert!(out.cells[0].properties.is_empty(),
                    "age {bad:?} seed {seed}: body ageless");
                let [("kelp_age", age)] =
                    out.cells[1].properties.as_slice()
                else {
                    panic!("age {bad:?} seed {seed}: {:?}",
                        out.cells[1].properties);
                };
                assert_eq!(age.parse::<i32>().unwrap(),
                    drawn(seed),
                    "age {bad:?} seed {seed} must redraw");
                let mut expected_rng =
                    LegacyRandom::new(seed);
                sample_int_provider(
                    HeightProvider::Uniform(
                        KELP_HEAD_AGE.0,
                        KELP_HEAD_AGE.1,
                    ),
                    &mut expected_rng,
                );
                assert_eq!(rng.next_long(),
                    expected_rng.next_long(),
                    "age {bad:?} seed {seed}: one draw");
            }
        }
        // Clipped invalid head age + promoted tip's own
        // in-range palette age: neither is inherited.
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = finish(
                vec![
                    cell(62, "kelp_plant",
                        vec![("age", "20")]),
                    cell(63, "kelp", vec![("age", "24")]),
                ],
                63,
                &mut rng,
            );
            assert_eq!(out.cells.len(), 1, "seed {seed}");
            let [("kelp_age", age)] =
                out.cells[0].properties.as_slice()
            else {
                panic!("seed {seed}: {:?}",
                    out.cells[0].properties);
            };
            assert_eq!(age.parse::<i32>().unwrap(),
                drawn(seed), "seed {seed}");
        }
        // Surviving invalid age, clipped valid age:
        // clipped age wins, no RNG consumed. Duplicate
        // ages: the valid entry wins in either order.
        let mut rng = LegacyRandom::new(7);
        let out = finish(
            vec![
                cell(62, "kelp", vec![("age", "19")]),
                cell(63, "kelp", vec![("age", "23")]),
            ],
            63,
            &mut rng,
        );
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long(),
            "clipped valid age must not consume RNG");
        assert_eq!(out.cells[0].properties,
            vec![("kelp_age", "23")]);
        for properties in [
            vec![("age", "19"), ("age", "22")],
            vec![("age", "22"), ("age", "24")],
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = finish(
                vec![cell(50, "kelp", properties)],
                63,
                &mut rng,
            );
            assert_eq!(rng.next_long(),
                LegacyRandom::new(7).next_long(),
                "duplicate valid age must not draw");
            assert_eq!(out.cells[0].properties,
                vec![("kelp_age", "22")]);
        }
    }
}

/// Regression: the survive predicates below strip at
/// most one `minecraft:` prefix and then match exactly.
/// Their main tests pin accepted/rejected soil sets but
/// no near-miss spellings, so loosening either match to
/// a suffix/substring test (or stripping prefixes in a
/// loop) would silently admit names no caller produces
/// and no survive rule accepts.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn survive_predicates_match_names_exactly() {
    for below in [
        "minecraft:minecraft:sand",
        "minecraft:minecraft:cactus",
        "Sand",
        "SAND",
        " sand",
        "sand ",
        "sands",
        "red_sands",
        "cactus_flower",
        "minecraft:",
        "foo:sand",
    ] {
        assert!(
            !cactus_survives(below, false),
            "{below:?} is not exact cactus support"
        );
    }
    for top in [
        "minecraft:minecraft:dirt",
        "minecraft:minecraft:mud",
        "Dirt",
        "DIRT",
        " dirt",
        "dirt ",
        "dirts",
        "grass_blocks",
        "muddy_mangrove_roots",
        "minecraft:",
        "foo:dirt",
    ] {
        assert!(
            !sugar_cane_shore_soil_survives(top),
            "{top:?} is not exact shore soil"
        );
    }
    // Exact forms still pass, prefixed or short.
    assert!(cactus_survives("minecraft:red_sand", false));
    assert!(sugar_cane_shore_soil_survives(
        "minecraft:grass_block"
    ));
}

/// The one cactus column both biomes run: shared
/// [`CACTUS_HEIGHT`] uniform 1..=3 into air, so desert
/// and badlands cannot drift apart in distribution or
/// RNG draws (same BDS `cactus_feature`; see preset
/// note). The sand + no-solid-neighbour gate
/// (`cactus_ok`) stays with the caller; Horizon's scan
/// truncates at a non-air cell above the origin,
/// including one cell above the tip (headroom rule,
/// see module doc; origin itself is never tested).
fn cactus_column(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Provider-typed entry over [`CACTUS_LAYERS`],
    // with the plain tuple entry's overworld
    // bounds/sea level/seed (`MIN_Y = -64`,
    // `MIN_Y + 383`, `SEA_LEVEL = 63`, seed 0 — the
    // `kelp_cells` precedent), so routing through
    // the pinned provider value changes no bound,
    // scan, or RNG draw.
    horizon_block_column_provider_cells_in(
        &CACTUS_LAYERS,
        ColumnDirection::Up,
        AllowedPlacement::MatchingBlocks(&["air"]),
        false,
        origin,
        rng,
        &block,
        None,
        -64,
        -64 + 383,
        63,
        0,
    )
}

/// Production cactus for BOTH desert and badlands:
/// `cactus_column` (uniform 1..=3). The single caller
/// (`worldgen::decorate_cactus`) dispatches both
/// biomes here; there is no mesa-specific provider.
pub(crate) fn cactus_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    cactus_column(origin, rng, block)
}

/// Badlands cactus alias: `cactus_column` (uniform
/// 1..=3, identical height distribution and RNG draws
/// to desert — not the deleted loop's fixed 2).
/// Production badlands runs through `cactus_cells`
/// (above); this named alias exists so the pins below
/// state the desert/mesa equivalence explicitly.
#[cfg(all(test, feature = "g1-tests"))] // pin alias; production uses cactus_cells
pub(crate) fn badlands_cactus_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    cactus_column(origin, rng, block)
}

/// One cactus cell's survive gate, the native/Horizon
/// intersection for the `decorate_cactus` caller:
/// native `can_survive` (`src/block_tick.rs`, `cactus`
/// arm) is `(below is sand/red_sand/cactus) &&
/// !side_solid`, where `side_solid` is any of the 4
/// horizontal neighbours at the cell's OWN y passing
/// native `is_solid_name` (so a neighbouring cactus,
/// dead bush, flower or torch does NOT break it, but
/// stone, leaves, a fence or a glass pane does); the
/// Horizon adapter `survives` (`src/features.rs`,
/// `cactus` arm) checks the same below set and has NO
/// side check at all, and `features::audit_names`
/// flags a sturdy horizontal neighbour (a subset of
/// native-solid for the blocks above). This predicate
/// is therefore exactly the native rule; a column
/// passing it for every cell survives under both.
/// Accepts `minecraft:`-prefixed or short `below`.
///
/// INTEGRATOR CONTRACT (production caller:
/// `block_tick::can_survive` for the cactus arm; the
/// worldgen whole-column wiring below is still owed).
/// Today's `worldgen::decorate_cactus` gate (`cactus_ok`:
/// sand/red-sand top, every neighbour column height
/// `<= col.height`, no overlay cell beside the
/// ORIGIN) proves this predicate only for the base
/// cell, and only against terrain + origin-level
/// overlay: neighbour terrain tops out at or below
/// the soil, so terrain is never side-solid at any
/// column level, but an overlay cell stamped by an
/// earlier decoration beside `origin + 1` or
/// `origin + 2` (a tree trunk/leaf, structure block,
/// another feature) is unchecked — a height-2/3 draw
/// then stamps an upper cell that native
/// `can_survive` pops on neighbour update, while
/// Horizon `survives` would keep it. Wire ONE of:
/// (a) exact, preferred: after `cactus_cells` /
/// `badlands_cactus_cells` + `remap_preset_cells`,
/// before stamping, require this predicate for every
/// outcome cell (`below` = soil top for the base,
/// `"cactus"` above it; `side_solid` from
/// `is_solid_name` over terrain AND overlay names at
/// that cell's y, all 4 sides) and stamp nothing if
/// any cell fails — the uniform 1..=3 height draw is
/// already consumed either way, so a rejected column
/// shifts later draws (labelled RNG/density shift,
/// BDS census owed); or (b) pre-draw: extend the
/// overlay side check to `origin ..= origin + 2`
/// (the tallest possible tip) — simpler, but
/// over-rejects attempts whose drawn height would
/// never have reached the solid, and rejected
/// attempts draw no height, shifting the stream the
/// other way. Do not keep the origin-only check and
/// claim survival for the whole column. Note the
/// worldgen audit (`cactus_adjacent_solid`) is
/// stricter than survival: it flags ANY non-air/
/// non-water horizontal neighbour, including a dead
/// bush or cactus this predicate correctly allows —
/// audit-clean needs the caller's any-presence check
/// extended per level, which is a density choice,
/// not a survival requirement. Later decorations
/// stamping solid beside an already-placed cactus
/// are outside this gate entirely.
#[must_use]
pub(crate) fn cactus_survives(
    below: &str,
    side_solid: bool,
) -> bool {
    matches!(
        strip_minecraft_prefix(below),
        "sand" | "red_sand" | "cactus"
    ) && !side_solid
}

/// One kelp cell's survive gate, the single owner for
/// the native/Horizon intersection: native
/// `can_survive` (`src/block_tick.rs`, `kelp` arm) is
/// below is `water` / `flowing_water` / `kelp`, or any
/// solid block; the Horizon adapter `survives`
/// (`src/features.rs`, `kelp` / `kelp_plant` arm) is
/// water at the cell OR below, below is the same form,
/// or below sturdy. This predicate is the native rule
/// (water at the cell alone does not save a cell whose
/// below is air), plus the Java body form
/// `kelp_plant` as a support (the preset's own stacked
/// form; a Bedrock caller only ever presents `kelp`).
/// Known non-supports -- air forms, lava, fire, torch,
/// seagrass, sugar cane, bubble column -- fail even if
/// the caller asserts solidity, so a wrong solid flag
/// cannot save them. Accepts `minecraft:`-prefixed or
/// short `below`; malformed or foreign-namespace
/// spellings fail closed.
///
/// Fail-closed unknown: `below_solid` is the caller's
/// RESOLVED solidity for a known name -- `Some(true)` /
/// `Some(false)` -- or `None` when the below name is
/// unknown or unresolved, and `None` (like a missing
/// `below`) never survives on the solid branch. The
/// caller must not pass a default-true solidity lookup
/// for an unknown name (native `is_solid_name` reads
/// unknown names solid; that fail-open is exactly what
/// this owner replaces).
/// Conversely `Some(true)` is a trusted assertion
/// that the name DID resolve solid: this predicate
/// holds no registry, so a well-formed unlisted name
/// with `Some(true)` survives exactly like any other
/// resolved-solid support -- unknown-ness must be
/// presented as `None`, never laundered into
/// `Some(true)`. Malformed spellings, a missing
/// `below`, and the known non-supports above still
/// pop even under `Some(true)`. Pinned by
/// `kelp_survives_solidity_unknown_missing_contract`.
///
/// LIVE: production-called from the native
/// `kelp` / `seagrass` / `tall_seagrass` `can_survive`
/// arm in `src/block_tick.rs` (same below rule for
/// all three, local duplicate list deleted there):
/// it passes the real below name and `Some(solid)`
/// only when that name resolved against the block
/// registry, `None` when it did not, so this is
/// NOT dead code and needs no `dead_code` label.
/// Verified 2026-12-16: that `can_survive` arm is
/// the ONLY production caller (remaining uses are
/// this file's tests plus one `block_tick` test).
/// BLOCKER (generation claim only):
/// `worldgen::decorate_kelp` does NOT call this
/// predicate before `kelp_cells` -- it gates on
/// biome, submerged height, and overlay occupancy
/// only -- so no generation caller passes the real
/// terrain + overlay name at `origin - 1` or stamps
/// nothing on `false`; wiring that gate is the
/// integrator's shared-caller change, not claimed
/// here. Waterlogged below cells are invisible to this
/// name-only reader (sugar-cane precedent).
#[must_use]
pub(crate) fn kelp_survives(
    below: Option<&str>,
    below_solid: Option<bool>,
) -> bool {
    let Some(below) = below.and_then(short_block_name)
    else {
        return false;
    };
    if matches!(
        below,
        "water" | "flowing_water" | "kelp" | "kelp_plant"
    ) {
        return true;
    }
    if matches!(
        below,
        "air" | "cave_air" | "void_air" | "lava"
            | "flowing_lava" | "fire" | "soul_fire"
            | "torch" | "seagrass" | "tall_seagrass"
            | "sugar_cane" | "reeds" | "bubble_column"
    ) {
        return false;
    }
    below_solid == Some(true)
}

#[cfg(all(test, feature = "g1-tests"))]
mod kelp_survives_tests {
    use super::kelp_survives;

    // Exhaustive truth table over the predicate's
    // categories: named supports, resolved-solid
    // supports, known non-supports, and unknown /
    // malformed / missing below, each against every
    // `below_solid` value. Explicit lists, not just
    // owner equivalence, so a support dropped from
    // the owner also fails here.
    #[test]
    fn kelp_survives_exhaustive() {
        const SOLIDITY: [Option<bool>; 3] =
            [None, Some(false), Some(true)];
        // Named non-solid supports survive whatever
        // the solidity resolution says, short or
        // single-prefixed.
        for below in [
            "water",
            "flowing_water",
            "kelp",
            "kelp_plant",
        ] {
            for solid in SOLIDITY {
                assert!(
                    kelp_survives(Some(below), solid),
                    "{below} solid={solid:?}"
                );
                let prefixed =
                    format!("minecraft:{below}");
                assert!(
                    kelp_survives(Some(&prefixed), solid),
                    "{prefixed} solid={solid:?}"
                );
            }
        }
        // Solid supports (the native arm's pinned
        // set) survive only on a resolved-solid
        // assertion; unresolved (`None`) fails
        // closed instead of defaulting solid.
        for below in [
            "sand",
            "gravel",
            "dirt",
            "magma",
            "stone",
            "grass_block",
            "clay",
            "sandstone",
            "oak_log",
        ] {
            assert!(
                kelp_survives(Some(below), Some(true)),
                "{below} resolved solid"
            );
            for solid in [None, Some(false)] {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "{below} solid={solid:?} must pop"
                );
            }
        }
        // Known non-supports pop under every
        // solidity value, including a wrong
        // resolved-solid assertion.
        for below in [
            "air",
            "cave_air",
            "void_air",
            "lava",
            "flowing_lava",
            "fire",
            "soul_fire",
            "torch",
            "seagrass",
            "tall_seagrass",
            "sugar_cane",
            "reeds",
            "bubble_column",
        ] {
            for solid in SOLIDITY {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "{below} solid={solid:?} must pop"
                );
            }
        }
        // Unknown and near-miss spellings fail
        // closed while unresolved or resolved
        // non-solid; exact-name matching only.
        for below in [
            "not_a_real_block",
            "",
            "minecraft:",
            "minecraft:minecraft:kelp",
            "minecraft:minecraft:water",
            "foo:kelp",
            "Kelp",
            "KELP",
            " kelp",
            "kelp ",
            "kelps",
            "kelp_plants",
            "waters",
            "flowing_waters",
        ] {
            for solid in [None, Some(false)] {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "{below:?} solid={solid:?} must pop"
                );
            }
        }
        // Prefixed spellings take the same branches
        // as short ones beyond the named supports
        // above: a prefixed solid support still
        // needs the resolved-solid assertion, and a
        // prefixed known non-support still pops
        // under every solidity value.
        for below in ["sand", "stone", "oak_log"] {
            let prefixed = format!("minecraft:{below}");
            assert!(
                kelp_survives(Some(&prefixed), Some(true)),
                "{prefixed} resolved solid"
            );
            for solid in [None, Some(false)] {
                assert!(
                    !kelp_survives(Some(&prefixed), solid),
                    "{prefixed} solid={solid:?} must pop"
                );
            }
        }
        for below in [
            "air",
            "lava",
            "seagrass",
            "sugar_cane",
            "bubble_column",
        ] {
            let prefixed = format!("minecraft:{below}");
            for solid in SOLIDITY {
                assert!(
                    !kelp_survives(Some(&prefixed), solid),
                    "{prefixed} solid={solid:?} must pop"
                );
            }
        }
        // Malformed / foreign-namespace spellings
        // fail closed even against a resolved-solid
        // assertion: the unknown-name loop above
        // cannot pin this, since its well-formed
        // entries take the solid branch on
        // `Some(true)`.
        for below in [
            "",
            "minecraft:",
            "minecraft:minecraft:kelp",
            "minecraft:minecraft:water",
            "foo:kelp",
            "foo:stone",
            "Kelp",
            "KELP",
            " kelp",
            "kelp ",
            "minecraft:Stone",
            "minecraft: stone",
        ] {
            for solid in SOLIDITY {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "{below:?} solid={solid:?} must pop"
                );
            }
        }
        // Missing below never survives, even with a
        // resolved-solid assertion.
        for solid in SOLIDITY {
            assert!(
                !kelp_survives(None, solid),
                "missing below solid={solid:?} must pop"
            );
        }
    }

    // Focused owner pin: water and plant-form
    // (`kelp` / `kelp_plant`) supports survive
    // regardless of solidity resolution, short or
    // single-prefixed; an unknown (including an
    // unknown plant/water-looking name) or missing
    // below fails closed (unresolved `None`
    // solidity never defaults to solid).
    #[test]
    fn kelp_survives_water_kelp_unknown_below() {
        for below in [
            "water",
            "flowing_water",
            "kelp",
            "kelp_plant",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:kelp",
            "minecraft:kelp_plant",
        ] {
            for solid in [None, Some(false), Some(true)] {
                assert!(
                    kelp_survives(Some(below), solid),
                    "{below} solid={solid:?}"
                );
            }
        }
        for below in [
            "not_a_real_block",
            "minecraft:not_a_real_block",
            "unknown_plant",
            "minecraft:unknown_plant",
            "unknown_water",
            "minecraft:unknown_water",
        ] {
            for solid in [None, Some(false)] {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "unknown {below} solid={solid:?} \
                     must pop"
                );
            }
        }
        for solid in [None, Some(false), Some(true)] {
            assert!(
                !kelp_survives(None, solid),
                "missing below solid={solid:?} must pop"
            );
        }
    }

    // Solidity / unknown / missing contract, the one
    // truth-table cell the exhaustive pin leaves
    // implicit: `below_solid` is the caller's
    // RESOLUTION, not a hint. A well-formed unlisted
    // name (unknown or near-miss spelling) pops while
    // unresolved (`None`) or resolved non-solid, but
    // survives on `Some(true)` -- that value asserts
    // the name resolved solid in the caller's
    // registry, and any solid block supports kelp, so
    // this registry-free predicate must not whitelist
    // solid names. The fail-closed duty is therefore
    // on the caller: unknown names arrive as `None`,
    // never as a default-true lookup. What no
    // solidity assertion can save is also pinned
    // here in one place: missing below, malformed /
    // foreign spellings, and known non-supports.
    #[test]
    fn kelp_survives_solidity_unknown_missing_contract() {
        for below in [
            "not_a_real_block",
            "minecraft:not_a_real_block",
            "unknown_plant",
            "minecraft:unknown_water",
            "kelps",
            "waters",
            "flowing_waters",
            // Unlisted but real solid supports take
            // the same branch: no whitelist.
            "bedrock",
            "minecraft:glass",
            "obsidian",
        ] {
            for solid in [None, Some(false)] {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "{below} solid={solid:?} must pop"
                );
            }
            assert!(
                kelp_survives(Some(below), Some(true)),
                "{below} resolved-solid must survive"
            );
        }
        // Named supports need no solidity resolution;
        // missing / malformed / known non-supports
        // are not rescued by one.
        for solid in [None, Some(false), Some(true)] {
            for below in [
                "water",
                "flowing_water",
                "kelp",
                "kelp_plant",
            ] {
                assert!(
                    kelp_survives(Some(below), solid),
                    "{below} solid={solid:?}"
                );
            }
            assert!(
                !kelp_survives(None, solid),
                "missing below solid={solid:?} must pop"
            );
            for below in [
                "",
                "minecraft:",
                "minecraft:minecraft:kelp",
                "foo:stone",
                "Kelp",
                " kelp",
                "air",
                "lava",
                "seagrass",
                "bubble_column",
            ] {
                assert!(
                    !kelp_survives(Some(below), solid),
                    "{below:?} solid={solid:?} must pop"
                );
            }
        }
    }
}

/// Sugar cane, 1..=3 into air; cells are named
/// `sugar_cane`, stamp them `minecraft:reeds` via
/// [`remap_preset_cells`]. Soil + adjacent-water gates
/// stay in `decorate_sugar_cane`, at the survival levels
/// pinned by `sugar_cane_shore_origin_y`: soil height
/// 62, level with the adjacent top water block at y=62
/// (`SEA_LEVEL - 1`; `SEA_LEVEL` = 63 is the datum above
/// the water), first cane cell at y=63.
///
/// Submerged / non-air origin stamps nothing, enforced
/// here, not only by the caller: the vendored scan tests
/// `origin + 1 ..= origin + total`, never the origin
/// itself (module doc), so a gate-accepted submerged
/// column -- soil read overlay-first (raised overlay
/// dirt at 61 over a submerged bed), origin 62 the top
/// water cell, air above -- would stamp cane into the
/// water through this preset. An explicit non-air
/// origin therefore returns empty BEFORE any RNG draw:
/// only `None` (the closure contract's air / missing
/// snapshot key), `"air"` and `"minecraft:air"` are
/// air; water, flowing water, ice, solids, plants,
/// unknown and malformed names all fail closed, the
/// same exact-air rule the `MatchingBlocks(&["air"])`
/// scan applies above the origin. The production
/// caller's own origin-air check stays (it also keeps
/// the density draw off submerged columns), so this
/// backstop changes no stamped output or draw there;
/// it makes the preset contract hold for any caller.
pub(crate) fn sugar_cane_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    if matches!(
        block(origin.0, origin.1, origin.2),
        Some(name)
            if strip_minecraft_prefix(name) != "air"
    ) {
        return Ok(HorizonFeatureOutcome {
            placed: false,
            cells: Vec::new(),
        });
    }
    // Provider-typed entry over [`SUGAR_CANE_LAYERS`],
    // with the plain tuple entry's overworld
    // bounds/sea level/seed (`MIN_Y = -64`,
    // `MIN_Y + 383`, `SEA_LEVEL = 63`, seed 0 — the
    // `cactus_column` precedent), so routing through
    // the pinned provider value changes no bound,
    // scan, or RNG draw.
    horizon_block_column_provider_cells_in(
        &SUGAR_CANE_LAYERS,
        ColumnDirection::Up,
        AllowedPlacement::MatchingBlocks(&["air"]),
        false,
        origin,
        rng,
        &block,
        None,
        -64,
        -64 + 383,
        63,
        0,
    )
}

#[cfg(all(test, feature = "g1-tests"))]
mod sugar_cane_submerged_origin_tests {
    use super::{
        remap_preset_cells, sugar_cane_attempt_gate,
        sugar_cane_cells, sugar_cane_overlay_surface,
        LegacyRandom, RandomSource, SugarCaneSurface,
    };

    #[test]
    fn submerged_non_air_origin_stamps_nothing_overlay_soil_first(
    ) {
        // Soil overlay first: raised overlay dirt at
        // 61 over a submerged terrain bed at 60 is the
        // surface, and the gate accepts it beside
        // water at 61, origin 62 -- the top water
        // cell, air above. That submerged origin must
        // stamp nothing through the preset (the
        // vendored scan never tests the origin), for
        // every seed, drawing no RNG.
        let surface = sugar_cane_overlay_surface(
            60,
            -64,
            Some((61, Some("dirt"))),
            |_| None,
            |_| "clay",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 61,
                top: "dirt"
            }
        );
        let report = sugar_cane_attempt_gate(
            (0, 0),
            (1, surface.soil_y, 1),
            surface.top,
            [Some("water"), None, None, None],
            true,
        );
        assert_eq!(report.origin_y, Some(62));
        // Overlay-first snapshot model: overlay dirt
        // at the soil cell, no overlay at/above the
        // origin, terrain water up to 62, air above.
        let submerged = |_: i32, y: i32, _: i32| {
            Some(match y {
                61 => "dirt",
                ..=62 => "water",
                _ => "air",
            })
        };
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let mut untouched = rng.clone();
            let out = sugar_cane_cells(
                (1, 62, 1),
                &mut rng,
                submerged,
            )
            .unwrap();
            assert!(
                !out.placed && out.cells.is_empty(),
                "submerged origin seed {seed}"
            );
            assert_eq!(
                rng.next_long(),
                untouched.next_long(),
                "submerged origin drew RNG, seed {seed}"
            );
        }
        // Every explicit non-air origin class fails
        // closed the same way, air above it or not:
        // fluids, ice, solids, plants, cane itself,
        // unknown and malformed spellings.
        for name in [
            "water",
            "minecraft:water",
            "flowing_water",
            "ice",
            "frosted_ice",
            "stone",
            "dirt",
            "oak_leaves",
            "sugar_cane",
            "reeds",
            "unknown_block",
            "",
            "Air",
            "minecraft:minecraft:air",
            "foo:air",
        ] {
            let mut rng = LegacyRandom::new(9);
            let mut untouched = rng.clone();
            let out = sugar_cane_cells(
                (1, 62, 1),
                &mut rng,
                |_, y, _| {
                    Some(if y == 62 { name } else { "air" })
                },
            )
            .unwrap();
            assert!(
                !out.placed && out.cells.is_empty(),
                "non-air origin {name:?} stamped"
            );
            assert_eq!(
                rng.next_long(),
                untouched.next_long(),
                "non-air origin {name:?} drew RNG"
            );
        }
        // Overlay-first precedence both ways at the
        // origin: overlay air carved over terrain
        // water is replaceable and stamps; overlay
        // water over terrain air blocks. `None`
        // (missing snapshot key) and prefixed air
        // stamp too, so the guard is not always-empty.
        for (origin_cell, stamps) in [
            (Some("air"), true),
            (Some("minecraft:air"), true),
            (None, true),
            (Some("water"), false),
            (Some("stone"), false),
        ] {
            let mut rng = LegacyRandom::new(9);
            let out = sugar_cane_cells(
                (1, 62, 1),
                &mut rng,
                |_, y, _| {
                    if y == 62 {
                        origin_cell
                    } else {
                        Some("air")
                    }
                },
            )
            .unwrap();
            assert_eq!(
                out.placed, stamps,
                "origin {origin_cell:?}"
            );
            assert_eq!(
                !out.cells.is_empty(),
                stamps,
                "origin {origin_cell:?}"
            );
            if stamps {
                assert!((1..=3).contains(&out.cells.len()));
                assert!(out.cells.iter().enumerate().all(
                    |(i, c)| {
                        c.pos == (1, 62 + i as i32, 1)
                            && c.name == "sugar_cane"
                    }
                ));
            }
        }
        // Integrated overlay-first origin: the same
        // overlay-dirt soil (61) and gate origin (62)
        // above, but the origin cell itself resolves
        // overlay-first against terrain. Overlay
        // water (any spelling/form) over terrain air
        // is submerged and stamps nothing, drawing no
        // RNG; overlay air carved over terrain water
        // is the only submerged-looking case that
        // stamps. No overlay cell (`None`) must not
        // mask terrain either way: terrain water
        // still blocks, terrain air still stamps.
        // An unknown / malformed overlay origin is
        // NOT `None`: it wins over terrain air (and
        // water) and fails closed -- stamps nothing,
        // draws no RNG -- never falling through to
        // the terrain cell or reading as air. Only
        // exact `air` / `minecraft:air` overlay
        // origins stamp over submerged terrain.
        // Stamping cases also pin the stamped name:
        // preset `sugar_cane` cells remap to Bedrock
        // `reeds` at the same positions.
        for (overlay_origin, terrain_origin, stamps) in [
            (Some("water"), "air", false),
            (Some("minecraft:water"), "air", false),
            (Some("flowing_water"), "air", false),
            (Some("air"), "water", true),
            (Some("minecraft:air"), "water", true),
            (Some("unknown_block"), "air", false),
            (Some("minecraft:unknown_block"), "air", false),
            (Some("unknown_block"), "water", false),
            (Some(""), "air", false),
            (Some("Air"), "air", false),
            (Some("airs"), "air", false),
            (Some("minecraft:airs"), "air", false),
            (Some("minecraft:minecraft:air"), "air", false),
            (Some("foo:air"), "air", false),
            (None, "water", false),
            (None, "air", true),
        ] {
            let mut rng = LegacyRandom::new(9);
            let mut untouched = rng.clone();
            let out = sugar_cane_cells(
                (1, report.origin_y.unwrap(), 1),
                &mut rng,
                |_, y, _| {
                    let overlay = match y {
                        61 => Some("dirt"),
                        62 => overlay_origin,
                        _ => None,
                    };
                    overlay.or_else(|| {
                        Some(match y {
                            62 => terrain_origin,
                            ..=61 => "water",
                            _ => "air",
                        })
                    })
                },
            )
            .unwrap();
            assert_eq!(
                out.placed, stamps,
                "overlay {overlay_origin:?} / {terrain_origin:?}"
            );
            assert_eq!(
                !out.cells.is_empty(),
                stamps,
                "overlay {overlay_origin:?} / {terrain_origin:?}"
            );
            if stamps {
                assert!(out.cells.iter().enumerate().all(
                    |(i, c)| {
                        c.pos == (1, 62 + i as i32, 1)
                            && c.name == "sugar_cane"
                    }
                ));
                let stamped =
                    remap_preset_cells(out.clone()).unwrap();
                assert_eq!(stamped.cells.len(), out.cells.len());
                assert!(stamped
                    .cells
                    .iter()
                    .zip(&out.cells)
                    .all(|(s, c)| {
                        s.pos == c.pos && s.name == "reeds"
                    }));
            } else {
                assert_eq!(
                    rng.next_long(),
                    untouched.next_long(),
                    "overlay {overlay_origin:?} drew RNG"
                );
            }
        }
    }
}

/// Sugar-cane attempt density preset: probability a
/// gate-accepted shore column (see
/// [`sugar_cane_attempt_gate`]) draws a placement
/// attempt. The draw happens only AFTER that gate
/// (biome / elevation / soil / adjacent water) and
/// the caller's origin-air check, for accepted
/// columns only; a rejected column draws nothing.
/// UNPROVEN: this is the caller literal lifted out of
/// `worldgen::decorate_sugar_cane` (`rng.random() >=
/// 0.06` skips), a local-loop number — NOT a
/// transcribed vanilla/BDS `sugar_cane` density, and
/// no vanilla density claim is made for it. A BDS
/// census is owed before re-pinning it; changing the
/// value shifts which columns stamp (labelled
/// RNG/density shift), it does not shift the draw
/// stream itself as long as production keeps
/// drawing only through
/// [`sugar_cane_density_passes_accepted`].
pub(crate) const SUGAR_CANE_DENSITY: f64 = 0.06;

// Compile-time pin of the UNPROVEN 0.06 density
// above: drifting the preset fails the build, not
// only the runtime pin in
// `sugar_cane_density_tests`,
// so shore density cannot shift silently before the
// owed BDS census re-pins it. The value is only the
// gate threshold; the gate-before-draw order (draw
// only for a gate-accepted column) is enforced by
// `sugar_cane_density_passes_accepted` below and
// pinned by
// `rejected_column_never_draws_accepted_draws_once`.
// Explicit IEEE-754 bits, not `0.06f64.to_bits()`:
// an independent representation, so editing the
// preset and a same-literal pin together (or a
// decimal that merely rounds near 0.06) still
// fails the build. 0x3FAE_B851_EB85_1EB8 is the
// exact f64 nearest 0.06.
const _: () = assert!(
    SUGAR_CANE_DENSITY.to_bits() == 0x3FAE_B851_EB85_1EB8
);

/// Sugar-cane density gate, density as an explicit
/// parameter: the caller passes [`SUGAR_CANE_DENSITY`]
/// visibly (a census can vary it without editing this
/// preset) and supplies `roll` from its own stream.
/// This function draws NO RNG itself — the caller's
/// `PyRandom` stream and draw order are preserved
/// exactly, unlike a draw inside this preset, which
/// would move the roll onto the `LegacyRandom`
/// stream [`sugar_cane_cells`] uses and shift every
/// later draw. Passes iff `roll < density`, matching
/// the caller's `rng.random() >= 0.06` skip (a roll
/// exactly at the density skips). Fail-closed on
/// invalid inputs: a roll outside `[0, 1)`, a density
/// outside `[0, 1]`, or either being NaN/infinite
/// never passes, so a caller bug stamps nothing
/// instead of cane everywhere.
///
/// PRODUCTION ENFORCEMENT (grep-verified
/// 2026-12-16): production does NOT call this raw
/// gate directly -- the eager `rng.random()`
/// argument into it is deleted. The sole
/// production path is
/// [`sugar_cane_density_passes_accepted`] (called
/// by `worldgen::decorate_sugar_cane` after
/// [`sugar_cane_attempt_gate`] acceptance and its
/// origin-air check, with [`SUGAR_CANE_DENSITY`]),
/// which invokes its draw closure only on
/// acceptance and then delegates here; direct
/// callers of this function are tests only.
/// Because `roll` here is an eager argument, any
/// future direct caller would reintroduce
/// caller-discipline-only ordering: never
/// evaluate the roll for a rejected column, and
/// never draw it inside this preset (stream move
/// above).
#[must_use]
pub(crate) fn sugar_cane_density_passes(
    roll: f64,
    density: f64,
) -> bool {
    (0.0..1.0).contains(&roll)
        && (0.0..=1.0).contains(&density)
        && roll < density
}

/// Gate-before-draw sugar-cane density check: the
/// roll is drawn through `draw_roll` ONLY when
/// `report` is gate-accepted (`origin_y` is
/// `Some`); a rejected column returns `false`
/// without invoking the closure, so no RNG is
/// consumed for it and later columns' rolls do
/// not shift. An accepted column draws exactly
/// once and passes iff that roll is below
/// `density` (callers pass the unproven
/// [`SUGAR_CANE_DENSITY`], 0.06), with the same
/// fail-closed roll/density validation as
/// [`sugar_cane_density_passes`]. This replaces
/// relying on caller discipline with the eager
/// `roll` argument, where evaluating
/// `rng.random()` before the attempt gate would
/// silently draw for rejected columns.
///
/// STATUS: LIVE / production-enforced
/// (grep-verified 2026-12-16, no `dead_code`
/// allow remains on this helper):
/// `worldgen::decorate_sugar_cane` (production
/// caller `worldgen.rs:11444`) calls this helper
/// with the attempt `report`, `|| rng.random()`
/// and [`SUGAR_CANE_DENSITY`], after the
/// origin-air check, so gate-rejected and
/// submerged/non-air origins draw nothing and an
/// accepted origin-air column draws exactly once
/// at that spot; the eager raw-gate call it
/// replaced is deleted, so gate-before-draw is
/// enforced in code, not caller discipline. The
/// 0.06 value itself stays UNPROVEN (BDS census
/// owed, see [`SUGAR_CANE_DENSITY`]); liveness of
/// the enforcement is not a vanilla-density
/// claim.
#[must_use]
pub(crate) fn sugar_cane_density_passes_accepted(
    report: SugarCaneAttemptReport,
    draw_roll: impl FnOnce() -> f64,
    density: f64,
) -> bool {
    if report.origin_y.is_none() {
        // Rejected: never touch `draw_roll`.
        return false;
    }
    sugar_cane_density_passes(draw_roll(), density)
}

#[cfg(all(test, feature = "g1-tests"))]
mod sugar_cane_density_tests {
    use super::{
        sugar_cane_attempt_gate,
        sugar_cane_density_passes,
        sugar_cane_density_passes_accepted,
        SUGAR_CANE_DENSITY,
    };

    #[test]
    fn density_preset_is_the_unproven_caller_literal() {
        // Pin the lifted literal so a silent edit
        // cannot shift shore density; re-pinning it
        // needs the BDS census the preset doc owes,
        // not a drive-by tweak.
        assert_eq!(SUGAR_CANE_DENSITY, 0.06);
        assert_eq!(
            SUGAR_CANE_DENSITY.to_bits(),
            0x3FAE_B851_EB85_1EB8
        );
        // Boundary matches the caller's `>=` skip:
        // below the density passes, exactly at it
        // (and above) skips.
        assert!(sugar_cane_density_passes(
            0.0,
            SUGAR_CANE_DENSITY
        ));
        assert!(sugar_cane_density_passes(
            0.059,
            SUGAR_CANE_DENSITY
        ));
        assert!(!sugar_cane_density_passes(
            SUGAR_CANE_DENSITY,
            SUGAR_CANE_DENSITY
        ));
        assert!(!sugar_cane_density_passes(
            0.999,
            SUGAR_CANE_DENSITY
        ));
        // Deterministic sweep: exactly 6% of a fine
        // roll grid passes at the preset density.
        let passed = (0_i32..10_000)
            .filter(|&i| {
                sugar_cane_density_passes(
                    f64::from(i) / 10_000.0,
                    SUGAR_CANE_DENSITY,
                )
            })
            .count();
        assert_eq!(passed, 600);
    }

    #[test]
    fn explicit_density_parameter_controls_the_gate() {
        // The parameter, not the preset const, decides:
        // the same roll passes a higher density and
        // skips a lower one.
        assert!(sugar_cane_density_passes(0.5, 0.75));
        assert!(!sugar_cane_density_passes(0.5, 0.25));
        // Density 0 never passes, even a zero roll;
        // density 1 passes every valid roll.
        assert!(!sugar_cane_density_passes(0.0, 0.0));
        assert!(sugar_cane_density_passes(0.999, 1.0));
        let passed = (0_i32..10_000)
            .filter(|&i| {
                sugar_cane_density_passes(
                    f64::from(i) / 10_000.0,
                    0.25,
                )
            })
            .count();
        assert_eq!(passed, 2_500);
    }

    #[test]
    fn rejected_column_never_draws_accepted_draws_once() {
        // Gate before draw, accepted only: a
        // rejected report must not invoke the draw
        // closure at all (no RNG consumed, later
        // rolls unshifted); an accepted report
        // draws exactly once at the unproven 0.06
        // preset, boundary roll skips.
        let wet = [Some("water"), None, None, None];
        let rejected = sugar_cane_attempt_gate(
            (0, 0), (1, 62, 1), "sand", wet, false,
        );
        assert!(rejected.origin_y.is_none());
        assert!(!sugar_cane_density_passes_accepted(
            rejected,
            || panic!("rejected column must not draw"),
            SUGAR_CANE_DENSITY,
        ));
        let accepted = sugar_cane_attempt_gate(
            (0, 0), (1, 62, 1), "sand", wet, true,
        );
        assert_eq!(accepted.origin_y, Some(63));
        let draws = std::cell::Cell::new(0_usize);
        assert!(sugar_cane_density_passes_accepted(
            accepted,
            || {
                draws.set(draws.get() + 1);
                0.059
            },
            SUGAR_CANE_DENSITY,
        ));
        assert_eq!(draws.get(), 1);
        assert!(!sugar_cane_density_passes_accepted(
            accepted,
            || {
                draws.set(draws.get() + 1);
                SUGAR_CANE_DENSITY
            },
            SUGAR_CANE_DENSITY,
        ));
        assert_eq!(draws.get(), 2);
    }

    #[test]
    fn density_gate_order_is_attempt_draw_then_validation() {
        // Order pin across a shared roll stream, not
        // just one column: attempt gate first, then
        // exactly one draw per accepted column, then
        // roll/density validation. A rejected column
        // interleaved between accepted ones consumes
        // no roll, so the next accepted column gets
        // the NEXT roll in sequence -- drawing before
        // the attempt gate, or validating density
        // before drawing, shifts every later column.
        let wet = [Some("water"), None, None, None];
        let accepted = sugar_cane_attempt_gate(
            (0, 0), (1, 62, 1), "sand", wet, true,
        );
        let rejected = sugar_cane_attempt_gate(
            (0, 0), (1, 62, 1), "sand", wet, false,
        );
        assert!(accepted.origin_y.is_some());
        assert!(rejected.origin_y.is_none());
        // Pass, boundary-skip, pass: if the rejected
        // column drew, the second accepted column
        // would take the third roll and pass instead
        // of skipping on the boundary roll.
        let rolls = [0.059, SUGAR_CANE_DENSITY, 0.0];
        let next = std::cell::Cell::new(0_usize);
        let draw = || {
            let i = next.get();
            next.set(i + 1);
            rolls[i]
        };
        assert!(sugar_cane_density_passes_accepted(
            accepted,
            &draw,
            SUGAR_CANE_DENSITY,
        ));
        assert_eq!(next.get(), 1);
        assert!(!sugar_cane_density_passes_accepted(
            rejected,
            &draw,
            SUGAR_CANE_DENSITY,
        ));
        assert_eq!(next.get(), 1, "rejected drew a roll");
        assert!(!sugar_cane_density_passes_accepted(
            accepted,
            &draw,
            SUGAR_CANE_DENSITY,
        ));
        assert_eq!(next.get(), 2);
        // Validation runs AFTER the draw: an accepted
        // column with a NaN density still consumes
        // its roll (the 0.0 that would pass a valid
        // density) and fails closed. Validating
        // density first would preserve that roll for
        // the next column and shift the stream.
        assert!(!sugar_cane_density_passes_accepted(
            accepted,
            &draw,
            f64::NAN,
        ));
        assert_eq!(next.get(), 3, "NaN density skipped draw");
        // The attempt gate runs before both: a
        // rejected column with a NaN density draws
        // nothing at all.
        assert!(!sugar_cane_density_passes_accepted(
            rejected,
            || panic!("rejected column must not draw"),
            f64::NAN,
        ));
        assert_eq!(next.get(), 3);
    }

    #[test]
    fn invalid_roll_or_density_fails_closed() {
        for (roll, density) in [
            (f64::NAN, SUGAR_CANE_DENSITY),
            (0.0, f64::NAN),
            (f64::INFINITY, 1.0),
            (0.0, f64::INFINITY),
            // Roll is `[0, 1)`: 1.0 and negatives are
            // caller bugs, never a pass.
            (1.0, 1.0),
            (-0.1, SUGAR_CANE_DENSITY),
            // Density outside `[0, 1]` never passes,
            // even where `roll < density` would hold.
            (0.0, -0.1),
            (0.0, 1.1),
        ] {
            assert!(
                !sugar_cane_density_passes(roll, density),
                "roll {roll} density {density}"
            );
        }
    }
}

/// Exact-air scan for the cactus / sugar-cane presets:
/// the main tests read clear space as `None` and
/// blockers as `stone`, so nothing pinned the other
/// snapshot spellings. Explicit `air` (short or
/// `minecraft:`-prefixed, the module-doc closure
/// contract) must grow the identical column with the
/// identical RNG stream as `None` — a snapshot that
/// names its air cells must not truncate every
/// column to zero. Conversely `cave_air` / `void_air`
/// are distinct palette blocks, not air (Horizon
/// `matching_blocks: [air]`), and water, an existing
/// cactus/cane cell, the Bedrock name `reeds` leaking
/// into the Java snapshot, and any unknown name
/// (read as stone, module doc) must all fail closed:
/// at `origin + 1` zero cells and `placed == false`,
/// at `origin + 2` exactly the origin cell (scan /
/// headroom rule). The sampled 1..=3 height draw is
/// consumed either way — post-call RNG stream equals
/// the clear-air stream for the same seed — so a
/// pre-check that rejected a blocked attempt before
/// drawing would shift every later feature's stream
/// (labelled RNG/density shift) and fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn cactus_and_cane_grow_only_through_exact_air() {
    fn run(
        preset: usize,
        seed: i64,
        block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    ) -> (bool, Vec<(i32, i32, i32)>, Vec<&'static str>, i64)
    {
        let mut rng = LegacyRandom::new(seed);
        let out = match preset {
            0 => cactus_cells((0, 64, 0), &mut rng, &block),
            1 => {
                badlands_cactus_cells((0, 64, 0), &mut rng, &block)
            }
            _ => sugar_cane_cells((0, 64, 0), &mut rng, &block),
        }
        .unwrap();
        (
            out.placed,
            out.cells.iter().map(|c| c.pos).collect(),
            out.cells.iter().map(|c| c.name).collect(),
            rng.next_long(),
        )
    }
    // 0 = desert cactus, 1 = badlands cactus,
    // 2 = sugar cane; all three share the scan.
    for preset in 0..3 {
        for seed in 0..16 {
            let baseline = run(preset, seed, |_, _, _| None);
            assert!(baseline.0, "preset {preset} seed {seed}");
            assert!(
                (1..=3).contains(&baseline.1.len()),
                "preset {preset} seed {seed}: height 1..=3"
            );
            for name in ["air", "minecraft:air"] {
                assert_eq!(
                    run(preset, seed, |_, _, _| Some(name)),
                    baseline,
                    "preset {preset} seed {seed}: explicit \
                     {name:?} must equal None-air"
                );
            }
        }
        for seed in 0..8 {
            let baseline = run(preset, seed, |_, _, _| None);
            for name in [
                "cave_air",
                "void_air",
                "water",
                "cactus",
                "sugar_cane",
                "reeds",
                "minecraft:stone",
                "not_a_block_xyz",
            ] {
                let blocked =
                    run(preset, seed, |_, y, _| {
                        (y == 65).then_some(name)
                    });
                assert!(
                    !blocked.0 && blocked.1.is_empty(),
                    "preset {preset} seed {seed}: {name:?} \
                     at origin + 1 must write nothing"
                );
                assert_eq!(
                    blocked.3, baseline.3,
                    "preset {preset} seed {seed}: {name:?} \
                     truncation must not refund the \
                     height draw"
                );
                let clipped =
                    run(preset, seed, |_, y, _| {
                        (y == 66).then_some(name)
                    });
                assert_eq!(
                    clipped.1,
                    vec![(0, 64, 0)],
                    "preset {preset} seed {seed}: {name:?} \
                     at origin + 2 keeps the origin cell"
                );
                assert!(clipped.0);
                assert_eq!(
                    clipped.3, baseline.3,
                    "preset {preset} seed {seed}: {name:?} \
                     clip must not refund the height draw"
                );
            }
        }
    }
}

/// Shore sugar-cane survival levels, single authority
/// for the `decorate_sugar_cane` gate: the soil column
/// height is exactly 62, LEVEL with the horizontally
/// adjacent water column's top block at y=62
/// (`SEA_LEVEL - 1`; `SEA_LEVEL` = 63 is the datum above
/// the water, not a block level), and the first cane
/// cell therefore sits at y=63. Returns that cane
/// origin y, or `None` for every other pairing.
///
/// Why level, not one above (native/Horizon survive
/// drift, confirmed 2026-12-16): native `can_survive`
/// (`src/block_tick.rs`, `reeds` arm) requires water /
/// flowing water / frosted ice horizontally adjacent
/// to the GROUND block, i.e. at the soil's own y; the
/// Horizon adapter `survives` (`src/features.rs`,
/// `sugar_cane` arm) checks soil only and has no water
/// adjacency at all. The old pairing (soil 63, water
/// top 62, cane 64) put the water diagonally below the
/// soil: Horizon-surviving, but every stamped base cell
/// fails native `can_survive` (the cell beside the
/// soil at y=63 is air) and pops on neighbour update —
/// and `features::audit_names` (`reeds` arm, water at
/// cane_y - 1) flags it too. Soil 62 / water 62 / cane
/// 63 is the intersection all three accept. Total and
/// overflow-free for all `i32` inputs (no arithmetic on
/// unchecked values; pinned by test).
///
/// STATUS: test-only sea-level special case, NOT
/// production-called, so it is `cfg(test)`-gated.
/// Production gating is the general-
/// elevation [`sugar_cane_attempt_gate`] below,
/// called from `worldgen::decorate_sugar_cane`;
/// on levels the two agree (soil 62 beside top
/// water 62, cane origin 63). Do not wire this as
/// a second gate beside the attempt gate.
#[cfg(all(test, feature = "g1-tests"))] // test-only; see status above
#[must_use]
pub(crate) const fn sugar_cane_shore_origin_y(
    soil_height: i32,
    adjacent_top_water_y: i32,
) -> Option<i32> {
    // Literal levels, no arithmetic on the inputs: an
    // eager `soil_height + 1` overflowed at `i32::MAX`.
    // 63 = 62 + 1, pinned by test below.
    if soil_height == 62 && adjacent_top_water_y == 62 {
        Some(63)
    } else {
        None
    }
}

/// Shore sugar-cane soil at full vanilla width, the
/// single owner for both the `decorate_sugar_cane`
/// attempt gate and native `can_survive`
/// (`src/block_tick.rs`, `reeds` / `sugar_cane` arm,
/// base cell only; stacked cane is that arm's own
/// case, not soil): grass block / dirt / podzol /
/// coarse dirt / sand / red sand / mud / moss block
/// -- exactly the eight the `features::survives`
/// `sugar_cane` arm accepts under the base cell.
/// Nothing wider: clay (the deleted caller list's
/// extra, rejected by both survive rules, so cane
/// stamped on it popped), the shared-`SOIL` extras
/// (mycelium / farmland / rooted dirt / dirt path),
/// pale moss block, suspicious sand / gravel and
/// every non-soil fail closed (pinned exhaustively
/// by test). The former five-soil shore intersection
/// (grass block / dirt / sand / red sand / mud)
/// regressed survival once `block_tick` delegated
/// here: base cane placed on podzol / coarse dirt /
/// moss block beside water popped, though vanilla
/// keeps it. Widening this owner therefore also
/// widens the generation attempt gate below to
/// those three shores -- one owner, no second
/// narrower list to drift; the density consequence
/// is the gate doc's labelled shift. Accepts the
/// caller's `minecraft:`-prefixed top name or the
/// short name. LIVE via [`sugar_cane_attempt_gate`],
/// production-called from
/// `worldgen::decorate_sugar_cane` (see gate doc)
/// and from `block_tick::can_survive`; both
/// callers' old soil `matches!` lists are deleted.
#[must_use]
pub(crate) fn sugar_cane_shore_soil_survives(
    top: &str,
) -> bool {
    matches!(
        strip_minecraft_prefix(top),
        "grass_block" | "dirt" | "podzol"
            | "coarse_dirt" | "sand" | "red_sand"
            | "mud" | "moss_block"
    )
}

#[cfg(all(test, feature = "g1-tests"))]
mod sugar_cane_shore_soil_name_tests {
    use super::sugar_cane_shore_soil_survives;

    #[test]
    fn malformed_soil_names_fail_closed() {
        // Only the exact short name or one exact
        // `minecraft:` prefix is a soil. A repeated or
        // foreign namespace, case/whitespace drift, or
        // a suffixed name must not be normalized into
        // acceptance: stamping on a misread top block
        // would place cane the survive rules then pop.
        for top in [
            "minecraft:minecraft:dirt",
            "custom:dirt",
            "Minecraft:dirt",
            "minecraft:DIRT",
            "DIRT",
            " dirt",
            "dirt ",
            "minecraft:dirt ",
            "minecraft:",
            "dirt_path",
            "minecraft:grass",
            "minecraft:minecraft:podzol",
            "custom:moss_block",
            "PODZOL",
            "minecraft:coarse_dirt ",
        ] {
            assert!(
                !sugar_cane_shore_soil_survives(top),
                "{top:?} must fail closed"
            );
        }
    }

    #[test]
    fn widened_shore_soils_short_prefixed_and_negatives() {
        // Widening pin (predicate doc): podzol, coarse
        // dirt and moss block joined the former five
        // shore soils at full vanilla width, so base
        // cane on them survives instead of popping.
        // Both the short and `minecraft:`-prefixed
        // spellings must accept, exactly.
        for top in ["podzol", "coarse_dirt", "moss_block"] {
            assert!(
                sugar_cane_shore_soil_survives(top),
                "{top} short must survive"
            );
            assert!(
                sugar_cane_shore_soil_survives(
                    &format!("minecraft:{top}")
                ),
                "{top} prefixed must survive"
            );
        }
        // Exhaustive negatives, short and prefixed:
        // clay, the shared-`SOIL` extras, pale moss,
        // suspicious blocks, near-miss soil names,
        // stacked cane (not soil) and non-soils named
        // in the predicate doc fail closed -- the
        // widening admits the three above, no more.
        for top in [
            "clay",
            "mycelium",
            "farmland",
            "rooted_dirt",
            "dirt_with_roots",
            "dirt_path",
            "grass_path",
            "pale_moss_block",
            "muddy_mangrove_roots",
            "suspicious_sand",
            "suspicious_gravel",
            "sandstone",
            "red_sandstone",
            "gravel",
            "stone",
            "terracotta",
            "grass",
            "reeds",
            "sugar_cane",
            "water",
            "flowing_water",
            "lava",
            "air",
            "",
            "not_a_real_block",
        ] {
            assert!(
                !sugar_cane_shore_soil_survives(top),
                "{top:?} short must fail closed"
            );
            assert!(
                !sugar_cane_shore_soil_survives(
                    &format!("minecraft:{top}")
                ),
                "{top:?} prefixed must fail closed"
            );
        }
    }

    #[test]
    fn shore_soils_single_owner_source_pin() {
        // Single-owner source pin: behavioural pins
        // above and in the gate tests prove the
        // eight shore soils accept and the extras
        // reject TODAY, but nothing pinned WHERE
        // the set is spelled. A second narrower
        // list beside a caller (the former
        // five-soil drift), a widened arm here, or
        // the `features::survives` sugar_cane arm
        // drifting from this owner would stamp or
        // keep cane the other rule pops while
        // today's outputs still pass. So: the
        // predicate slice holds the exact
        // eight-arm spelling once, the features
        // arm the same eight in its own order
        // once, and both production callers
        // delegate instead of re-listing soils.
        // Needles concat!-split so this test's
        // own source cannot satisfy a count.
        let own = include_str!("block_column.rs");
        let tick = include_str!("../block_tick.rs");
        let features = include_str!("../features.rs");
        let n = |s: &str, needle: &str| {
            s.matches(needle).count()
        };
        fn slice<'a>(
            s: &'a str,
            start: &str,
            end: &str,
        ) -> &'a str {
            let a = s.find(start).unwrap();
            let b = s[a..].find(end).unwrap() + a;
            &s[a..b]
        }
        // One definition, exact eight-arm body.
        assert_eq!(n(own, concat!(
            "pub(crate) fn sugar_cane_shore_",
            "soil_survives(")), 1);
        let pred = slice(
            own,
            concat!("pub(crate) fn sugar_cane_",
                    "shore_soil_survives("),
            concat!("#[cfg(all(test, feature = \"g1-tests\"))]\nmod sugar_cane_",
                    "shore_soil_name_tests {"),
        );
        assert_eq!(n(pred, concat!(
            "\"grass_block\" | \"dirt\" | \"podzol\"\n",
            "            | \"coarse_dirt\" | \"sand\"",
            " | \"red_sand\"\n",
            "            | \"mud\" | \"moss_block\"")), 1);
        // The features arm spells the same eight,
        // in its own order, exactly once: the
        // name-only reader cannot drift wider
        // (clay / shared-SOIL extras) or narrower
        // (dropping podzol / coarse dirt / moss).
        let arm = slice(
            features,
            concat!("\"sugar_cane\"", " => {"),
            concat!("\"bamboo\" | \"bamboo_",
                    "sapling\" => {"),
        );
        assert_eq!(n(arm, concat!(
            "matches!(below, \"sand\" | \"red_sand\"\n",
            "                                 | \"dirt\"",
            " | \"grass_block\"\n",
            "                                 | \"podzol\"",
            " | \"coarse_dirt\"\n",
            "                                 | \"mud\"",
            " | \"moss_block\")")), 1);
        for soil in ["grass_block", "dirt", "podzol",
                     "coarse_dirt", "sand", "red_sand",
                     "mud", "moss_block"] {
            let quoted = format!("\"{soil}\"");
            assert_eq!(n(pred, &quoted), 1, "pred {soil}");
            assert_eq!(n(arm, &quoted), 1, "arm {soil}");
            assert!(sugar_cane_shore_soil_survives(soil));
        }
        for extra in ["clay", "mycelium", "farmland",
                      "rooted_dirt", "dirt_path",
                      "pale_moss_block",
                      "suspicious_sand",
                      "suspicious_gravel"] {
            let quoted = format!("\"{extra}\"");
            assert_eq!(n(pred, &quoted), 0, "pred {extra}");
            assert_eq!(n(arm, &quoted), 0, "arm {extra}");
            assert!(!sugar_cane_shore_soil_survives(extra));
        }
        // Production callers delegate, once each:
        // the attempt gate in this file and native
        // `can_survive` in block_tick. Neither
        // re-lists the soils beside the call.
        assert_eq!(n(own, concat!(
            "let soil_ok = sugar_cane_shore_",
            "soil_survives(soil);")), 1);
        assert_eq!(n(tick, concat!(
            "sugar_cane_shore_soil_",
            "survives(b)")), 1);
    }
}

/// Why a sugar-cane attempt was rejected, in the
/// deterministic order [`sugar_cane_attempt_gate`]
/// reports the FIRST failure (the report also carries
/// every individual verdict, so the order hides
/// nothing). LIVE: carried by the gate report the
/// production caller reads (see gate doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SugarCaneAttemptRejection {
    /// Caller said the landed column's biome row
    /// carries no sugar-cane feature.
    Biome,
    /// Soil outside the elevation bounds below.
    Elevation,
    /// Soil outside the vanilla eight
    /// ([`sugar_cane_shore_soil_survives`]).
    Soil,
    /// No water / flowing water / frosted ice
    /// horizontally adjacent to the soil block.
    NoWaterAdjacent,
}

/// Border-spill accounting for one sugar-cane
/// column: the column is vertical (one x/z, 1..=3
/// cells), so spill is whole-column — either every
/// stamped cell lands in `destination_chunk` or
/// none does; there is no partial-column spill to
/// clip. Reported, never clipped here: an
/// offset-16 attempt landing in the neighbour
/// chunk must stamp there whole (overlay merge),
/// not be dropped for leaving the origin chunk.
/// LIVE: carried by the gate report the production
/// caller reads (see gate doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SugarCaneSpillReport {
    pub(crate) origin_chunk: (i32, i32),
    pub(crate) destination_chunk: (i32, i32),
    /// Destination differs from origin chunk.
    pub(crate) spills: bool,
    /// Max blocks past the origin chunk's border
    /// (0 in-chunk; 1 for an offset-16 landing).
    pub(crate) overshoot: i32,
    /// Cells that can land in the destination
    /// chunk: the preset maximum 3 for an accepted
    /// attempt (actual height 1..=3 is drawn later
    /// by [`sugar_cane_cells`], truncation may
    /// shorten it), 0 for a rejected one.
    pub(crate) column_cells_max: usize,
}

/// Verdict of [`sugar_cane_attempt_gate`]:
/// `origin_y` is `Some(soil_y + 1)` iff every gate
/// passed; `rejection` names the first failure.
/// LIVE: `worldgen::decorate_sugar_cane` reads
/// `origin_y` (and `spill`) per column (gate doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SugarCaneAttemptReport {
    pub(crate) origin_y: Option<i32>,
    pub(crate) rejection:
        Option<SugarCaneAttemptRejection>,
    pub(crate) biome_ok: bool,
    pub(crate) elevation_ok: bool,
    pub(crate) soil_ok: bool,
    pub(crate) water_adjacent: bool,
    pub(crate) spill: SugarCaneSpillReport,
}

/// Sugar-cane attempt gate, the general-elevation
/// model the sea-level shore helpers above are the
/// y=62 special case of. In-repo BDS/native `reeds`
/// survival (`features::survives` `sugar_cane` arm,
/// `worldgen` audit `reeds` arm) is elevation-free:
/// a base cell survives on native soil with water /
/// flowing water / frosted ice horizontally
/// adjacent to the GROUND block (soil's own y, not
/// beside the cane, not diagonally below) — a lake
/// or river shore at any altitude qualifies, which
/// the deleted sea-level-only scan (soil exactly
/// 62, see `sugar_cane_shore_origin_y`) never
/// attempted. This gate therefore bounds elevation only by
/// the overworld column (`live48::settings`
/// OVERWORLD: min_y -64, height 384, top 319) and
/// the preset's own reach: soil in `-64..=316`, so
/// origin `soil + 1` and the tallest tip
/// `soil + 3` both stay in-world. It is a SURVIVAL
/// gate, not a vanilla attempt distribution: where
/// BDS actually attempts cane (and how often) is
/// not transcribed in-repo, so no attempt-density
/// claim is made here — [`SUGAR_CANE_DENSITY`]
/// stays 0.06, unchanged and unproven (its doc),
/// and this helper neither applies nor draws it.
///
/// Soil is the full vanilla width
/// ([`sugar_cane_shore_soil_survives`]: grass block
/// / dirt / podzol / coarse dirt / sand / red sand
/// / mud / moss block), the same eight native
/// `can_survive` and the `features::survives` arm
/// accept, so a stamped column never pops for its
/// soil and placed cane on podzol / coarse dirt /
/// moss block survives through the same owner.
/// Generation attempts therefore also land on
/// those three shores the former five-soil
/// intersection rejected -- a labelled density
/// shift vs that gate (BDS census / golden re-pin
/// owed with the density note above), never clay
/// or the shared-`SOIL` extras. Biome enters as
/// `biome_eligible`, the caller's verdict for the
/// LANDED column: in-repo every decoration row
/// carries `bedrock_horizon:sugar_cane` and the
/// body filters per column, so no biome exclusion
/// list is invented here; a spill column is gated
/// on its own landed biome, never re-gated against
/// the origin chunk's. `adjacent_at_soil_y` is the
/// four horizontal neighbour names AT the soil's y
/// (`None` = air/missing, fails closed; only exact
/// short or one `minecraft:` prefix reads, regular
/// `ice` does not count — only frosted ice).
/// `candidate` is `(x, soil_y, z)`.
///
/// LIVE (production-called 2026-12-16):
/// `worldgen::decorate_sugar_cane` is the sole
/// production caller and this gate is its single
/// attempt gate — the local duplicates it replaced
/// (the `height != SEA_LEVEL - 1` proxy, the direct
/// soil call, the neighbour-height/ice-top water
/// proxy, `sugar_cane_shore_origin_y`) are
/// deleted there. The caller supplies the REAL
/// neighbour names at `soil_y` (overlay cell first,
/// else the terrain name at that y; regular ice
/// fails the water test), `biome_eligible` from
/// the decoration-plan row for the landed column,
/// and stamps an accepted column whole through its
/// margin-expanded overlay bounds (report `spill`,
/// never clip). On rejection it stamps nothing and
/// draws no RNG for the column. The 0.06 density
/// draw happens in the caller AFTER this gate,
/// only for gate-accepted columns, before the
/// occupied/bounds checks and the height-seed
/// draw — a labelled RNG/density shift vs the
/// deleted scan, and the 0.06 value itself stays
/// unproven (see [`SUGAR_CANE_DENSITY`]; BDS
/// census and golden re-pin owed). This helper
/// never draws RNG.
#[must_use]
pub(crate) fn sugar_cane_attempt_gate(
    origin_chunk: (i32, i32),
    candidate: (i32, i32, i32),
    soil: &str,
    adjacent_at_soil_y: [Option<&str>; 4],
    biome_eligible: bool,
) -> SugarCaneAttemptReport {
    let (x, soil_y, z) = candidate;
    // Range test only, no arithmetic on unchecked
    // input: i32 extremes reject, never wrap.
    let elevation_ok = (-64..=316).contains(&soil_y);
    let soil_ok = sugar_cane_shore_soil_survives(soil);
    let water_adjacent =
        adjacent_at_soil_y.iter().any(|name| {
            matches!(
                name.map(strip_minecraft_prefix),
                Some(
                    "water" | "flowing_water"
                        | "frosted_ice"
                )
            )
        });
    let rejection = if !biome_eligible {
        Some(SugarCaneAttemptRejection::Biome)
    } else if !elevation_ok {
        Some(SugarCaneAttemptRejection::Elevation)
    } else if !soil_ok {
        Some(SugarCaneAttemptRejection::Soil)
    } else if !water_adjacent {
        Some(SugarCaneAttemptRejection::NoWaterAdjacent)
    } else {
        None
    };
    let destination_chunk =
        (x.div_euclid(16), z.div_euclid(16));
    // Overshoot in i64, clamped, like the pile
    // report: extreme chunk/position inputs cannot
    // wrap into a false in-chunk verdict.
    let axis = |chunk: i32, v: i32| -> i64 {
        let min = i64::from(chunk) * 16;
        let v = i64::from(v);
        if v < min {
            min - v
        } else if v >= min + 16 {
            v - (min + 15)
        } else {
            0
        }
    };
    let overshoot = axis(origin_chunk.0, x)
        .max(axis(origin_chunk.1, z))
        .min(i64::from(i32::MAX)) as i32;
    SugarCaneAttemptReport {
        // Lazy: soil_y + 1 only on acceptance
        // (soil_y <= 316 there); an eager then_some
        // would overflow at soil_y == i32::MAX.
        origin_y: rejection.is_none().then(|| soil_y + 1),
        rejection,
        biome_ok: biome_eligible,
        elevation_ok,
        soil_ok,
        water_adjacent,
        spill: SugarCaneSpillReport {
            origin_chunk,
            destination_chunk,
            spills: destination_chunk != origin_chunk,
            overshoot,
            column_cells_max: if rejection.is_none() {
                SUGAR_CANE_HEIGHT.1 as usize
            } else {
                0
            },
        },
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod sugar_cane_attempt_gate_tests {
    use super::{
        sugar_cane_attempt_gate, sugar_cane_shore_origin_y,
        SugarCaneAttemptRejection, SUGAR_CANE_DENSITY,
    };

    const WET: [Option<&str>; 4] =
        [Some("water"), None, None, None];
    const DRY: [Option<&str>; 4] = [None; 4];

    #[test]
    fn sea_level_shore_matches_existing_helpers() {
        // y=62 soil + water at soil level is the
        // production pairing: same origin 63 the
        // shore helper pins, in-chunk, no spill.
        let r = sugar_cane_attempt_gate(
            (0, 0), (3, 62, 5), "minecraft:sand", WET,
            true,
        );
        assert_eq!(r.origin_y, Some(63));
        assert_eq!(
            r.origin_y,
            sugar_cane_shore_origin_y(62, 62)
        );
        assert_eq!(r.rejection, None);
        assert!(!r.spill.spills);
        assert_eq!(r.spill.overshoot, 0);
        assert_eq!(r.spill.column_cells_max, 3);
        // Density preset untouched by this gate:
        // still the unproven 0.06 caller literal.
        assert_eq!(SUGAR_CANE_DENSITY, 0.06);
    }

    #[test]
    fn any_elevation_with_water_beside_soil_passes() {
        // Native reeds survival has no sea-level
        // term: high lake and low river shores pass
        // where the y=62 production scan cannot.
        for soil_y in [-64, -10, 0, 61, 63, 100, 316] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, soil_y, 1), "dirt", WET,
                true,
            );
            assert_eq!(
                r.origin_y,
                Some(soil_y + 1),
                "soil_y {soil_y}"
            );
        }
        // Flowing water and frosted ice count,
        // prefixed spellings included.
        for wet in [
            "flowing_water",
            "frosted_ice",
            "minecraft:water",
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, 80, 1),
                "mud",
                [None, None, Some(wet), None],
                true,
            );
            assert_eq!(r.origin_y, Some(81), "{wet}");
        }
    }

    #[test]
    fn elevation_bounds_fail_closed() {
        // Soil 317 would put the tallest tip at
        // 320, above the overworld top 319; -65 is
        // below min_y. Extremes reject, no wrap.
        for soil_y in [-65, 317, i32::MIN, i32::MAX] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, soil_y, 1), "sand", WET,
                true,
            );
            assert_eq!(r.origin_y, None, "{soil_y}");
            assert_eq!(
                r.rejection,
                Some(SugarCaneAttemptRejection::Elevation)
            );
            assert!(!r.elevation_ok);
            assert_eq!(r.spill.column_cells_max, 0);
        }
    }

    #[test]
    fn soil_water_and_biome_gates() {
        // Dry soil, regular ice, and malformed
        // water spellings all fail the water gate.
        for adjacent in [
            DRY,
            [Some("ice"), None, None, None],
            [Some("custom:water"), None, None, None],
            [Some("minecraft:minecraft:water"), None,
             None, None],
            [Some("Water"), None, None, None],
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, 62, 1), "sand", adjacent,
                true,
            );
            assert_eq!(
                r.rejection,
                Some(
                    SugarCaneAttemptRejection::NoWaterAdjacent
                ),
                "{adjacent:?}"
            );
            assert!(!r.water_adjacent);
        }
        // Vanilla width: all eight soils pass wet,
        // prefixed spellings of the widened three
        // included; clay / shared-`SOIL` extras /
        // pale moss / non-soils reject even wet.
        for soil in ["grass_block", "dirt", "podzol",
                     "coarse_dirt", "sand", "red_sand",
                     "mud", "moss_block",
                     "minecraft:podzol",
                     "minecraft:coarse_dirt",
                     "minecraft:moss_block"] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, 62, 1), soil, WET, true,
            );
            assert_eq!(r.rejection, None, "{soil}");
            assert!(r.soil_ok, "{soil}");
            assert_eq!(r.origin_y, Some(63), "{soil}");
        }
        for soil in ["clay", "mycelium", "farmland",
                     "rooted_dirt", "pale_moss_block",
                     "stone", "reeds"] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, 62, 1), soil, WET, true,
            );
            assert_eq!(
                r.rejection,
                Some(SugarCaneAttemptRejection::Soil),
                "{soil}"
            );
            assert!(!r.soil_ok, "{soil}");
        }
        // Biome verdict is the caller's; false
        // rejects first, individual verdicts still
        // reported truthfully.
        let r = sugar_cane_attempt_gate(
            (0, 0), (1, 62, 1), "sand", WET, false,
        );
        assert_eq!(
            r.rejection,
            Some(SugarCaneAttemptRejection::Biome)
        );
        assert!(!r.biome_ok && r.soil_ok && r.water_adjacent);
    }

    #[test]
    fn spill_report_whole_column() {
        // Offset-16 east landing: whole column
        // spills one block past the border into
        // chunk (1, 0); gate verdict unaffected.
        let r = sugar_cane_attempt_gate(
            (0, 0), (16, 62, 3), "grass_block", WET,
            true,
        );
        assert_eq!(r.origin_y, Some(63));
        assert!(r.spill.spills);
        assert_eq!(r.spill.destination_chunk, (1, 0));
        assert_eq!(r.spill.overshoot, 1);
        assert_eq!(r.spill.column_cells_max, 3);
        // Negative coordinates floor-divide: x=-1
        // is chunk -1, one past the west border;
        // diagonal spill reports both axes' max.
        let r = sugar_cane_attempt_gate(
            (0, 0), (-1, 62, 17), "sand", WET, true,
        );
        assert_eq!(r.spill.destination_chunk, (-1, 1));
        assert_eq!(r.spill.overshoot, 2);
        // A rejected spill column reports its
        // destination but zero cells to route.
        let r = sugar_cane_attempt_gate(
            (2, -1), (48, 62, -16), "sand", DRY, true,
        );
        assert!(r.spill.spills);
        assert_eq!(r.spill.destination_chunk, (3, -1));
        assert_eq!(r.spill.column_cells_max, 0);
    }

    #[test]
    fn neighbour_water_soil_biome_spill_pinned() {
        // Neighbour water: ANY one of the four
        // horizontal slots at soil y qualifies, the
        // other three may be anything non-water.
        for slot in 0..4 {
            let mut adjacent = DRY;
            adjacent[slot] = Some("water");
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, 62, 1), "sand", adjacent,
                true,
            );
            assert_eq!(r.origin_y, Some(63), "slot {slot}");
            assert!(r.water_adjacent, "slot {slot}");
            assert_eq!(r.rejection, None, "slot {slot}");
        }
        let r = sugar_cane_attempt_gate(
            (0, 0),
            (1, 62, 1),
            "sand",
            [Some("stone"), Some("lava"),
             Some("water"), Some("ice")],
            true,
        );
        assert_eq!(r.origin_y, Some(63));
        // All three waters, short and prefixed.
        for wet in [
            "water",
            "flowing_water",
            "frosted_ice",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:frosted_ice",
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, 62, 1),
                "sand",
                [None, Some(wet), None, None],
                true,
            );
            assert_eq!(r.origin_y, Some(63), "{wet}");
            assert!(r.water_adjacent, "{wet}");
        }
        // Near-water and malformed neighbours fail
        // closed: regular/packed/blue ice, bubble
        // column, lava, plants in water, and any
        // namespace/case/whitespace drift.
        for dry in [
            "ice",
            "packed_ice",
            "blue_ice",
            "minecraft:ice",
            "bubble_column",
            "lava",
            "flowing_lava",
            "kelp",
            "seagrass",
            "water ",
            " water",
            "minecraft:water ",
            "",
            "minecraft:",
            "custom:frosted_ice",
            "FROSTED_ICE",
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, 62, 1),
                "sand",
                [Some(dry), None, None, None],
                true,
            );
            assert_eq!(
                r.rejection,
                Some(
                    SugarCaneAttemptRejection::NoWaterAdjacent
                ),
                "{dry:?}"
            );
            assert!(!r.water_adjacent, "{dry:?}");
            assert_eq!(r.origin_y, None, "{dry:?}");
            assert_eq!(
                r.spill.column_cells_max, 0, "{dry:?}"
            );
        }
        // Soil: all eight vanilla soils pass through
        // the gate prefixed, not only the widened
        // three; malformed soil names reject wet.
        for soil in [
            "minecraft:grass_block",
            "minecraft:dirt",
            "minecraft:podzol",
            "minecraft:coarse_dirt",
            "minecraft:sand",
            "minecraft:red_sand",
            "minecraft:mud",
            "minecraft:moss_block",
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, 62, 1), soil, WET, true,
            );
            assert_eq!(r.origin_y, Some(63), "{soil}");
            assert!(r.soil_ok, "{soil}");
        }
        for soil in [
            "custom:dirt",
            "minecraft:minecraft:dirt",
            "DIRT",
            "dirt ",
            "",
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0), (1, 62, 1), soil, WET, true,
            );
            assert_eq!(
                r.rejection,
                Some(SugarCaneAttemptRejection::Soil),
                "{soil:?}"
            );
            assert!(!r.soil_ok, "{soil:?}");
            assert!(r.water_adjacent, "{soil:?}");
        }
        // Biome eligibility is first in rejection
        // order, then elevation, then soil, then
        // water; individual verdicts stay truthful
        // even when an earlier gate masks the rest.
        let r = sugar_cane_attempt_gate(
            (0, 0), (1, 317, 1), "clay", DRY, false,
        );
        assert_eq!(
            r.rejection,
            Some(SugarCaneAttemptRejection::Biome)
        );
        assert!(!r.biome_ok && !r.elevation_ok);
        assert!(!r.soil_ok && !r.water_adjacent);
        assert_eq!(r.origin_y, None);
        let r = sugar_cane_attempt_gate(
            (0, 0), (1, 317, 1), "clay", DRY, true,
        );
        assert_eq!(
            r.rejection,
            Some(SugarCaneAttemptRejection::Elevation)
        );
        assert!(r.biome_ok && !r.elevation_ok);
        assert!(!r.soil_ok && !r.water_adjacent);
        let r = sugar_cane_attempt_gate(
            (0, 0), (1, 62, 1), "clay", DRY, true,
        );
        assert_eq!(
            r.rejection,
            Some(SugarCaneAttemptRejection::Soil)
        );
        assert!(r.elevation_ok && !r.soil_ok);
        assert!(!r.water_adjacent);
        // A spill column is gated on its LANDED
        // biome: ineligible rejects whole (spill
        // still reported, zero cells), eligible
        // accepts whole; soil/water verdicts are
        // unaffected by the biome verdict.
        let r = sugar_cane_attempt_gate(
            (0, 0), (16, 62, 3), "sand", WET, false,
        );
        assert_eq!(
            r.rejection,
            Some(SugarCaneAttemptRejection::Biome)
        );
        assert_eq!(r.origin_y, None);
        assert!(r.elevation_ok && r.soil_ok);
        assert!(r.water_adjacent && !r.biome_ok);
        assert!(r.spill.spills);
        assert_eq!(r.spill.origin_chunk, (0, 0));
        assert_eq!(r.spill.destination_chunk, (1, 0));
        assert_eq!(r.spill.overshoot, 1);
        assert_eq!(r.spill.column_cells_max, 0);
        let r = sugar_cane_attempt_gate(
            (0, 0), (16, 62, 3), "sand", WET, true,
        );
        assert_eq!(r.origin_y, Some(63));
        assert_eq!(r.spill.column_cells_max, 3);
        // Spill boundaries: chunk-edge columns stay
        // in-chunk on all four sides; one past any
        // border spills exactly one into that chunk.
        for candidate in
            [(0, 62, 0), (15, 62, 15), (15, 62, 0),
             (0, 62, 15)]
        {
            let r = sugar_cane_attempt_gate(
                (0, 0), candidate, "sand", WET, true,
            );
            assert!(!r.spill.spills, "{candidate:?}");
            assert_eq!(
                r.spill.destination_chunk, (0, 0),
                "{candidate:?}"
            );
            assert_eq!(r.spill.overshoot, 0);
        }
        for (candidate, destination) in [
            ((16, 62, 0), (1, 0)),
            ((-1, 62, 0), (-1, 0)),
            ((0, 62, 16), (0, 1)),
            ((0, 62, -1), (0, -1)),
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0), candidate, "sand", WET, true,
            );
            assert!(r.spill.spills, "{candidate:?}");
            assert_eq!(
                r.spill.destination_chunk, destination,
                "{candidate:?}"
            );
            assert_eq!(r.spill.overshoot, 1);
            assert_eq!(r.origin_y, Some(63));
        }
        // Negative origin chunk: its own edge
        // columns are in-chunk, not spill.
        for candidate in [(-16, 62, -32), (-1, 62, -17)] {
            let r = sugar_cane_attempt_gate(
                (-1, -2), candidate, "sand", WET, true,
            );
            assert!(!r.spill.spills, "{candidate:?}");
            assert_eq!(r.spill.origin_chunk, (-1, -2));
            assert_eq!(
                r.spill.destination_chunk, (-1, -2),
                "{candidate:?}"
            );
            assert_eq!(r.spill.overshoot, 0);
        }
        // Extreme x cannot wrap the spill verdict:
        // destination floor-divides and overshoot
        // clamps at i32::MAX on the west side.
        let r = sugar_cane_attempt_gate(
            (0, 0), (i32::MAX, 62, 0), "sand", WET,
            true,
        );
        assert!(r.spill.spills);
        assert_eq!(
            r.spill.destination_chunk, (134_217_727, 0)
        );
        assert_eq!(r.spill.overshoot, 2_147_483_632);
        let r = sugar_cane_attempt_gate(
            (0, 0), (i32::MIN, 62, 0), "sand", WET,
            true,
        );
        assert!(r.spill.spills);
        assert_eq!(
            r.spill.destination_chunk, (-134_217_728, 0)
        );
        assert_eq!(r.spill.overshoot, i32::MAX);
        // Soil/elevation-rejected spill columns also
        // report destination with zero cells.
        for (candidate, soil, rejection) in [
            (
                (16, 62, 3),
                "clay",
                SugarCaneAttemptRejection::Soil,
            ),
            (
                (16, 317, 3),
                "sand",
                SugarCaneAttemptRejection::Elevation,
            ),
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0), candidate, soil, WET, true,
            );
            assert_eq!(r.rejection, Some(rejection));
            assert!(r.spill.spills);
            assert_eq!(
                r.spill.destination_chunk, (1, 0)
            );
            assert_eq!(r.spill.column_cells_max, 0);
            assert_eq!(r.origin_y, None);
        }
    }

    #[test]
    fn sugar_gate_elevation_precedence_exhaustive() {
        // Elevation is second only to biome and
        // outranks soil and water: exhaust the
        // biome x soil x water truth table on both
        // sides of each elevation bound (just
        // outside / just inside, plus i32 extremes
        // outside). Individual verdicts must stay
        // truthful whatever rejection is reported.
        for soil_y in [-65, 317, i32::MIN, i32::MAX] {
            for biome in [false, true] {
                for soil_ok in [false, true] {
                    for wet in [false, true] {
                        let r = sugar_cane_attempt_gate(
                            (0, 0),
                            (1, soil_y, 1),
                            if soil_ok {
                                "sand"
                            } else {
                                "clay"
                            },
                            if wet { WET } else { DRY },
                            biome,
                        );
                        let want = if biome {
                            SugarCaneAttemptRejection::Elevation
                        } else {
                            SugarCaneAttemptRejection::Biome
                        };
                        assert_eq!(
                            r.rejection,
                            Some(want),
                            "y {soil_y} biome {biome} \
                             soil {soil_ok} wet {wet}"
                        );
                        assert_eq!(r.biome_ok, biome);
                        assert!(
                            !r.elevation_ok,
                            "y {soil_y}"
                        );
                        assert_eq!(r.soil_ok, soil_ok);
                        assert_eq!(r.water_adjacent, wet);
                        assert_eq!(r.origin_y, None);
                        assert_eq!(
                            r.spill.column_cells_max, 0
                        );
                    }
                }
            }
        }
        // Just inside both bounds elevation never
        // masks the later gates: same truth table
        // falls through biome -> soil -> water ->
        // accept, origin/cells only on full pass.
        for soil_y in [-64, 316] {
            for biome in [false, true] {
                for soil_ok in [false, true] {
                    for wet in [false, true] {
                        let r = sugar_cane_attempt_gate(
                            (0, 0),
                            (1, soil_y, 1),
                            if soil_ok {
                                "sand"
                            } else {
                                "clay"
                            },
                            if wet { WET } else { DRY },
                            biome,
                        );
                        let want = if !biome {
                            Some(
                                SugarCaneAttemptRejection::Biome,
                            )
                        } else if !soil_ok {
                            Some(
                                SugarCaneAttemptRejection::Soil,
                            )
                        } else if !wet {
                            Some(SugarCaneAttemptRejection::NoWaterAdjacent)
                        } else {
                            None
                        };
                        assert_eq!(
                            r.rejection, want,
                            "y {soil_y} biome {biome} \
                             soil {soil_ok} wet {wet}"
                        );
                        assert_eq!(r.biome_ok, biome);
                        assert!(
                            r.elevation_ok,
                            "y {soil_y}"
                        );
                        assert_eq!(r.soil_ok, soil_ok);
                        assert_eq!(r.water_adjacent, wet);
                        assert_eq!(
                            r.origin_y,
                            want.is_none()
                                .then_some(soil_y + 1)
                        );
                        assert_eq!(
                            r.spill.column_cells_max,
                            if want.is_none() {
                                3
                            } else {
                                0
                            }
                        );
                    }
                }
            }
        }
    }
}

/// Max cells the sugar-cane air-carve surface
/// descent in [`sugar_cane_overlay_surface`] may
/// step below the terrain height looking for the
/// lowered soil: exactly 16 (one subchunk, far
/// past the pinned 1-cell lowered case). A perf/
/// sanity guard, NOT a vanilla/datapack value:
/// unbounded, the descent ran to `min_y` with one
/// overlay lookup per cell per column. A carve
/// deeper than this is a cave/ravine void, not a
/// lowered shore: the descent stops still in
/// overlay air at `height - 16`, the surface top
/// reads `"air"`, and [`sugar_cane_attempt_gate`]
/// fails closed (soil rejection, no stamp, no
/// density draw) instead of re-basing onto deep
/// soil beside deep water. Lowering by exactly
/// 16 onto soil still qualifies; a 17th carved
/// air cell does not (both pinned by test).
pub(crate) const SUGAR_CANE_AIR_CARVE_MAX_DESCENT: i32 = 16;

/// Re-based sugar-cane surface from
/// [`sugar_cane_overlay_surface`]: feed `soil_y`
/// and `top` straight into
/// [`sugar_cane_attempt_gate`] with the neighbour
/// names read at `soil_y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SugarCaneSurface {
    pub(crate) soil_y: i32,
    pub(crate) top: &'static str,
}

/// Overlay re-base for the sugar-cane attempt
/// gate: the soil surface as it now stands, not
/// fixed at the terrain height. A raised overlay
/// surface (highest non-air overlay cell at or
/// above the terrain top, `raised_overlay`) wins
/// whole, overlay-first over the terrain cell and
/// over any `overlay_at` duplicate of itself:
/// raised dirt / sand stamped earlier
/// over terrain clay qualifies at its raised y
/// (the gate then checks water beside the soil
/// at that raised y), and raised stone / clay /
/// water / plant / canopy -- or an unresolvable
/// raised cell (`None` name, read as `"air"`) --
/// is the surface instead and fails the soil
/// gate, heightmap-like; it never falls back to
/// the buried terrain soil -- including an
/// unresolvable raised cell exactly AT the
/// terrain top, which fails closed as `"air"`
/// even if `overlay_at` does not repeat it.
/// Overlay below the terrain top never re-bases
/// by itself: without a carve the terrain top
/// stands, and overlay air carved into the top
/// lowers the surface to the first non-air cell
/// below it (the raised overlay cell the carve
/// exposes, else the overlay cell there, else
/// the terrain cell the carve exposed), bounded by
/// [`SUGAR_CANE_AIR_CARVE_MAX_DESCENT`] and
/// `min_y`, fail-closed past the bound (see the
/// const doc). `overlay_at(y)` is `None` for no
/// overlay cell at `y`, `Some(None)` for an
/// occupied but unresolvable cell (fails closed
/// as `"air"` if it ends up the surface), and
/// `Some(Some(name))` for the resolved name;
/// only exact `"air"` is carved space.
/// `terrain_at(y)` is the terrain name at `y`
/// (the caller's surface profile at the terrain
/// height, its terrain name below it). A surface
/// landing below `min_y` (terrain top or raised
/// cell under the floor) reads `"air"` and fails
/// closed; only a raised cell at or above
/// `min_y` re-bases over below-floor terrain.
/// Total and overflow-free for all `i32` inputs
/// (saturating descent floor; pinned by test).
///
/// LIVE: `worldgen::decorate_sugar_cane` is the
/// production caller (its local raised/descent
/// duplicate is deleted); it feeds the real
/// overlay/terrain readers here. The four
/// neighbour names must then be read
/// overlay-first AT the returned `soil_y`
/// (unresolvable overlay neighbour fails
/// closed, never terrain fallback) -- water
/// beside the old terrain height does not
/// qualify raised soil, and terrain water
/// under a neighbour overlay cell does not
/// either (contract pinned by test below) --
/// before gating through
/// [`sugar_cane_attempt_gate`].
#[must_use]
pub(crate) fn sugar_cane_overlay_surface(
    terrain_height: i32,
    min_y: i32,
    raised_overlay: Option<(i32, Option<&'static str>)>,
    overlay_at: impl Fn(i32) -> Option<Option<&'static str>>,
    mut terrain_at: impl FnMut(i32) -> &'static str,
) -> SugarCaneSurface {
    if let Some((oy, short)) = raised_overlay {
        if oy >= terrain_height {
            return SugarCaneSurface {
                soil_y: oy,
                // Below the floor is not a surface:
                // fail closed, never qualify soil
                // under `min_y`.
                top: if oy < min_y {
                    "air"
                } else {
                    short.unwrap_or("air")
                },
            };
        }
    }
    // Bounded descent: stop at the floor even if
    // still overlay air there; `top` then reads
    // `"air"` and the gate fails closed.
    let descent_floor = terrain_height
        .saturating_sub(SUGAR_CANE_AIR_CARVE_MAX_DESCENT)
        .max(min_y);
    let mut y = terrain_height;
    while y > descent_floor
        && overlay_at(y) == Some(Some("air"))
    {
        y -= 1;
        // The carve exposed the raised overlay
        // cell: it is the surface, descent stops
        // there even if `overlay_at` does not
        // repeat it (or contradicts it).
        if raised_overlay
            .is_some_and(|(oy, _)| y == oy)
        {
            break;
        }
    }
    // `y < terrain_height` with `y == oy` means
    // the descent moved onto the raised cell
    // (buried overlay under an intact top keeps
    // `y == terrain_height` and never wins here).
    let top = match raised_overlay {
        Some((oy, short))
            if oy == y && y < terrain_height =>
        {
            short.unwrap_or("air")
        }
        _ => match overlay_at(y) {
            Some(Some(name)) => name,
            Some(None) => "air",
            None => terrain_at(y),
        },
    };
    // Terrain top itself below `min_y` (the
    // descent floor sits above it, so no descent
    // runs): fail closed instead of qualifying
    // soil under the world floor.
    let top = if y < min_y { "air" } else { top };
    SugarCaneSurface { soil_y: y, top }
}

#[cfg(all(test, feature = "g1-tests"))]
mod sugar_cane_overlay_surface_tests {
    use super::{
        sugar_cane_attempt_gate, sugar_cane_overlay_surface,
        SugarCaneAttemptRejection, SugarCaneSurface,
        SUGAR_CANE_AIR_CARVE_MAX_DESCENT,
    };

    const WET: [Option<&str>; 4] =
        [Some("water"), None, None, None];

    fn gate(surface: SugarCaneSurface) -> Option<i32> {
        sugar_cane_attempt_gate(
            (0, 0),
            (1, surface.soil_y, 1),
            surface.top,
            WET,
            true,
        )
        .origin_y
    }

    #[test]
    fn raised_dirt_and_sand_rebase_over_terrain() {
        // Raised overlay dirt/sand over terrain
        // clay is the soil, at its raised y; the
        // gate accepts with water beside that y.
        for (raised_y, soil) in [(64, "dirt"), (63, "sand")] {
            let surface = sugar_cane_overlay_surface(
                62,
                -64,
                Some((raised_y, Some(soil))),
                |_| None,
                |_| "clay",
            );
            assert_eq!(
                surface,
                SugarCaneSurface {
                    soil_y: raised_y,
                    top: soil
                }
            );
            assert_eq!(gate(surface), Some(raised_y + 1));
        }
    }

    #[test]
    fn soil_overlay_first_and_neighbour_water_at_raised_y(
    ) {
        // Raised overlay dirt at 64 over terrain
        // clay at 62 is the soil (overlay-first);
        // neighbour water must sit beside THAT
        // raised soil_y, read overlay-first: an
        // overlay neighbour cell wins over the
        // terrain name under it, an unresolvable
        // overlay neighbour fails closed instead
        // of falling back to terrain water, and
        // water only at the old terrain y (62) or
        // beside the cane origin (65) never
        // qualifies the raised soil.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            Some((64, Some("dirt"))),
            |_| None,
            |_| "clay",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 64,
                top: "dirt"
            }
        );
        fn neighbour(
            overlay: Option<Option<&'static str>>,
            terrain: &'static str,
        ) -> Option<&'static str> {
            match overlay {
                Some(short) => short,
                None => Some(terrain),
            }
        }
        for (overlay, terrain, want) in [
            // Overlay water over terrain stone at
            // the raised y qualifies.
            (Some(Some("water")), "stone", Some(65)),
            // Overlay stone over terrain water at
            // the raised y does not.
            (Some(Some("stone")), "water", None),
            // Unresolvable overlay neighbour over
            // terrain water fails closed.
            (Some(None), "water", None),
            // No overlay neighbour: terrain water
            // at the raised y qualifies.
            (None, "water", Some(65)),
        ] {
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, surface.soil_y, 1),
                surface.top,
                [
                    neighbour(overlay, terrain),
                    None,
                    None,
                    None,
                ],
                true,
            );
            assert_eq!(r.origin_y, want, "{overlay:?}");
            assert!(r.soil_ok, "{overlay:?}");
            assert_eq!(
                r.water_adjacent,
                want.is_some(),
                "{overlay:?}"
            );
            if want.is_none() {
                assert_eq!(
                    r.rejection,
                    Some(
                        SugarCaneAttemptRejection::
                            NoWaterAdjacent
                    ),
                    "{overlay:?}"
                );
            }
        }
        // Water level is the raised soil_y
        // exactly: 64 passes, the old terrain
        // level 62 and the origin level 65 fail
        // with the soil itself still accepted.
        for water_y in [62, 64, 65] {
            let neighbour_at = |y: i32| {
                if y == water_y {
                    Some("water")
                } else {
                    Some("stone")
                }
            };
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, surface.soil_y, 1),
                surface.top,
                [
                    neighbour_at(surface.soil_y),
                    None,
                    None,
                    None,
                ],
                true,
            );
            assert_eq!(
                r.origin_y,
                (water_y == 64).then_some(65),
                "water_y {water_y}"
            );
            assert!(r.soil_ok, "water_y {water_y}");
        }
        // Soil overlay-first at the exact terrain
        // top: overlay clay / unresolvable overlay
        // over terrain dirt is the surface and
        // fails the soil gate, never falling back
        // to the buried dirt, even when
        // `overlay_at` does not repeat the cell.
        for short in [Some("clay"), None] {
            let surface = sugar_cane_overlay_surface(
                62,
                -64,
                Some((62, short)),
                |_| None,
                |_| "dirt",
            );
            assert_eq!(
                surface,
                SugarCaneSurface {
                    soil_y: 62,
                    top: short.unwrap_or("air")
                },
                "{short:?}"
            );
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, surface.soil_y, 1),
                surface.top,
                WET,
                true,
            );
            assert_eq!(r.origin_y, None, "{short:?}");
            assert_eq!(
                r.rejection,
                Some(SugarCaneAttemptRejection::Soil),
                "{short:?}"
            );
        }
        // Carve-exposed raised soil wins
        // overlay-first over the terrain cell at
        // the exposed y, again without
        // `overlay_at` repeating it.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            Some((61, Some("dirt"))),
            |y| (y == 62).then_some(Some("air")),
            |_| "stone",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 61,
                top: "dirt"
            }
        );
        assert_eq!(gate(surface), Some(62));
    }

    #[test]
    fn raised_non_soil_and_unknown_fail_closed() {
        // Raised non-soil / unresolvable surface
        // wins whole: no fallback to the buried
        // terrain dirt, soil rejection.
        for short in [
            Some("stone"),
            Some("clay"),
            Some("water"),
            Some("oak_leaves"),
            None,
        ] {
            let surface = sugar_cane_overlay_surface(
                62,
                -64,
                Some((64, short)),
                |_| None,
                |_| "dirt",
            );
            assert_eq!(surface.soil_y, 64, "{short:?}");
            assert_eq!(
                surface.top,
                short.unwrap_or("air"),
                "{short:?}"
            );
            let r = sugar_cane_attempt_gate(
                (0, 0),
                (1, surface.soil_y, 1),
                surface.top,
                WET,
                true,
            );
            assert_eq!(r.origin_y, None, "{short:?}");
            assert_eq!(
                r.rejection,
                Some(SugarCaneAttemptRejection::Soil),
                "{short:?}"
            );
        }
        // Buried overlay below an intact terrain
        // top never re-bases.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            Some((61, Some("dirt"))),
            |_| None,
            |_| "clay",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 62,
                top: "clay"
            }
        );
        assert_eq!(gate(surface), None);
        // Overlay exactly at the terrain top is
        // the surface cell itself, read through
        // the descent path.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            Some((62, Some("dirt"))),
            |y| (y == 62).then_some(Some("dirt")),
            |_| "clay",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 62,
                top: "dirt"
            }
        );
        assert_eq!(gate(surface), Some(63));
    }

    #[test]
    fn descent_bound_16_exact_17_fails_closed() {
        assert_eq!(SUGAR_CANE_AIR_CARVE_MAX_DESCENT, 16);
        // Exactly 16 carved air cells (78..=63)
        // lower onto dirt at 62 = 78 - 16: passes.
        let surface = sugar_cane_overlay_surface(
            78,
            -64,
            None,
            |y| {
                (63..=78)
                    .contains(&y)
                    .then_some(Some("air"))
            },
            |y| if y == 62 { "dirt" } else { "stone" },
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 62,
                top: "dirt"
            }
        );
        assert_eq!(gate(surface), Some(63));
        // A 17th carved air cell: descent stops
        // at 62 still in air and fails closed,
        // never reaching the dirt at 61.
        let surface = sugar_cane_overlay_surface(
            78,
            -64,
            None,
            |y| {
                (62..=78)
                    .contains(&y)
                    .then_some(Some("air"))
            },
            |y| if y == 61 { "dirt" } else { "stone" },
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 62,
                top: "air"
            }
        );
        assert_eq!(gate(surface), None);
    }

    #[test]
    fn carved_and_plain_surfaces() {
        // Carve exposes overlay sand below the
        // terrain top: lowered soil qualifies.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            None,
            |y| match y {
                62 => Some(Some("air")),
                61 => Some(Some("sand")),
                _ => None,
            },
            |_| "clay",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 61,
                top: "sand"
            }
        );
        assert_eq!(gate(surface), Some(62));
        // Unresolvable exposed cell fails closed.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            None,
            |y| match y {
                62 => Some(Some("air")),
                61 => Some(None),
                _ => None,
            },
            |_| "dirt",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 61,
                top: "air"
            }
        );
        assert_eq!(gate(surface), None);
        // Only exact "air" is carved space.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            None,
            |y| (y == 62).then_some(Some("minecraft:air")),
            |_| "dirt",
        );
        assert_eq!(surface.top, "minecraft:air");
        assert_eq!(gate(surface), None);
        // No overlay: terrain top stands.
        let surface = sugar_cane_overlay_surface(
            62,
            -64,
            None,
            |_| None,
            |_| "dirt",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: 62,
                top: "dirt"
            }
        );
        assert_eq!(gate(surface), Some(63));
        // Descent also stops at min_y, fail-closed.
        let surface = sugar_cane_overlay_surface(
            -60,
            -64,
            None,
            |_| Some(Some("air")),
            |_| "dirt",
        );
        assert_eq!(
            surface,
            SugarCaneSurface {
                soil_y: -64,
                top: "air"
            }
        );
        assert_eq!(gate(surface), None);
    }

    #[test]
    fn below_min_y_and_descent_non_soil_fail_closed() {
        // Surface below `min_y` is not a surface:
        // terrain dirt under the floor, and a
        // raised dirt cell still under it, read
        // `"air"` and fail the soil gate instead
        // of stamping from below the world floor.
        for (terrain, raised, soil_y) in [
            (60, None, 60),
            (50, Some((60, Some("dirt"))), 60),
        ] {
            let surface = sugar_cane_overlay_surface(
                terrain, 61, raised, |_| None,
                |_| "dirt",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y, top: "air" }, "{raised:?}");
            assert_eq!(gate(surface), None,
                "{raised:?}");
        }
        // Guard is on the landed soil_y, not the
        // terrain: a raised cell at `min_y` over
        // below-floor terrain still re-bases.
        let surface = sugar_cane_overlay_surface(
            50, 62, Some((62, Some("dirt"))),
            |_| None, |_| "clay",
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: 62, top: "dirt" });
        assert_eq!(gate(surface), Some(63));
        // Descent stops at the first non-air top:
        // overlay stone / clay / water exposed by
        // a carve is the surface and fails closed,
        // never falling through to soil below it.
        for top in ["stone", "clay", "water"] {
            let surface = sugar_cane_overlay_surface(
                62, -64, None,
                |y| match y {
                    62 => Some(Some("air")),
                    61 => Some(Some(top)),
                    _ => None,
                },
                |_| "dirt",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y: 61, top }, "{top}");
            assert_eq!(gate(surface), None, "{top}");
        }
        // Same for a terrain non-soil top exposed
        // by the carve, dirt one cell deeper.
        let surface = sugar_cane_overlay_surface(
            62, -64, None,
            |y| (y == 62).then_some(Some("air")),
            |y| if y == 61 { "stone" } else { "dirt" },
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: 61, top: "stone" });
        assert_eq!(gate(surface), None);
    }

    #[test]
    fn rebase_raised_lowered_buried_unknown_descent16() {
        // Raised wins whole over a contradictory
        // `overlay_at` duplicate and the terrain:
        // soil stays soil, unknown stays fail-closed
        // `"air"` (never the duplicate/buried dirt).
        for (short, top, want) in [
            (Some("dirt"), "dirt", Some(65)),
            (None, "air", None),
        ] {
            let surface = sugar_cane_overlay_surface(
                62, -64, Some((64, short)),
                |y| (y == 64).then_some(Some("stone")),
                |_| "dirt",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y: 64, top }, "{short:?}");
            assert_eq!(gate(surface), want, "{short:?}");
        }
        // Lowered: a carve exposing the buried
        // raised cell wins over a contradictory
        // duplicate there too, soil and unknown.
        for (short, top, want) in [
            (Some("sand"), "sand", Some(62)),
            (None, "air", None),
        ] {
            let surface = sugar_cane_overlay_surface(
                62, -64, Some((61, short)),
                |y| match y {
                    62 => Some(Some("air")),
                    61 => Some(Some("dirt")),
                    _ => None,
                },
                |_| "dirt",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y: 61, top }, "{short:?}");
            assert_eq!(gate(surface), want, "{short:?}");
        }
        // Buried under an intact top never re-bases,
        // known or unknown; an unknown overlay cell
        // AT the top (via `overlay_at`, no raised
        // param) is the surface and fails closed
        // over terrain dirt.
        for short in [Some("dirt"), None] {
            let surface = sugar_cane_overlay_surface(
                62, -64, Some((61, short)),
                |_| None, |_| "clay",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y: 62, top: "clay" }, "{short:?}");
            assert_eq!(gate(surface), None, "{short:?}");
        }
        let surface = sugar_cane_overlay_surface(
            62, -64, None,
            |y| (y == 62).then_some(None),
            |_| "dirt",
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: 62, top: "air" });
        assert_eq!(gate(surface), None);
        // Descent exactly 16 onto the raised cell
        // at the floor qualifies even if
        // `overlay_at` still calls that cell air;
        // unknown there, or soil one cell deeper
        // (17th), stops at the floor in air.
        for (raised, top, want) in [
            (Some((62, Some("dirt"))), "dirt", Some(63)),
            (Some((62, None)), "air", None),
            (Some((61, Some("dirt"))), "air", None),
        ] {
            let surface = sugar_cane_overlay_surface(
                78, -64, raised,
                |y| (62..=78).contains(&y)
                    .then_some(Some("air")),
                |_| "dirt",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y: 62, top }, "{raised:?}");
            assert_eq!(gate(surface), want, "{raised:?}");
        }
        // Unknown exposed exactly at the 16 floor
        // likewise fails closed over terrain dirt.
        let surface = sugar_cane_overlay_surface(
            78, -64, None,
            |y| match y {
                63..=78 => Some(Some("air")),
                62 => Some(None),
                _ => None,
            },
            |_| "dirt",
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: 62, top: "air" });
        assert_eq!(gate(surface), None);
        // `min_y` is a second floor: landing on
        // soil exactly at `min_y` after 16 qualifies,
        // a shallower `min_y` truncates the descent
        // before soil below it.
        let surface = sugar_cane_overlay_surface(
            -48, -64, None,
            |y| (-63..=-48).contains(&y)
                .then_some(Some("air")),
            |y| if y == -64 { "dirt" } else { "stone" },
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: -64, top: "dirt" });
        assert_eq!(gate(surface), Some(-63));
        let surface = sugar_cane_overlay_surface(
            62, 61, None,
            |y| (61..=62).contains(&y)
                .then_some(Some("air")),
            |_| "dirt",
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: 61, top: "air" });
        assert_eq!(gate(surface), None);
        // i32 extremes (doc: total/overflow-free):
        // no descent underflow at MIN, raised at
        // MAX wins unknown/soil without gating
        // (origin+1 would overflow), 16-carve near
        // MAX lands exactly.
        let surface = sugar_cane_overlay_surface(
            i32::MIN, i32::MIN, None,
            |_| None, |_| "dirt",
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: i32::MIN, top: "dirt" });
        let surface = sugar_cane_overlay_surface(
            i32::MIN + 8, i32::MIN, None,
            |_| Some(Some("air")), |_| "dirt",
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: i32::MIN, top: "air" });
        for (short, top) in
            [(Some("dirt"), "dirt"), (None, "air")]
        {
            let surface = sugar_cane_overlay_surface(
                i32::MAX - 1, -64,
                Some((i32::MAX, short)),
                |_| None, |_| "clay",
            );
            assert_eq!(surface, SugarCaneSurface {
                soil_y: i32::MAX, top }, "{short:?}");
        }
        let surface = sugar_cane_overlay_surface(
            i32::MAX, -64, None,
            |y| (y > i32::MAX - 16)
                .then_some(Some("air")),
            |y| if y == i32::MAX - 16 {
                "dirt"
            } else {
                "stone"
            },
        );
        assert_eq!(surface, SugarCaneSurface {
            soil_y: i32::MAX - 16, top: "dirt" });
    }
}

/// Twisting-vine base support, the material directly
/// below the column origin (`origin - 1`): the
/// `features::audit_names` twisting-vines survive set
/// (below is `twisting_vines` itself for a stacked
/// strand, or warped nylium / warped wart block /
/// netherrack / soul soil / soul sand). Everything
/// else fails closed -- `None` (the closure contract's
/// air / missing snapshot key), explicit air forms,
/// fluids, fire, crimson nylium (wrong forest), any
/// plant/root/fungus, and malformed spellings (only
/// the exact short name or one exact `minecraft:`
/// prefix is read, like the survive predicates above)
/// -- so a column whose floor cell was never
/// snapshotted, or whose origin floated above a
/// cavity, stamps nothing instead of a floating
/// strand the audit then flags `UnsupportedPlant`.
/// Private on purpose: this predicate reads only the
/// material, so the sole reachable entry is the
/// direction gate [`column_support_survives`], which
/// admits twisting support in `Up` only and fails
/// closed for Down / horizontal / unknown support.
///
/// Production caller: the dimensions warped-forest
/// arm reaches this predicate through
/// [`column_support_survives`]
/// (`ColumnSupportKind::TwistingVines`, `Up`, origin
/// `(x, floor + 1, z)`) and passes the REAL terrain +
/// overlay name at `(x, floor, z)` -- not a stone
/// placeholder for an occupied overlay cell, or a
/// strand stacked on an earlier twisting cell reads
/// as unsupported -- BEFORE stamping, stamping
/// nothing on `false`. It gates before the preset
/// call (a rejected attempt then draws no goal
/// roll, a labelled RNG/density shift vs the former
/// ungated stamp); it does not stamp first and
/// prune after.
#[must_use]
fn twisting_vines_support_survives(
    below: Option<&str>,
) -> bool {
    matches!(
        below.map(strip_minecraft_prefix),
        Some(
            "twisting_vines" | "warped_nylium"
                | "warped_wart_block" | "netherrack"
                | "soul_soil" | "soul_sand"
        )
    )
}

/// Weeping-vine ceiling support, the material
/// directly above the strand origin (`origin + 1`,
/// the dimensions caller's `ceiling` / `hat_y` cell):
/// the hanging counterpart of
/// [`twisting_vines_support_survives`]. A weeping
/// strand survives under its own body/head forms
/// (`weeping_vines_plant` / `weeping_vines`, the
/// stacked-strand case -- the `features::survives`
/// weeping arm accepts head or body above) or under
/// a solid nether ceiling material the dimensions
/// gate can actually present: netherrack / bedrock
/// cavern roof, either nylium, either wart block
/// (the huge-fungus hat), crimson / warped stem and
/// shroomlight (hat trunk / lights), glowstone
/// (ceiling cluster), basalt / smooth basalt /
/// blackstone, magma (`magma_block` Java name,
/// `magma` the Bedrock terrain name), gravel, soul
/// sand / soul soil. Everything else fails closed --
/// `None` (air / missing snapshot key / unknown
/// overlay runtime id), explicit air forms, fluids,
/// fire, twisting / cave vines, roots / fungus /
/// sprouts / mushrooms, leaves and stone (sturdy in
/// the tick rule, but no nether generation ceiling
/// presents them, so this generation gate stays
/// narrower than `can_survive`), any unknown name,
/// and malformed spellings (exact short name or one
/// exact `minecraft:` prefix only, as above) -- so
/// a strand whose ceiling cell was never
/// snapshotted, or was eaten by earlier decor,
/// stamps nothing instead of a floating strand the
/// audit then flags `UnsupportedPlant`.
///
/// Production caller: the dimensions crimson-forest
/// arm (`stamp_nether_vine_pillar_attempts`, origin
/// `(x, ceiling - 1, z)`) passes the REAL terrain +
/// overlay name at `(x, ceiling, z)` -- an occupied
/// overlay cell reads as its actual block (earlier
/// weeping cell or fungus hat passes, a fire/root
/// cell does not; unknown runtime id is `None`),
/// never a stone placeholder -- through
/// [`column_support_survives`]
/// (`ColumnSupportKind::WeepingVines`, `Down`)
/// BEFORE the goal roll / the `weeping_vine_strand`
/// stamp, and stamps nothing on `false` (a rejected
/// attempt then draws no goal rolls, a labelled
/// RNG/density shift vs the former ungated stamp);
/// it does not stamp first and prune after.
///
/// Module-private on purpose: this predicate reads
/// only the material, so a crate-visible copy would
/// let a caller bypass the direction gate and stamp
/// a horizontal or inverted (Up) weeping column off
/// a valid ceiling material. The sole crate entry is
/// [`column_support_survives`], which admits weeping
/// support in `Down` only and fails closed for every
/// horizontal direction, for inverted `Up`, and for
/// unknown / missing (`None`) material, whatever the
/// support cell holds.
#[must_use]
fn weeping_vines_support_survives(
    above: Option<&str>,
) -> bool {
    matches!(
        above.map(strip_minecraft_prefix),
        Some(
            "weeping_vines" | "weeping_vines_plant"
                | "netherrack" | "bedrock"
                | "crimson_nylium" | "warped_nylium"
                | "nether_wart_block"
                | "warped_wart_block" | "crimson_stem"
                | "warped_stem" | "shroomlight"
                | "glowstone" | "basalt"
                | "smooth_basalt" | "blackstone"
                | "magma_block" | "magma" | "gravel"
                | "soul_sand" | "soul_soil"
        )
    )
}

/// Basalt-pillar base support, the material directly
/// below the column origin (`origin - 1`). Basalt is
/// a solid block with no survive rule of its own, so
/// this is a generation gate, not a tick rule: the
/// pillar (soul-sand-valley floor column, height
/// 3..=9 through `stamp_nether_column`) may only
/// rise from a solid nether floor material -- soul
/// sand / soul soil (its home floor), netherrack,
/// basalt / smooth basalt / blackstone (stacked or
/// delta-spill floor), magma (`magma_block` Java
/// name, `magma` the Bedrock terrain name the
/// dimensions closure returns), gravel, bedrock,
/// either nylium, either wart block. Everything
/// else fails closed -- `None` (air / missing
/// snapshot key), explicit air forms, lava / water
/// (a pillar must not rise floating out of a lake
/// surface the caller mistook for floor), fire,
/// plants / vines / roots / fungus, and malformed
/// spellings (exact short name or one exact
/// `minecraft:` prefix only, as above).
///
/// Production caller: the dimensions soul-sand-
/// valley basalt arm reaches this predicate through
/// [`column_support_survives`]
/// (`ColumnSupportKind::BasaltPillar`, `Up`, origin
/// `(x, floor + 1, z)`) and passes the REAL terrain
/// + overlay name at `(x, floor, z)` BEFORE the
/// column call, stamping nothing on `false`; an
/// occupied overlay cell there reads as its actual
/// name (earlier basalt passes, a vine/fire cell
/// does not), never a stone placeholder. A rejected
/// attempt draws no height roll (labelled
/// RNG/density shift vs the former ungated stamp).
/// This gates the pillar only; basalt-delta columns
/// (`live48::projected` stepped cluster) keep their
/// own support contract there.
///
/// Module-private on purpose: this predicate reads
/// only the material, so a crate-visible copy would
/// let a caller bypass the direction gate and stamp
/// a horizontal or inverted (Down) basalt column off
/// a valid floor material. The sole crate entry is
/// [`column_support_survives`], which admits basalt
/// support in `Up` only and fails closed for every
/// horizontal direction and for inverted `Down`,
/// whatever the material.
#[must_use]
fn basalt_pillar_support_survives(
    below: Option<&str>,
) -> bool {
    matches!(
        below.map(strip_minecraft_prefix),
        Some(
            "soul_sand" | "soul_soil" | "netherrack"
                | "basalt" | "smooth_basalt" | "blackstone"
                | "magma_block" | "magma" | "gravel"
                | "bedrock" | "crimson_nylium"
                | "warped_nylium" | "nether_wart_block"
                | "warped_wart_block"
        )
    )
}

/// Which vertical preset a support cell belongs to;
/// selects the material set in
/// [`column_support_survives`]. Twisting and basalt
/// share `Up` but not a support set (a twisting
/// strand holds twisting, not a basalt pillar;
/// basalt holds a basalt pillar, not twisting),
/// so direction alone
/// cannot dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnSupportKind {
    TwistingVines,
    WeepingVines,
    BasaltPillar,
}

/// Direction-gated support: the material predicates
/// above read only the support cell, so on their own
/// a horizontal (north/south/west/east) or inverted
/// column could reuse a vertical preset's floor /
/// ceiling set and stamp sideways or upside-down off
/// a cell that is not its support. This gate admits
/// exactly the preset's own direction -- twisting
/// `Up` (floor below origin), weeping `Down`
/// (ceiling above origin), basalt `Up` (floor below
/// origin) -- and fails closed for every horizontal
/// direction and for the inverted vertical, even
/// when the material itself is in the preset's set.
/// Unknown material also fails closed in the correct
/// direction: `None`, an unknown short or
/// `minecraft:`-prefixed name, and malformed
/// spellings all read through the material
/// predicates' exact-name match, never as sturdy.
///
/// Production caller: `dimensions`
/// `stamp_nether_vine_pillar_attempts` passes each
/// arm's ACTUAL column direction (weeping `Down`,
/// twisting/basalt `Up`; the basalt arm shares one
/// direction binding with its stamp call) and the
/// REAL support-cell name (floor for
/// twisting/basalt, ceiling for weeping, per the
/// predicates above) through this gate BEFORE
/// stamping / rolling, and stamps nothing on
/// `false`.
#[must_use]
pub(crate) fn column_support_survives(
    kind: ColumnSupportKind,
    direction: ColumnDirection,
    support: Option<&str>,
) -> bool {
    match (kind, direction) {
        (
            ColumnSupportKind::TwistingVines,
            ColumnDirection::Up,
        ) => twisting_vines_support_survives(support),
        (
            ColumnSupportKind::WeepingVines,
            ColumnDirection::Down,
        ) => weeping_vines_support_survives(support),
        (
            ColumnSupportKind::BasaltPillar,
            ColumnDirection::Up,
        ) => basalt_pillar_support_survives(support),
        // Horizontal and inverted-vertical columns
        // have no support contract here: fail closed
        // regardless of material.
        _ => false,
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod column_support_material_tests {
    use super::{
        basalt_pillar_support_survives,
        column_support_survives,
        twisting_vines_support_survives,
        weeping_vines_support_survives, ColumnDirection,
        ColumnSupportKind,
    };

    #[test]
    fn twisting_support_is_the_audit_survive_set() {
        // Every audit-accepted support, short and
        // single-prefixed, passes.
        for below in [
            "twisting_vines",
            "warped_nylium",
            "warped_wart_block",
            "netherrack",
            "soul_soil",
            "soul_sand",
        ] {
            assert!(
                twisting_vines_support_survives(Some(below)),
                "{below}"
            );
            let prefixed = format!("minecraft:{below}");
            assert!(
                twisting_vines_support_survives(
                    Some(&prefixed)
                ),
                "{prefixed}"
            );
        }
        // Floating / wrong-material bases fail closed:
        // missing snapshot (None = air), explicit air
        // forms, fluids, fire, the crimson counterpart
        // set, ground cover, and solid-but-not-survive
        // blocks (stone/basalt hold up a torch, not a
        // twisting strand under the audit rule).
        assert!(!twisting_vines_support_survives(None));
        for below in [
            "air",
            "cave_air",
            "void_air",
            "lava",
            "flowing_lava",
            "water",
            "fire",
            "soul_fire",
            "crimson_nylium",
            "nether_wart_block",
            "weeping_vines",
            "twisting_vines_plant",
            "warped_roots",
            "warped_fungus",
            "nether_sprouts",
            "stone",
            "basalt",
            "blackstone",
            "magma_block",
            "gravel",
            "bedrock",
        ] {
            assert!(
                !twisting_vines_support_survives(Some(below)),
                "{below} must not support twisting vines"
            );
        }
    }

    #[test]
    fn twisting_support_unknown_and_non_up_fail_closed() {
        // Twisting-only pin: every audit support
        // material (short and prefixed) survives
        // through the gate in Up and in NO other
        // direction -- Down (inverted) and all four
        // horizontals fail closed even on a valid
        // floor -- while unknown / missing support
        // fails closed in Up too, so neither an
        // unknown direction pairing nor an unknown
        // material can stamp a floating strand. The
        // material predicate itself is private, so
        // this gate is the only reachable entry.
        for below in [
            "twisting_vines",
            "warped_nylium",
            "warped_wart_block",
            "netherrack",
            "soul_soil",
            "soul_sand",
        ] {
            for support in
                [below.to_string(), format!("minecraft:{below}")]
            {
                assert!(
                    column_support_survives(
                        ColumnSupportKind::TwistingVines,
                        ColumnDirection::Up,
                        Some(&support)
                    ),
                    "twisting Up {support}"
                );
                for direction in [
                    ColumnDirection::Down,
                    ColumnDirection::North,
                    ColumnDirection::South,
                    ColumnDirection::West,
                    ColumnDirection::East,
                ] {
                    assert!(
                        !column_support_survives(
                            ColumnSupportKind::TwistingVines,
                            direction,
                            Some(&support)
                        ),
                        "twisting {direction:?} {support} \
                         must fail closed"
                    );
                }
            }
        }
        for support in [
            None,
            Some("unknown_block"),
            Some("minecraft:unknown_block"),
            Some("totally_made_up_support"),
            Some(""),
            Some("minecraft:"),
            Some("custom:warped_nylium"),
            Some("minecraft:minecraft:warped_nylium"),
        ] {
            for direction in [
                ColumnDirection::Up,
                ColumnDirection::Down,
                ColumnDirection::North,
                ColumnDirection::South,
                ColumnDirection::West,
                ColumnDirection::East,
            ] {
                assert!(
                    !column_support_survives(
                        ColumnSupportKind::TwistingVines,
                        direction,
                        support
                    ),
                    "twisting {direction:?} {support:?} \
                     must fail closed"
                );
            }
        }
    }

    #[test]
    fn twisting_support_direction_single_up_arm_source_pin() {
        // Direction single-owner pin: the behavioural
        // pin above proves twisting support passes in
        // Up and fails in Down / horizontals today,
        // but a second gate arm pairing twisting with
        // another direction, a widened material
        // predicate a caller could reach without the
        // gate, or a flipped Up step (support read
        // above the origin instead of below it) would
        // each silently move the support direction
        // while material sets stay identical. Pin
        // the spelling: exactly one twisting arm in
        // the gate, paired with Up only; predicate
        // stays module-private; Up steps +y so the
        // support cell is origin - step (floor).
        // Needles concat!-split so this test's own
        // source cannot satisfy a count.
        let own = include_str!("block_column.rs");
        let n = |s: &str, needle: &str| {
            s.matches(needle).count()
        };
        let gate_start = own
            .find(concat!(
                "pub(crate) fn column_support_",
                "survives("
            ))
            .unwrap();
        let gate_end = own[gate_start..]
            .find(concat!(
                "mod column_support_material_",
                "tests"
            ))
            .unwrap()
            + gate_start;
        let gate = &own[gate_start..gate_end];
        let flat: String = gate
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert_eq!(
            n(&flat, concat!(
                "(ColumnSupportKind::TwistingVines,",
                "ColumnDirection::Up,)=>",
                "twisting_vines_support_survives(support),"
            )),
            1,
            "exactly one twisting/Up gate arm"
        );
        for dir in ["Down", "North", "South", "West", "East"] {
            assert_eq!(
                n(&flat, &format!(
                    "(ColumnSupportKind::TwistingVines,\
                     ColumnDirection::{dir},)"
                )),
                0,
                "twisting paired with {dir}"
            );
        }
        assert_eq!(
            n(gate, concat!(
                "ColumnSupportKind::", "TwistingVines"
            )),
            1,
            "twisting named once in gate"
        );
        // Material predicate never widened past the
        // module: one private definition, no pub.
        assert_eq!(
            n(own, concat!(
                "\nfn twisting_vines_support_",
                "survives("
            )),
            1
        );
        for vis in ["pub(crate) ", "pub "] {
            assert_eq!(
                n(own, &format!(
                    "{vis}fn twisting_vines_support_\
                     survives("
                )),
                0,
                "twisting predicate widened: {vis}"
            );
        }
        // Support sits below the origin: Up is +y,
        // its exact opposite Down, so origin - step
        // is the floor cell the predicate reads.
        assert_eq!(ColumnDirection::Up.step(), [0, 1, 0]);
        assert_eq!(ColumnDirection::Down.step(), [0, -1, 0]);
        let origin = [7, 64, -3];
        let step = ColumnDirection::Up.step();
        assert_eq!(
            [
                origin[0] - step[0],
                origin[1] - step[1],
                origin[2] - step[2],
            ],
            [7, 63, -3]
        );
        // Exhaustive totals over the audit set, both
        // spellings: 12 admits, all in Up; the other
        // five directions admit exactly none.
        let mut admits = [0usize; 6];
        for (i, direction) in [
            ColumnDirection::Up,
            ColumnDirection::Down,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ]
        .into_iter()
        .enumerate()
        {
            for below in [
                "twisting_vines",
                "warped_nylium",
                "warped_wart_block",
                "netherrack",
                "soul_soil",
                "soul_sand",
            ] {
                for support in [
                    below.to_string(),
                    format!("minecraft:{below}"),
                ] {
                    if column_support_survives(
                        ColumnSupportKind::TwistingVines,
                        direction,
                        Some(&support),
                    ) {
                        admits[i] += 1;
                    }
                }
            }
        }
        assert_eq!(admits, [12, 0, 0, 0, 0, 0]);
    }
    #[test]
    fn weeping_support_is_ceiling_or_self_only() {
        // Every accepted ceiling material, short and
        // single-prefixed, passes: own body/head, the
        // terrain roof set, fungus-hat materials, and
        // the solid nether ceiling set.
        for above in [
            "weeping_vines",
            "weeping_vines_plant",
            "netherrack",
            "bedrock",
            "crimson_nylium",
            "warped_nylium",
            "nether_wart_block",
            "warped_wart_block",
            "crimson_stem",
            "warped_stem",
            "shroomlight",
            "glowstone",
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
            "soul_sand",
            "soul_soil",
        ] {
            assert!(
                weeping_vines_support_survives(Some(above)),
                "{above}"
            );
            let prefixed = format!("minecraft:{above}");
            assert!(
                weeping_vines_support_survives(
                    Some(&prefixed)
                ),
                "{prefixed}"
            );
        }
        // Floating / wrong-material ceilings fail
        // closed: missing snapshot (None = air /
        // unknown overlay id), explicit air forms,
        // fluids, fire, the upward / cave vine forms,
        // ground cover, and sturdy-but-not-presented
        // blocks (stone / leaves survive in the tick
        // rule; this generation gate does not admit
        // them). Unknown names never read as sturdy.
        assert!(!weeping_vines_support_survives(None));
        for above in [
            "air",
            "cave_air",
            "void_air",
            "lava",
            "flowing_lava",
            "water",
            "flowing_water",
            "fire",
            "soul_fire",
            "twisting_vines",
            "twisting_vines_plant",
            "cave_vines",
            "cave_vines_plant",
            "cave_vines_head_with_berries",
            "cave_vines_body_with_berries",
            "vine",
            "hanging_roots",
            "crimson_roots",
            "warped_roots",
            "crimson_fungus",
            "warped_fungus",
            "nether_sprouts",
            "nether_wart",
            "brown_mushroom",
            "red_mushroom",
            "stone",
            "cobblestone",
            "oak_leaves",
            "mangrove_leaves",
            "dirt",
            "sand",
            "unknown_block",
            "totally_made_up_ceiling",
        ] {
            assert!(
                !weeping_vines_support_survives(Some(above)),
                "{above} must not support weeping vines"
            );
            let prefixed = format!("minecraft:{above}");
            assert!(
                !weeping_vines_support_survives(
                    Some(&prefixed)
                ),
                "{prefixed} must not support weeping vines"
            );
        }
    }

    #[test]
    fn basalt_support_is_solid_nether_floor_only() {
        for below in [
            "soul_sand",
            "soul_soil",
            "netherrack",
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
            "bedrock",
            "crimson_nylium",
            "warped_nylium",
            "nether_wart_block",
            "warped_wart_block",
        ] {
            assert!(
                basalt_pillar_support_survives(Some(below)),
                "{below}"
            );
            let prefixed = format!("minecraft:{below}");
            assert!(
                basalt_pillar_support_survives(Some(&prefixed)),
                "{prefixed}"
            );
        }
        // No floor, a fluid surface, or a non-solid
        // decoration cell under the origin is a
        // floating pillar: fail closed. A twisting
        // strand is not basalt support either (the
        // two predicates are not interchangeable).
        assert!(!basalt_pillar_support_survives(None));
        for below in [
            "air",
            "cave_air",
            "void_air",
            "lava",
            "flowing_lava",
            "water",
            "flowing_water",
            "fire",
            "soul_fire",
            "twisting_vines",
            "weeping_vines",
            "crimson_roots",
            "warped_roots",
            "crimson_fungus",
            "warped_fungus",
            "nether_sprouts",
            "brown_mushroom",
            "red_mushroom",
        ] {
            assert!(
                !basalt_pillar_support_survives(Some(below)),
                "{below} must not support a basalt pillar"
            );
        }
    }

    #[test]
    fn basalt_support_gate_is_up_only_for_every_floor_material(
    ) {
        // Exhaustive basalt pin: EVERY floor material
        // in the set above (short and prefixed), run
        // through the direction gate in all six
        // directions, survives in Up only -- North /
        // South / West / East (horizontal) and Down
        // (inverted) fail closed even though the
        // material itself is valid support. Missing /
        // unknown support fails closed in Up too, so
        // the gate is neither always-true sideways
        // nor always-false upright.
        for below in [
            "soul_sand",
            "soul_soil",
            "netherrack",
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
            "bedrock",
            "crimson_nylium",
            "warped_nylium",
            "nether_wart_block",
            "warped_wart_block",
        ] {
            let prefixed = format!("minecraft:{below}");
            for support in [below, prefixed.as_str()] {
                for direction in [
                    ColumnDirection::Down,
                    ColumnDirection::Up,
                    ColumnDirection::North,
                    ColumnDirection::South,
                    ColumnDirection::West,
                    ColumnDirection::East,
                ] {
                    assert_eq!(
                        column_support_survives(
                            ColumnSupportKind::BasaltPillar,
                            direction,
                            Some(support),
                        ),
                        direction == ColumnDirection::Up,
                        "basalt {direction:?} {support}"
                    );
                }
            }
        }
        for direction in [
            ColumnDirection::Down,
            ColumnDirection::Up,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ] {
            for support in
                [None, Some("unknown_block"), Some("")]
            {
                assert!(
                    !column_support_survives(
                        ColumnSupportKind::BasaltPillar,
                        direction,
                        support,
                    ),
                    "basalt {direction:?} {support:?} \
                     must fail closed"
                );
            }
        }
    }

    #[test]
    fn support_names_match_exactly() {
        // Same exact-name rule as the survive
        // predicates above: a repeated/foreign
        // namespace, case or whitespace drift, or a
        // suffixed name must not normalize into
        // support for either column.
        for below in [
            "minecraft:minecraft:warped_nylium",
            "minecraft:minecraft:soul_sand",
            "custom:warped_nylium",
            "Minecraft:soul_sand",
            "WARPED_NYLIUM",
            " warped_nylium",
            "soul_sand ",
            "minecraft:",
            "warped_nyliums",
            "soul_sands",
            "basalts",
            "weeping_viness",
            "weeping_vines_plants",
            "minecraft:minecraft:weeping_vines",
            "custom:weeping_vines_plant",
            "WEEPING_VINES",
            " weeping_vines",
            "",
        ] {
            assert!(
                !twisting_vines_support_survives(Some(below)),
                "{below:?} twisting"
            );
            assert!(
                !basalt_pillar_support_survives(Some(below)),
                "{below:?} basalt"
            );
            assert!(
                !weeping_vines_support_survives(Some(below)),
                "{below:?} weeping"
            );
        }
    }

    #[test]
    fn support_gate_fails_closed_unknown_and_horizontal() {
        // (kind, own direction, inverted direction, a
        // material in its set). Positive control first:
        // own direction + valid material (short and
        // prefixed) passes, so the gate is not simply
        // always-false.
        for (kind, own, inverted, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                ColumnDirection::Down,
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                ColumnDirection::Up,
                "netherrack",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                ColumnDirection::Down,
                "soul_sand",
            ),
        ] {
            assert!(
                column_support_survives(
                    kind,
                    own,
                    Some(valid)
                ),
                "{kind:?} {own:?} {valid}"
            );
            let prefixed = format!("minecraft:{valid}");
            assert!(
                column_support_survives(
                    kind,
                    own,
                    Some(&prefixed)
                ),
                "{kind:?} {own:?} {prefixed}"
            );
            // Unknown support fails closed even in the
            // preset's own direction: missing snapshot,
            // unknown short/prefixed names, empty and
            // malformed spellings never read as sturdy
            // for any of the three presets.
            assert!(
                !column_support_survives(kind, own, None),
                "{kind:?} {own:?} None"
            );
            for unknown in [
                "unknown_block",
                "minecraft:unknown_block",
                "totally_made_up_support",
                "minecraft:totally_made_up_support",
                "",
                "minecraft:",
                "custom:warped_nylium",
                "minecraft:minecraft:netherrack",
            ] {
                assert!(
                    !column_support_survives(
                        kind,
                        own,
                        Some(unknown)
                    ),
                    "{kind:?} {own:?} {unknown:?} \
                     must fail closed"
                );
            }
            // Horizontal directions fail closed even
            // with a material in the preset's set (and
            // with unknown / missing support): these
            // presets are vertical only, a sideways
            // column has no floor/ceiling contract.
            for horizontal in [
                ColumnDirection::North,
                ColumnDirection::South,
                ColumnDirection::West,
                ColumnDirection::East,
            ] {
                for support in
                    [Some(valid), Some("unknown_block"), None]
                {
                    assert!(
                        !column_support_survives(
                            kind, horizontal, support
                        ),
                        "{kind:?} {horizontal:?} \
                         {support:?} must fail closed"
                    );
                }
            }
            // Inverted vertical likewise: twisting /
            // basalt hanging Down or weeping rising Up
            // does not inherit the support set.
            assert!(
                !column_support_survives(
                    kind,
                    inverted,
                    Some(valid)
                ),
                "{kind:?} {inverted:?} {valid} \
                 must fail closed"
            );
        }
    }
    #[test]
    fn support_direction_matrix_is_exact_per_kind() {
        // Exhaustive kind x direction pin: a material
        // in the preset's own set (short or prefixed)
        // survives in exactly one of the six
        // directions -- its own -- never sideways or
        // inverted. The step pin ties that direction
        // to the support geometry: Up columns grow
        // away from the floor below the origin, the
        // Down column hangs away from the ceiling
        // above it, so swapping a gate arm's
        // direction (or its step) cannot pass.
        for (kind, own, step, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                [0, 1, 0],
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                [0, -1, 0],
                "netherrack",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                [0, 1, 0],
                "soul_sand",
            ),
        ] {
            assert_eq!(own.step(), step, "{kind:?}");
            let prefixed = format!("minecraft:{valid}");
            for direction in [
                ColumnDirection::Down,
                ColumnDirection::Up,
                ColumnDirection::North,
                ColumnDirection::South,
                ColumnDirection::West,
                ColumnDirection::East,
            ] {
                assert_eq!(
                    column_support_survives(
                        kind,
                        direction,
                        Some(valid)
                    ),
                    direction == own,
                    "{kind:?} {direction:?} {valid}"
                );
                assert_eq!(
                    column_support_survives(
                        kind,
                        direction,
                        Some(&prefixed)
                    ),
                    direction == own,
                    "{kind:?} {direction:?} {prefixed}"
                );
            }
        }
        // Same direction, different kind: twisting
        // and basalt both grow Up, so direction alone
        // must not dispatch the material set. Shared
        // floor materials pass both (positive
        // control); kind-only materials pass only
        // their own kind, and the weeping body/head
        // forms support neither Up column.
        for shared in [
            "warped_nylium",
            "warped_wart_block",
            "netherrack",
            "soul_soil",
            "soul_sand",
        ] {
            assert!(
                column_support_survives(
                    ColumnSupportKind::TwistingVines,
                    ColumnDirection::Up,
                    Some(shared)
                ),
                "twisting {shared}"
            );
            assert!(
                column_support_survives(
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                    Some(shared)
                ),
                "basalt {shared}"
            );
        }
        assert!(column_support_survives(
            ColumnSupportKind::TwistingVines,
            ColumnDirection::Up,
            Some("twisting_vines")
        ));
        assert!(!column_support_survives(
            ColumnSupportKind::BasaltPillar,
            ColumnDirection::Up,
            Some("twisting_vines")
        ));
        assert!(!column_support_survives(
            ColumnSupportKind::WeepingVines,
            ColumnDirection::Down,
            Some("twisting_vines")
        ));
        for basalt_only in [
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
            "bedrock",
            "crimson_nylium",
            "nether_wart_block",
        ] {
            assert!(
                column_support_survives(
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                    Some(basalt_only)
                ),
                "basalt {basalt_only}"
            );
            assert!(
                !column_support_survives(
                    ColumnSupportKind::TwistingVines,
                    ColumnDirection::Up,
                    Some(basalt_only)
                ),
                "twisting {basalt_only}"
            );
        }
        for weeping_only in
            ["weeping_vines", "weeping_vines_plant"]
        {
            assert!(
                column_support_survives(
                    ColumnSupportKind::WeepingVines,
                    ColumnDirection::Down,
                    Some(weeping_only)
                ),
                "weeping {weeping_only}"
            );
            for kind in [
                ColumnSupportKind::TwistingVines,
                ColumnSupportKind::BasaltPillar,
            ] {
                assert!(
                    !column_support_survives(
                        kind,
                        ColumnDirection::Up,
                        Some(weeping_only)
                    ),
                    "{kind:?} {weeping_only}"
                );
            }
        }
    }
    #[test]
    fn support_gate_hat_materials_are_weeping_only() {
        // The direction matrix above pins the weeping
        // body/head forms as kind-only, but not the
        // huge-fungus hat materials: crimson / warped
        // stem, shroomlight and glowstone hold a
        // hanging strand and nothing else. Through
        // the gate (not just the material predicate)
        // they must pass only WeepingVines/Down,
        // short or prefixed -- a gate arm swapped to
        // the basalt or twisting set, or either Up
        // arm widened to the ceiling set, fails here.
        for hat in [
            "crimson_stem",
            "warped_stem",
            "shroomlight",
            "glowstone",
        ] {
            for support in
                [hat.to_string(), format!("minecraft:{hat}")]
            {
                assert!(
                    column_support_survives(
                        ColumnSupportKind::WeepingVines,
                        ColumnDirection::Down,
                        Some(&support)
                    ),
                    "weeping {support}"
                );
                for kind in [
                    ColumnSupportKind::TwistingVines,
                    ColumnSupportKind::BasaltPillar,
                ] {
                    assert!(
                        !column_support_survives(
                            kind,
                            ColumnDirection::Up,
                            Some(&support)
                        ),
                        "{kind:?} {support} must fail"
                    );
                }
            }
        }
        // Subset relation, pinned so it cannot drift
        // silently: every basalt-pillar floor material
        // is also a weeping ceiling material (the
        // ceiling set is the wider nether-solid set),
        // while the kinds stay direction-distinct --
        // the same material under BasaltPillar/Down
        // still fails, so subset does not mean the
        // two gates are interchangeable.
        for floor in [
            "soul_sand",
            "soul_soil",
            "netherrack",
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
            "bedrock",
            "crimson_nylium",
            "warped_nylium",
            "nether_wart_block",
            "warped_wart_block",
        ] {
            assert!(
                column_support_survives(
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                    Some(floor)
                ),
                "basalt {floor}"
            );
            assert!(
                column_support_survives(
                    ColumnSupportKind::WeepingVines,
                    ColumnDirection::Down,
                    Some(floor)
                ),
                "weeping ceiling {floor}"
            );
            assert!(
                !column_support_survives(
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Down,
                    Some(floor)
                ),
                "basalt inverted {floor} must fail"
            );
        }
    }
    #[test]
    fn support_matrix_is_exact_for_every_material_and_kind() {
        // Full 49-row material x kind truth table
        // through the gate, in all six directions,
        // short and `minecraft:`-prefixed: a row's
        // expected value holds ONLY in the kind's own
        // direction (twisting Up, weeping Down,
        // basalt Up) and every inverted/horizontal
        // direction must fail for every row, so a
        // kind-specific wrong-direction widening
        // (e.g. basalt Down on basalt, twisting
        // North on twisting_vines) cannot slip past
        // the single-material direction sample above.
        // The per-predicate and
        // direction pins above sample each set, but do
        // not cross every material with every kind:
        // widening one predicate by a material another
        // kind owns (or by stone/dirt, in no set) could
        // pass them. Here every union material and a
        // no-set row must match its exact row --
        // [twisting, weeping, basalt] -- and the row
        // sums pin the set sizes (6 / 20 / 14), so a
        // widened or narrowed set fails even if this
        // table is edited to match it carelessly.
        let kinds = [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
            ),
        ];
        let matrix: &[(&str, [bool; 3])] = &[
            // Shared by all three sets.
            ("warped_nylium", [true, true, true]),
            ("warped_wart_block", [true, true, true]),
            ("netherrack", [true, true, true]),
            ("soul_soil", [true, true, true]),
            ("soul_sand", [true, true, true]),
            // Twisting only.
            ("twisting_vines", [true, false, false]),
            // Basalt floor, also a weeping ceiling,
            // never twisting support.
            ("basalt", [false, true, true]),
            ("smooth_basalt", [false, true, true]),
            ("blackstone", [false, true, true]),
            ("magma_block", [false, true, true]),
            ("magma", [false, true, true]),
            ("gravel", [false, true, true]),
            ("bedrock", [false, true, true]),
            ("crimson_nylium", [false, true, true]),
            ("nether_wart_block", [false, true, true]),
            // Weeping only: own body/head and the
            // huge-fungus hat materials.
            ("weeping_vines", [false, true, false]),
            ("weeping_vines_plant", [false, true, false]),
            ("crimson_stem", [false, true, false]),
            ("warped_stem", [false, true, false]),
            ("shroomlight", [false, true, false]),
            ("glowstone", [false, true, false]),
            // In no set: air/fluid/fire, other vines,
            // ground cover, and sturdy blocks no nether
            // generation support set admits.
            ("air", [false, false, false]),
            ("cave_air", [false, false, false]),
            ("void_air", [false, false, false]),
            ("lava", [false, false, false]),
            ("flowing_lava", [false, false, false]),
            ("water", [false, false, false]),
            ("flowing_water", [false, false, false]),
            ("fire", [false, false, false]),
            ("soul_fire", [false, false, false]),
            ("twisting_vines_plant", [false, false, false]),
            ("cave_vines", [false, false, false]),
            ("cave_vines_plant", [false, false, false]),
            ("vine", [false, false, false]),
            ("hanging_roots", [false, false, false]),
            ("crimson_roots", [false, false, false]),
            ("warped_roots", [false, false, false]),
            ("crimson_fungus", [false, false, false]),
            ("warped_fungus", [false, false, false]),
            ("nether_sprouts", [false, false, false]),
            ("nether_wart", [false, false, false]),
            ("brown_mushroom", [false, false, false]),
            ("red_mushroom", [false, false, false]),
            ("stone", [false, false, false]),
            ("cobblestone", [false, false, false]),
            ("dirt", [false, false, false]),
            ("sand", [false, false, false]),
            ("oak_leaves", [false, false, false]),
            ("unknown_block", [false, false, false]),
        ];
        assert_eq!(matrix.len(), 49, "matrix rows");
        for (row, (material, _)) in
            matrix.iter().enumerate()
        {
            assert!(
                !matrix[..row]
                    .iter()
                    .any(|(seen, _)| seen == material),
                "duplicate matrix row {material}"
            );
        }
        let mut totals = [0usize; 3];
        // Actual-result totals across the whole
        // cross product, not just the expected row
        // sums: per-cell asserts alone would still
        // pass if a direction (or a spelling) were
        // dropped from the loops below, silently
        // shrinking the matrix. These counters pin
        // 49 rows x 3 kinds x 6 directions = 882
        // direction cells (294 per kind), x2
        // spellings = 1764 gate checks, of which
        // exactly the own-direction set members
        // survive: 6 + 20 + 14 = 40 cells, 80
        // spelling checks, 1684 failing checks.
        let mut direction_cells = [0usize; 3];
        let mut survived_cells = [0usize; 3];
        let mut spelling_checks = 0usize;
        let mut survived_spellings = 0usize;
        // Kind x spelling totals ([short, prefixed]
        // per kind): the aggregate spelling totals
        // below could stay 1764 / 80 if one kind's
        // prefixed pass were dropped and another
        // kind's short pass ran twice, so pin each
        // kind-spelling cell separately: 294 checks
        // (49 rows x 6 directions) and exactly the
        // kind's set size surviving, per spelling.
        let mut kind_spelling_checks = [[0usize; 2]; 3];
        let mut kind_spelling_survived = [[0usize; 2]; 3];
        for (material, expected) in matrix {
            for (index, (kind, own_direction)) in
                kinds.iter().enumerate()
            {
                totals[index] += usize::from(expected[index]);
                for direction in [
                    ColumnDirection::Up,
                    ColumnDirection::Down,
                    ColumnDirection::North,
                    ColumnDirection::South,
                    ColumnDirection::West,
                    ColumnDirection::East,
                ] {
                    direction_cells[index] += 1;
                    for (spelling, support) in [
                        material.to_string(),
                        format!("minecraft:{material}"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let actual = column_support_survives(
                            *kind,
                            direction,
                            Some(&support),
                        );
                        spelling_checks += 1;
                        survived_spellings +=
                            usize::from(actual);
                        kind_spelling_checks[index]
                            [spelling] += 1;
                        kind_spelling_survived[index]
                            [spelling] +=
                            usize::from(actual);
                        if spelling == 0 {
                            survived_cells[index] +=
                                usize::from(actual);
                        }
                        assert_eq!(
                            actual,
                            direction == *own_direction
                                && expected[index],
                            "{kind:?} {direction:?} {support}"
                        );
                    }
                }
            }
        }
        assert_eq!(totals, [6, 20, 14], "support set sizes");
        assert_eq!(kinds.len(), 3, "support kinds");
        assert_eq!(
            direction_cells,
            [294, 294, 294],
            "49 rows x 6 directions per kind"
        );
        assert_eq!(
            direction_cells.iter().sum::<usize>(),
            882,
            "49 rows x 3 kinds x 6 directions"
        );
        assert_eq!(
            survived_cells,
            [6, 20, 14],
            "actual survived direction cells per kind"
        );
        assert_eq!(
            survived_cells.iter().sum::<usize>(),
            40,
            "actual survived direction cells"
        );
        assert_eq!(
            spelling_checks, 1764,
            "882 direction cells x 2 spellings"
        );
        assert_eq!(
            survived_spellings, 80,
            "40 survived cells x 2 spellings"
        );
        assert_eq!(
            spelling_checks - survived_spellings,
            1684,
            "failing spelling checks"
        );
        assert_eq!(
            kind_spelling_checks,
            [[294, 294], [294, 294], [294, 294]],
            "kind x spelling checks: 49 rows x 6 \
             directions, short and prefixed, per kind"
        );
        assert_eq!(
            kind_spelling_survived,
            [[6, 6], [20, 20], [14, 14]],
            "kind x spelling survivors: set size \
             per kind, short and prefixed"
        );
        let mut kind_spelling_failed = [[0usize; 2]; 3];
        for index in 0..3 {
            for spelling in 0..2 {
                kind_spelling_failed[index][spelling] =
                    kind_spelling_checks[index][spelling]
                        - kind_spelling_survived[index]
                            [spelling];
            }
        }
        assert_eq!(
            kind_spelling_failed,
            [[288, 288], [274, 274], [280, 280]],
            "kind x spelling failures: 294 checks \
             minus set size, per kind and spelling"
        );
        assert_eq!(
            kind_spelling_checks
                .iter()
                .flatten()
                .sum::<usize>(),
            spelling_checks,
            "kind-spelling checks sum to aggregate"
        );
        assert_eq!(
            kind_spelling_survived
                .iter()
                .flatten()
                .sum::<usize>(),
            survived_spellings,
            "kind-spelling survivors sum to aggregate"
        );
        for (kind, direction) in kinds {
            assert!(
                !column_support_survives(kind, direction, None),
                "{kind:?} {direction:?} None"
            );
        }
    }
    #[test]
    fn support_matrix_prefixed_spelling_parity() {
        // Prefixed-spelling parity for the whole
        // support matrix above: that pin crosses
        // short and `minecraft:`-prefixed spellings
        // only in each kind's own direction, so a
        // gate/predicate change that read the prefix
        // differently in a wrong/horizontal
        // direction, or in a direct predicate, could
        // pass it. Here every matrix material must
        // give the identical answer short and
        // prefixed -- all three predicates, and the
        // gate for every kind x every direction --
        // while a repeated or foreign namespace
        // never normalizes into support for any
        // row. The prefixed own-direction totals
        // re-pin the set sizes (6 / 20 / 14), so
        // parity cannot pass vacuously all-false.
        let materials: &[&str] = &[
            "warped_nylium",
            "warped_wart_block",
            "netherrack",
            "soul_soil",
            "soul_sand",
            "twisting_vines",
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
            "bedrock",
            "crimson_nylium",
            "nether_wart_block",
            "weeping_vines",
            "weeping_vines_plant",
            "crimson_stem",
            "warped_stem",
            "shroomlight",
            "glowstone",
            "air",
            "cave_air",
            "void_air",
            "lava",
            "flowing_lava",
            "water",
            "flowing_water",
            "fire",
            "soul_fire",
            "twisting_vines_plant",
            "cave_vines",
            "cave_vines_plant",
            "vine",
            "hanging_roots",
            "crimson_roots",
            "warped_roots",
            "crimson_fungus",
            "warped_fungus",
            "nether_sprouts",
            "nether_wart",
            "brown_mushroom",
            "red_mushroom",
            "stone",
            "cobblestone",
            "dirt",
            "sand",
            "oak_leaves",
            "unknown_block",
        ];
        let predicates: [fn(Option<&str>) -> bool; 3] = [
            twisting_vines_support_survives,
            weeping_vines_support_survives,
            basalt_pillar_support_survives,
        ];
        let kinds = [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
            ),
        ];
        let directions = [
            ColumnDirection::Up,
            ColumnDirection::Down,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ];
        let mut prefixed_totals = [0usize; 3];
        // Matrix totals, not just the prefixed set
        // sizes below: those alone would still pass
        // if a no-set material row, a predicate, a
        // kind, or a direction were dropped from
        // the loops, silently shrinking the parity
        // matrix. These actual-result counters pin
        // 49 materials x 3 predicates = 147
        // predicate checks (40 survive prefixed:
        // 6 + 20 + 14; 294 doubled/foreign
        // spellings rejected) and 49 x 3 kinds x
        // 6 directions = 882 gate checks (40
        // survive, own direction only; 1764
        // doubled/foreign spellings rejected).
        assert_eq!(materials.len(), 49, "matrix rows");
        assert_eq!(predicates.len(), 3, "predicates");
        assert_eq!(kinds.len(), 3, "support kinds");
        assert_eq!(directions.len(), 6, "directions");
        let mut predicate_checks = 0usize;
        let mut predicate_survived = 0usize;
        let mut predicate_rejected_spellings = 0usize;
        let mut gate_checks = 0usize;
        let mut gate_survived = 0usize;
        let mut gate_rejected_spellings = 0usize;
        for material in materials {
            let prefixed = format!("minecraft:{material}");
            let doubled =
                format!("minecraft:minecraft:{material}");
            let foreign = format!("custom:{material}");
            for predicate in predicates {
                predicate_checks += 1;
                predicate_survived += usize::from(
                    predicate(Some(&prefixed)),
                );
                predicate_rejected_spellings +=
                    usize::from(
                        !predicate(Some(&doubled)),
                    ) + usize::from(
                        !predicate(Some(&foreign)),
                    );
                assert_eq!(
                    predicate(Some(&prefixed)),
                    predicate(Some(material)),
                    "predicate parity {prefixed}"
                );
                assert!(
                    !predicate(Some(&doubled)),
                    "doubled {doubled}"
                );
                assert!(
                    !predicate(Some(&foreign)),
                    "foreign {foreign}"
                );
            }
            for (index, (kind, own)) in
                kinds.iter().enumerate()
            {
                if column_support_survives(
                    *kind,
                    *own,
                    Some(&prefixed),
                ) {
                    prefixed_totals[index] += 1;
                }
                for direction in directions {
                    gate_checks += 1;
                    gate_survived += usize::from(
                        column_support_survives(
                            *kind,
                            direction,
                            Some(&prefixed),
                        ),
                    );
                    gate_rejected_spellings +=
                        usize::from(
                            !column_support_survives(
                                *kind,
                                direction,
                                Some(&doubled),
                            ),
                        ) + usize::from(
                            !column_support_survives(
                                *kind,
                                direction,
                                Some(&foreign),
                            ),
                        );
                    assert_eq!(
                        column_support_survives(
                            *kind,
                            direction,
                            Some(&prefixed)
                        ),
                        column_support_survives(
                            *kind,
                            direction,
                            Some(material)
                        ),
                        "{kind:?} {direction:?} \
                         parity {prefixed}"
                    );
                    assert!(
                        !column_support_survives(
                            *kind,
                            direction,
                            Some(&doubled)
                        ),
                        "{kind:?} {direction:?} \
                         doubled {doubled}"
                    );
                    assert!(
                        !column_support_survives(
                            *kind,
                            direction,
                            Some(&foreign)
                        ),
                        "{kind:?} {direction:?} \
                         foreign {foreign}"
                    );
                }
            }
        }
        assert_eq!(
            prefixed_totals, [6, 20, 14],
            "prefixed support set sizes"
        );
        assert_eq!(
            predicate_checks, 147,
            "49 materials x 3 predicates"
        );
        assert_eq!(
            predicate_survived, 40,
            "prefixed predicate survivors 6+20+14"
        );
        assert_eq!(
            predicate_rejected_spellings, 294,
            "147 predicate checks x 2 bad spellings"
        );
        assert_eq!(
            gate_checks, 882,
            "49 x 3 kinds x 6 directions"
        );
        assert_eq!(
            gate_survived, 40,
            "prefixed gate survivors, own direction"
        );
        assert_eq!(
            gate_checks - gate_survived, 842,
            "failing prefixed gate checks"
        );
        assert_eq!(
            gate_rejected_spellings, 1764,
            "882 gate checks x 2 bad spellings"
        );
    }
    #[test]
    fn support_names_reject_state_property_suffixes() {
        // The support contract takes a material name,
        // not a serialized block state: exact-name
        // pins cover namespace/case/separator drift,
        // but not a state suffix. A caller that starts
        // passing `name[age=25]` (or an NBT-ish tail)
        // must fail closed here, not be silently
        // normalized by a future `starts_with` or
        // split-on-`[` widening -- the integrator
        // contract is to pass the real material name,
        // and admitting state strings would hide a
        // caller that stopped doing so. Positive
        // controls first, so this is not always-false.
        for (kind, direction, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                "weeping_vines",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                "soul_sand",
            ),
        ] {
            assert!(
                column_support_survives(
                    kind,
                    direction,
                    Some(valid)
                ),
                "{kind:?} {valid}"
            );
        }
        for stated in [
            "weeping_vines[age=25]",
            "minecraft:weeping_vines[age=25]",
            "weeping_vines_plant[age=0]",
            "twisting_vines[age=25]",
            "basalt[axis=y]",
            "minecraft:basalt[axis=y]",
            "crimson_stem[axis=y]",
            "warped_nylium[]",
            "soul_sand[foo=bar]",
            "netherrack{foo:bar}",
            "weeping_vines(age=25)",
            "weeping_vines;age=25",
            "weeping_vines,age=25",
            "[weeping_vines]",
            "weeping_vines]",
        ] {
            assert!(
                !twisting_vines_support_survives(
                    Some(stated)
                ),
                "{stated:?} twisting"
            );
            assert!(
                !weeping_vines_support_survives(
                    Some(stated)
                ),
                "{stated:?} weeping"
            );
            assert!(
                !basalt_pillar_support_survives(
                    Some(stated)
                ),
                "{stated:?} basalt"
            );
            for (kind, direction) in [
                (
                    ColumnSupportKind::TwistingVines,
                    ColumnDirection::Up,
                ),
                (
                    ColumnSupportKind::WeepingVines,
                    ColumnDirection::Down,
                ),
                (
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                ),
            ] {
                assert!(
                    !column_support_survives(
                        kind,
                        direction,
                        Some(stated)
                    ),
                    "{kind:?} {direction:?} {stated:?}"
                );
            }
        }
    }
    #[test]
    fn support_names_reject_separator_and_whitespace_drift() {
        // Exact-name pins above cover a repeated or
        // foreign namespace, case drift and suffixed
        // names, but not separator/whitespace drift:
        // support matching strips at most one exact
        // `minecraft:` prefix and then matches the
        // whole remaining string, so it must never
        // trim, split on another separator, or
        // collapse underscores into a valid support.
        // Positive controls first, so the gate is not
        // simply always-false for these spellings.
        for (kind, direction, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                "weeping_vines",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                "soul_sand",
            ),
        ] {
            assert!(
                column_support_survives(
                    kind,
                    direction,
                    Some(valid)
                ),
                "{kind:?} {valid}"
            );
            let prefixed = format!("minecraft:{valid}");
            assert!(
                column_support_survives(
                    kind,
                    direction,
                    Some(&prefixed)
                ),
                "{kind:?} {prefixed}"
            );
        }
        for drifted in [
            "minecraft::warped_nylium",
            ":warped_nylium",
            "minecraft: warped_nylium",
            "minecraft:warped_nylium ",
            "\twarped_nylium",
            "warped_nylium\n",
            "warped-nylium",
            "warped/nylium",
            "minecraft/warped_nylium",
            "minecraft_soul_sand",
            "soul__sand",
            "soul_sand_",
            "_soul_sand",
            "soul-sand",
            "weeping__vines",
            "weeping_vines_",
            "minecraft:weeping_vines:plant",
            "minecraft :weeping_vines",
        ] {
            assert!(
                !twisting_vines_support_survives(
                    Some(drifted)
                ),
                "{drifted:?} twisting"
            );
            assert!(
                !weeping_vines_support_survives(
                    Some(drifted)
                ),
                "{drifted:?} weeping"
            );
            assert!(
                !basalt_pillar_support_survives(
                    Some(drifted)
                ),
                "{drifted:?} basalt"
            );
            for (kind, direction) in [
                (
                    ColumnSupportKind::TwistingVines,
                    ColumnDirection::Up,
                ),
                (
                    ColumnSupportKind::WeepingVines,
                    ColumnDirection::Down,
                ),
                (
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                ),
            ] {
                assert!(
                    !column_support_survives(
                        kind,
                        direction,
                        Some(drifted)
                    ),
                    "{kind:?} {direction:?} {drifted:?}"
                );
            }
        }
    }
    #[test]
    fn support_names_reject_unicode_lookalike_drift() {
        // ASCII separator/whitespace drift is pinned
        // above, but not Unicode lookalikes: support
        // matching strips at most one exact ASCII
        // `minecraft:` prefix and matches the whole
        // remaining string byte-for-byte, so it must
        // never Unicode-trim, NFKC-fold, or drop
        // zero-width / combining / NUL bytes into a
        // valid support. A caller presenting such a
        // name has a corrupt snapshot key and must
        // stamp nothing. Positive controls first, so
        // the gate is not simply always-false here.
        for (kind, direction, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                "weeping_vines",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                "soul_sand",
            ),
        ] {
            assert!(
                column_support_survives(
                    kind,
                    direction,
                    Some(valid)
                ),
                "{kind:?} {valid}"
            );
            let prefixed = format!("minecraft:{valid}");
            assert!(
                column_support_survives(
                    kind,
                    direction,
                    Some(&prefixed)
                ),
                "{kind:?} {prefixed}"
            );
        }
        for drifted in [
            // Fullwidth colon / fullwidth letter.
            "minecraft\u{ff1a}warped_nylium",
            "\u{ff53}oul_sand",
            // Non-breaking space is not ASCII space.
            "\u{00a0}warped_nylium",
            "warped_nylium\u{00a0}",
            "soul\u{00a0}sand",
            // Zero-width space / joiner / BOM.
            "warped\u{200b}_nylium",
            "soul\u{200d}_sand",
            "weeping_vines\u{feff}",
            "\u{feff}minecraft:weeping_vines",
            // Combining accent on a valid stem.
            "minecraft:weeping\u{0301}_vines",
            // Embedded NUL must not truncate-match.
            "soul_sand\u{0000}",
            "minecraft:warped_nylium\u{0000}junk",
        ] {
            assert!(
                !twisting_vines_support_survives(
                    Some(drifted)
                ),
                "{drifted:?} twisting"
            );
            assert!(
                !weeping_vines_support_survives(
                    Some(drifted)
                ),
                "{drifted:?} weeping"
            );
            assert!(
                !basalt_pillar_support_survives(
                    Some(drifted)
                ),
                "{drifted:?} basalt"
            );
            for (kind, direction) in [
                (
                    ColumnSupportKind::TwistingVines,
                    ColumnDirection::Up,
                ),
                (
                    ColumnSupportKind::WeepingVines,
                    ColumnDirection::Down,
                ),
                (
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                ),
            ] {
                assert!(
                    !column_support_survives(
                        kind,
                        direction,
                        Some(drifted)
                    ),
                    "{kind:?} {direction:?} {drifted:?}"
                );
            }
        }
    }
    #[test]
    fn support_names_empty_and_colon_only_fail_closed() {
        // An empty snapshot key, a bare namespace
        // separator, or a namespace with no material
        // after it names no block at all: it must
        // fail closed for every support predicate
        // and through the direction gate, never
        // normalize (strip-prefix / split-on-colon)
        // into a valid support. Positive controls
        // first, so the gate is not always-false.
        for (kind, direction, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                "weeping_vines",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                "soul_sand",
            ),
        ] {
            assert!(
                column_support_survives(
                    kind,
                    direction,
                    Some(valid)
                ),
                "{kind:?} {valid}"
            );
        }
        for empty in [
            "",
            ":",
            "::",
            ":::",
            "minecraft:",
            "minecraft::",
            ":minecraft:",
        ] {
            assert!(
                !twisting_vines_support_survives(
                    Some(empty)
                ),
                "{empty:?} twisting"
            );
            assert!(
                !weeping_vines_support_survives(
                    Some(empty)
                ),
                "{empty:?} weeping"
            );
            assert!(
                !basalt_pillar_support_survives(
                    Some(empty)
                ),
                "{empty:?} basalt"
            );
            for (kind, direction) in [
                (
                    ColumnSupportKind::TwistingVines,
                    ColumnDirection::Up,
                ),
                (
                    ColumnSupportKind::WeepingVines,
                    ColumnDirection::Down,
                ),
                (
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                ),
            ] {
                assert!(
                    !column_support_survives(
                        kind,
                        direction,
                        Some(empty)
                    ),
                    "{kind:?} {direction:?} {empty:?}"
                );
            }
        }
    }
    #[test]
    fn support_none_vs_empty_are_distinct_inputs_both_fail_closed() {
        // `None` and `Some("")` are different caller
        // states and must not be conflated into a
        // support: `None` is the closure contract's
        // air / missing snapshot key / unknown overlay
        // id (no cell was read), while `Some("")` (and
        // its prefixed spelling `Some("minecraft:")`,
        // which strips to empty) is a cell that WAS
        // read but names no material -- a corrupt
        // snapshot key. Neither may normalize into
        // the other-then-valid, into air-as-support,
        // or into a default/sturdy material: both
        // fail closed for every predicate, and
        // through the gate for every kind in EVERY
        // direction (not just the preset's own), so a
        // future `unwrap_or(valid)` / `unwrap_or("")`
        // default on either side is caught. Blank-but-
        // present spellings are a third state again
        // (present, non-empty, still no material) and
        // fail closed the same way. Positive controls
        // first, so this is not always-false.
        for (kind, own, valid) in [
            (
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                "warped_nylium",
            ),
            (
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                "weeping_vines",
            ),
            (
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                "soul_sand",
            ),
        ] {
            assert!(
                column_support_survives(kind, own, Some(valid)),
                "{kind:?} {own:?} {valid}"
            );
        }
        // The distinction itself, stated as values:
        // missing is not present-but-empty.
        assert_ne!(None::<&str>, Some(""));
        assert_ne!(None::<&str>, Some("minecraft:"));
        for support in [
            None,
            Some(""),
            Some("minecraft:"),
            Some(" "),
            Some("\t"),
            Some("minecraft: "),
        ] {
            assert!(
                !twisting_vines_support_survives(support),
                "{support:?} twisting"
            );
            assert!(
                !weeping_vines_support_survives(support),
                "{support:?} weeping"
            );
            assert!(
                !basalt_pillar_support_survives(support),
                "{support:?} basalt"
            );
            for kind in [
                ColumnSupportKind::TwistingVines,
                ColumnSupportKind::WeepingVines,
                ColumnSupportKind::BasaltPillar,
            ] {
                for direction in [
                    ColumnDirection::Down,
                    ColumnDirection::Up,
                    ColumnDirection::North,
                    ColumnDirection::South,
                    ColumnDirection::West,
                    ColumnDirection::East,
                ] {
                    assert!(
                        !column_support_survives(
                            kind, direction, support
                        ),
                        "{kind:?} {direction:?} {support:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn private_support_predicates_match_gate_only_in_own_direction(
    ) {
        // The three material predicates are private
        // precisely because they are direction-blind:
        // each answers for the material alone. Pin
        // that contract as an identity, not just
        // samples -- predicate == gate in the kind's
        // own direction (valid, no-set, missing and
        // malformed inputs alike), while a material
        // the predicate accepts still fails the gate
        // in every other direction. If a predicate
        // ever grew its own direction logic, or the
        // gate stopped dispatching to it, one side
        // of this identity breaks.
        let cases: [(
            fn(Option<&str>) -> bool,
            ColumnSupportKind,
            ColumnDirection,
            &str,
        ); 3] = [
            (
                twisting_vines_support_survives,
                ColumnSupportKind::TwistingVines,
                ColumnDirection::Up,
                "twisting_vines",
            ),
            (
                weeping_vines_support_survives,
                ColumnSupportKind::WeepingVines,
                ColumnDirection::Down,
                "crimson_stem",
            ),
            (
                basalt_pillar_support_survives,
                ColumnSupportKind::BasaltPillar,
                ColumnDirection::Up,
                "basalt",
            ),
        ];
        for (predicate, kind, own, valid) in cases {
            for support in
                [valid.to_string(), format!("minecraft:{valid}")]
            {
                assert!(
                    predicate(Some(&support)),
                    "{kind:?} predicate {support}"
                );
                assert_eq!(
                    predicate(Some(&support)),
                    column_support_survives(
                        kind,
                        own,
                        Some(&support)
                    ),
                    "{kind:?} own-direction {support}"
                );
                for direction in [
                    ColumnDirection::Down,
                    ColumnDirection::Up,
                    ColumnDirection::North,
                    ColumnDirection::South,
                    ColumnDirection::West,
                    ColumnDirection::East,
                ] {
                    if direction != own {
                        assert!(
                            !column_support_survives(
                                kind,
                                direction,
                                Some(&support)
                            ),
                            "{kind:?} {direction:?} \
                             {support} predicate-true \
                             must still fail the gate"
                        );
                    }
                }
            }
            for support in [
                None,
                Some("stone"),
                Some(""),
                Some("custom:warped_nylium"),
            ] {
                assert_eq!(
                    predicate(support),
                    column_support_survives(
                        kind, own, support
                    ),
                    "{kind:?} {support:?}"
                );
                assert!(
                    !predicate(support),
                    "{kind:?} {support:?}"
                );
            }
        }
        // Predicate-level asymmetry the gate inherits:
        // basalt is a weeping ceiling and a basalt
        // floor but never twisting support, and the
        // twisting strand supports only itself.
        assert!(basalt_pillar_support_survives(
            Some("basalt")
        ));
        assert!(weeping_vines_support_survives(
            Some("basalt")
        ));
        assert!(!twisting_vines_support_survives(
            Some("basalt")
        ));
        assert!(twisting_vines_support_survives(
            Some("twisting_vines")
        ));
        assert!(!weeping_vines_support_survives(
            Some("twisting_vines")
        ));
        assert!(!basalt_pillar_support_survives(
            Some("twisting_vines")
        ));
    }

    #[test]
    fn support_matrix_kind_direction_census_is_exact() {
        // Transposed census of the material matrix
        // above: over the 21-material union of the
        // three support sets, count survivors for
        // every kind x direction pair (3 x 6 = 18
        // pairs, 378 gate checks). Exactly three
        // pairs admit anything -- twisting/Up (6),
        // weeping/Down (20), basalt/Up (14) -- so a
        // gate arm widened to a second direction, a
        // kind dispatched to another kind's set, or
        // a horizontal arm admitting even one union
        // material breaks a cell here even if the
        // per-material rows still look plausible.
        // Column totals pin the geometry too: Down
        // and Up each admit 20 (weeping alone vs
        // twisting + basalt), horizontals admit 0.
        let kinds = [
            ColumnSupportKind::TwistingVines,
            ColumnSupportKind::WeepingVines,
            ColumnSupportKind::BasaltPillar,
        ];
        let directions = [
            ColumnDirection::Down,
            ColumnDirection::Up,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ];
        for (index, kind) in kinds.iter().enumerate() {
            assert!(
                !kinds[..index].contains(kind),
                "duplicate kind {kind:?}"
            );
        }
        for (index, direction) in
            directions.iter().enumerate()
        {
            assert!(
                !directions[..index].contains(direction),
                "duplicate direction {direction:?}"
            );
        }
        let union = [
            "twisting_vines",
            "warped_nylium",
            "warped_wart_block",
            "netherrack",
            "soul_soil",
            "soul_sand",
            "weeping_vines",
            "weeping_vines_plant",
            "bedrock",
            "crimson_nylium",
            "nether_wart_block",
            "crimson_stem",
            "warped_stem",
            "shroomlight",
            "glowstone",
            "basalt",
            "smooth_basalt",
            "blackstone",
            "magma_block",
            "magma",
            "gravel",
        ];
        assert_eq!(union.len(), 21, "support union size");
        for (index, material) in union.iter().enumerate() {
            assert!(
                !union[..index].contains(material),
                "duplicate union material {material}"
            );
        }
        let expected: [[usize; 6]; 3] = [
            [0, 6, 0, 0, 0, 0],
            [20, 0, 0, 0, 0, 0],
            [0, 14, 0, 0, 0, 0],
        ];
        let mut census = [[0usize; 6]; 3];
        let mut checks = 0usize;
        for (kind_index, kind) in kinds.iter().enumerate() {
            for (direction_index, direction) in
                directions.iter().enumerate()
            {
                for material in union {
                    checks += 1;
                    census[kind_index][direction_index] +=
                        usize::from(column_support_survives(
                            *kind,
                            *direction,
                            Some(material),
                        ));
                }
            }
        }
        assert_eq!(checks, 378, "21 x 3 kinds x 6 dirs");
        assert_eq!(census, expected, "kind x direction");
        let admitted_pairs = census
            .iter()
            .flatten()
            .filter(|count| **count > 0)
            .count();
        assert_eq!(admitted_pairs, 3, "admitted pairs");
        assert_eq!(
            census.iter().flatten().sum::<usize>(),
            40,
            "survived census cells"
        );
        for (direction_index, total) in
            [20usize, 20, 0, 0, 0, 0].iter().enumerate()
        {
            assert_eq!(
                census
                    .iter()
                    .map(|row| row[direction_index])
                    .sum::<usize>(),
                *total,
                "{:?} column total",
                directions[direction_index]
            );
        }
    }
}

/// Twisting-vine goal-height provider: uniform 1..=8,
/// the old nether loop's height range (dimensions
/// caller doc). Sampled FIRST by
/// [`twisting_vines_cells`] and never handed to Horizon
/// as the layer height: the run layer is
/// `Constant(scan_compensated_height(goal))` for the
/// rolled goal (see [`twisting_vines_layer`]), NOT
/// `Uniform(2, 9)` capped back to 8, which would skew
/// the stamped distribution (preset doc). Pinned by
/// `twisting_goal_provider_and_scan_layer_are_pinned`
/// and `twisting_vines_goal_height_is_uniform_1_to_8`.
const TWISTING_VINES_GOAL_PROVIDER: HeightProvider =
    HeightProvider::Uniform(1, 8);

/// The one twisting run layer for an already-rolled
/// `goal`: a FIXED `Constant(goal + 1)` height (the
/// scan compensation, [`scan_compensated_height`])
/// over the simple `twisting_vines` state, so Horizon
/// draws no height (and no RNG) inside place and the
/// preset truncates the outcome back to `goal`.
fn twisting_vines_layer(goal: i32) -> ProviderColumnLayer {
    ProviderColumnLayer::new(
        HeightProvider::Constant(
            scan_compensated_height(goal),
        ),
        StateProvider::Simple(
            StateChoice::with_properties(
                "twisting_vines",
                &[],
            ),
        ),
    )
}

/// Twisting-vine column up from warped nylium, air-only,
/// nether bounds 0..=127. The goal height is rolled
/// FIRST, inside this preset — one
/// [`TWISTING_VINES_GOAL_PROVIDER`] sample (uniform
/// 1..=8, one `next_int_bound(8)` draw) before
/// Horizon's decode/place draws anything — and only
/// then run as the `Constant(goal + 1)` provider layer
/// ([`twisting_vines_layer`]), truncated back to
/// `goal` cells. The
/// `+1` is the past-the-tip scan compensation (module
/// doc): a blocker at `origin + goal + 1`, one cell
/// above the tip, truncates the scan to exactly `goal`
/// cells instead of shortening the column, a blocker
/// at `origin + k` (`1 <= k <= goal`) truncates to
/// `k - 1`, and open air writes `goal + 1` cells of
/// which the last is dropped. Every stamped height
/// 1..=8 therefore has probability 1/8 = 12.5%.
///
/// This replaces the caller's uniform layer (2, 9)
/// capped at 8 stamped cells (supervisor defect,
/// 2026-12-16): that shape has eight equally likely
/// draws 2..=9, so height 1 never occurs, heights
/// 2..=7 each get 1/8, and height 8 gets both the 8
/// and the capped 9 draw, 2/8 = 25% — the shift-and-cap
/// compensation is only distribution-preserving for a
/// goal rolled first and then held fixed, as the
/// weeping-vine strand already does caller-side. Do
/// not reintroduce a ranged layer here, and do not cap
/// the outcome again at the caller: it is already
/// exactly `goal` cells in open air.
///
/// INTEGRATOR CONTRACT (wired:
/// `dimensions::twisting_vine_column`, called from
/// `stamp_nether_vine_pillar_attempts`, runs this
/// preset). Keep: same
/// origin `(x, floor + 1, z)`, same legacy stream
/// (`nether_legacy(rng)` — the goal roll is then the
/// first draw from that stream, replacing the old
/// uniform-height draw, a labelled RNG-stream shift),
/// same terrain + overlay read closure (it must cover
/// the scan line `origin + 1 ..= origin + 9`), sea
/// level `NETHER_LAVA_LEVEL`, world seed `gen.seed`.
/// Keep the caller's per-cell clip (`py < ceiling`,
/// no overlay cell, terrain air) and stamp
/// `minecraft:twisting_vines` in write order; on
/// `Err` stamp nothing, as `stamp_nether_column`
/// does. The weeping-vine and basalt-pillar calls
/// through `stamp_nether_column` are untouched.
pub(crate) fn twisting_vines_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    // Goal first (preset doc): sample the uniform
    // 1..=8 goal provider before any Horizon
    // decode/place draw, then run the fixed
    // scan-compensated Constant layer for that goal.
    let goal =
        sample_int_provider(TWISTING_VINES_GOAL_PROVIDER, rng);
    let mut outcome = horizon_block_column_provider_cells_in(
        &[twisting_vines_layer(goal)],
        ColumnDirection::Up,
        AllowedPlacement::MatchingBlocks(&["air"]),
        false,
        origin,
        rng,
        block,
        None,
        0,
        127,
        sea_level,
        world_seed,
    )?;
    outcome.cells.truncate(goal as usize);
    Ok(normalized(outcome))
}

#[cfg(all(test, feature = "g1-tests"))]
mod vine_preset_rng_tests {
    use super::*;

    #[test]
    fn twisting_goal_provider_and_scan_layer_are_pinned() {
        // Contract: the goal is a Uniform(1, 8) provider
        // sampled first (one next_int_bound(8) draw, same
        // stream as the hand-rolled roll it replaced),
        // and the Horizon run layer for every rolled
        // goal is Constant(goal + 1) -- scan-compensated
        // and fixed, never a ranged Uniform(2, 9) layer
        // capped back to 8 (that skew is the supervisor
        // defect in the preset doc: height 1 impossible,
        // height 8 doubled).
        assert_eq!(
            TWISTING_VINES_GOAL_PROVIDER,
            HeightProvider::Uniform(1, 8)
        );
        assert_eq!(
            TWISTING_VINES_GOAL_PROVIDER.bounds(),
            (1, 8)
        );
        for goal in 1..=8 {
            let layer = twisting_vines_layer(goal);
            assert_eq!(
                layer.height,
                HeightProvider::Constant(goal + 1),
                "goal {goal}: run layer must be the                  fixed scan-compensated height"
            );
            assert_eq!(
                layer.height.bounds(),
                (goal + 1, goal + 1),
                "goal {goal}"
            );
            assert_ne!(
                layer.height,
                HeightProvider::Uniform(2, 9),
                "goal {goal}: ranged layer reintroduced"
            );
            assert_eq!(
                layer.provider,
                StateProvider::Simple(
                    StateChoice::with_properties(
                        "twisting_vines",
                        &[],
                    )
                ),
                "goal {goal}"
            );
        }
        for seed in (0..64_i64).map(|i| i * 1_000_003) {
            let mut rng = LegacyRandom::new(seed);
            let goal = sample_int_provider(
                TWISTING_VINES_GOAL_PROVIDER,
                &mut rng,
            );
            let mut want_rng = LegacyRandom::new(seed);
            assert_eq!(
                goal,
                1 + want_rng.next_int_bound_panic(8),
                "seed {seed}"
            );
            assert_eq!(
                rng.next_long(),
                want_rng.next_long(),
                "seed {seed}: goal sample drew past                  its one bounded draw"
            );
        }
    }

    #[test]
    fn twisting_scan_reaches_exactly_one_past_the_tip() {
        // Scan-compensation extent pin, per goal: the
        // layer/provider pin above fixes
        // Constant(goal + 1) as data, but stamped
        // counts alone cannot distinguish that from an
        // uncompensated Constant(goal) -- blocker at
        // the tip, blocker past the tip, and open air
        // all stamp the same counts either way once
        // the preset truncates back to goal. What
        // differs is where the obstruction scan reads:
        // compensated, it tests origin + 1 ..=
        // origin + goal + 1, exactly one cell past the
        // tip, and never origin + goal + 2. Dropping
        // the +1 (or adding a second) moves the
        // highest consulted cell and fails here even
        // though every stamped height stays the same.
        // One spaced seed per goal 1..=8 (same stride
        // as the distribution pin, where every goal
        // occurs within 512 spaced seeds).
        let mut seed_for_goal: [Option<i64>; 9] =
            [None; 9];
        for seed in (0..512_i64).map(|i| i * 1_000_003) {
            let mut goal_rng = LegacyRandom::new(seed);
            let goal = 1 + goal_rng.next_int_bound_panic(8);
            seed_for_goal[goal as usize]
                .get_or_insert(seed);
        }
        for goal in 1..=8_i32 {
            let seed = seed_for_goal[goal as usize]
                .unwrap_or_else(|| {
                    panic!("goal {goal} never rolled")
                });
            assert_eq!(
                scan_compensated_height(goal),
                goal + 1,
                "goal {goal}"
            );
            assert_eq!(
                twisting_vines_layer(goal).height,
                HeightProvider::Constant(
                    scan_compensated_height(goal)
                ),
                "goal {goal}"
            );
            let scan_top = 40 + goal + 1;
            // Open air, a blocker at the scan top, and
            // a blocker one past it all stamp the full
            // goal; the consulted extent is what pins
            // the compensation.
            for blocker_y in
                [None, Some(scan_top), Some(scan_top + 1)]
            {
                let consulted_max =
                    std::cell::Cell::new(i32::MIN);
                let mut rng = LegacyRandom::new(seed);
                let out = twisting_vines_cells(
                    (3, 40, 3),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        consulted_max.set(
                            consulted_max.get().max(y),
                        );
                        (Some(y) == blocker_y)
                            .then_some("minecraft:stone")
                    },
                    31,
                    seed,
                )
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    goal as usize,
                    "goal {goal} blocker {blocker_y:?}"
                );
                assert!(out.placed, "goal {goal}");
                assert!(
                    out.cells.iter().enumerate().all(
                        |(i, c)| {
                            c.pos
                                == (3, 40 + i as i32, 3)
                                && c.name
                                    == "twisting_vines"
                        }
                    ),
                    "goal {goal} blocker {blocker_y:?}"
                );
                assert_eq!(
                    consulted_max.get(),
                    scan_top,
                    "goal {goal} blocker {blocker_y:?}: \
                     scan must reach exactly one past \
                     the tip, never beyond"
                );
                let mut goal_rng =
                    LegacyRandom::new(seed);
                assert_eq!(
                    1 + goal_rng.next_int_bound_panic(8),
                    goal,
                    "seed {seed} goal"
                );
                assert_eq!(
                    rng.next_long(),
                    goal_rng.next_long(),
                    "goal {goal} blocker {blocker_y:?}: \
                     stream past the goal roll"
                );
            }
        }
    }

    #[test]
    fn twisting_scan_compensated_height_horizontal_directions() {
        // Gap between the two neighbouring pins: the
        // twisting scan-extent pin above runs the
        // preset, which hardcodes Up, and the literal
        // horizontal compensated pin runs a tuple
        // stone layer at goal 3. Neither covers the
        // twisting provider layer itself sideways.
        // Run `twisting_vines_layer(goal)` (fixed
        // Constant(goal + 1)) through the provider
        // entry in every horizontal direction, for
        // every goal 1..=8, with literal steps (not
        // derived from `step()`, so a swapped axis or
        // sign cannot move blocker and expectation
        // together). Raw outcome, before the preset
        // truncates back to goal: open air and a
        // blocker past the scan (k = goal + 2) write
        // the extra goal + 1-th cell the preset folds
        // away, a blocker one past the tip
        // (k = goal + 1, the scan top) keeps exactly
        // goal, at the tip (k = goal) keeps goal - 1,
        // and at origin + step keeps nothing. Every
        // consulted cell lies on the scan line
        // origin + step ..= origin + step * (goal + 1)
        // (origin and goal + 2 never read), and the
        // fixed layer draws no RNG. No production
        // caller passes a horizontal twisting column;
        // this pins the shared compensated layer/scan
        // contract sideways, it adds no caller.
        for (direction, step) in [
            (ColumnDirection::North, (0, 0, -1)),
            (ColumnDirection::South, (0, 0, 1)),
            (ColumnDirection::West, (-1, 0, 0)),
            (ColumnDirection::East, (1, 0, 0)),
        ] {
            assert_eq!(
                direction.step(),
                [step.0, step.1, step.2],
                "{direction:?} step"
            );
            let origin = (10, 64, 10);
            let at = |k: i32| {
                (
                    origin.0 + step.0 * k,
                    origin.1 + step.1 * k,
                    origin.2 + step.2 * k,
                )
            };
            for goal in 1..=8_i32 {
                assert_eq!(
                    scan_compensated_height(goal),
                    goal + 1,
                    "{direction:?} goal {goal}"
                );
                assert_eq!(
                    twisting_vines_layer(goal).height,
                    HeightProvider::Constant(goal + 1),
                    "{direction:?} goal {goal}"
                );
                for (blocker_k, want_len) in [
                    (None, (goal + 1) as usize),
                    (Some(goal + 2), (goal + 1) as usize),
                    (Some(goal + 1), goal as usize),
                    (Some(goal), (goal - 1) as usize),
                    (Some(1), 0),
                ] {
                    let blocker = blocker_k.map(|k| at(k));
                    let consulted =
                        std::cell::RefCell::new(Vec::new());
                    let mut rng = LegacyRandom::new(42);
                    let mut untouched = rng.clone();
                    let out =
                        horizon_block_column_provider_cells_in(
                            &[twisting_vines_layer(goal)],
                            direction,
                            AllowedPlacement::MatchingBlocks(
                                &["air"],
                            ),
                            false,
                            origin,
                            &mut rng,
                            &|x: i32, y: i32, z: i32| {
                                consulted
                                    .borrow_mut()
                                    .push((x, y, z));
                                (Some((x, y, z)) == blocker)
                                    .then_some(
                                        "minecraft:stone",
                                    )
                            },
                            None,
                            0,
                            127,
                            31,
                            42,
                        )
                        .unwrap();
                    assert_eq!(
                        out.placed,
                        want_len > 0,
                        "{direction:?} goal {goal} blocker_k {blocker_k:?}"
                    );
                    assert_eq!(
                        out.cells
                            .iter()
                            .map(|c| c.pos)
                            .collect::<Vec<_>>(),
                        (0..want_len as i32)
                            .map(|i| at(i))
                            .collect::<Vec<_>>(),
                        "{direction:?} goal {goal} blocker_k {blocker_k:?}"
                    );
                    assert!(
                        out.cells
                            .iter()
                            .all(|c| c.name
                                == "twisting_vines"),
                        "{direction:?} goal {goal} blocker_k {blocker_k:?}"
                    );
                    let consulted = consulted.borrow();
                    assert!(
                        consulted.iter().all(|&pos| {
                            (1..=goal + 1)
                                .any(|k| at(k) == pos)
                        }),
                        "{direction:?} goal {goal} blocker_k {blocker_k:?} consulted {consulted:?} off the scan line"
                    );
                    assert!(
                        !consulted.contains(&at(goal + 2)),
                        "{direction:?} goal {goal} blocker_k {blocker_k:?} read past the scan top"
                    );
                    if blocker_k
                        .map_or(true, |k| k > goal + 1)
                    {
                        assert!(
                            consulted
                                .contains(&at(goal + 1)),
                            "{direction:?} goal {goal} blocker_k {blocker_k:?} scan never reached one past the tip"
                        );
                    }
                    if let Some(pos) = blocker {
                        if blocker_k
                            .is_some_and(|k| k <= goal + 1)
                        {
                            assert!(
                                consulted.contains(&pos),
                                "{direction:?} goal {goal} blocker_k {blocker_k:?} blocker never consulted"
                            );
                        }
                    }
                    assert_eq!(
                        rng.next_long(),
                        untouched.next_long(),
                        "{direction:?} goal {goal} blocker_k {blocker_k:?} fixed layer drew RNG"
                    );
                }
            }
        }
    }

    #[test]
    fn vine_presets_draw_no_rng_beyond_their_roll() {
        // Stream contract the height/age pins do not
        // cover: twisting's fixed layer + simple
        // provider draw nothing inside Horizon place,
        // so open air and a blocker at `origin + 1`
        // (empty outcome) both leave the stream exactly
        // after the one goal draw — an extra draw in
        // either path would shift every later feature
        // on the caller's stream. Weeping rolls no
        // height and its tip age is drawn only when
        // the tip is written, so a blocker at
        // `origin - 1` (empty outcome) leaves the
        // stream untouched.
        for seed in 0..64 {
            let mut goal_rng = LegacyRandom::new(seed);
            let goal = 1 + goal_rng.next_int_bound_panic(8);
            for blocker_y in [None, Some(41)] {
                let mut rng = LegacyRandom::new(seed);
                let out = twisting_vines_cells(
                    (3, 40, 3),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        (Some(y) == blocker_y)
                            .then_some("minecraft:stone")
                    },
                    31,
                    seed,
                )
                .unwrap();
                let want = if blocker_y.is_some() {
                    0
                } else {
                    goal as usize
                };
                assert_eq!(out.cells.len(), want,
                           "seed {seed} blocker {blocker_y:?}");
                assert_eq!(out.placed, want > 0,
                           "seed {seed} blocker {blocker_y:?}");
                assert_eq!(
                    rng.next_long(),
                    goal_rng.clone().next_long(),
                    "seed {seed} blocker {blocker_y:?}: \
                     twisting drew past its goal roll"
                );
            }
            let mut rng = LegacyRandom::new(seed);
            let mut untouched = rng.clone();
            let out = weeping_vines_cells(
                5,
                (3, 100, 3),
                &mut rng,
                &|_: i32, y: i32, _: i32| {
                    (y == 99).then_some("minecraft:stone")
                },
                31,
                seed,
            )
            .unwrap();
            assert!(out.cells.is_empty(), "seed {seed}");
            assert!(!out.placed, "seed {seed}");
            assert_eq!(
                rng.next_long(),
                untouched.next_long(),
                "seed {seed}: empty weeping strand \
                 drew RNG (tip age must not be drawn \
                 for a tip that is never written)"
            );
        }
    }

    #[test]
    fn vine_rng_invariant_under_truncation_and_age_uniform() {
        // The pin above covers open air and the empty
        // outcome only. The caller's stream must not
        // depend on how much of a strand survives: a
        // per-body-cell draw, a redraw when the scan
        // truncates, or a second age draw on the
        // open-air promotion path would make every
        // later feature's RNG depend on local
        // obstruction. So for one seed, every weeping
        // shape that writes its tip (any total, headroom
        // blocker, early-tip truncation, tip alone)
        // must carry the identical tip age and leave
        // the identical stream, and every twisting
        // blocker position must leave the stream
        // exactly after the goal roll. The age counts
        // also pin uniformity: occurrence of 23..=25
        // alone (the existing pin) passes a doubled
        // age, e.g. folding a 23..=26 draw into 25.
        // 384 seeds, expected 128 per age (sigma ~9.2);
        // the 84..=172 band is over 4 sigma wide, while
        // a 2:1:1 age would put ~192 on the doubled
        // age and fail it.
        let air = |_: i32, _: i32, _: i32|
         -> Option<&'static str> { None };
        let mut age_counts = [0usize; 3];
        for seed in 0..384 {
            let mut rng = LegacyRandom::new(seed);
            let out = weeping_vines_cells(
                5, (3, 100, 3), &mut rng, &air, 31, seed,
            )
            .unwrap();
            let tip = out.cells.last().expect("tip written");
            assert_eq!(tip.name, "weeping_vines");
            let base_properties = tip.properties.clone();
            let [("age", age)] = tip.properties.as_slice()
            else {
                panic!("seed {seed}: tip {:?}", tip.properties);
            };
            let age: usize = age.parse().unwrap();
            assert!((23..=25).contains(&age),
                    "seed {seed}: age {age}");
            age_counts[age - 23] += 1;
            if seed >= 32 {
                continue;
            }
            let base_next = rng.clone().next_long();
            // Blocker offsets (origin 100, total 5,
            // stamped tip 96): the scan-compensated raw
            // height is 6, so a blocker at origin - k
            // truncates to k - 1. The headroom blocker
            // keeping all 5 is at 94 (k = total + 1);
            // a blocker at 95, adjacent below the tip
            // (k = total), shortens to 4 -- the same
            // outcome an uncompensated Horizon column
            // of height 5 gives, and what
            // `weeping_provider_layers_match_scan_compensated_height`
            // pins for every total.
            for (total, blocker_y, want_len) in [
                (1, None, 1usize),
                (3, None, 3),
                (5, Some(94), 5),
                (5, Some(95), 4),
                (5, Some(97), 2),
                (5, Some(98), 1),
            ] {
                let mut rng = LegacyRandom::new(seed);
                let out = weeping_vines_cells(
                    total,
                    (3, 100, 3),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        (Some(y) == blocker_y)
                            .then_some("minecraft:stone")
                    },
                    31,
                    seed,
                )
                .unwrap();
                assert_eq!(out.cells.len(), want_len,
                           "seed {seed} total {total} \
                            blocker {blocker_y:?}");
                let tip = out.cells.last().expect("tip");
                assert_eq!(tip.name, "weeping_vines");
                assert_eq!(tip.properties, base_properties,
                           "seed {seed} total {total} \
                            blocker {blocker_y:?}: tip age \
                            depends on surviving length");
                assert_eq!(rng.next_long(), base_next,
                           "seed {seed} total {total} \
                            blocker {blocker_y:?}: stream \
                            depends on surviving length");
            }
            let mut goal_rng = LegacyRandom::new(seed);
            let goal = 1 + goal_rng.next_int_bound_panic(8);
            for blocker_y in [42, 40 + goal, 41 + goal] {
                let mut rng = LegacyRandom::new(seed);
                let out = twisting_vines_cells(
                    (3, 40, 3),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        (y == blocker_y)
                            .then_some("minecraft:stone")
                    },
                    31,
                    seed,
                )
                .unwrap();
                let want = ((blocker_y - 41) as usize)
                    .min(goal as usize);
                assert_eq!(out.cells.len(), want,
                           "seed {seed} goal {goal} \
                            blocker {blocker_y}");
                assert_eq!(
                    rng.next_long(),
                    goal_rng.clone().next_long(),
                    "seed {seed} goal {goal} blocker \
                     {blocker_y}: twisting drew past \
                     its goal roll"
                );
            }
        }
        for (age, &count) in age_counts.iter().enumerate() {
            assert!((84..=172).contains(&count),
                    "age {} count {count} of 384, \
                     expected ~128 (uniform 23..=25)",
                    age + 23);
        }
    }
}

/// Cave-vine column preset: `cave_vines_plant` body
/// (weighted-list height, weighted `berries` 4:1) over a
/// single `cave_vines` head (weighted `berries` 4:1 plus
/// `randomized_int` uniform `age` 17..=26), expressed
/// typed.
/// Provenance (unlike the tuple presets above, which
/// mirror deleted local loops): BDS
/// `cave_vine_feature.json` growing-plant numbers as
/// transcribed in `src/live48/vines.rs` — total height
/// weighted [1..13 w2, 1..2 w3, 1..7 w10], so the body
/// layer is that total minus the head cell; `age` is
/// the BDS draw itself, `Uniform(17, 26)`: each of
/// 17..=26 has probability 1/10 = 10%. Do not narrow
/// it to `Uniform(17, 25)` (that drops the 26 outcome
/// and wrongly gives each remaining age 1/9) and do
/// not fold 26 into 25 with a weighted list — the
/// preset carries the BDS 17..=26 draw as drawn. The
/// spill past the palette max folds back only at
/// stamp conversion (`age.min(25)` in
/// `live48::vines::cave_vine_placements_from_outcome`):
/// a drawn 26 stamps 25, so stamped 25 absorbs both
/// drawn outcomes (2/10 of heads) while each stamped
/// 17..=24 keeps 1/10 and no head ever stamps 26.
/// That stamped distribution is pinned by
/// `cave_vine_age_is_bds_uniform_17_to_26` below.
/// Live: `src/live48/vines.rs:827` `cave_vine_output`
/// runs this preset, called from
/// `src/worldgen.rs:4762`. Pinned call
/// shape (byte-identical JSON, test below):
/// [`horizon_block_column_provider_cells_in`] with
/// `&CAVE_VINE_LAYERS`, [`ColumnDirection::Down`],
/// `AllowedPlacement::MatchingBlocks(&["air", "cave_air",
/// "void_air"])`, `prioritize_tip = true`, so truncation
/// shrinks the body and the head survives. Never run
/// its outcome through [`remap_preset_cells`] — that
/// rejects cave-vine names and would drop the
/// `berries`/`age` properties this preset exists to set.
pub(crate) const CAVE_VINE_LAYERS: [ProviderColumnLayer; 2] = [
    ProviderColumnLayer::new(
        HeightProvider::WeightedList(&[
            (HeightProvider::Uniform(0, 12), 2),
            (HeightProvider::Uniform(0, 1), 3),
            (HeightProvider::Uniform(0, 6), 10),
        ]),
        StateProvider::Weighted(&[
            (
                StateChoice::with_properties(
                    "cave_vines_plant",
                    &[("berries", "false")],
                ),
                4,
            ),
            (
                StateChoice::with_properties(
                    "cave_vines_plant",
                    &[("berries", "true")],
                ),
                1,
            ),
        ]),
    ),
    ProviderColumnLayer::new(
        HeightProvider::Constant(1),
        StateProvider::RandomizedInt {
            source: &StateProvider::Weighted(&[
                (
                    StateChoice::with_properties(
                        "cave_vines",
                        &[("berries", "false")],
                    ),
                    4,
                ),
                (
                    StateChoice::with_properties(
                        "cave_vines",
                        &[("berries", "true")],
                    ),
                    1,
                ),
            ]),
            property: "age",
            // BDS draw as drawn (preset doc): uniform
            // 17..=26, not narrowed to 25.
            values: HeightProvider::Uniform(17, 26),
        },
    ),
];

/// Weeping-vine tip `age` draw: uniform 23..=25, the
/// range Horizon's huge-fungus walk writes on the tip
/// (`crates/horizon-world/src/worldgen/fungus.rs`
/// `weeping_vines`: body `weeping_vines_plant` cells,
/// then one `weeping_vines` tip with
/// `next_int(random, 23, 25)`; pinned through the
/// fungus stamp in `src/features.rs`). Growth stops
/// at age 25, so a generated tip keeps 0..=2 growth
/// steps. Pinned by
/// `weeping_vine_body_tip_layers_and_age`.
const WEEPING_VINE_TIP_AGE: (i32, i32) = (23, 25);

/// Weeping-vine provider layers for a strand whose
/// BODY is `body_height` cells: `weeping_vines_plant`
/// body (no properties — the Java body form carries
/// none) over a single `weeping_vines` tip whose
/// `age` is a `randomized_int` uniform 23..=25 draw
/// ([`WEEPING_VINE_TIP_AGE`]). This is the shape the
/// tuple layer cannot express (supervisor defect,
/// 2026-12-16): the dimensions strand ran one
/// `ColumnLayer::new((goal + 2, goal + 2),
/// "weeping_vines")`, so every stamped cell was the
/// tip form with no age at all. Additive: the tuple
/// entry and its callers are untouched; the goal roll
/// (1..=5, 1/7 doubled — caller calibration in
/// `dimensions::weeping_vine_strand`, the vanilla
/// height provider is not in-repo) stays with the
/// caller, which passes the resulting total to
/// [`weeping_vines_cells`]. `body_height` must be in
/// `0..=MAX_LAYER_HEIGHT` (0 = tip alone); anything
/// else errors here, before any RNG draw, instead of
/// building a layer Horizon's decode would reject.
static WEEPING_VINE_TIP_SOURCE: StateProvider =
    StateProvider::Simple(StateChoice::with_properties(
        "weeping_vines",
        &[],
    ));

pub(crate) fn weeping_vine_layers(
    body_height: i32,
) -> Result<[ProviderColumnLayer; 2], String> {
    if !(0..=MAX_LAYER_HEIGHT).contains(&body_height) {
        return Err(format!(
            "weeping vine body height {body_height} \
             outside 0..={MAX_LAYER_HEIGHT}"
        ));
    }
    Ok([
        ProviderColumnLayer::new(
            HeightProvider::Constant(body_height),
            StateProvider::Simple(
                StateChoice::with_properties(
                    "weeping_vines_plant",
                    &[],
                ),
            ),
        ),
        ProviderColumnLayer::new(
            HeightProvider::Constant(1),
            StateProvider::RandomizedInt {
                source: &WEEPING_VINE_TIP_SOURCE,
                property: "age",
                values: HeightProvider::Uniform(
                    WEEPING_VINE_TIP_AGE.0,
                    WEEPING_VINE_TIP_AGE.1,
                ),
            },
        ),
    ])
}

/// Weeping-vine strand hanging Down into air, nether
/// bounds 0..=127: exactly `total_height` cells in
/// open air — `total_height - 1` `weeping_vines_plant`
/// body cells over one `weeping_vines` tip carrying
/// its drawn `age` 23..=25 — or fewer under
/// obstruction, always ending in the aged tip (never
/// a headless body, never a buried/second tip).
/// `total_height` is the caller's already-rolled goal
/// + 1 (the fungus walk stamps `goal` body cells plus
/// the tip); this preset rolls no height itself, so
/// the caller's goal distribution and RNG stream are
/// unchanged apart from the tip-age draw inside
/// Horizon's place. Invalid totals error before any
/// RNG draw.
///
/// Run shape: [`weeping_vine_layers`] with body =
/// `total_height` (one MORE than the stamped body),
/// `prioritize_tip = true`, then truncate to
/// `total_height` and promote the last body cell to
/// the tip, inheriting the drawn age — the twisting
/// scan compensation plus the kelp clip promotion.
/// The extra body cell absorbs the headroom rule
/// (module doc): a blocker one cell below the tip
/// truncates the scan to exactly `total_height` cells
/// (body shrunk first, tip survives) instead of
/// shortening the strand, a blocker at
/// `origin - k` (`1 <= k <= total_height`) truncates
/// to `k - 1` cells ending in the tip (the fungus
/// walk's early tip when the cell below is not air;
/// `k = 1` stamps nothing, `k = 2` the tip alone at
/// the origin), and open air writes `total_height + 1`
/// cells of which the promotion folds the last two
/// into the single stamped tip. Do not cap the
/// outcome again at the caller.
///
/// INTEGRATOR CONTRACT (wired:
/// `dimensions::weeping_vine_strand` runs this
/// preset). Keep the goal roll and origin
/// `(x, hat_y - 1, z)` and this preset at
/// `total_height = goal + 1`, same legacy stream
/// (`nether_legacy(rng)`), same terrain + overlay
/// read closure (it must cover the scan line
/// `origin - 1 ..= origin - (goal + 2)`), sea level
/// `NETHER_LAVA_LEVEL`, world seed `gen.seed`. Stamp
/// in write order, keeping the per-cell clip
/// (`py >= floor_y`, no overlay cell, terrain air):
/// body cells as `minecraft:weeping_vines` with
/// `weeping_vines_age` 0 (the structures plant-form
/// mapping), the tip as `minecraft:weeping_vines`
/// with `weeping_vines_age` = its `age` property —
/// via `dim_put_states`, since the name-only
/// `dim_put` would drop the age to the default state
/// (the defect this preset exists to fix). If the
/// clip cuts the tip, stamp the last kept cell as
/// the tip with that age instead of leaving a
/// headless body. Never run the outcome through
/// [`remap_preset_cells`] — it rejects weeping-vine
/// names. On `Err` stamp nothing, as
/// `stamp_nether_column` does. The twisting-vine and
/// basalt-pillar calls are untouched.
pub(crate) fn weeping_vines_cells(
    total_height: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    if !(1..=MAX_LAYER_HEIGHT).contains(&total_height) {
        return Err(format!(
            "weeping vine total height {total_height} \
             outside 1..={MAX_LAYER_HEIGHT}"
        ));
    }
    // Body = total (preset doc): the extra body cell
    // is the headroom-scan compensation, folded back
    // by the truncate + promote below.
    let layers = weeping_vine_layers(
        scan_compensated_height(total_height) - 1,
    )?;
    let mut outcome =
        horizon_block_column_provider_cells_in(
            &layers,
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&["air"]),
            true,
            origin,
            rng,
            block,
            None,
            0,
            127,
            sea_level,
            world_seed,
        )?;
    if outcome.cells.len() > total_height as usize {
        // Open air: body `total_height` + tip. The tip
        // cell past the stamped end carries the drawn
        // age; promote the last body cell to the tip
        // with it (kelp promotion precedent), so the
        // strand is exactly `total_height` cells and
        // the age is never truncated away.
        let tip_age =
            outcome.cells.last().map(|c| c.properties.clone());
        outcome.cells.truncate(total_height as usize);
        if let (Some(age), Some(last)) =
            (tip_age, outcome.cells.last_mut())
        {
            if last.name == "weeping_vines_plant" {
                last.name = "weeping_vines";
                last.properties = age;
            }
        }
    }
    Ok(normalized(outcome))
}

/// Ceiling-gated weeping-vine strand: the
/// [`weeping_vines_cells`] preset behind the
/// [`weeping_vines_support_survives`] ceiling gate,
/// in one owner, so the body/tip/age provider shape
/// can never be stamped under an unknown ceiling by
/// a caller that forgot the separate gate. The
/// ceiling name is explicit -- the REAL terrain +
/// overlay name at `origin + 1` -- and is never read
/// back through `block`: the dimensions read closure
/// answers `minecraft:stone` for every occupied
/// overlay cell, so a fungus hat or an earlier
/// weeping cell above the origin would read as stone
/// and fail the gate it should pass. Unknown
/// ceilings fail closed: `None` (air / missing
/// snapshot / unknown overlay runtime id), an
/// unknown short or `minecraft:`-prefixed name,
/// explicit air, and every non-ceiling material
/// return an empty, unplaced outcome and draw no
/// RNG (the tip age is not drawn for a strand that
/// is never written), exactly like a blocker at
/// `origin - 1`. A known ceiling delegates
/// unchanged: `total_height - 1`
/// `weeping_vines_plant` body cells (no properties)
/// over one `weeping_vines` tip whose `age` is the
/// provider's uniform 23..=25 draw
/// ([`weeping_vine_layers`]). An invalid
/// `total_height` still errors before the gate and
/// before any RNG draw, preserving the preset's
/// input contract.
///
/// STATUS: LIVE, production-called from
/// `dimensions::weeping_vine_strand`, which passes
/// the real ceiling name here; its pre-roll
/// `weeping_vines_support_survives` check on that
/// same name keeps a rejected attempt drawing no
/// goal rolls, and this entry re-checks the name
/// as the stamp owner before any RNG draw.
pub(crate) fn weeping_vines_cells_under_ceiling(
    ceiling: Option<&str>,
    total_height: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    if !(1..=MAX_LAYER_HEIGHT).contains(&total_height) {
        return Err(format!(
            "weeping vine total height {total_height} \
             outside 1..={MAX_LAYER_HEIGHT}"
        ));
    }
    if !weeping_vines_support_survives(ceiling) {
        return Ok(HorizonFeatureOutcome {
            placed: false,
            cells: Vec::new(),
        });
    }
    weeping_vines_cells(
        total_height,
        origin,
        rng,
        block,
        sea_level,
        world_seed,
    )
}

#[cfg(all(test, feature = "g1-tests"))]
mod weeping_ceiling_gate_tests {
    use super::*;

    fn air(
        _x: i32,
        _y: i32,
        _z: i32,
    ) -> Option<&'static str> {
        None
    }

    #[test]
    fn provider_body_tip_age_and_unknown_ceiling() {
        // Provider pin at the source, the shape the
        // gated entry stamps: body
        // `weeping_vines_plant`, constant height, no
        // properties; tip `weeping_vines`, constant
        // 1, `randomized_int` age uniform 23..=25.
        // A regression to the single tip-form tuple
        // layer, an aged body, or a fixed/stripped
        // tip age fails here.
        assert_eq!(WEEPING_VINE_TIP_AGE, (23, 25));
        let layers = weeping_vine_layers(4).unwrap();
        assert_eq!(layers[0].height.bounds(), (4, 4));
        assert_eq!(layers[1].height.bounds(), (1, 1));
        assert!(matches!(
            layers[0].provider,
            StateProvider::Simple(StateChoice {
                block: "weeping_vines_plant",
                properties: []
            })
        ));
        let StateProvider::RandomizedInt {
            source,
            property,
            values,
        } = layers[1].provider
        else {
            panic!("weeping tip must randomize age");
        };
        assert_eq!(property, "age");
        assert_eq!(
            values,
            HeightProvider::Uniform(23, 25)
        );
        assert!(matches!(
            source,
            StateProvider::Simple(StateChoice {
                block: "weeping_vines",
                properties: []
            })
        ));

        // Unknown ceiling fails closed: missing
        // snapshot / unknown overlay id (`None`),
        // unknown short and prefixed names, explicit
        // air, sturdy-but-not-a-ceiling stone, and
        // malformed spellings all stamp nothing,
        // report unplaced, and draw no RNG -- never
        // a floating strand, never a tip age drawn
        // for a tip that is not written.
        for ceiling in [
            None,
            Some("unknown_block"),
            Some("minecraft:unknown_block"),
            Some("air"),
            Some("minecraft:air"),
            Some("stone"),
            Some("minecraft:stone"),
            Some("weeping_vines[age=25]"),
            Some("custom:netherrack"),
            Some(""),
        ] {
            let mut rng = LegacyRandom::new(42);
            let mut untouched = rng.clone();
            let out = weeping_vines_cells_under_ceiling(
                ceiling,
                5,
                (3, 100, 3),
                &mut rng,
                &air,
                31,
                7,
            )
            .unwrap();
            assert!(
                out.cells.is_empty(),
                "ceiling {ceiling:?}: {out:?}"
            );
            assert!(!out.placed, "ceiling {ceiling:?}");
            assert_eq!(
                rng.next_long(),
                untouched.next_long(),
                "ceiling {ceiling:?} drew RNG"
            );
        }

        // Known ceilings delegate to the preset
        // unchanged: terrain roof, fungus hat, and
        // own body above all stamp body plant cells
        // (no properties) over exactly one aged tip.
        for ceiling in [
            "netherrack",
            "minecraft:nether_wart_block",
            "weeping_vines_plant",
            "minecraft:weeping_vines",
        ] {
            let mut rng = LegacyRandom::new(42);
            let out = weeping_vines_cells_under_ceiling(
                Some(ceiling),
                5,
                (3, 100, 3),
                &mut rng,
                &air,
                31,
                7,
            )
            .unwrap();
            assert!(out.placed, "ceiling {ceiling}");
            assert_eq!(
                out.cells
                    .iter()
                    .map(|c| c.pos)
                    .collect::<Vec<_>>(),
                vec![
                    (3, 100, 3),
                    (3, 99, 3),
                    (3, 98, 3),
                    (3, 97, 3),
                    (3, 96, 3),
                ],
                "ceiling {ceiling}"
            );
            let (body, tip) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(
                body.iter().all(|c| {
                    c.name == "weeping_vines_plant"
                        && c.properties.is_empty()
                }),
                "ceiling {ceiling}: {body:?}"
            );
            assert_eq!(tip[0].name, "weeping_vines");
            assert!(
                matches!(
                    tip[0].properties.as_slice(),
                    [("age", "23" | "24" | "25")]
                ),
                "ceiling {ceiling}: tip {:?}",
                tip[0].properties
            );
        }

        // Invalid totals error before the gate, with
        // a known or an unknown ceiling alike, and
        // draw no RNG.
        for ceiling in [None, Some("netherrack")] {
            for bad in [0, MAX_LAYER_HEIGHT + 1] {
                let mut rng = LegacyRandom::new(99);
                let mut untouched = rng.clone();
                assert!(
                    weeping_vines_cells_under_ceiling(
                        ceiling,
                        bad,
                        (3, 100, 3),
                        &mut rng,
                        &air,
                        31,
                        7,
                    )
                    .is_err(),
                    "ceiling {ceiling:?} total {bad}"
                );
                assert_eq!(
                    rng.next_long(),
                    untouched.next_long(),
                    "ceiling {ceiling:?} total {bad} \
                     drew RNG"
                );
            }
        }
    }

    #[test]
    fn weeping_unknown_empty_ceiling_empty_no_rng_invalid_height_first(
    ) {
        // Ordering pin for the ceiling owner: an
        // unknown or empty ceiling is an empty,
        // unplaced outcome with no RNG draw and no
        // terrain read, but an invalid total height
        // is rejected FIRST -- it errors even under
        // an unknown/empty ceiling (never the empty
        // Ok the gate alone would return), also
        // with no RNG draw and no terrain read.
        let unread = |_x: i32, _y: i32, _z: i32| -> Option<
            &'static str,
        > {
            panic!("ceiling owner must not read terrain here")
        };
        let unknown = [
            None,
            Some(""),
            Some("minecraft:"),
            Some("unknown_block"),
            Some("minecraft:unknown_block"),
        ];
        for ceiling in unknown {
            let mut rng = LegacyRandom::new(42);
            let mut untouched = rng.clone();
            let out = weeping_vines_cells_under_ceiling(
                ceiling,
                1,
                (3, 100, 3),
                &mut rng,
                &unread,
                31,
                7,
            )
            .unwrap();
            assert!(!out.placed, "ceiling {ceiling:?}");
            assert!(
                out.cells.is_empty(),
                "ceiling {ceiling:?}: {out:?}"
            );
            assert_eq!(
                rng.next_long(),
                untouched.next_long(),
                "ceiling {ceiling:?} drew RNG"
            );
        }
        for ceiling in unknown
            .into_iter()
            .chain([Some("netherrack")])
        {
            for bad in [
                0,
                -1,
                i32::MIN,
                MAX_LAYER_HEIGHT + 1,
                i32::MAX,
            ] {
                let mut rng = LegacyRandom::new(99);
                let mut untouched = rng.clone();
                let err = weeping_vines_cells_under_ceiling(
                    ceiling,
                    bad,
                    (3, 100, 3),
                    &mut rng,
                    &unread,
                    31,
                    7,
                )
                .unwrap_err();
                assert_eq!(
                    err,
                    format!(
                        "weeping vine total height {bad} \
                         outside 1..={MAX_LAYER_HEIGHT}"
                    ),
                    "ceiling {ceiling:?} total {bad}: \
                     invalid height must error before \
                     the ceiling gate"
                );
                assert_eq!(
                    rng.next_long(),
                    untouched.next_long(),
                    "ceiling {ceiling:?} total {bad} \
                     drew RNG"
                );
            }
        }
    }

    #[test]
    fn weeping_prefixed_body_tip_collapse_keeps_age_provider() {
        // Combination pin the split pins miss: the
        // body layer collapsed to height 0, prefixed
        // ceiling spellings, and the total-1 strand
        // collapsed to the tip alone -- the tip must
        // still be the `randomized_int` age provider,
        // never a fixed/stripped age or a body cell
        // promoted without its draw.
        let layers = weeping_vine_layers(0).unwrap();
        assert_eq!(layers[0].height.bounds(), (0, 0));
        assert_eq!(layers[1].height.bounds(), (1, 1));
        assert!(matches!(
            layers[0].provider,
            StateProvider::Simple(StateChoice {
                block: "weeping_vines_plant",
                properties: []
            })
        ));
        let StateProvider::RandomizedInt {
            source,
            property,
            values,
        } = layers[1].provider
        else {
            panic!("collapsed weeping tip must randomize age");
        };
        assert_eq!(property, "age");
        assert_eq!(
            values,
            HeightProvider::Uniform(
                WEEPING_VINE_TIP_AGE.0,
                WEEPING_VINE_TIP_AGE.1,
            )
        );
        assert_eq!(WEEPING_VINE_TIP_AGE, (23, 25));
        assert!(matches!(
            source,
            StateProvider::Simple(StateChoice {
                block: "weeping_vines",
                properties: []
            })
        ));
        // Prefixed ids in the exact JSON, and the
        // prefixed/short allowed pair collapses to
        // one `minecraft:air` holder entry (never a
        // doubled `minecraft:minecraft:` id).
        let json = block_column_provider_json(
            &layers,
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&[
                "minecraft:air",
                "air",
            ]),
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":0,\"provider\":{\
             \"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\
             \"minecraft:weeping_vines_plant\"}}},\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\
             \"source\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:weeping_vines\"}},\
             \"property\":\"age\",\"values\":{\
             \"type\":\"minecraft:uniform\",\
             \"min_inclusive\":23,\
             \"max_inclusive\":25}}}],\
             \"direction\":\"down\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\
             \"blocks\":[\"minecraft:air\"]},\
             \"prioritize_tip\":true}"
        );

        // Prefixed/short body and tip ceilings are
        // one gate: at total 1 every spelling
        // collapses to exactly the same single aged
        // tip (short name out, one age draw, same
        // RNG residue), never a headless body cell.
        let mut want: Option<(
            Vec<(
                (i32, i32, i32),
                String,
                Vec<(String, String)>,
            )>,
            i64,
        )> = None;
        for ceiling in [
            "weeping_vines_plant",
            "minecraft:weeping_vines_plant",
            "weeping_vines",
            "minecraft:weeping_vines",
        ] {
            let mut rng = LegacyRandom::new(42);
            let out = weeping_vines_cells_under_ceiling(
                Some(ceiling),
                1,
                (3, 100, 3),
                &mut rng,
                &air,
                31,
                7,
            )
            .unwrap();
            assert!(out.placed, "ceiling {ceiling}");
            assert_eq!(out.cells.len(), 1, "ceiling {ceiling}");
            assert_eq!(out.cells[0].pos, (3, 100, 3));
            assert_eq!(out.cells[0].name, "weeping_vines");
            assert!(
                matches!(
                    out.cells[0].properties.as_slice(),
                    [("age", "23" | "24" | "25")]
                ),
                "ceiling {ceiling}: tip {:?}",
                out.cells[0].properties
            );
            let got = (
                out.cells
                    .iter()
                    .map(|c| {
                        (
                            c.pos,
                            c.name.to_string(),
                            c.properties
                                .iter()
                                .map(|(k, v)| {
                                    (
                                        k.to_string(),
                                        v.to_string(),
                                    )
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect::<Vec<_>>(),
                rng.next_long(),
            );
            match &want {
                None => want = Some(got),
                Some(want) => assert_eq!(
                    &got, want,
                    "ceiling {ceiling} must match the \
                     short-spelling collapse exactly"
                ),
            }
        }

        // One past the collapse, a prefixed body
        // ceiling still stamps body-then-tip: one
        // property-less plant cell over the aged tip.
        let mut rng = LegacyRandom::new(42);
        let out = weeping_vines_cells_under_ceiling(
            Some("minecraft:weeping_vines_plant"),
            2,
            (3, 100, 3),
            &mut rng,
            &air,
            31,
            7,
        )
        .unwrap();
        assert!(out.placed);
        assert_eq!(out.cells.len(), 2);
        assert_eq!(out.cells[0].pos, (3, 100, 3));
        assert_eq!(out.cells[0].name, "weeping_vines_plant");
        assert!(out.cells[0].properties.is_empty());
        assert_eq!(out.cells[1].pos, (3, 99, 3));
        assert_eq!(out.cells[1].name, "weeping_vines");
        assert!(matches!(
            out.cells[1].properties.as_slice(),
            [("age", "23" | "24" | "25")]
        ));

        // Over-prefixed / foreign / stated spellings
        // do not collapse into a valid ceiling:
        // nothing stamps and no age is drawn.
        for ceiling in [
            "minecraft:minecraft:weeping_vines_plant",
            "custom:weeping_vines",
            "minecraft:weeping_vines_plant[age=0]",
        ] {
            let mut rng = LegacyRandom::new(42);
            let mut untouched = rng.clone();
            let out = weeping_vines_cells_under_ceiling(
                Some(ceiling),
                1,
                (3, 100, 3),
                &mut rng,
                &air,
                31,
                7,
            )
            .unwrap();
            assert!(!out.placed, "ceiling {ceiling}");
            assert!(out.cells.is_empty(), "ceiling {ceiling}");
            assert_eq!(
                rng.next_long(),
                untouched.next_long(),
                "ceiling {ceiling} drew RNG"
            );
        }
    }

    #[test]
    fn weeping_rejected_ceiling_zero_rng_stream_composition(
    ) {
        // Stream-composition pin: the pins above
        // prove one rejected ceiling draws no RNG
        // (next_long residue), but production runs
        // many rejected attempts on one stream
        // before a strand stamps, so a per-attempt
        // draw too small to see in one residue --
        // or one hiding in a ceiling class those
        // pins never present (fluids, fire, other
        // vines, roots / fungus / sprouts /
        // mushrooms, leaves) -- would shift every
        // later goal / tip-age roll. Ninety-nine
        // rejections per seed (every rejected
        // class, totals cycling 1 / 5 / max, unread
        // terrain) must leave the stream exactly
        // where it started: the valid strand after
        // them equals the same strand on a fresh
        // stream, cells, tip age, and residue.
        let unread = |_x: i32, _y: i32, _z: i32| -> Option<
            &'static str,
        > {
            panic!("rejected ceiling must not read terrain")
        };
        let rejected = [
            None,
            Some(""),
            Some("minecraft:"),
            Some("air"),
            Some("minecraft:air"),
            Some("cave_air"),
            Some("void_air"),
            Some("lava"),
            Some("minecraft:lava"),
            Some("water"),
            Some("fire"),
            Some("soul_fire"),
            Some("twisting_vines"),
            Some("twisting_vines_plant"),
            Some("cave_vines"),
            Some("cave_vines_plant"),
            Some("crimson_roots"),
            Some("warped_roots"),
            Some("crimson_fungus"),
            Some("warped_fungus"),
            Some("nether_sprouts"),
            Some("brown_mushroom"),
            Some("red_mushroom"),
            Some("oak_leaves"),
            Some("stone"),
            Some("minecraft:stone"),
            Some("dirt"),
            Some("unknown_block"),
            Some("custom:netherrack"),
            Some("minecraft:minecraft:netherrack"),
            Some("netherrack[age=0]"),
            Some("NETHERRACK"),
            Some(" netherrack"),
        ];
        let snap = |out: &HorizonFeatureOutcome| {
            (
                out.placed,
                out.cells
                    .iter()
                    .map(|c| {
                        (
                            c.pos,
                            c.name.to_string(),
                            c.properties
                                .iter()
                                .map(|(k, v)| {
                                    (
                                        k.to_string(),
                                        v.to_string(),
                                    )
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        for seed in [0_i64, 42, -1] {
            let mut rng = LegacyRandom::new(seed);
            for round in 0..3_i32 {
                for (i, ceiling) in
                    rejected.iter().enumerate()
                {
                    let total = [
                        1,
                        5,
                        MAX_LAYER_HEIGHT,
                    ][(round as usize + i) % 3];
                    let out =
                        weeping_vines_cells_under_ceiling(
                            *ceiling,
                            total,
                            (3 + round, 100, 3),
                            &mut rng,
                            &unread,
                            31,
                            7,
                        )
                        .unwrap();
                    assert!(
                        !out.placed,
                        "seed {seed} ceiling {ceiling:?}"
                    );
                    assert!(
                        out.cells.is_empty(),
                        "seed {seed} ceiling {ceiling:?}: \
                         {out:?}"
                    );
                }
            }
            let mut fresh = LegacyRandom::new(seed);
            let want = weeping_vines_cells_under_ceiling(
                Some("netherrack"),
                5,
                (3, 100, 3),
                &mut fresh,
                &air,
                31,
                7,
            )
            .unwrap();
            let got = weeping_vines_cells_under_ceiling(
                Some("netherrack"),
                5,
                (3, 100, 3),
                &mut rng,
                &air,
                31,
                7,
            )
            .unwrap();
            assert!(got.placed, "seed {seed}");
            assert_eq!(
                snap(&got),
                snap(&want),
                "seed {seed}: rejected ceilings shifted \
                 the strand"
            );
            assert_eq!(
                rng.next_long(),
                fresh.next_long(),
                "seed {seed}: rejected ceilings drew RNG"
            );
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;

    fn air(_x: i32, _y: i32, _z: i32) -> Option<&'static str> {
        None
    }

    fn positions(
        outcome: &HorizonFeatureOutcome,
    ) -> Vec<(i32, i32, i32)> {
        outcome.cells.iter().map(|c| c.pos).collect()
    }

    #[test]
    fn json_shape_matches_vendored_decode_fields() {
        let json = block_column_json(
            &[
                ColumnLayer::new((1, 1), "dripstone_block"),
                ColumnLayer::with_properties(
                    (1, 2),
                    "pointed_dripstone",
                    &[("vertical_direction", "up")],
                ),
            ],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air", "cave_air"]),
            true,
        )
        .unwrap();
        // Byte-exact, not substring: layer order,
        // constant-vs-uniform height encoding, property
        // placement, and allowed-block order are all
        // decode-visible, so a builder drift that keeps
        // every substring but reorders or re-nests a
        // field must fail here.
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:simple\",\"state\":{\
             \"id\":\"minecraft:dripstone_block\"}}},\
             {\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":1,\"max_inclusive\":2},\
             \"provider\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:pointed_dripstone\",\
             \"properties\":{\"vertical_direction\":\"up\"}}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\"blocks\":[\
             \"minecraft:air\",\"minecraft:cave_air\"]},\
             \"prioritize_tip\":true}"
        );
    }

    #[test]
    fn unobstructed_column_writes_from_origin_up() {
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap();
        assert!(outcome.placed);
        assert_eq!(
            positions(&outcome),
            vec![(0, 64, 0), (0, 65, 0), (0, 66, 0)]
        );
        assert!(outcome.cells.iter().all(|c| c.name == "stone"));
    }

    #[test]
    fn zero_total_height_places_nothing() {
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((0, 0), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap();
        assert!(!outcome.placed);
        assert!(outcome.cells.is_empty());

        // Zero-height layers beside positive ones emit
        // no cell and shift nothing: the surviving
        // layers keep their order and pack from the
        // origin with no gap where a zero layer sat
        // (base, middle, and tip positions all pinned).
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[
                ColumnLayer::new((0, 0), "stone"),
                ColumnLayer::new((2, 2), "dirt"),
                ColumnLayer::new((0, 0), "cobblestone"),
                ColumnLayer::new((1, 1), "gravel"),
            ],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (5, 64, -3),
            &mut rng,
            air,
        )
        .unwrap();
        assert!(outcome.placed);
        assert_eq!(
            positions(&outcome),
            vec![(5, 64, -3), (5, 65, -3), (5, 66, -3)]
        );
        assert_eq!(
            outcome
                .cells
                .iter()
                .map(|c| c.name)
                .collect::<Vec<_>>(),
            vec!["dirt", "dirt", "gravel"]
        );

        // Several zero layers still total zero.
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[
                ColumnLayer::new((0, 0), "stone"),
                ColumnLayer::new((0, 0), "dirt"),
            ],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap();
        assert!(!outcome.placed);
        assert!(outcome.cells.is_empty());
    }

    #[test]
    fn obstruction_scan_starts_above_origin() {
        // Vendored quirk: the scan tests origin+1..=origin+total,
        // so a blocker at origin+2 truncates a height-3 column
        // to the single origin cell, and a blocker AT the
        // origin never truncates at all.
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (0, 64, 0),
            &mut rng,
            |_x, y, _z| (y == 66).then_some("stone"),
        )
        .unwrap();
        assert!(outcome.placed);
        assert_eq!(positions(&outcome), vec![(0, 64, 0)]);

        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (0, 64, 0),
            &mut rng,
            |_x, y, _z| (y == 64).then_some("stone"),
        )
        .unwrap();
        assert_eq!(positions(&outcome).len(), 3);
    }

    #[test]
    fn prioritize_tip_shrinks_first_layers() {
        // Layers 2+2, blocker at origin+3 truncates total 4
        // to 2: prioritize_tip keeps the tip layer whole,
        // otherwise the base layer survives.
        let layers = [
            ColumnLayer::new((2, 2), "stone"),
            ColumnLayer::new((2, 2), "cobblestone"),
        ];
        let blocked = |_x: i32, y: i32, _z: i32| {
            (y == 67).then_some("stone")
        };
        let mut rng = LegacyRandom::new(7);
        let tip = horizon_block_column_cells(
            &layers,
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            true,
            (0, 64, 0),
            &mut rng,
            blocked,
        )
        .unwrap();
        assert_eq!(positions(&tip), vec![(0, 64, 0), (0, 65, 0)]);
        assert!(tip.cells.iter().all(|c| c.name == "cobblestone"));

        let mut rng = LegacyRandom::new(7);
        let base = horizon_block_column_cells(
            &layers,
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (0, 64, 0),
            &mut rng,
            blocked,
        )
        .unwrap();
        assert_eq!(positions(&base), vec![(0, 64, 0), (0, 65, 0)]);
        assert!(base.cells.iter().all(|c| c.name == "stone"));

        // Partial shrink: blocker at origin+4 truncates
        // total 4 to 3, cutting ONE cell. prioritize_tip
        // takes it from the base layer (1 stone under the
        // whole 2-cell tip); otherwise the tip layer
        // loses it (whole base, 1 cobblestone). A
        // regression that only shrinks whole layers, or
        // shrinks from the wrong end, fails the exact
        // name order even though the count stays 3.
        let blocked = |_x: i32, y: i32, _z: i32| {
            (y == 68).then_some("stone")
        };
        for (prioritize_tip, names) in [
            (true, ["stone", "cobblestone", "cobblestone"]),
            (false, ["stone", "stone", "cobblestone"]),
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = horizon_block_column_cells(
                &layers,
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                prioritize_tip,
                (0, 64, 0),
                &mut rng,
                blocked,
            )
            .unwrap();
            assert_eq!(
                positions(&out),
                vec![(0, 64, 0), (0, 65, 0), (0, 66, 0)],
                "prioritize_tip={prioritize_tip}"
            );
            assert_eq!(
                out.cells.iter().map(|c| c.name)
                    .collect::<Vec<_>>(),
                names,
                "prioritize_tip={prioritize_tip}"
            );
        }

        // Down mirror: the tip is the LAST layer at the
        // far (lowest) end, so prioritize_tip still
        // shrinks the first layers — a direction-aware
        // shrink that protected the origin end instead
        // would pass every up case above and invert
        // these. Blocker at origin-3 truncates 4 to 2;
        // at origin-4, to 3 (kept = |offset| - 1, as
        // pinned by the down scan cases below).
        for (blocker_y, tip_names, base_names) in [
            (37, &["cobblestone", "cobblestone"][..],
             &["stone", "stone"][..]),
            (36, &["stone", "cobblestone", "cobblestone"][..],
             &["stone", "stone", "cobblestone"][..]),
        ] {
            for (prioritize_tip, names) in
                [(true, tip_names), (false, base_names)]
            {
                let mut rng = LegacyRandom::new(7);
                let out = horizon_block_column_cells(
                    &layers,
                    ColumnDirection::Down,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    prioritize_tip,
                    (0, 40, 0),
                    &mut rng,
                    |_x, y, _z| {
                        (y == blocker_y).then_some("stone")
                    },
                )
                .unwrap();
                assert_eq!(
                    positions(&out),
                    (0..names.len() as i32)
                        .map(|dy| (0, 40 - dy, 0))
                        .collect::<Vec<_>>(),
                    "blocker_y={blocker_y} \
                     prioritize_tip={prioritize_tip}"
                );
                assert_eq!(
                    out.cells.iter().map(|c| c.name)
                        .collect::<Vec<_>>(),
                    names,
                    "blocker_y={blocker_y} \
                     prioritize_tip={prioritize_tip}"
                );
            }
        }
    }

    #[test]
    fn down_column_hangs_from_origin() {
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::with_properties(
                (2, 2),
                "pointed_dripstone",
                &[
                    ("thickness", "tip"),
                    ("vertical_direction", "down"),
                ],
            )],
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&["air", "cave_air"]),
            false,
            (5, 40, 5),
            &mut rng,
            air,
        )
        .unwrap();
        assert_eq!(positions(&outcome), vec![(5, 40, 5), (5, 39, 5)]);
        assert!(outcome.cells.iter().all(|c| {
            c.name == "pointed_dripstone"
                && c.properties
                    .contains(&("vertical_direction", "down"))
        }));
        // Obstruction scan follows the step sign: it
        // tests origin-1..=origin-total, so a blocker
        // one below the origin truncates the whole
        // column away, one at origin-2 keeps only the
        // origin cell, and a blocker AT the origin is
        // never scanned. A sign flip in the scan (the
        // up-column offsets reused verbatim) passes
        // the unobstructed case above and fails these.
        for (blocker_y, expected) in [
            (39, Vec::new()),
            (38, vec![(5, 40, 5)]),
            (40, vec![(5, 40, 5), (5, 39, 5), (5, 38, 5)]),
        ] {
            let mut rng = LegacyRandom::new(42);
            let outcome = horizon_block_column_cells(
                &[ColumnLayer::new((3, 3), "stone")],
                ColumnDirection::Down,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                (5, 40, 5),
                &mut rng,
                |_x, y, _z| (y == blocker_y).then_some("stone"),
            )
            .unwrap();
            assert_eq!(outcome.placed, !expected.is_empty());
            assert_eq!(
                positions(&outcome),
                expected,
                "blocker_y={blocker_y}"
            );
        }
    }

    #[test]
    fn sampled_height_stays_in_range_and_is_deterministic() {
        let run = |seed: i64| {
            let mut rng = LegacyRandom::new(seed);
            let outcome = horizon_block_column_cells(
                &[ColumnLayer::new((1, 6), "kelp")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["water"]),
                false,
                (0, 50, 0),
                &mut rng,
                |_x, _y, _z| Some("water"),
            )
            .unwrap();
            (outcome, rng.next_long())
        };
        // Range alone would pass a regression to a
        // constant height inside 1..=6 (e.g. sampling
        // collapsed to the midpoint): every height in
        // the uniform range must actually occur, cells
        // must pack contiguously from the origin with
        // the layer name, and the post-call RNG stream
        // must be seed-deterministic (an extra hidden
        // draw shifts every later feature).
        let mut seen = [false; 7];
        for seed in 0..512 {
            let (outcome, stream) = run(seed);
            assert!(outcome.placed, "seed {seed}");
            assert!(
                (1..=6).contains(&outcome.cells.len()),
                "seed {seed}"
            );
            seen[outcome.cells.len()] = true;
            assert_eq!(
                positions(&outcome),
                (0..outcome.cells.len() as i32)
                    .map(|dy| (0, 50 + dy, 0))
                    .collect::<Vec<_>>(),
                "seed {seed}: contiguous from origin"
            );
            assert!(
                outcome
                    .cells
                    .iter()
                    .all(|c| c.name == "kelp"),
                "seed {seed}"
            );
            let (again, again_stream) = run(seed);
            assert_eq!(
                positions(&outcome),
                positions(&again),
                "seed {seed}: same seed, same column"
            );
            assert_eq!(
                stream, again_stream,
                "seed {seed}: same seed, same RNG stream"
            );
        }
        assert!(
            seen[1..].iter().all(|&s| s),
            "every height 1..=6 must occur: {seen:?}"
        );
    }

    #[test]
    fn invalid_inputs_error_before_any_rng_draw() {
        let bad: &[&[ColumnLayer]] = &[
            &[],
            &[ColumnLayer::new((-1, 2), "stone")],
            &[ColumnLayer::new((3, 2), "stone")],
            &[ColumnLayer::new((0, MAX_LAYER_HEIGHT + 1), "stone")],
            &[ColumnLayer::new((1, 1), "stone\"},{\"x\":\"")],
            &[ColumnLayer::with_properties(
                (1, 1),
                "stone",
                &[("axis", "y\"}")],
            )],
            // Duplicate property keys would emit duplicate
            // JSON keys (serde last-wins, silently dropping
            // the first); validation must reject them.
            &[ColumnLayer::with_properties(
                (1, 1),
                "pointed_dripstone",
                &[
                    ("thickness", "tip"),
                    ("thickness", "base"),
                ],
            )],
        ];
        for layers in bad {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            assert!(horizon_block_column_cells(
                layers,
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
                (0, 64, 0),
                &mut rng,
                air,
            )
            .is_err());
            assert_eq!(rng.next_long(), untouched.next_long());
        }
        assert!(block_column_json(
            &[ColumnLayer::new((1, 1), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&[]),
            false,
        )
        .is_err());
        // The empty allowed list must also reject on
        // the placement path before any RNG draw or
        // world read (the JSON assert above has
        // neither): validation runs inside
        // `block_column_json`, ahead of the Horizon
        // call, so a reorder that sampled first would
        // shift every later feature's stream.
        let mut rng = LegacyRandom::new(99);
        let mut untouched = rng.clone();
        let reads = std::cell::Cell::new(0);
        assert!(horizon_block_column_cells(
            &[ColumnLayer::new((1, 6), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&[]),
            false,
            (0, 64, 0),
            &mut rng,
            |_x, _y, _z| {
                reads.set(reads.get() + 1);
                None
            },
        )
        .is_err());
        assert_eq!(reads.get(), 0);
        assert_eq!(rng.next_long(), untouched.next_long());
    }

    #[test]
    fn block_outside_palette_errors_from_horizon_decode() {
        let mut rng = LegacyRandom::new(42);
        let err = horizon_block_column_cells(
            &[ColumnLayer::new((1, 1), "nonexistent_block_xyz")],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn true_placement_never_truncates_replaceable_does() {
        // `minecraft:true` ignores even a solid scan cell;
        // `minecraft:replaceable` passes air (palette
        // VEG_REPLACEABLE) and truncates at stone.
        let solid = |_x: i32, y: i32, _z: i32| {
            (y == 65).then_some("stone")
        };
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
            (0, 64, 0),
            &mut rng,
            solid,
        )
        .unwrap();
        assert_eq!(positions(&outcome).len(), 3);

        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::Replaceable,
            false,
            (0, 64, 0),
            &mut rng,
            solid,
        )
        .unwrap();
        // Vendored scan: blocker at origin+1 is index 0, so
        // truncate(.., allowed = 0) removes the origin too.
        assert!(positions(&outcome).is_empty());

        // One cell higher (origin+2, index 1) truncates to
        // exactly the origin cell.
        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::Replaceable,
            false,
            (0, 64, 0),
            &mut rng,
            |_x, y, _z| (y == 66).then_some("stone"),
        )
        .unwrap();
        assert_eq!(positions(&outcome), vec![(0, 64, 0)]);

        let mut rng = LegacyRandom::new(42);
        let outcome = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "stone")],
            ColumnDirection::Up,
            AllowedPlacement::Replaceable,
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap();
        assert_eq!(positions(&outcome).len(), 3);
    }

    #[test]
    fn horizontal_column_advances_by_direction_step() {
        // All four horizontal steps through the real
        // decode+place path (not just `step()`), plus
        // the obstruction scan along the step: blocker
        // at origin+step truncates to nothing, at
        // origin+2*step to the origin cell only. An
        // axis/sign mix-up in either the write cursor
        // or the scan fails the exact positions. The
        // expected run is also written out literally
        // per direction (not only derived from the
        // step tuple via `at`), and the derived run
        // is asserted against that literal before use:
        // editing a step tuple to a swapped axis/sign
        // without rewriting the literal 3-cell run
        // from origin (5, 64, 5) fails here instead of
        // moving blocker and expectation together.
        for (direction, step, literal_run) in [
            (
                ColumnDirection::North,
                (0, 0, -1),
                [(5, 64, 5), (5, 64, 4), (5, 64, 3)],
            ),
            (
                ColumnDirection::South,
                (0, 0, 1),
                [(5, 64, 5), (5, 64, 6), (5, 64, 7)],
            ),
            (
                ColumnDirection::West,
                (-1, 0, 0),
                [(5, 64, 5), (4, 64, 5), (3, 64, 5)],
            ),
            (
                ColumnDirection::East,
                (1, 0, 0),
                [(5, 64, 5), (6, 64, 5), (7, 64, 5)],
            ),
        ] {
            assert_eq!(
                direction.step(),
                [step.0, step.1, step.2],
                "{direction:?} step"
            );
            let at = |n: i32| {
                (5 + step.0 * n, 64 + step.1 * n, 5 + step.2 * n)
            };
            assert_eq!(
                (0..3).map(at).collect::<Vec<_>>(),
                literal_run,
                "{direction:?} literal run"
            );
            let mut rng = LegacyRandom::new(42);
            let outcome = horizon_block_column_cells(
                &[ColumnLayer::new((3, 3), "stone")],
                direction,
                AllowedPlacement::True,
                false,
                (5, 64, 5),
                &mut rng,
                air,
            )
            .unwrap();
            assert_eq!(
                positions(&outcome),
                literal_run,
                "{direction:?} unobstructed"
            );
            for (blocker, expected) in [
                (literal_run[1], Vec::new()),
                (literal_run[2], vec![literal_run[0]]),
            ]
            {
                let mut rng = LegacyRandom::new(42);
                let outcome = horizon_block_column_cells(
                    &[ColumnLayer::new((3, 3), "stone")],
                    direction,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    false,
                    (5, 64, 5),
                    &mut rng,
                    move |x, y, z| {
                        ((x, y, z) == blocker)
                            .then_some("stone")
                    },
                )
                .unwrap();
                assert_eq!(
                    outcome.placed,
                    !expected.is_empty(),
                    "{direction:?} blocker at {blocker:?}"
                );
                assert_eq!(
                    positions(&outcome),
                    expected,
                    "{direction:?} blocker at {blocker:?}"
                );
            }
        }
    }

    #[test]
    fn horizontal_decode_step_scan_compensated_literal() {
        // Combined pin, literal expectations only: the
        // all-direction compensation test derives its
        // positions from `direction.step()`, so a
        // swapped horizontal step would move blocker
        // and expectation together and still pass.
        // Here decode name, JSON `direction`, `step()`
        // and the scan-compensated run must all agree
        // with the written-out axis/sign per direction.
        // The table also writes out, per direction, the
        // exact JSON field, the full 4-cell run from
        // origin (10, 64, 10), the origin + step cell
        // and the perpendicular/opposite cells, and the
        // derived `at`/off-axis helpers below are
        // asserted against those literals before the
        // cases use them: editing the step tuple (or
        // `step()`) to a swapped axis/sign without also
        // rewriting every literal coordinate fails here,
        // instead of moving blocker and expectation
        // together.
        // Goal 3 => compensated run height 4: open air
        // and a blocker past the scan (k = 5) write the
        // extra cell, a blocker one past the tip
        // (k = goal + 1) keeps exactly the goal, at the
        // tip (k = goal) keeps goal - 1, and at
        // origin + step keeps nothing. Off-axis and
        // opposite blockers are never scanned.
        let goal = 3;
        let run = scan_compensated_height(goal);
        assert_eq!(run, 4);
        for (
            direction,
            name,
            step,
            json_direction,
            literal_run,
            literal_first,
            literal_off_axis,
        ) in [
            (
                ColumnDirection::North,
                "north",
                (0, 0, -1),
                "\"direction\":\"north\"",
                [(10, 64, 10), (10, 64, 9), (10, 64, 8),
                 (10, 64, 7)],
                (10, 64, 9),
                [(9, 64, 10), (10, 64, 11)],
            ),
            (
                ColumnDirection::South,
                "south",
                (0, 0, 1),
                "\"direction\":\"south\"",
                [(10, 64, 10), (10, 64, 11), (10, 64, 12),
                 (10, 64, 13)],
                (10, 64, 11),
                [(11, 64, 10), (10, 64, 9)],
            ),
            (
                ColumnDirection::West,
                "west",
                (-1, 0, 0),
                "\"direction\":\"west\"",
                [(10, 64, 10), (9, 64, 10), (8, 64, 10),
                 (7, 64, 10)],
                (9, 64, 10),
                [(10, 64, 11), (11, 64, 10)],
            ),
            (
                ColumnDirection::East,
                "east",
                (1, 0, 0),
                "\"direction\":\"east\"",
                [(10, 64, 10), (11, 64, 10), (12, 64, 10),
                 (13, 64, 10)],
                (11, 64, 10),
                [(10, 64, 9), (9, 64, 10)],
            ),
        ] {
            assert_eq!(direction.as_str(), name);
            assert_eq!(
                direction.step(),
                [step.0, step.1, step.2],
                "{direction:?} step"
            );
            let json = block_column_json(
                &[ColumnLayer::new((run, run), "stone")],
                direction,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
            )
            .unwrap();
            assert_eq!(
                json.matches("\"direction\":").count(),
                1,
                "{direction:?} {json}"
            );
            assert!(
                json.contains(json_direction),
                "{direction:?} {json}"
            );
            let origin = (10, 64, 10);
            let at = |n: i32| {
                (
                    origin.0 + step.0 * n,
                    origin.1 + step.1 * n,
                    origin.2 + step.2 * n,
                )
            };
            // Derived positions pinned to the literal
            // table before any case relies on them.
            assert_eq!(
                (0..run).map(at).collect::<Vec<_>>(),
                literal_run,
                "{direction:?} literal run"
            );
            assert_eq!(
                at(1),
                literal_first,
                "{direction:?} literal origin + step"
            );
            // Perpendicular (rotated step) and opposite
            // cells beside/behind the origin.
            let off_axis = [
                (origin.0 + step.2, 64, origin.2 - step.0),
                at(-1),
            ];
            assert_eq!(
                off_axis, literal_off_axis,
                "{direction:?} literal off-axis"
            );
            let cases: [(Option<(i32, i32, i32)>, usize); 7] = [
                (None, run as usize),
                (Some(at(goal + 2)), run as usize),
                (Some(at(goal + 1)), goal as usize),
                (Some(at(goal)), goal as usize - 1),
                (Some(at(1)), 0),
                (Some(off_axis[0]), run as usize),
                (Some(off_axis[1]), run as usize),
            ];
            for (blocker, want_len) in cases {
                let mut rng = LegacyRandom::new(42);
                let out = horizon_block_column_cells(
                    &[ColumnLayer::new((run, run), "stone")],
                    direction,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    false,
                    origin,
                    &mut rng,
                    move |x, y, z| {
                        (Some((x, y, z)) == blocker)
                            .then_some("stone")
                    },
                )
                .unwrap();
                assert_eq!(
                    out.placed,
                    want_len > 0,
                    "{direction:?} blocker {blocker:?}"
                );
                // Truncated runs are literal prefixes
                // of the written-out run, not re-derived
                // from the step tuple.
                assert_eq!(
                    positions(&out),
                    literal_run[..want_len].to_vec(),
                    "{direction:?} blocker {blocker:?}"
                );
                assert!(
                    out.cells
                        .iter()
                        .all(|c| c.name == "stone"),
                    "{direction:?} blocker {blocker:?}"
                );
            }
        }
    }

    #[test]
    fn caps_reject_runaway_columns_before_rng() {
        let many = vec![ColumnLayer::new((1, 1), "stone");
            MAX_LAYERS + 1];
        assert!(block_column_json(
            &many,
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .is_err());
        // Each layer within MAX_LAYER_HEIGHT, sum over cap.
        let tall = vec![
            ColumnLayer::new((0, MAX_LAYER_HEIGHT), "stone");
            (MAX_TOTAL_HEIGHT / MAX_LAYER_HEIGHT + 1) as usize
        ];
        assert!(block_column_json(
            &tall,
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .is_err());
        // Exact-cap boundaries still pass: an off-by-one
        // tightening (`>=` for `>`) would reject columns
        // the caps are documented to allow, and the
        // reject-only asserts above would not notice.
        let at_layer_cap =
            vec![ColumnLayer::new((1, 1), "stone");
                MAX_LAYERS];
        assert!(block_column_json(
            &at_layer_cap,
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .is_ok());
        // Layers each at MAX_LAYER_HEIGHT summing to
        // exactly MAX_TOTAL_HEIGHT (4096 = 8 * 512).
        let at_total_cap = vec![
            ColumnLayer::new((0, MAX_LAYER_HEIGHT), "stone");
            (MAX_TOTAL_HEIGHT / MAX_LAYER_HEIGHT) as usize
        ];
        assert!(block_column_json(
            &at_total_cap,
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .is_ok());
        // The cap must also fire on the placement path
        // before any RNG draw or world read: a rejected
        // column that still sampled heights would shift
        // every later feature's stream. The JSON asserts
        // above cannot catch that (no RNG involved).
        for layers in [&many, &tall] {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            let reads = std::cell::Cell::new(0);
            assert!(horizon_block_column_cells(
                layers,
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
                (0, 64, 0),
                &mut rng,
                |_x, _y, _z| {
                    reads.set(reads.get() + 1);
                    None
                },
            )
            .is_err());
            assert_eq!(reads.get(), 0);
            assert_eq!(rng.next_long(), untouched.next_long());
        }
    }

    #[test]
    fn direction_steps_match_horizon_normals() {
        assert_eq!(ColumnDirection::Up.step(), [0, 1, 0]);
        assert_eq!(ColumnDirection::Down.step(), [0, -1, 0]);
        assert_eq!(ColumnDirection::North.step(), [0, 0, -1]);
        assert_eq!(ColumnDirection::South.step(), [0, 0, 1]);
        assert_eq!(ColumnDirection::West.step(), [-1, 0, 0]);
        assert_eq!(ColumnDirection::East.step(), [1, 0, 0]);
        // JSON decode names for the horizontal pair are
        // pinned nowhere else (production tests cover
        // only down/up): a swapped north/south or
        // west/east name would decode to the opposite
        // normal while every step assert above passed.
        assert_eq!(ColumnDirection::North.as_str(), "north");
        assert_eq!(ColumnDirection::South.as_str(), "south");
        assert_eq!(ColumnDirection::West.as_str(), "west");
        assert_eq!(ColumnDirection::East.as_str(), "east");
        // Opposite directions negate componentwise, so
        // no two variants share a normal.
        for (a, b) in [
            (ColumnDirection::Up, ColumnDirection::Down),
            (ColumnDirection::North, ColumnDirection::South),
            (ColumnDirection::West, ColumnDirection::East),
        ] {
            assert_eq!(a.step().map(|v| -v), b.step());
        }
    }
    #[test]
    fn kelp_preset_range_clip_and_water_scan() {
        // Height provenance pinned at the source (see
        // `KELP_BODY_HEIGHT` doc): body uniform 0..=10
        // plus one tip = total uniform 1..=11, the
        // transcribed vanilla layering. A range-only
        // assert would pass a regression to a fixed or
        // narrowed height, so every total 1..=11 must
        // actually occur and none above 11. Origin
        // y=50, sea 63: the clip never binds (tallest
        // top is 60), so cell count is exactly the
        // sampled total.
        assert_eq!(KELP_BODY_HEIGHT, (0, 10));
        assert_eq!(KELP_TOTAL_HEIGHT, (1, 11));
        // Provider/cap separation pinned at the
        // source: the body layer is sized by the body
        // const (0..=10), the scan extent is the
        // provider total max (11, clearance above the
        // tip), and the caller snapshot top (+11) is a
        // scan-read contract covering that extent --
        // not a cap sizing or truncating the draw.
        assert_eq!(
            KELP_LAYERS[0].height.bounds(),
            KELP_BODY_HEIGHT
        );
        assert_eq!(KELP_SCAN_TOP_OFFSET, 11);
        assert_eq!(
            KELP_SCAN_TOP_OFFSET, KELP_TOTAL_HEIGHT.1
        );
        assert_eq!(KELP_CALLER_SNAPSHOT_TOP_OFFSET, 11);
        assert_eq!(
            KELP_CALLER_SNAPSHOT_TOP_OFFSET,
            KELP_SCAN_TOP_OFFSET
        );
        let mut seen_heights = [false; 12];
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 50, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            assert!(out.placed);
            assert!((1..=11).contains(&out.cells.len()));
            seen_heights[out.cells.len()] = true;
            // Body/head split at every height: all but
            // the tip are `kelp_plant`, the tip is the
            // single aged `kelp` head (full shape pinned
            // by `kelp_body_head_layers_and_age`).
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| c.name == "kelp_plant"
                && c.properties.is_empty()
                && c.pos.1 < 63));
            assert_eq!(head[0].name, "kelp");
            assert!(head[0].pos.1 < 63);
            // Contiguous column from the origin: the
            // count is one column height, not scattered
            // cells.
            let expected: Vec<(i32, i32, i32)> = (0
                ..out.cells.len() as i32)
                .map(|dy| (0, 50 + dy, 0))
                .collect();
            assert_eq!(positions(&out), expected);
        }
        assert_eq!(
            seen_heights,
            [false, true, true, true, true, true, true,
             true, true, true, true, true],
            "kelp totals 1..=11 all occur, none above"
        );
        // Obstruction is a cap that only shortens:
        // stone at origin+4 (y=54) leaves tall samples
        // at exactly 3 cells with the aged head at
        // the truncated tip, while the sampled
        // provider total above stays 1..=11.
        let mut saw_three = false;
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells(
                (0, 50, 0),
                63,
                &mut rng,
                |_, y, _| {
                    Some(if y == 54 { "stone" } else { "water" })
                },
            )
            .unwrap();
            assert!(
                out.cells.len() <= 3,
                "seed {seed}: blocker at origin+4"
            );
            assert_eq!(
                out.cells.last().unwrap().name, "kelp",
                "seed {seed}"
            );
            saw_three |= out.cells.len() == 3;
        }
        assert!(
            saw_three,
            "blocker at origin+4 must leave 3-cell columns"
        );
        // Sea-level clip: origin one below sea => 1 cell,
        // and it is the aged head (promoted if the clip
        // removed the drawn head), never a bare body;
        // origin at sea => nothing, placed recomputed.
        let mut rng = LegacyRandom::new(3);
        let out = kelp_cells((0, 62, 0), 63, &mut rng,
            |_, _, _| Some("water")).unwrap();
        assert_eq!(positions(&out), vec![(0, 62, 0)]);
        assert_eq!(out.cells[0].name, "kelp");
        assert!(matches!(out.cells[0].properties.as_slice(),
            [("age", _)]));
        let mut rng = LegacyRandom::new(3);
        let out = kelp_cells((0, 63, 0), 63, &mut rng,
            |_, _, _| Some("water")).unwrap();
        assert!(!out.placed && out.cells.is_empty());
        // Non-water at origin+1 truncates to zero cells
        // (vendored scan index 0; origin is not exempt).
        let mut rng = LegacyRandom::new(3);
        let out = kelp_cells((0, 50, 0), 63, &mut rng,
            |_, y, _| Some(if y == 51 { "stone" } else { "water" }))
            .unwrap();
        assert!(!out.placed && out.cells.is_empty());
        // Non-water at origin+2 truncates to the origin
        // cell only (sampled height 1 never scans it and
        // also writes exactly that cell), and
        // prioritize_tip makes that survivor the aged
        // head, not a body cell.
        let mut rng = LegacyRandom::new(3);
        let out = kelp_cells((0, 50, 0), 63, &mut rng,
            |_, y, _| Some(if y == 52 { "stone" } else { "water" }))
            .unwrap();
        assert!(out.placed);
        assert_eq!(positions(&out), vec![(0, 50, 0)]);
        assert_eq!(out.cells[0].name, "kelp");
        assert!(matches!(out.cells[0].properties.as_slice(),
            [("age", _)]));
        // Every origin above sits at x = z = 0, so a
        // column drifting off its origin x/z (or
        // mishandling a negative origin y) would pass:
        // pin an offset, below-zero origin — cells stay
        // contiguous at (7, -3) from y = -10, head tip.
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((7, -10, -3), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            assert!(out.placed);
            let expected: Vec<(i32, i32, i32)> = (0
                ..out.cells.len() as i32)
                .map(|dy| (7, -10 + dy, -3))
                .collect();
            assert_eq!(positions(&out), expected,
                "seed {seed}");
            assert_eq!(out.cells.last().unwrap().name, "kelp");
        }
    }

    #[test]
    fn kelp_body_head_layers_and_age() {
        // Provider shape pinned at the source: body
        // `kelp_plant` uniform 0..=10, head/tip `kelp`
        // constant 1 (vanilla total 1..=11) with
        // `randomized_int` age uniform 20..=23 — a
        // regression to the single head-only tuple layer
        // or a stripped/fixed age fails here even if
        // sampled cells happen to look plausible.
        assert_eq!(KELP_HEAD_AGE, (20, 23));
        assert_eq!(KELP_LAYERS[0].height.bounds(), (0, 10));
        assert_eq!(KELP_LAYERS[1].height.bounds(), (1, 1));
        assert!(matches!(
            KELP_LAYERS[0].provider,
            StateProvider::Simple(StateChoice {
                block: "kelp_plant",
                properties: []
            })
        ));
        let StateProvider::RandomizedInt {
            source,
            property,
            values,
        } = KELP_LAYERS[1].provider
        else {
            panic!("kelp head must randomize age");
        };
        assert_eq!(property, "age");
        assert_eq!(values, HeightProvider::Uniform(20, 23));
        assert!(matches!(
            source,
            StateProvider::Simple(StateChoice {
                block: "kelp",
                properties: []
            })
        ));
        // Exact JSON fed to Horizon decode/place.
        let json = block_column_provider_json(
            &KELP_LAYERS,
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["water", "air"]),
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0,\"max_inclusive\":10},\
             \"provider\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:kelp_plant\"}}},\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\
             \"source\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:kelp\"}},\
             \"property\":\"age\",\"values\":{\
             \"type\":\"minecraft:uniform\",\
             \"min_inclusive\":20,\"max_inclusive\":23}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\"blocks\":[\
             \"minecraft:water\",\"minecraft:air\"]},\
             \"prioritize_tip\":true}"
        );
        // Sampled columns: every age 20..=23 occurs, body
        // cells carry no properties, exactly one head
        // and it is the tip.
        let mut seen_ages = [false; 24];
        for seed in 0..512 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 50, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| {
                c.name == "kelp_plant"
                    && c.properties.is_empty()
            }));
            assert_eq!(head[0].name, "kelp");
            let [("age", age)] =
                head[0].properties.as_slice()
            else {
                panic!("kelp head properties {:?}",
                    head[0].properties);
            };
            let age: i32 = age.parse().unwrap();
            assert!((20..=23).contains(&age), "age {age}");
            seen_ages[age as usize] = true;
        }
        assert!(seen_ages[20..=23].iter().all(|&seen| seen),
            "kelp head ages 20..=23 all occur");
        // Clip promotion: origin 60, sea 63 — sampled
        // totals >= 4 write the head at/above sea
        // level; surviving cells must still end in one
        // aged head at y=62, never a headless body.
        let mut promoted = false;
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 60, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            assert!(!out.cells.is_empty());
            assert!(out.cells.iter().all(|c| c.pos.1 < 63));
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| {
                c.name == "kelp_plant"
                    && c.properties.is_empty()
            }));
            assert_eq!(head[0].name, "kelp",
                "seed {seed} headless after clip");
            assert!(matches!(
                head[0].properties.as_slice(),
                [("age", _)]
            ));
            promoted |= head[0].pos.1 == 62
                && out.cells.len() == 3;
        }
        assert!(promoted,
            "some seed clips to a promoted head at 62");
        // Remap: body and head both stamp Bedrock
        // `kelp`; only the head carries state, as
        // `kelp_age` with the drawn value preserved —
        // age is translated, never stripped.
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let raw = kelp_cells((0, 50, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            let drawn_age =
                raw.cells.last().unwrap().properties.clone();
            let out = remap_preset_cells(raw).unwrap();
            assert!(out.cells.iter()
                .all(|c| c.name == "kelp"));
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter()
                .all(|c| c.properties.is_empty()));
            assert_eq!(head[0].properties.len(), 1);
            assert_eq!(head[0].properties[0].0, "kelp_age");
            assert_eq!(head[0].properties[0].1,
                drawn_age[0].1);
        }
        // Strict remap: a head without age, a head age
        // outside 0..=25, and a body carrying properties
        // all error whole instead of stripping.
        let cell = |name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, 50, 0),
                name,
                properties,
            }
        };
        for bad in [
            vec![cell("kelp", vec![])],
            vec![cell("kelp", vec![("age", "26")])],
            vec![cell("kelp", vec![("age", "20"),
                ("berries", "true")])],
            vec![cell("kelp_plant", vec![("age", "20")])],
        ] {
            assert!(remap_preset_cells(HorizonFeatureOutcome {
                placed: true,
                cells: bad,
            })
            .is_err());
        }
        assert_eq!(bedrock_short_name("kelp_plant"),
            Some("kelp"));
        assert_eq!(bedrock_short_name("minecraft:kelp_plant"),
            Some("kelp"));
    }

    #[test]
    fn kelp_body_tip_height_distribution() {
        // Distribution, not just range: body uniform
        // 0..=10 (vanilla total 1..=11) with the tip
        // always the one aged head, head age uniform
        // 20..=23 preserved.
        // 1200 seeds => ~109 per body height and ~300
        // per age; the bands are wide enough for any
        // uniform draw order yet reject a fixed,
        // narrowed or biased-to-bottom provider.
        // Origin 50 / sea 63: no clip or truncation, so
        // cell count is the sampled total exactly.
        let mut body_counts = [0usize; 11];
        let mut age_counts = [0usize; 4];
        for seed in 0..1200 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 50, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            assert!((1..=11).contains(&out.cells.len()),
                "seed {seed}");
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| {
                c.name == "kelp_plant"
                    && c.properties.is_empty()
            }), "seed {seed}");
            assert_eq!(head[0].name, "kelp", "seed {seed}");
            body_counts[body.len()] += 1;
            let [("age", age)] =
                head[0].properties.as_slice()
            else {
                panic!("kelp head properties {:?}",
                    head[0].properties);
            };
            let age: usize = age.parse().unwrap();
            assert!((20..=23).contains(&age),
                "seed {seed} age {age}");
            age_counts[age - 20] += 1;
        }
        assert!(body_counts.iter().all(|&n| (70..=150).contains(&n)),
            "kelp body 0..=10 counts {body_counts:?}");
        assert!(age_counts.iter().all(|&n| (225..=375).contains(&n)),
            "kelp head age 20..=23 counts {age_counts:?}");
    }

    #[test]
    fn kelp_head_age_independent_of_body_height() {
        // Joint pin the marginal distribution above
        // cannot give: body height (uniform 0..=10) and
        // head age (uniform 20..=23) are separate draws,
        // so every (body, age) pair occurs at roughly
        // the product rate. A coupling that derived age
        // from the sampled height (or reused its draw)
        // could keep both marginals plausible while
        // leaving some pairs impossible and doubling
        // others; the per-cell band rejects that.
        // 4800 seeds => ~109 per joint cell; the wide
        // 60..=160 band is for any uniform draw order,
        // not a fitted count. Origin 50 / sea 63: no
        // clip or truncation, so body length is the
        // sampled body height exactly.
        let mut joint = [[0usize; 4]; 11];
        for seed in 0..4800 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 50, 0), 63, &mut rng,
                |_, _, _| Some("water")).unwrap();
            assert!((1..=11).contains(&out.cells.len()),
                "seed {seed}");
            let (body, head) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| {
                c.name == "kelp_plant"
                    && c.properties.is_empty()
            }), "seed {seed}");
            assert_eq!(head[0].name, "kelp", "seed {seed}");
            let [("age", age)] =
                head[0].properties.as_slice()
            else {
                panic!("seed {seed} kelp head properties {:?}",
                    head[0].properties);
            };
            let age: usize = age.parse().unwrap();
            assert!((20..=23).contains(&age),
                "seed {seed} age {age}");
            joint[body.len()][age - 20] += 1;
        }
        for (body_len, ages) in joint.iter().enumerate() {
            assert!(
                ages.iter()
                    .all(|&n| (60..=160).contains(&n)),
                "kelp body {body_len} head-age counts \
                 {ages:?}, joint {joint:?}"
            );
        }
        // Growth headroom the drawn range guarantees:
        // growth stops at age 25, so a generated head
        // always keeps 2..=5 steps -- never already
        // finished (25) and never freshly planted
        // (0..=19 would leave 6..=25 steps).
        assert_eq!(25 - KELP_HEAD_AGE.1, 2);
        assert_eq!(25 - KELP_HEAD_AGE.0, 5);
    }

    #[test]
    fn cactus_and_sugar_cane_preset_heights() {
        // Unified cactus height pinned at the source:
        // one shared uniform 1..=3 for desert AND
        // badlands (preset-height note). Range-only
        // asserts would pass a regression to fixed 2,
        // so every height must actually occur in each
        // biome, across seeds.
        assert_eq!(CACTUS_HEIGHT, (1, 3));
        let mut desert_heights = [false; 4];
        let mut badlands_heights = [false; 4];
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out = cactus_cells((1, 64, 1), &mut rng, air)
                .unwrap();
            assert!((1..=3).contains(&out.cells.len()));
            desert_heights[out.cells.len()] = true;
            let mut rng = LegacyRandom::new(seed);
            let out =
                badlands_cactus_cells((0, 64, 0), &mut rng, air)
                    .unwrap();
            assert!(
                (1..=3).contains(&out.cells.len()),
                "badlands height 1..=3, seed {seed}"
            );
            badlands_heights[out.cells.len()] = true;
        }
        assert_eq!(
            desert_heights,
            [false, true, true, true],
            "desert heights 1, 2 and 3 all occur"
        );
        assert_eq!(
            badlands_heights,
            [false, true, true, true],
            "badlands heights 1, 2 and 3 all occur"
        );
        // Sugar cane height gets the same pin cactus
        // has: the const itself, every height 1..=3
        // actually occurring (a regression to fixed 2
        // passes a range-only assert), and one
        // contiguous column from the origin.
        assert_eq!(SUGAR_CANE_HEIGHT, (1, 3));
        let mut cane_heights = [false; 4];
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out =
                sugar_cane_cells((2, 64, 2), &mut rng, air)
                    .unwrap();
            assert!(out.placed);
            assert!((1..=3).contains(&out.cells.len()));
            cane_heights[out.cells.len()] = true;
            assert!(out.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (2, 64 + i as i32, 2)
                        && c.name == "sugar_cane"
                        && c.properties.is_empty()
                }
            ));
        }
        assert_eq!(
            cane_heights,
            [false, true, true, true],
            "sugar cane heights 1, 2 and 3 all occur"
        );
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = cactus_cells((1, 64, 1), &mut rng, air)
                .unwrap();
            assert!((1..=3).contains(&out.cells.len()));
            // Desert contiguity/property shape: sugar
            // cane pins both above, desert cactus pinned
            // only the name — a scattered column or a
            // stray state property would pass.
            assert!(out.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (1, 64 + i as i32, 1)
                        && c.name == "cactus"
                        && c.properties.is_empty()
                }
            ));
            let mut rng = LegacyRandom::new(seed);
            let out = sugar_cane_cells((2, 64, 2), &mut rng, air)
                .unwrap();
            assert!((1..=3).contains(&out.cells.len()));
            assert!(out.cells.iter()
                .all(|c| c.name == "sugar_cane"));
        }
        // Badlands draws the same 1..=3 as desert (seed
        // 9 height itself is pinned equal in the
        // distribution test below, not assumed here);
        // obstruction truncates both.
        let mut rng = LegacyRandom::new(9);
        let out = badlands_cactus_cells((0, 64, 0), &mut rng, air)
            .unwrap();
        assert!((1..=3).contains(&out.cells.len()));
        assert!(out.cells.iter().enumerate().all(|(i, c)|
            c.pos == (0, 64 + i as i32, 0)
                && c.name == "cactus"));
        // Blocker at origin+1 truncates to zero cells
        // (vendored scan index 0), presets included.
        let solid = |_: i32, y: i32, _: i32| {
            (y == 65).then_some("stone")
        };
        let mut rng = LegacyRandom::new(9);
        let out = cactus_cells((0, 64, 0), &mut rng, solid)
            .unwrap();
        assert!(!out.placed && out.cells.is_empty());
        let mut rng = LegacyRandom::new(9);
        let out = sugar_cane_cells((0, 64, 0), &mut rng, solid)
            .unwrap();
        assert!(!out.placed && out.cells.is_empty());
        // Blocker at origin+2 truncates to the origin cell
        // only (sampled height 1 never scans it and also
        // writes exactly that cell).
        let solid2 = |_: i32, y: i32, _: i32| {
            (y == 66).then_some("stone")
        };
        let mut rng = LegacyRandom::new(9);
        assert_eq!(positions(&cactus_cells((0, 64, 0),
            &mut rng, solid2).unwrap()), vec![(0, 64, 0)]);
        let mut rng = LegacyRandom::new(9);
        assert_eq!(positions(&sugar_cane_cells((0, 64, 0),
            &mut rng, solid2).unwrap()), vec![(0, 64, 0)]);
    }

    #[test]
    fn cactus_and_sugar_cane_height_distribution_bounds() {
        // Provider exactness, not just occurrence: the
        // preset tuple ranges must reach Horizon as
        // its `minecraft:uniform` int provider over
        // 1..=3 (byte-exact JSON below), so the sampled
        // distribution is uniform. Occurrence-only
        // pins pass a biased/weighted provider that
        // still reaches every height; over seeds
        // 0..256 a uniform draw lands ~85 per height
        // (deterministic first draws: 84/86/86), while
        // biased-to-bottom would land ~156/71/28 and
        // a fixed height 256/0/0. Bounds 64..=108
        // (~+-2.8 sigma) reject those shapes without
        // pinning the exact stream counts. All three
        // presets share the provider, so the same seed
        // must also give the same height in each.
        for (height, block) in [
            (CACTUS_HEIGHT, "cactus"),
            (SUGAR_CANE_HEIGHT, "sugar_cane"),
        ] {
            assert_eq!(height, (1, 3), "{block}");
            assert_eq!(
                block_column_json(
                    &[ColumnLayer::new(height, block)],
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(
                        &["air"]
                    ),
                    false,
                )
                .unwrap(),
                format!(
                    "{{\"type\":\"minecraft:block_column\",\
                     \"layers\":[{{\"height\":\
                     {{\"type\":\"minecraft:uniform\",\
                     \"min_inclusive\":1,\
                     \"max_inclusive\":3}},\
                     \"provider\":\
                     {{\"type\":\"minecraft:simple\",\
                     \"state\":\
                     {{\"id\":\"minecraft:{block}\"}}}}}}],\
                     \"direction\":\"up\",\
                     \"allowed_placement\":\
                     {{\"type\":\
                     \"minecraft:matching_blocks\",\
                     \"blocks\":[\"minecraft:air\"]}},\
                     \"prioritize_tip\":false}}"
                ),
                "{block} height provider JSON"
            );
        }
        // 0 = desert cactus, 1 = badlands cactus,
        // 2 = sugar cane.
        let mut counts = [[0_usize; 4]; 3];
        for seed in 0..256 {
            let mut heights = [0_usize; 3];
            for (preset, height) in heights.iter_mut().enumerate()
            {
                let mut rng = LegacyRandom::new(seed);
                let out = match preset {
                    0 => cactus_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    ),
                    1 => badlands_cactus_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    ),
                    _ => sugar_cane_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    ),
                }
                .unwrap();
                assert!(out.placed, "preset {preset} seed {seed}");
                assert!(
                    (1..=3).contains(&out.cells.len()),
                    "preset {preset} height 1..=3, seed {seed}"
                );
                *height = out.cells.len();
                counts[preset][out.cells.len()] += 1;
            }
            assert_eq!(
                heights,
                [heights[0]; 3],
                "same seed, same uniform height, seed {seed}"
            );
        }
        for (preset, preset_counts) in counts.iter().enumerate() {
            assert_eq!(preset_counts[0], 0, "preset {preset}");
            assert_eq!(
                preset_counts[1..].iter().sum::<usize>(),
                256,
                "preset {preset}"
            );
            for height in 1..=3 {
                assert!(
                    (64..=108).contains(&preset_counts[height]),
                    "preset {preset} height {height} count {} \
                     outside uniform bounds 64..=108",
                    preset_counts[height]
                );
            }
        }
        assert_eq!(counts[0], counts[1]);
        assert_eq!(counts[0], counts[2]);
        // Exact deterministic first-draw census, not
        // just the loose bounds above: seeds 0..256
        // land 84/86/86, so any provider-shape drift
        // (biased, weighted, trapezoid, constant) or
        // extra/missing draw before the height sample
        // moves these numbers even when it stays
        // inside 64..=108.
        assert_eq!(counts[0], [0, 84, 86, 86]);
        assert_eq!(counts[1], [0, 84, 86, 86]);
        assert_eq!(counts[2], [0, 84, 86, 86]);
        // Provider-typed equivalence: the tuple layer
        // each preset builds must emit byte-identical
        // JSON to an explicit `HeightProvider::Uniform
        // (1, 3)` layer, so the distribution Horizon
        // samples is the uniform provider itself, not
        // a tuple-path lookalike. A biased/weighted
        // provider over the same bounds is a different
        // provider value and must not compare equal.
        assert_eq!(
            HeightProvider::Uniform(1, 3).bounds(),
            (1, 3)
        );
        assert_ne!(
            HeightProvider::Uniform(1, 3),
            HeightProvider::BiasedToBottom(1, 3)
        );
        assert_ne!(
            HeightProvider::Uniform(1, 3),
            HeightProvider::Constant(2)
        );
        for (height, block) in [
            (CACTUS_HEIGHT, "cactus"),
            (SUGAR_CANE_HEIGHT, "sugar_cane"),
        ] {
            assert_eq!(
                block_column_json(
                    &[ColumnLayer::new(height, block)],
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(
                        &["air"]
                    ),
                    false,
                )
                .unwrap(),
                block_column_provider_json(
                    &[ProviderColumnLayer::new(
                        HeightProvider::Uniform(1, 3),
                        StateProvider::Simple(
                            StateChoice::new(block),
                        ),
                    )],
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(
                        &["air"]
                    ),
                    false,
                )
                .unwrap(),
                "{block} tuple layer != Uniform(1, 3) \
                 provider layer"
            );
        }
        // Sequential-stream distribution: the census
        // above takes one first draw per seed, which a
        // provider consuming a varying number of draws
        // per attempt could still pass while skewing
        // every later attempt in a real decoration
        // stream. Run 1500 consecutive attempts per
        // preset off one stream each: heights must
        // match attempt-for-attempt across presets,
        // each height lands ~500 times (bounds
        // 420..=580, ~4.4 sigma; biased-to-bottom
        // would land ~917/417/167), and the streams
        // end in identical RNG state, pinning exactly
        // the same draws consumed per attempt.
        let mut rngs = [
            LegacyRandom::new(42),
            LegacyRandom::new(42),
            LegacyRandom::new(42),
        ];
        let mut stream_counts = [0_usize; 4];
        let mut stream_heights = Vec::with_capacity(1500);
        for attempt in 0..1500 {
            let mut heights = [0_usize; 3];
            for (preset, height) in
                heights.iter_mut().enumerate()
            {
                let out = match preset {
                    0 => cactus_cells(
                        (0, 64, 0),
                        &mut rngs[preset],
                        air,
                    ),
                    1 => badlands_cactus_cells(
                        (0, 64, 0),
                        &mut rngs[preset],
                        air,
                    ),
                    _ => sugar_cane_cells(
                        (0, 64, 0),
                        &mut rngs[preset],
                        air,
                    ),
                }
                .unwrap();
                assert!(
                    out.placed,
                    "preset {preset} attempt {attempt}"
                );
                *height = out.cells.len();
            }
            assert_eq!(
                heights,
                [heights[0]; 3],
                "same stream, same uniform height, \
                 attempt {attempt}"
            );
            stream_counts[heights[0]] += 1;
            stream_heights.push(heights[0]);
        }
        assert_eq!(stream_counts[0], 0);
        assert_eq!(
            stream_counts[1..].iter().sum::<usize>(),
            1500
        );
        // Exact stream census (seed 42, 1500 attempts):
        // bounds alone pass a provider-shape drift that
        // stays near-uniform; these counts move on any
        // extra/missing/varying draw per attempt.
        assert_eq!(stream_counts, [0, 500, 502, 498]);
        for height in 1..=3 {
            assert!(
                (420..=580).contains(&stream_counts[height]),
                "stream height {height} count {} outside \
                 uniform bounds 420..=580",
                stream_counts[height]
            );
        }
        let tails = [
            rngs[0].next_long(),
            rngs[1].next_long(),
            rngs[2].next_long(),
        ];
        assert_eq!(
            tails,
            [tails[0]; 3],
            "presets consumed different draws per attempt"
        );
        // Provider census, exact first-draw counts:
        // sampling the production layers' own height
        // providers directly (vendored uniform sample,
        // `1 + next_int_bound(3)`) over seeds 0..256
        // must land the same 84/86/86 as the stamped
        // census above, per seed, not just in total.
        // Totals plus cross-preset tail equality
        // cannot see a common-mode pre-draw shared by
        // all three presets; tying each stamped
        // height and post-call tail to exactly one
        // direct provider draw from a fresh stream
        // pins the height as the FIRST and ONLY draw
        // of the attempt, for cactus and sugar cane
        // alike.
        let mut provider_counts = [[0_usize; 4]; 2];
        for seed in 0..256 {
            for (preset, provider) in [
                CACTUS_LAYERS[0].height,
                SUGAR_CANE_LAYERS[0].height,
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(
                    provider,
                    HeightProvider::Uniform(1, 3),
                    "preset {preset} height provider"
                );
                let mut direct_rng =
                    LegacyRandom::new(seed);
                let drawn = sample_int_provider(
                    provider,
                    &mut direct_rng,
                );
                assert!(
                    (1..=3).contains(&drawn),
                    "preset {preset} seed {seed} drawn {drawn}"
                );
                provider_counts[preset][drawn as usize] += 1;
                let mut rng = LegacyRandom::new(seed);
                let out = if preset == 0 {
                    cactus_cells((0, 64, 0), &mut rng, air)
                } else {
                    sugar_cane_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    )
                }
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    drawn as usize,
                    "preset {preset} seed {seed}: stamped != first draw"
                );
                assert_eq!(
                    rng.next_long(),
                    direct_rng.next_long(),
                    "preset {preset} seed {seed}: draws != one provider draw"
                );
            }
        }
        assert_eq!(provider_counts[0], [0, 84, 86, 86]);
        assert_eq!(provider_counts[1], [0, 84, 86, 86]);
        assert_eq!(provider_counts[0], counts[0]);
        assert_eq!(provider_counts[1], counts[2]);
        // Exact first-draw stream, literal: census
        // totals (84/86/86) plus stamped==direct
        // above still pass a common-mode drift in
        // `sample_int_provider` itself that permutes
        // heights while keeping the totals. The
        // first draws for seeds 0..32 are therefore
        // pinned value-for-value (Java LCG
        // `1 + next_int_bound(3)`), for both
        // production providers; stamped heights
        // inherit the pin via the per-seed equality
        // above.
        const FIRST_DRAWS_0_32: [i32; 32] = [
            1, 1, 2, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 2,
            3, 1, 1, 1, 3, 3, 3, 3, 2, 2, 2, 3, 1, 2,
            1, 2, 3, 1,
        ];
        for (preset, provider) in [
            CACTUS_LAYERS[0].height,
            SUGAR_CANE_LAYERS[0].height,
        ]
        .into_iter()
        .enumerate()
        {
            for (seed, want) in
                FIRST_DRAWS_0_32.iter().enumerate()
            {
                let mut rng =
                    LegacyRandom::new(seed as i64);
                assert_eq!(
                    sample_int_provider(provider, &mut rng),
                    *want,
                    "preset {preset} seed {seed} first draw"
                );
            }
        }
        // Exact sequential provider stream: sampling
        // each production provider directly 1500
        // times off seed 42 must reproduce the
        // stamped stream attempt-for-attempt (not
        // just its census/tail), with the first 32
        // draws and the post-stream tail pinned
        // literally, so an extra/missing/permuted
        // draw anywhere in the stream fails here
        // even if all three presets drift together.
        const STREAM_FIRST_32: [usize; 32] = [
            3, 1, 1, 3, 1, 2, 3, 3, 2, 3, 3, 3, 1, 1,
            3, 3, 1, 1, 2, 3, 3, 2, 3, 1, 3, 1, 2, 2,
            2, 1, 2, 1,
        ];
        assert_eq!(stream_heights.len(), 1500);
        assert_eq!(
            &stream_heights[..32],
            &STREAM_FIRST_32[..],
            "stamped stream first 32"
        );
        for (preset, provider) in [
            CACTUS_LAYERS[0].height,
            SUGAR_CANE_LAYERS[0].height,
        ]
        .into_iter()
        .enumerate()
        {
            let mut rng = LegacyRandom::new(42);
            let direct: Vec<usize> = (0..1500)
                .map(|_| {
                    sample_int_provider(provider, &mut rng)
                        as usize
                })
                .collect();
            assert_eq!(
                direct, stream_heights,
                "preset {preset} provider stream != stamped"
            );
            let mut direct_counts = [0_usize; 4];
            for height in &direct {
                direct_counts[*height] += 1;
            }
            assert_eq!(
                direct_counts,
                [0, 500, 502, 498],
                "preset {preset} provider stream census"
            );
            assert_eq!(
                rng.next_long(),
                -5_350_046_560_158_612_595_i64,
                "preset {preset} provider stream tail"
            );
            assert_eq!(
                tails[[0, 2][preset]],
                -5_350_046_560_158_612_595_i64,
                "preset {preset} stamped stream tail"
            );
        }
        // cactus_negative_seed_provider_census:
        // Cactus provider census, negative seeds: the
        // censuses above cover only seeds 0..256 and
        // the seed-42 stream, and the direct-provider
        // tie names desert cactus (and sugar cane),
        // never the badlands alias. Over seeds
        // -256..0 both biomes must stamp exactly the
        // production provider's first draw per seed,
        // consume exactly that one draw (post-call
        // tail equals the direct draw's tail), and
        // land the exact census 86/85/85 -- a
        // sign-dependent seed scramble, a badlands
        // pre-draw, or a provider-shape drift that
        // only shows off the small-positive seed
        // range moves these numbers.
        const NEG_FIRST_DRAWS: [i32; 32] = [
            2, 3, 1, 2, 2, 2, 3, 1, 1, 1, 3, 3, 3, 1,
            2, 2, 3, 3, 1, 2, 2, 2, 1, 1, 1, 2, 3, 3,
            3, 1, 2, 3,
        ];
        for (seed, want) in
            (-256_i64..-224).zip(NEG_FIRST_DRAWS)
        {
            let mut rng = LegacyRandom::new(seed);
            assert_eq!(
                sample_int_provider(
                    CACTUS_LAYERS[0].height,
                    &mut rng,
                ),
                want,
                "cactus provider seed {seed} first draw"
            );
        }
        let mut neg_counts = [[0_usize; 4]; 2];
        for seed in -256_i64..0 {
            let mut direct_rng = LegacyRandom::new(seed);
            let drawn = sample_int_provider(
                CACTUS_LAYERS[0].height,
                &mut direct_rng,
            );
            let direct_tail = direct_rng.next_long();
            for preset in 0..2 {
                let mut rng = LegacyRandom::new(seed);
                let out = if preset == 0 {
                    cactus_cells((0, 64, 0), &mut rng, air)
                } else {
                    badlands_cactus_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    )
                }
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    drawn as usize,
                    "preset {preset} seed {seed}: \
                     stamped != provider draw"
                );
                assert_eq!(
                    rng.next_long(),
                    direct_tail,
                    "preset {preset} seed {seed}: \
                     draws != one provider draw"
                );
                neg_counts[preset][out.cells.len()] += 1;
            }
        }
        assert_eq!(neg_counts[0], [0, 86, 85, 85]);
        assert_eq!(neg_counts[1], [0, 86, 85, 85]);
        // Obstructed cactus census: the open-air
        // census cannot see the provider draw being
        // refunded, redrawn, or rescanned under
        // truncation. A blocker at origin+3 (y 67)
        // caps every stamped column at
        // min(drawn, 2), folding the 86 height-3
        // draws into height 2 (census 84/172/0); a
        // blocker at origin+4 (y 68) sits one past
        // the tallest tip's clearance cell and
        // changes nothing (84/86/86). Both biomes,
        // per seed, with the one provider draw
        // consumed identically either way.
        for (blocker_y, want_counts) in [
            (67, [0_usize, 84, 172, 0]),
            (68, [0_usize, 84, 86, 86]),
        ] {
            let blocked = move |_: i32, y: i32, _: i32| {
                (y == blocker_y).then_some("stone")
            };
            let cap = (blocker_y - 65) as usize;
            let mut blocked_counts = [[0_usize; 4]; 2];
            for seed in 0..256 {
                let mut direct_rng =
                    LegacyRandom::new(seed);
                let drawn = sample_int_provider(
                    CACTUS_LAYERS[0].height,
                    &mut direct_rng,
                ) as usize;
                let direct_tail = direct_rng.next_long();
                for preset in 0..2 {
                    let mut rng = LegacyRandom::new(seed);
                    let out = if preset == 0 {
                        cactus_cells(
                            (0, 64, 0),
                            &mut rng,
                            blocked,
                        )
                    } else {
                        badlands_cactus_cells(
                            (0, 64, 0),
                            &mut rng,
                            blocked,
                        )
                    }
                    .unwrap();
                    assert!(out.placed);
                    assert_eq!(
                        out.cells.len(),
                        drawn.min(cap),
                        "blocker {blocker_y} preset \
                         {preset} seed {seed}"
                    );
                    assert_eq!(
                        rng.next_long(),
                        direct_tail,
                        "blocker {blocker_y} preset \
                         {preset} seed {seed}: \
                         truncation changed the draw"
                    );
                    blocked_counts[preset]
                        [out.cells.len()] += 1;
                }
            }
            assert_eq!(
                blocked_counts[0], want_counts,
                "desert blocker {blocker_y} census"
            );
            assert_eq!(
                blocked_counts[1], want_counts,
                "badlands blocker {blocker_y} census"
            );
        }
        // cactus_height_provider_census_gaps: the
        // censuses above cover first draws on seeds
        // -256..256, one seed-42 stream, and blockers
        // at origin+3/+4. Four gaps remain, pinned
        // here on the production provider itself
        // (CACTUS_LAYERS[0].height, both biomes):
        // (1) an offset seed range far from the
        // small-seed censuses, (2) the second draw
        // per seed as an exact pair matrix, (3)
        // extreme seeds incl. the Java 48-bit seed
        // scramble aliasing, and (4) the rest of the
        // blocker ladder (below/at origin, +1, +2).
        // Exact counts below are the deterministic
        // Java-LCG `1 + next_int_bound(3)` census,
        // not distribution bounds.
        // (1) Offset range 100_000..100_256: exact
        // census 83/86/87, first 16 draws literal,
        // stamped == direct per seed, one draw
        // consumed, both biomes.
        const OFFSET_FIRST_16: [i32; 16] = [
            1, 1, 3, 3, 3, 3, 2, 2, 2, 3, 1, 2, 1, 2,
            3, 1,
        ];
        let mut offset_counts = [[0_usize; 4]; 2];
        for seed in 100_000_i64..100_256 {
            let mut direct_rng = LegacyRandom::new(seed);
            let drawn = sample_int_provider(
                CACTUS_LAYERS[0].height,
                &mut direct_rng,
            );
            if seed < 100_016 {
                assert_eq!(
                    drawn,
                    OFFSET_FIRST_16
                        [(seed - 100_000) as usize],
                    "cactus provider seed {seed} draw"
                );
            }
            let direct_tail = direct_rng.next_long();
            for preset in 0..2 {
                let mut rng = LegacyRandom::new(seed);
                let out = if preset == 0 {
                    cactus_cells((0, 64, 0), &mut rng, air)
                } else {
                    badlands_cactus_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    )
                }
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    drawn as usize,
                    "preset {preset} seed {seed}: \
                     stamped != provider draw"
                );
                assert_eq!(
                    rng.next_long(),
                    direct_tail,
                    "preset {preset} seed {seed}: \
                     draws != one provider draw"
                );
                offset_counts[preset][out.cells.len()] += 1;
            }
        }
        assert_eq!(offset_counts[0], [0, 83, 86, 87]);
        assert_eq!(offset_counts[1], [0, 83, 86, 87]);
        // (2) Second-draw pair census, seeds 0..256:
        // two consecutive attempts per seed. The
        // 3x3 (first, second) matrix and the second
        // marginal are exact, so a provider that
        // re-seeds, caches, or consumes a varying
        // number of draws per attempt moves cells
        // even if every first-draw census above and
        // the seed-42 stream still pass.
        let mut pair_counts = [[0_usize; 3]; 3];
        let mut second_counts = [0_usize; 4];
        for seed in 0..256_i64 {
            let mut direct_rng = LegacyRandom::new(seed);
            let first = sample_int_provider(
                CACTUS_LAYERS[0].height,
                &mut direct_rng,
            );
            let second = sample_int_provider(
                CACTUS_LAYERS[0].height,
                &mut direct_rng,
            );
            let direct_tail = direct_rng.next_long();
            pair_counts[(first - 1) as usize]
                [(second - 1) as usize] += 1;
            second_counts[second as usize] += 1;
            for preset in 0..2 {
                let mut rng = LegacyRandom::new(seed);
                let mut heights = [0_usize; 2];
                for height in &mut heights {
                    let out = if preset == 0 {
                        cactus_cells(
                            (0, 64, 0),
                            &mut rng,
                            air,
                        )
                    } else {
                        badlands_cactus_cells(
                            (0, 64, 0),
                            &mut rng,
                            air,
                        )
                    }
                    .unwrap();
                    *height = out.cells.len();
                }
                assert_eq!(
                    heights,
                    [first as usize, second as usize],
                    "preset {preset} seed {seed}: \
                     attempt pair != provider pair"
                );
                assert_eq!(
                    rng.next_long(),
                    direct_tail,
                    "preset {preset} seed {seed}: \
                     two attempts != two draws"
                );
            }
        }
        assert_eq!(
            pair_counts,
            [[25, 28, 31], [28, 29, 29], [27, 26, 33]]
        );
        assert_eq!(second_counts, [0, 80, 83, 93]);
        // (3) Extreme seeds: height and post-draw
        // tail literal per seed, both biomes. Seeds
        // differing only above the Java LCG's 48-bit
        // state alias exactly (i64::MIN, -2^48 and
        // 2^48 share height and tail; 2^48-1 and
        // i64::MAX share theirs), so a seed scramble
        // that kept high bits, sign-extended wrong,
        // or hashed the seed fails here while every
        // small-seed census still passes.
        for (seed, want_height, want_tail) in [
            (
                i64::MIN,
                1_usize,
                -3_109_364_765_729_502_342_i64,
            ),
            (i64::MIN + 1, 1, 1_853_403_699_951_111_791),
            (
                -(1_i64 << 48),
                1,
                -3_109_364_765_729_502_342,
            ),
            (-1_000_000, 1, -947_082_738_255_675_059),
            (1_000_000, 2, 5_101_198_306_324_174_773),
            (
                (1_i64 << 48) - 1,
                3,
                8_108_487_875_070_533_655,
            ),
            (
                1_i64 << 48,
                1,
                -3_109_364_765_729_502_342,
            ),
            (i64::MAX - 1, 2, 3_145_719_409_389_919_521),
            (i64::MAX, 3, 8_108_487_875_070_533_655),
        ] {
            let mut direct_rng = LegacyRandom::new(seed);
            assert_eq!(
                sample_int_provider(
                    CACTUS_LAYERS[0].height,
                    &mut direct_rng,
                ) as usize,
                want_height,
                "cactus provider extreme seed {seed}"
            );
            assert_eq!(
                direct_rng.next_long(),
                want_tail,
                "cactus provider extreme seed {seed} tail"
            );
            for preset in 0..2 {
                let mut rng = LegacyRandom::new(seed);
                let out = if preset == 0 {
                    cactus_cells((0, 64, 0), &mut rng, air)
                } else {
                    badlands_cactus_cells(
                        (0, 64, 0),
                        &mut rng,
                        air,
                    )
                }
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    want_height,
                    "preset {preset} extreme seed {seed}"
                );
                assert_eq!(
                    rng.next_long(),
                    want_tail,
                    "preset {preset} extreme seed {seed} \
                     tail"
                );
            }
        }
        // (4) Rest of the blocker ladder over seeds
        // 0..256 (origin y 64): a blocker below or at
        // the origin is never scanned (origin itself
        // is untested, cactus_column doc), so the
        // census is the open-air 84/86/86; at
        // origin+1 every attempt truncates to zero
        // cells, placed == false (256/0/0/0); at
        // origin+2 every attempt stamps exactly the
        // origin cell (0/256/0/0). The one provider
        // draw is consumed identically in all four
        // rows, both biomes, per seed.
        for (blocker_y, want_counts) in [
            (63, [0_usize, 84, 86, 86]),
            (64, [0_usize, 84, 86, 86]),
            (65, [256_usize, 0, 0, 0]),
            (66, [0_usize, 256, 0, 0]),
        ] {
            let blocked = move |_: i32, y: i32, _: i32| {
                (y == blocker_y).then_some("stone")
            };
            let mut ladder_counts = [[0_usize; 4]; 2];
            for seed in 0..256_i64 {
                let mut direct_rng =
                    LegacyRandom::new(seed);
                let drawn = sample_int_provider(
                    CACTUS_LAYERS[0].height,
                    &mut direct_rng,
                ) as usize;
                let direct_tail = direct_rng.next_long();
                let want_len = match blocker_y {
                    63 | 64 => drawn,
                    65 => 0,
                    _ => 1,
                };
                for preset in 0..2 {
                    let mut rng = LegacyRandom::new(seed);
                    let out = if preset == 0 {
                        cactus_cells(
                            (0, 64, 0),
                            &mut rng,
                            blocked,
                        )
                    } else {
                        badlands_cactus_cells(
                            (0, 64, 0),
                            &mut rng,
                            blocked,
                        )
                    }
                    .unwrap();
                    assert_eq!(
                        out.cells.len(),
                        want_len,
                        "blocker {blocker_y} preset \
                         {preset} seed {seed}"
                    );
                    assert_eq!(
                        out.placed,
                        want_len > 0,
                        "blocker {blocker_y} preset \
                         {preset} seed {seed}: placed"
                    );
                    assert_eq!(
                        rng.next_long(),
                        direct_tail,
                        "blocker {blocker_y} preset \
                         {preset} seed {seed}: \
                         truncation changed the draw"
                    );
                    ladder_counts[preset][out.cells.len()]
                        += 1;
                }
            }
            assert_eq!(
                ladder_counts[0], want_counts,
                "desert blocker {blocker_y} census"
            );
            assert_eq!(
                ladder_counts[1], want_counts,
                "badlands blocker {blocker_y} census"
            );
        }
    }

    #[test]
    fn cactus_provider_layer_is_pinned_at_the_source() {
        // Provider shape pinned on the production
        // value itself: exactly one layer, height the
        // `Uniform(1, 3)` provider (exact equality —
        // bounds alone would pass biased/weighted/
        // trapezoid shapes over 1..=3, and a constant
        // would draw nothing), state the `simple`
        // `cactus` provider with no properties (a
        // `randomized_int` arm would add a property
        // draw per cell and split the RNG stream).
        assert_eq!(CACTUS_LAYERS.len(), 1);
        assert_eq!(
            CACTUS_LAYERS[0].height,
            HeightProvider::Uniform(1, 3)
        );
        assert_eq!(
            CACTUS_LAYERS[0].height.bounds(),
            CACTUS_HEIGHT
        );
        assert!(matches!(
            CACTUS_LAYERS[0].provider,
            StateProvider::Simple(StateChoice {
                block: "cactus",
                properties: []
            })
        ));
        // Exact JSON fed to Horizon decode/place by
        // `cactus_column` (up, air-only, no tip
        // priority), and byte-identical to the tuple
        // layer it replaced, so the provider routing
        // is a no-op on the wire.
        let json = block_column_provider_json(
            &CACTUS_LAYERS,
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":1,\"max_inclusive\":3},\
             \"provider\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:cactus\"}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\"blocks\":[\
             \"minecraft:air\"]},\"prioritize_tip\":false}"
        );
        assert_eq!(
            json,
            block_column_json(
                &[ColumnLayer::new(CACTUS_HEIGHT, "cactus")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
            )
            .unwrap(),
            "provider layer != replaced tuple layer"
        );
    }

    #[test]
    fn sugar_cane_provider_layer_is_pinned_at_the_source() {
        // Provider shape pinned on the production
        // value itself (cactus parity): exactly one
        // layer, height the `Uniform(1, 3)` provider
        // (exact equality — bounds alone would pass
        // biased/weighted/trapezoid shapes over 1..=3,
        // and a constant would draw nothing), state
        // the `simple` `sugar_cane` provider with no
        // properties (a `randomized_int` arm would add
        // a property draw per cell and split the RNG
        // stream).
        assert_eq!(SUGAR_CANE_LAYERS.len(), 1);
        assert_eq!(
            SUGAR_CANE_LAYERS[0].height,
            HeightProvider::Uniform(1, 3)
        );
        assert_eq!(
            SUGAR_CANE_LAYERS[0].height.bounds(),
            SUGAR_CANE_HEIGHT
        );
        assert!(matches!(
            SUGAR_CANE_LAYERS[0].provider,
            StateProvider::Simple(StateChoice {
                block: "sugar_cane",
                properties: []
            })
        ));
        // Exact JSON fed to Horizon decode/place by
        // `sugar_cane_cells` (up, air-only, no tip
        // priority), and byte-identical to the tuple
        // layer it replaced, so the provider routing
        // is a no-op on the wire.
        let json = block_column_provider_json(
            &SUGAR_CANE_LAYERS,
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":1,\"max_inclusive\":3},\
             \"provider\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:sugar_cane\"}}}],\
             \"direction\":\"up\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\
             \"blocks\":[\"minecraft:air\"]},\"prioritize_tip\":false}"
        );
        assert_eq!(
            json,
            block_column_json(
                &[ColumnLayer::new(
                    SUGAR_CANE_HEIGHT,
                    "sugar_cane"
                )],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
            )
            .unwrap(),
            "provider layer != replaced tuple layer"
        );
    }

    #[test]
    fn sugar_cane_cells_routes_through_provider_entry() {
        // Routing pin, not just the layer value: the
        // compile-time guard and the JSON pin above
        // read `SUGAR_CANE_LAYERS` directly, so both
        // would still pass if `sugar_cane_cells`
        // stopped routing through the provider entry
        // (tuple entry, inline layer) or drifted an
        // entry argument (direction, placement,
        // prioritize_tip, bounds, sea level, seed).
        // Production output must therefore equal a
        // direct provider-entry call over the pinned
        // layers with the exact production arguments,
        // cell-for-cell and draw-for-draw. Cases:
        // open air, obstruction above the origin
        // (placement scan), and origins at the
        // sea-level / dimension-bound edges the entry
        // arguments name. The non-air-origin guard
        // is sugar-only and pinned separately, so
        // every origin here reads air.
        let cases: [((i32, i32, i32), Option<i32>); 6] = [
            ((0, 64, 0), None),
            ((3, 63, -2), Some(65)),
            ((-5, 62, 7), None),
            ((0, 318, 0), None),
            ((0, 319, 0), None),
            ((0, -64, 0), None),
        ];
        for (origin, blocked_y) in cases {
            for seed in 0..64 {
                let block = |_x: i32, y: i32, _z: i32| {
                    if blocked_y == Some(y) {
                        Some("stone")
                    } else {
                        None
                    }
                };
                let mut got_rng = LegacyRandom::new(seed);
                let got = sugar_cane_cells(
                    origin,
                    &mut got_rng,
                    &block,
                );
                let mut want_rng = LegacyRandom::new(seed);
                let want =
                    horizon_block_column_provider_cells_in(
                        &SUGAR_CANE_LAYERS,
                        ColumnDirection::Up,
                        AllowedPlacement::MatchingBlocks(
                            &["air"],
                        ),
                        false,
                        origin,
                        &mut want_rng,
                        &block,
                        None,
                        -64,
                        -64 + 383,
                        63,
                        0,
                    );
                match (got, want) {
                    (Ok(got), Ok(want)) => {
                        assert_eq!(
                            got.placed, want.placed,
                            "origin {origin:?} seed {seed} placed"
                        );
                        let got_cells: Vec<_> = got
                            .cells
                            .iter()
                            .map(|c| {
                                (
                                    c.pos,
                                    c.name,
                                    c.properties.clone(),
                                )
                            })
                            .collect();
                        let want_cells: Vec<_> = want
                            .cells
                            .iter()
                            .map(|c| {
                                (
                                    c.pos,
                                    c.name,
                                    c.properties.clone(),
                                )
                            })
                            .collect();
                        assert_eq!(
                            got_cells, want_cells,
                            "origin {origin:?} seed {seed} cells"
                        );
                    }
                    (Err(got), Err(want)) => {
                        assert_eq!(
                            got, want,
                            "origin {origin:?} seed {seed} error"
                        );
                    }
                    _ => panic!(
                        "origin {origin:?} seed {seed}: \
                         production/entry Ok-Err mismatch"
                    ),
                }
                assert_eq!(
                    got_rng.next_long(),
                    want_rng.next_long(),
                    "origin {origin:?} seed {seed} RNG draws"
                );
            }
        }
    }

    #[test]
    fn desert_and_badlands_cactus_share_height_distribution() {
        // Supervisor defect pin: desert and badlands
        // place the same BDS `cactus_feature`, so their
        // height distribution parameters must be
        // identical — one shared uniform 1..=3 — with
        // identical RNG draws per attempt. A per-biome
        // constant (the old badlands fixed 2, which drew
        // nothing) fails every assert below: parameter,
        // per-seed height, and post-call RNG state.
        assert_eq!(CACTUS_HEIGHT, (1, 3));
        let mut heights = [false; 4];
        for seed in 0..256 {
            let mut desert_rng = LegacyRandom::new(seed);
            let desert =
                cactus_cells((0, 64, 0), &mut desert_rng, air)
                    .unwrap();
            let mut badlands_rng = LegacyRandom::new(seed);
            let badlands = badlands_cactus_cells(
                (0, 64, 0), &mut badlands_rng, air,
            )
            .unwrap();
            assert_eq!(
                positions(&desert),
                positions(&badlands),
                "same seed, same cactus height, seed {seed}"
            );
            assert_eq!(
                desert_rng.next_long(),
                badlands_rng.next_long(),
                "same RNG draws consumed, seed {seed}"
            );
            heights[desert.cells.len()] = true;
        }
        assert_eq!(
            heights,
            [false, true, true, true],
            "shared heights 1, 2 and 3 all occur"
        );
        // Obstruction must not split the biomes either:
        // the air-only loop above would pass a badlands
        // reimplementation that drew the same height but
        // scanned/truncated differently (e.g. wrote
        // through a blocker, or refunded the draw on
        // truncation). A blocker at origin + 1 writes
        // nothing, at origin + 2 exactly the origin
        // cell, at origin + 3 at most 2 cells — in
        // both biomes, per seed, with the height draw
        // consumed identically either way.
        for blocker_y in [65, 66, 67] {
            for seed in 0..64 {
                let blocked = move |_: i32, y: i32, _: i32| {
                    (y == blocker_y).then_some("stone")
                };
                let mut desert_rng = LegacyRandom::new(seed);
                let desert = cactus_cells(
                    (0, 64, 0), &mut desert_rng, blocked,
                )
                .unwrap();
                let mut badlands_rng =
                    LegacyRandom::new(seed);
                let badlands = badlands_cactus_cells(
                    (0, 64, 0), &mut badlands_rng, blocked,
                )
                .unwrap();
                assert_eq!(
                    positions(&desert),
                    positions(&badlands),
                    "blocker {blocker_y}, seed {seed}"
                );
                assert_eq!(desert.placed, badlands.placed,
                    "blocker {blocker_y}, seed {seed}");
                assert_eq!(
                    desert_rng.next_long(),
                    badlands_rng.next_long(),
                    "blocker {blocker_y}, seed {seed}: \
                     truncation must not refund the draw"
                );
                match blocker_y {
                    65 => assert!(
                        !desert.placed
                            && desert.cells.is_empty(),
                        "seed {seed}"
                    ),
                    66 => assert_eq!(
                        positions(&desert),
                        vec![(0, 64, 0)],
                        "seed {seed}"
                    ),
                    _ => assert!(
                        desert.placed
                            && (1..=2)
                                .contains(&desert.cells.len()),
                        "seed {seed}"
                    ),
                }
            }
        }
    }

    #[test]
    fn cactus_side_solid_survive_gate() {
        // Below set is the native/Horizon intersection
        // (sand/red_sand/cactus, prefixed or short);
        // the caller's soil tops are the sand pair.
        for below in ["sand", "red_sand", "cactus",
                      "minecraft:sand",
                      "minecraft:red_sand",
                      "minecraft:cactus"] {
            assert!(cactus_survives(below, false),
                "{below} with clear sides survives");
            // Side-solid at the cell's own y pops it
            // natively whatever is below — including an
            // upper segment on cactus, the case the
            // origin-only caller gate cannot see.
            assert!(!cactus_survives(below, true),
                "{below} beside solid must not survive");
        }
        for below in ["dirt", "grass_block", "stone",
                      "terracotta", "hardened_clay",
                      "minecraft:dirt", "air", ""] {
            assert!(!cactus_survives(below, false),
                "{below} is not cactus soil/support");
            assert!(!cactus_survives(below, true));
        }
        // Column level: height stays uniform 1..=3
        // (pinned above); a solid beside level 2
        // (origin + 1) leaves a height-1 column
        // surviving but kills heights 2 and 3, which
        // is why the integrator must check every
        // stamped cell (or pre-clear origin..=origin+2),
        // not just the base.
        assert_eq!(CACTUS_HEIGHT, (1, 3));
        let side_solid = [false, true, false];
        for height in 1..=3usize {
            let survives = (0..height).all(|level| {
                cactus_survives(
                    if level == 0 { "sand" } else { "cactus" },
                    side_solid[level],
                )
            });
            assert_eq!(survives, height == 1,
                "height {height} beside level-2 solid");
        }
        // Clear sides at every level: all heights
        // survive on either caller soil.
        for soil in ["minecraft:sand", "minecraft:red_sand"] {
            for height in 1..=3usize {
                assert!((0..height).all(|level| {
                    cactus_survives(
                        if level == 0 { soil } else { "cactus" },
                        false,
                    )
                }), "{soil} height {height} clear sides");
            }
        }
    }

    #[test]
    fn cactus_survival_adjacency_classification_and_levels() {
        // The gate above passes the `side_solid` bool
        // directly, so nothing pinned which neighbour
        // names classify solid, the 4-direction/same-y
        // geometry, or solids at levels other than
        // origin + 1. Native `can_survive` derives the
        // bool from `is_solid_name` over the 4 horizontal
        // neighbours at the cell's own y (helper doc);
        // the integrator must short-name first, exactly
        // as here: `is_solid_name("minecraft:cactus")`
        // falls through to solid, so a prefixed
        // neighbouring cactus would wrongly pop the
        // column if the caller skipped the strip.
        let side_solid = |sides: [Option<&str>; 4]| {
            sides.iter().copied().flatten().any(|name| {
                crate::block_tick::is_solid_name(
                    name.strip_prefix("minecraft:")
                        .unwrap_or(name),
                )
            })
        };
        // Non-solid neighbours never break survival, at
        // the base (on sand) or an upper segment (on
        // cactus): a neighbouring cactus column, dead
        // bush, flower, torch or cane beside it is
        // legal (the worldgen audit flags these, but
        // that is stricter than survival; helper doc).
        for neighbour in [
            "air", "cave_air", "water", "cactus",
            "minecraft:cactus", "dead_bush", "poppy",
            "torch", "reeds", "sugar_cane", "tall_grass",
        ] {
            let sides = [Some(neighbour), None, None, None];
            assert!(!side_solid(sides), "{neighbour}");
            assert!(cactus_survives("sand", side_solid(sides)),
                "base beside {neighbour}");
            assert!(cactus_survives(
                "cactus", side_solid(sides)),
                "upper segment beside {neighbour}");
        }
        // Solid neighbours pop it whatever the support,
        // including terrain blocks at the cell's own y
        // (sand/red_sand beside the base, not below it)
        // and the fence/pane/leaves shapes a later
        // decoration can stamp beside an upper segment.
        for neighbour in [
            "stone", "dirt", "sand", "red_sand",
            "minecraft:sand", "terracotta", "oak_log",
            "oak_leaves", "oak_fence", "glass_pane",
            "glass",
        ] {
            let sides = [Some(neighbour), None, None, None];
            assert!(side_solid(sides), "{neighbour}");
            assert!(!cactus_survives("sand", side_solid(sides)),
                "base beside {neighbour}");
            assert!(!cactus_survives(
                "cactus", side_solid(sides)),
                "upper segment beside {neighbour}");
        }
        // Geometry: any ONE of the 4 cardinal neighbours
        // at the cell's own y kills it; stone on a
        // diagonal, directly above the cell, or beside
        // the soil one level down does not (native
        // `can_survive` reads DIRS4 at own y only).
        let survives_beside =
            |blocks: &[((i32, i32, i32), &str)]| {
                let side = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|&(dx, dz)| {
                        blocks.iter().any(
                            |&((x, y, z), name)| {
                                (x, y, z) == (dx, 64, dz)
                                    && crate::block_tick::
                                        is_solid_name(name)
                            },
                        )
                    });
                cactus_survives("sand", side)
            };
        for pos in [(1, 64, 0), (-1, 64, 0), (0, 64, 1),
                    (0, 64, -1)] {
            assert!(!survives_beside(&[(pos, "stone")]),
                "stone at {pos:?}");
        }
        for pos in [(1, 64, 1), (1, 64, -1), (-1, 64, 1),
                    (-1, 64, -1), (0, 65, 0), (1, 63, 0),
                    (0, 63, 1)] {
            assert!(survives_beside(&[(pos, "stone")]),
                "stone at {pos:?} is not side adjacency");
        }
        // One solid among non-solid neighbours still
        // kills; non-solids on all 4 sides do not add up.
        assert!(!survives_beside(&[
            ((1, 64, 0), "cactus"),
            ((-1, 64, 0), "dead_bush"),
            ((0, 64, 1), "oak_fence"),
            ((0, 64, -1), "torch"),
        ]));
        assert!(survives_beside(&[
            ((1, 64, 0), "cactus"),
            ((-1, 64, 0), "dead_bush"),
            ((0, 64, 1), "poppy"),
            ((0, 64, -1), "torch"),
        ]));
        // Per-level: a solid beside the BASE kills every
        // height, beside the TIP level (origin + 2) only
        // height 3, and beside origin + 3 — above the
        // tallest possible tip — none, which is what
        // makes the integrator's per-cell check (or the
        // origin..=origin + 2 pre-clear) exact rather
        // than conservative. A neighbouring cactus at
        // every level leaves all heights standing.
        let column_survives = |height: usize,
                               sides: [Option<&str>; 4]| {
            (0..height).all(|level| {
                cactus_survives(
                    if level == 0 { "sand" } else { "cactus" },
                    side_solid([sides[level], None, None, None]),
                )
            })
        };
        for height in 1..=3usize {
            assert!(!column_survives(height,
                [Some("stone"), None, None, None]),
                "height {height} beside base-level solid");
            assert_eq!(column_survives(height,
                [None, None, Some("stone"), None]),
                height < 3,
                "height {height} beside tip-level solid");
            assert!(column_survives(height,
                [None, None, None, Some("stone")]),
                "height {height} below above-tip solid");
            assert!(column_survives(height,
                [Some("cactus"); 4]),
                "height {height} beside cactus column");
        }
    }

    #[test]
    fn cactus_drawn_uniform_height_adjacency_survival() {
        // Coupling pin the synthetic adjacency tests
        // above cannot give: they loop heights 1..=3 by
        // hand, detached from the columns production
        // actually draws. Here every drawn desert AND
        // badlands column (same seed => same uniform
        // 1..=3 height, counts in the uniform bounds
        // pinned by the distribution test) is run
        // through the survive gate cell by cell, with
        // `below` taken from the stamped chain itself
        // (soil under the base, the previous stamped
        // cell above it) and a solid neighbour beside
        // exactly one level: the column survives iff
        // that level is at/above its drawn tip, so a
        // base-only caller check, a wrong upper-segment
        // support, or a height draw drifting outside
        // uniform 1..=3 each fail here.
        assert_eq!(CACTUS_HEIGHT, (1, 3));
        let mut counts = [0_usize; 4];
        for seed in 0..256 {
            let mut desert_rng = LegacyRandom::new(seed);
            let desert =
                cactus_cells((0, 64, 0), &mut desert_rng, air)
                    .unwrap();
            let mut badlands_rng = LegacyRandom::new(seed);
            let badlands = badlands_cactus_cells(
                (0, 64, 0), &mut badlands_rng, air,
            )
            .unwrap();
            assert_eq!(
                positions(&desert),
                positions(&badlands),
                "same seed, same drawn column, seed {seed}"
            );
            let height = desert.cells.len();
            assert!(
                (1..=3).contains(&height),
                "drawn height uniform 1..=3, seed {seed}"
            );
            counts[height] += 1;
            // Stamped chain: contiguous cactus from the
            // origin, so each upper cell's support is
            // the stamped cell below it.
            assert!(desert.cells.iter().enumerate().all(
                |(i, c)| c.pos == (0, 64 + i as i32, 0)
                    && c.name == "cactus"
            ), "stamped chain, seed {seed}");
            for (soil, out) in
                [("sand", &desert), ("red_sand", &badlands)]
            {
                // Solid beside level 0..=2, and beside
                // level 3 (above the tallest tip).
                for solid_level in 0..=3usize {
                    let survives =
                        out.cells.iter().enumerate().all(
                            |(level, _)| {
                                let below = if level == 0 {
                                    soil
                                } else {
                                    out.cells[level - 1].name
                                };
                                cactus_survives(
                                    below,
                                    level == solid_level,
                                )
                            },
                        );
                    assert_eq!(
                        survives,
                        solid_level >= height,
                        "{soil} seed {seed} height {height} \
                         solid beside level {solid_level}"
                    );
                }
                // A neighbouring cactus column is not
                // side-solid at any drawn level (native
                // classification, prefix stripped as the
                // integrator must), so it never pops
                // either biome's column.
                assert!(
                    !crate::block_tick::is_solid_name(
                        "cactus"
                    ),
                    "neighbouring cactus is not solid"
                );
                assert!(out.cells.iter().enumerate().all(
                    |(level, _)| cactus_survives(
                        if level == 0 {
                            soil
                        } else {
                            out.cells[level - 1].name
                        },
                        false,
                    )
                ), "{soil} seed {seed} beside cactus");
            }
        }
        // Uniform, not merely occurring: same bounds
        // as the distribution pin (~85/height expected
        // over 256 seeds; fixed/biased draws fail).
        assert_eq!(counts[0], 0);
        for height in 1..=3 {
            assert!(
                (64..=108).contains(&counts[height]),
                "height {height} count {} outside uniform \
                 bounds 64..=108",
                counts[height]
            );
        }
    }

    #[test]
    fn sugar_cane_shore_survival_y_levels() {
        // Soil height 62, LEVEL with the top water block
        // at y=62 => first cane cell at y=63. Native
        // `can_survive` wants water beside the soil at
        // the soil's own y; Horizon `survives` checks
        // soil only (helper doc).
        assert_eq!(sugar_cane_shore_origin_y(62, 62),
            Some(63));
        // Every off-by-one pairing is rejected, above
        // all the old stamped pairing (soil 63, water
        // top 62, cane 64) whose water sat diagonally
        // below the soil and popped natively.
        assert_eq!(sugar_cane_shore_origin_y(63, 62), None);
        assert_eq!(sugar_cane_shore_origin_y(61, 62), None);
        assert_eq!(sugar_cane_shore_origin_y(62, 63), None);
        assert_eq!(sugar_cane_shore_origin_y(62, 61), None);
        // Exhaustive over a wide band: (62, 62) -> 63 is
        // the ONLY accepting pairing, so no shifted gate
        // can stamp cane at 62 (in the soil/water level)
        // or 64 (floating above the water adjacency).
        for soil in -128..=256 {
            for water in -128..=256 {
                let expected = (soil == 62 && water == 62)
                    .then_some(63);
                assert_eq!(
                    sugar_cane_shore_origin_y(soil, water),
                    expected,
                    "soil {soil}, top water {water}"
                );
            }
        }
        // Total at the extremes: no overflow panic (an
        // eager `soil_height + 1` overflowed at MAX).
        for soil in [i32::MIN, -1, 0, 61, 62, 63, i32::MAX] {
            for water in [i32::MIN, 61, 62, 63, i32::MAX] {
                let expected = (soil == 62 && water == 62)
                    .then_some(63);
                assert_eq!(
                    sugar_cane_shore_origin_y(soil, water),
                    expected,
                    "soil {soil}, top water {water}"
                );
            }
        }
        // Usable in const context (integrator may pin the
        // levels at compile time).
        const SHORE: Option<i32> =
            sugar_cane_shore_origin_y(62, 62);
        assert_eq!(SHORE, Some(63));
        // The derived origin is where the preset actually
        // stamps its first cell (not 62, not 64).
        let origin_y = sugar_cane_shore_origin_y(62, 62)
            .unwrap();
        let mut rng = LegacyRandom::new(9);
        let out = sugar_cane_cells((0, origin_y, 0),
            &mut rng, air).unwrap();
        assert_eq!(out.cells[0].pos, (0, 63, 0));
        assert!(out.cells.iter()
            .all(|c| (63..=65).contains(&c.pos.1)));
    }

    #[test]
    fn sugar_cane_soil62_origin63_survives_validation() {
        // Worldgen validation (`reeds` arm, valid soil):
        // a non-border base cell is deleted unless water
        // sits horizontally adjacent at cane_y - 1, i.e.
        // beside the soil. Border cells are exempt, so
        // only the non-border case can prove survival.
        let validation_removes =
            |cane_y: i32, top_water_y: i32, border: bool| {
                !border && top_water_y != cane_y - 1
            };
        // Corrected pairing: soil 62, water top 62 beside
        // the soil, cane origin 63 => water at 63 - 1.
        let origin_y = sugar_cane_shore_origin_y(62, 62)
            .expect("soil62/water62 is the shore pairing");
        assert_eq!(origin_y, 63);
        assert!(!validation_removes(origin_y, 62, false),
            "soil62/origin63 must survive validation");
        // The preset stamps its base cell at that origin.
        let mut rng = LegacyRandom::new(9);
        let out = sugar_cane_cells((0, origin_y, 0),
            &mut rng, air).unwrap();
        assert_eq!(out.cells[0].pos, (0, 63, 0));
        assert!(!validation_removes(
            out.cells[0].pos.1, 62, false));
        // Supervisor defect: old gate soil 63 / origin 64
        // / water 62 left air beside the soil at y=63, so
        // validation deleted every non-border base cell
        // (border exemption masked it at chunk edges).
        assert_eq!(sugar_cane_shore_origin_y(63, 62), None);
        assert!(validation_removes(64, 62, false),
            "old origin64/water62 is deleted non-border");
        assert!(!validation_removes(64, 62, true),
            "border cells are validation-exempt");
    }

    #[test]
    fn sugar_cane_shore_soil_is_native_horizon_intersection() {
        // Full vanilla width, exhaustive: exactly the
        // eight native `can_survive` (reeds) and
        // `features::survives` (sugar_cane) soils,
        // prefixed or short. Podzol / coarse dirt /
        // moss block are the widening: the former
        // five-soil owner made `block_tick` pop base
        // cane on them (regression, predicate doc).
        for top in ["grass_block", "dirt", "podzol",
                    "coarse_dirt", "sand", "red_sand",
                    "mud", "moss_block"] {
            assert!(sugar_cane_shore_soil_survives(top),
                "{top}");
            assert!(sugar_cane_shore_soil_survives(
                &format!("minecraft:{top}")), "{top}");
        }
        // Nothing wider, prefixed or short: clay (the
        // deleted caller drift), shared-`SOIL` extras,
        // pale moss / muddy roots, suspicious blocks,
        // near-miss names, stacked cane (the tick
        // arm's own case, not soil) and non-soils.
        for top in ["clay", "mycelium", "farmland",
                    "rooted_dirt", "dirt_with_roots",
                    "dirt_path", "grass_path",
                    "pale_moss_block",
                    "muddy_mangrove_roots",
                    "suspicious_sand",
                    "suspicious_gravel", "sandstone",
                    "red_sandstone", "gravel", "stone",
                    "terracotta", "reeds", "sugar_cane",
                    "water", "flowing_water", "lava",
                    "air", "", "not_a_real_block"] {
            assert!(!sugar_cane_shore_soil_survives(top),
                "{top}");
            assert!(!sugar_cane_shore_soil_survives(
                &format!("minecraft:{top}")), "{top}");
        }
    }

    #[test]
    fn bedrock_short_names() {
        assert_eq!(bedrock_short_name("kelp"), Some("kelp"));
        assert_eq!(bedrock_short_name("cactus"),
            Some("cactus"));
        assert_eq!(bedrock_short_name("sugar_cane"),
            Some("reeds"));
        // Kelp body stamps the single Bedrock kelp id.
        assert_eq!(bedrock_short_name("kelp_plant"),
            Some("kelp"));
        // No live preset emits these Java names.
        assert_eq!(bedrock_short_name("bamboo"), None);
        assert_eq!(bedrock_short_name("stone"), None);
        // Dripstone is not a column preset: the wired
        // `live48::dripstone` entry owns its Bedrock
        // name/state mapping, so the preset rename
        // table must not claim either dripstone name,
        // bare or prefixed.
        assert_eq!(bedrock_short_name("dripstone_block"),
            None);
        assert_eq!(bedrock_short_name("pointed_dripstone"),
            None);
        assert_eq!(
            bedrock_short_name("minecraft:dripstone_block"),
            None
        );
        assert_eq!(
            bedrock_short_name("minecraft:pointed_dripstone"),
            None
        );
    }

    #[test]
    fn blocker_at_origin_plus_one_raw_placed_but_preset_not() {
        // Vendored quirk absorbed: vendored `place`
        // returns Ok(true) for this zero-cell column,
        // but the raw entry recomputes
        // placed = !cells.is_empty() exactly as the
        // presets do (down/horizontal pins require the
        // same on their raw paths), so no entry reports
        // placed with zero cells.
        let solid_above = |_: i32, y: i32, _: i32| {
            (y == 65).then_some("stone")
        };
        let mut rng = LegacyRandom::new(42);
        let raw = horizon_block_column_cells(
            &[ColumnLayer::new((3, 3), "cactus")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (0, 64, 0),
            &mut rng,
            solid_above,
        )
        .unwrap();
        assert!(raw.cells.is_empty());
        assert!(
            !raw.placed,
            "truncate-to-0 must not report placed"
        );
        for preset in [
            cactus_cells((0, 64, 0), &mut LegacyRandom::new(42),
                solid_above),
            badlands_cactus_cells((0, 64, 0),
                &mut LegacyRandom::new(42), solid_above),
            sugar_cane_cells((0, 64, 0),
                &mut LegacyRandom::new(42), solid_above),
        ] {
            let out = preset.unwrap();
            assert!(!out.placed && out.cells.is_empty());
        }
        // Kelp is no exception: non-water at origin+1 is
        // scan index 0 and truncates to zero cells, so the
        // preset normalization reports placed == false.
        let mut rng = LegacyRandom::new(42);
        let out = kelp_cells((0, 50, 0), 63, &mut rng,
            |_, y, _| Some(if y == 51 { "stone" } else { "water" }))
            .unwrap();
        assert!(!out.placed && out.cells.is_empty());
        // At origin+2 the origin cell survives alone.
        let mut rng = LegacyRandom::new(42);
        let out = kelp_cells((0, 50, 0), 63, &mut rng,
            |_, y, _| Some(if y == 52 { "stone" } else { "water" }))
            .unwrap();
        assert!(out.placed);
        assert_eq!(positions(&out), vec![(0, 50, 0)]);
    }

    #[test]
    fn remap_preset_cells_renames_and_clears_properties() {
        // stamp_feature_cells prefixes minecraft: and
        // forwards properties to put_states; the remap is
        // what makes sugar_cane -> minecraft:reeds with
        // default states.
        let mut rng = LegacyRandom::new(9);
        let out = remap_preset_cells(
            sugar_cane_cells((0, 64, 0), &mut rng, air).unwrap(),
        )
        .unwrap();
        assert!(out.placed && !out.cells.is_empty());
        assert!(out.cells.iter().all(|c| c.name == "reeds"
            && c.properties.is_empty()));
        // Kelp body/head both stamp as `kelp`; the
        // head's age survives as `kelp_age` (full pin
        // in `kelp_body_head_layers_and_age`), body
        // cells carry no state.
        let mut rng = LegacyRandom::new(9);
        let out = remap_preset_cells(
            kelp_cells((0, 50, 0), 63, &mut rng, air).unwrap(),
        )
        .unwrap();
        assert!(out.cells.iter().all(|c| c.name == "kelp"));
        let (body, head) =
            out.cells.split_at(out.cells.len() - 1);
        assert!(body.iter().all(|c| c.properties.is_empty()));
        assert!(matches!(head[0].properties.as_slice(),
            [("kelp_age", _)]));
        // Non-preset outcomes are rejected whole, so a
        // dripstone column can never be silently renamed
        // or stripped of its properties by this path.
        let mut rng = LegacyRandom::new(9);
        let raw = horizon_block_column_cells(
            &[ColumnLayer::with_properties(
                (1, 1),
                "pointed_dripstone",
                &[("vertical_direction", "up")],
            )],
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap();
        assert!(remap_preset_cells(raw).is_err());
        assert_eq!(bedrock_short_name("sugar_cane"), Some("reeds"));
        assert_eq!(bedrock_short_name("kelp"), Some("kelp"));
        assert_eq!(bedrock_short_name("stone"), None);
    }

    #[test]
    fn dripstone_stack_is_not_a_column_preset() {
        // Production dripstone is wired outside this
        // file: `live48::dripstone` (speleothem cluster
        // + large dripstone) from
        // `worldgen::place_dripstone_attempts`, with its
        // own Bedrock name/state mapping. There is no
        // dripstone preset here, so the generic entry
        // must carry the wired entry's cell shape --
        // `dripstone_block` base plus `pointed_dripstone`
        // carrying exactly `thickness` +
        // `vertical_direction` -- untouched in both
        // growth directions, and the preset remap must
        // reject the whole stack instead of renaming
        // it or stripping those properties.
        for up in [true, false] {
            let (direction, vertical, pointed_props,
                 expected): (
                ColumnDirection,
                &'static str,
                &'static [(&'static str, &'static str)],
                Vec<(i32, i32, i32)>,
            ) = if up {
                (
                    ColumnDirection::Up,
                    "up",
                    &[
                        ("thickness", "tip"),
                        ("vertical_direction", "up"),
                    ][..],
                    vec![(0, 64, 0), (0, 65, 0), (0, 66, 0)],
                )
            } else {
                (
                    ColumnDirection::Down,
                    "down",
                    &[
                        ("thickness", "tip"),
                        ("vertical_direction", "down"),
                    ][..],
                    vec![(0, 64, 0), (0, 63, 0), (0, 62, 0)],
                )
            };
            let mut rng = LegacyRandom::new(9);
            let out = horizon_block_column_cells(
                &[
                    ColumnLayer::new((1, 1),
                        "dripstone_block"),
                    ColumnLayer::with_properties(
                        (2, 2),
                        "pointed_dripstone",
                        pointed_props,
                    ),
                ],
                direction,
                AllowedPlacement::MatchingBlocks(&[
                    "air", "cave_air",
                ]),
                false,
                (0, 64, 0),
                &mut rng,
                air,
            )
            .unwrap();
            assert!(out.placed, "{vertical}");
            assert_eq!(positions(&out), expected,
                "{vertical}");
            assert_eq!(
                out.cells.iter().map(|c| c.name)
                    .collect::<Vec<_>>(),
                vec![
                    "dripstone_block",
                    "pointed_dripstone",
                    "pointed_dripstone",
                ],
                "{vertical}"
            );
            // Base carries no state; each pointed cell
            // carries exactly the two layer properties
            // (palette defaults such as `waterlogged`
            // stripped, nothing renamed to the Bedrock
            // `dripstone_thickness`/`hanging` forms --
            // that translation is the wired entry's).
            assert!(out.cells[0].properties.is_empty(),
                "{vertical}");
            for cell in &out.cells[1..] {
                assert_eq!(cell.properties.len(), 2,
                    "{vertical}: {cell:?}");
                assert!(cell.properties
                    .contains(&("thickness", "tip")),
                    "{vertical}: {cell:?}");
                assert!(cell.properties.contains(
                    &("vertical_direction", vertical)),
                    "{vertical}: {cell:?}");
            }
            // Rejected whole: the up stack is a
            // contiguous column, so it reaches the
            // stamp-name check and fails there; the
            // down stack is not an upward preset
            // column at all. Either way nothing is
            // renamed or stripped for stamping here.
            assert!(remap_preset_cells(out).is_err(),
                "{vertical}");
        }
    }

    #[test]
    fn sugar_cane_generated_cells_carry_no_age() {
        // Generated sugar cane is default-state cane:
        // unlike the kelp head, this preset makes no
        // `age` draw, so no cell at any height may
        // carry `age` (or a mistranslated `kelp_age`).
        // Empty properties are what make the stamp
        // land on default-age Bedrock `reeds`; an aged
        // cell here would silently change growth state
        // at generation time. Every height 1..=3 must
        // occur, so the tip is checked at each height,
        // not only on a height-1 column.
        let mut heights = [false; 4];
        for seed in 0..256 {
            let mut rng = LegacyRandom::new(seed);
            let out =
                sugar_cane_cells((2, 64, 2), &mut rng, air)
                    .unwrap();
            assert!(out.placed, "seed {seed}");
            assert!(
                (1..=3).contains(&out.cells.len()),
                "seed {seed}: height {}",
                out.cells.len()
            );
            heights[out.cells.len()] = true;
            for (i, cell) in out.cells.iter().enumerate() {
                assert_eq!(
                    cell.pos,
                    (2, 64 + i as i32, 2),
                    "seed {seed}"
                );
                assert_eq!(cell.name, "sugar_cane",
                    "seed {seed}");
                assert!(
                    cell.properties.is_empty(),
                    "seed {seed}: generated sugar cane \
                     must carry no age/state, got {:?}",
                    cell.properties
                );
                assert!(
                    !cell.properties.iter().any(|(key, _)| {
                        *key == "age" || *key == "kelp_age"
                    }),
                    "seed {seed}: age key on generated cane"
                );
            }
            let expected = positions(&out);
            let remapped = remap_preset_cells(out).unwrap();
            assert_eq!(positions(&remapped), expected,
                "seed {seed}");
            assert!(
                remapped.cells.iter().all(|c| {
                    c.name == "reeds"
                        && c.properties.is_empty()
                }),
                "seed {seed}: remapped reeds must stamp \
                 default age, got {:?}",
                remapped
                    .cells
                    .iter()
                    .map(|c| (c.name, &c.properties))
                    .collect::<Vec<_>>()
            );
        }
        assert_eq!(
            heights,
            [false, true, true, true],
            "sugar cane heights 1, 2 and 3 all occur"
        );
        // Truncation keeps the same invariant: a blocker
        // at origin+2 leaves the single origin cell,
        // still ageless through the remap; a blocker at
        // origin+1 leaves no cell to stamp at all.
        for (blocker_y, expected_len) in [(66, 1), (65, 0)] {
            let mut rng = LegacyRandom::new(9);
            let out = sugar_cane_cells(
                (0, 64, 0),
                &mut rng,
                |_: i32, y: i32, _: i32| {
                    (y == blocker_y).then_some("stone")
                },
            )
            .unwrap();
            assert_eq!(out.cells.len(), expected_len,
                "blocker at y={blocker_y}");
            assert_eq!(out.placed, expected_len > 0,
                "blocker at y={blocker_y}");
            assert!(out.cells.iter().all(|c| {
                c.name == "sugar_cane"
                    && c.properties.is_empty()
            }));
            let remapped = remap_preset_cells(out).unwrap();
            assert_eq!(remapped.cells.len(), expected_len);
            assert!(remapped.cells.iter().all(|c| {
                c.name == "reeds" && c.properties.is_empty()
            }));
        }
    }

    #[test]
    fn remap_kelp_age_boundaries_and_prefixed_names() {
        // The remap validates the head age against the
        // Bedrock `kelp_age` range 0..=25 (wider than the
        // drawn 20..=23): both endpoints must survive
        // translation, while just-outside and non-numeric
        // ages error whole instead of stamping a default
        // state. Prefixed Java names normalize the same
        // as short ones, body and head alike. Cells form
        // the contiguous column the remap requires
        // (body at 50, head directly above at 51); a
        // same-position pair is rejected whole.
        let cell = |y, name, properties| {
            crate::features::HorizonPlacedCell {
                pos: (0, y, 0),
                name,
                properties,
            }
        };
        for age in ["0", "25"] {
            let out = remap_preset_cells(HorizonFeatureOutcome {
                placed: false,
                cells: vec![
                    cell(50, "minecraft:kelp_plant", vec![]),
                    cell(51, "minecraft:kelp",
                        vec![("age", age)]),
                ],
            })
            .unwrap();
            assert!(out.placed,
                "non-empty outcome normalizes placed");
            assert!(out.cells.iter()
                .all(|c| c.name == "kelp"));
            assert!(out.cells[0].properties.is_empty());
            assert_eq!(out.cells[1].properties,
                vec![("kelp_age", age)],
                "boundary age {age} preserved");
        }
        for age in ["-1", "26", "", "old"] {
            assert!(remap_preset_cells(HorizonFeatureOutcome {
                placed: true,
                cells: vec![cell(50, "kelp",
                    vec![("age", age)])],
            })
            .is_err(), "age {age:?} must error whole");
        }
    }

    #[test]
    fn air_answering_closure_no_longer_truncates_kelp() {
        // Pass6 contract pin: kelp allows water-or-air (the
        // scan tests one cell above the tip), so a closure
        // answering air for open water grows the full
        // sampled height, bounded only by the sea-level
        // clip. The snapshot closure is still required at
        // the call site to see overlay obstructions.
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 50, 0), 63, &mut rng, air)
                .unwrap();
            assert!((1..=11).contains(&out.cells.len()));
            assert!(out.cells.iter().all(|c| c.pos.1 < 63));
        }
    }

    #[test]
    fn kelp_reaches_surface_under_realistic_snapshot() {
        // Regression for the pass6 bug: with the real
        // feature_snapshot answers (water below SEA_LEVEL,
        // air at/above), water-only matching truncated at
        // the surface scan cell — origin 62 gave ZERO cells
        // and no column ever reached y=62, where the local
        // loop `height + dy < SEA_LEVEL` stamps up to 62.
        let snap = |_: i32, y: i32, _: i32| {
            (y < 63).then_some("water")
        };
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 62, 0), 63, &mut rng, snap)
                .unwrap();
            assert_eq!(positions(&out), vec![(0, 62, 0)],
                "shallowest kelp site keeps its one cell");
        }
        // From origin 58 a sampled height >= 5 tops at 62
        // (height >= 6 writes at/above 63, clipped); some
        // seed in range must reach it, none may pass it.
        let mut reached_surface = false;
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = kelp_cells((0, 58, 0), 63, &mut rng, snap)
                .unwrap();
            assert!(out.cells.iter().all(|c| c.pos.1 <= 62));
            reached_surface |=
                out.cells.last().unwrap().pos.1 == 62;
        }
        assert!(reached_surface,
            "some seed tops kelp at SEA_LEVEL - 1");
        // A solid obstruction still truncates under
        // water-or-air: stone at origin+2 => origin only.
        let mut rng = LegacyRandom::new(3);
        let out = kelp_cells((0, 58, 0), 63, &mut rng,
            |_, y, _| match y {
                60 => Some("stone"),
                y if y < 63 => Some("water"),
                _ => None,
            }).unwrap();
        assert_eq!(positions(&out), vec![(0, 58, 0)]);
    }

    #[test]
    fn kelp_caller_snapshot_extent_covers_vanilla_body() {
        // Caller-snapshot form of the vanilla body pin:
        // `worldgen::decorate_kelp` hands `kelp_cells` a
        // finite snapshot, `origin ..= origin +
        // KELP_CALLER_SNAPSHOT_TOP_OFFSET`, with missing
        // keys outside it -- not the unbounded closures
        // above. That extent must cover the whole
        // vanilla draw (body uniform 0..=10 under one
        // tip, total 1..=11) plus the clearance cell
        // above the tallest tip, without capping or
        // blinding it: same seed, bounded snapshot vs
        // unbounded realistic water, identical cells
        // and RNG stream, and no read ever lands
        // outside the snapshot. Origin 50 / sea 63
        // keeps the clip out of the way so every body
        // height 0..=10 must occur; origin 58 crosses
        // the surface inside the snapshot (water below
        // sea, air at/above) and must still match.
        assert_eq!(KELP_BODY_HEIGHT, (0, 10));
        assert_eq!(
            KELP_CALLER_SNAPSHOT_TOP_OFFSET,
            KELP_BODY_HEIGHT.1 + 1
        );
        let shape = |out: &HorizonFeatureOutcome| {
            out.cells
                .iter()
                .map(|c| {
                    (c.pos, c.name, c.properties.clone())
                })
                .collect::<Vec<_>>()
        };
        let mut seen_body = [false; 11];
        let mut max_consulted = i32::MIN;
        for (origin_y, sea_level) in [(50, 63), (58, 63)] {
            let snapshot_top = origin_y
                + KELP_CALLER_SNAPSHOT_TOP_OFFSET;
            for seed in 0..512 {
                let mut rng = LegacyRandom::new(seed);
                let unbounded = kelp_cells(
                    (0, origin_y, 0),
                    sea_level,
                    &mut rng,
                    |_, y, _| {
                        (y < sea_level).then_some("water")
                    },
                )
                .unwrap();
                let unbounded_next = rng.next_long();
                let consulted_lo =
                    std::cell::Cell::new(i32::MAX);
                let consulted_hi =
                    std::cell::Cell::new(i32::MIN);
                let mut rng = LegacyRandom::new(seed);
                let bounded = kelp_cells(
                    (0, origin_y, 0),
                    sea_level,
                    &mut rng,
                    |_, y, _| {
                        consulted_lo.set(
                            consulted_lo.get().min(y),
                        );
                        consulted_hi.set(
                            consulted_hi.get().max(y),
                        );
                        if !(origin_y..=snapshot_top)
                            .contains(&y)
                        {
                            None
                        } else if y < sea_level {
                            Some("water")
                        } else {
                            Some("air")
                        }
                    },
                )
                .unwrap();
                assert_eq!(
                    shape(&bounded),
                    shape(&unbounded),
                    "seed {seed} origin {origin_y}: \
                     bounded caller snapshot must not \
                     cap or blind the draw"
                );
                assert_eq!(
                    rng.next_long(),
                    unbounded_next,
                    "seed {seed} origin {origin_y}"
                );
                assert!(
                    consulted_lo.get() > origin_y
                        && consulted_hi.get()
                            <= snapshot_top,
                    "seed {seed} origin {origin_y}: \
                     consulted {}..={}, snapshot \
                     {origin_y}..={snapshot_top}",
                    consulted_lo.get(),
                    consulted_hi.get()
                );
                if origin_y == 50 {
                    max_consulted = max_consulted
                        .max(consulted_hi.get());
                    assert!((1..=11)
                        .contains(&bounded.cells.len()));
                    let (body, head) = bounded
                        .cells
                        .split_at(bounded.cells.len() - 1);
                    assert!(body.iter().all(|c| {
                        c.name == "kelp_plant"
                            && c.properties.is_empty()
                    }));
                    assert_eq!(head[0].name, "kelp");
                    // Snapshot top is the clearance
                    // cell above the tallest tip
                    // (origin+10), never a stamped cell.
                    assert!(bounded
                        .cells
                        .iter()
                        .all(|c| c.pos.1 < snapshot_top));
                    seen_body[body.len()] = true;
                }
            }
        }
        assert_eq!(
            seen_body, [true; 11],
            "kelp body 0..=10 all occur under the \
             bounded caller snapshot"
        );
        assert_eq!(
            max_consulted,
            50 + KELP_CALLER_SNAPSHOT_TOP_OFFSET,
            "tallest sample reads its clearance cell \
             at the snapshot top"
        );
    }

    #[test]
    fn land_column_needs_clearance_above_tip() {
        // Headroom rule pinned, relative to the sampled
        // height (badlands now draws uniform 1..=3 like
        // desert, so no fixed height is assumed): a
        // blocker one cell above the tip — never written
        // — truncates the tip cell. Integrator: this is
        // the one deliberate difference from the local
        // loops, which only overwrote their own cells.
        let mut rng = LegacyRandom::new(9);
        let full = badlands_cactus_cells((0, 64, 0), &mut rng,
            air)
            .unwrap();
        let height = full.cells.len() as i32;
        assert!((1..=3).contains(&height));
        let full_positions = positions(&full);
        // Tip is origin+height-1; blocker at origin+height.
        let above_tip = 64 + height;
        let mut rng = LegacyRandom::new(9);
        let out = badlands_cactus_cells((0, 64, 0), &mut rng,
            |_: i32, y: i32, _: i32| {
                (y == above_tip).then_some("stone")
            })
            .unwrap();
        assert_eq!(
            positions(&out).as_slice(),
            &full_positions[..full_positions.len() - 1]
        );
        // Blocker one higher still is never scanned.
        let unscanned = above_tip + 1;
        let mut rng = LegacyRandom::new(9);
        let out = badlands_cactus_cells((0, 64, 0), &mut rng,
            |_: i32, y: i32, _: i32| {
                (y == unscanned).then_some("stone")
            })
            .unwrap();
        assert_eq!(positions(&out), full_positions);
    }

    #[test]
    fn live_preset_output_stamps_bedrock_names_in_order() {
        // Output effect at the production stamp boundary:
        // preset + remap yields contiguous cells whose
        // `minecraft:{name}` stamp names are Bedrock names.
        let mut rng = LegacyRandom::new(9);
        let out = remap_preset_cells(
            badlands_cactus_cells((3, 64, 3), &mut rng, air)
                .unwrap(),
        )
        .unwrap();
        let stamped: Vec<_> = out.cells.iter()
            .map(|c| (c.pos, format!("minecraft:{}", c.name)))
            .collect();
        // Badlands height is the shared uniform 1..=3
        // draw, so the stamped column is contiguous
        // cactus from the origin, length in 1..=3.
        assert!((1..=3).contains(&stamped.len()));
        assert!(stamped.iter().enumerate().all(|(i, cell)|
            cell.0 == (3, 64 + i as i32, 3)
                && cell.1 == "minecraft:cactus"));
        let mut rng = LegacyRandom::new(9);
        let out = remap_preset_cells(
            sugar_cane_cells((3, 64, 3), &mut rng, air).unwrap(),
        )
        .unwrap();
        assert!(out.cells.iter().enumerate().all(|(i, c)|
            c.pos == (3, 64 + i as i32, 3) && c.name == "reeds"));
    }

    #[test]
    fn minecraft_prefixed_names_normalize_and_dedupe() {
        // Caller closures / dimensions terrain already use
        // `minecraft:`-prefixed names; layer and allowed
        // names accept the same form, normalized once in
        // JSON, duplicates collapsed (holder-set semantics).
        let json = block_column_json(
            &[ColumnLayer::new((2, 2), "minecraft:cactus")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&[
                "air",
                "minecraft:air",
                "minecraft:cave_air",
            ]),
            false,
        )
        .unwrap();
        assert_eq!(json.matches("\"minecraft:air\"").count(), 1);
        assert!(json.contains("\"id\":\"minecraft:cactus\""));
        assert!(!json.contains("minecraft:minecraft:"));
        // End to end through Horizon decode/place.
        let mut rng = LegacyRandom::new(42);
        let out = horizon_block_column_cells(
            &[ColumnLayer::new((2, 2), "minecraft:cactus")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["minecraft:air"]),
            false,
            (0, 64, 0),
            &mut rng,
            air,
        )
        .unwrap();
        assert_eq!(positions(&out), vec![(0, 64, 0), (0, 65, 0)]);
        assert!(out.cells.iter().all(|c| c.name == "cactus"));
        // Other namespaces / double prefix: rejected
        // before any RNG draw, never silently rewritten.
        for bad in ["custom:cactus", "minecraft:minecraft:cactus",
                    "minecraft:"] {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            assert!(horizon_block_column_cells(
                &[ColumnLayer::new((1, 1), bad)],
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
                (0, 64, 0),
                &mut rng,
                air,
            )
            .is_err(), "{bad}");
            assert_eq!(rng.next_long(), untouched.next_long());
        }
        assert!(block_column_json(
            &[ColumnLayer::new((1, 1), "cactus")],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["custom:air"]),
            false,
        )
        .is_err());
        // Remap names accept the prefixed form too.
        assert_eq!(bedrock_short_name("minecraft:sugar_cane"),
            Some("reeds"));
        assert_eq!(bedrock_short_name("minecraft:kelp"),
            Some("kelp"));
        assert_eq!(bedrock_short_name("custom:sugar_cane"), None);
    }

    #[test]
    fn json_is_exactly_the_vendored_shape() {
        // Exact pin (not substring): catches duplicate
        // keys, stray fields and provider-shape drift
        // that Horizon's lenient decode might accept
        // silently while changing semantics.
        let json = block_column_json(
            &[ColumnLayer::with_properties(
                (1, 2),
                "pointed_dripstone",
                &[("vertical_direction", "up")],
            )],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(&["air"]),
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":1,\"max_inclusive\":2},\
             \"provider\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:pointed_dripstone\",\
             \"properties\":{\"vertical_direction\":\"up\"}}}}],\
             \"direction\":\"up\",\"allowed_placement\":\
             {\"type\":\"minecraft:matching_blocks\",\
             \"blocks\":[\"minecraft:air\"]},\
             \"prioritize_tip\":true}"
        );
        let json = block_column_json(
            &[ColumnLayer::new((3, 3), "basalt")],
            ColumnDirection::Down,
            AllowedPlacement::True,
            false,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":3,\"provider\":{\"type\":\
             \"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:basalt\"}}}],\
             \"direction\":\"down\",\"allowed_placement\":\
             {\"type\":\"minecraft:true\"},\
             \"prioritize_tip\":false}"
        );
    }

    #[test]
    fn input_size_caps_error_before_any_rng_draw() {
        // Overlong names, property lists and allowed
        // lists are rejected by validation, so the
        // wrapper never builds unbounded JSON.
        let long_name: &'static str =
            Box::leak("a".repeat(MAX_NAME_LEN + 1).into_boxed_str());
        let many_props: &'static [(&'static str, &'static str)] =
            Box::leak(
                (0..=MAX_PROPERTIES_PER_LAYER)
                    .map(|i| {
                        (
                            Box::leak(
                                format!("p{i}").into_boxed_str(),
                            ) as &'static str,
                            "v",
                        )
                    })
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            );
        let many_allowed: &'static [&'static str] =
            Box::leak(vec!["air"; MAX_ALLOWED_BLOCKS + 1]
                .into_boxed_slice());
        for (layers, allowed) in [
            (
                &[ColumnLayer::new((1, 1), long_name)][..],
                AllowedPlacement::True,
            ),
            (
                &[ColumnLayer::with_properties(
                    (1, 1),
                    "stone",
                    many_props,
                )][..],
                AllowedPlacement::True,
            ),
            (
                &[ColumnLayer::new((1, 1), "stone")][..],
                AllowedPlacement::MatchingBlocks(many_allowed),
            ),
        ] {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            assert!(horizon_block_column_cells(
                layers,
                ColumnDirection::Up,
                allowed,
                false,
                (0, 64, 0),
                &mut rng,
                air,
            )
            .is_err());
            assert_eq!(rng.next_long(), untouched.next_long());
        }
        // Boundary values are accepted (JSON only: a
        // 128-byte name is not a palette block, so decode
        // would error for a different, stated reason).
        let at_cap_name: &'static str =
            Box::leak("a".repeat(MAX_NAME_LEN).into_boxed_str());
        let at_cap_allowed: &'static [&'static str] =
            Box::leak(vec!["air"; MAX_ALLOWED_BLOCKS]
                .into_boxed_slice());
        assert!(block_column_json(
            &[ColumnLayer::new((1, 1), at_cap_name)],
            ColumnDirection::Up,
            AllowedPlacement::MatchingBlocks(at_cap_allowed),
            false,
        )
        .is_ok());
        // Height/layer caps: exactly at cap builds,
        // one past errors (over-cap pinned earlier).
        let at_cap = vec![
            ColumnLayer::new((0, MAX_LAYER_HEIGHT), "stone");
            (MAX_TOTAL_HEIGHT / MAX_LAYER_HEIGHT) as usize
        ];
        assert!(block_column_json(
            &at_cap,
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .is_ok());
        let max_layers =
            vec![ColumnLayer::new((0, 0), "stone"); MAX_LAYERS];
        assert!(block_column_json(
            &max_layers,
            ColumnDirection::Up,
            AllowedPlacement::True,
            false,
        )
        .is_ok());
    }

    #[test]
    fn every_direction_writes_along_its_step() {
        for direction in [
            ColumnDirection::Down,
            ColumnDirection::Up,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_column_cells(
                &[ColumnLayer::new((3, 3), "stone")],
                direction,
                AllowedPlacement::True,
                false,
                (10, 64, 10),
                &mut rng,
                air,
            )
            .unwrap();
            let step = direction.step();
            let want: Vec<_> = (0..3)
                .map(|i| {
                    (
                        10 + step[0] * i,
                        64 + step[1] * i,
                        10 + step[2] * i,
                    )
                })
                .collect();
            assert_eq!(positions(&out), want, "{direction:?}");
        }
    }

    #[test]
    fn cells_in_nether_shapes_and_bad_bounds() {
        // The production `_in` caller is dimensions'
        // `stamp_nether_column` (bounds 0..=127, sea
        // level 31): weeping Down, twisting Up and
        // basalt Up are ALL air-only (matching air);
        // the caller per-cell clip is a second,
        // independent stop, not a substitute for the
        // scan truncating below non-air.
        let air_read = |_: i32, _: i32, _: i32| None;
        // Weeping: fixed 5 down, stone at origin-3 is
        // scan index 2, truncating to 2 cells.
        let mut rng = LegacyRandom::new(42);
        let out = horizon_block_column_cells_in(
            &[ColumnLayer::new((5, 5), "weeping_vines")],
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&["air"]),
            false,
            (0, 100, 0),
            &mut rng,
            &|_: i32, y: i32, _: i32| {
                (y == 97).then_some("minecraft:stone")
            },
            None,
            0,
            127,
            31,
            12345,
        )
        .unwrap();
        assert_eq!(positions(&out), vec![(0, 100, 0), (0, 99, 0)]);
        assert!(out.cells.iter().all(|c| c.name == "weeping_vines"));
        // Twisting: the preset rolls its goal 1..=8
        // first and stamps exactly that many cells up
        // from the origin, all one name (distribution
        // pinned by
        // `twisting_vines_goal_height_is_uniform_1_to_8`).
        for seed in 0..32 {
            let mut rng = LegacyRandom::new(seed);
            let out = twisting_vines_cells(
                (3, 40, 3),
                &mut rng,
                &air_read,
                31,
                seed,
            )
            .unwrap();
            assert!((1..=8).contains(&out.cells.len()));
            assert!(out.cells.iter().enumerate().all(|(i, c)| {
                c.pos == (3, 40 + i as i32, 3)
                    && c.name == "twisting_vines"
            }));
        }
        // Basalt: air-only placement (production
        // `air_only = true`). A solid read truncates
        // the scan -- it never writes through stone.
        // Horizon scan offset (module doc): the scan
        // tests origin+1 ..= origin+total and a
        // blocker at origin + k truncates to k - 1
        // cells. So a blocker at the tip cell
        // (origin + 2) keeps only the origin cell,
        // blocker at origin + 1 keeps nothing (origin
        // included, placed == false), and a blocker
        // one past the tip (origin + 3, the headroom
        // cell) cuts the tip, keeping 2. Open air
        // keeps all 3. The old pin asserted the
        // opposite (`True` writing through a
        // stone-flattened read); that shape is
        // deleted in production.
        for (blocker_y, want) in [
            (None, vec![(0, 40, 0), (0, 41, 0), (0, 42, 0)]),
            (Some(43), vec![(0, 40, 0), (0, 41, 0)]),
            (Some(42), vec![(0, 40, 0)]),
            (Some(41), vec![]),
        ] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_column_cells_in(
                &[ColumnLayer::new((3, 3), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                (0, 40, 0),
                &mut rng,
                &|_: i32, y: i32, _: i32| {
                    (Some(y) == blocker_y)
                        .then_some("minecraft:stone")
                },
                None,
                0,
                127,
                31,
                7,
            )
            .unwrap();
            assert_eq!(
                positions(&out),
                want,
                "basalt blocker_y={blocker_y:?}"
            );
            assert_eq!(out.placed, !want.is_empty());
            assert!(out.cells.iter().all(|c| c.name == "basalt"));
        }
        // Inverted bounds and an origin at the i32
        // extreme error before any RNG draw (features
        // wrapper validation, pinned through this entry
        // so the nether caller can rely on it).
        for (origin, min_y, max_y) in
            [((0, 40, 0), 127, 0), ((i32::MAX, 40, 0), 0, 127)]
        {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            assert!(horizon_block_column_cells_in(
                &[ColumnLayer::new((1, 1), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                origin,
                &mut rng,
                &air_read,
                None,
                min_y,
                max_y,
                31,
                7,
            )
            .is_err());
            assert_eq!(rng.next_long(), untouched.next_long());
        }
    }

    #[test]
    fn twisting_vines_goal_height_is_uniform_1_to_8() {
        // Supervisor defect pin: the old uniform layer
        // (2, 9) capped at 8 stamped cells never stamps
        // height 1 and stamps height 8 with probability
        // 2/8 = 25% (the 8 and capped 9 draws). The
        // preset rolls the goal 1..=8 first, so in open
        // air the stamped height equals that first draw
        // exactly — checked per seed against an
        // independently rolled goal, not just by range —
        // and each height 1..=8 occurs with probability
        // 1/8 (512 seeds, expected 64 per height; the
        // count band is over 4 sigma wide, so only a
        // skewed shape like the old one fails it: it
        // would put 0 at height 1 and ~128 at height 8).
        // Seeds are spaced, not consecutive: the goal is
        // the FIRST draw of a fresh Java LCG stream and
        // the bound is a power of two, so consecutive
        // small seeds are perfectly correlated there —
        // seeds 0..512 draw only 5 and 6 (goal 6/7),
        // which says nothing about the distribution.
        // Spacing by a large odd stride decorrelates the
        // first draw; every assert below is unchanged.
        assert_eq!(
            TWISTING_VINES_GOAL_PROVIDER,
            HeightProvider::Uniform(1, 8)
        );
        let mut counts = [0usize; 9];
        for seed in (0..512_i64).map(|i| i * 1_000_003) {
            let mut goal_rng = LegacyRandom::new(seed);
            let goal = 1 + goal_rng.next_int_bound_panic(8);
            let mut rng = LegacyRandom::new(seed);
            let out = twisting_vines_cells(
                (3, 40, 3),
                &mut rng,
                &air,
                31,
                seed,
            )
            .unwrap();
            assert!(out.placed, "seed {seed}");
            assert_eq!(
                out.cells.len(),
                goal as usize,
                "stamped height is the rolled goal, \
                 seed {seed}"
            );
            assert!(out.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (3, 40 + i as i32, 3)
                        && c.name == "twisting_vines"
                }
            ));
            counts[out.cells.len()] += 1;
        }
        assert_eq!(counts[0], 0, "no empty open-air column");
        for (height, &count) in
            counts.iter().enumerate().skip(1)
        {
            assert!(
                (32..=96).contains(&count),
                "height {height} count {count} of 512, \
                 expected ~64 (uniform 1..=8)"
            );
        }
        // Past-the-tip compensation, per rolled goal: a
        // blocker one cell above the tip
        // (`origin + goal + 1`, the ceiling touching the
        // tip) still stamps the full goal, a blocker
        // at the tip cell itself stamps goal - 1, and
        // a blocker at `origin + 1` stamps nothing.
        // Same spaced seeds as above, so goal 1 (where
        // the tip blocker and the origin+1 blocker are
        // the same cell) is actually exercised.
        for seed in (0..64_i64).map(|i| i * 1_000_003) {
            let mut goal_rng = LegacyRandom::new(seed);
            let goal = 1 + goal_rng.next_int_bound_panic(8);
            for (blocker_y, want) in [
                (40 + goal + 1, goal as usize),
                (40 + goal, goal as usize - 1),
                (41, 0),
            ] {
                let mut rng = LegacyRandom::new(seed);
                let out = twisting_vines_cells(
                    (3, 40, 3),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        (y == blocker_y)
                            .then_some("minecraft:stone")
                    },
                    31,
                    seed,
                )
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    want,
                    "goal {goal}, blocker y {blocker_y}, \
                     seed {seed}"
                );
                assert_eq!(out.placed, want > 0);
            }
        }
    }

    #[test]
    fn basalt_pillar_height_preset_is_uniform_3_to_9() {
        // The production basalt-pillar preset is the
        // dimensions caller's layer, not a preset fn in
        // this file: `stamp_nether_column` with height
        // (3, 9), cap 9, Up, air-only
        // (`AllowedPlacement::MatchingBlocks(&["air"])`,
        // dimensions.rs basalt-pillar arm), support
        // gated on the REAL floor name before the call
        // and re-clipped per cell by the caller
        // (ceiling / occupied overlay / terrain air).
        // Unlike the vine presets there is NO +1
        // tip-scan shift here, so in open air the
        // sampled height itself must be uniform 3..=9:
        // a shift to (2, 9) or (4, 10) or a fixed
        // height would each change the stamped
        // pillar, and a ceiling touching the tip
        // legitimately cuts the tip cell (headroom
        // rule, pinned in
        // `cells_in_nether_shapes_and_bad_bounds`).
        // The
        // fixed-(3, 3) basalt case in
        // `cells_in_nether_shapes_and_bad_bounds` pins
        // none of that, so pin the preset shape here.
        // Returns the outcome plus the stream's next
        // draw, cloned so a caller-owned stream can
        // make a repeat attempt from exactly the
        // post-attempt state.
        let basalt = |seed: i64,
                      rng: &mut LegacyRandom,
                      origin: (i32, i32, i32),
                      solid: bool| {
            let outcome = horizon_block_column_cells_in(
                &[ColumnLayer::new((3, 9), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                origin,
                rng,
                &|_: i32, _: i32, _: i32| {
                    solid.then_some("minecraft:stone")
                },
                None,
                0,
                127,
                31,
                seed,
            )
            .unwrap();
            (outcome, (*rng).clone().next_long())
        };
        // 700 seeds, expected 100 per height 3..=9
        // (sigma ~9.3); the 55..=145 band is over
        // 4 sigma wide, so only a skewed shape fails
        // it — e.g. a capped (3, 10) layer would pile
        // the 10 draws onto height 9 (~200), and a
        // (2, 9) shift would put ~88 columns at the
        // forbidden height 2 (caught by the range
        // assert first). Range alone would pass a
        // fixed height, so every height must occur.
        let mut counts = [0usize; 10];
        for seed in 0..700 {
            let (out, _) = basalt(
                seed,
                &mut LegacyRandom::new(seed),
                (0, 40, 0),
                false,
            );
            assert!(out.placed, "seed {seed}");
            assert!(
                (3..=9).contains(&out.cells.len()),
                "basalt height 3..=9, seed {seed}, got {}",
                out.cells.len()
            );
            // Contiguous up from the origin (floor + 1
            // at the caller), one name, write order =
            // bottom to top, tip at origin + height - 1
            // and never past the caller's cap of 9.
            assert!(out.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (0, 40 + i as i32, 0)
                        && c.name == "basalt"
                }
            ));
            counts[out.cells.len()] += 1;
            // Air-only placement: a solid read at every
            // cell blocks origin + 1, so the scan
            // truncates to ZERO cells (origin included)
            // -- the pillar never writes through stone
            // and the caller clip never even sees a
            // cell. The height draw is still consumed
            // exactly once (heights sample before the
            // scan), so the post-attempt stream matches
            // the open-air attempt at the same seed: no
            // re-roll on truncation.
            let (solid_out, solid_next) = basalt(
                seed,
                &mut LegacyRandom::new(seed),
                (0, 40, 0),
                true,
            );
            assert!(
                solid_out.cells.is_empty(),
                "solid read must truncate basalt to \
                 nothing, seed {seed}"
            );
            assert!(!solid_out.placed, "seed {seed}");
            let (_, air_next) = basalt(
                seed,
                &mut LegacyRandom::new(seed),
                (0, 40, 0),
                false,
            );
            assert_eq!(
                solid_next, air_next,
                "truncation re-rolled the height, \
                 seed {seed}"
            );
        }
        assert_eq!(
            &counts[..3],
            &[0, 0, 0],
            "no basalt column shorter than 3"
        );
        for (height, &count) in
            counts.iter().enumerate().skip(3)
        {
            assert!(
                (55..=145).contains(&count),
                "height {height} count {count} of 700, \
                 expected ~100 (uniform 3..=9)"
            );
        }
        // Same seed, moved origin: same sampled height,
        // cells translated with the origin (the height
        // draw keys on the RNG stream, not position),
        // and a repeat at the same origin is identical
        // in cells AND post-attempt stream. One attempt
        // consumes exactly the one uniform height draw
        // (`next_int_bound(7)`; the simple provider and
        // outcome finish draw nothing), so a repeat
        // attempt on the same stream consumes exactly
        // one more such draw: no per-cell, re-roll, or
        // repeat-only draw extends consumption and
        // shifts every later feature on the stream.
        let mut saw_taller_placed_repeat_draw = false;
        for seed in 0..64 {
            let (out, out_next) = basalt(
                seed,
                &mut LegacyRandom::new(seed),
                (0, 40, 0),
                false,
            );
            let (moved, moved_next) = basalt(
                seed,
                &mut LegacyRandom::new(seed),
                (5, 60, -3),
                false,
            );
            assert_eq!(
                moved.cells.len(),
                out.cells.len(),
                "seed {seed}"
            );
            assert!(moved.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (5, 60 + i as i32, -3)
                        && c.name == "basalt"
                }
            ));
            assert_eq!(
                moved_next, out_next,
                "seed {seed}: moved origin changed \
                 RNG consumption"
            );
            let (repeat, repeat_next) = basalt(
                seed,
                &mut LegacyRandom::new(seed),
                (0, 40, 0),
                false,
            );
            assert_eq!(
                positions(&repeat),
                positions(&out),
                "repeat is deterministic, seed {seed}"
            );
            assert_eq!(
                repeat_next, out_next,
                "seed {seed}: repeat extended \
                 RNG consumption"
            );
            // Exact consumption, then a sequential
            // repeat on one stream: heights are the
            // first two bound-7 draws and the stream
            // ends exactly after the second.
            let mut reference = LegacyRandom::new(seed);
            assert_eq!(
                out.cells.len(),
                (3 + reference.next_int_bound_panic(7)) as usize,
                "seed {seed}: height is the first draw"
            );
            assert_eq!(
                out_next,
                reference.clone().next_long(),
                "seed {seed}: attempt drew past its \
                 height draw"
            );
            let mut stream = LegacyRandom::new(seed);
            let (first, first_next) =
                basalt(seed, &mut stream, (0, 40, 0), false);
            assert_eq!(
                positions(&first),
                positions(&out),
                "seed {seed}: sequential first attempt"
            );
            assert_eq!(
                first_next, out_next,
                "seed {seed}: sequential first attempt \
                 consumption"
            );
            let (second, second_next) =
                basalt(seed, &mut stream, (0, 40, 0), false);
            assert!(second.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (0, 40 + i as i32, 0)
                        && c.name == "basalt"
                }
            ));
            assert_eq!(
                second.cells.len(),
                (3 + reference.next_int_bound_panic(7)) as usize,
                "seed {seed}: repeat height is the \
                 next height draw"
            );
            // Capture the post-second stream before
            // drawing the third height from the
            // reference, then make a third sequential
            // attempt on the same stream. Two attempts
            // alone would miss a stateful extra draw
            // (cache warm-up, attempt counter) that
            // only appears once a column has already
            // repeated; the third height must still
            // be exactly the next bound-7 draw, with
            // nothing drawn after it.
            let second_next_expected =
                reference.clone().next_long();
            assert_eq!(
                second_next, second_next_expected,
                "seed {seed}: repeat attempt extended \
                 RNG consumption"
            );
            let third_height =
                (3 + reference.next_int_bound_panic(7)) as usize;
            let (third, third_next) =
                basalt(seed, &mut stream, (0, 40, 0), false);
            assert!(third.placed, "seed {seed}");
            assert_eq!(
                third.cells.len(),
                third_height,
                "seed {seed}: third repeat height is \
                 the next height draw"
            );
            assert!(third.cells.iter().enumerate().all(
                |(i, c)| {
                    c.pos == (0, 40 + i as i32, 0)
                        && c.name == "basalt"
                }
            ));
            assert_eq!(
                third_next,
                reference.next_long(),
                "seed {seed}: third repeat attempt \
                 extended RNG consumption"
            );
            // Placed-column repeat (extension of the
            // repeat pin above): the sequential repeats
            // so far read air everywhere, so they never
            // prove a repeat cannot EXTEND a column
            // that is already stamped. Feed the first
            // attempt's cells back as
            // `minecraft:basalt` (air above them) and
            // attempt again at the same origin on the
            // same stream: origin+1 is basalt, not
            // air, so the air-only scan truncates at
            // k=1 -- zero cells, not placed, no
            // extension past the placed tip even when
            // this attempt's height draw is taller
            // than the placed column (witnessed below;
            // a basalt-as-replaceable or
            // origin-exemption-widening change would
            // stamp the taller column here). The
            // truncated repeat still consumes exactly
            // its one bound-7 height draw -- labelled
            // per seed/height below -- so it neither
            // refunds nor extends RNG consumption for
            // later features on the stream.
            let mut placed_reference =
                LegacyRandom::new(seed);
            for _ in 0..3 {
                let _ =
                    placed_reference.next_int_bound_panic(7);
            }
            let placed_repeat_height = (3
                + placed_reference.next_int_bound_panic(7))
                as usize;
            saw_taller_placed_repeat_draw |=
                placed_repeat_height > out.cells.len();
            let placed_top =
                40 + out.cells.len() as i32;
            let placed_repeat =
                horizon_block_column_cells_in(
                    &[ColumnLayer::new((3, 9), "basalt")],
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(
                        &["air"],
                    ),
                    false,
                    (0, 40, 0),
                    &mut stream,
                    &|x: i32, y: i32, z: i32| {
                        ((x, z) == (0, 0)
                            && (40..placed_top)
                                .contains(&y))
                        .then_some("minecraft:basalt")
                    },
                    None,
                    0,
                    127,
                    31,
                    seed,
                )
                .unwrap();
            assert!(
                placed_repeat.cells.is_empty(),
                "seed {seed}: placed-column repeat \
                 (placed height {}, repeat draw \
                 {placed_repeat_height}) extended \
                 the column: {:?}",
                out.cells.len(),
                positions(&placed_repeat)
            );
            assert!(
                !placed_repeat.placed,
                "seed {seed}: placed-column repeat \
                 (placed height {}, repeat draw \
                 {placed_repeat_height}) reported \
                 placed with no cells",
                out.cells.len()
            );
            assert_eq!(
                stream.clone().next_long(),
                placed_reference.next_long(),
                "seed {seed}: placed-column repeat \
                 (placed height {}, repeat draw \
                 {placed_repeat_height}) extended \
                 or refunded RNG consumption",
                out.cells.len()
            );
        }
        assert!(
            saw_taller_placed_repeat_draw,
            "no seed in 0..64 drew a taller \
             placed-column repeat; extension pin \
             unexercised"
        );
        // Exhaustive placed x repeat heights: for
        // EVERY placed height 3..=9 and EVERY repeat
        // draw 3..=9 -- the maximum 9 included
        // (taller than placed 3..=8, equal at the 9
        // cap) -- a repeat still writes nothing and
        // consumes exactly that one bound-7 draw:
        // no placed/repeat height pair at which a
        // repeat extends the stamped pillar or
        // shifts later features on the stream.
        let repeat_seeds: [i64; 7] =
            std::array::from_fn(|i| {
                let want = 3 + i as i32;
                (0..)
                    .find(|&seed| {
                        3 + LegacyRandom::new(seed)
                            .next_int_bound_panic(7)
                            == want
                    })
                    .unwrap()
            });
        for placed_height in 3..=9usize {
            let placed_top = 40 + placed_height as i32;
            for (i, &repeat_seed) in
                repeat_seeds.iter().enumerate()
            {
                let repeat_height = 3 + i;
                let mut rng = LegacyRandom::new(repeat_seed);
                let mut reference = rng.clone();
                assert_eq!(
                    3 + reference.next_int_bound_panic(7),
                    repeat_height as i32,
                    "repeat draw is {repeat_height}"
                );
                let repeat = horizon_block_column_cells_in(
                    &[ColumnLayer::new((3, 9), "basalt")],
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    false,
                    (0, 40, 0),
                    &mut rng,
                    &|x: i32, y: i32, z: i32| {
                        ((x, z) == (0, 0)
                            && (40..placed_top).contains(&y))
                        .then_some("minecraft:basalt")
                    },
                    None,
                    0,
                    127,
                    31,
                    repeat_seed,
                )
                .unwrap();
                assert!(
                    repeat.cells.is_empty() && !repeat.placed,
                    "placed height {placed_height}, repeat \
                     draw {repeat_height}: repeat extended \
                     the column: {:?}",
                    positions(&repeat)
                );
                assert_eq!(
                    rng.next_long(),
                    reference.next_long(),
                    "placed height {placed_height}, repeat \
                     draw {repeat_height}: repeat extended \
                     or refunded RNG consumption"
                );
            }
        }
    }

    #[test]
    fn placed_cactus_sugar_kelp_repeat_cannot_extend_rng_exact() {
        // Placed-column repeat parity with the basalt
        // pin above, for the three live plant presets:
        // stamp attempt one, feed its cells back under
        // their STAMPED Bedrock names (`cactus`,
        // `reeds` for sugar cane, `kelp` for kelp
        // body and head alike -- `remap_preset_cells`)
        // with the preset's allowed medium above
        // them, and attempt again at the same origin
        // on the same stream. The repeat must write
        // nothing: it cannot extend the placed column
        // even when its own height draw is taller
        // than the placed column (witnessed per
        // preset below; treating a placed plant cell
        // as replaceable/allowed, or exempting it
        // from the scan, would stamp that taller
        // column here).
        //
        // Mechanism differs per preset, and the RNG
        // pin follows it exactly:
        // * Cactus (air-only scan): a placed column
        //   of height >= 2 puts `cactus` at
        //   origin + 1, the first scan cell, so the
        //   scan truncates to zero after the one
        //   uniform 1..=3 height draw
        //   (`next_int_bound(3)`); no refund, no
        //   extra draw. Height 1 is NOT claimed: the
        //   origin is never scanned and a one-cell
        //   column leaves origin + 1 air, so nothing
        //   obstructs a repeat there.
        // * Sugar cane: the preset's non-air-origin
        //   guard sees stamped `reeds` at the origin
        //   and returns empty BEFORE any draw, at
        //   every placed height (height 1 included,
        //   unlike cactus/kelp); the repeat consumes
        //   exactly nothing.
        // * Kelp (water/air scan): placed height
        //   >= 2 puts stamped `kelp` at origin + 1,
        //   so the scan truncates to zero. Heights
        //   sample first (body `next_int_bound(11)`:
        //   `KELP_BODY_HEIGHT` 0..=10, total 1..=11),
        //   head constant), and a zero-cell
        //   truncation writes no head, so the repeat
        //   consumes the body-height draw only -- no
        //   `randomized_int` age draw
        //   (`next_int_bound(4)`) for a head that
        //   was never written. Height 1 not claimed,
        //   as cactus.
        let mut saw_taller_cactus_repeat = false;
        let mut saw_taller_sugar_repeat = false;
        let mut saw_taller_kelp_repeat = false;
        let mut saw_sugar_height_one_repeat = false;
        for seed in 0..256 {
            // Cactus: placed height is the first
            // bound-3 draw, repeat height the next.
            let mut reference = LegacyRandom::new(seed);
            let cactus_placed =
                (1 + reference.next_int_bound_panic(3)) as usize;
            let cactus_repeat_draw =
                (1 + reference.next_int_bound_panic(3)) as usize;
            let mut rng = LegacyRandom::new(seed);
            let placed =
                cactus_cells((0, 64, 0), &mut rng, air)
                    .unwrap();
            assert_eq!(
                placed.cells.len(),
                cactus_placed,
                "seed {seed}: cactus placed height"
            );
            assert!(placed
                .cells
                .iter()
                .all(|c| c.name == "cactus"));
            if cactus_placed >= 2 {
                saw_taller_cactus_repeat |=
                    cactus_repeat_draw > cactus_placed;
                let placed_top =
                    64 + cactus_placed as i32;
                let repeat = cactus_cells(
                    (0, 64, 0),
                    &mut rng,
                    &|x: i32, y: i32, z: i32| {
                        ((x, z) == (0, 0)
                            && (64..placed_top)
                                .contains(&y))
                        .then_some("minecraft:cactus")
                    },
                )
                .unwrap();
                assert!(
                    repeat.cells.is_empty()
                        && !repeat.placed,
                    "seed {seed}: placed cactus repeat \
                     (placed {cactus_placed}, repeat \
                     draw {cactus_repeat_draw}) \
                     extended: {:?}",
                    positions(&repeat)
                );
                assert_eq!(
                    rng.clone().next_long(),
                    reference.next_long(),
                    "seed {seed}: cactus repeat must \
                     consume exactly its bound-3 \
                     height draw"
                );
            }
            // Sugar cane: placed height is the first
            // bound-3 draw; the would-be repeat draw
            // is read off a clone, because the origin
            // guard must not consume it.
            let mut reference = LegacyRandom::new(seed);
            let sugar_placed =
                (1 + reference.next_int_bound_panic(3)) as usize;
            let sugar_repeat_draw = (1
                + reference.clone().next_int_bound_panic(3))
                as usize;
            let mut rng = LegacyRandom::new(seed);
            let placed =
                sugar_cane_cells((0, 64, 0), &mut rng, air)
                    .unwrap();
            assert_eq!(
                placed.cells.len(),
                sugar_placed,
                "seed {seed}: sugar placed height"
            );
            assert!(placed
                .cells
                .iter()
                .all(|c| c.name == "sugar_cane"));
            saw_taller_sugar_repeat |=
                sugar_repeat_draw > sugar_placed;
            saw_sugar_height_one_repeat |=
                sugar_placed == 1;
            let placed_top = 64 + sugar_placed as i32;
            let repeat = sugar_cane_cells(
                (0, 64, 0),
                &mut rng,
                &|x: i32, y: i32, z: i32| {
                    ((x, z) == (0, 0)
                        && (64..placed_top).contains(&y))
                    .then_some("minecraft:reeds")
                },
            )
            .unwrap();
            assert!(
                repeat.cells.is_empty() && !repeat.placed,
                "seed {seed}: placed sugar repeat \
                 (placed {sugar_placed}, would-be \
                 draw {sugar_repeat_draw}) extended: \
                 {:?}",
                positions(&repeat)
            );
            assert_eq!(
                rng.clone().next_long(),
                reference.next_long(),
                "seed {seed}: sugar repeat consumed \
                 RNG; the non-air-origin guard draws \
                 nothing"
            );
            // Kelp: placed total is body bound-11
            // (`KELP_BODY_HEIGHT` 0..=10)
            // plus the constant head, age the bound-4
            // draw at the head write; the repeat then
            // draws body bound-11 only (reference
            // stops there -- no age draw follows).
            // Origin 50 / sea 63: no clip binds.
            let mut reference = LegacyRandom::new(seed);
            let kelp_placed =
                (1 + reference.next_int_bound_panic(11)) as usize;
            let kelp_age =
                20 + reference.next_int_bound_panic(4);
            let kelp_repeat_draw =
                (1 + reference.next_int_bound_panic(11)) as usize;
            let mut rng = LegacyRandom::new(seed);
            let placed = kelp_cells(
                (0, 50, 0),
                63,
                &mut rng,
                |_, _, _| Some("water"),
            )
            .unwrap();
            assert_eq!(
                placed.cells.len(),
                kelp_placed,
                "seed {seed}: kelp placed height"
            );
            let [("age", age)] = placed
                .cells
                .last()
                .unwrap()
                .properties
                .as_slice()
            else {
                panic!(
                    "seed {seed}: kelp head properties \
                     {:?}",
                    placed.cells.last().unwrap().properties
                );
            };
            assert_eq!(
                age.parse::<i32>().unwrap(),
                kelp_age,
                "seed {seed}: kelp head age is the \
                 bound-4 draw after the height draw"
            );
            if kelp_placed >= 2 {
                saw_taller_kelp_repeat |=
                    kelp_repeat_draw > kelp_placed;
                let placed_top =
                    50 + kelp_placed as i32;
                let repeat = kelp_cells(
                    (0, 50, 0),
                    63,
                    &mut rng,
                    &|x: i32, y: i32, z: i32| {
                        Some(
                            if (x, z) == (0, 0)
                                && (50..placed_top)
                                    .contains(&y)
                            {
                                "minecraft:kelp"
                            } else {
                                "water"
                            },
                        )
                    },
                )
                .unwrap();
                assert!(
                    repeat.cells.is_empty()
                        && !repeat.placed,
                    "seed {seed}: placed kelp repeat \
                     (placed {kelp_placed}, repeat \
                     draw {kelp_repeat_draw}) \
                     extended: {:?}",
                    positions(&repeat)
                );
                assert_eq!(
                    rng.clone().next_long(),
                    reference.next_long(),
                    "seed {seed}: kelp repeat must \
                     consume exactly its bound-11 \
                     body draw, no age draw for the \
                     unwritten head"
                );
            }
        }
        assert!(
            saw_taller_cactus_repeat,
            "no seed in 0..256 drew a taller placed \
             cactus repeat; extension pin unexercised"
        );
        assert!(
            saw_taller_sugar_repeat,
            "no seed in 0..256 drew a taller would-be \
             sugar repeat; extension pin unexercised"
        );
        assert!(
            saw_sugar_height_one_repeat,
            "no seed in 0..256 placed height-1 sugar; \
             origin-guard height-1 pin unexercised"
        );
        assert!(
            saw_taller_kelp_repeat,
            "no seed in 0..256 drew a taller placed \
             kelp repeat; extension pin unexercised"
        );
    }

    #[test]
    fn basalt_pillar_air_only_clip_and_real_floor_support() {
        // Production composition pin (dimensions
        // basalt-pillar arm): support gate on the REAL
        // floor name BEFORE any height roll, then the
        // air-only Horizon column, then the caller
        // per-cell clip in write order (first failing
        // cell ends the stamp, cap 9). Each layer
        // stops the pillar on its own; none may be
        // weakened because another exists.
        //
        // Real floor: home/stacked materials pass
        // bare or prefixed. A stone-flattened read
        // (the deleted occupied-overlay placeholder)
        // must NOT pass -- flattening lava/fire/vine
        // floors to stone would otherwise either
        // admit them (if stone were in the set) or
        // reject a real earlier-basalt floor; lava
        // (source or flowing alias) and a missing /
        // unknown-id floor (None) fail closed.
        for floor in [
            "soul_sand",
            "soul_soil",
            "minecraft:basalt",
            "blackstone",
            "minecraft:magma",
        ] {
            assert!(
                column_support_survives(
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                    Some(floor),
                ),
                "real floor {floor} must support basalt"
            );
        }
        for floor in [
            Some("stone"),
            Some("minecraft:stone"),
            Some("lava"),
            Some("minecraft:flowing_lava"),
            Some("fire"),
            Some("twisting_vines"),
            None,
        ] {
            assert!(
                !column_support_survives(
                    ColumnSupportKind::BasaltPillar,
                    ColumnDirection::Up,
                    floor,
                ),
                "floor {floor:?} must not support basalt"
            );
        }
        // Gate before roll: a rejected floor draws no
        // height (caller stamps nothing and never
        // calls the column), so the stream is exactly
        // where the attempt found it.
        let mut rng = LegacyRandom::new(7);
        let untouched = rng.clone().next_long();
        if column_support_survives(
            ColumnSupportKind::BasaltPillar,
            ColumnDirection::Up,
            Some("minecraft:lava"),
        ) {
            let _ = horizon_block_column_cells_in(
                &[ColumnLayer::new((3, 9), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                (0, 40, 0),
                &mut rng,
                &air,
                None,
                0,
                127,
                31,
                7,
            )
            .unwrap();
        }
        assert_eq!(rng.next_long(), untouched);

        // Air-only scan: lava in the scan line
        // truncates exactly like stone (the pillar
        // config admits no lava, unlike the projected
        // basalt-columns `can_replace`), and an
        // unknown name obstructs like stone instead
        // of reading as air. Horizon scan starts at
        // origin + 1, so a blocker at origin + 3 caps
        // the column at 2 cells (k - 1), not 3.
        for blocker in ["minecraft:lava", "minecraft:stone",
                        "not_a_real_block"] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_column_cells_in(
                &[ColumnLayer::new((5, 5), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                (0, 40, 0),
                &mut rng,
                &|_: i32, y: i32, _: i32| {
                    (y == 43).then_some(blocker)
                },
                None,
                0,
                127,
                31,
                7,
            )
            .unwrap();
            assert_eq!(
                positions(&out),
                vec![(0, 40, 0), (0, 41, 0)],
                "blocker {blocker} at origin + 3"
            );
        }


        // Exhaustive air-only clip pin: fixed height
        // 5 isolates the clip from the height draw.
        // The scan reads origin + 1 ..= origin + 5
        // (41..=45); a non-air read at 41 + k keeps
        // exactly k cells (k = 0 writes nothing,
        // origin included; the headroom read at 45
        // cuts the tip to 4), while reads at/below
        // the origin (39, 40 -- origin never scanned)
        // and past the headroom cell (46, 47) keep
        // all 5. Only exact air passes: None, `air`
        // and `minecraft:air` everywhere reproduce
        // the open-air outcome exactly, stream
        // included; cave/void air are distinct
        // blocks, and every nether material the
        // pillar could meet -- its own basalt and
        // its support floors included -- obstructs
        // exactly like stone, as does an unknown
        // name (read as stone). No truncation
        // refunds or extends RNG consumption.
        let run_fixed = |default: Option<&'static str>,
                         overrides: &[(
            i32,
            Option<&'static str>,
        )]| {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_column_cells_in(
                &[ColumnLayer::new((5, 5), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                (0, 40, 0),
                &mut rng,
                &|_: i32, y: i32, _: i32| {
                    overrides
                        .iter()
                        .find(|&&(oy, _)| oy == y)
                        .map_or(default, |&(_, name)| name)
                },
                None,
                0,
                127,
                31,
                7,
            )
            .unwrap();
            (
                out.placed,
                positions(&out),
                out.cells
                    .iter()
                    .map(|c| c.name)
                    .collect::<Vec<_>>(),
                rng.next_long(),
            )
        };
        let full: Vec<(i32, i32, i32)> =
            (40..=44).map(|y| (0, y, 0)).collect();
        let baseline = run_fixed(None, &[]);
        assert!(baseline.0, "open-air basalt placed");
        assert_eq!(baseline.1, full);
        assert_eq!(baseline.2, vec!["basalt"; 5]);
        for name in ["air", "minecraft:air"] {
            assert_eq!(
                run_fixed(Some(name), &[]),
                baseline,
                "explicit {name} must equal None-air"
            );
        }
        for blocker in [
            "cave_air",
            "minecraft:cave_air",
            "void_air",
            "water",
            "lava",
            "flowing_lava",
            "minecraft:flowing_lava",
            "basalt",
            "minecraft:basalt",
            "smooth_basalt",
            "blackstone",
            "magma",
            "soul_sand",
            "soul_soil",
            "netherrack",
            "stone",
            "minecraft:stone",
            "fire",
            "twisting_vines",
            "weeping_vines",
            "not_a_real_block",
        ] {
            for y in 39..=47 {
                let want_len = match y {
                    41 => 0,
                    42 => 1,
                    43 => 2,
                    44 => 3,
                    45 => 4,
                    _ => 5,
                };
                let got =
                    run_fixed(None, &[(y, Some(blocker))]);
                assert_eq!(
                    got.0,
                    want_len > 0,
                    "blocker {blocker} at y {y}: placed"
                );
                assert_eq!(
                    got.1.as_slice(),
                    &full[..want_len],
                    "blocker {blocker} at y {y}: clip"
                );
                assert_eq!(
                    got.2.len(),
                    want_len,
                    "blocker {blocker} at y {y}: names"
                );
                assert!(
                    got.2.iter().all(|&n| n == "basalt"),
                    "blocker {blocker} at y {y}: names"
                );
                assert_eq!(
                    got.3, baseline.3,
                    "blocker {blocker} at y {y}: \
                     clip changed RNG consumption"
                );
            }
        }
        // Several non-air reads at once: the LOWEST
        // scanned cell clips, whatever order the
        // reads are listed in; an unscanned origin
        // read and explicit air above it neither
        // clip nor skip the next blocker, and reads
        // past the headroom cell never clip.
        for (overrides, want_len) in [
            (
                &[
                    (44, Some("minecraft:stone")),
                    (42, Some("minecraft:lava")),
                ][..],
                1,
            ),
            (
                &[
                    (40, Some("minecraft:stone")),
                    (43, Some("minecraft:lava")),
                ][..],
                2,
            ),
            (
                &[
                    (41, Some("minecraft:air")),
                    (42, Some("minecraft:stone")),
                ][..],
                1,
            ),
            (
                &[
                    (45, Some("cave_air")),
                    (46, Some("minecraft:stone")),
                ][..],
                4,
            ),
            (
                &[
                    (46, Some("minecraft:stone")),
                    (47, Some("minecraft:lava")),
                ][..],
                5,
            ),
        ] {
            let got = run_fixed(None, overrides);
            assert_eq!(
                got.0,
                want_len > 0,
                "overrides {overrides:?}: placed"
            );
            assert_eq!(
                got.1.as_slice(),
                &full[..want_len],
                "overrides {overrides:?}: clip"
            );
            assert_eq!(
                got.3, baseline.3,
                "overrides {overrides:?}: RNG"
            );
        }
        // The same clip at every production height
        // 3..=9 (seed searched per drawn height):
        // blocker at origin + 1 writes nothing, at
        // the headroom cell origin + height cuts
        // exactly the tip, one past it keeps the
        // whole drawn pillar; exactly the one
        // bound-7 height draw is consumed either
        // way.
        for height in 3..=9_i32 {
            let seed = (0..)
                .find(|&seed| {
                    3 + LegacyRandom::new(seed)
                        .next_int_bound_panic(7)
                        == height
                })
                .unwrap();
            for (blocker_y, want_len) in [
                (41, 0),
                (40 + height, height - 1),
                (41 + height, height),
            ] {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_block_column_cells_in(
                    &[ColumnLayer::new((3, 9), "basalt")],
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(
                        &["air"],
                    ),
                    false,
                    (0, 40, 0),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        (y == blocker_y)
                            .then_some("minecraft:stone")
                    },
                    None,
                    0,
                    127,
                    31,
                    seed,
                )
                .unwrap();
                assert_eq!(
                    out.cells.len(),
                    want_len as usize,
                    "height {height}, blocker \
                     y {blocker_y}: clip"
                );
                assert_eq!(
                    out.placed,
                    want_len > 0,
                    "height {height}, blocker \
                     y {blocker_y}: placed"
                );
                assert!(
                    out.cells.iter().enumerate().all(
                        |(i, c)| {
                            c.pos
                                == (0, 40 + i as i32, 0)
                                && c.name == "basalt"
                        }
                    ),
                    "height {height}, blocker \
                     y {blocker_y}: cells"
                );
                let mut reference =
                    LegacyRandom::new(seed);
                let _ = reference.next_int_bound_panic(7);
                assert_eq!(
                    rng.next_long(),
                    reference.next_long(),
                    "height {height}, blocker \
                     y {blocker_y}: RNG consumption"
                );
            }
        }
        // Per-cell clip composition, mirroring the
        // caller closure (`py < ceiling`, no occupied
        // overlay cell, terrain air) with break-on-
        // first-failure and the cap of 9, over an
        // open-air fixed-height outcome the scan let
        // through whole (40..=44).
        let clip_stamp = |ceiling: i32,
                          occupied: &[(i32, i32, i32)],
                          terrain_solid_y: Option<i32>| {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_column_cells_in(
                &[ColumnLayer::new((5, 5), "basalt")],
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                false,
                (0, 40, 0),
                &mut rng,
                &air,
                None,
                0,
                127,
                31,
                7,
            )
            .unwrap();
            assert_eq!(out.cells.len(), 5);
            let mut stamped = Vec::new();
            for cell in &out.cells {
                let (px, py, pz) = cell.pos;
                if stamped.len() >= 9
                    || py >= ceiling
                    || occupied.contains(&(px, py, pz))
                    || Some(py) == terrain_solid_y
                {
                    break;
                }
                stamped.push(cell.pos);
            }
            stamped
        };
        // Ceiling underside clips the top cells.
        assert_eq!(
            clip_stamp(43, &[], None),
            vec![(0, 40, 0), (0, 41, 0), (0, 42, 0)]
        );
        // Occupied origin: the scan never tests the
        // origin, so only the clip stops the stamp --
        // and it stops it whole, no cell above the
        // occupied origin is stamped either.
        assert_eq!(
            clip_stamp(120, &[(0, 40, 0)], None),
            Vec::<(i32, i32, i32)>::new()
        );
        // Occupied mid-column: break, not skip --
        // cells above the occupied cell do not stamp
        // through it.
        assert_eq!(
            clip_stamp(120, &[(0, 42, 0)], None),
            vec![(0, 40, 0), (0, 41, 0)]
        );
        // Terrain the scan snapshot missed (stale
        // read): the clip re-check still stops the
        // stamp below it.
        assert_eq!(
            clip_stamp(120, &[], Some(41)),
            vec![(0, 40, 0)]
        );
        // No clip pressure: the whole outcome stamps.
        assert_eq!(
            clip_stamp(120, &[], None),
            vec![
                (0, 40, 0),
                (0, 41, 0),
                (0, 42, 0),
                (0, 43, 0),
                (0, 44, 0),
            ]
        );
    }

    #[test]
    fn provider_json_reproduces_cave_vine_shape_exactly() {
        // Pins the exact JSON the live cave-vine caller
        // (vines.rs `cave_vine_output` via
        // horizon_block_column_provider_cells_in with
        // CAVE_VINE_LAYERS) feeds Horizon decode/place.
        let json = block_column_provider_json(
            &CAVE_VINE_LAYERS,
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&[
                "air", "cave_air", "void_air",
            ]),
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":{\"type\":\"minecraft:weighted_list\",\
             \"distribution\":[\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0,\"max_inclusive\":12},\
             \"weight\":2},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0,\"max_inclusive\":1},\
             \"weight\":3},\
             {\"data\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":0,\"max_inclusive\":6},\
             \"weight\":10}]},\
             \"provider\":{\"type\":\"minecraft:weighted\",\
             \"entries\":[\
             {\"data\":{\"id\":\"minecraft:cave_vines_plant\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":4},\
             {\"data\":{\"id\":\"minecraft:cave_vines_plant\",\
             \"properties\":{\"berries\":\"true\"}},\
             \"weight\":1}]}},\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\
             \"source\":{\"type\":\"minecraft:weighted\",\
             \"entries\":[\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"false\"}},\
             \"weight\":4},\
             {\"data\":{\"id\":\"minecraft:cave_vines\",\
             \"properties\":{\"berries\":\"true\"}},\
             \"weight\":1}]},\
             \"property\":\"age\",\"values\":{\
             \"type\":\"minecraft:uniform\",\
             \"min_inclusive\":17,\"max_inclusive\":26}}}],\
             \"direction\":\"down\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\"blocks\":[\
             \"minecraft:air\",\"minecraft:cave_air\",\
             \"minecraft:void_air\"]},\"prioritize_tip\":true}"
        );
        assert_eq!(
            CAVE_VINE_LAYERS[0].height.bounds(),
            (0, 12)
        );
        // BDS age draw is Uniform(17, 26) (see
        // CAVE_VINE_LAYERS doc): pin the drawn bounds
        // directly, not just sampled ages.
        let StateProvider::RandomizedInt { values, .. } =
            CAVE_VINE_LAYERS[1].provider
        else {
            panic!("cave-vine head must randomize age");
        };
        assert_eq!(values, HeightProvider::Uniform(17, 26));
        assert_eq!(values.bounds(), (17, 26));
    }

    #[test]
    fn cave_vine_age_is_bds_uniform_17_to_26() {
        // Behavior, not just provider shape (already
        // pinned by the exact-JSON test above): the BDS
        // draw is uniform 17..=26, but 25 is the
        // Java/Bedrock age max, so the features outcome
        // clamps a drawn 26 to 25 before any cell leaves
        // that path (`HorizonVegWorld::outcome` in
        // features.rs, pinned there by
        // `bh_cave_vine_drawn_age26_clamped_to_25`;
        // vines.rs `age.min(25)` folds again at stamp
        // time). Drawn 26 is therefore never observable
        // in provider cells: the observable census is
        // 17..=24 at ~102.4 each (1/10 of 1024 seeds,
        // sigma ~9.6, so 60..=145 is >4 sigma wide) and
        // 25 doubled at ~205 (drawn 25 + clamped drawn
        // 26, 2/10; sigma ~12.8, so 150..=260 is over
        // 4 sigma wide), with no 26 at all. That still
        // discriminates the draw: narrowed to
        // Uniform(17, 25) it would put only ~113 on 25
        // (1/9) and fail the 150 floor, and the bounds
        // census below pins Uniform(17, 26) exactly.
        let mut counts = [0usize; 9];
        for seed in 0..1024 {
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_block_column_provider_cells_in(
                &CAVE_VINE_LAYERS,
                ColumnDirection::Down,
                AllowedPlacement::MatchingBlocks(&[
                    "air", "cave_air", "void_air",
                ]),
                true,
                (0, 66, 0),
                &mut rng,
                &air, None, -64, -64 + 383, 63, 0,
            )
            .unwrap();
            let head = out.cells.last().unwrap();
            assert_eq!(head.name, "cave_vines");
            // Exactly one age, on the head only, in
            // canonical spelling: a duplicate/second
            // age (or one leaked onto a body cell)
            // must not hide behind the first match.
            assert_eq!(head.properties.len(), 2,
                "seed {seed}: head properties {:?}",
                head.properties);
            let ages: Vec<_> = head
                .properties
                .iter()
                .filter(|(k, _)| *k == "age")
                .collect();
            assert_eq!(ages.len(), 1,
                "seed {seed}: head ages {ages:?}");
            assert!(out.cells[..out.cells.len() - 1]
                .iter()
                .all(|cell| {
                    cell.name == "cave_vines_plant"
                        && cell.properties.iter().all(
                            |(k, _)| *k != "age")
                }),
                "seed {seed}: body must carry no age: \
                 {:?}",
                out.cells);
            let age: i32 = ages[0].1.parse().unwrap();
            assert_eq!(ages[0].1, age.to_string().as_str(),
                "seed {seed}: non-canonical age spelling");
            // Observable age is already clamped:
            // 17..=25, never the drawn 26.
            assert!((17..=25).contains(&age),
                "seed {seed}: observable age {age}, \
                 drawn 26 must clamp to 25");
            counts[(age - 17) as usize] += 1;
        }
        // Observable distribution after the clamp:
        // 17..=24 at ~102 each, 25 doubled (~205),
        // and no 26 bucket exists at all.
        assert_eq!(counts.iter().sum::<usize>(), 1024);
        for (offset, &count) in counts[..8].iter().enumerate()
        {
            assert!(
                (60..=145).contains(&count),
                "age {} count {count} of 1024, \
                 expected ~102 (uniform draw 17..=26)",
                offset + 17
            );
        }
        assert!(
            (150..=260).contains(&counts[8]),
            "age 25 count {} of 1024, expected \
             ~205 (drawn 25 + clamped drawn 26)",
            counts[8]
        );
        // Exact outcome census (probability, not just
        // the sampled band above): enumerate every
        // equally likely drawn age from the provider's
        // own bounds and fold it through the stamp
        // conversion `min(25)`. The ten drawn ages
        // 17..=26 stamp to nine ages 17..=25; stamped
        // 25 collects both drawn 25 and drawn 26, so
        // its probability is exactly 2/10, while each
        // stamped 17..=24 collects one drawn age (1/10)
        // and no outcome stamps 26. Deriving the loop
        // from `values.bounds()` means narrowing the
        // draw to Uniform(17, 25) or widening it past
        // 26 breaks this census, not only the JSON pin.
        let StateProvider::RandomizedInt {
            property,
            values,
            ..
        } = CAVE_VINE_LAYERS[1].provider
        else {
            panic!("cave-vine head must randomize age");
        };
        assert_eq!(property, "age");
        assert_eq!(values, HeightProvider::Uniform(17, 26));
        let (draw_lo, draw_hi) = values.bounds();
        assert_eq!((draw_lo, draw_hi), (17, 26));
        let mut outcome_census = [0usize; 9];
        for drawn in draw_lo..=draw_hi {
            outcome_census
                [(drawn.min(25) - 17) as usize] += 1;
        }
        assert_eq!(
            outcome_census,
            [1, 1, 1, 1, 1, 1, 1, 1, 2],
            "stamped census over drawn 17..=26 via \
             min(25): 17..=24 once each, 25 twice"
        );
        assert_eq!(
            (outcome_census[8],
             outcome_census.iter().sum::<usize>()),
            (2, 10),
            "stamped age 25 probability must be 2/10"
        );
        // Exact per-outcome mapping, not only the
        // tally: drawn 17..=24 stamp themselves,
        // drawn 25 and 26 both stamp 25, in order.
        let stamped_outcomes: Vec<i32> =
            (draw_lo..=draw_hi)
                .map(|drawn| drawn.min(25))
                .collect();
        assert_eq!(
            stamped_outcomes,
            vec![17, 18, 19, 20, 21, 22, 23, 24, 25, 25],
            "drawn 17..=26 via min(25) must stamp \
             17..=24, then 25 twice (never 26)"
        );
    }

    #[test]
    fn cave_vine_stamped_age_clamp_census() {
        // Production stamped outcome, not the replicated
        // `min(25)` arithmetic above: drive the live
        // caller `live48::vines::cave_vine_output`
        // (preset -> stamp conversion) over a stone
        // ceiling / deep air shaft and census the ages
        // it actually stamps on heads. Drawn age is
        // Uniform(17, 26); the stamp clamp folds drawn
        // 26 into 25, so stamped 17..=24 must each hold
        // ~1/10 of heads, stamped 25 ~2/10 (drawn 25 +
        // drawn 26), and no head may stamp 26. A draw
        // narrowed to 17..=25 (or a weighted fold at
        // draw time) drops stamped 25 to ~1/10 and
        // fails its floor; dropping the clamp stamps
        // 26 and fails the range. Bands are wide
        // (>5 sigma at this head count): 17..=24 in
        // 6%..=14% of heads, 25 in 15%..=25%. The
        // census denominator is pinned too (below):
        // exactly one stamped head per placed column.
        let shaft = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("stone")
        };
        let mut stamped_counts = [0usize; 9];
        let mut census_heads = 0usize;
        let mut census_columns = 0usize;
        for seed in 0..256 {
            let placed =
                crate::live48::vines::cave_vine_output(
                    0,
                    0,
                    &mut LegacyRandom::new(seed),
                    |_, _, _| true,
                    shaft,
                )
                .expect("cave vine output");
            // Census denominator, pinned per seed: the
            // stamped counts below must be one head per
            // placed (x, z) column -- first-wins dedup
            // claims a column once, prioritize-tip keeps
            // its single head, and body cells stamp no
            // age. Without this, duplicate heads in one
            // column (or age leaking onto body cells)
            // could inflate/shift the census while the
            // percentage bands still passed. Plain
            // `minecraft:cave_vines` is both the
            // berry-less body and head name, so age
            // presence -- not the name alone -- is what
            // separates head from body here.
            let mut columns: Vec<(i32, i32)> = Vec::new();
            for cell in &placed {
                let column = (cell.pos.0, cell.pos.2);
                if !columns.contains(&column) {
                    columns.push(column);
                }
            }
            let heads = placed
                .iter()
                .filter(|cell| cell.age.is_some())
                .count();
            assert_eq!(
                heads,
                columns.len(),
                "seed {seed}: {heads} stamped heads over \
                 {} placed columns: {placed:?}",
                columns.len()
            );
            for column in &columns {
                let cells: Vec<_> = placed
                    .iter()
                    .filter(|cell| {
                        (cell.pos.0, cell.pos.2) == *column
                    })
                    .collect();
                let (head, body) =
                    cells.split_last().unwrap();
                assert!(
                    head.age.is_some()
                        && matches!(
                            head.bedrock_name,
                            "minecraft:cave_vines"
                                | "minecraft:\
                                   cave_vines_head_with_berries"
                        ),
                    "seed {seed}: column {column:?} must \
                     end in its stamped head: {cells:?}"
                );
                assert!(
                    body.iter().all(|cell| {
                        cell.age.is_none()
                            && matches!(
                                cell.bedrock_name,
                                "minecraft:cave_vines"
                                    | "minecraft:\
                                       cave_vines_body_with_berries"
                            )
                    }),
                    "seed {seed}: column {column:?} body \
                     stamps no age: {cells:?}"
                );
                assert!(
                    cells.windows(2).all(|pair| {
                        pair[0].pos.1 == pair[1].pos.1 + 1
                    }),
                    "seed {seed}: column {column:?} must \
                     be contiguous top-down: {cells:?}"
                );
            }
            census_heads += heads;
            census_columns += columns.len();
            for cell in &placed {
                if let Some(age) = cell.age {
                    assert!(
                        (17..=25).contains(&age),
                        "seed {seed}: stamped age {age}                          in {cell:?}, never 26"
                    );
                    stamped_counts[(age - 17) as usize] += 1;
                }
            }
        }
        let total: usize = stamped_counts.iter().sum();
        // Denominator identity: every counted stamp
        // is a head, and every head is the sole head
        // of one placed column (pinned per seed
        // above), so the census total is both.
        assert_eq!(
            total, census_heads,
            "stamped census {stamped_counts:?} must \
             count heads only"
        );
        assert_eq!(
            total, census_columns,
            "one stamped head per placed column: \
             {stamped_counts:?}"
        );
        // Fold-back strength, not just the bands:
        // stamped 25 collects two drawn outcomes
        // against one for each of 17..=24, so it
        // must clear 1.5x their mean count (expected
        // 2x); a narrowed 17..=25 draw sits at ~1x.
        assert!(
            stamped_counts[8] * 16
                > 3 * stamped_counts[..8]
                    .iter()
                    .sum::<usize>(),
            "stamped age 25 count {} must exceed \
             1.5x the mean stamped 17..=24 count: \
             {stamped_counts:?}",
            stamped_counts[8]
        );
        assert!(
            total >= 1000,
            "stamped census too small: {total} heads              {stamped_counts:?}"
        );
        for (offset, &count) in
            stamped_counts[..8].iter().enumerate()
        {
            assert!(
                (6 * total..=14 * total)
                    .contains(&(count * 100)),
                "stamped age {} count {count} of                  {total} heads, expected ~1/10",
                offset + 17
            );
        }
        assert!(
            (15 * total..=25 * total)
                .contains(&(stamped_counts[8] * 100)),
            "stamped age 25 count {} of {total} heads,              expected ~2/10 (drawn 25 + clamped 26)",
            stamped_counts[8]
        );
        assert!(
            stamped_counts[..8]
                .iter()
                .all(|&count| stamped_counts[8] > count),
            "stamped 25 must exceed every stamped              17..=24 count: {stamped_counts:?}"
        );
    }

    #[test]
    fn cave_vine_age_census_truncated_and_sequential() {
        // Census gaps the fresh-seed open-air sweep
        // above cannot see: (1) truncation -- a blocker
        // two below the origin cuts the column to the
        // head alone (prioritize_tip), and that
        // surviving head must still carry the full
        // drawn census, not a lost or defaulted age;
        // (2) one sequential RNG
        // stream reused across columns, as production
        // does -- a fresh seed per column would mask
        // an age draw that fails to advance the RNG.
        // Both censuses: 1024 heads. The BDS draw is
        // uniform 17..=26, but 25 is the Java/Bedrock
        // cave-vine age max, so the features outcome
        // clamps a drawn 26 to 25 (src/features.rs
        // palette/outcome clamp): observable ages are
        // 17..=25, with 17..=24 at ~102.4 each (sigma
        // ~9.6; 60..=145 is over 4 sigma wide) and 25
        // absorbing drawn 25+26 at ~204.8 (sigma ~12.8;
        // 150..=260 is over 4 sigma wide). A draw
        // narrowed to 17..=25 puts only ~113 on age 25
        // and fails its floor; no head may show 26.
        let census = |counts: &[usize; 9], what: &str| {
            assert_eq!(
                counts.iter().sum::<usize>(),
                1024,
                "{what} census total"
            );
            for (offset, &count) in
                counts[..8].iter().enumerate()
            {
                assert!(
                    (60..=145).contains(&count),
                    "{what} age {} count {count} of                      1024, expected ~102 (drawn uniform                      17..=26, 26 clamped to 25)",
                    offset + 17
                );
            }
            assert!(
                (150..=260).contains(&counts[8]),
                "{what} age 25 count {} of 1024,                  expected ~205 (drawn 25 + clamped                  drawn 26)",
                counts[8]
            );
        };
        let head_age_berries =
            |out: &HorizonFeatureOutcome| {
                let head = out.cells.last().unwrap();
                assert_eq!(head.name, "cave_vines");
                assert_eq!(
                    head.properties.len(),
                    2,
                    "head properties {:?}",
                    head.properties
                );
                let age: i32 = head
                    .properties
                    .iter()
                    .find(|(k, _)| *k == "age")
                    .map(|(_, v)| v.parse().unwrap())
                    .expect("head carries age");
                assert!(
                    (17..=25).contains(&age),
                    "age {age}"
                );
                let berries = head
                    .properties
                    .iter()
                    .find(|(k, _)| *k == "berries")
                    .map(|(_, v)| *v);
                assert!(
                    matches!(
                        berries,
                        Some("true" | "false")
                    ),
                    "head berries {berries:?}"
                );
                (age, berries == Some("true"))
            };
        // (1) Truncated to the head alone every time,
        // with the joint age x berries census: berries
        // is weighted 4:1 false:true, so ~205 of 1024
        // heads bear berries (sigma ~12.8; 140..=270
        // is over 5 sigma), and every drawn age must
        // occur both with and without berries -- age
        // and berries are independent draws, so an
        // age coupled to one berry state (or drawn
        // only on one weighted branch) leaves a zero
        // cell here.
        let mut truncated = [0usize; 9];
        let mut joint = [[0usize; 2]; 9];
        for seed in 0..1024 {
            let mut rng = LegacyRandom::new(seed);
            let out =
                horizon_block_column_provider_cells_in(
                    &CAVE_VINE_LAYERS,
                    ColumnDirection::Down,
                    AllowedPlacement::MatchingBlocks(&[
                        "air", "cave_air", "void_air",
                    ]),
                    true,
                    (0, 66, 0),
                    &mut rng,
                    &|_x, y, _z| {
                        (y == 64).then_some("stone")
                    },
                    None, -64, -64 + 383, 63, 0,
                )
                .unwrap();
            assert_eq!(
                positions(&out),
                vec![(0, 66, 0)],
                "seed {seed}: truncated to head alone"
            );
            let (age, berries) = head_age_berries(&out);
            truncated[(age - 17) as usize] += 1;
            joint[(age - 17) as usize]
                [usize::from(berries)] += 1;
        }
        census(&truncated, "truncated");
        let berries_true: usize =
            joint.iter().map(|row| row[1]).sum();
        assert!(
            (140..=270).contains(&berries_true),
            "berries=true heads {berries_true} of              1024, expected ~205 (weighted 4:1)"
        );
        for (offset, row) in joint.iter().enumerate() {
            assert!(
                row[0] > 0 && row[1] > 0,
                "age {} must occur with and without                  berries: {row:?}",
                offset + 17
            );
            assert_eq!(
                row[0] + row[1],
                truncated[offset],
                "age {} joint census total",
                offset + 17
            );
        }
        // (2) Sequential stream: 1024 open-air columns
        // off one RNG. Body cells still carry no age,
        // and the head census stays uniform -- a stuck
        // or reseeded-per-column draw collapses it.
        let mut sequential = [0usize; 9];
        let mut rng = LegacyRandom::new(12345);
        for column in 0..1024 {
            let out =
                horizon_block_column_provider_cells_in(
                    &CAVE_VINE_LAYERS,
                    ColumnDirection::Down,
                    AllowedPlacement::MatchingBlocks(&[
                        "air", "cave_air", "void_air",
                    ]),
                    true,
                    (0, 66, 0),
                    &mut rng,
                    &air, None, -64, -64 + 383, 63, 0,
                )
                .unwrap();
            assert!(
                out.cells[..out.cells.len() - 1]
                    .iter()
                    .all(|cell| {
                        cell.name == "cave_vines_plant"
                            && cell
                                .properties
                                .iter()
                                .all(|(k, _)| *k != "age")
                    }),
                "column {column}: body carries no                  age: {:?}",
                out.cells
            );
            let (age, _) = head_age_berries(&out);
            sequential[(age - 17) as usize] += 1;
        }
        census(&sequential, "sequential");
    }

    #[test]
    fn cave_vine_provider_column_places_body_and_head() {
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_block_column_provider_cells_in(
                &CAVE_VINE_LAYERS,
                ColumnDirection::Down,
                AllowedPlacement::MatchingBlocks(&[
                    "air", "cave_air", "void_air",
                ]),
                true,
                (0, 66, 0),
                &mut rng,
                &air, None, -64, -64 + 383, 63, 0,
            )
            .unwrap();
            assert!(out.placed);
            assert!((1..=13).contains(&out.cells.len()));
            assert!(out.cells.iter().enumerate().all(
                |(i, c)| c.pos == (0, 66 - i as i32, 0)
            ));
            let (head, body) =
                out.cells.split_last().unwrap();
            assert_eq!(head.name, "cave_vines");
            assert!(body
                .iter()
                .all(|c| c.name == "cave_vines_plant"));
            for cell in &out.cells {
                let berries = cell
                    .properties
                    .iter()
                    .find(|(k, _)| *k == "berries")
                    .map(|(_, v)| *v);
                assert!(matches!(berries, Some("true" | "false")));
            }
            let age: i32 = head
                .properties
                .iter()
                .find(|(k, _)| *k == "age")
                .map(|(_, v)| v.parse().unwrap())
                .expect("head carries randomized age");
            assert!((17..=26).contains(&age));
        }
        // Blocker two below the origin truncates to one
        // cell; prioritize_tip keeps the head, not body.
        let mut rng = LegacyRandom::new(5);
        let out = horizon_block_column_provider_cells_in(
            &CAVE_VINE_LAYERS,
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&["air"]),
            true,
            (0, 66, 0),
            &mut rng,
            &|_x, y, _z| (y == 64).then_some("stone"),
            None, -64, -64 + 383, 63, 0,
        )
        .unwrap();
        assert_eq!(positions(&out), vec![(0, 66, 0)]);
        assert_eq!(out.cells[0].name, "cave_vines");
    }

    #[test]
    fn biased_trapezoid_weighted_heights_stay_in_bounds() {
        for height in [
            HeightProvider::BiasedToBottom(1, 6),
            HeightProvider::VeryBiasedToBottom(1, 6),
            HeightProvider::Trapezoid {
                min: 1,
                max: 6,
                plateau: 2,
            },
            HeightProvider::WeightedList(&[
                (HeightProvider::Uniform(1, 2), 1),
                (HeightProvider::Constant(6), 1),
            ]),
        ] {
            assert_eq!(height.bounds().0, 1);
            assert_eq!(height.bounds().1, 6);
            for seed in 0..64 {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_block_column_provider_cells_in(
                    &[ProviderColumnLayer::new(
                        height,
                        StateProvider::Simple(
                            StateChoice::new("stone"),
                        ),
                    )],
                    ColumnDirection::Up,
                    AllowedPlacement::True,
                    false,
                    (0, 64, 0),
                    &mut rng,
                    &air, None, -64, -64 + 383, 63, 0,
                )
                .unwrap();
                assert!((1..=6).contains(&out.cells.len()));
                assert!(out.cells.iter().enumerate().all(
                    |(i, c)| c.pos == (0, 64 + i as i32, 0)
                ));
            }
        }
        // Weighted state provider: both berry states
        // appear over a seed sweep (4:1, never stuck).
        let mut seen = (false, false);
        for seed in 0..128 {
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_block_column_provider_cells_in(
                &[CAVE_VINE_LAYERS[0]],
                ColumnDirection::Down,
                AllowedPlacement::True,
                false,
                (0, 66, 0),
                &mut rng,
                &air, None, -64, -64 + 383, 63, 0,
            )
            .unwrap();
            for cell in &out.cells {
                for (key, value) in &cell.properties {
                    if *key == "berries" {
                        if *value == "true" {
                            seen.0 = true;
                        } else {
                            seen.1 = true;
                        }
                    }
                }
            }
        }
        assert!(seen.0 && seen.1);
    }

    #[test]
    fn invalid_provider_inputs_error_before_any_rng_draw() {
        let stone = StateProvider::Simple(
            StateChoice::new("stone"),
        );
        let bad: &[&[ProviderColumnLayer]] = &[
            // Empty / zero-total / negative-weight lists.
            &[ProviderColumnLayer::new(
                HeightProvider::WeightedList(&[]),
                stone,
            )],
            &[ProviderColumnLayer::new(
                HeightProvider::WeightedList(&[(
                    HeightProvider::Constant(1),
                    0,
                )]),
                stone,
            )],
            &[ProviderColumnLayer::new(
                HeightProvider::WeightedList(&[(
                    HeightProvider::Constant(1),
                    -1,
                )]),
                stone,
            )],
            &[ProviderColumnLayer::new(
                HeightProvider::Constant(1),
                StateProvider::Weighted(&[]),
            )],
            // Trapezoid plateau past the range, height
            // past the wrapper cap, negative height.
            &[ProviderColumnLayer::new(
                HeightProvider::Trapezoid {
                    min: 0,
                    max: 4,
                    plateau: 5,
                },
                stone,
            )],
            &[ProviderColumnLayer::new(
                HeightProvider::Uniform(0, MAX_LAYER_HEIGHT + 1),
                stone,
            )],
            &[ProviderColumnLayer::new(
                HeightProvider::BiasedToBottom(-1, 4),
                stone,
            )],
        ];
        for layers in bad {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            assert!(horizon_block_column_provider_cells_in(
                layers,
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
                (0, 64, 0),
                &mut rng,
                &air, None, -64, -64 + 383, 63, 0,
            )
            .is_err());
            assert_eq!(rng.next_long(), untouched.next_long());
        }
        // randomized_int values past the wrapper cap and
        // an invalid property name error at JSON build.
        static STONE: StateProvider =
            StateProvider::Simple(StateChoice::new("stone"));
        for provider in [
            StateProvider::RandomizedInt {
                source: &STONE,
                property: "age",
                values: HeightProvider::Uniform(
                    0,
                    MAX_TOTAL_HEIGHT + 1,
                ),
            },
            StateProvider::RandomizedInt {
                source: &STONE,
                property: "age\"}",
                values: HeightProvider::Uniform(0, 1),
            },
        ] {
            assert!(block_column_provider_json(
                &[ProviderColumnLayer::new(
                    HeightProvider::Constant(1),
                    provider,
                )],
                ColumnDirection::Up,
                AllowedPlacement::True,
                false,
            )
            .is_err());
        }
    }

    #[test]
    fn kelp_obstruction_only_shortens_column_monotonically() {
        // Regression sweep combining the water-or-air
        // scan with the clearance-above-tip rule: for a
        // fixed seed the sampled height is drawn before
        // the scan, so a stone blocker can only shorten
        // the unobstructed column to a prefix of itself
        // (never shift, reorder, or lengthen it), a
        // higher blocker never yields a shorter column
        // than a lower one, and no stamped cell sits
        // within one cell below the blocker (the scan
        // cell above the tip must stay water-or-air).
        // A blocker at origin+1 empties the preset
        // column entirely, which is still a prefix.
        let snap = |blocker: Option<i32>| {
            move |_: i32, y: i32, _: i32| {
                if Some(y) == blocker {
                    Some("stone")
                } else if y < 63 {
                    Some("water")
                } else {
                    None
                }
            }
        };
        for seed in 0..64 {
            let mut rng = LegacyRandom::new(seed);
            let full = kelp_cells(
                (0, 58, 0), 63, &mut rng, snap(None),
            )
            .unwrap();
            let full_positions = positions(&full);
            assert!(!full_positions.is_empty());
            let mut previous_len = 0;
            for blocker in 59..=62 {
                let mut rng = LegacyRandom::new(seed);
                let out = kelp_cells(
                    (0, 58, 0),
                    63,
                    &mut rng,
                    snap(Some(blocker)),
                )
                .unwrap();
                let got = positions(&out);
                assert_eq!(
                    got.as_slice(),
                    &full_positions[..got.len()],
                    "seed {seed} blocker {blocker}: \
                     obstructed kelp must be a prefix"
                );
                assert!(
                    got.len() >= previous_len,
                    "seed {seed} blocker {blocker}: \
                     higher blocker shortened the column"
                );
                assert!(got
                    .iter()
                    .all(|pos| pos.1 <= blocker - 2));
                previous_len = got.len();
            }
        }
    }

    #[test]
    fn weeping_vine_body_tip_layers_and_age() {
        // Provider shape pinned at the source: body
        // `weeping_vines_plant` constant height, no
        // properties; tip `weeping_vines` constant 1
        // with `randomized_int` age uniform 23..=25
        // (fungus walk range) — a regression to the
        // single tip-form tuple layer, a body carrying
        // age, or a stripped/fixed tip age fails here
        // even if sampled cells look plausible.
        assert_eq!(WEEPING_VINE_TIP_AGE, (23, 25));
        let layers = weeping_vine_layers(4).unwrap();
        assert_eq!(layers[0].height.bounds(), (4, 4));
        assert_eq!(layers[1].height.bounds(), (1, 1));
        assert!(matches!(
            layers[0].provider,
            StateProvider::Simple(StateChoice {
                block: "weeping_vines_plant",
                properties: []
            })
        ));
        let StateProvider::RandomizedInt {
            source,
            property,
            values,
        } = layers[1].provider
        else {
            panic!("weeping tip must randomize age");
        };
        assert_eq!(property, "age");
        assert_eq!(values, HeightProvider::Uniform(23, 25));
        assert!(matches!(
            source,
            StateProvider::Simple(StateChoice {
                block: "weeping_vines",
                properties: []
            })
        ));
        // Exact JSON fed to Horizon decode/place for a
        // body-4 strand (the preset runs body = total,
        // see `weeping_vines_cells` doc).
        let json = block_column_provider_json(
            &layers,
            ColumnDirection::Down,
            AllowedPlacement::MatchingBlocks(&["air"]),
            true,
        )
        .unwrap();
        assert_eq!(
            json,
            "{\"type\":\"minecraft:block_column\",\"layers\":[\
             {\"height\":4,\"provider\":{\
             \"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\
             \"minecraft:weeping_vines_plant\"}}},\
             {\"height\":1,\"provider\":{\
             \"type\":\"minecraft:randomized_int\",\
             \"source\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:weeping_vines\"}},\
             \"property\":\"age\",\"values\":{\
             \"type\":\"minecraft:uniform\",\
             \"min_inclusive\":23,\
             \"max_inclusive\":25}}}],\
             \"direction\":\"down\",\"allowed_placement\":{\
             \"type\":\"minecraft:matching_blocks\",\
             \"blocks\":[\"minecraft:air\"]},\
             \"prioritize_tip\":true}"
        );
        // Invalid body heights error at construction.
        for bad in [-1, MAX_LAYER_HEIGHT + 1, i32::MIN] {
            assert!(weeping_vine_layers(bad).is_err(),
                    "body {bad}");
        }
        assert!(weeping_vine_layers(0).is_ok());
    }

    #[test]
    fn weeping_vines_cells_body_tip_age_and_truncation() {
        // Open air: exactly `total` cells down from the
        // origin, body plant cells (no properties) over
        // exactly one aged tip as the last cell; the tip
        // age is the uniform 23..=25 draw, so over the
        // seed sweep each age lands near a third of the
        // draws -- a fixed age, a two-value draw, or a
        // weighted draw fails the count bounds below
        // even though every sampled age is in range.
        let mut age_counts = [0usize; 26];
        for seed in 0..3072 {
            let mut rng = LegacyRandom::new(seed);
            let out = weeping_vines_cells(
                5, (3, 100, 3), &mut rng, &air, 31, seed,
            )
            .unwrap();
            assert!(out.placed, "seed {seed}");
            assert_eq!(
                positions(&out),
                vec![
                    (3, 100, 3),
                    (3, 99, 3),
                    (3, 98, 3),
                    (3, 97, 3),
                    (3, 96, 3),
                ],
                "seed {seed}"
            );
            let (body, tip) =
                out.cells.split_at(out.cells.len() - 1);
            assert!(body.iter().all(|c| {
                c.name == "weeping_vines_plant"
                    && c.properties.is_empty()
            }), "seed {seed}: {body:?}");
            assert_eq!(tip[0].name, "weeping_vines");
            let [("age", age)] = tip[0].properties.as_slice()
            else {
                panic!("seed {seed}: tip properties {:?}",
                       tip[0].properties);
            };
            let age: usize = age.parse().unwrap();
            assert!((23..=25).contains(&age),
                    "seed {seed}: age {age}");
            age_counts[age] += 1;
        }
        for age in 23..=25 {
            assert!((800..=1250).contains(&age_counts[age]),
                    "age {age} count {} of 3072 draws is \
                     not uniform 23..=25: {age_counts:?}",
                    age_counts[age]);
        }
        // Total 1 is the tip alone at the origin, aged
        // (promotion path: body 1 + tip folded to one).
        let mut rng = LegacyRandom::new(42);
        let out = weeping_vines_cells(
            1, (0, 100, 0), &mut rng, &air, 31, 7,
        )
        .unwrap();
        assert_eq!(positions(&out), vec![(0, 100, 0)]);
        assert_eq!(out.cells[0].name, "weeping_vines");
        assert!(matches!(
            out.cells[0].properties.as_slice(),
            [("age", "23" | "24" | "25")]
        ));
        // Headroom compensation: the scan-compensated
        // run is total + 1 cells (body 5 + tip, run tip
        // at origin - 5), so the headroom blocker sits
        // one cell past the run tip, at
        // origin - (total + 1) = 94 for total 5, and
        // does NOT shorten the stamped strand. (A
        // blocker at origin - 5 = origin - total is
        // inside the strand's scan range and truncates
        // to total - 1, per the k - 1 rule pinned by
        // `weeping_provider_layers_match_scan_compensated_height`.)
        let mut rng = LegacyRandom::new(42);
        let out = weeping_vines_cells(
            5,
            (0, 100, 0),
            &mut rng,
            &|_: i32, y: i32, _: i32| {
                (y == 94).then_some("minecraft:stone")
            },
            31,
            7,
        )
        .unwrap();
        assert_eq!(out.cells.len(), 5);
        assert_eq!(out.cells[4].pos, (0, 96, 0));
        assert_eq!(out.cells[4].name, "weeping_vines");
        assert!(out.cells[..4].iter().all(|c| {
            c.name == "weeping_vines_plant"
                && c.properties.is_empty()
        }), "headroom body: {:?}", out.cells);
        assert!(matches!(
            out.cells[4].properties.as_slice(),
            [("age", "23" | "24" | "25")]
        ), "headroom tip: {:?}", out.cells[4].properties);
        // Early tip: blocker at origin - 3 truncates to
        // 2 cells ending in the aged tip (fungus walk
        // when the cell below is not air); blocker at
        // origin - 2 leaves the tip alone; blocker at
        // origin - 1 stamps nothing, placed == false.
        for (blocker_y, want_len) in
            [(97, 2usize), (98, 1), (99, 0)]
        {
            let mut rng = LegacyRandom::new(42);
            let out = weeping_vines_cells(
                5,
                (0, 100, 0),
                &mut rng,
                &|_: i32, y: i32, _: i32| {
                    (y == blocker_y)
                        .then_some("minecraft:stone")
                },
                31,
                7,
            )
            .unwrap();
            assert_eq!(out.cells.len(), want_len,
                       "blocker y={blocker_y}");
            assert_eq!(out.placed, want_len > 0,
                       "blocker y={blocker_y}");
            if let Some(last) = out.cells.last() {
                assert_eq!(last.name, "weeping_vines",
                           "blocker y={blocker_y}");
                assert!(matches!(
                    last.properties.as_slice(),
                    [("age", "23" | "24" | "25")]
                ), "blocker y={blocker_y}");
                assert!(out.cells[..out.cells.len() - 1]
                    .iter()
                    .all(|c| c.name
                        == "weeping_vines_plant"
                        && c.properties.is_empty()),
                    "blocker y={blocker_y}: body {:?}",
                    out.cells);
            }
        }
        // Invalid totals error before any RNG draw.
        for bad in [0, -3, MAX_LAYER_HEIGHT + 1] {
            let mut rng = LegacyRandom::new(99);
            let mut untouched = rng.clone();
            assert!(weeping_vines_cells(
                bad, (0, 100, 0), &mut rng, &air, 31, 7,
            )
            .is_err(), "total {bad}");
            assert_eq!(rng.next_long(),
                       untouched.next_long(),
                       "total {bad} drew RNG");
        }
    }

    #[test]
    fn weeping_provider_layers_match_scan_compensated_height() {
        // The compensated-height contract at the
        // provider level, for every total the caller
        // can roll (goal 1..=5, so total 2..=6) plus
        // the tip-alone total 1 and the layer cap:
        // `weeping_vines_cells` runs body =
        // `scan_compensated_height(total) - 1` = total
        // plant cells over the single aged tip, so the
        // two constant layer heights sum to exactly
        // the scan-compensated height (total + 1) --
        // one cell past the stamped strand, which the
        // headroom scan absorbs. A body of total - 1
        // (the stamped body, uncompensated) would let
        // a blocker one below the tip shorten the
        // strand; a body of total + 1 would stamp one
        // cell too many in open air. The tip provider
        // must stay the `randomized_int` age draw at
        // every body height, not only the body-4 shape
        // pinned above.
        for total in [1, 2, 3, 4, 5, 6, MAX_LAYER_HEIGHT] {
            let layers = weeping_vine_layers(
                scan_compensated_height(total) - 1,
            )
            .unwrap();
            assert_eq!(
                layers[0].height.bounds(),
                (total, total),
                "total {total}: body layer height"
            );
            assert_eq!(
                layers[1].height.bounds(),
                (1, 1),
                "total {total}: tip layer height"
            );
            assert_eq!(
                layers[0].height.bounds().0
                    + layers[1].height.bounds().0,
                scan_compensated_height(total),
                "total {total}: layers must sum to the \
                 scan-compensated height"
            );
            assert!(matches!(
                layers[0].provider,
                StateProvider::Simple(StateChoice {
                    block: "weeping_vines_plant",
                    properties: []
                })
            ), "total {total}: body provider");
            let StateProvider::RandomizedInt {
                source,
                property,
                values,
            } = layers[1].provider
            else {
                panic!("total {total}: tip must randomize age");
            };
            assert_eq!(property, "age", "total {total}");
            assert_eq!(
                values,
                HeightProvider::Uniform(
                    WEEPING_VINE_TIP_AGE.0,
                    WEEPING_VINE_TIP_AGE.1,
                ),
                "total {total}: tip age provider"
            );
            assert!(matches!(
                source,
                StateProvider::Simple(StateChoice {
                    block: "weeping_vines",
                    properties: []
                })
            ), "total {total}: tip source");
        }
        // Outcome side of the same contract, every
        // caller total and every blocker position the
        // scan can see: a blocker at `origin - k`
        // (`1 <= k <= total`) truncates to `k - 1`
        // cells, the headroom blocker at
        // `origin - (total + 1)` keeps exactly `total`
        // (the compensation absorbing it), and a
        // blocker at `origin - (total + 2)` is past
        // the scan and changes nothing. Whatever
        // survives is body plant cells (no properties)
        // over exactly one aged tip -- never a
        // headless body, never a second/buried tip,
        // never an age on a body cell.
        for total in 1..=6 {
            for blocker_k in 1..=total + 2 {
                let mut rng = LegacyRandom::new(42);
                let out = weeping_vines_cells(
                    total,
                    (3, 100, 3),
                    &mut rng,
                    &|_: i32, y: i32, _: i32| {
                        (y == 100 - blocker_k)
                            .then_some("minecraft:stone")
                    },
                    31,
                    7,
                )
                .unwrap();
                let want_len =
                    ((blocker_k - 1).min(total)) as usize;
                assert_eq!(
                    out.cells.len(),
                    want_len,
                    "total {total} blocker_k {blocker_k}"
                );
                assert_eq!(
                    out.placed,
                    want_len > 0,
                    "total {total} blocker_k {blocker_k}"
                );
                assert_eq!(
                    positions(&out),
                    (0..want_len as i32)
                        .map(|i| (3, 100 - i, 3))
                        .collect::<Vec<_>>(),
                    "total {total} blocker_k {blocker_k}"
                );
                assert_eq!(
                    out.cells
                        .iter()
                        .filter(|c| c.name == "weeping_vines")
                        .count(),
                    usize::from(want_len > 0),
                    "total {total} blocker_k {blocker_k}: \
                     exactly one tip"
                );
                if let Some((tip, body)) =
                    out.cells.split_last()
                {
                    assert!(
                        body.iter().all(|c| {
                            c.name == "weeping_vines_plant"
                                && c.properties.is_empty()
                        }),
                        "total {total} blocker_k \
                         {blocker_k}: body {body:?}"
                    );
                    assert_eq!(
                        tip.name, "weeping_vines",
                        "total {total} blocker_k {blocker_k}"
                    );
                    assert!(
                        matches!(
                            tip.properties.as_slice(),
                            [("age", "23" | "24" | "25")]
                        ),
                        "total {total} blocker_k \
                         {blocker_k}: tip {:?}",
                        tip.properties
                    );
                }
            }
        }
    }

    #[test]
    fn allowed_placement_scan_truncates_along_every_direction() {
        // `every_direction_writes_along_its_step` uses
        // `AllowedPlacement::True`, so it cannot catch a
        // scan that walks a different axis/sign than the
        // write step, nor a missing clearance cell, in
        // the horizontal/down directions (the vertical
        // cases are pinned by the land/kelp/weeping
        // tests). Fixed height 3: a blocker at
        // origin + step*k truncates to the k-1 cells
        // before it for k = 1..=3 (k = 3 is the
        // clearance cell above the tip), and a blocker
        // at k = 4 is never scanned.
        for direction in [
            ColumnDirection::Down,
            ColumnDirection::Up,
            ColumnDirection::North,
            ColumnDirection::South,
            ColumnDirection::West,
            ColumnDirection::East,
        ] {
            let step = direction.step();
            let origin = (10, 64, 10);
            let full: Vec<_> = (0..3)
                .map(|i| {
                    (
                        origin.0 + step[0] * i,
                        origin.1 + step[1] * i,
                        origin.2 + step[2] * i,
                    )
                })
                .collect();
            for k in 1..=4i32 {
                let blocked = (
                    origin.0 + step[0] * k,
                    origin.1 + step[1] * k,
                    origin.2 + step[2] * k,
                );
                let mut rng = LegacyRandom::new(42);
                let out = horizon_block_column_cells(
                    &[ColumnLayer::new((3, 3), "stone")],
                    direction,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    false,
                    origin,
                    &mut rng,
                    move |x: i32, y: i32, z: i32| {
                        ((x, y, z) == blocked)
                            .then_some("stone")
                    },
                )
                .unwrap();
                let want_len = (k as usize - 1).min(3);
                assert_eq!(
                    positions(&out).as_slice(),
                    &full[..want_len],
                    "{direction:?} blocker at step {k}"
                );
            }
        }
    }

    #[test]
    fn remap_empty_preset_outcome_is_not_placed() {
        // The non-empty remap normalizes `placed` to
        // true (pinned in
        // `remap_kelp_age_boundaries_and_prefixed_names`);
        // the empty side must normalize to false, so a
        // truncated-to-zero preset can never reach the
        // stamp boundary claiming placement with no
        // cells, whatever `placed` it arrived with.
        for placed in [true, false] {
            let out = remap_preset_cells(HorizonFeatureOutcome {
                placed,
                cells: vec![],
            })
            .unwrap();
            assert!(!out.placed && out.cells.is_empty(),
                "arrived placed={placed}");
        }
    }

    #[test]
    fn remap_nonkelp_renames_contiguous_column_only() {
        // For non-kelp presets the remap renames and
        // clears stray Java properties, but only for
        // the one contiguous upward column a preset
        // actually produces: scattered, duplicated or
        // descending cells error whole instead of being
        // silently sorted/deduped into a stampable
        // column. Prefixed and bare forms of the same
        // preset are one preset, not a mix.
        let cell = |pos, name, properties| {
            crate::features::HorizonPlacedCell {
                pos,
                name,
                properties,
            }
        };
        let out = remap_preset_cells(HorizonFeatureOutcome {
            placed: false,
            cells: vec![
                cell((5, 64, -2), "sugar_cane",
                    vec![("age", "3")]),
                cell((5, 65, -2), "minecraft:sugar_cane",
                    vec![]),
                cell((5, 66, -2), "sugar_cane", vec![]),
            ],
        })
        .unwrap();
        assert!(out.placed);
        let stamped: Vec<_> = out.cells.iter()
            .map(|c| (c.pos, c.name, c.properties.len()))
            .collect();
        assert_eq!(stamped, vec![
            ((5, 64, -2), "reeds", 0),
            ((5, 65, -2), "reeds", 0),
            ((5, 66, -2), "reeds", 0),
        ]);
        // Same for cactus: stray properties cleared,
        // positions/order untouched.
        let out = remap_preset_cells(HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                cell((0, 64, 0), "minecraft:cactus",
                    vec![("age", "2")]),
                cell((0, 65, 0), "cactus", vec![]),
            ],
        })
        .unwrap();
        assert_eq!(positions(&out),
            vec![(0, 64, 0), (0, 65, 0)]);
        assert!(out.cells.iter().all(|c| c.name == "cactus"
            && c.properties.is_empty()));
        // No silent repair: gap, duplicate and
        // descending orders are all rejected whole.
        for cells in [
            vec![
                cell((5, 64, -2), "sugar_cane", vec![]),
                cell((5, 66, -2), "sugar_cane", vec![]),
            ],
            vec![
                cell((5, 64, -2), "sugar_cane", vec![]),
                cell((5, 64, -2), "sugar_cane", vec![]),
            ],
            vec![
                cell((0, 65, 0), "cactus", vec![]),
                cell((0, 64, 0), "cactus", vec![]),
            ],
        ] {
            assert!(remap_preset_cells(
                HorizonFeatureOutcome {
                    placed: true,
                    cells,
                },
            )
            .is_err());
        }
    }

    #[test]
    fn vine_presets_are_translation_invariant() {
        // Every weeping/twisting pin above sits near the
        // origin, so an absolute-coordinate leak (chunk
        // masking, sign mishandling in the scan) would
        // pass them while corrupting strands in far or
        // negative chunks. Same seed at a far origin
        // must stamp the base outcome shifted verbatim
        // -- names, properties (tip age included) and
        // order -- and consume the identical RNG stream.
        for seed in 0..64i64 {
            for (dx, dz) in [(100_000, -100_000),
                             (-99_999, 100_001)] {
                let mut base_rng = LegacyRandom::new(seed);
                let base = weeping_vines_cells(
                    5, (3, 100, 3), &mut base_rng, &air,
                    31, seed,
                )
                .unwrap();
                let mut rng = LegacyRandom::new(seed);
                let out = weeping_vines_cells(
                    5, (3 + dx, 100, 3 + dz), &mut rng,
                    &air, 31, seed,
                )
                .unwrap();
                assert_eq!(out.placed, base.placed);
                assert_eq!(out.cells.len(), base.cells.len(),
                    "weeping seed {seed} shift ({dx},{dz})");
                for (got, want) in
                    out.cells.iter().zip(&base.cells)
                {
                    assert_eq!(got.pos,
                        (want.pos.0 + dx, want.pos.1,
                         want.pos.2 + dz));
                    assert_eq!(got.name, want.name);
                    assert_eq!(got.properties,
                        want.properties);
                }
                assert_eq!(rng.next_long(),
                    base_rng.next_long(),
                    "weeping stream seed {seed}");

                let mut base_rng = LegacyRandom::new(seed);
                let base = twisting_vines_cells(
                    (3, 40, 3), &mut base_rng, &air, 31, seed,
                )
                .unwrap();
                let mut rng = LegacyRandom::new(seed);
                let out = twisting_vines_cells(
                    (3 + dx, 40, 3 + dz), &mut rng, &air,
                    31, seed,
                )
                .unwrap();
                assert_eq!(out.placed, base.placed);
                assert_eq!(out.cells.len(), base.cells.len(),
                    "twisting seed {seed} shift ({dx},{dz})");
                for (got, want) in
                    out.cells.iter().zip(&base.cells)
                {
                    assert_eq!(got.pos,
                        (want.pos.0 + dx, want.pos.1,
                         want.pos.2 + dz));
                    assert_eq!(got.name, want.name);
                    assert_eq!(got.properties,
                        want.properties);
                }
                assert_eq!(rng.next_long(),
                    base_rng.next_long(),
                    "twisting stream seed {seed}");
            }
        }
    }

    #[test]
    fn prioritize_tip_shrink_crosses_multiple_layers() {
        // Existing pins shrink two layers only, so a
        // shrink that stops after emptying the first
        // layer (or takes the remainder from the tip
        // instead of the middle) passes them. Three
        // 2-cell layers, blocker at origin+4 allows 3
        // of 6: prioritize_tip removes 3 from the
        // front in order ([0,1,2] heights), otherwise
        // from the back ([2,1,0]).
        let layers = [
            ColumnLayer::new((2, 2), "stone"),
            ColumnLayer::new((2, 2), "dirt"),
            ColumnLayer::new((2, 2), "cobblestone"),
        ];
        for (prioritize_tip, names) in [
            (true, ["dirt", "cobblestone", "cobblestone"]),
            (false, ["stone", "stone", "dirt"]),
        ] {
            let mut rng = LegacyRandom::new(7);
            let out = horizon_block_column_cells(
                &layers,
                ColumnDirection::Up,
                AllowedPlacement::MatchingBlocks(&["air"]),
                prioritize_tip,
                (0, 64, 0),
                &mut rng,
                |_x, y, _z| (y == 68).then_some("stone"),
            )
            .unwrap();
            assert!(out.placed);
            assert_eq!(
                positions(&out),
                vec![(0, 64, 0), (0, 65, 0), (0, 66, 0)],
                "prioritize_tip={prioritize_tip}"
            );
            assert_eq!(
                out.cells.iter().map(|c| c.name)
                    .collect::<Vec<_>>(),
                names,
                "prioritize_tip={prioritize_tip}"
            );
        }
    }

    #[test]
    fn prioritize_tip_shrink_to_tip_only_and_single_cell() {
        // Boundary of the multi-layer shrink above:
        // truncating 6 cells to exactly the tip layer
        // (2) and to a single cell (1) must keep only
        // tip material under prioritize_tip, and only
        // base material without it -- a shrink that
        // stops at a layer boundary or underflows on
        // the last cell fails the exact names.
        let layers = [
            ColumnLayer::new((2, 2), "stone"),
            ColumnLayer::new((2, 2), "dirt"),
            ColumnLayer::new((2, 2), "cobblestone"),
        ];
        for (blocker_y, tip_names, base_names) in [
            (67, vec!["cobblestone", "cobblestone"],
             vec!["stone", "stone"]),
            (66, vec!["cobblestone"], vec!["stone"]),
        ] {
            for (prioritize_tip, names) in
                [(true, &tip_names), (false, &base_names)]
            {
                let mut rng = LegacyRandom::new(7);
                let out = horizon_block_column_cells(
                    &layers,
                    ColumnDirection::Up,
                    AllowedPlacement::MatchingBlocks(&["air"]),
                    prioritize_tip,
                    (0, 64, 0),
                    &mut rng,
                    |_x, y, _z| {
                        (y == blocker_y).then_some("stone")
                    },
                )
                .unwrap();
                assert!(out.placed);
                assert_eq!(
                    positions(&out),
                    (0..names.len() as i32)
                        .map(|dy| (0, 64 + dy, 0))
                        .collect::<Vec<_>>(),
                    "blocker_y={blocker_y} tip={prioritize_tip}"
                );
                assert_eq!(
                    out.cells.iter().map(|c| c.name)
                        .collect::<Vec<_>>(),
                    *names,
                    "blocker_y={blocker_y} tip={prioritize_tip}"
                );
            }
        }
    }
}

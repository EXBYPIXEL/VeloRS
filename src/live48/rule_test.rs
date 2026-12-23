//! Live-48 lane: vanilla replacement predicates
//! (`minecraft:always_true` / `block_match` /
//! `blockstate_match` / `tag_match` /
//! `random_block_match` / `random_blockstate_match` /
//! `height_match` / `not` / `all_of` / `any_of`, plus
//! Horizon's `horizon:matter_phase`), wrapping Horizon's
//! real `horizon_world::worldgen::rule_test::RuleTest`
//! (`from_json` + `test(state, position, random)`)
//! directly — no local predicate evaluator, no adapted
//! node tree. Bedrock adaptation is only the boundary
//! Horizon needs: an expanded synthetic Java registry
//! (the ore/blob target + output blocks below, plus the
//! air trio `FeatureBlockBindings` requires) with the
//! vanilla ore tags bound over it, so a Bedrock block
//! name resolves to the `BlockStateId` Horizon's own
//! decode bound the rule against. Node semantics are
//! Horizon's: ordered short-circuit `all_of`/`any_of`,
//! `not` complement, height test on `position[1]` only,
//! and a random rule draws `next_float` only when its
//! block/state already matched (`&&` short-circuit) —
//! including at probability 0 and 1, where the draw is
//! still consumed. Nothing here re-rolls or reorders
//! those draws.
//!
//! Why this lane exists: the live ore path used to
//! decode its Horizon features with a placeholder
//! target (`minecraft:always_true` into stone, and the
//! `scattered_ore` twin) against a four-state registry
//! in an all-stone virtual world, so Horizon computed
//! pure geometry and the caller re-implemented the real
//! target test afterwards. Phase A (below) has since
//! swapped that placeholder for `block_match stone`
//! through this module's geometry builders, but the
//! split itself is unchanged: Horizon still computes
//! geometry in the all-stone world and the caller still
//! re-implements the real target test
//! (`worldgen::Gen::place_blob`'s
//! stone/deepslate code + `base_stone_at`, and
//! `place_ore_vein`'s base-stone/blob-cell filter +
//! `ore_name(ore, deep)` variant pick). This module is
//! the real target side of that split: the vanilla
//! ordered target lists (stone-ore-replaceables ->
//! plain ore, deepslate-ore-replaceables -> deepslate
//! ore, and the blob/nether equivalents), decodable by
//! Horizon's own `OreFeature` / `ScatteredOreFeature` /
//! `ReplaceBlockFeature::from_json`, and evaluable
//! caller-side through `TargetSet::first_match` with
//! exactly Horizon's first-matching-target-wins order.
//!
//! PHASE A + B + C WIRED (group E + G5,
//! 2026-12-16; no cargo run in this lane; phase B/C
//! contract pinned by the tests below).
//! - Phase A landed: `features::horizon_ore_feature`
//!   and `horizon_scattered_ore_feature` now build
//!   their JSON through `geometry_ore_feature_json` /
//!   `geometry_scattered_ore_feature_json` below
//!   (production callers in src/features.rs), and
//!   `grep -c always_true src/features.rs` is 0. That
//!   is plumbing only: the target is `block_match
//!   stone` into stone at discard 0.0 in the same
//!   all-stone virtual world, output-neutral by
//!   construction (contract pinned by
//!   `phase_a_geometry_matches_always_true_only_in_
//!   all_stone_world` below). It must NOT be counted
//!   live/vanilla: no real target is tested in
//!   generation yet, and caller filtering is unchanged.
//! - Phase B landed (group E): `worldgen::Gen::place_blob`
//!   and `place_ore_vein` resolve the current block name
//!   (blob cell, else synthesised stone/deepslate behind
//!   the base-stone gate, else `None`) and stamp
//!   `cached_*_target_set(..).first_match(..)`'s output;
//!   the local target-code match and `ore_name` are
//!   deleted. `BedrockRuleTest` still has no production
//!   caller outside the target sets. Phase C (full
//!   Horizon `place` over a name world) now has its
//!   in-file production entry (`place_ore_phase_c` /
//!   `place_scattered_ore_phase_c` over
//!   `PhaseCNameWorld`, cached decoded features, real
//!   ocean-floor height gate); G5 wired it as the
//!   production caller in `worldgen::Gen::place_ore_vein`
//!   (emerald via the scattered entry), replacing the
//!   geometry + phase-B loop + caller discard roll for
//!   ore veins. `place_blob` stays phase B.
//! - There is no constructor to inject a decoded rule
//!   into a Horizon feature: `grep -n "targets:"
//!   crates/horizon-world/src/worldgen/ore_feature.rs
//!   crates/horizon-world/src/worldgen/block_feature.rs`
//!   shows private `targets: BlockReplacements` fields,
//!   `BlockReplacements` itself is `pub(crate)`
//!   (block_feature.rs), and structure-processor
//!   `Rule { input, location, .. }` fields are private
//!   too (structure/processor.rs). Wiring therefore
//!   goes through JSON (`*_feature_json` /
//!   `targets_json` below into `from_json`), never
//!   through building Horizon's target vec directly.
//! - `horizon:matter_phase` with `SOLID` cannot decode
//!   against the ore path's bindings:
//!   `FeatureBlockBindings::new` leaves `can_occlude`
//!   unset and rule_test.rs then errors
//!   `Field("matter phase block properties")`; only
//!   `with_block_properties` (features.rs vegetation
//!   bindings) sets it. This module's palette bindings
//!   deliberately mirror the ore bindings, so SOLID
//!   decode errors here too (pinned by a test) instead
//!   of silently matching nothing — including with
//!   `invert_condition: true`, because the error is at
//!   decode, before inversion. LIQUID / AIR /
//!   AIR_RAIL_OR_CHAIN / LIQUID_RAIL_OR_CHAIN decode
//!   and test for real, draw no RNG, and are
//!   case-sensitive (`"liquid"` errors). An inverted
//!   phase matches the unknown sentinel (it is neither
//!   air, liquid nor rail/chain), so inverted
//!   matter_phase is not a safe "some solid block"
//!   test over unmodelled Bedrock names. Use the typed
//!   `BedrockRuleTest::matter_phase` constructor; raw
//!   datapack JSON keeps vendored behaviour.
//! Real-target side is live via phase B; do not claim
//! it vanilla-counted or phone-verified (golden re-pin
//! + BDS diff owed for the phase-B output deltas).
//!
//! Exact wiring for the integrator, in order:
//! 1. DONE (integrator mount): `pub mod live48;` in
//!    `src/lib.rs` + `pub mod rule_test;` in
//!    `src/live48/mod.rs`. No Cargo.toml change was
//!    needed: `horizon_world` and `horizon_core` are
//!    already root dependencies. This step alone
//!    counts for nothing live (see above).
//! 2. DONE Phase A (geometry-preserving):
//!    `features::horizon_ore_feature` /
//!    `horizon_scattered_ore_feature` build JSON via
//!    `geometry_ore_feature_json(size)` /
//!    `geometry_scattered_ore_feature_json(size)`
//!    with `.expect("ore size bound checked by
//!    caller")`; `grep -c always_true src/features.rs`
//!    is 0. The always_true contract this rests on,
//!    exactly: vendored `always_true` is `Node::True`
//!    — matches every state (air and the unknown
//!    sentinel included), draws no RNG, and is
//!    height-free in Horizon's pure-height memo.
//!    `block_match stone` shares the no-draw /
//!    height-free properties but matches stone only,
//!    so the two are equivalent ONLY where every
//!    tested cell reads stone, the output is stone
//!    and discard is 0.0 — i.e. today's all-stone
//!    virtual world. Cells, order, dedup and RNG are
//!    then bit-identical (pinned at feature level,
//!    ore + scattered, several seeds/sizes, by the
//!    pass-4 contract test below, which also pins the
//!    divergence on a granite world). If the virtual
//!    world ever reads real terrain names, geometry
//!    JSON stops being geometry-only — that is phase
//!    C and must switch to the real target lists, not
//!    keep the stone target. `ore_blob_cells` bounds
//!    size to 1..=64 and `scattered_ore_cells` to
//!    0..=64, inside the vendored 0..=64 bound these
//!    builders enforce (`None` outside; callers
//!    expect, so an out-of-bound caller is a panic,
//!    not a silent empty vein). Phase A is
//!    output-neutral and must NOT be counted live.
//! 3. DONE Phase B (group E, 2026-12-16; real targets,
//!    caller-side, exactly as specified here): in
//!    `worldgen::Gen::place_ore_vein`, resolve the
//!    current block name per cell —
//!    `blob_cells.get(&(bx, by, bz))` if present, else
//!    `Some("minecraft:deepslate")` /
//!    `Some("minecraft:stone")` when `base_stone_at`
//!    holds (split by `deepslate_at`, as today), else
//!    `None` — then
//!    `let set = crate::live48::rule_test::cached_ore_target_set(ore);`
//!    once per vein and
//!    `let Some(name) = set.first_match(current, [bx, by, bz], rng)
//!        else { continue };`
//!    per cell. That replaces the base-stone/blob
//!    filter and `ore_name(ore, deep)` together: the
//!    matched target's output already is the plain or
//!    deepslate variant. This is NOT output-neutral
//!    (pass-6 old-vs-new table test below): today any
//!    blob cell is eligible and the variant follows
//!    `blob == tuff || deepslate_at`, so phase B
//!    changes exactly the cells where that filter was
//!    non-vanilla — dirt/gravel blob hosts stop
//!    becoming ore, infested stops replacing
//!    granite-family/tuff/dirt/gravel blob hosts
//!    (host block only), and a granite-family host
//!    under the deepslate gradient would give the
//!    plain variant (unreachable via today's BLOBS
//!    code-0 guard, pinned anyway). Non-blob base
//!    stone and tuff hosts are unchanged. Rejected
//!    cells also stop consuming the discard roll, so
//!    the RNG stream shifts downstream: golden hashes
//!    WILL move and phase B needs a BDS diff, it must
//!    not be smuggled in as a neutral refactor. Keep
//!    today's exact guards before it
//!    (carved cells skip; an already-placed non-blob
//!    cell skips, while a blob cell is the `current`
//!    name above) and the
//!    `ore_air_exposure_keep(discard, exposed, rng)`
//!    roll after it, in today's order: vanilla order
//!    is target match, then discard roll, then
//!    exposure. The ore/blob tag pairs are disjoint,
//!    so first-match + caller discard is equivalent to
//!    Horizon's in-`place` loop; for overlapping
//!    custom targets it is not (Horizon retries the
//!    next target when exposure discards) — those must
//!    go through phase C, not `first_match`.
//!    `place_blob` is the same current-name shape with
//!    `cached_blob_target_set(name, target)` (target
//!    codes 0 stone / 1 deepslate / 2 either, as
//!    worldgen's BLOBS table already passes), but its
//!    guards differ: carved / already-placed cells
//!    (including earlier blob cells) still skip before
//!    the test, so `current` is only the synthesised
//!    stone/deepslate name when `base_stone_at` holds,
//!    else `None`; there is no blob-cell current name
//!    to resolve. For `place_blob` only, and only for
//!    the (name, code) pairs today's BLOBS table
//!    actually passes (granite/diorite/andesite/dirt
//!    code 0, tuff code 1, gravel code 2), that
//!    resolution is output-preserving (pass-6 table
//!    test): dirt code 0 remains stone-tag only (it
//!    does NOT gain tuff/deepslate) and gravel code 2
//!    is the one `base_stone_overworld` target. Other
//!    pairs are not table pairs — do not pass them;
//!    of those, tuff code 2 above the gradient would
//!    miss its deep-only target, while gravel code
//!    0/1 stay side-restricted (stone-/deepslate-tag
//!    only, pinned in the pass-6 test) and do not
//!    gain the other side. Switching dirt to the
//!    unrestricted `blob_targets("dirt")` list would
//!    be a separate vanilla-list change (dirt then
//!    also replaces tuff/deepslate), would move golden
//!    hashes, and must be re-pinned / BDS-diffed rather
//!    than smuggled into phase B. Emerald stays
//!    `scattered_ore_cells` geometry in phase B; only
//!    its filter changes.
//! 4. Phase C (full Horizon `place`): the in-file
//!    entry now exists — `place_ore_phase_c` /
//!    `place_scattered_ore_phase_c` decode
//!    `ore_feature_json` / `scattered_ore_feature_json`
//!    against `TargetPalette::with_bindings` (cached
//!    per thread) and run Horizon's `place` over
//!    `PhaseCNameWorld`: reads answer
//!    `palette.id_or_unknown(name_at(pos))`
//!    (`None` name = air), writes record
//!    `(position, palette.name(state))` in Horizon
//!    order AND answer later reads with the written
//!    name (scattered attempts can revisit a cell; a
//!    placed ore name must not re-match). Outside
//!    `[min_y, max_y]` reads are air / section reads
//!    are `None` (cell skipped, no test, no draw), a
//!    `None` neighbour counts as air (exposed), and
//!    writes outside build height are refused, never
//!    recorded. The height gate is real:
//!    `any_height_at_least` is left at Horizon's
//!    default `None`, so `OreFeature::place` falls
//!    back to per-column `height(OceanFloorWg, x, z)`
//!    = the caller's `ocean_floor_at(x, z)` closure —
//!    not always-true. Discard draws inside `place`:
//!    none at discard 0 or 1, one `next_float` per
//!    matched target in between — including the retry
//!    target when exposure discards an overlapping
//!    first target (pass-6 name-world test).
//!    INTEGRATOR WIRING DONE (G5, worldgen
//!    place_ore_vein):
//!    in `worldgen::Gen::place_ore_vein`, replace the
//!    `features::ore_blob_cells` / `scattered_ore_cells`
//!    geometry call + phase-B `first_match_cached`
//!    loop + `ore_air_exposure_keep` roll with one
//!    `place_ore_phase_c` (emerald:
//!    `place_scattered_ore_phase_c`) call supplying
//!    (a) `name_at`: carved -> `None`, blob cell ->
//!    blob name, already-placed non-blob cell -> its
//!    placed name, else synthesised stone/deepslate
//!    behind `base_stone_at`/`deepslate_at`, else
//!    `None` — exactly phase B's `current` resolution,
//!    now per read incl. exposure neighbours;
//!    (b) `ocean_floor_at`: the real ocean-floor
//!    height per column (today `height_at`-family;
//!    must be pure, no RNG, callable for columns
//!    outside the chunk); (c) `PhaseCPlacement`
//!    origin/min/max/sea-level from the dimension;
//!    then stamp each returned `(pos, name)` through
//!    today's `put(blocks, bounds, ..)` (returned
//!    writes can fall outside chunk bounds, as vein
//!    cells do today). Delete the caller-side
//!    `ore_air_exposure_keep` roll for those veins:
//!    Horizon rolls discard inside `place`, keeping
//!    both double-rolls and shifts the stream. Note
//!    the RNG stream WILL shift vs phase B (geometry
//!    draws now interleave with discard draws inside
//!    `place`, rejected hosts draw nothing, height
//!    gate can skip a vein after its header draws):
//!    golden re-pin + BDS diff owed, not a neutral
//!    refactor. `place_blob` stays phase B unless a
//!    blob phase-C entry is added the same way.
//!
//! Honest limits of the palette boundary: states carry
//! no properties except deepslate/basalt `axis=y` and
//! water/lava `level=0`, so `blockstate_match` on any
//! other property (e.g. `deepslate[axis=x]`) decodes
//! to the default state or errors exactly as
//! Horizon's codec does over this registry — it does
//! not see Bedrock state properties. Unknown Bedrock
//! names test as the `bedrock_horizon:unknown`
//! sentinel: `always_true` / `not(block_match ..)`
//! match it, every block/tag/state match misses it,
//! which is the correct answer for "some other block"
//! and never a false ore target. `tag_match` on a tag
//! this palette does not bind is rejected by the
//! constructors below, because vendored decode reads
//! an unbound tag as an empty set (silent never-match)
//! — datapack rules decoded through `from_json`
//! directly keep that vendored behaviour, so bind
//! their tags in `TargetPalette::tags` first.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use horizon_core::random::RandomSource;
use horizon_world::registry::{BlockRegistry, BlockStateId};
use horizon_world::worldgen::block_feature::FeatureBlockBindings;
use horizon_world::worldgen::rule_test::RuleTest as HorizonRuleTest;
use horizon_world::worldgen::DecodeError;

/// Sentinel registry name for "a Bedrock block this
/// palette does not model". Never a real Bedrock name,
/// so no block/tag/state rule can match it by accident.
pub const UNKNOWN_BLOCK: &str = "bedrock_horizon:unknown";

/// Palette states: (name, optional single property).
/// Order is the synthetic `BlockStateId` order; ids are
/// only meaningful inside this palette. The air trio
/// comes first because `FeatureBlockBindings::new`
/// requires `minecraft:air` / `cave_air` / `void_air`
/// defaults. Water/lava carry `level=0` because
/// Horizon's fluid table rejects a liquid state
/// without a level; deepslate/basalt carry their
/// vanilla default `axis=y`.
const PALETTE: &[(&str, Option<(&str, &str)>)] = &[
    ("minecraft:air", None),
    ("minecraft:cave_air", None),
    ("minecraft:void_air", None),
    (UNKNOWN_BLOCK, None),
    // Ore/blob target blocks.
    ("minecraft:stone", None),
    ("minecraft:granite", None),
    ("minecraft:diorite", None),
    ("minecraft:andesite", None),
    ("minecraft:tuff", None),
    ("minecraft:deepslate", Some(("axis", "y"))),
    ("minecraft:dirt", None),
    ("minecraft:gravel", None),
    ("minecraft:clay", None),
    ("minecraft:sand", None),
    ("minecraft:red_sand", None),
    ("minecraft:sandstone", None),
    ("minecraft:red_sandstone", None),
    ("minecraft:terracotta", None),
    ("minecraft:bedrock", None),
    ("minecraft:netherrack", None),
    ("minecraft:blackstone", None),
    ("minecraft:basalt", Some(("axis", "y"))),
    ("minecraft:smooth_basalt", None),
    ("minecraft:end_stone", None),
    ("minecraft:obsidian", None),
    ("minecraft:water", Some(("level", "0"))),
    ("minecraft:lava", Some(("level", "0"))),
    ("minecraft:rail", None),
    ("minecraft:iron_chain", None),
    // Ore/blob output blocks.
    ("minecraft:coal_ore", None),
    ("minecraft:deepslate_coal_ore", None),
    ("minecraft:copper_ore", None),
    ("minecraft:deepslate_copper_ore", None),
    ("minecraft:iron_ore", None),
    ("minecraft:deepslate_iron_ore", None),
    ("minecraft:gold_ore", None),
    ("minecraft:deepslate_gold_ore", None),
    ("minecraft:redstone_ore", None),
    ("minecraft:deepslate_redstone_ore", None),
    ("minecraft:lapis_ore", None),
    ("minecraft:deepslate_lapis_ore", None),
    ("minecraft:diamond_ore", None),
    ("minecraft:deepslate_diamond_ore", None),
    ("minecraft:emerald_ore", None),
    ("minecraft:deepslate_emerald_ore", None),
    ("minecraft:infested_stone", None),
    ("minecraft:infested_deepslate", None),
    ("minecraft:nether_gold_ore", None),
    ("minecraft:nether_quartz_ore", None),
    ("minecraft:gilded_blackstone", None),
    ("minecraft:ancient_debris", None),
    // Bedrock spelling of Java's `nether_quartz_ore`
    // (registry.rs alias table; dimensions.rs stamps
    // `minecraft:quartz_ore`). Appended last so no
    // existing palette id shifts. The Java spelling
    // above stays for datapack JSON decode; target
    // outputs stamp this Bedrock name.
    ("minecraft:quartz_ore", None),
];

/// Vanilla tag contents over the palette. `base_stone_
/// overworld` mirrors features.rs `veg_tags` exactly;
/// the ore-replaceables pair is the vanilla datapack
/// split every overworld ore configured feature uses;
/// `base_stone_nether` is the nether equivalent.
const TAGS: &[(&str, &[&str])] = &[
    (
        "minecraft:stone_ore_replaceables",
        &[
            "minecraft:stone",
            "minecraft:granite",
            "minecraft:diorite",
            "minecraft:andesite",
        ],
    ),
    (
        "minecraft:deepslate_ore_replaceables",
        &["minecraft:deepslate", "minecraft:tuff"],
    ),
    (
        "minecraft:base_stone_overworld",
        &[
            "minecraft:stone",
            "minecraft:granite",
            "minecraft:diorite",
            "minecraft:andesite",
            "minecraft:tuff",
            "minecraft:deepslate",
        ],
    ),
    (
        "minecraft:base_stone_nether",
        &[
            "minecraft:netherrack",
            "minecraft:basalt",
            "minecraft:blackstone",
        ],
    ),
];

/// Errors this boundary adds on top of Horizon's
/// `DecodeError`: names/tags outside the palette are
/// refused up front instead of decoding to a rule that
/// silently never matches.
#[derive(Debug)]
pub enum RuleTestError {
    Decode(DecodeError),
    UnknownBlock(String),
    UnknownTag(String),
    UnknownOre(String),
    InvalidSize(i32),
    InvalidDiscard(f32),
    /// Phase-C origin within 4096 of an i32 extreme
    /// (mirrors features.rs `validate_feature_origin`):
    /// Horizon's sphere chain would wrap.
    InvalidOrigin([i32; 3]),
    /// Phase-C build height with `max_y < min_y` or a
    /// span that does not fit Horizon's `height: i32`.
    InvalidBuildHeight { min_y: i32, max_y: i32 },
    /// Horizon's `place` itself failed (work limit /
    /// query / random bound), stringified at the
    /// boundary. Unreachable for the bounded ore
    /// sizes and infallible name world here; surfaced
    /// instead of panicking or silently placing
    /// nothing.
    Place(String),
}

impl std::fmt::Display for RuleTestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(e) => write!(f, "rule test decode: {e}"),
            Self::UnknownBlock(n) => {
                write!(f, "block not in rule-test palette: {n}")
            }
            Self::UnknownTag(n) => {
                write!(f, "tag not bound in rule-test palette: {n}")
            }
            Self::UnknownOre(n) => write!(f, "unknown ore/blob name: {n}"),
            Self::InvalidSize(s) => {
                write!(f, "ore size outside vendored bound 0..=64: {s}")
            }
            Self::InvalidDiscard(d) => {
                write!(f, "discard chance outside 0.0..=1.0: {d}")
            }
            Self::InvalidOrigin(o) => {
                write!(f, "phase-C origin within 4096 of i32 extreme: {o:?}")
            }
            Self::InvalidBuildHeight { min_y, max_y } => {
                write!(f, "phase-C build height min {min_y} max {max_y}")
            }
            Self::Place(e) => write!(f, "horizon place failed: {e}"),
        }
    }
}
impl std::error::Error for RuleTestError {}
impl From<DecodeError> for RuleTestError {
    fn from(e: DecodeError) -> Self {
        Self::Decode(e)
    }
}

/// Normalise a Bedrock name the way Horizon's
/// identifier decode does: bare path means
/// `minecraft:` namespace.
fn normalise(name: &str) -> String {
    match name.split_once(':') {
        Some((ns, path)) if !ns.is_empty() => format!("{ns}:{path}"),
        Some((_, path)) => format!("minecraft:{path}"),
        None => format!("minecraft:{name}"),
    }
}

/// The synthetic registry + tag bindings every rule in
/// this module decodes against. Build once per thread
/// (see `with_palette`); decoded rules own their bound
/// state sets and outlive the palette.
pub struct TargetPalette {
    registry: BlockRegistry,
    ids: BTreeMap<&'static str, BlockStateId>,
}

impl TargetPalette {
    pub fn new() -> Self {
        use horizon_core::nbt::Tag;
        let states: Vec<Tag> = PALETTE
            .iter()
            .map(|(name, prop)| {
                let mut entries =
                    vec![("id", Tag::String((*name).into()))];
                if let Some((k, v)) = prop {
                    entries.push((
                        "properties",
                        Tag::compound([(*k, Tag::String((*v).into()))]),
                    ));
                }
                Tag::compound(entries)
            })
            .collect();
        let defaults: horizon_core::nbt::Compound = PALETTE
            .iter()
            .enumerate()
            .map(|(i, (name, _))| ((*name).into(), Tag::Int(i as i32)))
            .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .expect("rule-test palette registry is valid");
        let ids = PALETTE
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (*name, BlockStateId(i as u32)))
            .collect();
        Self { registry, ids }
    }

    /// Tag snapshot for `FeatureBlockBindings::with_tags`.
    pub fn tags() -> BTreeMap<String, Vec<String>> {
        TAGS.iter()
            .map(|(tag, blocks)| {
                (
                    (*tag).to_string(),
                    blocks.iter().map(|b| (*b).to_string()).collect(),
                )
            })
            .collect()
    }

    /// Run `f` with bindings over this palette. Mirrors
    /// features.rs `horizon_feature_bindings`, plus the
    /// ore tags; block properties are deliberately not
    /// bound (see module header, matter_phase SOLID).
    pub fn with_bindings<R>(
        &self,
        f: impl FnOnce(&FeatureBlockBindings<'_>) -> R,
    ) -> R {
        let bindings = FeatureBlockBindings::with_tags(
            &self.registry,
            BTreeSet::new(),
            &Self::tags(),
        )
        .expect("rule-test palette bindings are valid");
        f(&bindings)
    }

    pub fn registry(&self) -> &BlockRegistry {
        &self.registry
    }

    /// Palette id for a Bedrock name (bare or
    /// `minecraft:`-prefixed), `None` if unmodelled.
    pub fn id(&self, name: &str) -> Option<BlockStateId> {
        self.ids.get(normalise(name).as_str()).copied()
    }

    /// Palette id, or the unknown sentinel for an
    /// unmodelled name. This is the mapping a phase-C
    /// world adapter answers `block()` with.
    pub fn id_or_unknown(&self, name: &str) -> BlockStateId {
        self.id(name).unwrap_or(self.ids[UNKNOWN_BLOCK])
    }

    /// Bedrock name for a palette id (phase-C
    /// `set_block` recording), `None` outside the
    /// palette.
    pub fn name(&self, id: BlockStateId) -> Option<&'static str> {
        PALETTE.get(id.0 as usize).map(|(name, _)| *name)
    }

    pub fn knows_block(&self, name: &str) -> bool {
        self.id(name).is_some()
    }

    pub fn knows_tag(&self, tag: &str) -> bool {
        let tag = normalise(tag);
        TAGS.iter().any(|(t, _)| *t == tag)
    }
}

impl Default for TargetPalette {
    fn default() -> Self {
        Self::new()
    }
}

thread_local! {
    static PALETTE_CACHE: RefCell<Option<Rc<TargetPalette>>> =
        const { RefCell::new(None) };
}

/// Shared per-thread palette, built on first use.
/// Generation threads each get their own; no locking,
/// matching features.rs decoded-feature caches.
pub fn with_palette<R>(f: impl FnOnce(&TargetPalette) -> R) -> R {
    let palette = PALETTE_CACHE.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| Rc::new(TargetPalette::new()))
            .clone()
    });
    f(&palette)
}

/// Static palette spelling for a Bedrock name, or
/// `UNKNOWN_BLOCK` when unmodelled. Lets a phase-C
/// caller snapshot placed overlay names into the
/// `&'static str` its `name_at` closure must return,
/// without leaking or inventing a name.
pub fn static_palette_name(name: &str) -> &'static str {
    with_palette(|palette| {
        palette
            .ids
            .get_key_value(normalise(name).as_str())
            .map(|(key, _)| *key)
            .unwrap_or(UNKNOWN_BLOCK)
    })
}

/// `horizon:matter_phase` phases, exactly the five
/// case-sensitive names vendored decode accepts
/// (`phase_to_test_for`). Typed so constructed rules
/// cannot smuggle an unknown/lowercase phase or JSON
/// metacharacters into the decode string; datapack
/// JSON through `BedrockRuleTest::from_json` keeps
/// vendored errors for those instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MatterPhaseKind {
    /// Not air, not liquid, and `can_occlude`. Cannot
    /// decode against this palette (see header): the
    /// constructor returns Horizon's decode error.
    Solid,
    Liquid,
    Air,
    AirRailOrChain,
    LiquidRailOrChain,
}

impl MatterPhaseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "SOLID",
            Self::Liquid => "LIQUID",
            Self::Air => "AIR",
            Self::AirRailOrChain => "AIR_RAIL_OR_CHAIN",
            Self::LiquidRailOrChain => "LIQUID_RAIL_OR_CHAIN",
        }
    }
}

/// A decoded Horizon `RuleTest` bound to the palette.
/// Clone is cheap (bound state sets are `Arc`s inside
/// Horizon); cache decoded sets, do not re-decode per
/// cell.
#[derive(Clone, Debug)]
pub(crate) struct BedrockRuleTest {
    inner: HorizonRuleTest,
}

impl BedrockRuleTest {
    /// Decode datapack rule JSON against the palette,
    /// through Horizon's own `RuleTest::from_json`.
    /// Unknown predicate types, unknown blocks and
    /// malformed JSON error; an unbound `tag_match`
    /// tag decodes to Horizon's empty set (see header)
    /// — prefer `tag_match` below for constructed
    /// rules, which refuses unbound tags.
    pub fn from_json(
        json: &str,
        palette: &TargetPalette,
    ) -> Result<Self, RuleTestError> {
        Ok(Self {
            inner: palette
                .with_bindings(|b| HorizonRuleTest::from_json(json, b))?,
        })
    }

    /// The vendored rule, for callers that already hold
    /// palette `BlockStateId`s (phase-C world adapter).
    pub fn inner(&self) -> &HorizonRuleTest {
        &self.inner
    }

    /// Test a palette state directly. RNG draws are
    /// Horizon's: random rules draw only on a block /
    /// state match, in node order, short-circuited.
    pub fn test_state(
        &self,
        state: BlockStateId,
        position: [i32; 3],
        rng: &mut impl RandomSource,
    ) -> bool {
        self.inner.test(state, position, rng)
    }

    /// Test a Bedrock block name at a position.
    /// Unmodelled names test as the unknown sentinel.
    pub fn test_name(
        &self,
        palette: &TargetPalette,
        name: &str,
        position: [i32; 3],
        rng: &mut impl RandomSource,
    ) -> bool {
        self.inner
            .test(palette.id_or_unknown(name), position, rng)
    }

    fn decode(
        json: String,
        palette: &TargetPalette,
    ) -> Result<Self, RuleTestError> {
        Self::from_json(&json, palette)
    }

    /// `minecraft:always_true` (vendored `Node::True`):
    /// matches every state — air, fluids and the
    /// unknown sentinel included — at every position,
    /// and draws no RNG. Kept for processor location
    /// predicates and tests; ore/feature targets must
    /// use the real lists below, not this. Its only
    /// equivalence to `block_match stone` is the
    /// phase-A all-stone geometry contract (header
    /// step 2); anywhere else the two diverge.
    pub fn always_true(palette: &TargetPalette) -> Self {
        Self::decode(
            "{\"predicate_type\":\"minecraft:always_true\"}".into(),
            palette,
        )
        .expect("always_true JSON is valid")
    }

    /// `minecraft:block_match` on a palette block.
    pub fn block_match(
        palette: &TargetPalette,
        block: &str,
    ) -> Result<Self, RuleTestError> {
        let block = checked_block(palette, block)?;
        Self::decode(
            format!(
                "{{\"predicate_type\":\"minecraft:block_match\",\
                 \"block\":\"{block}\"}}"
            ),
            palette,
        )
    }

    /// `minecraft:tag_match` on a palette-bound tag.
    /// Unbound tags error here instead of decoding to
    /// Horizon's silent empty set.
    pub fn tag_match(
        palette: &TargetPalette,
        tag: &str,
    ) -> Result<Self, RuleTestError> {
        let tag = normalise(tag);
        if !palette.knows_tag(&tag) {
            return Err(RuleTestError::UnknownTag(tag));
        }
        Self::decode(
            format!(
                "{{\"predicate_type\":\"minecraft:tag_match\",\
                 \"tag\":\"{tag}\"}}"
            ),
            palette,
        )
    }

    /// `minecraft:blockstate_match` on a palette
    /// block's default state (palette states carry at
    /// most one property; see header limits).
    pub fn blockstate_match(
        palette: &TargetPalette,
        block: &str,
    ) -> Result<Self, RuleTestError> {
        let block = checked_block(palette, block)?;
        Self::decode(
            format!(
                "{{\"predicate_type\":\
                 \"minecraft:blockstate_match\",\"block_state\":\
                 {{\"id\":\"{block}\"}}}}"
            ),
            palette,
        )
    }

    /// `minecraft:random_block_match`. Probability is
    /// passed through unclamped, as vendored decode
    /// does (unrestricted finite float); a matching
    /// block consumes one draw even at 0.0 / 1.0.
    /// NaN/infinity error at JSON decode.
    pub fn random_block_match(
        palette: &TargetPalette,
        block: &str,
        probability: f32,
    ) -> Result<Self, RuleTestError> {
        let block = checked_block(palette, block)?;
        Self::decode(
            format!(
                "{{\"predicate_type\":\
                 \"minecraft:random_block_match\",\"block\":\
                 \"{block}\",\"probability\":{probability}}}"
            ),
            palette,
        )
    }

    /// `minecraft:random_blockstate_match` on a
    /// palette block's default state. Same probability
    /// and draw contract as `random_block_match`:
    /// finite out-of-range values pass through, a
    /// matching state consumes one draw even at 0/1,
    /// and NaN/infinity cannot be represented in the
    /// JSON decode and therefore error.
    pub fn random_blockstate_match(
        palette: &TargetPalette,
        block: &str,
        probability: f32,
    ) -> Result<Self, RuleTestError> {
        let block = checked_block(palette, block)?;
        Self::decode(
            format!(
                "{{\"predicate_type\":\
                 \"minecraft:random_blockstate_match\",\
                 \"block_state\":{{\"id\":\"{block}\"}},\
                 \"probability\":{probability}}}"
            ),
            palette,
        )
    }

    /// `minecraft:height_match`, inclusive Y range.
    /// An inverted range decodes and never matches,
    /// exactly as vendored.
    pub fn height_match(
        palette: &TargetPalette,
        min_inclusive: i32,
        max_inclusive: i32,
    ) -> Result<Self, RuleTestError> {
        Self::decode(
            format!(
                "{{\"predicate_type\":\"minecraft:height_match\",\
                 \"min_inclusive\":{min_inclusive},\
                 \"max_inclusive\":{max_inclusive}}}"
            ),
            palette,
        )
    }

    /// `minecraft:not` over a rule JSON fragment.
    pub fn not_json(
        palette: &TargetPalette,
        rule_json: &str,
    ) -> Result<Self, RuleTestError> {
        Self::decode(
            format!(
                "{{\"predicate_type\":\"minecraft:not\",\
                 \"rule\":{rule_json}}}"
            ),
            palette,
        )
    }

    /// `minecraft:all_of` over rule JSON fragments,
    /// evaluated in order with short-circuit.
    pub fn all_of_json(
        palette: &TargetPalette,
        rules_json: &[&str],
    ) -> Result<Self, RuleTestError> {
        Self::decode(
            format!(
                "{{\"predicate_type\":\"minecraft:all_of\",\
                 \"rules\":[{}]}}",
                rules_json.join(",")
            ),
            palette,
        )
    }

    /// `minecraft:any_of` over rule JSON fragments,
    /// evaluated in order with short-circuit.
    pub fn any_of_json(
        palette: &TargetPalette,
        rules_json: &[&str],
    ) -> Result<Self, RuleTestError> {
        Self::decode(
            format!(
                "{{\"predicate_type\":\"minecraft:any_of\",\
                 \"rules\":[{}]}}",
                rules_json.join(",")
            ),
            palette,
        )
    }

    /// `horizon:matter_phase` (Repurposed Structures'
    /// MatterPhaseRuleTest, as vendored). `invert`
    /// maps to `invert_condition`: vendored test is
    /// `matched != invert`, draws no RNG, and reads
    /// only the state. Liquid is the palette fluid
    /// table (water/lava `level=0`); air is the air
    /// trio; rail-or-chain is `minecraft:rail` /
    /// `minecraft:iron_chain` as bound in the palette.
    /// `Solid` always errors here — palette bindings
    /// deliberately leave `can_occlude` unset, mirroring
    /// the ore path (header) — inverted or not. An
    /// inverted non-solid phase matches the unknown
    /// sentinel and every other non-matching block, so
    /// it is not a solid-block test.
    pub fn matter_phase(
        palette: &TargetPalette,
        phase: MatterPhaseKind,
        invert: bool,
    ) -> Result<Self, RuleTestError> {
        Self::decode(
            format!(
                "{{\"predicate_type\":\"horizon:matter_phase\",\
                 \"phase_to_test_for\":\"{}\",\
                 \"invert_condition\":{invert}}}",
                phase.as_str()
            ),
            palette,
        )
    }
}

fn checked_block(
    palette: &TargetPalette,
    block: &str,
) -> Result<String, RuleTestError> {
    let block = normalise(block);
    if palette.knows_block(&block) {
        Ok(block)
    } else {
        Err(RuleTestError::UnknownBlock(block))
    }
}

/// Rule JSON fragments for the vanilla target rules,
/// shared by the target lists and the JSON builders so
/// the two can never drift.
pub mod rule_json {
    pub const STONE_ORE_REPLACEABLES: &str =
        "{\"predicate_type\":\"minecraft:tag_match\",\
         \"tag\":\"minecraft:stone_ore_replaceables\"}";
    pub const DEEPSLATE_ORE_REPLACEABLES: &str =
        "{\"predicate_type\":\"minecraft:tag_match\",\
         \"tag\":\"minecraft:deepslate_ore_replaceables\"}";
    pub const BASE_STONE_OVERWORLD: &str =
        "{\"predicate_type\":\"minecraft:tag_match\",\
         \"tag\":\"minecraft:base_stone_overworld\"}";
    pub const BASE_STONE_NETHER: &str =
        "{\"predicate_type\":\"minecraft:tag_match\",\
         \"tag\":\"minecraft:base_stone_nether\"}";
    pub const BLOCK_STONE: &str =
        "{\"predicate_type\":\"minecraft:block_match\",\
         \"block\":\"minecraft:stone\"}";
    pub const BLOCK_DEEPSLATE: &str =
        "{\"predicate_type\":\"minecraft:block_match\",\
         \"block\":\"minecraft:deepslate\"}";
    pub const BLOCK_NETHERRACK: &str =
        "{\"predicate_type\":\"minecraft:block_match\",\
         \"block\":\"minecraft:netherrack\"}";
    pub const BLOCK_BLACKSTONE: &str =
        "{\"predicate_type\":\"minecraft:block_match\",\
         \"block\":\"minecraft:blackstone\"}";
}

/// One ordered replacement target: rule JSON plus the
/// Bedrock output block name a match stamps. Order is
/// semantic — first matching target wins, in Horizon
/// `place` and in `TargetSet::first_match` alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplacementTarget {
    pub rule_json: &'static str,
    pub output: &'static str,
}

const fn target(
    rule_json: &'static str,
    output: &'static str,
) -> ReplacementTarget {
    ReplacementTarget { rule_json, output }
}

/// Vanilla ordered targets for an overworld ore, by
/// the names worldgen already uses (`coal_ore`,
/// `emerald_ore`, `infested_stone`, ...; a
/// `minecraft:` prefix is accepted). Plain/deepslate
/// variant selection is the target list itself — the
/// caller no longer picks a variant from Y or from
/// the replaced blob name. `None` for a non-ore name.
pub fn ore_targets(ore: &str) -> Option<Vec<ReplacementTarget>> {
    use rule_json as r;
    let (plain, deep) = match ore.strip_prefix("minecraft:").unwrap_or(ore) {
        "coal_ore" => ("minecraft:coal_ore", "minecraft:deepslate_coal_ore"),
        "copper_ore" => {
            ("minecraft:copper_ore", "minecraft:deepslate_copper_ore")
        }
        "iron_ore" => ("minecraft:iron_ore", "minecraft:deepslate_iron_ore"),
        "gold_ore" => ("minecraft:gold_ore", "minecraft:deepslate_gold_ore"),
        "redstone_ore" => (
            "minecraft:redstone_ore",
            "minecraft:deepslate_redstone_ore",
        ),
        "lapis_ore" => {
            ("minecraft:lapis_ore", "minecraft:deepslate_lapis_ore")
        }
        "diamond_ore" => {
            ("minecraft:diamond_ore", "minecraft:deepslate_diamond_ore")
        }
        "emerald_ore" => {
            ("minecraft:emerald_ore", "minecraft:deepslate_emerald_ore")
        }
        // Infested matches the host block itself, not
        // the ore-replaceable tags: a granite blob cell
        // never becomes infested stone in vanilla.
        "infested_stone" => {
            return Some(vec![
                target(r::BLOCK_STONE, "minecraft:infested_stone"),
                target(r::BLOCK_DEEPSLATE, "minecraft:infested_deepslate"),
            ]);
        }
        // Nether ores: single-host rules, no deepslate
        // variant. Gold also converts blackstone.
        "nether_gold_ore" => {
            return Some(vec![
                target(r::BLOCK_NETHERRACK, "minecraft:nether_gold_ore"),
                target(r::BLOCK_BLACKSTONE, "minecraft:gilded_blackstone"),
            ]);
        }
        // Bedrock key/output spelling is `quartz_ore`
        // (dimensions.rs stamps `minecraft:quartz_ore`;
        // registry.rs maps it to Java's
        // `nether_quartz_ore`). Both keys accepted so a
        // Java-shaped caller cannot silently miss, but
        // the stamped output is always the Bedrock
        // name — previously this returned the Java
        // spelling, which no Bedrock chunk contains.
        "quartz_ore" | "nether_quartz_ore" => {
            return Some(vec![target(
                r::BLOCK_NETHERRACK,
                "minecraft:quartz_ore",
            )]);
        }
        "ancient_debris" => {
            return Some(vec![target(
                r::BLOCK_NETHERRACK,
                "minecraft:ancient_debris",
            )]);
        }
        _ => return None,
    };
    Some(vec![
        target(r::STONE_ORE_REPLACEABLES, plain),
        target(r::DEEPSLATE_ORE_REPLACEABLES, deep),
    ])
}

/// Vanilla ordered targets for a stone blob
/// (granite/diorite/andesite/tuff/dirt/gravel, the
/// worldgen BLOBS table). Granite-family blobs have
/// upper (stone-tag) and lower (deepslate-tag)
/// configured features stamping the same block; both
/// are listed, disjoint, so one list serves either
/// batch. Dirt/gravel follow `base_stone_overworld`.
pub fn blob_targets(name: &str) -> Option<Vec<ReplacementTarget>> {
    use rule_json as r;
    let name = match name.strip_prefix("minecraft:").unwrap_or(name) {
        "granite" => "minecraft:granite",
        "diorite" => "minecraft:diorite",
        "andesite" => "minecraft:andesite",
        "tuff" => {
            return Some(vec![target(r::DEEPSLATE_ORE_REPLACEABLES, "minecraft:tuff")]);
        }
        "dirt" => {
            return Some(vec![target(r::BASE_STONE_OVERWORLD, "minecraft:dirt")]);
        }
        "gravel" => {
            return Some(vec![target(r::BASE_STONE_OVERWORLD, "minecraft:gravel")]);
        }
        _ => return None,
    };
    Some(vec![
        target(r::STONE_ORE_REPLACEABLES, name),
        target(r::DEEPSLATE_ORE_REPLACEABLES, name),
    ])
}

/// Blob targets restricted by worldgen's existing
/// target code (0 = stone side only, 1 = deepslate
/// side only, 2 = either), for phase-B wiring that
/// keeps the BLOBS table's batch split. Dirt is code
/// 0 in that table, so it gets the stone tag here
/// even though `blob_targets` gives it the full
/// base-stone tag — the difference is tuff/deepslate
/// cells, and the integrator picks per batch.
/// Invalid combinations return `None` instead of
/// silently fabricating a non-vanilla list: codes
/// above 2, and tuff on the stone side (code 0) —
/// vanilla tuff only ever targets the deepslate
/// tag, so tuff code 2 is that single deep target,
/// not stone+deep. (Pass 3: previously `(_, _)`
/// fell through to stone+deep for any code > 2 and
/// for tuff code 0.)
pub fn blob_targets_for(
    name: &str,
    target_code: u8,
) -> Option<Vec<ReplacementTarget>> {
    use rule_json as r;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let output: &'static str = match short {
        "granite" => "minecraft:granite",
        "diorite" => "minecraft:diorite",
        "andesite" => "minecraft:andesite",
        "tuff" => "minecraft:tuff",
        "dirt" => "minecraft:dirt",
        "gravel" => "minecraft:gravel",
        _ => return None,
    };
    let stone = target(r::STONE_ORE_REPLACEABLES, output);
    let deep = target(r::DEEPSLATE_ORE_REPLACEABLES, output);
    let base = target(r::BASE_STONE_OVERWORLD, output);
    Some(match (short, target_code) {
        ("tuff", 0) => return None,
        ("tuff", 1 | 2) => vec![deep],
        ("dirt" | "gravel", 2) => vec![base],
        (_, 0) => vec![stone],
        (_, 1) => vec![deep],
        (_, 2) => vec![stone, deep],
        _ => return None,
    })
}

/// `targets` array JSON for a Horizon configured
/// feature, in the exact shape `decode_targets`
/// reads: `[{"target":{...},"state":{"id":"..."}}]`.
pub fn targets_json(targets: &[ReplacementTarget]) -> String {
    let items: Vec<String> = targets
        .iter()
        .map(|t| {
            format!(
                "{{\"target\":{},\"state\":{{\"id\":\"{}\"}}}}",
                t.rule_json, t.output
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn checked_size_discard(
    size: i32,
    discard: f32,
) -> Result<(), RuleTestError> {
    if !(0..=64).contains(&size) {
        return Err(RuleTestError::InvalidSize(size));
    }
    if !(0.0..=1.0).contains(&discard) || discard.is_sign_negative() {
        return Err(RuleTestError::InvalidDiscard(discard));
    }
    Ok(())
}

/// Full `minecraft:ore` configured-feature JSON with
/// the real vanilla targets for `ore`. Decode with
/// `OreFeature::from_json(&json, bindings)` where
/// bindings come from `TargetPalette::with_bindings`
/// (the four-state features.rs registry cannot decode
/// these targets — it has no granite/deepslate/ore
/// states; that is the phase-C registry swap).
pub fn ore_feature_json(
    ore: &str,
    size: i32,
    discard: f32,
) -> Result<String, RuleTestError> {
    checked_size_discard(size, discard)?;
    let targets = ore_targets(ore)
        .ok_or_else(|| RuleTestError::UnknownOre(ore.to_string()))?;
    Ok(format!(
        "{{\"type\":\"minecraft:ore\",\"targets\":{},\
         \"size\":{size},\"discard_chance_on_air_exposure\":{discard}}}",
        targets_json(&targets)
    ))
}

/// Full `minecraft:scattered_ore` JSON (emerald) with
/// real targets; same decode contract as
/// `ore_feature_json`, via `ScatteredOreFeature`.
pub fn scattered_ore_feature_json(
    ore: &str,
    size: i32,
    discard: f32,
) -> Result<String, RuleTestError> {
    checked_size_discard(size, discard)?;
    let targets = ore_targets(ore)
        .ok_or_else(|| RuleTestError::UnknownOre(ore.to_string()))?;
    Ok(format!(
        "{{\"type\":\"minecraft:scattered_ore\",\"targets\":{},\
         \"size\":{size},\"discard_chance_on_air_exposure\":{discard}}}",
        targets_json(&targets)
    ))
}

/// Full `minecraft:replace_single_block` JSON over
/// arbitrary ordered targets, for
/// `ReplaceBlockFeature::from_json` against palette
/// bindings (ancient-debris-small shape).
pub fn replace_single_block_json(
    targets: &[ReplacementTarget],
) -> String {
    format!(
        "{{\"type\":\"minecraft:replace_single_block\",\
         \"targets\":{}}}",
        targets_json(targets)
    )
}

/// Phase-A geometry JSON: `block_match stone` into
/// stone, discard 0. Now the production builder for
/// `features::horizon_ore_feature` (replacing its old
/// `always_true` format string); decodes against the
/// existing four-state registry and produces
/// identical cells/RNG in the all-stone virtual world
/// — and only there (see header step 2). `None`
/// outside the vendored size bound 0..=64.
pub fn geometry_ore_feature_json(size: i32) -> Option<String> {
    (0..=64).contains(&size).then(|| {
        format!(
            "{{\"type\":\"minecraft:ore\",\"targets\":\
             [{{\"target\":{},\"state\":{{\"id\":\"minecraft:stone\"}}}}],\
             \"size\":{size},\"discard_chance_on_air_exposure\":0.0}}",
            rule_json::BLOCK_STONE
        )
    })
}

/// Phase-A scattered twin for
/// `features::horizon_scattered_ore_feature`.
pub fn geometry_scattered_ore_feature_json(size: i32) -> Option<String> {
    (0..=64).contains(&size).then(|| {
        format!(
            "{{\"type\":\"minecraft:scattered_ore\",\"targets\":\
             [{{\"target\":{},\"state\":{{\"id\":\"minecraft:stone\"}}}}],\
             \"size\":{size},\"discard_chance_on_air_exposure\":0.0}}",
            rule_json::BLOCK_STONE
        )
    })
}

/// A decoded ordered target list, evaluated
/// caller-side with Horizon's first-match order.
/// This is the phase-B replacement for worldgen's
/// hand-rolled base-stone filter + variant pick; the
/// caller still owns geometry, carved/placed guards
/// and the air-exposure discard roll (in that order).
#[derive(Clone, Debug)]
pub struct TargetSet {
    rules: Vec<(BedrockRuleTest, &'static str)>,
}

impl TargetSet {
    pub fn decode(
        palette: &TargetPalette,
        targets: &[ReplacementTarget],
    ) -> Result<Self, RuleTestError> {
        let rules = targets
            .iter()
            .map(|t| {
                Ok((
                    BedrockRuleTest::from_json(t.rule_json, palette)?,
                    t.output,
                ))
            })
            .collect::<Result<Vec<_>, RuleTestError>>()?;
        Ok(Self { rules })
    }

    pub fn ore(
        palette: &TargetPalette,
        ore: &str,
    ) -> Result<Self, RuleTestError> {
        let targets = ore_targets(ore)
            .ok_or_else(|| RuleTestError::UnknownOre(ore.to_string()))?;
        Self::decode(palette, &targets)
    }

    pub fn blob(
        palette: &TargetPalette,
        name: &str,
        target_code: u8,
    ) -> Result<Self, RuleTestError> {
        let targets = blob_targets_for(name, target_code)
            .ok_or_else(|| RuleTestError::UnknownOre(name.to_string()))?;
        Self::decode(palette, &targets)
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// First matching target's output block name for
    /// the current Bedrock block at `position`, or
    /// `None` when no target matches (air, dirt,
    /// unknown and every non-host block for ores).
    /// `current: None` means "no host block here"
    /// (above terrain / carved / surface filler in
    /// worldgen's model) and matches nothing without
    /// consuming RNG. Random rules draw in target
    /// order exactly as Horizon's `place` loop does.
    pub fn first_match(
        &self,
        palette: &TargetPalette,
        current: Option<&str>,
        position: [i32; 3],
        rng: &mut impl RandomSource,
    ) -> Option<&'static str> {
        let current = current?;
        let state = palette.id_or_unknown(current);
        self.rules.iter().find_map(|(rule, output)| {
            rule.inner.test(state, position, rng).then_some(*output)
        })
    }

    /// Caller-ready vein-loop form of `first_match`:
    /// tests against the shared per-thread palette, so
    /// a phase-B caller hoists the set once per vein
    /// and stamps each cell with one line, no
    /// `with_palette` closure per cell:
    ///
    /// ```ignore
    /// let set = cached_ore_target_set(ore);
    /// let Some(out) = set.first_match_cached(
    ///     current, [bx, by, bz], rng) else { continue };
    /// ```
    ///
    /// Only valid for a set decoded against that same
    /// shared palette — i.e. from
    /// `cached_ore_target_set` / `cached_blob_target_set`,
    /// or `TargetSet::decode` inside `with_palette`.
    /// A set decoded against a caller-owned
    /// `TargetPalette::new()` must use `first_match`
    /// with that palette instead: state ids are only
    /// meaningful inside the palette that bound them
    /// (today every palette shares the `PALETTE` order,
    /// so the two agree, but that is not the contract).
    /// Semantics are exactly `first_match`'s, including
    /// `None` matching nothing without consuming RNG
    /// and random rules drawing in target order.
    pub fn first_match_cached(
        &self,
        current: Option<&str>,
        position: [i32; 3],
        rng: &mut impl RandomSource,
    ) -> Option<&'static str> {
        // `None` short-circuits before touching the
        // palette cache, so a carved/above-terrain cell
        // neither builds the palette nor draws RNG.
        let current = current?;
        with_palette(|palette| {
            self.first_match(palette, Some(current), position, rng)
        })
    }
}

thread_local! {
    static ORE_SET_CACHE: RefCell<HashMap<String, TargetSet>> =
        RefCell::new(HashMap::new());
    static BLOB_SET_CACHE: RefCell<HashMap<(String, u8), TargetSet>> =
        RefCell::new(HashMap::new());
}

/// Per-thread cached ore `TargetSet` over the shared
/// palette — the phase-B one-liner for
/// `place_ore_vein`. Panics only on a non-ore name,
/// which is a caller bug (worldgen's batch table is
/// fixed); use `TargetSet::ore` where the name is
/// untrusted. The returned set must be tested with
/// the same shared palette: `set.first_match_cached(..)`
/// per cell in the vein loop, or `with_palette` +
/// `set.first_match(..)` where the palette is already
/// in hand.
pub fn cached_ore_target_set(ore: &str) -> TargetSet {
    ORE_SET_CACHE.with(|cache| {
        if let Some(set) = cache.borrow().get(ore) {
            return set.clone();
        }
        let set = with_palette(|palette| {
            TargetSet::ore(palette, ore)
                .unwrap_or_else(|e| panic!("ore target set {ore}: {e}"))
        });
        cache.borrow_mut().insert(ore.to_string(), set.clone());
        set
    })
}

/// Per-thread cached blob `TargetSet`; see
/// `cached_ore_target_set`. Panics on an unknown
/// blob name or an invalid name/code combination
/// (`blob_targets_for` returning `None`, e.g. tuff
/// code 0 or any code above 2) — both are caller
/// bugs against worldgen's fixed BLOBS table.
pub fn cached_blob_target_set(name: &str, target_code: u8) -> TargetSet {
    BLOB_SET_CACHE.with(|cache| {
        let key = (name.to_string(), target_code);
        if let Some(set) = cache.borrow().get(&key) {
            return set.clone();
        }
        let set = with_palette(|palette| {
            TargetSet::blob(palette, name, target_code)
                .unwrap_or_else(|e| panic!("blob target set {name}: {e}"))
        });
        cache.borrow_mut().insert(key, set.clone());
        set
    })
}

/// Phase-B cell test without palette plumbing at the
/// call site: cached ore set + shared palette.
/// Returns the output block name to stamp, subject to
/// the caller's carved/placed guards before and
/// discard roll after (header step 3).
#[cfg(all(test, feature = "g5-tests"))]
pub fn ore_first_match(
    ore: &str,
    current: Option<&str>,
    position: [i32; 3],
    rng: &mut impl RandomSource,
) -> Option<&'static str> {
    cached_ore_target_set(ore)
        .first_match_cached(current, position, rng)
}

/// Blob twin of `ore_first_match`.
#[cfg(all(test, feature = "g5-tests"))]
pub fn blob_first_match(
    name: &str,
    target_code: u8,
    current: Option<&str>,
    position: [i32; 3],
    rng: &mut impl RandomSource,
) -> Option<&'static str> {
    cached_blob_target_set(name, target_code)
        .first_match_cached(current, position, rng)
}

/// Phase-C placement frame: feature origin plus the
/// dimension build height Horizon clips/gates against.
/// `sea_level` only fills Horizon's generation context;
/// ore placement itself does not read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseCPlacement {
    pub origin: [i32; 3],
    pub min_y: i32,
    pub max_y: i32,
    pub sea_level: i32,
}

impl PhaseCPlacement {
    fn validate(&self) -> Result<(), RuleTestError> {
        // Mirror features.rs validate_feature_origin:
        // the direct entry bypasses the dispatcher, so
        // an edge origin must not reach Horizon's
        // wrapping sphere chain. No RNG is drawn
        // before this check in the entries below.
        let lo = i32::MIN + 4096;
        let hi = i32::MAX - 4096;
        if self.origin.iter().any(|c| !(lo..=hi).contains(c)) {
            return Err(RuleTestError::InvalidOrigin(self.origin));
        }
        let height = i64::from(self.max_y) - i64::from(self.min_y) + 1;
        if height < 1 || height > i64::from(i32::MAX) {
            return Err(RuleTestError::InvalidBuildHeight {
                min_y: self.min_y,
                max_y: self.max_y,
            });
        }
        Ok(())
    }
}

/// Phase-C name world (header step 4): Horizon's
/// `OreFeature::place` / `ScatteredOreFeature::place`
/// run over real Bedrock block names instead of the
/// all-stone geometry world. Reads answer
/// `palette.id_or_unknown(name_at(pos))`; a `None`
/// name reads as air (carved / above terrain / no
/// host), an unmodelled name as the unknown sentinel
/// (never a target, never air for exposure). Writes
/// are recorded in Horizon order and read back, so a
/// revisited cell sees its placed ore name and does
/// not re-match. Outside `[min_y, max_y]` reads are
/// air, section reads are `None` (Horizon default via
/// `outside_build_height`), and writes are refused
/// and never recorded. `ocean_floor_at(x, z)` is the
/// real per-column ocean-floor height: Horizon's
/// height gate falls back to it column by column
/// (`any_height_at_least` deliberately left at the
/// default `None`, never always-true). Both closures
/// must be pure and draw no RNG; `name_at` is also
/// queried for exposure neighbours.
pub struct PhaseCNameWorld<'p, F, H>
where
    F: FnMut([i32; 3]) -> Option<&'static str>,
    H: FnMut(i32, i32) -> i32,
{
    palette: &'p TargetPalette,
    name_at: F,
    ocean_floor_at: H,
    placement: PhaseCPlacement,
    written: HashMap<[i32; 3], &'static str>,
    placed: Vec<([i32; 3], &'static str)>,
}

impl<'p, F, H> PhaseCNameWorld<'p, F, H>
where
    F: FnMut([i32; 3]) -> Option<&'static str>,
    H: FnMut(i32, i32) -> i32,
{
    pub fn new(
        palette: &'p TargetPalette,
        placement: PhaseCPlacement,
        name_at: F,
        ocean_floor_at: H,
    ) -> Result<Self, RuleTestError> {
        placement.validate()?;
        Ok(Self {
            palette,
            name_at,
            ocean_floor_at,
            placement,
            written: HashMap::new(),
            placed: Vec::new(),
        })
    }

    /// Writes so far, in Horizon order.
    pub fn placed(&self) -> &[([i32; 3], &'static str)] {
        &self.placed
    }

    pub fn into_placed(self) -> Vec<([i32; 3], &'static str)> {
        self.placed
    }

    fn read(&mut self, position: [i32; 3]) -> BlockStateId {
        if let Some(name) = self.written.get(&position) {
            return self.palette.id_or_unknown(name);
        }
        if position[1] < self.placement.min_y
            || position[1] > self.placement.max_y
        {
            return self.palette.id("minecraft:air").expect("air trio");
        }
        match (self.name_at)(position) {
            Some(name) => self.palette.id_or_unknown(name),
            None => self.palette.id("minecraft:air").expect("air trio"),
        }
    }

    fn write(&mut self, position: [i32; 3], state: BlockStateId) -> bool {
        if position[1] < self.placement.min_y
            || position[1] > self.placement.max_y
        {
            return false;
        }
        // Horizon only writes decoded target states,
        // which are palette ids; anything else is
        // refused rather than recorded nameless.
        let Some(name) = self.palette.name(state) else {
            return false;
        };
        self.written.insert(position, name);
        self.placed.push((position, name));
        true
    }
}

impl<F, H> horizon_world::worldgen::feature::FeatureWorld
    for PhaseCNameWorld<'_, F, H>
where
    F: FnMut([i32; 3]) -> Option<&'static str>,
    H: FnMut(i32, i32) -> i32,
{
    type Error = std::convert::Infallible;
    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, Self::Error> {
        Ok(self.read(position))
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        Ok(self.write(position, state))
    }
}

impl<F, H> horizon_world::worldgen::placement::PlacementContext
    for PhaseCNameWorld<'_, F, H>
where
    F: FnMut([i32; 3]) -> Option<&'static str>,
    H: FnMut(i32, i32) -> i32,
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext {
        let height = (i64::from(self.placement.max_y)
            - i64::from(self.placement.min_y)
            + 1) as i32;
        horizon_world::worldgen::anchor::WorldGenerationContext::new(
            self.placement.min_y,
            height,
            self.placement.sea_level,
        )
    }
    fn min_y(
        &mut self,
    ) -> Result<i32, horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.placement.min_y)
    }
    fn max_y(
        &mut self,
    ) -> Result<i32, horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.placement.max_y)
    }
    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<i32, horizon_world::worldgen::placement::PlacementQueryError>
    {
        // OreFeature only asks OceanFloorWg; the
        // closure is that height by contract.
        Ok((self.ocean_floor_at)(x, z))
    }
    // any_height_at_least: default None on purpose —
    // Horizon then asks height() per column, which is
    // the real gate. Answering Some(true) here would
    // place high veins vanilla skips.
    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(self.read(position))
    }
    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        if self.write(position, state) {
            Ok(())
        } else {
            Err(horizon_world::worldgen::placement::
                PlacementQueryError::Unavailable)
        }
    }
}

#[derive(Clone)]
enum PhaseCFeature {
    Ore(horizon_world::worldgen::ore_feature::OreFeature),
    Scattered(
        horizon_world::worldgen::ore_feature::ScatteredOreFeature,
    ),
}

thread_local! {
    static PHASE_C_FEATURE_CACHE: RefCell<
        HashMap<(bool, String, i32, u32), PhaseCFeature>> =
        RefCell::new(HashMap::new());
}

/// Decoded phase-C feature over the shared palette,
/// cached per thread like features.rs decoded-feature
/// caches. Validation (ore/size/discard) happens in
/// the JSON builders before any decode or RNG draw.
fn phase_c_feature(
    scattered: bool,
    ore: &str,
    size: i32,
    discard: f32,
) -> Result<PhaseCFeature, RuleTestError> {
    let json = if scattered {
        scattered_ore_feature_json(ore, size, discard)?
    } else {
        ore_feature_json(ore, size, discard)?
    };
    let key = (scattered, ore.to_string(), size, discard.to_bits());
    PHASE_C_FEATURE_CACHE.with(|cache| {
        if let Some(feature) = cache.borrow().get(&key) {
            return Ok(feature.clone());
        }
        let feature = with_palette(|palette| {
            palette.with_bindings(|bindings| {
                if scattered {
                    horizon_world::worldgen::ore_feature::
                        ScatteredOreFeature::from_json(&json, bindings)
                        .map(PhaseCFeature::Scattered)
                } else {
                    horizon_world::worldgen::ore_feature::OreFeature::
                        from_json(&json, bindings)
                        .map(PhaseCFeature::Ore)
                }
            })
        })?;
        cache.borrow_mut().insert(key, feature.clone());
        Ok(feature)
    })
}

/// Phase-C entry: full Horizon `OreFeature::place`
/// with the real vanilla targets for `ore` over the
/// caller's name world. Returns writes in Horizon
/// order for the caller to stamp (they can fall
/// outside chunk bounds). Discard/exposure/height
/// gate all run inside Horizon — the caller must NOT
/// also roll `ore_air_exposure_keep` (header step 4).
/// Live: worldgen `place_ore_vein` is the caller.
pub fn place_ore_phase_c<F, H>(
    ore: &str,
    size: i32,
    discard: f32,
    placement: PhaseCPlacement,
    rng: &mut impl RandomSource,
    name_at: F,
    ocean_floor_at: H,
) -> Result<Vec<([i32; 3], &'static str)>, RuleTestError>
where
    F: FnMut([i32; 3]) -> Option<&'static str>,
    H: FnMut(i32, i32) -> i32,
{
    placement.validate()?;
    let PhaseCFeature::Ore(feature) =
        phase_c_feature(false, ore, size, discard)?
    else {
        unreachable!("ore cache key holds ore feature")
    };
    with_palette(|palette| {
        let mut world = PhaseCNameWorld::new(
            palette,
            placement,
            name_at,
            ocean_floor_at,
        )?;
        feature
            .place(&mut world, rng, placement.origin)
            .map_err(|e| RuleTestError::Place(format!("{e:?}")))?;
        Ok(world.into_placed())
    })
}

/// Scattered twin (emerald): Horizon's
/// `ScatteredOreFeature::place`, real targets,
/// read-your-writes so a revisited attempt does not
/// re-place. No height gate exists in scattered
/// placement, so no `ocean_floor_at` is taken.
pub fn place_scattered_ore_phase_c<F>(
    ore: &str,
    size: i32,
    discard: f32,
    placement: PhaseCPlacement,
    rng: &mut impl RandomSource,
    name_at: F,
) -> Result<Vec<([i32; 3], &'static str)>, RuleTestError>
where
    F: FnMut([i32; 3]) -> Option<&'static str>,
{
    placement.validate()?;
    let PhaseCFeature::Scattered(feature) =
        phase_c_feature(true, ore, size, discard)?
    else {
        unreachable!("scattered cache key holds scattered feature")
    };
    with_palette(|palette| {
        let mut world = PhaseCNameWorld::new(
            palette,
            placement,
            name_at,
            // Never queried: scattered place is
            // FeatureWorld-only.
            |_, _| placement.min_y.saturating_sub(1),
        )?;
        feature
            .place(&mut world, rng, placement.origin)
            .map_err(|e| RuleTestError::Place(format!("{e:?}")))?;
        Ok(world.into_placed())
    })
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    fn palette() -> TargetPalette {
        TargetPalette::new()
    }

    #[test]
    fn palette_ids_are_stable_and_complete() {
        let p = palette();
        // Air trio first, as bindings require; every
        // tag member and target output resolves.
        assert_eq!(p.id("minecraft:air"), Some(BlockStateId(0)));
        assert_eq!(p.id("stone"), p.id("minecraft:stone"));
        for (tag, blocks) in TAGS {
            assert!(p.knows_tag(tag), "{tag}");
            for block in *blocks {
                assert!(p.knows_block(block), "{block}");
            }
        }
        for ore in [
            "coal_ore", "copper_ore", "iron_ore", "gold_ore",
            "redstone_ore", "lapis_ore", "diamond_ore",
            "emerald_ore", "infested_stone", "nether_gold_ore",
            "nether_quartz_ore", "ancient_debris",
        ] {
            for t in ore_targets(ore).unwrap() {
                assert!(p.knows_block(t.output), "{}", t.output);
            }
        }
        assert_eq!(p.name(p.id_or_unknown("minecraft:tuff")),
                   Some("minecraft:tuff"));
        assert_eq!(p.id_or_unknown("minecraft:grass_block"),
                   p.id(UNKNOWN_BLOCK).unwrap());
        assert!(ore_targets("grass_block").is_none());
        assert!(blob_targets("obsidian").is_none());
    }

    #[test]
    fn block_tag_and_unknown_semantics() {
        let p = palette();
        let mut rng = LegacyRandom::new(1);
        let stone = BedrockRuleTest::block_match(&p, "stone").unwrap();
        assert!(stone.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        assert!(!stone.test_name(&p, "minecraft:granite", [0, 0, 0], &mut rng));
        // Unknown names are "some other block": block
        // and tag matches miss, not/always match.
        assert!(!stone.test_name(&p, "minecraft:grass_block", [0, 0, 0], &mut rng));
        let not_stone = BedrockRuleTest::not_json(
            &p, rule_json::BLOCK_STONE).unwrap();
        assert!(not_stone.test_name(&p, "minecraft:grass_block", [0, 0, 0], &mut rng));
        assert!(!not_stone.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        let always = BedrockRuleTest::always_true(&p);
        assert!(always.test_name(&p, "minecraft:grass_block", [0, 0, 0], &mut rng));
        // Tag split: granite is stone-side, tuff is
        // deepslate-side, dirt is neither ore host.
        let stone_tag = BedrockRuleTest::tag_match(
            &p, "minecraft:stone_ore_replaceables").unwrap();
        let deep_tag = BedrockRuleTest::tag_match(
            &p, "deepslate_ore_replaceables").unwrap();
        for (name, s, d) in [
            ("minecraft:stone", true, false),
            ("minecraft:granite", true, false),
            ("minecraft:diorite", true, false),
            ("minecraft:andesite", true, false),
            ("minecraft:deepslate", false, true),
            ("minecraft:tuff", false, true),
            ("minecraft:dirt", false, false),
            ("minecraft:air", false, false),
        ] {
            assert_eq!(stone_tag.test_name(&p, name, [0, 0, 0], &mut rng), s, "{name}");
            assert_eq!(deep_tag.test_name(&p, name, [0, 0, 0], &mut rng), d, "{name}");
        }
        // Unbound tag / unknown block are refused, not
        // silently empty.
        assert!(matches!(
            BedrockRuleTest::tag_match(&p, "minecraft:logs"),
            Err(RuleTestError::UnknownTag(_))));
        assert!(matches!(
            BedrockRuleTest::block_match(&p, "minecraft:grass_block"),
            Err(RuleTestError::UnknownBlock(_))));
    }

    #[test]
    fn height_all_any_and_blockstate() {
        let p = palette();
        let mut rng = LegacyRandom::new(2);
        let h = BedrockRuleTest::height_match(&p, -64, 0).unwrap();
        assert!(h.test_name(&p, "minecraft:stone", [9, -64, 9], &mut rng));
        assert!(h.test_name(&p, "minecraft:stone", [9, 0, 9], &mut rng));
        assert!(!h.test_name(&p, "minecraft:stone", [9, 1, 9], &mut rng));
        let inverted = BedrockRuleTest::height_match(&p, 10, -10).unwrap();
        assert!(!inverted.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        let all = BedrockRuleTest::all_of_json(&p, &[
            rule_json::STONE_ORE_REPLACEABLES,
            "{\"predicate_type\":\"minecraft:height_match\",\
             \"min_inclusive\":0,\"max_inclusive\":64}",
        ]).unwrap();
        assert!(all.test_name(&p, "minecraft:granite", [0, 32, 0], &mut rng));
        assert!(!all.test_name(&p, "minecraft:granite", [0, -32, 0], &mut rng));
        assert!(!all.test_name(&p, "minecraft:tuff", [0, 32, 0], &mut rng));
        let any = BedrockRuleTest::any_of_json(&p, &[
            rule_json::BLOCK_STONE,
            rule_json::BLOCK_DEEPSLATE,
        ]).unwrap();
        assert!(any.test_name(&p, "minecraft:deepslate", [0, 0, 0], &mut rng));
        assert!(!any.test_name(&p, "minecraft:granite", [0, 0, 0], &mut rng));
        let state = BedrockRuleTest::blockstate_match(&p, "deepslate").unwrap();
        assert!(state.test_name(&p, "minecraft:deepslate", [0, 0, 0], &mut rng));
        assert!(!state.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        // Datapack JSON decodes through Horizon; junk
        // and unknown predicate types error.
        assert!(BedrockRuleTest::from_json(
            "{\"predicate_type\":\"block_match\",\"block\":\"stone\"}", &p
        ).is_ok());
        assert!(BedrockRuleTest::from_json("not json", &p).is_err());
        assert!(BedrockRuleTest::from_json(
            "{\"predicate_type\":\"minecraft:nope\"}", &p).is_err());
    }

    #[test]
    fn random_rule_draw_order() {
        let p = palette();
        // Matching block consumes a draw even at
        // probability 0 and 1 (vendored semantics);
        // non-matching consumes none.
        for prob in [0.0f32, 1.0] {
            let rule = BedrockRuleTest::random_block_match(
                &p, "stone", prob).unwrap();
            let mut rng = LegacyRandom::new(7);
            assert_eq!(
                rule.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng),
                prob == 1.0);
            let mut fresh = LegacyRandom::new(7);
            let _ = fresh.next_float();
            assert_eq!(rng.next_long(), fresh.next_long());
            let mut rng = LegacyRandom::new(7);
            assert!(!rule.test_name(&p, "minecraft:dirt", [0, 0, 0], &mut rng));
            let mut fresh = LegacyRandom::new(7);
            assert_eq!(rng.next_long(), fresh.next_long());
        }
    }

    #[test]
    fn composite_and_random_state_short_circuit_contract() {
        let p = palette();
        let random_stone = |probability: f32| {
            format!(
                "{{\"predicate_type\":\
                 \"minecraft:random_block_match\",\
                 \"block\":\"minecraft:stone\",\
                 \"probability\":{probability}}}"
            )
        };
        // Empty composites use iterator identity:
        // all_of matches, any_of does not, neither draws.
        let mut rng = LegacyRandom::new(11);
        assert!(BedrockRuleTest::all_of_json(&p, &[])
            .unwrap()
            .test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        assert!(!BedrockRuleTest::any_of_json(&p, &[])
            .unwrap()
            .test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        let mut fresh = LegacyRandom::new(11);
        assert_eq!(rng.next_long(), fresh.next_long());

        let random_one = random_stone(1.0);
        let random_zero = random_stone(0.0);
        // Ordered short-circuit is observable in RNG:
        // a deciding first child prevents the second
        // random child from drawing; a non-deciding
        // first child lets exactly that child draw.
        for (rule, want, draws) in [
            (
                BedrockRuleTest::all_of_json(&p, &[
                    rule_json::BLOCK_DEEPSLATE,
                    &random_one,
                ]).unwrap(),
                false,
                0,
            ),
            (
                BedrockRuleTest::any_of_json(&p, &[
                    &random_one,
                    &random_zero,
                ]).unwrap(),
                true,
                1,
            ),
            (
                BedrockRuleTest::any_of_json(&p, &[
                    rule_json::BLOCK_DEEPSLATE,
                    &random_one,
                ]).unwrap(),
                true,
                1,
            ),
            (
                BedrockRuleTest::not_json(
                    &p, &random_zero).unwrap(),
                true,
                1,
            ),
        ] {
            let mut rng = LegacyRandom::new(12);
            assert_eq!(
                rule.test_name(
                    &p, "minecraft:stone", [0, 0, 0], &mut rng),
                want);
            let mut fresh = LegacyRandom::new(12);
            for _ in 0..draws {
                let _ = fresh.next_float();
            }
            assert_eq!(rng.next_long(), fresh.next_long(),
                       "draws {draws}");
        }

        // random_blockstate_match is the state twin:
        // default-state match draws at both endpoints,
        // another state does not. Finite out-of-range
        // probabilities remain unclamped; non-finite
        // values are not JSON numbers and error.
        for probability in [0.0f32, 1.0] {
            let rule = BedrockRuleTest::random_blockstate_match(
                &p, "deepslate", probability).unwrap();
            let mut rng = LegacyRandom::new(13);
            assert_eq!(
                rule.test_name(
                    &p, "minecraft:deepslate", [0, 0, 0], &mut rng),
                probability == 1.0);
            let mut fresh = LegacyRandom::new(13);
            let _ = fresh.next_float();
            assert_eq!(rng.next_long(), fresh.next_long());
            let mut rng = LegacyRandom::new(13);
            assert!(!rule.test_name(
                &p, "minecraft:stone", [0, 0, 0], &mut rng));
            let mut fresh = LegacyRandom::new(13);
            assert_eq!(rng.next_long(), fresh.next_long());
        }
        for (probability, want) in [(2.0f32, true), (-1.0, false)] {
            let rule = BedrockRuleTest::random_block_match(
                &p, "stone", probability).unwrap();
            let mut rng = LegacyRandom::new(14);
            assert_eq!(
                rule.test_name(
                    &p, "minecraft:stone", [0, 0, 0], &mut rng),
                want);
            let mut fresh = LegacyRandom::new(14);
            let _ = fresh.next_float();
            assert_eq!(rng.next_long(), fresh.next_long());
        }
        for probability in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(BedrockRuleTest::random_block_match(
                &p, "stone", probability).is_err());
            assert!(BedrockRuleTest::random_blockstate_match(
                &p, "stone", probability).is_err());
        }
    }

    #[test]
    fn target_set_order_overlap_and_none_contract() {
        let p = palette();
        // Overlapping custom targets are evaluated in
        // list order. A random first target that fails
        // has still drawn, then the next target may win;
        // a random first target that wins prevents the
        // second target (and its draw) entirely. This
        // is why phase B's caller-side discard is only
        // equivalent for the disjoint vanilla lists.
        const RANDOM_STONE_0: &str =
            "{\"predicate_type\":\"minecraft:random_block_match\",\
             \"block\":\"minecraft:stone\",\"probability\":0}";
        const RANDOM_STONE_1: &str =
            "{\"predicate_type\":\"minecraft:random_block_match\",\
             \"block\":\"minecraft:stone\",\"probability\":1}";
        let random_first = |probability: f32| {
            TargetSet::decode(&p, &[
                ReplacementTarget {
                    rule_json: if probability == 0.0 {
                        RANDOM_STONE_0
                    } else {
                        RANDOM_STONE_1
                    },
                    output: "minecraft:coal_ore",
                },
                ReplacementTarget {
                    rule_json: RANDOM_STONE_1,
                    output: "minecraft:iron_ore",
                },
            ]).unwrap()
        };
        for (probability, want, draws) in [
            (0.0f32, "minecraft:iron_ore", 2),
            (1.0, "minecraft:coal_ore", 1),
        ] {
            let set = random_first(probability);
            let mut rng = LegacyRandom::new(15);
            assert_eq!(
                set.first_match(
                    &p, Some("minecraft:stone"), [0, 0, 0], &mut rng),
                Some(want));
            let mut fresh = LegacyRandom::new(15);
            for _ in 0..draws {
                let _ = fresh.next_float();
            }
            assert_eq!(rng.next_long(), fresh.next_long());
            // `None` is a caller-side no-host answer:
            // it must not evaluate even a random target.
            let mut rng = LegacyRandom::new(15);
            assert_eq!(
                set.first_match(&p, None, [0, 0, 0], &mut rng), None);
            let mut fresh = LegacyRandom::new(15);
            assert_eq!(rng.next_long(), fresh.next_long());
        }
        let empty = TargetSet::decode(&p, &[]).unwrap();
        assert!(empty.is_empty());
        let mut rng = LegacyRandom::new(16);
        assert_eq!(
            empty.first_match(
                &p, Some("minecraft:stone"), [0, 0, 0], &mut rng),
            None);
        let mut fresh = LegacyRandom::new(16);
        assert_eq!(rng.next_long(), fresh.next_long());
        // Cached phase-B entry points accept the same
        // bare/prefixed spellings as the target lists.
        assert_eq!(
            ore_first_match(
                "minecraft:diamond_ore", Some("stone"),
                [0, 0, 0], &mut rng),
            Some("minecraft:diamond_ore"));
        assert_eq!(
            blob_first_match(
                "granite", 0, Some("minecraft:granite"),
                [0, 0, 0], &mut rng),
            Some("minecraft:granite"));
    }

    #[test]
    fn matter_phase_liquid_air_and_solid_blocked() {
        let p = palette();
        let mut rng = LegacyRandom::new(3);
        let liquid = BedrockRuleTest::from_json(
            "{\"predicate_type\":\"horizon:matter_phase\",\
             \"phase_to_test_for\":\"LIQUID\"}", &p).unwrap();
        assert!(liquid.test_name(&p, "minecraft:water", [0, 0, 0], &mut rng));
        assert!(liquid.test_name(&p, "minecraft:lava", [0, 0, 0], &mut rng));
        assert!(!liquid.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        let air = BedrockRuleTest::from_json(
            "{\"predicate_type\":\"horizon:matter_phase\",\
             \"phase_to_test_for\":\"AIR\"}", &p).unwrap();
        assert!(air.test_name(&p, "minecraft:cave_air", [0, 0, 0], &mut rng));
        assert!(!air.test_name(&p, "minecraft:stone", [0, 0, 0], &mut rng));
        // SOLID needs block-properties bindings this
        // palette deliberately does not bind (header):
        // decode errors, never silent never-match —
        // typed constructor and raw JSON, inverted or
        // not (the error precedes inversion).
        assert!(BedrockRuleTest::from_json(
            "{\"predicate_type\":\"horizon:matter_phase\",\
             \"phase_to_test_for\":\"SOLID\"}", &p).is_err());
        for invert in [false, true] {
            assert!(BedrockRuleTest::matter_phase(
                &p, MatterPhaseKind::Solid, invert).is_err());
        }
        // Rail-or-chain phases, typed constructor:
        // rail + iron_chain join the base phase only.
        let air_rail = BedrockRuleTest::matter_phase(
            &p, MatterPhaseKind::AirRailOrChain, false).unwrap();
        for (name, want) in [
            ("minecraft:air", true),
            ("minecraft:void_air", true),
            ("minecraft:rail", true),
            ("minecraft:iron_chain", true),
            ("minecraft:water", false),
            ("minecraft:stone", false),
            ("minecraft:grass_block", false),
        ] {
            assert_eq!(
                air_rail.test_name(&p, name, [0, 0, 0], &mut rng),
                want, "AIR_RAIL_OR_CHAIN {name}");
        }
        let liquid_rail = BedrockRuleTest::matter_phase(
            &p, MatterPhaseKind::LiquidRailOrChain, false).unwrap();
        for (name, want) in [
            ("minecraft:water", true),
            ("minecraft:lava", true),
            ("minecraft:rail", true),
            ("minecraft:iron_chain", true),
            ("minecraft:air", false),
            ("minecraft:stone", false),
            ("minecraft:grass_block", false),
        ] {
            assert_eq!(
                liquid_rail.test_name(&p, name, [0, 0, 0], &mut rng),
                want, "LIQUID_RAIL_OR_CHAIN {name}");
        }
        // Inversion is `matched != invert`: inverted
        // LIQUID matches stone and the unknown sentinel
        // (unmodelled name), so it is not a solid test.
        let not_liquid = BedrockRuleTest::matter_phase(
            &p, MatterPhaseKind::Liquid, true).unwrap();
        assert!(!not_liquid.test_name(
            &p, "minecraft:water", [0, 0, 0], &mut rng));
        assert!(not_liquid.test_name(
            &p, "minecraft:stone", [0, 0, 0], &mut rng));
        assert!(not_liquid.test_name(
            &p, "minecraft:grass_block", [0, 0, 0], &mut rng));
        // Raw JSON keeps vendored strictness: unknown
        // or lowercase phase, missing phase and a
        // non-boolean invert all error; omitted invert
        // defaults to false (liquid above).
        for json in [
            "{\"predicate_type\":\"horizon:matter_phase\",\
             \"phase_to_test_for\":\"GAS\"}",
            "{\"predicate_type\":\"horizon:matter_phase\",\
             \"phase_to_test_for\":\"liquid\"}",
            "{\"predicate_type\":\"horizon:matter_phase\"}",
            "{\"predicate_type\":\"horizon:matter_phase\",\
             \"phase_to_test_for\":\"LIQUID\",\
             \"invert_condition\":\"yes\"}",
        ] {
            assert!(BedrockRuleTest::from_json(json, &p).is_err(),
                    "{json}");
        }
        // Matter phase is pure: no RNG consumed above.
        let mut fresh = LegacyRandom::new(3);
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    #[test]
    fn ore_and_blob_first_match_variants() {
        let p = palette();
        let mut rng = LegacyRandom::new(4);
        let coal = TargetSet::ore(&p, "coal_ore").unwrap();
        assert_eq!(coal.len(), 2);
        for (current, want) in [
            (Some("minecraft:stone"), Some("minecraft:coal_ore")),
            (Some("minecraft:granite"), Some("minecraft:coal_ore")),
            (Some("minecraft:deepslate"),
             Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:tuff"),
             Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:dirt"), None),
            (Some("minecraft:air"), None),
            (Some("minecraft:grass_block"), None),
            (None, None),
        ] {
            assert_eq!(
                coal.first_match(&p, current, [1, 2, 3], &mut rng),
                want, "{current:?}");
        }
        // Infested hosts are stone/deepslate only.
        let infested = TargetSet::ore(&p, "infested_stone").unwrap();
        assert_eq!(infested.first_match(
            &p, Some("minecraft:granite"), [0, 0, 0], &mut rng), None);
        assert_eq!(infested.first_match(
            &p, Some("minecraft:deepslate"), [0, 0, 0], &mut rng),
            Some("minecraft:infested_deepslate"));
        // Nether gold converts blackstone too.
        let gold = TargetSet::ore(&p, "nether_gold_ore").unwrap();
        assert_eq!(gold.first_match(
            &p, Some("minecraft:blackstone"), [0, 0, 0], &mut rng),
            Some("minecraft:gilded_blackstone"));
        assert_eq!(gold.first_match(
            &p, Some("minecraft:stone"), [0, 0, 0], &mut rng), None);
        // Blob target codes keep worldgen's batch split.
        assert_eq!(blob_first_match(
            "minecraft:granite", 0, Some("minecraft:stone"),
            [0, 0, 0], &mut rng), Some("minecraft:granite"));
        assert_eq!(blob_first_match(
            "minecraft:granite", 0, Some("minecraft:tuff"),
            [0, 0, 0], &mut rng), None);
        assert_eq!(blob_first_match(
            "minecraft:tuff", 1, Some("minecraft:deepslate"),
            [0, 0, 0], &mut rng), Some("minecraft:tuff"));
        assert_eq!(blob_first_match(
            "minecraft:gravel", 2, Some("minecraft:tuff"),
            [0, 0, 0], &mut rng), Some("minecraft:gravel"));
        assert_eq!(ore_first_match(
            "diamond_ore", Some("minecraft:tuff"), [0, -50, 0], &mut rng),
            Some("minecraft:deepslate_diamond_ore"));
        // Pure rules consume no RNG.
        let mut fresh = LegacyRandom::new(4);
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    #[test]
    fn first_match_cached_is_caller_ready_and_equivalent() {
        // The vein-loop shape a phase-B caller stamps
        // with: hoist the cached set once, one
        // `first_match_cached` line per cell, no
        // `with_palette` closure. It must agree cell
        // for cell (output and RNG stream) with the
        // explicit `with_palette` + `first_match` path
        // worldgen uses today, for ore and blob sets.
        let currents = [
            Some("minecraft:stone"),
            Some("minecraft:granite"),
            Some("minecraft:tuff"),
            Some("minecraft:deepslate"),
            Some("minecraft:dirt"),
            Some("minecraft:grass_block"),
            None,
        ];
        for set in [
            cached_ore_target_set("diamond_ore"),
            cached_blob_target_set("gravel", 2),
        ] {
            let mut cached_rng = LegacyRandom::new(7);
            let mut explicit_rng = LegacyRandom::new(7);
            for (i, current) in currents.iter().enumerate() {
                let pos = [i as i32, -50, 0];
                let got = set.first_match_cached(
                    *current, pos, &mut cached_rng);
                let want = with_palette(|palette| {
                    set.first_match(
                        palette, *current, pos, &mut explicit_rng)
                });
                assert_eq!(got, want, "{current:?}");
            }
            assert_eq!(cached_rng.next_long(),
                       explicit_rng.next_long());
        }
        // Concrete stamps, not just equivalence: plain
        // vs deepslate variant follows the host, a
        // non-host and `None` stamp nothing.
        let diamond = cached_ore_target_set("diamond_ore");
        let mut rng = LegacyRandom::new(7);
        assert_eq!(diamond.first_match_cached(
            Some("minecraft:stone"), [0, 0, 0], &mut rng),
            Some("minecraft:diamond_ore"));
        assert_eq!(diamond.first_match_cached(
            Some("minecraft:tuff"), [0, -50, 0], &mut rng),
            Some("minecraft:deepslate_diamond_ore"));
        assert_eq!(diamond.first_match_cached(
            Some("minecraft:dirt"), [0, 0, 0], &mut rng), None);
        assert_eq!(diamond.first_match_cached(
            None, [0, 0, 0], &mut rng), None);
        // Pure vanilla rules (and the `None` cell)
        // consumed no RNG.
        let mut fresh = LegacyRandom::new(7);
        assert_eq!(rng.next_long(), fresh.next_long());
        // A random target decoded against the shared
        // palette draws exactly as through
        // `first_match`: probability 0 still consumes
        // its draw, then the next target wins; `None`
        // evaluates nothing and draws nothing.
        const RANDOM_STONE_0: &str =
            "{\"predicate_type\":\"minecraft:random_block_match\",\
             \"block\":\"minecraft:stone\",\"probability\":0}";
        let set = with_palette(|palette| {
            TargetSet::decode(palette, &[
                ReplacementTarget {
                    rule_json: RANDOM_STONE_0,
                    output: "minecraft:coal_ore",
                },
                ReplacementTarget {
                    rule_json: rule_json::BLOCK_STONE,
                    output: "minecraft:iron_ore",
                },
            ]).unwrap()
        });
        let mut rng = LegacyRandom::new(15);
        assert_eq!(set.first_match_cached(
            Some("minecraft:stone"), [0, 0, 0], &mut rng),
            Some("minecraft:iron_ore"));
        let mut fresh = LegacyRandom::new(15);
        let _ = fresh.next_float();
        assert_eq!(rng.next_long(), fresh.next_long());
        let mut rng = LegacyRandom::new(15);
        assert_eq!(set.first_match_cached(
            None, [0, 0, 0], &mut rng), None);
        let mut fresh = LegacyRandom::new(15);
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    #[test]
    fn feature_json_decodes_in_horizon() {
        let p = palette();
        // Real-target ore / scattered / replace-single
        // JSON decodes through Horizon's own feature
        // decoders against palette bindings.
        let json = ore_feature_json("coal_ore", 17, 0.5).unwrap();
        assert!(!json.contains("always_true"), "{json}");
        p.with_bindings(|b| {
            horizon_world::worldgen::ore_feature::OreFeature::
                from_json(&json, b).unwrap();
        });
        let json = scattered_ore_feature_json("emerald_ore", 3, 0.0).unwrap();
        p.with_bindings(|b| {
            horizon_world::worldgen::ore_feature::ScatteredOreFeature::
                from_json(&json, b).unwrap();
        });
        let json = replace_single_block_json(
            &ore_targets("ancient_debris").unwrap());
        p.with_bindings(|b| {
            horizon_world::worldgen::block_feature::ReplaceBlockFeature::
                from_json(&json, b).unwrap();
        });
        // Bounds mirror vendored decode.
        assert!(matches!(ore_feature_json("coal_ore", 65, 0.0),
                         Err(RuleTestError::InvalidSize(65))));
        assert!(matches!(ore_feature_json("coal_ore", 17, 1.5),
                         Err(RuleTestError::InvalidDiscard(_))));
        assert!(matches!(ore_feature_json("grass_block", 17, 0.0),
                         Err(RuleTestError::UnknownOre(_))));
        // Phase-A geometry JSON: no placeholder, stone
        // target, same bounds, decodes in Horizon.
        for size in [0, 4, 17, 64] {
            let json = geometry_ore_feature_json(size).unwrap();
            assert!(!json.contains("always_true"), "{json}");
            assert!(json.contains("block_match"), "{json}");
            p.with_bindings(|b| {
                horizon_world::worldgen::ore_feature::OreFeature::
                    from_json(&json, b).unwrap();
            });
            let json = geometry_scattered_ore_feature_json(size).unwrap();
            p.with_bindings(|b| {
                horizon_world::worldgen::ore_feature::ScatteredOreFeature::
                    from_json(&json, b).unwrap();
            });
        }
        assert!(geometry_ore_feature_json(-1).is_none());
        assert!(geometry_ore_feature_json(65).is_none());
        assert!(geometry_scattered_ore_feature_json(65).is_none());
        // Discard bounds: NaN and negative zero are
        // refused, not formatted into feature JSON.
        assert!(matches!(ore_feature_json("coal_ore", 17, f32::NAN),
                         Err(RuleTestError::InvalidDiscard(_))));
        assert!(matches!(ore_feature_json("coal_ore", 17, -0.0),
                         Err(RuleTestError::InvalidDiscard(_))));
    }

    /// Uniform-state recording world for the phase-A
    /// contract: every cell reads `state`, writes are
    /// recorded in order, height gate always passes —
    /// the shape of features.rs `HorizonCellWorld`.
    struct UniformWorld {
        state: BlockStateId,
        placed: Vec<[i32; 3]>,
    }
    impl horizon_world::worldgen::feature::FeatureWorld
        for UniformWorld
    {
        type Error = std::convert::Infallible;
        fn block(&mut self, _position: [i32; 3])
            -> Result<BlockStateId, Self::Error>
        {
            Ok(self.state)
        }
        fn set_block(&mut self, position: [i32; 3],
                     _state: BlockStateId, _flags: i32)
            -> Result<bool, Self::Error>
        {
            self.placed.push(position);
            Ok(true)
        }
    }
    impl horizon_world::worldgen::placement::PlacementContext
        for UniformWorld
    {
        fn generation(&self)
            -> horizon_world::worldgen::anchor::
                WorldGenerationContext
        {
            horizon_world::worldgen::anchor::
                WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32,
            horizon_world::worldgen::placement::
                PlacementQueryError>
        {
            Ok(-64)
        }
        fn max_y(&mut self) -> Result<i32,
            horizon_world::worldgen::placement::
                PlacementQueryError>
        {
            Ok(319)
        }
        fn height(&mut self,
                  _kind: horizon_world::heightmap::HeightmapType,
                  _x: i32, _z: i32)
            -> Result<i32,
                horizon_world::worldgen::placement::
                    PlacementQueryError>
        {
            Ok(319)
        }
        fn any_height_at_least(&mut self,
            _kind: horizon_world::heightmap::HeightmapType,
            _corner: [i32; 2], _size: i32, _y: i32)
            -> Result<Option<bool>,
                horizon_world::worldgen::placement::
                    PlacementQueryError>
        {
            Ok(Some(true))
        }
        fn block_state(&mut self, _position: [i32; 3])
            -> Result<BlockStateId,
                horizon_world::worldgen::placement::
                    PlacementQueryError>
        {
            Ok(self.state)
        }
        fn set_section_block(&mut self, position: [i32; 3],
                             _state: BlockStateId)
            -> Result<(),
                horizon_world::worldgen::placement::
                    PlacementQueryError>
        {
            self.placed.push(position);
            Ok(())
        }
    }

    #[test]
    fn phase_a_geometry_matches_always_true_only_in_all_stone_world() {
        let p = palette();
        // Exact phase-A wire shape production decodes.
        assert_eq!(
            geometry_ore_feature_json(17).unwrap(),
            "{\"type\":\"minecraft:ore\",\"targets\":[{\"target\":\
             {\"predicate_type\":\"minecraft:block_match\",\
             \"block\":\"minecraft:stone\"},\"state\":\
             {\"id\":\"minecraft:stone\"}}],\"size\":17,\
             \"discard_chance_on_air_exposure\":0.0}");
        // Rule level: always_true matches everything
        // (air/unknown included), block_match stone
        // only stone; neither draws RNG. Equivalence
        // is therefore conditional, never general.
        let always = BedrockRuleTest::always_true(&p);
        let stone_rule =
            BedrockRuleTest::block_match(&p, "stone").unwrap();
        let mut rng = LegacyRandom::new(9);
        for (name, want_stone) in [
            ("minecraft:stone", true),
            ("minecraft:granite", false),
            ("minecraft:air", false),
            ("minecraft:grass_block", false),
        ] {
            assert!(always.test_name(&p, name, [0, 0, 0], &mut rng),
                    "always_true {name}");
            assert_eq!(
                stone_rule.test_name(&p, name, [0, 0, 0], &mut rng),
                want_stone, "block_match {name}");
        }
        let mut fresh = LegacyRandom::new(9);
        assert_eq!(rng.next_long(), fresh.next_long());
        // Feature level, all-stone world: old
        // always_true placeholder JSON vs phase-A
        // geometry JSON place identical cells in
        // identical order and leave identical RNG
        // streams, ore and scattered alike.
        let stone = p.id("minecraft:stone").unwrap();
        for size in [1, 4, 17, 64] {
            for seed in [1i64, 42, 12345] {
                let old = format!(
                    "{{\"type\":\"minecraft:ore\",\"targets\":\
                     [{{\"target\":{{\"predicate_type\":\
                     \"minecraft:always_true\"}},\"state\":\
                     {{\"id\":\"minecraft:stone\"}}}}],\
                     \"size\":{size},\
                     \"discard_chance_on_air_exposure\":0.0}}");
                let run = |json: &str| {
                    let feature = p.with_bindings(|b| {
                        horizon_world::worldgen::ore_feature::
                            OreFeature::from_json(json, b).unwrap()
                    });
                    let mut world =
                        UniformWorld { state: stone, placed: Vec::new() };
                    let mut rng = LegacyRandom::new(seed);
                    feature.place(&mut world, &mut rng, [8, 32, 8])
                        .unwrap();
                    (world.placed, rng.next_long())
                };
                assert_eq!(run(&old),
                           run(&geometry_ore_feature_json(size).unwrap()),
                           "ore size {size} seed {seed}");
            }
        }
        for size in [1, 3, 17] {
            for seed in [1i64, 42, 12345] {
                let old = format!(
                    "{{\"type\":\"minecraft:scattered_ore\",\
                     \"targets\":[{{\"target\":\
                     {{\"predicate_type\":\
                     \"minecraft:always_true\"}},\"state\":\
                     {{\"id\":\"minecraft:stone\"}}}}],\
                     \"size\":{size},\
                     \"discard_chance_on_air_exposure\":0.0}}");
                let run = |json: &str| {
                    let feature = p.with_bindings(|b| {
                        horizon_world::worldgen::ore_feature::
                            ScatteredOreFeature::from_json(json, b)
                            .unwrap()
                    });
                    let mut world =
                        UniformWorld { state: stone, placed: Vec::new() };
                    let mut rng = LegacyRandom::new(seed);
                    feature.place(&mut world, &mut rng, [8, 32, 8])
                        .unwrap();
                    (world.placed, rng.next_long())
                };
                assert_eq!(
                    run(&old),
                    run(&geometry_scattered_ore_feature_json(size)
                        .unwrap()),
                    "scattered size {size} seed {seed}");
            }
        }
        // Divergence pin: on a granite world the old
        // placeholder places and phase-A geometry
        // places nothing. If the virtual world ever
        // reads real names, geometry JSON must be
        // replaced by the real target lists (phase C),
        // not kept as a stone filter.
        let granite = p.id("minecraft:granite").unwrap();
        let old = "{\"type\":\"minecraft:ore\",\"targets\":\
                   [{\"target\":{\"predicate_type\":\
                   \"minecraft:always_true\"},\"state\":\
                   {\"id\":\"minecraft:stone\"}}],\"size\":17,\
                   \"discard_chance_on_air_exposure\":0.0}";
        let run_granite = |json: &str| {
            let feature = p.with_bindings(|b| {
                horizon_world::worldgen::ore_feature::OreFeature::
                    from_json(json, b).unwrap()
            });
            let mut world =
                UniformWorld { state: granite, placed: Vec::new() };
            let mut rng = LegacyRandom::new(42);
            feature.place(&mut world, &mut rng, [8, 32, 8]).unwrap();
            world.placed
        };
        assert!(!run_granite(old).is_empty());
        assert!(run_granite(
            &geometry_ore_feature_json(17).unwrap()).is_empty());
    }

    #[test]
    fn blob_target_code_combinations_are_checked() {
        // The exact BLOBS-table combinations worldgen
        // passes today (granite/diorite/andesite/dirt
        // code 0, tuff code 1, gravel code 2) plus the
        // granite-family lower batch (code 1) resolve.
        for (name, code) in [
            ("minecraft:granite", 0), ("minecraft:granite", 1),
            ("minecraft:diorite", 0), ("minecraft:andesite", 0),
            ("minecraft:tuff", 1), ("minecraft:dirt", 0),
            ("minecraft:gravel", 2),
        ] {
            assert!(blob_targets_for(name, code).is_some(),
                    "{name} code {code}");
        }
        // Tuff never targets the stone tag: code 0 is
        // refused and code 2 is the single deep target,
        // identical to `blob_targets("tuff")`.
        assert!(blob_targets_for("tuff", 0).is_none());
        assert_eq!(blob_targets_for("tuff", 2), blob_targets("tuff"));
        assert_eq!(blob_targets_for("tuff", 1), blob_targets("tuff"));
        // Codes above 2 are refused for every blob,
        // not silently read as "either".
        for name in ["granite", "diorite", "andesite", "tuff",
                     "dirt", "gravel"] {
            assert!(blob_targets_for(name, 3).is_none(), "{name}");
            assert!(blob_targets_for(name, u8::MAX).is_none(), "{name}");
        }
        assert!(blob_targets_for("obsidian", 0).is_none());
        // Dirt/gravel code 2 is the full base-stone
        // tag (one target), matching `blob_targets`.
        assert_eq!(blob_targets_for("dirt", 2), blob_targets("dirt"));
        assert_eq!(blob_targets_for("gravel", 2),
                   blob_targets("gravel"));
    }

    /// Phase-B old-vs-new table (pass 6): today's
    /// `place_ore_vein` eligibility/variant logic
    /// simulated exactly (any blob cell eligible,
    /// variant `blob == tuff || deepslate_at`) against
    /// the header step-3 resolution + `first_match`.
    /// Phase B is a vanilla-behaviour change on the
    /// diverging rows, not a neutral refactor.
    #[test]
    fn phase_b_ore_resolution_diverges_exactly_where_old_filter_was_wrong() {
        let p = palette();
        fn old(
            ore: &str,
            blob: Option<&str>,
            base: bool,
            deep_at: bool,
        ) -> Option<&'static str> {
            if blob.is_none() && !base {
                return None;
            }
            let deep = blob == Some("minecraft:tuff") || deep_at;
            Some(match (ore, deep) {
                ("coal_ore", false) => "minecraft:coal_ore",
                ("coal_ore", true) => "minecraft:deepslate_coal_ore",
                ("infested_stone", false) => "minecraft:infested_stone",
                ("infested_stone", true) => "minecraft:infested_deepslate",
                _ => unreachable!(),
            })
        }
        // (blob, base, deep_at, new, old) for coal.
        let rows: [(Option<&str>, bool, bool, Option<&str>, Option<&str>); 14] = [
            (None, true, false, Some("minecraft:coal_ore"), Some("minecraft:coal_ore")),
            (None, true, true, Some("minecraft:deepslate_coal_ore"), Some("minecraft:deepslate_coal_ore")),
            (None, false, false, None, None),
            (None, false, true, None, None),
            (Some("minecraft:granite"), true, false, Some("minecraft:coal_ore"), Some("minecraft:coal_ore")),
            // Unreachable via today's BLOBS code-0 guard
            // (granite blob implies !deepslate_at); the
            // vanilla answer is still the plain variant.
            (Some("minecraft:granite"), true, true, Some("minecraft:coal_ore"), Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:diorite"), true, true, Some("minecraft:coal_ore"), Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:andesite"), true, true, Some("minecraft:coal_ore"), Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:tuff"), true, false, Some("minecraft:deepslate_coal_ore"), Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:tuff"), true, true, Some("minecraft:deepslate_coal_ore"), Some("minecraft:deepslate_coal_ore")),
            // Reachable today: dirt/gravel blobs are
            // placed before ore batches.
            (Some("minecraft:dirt"), true, false, None, Some("minecraft:coal_ore")),
            (Some("minecraft:dirt"), true, true, None, Some("minecraft:deepslate_coal_ore")),
            (Some("minecraft:gravel"), true, false, None, Some("minecraft:coal_ore")),
            (Some("minecraft:gravel"), true, true, None, Some("minecraft:deepslate_coal_ore")),
        ];
        let coal = TargetSet::ore(&p, "coal_ore").unwrap();
        let mut rng = LegacyRandom::new(21);
        let mut divergences = 0;
        for (blob, base, deep_at, want_new, want_old) in rows {
            let current = blob.or(if base {
                Some(if deep_at {
                    "minecraft:deepslate"
                } else {
                    "minecraft:stone"
                })
            } else {
                None
            });
            let new = coal.first_match(&p, current, [0, 0, 0], &mut rng);
            assert_eq!(new, want_new, "new {blob:?} base={base} deep={deep_at}");
            assert_eq!(
                old("coal_ore", blob, base, deep_at),
                want_old,
                "old {blob:?} base={base} deep={deep_at}"
            );
            divergences += usize::from(new != want_old);
        }
        assert_eq!(divergences, 7);
        // Infested: host block only under phase B.
        let infested = TargetSet::ore(&p, "infested_stone").unwrap();
        for (blob, deep_at, want_new, want_old) in [
            (None, false, Some("minecraft:infested_stone"), Some("minecraft:infested_stone")),
            (None, true, Some("minecraft:infested_deepslate"), Some("minecraft:infested_deepslate")),
            (Some("minecraft:granite"), false, None, Some("minecraft:infested_stone")),
            (Some("minecraft:tuff"), true, None, Some("minecraft:infested_deepslate")),
            (Some("minecraft:dirt"), false, None, Some("minecraft:infested_stone")),
        ] {
            let current = blob.or(Some(if deep_at {
                "minecraft:deepslate"
            } else {
                "minecraft:stone"
            }));
            assert_eq!(
                infested.first_match(&p, current, [0, 0, 0], &mut rng),
                want_new,
                "infested new {blob:?} deep={deep_at}"
            );
            assert_eq!(
                old("infested_stone", blob, true, deep_at),
                want_old,
                "infested old {blob:?} deep={deep_at}"
            );
        }
        // Pure target lists: resolution draws no RNG.
        let mut fresh = LegacyRandom::new(21);
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    /// Phase-B blob side IS output-preserving, but
    /// only for the (name, code) pairs today's BLOBS
    /// table passes, under the synthesised-current
    /// resolution (header step 3). Other pairs diverge
    /// and must not be passed.
    #[test]
    fn phase_b_blob_resolution_preserving_only_for_blobs_table_pairs() {
        let mut rng = LegacyRandom::new(22);
        for (name, code) in [
            ("minecraft:granite", 0u8),
            ("minecraft:diorite", 0),
            ("minecraft:andesite", 0),
            ("minecraft:tuff", 1),
            ("minecraft:dirt", 0),
            ("minecraft:gravel", 2),
        ] {
            for deep_at in [false, true] {
                for base in [false, true] {
                    // Today's place_blob guards.
                    let old_place = base
                        && !(code == 0 && deep_at)
                        && !(code == 1 && !deep_at);
                    let current = base.then_some(if deep_at {
                        "minecraft:deepslate"
                    } else {
                        "minecraft:stone"
                    });
                    assert_eq!(
                        blob_first_match(name, code, current, [0, 0, 0], &mut rng),
                        old_place.then_some(name),
                        "{name} code {code} deep={deep_at} base={base}"
                    );
                }
            }
        }
        // Non-table pairs: tuff code 2 above the
        // gradient misses its deep-only target (the
        // one non-equivalent pair). Gravel codes 0/1
        // are side-restricted like dirt — code 0 is
        // stone-tag only and code 1 deepslate-tag
        // only; only code 2 is the base-stone tag.
        // They must not gain the other side.
        assert_eq!(
            blob_first_match("minecraft:tuff", 2, Some("minecraft:stone"), [0, 0, 0], &mut rng),
            None
        );
        assert_eq!(
            blob_first_match("minecraft:gravel", 0, Some("minecraft:stone"), [0, 0, 0], &mut rng),
            Some("minecraft:gravel")
        );
        assert_eq!(
            blob_first_match("minecraft:gravel", 0, Some("minecraft:deepslate"), [0, 0, 0], &mut rng),
            None
        );
        assert_eq!(
            blob_first_match("minecraft:gravel", 1, Some("minecraft:stone"), [0, 0, 0], &mut rng),
            None
        );
        assert_eq!(
            blob_first_match("minecraft:gravel", 1, Some("minecraft:deepslate"), [0, 0, 0], &mut rng),
            Some("minecraft:gravel")
        );
        let mut fresh = LegacyRandom::new(22);
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    /// Phase-B discard-roll stream: the caller roll
    /// draws once per eligible cell at 0 < discard < 1
    /// (today's `ore_air_exposure_keep` shape), so
    /// cells phase B newly rejects (dirt/gravel blob
    /// hosts) stop drawing and the stream shifts.
    /// At discard 0 and 1 neither side draws.
    #[test]
    fn phase_b_discard_roll_draw_count_shifts_with_rejected_hosts() {
        let p = palette();
        let coal = TargetSet::ore(&p, "coal_ore").unwrap();
        // (current name, old-eligible) per header
        // resolution; guards already passed.
        let cells: [(Option<&str>, bool); 6] = [
            (Some("minecraft:stone"), true),
            (Some("minecraft:granite"), true),
            (Some("minecraft:tuff"), true),
            (Some("minecraft:dirt"), true),
            (Some("minecraft:gravel"), true),
            (None, false),
        ];
        fn keep(discard: f64, exposed: bool, rng: &mut LegacyRandom) -> bool {
            if discard <= 0.0 {
                return true;
            }
            if discard < 1.0 && rng.next_float() >= discard as f32 {
                return true;
            }
            !exposed
        }
        for (discard, old_draws, new_draws) in
            [(0.0f64, 0usize, 0usize), (0.5, 5, 3), (1.0, 0, 0)]
        {
            let mut rng = LegacyRandom::new(23);
            for (_, eligible) in cells {
                if eligible {
                    let _ = keep(discard, true, &mut rng);
                }
            }
            let mut fresh = LegacyRandom::new(23);
            for _ in 0..old_draws {
                let _ = fresh.next_float();
            }
            assert_eq!(rng.next_long(), fresh.next_long(), "old discard {discard}");
            let mut rng = LegacyRandom::new(23);
            for (current, _) in cells {
                if coal
                    .first_match(&p, current, [0, 0, 0], &mut rng)
                    .is_some()
                {
                    let _ = keep(discard, true, &mut rng);
                }
            }
            let mut fresh = LegacyRandom::new(23);
            for _ in 0..new_draws {
                let _ = fresh.next_float();
            }
            assert_eq!(rng.next_long(), fresh.next_long(), "new discard {discard}");
        }
    }

    /// Phase-C name world (header step 4): reads
    /// answer `id_or_unknown(real name)`, writes are
    /// recorded and readable back, height gate is
    /// configurable both ways.
    struct NameWorld<'a> {
        palette: &'a TargetPalette,
        name_at: Box<dyn Fn([i32; 3]) -> &'static str>,
        written: HashMap<[i32; 3], &'static str>,
        placed: Vec<([i32; 3], &'static str)>,
        gate: Option<bool>,
        floor: i32,
    }
    impl NameWorld<'_> {
        fn read(&self, position: [i32; 3]) -> BlockStateId {
            let name = self
                .written
                .get(&position)
                .copied()
                .unwrap_or_else(|| (self.name_at)(position));
            self.palette.id_or_unknown(name)
        }
        fn write(&mut self, position: [i32; 3], state: BlockStateId) {
            let name = self.palette.name(state).expect("palette state");
            self.written.insert(position, name);
            self.placed.push((position, name));
        }
    }
    impl horizon_world::worldgen::feature::FeatureWorld for NameWorld<'_> {
        type Error = std::convert::Infallible;
        fn block(
            &mut self,
            position: [i32; 3],
        ) -> Result<BlockStateId, Self::Error> {
            Ok(self.read(position))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            self.write(position, state);
            Ok(true)
        }
    }
    impl horizon_world::worldgen::placement::PlacementContext
        for NameWorld<'_>
    {
        fn generation(
            &self,
        ) -> horizon_world::worldgen::anchor::WorldGenerationContext {
            horizon_world::worldgen::anchor::WorldGenerationContext::new(
                -64, 384, 63,
            )
        }
        fn min_y(
            &mut self,
        ) -> Result<i32, horizon_world::worldgen::placement::PlacementQueryError>
        {
            Ok(-64)
        }
        fn max_y(
            &mut self,
        ) -> Result<i32, horizon_world::worldgen::placement::PlacementQueryError>
        {
            Ok(319)
        }
        fn height(
            &mut self,
            _kind: horizon_world::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, horizon_world::worldgen::placement::PlacementQueryError>
        {
            Ok(self.floor)
        }
        fn any_height_at_least(
            &mut self,
            _kind: horizon_world::heightmap::HeightmapType,
            _corner: [i32; 2],
            _size: i32,
            _y: i32,
        ) -> Result<
            Option<bool>,
            horizon_world::worldgen::placement::PlacementQueryError,
        > {
            Ok(self.gate)
        }
        fn block_state(
            &mut self,
            position: [i32; 3],
        ) -> Result<BlockStateId, horizon_world::worldgen::placement::PlacementQueryError>
        {
            Ok(self.read(position))
        }
        fn set_section_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
        ) -> Result<(), horizon_world::worldgen::placement::PlacementQueryError>
        {
            self.write(position, state);
            Ok(())
        }
    }

    #[test]
    fn phase_c_name_world_real_targets_discard_and_height_gate() {
        let p = palette();
        type Placed = Vec<([i32; 3], &'static str)>;
        fn run_ore(
            p: &TargetPalette,
            json: &str,
            name_at: Box<dyn Fn([i32; 3]) -> &'static str>,
            gate: Option<bool>,
            floor: i32,
            seed: i64,
        ) -> (bool, Placed, i64) {
            let feature = p.with_bindings(|b| {
                horizon_world::worldgen::ore_feature::OreFeature::from_json(
                    json, b,
                )
                .unwrap()
            });
            let mut world = NameWorld {
                palette: p,
                name_at,
                written: HashMap::new(),
                placed: Vec::new(),
                gate,
                floor,
            };
            let mut rng = LegacyRandom::new(seed);
            let placed_any = feature.place(&mut world, &mut rng, [8, 32, 8]).unwrap();
            (placed_any, world.placed, rng.next_long())
        }
        let uniform = |name: &'static str| -> Box<dyn Fn([i32; 3]) -> &'static str> {
            Box::new(move |_| name)
        };
        let checkerboard = || -> Box<dyn Fn([i32; 3]) -> &'static str> {
            Box::new(|pos| {
                if (pos[0] + pos[1] + pos[2]).rem_euclid(2) == 0 {
                    "minecraft:stone"
                } else {
                    "minecraft:air"
                }
            })
        };
        let coal0 = ore_feature_json("coal_ore", 17, 0.0).unwrap();
        // Uniform hosts: geometry identical wherever
        // every cell matches; variant follows host.
        let (_, stone, stone_rng) =
            run_ore(&p, &coal0, uniform("minecraft:stone"), Some(true), 319, 42);
        assert!(!stone.is_empty());
        assert!(stone.iter().all(|(_, n)| *n == "minecraft:coal_ore"));
        let (_, granite, granite_rng) =
            run_ore(&p, &coal0, uniform("minecraft:granite"), Some(true), 319, 42);
        assert_eq!(granite, stone);
        assert_eq!(granite_rng, stone_rng);
        let (_, tuff, _) =
            run_ore(&p, &coal0, uniform("minecraft:tuff"), Some(true), 319, 42);
        assert_eq!(tuff.len(), stone.len());
        assert!(tuff
            .iter()
            .all(|(_, n)| *n == "minecraft:deepslate_coal_ore"));
        // Non-hosts place nothing: dirt filler,
        // unmodelled name (unknown sentinel) and an
        // already-placed ore name (no re-match).
        for host in ["minecraft:dirt", "minecraft:grass_block", "minecraft:coal_ore"] {
            let (any, placed, _) =
                run_ore(&p, &coal0, uniform(host), Some(true), 319, 42);
            assert!(!any && placed.is_empty(), "{host}");
        }
        // Exposure: checkerboard stone cells all touch
        // air. Discard 0 places exactly the even-parity
        // subset of the uniform geometry; discard 1
        // places nothing there, but in uniform stone
        // (no air neighbour) discard 1 is identical to
        // discard 0 in cells and RNG (neither draws).
        let (_, check0, _) =
            run_ore(&p, &coal0, checkerboard(), Some(true), 319, 42);
        let want: Placed = stone
            .iter()
            .copied()
            .filter(|(pos, _)| (pos[0] + pos[1] + pos[2]).rem_euclid(2) == 0)
            .collect();
        assert_eq!(check0, want);
        let coal1 = ore_feature_json("coal_ore", 17, 1.0).unwrap();
        let (any, placed, _) =
            run_ore(&p, &coal1, checkerboard(), Some(true), 319, 42);
        assert!(!any && placed.is_empty());
        let (_, stone1, stone1_rng) =
            run_ore(&p, &coal1, uniform("minecraft:stone"), Some(true), 319, 42);
        assert_eq!(stone1, stone);
        assert_eq!(stone1_rng, stone_rng);
        // Overlapping targets: first wins at discard
        // 0; at discard 1 the exposed first target
        // retries the second, which is also exposed.
        let overlap = format!(
            "{{\"type\":\"minecraft:ore\",\"targets\":{},\"size\":17,\
             \"discard_chance_on_air_exposure\":{}}}",
            targets_json(&[
                ReplacementTarget {
                    rule_json: rule_json::BLOCK_STONE,
                    output: "minecraft:coal_ore",
                },
                ReplacementTarget {
                    rule_json: rule_json::BLOCK_STONE,
                    output: "minecraft:iron_ore",
                },
            ]),
            "0.0"
        );
        let (_, placed, _) =
            run_ore(&p, &overlap, checkerboard(), Some(true), 319, 42);
        assert_eq!(placed, check0);
        let overlap1 = overlap.replace(
            "\"discard_chance_on_air_exposure\":0.0",
            "\"discard_chance_on_air_exposure\":1.0",
        );
        let (any, placed, _) =
            run_ore(&p, &overlap1, checkerboard(), Some(true), 319, 42);
        assert!(!any && placed.is_empty());
        // Height gate: Some(false) skips after exactly
        // the header draws (direction + two Y offsets);
        // None falls back to per-column height.
        let (any, placed, rng_next) =
            run_ore(&p, &coal0, uniform("minecraft:stone"), Some(false), 319, 42);
        assert!(!any && placed.is_empty());
        let mut fresh = LegacyRandom::new(42);
        let _ = fresh.next_float();
        let _ = fresh.next_int_bound(3).unwrap();
        let _ = fresh.next_int_bound(3).unwrap();
        assert_eq!(rng_next, fresh.next_long());
        let (any, placed, _) =
            run_ore(&p, &coal0, uniform("minecraft:stone"), None, -64, 42);
        assert!(!any && placed.is_empty());
        let (_, placed, _) =
            run_ore(&p, &coal0, uniform("minecraft:stone"), None, 319, 42);
        assert_eq!(placed, stone);
        // Scattered emerald over tuff: real targets
        // place the deepslate variant, and readable
        // writes mean no cell is placed twice (a
        // revisited attempt reads the emerald name
        // and does not re-match) — unlike the
        // always_true geometry world, whose uniform
        // reads re-place duplicates.
        let run_scattered = |json: &str| {
            let feature = p.with_bindings(|b| {
                horizon_world::worldgen::ore_feature::ScatteredOreFeature::from_json(
                    json, b,
                )
                .unwrap()
            });
            let mut world = NameWorld {
                palette: &p,
                name_at: uniform("minecraft:tuff"),
                written: HashMap::new(),
                placed: Vec::new(),
                gate: Some(true),
                floor: 319,
            };
            let mut rng = LegacyRandom::new(42);
            feature.place(&mut world, &mut rng, [8, 32, 8]).unwrap();
            (world.placed, rng.next_long())
        };
        let (placed, _) = run_scattered(
            &scattered_ore_feature_json("emerald_ore", 3, 0.0).unwrap(),
        );
        assert!(placed
            .iter()
            .all(|(_, n)| *n == "minecraft:deepslate_emerald_ore"));
        let mut positions: Vec<_> =
            placed.iter().map(|(pos, _)| *pos).collect();
        positions.sort_unstable();
        positions.dedup();
        assert_eq!(positions.len(), placed.len());
    }

    #[test]
    fn phase_c_production_entry_real_targets_gate_and_errors() {
        let placement = PhaseCPlacement {
            origin: [8, 32, 8],
            min_y: -64,
            max_y: 319,
            sea_level: 63,
        };
        let run = |host: &'static str,
                   discard: f32,
                   floor: i32,
                   seed: i64| {
            let mut rng = LegacyRandom::new(seed);
            let placed = place_ore_phase_c(
                "coal_ore",
                17,
                discard,
                placement,
                &mut rng,
                |_| Some(host),
                |_, _| floor,
            )
            .unwrap();
            (placed, rng.next_long())
        };
        // Real targets through the production entry:
        // variant follows host, non-hosts place
        // nothing, cache reuse is identical.
        let (stone, stone_rng) = run("minecraft:stone", 0.0, 319, 42);
        assert!(!stone.is_empty());
        assert!(stone.iter().all(|(_, n)| *n == "minecraft:coal_ore"));
        assert_eq!(run("minecraft:stone", 0.0, 319, 42),
                   (stone.clone(), stone_rng));
        let (tuff, _) = run("minecraft:tuff", 0.0, 319, 42);
        assert_eq!(tuff.len(), stone.len());
        assert!(tuff
            .iter()
            .all(|(_, n)| *n == "minecraft:deepslate_coal_ore"));
        for host in ["minecraft:dirt", "minecraft:grass_block"] {
            assert!(run(host, 0.0, 319, 42).0.is_empty(), "{host}");
        }
        // None name = air: no host anywhere, and as
        // exposure neighbours at discard 1.
        let mut rng = LegacyRandom::new(42);
        assert!(place_ore_phase_c(
            "coal_ore", 17, 0.0, placement, &mut rng,
            |_| None, |_, _| 319,
        )
        .unwrap()
        .is_empty());
        let mut rng = LegacyRandom::new(42);
        assert!(place_ore_phase_c(
            "coal_ore", 17, 1.0, placement, &mut rng,
            |pos| ((pos[0] + pos[1] + pos[2]).rem_euclid(2) == 0)
                .then_some("minecraft:stone"),
            |_, _| 319,
        )
        .unwrap()
        .is_empty());
        // Real height gate: ocean floor below the vein
        // skips it after exactly Horizon's header draws
        // (direction + two Y offsets), no always-true.
        let (placed, next) = run("minecraft:stone", 0.0, -64, 42);
        assert!(placed.is_empty());
        let mut fresh = LegacyRandom::new(42);
        let _ = fresh.next_float();
        let _ = fresh.next_int_bound(3).unwrap();
        let _ = fresh.next_int_bound(3).unwrap();
        assert_eq!(next, fresh.next_long());
        // Scattered entry: deepslate variant on tuff,
        // no duplicate cells (read-your-writes), and
        // an origin above build height places nothing.
        let mut rng = LegacyRandom::new(42);
        let placed = place_scattered_ore_phase_c(
            "emerald_ore", 3, 0.0, placement, &mut rng,
            |_| Some("minecraft:tuff"),
        )
        .unwrap();
        assert!(placed
            .iter()
            .all(|(_, n)| *n == "minecraft:deepslate_emerald_ore"));
        let mut positions: Vec<_> =
            placed.iter().map(|(pos, _)| *pos).collect();
        positions.sort_unstable();
        positions.dedup();
        assert_eq!(positions.len(), placed.len());
        let mut rng = LegacyRandom::new(42);
        assert!(place_scattered_ore_phase_c(
            "emerald_ore", 3, 0.0,
            PhaseCPlacement { origin: [8, 400, 8], ..placement },
            &mut rng,
            |_| Some("minecraft:stone"),
        )
        .unwrap()
        .is_empty());
        // Validation errors draw no RNG.
        for (ore, size, discard, at) in [
            ("grass_block", 17, 0.0, placement),
            ("coal_ore", 65, 0.0, placement),
            ("coal_ore", 17, 1.5, placement),
            ("coal_ore", 17, 0.0, PhaseCPlacement {
                origin: [i32::MAX, 32, 8], ..placement }),
            ("coal_ore", 17, 0.0, PhaseCPlacement {
                min_y: 10, max_y: 9, ..placement }),
        ] {
            let mut rng = LegacyRandom::new(7);
            assert!(place_ore_phase_c(
                ore, size, discard, at, &mut rng,
                |_| Some("minecraft:stone"), |_, _| 319,
            )
            .is_err());
            let mut fresh = LegacyRandom::new(7);
            assert_eq!(rng.next_long(), fresh.next_long());
        }
    }
}

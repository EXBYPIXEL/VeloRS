//! live48 lane: fluid holder-set predicates (water/lava family, source,
//! tag membership) decided by the vendored Horizon fluid table.
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/fluid_predicate.rs`
//! (`FluidPredicateBindings`, `BoundFluidSet`), over
//! `crates/horizon-world/src/fluid.rs` (`FluidStateTable::get`,
//! `FluidState::from_block`, `FluidKind::tick_id`) and
//! `crates/horizon-world/src/holder_set.rs` (id / `#tag` / list /
//! `neoforge:any|and|or|not` JSON forms). Every boolean this module
//! returns is the vendored code's answer: `BoundFluidSet::contains`
//! (fluid-kind tick id against the resolved holder set, so mod
//! fluids are members too — their vanilla mask bit is 0, which is
//! why the vendored set no longer keys on mask),
//! `FluidPredicateBindings::state_matches_tag`, and
//! `FluidPredicateBindings::state` for the `FluidState` itself
//! (`any_fluid` / `source` read that state directly; the holder-set
//! forms now agree for mod fluids, pinned below).
//! This file only pre-resolves the water/lava sets and
//! maps a Bedrock block name (+ `liquid_depth` / waterlogged flag) to
//! the synthetic-registry state whose vendored fluid state is the
//! vanilla one. It does not simulate flow; `src/block_tick.rs`
//! (`fluid_info` / `FluidInfo`) stays the flow engine.
//!
//! Semantics that differ from the local name matches it replaces:
//! this is a *fluid-state* predicate, not block identity. Kelp,
//! kelp plant, seagrass, tall seagrass and bubble column carry source
//! water in the vendored table, and a waterlogged block does too, so
//! all of them answer `water == true` (and `source == true`). The
//! local `is_water` in `src/worldgen.rs` already counted bubble
//! column but not kelp/seagrass/waterlogged; the one in
//! `src/features.rs` counted none of them. Audit each call site for
//! that widening before swapping it (see the audit below).
//!
//! LIVE. Production callers today: `src/features.rs` `water_at`
//! calls `bedrock_is_water_family`, `fluid_state` calls
//! `bedrock_fluid_state` (real vendored state; the old body
//! collapsed wet cells to WATER and lava to EMPTY), and all 15
//! former local `is_water` calls use
//! `bedrock_is_water_or_flowing_water` (local deleted);
//! `src/worldgen.rs` falling-support cleanup calls
//! `bedrock_is_lava_family` and all 22 former local `is_water`
//! calls use `bedrock_is_water_flowing_or_bubble_column`
//! (local deleted); `src/player.rs` immersion/swim/fall sites
//! use `bedrock_is_water_block` / `bedrock_is_lava_block`
//! (both locals deleted). The registry-bound half
//! (`FluidPredicate`) is private to this module: production
//! reaches it only through the synthetic registry behind the
//! name entries above, and its registry-bound-only methods
//! (`new` / `resolve` / `kind` / `matches_tag`) plus
//! `bedrock_is_fluid` / `bedrock_is_source` are test-only
//! until a real registry caller exists (see bottom).
//!
//! BLANKET SWAP REJECTED, EXACT-EQUIVALENCE ENTRIES USED.
//! The three local `is_water`-family predicates do NOT share one
//! semantics, so swapping all of them for
//! `bedrock_is_water_family` would widen some sites and narrow
//! others. Instead this file provides one entry per local
//! predicate, each exactly equivalent to it on every input
//! (pinned by `exact_equivalence_entries_match_each_local_predicate`
//! below), so callers swapped with zero
//! behaviour change and the locals were deleted; any later widening
//! to fluid-state semantics is then a separate, per-site call.
//! Production call sites at this pass (re-grep before wiring;
//! counts exclude definitions and tests, 47 total):
//!
//! * `src/features.rs:7731 is_water` {water, flowing_water},
//!   exact short names only, 14 calls ->
//!   [`bedrock_is_water_or_flowing_water`]. The family helper
//!   would GAIN {kelp, kelp_plant, seagrass, tall_seagrass,
//!   bubble_column} plus `minecraft:`-prefixed spellings.
//! * `src/worldgen.rs:12989 is_water` {water, flowing_water,
//!   bubble_column}, exact short names only, 22 calls ->
//!   [`bedrock_is_water_flowing_or_bubble_column`]. The family
//!   helper would GAIN the four plants plus prefixed spellings.
//! * `src/player.rs:1652 is_water_block` / `:1659 is_lava_block`,
//!   6 + 5 calls -> [`bedrock_is_water_block`] /
//!   [`bedrock_is_lava_block`]. Player already counts the
//!   source-water plants; its normalisation (`short_block`:
//!   strip `[...]` state, then everything up to the last `:`)
//!   accepts foreign/empty/doubled namespaces, upper-case
//!   namespace and embedded props (`minecraft:kelp[age=25]`),
//!   all of which the bare family helper answers dry. The
//!   exact entries reproduce that normalisation and then ask
//!   the vendored table, so nothing is gained or lost.
//!
//! The exact entries are identity gates plus the vendored
//! verdict: the gate is the local predicate's own name set
//! (that identity is what those sites ask), and the vendored
//! fluid table must still confirm the cell is that fluid, so a
//! vendored change breaks the equivalence test instead of
//! silently drifting. They are NOT fluid-state predicates:
//! waterlogged cells and (for the two short-name entries)
//! prefixed spellings stay invisible, exactly as today. Sites
//! that want fluid-state semantics keep using
//! `bedrock_is_water_family` / [`bedrock_verdict`] deliberately,
//! per site — e.g. `features.rs survives`, where widening
//! would make the seagrass/kelp support arm dead code and let
//! unsupported aquatic plants survive, must not blanket-swap.
//!
//! Normalisation asymmetry inside this module: holder-set JSON
//! (`resolve`) goes through the vendored `identifier`, which
//! supplies a missing/empty namespace, so a bare `water`
//! or `:water` holder-set id both mean `minecraft:water`; the
//! Bedrock name helpers do no such normalisation (`:water` is
//! dry for the family and short-name entries, wet only for the
//! player-exact entry, matching `short_block`). Empty holder
//! sets (`[]`, `neoforge:or`/`and` with `"values": []`) resolve
//! to the empty set, not an error and not the universe; a
//! `#tag` inside a list expands in place (Bedrock-authored lists
//! mix ids and tags), while an unknown tag, an unknown `type`,
//! and missing `values`/`value` are errors. Tag queries likewise
//! canonicalise bare / empty-namespace / `#`-prefixed spellings
//! to the stored `minecraft:` key; a foreign namespace is never
//! guessed vanilla. All pinned below.
//!
//! DO NOT SWAP at all:
//! - `src/density.rs` aquifer `is_water`/`is_lava`: block-state
//!   identity tests; widening breaks aquifer semantics.
//! - `src/block_tick.rs` `fluid_info` / `FluidInfo`: the flow
//!   engine (depth/falling/flow); this module only answers
//!   membership.
//! - Inline `name == "lava"` arms: they deliberately exclude
//!   flowing_lava; neither lava helper expresses that.
//!
//! Registry-bound half demoted, not dead: no production
//! `horizon_world::registry::BlockRegistry` or Bedrock-runtime-id ->
//! `BlockStateId` mapping exists in `src/` today (only synthetic
//! registries in `src/features.rs` / `src/dimensions.rs`), so
//! `FluidPredicate` is a private type whose only production
//! instance is the synthetic-registry one behind the name
//! entries; the methods only a real registry caller would use
//! are `#[cfg(test)]`. Re-promote them when the integrator
//! supplies a real registry, state ids, and a caller.

use horizon_world::{
    fluid::{FluidKind, FluidState},
    registry::{BlockRegistry, BlockStateId},
    worldgen::{
        fluid_predicate::{BoundFluidSet, FluidPredicateBindings},
        DecodeError,
    },
};
use std::collections::BTreeMap;

/// One cell's fluid answers, all decided by the vendored table and
/// holder sets. `state` is `None` only for a `BlockStateId` outside
/// the bound registry; every boolean is then `false`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FluidVerdict {
    state: Option<FluidState>,
    /// Water or flowing water (incl. kelp/seagrass/bubble column/
    /// waterlogged, which carry source water).
    water: bool,
    /// Lava or flowing lava.
    lava: bool,
    /// Any non-empty fluid, mod fluids included (state-derived;
    /// see `FluidPredicate::is_fluid`).
    any_fluid: bool,
    /// Source fluid (not flowing), mod-fluid sources included.
    /// Kelp and waterlogged cells count: their fluid state is
    /// source water.
    source: bool,
}

/// Fluid predicates bound to one block registry: the vendored
/// bindings plus the water/lava holder sets pre-resolved through
/// them, so each query is one table lookup and one tick-id test
/// in vendored code. `any_fluid` / `source` read the vendored
/// `FluidState` directly rather than a holder set; the set forms
/// (`not empty`, `[water, lava]`) now agree for mod fluids
/// because vendored membership keys on tick id, not mask.
#[derive(Clone)]
struct FluidPredicate {
    bindings: FluidPredicateBindings,
    water: BoundFluidSet,
    lava: BoundFluidSet,
}

impl FluidPredicate {
    /// Bind to `registry` with no fluid tags resolved. Tag queries
    /// then answer `false` (missing tag = no members, vendored
    /// semantics) and `#tag` holder sets fail to resolve.
    #[cfg(all(test, feature = "g3-tests"))]
    fn new(registry: &BlockRegistry) -> Result<Self, DecodeError> {
        Self::with_tags(registry, &BTreeMap::new())
    }

    /// Bind to `registry` with resolved fluid tags, e.g.
    /// `{"minecraft:water": ["minecraft:water", "minecraft:flowing_water"]}`
    /// (the shape `FeatureBlockBindings::with_fluid_tags` consumes).
    /// Unknown fluid names and duplicate tags are `DecodeError`s from
    /// the vendored decoder, never silently dropped.
    fn with_tags(
        registry: &BlockRegistry,
        tags: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self, DecodeError> {
        let bindings =
            FluidPredicateBindings::new(registry)?.with_resolved_tags(tags)?;
        // Fixed literals in holder-set JSON form; resolution is
        // the vendored decoder's.
        let water = bindings
            .resolve(r#"["minecraft:water", "minecraft:flowing_water"]"#)?;
        let lava = bindings
            .resolve(r#"["minecraft:lava", "minecraft:flowing_lava"]"#)?;
        Ok(Self {
            bindings,
            water,
            lava,
        })
    }

    /// Resolve any holder-set JSON (id, `#tag`, list of ids/`#tag`s, or
    /// `neoforge:any|and|or|not` object) to a set whose
    /// [`BoundFluidSet::contains`] decides membership. This is the
    /// entry point for datapack/config fluid predicates.
    #[cfg(all(test, feature = "g3-tests"))]
    fn resolve(&self, json: &str) -> Result<BoundFluidSet, DecodeError> {
        self.bindings.resolve(json)
    }

    /// The vendored fluid state of one block state, `None` outside
    /// the bound registry.
    fn state(&self, block: BlockStateId) -> Option<FluidState> {
        self.bindings.state(block)
    }

    /// The fluid kind of one block state, `None` outside the bound
    /// registry. Dry blocks answer `Some(FluidKind::Empty)`.
    #[cfg(all(test, feature = "g3-tests"))]
    fn kind(&self, block: BlockStateId) -> Option<FluidKind> {
        self.state(block).map(|state| state.kind())
    }

    fn is_water_family(&self, block: BlockStateId) -> bool {
        self.water.contains(block)
    }

    fn is_lava_family(&self, block: BlockStateId) -> bool {
        self.lava.contains(block)
    }

    /// Any non-empty fluid, mod fluids included. State-derived;
    /// a `not empty` holder set resolved through `resolve`
    /// agrees, since vendored membership keys on fluid-kind
    /// tick id (a mod kind's vanilla mask bit is 0).
    fn is_fluid(&self, block: BlockStateId) -> bool {
        self.state(block)
            .is_some_and(|state| state.kind() != FluidKind::Empty)
    }

    /// Source fluid, mod-fluid sources included (`is_source` on
    /// the vendored state; the `[water, lava]` set form stays
    /// vanilla-only by construction).
    fn is_source(&self, block: BlockStateId) -> bool {
        self.state(block).is_some_and(|state| state.is_source())
    }

    /// Tag membership by tag id. The vendored lookup canonicalises
    /// bare (`"water"`), empty-namespace (`":water"`) and
    /// `#`-prefixed spellings to the stored `minecraft:` key; a
    /// foreign namespace is never guessed vanilla. A tag that was
    /// not resolved at bind time has no members and answers
    /// `false`.
    #[cfg(all(test, feature = "g3-tests"))]
    fn matches_tag(&self, block: BlockStateId, tag: &str) -> bool {
        self.bindings.state_matches_tag(block, tag)
    }

    /// All four membership answers plus the fluid state, each from
    /// the vendored table/sets.
    fn verdict(&self, block: BlockStateId) -> FluidVerdict {
        FluidVerdict {
            state: self.state(block),
            water: self.is_water_family(block),
            lava: self.is_lava_family(block),
            any_fluid: self.is_fluid(block),
            source: self.is_source(block),
        }
    }
}

// ---------------------------------------------------------------------
// Bedrock name entry point (synthetic registry, same vendored table)
// ---------------------------------------------------------------------

// Synthetic state ids, in `synthetic_registry` build order. Water and
// lava carry every Java `level` 0..=8 so a Bedrock `liquid_depth`
// (0 source, 1..=7 flowing, 8 falling) maps to the exact vendored
// amount/falling, not a representative level.
const AIR: BlockStateId = BlockStateId(0);
const STONE: BlockStateId = BlockStateId(1);
const WATER_LEVEL0: u32 = 2; // + level 0..=8
const LAVA_LEVEL0: u32 = 11; // + level 0..=8
const KELP: BlockStateId = BlockStateId(20);
const KELP_PLANT: BlockStateId = BlockStateId(21);
const SEAGRASS: BlockStateId = BlockStateId(22);
const TALL_SEAGRASS: BlockStateId = BlockStateId(23);
const BUBBLE_COLUMN: BlockStateId = BlockStateId(24);
const WATERLOGGED: BlockStateId = BlockStateId(25);
const DRY_SLAB: BlockStateId = BlockStateId(26);
const DRY_COPPER_GRATE: BlockStateId = BlockStateId(27);
// Waterlogged copper grates are the one vendored exception to plain
// source water: `FluidState::from_block` gives them falling source
// water. Mapping them to WATERLOGGED (oak slab) would report
// `falling == false`, so they get their own representative state.
const WET_COPPER_GRATE: BlockStateId = BlockStateId(28);

/// The minimal Java registry whose fluid table covers every
/// fluid-bearing Bedrock name: air/stone (empty), water and lava at
/// levels 0..=8, the source-water plants and bubble column, and a
/// waterlogged/dry slab pair. Not a block table: no Bedrock runtime
/// id resolves through it, it only lets the vendored
/// `FluidStateTable` decide the verdicts below (the same pattern as
/// the synthetic feature registry in `src/features.rs`).
fn synthetic_registry() -> BlockRegistry {
    use horizon_core::nbt::Tag;
    let plain = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
    let with_prop = |id: &str, key: &str, value: &str| {
        Tag::compound([
            ("id", Tag::String(id.into())),
            (
                "properties",
                Tag::compound([(key, Tag::String(value.into()))]),
            ),
        ])
    };
    let mut states = vec![plain("minecraft:air"), plain("minecraft:stone")];
    for level in 0..=8 {
        states.push(with_prop(
            "minecraft:water",
            "level",
            level.to_string().as_str(),
        ));
    }
    for level in 0..=8 {
        states.push(with_prop(
            "minecraft:lava",
            "level",
            level.to_string().as_str(),
        ));
    }
    states.push(plain("minecraft:kelp"));
    states.push(plain("minecraft:kelp_plant"));
    states.push(plain("minecraft:seagrass"));
    states.push(plain("minecraft:tall_seagrass"));
    states.push(plain("minecraft:bubble_column"));
    states.push(with_prop("minecraft:oak_slab", "waterlogged", "true"));
    states.push(with_prop("minecraft:oak_slab", "waterlogged", "false"));
    states.push(with_prop(
        "minecraft:copper_grate",
        "waterlogged",
        "false",
    ));
    states.push(with_prop(
        "minecraft:copper_grate",
        "waterlogged",
        "true",
    ));
    debug_assert_eq!(states.len(), WET_COPPER_GRATE.0 as usize + 1);
    BlockRegistry::from_nbt(&Tag::compound([
        ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
        ("states", Tag::List(states)),
        (
            "defaults",
            Tag::compound([
                ("minecraft:air", Tag::Int(AIR.0 as i32)),
                ("minecraft:stone", Tag::Int(STONE.0 as i32)),
                ("minecraft:water", Tag::Int(WATER_LEVEL0 as i32)),
                ("minecraft:lava", Tag::Int(LAVA_LEVEL0 as i32)),
                ("minecraft:kelp", Tag::Int(KELP.0 as i32)),
                ("minecraft:kelp_plant", Tag::Int(KELP_PLANT.0 as i32)),
                ("minecraft:seagrass", Tag::Int(SEAGRASS.0 as i32)),
                (
                    "minecraft:tall_seagrass",
                    Tag::Int(TALL_SEAGRASS.0 as i32),
                ),
                (
                    "minecraft:bubble_column",
                    Tag::Int(BUBBLE_COLUMN.0 as i32),
                ),
                ("minecraft:oak_slab", Tag::Int(DRY_SLAB.0 as i32)),
                (
                    "minecraft:copper_grate",
                    Tag::Int(DRY_COPPER_GRATE.0 as i32),
                ),
            ]),
        ),
    ]))
    .expect("synthetic fluid registry is valid")
}

/// The shared synthetic predicate, with the vanilla `minecraft:water`
/// / `minecraft:lava` fluid tags resolved so tag queries work too.
fn synthetic() -> &'static FluidPredicate {
    static PREDICATE: std::sync::OnceLock<FluidPredicate> =
        std::sync::OnceLock::new();
    PREDICATE.get_or_init(|| {
        let tags = BTreeMap::from([
            (
                "minecraft:water".to_string(),
                vec![
                    "minecraft:water".to_string(),
                    "minecraft:flowing_water".to_string(),
                ],
            ),
            (
                "minecraft:lava".to_string(),
                vec![
                    "minecraft:lava".to_string(),
                    "minecraft:flowing_lava".to_string(),
                ],
            ),
        ]);
        FluidPredicate::with_tags(&synthetic_registry(), &tags)
            .expect("synthetic fluid predicate binds")
    })
}

/// Embedded `[prop=value,...]` state, as production name strings
/// carry it (`minecraft:kelp[age=25]`,
/// `minecraft:water[liquid_depth=0]`, `oak_slab[waterlogged=true]`).
/// Returns the base name plus any `liquid_depth` / `waterlogged`
/// the props state; other props are identity-irrelevant here.
/// Malformed props (no closing `]`, trailing junk after `]`,
/// unparseable values, spaces around `=`) state nothing: the
/// base name still decides, mirroring `player.rs short_block`'s
/// split at `[`. A repeated `liquid_depth` keeps the last
/// parseable value; `waterlogged=false` never cancels the
/// caller's flag (see `bedrock_state`).
fn split_embedded_props(name: &str) -> (&str, Option<i32>, bool) {
    let Some(open) = name.find('[') else {
        return (name, None, false);
    };
    let base = &name[..open];
    let Some(props) = name[open + 1..].strip_suffix(']') else {
        return (base, None, false);
    };
    let mut depth = None;
    let mut waterlogged = false;
    for prop in props.split(',') {
        match prop.split_once('=') {
            Some(("liquid_depth", value)) => {
                depth = value.parse::<i32>().ok().or(depth);
            }
            Some(("waterlogged", "true")) => waterlogged = true,
            _ => {}
        }
    }
    (base, depth, waterlogged)
}

/// Synthetic state for a Bedrock block name. `water`/`lava` are
/// sources whatever `liquid_depth` says (Bedrock carries depth only
/// on `flowing_*`, matching `block_tick::fluid_info`); flowing depth
/// clamps to 1..=7, depth >= 8 is falling. Any other name is the dry
/// representative unless `waterlogged`, because a bare Bedrock name
/// does not carry the waterlogged flag — the caller must pass it.
/// Precedence, deliberate: an explicit fluid/plant/air name wins
/// over the `waterlogged` flag (`air` + waterlogged stays dry,
/// `lava` + waterlogged stays lava — contradictory inputs resolve
/// to the named block, never to invented water). Unknown names,
/// including other namespaces (`foo:water`) and case variants, are
/// the dry representative: this helper answers "no fluid", it does
/// not validate that the name is a real block.
fn bedrock_state(name: &str, liquid_depth: i32, waterlogged: bool) -> BlockStateId {
    // Embedded props fill in what the caller did not state: an
    // explicit non-zero depth wins over `liquid_depth=...`, and
    // `waterlogged=true` in the string counts even when the flag
    // argument is its `false` default (the two cannot be told
    // apart, so the string is never contradicted by omission).
    let (base, embedded_depth, embedded_wet) = split_embedded_props(name);
    let liquid_depth = if liquid_depth != 0 {
        liquid_depth
    } else {
        embedded_depth.unwrap_or(0)
    };
    let waterlogged = waterlogged || embedded_wet;
    let short = base.strip_prefix("minecraft:").unwrap_or(base);
    let flowing_level = if liquid_depth >= 8 {
        8
    } else {
        liquid_depth.clamp(1, 7)
    } as u32;
    match short {
        "air" | "cave_air" | "void_air" => AIR,
        "water" => BlockStateId(WATER_LEVEL0),
        "flowing_water" => BlockStateId(WATER_LEVEL0 + flowing_level),
        "lava" => BlockStateId(LAVA_LEVEL0),
        "flowing_lava" => BlockStateId(LAVA_LEVEL0 + flowing_level),
        "kelp" => KELP,
        "kelp_plant" => KELP_PLANT,
        "seagrass" => SEAGRASS,
        "tall_seagrass" => TALL_SEAGRASS,
        "bubble_column" => BUBBLE_COLUMN,
        // All eight copper-grate variants share the vendored
        // falling-source-water state when waterlogged.
        "copper_grate"
        | "exposed_copper_grate"
        | "weathered_copper_grate"
        | "oxidized_copper_grate"
        | "waxed_copper_grate"
        | "waxed_exposed_copper_grate"
        | "waxed_weathered_copper_grate"
        | "waxed_oxidized_copper_grate"
            if waterlogged =>
        {
            WET_COPPER_GRATE
        }
        _ if waterlogged => WATERLOGGED,
        _ => STONE,
    }
}

/// Fluid verdict for a Bedrock cell, decided by the vendored table
/// over the synthetic registry. `name` may be short or
/// `minecraft:`-prefixed and may carry embedded props
/// (`flowing_water[liquid_depth=3]`, `oak_slab[waterlogged=true]`;
/// see `split_embedded_props` for precedence); `liquid_depth` is
/// the Bedrock depth byte (only read for `flowing_water` /
/// `flowing_lava`); `waterlogged` is the caller's flag for
/// waterloggable blocks.
fn bedrock_verdict(
    name: &str,
    liquid_depth: i32,
    waterlogged: bool,
) -> FluidVerdict {
    synthetic().verdict(bedrock_state(name, liquid_depth, waterlogged))
}

/// Water-family test for a Bedrock block name (source or flowing,
/// plus kelp/seagrass/bubble column). Waterlogged cells need
/// [`bedrock_verdict`] with the flag; a name alone cannot say so.
pub fn bedrock_is_water_family(name: &str) -> bool {
    bedrock_verdict(name, 0, false).water
}

/// Lava-family test for a Bedrock block name (source or flowing).
pub fn bedrock_is_lava_family(name: &str) -> bool {
    bedrock_verdict(name, 0, false).lava
}

/// Any-fluid test for a Bedrock block name.
#[cfg(all(test, feature = "g3-tests"))]
fn bedrock_is_fluid(name: &str) -> bool {
    bedrock_verdict(name, 0, false).any_fluid
}

/// Source-fluid test for a Bedrock block name (kelp/seagrass/
/// bubble column and embedded-`waterlogged=true` cells count;
/// flowing and falling do not).
#[cfg(all(test, feature = "g3-tests"))]
fn bedrock_is_source(name: &str) -> bool {
    bedrock_verdict(name, 0, false).source
}

/// The vendored `FluidState` of a Bedrock cell, amount/falling
/// preserved — the entry `features.rs fluid_state` should call
/// instead of collapsing every wet cell to `FluidState::WATER`
/// and every lava cell to `EMPTY` (its current body). Depth and
/// waterlogged follow [`bedrock_verdict`]; a name-only caller
/// passes `(name, 0, false)` and embedded props still apply.
pub fn bedrock_fluid_state(
    name: &str,
    liquid_depth: i32,
    waterlogged: bool,
) -> FluidState {
    bedrock_verdict(name, liquid_depth, waterlogged)
        .state
        .expect("synthetic registry covers every mapped name")
}

// ---------------------------------------------------------------------
// Exact-equivalence entries (one per local predicate; see header)
// ---------------------------------------------------------------------

/// Exactly `src/features.rs is_water`: the short names `water` /
/// `flowing_water` only — no `minecraft:` prefix, no bubble
/// column, no source-water plants, no embedded props. The name
/// gate is that predicate's identity set; the vendored table
/// must still confirm the fluid, so the two cannot drift apart
/// silently. Swap target for its 14 production calls; widening
/// any of them to [`bedrock_is_water_family`] is a separate
/// per-site decision, not part of the swap.
pub fn bedrock_is_water_or_flowing_water(name: &str) -> bool {
    matches!(name, "water" | "flowing_water")
        && bedrock_is_water_family(name)
}

/// Exactly `src/worldgen.rs is_water`: the short names `water` /
/// `flowing_water` / `bubble_column` only — no prefix, no
/// source-water plants, no embedded props. Same gate-plus-
/// vendored-verdict construction as
/// [`bedrock_is_water_or_flowing_water`]. Swap target for its
/// 22 production calls.
pub fn bedrock_is_water_flowing_or_bubble_column(name: &str) -> bool {
    matches!(name, "water" | "flowing_water" | "bubble_column")
        && bedrock_is_water_family(name)
}

/// `src/player.rs short_block` normalisation, reproduced exactly:
/// embedded `[...]` state is not part of the name, and
/// everything up to the last `:` is namespace, whatever it says.
fn player_short_block(name: &str) -> &str {
    let base = name.split('[').next().unwrap_or(name);
    base.rsplit(':').next().unwrap_or(base)
}

/// Exactly `src/player.rs is_water_block`: water, flowing water,
/// bubble column and the source-water plants, under
/// `short_block` normalisation (any namespace, embedded props).
/// The normalised short name is decided by the vendored table
/// via [`bedrock_is_water_family`], whose water set is exactly
/// player's, so the equivalence holds on every input. Swap
/// target for its 6 production calls. Waterlogged cells stay
/// invisible, as with the local predicate.
pub fn bedrock_is_water_block(name: &str) -> bool {
    bedrock_is_water_family(player_short_block(name))
}

/// Exactly `src/player.rs is_lava_block`: lava / flowing lava
/// under `short_block` normalisation, decided by the vendored
/// table via [`bedrock_is_lava_family`]. Swap target for its 5
/// production calls.
pub fn bedrock_is_lava_block(name: &str) -> bool {
    bedrock_is_lava_family(player_short_block(name))
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;

    #[test]
    fn bedrock_water_source_flowing_and_falling() {
        let source = bedrock_verdict("minecraft:water", 0, false);
        assert!(source.water && source.any_fluid && source.source);
        assert!(!source.lava);
        let state = source.state.expect("water state");
        assert_eq!(state.kind(), FluidKind::Water);
        assert_eq!(state.amount(), 8);
        assert!(!state.falling());

        // Bedrock depth 3 = Java level 3 = amount 5, flowing kind.
        let flowing = bedrock_verdict("flowing_water", 3, false);
        assert!(flowing.water && flowing.any_fluid && !flowing.source);
        let state = flowing.state.expect("flowing state");
        assert_eq!(state.kind(), FluidKind::FlowingWater);
        assert_eq!(state.amount(), 5);
        assert!(!state.falling());

        // Depth 8 is falling: full amount, still flowing kind.
        let falling = bedrock_verdict("flowing_water", 8, false);
        let state = falling.state.expect("falling state");
        assert_eq!(state.kind(), FluidKind::FlowingWater);
        assert_eq!(state.amount(), 8);
        assert!(state.falling());
        assert!(!falling.source);

        // Depth is clamped, never a panic or a source in disguise.
        assert_eq!(
            bedrock_verdict("flowing_water", 0, false)
                .state
                .map(|s| s.amount()),
            Some(7)
        );
        assert_eq!(
            bedrock_verdict("flowing_water", 99, false)
                .state
                .map(|s| s.falling()),
            Some(true)
        );
    }

    #[test]
    fn bedrock_lava_family_and_dry_blocks() {
        let lava = bedrock_verdict("lava", 0, false);
        assert!(lava.lava && lava.any_fluid && lava.source && !lava.water);
        assert_eq!(
            lava.state.map(|s| s.kind()),
            Some(FluidKind::Lava)
        );
        let flowing = bedrock_verdict("minecraft:flowing_lava", 7, false);
        assert!(flowing.lava && !flowing.source);
        assert_eq!(
            flowing.state.map(|s| (s.kind(), s.amount())),
            Some((FluidKind::FlowingLava, 1))
        );

        for dry in ["air", "cave_air", "stone", "minecraft:dirt", ""] {
            let verdict = bedrock_verdict(dry, 0, false);
            assert!(
                !verdict.water
                    && !verdict.lava
                    && !verdict.any_fluid
                    && !verdict.source,
                "{dry} must be dry"
            );
            assert_eq!(
                verdict.state.map(|s| s.kind()),
                Some(FluidKind::Empty)
            );
        }
        assert!(bedrock_is_water_family("water"));
        assert!(bedrock_is_water_family("flowing_water"));
        assert!(!bedrock_is_water_family("lava"));
        assert!(bedrock_is_lava_family("flowing_lava"));
        assert!(bedrock_is_fluid("lava") && !bedrock_is_fluid("stone"));
    }

    #[test]
    fn source_water_plants_and_waterlogged_count_as_water() {
        // The widening over the local name matches: vendored fluid
        // state, not block identity.
        for plant in [
            "kelp",
            "kelp_plant",
            "seagrass",
            "tall_seagrass",
            "bubble_column",
        ] {
            let verdict = bedrock_verdict(plant, 0, false);
            assert!(
                verdict.water && verdict.source && !verdict.lava,
                "{plant} carries source water"
            );
        }
        let wet = bedrock_verdict("oak_slab", 0, true);
        assert!(wet.water && wet.source && wet.any_fluid);
        let dry = bedrock_verdict("oak_slab", 0, false);
        assert!(!dry.any_fluid);
        // Name-only helper cannot see waterlogging.
        assert!(!bedrock_is_water_family("oak_slab"));
    }

    #[test]
    fn holder_set_json_forms_decide_membership() {
        let predicate = synthetic();
        let water = bedrock_state("water", 0, false);
        let flowing = bedrock_state("flowing_water", 2, false);
        let lava = bedrock_state("lava", 0, false);
        let stone = bedrock_state("stone", 0, false);

        let single = predicate.resolve(r#""minecraft:water""#).unwrap();
        assert!(single.contains(water) && !single.contains(flowing));
        let list = predicate
            .resolve(r#"["minecraft:water", "minecraft:lava"]"#)
            .unwrap();
        assert!(list.contains(water) && list.contains(lava));
        assert!(!list.contains(flowing) && !list.contains(stone));
        let tag = predicate.resolve(r##""#minecraft:water""##).unwrap();
        assert!(tag.contains(water) && tag.contains(flowing));
        assert!(!tag.contains(lava));
        let not_water = predicate
            .resolve(
                r##"{"type": "neoforge:not", "value": "#minecraft:water"}"##,
            )
            .unwrap();
        assert!(not_water.contains(lava) && not_water.contains(stone));
        assert!(!not_water.contains(water));
        let any = predicate
            .resolve(r#"{"type": "neoforge:any"}"#)
            .unwrap();
        assert!(any.contains(stone) && any.contains(water));

        // Unknown fluid / unknown tag / malformed JSON are errors,
        // never an empty set that would silently answer false.
        assert!(predicate.resolve(r#""minecraft:steam""#).is_err());
        assert!(predicate.resolve(r##""#minecraft:steam""##).is_err());
        assert!(predicate.resolve("not json").is_err());
        assert!(predicate.resolve("42").is_err());
    }

    #[test]
    fn tag_membership_and_missing_tags() {
        let predicate = synthetic();
        let water = bedrock_state("flowing_water", 4, false);
        let lava = bedrock_state("lava", 0, false);
        assert!(predicate.matches_tag(water, "minecraft:water"));
        assert!(!predicate.matches_tag(water, "minecraft:lava"));
        assert!(predicate.matches_tag(lava, "minecraft:lava"));
        // Unresolved tag = no members. Bare / empty-namespace /
        // `#`-prefixed spellings canonicalise to the stored
        // `minecraft:water` key (Bedrock-side tag spelling); a
        // foreign namespace or doubled `#` is never guessed.
        assert!(!predicate.matches_tag(water, "minecraft:steam"));
        for spelling in ["water", ":water", "#water", "#minecraft:water"] {
            assert!(
                predicate.matches_tag(water, spelling),
                "{spelling} is the water tag"
            );
            assert!(
                !predicate.matches_tag(lava, spelling),
                "{spelling} is not lava"
            );
        }
        assert!(!predicate.matches_tag(water, "custom:water"));
        assert!(!predicate.matches_tag(water, "##water"));
    }

    #[test]
    fn registry_bound_predicate_and_out_of_range_state() {
        let registry = synthetic_registry();
        let predicate = FluidPredicate::new(&registry).unwrap();
        assert_eq!(
            predicate.kind(BlockStateId(WATER_LEVEL0)),
            Some(FluidKind::Water)
        );
        assert!(predicate.is_water_family(KELP));
        assert!(predicate.is_source(WATERLOGGED));
        assert!(!predicate.is_fluid(DRY_SLAB));
        // No tags resolved through `new`: tag query is false and a
        // `#tag` holder set fails instead of matching nothing.
        assert!(!predicate.matches_tag(KELP, "minecraft:water"));
        assert!(predicate.resolve(r##""#minecraft:water""##).is_err());

        let outside = predicate.verdict(BlockStateId(u32::MAX));
        assert_eq!(outside.state, None);
        assert!(
            !outside.water
                && !outside.lava
                && !outside.any_fluid
                && !outside.source
        );
        assert_eq!(predicate.kind(BlockStateId(u32::MAX)), None);
    }

    #[test]
    fn bad_tag_bindings_are_errors() {
        let registry = synthetic_registry();
        let unknown = BTreeMap::from([(
            "minecraft:water".to_string(),
            vec!["minecraft:steam".to_string()],
        )]);
        assert!(FluidPredicate::with_tags(&registry, &unknown).is_err());
        // Same canonical tag twice (bare + namespaced) is a duplicate.
        let duplicate = BTreeMap::from([
            (
                "water".to_string(),
                vec!["minecraft:water".to_string()],
            ),
            (
                "minecraft:water".to_string(),
                vec!["minecraft:water".to_string()],
            ),
        ]);
        assert!(FluidPredicate::with_tags(&registry, &duplicate).is_err());
    }

    #[test]
    fn waterlogged_copper_grate_is_falling_source_water() {
        // Vendored exception: copper grates carry falling source
        // water when waterlogged, unlike every other waterloggable
        // block. The oak-slab representative would hide this.
        for grate in [
            "copper_grate",
            "exposed_copper_grate",
            "weathered_copper_grate",
            "oxidized_copper_grate",
            "waxed_copper_grate",
            "waxed_exposed_copper_grate",
            "waxed_weathered_copper_grate",
            "waxed_oxidized_copper_grate",
            "minecraft:copper_grate",
        ] {
            let wet = bedrock_verdict(grate, 0, true);
            assert!(
                wet.water && wet.source && wet.any_fluid && !wet.lava,
                "{grate} waterlogged is source water"
            );
            let state = wet.state.expect("grate state");
            assert_eq!(state.kind(), FluidKind::Water);
            assert_eq!(state.amount(), 8);
            assert!(state.falling(), "{grate} water is falling");
            assert!(!bedrock_verdict(grate, 0, false).any_fluid);
            assert!(!bedrock_is_water_family(grate));
        }
        // Ordinary waterlogged blocks stay non-falling.
        let slab = bedrock_verdict("oak_slab", 0, true)
            .state
            .expect("slab state");
        assert!(!slab.falling());
    }

    #[test]
    fn name_precedence_and_unknown_names_are_dry() {
        // Explicit name beats a contradictory waterlogged flag.
        assert!(!bedrock_verdict("air", 0, true).any_fluid);
        assert!(!bedrock_verdict("cave_air", 0, true).any_fluid);
        let lava = bedrock_verdict("lava", 0, true);
        assert!(lava.lava && !lava.water);
        // Unknown / foreign-namespace / case-variant names answer
        // dry; the helper does not validate block existence.
        for unknown in ["foo:water", "Water", "minecraft:steam", "kelp2"] {
            assert!(
                !bedrock_verdict(unknown, 0, false).any_fluid,
                "{unknown} must be dry"
            );
        }
        // ...but an unknown name with the flag is waterlogged water:
        // the flag, not the name table, carries that fact.
        assert!(bedrock_verdict("some_slab", 0, true).water);
    }
    // Widening contract: the exact delta of the family helpers
    // against each local predicate. Local predicates are
    // reimplemented verbatim from their current definitions
    // (features.rs:7731, worldgen.rs:12989, player.rs:1633
    // short_block + 1652/1659) so a change on either side breaks
    // this test instead of silently widening a call site. Note
    // player already counts the source-water plants; its delta
    // against the family helper is normalisation only.
    #[test]
    fn widening_delta_against_each_local_predicate_is_exact() {
        fn worldgen_is_water(s: &str) -> bool {
            matches!(s, "water" | "flowing_water" | "bubble_column")
        }
        fn features_is_water(s: &str) -> bool {
            matches!(s, "water" | "flowing_water")
        }
        fn player_short(name: &str) -> &str {
            let base = name.split('[').next().unwrap_or(name);
            base.rsplit(':').next().unwrap_or(base)
        }
        fn player_is_water(name: &str) -> bool {
            matches!(
                player_short(name),
                "water" | "flowing_water" | "bubble_column" | "kelp"
                    | "kelp_plant" | "seagrass" | "tall_seagrass"
            )
        }
        fn player_is_lava(name: &str) -> bool {
            matches!(player_short(name), "lava" | "flowing_lava")
        }
        // (name, worldgen, features, player_water, new_water,
        //  player_lava, new_lava)
        let corpus: &[(&str, bool, bool, bool, bool, bool, bool)] = &[
            ("water", true, true, true, true, false, false),
            ("flowing_water", true, true, true, true, false, false),
            ("bubble_column", true, false, true, true, false, false),
            // The widening vs features/worldgen: source-water
            // plants (player already counts them).
            ("kelp", false, false, true, true, false, false),
            ("kelp_plant", false, false, true, true, false, false),
            ("seagrass", false, false, true, true, false, false),
            ("tall_seagrass", false, false, true, true, false, false),
            ("lava", false, false, false, false, true, true),
            ("flowing_lava", false, false, false, false, true, true),
            ("air", false, false, false, false, false, false),
            ("stone", false, false, false, false, false, false),
            ("oak_slab", false, false, false, false, false, false),
            ("", false, false, false, false, false, false),
            // Prefixed spellings: locals (except player) miss them.
            ("minecraft:water", false, false, true, true, false, false),
            ("minecraft:kelp", false, false, true, true, false, false),
            ("minecraft:lava", false, false, false, false, true, true),
            // Foreign namespace: player counts it, this helper does
            // not — the one narrowing in the swap.
            ("foo:water", false, false, true, false, false, false),
            ("foo:lava", false, false, false, false, true, false),
            ("Water", false, false, false, false, false, false),
            // Every other spelling player.rs accepts by
            // stripping to the last ':' segment, and this helper
            // rejects. All are dry here; none widen.
            (":water", false, false, true, false, false, false),
            (":lava", false, false, false, false, true, false),
            (
                "minecraft:minecraft:water",
                false, false, true, false, false, false,
            ),
            ("a:b:water", false, false, true, false, false, false),
            ("MINECRAFT:water", false, false, true, false, false, false),
            ("Minecraft:kelp", false, false, true, false, false, false),
            // Dry on both sides: no trimming, no empty path.
            (" water", false, false, false, false, false, false),
            ("water ", false, false, false, false, false, false),
            ("minecraft:", false, false, false, false, false, false),
            (":", false, false, false, false, false, false),
        ];
        for &(name, wg, feat, pl_w, new_w, pl_l, new_l) in corpus {
            assert_eq!(worldgen_is_water(name), wg, "worldgen {name}");
            assert_eq!(features_is_water(name), feat, "features {name}");
            assert_eq!(player_is_water(name), pl_w, "player water {name}");
            assert_eq!(
                bedrock_is_water_family(name),
                new_w,
                "new water {name}"
            );
            assert_eq!(player_is_lava(name), pl_l, "player lava {name}");
            assert_eq!(
                bedrock_is_lava_family(name),
                new_l,
                "new lava {name}"
            );
            // No name is both families; any_fluid is their union.
            assert!(!(new_w && new_l), "{name} both families");
            assert_eq!(bedrock_is_fluid(name), new_w || new_l, "{name}");
        }
        // Waterlogged visibility is flag-only, for every local and
        // for the name-only helper alike.
        assert!(!bedrock_is_water_family("oak_slab"));
        assert!(bedrock_verdict("oak_slab", 0, true).water);
    }

    #[test]
    fn verdict_invariants_hold_over_depth_and_flag_grid() {
        // For every representative name x depth x flag: water and
        // lava are exclusive, any_fluid is their union, source
        // implies any_fluid, and a state is always present (the
        // synthetic registry covers every mapped name).
        for name in [
            "water",
            "flowing_water",
            "lava",
            "flowing_lava",
            "kelp",
            "bubble_column",
            "copper_grate",
            "oak_slab",
            "air",
            "stone",
            "foo:water",
        ] {
            for depth in [-3, 0, 1, 7, 8, 99] {
                for wet in [false, true] {
                    let v = bedrock_verdict(name, depth, wet);
                    assert!(!(v.water && v.lava), "{name} {depth} {wet}");
                    assert_eq!(
                        v.any_fluid,
                        v.water || v.lava,
                        "{name} {depth} {wet}"
                    );
                    assert!(
                        !v.source || v.any_fluid,
                        "{name} {depth} {wet}"
                    );
                    // Source is always full amount; dry is always
                    // amount 0 and never falling (vendored EMPTY /
                    // WATER constants and the level mapping).
                    let state = v.state.expect("state present");
                    if v.source {
                        assert_eq!(state.amount(), 8, "{name} {depth} {wet}");
                    }
                    if !v.any_fluid {
                        assert_eq!(state.amount(), 0, "{name} {depth} {wet}");
                        assert!(!state.falling(), "{name} {depth} {wet}");
                    }
                    // Falling implies a fluid, never a dry cell.
                    assert!(
                        !state.falling() || v.any_fluid,
                        "{name} {depth} {wet}"
                    );
                    assert!(v.state.is_some(), "{name} {depth} {wet}");
                    assert_eq!(
                        v.any_fluid,
                        v.state.map(|s| s.kind())
                            != Some(FluidKind::Empty),
                        "{name} {depth} {wet}"
                    );
                }
            }
        }
    }

    #[test]
    fn depth_is_read_only_for_flowing_names() {
        // Bedrock carries liquid_depth only on flowing_*; a stray
        // depth on a source/plant name must not demote it to flowing
        // or falling (mirrors block_tick::fluid_info).
        for name in ["water", "lava", "kelp", "bubble_column"] {
            for depth in [-1, 3, 8, 99] {
                let v = bedrock_verdict(name, depth, false);
                assert!(v.source, "{name} depth {depth} stays source");
                assert!(
                    !v.state.expect("state").falling(),
                    "{name} depth {depth} not falling"
                );
            }
        }
        // Negative flowing depth clamps to level 1 (amount 7), the
        // same clamp as depth 0 — never a source, never a panic.
        for depth in [-100, -1, 0] {
            let v = bedrock_verdict("flowing_water", depth, false);
            assert!(v.water && !v.source, "depth {depth}");
            assert_eq!(v.state.map(|s| s.amount()), Some(7));
        }
        let lava = bedrock_verdict("flowing_lava", -1, false);
        assert!(lava.lava && !lava.source);
        assert_eq!(lava.state.map(|s| s.amount()), Some(7));
        // Depth extremes: no overflow, same clamps as -1 / 99.
        let min = bedrock_verdict("flowing_water", i32::MIN, false);
        assert!(min.water && !min.source);
        assert_eq!(min.state.map(|s| s.amount()), Some(7));
        let max = bedrock_verdict("flowing_lava", i32::MAX, false);
        assert!(max.lava && !max.source);
        assert_eq!(max.state.map(|s| s.falling()), Some(true));
        assert_eq!(max.state.map(|s| s.amount()), Some(8));
    }

    #[test]
    fn holder_set_and_or_empty_and_malformed_forms() {
        // Pass 6: the vendored holder-set shapes the header contract
        // promises, pinned so a vendored change breaks here first.
        let predicate = synthetic();
        let water = bedrock_state("water", 0, false);
        let flowing = bedrock_state("flowing_water", 2, false);
        let lava = bedrock_state("lava", 0, false);
        let stone = bedrock_state("stone", 0, false);

        // `and` intersects: water tag AND source-water id = source.
        let and = predicate
            .resolve(
                r##"{"type": "neoforge:and", "values": ["#minecraft:water", "minecraft:water"]}"##,
            )
            .unwrap();
        assert!(and.contains(water));
        assert!(!and.contains(flowing) && !and.contains(lava));
        // `or` unions, nested forms included.
        let or = predicate
            .resolve(
                r#"{"type": "neoforge:or", "values": ["minecraft:water", {"type": "neoforge:not", "value": "minecraft:empty"}]}"#,
            )
            .unwrap();
        assert!(or.contains(water) && or.contains(flowing));
        assert!(or.contains(lava) && !or.contains(stone));
        // Duplicates in a list are fine (deduped by the decoder).
        let dup = predicate
            .resolve(r#"["minecraft:water", "minecraft:water"]"#)
            .unwrap();
        assert!(dup.contains(water) && !dup.contains(flowing));

        // Empty forms resolve to the empty set: not an error, not
        // the universe. `and` with no values is empty too.
        for empty in [
            "[]",
            r#"{"type": "neoforge:or", "values": []}"#,
            r#"{"type": "neoforge:and", "values": []}"#,
        ] {
            let set = predicate.resolve(empty).unwrap();
            assert!(
                !set.contains(water)
                    && !set.contains(lava)
                    && !set.contains(stone),
                "{empty} must be the empty set"
            );
        }

        // A `#tag` inside a list expands in place (Bedrock lists
        // mix ids and tags), bare tag spelling included.
        let mixed = predicate
            .resolve(r##"["#minecraft:water", "minecraft:lava"]"##)
            .unwrap();
        assert!(mixed.contains(water) && mixed.contains(flowing));
        assert!(mixed.contains(lava) && !mixed.contains(stone));
        let bare_tag = predicate.resolve(r##"["#water"]"##).unwrap();
        assert!(bare_tag.contains(water) && bare_tag.contains(flowing));
        assert!(!bare_tag.contains(lava) && !bare_tag.contains(stone));

        // Malformed forms are errors, never a silent empty set:
        // an unknown tag inside a list, a non-string list element,
        // an unknown set type, and missing `values` / `value`.
        assert!(predicate.resolve(r##"["#minecraft:steam"]"##).is_err());
        assert!(predicate.resolve("[42]").is_err());
        assert!(predicate
            .resolve(r#"{"type": "example:custom", "values": []}"#)
            .is_err());
        assert!(predicate.resolve(r#"{"type": "neoforge:or"}"#).is_err());
        assert!(predicate.resolve(r#"{"type": "neoforge:and"}"#).is_err());
        assert!(predicate.resolve(r#"{"type": "neoforge:not"}"#).is_err());

        // Normalisation asymmetry: holder-set ids go through the
        // vendored `identifier` (missing/empty namespace becomes
        // `minecraft:`), the Bedrock name helpers do not.
        for spelling in [r#""water""#, r#"":water""#] {
            let set = predicate.resolve(spelling).unwrap();
            assert!(set.contains(water), "{spelling} is source water");
            assert!(!set.contains(flowing), "{spelling} is not flowing");
        }
        assert!(!bedrock_is_water_family(":water"));
    }

    #[test]
    fn exact_equivalence_entries_match_each_local_predicate() {
        // The swap contract for all 47 production calls: each
        // exact entry equals its local predicate on every input
        // shape, including the spellings where the family helper
        // differs. Locals reimplemented verbatim from
        // features.rs:7731, worldgen.rs:12989 and player.rs
        // short_block (1633) + is_water_block/is_lava_block
        // (1652/1659); if a local changes, this breaks first.
        fn features_is_water(s: &str) -> bool {
            matches!(s, "water" | "flowing_water")
        }
        fn worldgen_is_water(s: &str) -> bool {
            matches!(s, "water" | "flowing_water" | "bubble_column")
        }
        fn player_short(name: &str) -> &str {
            let base = name.split('[').next().unwrap_or(name);
            base.rsplit(':').next().unwrap_or(base)
        }
        fn player_is_water(name: &str) -> bool {
            matches!(
                player_short(name),
                "water" | "flowing_water" | "bubble_column" | "kelp"
                    | "kelp_plant" | "seagrass" | "tall_seagrass"
            )
        }
        fn player_is_lava(name: &str) -> bool {
            matches!(player_short(name), "lava" | "flowing_lava")
        }
        for name in [
            "water", "flowing_water", "bubble_column", "kelp",
            "kelp_plant", "seagrass", "tall_seagrass", "lava",
            "flowing_lava", "air", "cave_air", "stone", "oak_slab",
            "copper_grate", "dried_kelp_block", "kelp2", "",
            "minecraft:water", "minecraft:flowing_water",
            "minecraft:bubble_column", "minecraft:kelp",
            "minecraft:lava", "minecraft:flowing_lava",
            "minecraft:stone", "minecraft:", "foo:water",
            "foo:lava", "foo:kelp", ":water", ":lava",
            "minecraft:minecraft:water", "a:b:water", "a:b:lava",
            "MINECRAFT:water", "Minecraft:kelp", "Water", "LAVA",
            " water", "water ", "water[liquid_depth=0]",
            "minecraft:water[liquid_depth=0]",
            "minecraft:kelp[age=25]",
            "minecraft:seagrass[sea_grass_type=double]",
            "minecraft:lava[liquid_depth=0]", "foo:kelp[age=1]",
            "water[", "[water]", "water]", "kelp[age=25]:water",
            ":", "[", "]", "minecraft:water[foo:bar]",
        ] {
            assert_eq!(
                bedrock_is_water_or_flowing_water(name),
                features_is_water(name),
                "features is_water {name:?}"
            );
            assert_eq!(
                bedrock_is_water_flowing_or_bubble_column(name),
                worldgen_is_water(name),
                "worldgen is_water {name:?}"
            );
            assert_eq!(
                bedrock_is_water_block(name),
                player_is_water(name),
                "player is_water_block {name:?}"
            );
            assert_eq!(
                bedrock_is_lava_block(name),
                player_is_lava(name),
                "player is_lava_block {name:?}"
            );
        }
        // The exact entries are not the family helper: prefixed
        // and plant names stay dry for the short-name entries,
        // and foreign namespaces stay wet only for player's.
        assert!(!bedrock_is_water_or_flowing_water("minecraft:water"));
        assert!(!bedrock_is_water_or_flowing_water("bubble_column"));
        assert!(!bedrock_is_water_flowing_or_bubble_column("kelp"));
        assert!(bedrock_is_water_block("foo:kelp[age=1]"));
        assert!(!bedrock_is_water_family("foo:kelp"));
    }

    #[test]
    fn embedded_props_state_depth_and_waterlogged() {
        // Production name strings carry state; the family/verdict
        // helpers must read it instead of answering dry (the gap
        // that blocked a player.rs swap before the exact entries).
        assert!(bedrock_is_water_family("minecraft:kelp[age=25]"));
        assert!(bedrock_is_water_family(
            "minecraft:seagrass[sea_grass_type=double]"
        ));
        assert!(bedrock_is_lava_family("minecraft:lava[liquid_depth=0]"));
        assert!(bedrock_is_source("minecraft:water[liquid_depth=0]"));
        // Embedded depth decides amount/falling for flowing names.
        let flowing =
            bedrock_verdict("minecraft:flowing_water[liquid_depth=3]", 0, false);
        assert!(flowing.water && !flowing.source);
        assert_eq!(flowing.state.map(|s| s.amount()), Some(5));
        let falling =
            bedrock_verdict("flowing_lava[liquid_depth=8]", 0, false);
        assert!(falling.lava && !falling.source);
        assert_eq!(
            falling.state.map(|s| (s.amount(), s.falling())),
            Some((8, true))
        );
        // An explicit non-zero depth argument wins over the string.
        let explicit =
            bedrock_verdict("flowing_water[liquid_depth=3]", 1, false);
        assert_eq!(explicit.state.map(|s| s.amount()), Some(7));
        // Embedded waterlogged counts; dry stays dry; copper-grate
        // falling exception applies through the string form too.
        assert!(bedrock_verdict("oak_slab[waterlogged=true]", 0, false).water);
        assert!(bedrock_is_water_family("minecraft:oak_slab[waterlogged=true]"));
        assert!(!bedrock_verdict("oak_slab[waterlogged=false]", 0, false).any_fluid);
        let grate =
            bedrock_verdict("copper_grate[waterlogged=true]", 0, false);
        assert!(grate.water && grate.source);
        assert_eq!(grate.state.map(|s| s.falling()), Some(true));
        // Malformed props state nothing; base identity still decides,
        // and an unparseable depth never panics or invents a source.
        assert!(bedrock_is_water_family("kelp[age=25"));
        let bad = bedrock_verdict("flowing_water[liquid_depth=deep]", 0, false);
        assert!(bad.water && !bad.source);
        assert_eq!(bad.state.map(|s| s.amount()), Some(7));
        assert!(!bedrock_is_water_family("stone[waterlogged=false]"));
        // Exact-equivalence entries are unaffected by the widening.
        assert!(!bedrock_is_water_or_flowing_water("water[liquid_depth=0]"));
        assert!(bedrock_is_water_block("minecraft:kelp[age=25]"));
    }

    #[test]
    fn bedrock_fluid_state_preserves_flowing_and_lava() {
        // The features.rs fluid_state swap target: no collapse of
        // flowing to WATER or lava to EMPTY.
        let flowing = bedrock_fluid_state("flowing_water", 3, false);
        assert_eq!(
            (flowing.kind(), flowing.amount(), flowing.falling()),
            (FluidKind::FlowingWater, 5, false)
        );
        let lava = bedrock_fluid_state("minecraft:lava", 0, false);
        assert_eq!(
            (lava.kind(), lava.amount(), lava.is_source()),
            (FluidKind::Lava, 8, true)
        );
        assert_eq!(
            bedrock_fluid_state("kelp", 0, false),
            FluidState::WATER
        );
        assert_eq!(
            bedrock_fluid_state("stone", 0, false),
            FluidState::EMPTY
        );
        assert!(bedrock_is_source("bubble_column"));
        assert!(!bedrock_is_source("flowing_water"));
        assert!(!bedrock_is_source("stone"));
    }

    #[test]
    fn exact_equivalence_holds_over_generated_spellings() {
        // Cross product, not a hand corpus: every namespace
        // spelling x fluid/dry base x state suffix must keep
        // each exact entry equal to its local predicate, so
        // the duplicate-deletion swap stays zero-behaviour
        // even for spellings nobody listed by hand.
        fn features_is_water(s: &str) -> bool {
            matches!(s, "water" | "flowing_water")
        }
        fn worldgen_is_water(s: &str) -> bool {
            matches!(s, "water" | "flowing_water" | "bubble_column")
        }
        fn player_short(name: &str) -> &str {
            let base = name.split('[').next().unwrap_or(name);
            base.rsplit(':').next().unwrap_or(base)
        }
        fn player_is_water(name: &str) -> bool {
            matches!(
                player_short(name),
                "water" | "flowing_water" | "bubble_column" | "kelp"
                    | "kelp_plant" | "seagrass" | "tall_seagrass"
            )
        }
        fn player_is_lava(name: &str) -> bool {
            matches!(player_short(name), "lava" | "flowing_lava")
        }
        for namespace in
            ["", "minecraft:", "foo:", ":", "a:b:", "MINECRAFT:"]
        {
            for base in [
                "water",
                "flowing_water",
                "bubble_column",
                "kelp",
                "kelp_plant",
                "seagrass",
                "tall_seagrass",
                "lava",
                "flowing_lava",
                "stone",
                "oak_slab",
                "",
            ] {
                for suffix in
                    ["", "[liquid_depth=0]", "[age=25]", "[", "]"]
                {
                    let name = format!("{namespace}{base}{suffix}");
                    assert_eq!(
                        bedrock_is_water_or_flowing_water(&name),
                        features_is_water(&name),
                        "features {name:?}"
                    );
                    assert_eq!(
                        bedrock_is_water_flowing_or_bubble_column(&name),
                        worldgen_is_water(&name),
                        "worldgen {name:?}"
                    );
                    assert_eq!(
                        bedrock_is_water_block(&name),
                        player_is_water(&name),
                        "player water {name:?}"
                    );
                    assert_eq!(
                        bedrock_is_lava_block(&name),
                        player_is_lava(&name),
                        "player lava {name:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn embedded_props_edge_semantics_are_pinned() {
        // Repeated depth: last parseable value wins, an
        // unparseable repeat never erases an earlier one.
        let amount = |name: &str| {
            bedrock_verdict(name, 0, false)
                .state
                .map(|state| state.amount())
        };
        assert_eq!(
            amount("flowing_water[liquid_depth=3,liquid_depth=1]"),
            Some(7)
        );
        assert_eq!(
            amount("flowing_water[liquid_depth=3,liquid_depth=deep]"),
            Some(5)
        );
        assert_eq!(
            amount("flowing_water[liquid_depth=deep,liquid_depth=2]"),
            Some(6)
        );
        // Trailing junk / spaces state nothing; base identity
        // still decides (kelp wet, slab dry).
        assert!(!bedrock_verdict(
            "oak_slab[waterlogged=true]extra",
            0,
            false
        )
        .any_fluid);
        assert!(bedrock_is_water_family("kelp[age=25]extra"));
        assert!(!bedrock_verdict(
            "oak_slab[waterlogged = true]",
            0,
            false
        )
        .any_fluid);
        assert_eq!(amount("flowing_water[liquid_depth= 3]"), Some(7));
        // Embedded `waterlogged=false` cannot cancel an
        // explicit caller flag; embedded depth clamps like
        // the argument form, sign included.
        assert!(
            bedrock_verdict("oak_slab[waterlogged=false]", 0, true)
                .water
        );
        let negative =
            bedrock_verdict("flowing_water[liquid_depth=-2]", 0, false);
        assert!(negative.water && !negative.source);
        assert_eq!(negative.state.map(|s| s.amount()), Some(7));
        assert_eq!(amount("flowing_water[liquid_depth=+3]"), Some(5));
        let falling =
            bedrock_verdict("flowing_water[liquid_depth=99]", 0, false);
        assert_eq!(
            falling.state.map(|s| (s.amount(), s.falling())),
            Some((8, true))
        );
    }

    #[test]
    fn registry_empty_tag_bare_members_and_out_of_range() {
        // A tag resolved with no members is known-but-empty:
        // `#tag` resolves to the empty set, unlike a missing
        // tag, which is an error. Bare member names are
        // normalised by the vendored identifier.
        let registry = synthetic_registry();
        let tags = BTreeMap::from([
            ("minecraft:water".to_string(), Vec::new()),
            (
                "minecraft:lava".to_string(),
                vec!["lava".to_string(), "flowing_lava".to_string()],
            ),
        ]);
        let predicate =
            FluidPredicate::with_tags(&registry, &tags).unwrap();
        let water = BlockStateId(WATER_LEVEL0);
        let lava = BlockStateId(LAVA_LEVEL0);
        assert!(!predicate.matches_tag(water, "minecraft:water"));
        let empty = predicate.resolve(r##""#minecraft:water""##).unwrap();
        assert!(!empty.contains(water) && !empty.contains(lava));
        assert!(predicate.resolve(r##""#minecraft:steam""##).is_err());
        assert!(predicate.matches_tag(lava, "minecraft:lava"));
        // Out-of-range ids answer false everywhere, the
        // universe set included; a clone decides identically.
        let outside = BlockStateId(u32::MAX);
        assert!(!predicate.matches_tag(outside, "minecraft:lava"));
        let any = predicate
            .resolve(r#"{"type": "neoforge:any"}"#)
            .unwrap();
        assert!(any.contains(STONE) && !any.contains(outside));
        assert!(predicate.clone().verdict(KELP).water);
    }

    #[test]
    fn mod_fluid_is_fluid_source_and_holder_member() {
        // Vendored masks give mod kinds bit 0, so mask-keyed
        // holder sets used to answer dry / non-source for a
        // mod-fluid cell. Membership now keys on fluid-kind tick
        // id: any_fluid/source (state-derived) and the holder-set
        // forms agree, while water/lava stay vanilla-only.
        use horizon_core::nbt::Tag;
        use horizon_world::fluid::{
            register_mod_fluid, ModFluidRules, ModFluidType,
        };
        register_mod_fluid(ModFluidType {
            id: "live48fluid:oil".into(),
            flowing_id: "live48fluid:flowing_oil".into(),
            bucket: None,
            rules: ModFluidRules {
                tick_delay: 20,
                drop_off: 2,
                slope_find_distance: 2,
                converts_to_source: false,
            },
        })
        .unwrap();
        let state = |level: &str| {
            Tag::compound([
                ("id", Tag::String("live48fluid:oil".into())),
                (
                    "properties",
                    Tag::compound([(
                        "level",
                        Tag::String(level.into()),
                    )]),
                ),
            ])
        };
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([(
                        "id",
                        Tag::String("minecraft:air".into()),
                    )]),
                    state("0"),
                    state("3"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("live48fluid:oil", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap();
        let predicate = FluidPredicate::new(&registry).unwrap();
        let source = predicate.verdict(BlockStateId(1));
        assert!(source.any_fluid && source.source);
        assert!(!source.water && !source.lava);
        let flowing = predicate.verdict(BlockStateId(2));
        assert!(flowing.any_fluid && !flowing.source);
        assert_eq!(flowing.state.map(|s| s.amount()), Some(5));
        assert!(predicate.is_fluid(BlockStateId(1)));
        assert!(predicate.is_source(BlockStateId(1)));
        assert!(!predicate.is_fluid(BlockStateId(0)));
        // Holder-set forms see the mod fluid too, source and
        // flowing distinctly: `not empty` / `any` include both,
        // the entry id is source-only, `not <entry>` keeps the
        // flowing form (and dry cells).
        let not_empty = predicate
            .resolve(r#"{"type": "neoforge:not", "value": "minecraft:empty"}"#)
            .unwrap();
        assert!(not_empty.contains(BlockStateId(1)));
        assert!(not_empty.contains(BlockStateId(2)));
        assert!(!not_empty.contains(BlockStateId(0)));
        let any = predicate
            .resolve(r#"{"type": "neoforge:any"}"#)
            .unwrap();
        assert!(any.contains(BlockStateId(1)) && any.contains(BlockStateId(2)));
        let entry = predicate.resolve(r#""live48fluid:oil""#).unwrap();
        assert!(entry.contains(BlockStateId(1)));
        assert!(!entry.contains(BlockStateId(2)));
        let not_oil = predicate
            .resolve(
                r#"{"type": "neoforge:not", "value": "live48fluid:oil"}"#,
            )
            .unwrap();
        assert!(!not_oil.contains(BlockStateId(1)));
        assert!(not_oil.contains(BlockStateId(2)));
        assert!(not_oil.contains(BlockStateId(0)));
    }
}
